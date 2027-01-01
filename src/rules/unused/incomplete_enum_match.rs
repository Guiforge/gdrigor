//! A `match` on an enum that forgets some values: nothing happens for them.

use std::collections::HashSet;

use gdsyntax::ast::{AstNode, Expr, MatchStmt, Param, ReturnStmt, Stmt, Type, Var};
use gdsyntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use super::{is_count, is_enum_type};
use crate::context::{Context, called_name, code, enclosing_function, strip_parens};
use crate::project::{Kind, Script};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "incomplete-enum-match",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for statement in cx.nodes::<MatchStmt>(SyntaxKind::MATCH_STMT) {
        if !ends_function(statement.syntax()) {
            continue;
        }
        let Some((class, name, covered)) = covered_values(&statement) else {
            continue;
        };
        if !statement.subject().is_some_and(|s| has_type(cx, s, &name)) {
            continue;
        }
        let Some(script) = declaring_script(cx, class.as_deref(), &name) else {
            continue;
        };
        let members = || {
            let declarations = script.declarations.iter();
            declarations
                .filter(|d| d.kind == Kind::EnumMember && d.parent.as_deref() == Some(&name))
        };
        // `enum { A, B, FIRST = A }`: another name for `A`.
        let is_alias = |value: &str| {
            let last = value.rsplit(' ').next();
            members().any(|m| Some(m.name.as_str()) == last)
        };
        let missing: Vec<&str> = members()
            .filter(|d| !d.value.as_deref().is_some_and(is_alias))
            .map(|d| d.name.as_str())
            .filter(|member| {
                !covered.contains(*member)
                    && !is_count(member)
                    && !matches!(*member, "NULL" | "NONE")
            })
            .collect();
        // A `match` that returns nothing and handles few values may only care about these.
        let forgotten = missing.len() < covered.len() || returns_value(statement.syntax());
        if !missing.is_empty() && forgotten {
            report(
                findings,
                statement.syntax(),
                format!(
                    "`match` on `{name}` misses `{}`: add these values or `_:`",
                    missing.join(", ")
                ),
            );
        }
    }
}

/// The matched value is declared with this enum: an `int` may hold other numbers on purpose.
fn has_type(cx: &Context, subject: Expr, enumeration: &str) -> bool {
    let subject = match strip_parens(subject) {
        Expr::Name(n) => n.name().map(|t| t.text().to_string()),
        Expr::Attribute(a) => a.name().map(|t| t.text().to_string()),
        Expr::Call(c) => called_name(&c),
        _ => None,
    };
    let Some(subject) = subject else { return false };
    let is_subject = |name: Option<SyntaxToken>| name.is_some_and(|n| n.text() == subject);
    let is_enum = |written: &str| is_enum_type(written, enumeration);
    let declares = |t: Option<Type>| t.is_some_and(|t| is_enum(&code(t.syntax())));
    let infers = |v: &Var| match v.initializer() {
        Some(Expr::Attribute(value)) if v.is_inferred() => {
            value.base().is_some_and(|e| is_enum(&code(e.syntax())))
        }
        _ => false,
    };
    cx.project
        .declarations_of(&subject)
        .any(|(_, d)| d.declared_type.as_deref().is_some_and(is_enum))
        || cx
            .nodes::<Param>(SyntaxKind::PARAM)
            .any(|p| is_subject(p.name()) && declares(p.declared_type()))
        || cx
            .nodes::<Var>(SyntaxKind::VAR)
            .any(|v| is_subject(v.name()) && (declares(v.declared_type()) || infers(&v)))
}

fn returns_value(statement: &SyntaxNode) -> bool {
    let function = enclosing_function(statement);
    let returns = statement.descendants().filter_map(ReturnStmt::cast);
    returns
        .filter(|r| r.value().is_some())
        .any(|r| enclosing_function(r.syntax()) == function)
}

/// Nothing runs after the `match` before the function ends. In a loop, the next turn does.
fn ends_function(node: &SyntaxNode) -> bool {
    for n in node.ancestors() {
        match n.kind() {
            SyntaxKind::FUNC | SyntaxKind::LAMBDA => return true,
            SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT => return false,
            _ => {}
        }
        let mut following = std::iter::successors(n.next_sibling(), SyntaxNode::next_sibling);
        if following.any(|s| Stmt::cast(s).is_some()) {
            return false;
        }
    }
    false
}

/// The written class, the enum and the values matched. `None` if a pattern is anything else than
/// a value of one same enum (`_`, `var x`, a string...).
fn covered_values(statement: &MatchStmt) -> Option<(Option<String>, String, HashSet<String>)> {
    let mut matched: Option<(Option<String>, String)> = None;
    let mut covered = HashSet::new();
    for pattern in statement
        .branches()
        .flat_map(|b| b.patterns().collect::<Vec<_>>())
    {
        let node = pattern.syntax();
        if node.kind() != SyntaxKind::EXPR_PATTERN {
            return None;
        }
        let Expr::Attribute(value) = node.children().find_map(Expr::cast)? else {
            return None;
        };
        let (class, name) = match value.base()? {
            Expr::Name(n) => (None, n.name()?),
            Expr::Attribute(a) => {
                let Expr::Name(c) = a.base()? else {
                    return None;
                };
                (Some(c.name()?.text().to_string()), a.name()?)
            }
            _ => return None,
        };
        let this = (class, name.text().to_string());
        if matched.get_or_insert_with(|| this.clone()) != &this {
            return None;
        }
        covered.insert(value.name()?.text().to_string());
    }
    matched.map(|(class, name)| (class, name, covered))
}

/// The script that declares the enum: the one of the written class, else this one, else the only
/// one in the project. `None` when in doubt.
fn declaring_script<'a>(cx: &Context<'a>, class: Option<&str>, name: &str) -> Option<&'a Script> {
    let declares = |s: &Script| {
        s.declarations
            .iter()
            .any(|d| d.kind == Kind::Enum && d.name == name)
    };
    // Two inner classes of one script may each have an enum of this name.
    let only_once = |s: &&Script| {
        let enums = s.declarations.iter();
        enums
            .filter(|d| d.kind == Kind::Enum && d.name == name)
            .count()
            == 1
    };
    if class.is_none()
        && let Some(this) = cx.project.script(cx.file).filter(|s| declares(s))
    {
        return Some(this).filter(only_once);
    }
    let mut candidates = cx.project.scripts.iter().filter(|s| {
        declares(s)
            && class.is_none_or(|c| {
                s.declarations
                    .iter()
                    .any(|d| d.kind == Kind::Class && d.name == c)
            })
    });
    let found = candidates.next()?;
    candidates
        .next()
        .is_none()
        .then_some(found)
        .filter(only_once)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let map = "class_name Map\nenum Place { HERE, THERE, ELSEWHERE }\n";
        let source = "func f(x: Map.Place):\n\tif x:\n\t\tmatch x:\n\t\t\tMap.Place.HERE:\n\t\t\t\treturn 1\n\telse:\n\t\tmatch x:\n\t\t\tPlace.HERE, Place.THERE when x:\n\t\t\t\tpass\n";
        assert_eq!(
            project_findings(&RULE, &[("map.gd", map), ("source.gd", source)]),
            [3, 7].map(|l| ("source.gd".to_string(), l))
        );
        // The type is written, or inferred from a value of the enum.
        for (head, subject) in [
            ("var x: E\nfunc f():", "self.x"),
            ("var x := E.A\nfunc f():", "x"),
            ("func g() -> E:\n\treturn E.A\nfunc f():", "g()"),
            ("func f():\n\tvar x := E.A", "x"),
        ] {
            let source = format!(
                "enum E {{ A, B }}\n{head}\n\tmatch {subject}:\n\t\tE.A:\n\t\t\treturn 1\n"
            );
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
        }
        // Most values are handled: one was probably forgotten.
        let source = "enum E { A, B, C }\nfunc f(x: E):\n\tmatch x:\n\t\tE.A, E.B:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), [3]);
    }

    #[test]
    fn stays_quiet() {
        let head = "enum E { A, B }\nfunc f(x: E):\n\tif not x:\n\t\treturn 0\n";
        for body in [
            "\tmatch x:\n\t\tE.A:\n\t\t\tpass\n\t\tE.B:\n\t\t\tpass\n",
            "\tmatch x:\n\t\tE.A:\n\t\t\tpass\n\t\t_:\n\t\t\tpass\n",
            "\tmatch x:\n\t\tE.A:\n\t\t\tpass\n\tpass\n",
            "\tif x:\n\t\tmatch x:\n\t\t\tE.A:\n\t\t\t\tpass\n\tpass\n",
            "\tfor i in 3:\n\t\tmatch x:\n\t\t\tE.A:\n\t\t\t\tpass\n",
            "\tmatch x:\n\t\tE.A:\n\t\t\tpass\n\t\t1:\n\t\t\tpass\n",
            "\tmatch x:\n\t\tUnknown.A:\n\t\t\tpass\n",
        ] {
            let source = format!("{head}{body}");
            assert_eq!(findings(&RULE, &source), [0; 0], "{body}");
        }
        for other in ["MAX", "E_COUNT", "NULL", "NONE", "FIRST = A", "FIRST = E.A"] {
            let source = format!(
                "enum E {{ A, {other} }}\nfunc f(x: E):\n\tmatch x:\n\t\tE.A:\n\t\t\treturn 1\n"
            );
            assert_eq!(findings(&RULE, &source), [0; 0], "{source}");
        }
        // Returns nothing, and only cares about one value.
        let picky = "enum E { A, B }\nfunc f(x: E):\n\tmatch x:\n\t\tE.A:\n\t\t\treturn\n";
        assert_eq!(findings(&RULE, picky), [0; 0]);
        // A number may hold anything, and the author knows which values come here.
        for declared in ["x", "x: int", "x := 0", "x: int = E.A"] {
            let source = format!(
                "enum E {{ A, B }}\nfunc f({declared}):\n\tmatch x:\n\t\tE.A:\n\t\t\treturn 1\n"
            );
            assert_eq!(findings(&RULE, &source), [0; 0], "{source}");
        }
        // Two inner classes of the same script.
        let inner = "class X:\n\tenum E { A, B }\nclass Y:\n\tenum E { C, D }\nfunc f(x: E):\n\tmatch x:\n\t\tX.E.A, X.E.B:\n\t\t\treturn 1\n";
        assert_eq!(findings(&RULE, inner), [0; 0]);
        // Two enums of this name elsewhere: no telling which one is meant.
        let source = "func f(x: E):\n\tmatch x:\n\t\tE.A:\n\t\t\treturn 1\n";
        let e = "enum E { A, B }\n";
        let files = [("a.gd", e), ("b.gd", e), ("c.gd", source)];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

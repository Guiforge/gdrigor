//! `is_class` and `get_class` only know the classes of the engine, not a `class_name`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};

use crate::context::{Context, called_name, string_value, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "is-class-script-name",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // A project's own `is_class` or `get_class` may answer for its scripts.
    for call in cx.calls(&["is_class"]) {
        if let Some(name) = call.arguments().next().and_then(|a| script_class(cx, a))
            && !cx.project.declares_function("is_class")
        {
            report(
                findings,
                call.syntax(),
                format!(
                    "`is_class` is always false for `{name}`, a class of a script: write \\
                     `is {name}`"
                ),
            );
        }
    }
    if !cx.writes("get_class") || cx.project.declares_function("get_class") {
        return;
    }
    for binary in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        let (answer, instead) = match binary.op() {
            Some(BinaryOp::Equal) => ("false", "is"),
            Some(BinaryOp::NotEqual) => ("true", "is not"),
            _ => continue,
        };
        let (Some(a), Some(b)) = (binary.lhs(), binary.rhs()) else {
            continue;
        };
        let (a, b) = (strip_parens(a), strip_parens(b));
        let name = match (is_get_class(&a), is_get_class(&b)) {
            (true, false) => script_class(cx, b),
            (false, true) => script_class(cx, a),
            _ => None,
        };
        if let Some(name) = name {
            report(
                findings,
                binary.syntax(),
                format!(
                    "`get_class` never gives `{name}`, a class of a script, so this is always \\
                     {answer}: write `{instead} {name}`"
                ),
            );
        }
    }
}

fn is_get_class(e: &Expr) -> bool {
    matches!(e, Expr::Call(c)
        if called_name(c).as_deref() == Some("get_class") && c.arguments().next().is_none())
}

/// The text, when a script of the project declares this `class_name`.
fn script_class(cx: &Context, e: Expr) -> Option<String> {
    let name = string_value(e)?;
    let mut scripts = cx.project.scripts.iter();
    scripts
        .any(|s| s.class_name.as_ref() == Some(&name))
        .then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    fn lines(source: &str) -> Vec<usize> {
        let files = [("a.gd", source), ("unit.gd", "class_name Unit\n")];
        let found = project_findings(&RULE, &files);
        found.into_iter().map(|(_, line)| line).collect()
    }

    #[test]
    fn reports() {
        for test in [
            "x.is_class(\"Unit\")",
            "x.get_class() == \"Unit\"",
            "\"Unit\" != get_class()",
        ] {
            let source = format!("func f(x):\n\treturn {test}\n");
            assert_eq!(lines(&source), [2], "{test}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f(x):\n\treturn x.is_class(\"Node\") or x.get_class() == \"Node\" or x is Unit\n",
            "func f(x, n):\n\treturn x.is_class(n) or x.get_class() == n or x.name == \"Unit\"\n",
            "func get_class():\n\treturn \"Unit\"\n\nfunc f(x):\n\treturn x.get_class() == \"Unit\"\n",
        ] {
            assert_eq!(lines(source), [], "{source}");
        }
    }
}

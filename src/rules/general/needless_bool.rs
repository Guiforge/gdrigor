//! `true if c else false` and `if c: return true else: return false` only repeat the condition.

use gdsyntax::ast::{AstNode, BinaryOp, Expr, IfStmt, Stmt, Suite, TernaryExpr, UnaryOp};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, bool_value, called_name, strip_parens};
use crate::rules::{Edit, Finding, Rule, keep, report_fix};

pub const RULE: Rule = Rule {
    name: "needless-bool",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for ternary in cx.nodes::<TernaryExpr>(SyntaxKind::TERNARY_EXPR) {
        let (Some(c), Some(yes), Some(no)) = (
            ternary.condition(),
            ternary.true_value(),
            ternary.false_value(),
        ) else {
            continue;
        };
        if let Some(advice) = advice(cx, c.clone(), bool_value(yes.clone()), bool_value(no)) {
            let fix = if is_inferred(ternary.syntax()) {
                Vec::new()
            } else {
                rewrite(ternary.syntax(), &c, bool_value(yes), "")
            };
            report_fix(
                findings,
                ternary.syntax(),
                format!("`true`/`false` picked by a condition: write {advice}"),
                fix,
            );
        }
    }
    for if_stmt in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        if let Some(advice) = if_advice(cx, &if_stmt) {
            let yes = if_stmt.body().and_then(|s| returned_bool(&s));
            let fix = match if_stmt.condition() {
                Some(c) => rewrite(if_stmt.syntax(), &c, yes, "return "),
                None => Vec::new(),
            };
            report_fix(
                findings,
                if_stmt.syntax(),
                format!(
                    "`return true`/`return false` picked by a condition: write `return` followed by {advice}"
                ),
                fix,
            );
        }
    }
}

/// Replaces `node` with the condition, negated when it picks `false`. Nothing unless the condition
/// is a boolean whatever its names mean: a call is trusted by its name only, enough to report.
fn rewrite(node: &SyntaxNode, c: &Expr, yes: Option<bool>, prefix: &str) -> Vec<Edit> {
    if matches!(strip_parens(c.clone()), Expr::Call(_)) {
        return Vec::new();
    }
    let (open, close) = match (yes, c) {
        (Some(true), _) => ("", ""),
        (_, Expr::Paren(_)) => ("not ", ""),
        _ => ("not (", ")"),
    };
    keep(node, c.syntax(), &format!("{prefix}{open}"), close)
}

/// The value of a `:=`: Godot infers the type of `true if c else false`, not always that of `c`.
fn is_inferred(node: &SyntaxNode) -> bool {
    use SyntaxKind::{COLON, CONST, EQUAL, PARAM, VAR};
    node.ancestors()
        .filter(|a| matches!(a.kind(), VAR | CONST | PARAM))
        .any(|declaration| {
            let mut kinds = declaration
                .children_with_tokens()
                .map(|e| e.kind())
                .filter(|kind| !kind.is_trivia());
            let mut previous = None;
            kinds.any(|kind| previous.replace(kind) == Some(COLON) && kind == EQUAL)
        })
}

/// What to write instead of an `if` made of two boolean `return`s.
pub(in crate::rules) fn if_advice(cx: &Context, if_stmt: &IfStmt) -> Option<&'static str> {
    if if_stmt.elif_clauses().next().is_some() {
        return None;
    }
    let yes = if_stmt.body().and_then(|s| returned_bool(&s));
    let no = if_stmt
        .else_clause()?
        .body()
        .and_then(|s| returned_bool(&s));
    advice(cx, if_stmt.condition()?, yes, no)
}

/// `None` unless the condition is surely a boolean: alone, anything else would change the value.
fn advice(cx: &Context, c: Expr, yes: Option<bool>, no: Option<bool>) -> Option<&'static str> {
    let (yes, no) = (yes?, no?);
    if yes == no || !is_boolean(cx, strip_parens(c)) {
        return None;
    }
    Some(if yes {
        "the condition alone"
    } else {
        "`not (...)` around the condition"
    })
}

fn is_boolean(cx: &Context, c: Expr) -> bool {
    use BinaryOp::{And, Equal, Greater, GreaterEqual, In, Less, LessEqual, NotEqual, NotIn, Or};
    match c {
        Expr::Binary(b) => matches!(
            b.op(),
            Some(
                Equal
                    | NotEqual
                    | Less
                    | LessEqual
                    | Greater
                    | GreaterEqual
                    | And
                    | Or
                    | In
                    | NotIn
            )
        ),
        Expr::Unary(u) => u.op() == Some(UnaryOp::Not),
        Expr::TypeTest(_) => true,
        Expr::Call(call) => called_name(&call).is_some_and(|name| {
            if cx.project.declares_function(&name) {
                cx.project.return_type(&name) == Some("bool")
            } else {
                matches!(name.as_str(), "has" | "is_empty" | "is_instance_valid")
            }
        }),
        _ => false,
    }
}

/// The value of a body made of a lone `return true` or `return false`.
fn returned_bool(body: &Suite) -> Option<bool> {
    let mut statements = body.statements();
    let Some(Stmt::Return(return_stmt)) = statements.next() else {
        return None;
    };
    if statements.next().is_some() {
        return None;
    }
    bool_value(return_stmt.value()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = true if a > 1 else false\n\
                      \tvar _b = false if l.is_empty() else true\n\
                      \tif not a:\n\t\treturn true\n\telse:\n\t\treturn false\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
    }

    /// `not a and b` is `(not a) and b`.
    #[test]
    fn advice_negates_the_whole_condition() {
        let source = "func f(a, b):\n\tvar _a = false if a and b else true\n\
                      \tif a or b:\n\t\treturn false\n\telse:\n\t\treturn true\n";
        for message in messages(&RULE, source) {
            assert!(message.contains("`not (...)` around"), "{message}");
        }
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = true if item else false\n\
                      \tvar _b = true if a > 1 else true\n\
                      \tvar _c = 1 if a > 1 else 0\n\
                      \tif a > 1:\n\t\tg()\n\t\treturn true\n\telse:\n\t\treturn false\n\
                      \tif a > 1:\n\t\treturn true\n\telif b:\n\t\treturn true\n\telse:\n\t\treturn false\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn follows_project_return_types() {
        let files = [
            (
                "a.gd",
                "func free_to_go() -> bool:\n\tpass\n\nfunc has(x) -> City:\n\tpass\n",
            ),
            (
                "b.gd",
                "func f():\n\tvar _a = true if free_to_go() else false\n\tvar _b = true if m.has(1) else false\n",
            ),
        ];
        assert_eq!(project_findings(&RULE, &files), [("b.gd".to_string(), 2)]);
    }
}

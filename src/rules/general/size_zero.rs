//! `x.size() == 0` reads better as `x.is_empty()`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, literal, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "size-zero",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // A project class with its own `size()` may have no `is_empty()`.
    if !cx.writes("size") || cx.project.declares_function("size") {
        return;
    }
    for comparison in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        let Some(message) = message(&comparison) else {
            continue;
        };
        report(findings, comparison.syntax(), message);
    }
}

fn message(comparison: &BinaryExpr) -> Option<&'static str> {
    use BinaryOp::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
    let left = strip_parens(comparison.lhs()?);
    let right = strip_parens(comparison.rhs()?);
    let mut op = comparison.op()?;
    let count = if is_size(&left) {
        right
    } else if is_size(&right) {
        // Judge `0 < a.size()` like `a.size() > 0`.
        op = match op {
            Less => Greater,
            LessEqual => GreaterEqual,
            Greater => Less,
            GreaterEqual => LessEqual,
            other => other,
        };
        left
    } else {
        return None;
    };
    let LiteralValue::Int(count) = literal(count)? else {
        return None;
    };
    match (op, count) {
        (Equal | LessEqual, 0) | (Less, 1) => {
            Some("`size()` compared with zero: write `is_empty()`")
        }
        (NotEqual | Greater, 0) | (GreaterEqual, 1) => {
            Some("`size()` compared with zero: write `not ... is_empty()`")
        }
        _ => None,
    }
}

/// `x.size()` with no argument.
fn is_size(e: &Expr) -> bool {
    let Expr::Call(call) = e else { return false };
    let Some(Expr::Attribute(method)) = call.callee() else {
        return false;
    };
    method.name().is_some_and(|n| n.text() == "size") && call.arguments().next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    fn is_reported(expression: &str) -> bool {
        !findings(&RULE, &format!("func f():\n\tvar _a = {expression}\n")).is_empty()
    }

    #[test]
    fn reports() {
        let faulty = [
            "l.size() == 0",
            "l.size() <= 0",
            "l.size() < 1",
            "l.size() != 0",
            "l.size() > 0",
            "l.size() >= 1",
            "0 == l.size()",
            "0 < l.size()",
            "1 > l.size()",
            "1 <= l.size()",
            "(a.b.size()) == (0)",
        ];
        for expression in faulty {
            assert!(is_reported(expression), "{expression}");
        }
    }

    #[test]
    fn stays_quiet_on_project_homonym() {
        let files = [
            ("a.gd", "func size():\n\treturn 0\n"),
            ("b.gd", "func f():\n\tvar _a = o.size() == 0\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }

    #[test]
    fn stays_quiet() {
        let clean = [
            "l.size() == 1",
            "l.size() > 1",
            "l.size() <= 1",
            "0 > l.size()",
            "a.size() + b.size() > 0",
            "box.size.x > 0",
            "box.size > 0",
            "size() == 0",
            "l.size(1) == 0",
            "l.size() == n",
            "l.length() == 0",
        ];
        for expression in clean {
            assert!(!is_reported(expression), "{expression}");
        }
    }
}

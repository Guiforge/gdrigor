//! `x.size() == 0` reads better as `x.is_empty()`.

use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr, UnaryOp};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, literal, strip_parens};
use crate::rules::{Edit, Finding, Rule, keep, report_fix};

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
        let Some((negated, receiver)) = judge(&comparison) else {
            continue;
        };
        let message = if negated {
            "`size()` compared with zero: write `not ... is_empty()`"
        } else {
            "`size()` compared with zero: write `is_empty()`"
        };
        // shortcut: no type inference, so a `size()` from outside the project, as on
        // `PackedDataContainer`, is taken for the one of `Array`.
        let fix = fix(comparison.syntax(), &receiver, negated);
        report_fix(findings, comparison.syntax(), message, fix);
    }
}

fn fix(comparison: &SyntaxNode, receiver: &Expr, negated: bool) -> Vec<Edit> {
    let receiver = receiver.syntax();
    if !negated {
        return keep(comparison, receiver, "", ".is_empty()");
    }
    // `not` binds looser than almost everything: `not a == b` is `not (a == b)`.
    match comparison.parent().and_then(Expr::cast) {
        Some(Expr::Unary(not)) if not.op() == Some(UnaryOp::Not) => {
            keep(not.syntax(), receiver, "", ".is_empty()")
        }
        Some(Expr::Binary(b)) if !matches!(b.op(), Some(BinaryOp::And | BinaryOp::Or)) => {
            keep(comparison, receiver, "(not ", ".is_empty())")
        }
        Some(Expr::Unary(_) | Expr::Cast(_) | Expr::TypeTest(_)) => {
            keep(comparison, receiver, "(not ", ".is_empty())")
        }
        _ => keep(comparison, receiver, "not ", ".is_empty()"),
    }
}

/// Whether the fix is `not x.is_empty()`, and the `x`.
fn judge(comparison: &BinaryExpr) -> Option<(bool, Expr)> {
    use BinaryOp::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
    let left = strip_parens(comparison.lhs()?);
    let right = strip_parens(comparison.rhs()?);
    let mut op = comparison.op()?;
    let (receiver, count) = if let Some(receiver) = sized(&left) {
        (receiver, right)
    } else {
        let receiver = sized(&right)?;
        // Judge `0 < a.size()` like `a.size() > 0`.
        op = match op {
            Less => Greater,
            LessEqual => GreaterEqual,
            Greater => Less,
            GreaterEqual => LessEqual,
            other => other,
        };
        (receiver, left)
    };
    let LiteralValue::Int(count) = literal(count)? else {
        return None;
    };
    match (op, count) {
        (Equal | LessEqual, 0) | (Less, 1) => Some((false, receiver)),
        (NotEqual | Greater, 0) | (GreaterEqual, 1) => Some((true, receiver)),
        _ => None,
    }
}

/// The `x` of `x.size()` with no argument.
fn sized(e: &Expr) -> Option<Expr> {
    let Expr::Call(call) = e else { return None };
    let Some(Expr::Attribute(method)) = call.callee() else {
        return None;
    };
    let is_size = method.name()?.text() == "size" && call.arguments().next().is_none();
    method.base().filter(|_| is_size)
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

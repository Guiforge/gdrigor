//! `x.size() == 0` reads better as `x.is_empty()`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, start, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "size-zero",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for comparison in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        let Some(message) = message(&comparison) else {
            continue;
        };
        findings.push(Finding {
            offset: start(comparison.syntax()),
            message: message.to_string(),
        });
    }
}

fn message(comparison: &BinaryExpr) -> Option<&'static str> {
    use BinaryOp::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
    let left = strip_parens(comparison.lhs()?);
    let right = strip_parens(comparison.rhs()?);
    let mut op = comparison.op()?;
    let count = if is_size(&left) {
        int_literal(&right)?
    } else if is_size(&right) {
        // Judge `0 < a.size()` like `a.size() > 0`.
        op = match op {
            Less => Greater,
            LessEqual => GreaterEqual,
            Greater => Less,
            GreaterEqual => LessEqual,
            other => other,
        };
        int_literal(&left)?
    } else {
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

fn int_literal(e: &Expr) -> Option<i64> {
    match e {
        Expr::Literal(l) => match l.value()? {
            LiteralValue::Int(n) => Some(n),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    fn lines(expressions: &[&str]) -> usize {
        let body: String = expressions
            .iter()
            .map(|e| format!("\tvar _a = {e}\n"))
            .collect();
        findings(&RULE, &format!("func f():\n{body}")).len()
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
        assert_eq!(lines(&faulty), faulty.len());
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
        assert_eq!(lines(&clean), 0);
    }
}

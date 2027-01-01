//! The same code on both sides of a comparison always gives the same answer.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp};

use crate::context::{Context, same_code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "comparison-with-itself",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    use BinaryOp::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
    for comparison in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        if !matches!(
            comparison.op(),
            Some(Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual)
        ) {
            continue;
        }
        let (Some(left), Some(right)) = (comparison.lhs(), comparison.rhs()) else {
            continue;
        };
        // Two identical calls can return two different values.
        let may_change = left
            .syntax()
            .descendants()
            .any(|n| matches!(n.kind(), SyntaxKind::CALL | SyntaxKind::AWAIT_EXPR));
        if !may_change && same_code(left.syntax(), right.syntax()) {
            findings.push(Finding {
                offset: start(comparison.syntax()),
                message: "value compared with itself: fix one side (to test for `NAN`, write `is_nan(x)`)".to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f(x, a):\n\tvar _a = x == x\n\tvar _b = a.b[0] != a.b[0]\n\tvar _c = x+1 < x + 1\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(x, y):\n\tvar _a = x == y\n\tvar _b = x + x\n\tvar _c = g() == g()\n\tvar _d = x.h() > x.h()\n\tvar _e = await x == await x\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

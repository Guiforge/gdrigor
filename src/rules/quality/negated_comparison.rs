//! `not (a == b)` reads better as `a != b`. `<` and `>` are left alone: with `NAN`, the opposite
//! comparison is not the negation.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryOp, Expr, UnaryExpr, UnaryOp};

use crate::context::{Context, start, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "negated-comparison",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for negation in cx.nodes::<UnaryExpr>(SyntaxKind::UNARY_EXPR) {
        if negation.op() != Some(UnaryOp::Not) {
            continue;
        }
        let Some(Expr::Binary(comparison)) = negation.operand().map(strip_parens) else {
            continue;
        };
        let opposite = match comparison.op() {
            Some(BinaryOp::Equal) => "!=",
            Some(BinaryOp::NotEqual) => "==",
            _ => continue,
        };
        findings.push(Finding {
            offset: start(negation.syntax()),
            message: format!("negated comparison: write `{opposite}` instead"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = not (a == b)\n\tvar _b = not a != b\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = not (a < b)\n\tvar _b = not (a == b and c)\n\
                      \tvar _c = (not a) == b\n\tvar _d = a != b\n\
                      \tvar _e = -(a == b)\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

//! `NAN` equals nothing, not even itself.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};

use crate::context::{Context, start, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "nan-comparison",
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
        let nan_sides = [comparison.lhs(), comparison.rhs()]
            .into_iter()
            .flatten()
            .map(strip_parens)
            .filter(|e| matches!(e, Expr::Name(n) if n.name().is_some_and(|token| token.text() == "NAN")))
            .count();
        // `NAN == NAN` belongs to `comparison-with-itself`.
        if nan_sides == 1 {
            findings.push(Finding {
                offset: start(comparison.syntax()),
                message: "comparison with `NAN` always gives the same result: write `is_nan(x)`"
                    .to_string(),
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
        let source = "func f():\n\tvar _a = x == NAN\n\tvar _b = (NAN) != x\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = is_nan(x)\n\tx = NAN\n\tvar _b = x == INF\n\
                      \tvar _c = x + NAN\n";
        assert!(findings(&RULE, source).is_empty());
    }

    #[test]
    fn stays_quiet_with_nan_on_both_sides() {
        assert!(findings(&RULE, "func f():\n\tvar _a = NAN == NAN\n").is_empty());
    }
}

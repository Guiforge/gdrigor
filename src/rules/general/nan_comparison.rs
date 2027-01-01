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
            let not = if comparison.op() == Some(NotEqual) {
                "not "
            } else {
                ""
            };
            findings.push(Finding {
                offset: start(comparison.syntax()),
                message: format!(
                    "comparison with `NAN` always gives the same result: write `{not}is_nan(x)`"
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = x == NAN\n\tvar _b = (NAN) != x\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
        let advice = messages(&RULE, source);
        assert!(!advice[0].contains("`not "), "{advice:?}");
        assert!(advice[1].contains("`not is_nan(x)`"), "{advice:?}");
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = is_nan(x)\n\tx = NAN\n\tvar _b = x == INF\n\
                      \tvar _c = x + NAN\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn stays_quiet_with_nan_on_both_sides() {
        assert_eq!(findings(&RULE, "func f():\n\tvar _a = NAN == NAN\n"), []);
    }
}

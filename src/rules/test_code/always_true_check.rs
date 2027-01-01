//! A check that cannot fail checks nothing.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryOp, Expr};
use gdsyntax::literal::LiteralValue;

use super::checks;
use crate::context::{Context, same_code, start, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "always-true-check",
    skip_tests: false,
    check,
};

fn is_always_true(condition: &Expr) -> bool {
    match condition {
        Expr::Literal(l) => matches!(l.value(), Some(LiteralValue::Bool(true))),
        Expr::Binary(b) => {
            let accepts_equal = matches!(
                b.op(),
                Some(BinaryOp::Equal | BinaryOp::LessEqual | BinaryOp::GreaterEqual)
            );
            // Two identical calls can return two things: `f(1) == f(1)` tests repeatability.
            let has_call = b
                .syntax()
                .descendants()
                .any(|n| n.kind() == SyntaxKind::CALL);
            accepts_equal
                && !has_call
                && matches!((b.lhs(), b.rhs()), (Some(left), Some(right))
                    if same_code(left.syntax(), right.syntax()))
        }
        _ => false,
    }
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in checks(cx) {
        let Some(condition) = call.arguments().next().map(strip_parens) else {
            continue;
        };
        if is_always_true(&condition) {
            findings.push(Finding {
                offset: start(condition.syntax()),
                message: "check that is always true: check something observable, or remove it"
                    .to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports_only_in_tests() {
        let source = "func f(a):\n\tChecks.check(true, \"a\")\n\tcheck((a.x == a.x), \"b\")\n\
                      \tvar c := Checks.check\n\tc.call(a >= a, \"c\")\n\
                      \tcheck(false, \"d\")\n\tcheck(a != a, \"e\")\n\tcheck(f(1) == f(1), \"f\")\n\
                      \tcheck(a.x == a.y, \"g\")\n\tother.call(true, \"h\")\n";
        assert_eq!(
            project_findings(&RULE, &[("test_a.gd", source)]),
            [2, 3, 5].map(|line| ("test_a.gd".to_string(), line))
        );
        assert_eq!(findings(&RULE, source), [0; 0]);
    }
}

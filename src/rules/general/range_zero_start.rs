//! `range(0, n)` is just `range(n)`.

use std::collections::HashSet;

use gdsyntax::ast::{self, AstNode, CallExpr, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, enclosing_function};
use crate::rules::{Edit, Finding, Rule, report_fix};

pub const RULE: Rule = Rule {
    name: "range-zero-start",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Two arguments: does the first one say zero?
    let starts_at_zero = |call: &CallExpr| {
        let arguments: Vec<Expr> = call.arguments().collect();
        let [first, _] = arguments.as_slice() else {
            return None;
        };
        Some(matches!(first, Expr::Literal(l) if l.value() == Some(LiteralValue::Int(0))))
    };
    let calls = || {
        cx.calls(&["range"])
            .filter(|c| matches!(c.callee(), Some(Expr::Name(_))))
    };
    // `range(0, a)` then `range(a, b)`: the zero lines up with the other start.
    let lined_up: HashSet<_> = calls()
        .filter(|c| starts_at_zero(c) == Some(false))
        .map(|c| enclosing_function(c.syntax()))
        .collect();
    for call in calls() {
        if starts_at_zero(&call) == Some(true)
            && !lined_up.contains(&enclosing_function(call.syntax()))
        {
            report_fix(
                findings,
                call.syntax(),
                "`range(0, n)` starts at zero anyway: write `range(n)`",
                // A `range` of the project is another function.
                if cx.project.declares_function("range") {
                    Vec::new()
                } else {
                    drop_first(&call)
                },
            );
        }
    }
}

/// Removes the first argument, and what separates it from the second.
fn drop_first(call: &CallExpr) -> Vec<Edit> {
    let mut ranges = call.arguments().map(|a| ast::code_range(a.syntax()));
    match (ranges.next(), ranges.next()) {
        (Some(Some(first)), Some(Some(second))) => {
            vec![Edit::new(first.start().into()..second.start().into(), "")]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tfor i in range(0, n):\n\t\tpass\n";
        assert_eq!(findings(&RULE, source), [2]);
        let source = "func f():\n\treturn range(0, n)\nfunc g():\n\treturn range(1, n)\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    #[test]
    fn stays_quiet() {
        let source =
            "func f():\n\tvar _a = [range(n), range(1, n), range(0, n, 2), m.range(0, n)]\n";
        assert_eq!(findings(&RULE, source), []);
        // The zero lines up with the start of the other one.
        let source = "func f():\n\tvar _a = [range(0, n), range(n, m)]\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

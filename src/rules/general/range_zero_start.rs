//! `range(0, n)` is just `range(n)`.

use gdsyntax::ast::{AstNode, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "range-zero-start",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["range"]) {
        if !matches!(call.callee(), Some(Expr::Name(_))) {
            continue;
        }
        let arguments: Vec<Expr> = call.arguments().collect();
        if let [Expr::Literal(first), _] = arguments.as_slice()
            && first.value() == Some(LiteralValue::Int(0))
        {
            findings.push(Finding {
                offset: start(call.syntax()),
                message: "`range(0, n)` starts at zero anyway: write `range(n)`".to_string(),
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
        let source = "func f():\n\tfor i in range(0, n):\n\t\tpass\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    #[test]
    fn stays_quiet() {
        let source =
            "func f():\n\tvar _a = [range(n), range(1, n), range(0, n, 2), m.range(0, n)]\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

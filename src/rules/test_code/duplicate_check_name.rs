//! Two checks with the same name: when one fails, the log does not say which.

use std::collections::HashMap;

use gdsyntax::ast::{AstNode, Expr};
use gdsyntax::literal::LiteralValue;

use super::checks;
use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "duplicate-check-name",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let mut first_uses: HashMap<String, usize> = HashMap::new();
    for call in checks(cx) {
        let Some(Expr::Literal(literal)) = call.arguments().nth(1) else {
            continue;
        };
        let Some(LiteralValue::String(name)) = literal.value() else {
            continue;
        };
        let offset = start(literal.syntax());
        let first = *first_uses.entry(name).or_insert(offset);
        if first != offset {
            findings.push(Finding {
                offset,
                message: format!(
                    "check name already used on line {}: give it another name",
                    cx.tree.position(first).line
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    #[test]
    fn reports() {
        let source = "func f(a):\n\tcheck(a, \"one\")\n\tcheck(a, \"two\")\n\tChecks.check(a, \"one\")\n\
                      \tcheck(a, \"%d\" % a)\n\tcheck(a, \"%d\" % a)\n";
        assert_eq!(
            project_findings(
                &RULE,
                &[
                    ("test_a.gd", source),
                    ("test_b.gd", "func g(a):\n\tcheck(a, \"one\")\n")
                ]
            ),
            [("test_a.gd".to_string(), 4)]
        );
    }
}

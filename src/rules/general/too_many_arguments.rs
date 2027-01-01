//! Past six parameters, a call can no longer be read.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Func};

use crate::context::{Context, func_offset};
use crate::rules::unused::VIRTUAL_METHODS;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "too-many-arguments",
    skip_tests: false,
    check,
};

const MAXIMUM: usize = 6;

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        // The engine imposes the signature of a virtual method.
        let name = function.name();
        if name.is_some_and(|n| VIRTUAL_METHODS.lines().any(|v| v == n.text())) {
            continue;
        }
        let count = function.params().map_or(0, |p| p.params().count());
        if count > MAXIMUM {
            findings.push(Finding {
                offset: func_offset(function.syntax()),
                message: format!(
                    "{count} parameters (at most {MAXIMUM}): group those that belong together in a small class"
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    fn source(count: usize) -> String {
        let params: Vec<String> = (0..count).map(|i| format!("p{i}")).collect();
        format!("func f({}):\n\tpass\n", params.join(", "))
    }

    #[test]
    fn reports() {
        assert_eq!(findings(&RULE, &source(7)), [1]);
        let annotated = format!("@warning_ignore(\"x\")\n{}", source(7));
        assert_eq!(findings(&RULE, &annotated), [2]);
    }

    #[test]
    fn stays_quiet() {
        assert_eq!(findings(&RULE, &source(6)), []);
        for name in ["_log_error", "_parse_property"] {
            let imposed = source(8).replace("func f", &format!("func {name}"));
            assert_eq!(findings(&RULE, &imposed), [], "{name}");
        }
    }
}

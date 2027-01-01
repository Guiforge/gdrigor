//! Past six parameters, a call can no longer be read.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Func};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "too-many-arguments",
    skip_tests: false,
    check,
};

const MAXIMUM: usize = 6;

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        let count = function.params().map_or(0, |p| p.params().count());
        if count > MAXIMUM {
            findings.push(Finding {
                // The `func` line, below the annotations, so that an ignore comment fits there.
                offset: function.func_token().map_or_else(
                    || start(function.syntax()),
                    |token| token.text_range().start().into(),
                ),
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
        assert!(findings(&RULE, &source(6)).is_empty());
    }
}

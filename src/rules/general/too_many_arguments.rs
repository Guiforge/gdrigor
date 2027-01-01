//! Past six parameters, a call can no longer be read.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Func};

use super::has_imposed_signature;
use crate::context::{Context, func_offset};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "too-many-arguments",
    skip_tests: false,
    check,
};

const MAXIMUM: usize = 6;

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        // Filling the fields of a class is the whole job of a constructor.
        let constructor = function.name().is_some_and(|n| n.text() == "_init");
        if constructor || has_imposed_signature(&function) {
            continue;
        }
        // A call may leave out those with a default value.
        let count = function.params().map_or(0, |p| {
            p.params().filter(|p| p.default_value().is_none()).count()
        });
        if count > MAXIMUM {
            findings.push(Finding {
                offset: func_offset(function.syntax()),
                message: format!(
                    "{count} required parameters (at most {MAXIMUM}): group those that belong together in a small class"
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
        let with_default = source(7).replace("p6", "p6 := true");
        assert_eq!(findings(&RULE, &with_default), []);
        for name in ["_init", "_log_error", "_parse_property"] {
            let imposed = source(8).replace("func f", &format!("func {name}"));
            assert_eq!(findings(&RULE, &imposed), [], "{name}");
        }
    }
}

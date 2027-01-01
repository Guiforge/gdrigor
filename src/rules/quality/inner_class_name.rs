//! Inner classes follow the same `PascalCase` as `class_name`, which `class-name` alone checks.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::Class;

use crate::context::Context;
use crate::rules::naming::pascal;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "inner-class-name",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for class in cx.nodes::<Class>(SyntaxKind::CLASS) {
        if let Some(name) = class.name()
            && !pascal(name.text().trim_start_matches('_'))
        {
            findings.push(Finding {
                fix: Vec::new(),
                offset: name.text_range().start().into(),
                message: format!("inner class `{}`: rename it in PascalCase", name.text()),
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
        let source = "class my_city:\n\tpass\nclass Big_City:\n\tpass\n";
        assert_eq!(findings(&RULE, source), [1, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "class City:\n\tpass\nclass _State2:\n\tpass\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

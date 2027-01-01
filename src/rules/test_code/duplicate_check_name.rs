//! Two checks with the same name: when one fails, the log does not say which.

use std::collections::HashMap;

use super::checks;
use crate::context::{Context, start, string_value};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "duplicate-check-name",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let mut first_uses: HashMap<String, usize> = HashMap::new();
    for call in checks(cx) {
        let Some(argument) = call.arguments().nth(1) else {
            continue;
        };
        let offset = start(argument.syntax());
        let Some(name) = string_value(argument) else {
            continue;
        };
        let first = *first_uses.entry(name).or_insert(offset);
        if first != offset {
            findings.push(Finding {
                fix: Vec::new(),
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
        let source =
            "func f(a):\n\tcheck(a, \"one\")\n\tcheck(a, \"two\")\n\tChecks.check(a, \"one\")\n";
        let found = project_findings(&RULE, &[("test_a.gd", source)]);
        assert_eq!(found, [("test_a.gd".to_string(), 4)]);
    }

    #[test]
    fn stays_quiet() {
        // Computed names, a check without a name, another function, another file, the game.
        let source = "func f(a):\n\tcheck(a, \"one\")\n\tcheck(a, \"%d\" % a)\n\tcheck(a, \"%d\" % a)\n\
                      \tcheck(a)\n\tcheck(a)\n\tg(a, \"one\")\n";
        let other = "func g(a):\n\tcheck(a, \"one\")\n";
        let game = "func g(a):\n\tcheck(a, \"one\")\n\tcheck(a, \"one\")\n";
        let files = [("test_a.gd", source), ("test_b.gd", other), ("a.gd", game)];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

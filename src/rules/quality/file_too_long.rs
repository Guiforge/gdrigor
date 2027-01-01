//! A very long script mixes several topics, and nobody finds their way in it.

use crate::context::Context;
use crate::rules::{Finding, Rule};
use crate::suppression::is_ignore_line;

pub const RULE: Rule = Rule {
    name: "file-too-long",
    skip_tests: false,
    check,
};

pub const MAXIMUM: usize = 1000;

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let count = cx
        .tree
        .source()
        .lines()
        .filter(|l| !is_ignore_line(l))
        .count();
    let max = cx.project.settings.limit(RULE.name);
    if count > max {
        findings.push(Finding {
            fix: Vec::new(),
            offset: 0,
            message: format!(
                "file of {count} lines (at most {max}): move one topic to another script"
            ),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        assert_eq!(findings(&RULE, &"var a\n".repeat(1001)), [1]);
    }

    #[test]
    fn stays_quiet() {
        assert_eq!(findings(&RULE, &"var a\n".repeat(1000)), []);
        let suppression = "# gdrigor: ignore=size-zero (test)\n";
        assert_eq!(findings(&RULE, &("var a\n".repeat(1000) + suppression)), []);
    }
}

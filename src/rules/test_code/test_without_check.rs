//! A test step that checks nothing always passes.

use crate::context::Context;
use crate::project::Kind;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "test-without-check",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let Some(unchecked) = super::reachability(cx).and_then(|r| r.unchecked.get(cx.file)) else {
        return;
    };
    for d in cx.declarations() {
        if d.kind == Kind::Function && unchecked.contains(&d.name) {
            findings.push(Finding {
                fix: Vec::new(),
                offset: d.offset,
                message: format!(
                    "test step `{}` checks nothing: call the check function",
                    d.name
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
        // A check counts when it is direct, behind a call, behind an alias or in another script;
        // the local `other` is not a step.
        let source = "static func run(m):\n\tvar other := 0\n\tfor test: Callable in [other, empty, direct, far, alias, TestB.elsewhere]:\n\t\ttest.call(m)\n\
                      static func empty(m):\n\tother(m)\n\
                      static func direct(m):\n\tChecks.check(m, \"a\")\n\
                      static func far(m):\n\thelp(m)\n\
                      static func alias(m):\n\tvar c := Checks.check\n\tc.call(m, \"b\")\n\
                      static func help(m):\n\tdirect(m)\n\
                      static func other(m):\n\tempty(m)\n";
        let b = "class_name TestB\nstatic func elsewhere(m):\n\tChecks.check(m, \"c\")\n";
        let main = "func empty():\n\tpass\n";
        assert_eq!(
            project_findings(
                &RULE,
                &[("test_a.gd", source), ("test_b.gd", b), ("a.gd", main)]
            ),
            [("test_a.gd".to_string(), 5)]
        );
    }

    #[test]
    fn stays_quiet() {
        let shared_alias = "var c := Checks.check\nvar l: Array[Callable] = [empty]\n\
                            func empty():\n\tc.call(true, \"a\")\n";
        assert_eq!(project_findings(&RULE, &[("test_c.gd", shared_alias)]), []);
    }
}

//! Game code that only tests or tools call: the player never runs it.

use super::unused_by_game;
use crate::context::Context;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "only-used-by-tests",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for (d, mentions) in unused_by_game(cx, |_| true) {
        if mentions.test_code > 0 {
            findings.push(Finding {
                offset: d.offset,
                message: format!(
                    "`{}` is only used by tests or tools: move it there, or remove both",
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
        let game = "const C := 1\nvar v\n\nfunc f():\n\tpass\n\nfunc g():\n\tpass\n\nfunc _process(_d):\n\tpass\n";
        let test = "func h():\n\tm.f(m.C, m.v)\n\tm.g()\n\tm._process(1)\n";
        let other = "func _ready():\n\tm.g()\n";
        let found = project_findings(
            &RULE,
            &[("a.gd", game), ("b.gd", other), ("test_a.gd", test)],
        );
        assert_eq!(found, [1, 2, 4].map(|l| ("a.gd".to_string(), l)));
    }

    #[test]
    fn stays_quiet() {
        // One word in a game string or a scene is enough to cast doubt.
        let game = "func f():\n\tpass\n";
        let test = "func h():\n\tm.f()\n";
        for (path, text) in [("b.gd", "var x := \"f\"\n"), ("b.tscn", "method=\"f\"\n")] {
            let files = [("a.gd", game), ("test_a.gd", test), (path, text)];
            assert_eq!(project_findings(&RULE, &files), []);
        }
    }
}

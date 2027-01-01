//! A test function that other tests name, but that no chain of calls reaches: it never fails.

use crate::context::Context;
use crate::project::Kind;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "test-never-run",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let Some(reachability) = super::reachability(cx) else {
        return;
    };
    let reached = reachability.reached.get(cx.file);
    for d in cx.declarations() {
        let mentions = cx.project.mentions(&d.name);
        // `unused-function` already reports a name that nobody writes.
        if d.kind == Kind::Function
            && mentions.code + mentions.test_code > 0
            && !reached.is_some_and(|names| names.contains(&d.name))
        {
            findings.push(Finding {
                fix: Vec::new(),
                offset: d.offset,
                message: format!(
                    "no test that runs calls `{}`: add it to the tests, or remove it",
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
        let main = "func _ready():\n\tChecks.run()\n";
        let checks = "class_name Checks\nstatic var steps: Array[Callable] = [TestA.run]\n\
                      static func run():\n\tfor s in steps:\n\t\ts.call()\n";
        // `island` and `other` only call each other.
        let a = "class_name TestA\nstatic func run(o):\n\thelp(o.run())\nstatic func help():\n\tpass\n\
                 static func island():\n\tother()\nstatic func other():\n\tisland()\n";
        let forgotten = "class_name TestB\nstatic func run():\n\tpass\n\
                         static func _init():\n\tpass\nstatic func by_text():\n\tpass\n";
        // A namesake outside tests, called through its class or written in a text, does not keep
        // a test alive.
        let namesake = "class_name Magic\nstatic func run():\n\tpass\nfunc g(o):\n\tMagic.run()\n\
                        \to.run()\n\to.say(\"run\")\n";
        let calls = "func h():\n\tMagic.run()\n\to.call(\"by_text\")\n";
        let files = [
            ("main.gd", main),
            ("test_checks.gd", checks),
            ("test_a.gd", a),
            ("test_b.gd", forgotten),
            ("magic.gd", namesake),
            ("test_c.gd", calls),
        ];
        assert_eq!(
            project_findings(&RULE, &files),
            [("test_a.gd", 6), ("test_a.gd", 8), ("test_b.gd", 2)]
                .map(|(file, line)| (file.to_string(), line))
        );
    }

    #[test]
    fn stays_quiet() {
        let running = "func _ready():\n\trun()\nfunc run():\n\thelp()\nfunc help():\n\tpass\n";
        // `unused-function` reports a name that nobody writes.
        let unused = "func alone():\n\tpass\n";
        // Outside tests.
        let game = "func f():\n\tg()\nfunc g():\n\tf()\n";
        let files = [
            ("test_a.gd", running),
            ("test_b.gd", unused),
            ("a.gd", game),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

//! Game code that only tests or tools call: the player never runs it.

use super::{is_script_class, unused_by_game, unused_script};
use crate::context::Context;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "only-used-by-tests",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Test material: there to be used by tests only.
    let mut folders = cx.file.split('/').rev().skip(1);
    if folders.any(|f| ["mock", "mocks", "fixtures"].contains(&f)) {
        return;
    }
    for (d, mentions) in unused_by_game(cx, |_| true) {
        // A script loaded by its path is used, even if nobody writes its `class_name`. Asked last:
        // it may read every other file of the project.
        let is_loaded = || is_script_class(cx, d) && unused_script::is_referenced(cx);
        if mentions.test_code > 0 && !is_base_of_tests(cx) && !is_loaded() {
            findings.push(Finding {
                fix: Vec::new(),
                offset: d.offset,
                message: format!(
                    "`{}` is only used by tests or tools: move it there, or remove both",
                    d.name
                ),
            });
        }
    }
}

/// Tests extend this script and the game does not: it is test code, wherever it is.
fn is_base_of_tests(cx: &Context) -> bool {
    let class_name = cx.tree.file().class_name().and_then(|c| c.name());
    let file = cx.file.rsplit('/').next();
    let extends_this = |parent: &str| {
        class_name.as_ref().is_some_and(|c| c.text() == parent) || parent.rsplit('/').next() == file
    };
    let scripts = cx.project.scripts.iter();
    let mut children = scripts
        .filter(|s| s.extends.as_deref().is_some_and(extends_this))
        .peekable();
    children.peek().is_some() && children.all(|s| s.is_test)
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

    /// The base class of the tests is already test code.
    #[test]
    fn base_of_tests() {
        let base = "class_name Base\nfunc helper():\n\tpass\n";
        for parent in ["Base", "\"res://base.gd\""] {
            let test = format!("extends {parent}\nfunc _ready():\n\thelper()\n");
            let files = [("base.gd", base), ("test_a.gd", &test)];
            assert_eq!(project_findings(&RULE, &files), [], "{parent}");
            // The game extends it too.
            let game = format!("extends {parent}\n");
            let files = [files[0], files[1], ("game.gd", &game)];
            let helper = ("base.gd".to_string(), 2);
            assert_eq!(project_findings(&RULE, &files), [helper], "{parent}");
        }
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
    #[test]
    fn stays_quiet_in_test_material() {
        let test = "func h():\n\tm.f()\n";
        let lines = |path: &str| {
            let files = [(path, "func f():\n\tpass\n"), ("test_a.gd", test)];
            project_findings(&RULE, &files).len()
        };
        for path in ["mock/a.gd", "x/mocks/a.gd", "x/fixtures/a.gd"] {
            assert_eq!(lines(path), 0, "{path}");
        }
        for path in ["mockery/a.gd", "x/mock.gd"] {
            assert_eq!(lines(path), 1, "{path}");
        }
    }
}

//! Game code that only tests or tools call: the player never runs it.

use std::collections::{HashMap, HashSet};

use super::{is_script_class, unused_by_game, unused_script};
use crate::context::Context;
use crate::project::Project;
use crate::rules::{Finding, Rule, engine};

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
    let script = cx.project.script(cx.file);
    if script.is_some_and(|s| engine::is_suite(cx.project, s)) {
        return;
    }
    let is_base_of_tests = || {
        let project = cx.project;
        let bases = project.test_bases.get_or_init(|| test_bases(project));
        bases.contains(cx.file)
    };
    for (d, mentions) in unused_by_game(cx, |_| true) {
        // `reset_for_tests` says what it is for.
        let for_tests = ["_for_test", "_for_tests", "_for_testing"];
        if for_tests.iter().any(|end| d.name.ends_with(end)) {
            continue;
        }
        // A script loaded by its path is used, even if nobody writes its `class_name`. Asked last:
        // it may read every other file of the project.
        let is_loaded = || is_script_class(cx, d) && unused_script::is_referenced(cx);
        if mentions.test_code > 0 && !is_base_of_tests() && !is_loaded() {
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

/// Tests extend these scripts, directly or not, and the game does not: they are test code,
/// wherever they are. Computed once: it walks the ancestors of every script.
fn test_bases(project: &Project) -> HashSet<String> {
    let chains: Vec<_> = project
        .scripts
        .iter()
        .map(|s| (s, engine::lineage(project, s).0))
        .collect();
    let parents: HashSet<&str> = chains
        .iter()
        .filter_map(|(_, chain)| Some(chain.get(1)?.path.as_str()))
        .collect();
    let mut bases: HashMap<&str, bool> = HashMap::new();
    for (child, chain) in &chains {
        // A child that has its own children is their base, not a user.
        let is_test = child.is_test || parents.contains(child.path.as_str());
        for base in chain.iter().skip(1) {
            *bases.entry(&base.path).or_insert(true) &= is_test;
        }
    }
    bases
        .into_iter()
        .filter(|&(_, only_tests)| only_tests)
        .map(|(path, _)| path.to_string())
        .collect()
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

    #[test]
    fn stays_quiet_on_test_benches() {
        let files = [
            ("bench.gd", "class_name Bench\nfunc helper():\n\tpass\n"),
            ("mid.gd", "class_name Mid\nextends Bench\n"),
            ("test_a.gd", "extends Mid\nfunc test_a():\n\thelper()\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
        let files = [
            (
                "game.gd",
                "func reset_for_tests():\n\tpass\nfunc fill_for_testing():\n\tpass\nfunc reset_all():\n\tpass\n",
            ),
            (
                "test_a.gd",
                "func test_a(g):\n\tg.reset_for_tests()\n\tg.fill_for_testing()\n\tg.reset_all()\n",
            ),
        ];
        assert_eq!(
            project_findings(&RULE, &files),
            [("game.gd".to_string(), 5)]
        );
    }
}

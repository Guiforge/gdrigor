//! `RULES.md` follows the code: one `### name` heading and one line in the summary per rule, and
//! examples that tell the truth.

use super::{Diagnostic, INVALID_IGNORE, OPT_IN, STRICT, UNUSED_IGNORE, all, names};
use crate::show_settings::OLDEST_GODOT;
use crate::testing::run;

const DOC: &str = include_str!("../../RULES.md");
const README: &str = include_str!("../../README.md");

#[test]
fn the_readme_counts_the_rules() {
    let count = names().count();
    for written in [format!("[All {count} rules]"), format!("| {count} |")] {
        assert!(README.contains(&written), "README.md: no `{written}`");
    }
}

fn sorted<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut names: Vec<_> = names.collect();
    names.sort_unstable();
    names
}

#[test]
fn every_rule_has_a_heading_and_a_summary_line() {
    let rules = sorted(names().chain([INVALID_IGNORE, UNUSED_IGNORE]));
    let headings = sorted(DOC.lines().filter_map(|l| l.strip_prefix("### ")));
    assert_eq!(
        headings, rules,
        "left: the headings of RULES.md, right: the rules"
    );
    let summary = sorted(DOC.lines().filter_map(|l| {
        let (name, link) = l.strip_prefix("| [")?.split_once("](#")?;
        link.starts_with(name).then_some(name)
    }));
    assert_eq!(
        summary, rules,
        "left: the summary of RULES.md, right: the rules"
    );
}

#[test]
fn the_documentation_marks_the_rules_that_are_off() {
    let marked = |mark: &str| {
        let sections = DOC.split("\n### ").skip(1);
        sorted(sections.filter_map(|section| {
            let (name, rest) = section.split_once('\n')?;
            rest.trim_start().starts_with(mark).then_some(name)
        }))
    };
    assert_eq!(marked("*Strict"), sorted(STRICT.iter().copied()));
    assert_eq!(marked("*Off by default"), sorted(OPT_IN.iter().copied()));
}

/// The rules reported, all active, on an example written in a real folder. The example is
/// `source.gd`; a `# file: name` line in the shared part starts another file.
fn play(rule: &str, kind: &str, shared: &str, example: &str, is_test: bool) -> Vec<Diagnostic> {
    let root =
        std::env::temp_dir().join(format!("gdrigor-doc-{}-{rule}-{kind}", std::process::id()));
    // ` test` after the fence: the rule only looks at test files.
    let source = if is_test {
        "test_source.gd"
    } else {
        "source.gd"
    };
    // `old`: the project asks for Godot 4.0.
    let project = if kind == "old" {
        "config/features=PackedStringArray(\"4.0\")\n"
    } else {
        ""
    };
    let mut files = vec![("project.godot", project.into()), (source, String::new())];
    for line in shared.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix("# file: ") {
            files.push((name.trim(), String::new()));
        } else {
            files.last_mut().unwrap().1.push_str(line);
        }
    }
    files[1].1.push_str(example);
    std::fs::create_dir_all(&root).unwrap();
    for (name, text) in &files {
        std::fs::write(root.join(name), text).unwrap();
        if (rule, kind) != ("missing-uid", "bad") {
            std::fs::write(root.join(format!("{name}.uid")), "").unwrap();
        }
    }
    let rules: Vec<_> = all().collect();
    let sources: Vec<_> = files.iter().map(|(n, t)| (*n, t.as_str())).collect();
    let (diagnostics, _) = run(&rules, &sources, &root);
    std::fs::remove_dir_all(&root).unwrap();
    diagnostics
}

#[test]
fn examples() {
    let mut mistakes = Vec::new();
    let mut silent_on_old = Vec::new();
    for section in DOC.split("\n### ").skip(1) {
        let name = section.lines().next().unwrap();
        let read = || {
            let (marker, code) = section.split_once("```gdscript")?.1.split_once('\n')?;
            let code = code.split_once("```")?.0;
            let (shared, rest) = code.split_once("# Bad\n")?;
            let (bad, good) = rest.split_once("# Good\n")?;
            Some((marker, shared, bad, good))
        };
        let Some((marker, shared, bad, good)) = read() else {
            mistakes.push(format!("{name}: no example with `# Bad` then `# Good`"));
            continue;
        };
        let is_test = marker == " test";
        // ` excerpt`: the full bad example would be too long, the test of the rule covers it.
        if marker != " excerpt" {
            let found = play(name, "bad", shared, bad, is_test);
            let mut found = found.iter().filter(|d| d.rule == name).peekable();
            if found.peek().is_none() {
                mistakes.push(format!("{name}: the bad example is not reported"));
            }
            if found.any(|d| !d.fix.is_empty()) != section.contains("*Fixed by `--fix`.*") {
                mistakes.push(format!("{name}: `Fixed by --fix` is wrong"));
            }
            let old = play(name, "old", shared, bad, is_test);
            if !old.iter().any(|d| d.rule == name) {
                silent_on_old.push(name);
            }
        }
        if play(name, "good", shared, good, is_test)
            .iter()
            .any(|d| d.rule == name)
        {
            mistakes.push(format!("{name}: the good example is reported"));
        }
    }
    assert!(mistakes.is_empty(), "{mistakes:#?}");
    let listed = OLDEST_GODOT.iter().map(|(rule, _)| *rule);
    assert_eq!(
        sorted(silent_on_old.into_iter()),
        sorted(listed),
        "left: the rules silent on Godot 4.0, right: `OLDEST_GODOT`"
    );
}

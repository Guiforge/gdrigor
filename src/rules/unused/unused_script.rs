//! A script that nothing refers to: not by its path, its `class_name` or its uid.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::context::Context;
use crate::project::Kind;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "unused-script",
    skip_tests: false,
    check,
};

/// Scripts of these types are run by hand or from the command line, nothing has to mention them.
const RUN_BY_HAND: [&str; 3] = ["SceneTree", "MainLoop", "EditorScript"];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let project = cx.project;
    let run_by_hand = cx.tree.source().lines().any(|l| {
        let mut words = l.split_whitespace().skip_while(|w| *w != "extends");
        words.next().is_some() && words.next().is_some_and(|w| RUN_BY_HAND.contains(&w))
    });
    let class_mentioned = cx.declarations().iter().any(|d| {
        let m = project.mentions(&d.name);
        d.kind == Kind::Class
            && d.parent.is_none()
            && m.game + m.tests + m.game_strings + m.test_strings + m.scenes > 0
    });
    // GUT and `GdUnit4` find their tests by file name.
    let test_suite = cx.is_test()
        && cx
            .declarations()
            .iter()
            .any(|d| d.name.starts_with("test_"));
    if run_by_hand || class_mentioned || test_suite {
        return;
    }
    if is_referenced(cx) {
        return;
    }
    findings.push(Finding {
        offset: cx.file_start(),
        message:
            "nothing refers to this script (path, `class_name`, uid): remove it and its `.uid`"
                .to_string(),
    });
}

/// Another script, a scene or a resource names this script by its path or its uid.
pub fn is_referenced(cx: &Context) -> bool {
    let project = cx.project;
    let name = cx.file.rsplit('/').next().unwrap_or(cx.file);
    let uid = fs::read_to_string(project.root.join(format!("{}.uid", cx.file)));
    let uid = uid.unwrap_or_default();
    let keys = [name, uid.trim()];
    let refers = |references: &HashSet<String>| keys.iter().any(|k| references.contains(*k));
    let mut others = project.scripts.iter().filter(|s| s.path != cx.file);
    refers(&project.scene_references) || others.any(|s| refers(&s.referenced))
}

/// The `.gd` file names and the `uid://` written in a text. Only the file name counts, not the
/// folder: a namesake is enough to cast doubt.
// shortcut: a computed path (`"res://x/%s.gd" % n`) is not seen, ignore the rule on that script.
pub fn referenced(text: &str) -> HashSet<String> {
    let separates = |c: char| c.is_whitespace() || "\"'`=,;()[]{}<>*".contains(c);
    text.split(separates)
        .filter_map(|word| {
            if word.starts_with("uid://") {
                return Some(word.to_string());
            }
            let word = word.trim_end_matches(['.', ':']);
            let name = word.rsplit(['/', ':']).next()?;
            let gd = Path::new(name).extension().is_some_and(|e| e == "gd");
            gd.then(|| name.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    const DEAD: (&str, &str) = ("view/dead.gd", "class_name Dead\n# dead.gd\nvar v: Dead\n");

    fn reported(files: &[(&str, &str)]) -> Vec<String> {
        let found = project_findings(&RULE, files);
        found.into_iter().map(|(f, _)| f).collect()
    }

    #[test]
    fn reports() {
        // A script mentioning itself does not count.
        assert_eq!(reported(&[DEAD]), [DEAD.0]);
    }

    #[test]
    fn stays_quiet() {
        let tool = ("o.gd", "@tool\nextends SceneTree\n");
        assert!(reported(&[tool]).is_empty());
        for (path, text) in [
            ("b.gd", "var x: Dead\n"),
            ("b.gd", "var x := preload(\"res://view/dead.gd\")\n"),
            ("b.gd", "extends \"dead.gd\"\n"),
            ("project.godot", "[autoload]\nM=\"*res://view/dead.gd\"\n"),
            ("b.tscn", "[ext_resource path=\"res://view/dead.gd\"]\n"),
            ("plugin.cfg", "script=\"dead.gd\"\n"),
        ] {
            let found = reported(&[DEAD, (path, text)]);
            assert!(!found.contains(&DEAD.0.to_string()), "{path} {text}");
        }
    }

    #[test]
    fn reads_file_names_and_uids() {
        let found = referenced("path=\"uid://abc\" x=res://a/b.gd. see c.gd: yes");
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort();
        assert_eq!(found, ["b.gd", "c.gd", "uid://abc"]);
    }
}

//! A script that no file of the project refers to: not by its path, its `class_name` or its uid.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Expr, Literal};

use super::is_script_class;
use crate::context::{Context, nodes, string_value};
use crate::index::Index;
use crate::project::{Project, Unread};
use crate::rules::{Finding, Rule, engine};

pub const RULE: Rule = Rule {
    name: "unused-script",
    skip_tests: false,
    check,
};

/// Scripts of these types are run by hand, from the command line or by a test tool that searches the
/// folders: nothing has to mention them.
const RUN_BY_HAND: [&str; 5] = [
    "SceneTree",
    "MainLoop",
    "EditorScript",
    "GdUnitTestSuite",
    "GutTest",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let project = cx.project;
    let run_by_hand = RUN_BY_HAND.iter().any(|name| cx.writes(name))
        && cx.tree.source().lines().any(|l| {
            let line = l.trim_start_matches('\u{feff}');
            let mut words = line.split_whitespace().skip_while(|w| *w != "extends");
            words.next().is_some() && words.next().is_some_and(|w| RUN_BY_HAND.contains(&w))
        });
    let class_mentioned = cx.declarations().iter().any(|d| {
        let m = project.mentions(&d.name);
        is_script_class(cx, d) && (m.by_game() || m.by_tests())
    });
    // GUT and `GdUnit4` find their tests by file name.
    let test_suite = cx.is_test()
        && cx
            .declarations()
            .iter()
            .any(|d| d.name.starts_with("test_"));
    // The editor copies these to start new scripts.
    let template = cx.file.starts_with("script_templates/");
    let inherited = || {
        let script = project.script(cx.file);
        script.is_some_and(|s| engine::is_suite(project, s))
    };
    if run_by_hand || class_mentioned || test_suite || template || inherited() {
        return;
    }
    if is_referenced(cx) || is_linked_sample(cx) || may_hide_in_binary(project) {
        return;
    }
    findings.push(Finding {
        fix: Vec::new(),
        offset: cx.file_start(),
        message:
            "nothing refers to this script (path, `class_name`, uid): remove it and its `.uid`"
                .to_string(),
    });
}

/// A scene or a resource that cannot be read, a `.scn` or a compressed one, may use any script.
fn may_hide_in_binary(project: &Project) -> bool {
    let is_compressed = |path: &PathBuf| {
        let mut start = [0; 4];
        path.extension().is_some_and(|e| e == "res")
            && fs::File::open(path).is_ok_and(|mut f| f.read_exact(&mut start).is_ok())
            && &start == b"RSCC"
    };
    project.unread == Unread::BinaryScene || project.other_files.iter().any(is_compressed)
}

/// The README links to the folder, as in `[samples](extra/samples)`: these scripts are there to be
/// read.
fn is_linked_sample(cx: &Context) -> bool {
    let Some((folder, _)) = cx.file.rsplit_once('/') else {
        return false;
    };
    let readme = fs::read_to_string(cx.project.root.join("README.md")).unwrap_or_default();
    let links = readme.split("](").skip(1);
    links
        .filter_map(|l| l.split(')').next())
        .any(|link| link.trim_start_matches("./").trim_end_matches('/') == folder)
}

/// Another script, a scene, a resource or any other text of the project names this script by its
/// path or its uid.
pub fn is_referenced(cx: &Context) -> bool {
    let project = cx.project;
    let keys = keys(cx);
    let refers = |references: &HashSet<String>| keys.iter().any(|k| references.contains(k));
    let mut others = project.scripts.iter().filter(|s| s.path != cx.file);
    let lists = |folder: &String| {
        let rest = cx.file.strip_prefix(folder.as_str());
        rest.is_some_and(|rest| rest.starts_with('/'))
    };
    refers(&project.scene_references)
        || others.any(|s| refers(&s.referenced) || s.listed_folders.iter().any(lists))
        || refers(project.other_references.get_or_init(|| {
            let texts = project.other_files.iter().filter_map(|path| text_of(path));
            texts.flat_map(|text| referenced(&text)).collect()
        }))
}

/// The folders written in a script that lists files, `benchmarks` for `"res://benchmarks/"`: it may
/// load what it finds there.
pub fn listed_folders(index: &Index) -> Vec<String> {
    if !index.names.contains_key("DirAccess") {
        return Vec::new();
    }
    nodes::<Literal>(index, SyntaxKind::LITERAL)
        .filter_map(|l| string_value(Expr::Literal(l)))
        .filter_map(|text| {
            Some(
                text.strip_prefix("res://")?
                    .trim_end_matches('/')
                    .to_string(),
            )
        })
        .filter(|folder| !folder.is_empty())
        .collect()
}

/// `None` for an image, a sound or any other binary file, and for a large text, such as a 3D model.
pub fn text_of(path: &Path) -> Option<String> {
    const LIMIT: u64 = 128 * 1024;
    let mut file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    // The start is enough to recognize a binary file.
    file.by_ref().take(1024).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The game loads code at run time, such as extensions, and this script is an autoload: that code
/// reaches it, and gdrigor cannot see who uses what. Reads `project.godot`.
pub fn serves_loaded_code(cx: &Context) -> bool {
    if cx.project.mentions("load_resource_pack").code == 0 {
        return false;
    }
    let keys = keys(cx);
    cx.project.section("[autoload]").iter().any(|(_, value)| {
        let references = referenced(value);
        keys.iter().any(|k| references.contains(k))
    })
}

/// What `referenced` finds in a text that names this script: its file name or its uid.
fn keys(cx: &Context) -> [String; 2] {
    let name = cx.file.rsplit('/').next().unwrap_or(cx.file);
    let uid = fs::read_to_string(cx.project.root.join(format!("{}.uid", cx.file)));
    [name.to_string(), uid.unwrap_or_default().trim().to_string()]
}

/// The `.gd` file names and the `uid://` written in a text. Only the file name counts, not the
/// folder: a namesake is enough to cast doubt.
// shortcut: a computed path (`"res://x/%s.gd" % n`) is not seen, ignore the rule on that script.
pub fn referenced(text: &str) -> HashSet<String> {
    let separates = |c: char| c.is_whitespace() || "\"'`=,;()[]{}<>*".contains(c);
    // Most lines name no script: skip them without cutting them into words.
    text.lines()
        .filter(|line| line.contains(".gd") || line.contains("uid://"))
        .flat_map(|line| line.split(separates))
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
    use crate::testing::{project_findings, run};

    const DEAD: (&str, &str) = ("view/dead.gd", "class_name Dead\n# dead.gd\nvar v: Dead\n");

    fn reported(files: &[(&str, &str)]) -> Vec<String> {
        let found = project_findings(&RULE, files);
        found.into_iter().map(|(f, _)| f).collect()
    }

    #[test]
    fn reports() {
        // A script mentioning itself does not count.
        assert_eq!(reported(&[DEAD]), [DEAD.0]);
        // Nor does a mention of one of its inner classes, which may be a namesake.
        let inner = ("a.gd", "class Inner:\n\tpass\n");
        let user = ("b.gd", "extends SceneTree\nvar x: Inner\n");
        assert_eq!(reported(&[inner, user]), [inner.0]);
        // A folder that nobody lists, the whole project, or another folder.
        for text in [
            "var d := \"res://view/\"\n",
            "var d := DirAccess.open(\"res://\")\n",
            "var d := DirAccess.open(\"res://vie\")\n",
        ] {
            let found = reported(&[DEAD, ("b.gd", text)]);
            assert!(found.contains(&DEAD.0.to_string()), "{text}");
        }
        // A test file that holds no test.
        assert_eq!(
            reported(&[("test_a.gd", "func a():\n\tpass\n")]),
            ["test_a.gd"]
        );
    }

    #[test]
    fn stays_quiet() {
        let tool = ("o.gd", "@tool\nextends SceneTree\n");
        assert!(reported(&[tool]).is_empty());
        let suite = ("checks/rooms.gd", "class_name R\nextends GdUnitTestSuite\n");
        assert!(reported(&[suite]).is_empty());
        let suite = ("test_a.gd", "extends GutTest\nfunc test_a():\n\tpass\n");
        assert!(reported(&[suite]).is_empty());
        let template = ("script_templates/Node/a.gd", "extends Node\n");
        assert!(reported(&[template]).is_empty());
        for (path, text) in [
            ("b.gd", "var d := DirAccess.open(\"res://view/\")\n"),
            (
                "b.gd",
                "const D = \"res://view\"\nvar d := DirAccess.open(D)\n",
            ),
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
    fn uid_next_to_the_script() {
        let root = std::env::temp_dir().join(format!("gdrigor-script-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.gd.uid"), "uid://abc\n").unwrap();
        for (uid, count) in [("uid://abc", 0), ("uid://other", 1)] {
            let scene = format!("[ext_resource type=\"Script\" uid=\"{uid}\"]\n");
            let files = [("a.gd", "extends Node\n"), ("b.tscn", scene.as_str())];
            assert_eq!(run(&[&RULE], &files, &root).0.len(), count, "{uid}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn named_by_another_file_of_the_project() {
        let root = std::env::temp_dir().join(format!("gdrigor-other-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let text = "[check path=\"view/dead.gd\"]\n";
        for (file, text, count) in [
            ("lesson.bbcode", text, 0),
            ("levels.json", "{\"script\": \"res://view/dead.gd\"}", 0),
            ("lesson.bbcode", "[check path=\"view/other.gd\"]\n", 1),
            ("image.bin", "\0 view/dead.gd\n", 1),
        ] {
            fs::write(root.join(file), text).unwrap();
            let files = [DEAD, (file, "")];
            assert_eq!(run(&[&RULE], &files, &root).0.len(), count, "{file} {text}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn samples_linked_by_the_readme() {
        let root = std::env::temp_dir().join(format!("gdrigor-readme-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let files = [("extra/samples/a.gd", "extends Node\n")];
        for (readme, count) in [
            ("See [samples](extra/samples).\n", 0),
            ("See [samples](./extra/samples/).\n", 0),
            // A folder described in passing proves nothing.
            ("The code is in `extra/samples`.\n", 1),
            ("See [more](extra).\n", 1),
        ] {
            fs::write(root.join("README.md"), readme).unwrap();
            assert_eq!(run(&[&RULE], &files, &root).0.len(), count, "{readme}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_file_names_and_uids() {
        let found = referenced("path=\"uid://abc\" x=res://a/b.gd. see c.gd: yes");
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort();
        assert_eq!(found, ["b.gd", "c.gd", "uid://abc"]);
    }

    #[test]
    fn stays_quiet_on_an_inherited_test_suite() {
        let suite = [
            ("base.gd", "class_name Base\nextends GdUnitTestSuite\n"),
            ("checks/a.gd", "extends Base\n"),
        ];
        assert_eq!(reported(&suite), Vec::<String>::new());
        let other = [
            ("base.gd", "class_name Base\nextends Node\n"),
            ("a.gd", "extends Base\n"),
        ];
        assert_eq!(reported(&other), ["a.gd"]);
    }

    #[test]
    fn stays_quiet_when_a_scene_cannot_be_read() {
        let root = std::env::temp_dir().join(format!("gdrigor-rscc-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        for (file, content, count) in [("a.res", "RSCC\0\0", 0), ("b.res", "RSRC\0\0", 1)] {
            fs::write(root.join(file), content).unwrap();
            assert_eq!(
                run(&[&RULE], &[DEAD, (file, "")], &root).0.len(),
                count,
                "{content}"
            );
        }
        fs::remove_dir_all(&root).unwrap();
    }

    /// The mark some editors write at the start of a file.
    #[test]
    fn reads_past_a_byte_order_mark() {
        let source = "\u{feff}extends SceneTree\nfunc _init():\n\tquit()\n";
        assert_eq!(project_findings(&RULE, &[("tool.gd", source)]), []);
    }
}

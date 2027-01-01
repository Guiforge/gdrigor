//! A scene connects a signal to a method that the script does not have: Godot only says so when the
//! signal fires.
//!
//! Only `_on_...` names: the engine has no such method. The alert goes on the script, where a
//! comment can silence it: Godot drops the comments of a scene.

use gdsyntax::ast::Member;

use crate::context::{Context, string_content};
use crate::project::{Base, Kind, Project, Script, Unread};
use crate::rules::{Diagnostic, Finding, Rule};
use crate::scene::{Attached, Connection, Found, Scene};

pub const RULE: Rule = Rule {
    name: "missing-signal-method",
    skip_tests: false,
    check,
};

pub struct Missing {
    /// The script of the receiving node, `None` when it is written in the scene.
    script: Option<String>,
    scene: String,
    line: usize,
    message: String,
}

/// A scene connects this script to a method that it does not have.
pub fn misses_here(cx: &Context) -> bool {
    let missing = cx.project.missing_methods.get_or_init(|| find(cx.project));
    missing.iter().any(|m| m.script.as_deref() == Some(cx.file))
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let missing = cx.project.missing_methods.get_or_init(|| find(cx.project));
    let here = |m: &&Missing| m.script.as_deref() == Some(cx.file);
    findings.extend(missing.iter().filter(here).map(|m| Finding {
        offset: cx.file_start(),
        message: format!("`{}:{}` {}", m.scene, m.line, m.message),
        fix: Vec::new(),
    }));
}

/// The alerts that have no script to go on.
pub fn in_scenes(project: &Project) -> Vec<Diagnostic> {
    let missing = project.missing_methods.get_or_init(|| find(project));
    let built_in = missing.iter().filter(|m| m.script.is_none());
    built_in
        .map(|m| Diagnostic {
            file: m.scene.clone(),
            line: m.line,
            column: 1,
            rule: RULE.name,
            message: m.message.clone(),
            fix: Vec::new(),
        })
        .collect()
}

fn find(project: &Project) -> Vec<Missing> {
    let mut missing = Vec::new();
    // A parent class or a method may be in what was not walked.
    if project.unread == Unread::LinkedFolder {
        return missing;
    }
    let scenes = project.scenes.list.iter().enumerate();
    for (index, scene) in scenes.filter(|(_, s)| !project.settings.excluded(&s.path)) {
        let ours = scene.connections.iter();
        for connection in ours.filter(|c| c.method.starts_with("_on_")) {
            missing.extend(judge(project, index, scene, connection));
        }
    }
    missing
}

fn judge(
    project: &Project,
    index: usize,
    scene: &Scene,
    connection: &Connection,
) -> Option<Missing> {
    let method = connection.method.as_str();
    let Found::Node(Some(attached)) = project.scenes.find(index, &connection.to) else {
        return None;
    };
    let script = match attached {
        Attached::File(external) => {
            let script = project.script_at(external)?;
            if has_method(project, script, method)? || child_has(project, script, method) {
                return None;
            }
            Some(script.path.clone())
        }
        Attached::BuiltIn(source) => {
            if built_in_has(project, &scene.path, source, method)? {
                return None;
            }
            None
        }
        Attached::None | Attached::Unknown => return None,
    };
    let which = if script.is_some() {
        "this script"
    } else {
        "the script written in the scene"
    };
    Some(Missing {
        message: format!(
            "connects `{}` to `{method}`, which {which} does not have: add the function, or remove \
             the connection",
            connection.signal
        ),
        script,
        scene: scene.path.clone(),
        line: connection.line,
    })
}

fn declares(script: &Script, method: &str) -> bool {
    let mut functions = script.declarations.iter();
    functions.any(|d| d.kind == Kind::Function && d.parent.is_none() && d.name == method)
}

/// `None` when a parent cannot be read.
fn has_method<'a>(project: &'a Project, mut script: &'a Script, method: &str) -> Option<bool> {
    // Two scripts that extend each other do not load, but must not hang.
    for _ in 0..=project.scripts.len() {
        if declares(script, method) {
            return Some(true);
        }
        if script.dotted_extends {
            return None;
        }
        script = match project.base_of(&script.path, script.extends.as_deref()) {
            Base::Script(parent) => parent,
            Base::Engine => return Some(false),
            Base::Unknown => return None,
        };
    }
    None
}

/// A script that extends this one has it: a scene that inherits this one may put it on the node.
fn child_has(project: &Project, parent: &Script, method: &str) -> bool {
    let extends_parent = |script: &Script| {
        let Some(mut script) = project.script(&script.path) else {
            return false;
        };
        for _ in 0..project.scripts.len() {
            let base = project.base_of(&script.path, script.extends.as_deref());
            let Base::Script(base) = base else {
                return false;
            };
            if base.path == parent.path {
                return true;
            }
            script = base;
        }
        false
    };
    let mut having = project.scripts.iter().filter(|s| declares(s, method));
    having.any(extends_parent)
}

fn built_in_has(project: &Project, scene: &str, source: &str, method: &str) -> Option<bool> {
    let tree = gdsyntax::parse(source);
    if tree.has_errors() {
        return None;
    }
    let file = tree.file();
    let found = file.members().any(
        |member| matches!(&member, Member::Func(f) if f.name().is_some_and(|n| n.text() == method)),
    );
    if found {
        return Some(true);
    }
    let Some(extends) = file.extends() else {
        return Some(false);
    };
    if extends.names().count() > usize::from(extends.path().is_none()) {
        return None;
    }
    let written = extends
        .path()
        .and_then(|p| string_content(p.text()).map(str::to_string))
        .or_else(|| extends.names().next().map(|n| n.text().to_string()));
    match project.base_of(scene, written.as_deref()) {
        Base::Script(parent) => has_method(project, parent, method),
        Base::Engine => Some(false),
        Base::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{project_findings, run};

    /// A scene whose button is connected to `_on_press` of the root, with this root script.
    fn scene(script: &str) -> String {
        format!(
            "[gd_scene format=3]\n\n[ext_resource type=\"Script\" path=\"res://{script}\" id=\"1\"]\n\n\
             [node name=\"Root\" type=\"Control\"]\nscript = ExtResource(\"1\")\n\n\
             [node name=\"Button\" type=\"Button\" parent=\".\"]\ntext = \"[\\\"a\\\"\n[node]\"\n\n\
             [connection signal=\"pressed\" from=\"Button\" to=\".\" method=\"_on_press\"]\n"
        )
    }

    /// An instance of `a.tscn`, whose button is connected to the instance.
    const OUTER: &str = "[gd_scene format=3]\n\n[ext_resource type=\"PackedScene\" path=\"res://a.tscn\" id=\"1\"]\n\n\
        [node name=\"Outer\" type=\"Node\"]\n\n[node name=\"A\" parent=\".\" instance=ExtResource(\"1\")]\n\n\
        [connection signal=\"ready\" from=\"A\" to=\"A\" method=\"_on_ready\"]\n";

    /// A scene that inherits `a.tscn`, in the format of Godot 3.
    const INHERITED: &str = "[gd_scene format=2]\n\n[ext_resource type=\"PackedScene\" path=\"res://a.tscn\" id=1]\n\n\
        [node name=\"Root\" instance=ExtResource( 1 )]\n\n\
        [connection signal=\"ready\" from=\".\" to=\".\" method=\"_on_ready\"]\n";

    fn reported(files: &[(&str, &str)]) -> Vec<(String, usize)> {
        project_findings(&RULE, files)
    }

    #[test]
    fn reports() {
        let tscn = scene("a.gd");
        let files = [("a.gd", "extends Control\n"), ("a.tscn", tscn.as_str())];
        let (found, _) = run(&[&RULE], &files, "".as_ref());
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].file.as_str(), found[0].line), ("a.gd", 1));
        let start = "`a.tscn:12` connects `pressed` to `_on_press`";
        assert!(found[0].message.starts_with(start), "{}", found[0].message);
        // Through an instance and an inherited scene, with CRLF and a BOM.
        let crlf = format!("\u{feff}{}", tscn.replace('\n', "\r\n"));
        for other in [OUTER, INHERITED] {
            let files = [
                ("a.gd", "extends Control\nfunc _on_press():\n\tpass\n"),
                ("a.tscn", crlf.as_str()),
                ("b.tscn", other),
            ];
            assert_eq!(reported(&files), [("a.gd".to_string(), 1)], "{other}");
        }
        // A script written in the scene: nowhere else to report.
        let built_in = "[gd_scene format=3]\n\n[sub_resource type=\"GDScript\" id=\"1\"]\n\
            script/source = \"extends Node\nfunc _on_other():\n\tpass\n\"\n\n\
            [node name=\"Root\" type=\"Node\"]\nscript = SubResource(\"1\")\n\n\
            [connection signal=\"ready\" from=\".\" to=\".\" method=\"_on_ready\"]\n";
        let (found, _) = run(&[&RULE], &[("c.tscn", built_in)], "".as_ref());
        assert_eq!((found[0].file.as_str(), found.len()), ("c.tscn", 1));
    }

    /// A moved script keeps its uid, and another may take its old path.
    #[test]
    fn follows_the_uid() {
        let root = std::env::temp_dir().join(format!("gdrigor-uid-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("old.gd.uid"), "uid://other\n").unwrap();
        std::fs::write(root.join("moved.gd.uid"), "uid://a\n").unwrap();
        let tscn = scene("old.gd").replace("path=", "uid=\"uid://a\" path=");
        let with = "func _on_press():\n\tpass\n";
        let without = "extends Node\n";
        let old = ("old.gd", without);
        let check = |moved: Option<&str>| {
            let mut files = vec![old, ("a.tscn", tscn.as_str())];
            files.extend(moved.map(|text| ("moved.gd", text)));
            let (found, _) = run(&[&RULE], &files, &root);
            found.into_iter().map(|d| d.file).collect::<Vec<_>>()
        };
        let (has, lacks, gone) = (check(Some(with)), check(Some(without)), check(None));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(has, [""; 0]);
        assert_eq!(lacks, ["moved.gd"]);
        assert_eq!(gone, [""; 0]);
    }

    #[test]
    fn stays_quiet() {
        let tscn = scene("a.gd");
        for files in [
            &[("a.gd", "func _on_press():\n\tpass\n")][..],
            &[
                ("a.gd", "extends B\n"),
                ("b.gd", "class_name B\nfunc _on_press():\n\tpass\n"),
            ],
            &[
                ("a.gd", "extends \"b.gd\"\n"),
                ("b.gd", "func _on_press():\n\tpass\n"),
            ],
            // A parent that cannot be read, an inner class, an extension.
            &[("a.gd", "extends \"res://gone.gd\"\n")],
            &[("a.gd", "extends B.Inner\n")],
            &[
                ("a.gd", "extends Inner\n"),
                ("b.gd", "class Inner:\n\tpass\n"),
            ],
            &[("a.gd", "extends Native\n"), ("x.gdextension", "")],
            // A child script has it.
            &[
                ("a.gd", "class_name A\n"),
                ("b.gd", "extends A\nfunc _on_press():\n\tpass\n"),
            ],
        ] {
            let mut files = files.to_vec();
            files.push(("a.tscn", tscn.as_str()));
            assert_eq!(reported(&files), [], "{files:?}");
        }
        let script = ("a.gd", "extends Control\n");
        // C#, an unreadable scene, a node that is not there or not known, a method of the engine.
        for tscn in [
            scene("a.cs"),
            scene("gone.gd"),
            tscn.replace("format=3]", "format=3"),
            tscn.replace("to=\".\"", "to=\"Gone\""),
            tscn.replace("_on_press", "queue_free"),
        ] {
            assert_eq!(reported(&[script, ("a.tscn", &tscn)]), [], "{tscn}");
        }
        // The instance is of a scene that cannot be read.
        assert_eq!(reported(&[script, ("b.tscn", OUTER)]), []);
        // An excluded scene.
        assert_eq!(reported(&[script, ("addons/a.tscn", &tscn)]), []);
    }
}

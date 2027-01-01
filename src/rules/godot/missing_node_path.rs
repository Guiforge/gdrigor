//! A `$Path` or `%Name` that no scene using the script has: `null` at run time.
//!
//! Only when every node that gets this script is known: a script that code loads or creates, or
//! that no scene uses, is never judged.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use gdsyntax::ast::{
    self, Assignment, AstNode, AttributeExpr, BinaryExpr, BinaryOp, CallExpr, Class, Const, Expr,
    GetNodeExpr, Literal, NameRef,
};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{
    Context, call_with_argument, called_name, code, is_call_to, literal, nodes, receiver,
    receiver_code, string_content, string_value, strip_parens,
};
use crate::index::Index;
use crate::project::{Base, Project, Script, Unread};
use crate::rules::{Finding, Rule, report};
use crate::scene::{self, Attached, Found, Scenes};

pub const RULE: Rule = Rule {
    name: "missing-node-path",
    skip_tests: false,
    check,
};

/// What is computed once for the whole project, by script path.
pub struct Users {
    /// The nodes that have the script: scene, path from its root.
    nodes: BTreeMap<String, Vec<(usize, String)>>,
    /// The scripts that extend it directly.
    children: BTreeMap<String, Vec<String>>,
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let project = cx.project;
    let mut missing: Vec<_> = written(cx);
    // Godot may load from what gdrigor does not read: a linked folder, a binary scene, or a script
    // on any node.
    if missing.is_empty() || is_tool(cx) || project.unread != Unread::Nothing {
        return;
    }
    let Some(script) = project.script(cx.file) else {
        return;
    };
    let users = project.node_users.get_or_init(|| users(project));
    let family = family(project, script, users);
    let nodes: Vec<_> = family
        .iter()
        .filter_map(|s| users.nodes.get(&s.path))
        .flatten()
        .collect();
    if nodes.is_empty() {
        return;
    }
    let found = |path: &str| {
        nodes
            .iter()
            .any(|(scene, node)| may_have(&project.scenes, *scene, node, path))
    };
    let guards = guards(cx);
    let within = |a: &str, b: &str| {
        a.strip_prefix(b)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let does = |edit: fn(&NodeEdits) -> bool| family.iter().any(|s| edit(&s.node_edits));
    if does(|e| e.names) || project.scripts.iter().any(|s| s.node_edits.unknown_script) {
        return;
    }
    // Moved nodes keep their names.
    let moved = |name: &str| {
        does(|e| e.moves)
            && nodes.iter().any(|(scene, _)| {
                let scene = project.scenes.list.get(*scene);
                scene.is_some_and(|s| {
                    let mut paths = s.nodes.keys();
                    paths.any(|path| path.rsplit('/').next() == Some(name))
                })
            })
    };
    let makes_unique = project.scripts.iter().any(|s| s.node_edits.uniques);
    missing.retain(|(_, path)| {
        let guarded = guards.iter().any(|g| within(path, g) || within(g, path));
        if guarded || makes_unique && path.starts_with('%') || found(path) {
            return false;
        }
        let name = first_missing(path, &found);
        !made_by_code(project, name) && !moved(name)
    });
    if missing.is_empty() || !is_known(project, &family, users) {
        return;
    }
    for (node, path) in missing {
        let shown = if path.starts_with('%') {
            path
        } else {
            format!("${path}")
        };
        report(
            findings,
            &node,
            format!("no scene that uses this script has `{shown}`: fix the path, or the scene"),
        );
    }
}

/// See `Script::used_as_value`.
pub fn used_as_value(index: &Index) -> HashSet<String> {
    let is_base_of_other_than_new = |name: &NameRef| {
        let parent = name.syntax().parent().and_then(AttributeExpr::cast);
        parent.is_some_and(|a| a.name().is_some_and(|n| n.text() != "new"))
    };
    let values = nodes::<NameRef>(index, SyntaxKind::NAME_REF)
        .filter(|name| !is_base_of_other_than_new(name))
        .filter_map(|name| Some(name.name()?.text().to_string()))
        .filter(|name| name.starts_with(char::is_uppercase));
    let parents = nodes::<Class>(index, SyntaxKind::CLASS)
        .filter_map(|class| class.extends()?.names().next())
        .map(|name| name.text().to_string());
    values.chain(parents).collect()
}

/// See `Script::loads`.
pub fn loads(index: &Index) -> Vec<String> {
    nodes::<Literal>(index, SyntaxKind::LITERAL)
        .filter_map(|l| string_value(Expr::Literal(l)))
        .filter(|text| {
            text.starts_with("uid://") || Path::new(text).extension().is_some_and(|e| e == "gd")
        })
        .collect()
}

/// What the code of a script does to nodes that their scene does not show.
#[derive(Default)]
#[expect(clippy::struct_excessive_bools, reason = "four facts, each on its own")]
pub struct NodeEdits {
    /// Moves or copies nodes, which keep their names.
    moves: bool,
    /// Names nodes with something else than a literal, or lets Godot find readable names.
    names: bool,
    /// Makes a node unique in its scene, for `%Name`.
    uniques: bool,
    /// Gives nodes a script that cannot be known: any script may get any node.
    unknown_script: bool,
}

const MOVES: [&str; 4] = ["reparent", "remove_child", "replace_by", "duplicate"];

/// See `Script::node_edits`.
pub fn node_edits(index: &Index) -> NodeEdits {
    let uses = |name: &str| index.names.contains_key(name) || index.words.contains_key(name);
    let mut edits = NodeEdits {
        moves: MOVES.iter().any(|name| uses(name)),
        ..NodeEdits::default()
    };
    for assignment in nodes::<Assignment>(index, SyntaxKind::ASSIGNMENT) {
        let Some(target) = assignment.target().map(|t| code(t.syntax())) else {
            continue;
        };
        let property = target.rsplit(" . ").next().unwrap_or(&target);
        edits.uniques |= property == "unique_name_in_owner";
        edits.names |= property == "name" && assignment.value().and_then(string_value).is_none();
    }
    for call in nodes::<CallExpr>(index, SyntaxKind::CALL) {
        edit_by_call(index, &call, &mut edits);
    }
    edits.unknown_script |= nodes::<Literal>(index, SyntaxKind::LITERAL).any(is_computed_script);
    edits
}

fn edit_by_call(index: &Index, call: &CallExpr, edits: &mut NodeEdits) {
    let Some(mut name) = called_name(call) else {
        return;
    };
    let mut arguments: Vec<Expr> = call.arguments().collect();
    // `f.call_deferred(a)` and `call_deferred("f", a)` are `f(a)`.
    if name == "call_deferred" {
        match receiver(call) {
            Some(Expr::Attribute(f)) if f.name().is_some_and(|n| n.text() == "add_child") => {
                name = "add_child".to_string();
            }
            Some(Expr::Name(f)) if f.name().is_some_and(|n| n.text() == "add_child") => {
                name = "add_child".to_string();
            }
            _ if !arguments.is_empty() => {
                name = string_value(arguments.remove(0)).unwrap_or_default();
            }
            _ => {}
        }
    }
    let mut arguments = arguments.into_iter();
    match name.as_str() {
        "add_child" | "add_sibling" => {
            let readable = arguments.nth(1);
            edits.names |= readable.is_some_and(|a| code(a.syntax()) != "false");
        }
        "set_name" => edits.names |= arguments.next().and_then(string_value).is_none(),
        "set" | "set_deferred" => {
            let property = arguments.next().and_then(string_value);
            edits.uniques |= property.as_deref() == Some("unique_name_in_owner");
            edits.names |= property.as_deref() == Some("name")
                && arguments.next().and_then(string_value).is_none();
        }
        "set_script" => {
            let script = arguments.next();
            edits.unknown_script |= script.is_some_and(|s| !is_known_script(index, s));
        }
        _ => {}
    }
}

/// `null`, `preload("a.gd")`, `load("a.gd")` or a constant that holds one of them.
fn is_known_script(index: &Index, script: Expr) -> bool {
    let loaded = |value: &str| value.starts_with("preload (") || value.starts_with("load (");
    match strip_parens(script) {
        Expr::Preload(p) => p.path().and_then(string_value).is_some(),
        Expr::Call(c) => {
            is_call_to(&c, &["load"]) && c.arguments().next().and_then(string_value).is_some()
        }
        Expr::Literal(l) => matches!(l.value(), Some(LiteralValue::Null)),
        Expr::Name(n) => n.name().is_some_and(|name| {
            nodes::<Const>(index, SyntaxKind::CONST).any(|c| {
                c.name().is_some_and(|n| n.text() == name.text())
                    && c.initializer().is_some_and(|v| loaded(&code(v.syntax())))
            })
        }),
        _ => false,
    }
}

/// A piece of a script path: `"res://x/" + n + ".gd"` or `"res://x/%s.gd" % n`.
fn is_computed_script(literal: Literal) -> bool {
    let op = literal.syntax().parent().and_then(BinaryExpr::cast);
    let composed = op
        .and_then(|b| b.op())
        .is_some_and(|op| matches!(op, BinaryOp::Add | BinaryOp::Modulo));
    string_value(Expr::Literal(literal)).is_some_and(|text| {
        // Not `Path::extension`, for which `.gd` alone is a hidden file.
        let is_script = text.rsplit_once('.').is_some_and(|(_, e)| e == "gd");
        is_script && (composed || text.contains(['%', '{']))
    })
}

/// See `Script::made_names`: a string that only reads a node does not make one.
pub fn made_names(index: &Index) -> HashSet<String> {
    let reads =
        |l: &Literal| call_with_argument(l.syntax()).is_some_and(|c| is_call_to(&c, &LOOKUPS));
    nodes::<Literal>(index, SyntaxKind::LITERAL)
        .filter(|l| !reads(l))
        .filter_map(|l| string_value(Expr::Literal(l)))
        .filter(|text| !text.is_empty() && !text.contains(['/', '.', '%']))
        .collect()
}

const LOOKUPS: [&str; 3] = ["get_node", "get_node_or_null", "has_node"];

/// Each node path this script writes for itself: `$A/B`, `%C` or `get_node("A/B")`.
fn written(cx: &Context) -> Vec<(SyntaxNode, String)> {
    let mut found = Vec::new();
    for g in cx.nodes::<GetNodeExpr>(SyntaxKind::GET_NODE) {
        let mut path = String::new();
        for token in ast::code_tokens(g.syntax()) {
            match token.text() {
                "$" => {}
                text => path.push_str(string_content(text).unwrap_or(text)),
            }
        }
        found.push((g.syntax().clone(), path));
    }
    for call in cx.calls(&["get_node"]) {
        if receiver_code(&call).is_some_and(|r| r != "self") {
            continue;
        }
        if let Some(path) = call.arguments().next().and_then(string_value) {
            found.push((call.syntax().clone(), path));
        }
    }
    found.retain(|(node, path)| {
        // `/root/...` is another matter, `:property` is not a node, and `$` in an inner class is
        // not a path of this script.
        !path.starts_with('/')
            && !path.contains(':')
            && !path.split('/').skip(1).any(|s| s.starts_with('%'))
            && !node.ancestors().any(|a| a.kind() == SyntaxKind::CLASS)
    });
    found
}

/// The paths the script asks about before it reads them.
fn guards(cx: &Context) -> Vec<String> {
    cx.calls(&["has_node", "get_node_or_null"])
        .filter_map(|call| match call.arguments().next().and_then(literal)? {
            LiteralValue::String(path)
            | LiteralValue::StringName(path)
            | LiteralValue::NodePath(path) => Some(path),
            _ => None,
        })
        .collect()
}

/// A tool script runs in the editor, on whatever scene is open.
fn is_tool(cx: &Context) -> bool {
    cx.nodes::<ast::Annotation>(SyntaxKind::ANNOTATION_NODE)
        .any(|a| a.name().is_some_and(|n| n.text() == "@tool"))
}

/// False only when it is sure that this node has nothing at `path`.
fn may_have(scenes: &Scenes, scene: usize, node: &str, path: &str) -> bool {
    let (base, rest) = match path.strip_prefix('%') {
        Some(unique) => {
            let (name, rest) = unique.split_once('/').unwrap_or((unique, ""));
            match scenes.unique(scene, node, name) {
                Ok(Some(base)) => (base, rest),
                Ok(None) => return false,
                Err(()) => return true,
            }
        }
        None => (node.to_string(), path),
    };
    // Above the root of the scene: anything may be there.
    scene::join(&base, rest).is_none_or(|full| !matches!(scenes.find(scene, &full), Found::Absent))
}

/// The name of the first node of the path that no user has.
fn first_missing<'a>(path: &'a str, found: &impl Fn(&str) -> bool) -> &'a str {
    let ends = path.match_indices('/').map(|(i, _)| i).chain([path.len()]);
    let mut start = 0;
    for end in ends {
        if !path.get(..end).is_some_and(found) {
            return path.get(start..end).unwrap_or(path).trim_start_matches('%');
        }
        start = end + 1;
    }
    path
}

/// Code names a node this way, or adds a scene whose root has this name.
fn made_by_code(project: &Project, name: &str) -> bool {
    project.scripts.iter().any(|s| s.made_names.contains(name))
        || project.scenes.list.iter().any(|s| s.root == name)
}

/// The script and those that extend it.
fn family<'a>(project: &'a Project, script: &'a Script, users: &Users) -> Vec<&'a Script> {
    let mut family = vec![script];
    let mut next = 0;
    while let Some(parent) = family.get(next).copied() {
        next += 1;
        for child in users.children.get(&parent.path).into_iter().flatten() {
            // Two scripts that extend each other do not load, but must not hang.
            if !family.iter().any(|s| &s.path == child) {
                family.extend(project.script(child));
            }
        }
    }
    family
}

/// Every node that gets one of these scripts is in `users`.
fn is_known(project: &Project, family: &[&Script], users: &Users) -> bool {
    family.iter().all(|script| {
        let file = script.path.rsplit('/').next().unwrap_or(&script.path);
        let uid = project.uid_of(&script.path);
        let uid = uid.as_deref();
        let names = |text: &str| {
            text.rsplit(['/', ':']).next() == Some(file) || uid.is_some_and(|u| text == u)
        };
        let class = script.class_name.as_ref();
        // Without a scene of its own, only an abstract parent is sure.
        (users.nodes.contains_key(&script.path) || users.children.contains_key(&script.path))
            && !project.scripts.iter().any(|s| {
                class.is_some_and(|c| s.used_as_value.contains(c))
                    || s.loads.iter().any(|l| names(l))
            })
            // An autoload.
            && !project
                .godot_file
                .lines()
                .filter_map(|l| l.split_once('='))
                .any(|(_, value)| names(value.trim().trim_matches(['"', '*'])))
            && !project.resource_references.iter().any(|r| names(r))
            && !project.scenes.list.iter().any(|scene| {
                let mut loose = scene.loose_scripts.iter();
                loose.any(|e| {
                    let found = project.script_at(e);
                    found.is_some_and(|s| s.path == script.path)
                })
            })
            && !project
                .scenes
                .unreadable
                .iter()
                .any(|text| text.contains(file) || uid.is_some_and(|u| text.contains(u)))
    })
}

/// See `Users`.
fn users(project: &Project) -> Users {
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for child in project.scripts.iter().filter(|s| !s.dotted_extends) {
        if let Base::Script(parent) = project.base_of(&child.path, child.extends.as_deref()) {
            let known = children.entry(parent.path.clone()).or_default();
            known.push(child.path.clone());
        }
    }
    let mut nodes: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for (index, scene) in project.scenes.list.iter().enumerate() {
        // A node of an instance may only be named as a parent.
        let mut paths = BTreeSet::new();
        for path in scene.nodes.keys() {
            let mut path = path.as_str();
            // A known path has its ancestors already.
            while paths.insert(path) && path != "." {
                path = path.rsplit_once('/').map_or(".", |(parent, _)| parent);
            }
        }
        for path in paths {
            if let Found::Node(Some(Attached::File(external))) = project.scenes.find(index, path)
                && let Some(script) = project.script_at(external)
            {
                let known = nodes.entry(script.path.clone()).or_default();
                known.push((index, path.to_string()));
            }
        }
    }
    Users { nodes, children }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    const EXT: &str = "[gd_scene format=3]\n[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"s\"]\n\
        [ext_resource type=\"PackedScene\" path=\"res://hud.tscn\" id=\"h\"]\n";

    /// A root with the script, a `Box/Title`, a unique `%Score` and an instance of `hud.tscn`.
    fn scene() -> String {
        format!(
            "{EXT}[node name=\"Root\" type=\"Control\"]\nscript = ExtResource(\"s\")\n\
             [node name=\"Box\" type=\"Control\" parent=\".\"]\n\
             [node name=\"Title\" type=\"Label\" parent=\"Box\"]\n\
             [node name=\"Score\" type=\"Label\" parent=\"Box\"]\nunique_name_in_owner = true\n\
             [node name=\"Hud\" parent=\".\" instance=ExtResource(\"h\")]\n"
        )
    }

    const HUD: &str = "[gd_scene format=3]\n[node name=\"HudRoot\" type=\"Control\"]\n\
        [node name=\"Life\" type=\"Label\" parent=\".\"]\n\
        [node name=\"Ammo\" type=\"Label\" parent=\".\"]\nunique_name_in_owner = true\n";

    fn lines(script: &str, others: &[(&str, &str)]) -> Vec<usize> {
        let scene = scene();
        let mut files = vec![("a.gd", script), ("a.tscn", &scene), ("hud.tscn", HUD)];
        files.extend_from_slice(others);
        let found = project_findings(&RULE, &files);
        found.into_iter().map(|(_, line)| line).collect()
    }

    const GONE: &str = "func f():\n\t$Gone.show()\n";

    #[test]
    fn reports() {
        let source = "func f():\n\t$Gone.show()\n\t$Box/Gone.show()\n\t%Gone.show()\n\
                      \t$\"Box/Titel\".show()\n\tget_node(\"Gone\").show()\n\t$Hud/Gone.show()\n\
                      \tself.get_node(\"%Title\").show()\n";
        assert_eq!(lines(source, &[]), [2, 3, 4, 5, 6, 7, 8]);
        // Every scene that uses the script lacks it.
        let other = format!("{EXT}[node name=\"B\" type=\"Node\"]\nscript = ExtResource(\"s\")\n");
        assert_eq!(lines(GONE, &[("b.tscn", &other)]), [2]);
    }

    /// Code that moves, names or scripts nodes: gdrigor cannot follow it.
    #[test]
    fn stays_quiet_when_code_moves_or_names_nodes() {
        for script in [
            // Moved or copied: the name is a node of the scene.
            "func f(o):\n\t$Box/Title.reparent($Hud)\n\t$Hud/Title.show()\n",
            "func f(o):\n\t$Box.remove_child($Box/Title)\n\t$Hud.add_child(o)\n\t$Hud/Title.show()\n",
            "func f(o):\n\t$Box.call_deferred(\"remove_child\", o)\n\t$Hud/Title.show()\n",
            "func f(o):\n\to.replace_by(o)\n\t$Hud/Title.show()\n",
            "func f(o):\n\t$Hud.add_child($Box/Title.duplicate())\n\t$Hud/Title.show()\n",
            // Names made by code.
            "func f(n):\n\tn.name = \"My Node\"\n\t$\"My Node\".show()\n",
            "func f(n, i):\n\tn.name = \"Item%d\" % i\n\t$Item1.show()\n",
            "func f(n):\n\tn.set_name(\"Foo\" + str(1))\n\t$Foo1.show()\n",
            "func f(n, v):\n\tn.set_deferred(\"name\", v)\n\t$Foo1.show()\n",
            "func f():\n\tadd_child(Timer.new(), true)\n\t$Timer.start()\n",
            "func f(t):\n\tadd_child.call_deferred(t, true)\n\t$Timer.start()\n",
            "func f(t):\n\tadd_sibling(t, true)\n\t$Timer.start()\n",
            "func f(n):\n\tn.unique_name_in_owner = true\n\t%Gone.show()\n",
        ] {
            assert_eq!(lines(script, &[]), [], "{script}");
        }
        // A script that moves nodes still reports a name that is nowhere.
        let moves = "func f(o):\n\tremove_child(o)\n\t$Gone.show()\n";
        assert_eq!(lines(moves, &[]), [3]);
        let scripts = "const K := preload(\"res://k.gd\")\n\nfunc f(o):\n\to.set_script(K)\n\to.set_script(null)\n\to.set_script(load(\"res://k.gd\"))\n";
        assert_eq!(lines(GONE, &[("b.gd", scripts)]), [2]);
        for other in [
            ("b.gd", "func g(o, s):\n\to.set_script(s)\n"),
            (
                "b.gd",
                "func g(o, n):\n\tload(\"res://x/\" + n + \".gd\").new()\n",
            ),
            (
                "b.gd",
                "func g(o, n):\n\tload(\"res://x/%s.gd\" % n).new()\n",
            ),
            (
                "r.tres",
                "[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\n",
            ),
            ("level.scn", ""),
        ] {
            assert_eq!(lines(GONE, &[other]), [], "{other:?}");
        }
    }

    #[test]
    fn stays_quiet_on_a_unique_name_of_an_editable_instance() {
        let outer = "[gd_scene format=3]\n[ext_resource type=\"Script\" path=\"res://b.gd\" id=\"s\"]\n\
            [ext_resource type=\"PackedScene\" path=\"res://hud.tscn\" id=\"h\"]\n\
            [node name=\"Root\" type=\"Node\"]\n\
            [node name=\"Hud\" parent=\".\" instance=ExtResource(\"h\")]\n\
            [node name=\"Life\" parent=\"Hud\"]\nscript = ExtResource(\"s\")\n\
            [editable path=\"Hud\"]\n";
        let script = "func f():\n\t%Ammo.show()\n";
        let files = [("b.gd", script), ("b.tscn", outer), ("hud.tscn", HUD)];
        assert_eq!(project_findings(&RULE, &files), []);
    }

    #[test]
    fn deep_scenes_are_left_alone() {
        let mut scene =
            format!("{EXT}[node name=\"R\" type=\"Node\"]\nscript = ExtResource(\"s\")\n");
        let mut parent = ".".to_string();
        for _ in 0..3000 {
            for part in ["[node name=\"N\" type=\"Node\" parent=\"", &parent, "\"]\n"] {
                scene.push_str(part);
            }
            parent = if parent == "." {
                "N".into()
            } else {
                parent + "/N"
            };
        }
        let files = [("a.gd", GONE), ("a.tscn", scene.as_str())];
        assert_eq!(project_findings(&RULE, &files), []);
    }

    #[test]
    fn stays_quiet() {
        let source = "@onready var t := $Box/Title\nfunc f():\n\t%Score.show()\n\t$%Score.show()\n\
                      \t$Hud/Life.show()\n\t$Hud/%Ammo.show()\n\t$\"..\".show()\n\
                      \t$\"../Gone\".show()\n\t$\"/root/Gone\".show()\n\tother.get_node(\"Gone\")\n\
                      \tget_node_or_null(\"Maybe\")\n\t$Maybe/Child.show()\n\tif has_node(^\"Other\"):\n\t\t$Other.show()\n\
                      \nclass Inner:\n\tfunc g():\n\t\t$Gone.show()\n";
        assert_eq!(lines(source, &[]), []);
        // One of its scenes has it, also one that adds a node to an instance.
        let has = format!(
            "{EXT}[node name=\"B\" type=\"Node\"]\nscript = ExtResource(\"s\")\n\
             [node name=\"Gone\" type=\"Node\" parent=\".\"]\n"
        );
        assert_eq!(lines(GONE, &[("b.tscn", &has)]), []);
        for script in [
            "@tool\nfunc f():\n\t$Gone.show()\n",
            "func f():\n\tvar n = Node.new()\n\tn.name = \"Gone\"\n\t$Gone.show()\n",
            "func f():\n\t$HudRoot.show()\n",
            "class_name A\nstatic func make():\n\treturn A.new()\nfunc f():\n\t$Gone.show()\n",
        ] {
            assert_eq!(lines(script, &[]), [], "{script}");
        }
        for other in [
            // The script is also put on nodes by code.
            ("b.gd", "func g(n):\n\tn.set_script(load(\"res://a.gd\"))\n"),
            // Another script extends it, and no scene uses that one.
            ("b.gd", "extends \"a.gd\"\n"),
            (
                "b.gd",
                "class C extends \"res://x.gd\":\n\tpass\nvar s = preload(\"a.gd\")\n",
            ),
            // A scene that cannot be read names it.
            ("b.tscn", "[gd_scene\n[ext_resource path=\"res://a.gd\"]\n"),
            ("project.godot", "[autoload]\nA=\"*res://a.gd\"\n"),
            (
                "b.tscn",
                "[gd_scene format=3]\n[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\n\
                 [node name=\"B\" type=\"Node\"]\nkind = ExtResource(\"1\")\n",
            ),
        ] {
            assert_eq!(lines(GONE, &[other]), [], "{other:?}");
        }
        // No scene uses the script, or the node is in an instance that cannot be read.
        assert_eq!(project_findings(&RULE, &[("a.gd", GONE)]), []);
        let script = ("a.gd", "func f():\n\t$Hud/Gone.show()\n");
        let scene = scene();
        assert_eq!(project_findings(&RULE, &[script, ("a.tscn", &scene)]), []);
    }

    /// A node name cannot hold a `.`: such a string is no proof that code makes the node.
    #[test]
    fn a_string_that_cannot_name_a_node_makes_none() {
        let script = "var file := \"Gone.png\"\nfunc f():\n\t$\"Gone.png\".show()\n";
        assert_eq!(lines(script, &[]), [3]);
    }
}

//! A `$Path` or `%Name` that no scene using the script has: `null` at run time.
//!
//! Only when every node that gets this script is known: a script that code loads or creates, or
//! that no scene uses, is never judged.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use gdsyntax::ast::{self, AstNode, AttributeExpr, Class, Expr, GetNodeExpr, Literal, NameRef};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{
    Context, call_with_argument, is_call_to, literal, nodes, receiver_code, string_content,
    string_value,
};
use crate::index::Index;
use crate::project::{Base, Project, Script};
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
    if missing.is_empty() || is_tool(cx) {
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
    missing.retain(|(_, path)| {
        !found(path)
            && !guards.iter().any(|g| within(path, g) || within(g, path))
            && !made_by_code(project, first_missing(path, &found))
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

/// See `Script::made_names`: a string that only reads a node does not make one.
pub fn made_names(index: &Index) -> HashSet<String> {
    let reads =
        |l: &Literal| call_with_argument(l.syntax()).is_some_and(|c| is_call_to(&c, &LOOKUPS));
    nodes::<Literal>(index, SyntaxKind::LITERAL)
        .filter(|l| !reads(l))
        .filter_map(|l| string_value(Expr::Literal(l)))
        .filter(|text| !text.is_empty() && !text.contains(['/', ' ', '.', '%']))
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
            paths.insert(path);
            while path != "." {
                path = path.rsplit_once('/').map_or(".", |(parent, _)| parent);
                paths.insert(path);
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
}

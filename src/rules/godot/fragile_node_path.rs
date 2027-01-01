//! A path that climbs up or starts at the root breaks as soon as the tree moves.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, GetNodeExpr};
use gdsyntax::literal::LiteralValue;

use super::report;
use crate::context::{Context, literal};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "fragile-node-path",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let mut judge = |node: &gdsyntax::SyntaxNode, path: String| {
        let from_root = path
            .strip_prefix("/root/")
            .is_some_and(|rest| !is_autoload(cx, rest.split('/').next().unwrap_or(rest)));
        if from_root || path.split('/').any(|s| s == "..") {
            report(
                findings,
                node,
                format!("`{path}` depends on the shape of the tree: use an `@export` or a signal"),
            );
        }
    };
    for g in cx.nodes::<GetNodeExpr>(SyntaxKind::GET_NODE) {
        if let Some(path) = g.path() {
            judge(g.syntax(), path);
        }
    }
    for call in cx.calls(&["get_node", "get_node_or_null", "has_node"]) {
        let path = call.arguments().next().and_then(literal);
        if let Some(
            LiteralValue::String(path)
            | LiteralValue::StringName(path)
            | LiteralValue::NodePath(path),
        ) = path
        {
            judge(call.syntax(), path);
        }
    }
}

/// An autoload stays under the root. Reads `project.godot`, so only ask for a `/root/` path.
fn is_autoload(cx: &Context, name: &str) -> bool {
    std::fs::read_to_string(cx.project.root.join("project.godot"))
        .is_ok_and(|p| declares_autoload(&p, name))
}

fn declares_autoload(project: &str, name: &str) -> bool {
    project
        .lines()
        .skip_while(|l| l.trim() != "[autoload]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .any(|l| l.split('=').next() == Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for path in [
            "$\"../Game\"",
            "$\"/root/Game/Map\"",
            "get_node(\"../../Game\")",
            "get_node_or_null(^\"/root/Game\")",
            "$\"..\"",
            "get_node(\"..\")",
        ] {
            let source = format!("func f():\n\tvar a = {path}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for path in [
            "$Box/Title",
            "%Title",
            "get_node(\"Box\")",
            "get_node(path)",
            "get_parent()",
        ] {
            let source = format!("func f():\n\tvar a = {path}\n");
            assert_eq!(findings(&RULE, &source), [0usize; 0], "{source}");
        }
    }

    #[test]
    fn autoloads() {
        let project = "[application]\nGame=1\n\n[autoload]\n\nSounds=\"*res://sounds.gd\"\n\n[display]\nX=1\n";
        assert!(declares_autoload(project, "Sounds"));
        assert!(!declares_autoload(project, "Game"));
        assert!(!declares_autoload(project, "X"));
    }
}

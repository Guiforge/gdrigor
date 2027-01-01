//! A path that climbs up or starts at the root breaks as soon as the tree moves.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, GetNodeExpr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, literal};
use crate::rules::{Finding, Rule, report};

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
    cx.project
        .section("[autoload]")
        .iter()
        .any(|(a, _)| a == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, run};
    use std::fs;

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
            assert_eq!(findings(&RULE, &source), [2], "{source}");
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
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }

    #[test]
    fn autoloads() {
        let root = std::env::temp_dir().join(format!("gdrigor-autoload-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let project = "[application]\nGame=1\n\n[autoload]\n\nSounds=\"*res://sounds.gd\"\n\n[display]\nX=1\n";
        fs::write(root.join("project.godot"), project).unwrap();
        let source =
            "func f():\n\t$\"/root/Sounds/A\".g()\n\t$\"/root/Game\".g()\n\t$\"/root/X\".g()\n";
        let (found, _) = run(&[&RULE], &[("a.gd", source)], &root);
        let lines: Vec<_> = found.iter().map(|d| d.line).collect();
        assert_eq!(lines, [3, 4]);
        fs::remove_dir_all(&root).unwrap();
    }
}

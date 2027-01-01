//! An input action that `project.godot` does not know: Godot only says so at run time.

use std::fs;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{CallExpr, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, called_name, nodes, receiver_code, start};
use crate::index::Index;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "unknown-input-action",
    skip_tests: false,
    check,
};

/// Method, number of leading arguments that are actions, whether only `Input` has it.
const METHODS: [(&str, usize, bool); 9] = [
    ("is_action", 1, false),
    ("is_action_pressed", 1, false),
    ("is_action_released", 1, false),
    ("is_action_just_pressed", 1, false),
    ("is_action_just_released", 1, false),
    ("get_action_strength", 1, false),
    ("get_action_raw_strength", 1, false),
    ("get_axis", 2, true),
    ("get_vector", 4, true),
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let mut declared: Option<Vec<String>> = None;
    for call in cx.calls(&METHODS.map(|m| m.0)) {
        let Some(&(method, count, input_only)) = METHODS
            .iter()
            .find(|m| called_name(&call).as_deref() == Some(m.0))
        else {
            continue;
        };
        // A function of the project with this name is not the engine's.
        if input_only && receiver_code(&call).as_deref() != Some("Input")
            || cx.project.declares_function(method)
        {
            continue;
        }
        for argument in call.arguments().take(count) {
            let Some(action) = text(&argument) else {
                continue;
            };
            let declared = declared.get_or_insert_with(|| declared_actions(cx));
            let added = |a: &String| *a == action || a == "*";
            if action.starts_with("ui_")
                || declared.contains(&action)
                || cx
                    .project
                    .scripts
                    .iter()
                    .any(|s| s.actions.iter().any(added))
            {
                continue;
            }
            findings.push(Finding {
                offset: start(argument.syntax()),
                message: format!(
                    "action `{action}` is not in `project.godot`: fix the name, or add it to the \
                     input map"
                ),
            });
        }
    }
}

fn text(e: &Expr) -> Option<String> {
    let Expr::Literal(l) = e else { return None };
    match l.value()? {
        LiteralValue::String(s) | LiteralValue::StringName(s) => Some(s),
        _ => None,
    }
}

/// The names in the `[input]` section of `project.godot`.
fn declared_actions(cx: &Context) -> Vec<String> {
    let project = fs::read_to_string(cx.project.root.join("project.godot")).unwrap_or_default();
    project
        .lines()
        .skip_while(|l| l.trim() != "[input]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once("={"))
        .map(|(name, _)| name.trim().trim_matches('"').to_string())
        .collect()
}

/// The names given to `InputMap.add_action`, `*` for a computed one.
pub fn added_actions(index: &Index) -> Vec<String> {
    if !index.names.contains_key("add_action") {
        return Vec::new();
    }
    nodes::<CallExpr>(index, SyntaxKind::CALL)
        .filter(|c| called_name(c).as_deref() == Some("add_action"))
        .map(|c| {
            c.arguments()
                .next()
                .and_then(|e| text(&e))
                .unwrap_or_else(|| "*".to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::run;

    #[test]
    fn reports() {
        let root = std::env::temp_dir().join(format!("gdrigor-action-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("project.godot"),
            "[input]\n\njump={\n\"deadzone\": 0.5\n}\n\"a b\"={\n}\n\n[other]\nfake={\n}\n",
        )
        .unwrap();
        let lines = |files: &[(&str, &str)]| {
            let (found, _) = run(&[&RULE], files, &root);
            found.iter().map(|d| d.line).collect::<Vec<_>>()
        };
        let source = "func f(e):\n\te.is_action_pressed(\"jump\")\n\te.is_action(&\"jumpp\")\n\
                      \tInput.get_axis(\"fake\", \"a b\")\n\tInput.is_action_pressed(\"ui_cancel\")\n\
                      \tother.get_vector(\"x\", \"y\", \"z\", \"t\")\n\te.is_action(action)\n";
        assert_eq!(lines(&[("a.gd", source)]), [3, 4]);
        let added = "func g():\n\tInputMap.add_action(\"jumpp\")\n";
        assert_eq!(lines(&[("a.gd", source), ("b.gd", added)]), [4]);
        let computed = "func g(n):\n\tInputMap.add_action(n)\n";
        assert!(lines(&[("a.gd", source), ("b.gd", computed)]).is_empty());
        let own = "func is_action(a):\n\tpass\n";
        assert_eq!(lines(&[("a.gd", source), ("b.gd", own)]), [4]);
        fs::remove_dir_all(&root).unwrap();
    }
}

//! An input action that `project.godot` does not know: Godot only says so at run time.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::CallExpr;

use crate::context::{Context, is_call_to, nodes, receiver_code, start, string_value};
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
    let mut declared: Option<Vec<(String, String)>> = None;
    for call in cx.calls(&METHODS.map(|m| m.0)) {
        let Some(&(method, count, input_only)) = METHODS.iter().find(|m| is_call_to(&call, &[m.0]))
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
            let offset = start(argument.syntax());
            let Some(action) = string_value(argument) else {
                continue;
            };
            let declared = declared.get_or_insert_with(|| cx.project.section("[input]"));
            let added = |a: &String| *a == action || a == "*";
            if action.starts_with("ui_")
                || declared.iter().any(|(name, _)| *name == action)
                || cx
                    .project
                    .scripts
                    .iter()
                    .any(|s| s.actions.iter().any(added))
            {
                continue;
            }
            findings.push(Finding {
                fix: Vec::new(),
                offset,
                message: format!(
                    "action `{action}` is not in `project.godot`: fix the name, or add it to the \
                     input map"
                ),
            });
        }
    }
}

/// The first argument of each call to this method, `*` for a computed one.
pub fn added_names(index: &Index, method: &str) -> Vec<String> {
    if !index.names.contains_key(method) {
        return Vec::new();
    }
    nodes::<CallExpr>(index, SyntaxKind::CALL)
        .filter(|c| is_call_to(c, &[method]))
        .map(|c| {
            c.arguments()
                .next()
                .and_then(string_value)
                .unwrap_or_else(|| "*".to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::run;
    use std::fs;

    /// The lines reported in `a.gd`, in a project with the actions `jump` and `a b`.
    fn lines(name: &str, source: &str, other: &str) -> Vec<usize> {
        let root = std::env::temp_dir().join(format!("gdrigor-{name}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("project.godot"),
            "[input]\n\njump={\n\"deadzone\": 0.5\n}\n\"a b\"={\n}\n\n[other]\nfake={\n}\n",
        )
        .unwrap();
        let (found, _) = run(&[&RULE], &[("a.gd", source), ("b.gd", other)], &root);
        fs::remove_dir_all(&root).unwrap();
        found.iter().map(|d| d.line).collect()
    }

    const TYPO: &str = "func f(e):\n\te.is_action(&\"jumpp\")\n";

    #[test]
    fn reports() {
        let source = "func f(e):\n\te.is_action(&\"jumpp\")\n\tInput.get_axis(\"fake\", \"a b\")\n";
        assert_eq!(lines("action", source, ""), [2, 3]);
        let other = "func g():\n\tInputMap.add_action(\"jumpo\")\n";
        assert_eq!(lines("action-other", TYPO, other), [2]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(e):\n\te.is_action_pressed(\"jump\")\n\te.is_action(\"a b\")\n\
                      \tInput.is_action_pressed(\"ui_cancel\")\n\
                      \tother.get_vector(\"x\", \"y\", \"z\", \"t\")\n\te.is_action(action)\n";
        assert_eq!(lines("action-quiet", source, ""), []);
        for other in [
            "func g():\n\tInputMap.add_action(\"jumpp\")\n",
            "func g(n):\n\tInputMap.add_action(n)\n",
            "func is_action(a):\n\tpass\n",
        ] {
            assert_eq!(lines("action-added", TYPO, other), [], "{other}");
        }
    }
}

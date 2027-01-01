//! Loading or searching every frame costs every frame.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Func};

use super::{descendants_outside_lambdas, is_load, runs_every_frame, under_one_time_guard};
use crate::context::{Context, constant_string, is_call_to};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "load-in-process",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for f in cx.nodes::<Func>(SyntaxKind::FUNC).filter(runs_every_frame) {
        for call in descendants_outside_lambdas::<CallExpr>(f.syntax()) {
            // `load(queue.pop_front())` may load each file once.
            let is_fixed = || {
                let path = call.arguments().next();
                path.is_some_and(|p| constant_string(cx, p).is_some())
            };
            let (what, advice) = if is_load(&call) && is_fixed() {
                (
                    "load",
                    "keep the resource, or `preload` it unless that file loads this one",
                )
            } else if is_call_to(&call, &["find_child"]) {
                ("find_child", "keep the node in an `@onready` variable")
            } else {
                continue;
            };
            if !under_one_time_guard(call.syntax()) {
                let again = f.name().map(|n| n.text().to_string()).unwrap_or_default();
                let message =
                    format!("`{what}` in `{again}`, which runs again and again: {advice}");
                report(findings, call.syntax(), message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    #[test]
    fn reports() {
        for (source, line) in [
            ("func _process():\n\tvar a = load(\"res://a\")\n", 2),
            (
                "func _draw():\n\tvar a = ResourceLoader.load(\"res://a\")\n",
                2,
            ),
            (
                "func _physics_process():\n\tfind_child(\"A\", true, false)\n",
                2,
            ),
            (
                "func _draw():\n\tif other == null:\n\t\tpass\n\tvar a = load(\"res://a\")\n",
                4,
            ),
            ("const A := \"res://a\"\nfunc _process():\n\tload(A)\n", 3),
            (
                "func _draw():\n\tif tex != null:\n\t\ttex = load(\"res://a\")\n",
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    /// Two scenes whose scripts `preload` each other do not load.
    #[test]
    fn advice_warns_about_a_cycle() {
        let message = &messages(&RULE, "func _process():\n\tvar a = load(\"res://a\")\n")[0];
        assert!(
            message.contains("unless that file loads this one"),
            "{message}"
        );
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func _ready():\n\tvar a = load(\"res://a\")\n",
            // Each path comes once.
            "func _process():\n\tif queue:\n\t\tsound.stream = load(queue.pop_front())\n",
            // A quick lookup, and the group changes.
            "func _process():\n\tvar a = get_tree().get_nodes_in_group(\"a\")\n",
            "func _process():\n\tvar a = cfg.load(\"res://a\")\n",
            "func _draw():\n\ts.connect(func(): load(\"res://a\"))\n",
            "func _draw():\n\tvar a = preload(\"res://a.png\")\n",
            "func _draw():\n\tif tex == null:\n\t\ttex = load(\"res://a\")\n",
            "func _process():\n\tif a and Input.is_action_just_pressed(\"b\"):\n\t\ttex = load(\"res://a\")\n",
            "func _process():\n\tif a:\n\t\tpass\n\telif Input.is_action_just_released(\"b\"):\n\t\ttex = load(\"res://a\")\n",
            "func _draw():\n\tif not tex:\n\t\ttex = load(\"res://a\")\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

//! A UI resource built every frame is thrown away at once.

use gdsyntax::ast::{AstNode, CallExpr, Func};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{descendants_outside_lambdas, runs_every_frame, under_one_time_guard};
use crate::context::{Context, is_call_to, receiver_code};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "allocation-in-draw",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for f in cx.nodes::<Func>(SyntaxKind::FUNC).filter(runs_every_frame) {
        for call in descendants_outside_lambdas::<CallExpr>(f.syntax()) {
            if !is_call_to(&call, &["new"]) {
                continue;
            }
            let Some(kind) = receiver_code(&call).filter(|k| is_ui_resource(k)) else {
                continue;
            };
            // Godot keeps what `_draw` drew until `queue_redraw`: only a loop makes many.
            let when = if f.name().is_none_or(|n| n.text() != "_draw") {
                "every frame"
            } else if in_loop(call.syntax()) {
                "at every turn of the loop"
            } else {
                continue;
            };
            if !under_one_time_guard(call.syntax()) {
                report(
                    findings,
                    call.syntax(),
                    format!("new `{kind}` {when}: create it once and keep it"),
                );
            }
        }
    }
}

fn in_loop(node: &SyntaxNode) -> bool {
    node.ancestors()
        .any(|a| matches!(a.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT))
}

fn is_ui_resource(kind: &str) -> bool {
    // `TextureRect` and its cousins are nodes, not images.
    let node = ["Rect", "Button", "ProgressBar"]
        .iter()
        .any(|suffix| kind.ends_with(suffix));
    kind.starts_with("StyleBox") || kind.starts_with("Font") || (kind.contains("Texture") && !node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (source, line) in [
            (
                "func _draw():\n\tfor i in 3:\n\t\tvar s := StyleBoxFlat.new()\n",
                3,
            ),
            ("func _process(d):\n\tfont = FontVariation.new()\n", 2),
            (
                "func _process(d):\n\tif s == null:\n\t\tpass\n\telse:\n\t\ts = StyleBoxFlat.new()\n",
                5,
            ),
            (
                "func _physics_process(d):\n\tif a:\n\t\tdraw_texture(GradientTexture2D.new(), v)\n",
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func _ready():\n\tvar s := StyleBoxFlat.new()\n",
            // Godot keeps the drawing until `queue_redraw`.
            "func _draw():\n\tvar s := StyleBoxFlat.new()\n",
            "func _process(d):\n\tif style == null:\n\t\tstyle = StyleBoxFlat.new()\n",
            "func _process(d):\n\tif not style:\n\t\tstyle = StyleBoxFlat.new()\n",
            "func _process(d):\n\tvar r := TextureRect.new()\n\tvar o := Thing.new()\n",
            "func _process(d):\n\ts.connect(func(): StyleBoxFlat.new())\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

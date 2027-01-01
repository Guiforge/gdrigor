//! A UI resource built every frame is thrown away at once.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Func};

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
            if !under_one_time_guard(call.syntax()) {
                report(
                    findings,
                    call.syntax(),
                    format!("new `{kind}` every frame: create it once and keep it"),
                );
            }
        }
    }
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
            ("func _draw():\n\tvar s := StyleBoxFlat.new()\n", 2),
            ("func _process(d):\n\tfont = FontVariation.new()\n", 2),
            (
                "func _draw():\n\tif s == null:\n\t\tpass\n\telse:\n\t\ts = StyleBoxFlat.new()\n",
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
            "func _draw():\n\tif style == null:\n\t\tstyle = StyleBoxFlat.new()\n",
            "func _draw():\n\tif not style:\n\t\tstyle = StyleBoxFlat.new()\n",
            "func _draw():\n\tvar r := TextureRect.new()\n\tvar o := Thing.new()\n",
            "func _draw():\n\ts.connect(func(): StyleBoxFlat.new())\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

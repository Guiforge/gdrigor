//! A UI resource built every frame is thrown away at once.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Func};

use super::{direct_children, under_null_guard};
use crate::context::{Context, called_name, receiver_code};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "allocation-in-draw",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for f in cx.nodes::<Func>(SyntaxKind::FUNC) {
        if f.name()
            .is_none_or(|n| !matches!(n.text(), "_process" | "_physics_process" | "_draw"))
        {
            continue;
        }
        for call in direct_children::<CallExpr>(f.syntax()) {
            if called_name(&call).as_deref() != Some("new") {
                continue;
            }
            let Some(kind) = receiver_code(&call).filter(|k| is_ui_resource(k)) else {
                continue;
            };
            if !under_null_guard(call.syntax()) {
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
        for source in [
            "func _draw():\n\tvar s := StyleBoxFlat.new()\n",
            "func _process(d):\n\tfont = FontVariation.new()\n",
            "func _draw():\n\tif s == null:\n\t\tpass\n\telse:\n\t\ts = StyleBoxFlat.new()\n",
            "func _physics_process(d):\n\tif a:\n\t\tdraw_texture(GradientTexture2D.new(), v)\n",
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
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
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

//! Loading or searching every frame costs every frame.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Expr, Func};

use super::{direct_children, under_null_guard};
use crate::context::{Context, called_name, receiver_code};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "load-in-process",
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
            let message = match called_name(&call).as_deref() {
                Some("load")
                    if matches!(call.callee(), Some(Expr::Name(_)))
                        || receiver_code(&call).as_deref() == Some("ResourceLoader") =>
                {
                    "`load` every frame: use `preload` or keep the resource"
                }
                Some("find_child") => {
                    "`find_child` every frame: keep the node in an `@onready` variable"
                }
                Some("get_nodes_in_group") => {
                    "`get_nodes_in_group` every frame: keep the list up to date in a member"
                }
                _ => continue,
            };
            if !under_null_guard(call.syntax()) {
                report(findings, call.syntax(), message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            "func _process():\n\tvar a = load(p)\n",
            "func _draw():\n\tvar a = ResourceLoader.load(p)\n",
            "func _physics_process():\n\tfind_child(\"A\", true, false)\n",
            "func _process():\n\tfor n in get_tree().get_nodes_in_group(\"a\"):\n\t\tpass\n",
            "func _draw():\n\tif other == null:\n\t\tpass\n\tvar a = load(p)\n",
            "func _draw():\n\tif tex != null:\n\t\ttex = load(p)\n",
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func _ready():\n\tvar a = load(p)\n",
            "func _process():\n\tvar a = cfg.load(p)\n",
            "func _draw():\n\ts.connect(func(): load(p))\n",
            "func _draw():\n\tvar a = preload(\"res://a.png\")\n",
            "func _draw():\n\tif tex == null:\n\t\ttex = load(p)\n",
            "func _draw():\n\tif not tex:\n\t\ttex = load(p)\n",
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

//! `_process` runs again every frame, so its coroutines overlap.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, AwaitExpr, CallExpr, Func, IfStmt};
use gdsyntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use super::{descendants_of, descendants_outside_lambdas};
use crate::context::{Context, bool_value, code, start, strip_self};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "await-in-process",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for f in cx.nodes::<Func>(SyntaxKind::FUNC) {
        let switch_off = match f.name().as_ref().map(SyntaxToken::text) {
            Some("_process") => "set_process ( false )",
            Some("_physics_process") => "set_physics_process ( false )",
            _ => continue,
        };
        for wait in descendants_outside_lambdas::<AwaitExpr>(f.syntax()) {
            let offset = start(wait.syntax());
            let stopped = descendants_of::<CallExpr>(f.syntax())
                .any(|c| start(c.syntax()) < offset && strip_self(&code(c.syntax())) == switch_off);
            if !stopped && !is_behind_flag(&f, offset) {
                report(
                    findings,
                    wait.syntax(),
                    "`await` in a function called every frame: set a flag first, or start it \
                     from a signal",
                );
            }
        }
    }
}

/// A variable tested by an `if` and set to `true`, both before the wait.
fn is_behind_flag(f: &Func, wait: usize) -> bool {
    let before = |n: &SyntaxNode| start(n) < wait;
    descendants_of::<Assignment>(f.syntax())
        .filter(|a| before(a.syntax()) && a.op() == Some(AssignOp::Assign))
        .filter(|a| a.value().and_then(bool_value) == Some(true))
        .filter_map(|a| a.target())
        .any(|flag| {
            let flag = code(flag.syntax());
            descendants_of::<IfStmt>(f.syntax())
                .filter_map(|i| i.condition())
                .filter(|c| before(c.syntax()))
                .any(|c| {
                    let mut nodes = c.syntax().descendants();
                    nodes.any(|n| strip_self(&code(&n)) == strip_self(&flag))
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (source, line) in [
            ("func _process():\n\tawait x.done\n", 2),
            ("func _physics_process():\n\tif a:\n\t\tawait x.done\n", 3),
            (
                "func _process():\n\tif a:\n\t\treturn\n\tb = true\n\tawait x.done\n",
                5,
            ),
            // Another variable whose name ends like the flag.
            (
                "func _process():\n\tif myself.busy:\n\t\treturn\n\tmybusy = true\n\tawait x.done\n",
                5,
            ),
            // Switches off the other callback: `_process` keeps running.
            (
                "func _process():\n\tset_physics_process(false)\n\tawait x.done\n",
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func elsewhere():\n\tawait x.done\n",
            "func _process():\n\tbutton.pressed.connect(func(): await x.done)\n",
            "func _process():\n\tif busy:\n\t\treturn\n\tbusy = true\n\tawait x.done\n\tbusy = false\n",
            "func _process():\n\tif self.busy:\n\t\treturn\n\tself.busy = true\n\tawait x.done\n",
            "func _process():\n\tif busy:\n\t\treturn\n\tself.busy = true\n\tawait x.done\n",
            "func _process():\n\tset_process(false)\n\tawait x.done\n\tset_process(true)\n",
            "func _physics_process():\n\tset_physics_process(false)\n\tawait x.done\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

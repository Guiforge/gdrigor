//! `_process` runs again every frame, so its coroutines overlap.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, AwaitExpr, CallExpr, ElifClause, Func, IfStmt};
use gdsyntax::{SyntaxKind, SyntaxToken};

use super::{descendants_of, descendants_outside_lambdas};
use crate::context::{Context, code, start, strip_self};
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

/// A variable tested by an `if`, then given a new value, then the wait.
fn is_behind_flag(f: &Func, wait: usize) -> bool {
    descendants_of::<Assignment>(f.syntax())
        // `a = await x.get_a()` only sets `a` after the wait.
        .filter(|a| usize::from(a.syntax().text_range().end()) <= wait)
        .filter(|a| a.op() == Some(AssignOp::Assign))
        .filter_map(|a| Some((start(a.syntax()), a.target()?)))
        .any(|(change, flag)| {
            let flag = code(flag.syntax());
            let ifs = descendants_of::<IfStmt>(f.syntax()).filter_map(|i| i.condition());
            let elifs = descendants_of::<ElifClause>(f.syntax()).filter_map(|e| e.condition());
            ifs.chain(elifs)
                .filter(|c| start(c.syntax()) < change)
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
            // All of these come too late.
            (
                "func _process():\n\tawait x.done\n\tset_process(false)\n",
                2,
            ),
            (
                "func _process():\n\tif busy:\n\t\treturn\n\tawait x.done\n\tbusy = true\n",
                4,
            ),
            (
                "func _process():\n\tbusy = true\n\tawait x.done\n\tif busy:\n\t\tpass\n",
                3,
            ),
            (
                "func _process():\n\tif not a:\n\t\ta = await x.get_a()\n",
                3,
            ),
            // `a` changes on every frame: testing it afterwards guards nothing.
            (
                "func _process():\n\ta = axis()\n\tif a:\n\t\tpass\n\tawait x.done\n",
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
            "func _process():\n\tif ready:\n\t\tready = false\n\t\tawait x.done\n\t\tready = true\n",
            "func _process():\n\tif a:\n\t\tpass\n\telif state == IDLE:\n\t\tstate = BUSY\n\t\tawait x.done\n",
            "func _process():\n\tset_process(false)\n\tawait x.done\n\tset_process(true)\n",
            "func _physics_process():\n\tset_physics_process(false)\n\tawait x.done\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

//! `_process` runs again every frame, so its coroutines overlap.

use gdsyntax::ast::{
    AssignOp, Assignment, AstNode, AwaitExpr, CallExpr, ElifClause, Expr, Func, IfStmt,
};
use gdsyntax::{SyntaxKind, SyntaxToken};

use super::{descendants_of, descendants_outside_lambdas, under_just_pressed};
use crate::context::{Context, called_name, code, start, strip_self};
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
            if !stopped
                && !waits_for_next_frame(&wait)
                && !under_just_pressed(wait.syntax())
                && !is_behind_flag(cx, &f, &wait)
                && !returns_without_press(&f, offset)
            {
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

/// `if not Input.is_action_just_pressed("a"): return` before the wait.
fn returns_without_press(f: &Func, wait: usize) -> bool {
    descendants_of::<IfStmt>(f.syntax())
        .filter(|i| usize::from(i.syntax().text_range().end()) <= wait)
        .filter(|i| {
            i.body().is_some_and(|b| {
                let mut parts = b.syntax().children();
                parts.any(|s| s.kind() == SyntaxKind::RETURN_STMT)
            })
        })
        .filter_map(|i| i.condition())
        .map(|c| code(c.syntax()))
        .any(|c| c.starts_with("not ") && c.contains("action_just_"))
}

/// Over before the next call: these waits do not pile up.
fn waits_for_next_frame(wait: &AwaitExpr) -> bool {
    let signal = wait.operand().map(|o| code(o.syntax()));
    signal.is_some_and(|s| s.ends_with(". process_frame") || s.ends_with(". physics_frame"))
}

/// A variable tested by an `if`, then given a new value, then the wait. The function that we wait
/// for may also change it.
fn is_behind_flag(cx: &Context, f: &Func, wait: &AwaitExpr) -> bool {
    let called = match wait.operand() {
        Some(Expr::Call(call)) => called_name(&call),
        _ => None,
    };
    let wait = start(wait.syntax());
    let in_called = cx
        .nodes::<Func>(SyntaxKind::FUNC)
        .filter(|f| f.name().map(|n| n.text().to_string()) == called)
        .flat_map(|f| descendants_of::<Assignment>(f.syntax()).collect::<Vec<_>>())
        .map(|a| (wait, a));
    descendants_of::<Assignment>(f.syntax())
        // `a = await x.get_a()` only sets `a` after the wait.
        .filter(|a| usize::from(a.syntax().text_range().end()) <= wait)
        .map(|a| (start(a.syntax()), a))
        .chain(in_called)
        .filter(|(_, a)| a.op() == Some(AssignOp::Assign))
        .filter_map(|(change, a)| Some((change, a.target()?)))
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
            (
                "func _process():\n\tif not hit:\n\t\tawait land(1)\nfunc land(_a):\n\tawait x.done\n",
                3,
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
            // The next frame comes before a second wait.
            "func _process():\n\tawait get_tree().process_frame\n\tf()\n",
            "func _process():\n\tif Global.any_action_just_pressed(\"a\"):\n\t\tawait x.done\n",
            // The function called changes the flag.
            "func _process():\n\tif not hit:\n\t\tawait land(1)\nfunc land(_a):\n\thit = true\n\tawait x.done\n",
            "func _process():\n\tset_process(false)\n\tawait x.done\n\tset_process(true)\n",
            "func _physics_process():\n\tset_physics_process(false)\n\tawait x.done\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn stays_quiet_after_returning_without_a_press() {
        let source =
            |test: &str| format!("func _process(_d):\n\tif {test}:\n\t\treturn\n\tawait fade()\n");
        let press = "not Input.is_action_just_pressed(\"a\")";
        assert_eq!(findings(&RULE, &source(press)), []);
        for test in ["not visible", "Input.is_action_just_pressed(\"a\")"] {
            assert_eq!(findings(&RULE, &source(test)), [4], "{test}");
        }
    }
}

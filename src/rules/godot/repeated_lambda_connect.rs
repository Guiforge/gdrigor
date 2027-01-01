//! Each lambda is a new `Callable`: connecting again stacks one more call, without any error.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryOp, CallExpr, Expr, Func, IfStmt, ParamList};

use super::sources;
use crate::context::{
    Context, called_name, code, enclosing_named_function, receiver, strip_parens,
};
use crate::rules::{Finding, Rule, report};

// Setup functions (`install`, `wire`...) run once per emitter, so only functions whose name says
// they run again are checked: on a real project, every other hit was a false alarm.
const RERUN_VERBS: &[&str] = &[
    "update",
    "refresh",
    "show",
    "open",
    "rebuild",
    "set",
    "on",
    "process",
    "physics_process",
    "draw",
    "input",
    "unhandled",
    "gui_input",
    "notification",
];

/// Names that start with one of these verbs and yet run once.
const RUN_ONCE: &[&str] = &["set_up", "on_ready"];

pub const RULE: Rule = Rule {
    name: "repeated-lambda-connect",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["connect"]) {
        let mut arguments = call.arguments();
        let lambda = arguments
            .next()
            .is_some_and(|a| matches!(strip_parens(a), Expr::Lambda(_)));
        if !lambda || arguments.any(|a| code(a.syntax()).contains("ONE_SHOT")) {
            continue;
        }
        let Some(f) = enclosing_named_function(call.syntax()) else {
            continue;
        };
        let reruns = f.name().is_some_and(|n| {
            let name = n.text().trim_start_matches('_');
            // Whole words only: `showcase` is not `show`.
            let starts_with = |verb: &&str| {
                name.strip_prefix(*verb)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('_'))
            };
            RERUN_VERBS.iter().any(starts_with) && !RUN_ONCE.iter().any(starts_with)
        });
        // The `x` of `x.signal.connect`; a bare `signal.connect` is a signal of `self`.
        let emitter = match receiver(&call) {
            Some(Expr::Attribute(a)) => a.base(),
            _ => None,
        };
        // `_on_child_added(e)`: the signal usually hands over a different `e` each time.
        let received = f
            .name()
            .is_some_and(|n| n.text().trim_start_matches('_').starts_with("on_"))
            && emitter.as_ref().is_some_and(|e| {
                f.params().iter().flat_map(ParamList::params).any(|p| {
                    p.name()
                        .is_some_and(|n| code(e.syntax()).split(' ').next() == Some(n.text()))
                })
            });
        let returns_on_same = emitter
            .as_ref()
            .is_some_and(|e| returns_on_same(&f, &call, &code(e.syntax())));
        if !reruns || received || returns_on_same || emitter.is_some_and(|e| is_new(&f, &e, 0)) {
            continue;
        }
        if disconnects_first(cx, &f, &call) {
            continue;
        }
        report(
            findings,
            call.syntax(),
            "each call stacks one more connection: connect in `_ready`, where the emitter \
             is created, or with `CONNECT_ONE_SHOT`",
        );
    }
}

/// Whether the function creates the emitter itself; a call that might create it counts as yes.
fn is_new(f: &Func, e: &Expr, depth: u8) -> bool {
    // shortcut: `var a := b; var b := a` loops, so give up after 8 steps.
    if depth > 8 {
        return false;
    }
    let from = |e: &Expr| is_new(f, e, depth + 1);
    match e {
        Expr::Call(c) => {
            let name = called_name(c).unwrap_or_default();
            // A getter returns an existing object: it is new only if its owner is.
            if name.starts_with("get") || name.starts_with("find_") {
                receiver(c).is_some_and(|r| from(&r))
            } else {
                true
            }
        }
        Expr::Cast(c) => c.operand().is_some_and(|o| from(&o)),
        Expr::Attribute(a) => a.base().is_some_and(|b| from(&b)),
        Expr::Name(_) => sources(f.syntax(), &code(e.syntax())).iter().any(from),
        _ => false,
    }
}

/// `if model == m: return` before `model.changed.connect`: a second call with the same emitter
/// stops there.
fn returns_on_same(f: &Func, call: &CallExpr, emitter: &str) -> bool {
    let ifs = f.syntax().descendants().filter_map(IfStmt::cast);
    ifs.filter(|i| i.syntax().text_range().end() < call.syntax().text_range().start())
        .filter(|i| {
            i.body().is_some_and(|b| {
                let mut parts = b.syntax().children();
                parts.any(|s| s.kind() == SyntaxKind::RETURN_STMT)
            })
        })
        .any(|i| {
            let Some(Expr::Binary(b)) = i.condition() else {
                return false;
            };
            let is_emitter = |e: Option<Expr>| e.is_some_and(|e| code(e.syntax()) == emitter);
            b.op() == Some(BinaryOp::Equal) && (is_emitter(b.lhs()) || is_emitter(b.rhs()))
        })
}

/// `x.s.disconnect(c)` before `x.s.connect`, in the same function.
fn disconnects_first(cx: &Context, f: &Func, call: &CallExpr) -> bool {
    let signal = |c: &CallExpr| receiver(c).map(|r| code(r.syntax()));
    let connected = signal(call);
    cx.calls(&["disconnect"]).any(|c| {
        signal(&c) == connected
            && c.syntax().text_range().end() < call.syntax().text_range().start()
            && f.syntax()
                .text_range()
                .contains_range(c.syntax().text_range())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (body, line) in [
            ("s.changed.connect(func(): g())", 2),
            ("changed.connect(func(): g())", 2),
            ("get_tree().process_frame.connect(func(): g())", 2),
            (
                "var b := get_node(\"B\")\n\tb.pressed.connect(func(): g())",
                3,
            ),
            (
                "for c in get_children():\n\t\tc.pressed.connect(func(): g())",
                3,
            ),
        ] {
            let source = format!("func update(s):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [line], "{source}");
        }
        for name in RERUN_VERBS.iter().chain(&["_update_panel"]) {
            let source = format!("func {name}(b):\n\tb.pressed.connect(func(): g())\n");
            assert_eq!(findings(&RULE, &source), [2], "{source}");
        }
        let source = "func _on_pressed():\n\tmember.pressed.connect(func(): g())\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "var b := Button.new()\n\tb.pressed.connect(func(): g())",
            "var b := _button(\"x\")\n\tb.pressed.connect(func(): g())",
            "var m := MenuButton.new()\n\tm.get_popup().id_pressed.connect(func(i): g())",
            "_b = Button.new()\n\t_b.pressed.connect(func(): g())",
            "get_tree().create_timer(1.0).timeout.connect(func(): g())",
            "s.changed.connect(func(): g(), CONNECT_ONE_SHOT)",
            "s.changed.connect(g)",
            // A bound lambda is not seen.
            "member.pressed.connect((func(): g()).bind(1))",
        ] {
            let source = format!("func update(s):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
        for name in [
            "majority",
            "showcase",
            "opener",
            "setup",
            "set_up_signals",
            "_on_ready",
            "_init",
            "_enter_tree",
            "install",
            "wire_up",
            "_on_child_added",
        ] {
            let source = format!("func {name}(b):\n\tb.pressed.connect(func(): g())\n");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }

    #[test]
    fn stays_quiet_when_the_function_disconnects_first() {
        let source = "func refresh(b):\n\tfor c in b.pressed.get_connections():\n\t\tb.pressed.disconnect(c.callable)\n\tb.pressed.connect(func(): pass)\n";
        assert_eq!(findings(&RULE, source), []);
        let source =
            "func refresh(b):\n\tb.toggled.disconnect(g)\n\tb.pressed.connect(func(): pass)\n";
        assert_eq!(findings(&RULE, source), [3]);
    }

    #[test]
    fn stays_quiet_after_returning_on_the_same_emitter() {
        let source = "func set_model(m):\n\tif model == m:\n\t\treturn\n\tmodel = m\n\tmodel.changed.connect(func(): pass)\n";
        assert_eq!(findings(&RULE, source), []);
        let other = "func set_model(m):\n\tif title == m:\n\t\treturn\n\tmodel = m\n\tmodel.changed.connect(func(): pass)\n";
        assert_eq!(findings(&RULE, other), [5]);
    }
}

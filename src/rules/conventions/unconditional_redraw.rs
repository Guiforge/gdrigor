//! A script that asks for a drawing when something changes, and on every frame too, draws for
//! nothing most of the time.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, Func, Stmt};

use crate::context::{Context, code, enclosing_function, is_call_to, receiver_code, strip_self};
use crate::project::Kind;
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "unconditional-redraw",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        if function.name().is_none_or(|n| n.text() != "_process") {
            continue;
        }
        let Some(body) = function.body() else {
            continue;
        };
        for statement in body.statements() {
            if let Stmt::Expr(e) = &statement
                && let Some(Expr::Call(call)) = e.expr()
                && is_call_to(&call, &["queue_redraw"])
                // Alone, it most often runs an animation.
                && cx
                    .calls(&["queue_redraw"])
                    .any(|c| c.syntax() != call.syntax() && redrawn(&c) == redrawn(&call))
            {
                report(
                    findings,
                    call.syntax(),
                    "`queue_redraw()` on every frame makes the other calls useless: \
                              remove it, or put it under an `if` that detects the change",
                );
            }
            // `t += delta` first: something changes on every frame.
            let mut parts =
                std::iter::once(statement.syntax().clone()).chain(statement.syntax().children());
            if parts.any(|n| Assignment::cast(n).is_some_and(|a| writes_member(cx, &a))) {
                break;
            }
            // An early return guards everything after it.
            if statement.syntax().descendants().any(|n| {
                n.kind() == SyntaxKind::RETURN_STMT
                    && enclosing_function(&n).as_ref() == Some(function.syntax())
            }) {
                break;
            }
        }
    }
}

/// `t += delta` or `self.t = x`, where `t` is a variable of the script.
fn writes_member(cx: &Context, a: &Assignment) -> bool {
    a.target().is_some_and(|target| {
        let name = strip_self(&code(target.syntax())).to_string();
        let mut all = cx.declarations().iter();
        all.any(|d| d.kind == Kind::Variable && d.name == name)
    })
}

/// The object drawn again, `None` for this one.
fn redrawn(call: &CallExpr) -> Option<String> {
    receiver_code(call).filter(|r| r != "self")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let changed = "\nfunc g():\n\tself.queue_redraw()\n\tui.queue_redraw()\n";
        let source = "func _process(_d: float) -> void:\n\tif a:\n\t\tb()\n\tqueue_redraw()\n\
                      \tui.queue_redraw()\n";
        assert_eq!(findings(&RULE, &format!("{source}{changed}")), [4, 5]);
        let source = "func _process(_d):\n\tvar f := func(): return 1\n\tqueue_redraw()\n";
        assert_eq!(findings(&RULE, &format!("{source}{changed}")), [3]);
    }

    #[test]
    fn stays_quiet() {
        // Nothing else asks for a drawing: an animation, most often.
        let source = "func _process(_d):\n\tqueue_redraw()\n\nfunc g():\n\tui.queue_redraw()\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
        for source in [
            "func _process(_d):\n\tif pulse():\n\t\tqueue_redraw()\n",
            "func _process(_d):\n\tif empty():\n\t\treturn\n\tqueue_redraw()\n",
            "func _process(_d):\n\treturn\n\tqueue_redraw()\n",
            "func _process(_d):\n\tif v != seen:\n\t\tseen = v\n\t\tqueue_redraw()\n",
            "func refresh():\n\tqueue_redraw()\n",
        ] {
            let source = format!("{source}\nfunc g():\n\tqueue_redraw()\n");
            assert_eq!(findings(&RULE, &source), [0; 0], "{source}");
        }
    }

    #[test]
    fn stays_quiet_when_process_moves_a_member() {
        let source = |line: &str| {
            format!(
                "var t := 0.0\nfunc _process(delta):\n\t{line}\n\tqueue_redraw()\n\nfunc hit():\n\tqueue_redraw()\n"
            )
        };
        for line in ["t += delta", "self.t = t + delta"] {
            assert_eq!(findings(&RULE, &source(line)), [], "{line}");
        }
        for line in ["var u := delta", "position.x += delta"] {
            assert_eq!(findings(&RULE, &source(line)), [4], "{line}");
        }
    }
}

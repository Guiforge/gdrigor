//! A script that asks for a drawing when something changes, and on every frame too, draws for
//! nothing most of the time.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Expr, Func, Stmt};

use crate::context::{Context, enclosing_function, is_call_to, receiver_code, start};
use crate::rules::{Finding, Rule};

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
                findings.push(Finding {
                    offset: start(call.syntax()),
                    message: "`queue_redraw()` on every frame makes the other calls useless: \
                              remove it, or put it under an `if` that detects the change"
                        .to_string(),
                });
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
}

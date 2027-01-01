//! `queue_redraw()` on every frame redraws even when nothing changed.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, Func, Stmt};

use crate::context::{Context, called_name, enclosing_function, start};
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
                && called_name(&call).as_deref() == Some("queue_redraw")
            {
                findings.push(Finding {
                    offset: start(call.syntax()),
                    message: "`queue_redraw()` on every frame: put it under an `if` that detects \
                              the change"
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func _process(_d: float) -> void:\n\tif a:\n\t\tb()\n\tqueue_redraw()\n\
                      \tui.queue_redraw()\n";
        assert_eq!(findings(&RULE, source), [4, 5]);
        let source = "func _process(_d):\n\tvar f := func(): return 1\n\tqueue_redraw()\n";
        assert_eq!(findings(&RULE, source), [3]);
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func _process(_d):\n\tif pulse():\n\t\tqueue_redraw()\n",
            "func _process(_d):\n\tif empty():\n\t\treturn\n\tqueue_redraw()\n",
            "func _process(_d):\n\treturn\n\tqueue_redraw()\n",
            "func _process(_d):\n\tif v != seen:\n\t\tseen = v\n\t\tqueue_redraw()\n",
            "func refresh():\n\tqueue_redraw()\n",
        ] {
            assert_eq!(findings(&RULE, source), [0; 0], "{source}");
        }
    }
}

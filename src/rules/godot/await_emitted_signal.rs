//! `await` only hears later emissions: after `s.emit()`, `await s` may never return.

use gdsyntax::ast::{AstNode, AwaitExpr, CallExpr, Expr, ExprStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{descendants_of, report};
use crate::context::{Context, called_name, code, receiver_code, strip_parens, strip_self};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "await-emitted-signal",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for wait in cx.nodes::<AwaitExpr>(SyntaxKind::AWAIT_EXPR) {
        let Some(signal) = wait.operand().map(strip_parens) else {
            continue;
        };
        if !matches!(signal, Expr::Name(_) | Expr::Attribute(_)) {
            continue;
        }
        let signal = code(signal.syntax());
        let signal = strip_self(&signal);
        if emitted_before(wait.syntax(), signal) {
            report(
                findings,
                wait.syntax(),
                format!(
                    "`{}` is emitted just before, the `await` may never return: emit with \
                     `emit.call_deferred()`",
                    signal.replace(' ', "")
                ),
            );
        }
    }
}

/// Walks back through the statements that surely run before the wait, so never into a branch.
fn emitted_before(wait: &SyntaxNode, signal: &str) -> bool {
    let statements = wait
        .ancestors()
        .take_while(|a| !matches!(a.kind(), SyntaxKind::FUNC | SyntaxKind::LAMBDA));
    for statement in statements {
        let earlier = std::iter::successors(statement.prev_sibling(), SyntaxNode::prev_sibling);
        for previous in earlier {
            if let Some(Expr::Call(call)) = ExprStmt::cast(previous.clone()).and_then(|s| s.expr())
                && called_name(&call).as_deref() == Some("emit")
                && receiver_code(&call).is_some_and(|r| strip_self(&r) == signal)
            {
                return true;
            }
            // A call in between may arrange a second emission.
            if descendants_of::<CallExpr>(&previous).next().is_some() {
                return false;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, run};

    #[test]
    fn reports() {
        for body in [
            "done.emit()\n\tawait done",
            "self.done.emit()\n\tawait done",
            "done.emit()\n\tawait self.done",
            "a.done.emit(1)\n\tvar x := 1\n\tif x:\n\t\tawait a.done",
        ] {
            let source = format!("func f():\n\t{body}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
        }
    }

    #[test]
    fn advises() {
        let source = "func f():\n\tdone.emit()\n\tawait done\n";
        let (found, _) = run(&[&RULE], &[("a.gd", source)], std::path::Path::new(""));
        let message = &found[0].message;
        assert!(message.contains("emit.call_deferred()"), "{message}");
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "await done\n\tdone.emit()",
            "if x:\n\t\tdone.emit()\n\tawait done",
            "done.emit.call_deferred()\n\tawait done",
            "done.emit()\n\t_restart()\n\tawait done",
            "other.emit()\n\tawait done",
        ] {
            let source = format!("func f():\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [0usize; 0], "{source}");
        }
    }
}

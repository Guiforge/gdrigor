//! After `free()` the object is gone: reading it again fails at run time.
//! `queue_free()` is fine, the object lives until the end of the frame.

use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, ExprStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{descendants_of, report};
use crate::context::{
    Context, called_name, code, enclosing_function, is_local, receiver, receiver_code,
};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "use-after-free",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for statement in cx.nodes::<ExprStmt>(SyntaxKind::EXPR_STMT) {
        let Some(Expr::Call(call)) = statement.expr() else {
            continue;
        };
        if called_name(&call).as_deref() != Some("free") || call.arguments().next().is_some() {
            continue;
        }
        if !receiver(&call).is_some_and(|r| matches!(r, Expr::Name(_) | Expr::Attribute(_))) {
            continue;
        }
        let Some(path) = receiver_code(&call) else {
            continue;
        };
        let local = enclosing_function(statement.syntax()).is_some_and(|f| is_local(&f, &path));
        let following =
            std::iter::successors(statement.syntax().next_sibling(), SyntaxNode::next_sibling);
        for next in following {
            let assigned = descendants_of::<Assignment>(&next)
                .chain(Assignment::cast(next.clone()))
                .any(|a| {
                    // Assigning `a` also replaces `a.b`.
                    a.target().is_some_and(|t| {
                        let target = code(t.syntax());
                        target == path || path.starts_with(&format!("{target} . "))
                    })
                });
            // A plain assignment reads its value before writing; anything else is unknown.
            let plain = next.kind() == SyntaxKind::EXPR_STMT;
            if assigned && !plain {
                break;
            }
            if let Some(read) = next.descendants().find(|n| reads(n, &path)) {
                report(
                    findings,
                    &read,
                    format!(
                        "`{}` read after `free()`: read it before, or use `queue_free()`",
                        path.replace(' ', "")
                    ),
                );
                break;
            }
            // A member may be rebuilt by a called function, or during an `await`.
            let rebuilt = !local
                && (descendants_of::<CallExpr>(&next)
                    .any(|c| matches!(c.callee(), Some(Expr::Name(_))) || is_emit(&c))
                    || next
                        .descendants()
                        .any(|n| n.kind() == SyntaxKind::AWAIT_EXPR));
            if assigned || rebuilt {
                break;
            }
        }
    }
}

fn is_emit(call: &CallExpr) -> bool {
    matches!(called_name(call).as_deref(), Some("emit" | "emit_signal"))
}

/// `x.y`, `x[0]` or `add_child(x)`. `is_instance_valid(x)` and `x == null` stay allowed.
fn reads(node: &SyntaxNode, path: &str) -> bool {
    let Some(e) = Expr::cast(node.clone()) else {
        return false;
    };
    match e {
        Expr::Attribute(a) => a.base().is_some_and(|b| code(b.syntax()) == path),
        Expr::Subscript(s) => s.base().is_some_and(|b| code(b.syntax()) == path),
        Expr::Call(c) => {
            matches!(
                called_name(&c).as_deref(),
                Some("add_child" | "add_sibling" | "remove_child")
            ) && c.arguments().any(|a| code(a.syntax()) == path)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for body in [
            "n.free()\n\tprint(n.name)",
            "n.free()\n\tif x:\n\t\tn.queue_free()",
            "n.free()\n\tadd_child(n)",
            "n.free()\n\tprint(n[0])",
            "n.free()\n\t_rebuild()\n\tn.show()",
            "n.free()\n\tn = n.duplicate()",
        ] {
            let source = format!("func f(x):\n\tvar n := Node.new()\n\t{body}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
        }
        assert_eq!(
            findings(&RULE, "var b\nfunc f():\n\tb.free()\n\tb.show()\n"),
            [4]
        );
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "n.queue_free()\n\tprint(n.name)",
            "n.free()\n\tn = Node.new()\n\tn.show()",
            "n.free()\n\tprint(is_instance_valid(n), n == null)",
            "n.free()\n\tl.erase(n)",
            "n.free()\n\tif x:\n\t\tn = Node.new()\n\tn.show()",
            "if x:\n\t\tn.free()\n\t\treturn\n\tn.show()",
            "for c in x:\n\t\tc.free()\n\tprint(x.size())",
            "n.free()\n\tm.show()",
            "n.free()\n\tif x:\n\t\tn = Node.new()\n\t\tn.show()",
        ] {
            let source = format!("func f(x, l, m):\n\tvar n := Node.new()\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [0usize; 0], "{source}");
        }
        for source in [
            "var b\nfunc f():\n\tb.free()\n\t_rebuild()\n\tb.show()\n",
            "var b\nfunc f():\n\tb.free()\n\tdone.emit()\n\tb.show()\n",
            "var b\nfunc f():\n\tb.free()\n\tawait done\n\tb.show()\n",
            "var a\nfunc f():\n\ta.b.free()\n\ta = A.new()\n\ta.b.show()\n",
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

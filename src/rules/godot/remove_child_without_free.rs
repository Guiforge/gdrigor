//! A removed node that nothing holds stays in memory until the game quits.

use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, ForStmt, NameRef, Var, WhileStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{Context, code, enclosing_named_function, is_call_to, receiver_code, start};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "remove-child-without-free",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["remove_child"]) {
        let Some(removed) = call.arguments().next() else {
            continue;
        };
        if drains_children(&call, &removed) {
            report(
                findings,
                call.syntax(),
                "child removed then dropped: keep it in a variable and `queue_free()` it",
            );
        }
        let (Expr::Name(_), Some(f)) = (&removed, enclosing_named_function(call.syntax())) else {
            continue;
        };
        let name = code(removed.syntax());
        if is_taken_here(f.syntax(), &name) && !is_used_or_freed(f.syntax(), &call, &name) {
            report(
                findings,
                call.syntax(),
                format!("`{name}` removed then dropped: add `{name}.queue_free()`"),
            );
        }
    }
}

/// A loop over the children, or a local taken from the tree or created here. A member, a parameter
/// or a list element is held elsewhere.
fn is_taken_here(function: &SyntaxNode, name: &str) -> bool {
    let iterated = descendants_of::<ForStmt>(function)
        .filter(|for_loop| for_loop.variable().is_some_and(|n| n.text() == name))
        .filter_map(|for_loop| for_loop.iterable())
        .any(|i| matches!(&i, Expr::Call(c) if is_call_to(c, &["get_children"])));
    iterated
        || descendants_of::<Var>(function)
            .filter(|v| v.name().is_some_and(|n| n.text() == name))
            .filter_map(|v| v.initializer())
            .any(|i| taken_or_created(&i))
}

/// The function uses the node after its removal, or stores or frees it, even before.
fn is_used_or_freed(function: &SyntaxNode, removal: &CallExpr, name: &str) -> bool {
    let end = usize::from(removal.syntax().text_range().end());
    descendants_of::<NameRef>(function)
        .any(|n| code(n.syntax()) == name && start(n.syntax()) >= end)
        || descendants_of::<Assignment>(function)
            .any(|a| a.value().is_some_and(|v| holds(&v, name)))
        || descendants_of::<Var>(function).any(|v| v.initializer().is_some_and(|i| holds(&i, name)))
        || descendants_of::<CallExpr>(function).any(|c| {
            let frees =
                is_call_to(&c, &["queue_free"]) && receiver_code(&c).is_some_and(|r| r == name);
            frees
                || !is_call_to(&c, &["add_child", "remove_child"])
                    && c.arguments().any(|a| holds(&a, name))
        })
}

/// Whether the value keeps the node, alone or in a list: `c.name` does not.
fn holds(value: &Expr, name: &str) -> bool {
    value
        .syntax()
        .descendants()
        .filter_map(Expr::cast)
        .any(|e| {
            matches!(e, Expr::Name(_))
                && code(e.syntax()) == name
                && e.syntax()
                    .parent()
                    .is_none_or(|p| p.kind() != SyntaxKind::ATTRIBUTE)
        })
}

/// `while p.get_child_count() > 0: p.remove_child(p.get_child(0))`: nothing ever holds the child.
fn drains_children(call: &CallExpr, removed: &Expr) -> bool {
    let Expr::Call(child) = removed else {
        return false;
    };
    let parent = receiver_code(call);
    if !is_call_to(child, &["get_child"]) || receiver_code(child) != parent {
        return false;
    }
    let count = parent.map_or_else(
        || "get_child_count (".to_string(),
        |p| format!("{p} . get_child_count ("),
    );
    call.syntax()
        .ancestors()
        .take_while(|a| !matches!(a.kind(), SyntaxKind::FUNC | SyntaxKind::LAMBDA))
        .any(|a| {
            let bound = WhileStmt::cast(a.clone())
                .and_then(|while_loop| while_loop.condition())
                .or_else(|| ForStmt::cast(a.clone()).and_then(|for_loop| for_loop.iterable()));
            bound.is_some_and(|t| {
                // With no parent, `q.get_child_count()` counts the children of another node.
                let t = code(t.syntax());
                t.match_indices(&count)
                    .any(|(i, _)| !t.get(..i).is_some_and(|a| a.ends_with(". ")))
            }) && !descendants_of::<CallExpr>(&a).any(|c| is_call_to(&c, &["queue_free"]))
        })
}

fn taken_or_created(e: &Expr) -> bool {
    match e {
        Expr::Call(c) => is_call_to(
            c,
            &[
                "new",
                "instantiate",
                "get_child",
                "get_node",
                "get_node_or_null",
            ],
        ),
        Expr::Cast(c) => c.operand().is_some_and(|o| taken_or_created(&o)),
        Expr::GetNode(_) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (body, line) in [
            ("for c in p.get_children():\n\t\tp.remove_child(c)", 3),
            ("var c := get_child(0)\n\tremove_child(c)", 3),
            ("var c := Node.new()\n\tadd_child(c)\n\tremove_child(c)", 4),
            ("var c := $N\n\tremove_child(c)", 3),
            ("var c := get_child(0) as Node\n\tremove_child(c)", 3),
            (
                "var c := get_child(0)\n\tvar n := c.name\n\tremove_child(c)",
                4,
            ),
            (
                "while p.get_child_count() > 0:\n\t\tp.remove_child(p.get_child(0))",
                3,
            ),
            (
                "for i in get_child_count():\n\t\tremove_child(get_child(0))",
                3,
            ),
        ] {
            let source = format!("func f(p):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "for c in p.get_children():\n\t\tp.remove_child(c)\n\t\tc.queue_free()",
            "var c := get_child(0)\n\tremove_child(c)\n\tq.add_child(c)",
            "var c := get_child(0)\n\tkept.append(c)\n\tremove_child(c)",
            "var c := get_child(0)\n\t_member = c\n\tremove_child(c)",
            "var c := get_child(0)\n\tremove_child(c)\n\treturn c",
            "var c := get_child(0)\n\tvar l: Array[Node] = [c]\n\tremove_child(c)\n\treturn l",
            "var c := get_child(0)\n\tkept.append([c, 1])\n\tremove_child(c)",
            "for c in [_a, _b]:\n\t\tremove_child(c)",
            "var c := _panel\n\tremove_child(c)",
            "remove_child(p)",
            "var c := get_child(0)\n\tc.queue_free()\n\tremove_child(c)",
            "while get_child_count() > 0:\n\t\tget_child(0).queue_free()\n\t\tremove_child(get_child(0))",
            "while p.get_child_count() > 0:\n\t\tremove_child(get_child(0))",
            "while x:\n\t\tremove_child(get_child(0))",
            "remove_child(get_child(0))",
        ] {
            let source = format!("func f(p):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }
}

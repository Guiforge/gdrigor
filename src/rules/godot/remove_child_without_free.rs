//! A removed node that nothing holds stays in memory until the game quits.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, ForStmt, Var, WhileStmt};

use super::{descendants_of, function, report};
use crate::context::{Context, called_name, code, receiver_code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "remove-child-without-free",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.nodes::<CallExpr>(SyntaxKind::CALL) {
        if called_name(&call).as_deref() != Some("remove_child") {
            continue;
        }
        let removed = match call.arguments().next() {
            Some(e @ Expr::Name(_)) => e,
            Some(e) if drains_children(&call, &e) => {
                report(
                    findings,
                    call.syntax(),
                    "child removed then dropped: keep it in a variable and `queue_free()` it",
                );
                continue;
            }
            _ => continue,
        };
        let name = code(removed.syntax());
        let Some(f) = function(call.syntax()) else {
            continue;
        };
        // Only a loop over the children, or a local taken from the tree or created here: a
        // member, a parameter or a list element is held elsewhere.
        let iterated = descendants_of::<ForStmt>(f.syntax())
            .filter(|b| b.variable().is_some_and(|n| n.text() == name))
            .filter_map(|b| b.iterable())
            .any(
                |i| matches!(&i, Expr::Call(c) if called_name(c).as_deref() == Some("get_children")),
            );
        let owned = descendants_of::<Var>(f.syntax())
            .filter(|v| v.name().is_some_and(|n| n.text() == name))
            .filter_map(|v| v.initializer())
            .any(|i| taken_or_created(&i));
        if !iterated && !owned {
            continue;
        }
        let end = usize::from(call.syntax().text_range().end());
        let used_later = f.syntax().descendants().filter_map(Expr::cast).any(|e| {
            matches!(e, Expr::Name(_)) && code(e.syntax()) == name && start(e.syntax()) >= end
        });
        // Stored before the removal is still held.
        let kept = descendants_of::<CallExpr>(f.syntax())
            .filter(|c| {
                !matches!(
                    called_name(c).as_deref(),
                    Some("add_child" | "remove_child")
                )
            })
            .any(|c| c.arguments().any(|a| holds(&a, &name)))
            || descendants_of::<Assignment>(f.syntax())
                .any(|a| a.value().is_some_and(|v| holds(&v, &name)))
            || descendants_of::<Var>(f.syntax())
                .any(|v| v.initializer().is_some_and(|i| holds(&i, &name)));
        // `queue_free()` before the removal works just as well.
        let freed = descendants_of::<CallExpr>(f.syntax()).any(|c| {
            called_name(&c).as_deref() == Some("queue_free")
                && receiver_code(&c).as_ref() == Some(&name)
        });
        if !used_later && !kept && !freed {
            report(
                findings,
                call.syntax(),
                format!("`{name}` removed then dropped: add `{name}.queue_free()`"),
            );
        }
    }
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
    if called_name(child).as_deref() != Some("get_child") || receiver_code(child) != parent {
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
                .and_then(|b| b.condition())
                .or_else(|| ForStmt::cast(a.clone()).and_then(|b| b.iterable()));
            bound.is_some_and(|t| {
                // With no parent, `q.get_child_count()` counts the children of another node.
                let t = code(t.syntax());
                t.match_indices(&count)
                    .any(|(i, _)| !t.get(..i).is_some_and(|a| a.ends_with(". ")))
            }) && !descendants_of::<CallExpr>(&a)
                .any(|c| called_name(&c).as_deref() == Some("queue_free"))
        })
}

fn taken_or_created(e: &Expr) -> bool {
    match e {
        Expr::Call(c) => matches!(
            called_name(c).as_deref(),
            Some("new" | "instantiate" | "get_child" | "get_node" | "get_node_or_null")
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
        for body in [
            "for c in p.get_children():\n\t\tp.remove_child(c)",
            "var c := get_child(0)\n\tremove_child(c)",
            "var c := Node.new()\n\tadd_child(c)\n\tremove_child(c)",
            "var c := $N\n\tremove_child(c)",
            "var c := get_child(0) as Node\n\tremove_child(c)",
            "var c := get_child(0)\n\tvar n := c.name\n\tremove_child(c)",
            "while p.get_child_count() > 0:\n\t\tp.remove_child(p.get_child(0))",
            "for i in get_child_count():\n\t\tremove_child(get_child(0))",
        ] {
            let source = format!("func f(p):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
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
            assert_eq!(findings(&RULE, &source), [0usize; 0], "{source}");
        }
    }
}

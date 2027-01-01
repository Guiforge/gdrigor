//! A removed node that nothing holds stays in memory until the game quits.

use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, ForStmt, NameRef, Var, WhileStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{descendants_of, sources};
use crate::context::{
    Context, code, enclosing_named_function, is_call_to, is_local, receiver_code, start,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "remove-child-without-free",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let lists = || {
        if lists_children(cx) {
            ", and clear the lists that still hold it"
        } else {
            ""
        }
    };
    for call in cx.calls(&["remove_child"]) {
        let Some(removed) = call.arguments().next() else {
            continue;
        };
        if drains_children(&call, &removed) && !reuses_members(cx) {
            report(
                findings,
                call.syntax(),
                format!(
                    "child removed, then lost if nothing else holds it: keep it in a variable and \
                     `queue_free()` it{}",
                    lists()
                ),
            );
        }
        let (Expr::Name(_), Some(f)) = (&removed, enclosing_named_function(call.syntax())) else {
            continue;
        };
        let name = code(removed.syntax());
        if is_taken_here(f.syntax(), &name)
            && !is_used_or_freed(f.syntax(), &call, &name)
            && !reuses_members(cx)
        {
            report(
                findings,
                call.syntax(),
                format!(
                    "`{name}` removed, then lost if nothing else holds it: add \
                     `{name}.queue_free()`{}",
                    lists()
                ),
            );
        }
    }
}

/// `_rects = [rect]` or `_rects.append(rect)`, then `add_child(rect)`: reading a freed node in that
/// list is an error.
fn lists_children(cx: &Context) -> bool {
    cx.calls(&["add_child"]).any(|call| {
        let (Some(added @ Expr::Name(_)), Some(f)) = (
            call.arguments().next(),
            enclosing_named_function(call.syntax()),
        ) else {
            return false;
        };
        let name = code(added.syntax());
        descendants_of::<Assignment>(f.syntax())
            .any(|a| a.value().is_some_and(|v| holds(&v, &name)))
            || descendants_of::<CallExpr>(f.syntax()).any(|c| {
                is_call_to(&c, &["append", "push_back"]) && c.arguments().any(|a| holds(&a, &name))
            })
    })
}

/// `add_child(_pages[i])` or `for p in _pages: add_child(p)`: the script keeps nodes in a member and
/// swaps them, so the removed one may still be held there. Those added once at the start stay.
fn reuses_members(cx: &Context) -> bool {
    cx.calls(&["add_child"]).any(|call| {
        let (Some(added), Some(f)) = (
            call.arguments().next(),
            enclosing_named_function(call.syntax()),
        ) else {
            return false;
        };
        if f.name()
            .is_some_and(|n| matches!(n.text(), "_ready" | "_init" | "_enter_tree"))
        {
            return false;
        }
        let f = f.syntax();
        let is_member = |e: &Expr| base_name(e).is_some_and(|name| !is_local(f, &name));
        is_member(&added)
            || base_name(&added).is_some_and(|name| sources(f, &name).iter().any(is_member))
    })
}

/// The `a` of `a`, `a.b` or `a[i].b`, `self` aside.
fn base_name(e: &Expr) -> Option<String> {
    let base = match e {
        Expr::Name(n) => return Some(n.name()?.text().to_string()),
        Expr::Attribute(a) => match a.base()? {
            Expr::SelfExpr(_) => return Some(a.name()?.text().to_string()),
            base => base,
        },
        Expr::Subscript(s) => s.base()?,
        _ => return None,
    };
    base_name(&base)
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
    use crate::testing::{findings, messages};

    #[test]
    fn reports() {
        for (body, line) in [
            ("for c in p.get_children():\n\t\tp.remove_child(c)", 3),
            ("var c := get_child(0)\n\tremove_child(c)", 3),
            ("var c := Node.new()\n\tadd_child(c)\n\tremove_child(c)", 4),
            (
                "var c := get_child(0)\n\tremove_child(c)\n\tvar d := Node.new()\n\tadd_child(d)",
                3,
            ),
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
        // A member added once, when the node starts, is not swapped.
        for start in ["_ready", "_init", "_enter_tree"] {
            let source = format!(
                "var _timer\nfunc {start}():\n\tadd_child(_timer)\nfunc f():\n\tfor c in get_children():\n\t\tremove_child(c)\n"
            );
            assert_eq!(findings(&RULE, &source), [6], "{source}");
        }
    }

    #[test]
    fn warns_about_the_lists() {
        for (add, warns) in [
            ("_rects = [c]\n\tadd_child(c)", true),
            ("_rects.append(c)\n\tadd_child(c)", true),
            ("add_child(c)", false),
            ("_rects = [c]", false),
        ] {
            let source = format!(
                "func clear():\n\tfor c in get_children():\n\t\tremove_child(c)\nfunc f():\n\tvar c := Node.new()\n\t{add}\n"
            );
            let found = messages(&RULE, &source);
            assert_eq!(found.len(), 1, "{source}");
            assert_eq!(found[0].contains("clear the lists"), warns, "{source}");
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
        // The removed child is one of the nodes that a member holds.
        for added in [
            "add_child(_page)",
            "add_child(self._page)",
            "add_child(_pages[i])",
            "for p in _pages:\n\t\tadd_child(p)",
            "var p = _pages[i]\n\tadd_child(p)",
        ] {
            let source = format!(
                "var _page\nvar _pages\nfunc f():\n\tfor c in get_children():\n\t\tremove_child(c)\n\t{added}\n"
            );
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }
}

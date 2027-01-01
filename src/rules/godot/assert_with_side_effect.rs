//! Exported games drop `assert`, with everything it calls.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AssertStmt, AstNode, CallExpr, Expr};

use crate::context::{Context, called_name, is_call_to, is_compared, receiver};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "assert-with-side-effect",
    skip_tests: false,
    check,
};

/// Only names that surely change something: reading is harmless.
const SIDE_EFFECTS: &[&str] = &[
    "add_child",
    "append",
    "append_array",
    "assign",
    "clear",
    "connect",
    "disconnect",
    "emit",
    "erase",
    "fill",
    "free",
    "insert",
    "make_dir",
    "make_dir_recursive_absolute",
    "merge",
    "open",
    "pop_at",
    "pop_back",
    "pop_front",
    "push_back",
    "push_front",
    "queue_free",
    "remove",
    "remove_absolute",
    "remove_at",
    "remove_child",
    "rename",
    "rename_absolute",
    "resize",
    "save",
    "set",
    "shuffle",
    "sort",
    "sort_custom",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for a in cx.nodes::<AssertStmt>(SyntaxKind::ASSERT_STMT) {
        let Some(condition) = a.condition() else {
            continue;
        };
        let effect = condition
            .syntax()
            .descendants()
            .filter_map(CallExpr::cast)
            .filter(|c| !is_on_copy(c) && !returns_text(c))
            .filter_map(|c| called_name(&c))
            .find(|n| SIDE_EFFECTS.contains(&n.as_str()) || n.starts_with("store_"));
        if let Some(name) = effect {
            report(
                findings,
                a.syntax(),
                format!("`{name}` is not called in an exported game: move it out of the `assert`"),
            );
        }
    }
}

/// Changing a throwaway copy changes nothing in the game.
fn is_on_copy(call: &CallExpr) -> bool {
    matches!(receiver(call), Some(Expr::Call(c)) if is_call_to(&c, &["duplicate"]))
}

/// `text.erase(0) == "b"`, `text.erase(0).is_empty()`: on a `String`, these return a new text and
/// change nothing. On a list, they return a `bool` or an error that nobody compares.
fn returns_text(call: &CallExpr) -> bool {
    let has_member = || {
        let parent = call.syntax().parent();
        parent.is_some_and(|p| p.kind() == SyntaxKind::ATTRIBUTE)
    };
    is_call_to(call, &["erase", "insert"]) && (is_compared(call.syntax()) || has_member())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for statement in [
            "assert(l.erase(1))",
            "assert(d.erase(1) and not d.erase(2))",
            "assert(FileAccess.open(p, 1) != null)",
            "assert(l.pop_back() == 1)",
            "assert(f.store_8(1))",
        ] {
            let source = format!("func f():\n\t{statement}\n");
            assert_eq!(findings(&RULE, &source), [2], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for statement in [
            "assert(a.has(1))",
            "assert(a.size() > 0, \"empty\")",
            "assert(x.get(1) == 2)",
            "l.erase(1)",
            "assert(text.insert(0, \"d\") == \"dabc\")",
            "assert(text.erase(0).is_empty())",
            "assert(p.duplicate().pop_back() == 1)",
        ] {
            let source = format!("func f():\n\t{statement}\n");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }
}

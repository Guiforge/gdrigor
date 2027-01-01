//! Exported games drop `assert`, with everything it calls.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AssertStmt, AstNode, CallExpr, Expr};

use super::report;
use crate::context::{Context, called_name, receiver};
use crate::rules::{Finding, Rule};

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
            .filter(|c| !is_on_temporary(c))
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

/// Changing a literal or a throwaway copy changes nothing in the game.
fn is_on_temporary(call: &CallExpr) -> bool {
    match receiver(call) {
        Some(Expr::Literal(_)) => true,
        Some(Expr::Call(c)) => called_name(&c).as_deref() == Some("duplicate"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for statement in [
            "assert(l.erase(1))",
            "assert(FileAccess.open(p, 1) != null)",
            "assert(l.pop_back() == 1)",
            "assert(f.store_8(1))",
        ] {
            let source = format!("func f():\n\t{statement}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for statement in [
            "assert(a.has(1))",
            "assert(a.size() > 0, \"empty\")",
            "assert(x.get(1) == 2)",
            "l.erase(1)",
            "assert(\"abc\".insert(0, \"d\") == \"dabc\")",
            "assert(p.duplicate().pop_back() == 1)",
        ] {
            let source = format!("func f():\n\t{statement}\n");
            assert_eq!(findings(&RULE, &source), [0usize; 0], "{source}");
        }
    }
}

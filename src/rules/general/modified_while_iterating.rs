//! Removing from or inserting into the list being iterated skips elements.

use gdsyntax::ast::{AstNode, CallExpr, Expr, ForStmt, Stmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::in_lambda;
use crate::context::{Context, code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "modified-while-iterating",
    skip_tests: false,
    check,
};

// `append` and `push_back` stay allowed: growing the list being read is sometimes intended.
const REMOVALS: &[&str] = &[
    "erase",
    "remove_at",
    "clear",
    "insert",
    "push_front",
    "pop_front",
    "pop_back",
    "pop_at",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for for_loop in cx.nodes::<ForStmt>(SyntaxKind::FOR_STMT) {
        let (Some(list), Some(body)) = (for_loop.iterable(), for_loop.body()) else {
            continue;
        };
        // shortcut: misses `for i in l.size()`, and iterating `self.l` while removing from `l`;
        // handle them if a real bug slips through.
        // A call (`duplicate()`, `keys()`) iterates over a copy.
        if !is_path(&list) {
            continue;
        }
        let list = code(list.syntax());
        for call in body.syntax().descendants().filter_map(CallExpr::cast) {
            let Some(Expr::Attribute(method)) = call.callee() else {
                continue;
            };
            let removes = method.name().is_some_and(|n| REMOVALS.contains(&n.text()))
                && method.base().is_some_and(|b| code(b.syntax()) == list);
            if removes
                && !in_lambda(call.syntax(), body.syntax())
                && !leaves_loop(call.syntax(), for_loop.syntax())
            {
                findings.push(Finding {
                    offset: start(call.syntax()),
                    message: "list modified while iterating over it: iterate a copy (`.duplicate()`) or leave the loop right after"
                        .to_string(),
                });
            }
        }
    }
}

fn is_path(e: &Expr) -> bool {
    match e {
        Expr::Name(_) => true,
        Expr::Attribute(a) => a
            .base()
            .is_some_and(|b| matches!(b, Expr::SelfExpr(_)) || is_path(&b)),
        _ => false,
    }
}

/// No iteration follows: a `return`, or a `break` of this loop, comes next with no `continue`
/// in between to resume it.
fn leaves_loop(call: &SyntaxNode, for_loop: &SyntaxNode) -> bool {
    // A `break` or `continue` of an inner loop only affects that loop.
    let is_ours = |n: &SyntaxNode| {
        n.ancestors()
            .skip(1)
            .find(|a| matches!(a.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT))
            .is_some_and(|a| &a == for_loop)
    };
    let statements = call
        .ancestors()
        .take_while(|a| a != for_loop)
        .filter(|a| Stmt::cast(a.clone()).is_some());
    for statement in statements {
        let ours = is_ours(&statement);
        for sibling in std::iter::successors(Some(statement), SyntaxNode::next_sibling) {
            match sibling.kind() {
                SyntaxKind::RETURN_STMT => return true,
                SyntaxKind::BREAK_STMT if ours => return true,
                _ => {}
            }
            let resumes = sibling
                .descendants()
                .any(|n| n.kind() == SyntaxKind::CONTINUE_STMT && is_ours(&n));
            if resumes {
                return false;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    fn lines(for_loop: &str) -> Vec<usize> {
        findings(&RULE, &format!("func f():\n{for_loop}"))
    }

    #[test]
    fn reports() {
        assert_eq!(lines("\tfor u in l:\n\t\tif u:\n\t\t\tl.erase(u)\n"), [4]);
        assert_eq!(lines("\tfor u in m.a.l:\n\t\tm.a.l.pop_back()\n"), [3]);
        // The `break` only leaves the inner loop.
        let inner = "\tfor u in l:\n\t\tfor v in u:\n\t\t\tl.erase(v)\n\t\t\tbreak\n";
        assert_eq!(lines(inner), [4]);
    }

    #[test]
    fn stays_quiet() {
        let clean = [
            "\tfor u in l:\n\t\tif u:\n\t\t\tl.erase(u)\n\t\t\tbreak\n",
            "\tfor u in l:\n\t\tif u:\n\t\t\tl.erase(u)\n\t\treturn\n",
            "\tfor u in l:\n\t\tfor v in u:\n\t\t\tl.erase(v)\n\t\t\treturn\n",
            "\tfor u in l:\n\t\treturn l.pop_back()\n",
            "\tfor u in l.duplicate():\n\t\tl.erase(u)\n",
            "\tfor u in l:\n\t\tl.append(u)\n\t\tl.push_back(u)\n\t\td[u] = 1\n",
            "\tfor u in l:\n\t\tother.erase(u)\n",
            "\tfor u in l:\n\t\tvar g = func(): l.erase(u)\n",
        ];
        for source in clean {
            assert!(lines(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn continue_after_the_removal() {
        let for_loop = "\tfor u in l:\n\t\tif u:\n\t\t\tl.erase(u)\n\t\t\tcontinue\n\t\treturn\n";
        assert_eq!(lines(for_loop), [4]);
        let guarded = "\tfor u in l:\n\t\tl.erase(u)\n\t\tif u:\n\t\t\tcontinue\n\t\treturn\n";
        assert_eq!(lines(guarded), [3]);
        // The `continue` of an inner loop does not resume ours.
        let nested = "\tfor u in l:\n\t\tl.erase(u)\n\t\tfor v in u:\n\t\t\tcontinue\n\t\treturn\n";
        assert!(lines(nested).is_empty());
    }
}

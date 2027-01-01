//! Godot accepts a pattern written twice in a `match`, and the second branch never runs.

use std::collections::HashSet;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::MatchStmt;

use crate::context::{Context, code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "duplicate-match-pattern",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for match_stmt in cx.nodes::<MatchStmt>(SyntaxKind::MATCH_STMT) {
        let mut seen = HashSet::new();
        for branch in match_stmt.branches() {
            let guarded = branch.has_guard();
            for pattern in branch.patterns() {
                let node = pattern.syntax();
                // A pattern that binds a name (`var a`) is not a constant.
                let binds = node
                    .descendants()
                    .any(|n| n.kind() == SyntaxKind::BIND_PATTERN);
                if binds {
                    continue;
                }
                let text = code(node);
                if seen.contains(&text) {
                    findings.push(Finding {
                        offset: start(node),
                        message: "pattern already matched above, so it never matches here: change it or delete the branch"
                            .to_string(),
                    });
                } else if !guarded {
                    // A `when` guard can refuse and let a later branch take the pattern.
                    seen.insert(text);
                }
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
        let source = "func f(x):\n\tmatch x:\n\t\t1, A:\n\t\t\tpass\n\t\t-1:\n\t\t\tpass\n\t\tE.X, 1:\n\t\t\tpass\n\t\tA when x:\n\t\t\tpass\n\t\t[ -1 ], \"a\", \"a\":\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), [7, 9, 11]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(x):\n\tmatch x:\n\t\t1 when x:\n\t\t\tpass\n\t\t1:\n\t\t\tpass\n\t\t[var a]:\n\t\t\tpass\n\t\t[var a]:\n\t\t\tpass\n\tmatch x:\n\t\t1:\n\t\t\tpass\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

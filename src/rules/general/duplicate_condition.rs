//! An `elif` that repeats an earlier condition never runs.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::IfStmt;

use crate::context::{Context, code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "duplicate-condition",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for if_stmt in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        let conditions = if_stmt
            .condition()
            .into_iter()
            .chain(if_stmt.elif_clauses().filter_map(|e| e.condition()));
        let mut tested: Vec<String> = Vec::new();
        for condition in conditions {
            let node = condition.syntax();
            // A call (`f.get_8()`, a random draw) can answer differently the next time.
            let may_change = node
                .descendants()
                .any(|n| matches!(n.kind(), SyntaxKind::CALL | SyntaxKind::AWAIT_EXPR));
            if may_change {
                continue;
            }
            let text = code(node);
            if tested.contains(&text) {
                findings.push(Finding {
                    offset: start(node),
                    message: "condition already tested above, so this `elif` never runs: change it or delete the branch"
                        .to_string(),
                });
            }
            tested.push(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source =
            "func f():\n\tif a == 1:\n\t\tpass\n\telif b:\n\t\tpass\n\telif a==1:\n\t\tpass\n";
        assert_eq!(findings(&RULE, source), [6]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tif a == 1:\n\t\tpass\n\telif a == 2:\n\t\tpass\n\
                      \tif a == 1:\n\t\tpass\n\
                      \tif rng.randf() < 0.5:\n\t\tpass\n\telif rng.randf() < 0.5:\n\t\tpass\n\
                      \tif await g():\n\t\tpass\n\telif await g():\n\t\tpass\n";
        assert!(findings(&RULE, source).is_empty());
    }

    #[test]
    fn stays_quiet_on_calls() {
        let source =
            "func f():\n\tif g.get_8() == 0:\n\t\tpass\n\telif g.get_8() == 0:\n\t\tpass\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

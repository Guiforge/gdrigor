//! Two branches doing the same thing: the condition is useless, or one branch is wrong.

use gdsyntax::ast::{AstNode, IfStmt, TernaryExpr, is_code};
use gdsyntax::rowan::WalkEvent;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, same_code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "identical-branches",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for ternary in cx.nodes::<TernaryExpr>(SyntaxKind::TERNARY_EXPR) {
        if let (Some(yes), Some(no)) = (ternary.true_value(), ternary.false_value())
            && same_code(yes.syntax(), no.syntax())
        {
            findings.push(Finding {
                offset: start(ternary.syntax()),
                message: "both sides are identical: write the value alone, or fix one side"
                    .to_string(),
            });
        }
    }
    // With `elif`s, two equal branches are often a deliberate grouping.
    for if_stmt in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        if if_stmt.elif_clauses().next().is_some() {
            continue;
        }
        if let (Some(yes), Some(no)) =
            (if_stmt.body(), if_stmt.else_clause().and_then(|e| e.body()))
            && forme(yes.syntax()) == forme(no.syntax())
        {
            findings.push(Finding {
                offset: start(if_stmt.syntax()),
                message: "identical `if` and `else`: keep the body without the condition, or fix one branch"
                    .to_string(),
            });
        }
    }
}

/// Tokens and tree shape: without the tree, blocks indented differently would look equal.
pub(in crate::rules) fn forme(node: &SyntaxNode) -> Vec<(SyntaxKind, String)> {
    node.preorder_with_tokens()
        .filter_map(|event| match event {
            WalkEvent::Enter(e) => match e.into_token() {
                Some(token) => is_code(&token).then(|| (token.kind(), token.text().to_string())),
                None => None,
            },
            WalkEvent::Leave(e) => e.into_node().map(|n| (n.kind(), String::new())),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = x if c else x\n\
                      \tif c:\n\t\tg(1)  # a\n\telse:\n\t\tg( 1 )\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = x if c else y\n\
                      \tif c:\n\t\tg(1)\n\telse:\n\t\tg(2)\n\
                      \tif c:\n\t\tg()\n\telif d:\n\t\th()\n\telse:\n\t\tg()\n\
                      \tif c:\n\t\tif d:\n\t\t\tg()\n\t\t\th()\n\telse:\n\t\tif d:\n\t\t\tg()\n\t\th()\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

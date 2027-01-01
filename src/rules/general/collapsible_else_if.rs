//! An `else` that only holds an `if` reads better as `elif`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, IfStmt, Stmt, Suite};

use crate::context::{Context, start};
use crate::rules::structure::no_else_return::ends_with_return;
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "collapsible-else-if",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for if_stmt in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        let Some(else_clause) = if_stmt.else_clause() else {
            continue;
        };
        // After `return`s, `no-else-return` already speaks, and `elif` would trigger it again.
        if ends_with_return(if_stmt.body())
            && if_stmt.elif_clauses().all(|e| ends_with_return(e.body()))
        {
            continue;
        }
        // With an `if` alone on both sides, the two cases read side by side.
        if only_holds_if(else_clause.body())
            && !only_holds_if(if_stmt.body())
            && !is_labelled(cx, start(else_clause.syntax()))
        {
            report(
                findings,
                else_clause.syntax(),
                "`else` holding only an `if`: write `elif`",
            );
        }
    }
}

fn only_holds_if(body: Option<Suite>) -> bool {
    body.is_some_and(|body| {
        let mut statements = body.statements();
        matches!(statements.next(), Some(Stmt::If(_))) && statements.next().is_none()
    })
}

/// `else:  # the rest`, or a comment just above at the same level: the author names this case.
fn is_labelled(cx: &Context, offset: usize) -> bool {
    let branch = cx.tree.position(offset);
    cx.comments.iter().any(|c| {
        let comment = cx.tree.position(c.text_range().start().into());
        comment.line == branch.line
            || comment.line + 1 == branch.line && comment.column == branch.column
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source =
            "func f():\n\tif a:\n\t\tpass\n\telse:\n\t\tif b:\n\t\t\tpass\n\t\telse:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), [4]);
        // The comment belongs to the branch above.
        let source = "func f():\n\tif a:\n\t\tpass\n\t\t# done\n\telse:\n\t\tif b:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), [5]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tif a:\n\t\tpass\n\telse:\n\t\tif b:\n\t\t\tpass\n\t\tg()\n\
                      \tif a:\n\t\tpass\n\telif b:\n\t\tpass\n\telse:\n\t\tg()\n\t\tif c:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn stays_quiet_when_both_sides_only_hold_an_if() {
        let source = "func f():\n\tif a:\n\t\tif b:\n\t\t\tpass\n\telse:\n\t\tif c:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn stays_quiet_when_a_comment_labels_the_else() {
        for branch in ["else:  # cold", "# cold\n\telse:"] {
            let source =
                format!("func f():\n\tif a:\n\t\tpass\n\t{branch}\n\t\tif b:\n\t\t\tpass\n");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }

    #[test]
    fn stays_quiet_after_return() {
        let source = "func f():\n\tif a:\n\t\treturn 1\n\telse:\n\t\tif b:\n\t\t\treturn 2\n";
        assert_eq!(findings(&RULE, source), []);
        // The `elif` does not return, so `no-else-return` says nothing.
        let source =
            "func f():\n\tif a:\n\t\treturn 1\n\telif c:\n\t\tg()\n\telse:\n\t\tif b:\n\t\t\tg()\n";
        assert_eq!(findings(&RULE, source), [6]);
    }
}

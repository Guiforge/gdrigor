//! An `else` that only holds an `if` reads better as `elif`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, IfStmt, Stmt};

use crate::context::{Context, start};
use crate::rules::structure::no_else_return::ends_with_return;
use crate::rules::{Finding, Rule};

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
        let Some(body) = else_clause.body() else {
            continue;
        };
        let mut statements = body.statements();
        if matches!(statements.next(), Some(Stmt::If(_))) && statements.next().is_none() {
            findings.push(Finding {
                offset: start(else_clause.syntax()),
                message: "`else` holding only an `if`: write `elif`".to_string(),
            });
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
            "func f():\n\tif a:\n\t\tpass\n\telse:\n\t\tif b:\n\t\t\tpass\n\t\telse:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), [4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tif a:\n\t\tpass\n\telse:\n\t\tif b:\n\t\t\tpass\n\t\tg()\n\
                      \tif a:\n\t\tpass\n\telif b:\n\t\tpass\n\telse:\n\t\tg()\n\t\tif c:\n\t\t\tpass\n";
        assert_eq!(findings(&RULE, source), []);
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

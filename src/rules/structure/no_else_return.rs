//! After a branch that leaves the function, `else` and `elif` add nothing.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, IfStmt, Stmt, Suite};

use crate::context::{Context, start};
use crate::rules::general::needless_bool;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "no-else-return",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for if_stmt in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        // `needless-bool` gives better advice, and dropping this `else` first would hide the case from it.
        if needless_bool::if_fix(cx, &if_stmt).is_some() {
            continue;
        }
        // Three returning branches or more read like a `match`: in line, they are easier to compare.
        let bodies = std::iter::once(if_stmt.body())
            .chain(if_stmt.elif_clauses().map(|e| e.body()))
            .chain(if_stmt.else_clause().map(|e| e.body()));
        if bodies.take_while(|b| ends_with_return(b.clone())).count() >= 3 {
            continue;
        }
        // True while every branch so far ends with `return`.
        let mut all_return = ends_with_return(if_stmt.body());
        for elif in if_stmt.elif_clauses() {
            if all_return {
                findings.push(Finding {
                    offset: start(elif.syntax()),
                    message: "`elif` after a `return`: start a new `if`".to_string(),
                });
            }
            all_return &= ends_with_return(elif.body());
        }
        if let Some(else_clause) = if_stmt.else_clause()
            && all_return
        {
            findings.push(Finding {
                offset: start(else_clause.syntax()),
                message: "`else` after a `return`: remove it and dedent".to_string(),
            });
        }
    }
}

pub(in crate::rules) fn ends_with_return(block: Option<Suite>) -> bool {
    let last = block.and_then(|b| {
        b.statements()
            .filter(|s| !matches!(s, Stmt::Annotation(_)))
            .last()
    });
    matches!(last, Some(Stmt::Return(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f(a, b):\n\tif a:\n\t\treturn 1\n\telse:\n\t\treturn 2\n";
        assert_eq!(findings(&RULE, source), [4]);
        let source =
            "func f(a, b):\n\tif a:\n\t\treturn 1\n\telif b:\n\t\treturn 2\n\telse:\n\t\tg()\n";
        assert_eq!(findings(&RULE, source), [4, 6]);
        // An annotation alone on its line is not a statement.
        let source = "func f(a):\n\tif a:\n\t\treturn 1\n\t\t@warning_ignore_restore(\"x\")\n\telse:\n\t\treturn 2\n";
        assert_eq!(findings(&RULE, source), [5]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(a, b):\n\tif a:\n\t\tg()\n\telse:\n\t\treturn 2\n\tif b:\n\t\treturn 1\n\treturn 0\n";
        assert_eq!(findings(&RULE, source), []);
        let chain = "func f(a, b):\n\tif a:\n\t\treturn 1\n\telif b:\n\t\treturn 2\n\telse:\n\t\treturn 3\n";
        assert_eq!(findings(&RULE, chain), []);
        // The second `elif` follows one that does not return, so it cannot become an `if`.
        let source = "func f(a, b, c):\n\tif a:\n\t\treturn 1\n\telif b:\n\t\tg()\n\telif c:\n\t\treturn 3\n\telse:\n\t\treturn 4\n";
        assert_eq!(findings(&RULE, source), [4]);
    }

    #[test]
    fn stays_quiet_when_needless_bool_applies() {
        let source = "func f(a):\n\tif a > 1:\n\t\treturn true\n\telse:\n\t\treturn false\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

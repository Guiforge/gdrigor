//! An `if` that only holds another `if` adds a level of indentation that `and` avoids.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, IfStmt, Stmt};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};
use crate::suppression::is_ignore_line;

pub const RULE: Rule = Rule {
    name: "collapsible-if",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for outer in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        if !is_plain(&outer) {
            continue;
        }
        let Some(body) = outer.body() else { continue };
        let mut statements = body.statements();
        let (Some(Stmt::If(inner)), None) = (statements.next(), statements.next()) else {
            continue;
        };
        let between = start(outer.syntax())..start(inner.syntax());
        // A comment there explains the second condition and would lose its place.
        let commented = cx
            .comments
            .iter()
            .filter(|c| !is_ignore_line(c.text()))
            .any(|c| between.contains(&c.text_range().start().into()));
        if is_plain(&inner) && !commented {
            findings.push(Finding {
                offset: start(outer.syntax()),
                message: "`if` that only holds another `if`: join the conditions with `and`, \
                          with parentheses around an `or` or a ternary"
                    .to_string(),
            });
        }
    }
}

fn is_plain(stmt: &IfStmt) -> bool {
    stmt.else_clause().is_none() && stmt.elif_clauses().next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::general;
    use crate::testing::{findings, messages, run};
    use std::path::Path;

    #[test]
    fn reports() {
        let source = "func f(a, b):\n\tif a:\n\t\tif b:\n\t\t\tg()\n";
        assert_eq!(findings(&RULE, source), [2]);
        // `x if a else y and b` is `x if a else (y and b)`.
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("an `or` or a ternary"), "{message}");
    }

    #[test]
    fn suppression_is_not_an_explanation() {
        let source =
            "func f():\n\tif a: # gdrigor: ignore=collapsible-if (test)\n\t\tif b:\n\t\t\tg()\n";
        let (found, silenced) = run(&[&RULE], &[("a.gd", source)], Path::new("."));
        assert!(found.is_empty());
        assert_eq!(silenced, 1);
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "\tif a:\n\t\tif b:\n\t\t\tg()\n\telse:\n\t\th()\n",
            "\tif a:\n\t\tif b:\n\t\t\tg()\n\t\telse:\n\t\t\th()\n",
            "\tif a:\n\t\tif b:\n\t\t\tg()\n\t\telif c:\n\t\t\th()\n",
            "\tif x:\n\t\tpass\n\telif a:\n\t\tif b:\n\t\t\tg()\n",
            "\tif a:\n\t\t# why\n\t\tif b:\n\t\t\tg()\n",
            "\tif a: # why\n\t\tif b:\n\t\t\tg()\n",
            "\tif a:\n\t\tif b:\n\t\t\tg()\n\t\th()\n",
        ] {
            let source = format!("func f():\n{body}");
            assert_eq!(findings(&RULE, &source), [], "{body}");
        }
    }

    /// `collapsible-else-if` asks for `elif` on the outer `if`, this rule for `and` on the two inner
    /// ones: following both must work.
    #[test]
    fn advice_agrees_with_else_if() {
        let source = "func f():\n\tif a:\n\t\tpass\n\telse:\n\t\tif b:\n\t\t\tif c:\n\t\t\t\tg()\n";
        assert_eq!(findings(&RULE, source), [5]);
        let fixed = "func f():\n\tif a:\n\t\tpass\n\telif b and c:\n\t\tg()\n";
        assert_eq!(findings(&RULE, fixed), []);
        for rule in general::RULES {
            assert_eq!(findings(rule, fixed), [], "{}", rule.name);
        }
    }
}

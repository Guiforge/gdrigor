//! Neighbouring branches with the same body hide that one condition with `or` would do.

use gdsyntax::ast::{AstNode, IfStmt, code_range};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, code, start};
use crate::rules::general::identical_branches::shape;
use crate::rules::{Finding, Rule};
use crate::suppression::is_ignore_line;

pub const RULE: Rule = Rule {
    name: "identical-elif",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for stmt in cx.nodes::<IfStmt>(SyntaxKind::IF_STMT) {
        let mut previous = (stmt.condition(), stmt.body());
        for elif in stmt.elif_clauses() {
            let (condition, body) = (elif.condition(), elif.body());
            if let (Some(c1), Some(a), Some(c2), Some(b)) =
                (&previous.0, &previous.1, &condition, &body)
                && shape(a.syntax()) == shape(b.syntax())
                // Same condition: `duplicate-condition` already reports it.
                && code(c1.syntax()) != code(c2.syntax())
                // A comment on either branch says why they stay apart.
                && !has_comment(cx, c1.syntax(), b.syntax())
            {
                findings.push(Finding {
                    offset: start(c2.syntax()),
                    message: "same body as the branch above: join the two conditions with `or`"
                        .to_string(),
                });
            }
            previous = (condition, body);
        }
    }
}

/// Is there a comment between the line of `condition` and the last line of `body`?
fn has_comment(cx: &Context, condition: &SyntaxNode, body: &SyntaxNode) -> bool {
    let line = |offset: usize| cx.tree.position(offset).line;
    let Some(range) = code_range(body) else {
        return false;
    };
    let lines = line(start(condition))..=line(range.end().into());
    cx.comments
        .iter()
        .filter(|c| !is_ignore_line(c.text()))
        .any(|c| lines.contains(&line(c.text_range().start().into())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{general, structure};
    use crate::testing::{findings, run};
    use std::path::Path;

    const TWIN_BRANCHES: &str =
        "func f(a, b):\n\tif a:\n\t\treturn 1\n\telif b:\n\t\treturn 1\n\treturn 2\n";

    #[test]
    fn reports() {
        assert_eq!(findings(&RULE, TWIN_BRANCHES), [4]);
    }

    #[test]
    fn suppression_is_not_an_explanation() {
        let source =
            TWIN_BRANCHES.replace("elif b:", "elif b: # gdrigor: ignore=identical-elif (test)");
        let (found, silenced) = run(&[&RULE], &[("a.gd", &source)], Path::new("."));
        assert!(found.is_empty());
        assert_eq!(silenced, 1);
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f(a, b):\n\tif a:\n\t\tg(1)\n\telif b:\n\t\tg(2)\n\telif c:\n\t\tg(1)\n\
             \tif a:\n\t\tg()\n\telse:\n\t\tg()\n",
            "func f(a):\n\tif a:\n\t\tg()\n\telif a:\n\t\tg()\n",
            "func f(a, b):\n\tif a:\n\t\tg()\n\telif b:\n\t\tg() # why\n",
            "func f(a, b):\n\tif a:\n\t\t# why\n\t\tg()\n\telif b:\n\t\tg()\n",
        ] {
            assert!(findings(&RULE, source).is_empty(), "{source}");
        }
    }

    #[test]
    fn following_the_advice_upsets_no_rule() {
        let fixed = "func f(a, b):\n\tif a or b:\n\t\treturn 1\n\treturn 2\n";
        for rule in general::RULES.iter().chain(structure::RULES) {
            if rule.name != "unused-argument" {
                assert!(findings(rule, fixed).is_empty(), "{}", rule.name);
            }
        }
    }
}

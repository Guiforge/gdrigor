//! A name of the game comes from its constant (`Unit.SPEARMAN`): a typo in a copy only shows up
//! while playing. The `names` setting lists the scripts whose string constants are such names.

use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, CallExpr, Literal};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::class_or_path;
use crate::context::{Context, called_name, start, string_content};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "copied-name",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let project = cx.project;
    let sources = &project.settings.names;
    if sources.is_empty() {
        return;
    }
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some(LiteralValue::String(name)) = literal.value() else {
            continue;
        };
        if name.is_empty() || !is_compared(literal.syntax()) {
            continue;
        }
        let constants: Vec<String> = sources
            .iter()
            .filter_map(|path| project.script(path))
            .flat_map(|s| s.constants.iter().map(move |(c, value)| (s, c, value)))
            .filter(|(_, _, value)| string_content(value) == Some(&name))
            .map(|(s, constant, _)| format!("`{}.{constant}`", class_or_path(s)))
            .collect();
        if !constants.is_empty() {
            findings.push(Finding {
                offset: start(literal.syntax()),
                message: format!("copied name `{name}`: write {}", constants.join(" or ")),
            });
        }
    }
}

/// `x == "name"`, `x in ["name"]`, `d.has("name")` or a `match` branch. Elsewhere the same word
/// may mean something else.
fn is_compared(literal: &SyntaxNode) -> bool {
    let mut node = literal.clone();
    let is_comparison = |n: Option<SyntaxNode>| {
        let op = n.and_then(BinaryExpr::cast).and_then(|b| b.op());
        op.is_some_and(|op| {
            matches!(
                op,
                BinaryOp::Equal | BinaryOp::NotEqual | BinaryOp::In | BinaryOp::NotIn
            )
        })
    };
    while let Some(parent) = node.parent() {
        match parent.kind() {
            SyntaxKind::PAREN_EXPR | SyntaxKind::TERNARY_EXPR => node = parent,
            SyntaxKind::BINARY_EXPR => return is_comparison(Some(parent)),
            SyntaxKind::ARRAY => return is_comparison(parent.parent()),
            // An array pattern such as `["convoy", 0]` is a composite key.
            SyntaxKind::EXPR_PATTERN => {
                return parent
                    .parent()
                    .is_some_and(|p| p.kind() != SyntaxKind::ARRAY_PATTERN);
            }
            SyntaxKind::ARG_LIST => {
                let call = parent.parent().and_then(CallExpr::cast);
                return call.and_then(|c| called_name(&c)).as_deref() == Some("has");
            }
            _ => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    fn lines(source: &str) -> Vec<usize> {
        let units = "class_name Unit\nconst SPEARMAN := \"spearman\"\n";
        project_findings(&RULE, &[("units.gd", units), ("a.gd", source)])
            .into_iter()
            .map(|(_, line)| line)
            .collect()
    }

    #[test]
    fn reports() {
        for line in [
            "if t == \"spearman\": pass",
            "if \"spearman\" != t: pass",
            "if t in [\"spearman\"]: pass",
            "if \"spearman\" in v.file: pass",
            "if d.has(\"spearman\"): pass",
            "if r == (\"spearman\" if a else b): pass",
        ] {
            assert_eq!(lines(&format!("func f():\n\t{line}\n")), [2], "{line}");
        }
        let source = "func f():\n\tmatch k:\n\t\t\"spearman\", \"other\":\n\t\t\tpass\n";
        assert_eq!(lines(source), [3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "const T := {\"spearman\": 2.0}\nconst ROLE := \"spearman\"\n\
                      func f():\n\tvar a = icon_of(\"spearman\")\n\tvar c = {\"what\": \"spearman\"}\n\
                      \tif t == Unit.SPEARMAN: pass\n\tif t == \"unknown\": pass\n\
                      \tmatch k:\n\t\t[\"spearman\", 0]:\n\t\t\tpass\n";
        assert_eq!(lines(source), [0usize; 0]);
    }
}

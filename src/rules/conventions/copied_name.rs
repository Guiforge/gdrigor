//! A name of the game comes from its constant (`Unit.SPEARMAN`): a typo in a copy only shows up
//! while playing. The `names` setting lists the scripts whose string constants are such names.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Literal};
use gdsyntax::literal::LiteralValue;

use super::class_or_path;
use crate::context::{Context, is_compared, start, string_content};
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

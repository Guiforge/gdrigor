//! A word tested in several files without a constant: a typo only shows when the game runs.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Literal};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, is_compared, start, string_content};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "repeated-string",
    skip_tests: true,
    check,
};

const MIN_FILES: usize = 3;

/// The identifier-like text this literal is compared with or searched for.
pub fn tested_string(literal: &Literal) -> Option<String> {
    // Check the position first: reading the value means decoding the string.
    if !is_compared(literal.syntax()) {
        return None;
    }
    let LiteralValue::String(text) = literal.value()? else {
        return None;
    };
    let is_identifier = text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    is_identifier.then_some(text)
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let mut seen = Vec::new();
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some(text) = tested_string(&literal) else {
            continue;
        };
        if seen.contains(&text) {
            continue;
        }
        seen.push(text.clone());
        let files: Vec<&str> = cx
            .project
            .scripts
            .iter()
            .filter(|script| !script.is_test && script.strings.contains(&text))
            .map(|script| script.path.as_str())
            .collect();
        // One finding per text, in the first file.
        if files.len() < MIN_FILES || files.first() != Some(&cx.file) {
            continue;
        }
        if cx.project.scripts.iter().any(|script| {
            script
                .constants
                .iter()
                .any(|(_, v)| string_content(v) == Some(&text))
        }) {
            continue;
        }
        findings.push(Finding {
            offset: start(literal.syntax()),
            message: format!(
                "`{text}` is tested in {} files ({}): make it a constant",
                files.len(),
                files.join(", ")
            ),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    #[test]
    fn reports() {
        let a = "func f():\n\tif t == \"sword\": pass\n\tif t != \"sword\": pass\n";
        let b = "func g():\n\tif t in [(\"sword\")]: pass\n";
        let c = "func h():\n\tmatch t:\n\t\t\"sword\":\n\t\t\tpass\n";
        let found = project_findings(&RULE, &[("a.gd", a), ("b.gd", b), ("c.gd", c)]);
        assert_eq!(found, [("a.gd".to_string(), 2)]);
        let d = "func f():\n\tif d.has(\"sword\"): pass\n";
        let found = project_findings(&RULE, &[("a.gd", a), ("b.gd", b), ("d.gd", d)]);
        assert_eq!(found, [("a.gd".to_string(), 2)]);
    }

    #[test]
    fn stays_quiet() {
        let a = "func f():\n\tif t == \"sword\": pass\n\tfor k in [\"hover\"]: pass\n";
        let with_const = "const SWORD := \"sword\"\n";
        for files in [
            // only two files, or a constant, or a test file
            vec![("a.gd", a), ("b.gd", a)],
            vec![("a.gd", a), ("b.gd", a), ("c.gd", a), ("d.gd", with_const)],
            vec![
                ("a.gd", a),
                ("b.gd", a),
                ("c.gd", a),
                ("d.gd", "const SWORD := 'sword'\n"),
            ],
            vec![("a.gd", a), ("b.gd", a), ("test_c.gd", a)],
        ] {
            assert_eq!(project_findings(&RULE, &files), []);
        }
    }
}

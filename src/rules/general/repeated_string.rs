//! A word tested in several files without a constant: a typo only shows when the game runs.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Literal};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, code, enclosing_function, is_compared, start, string_content};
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
    (is_identifier && !is_part_of_text(literal)).then_some(text)
}

/// `"offset" in title`, where `title` is declared as a `String`: a part of a text, not a name.
fn is_part_of_text(literal: &Literal) -> bool {
    let list = literal
        .syntax()
        .parent()
        .and_then(BinaryExpr::cast)
        .filter(|b| matches!(b.op(), Some(BinaryOp::In | BinaryOp::NotIn)))
        .and_then(|b| b.rhs());
    let (Some(list), Some(function)) = (list, enclosing_function(literal.syntax())) else {
        return false;
    };
    let name = code(list.syntax()) + " : ";
    function.descendants().any(|n| {
        matches!(n.kind(), SyntaxKind::VAR | SyntaxKind::PARAM) && {
            let declaration = code(&n);
            let declaration = declaration.trim_start_matches("var ");
            declaration.strip_prefix(&name).is_some_and(|rest| {
                rest.starts_with("String")
                    || rest.ends_with(" as String")
                    || rest.starts_with("= \"")
            })
        }
    })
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
        let files = cx.project.files_testing(&text);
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
        // `b2` is a text, `b` may be a list.
        let other = "func f(b, o):\n\tvar b2 := o.x as String\n\treturn \"sword\" in b or b2\n";
        let files = [("a.gd", other), ("b.gd", other), ("c.gd", other)];
        assert_eq!(project_findings(&RULE, &files), [("a.gd".to_string(), 3)]);
        let d = "func f():\n\tif d.has(\"sword\"): pass\n";
        let found = project_findings(&RULE, &[("a.gd", a), ("b.gd", b), ("d.gd", d)]);
        assert_eq!(found, [("a.gd".to_string(), 2)]);
    }

    #[test]
    fn stays_quiet() {
        let a = "func f():\n\tif t == \"sword\": pass\n\tfor k in [\"hover\"]: pass\n";
        let with_const = "const SWORD := \"sword\"\n";
        let part = r#"func f(a: String, o):
	var b := o.x as String
	var c := "swords"
	return "sword" in a or "sword" in b or "sword" in c
"#;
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
            // a part of a text, not a name to look up
            vec![("a.gd", part), ("b.gd", part), ("c.gd", part)],
        ] {
            assert_eq!(project_findings(&RULE, &files), []);
        }
    }
}

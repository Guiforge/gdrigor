//! A word tested again and again without a constant: a typo only shows when the game runs.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, AttributeExpr, BinaryExpr, BinaryOp, Const, Literal};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, code, enclosing_function, is_compared, string_content};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "repeated-string",
    skip_tests: true,
    check,
};

const MIN_FILES: usize = 3;
const MIN_IN_FILE: usize = 3;

/// The identifier-like text this literal is compared with or searched for.
pub fn tested_string(literal: &Literal) -> Option<String> {
    // Check the position first: reading the value means decoding the string.
    if !is_compared(literal.syntax()) {
        return None;
    }
    let (LiteralValue::String(text) | LiteralValue::StringName(text)) = literal.value()? else {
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

/// The file writes `x.name`.
fn reads_field(cx: &Context, name: &str) -> bool {
    cx.nodes::<AttributeExpr>(SyntaxKind::ATTRIBUTE)
        .any(|a| a.name().is_some_and(|token| token.text() == name))
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Each word, its first literal, how many times this file tests it, and how many of those
    // are `has("word")`.
    let mut tested: Vec<(String, Literal, usize, usize)> = Vec::new();
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some(text) = tested_string(&literal) else {
            continue;
        };
        let parent = literal.syntax().parent();
        let key = usize::from(parent.is_some_and(|p| p.kind() == SyntaxKind::ARG_LIST));
        match tested.iter_mut().find(|(t, ..)| *t == text) {
            Some((.., count, keys)) => {
                *count += 1;
                *keys += key;
            }
            None => tested.push((text, literal, 1, key)),
        }
    }
    for (text, literal, mut count, keys) in tested {
        // `if d.has("label"): print(d.label)` reads a field: a constant would not be used there.
        if count >= MIN_IN_FILE && keys > 0 && reads_field(cx, &text) {
            count -= keys;
        }
        // `"run"` or `&"run"`.
        let is_word = |value: &str| string_content(value.trim_start_matches('&')) == Some(&text);
        let holds = |(_, value): &(String, String)| is_word(value);
        let own = cx
            .project
            .script(cx.file)
            .and_then(|script| script.constants.iter().find(|c| holds(c)));
        let message = if let Some((name, _)) = own {
            if count < MIN_IN_FILE {
                continue;
            }
            format!("`{text}` is tested {count} times while `{name}` holds it: write `{name}`")
        } else if cx
            .project
            .scripts
            .iter()
            .any(|script| script.constants.iter().any(holds))
            // One of a function or of an inner class: not visible everywhere in the file.
            || cx
                .nodes::<Const>(SyntaxKind::CONST)
                .filter_map(|c| c.initializer())
                .any(|value| is_word(&code(value.syntax())))
        {
            continue;
        } else {
            let files = cx.project.files_testing(&text);
            // Across files, one finding per text, in the first one.
            if files.len() >= MIN_FILES && files.first() == Some(&cx.file) {
                format!(
                    "`{text}` is tested in {} files ({}): make it a constant",
                    files.len(),
                    files.join(", ")
                )
            } else if count >= MIN_IN_FILE {
                format!("`{text}` is tested {count} times in this file: make it a constant")
            } else {
                continue;
            }
        };
        report(findings, literal.syntax(), message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{messages, project_findings};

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
    fn reports_in_one_file() {
        let body = "func f(t):\n\tif t == \"sword\": pass\n\tif t != \"sword\": pass\n\tif t == \"sword\": pass\n";
        let with = format!("const SWORD := \"sword\"\n{body}");
        for (source, end) in [
            (body, "make it a constant"),
            (with.as_str(), "write `SWORD`"),
        ] {
            let found = messages(&RULE, source);
            assert!(found.len() == 1 && found[0].ends_with(end), "{found:?}");
        }
        // A `StringName` is the same word, as a value tested and as a constant.
        let names =
            "func f(a):\n\tif a == &\"idle\" or a == \"idle\": pass\n\tif a != &\"idle\": pass\n";
        assert_eq!(messages(&RULE, names).len(), 1);
        for constant in [
            "const IDLE := &\"idle\"\n",
            "func g():\n\tconst IDLE := \"idle\"\n",
            "class C:\n\tconst IDLE := \"idle\"\n",
        ] {
            let found = messages(&RULE, &format!("{constant}{names}"));
            assert!(
                found.iter().all(|m| m.ends_with("write `IDLE`")),
                "{found:?}"
            );
        }
        // Keys of data, read as fields.
        let keys = "func f(d):\n\tif d.has(\"label\"): g(d.label)\n\tif d.has(\"label\"): pass\n\tif d.has(\"label\"): pass\n";
        assert_eq!(messages(&RULE, keys), Vec::<String>::new());
        // Once the constant is in another file, it is not for us to say.
        let files = [("a.gd", body), ("b.gd", "const SWORD := \"sword\"\n")];
        assert_eq!(project_findings(&RULE, &files), []);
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

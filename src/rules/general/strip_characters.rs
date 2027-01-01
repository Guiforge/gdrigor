//! `lstrip("res://")` removes every leading `r`, `e`, `s`, `:` and `/`, not that prefix.

use gdsyntax::ast::AstNode;

use crate::context::{Context, called_name, constant_string, receiver};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "strip-characters",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["lstrip", "rstrip"]) {
        let (Some(name), Some(characters), Some(_)) =
            (called_name(&call), call.arguments().next(), receiver(&call))
        else {
            continue;
        };
        let Some(text) = constant_string(cx, characters) else {
            continue;
        };
        if reads_as_a_word(&text) && !cx.project.declares_function(&name) {
            let (side, instead) = if name == "lstrip" {
                ("leading", "trim_prefix")
            } else {
                ("trailing", "trim_suffix")
            };
            report(
                findings,
                call.syntax(),
                format!(
                    "`{name}` removes every {side} character found in `{text}`, not that text: \
                     use `{instead}`"
                ),
            );
        }
    }
}

/// `res://`, `.png` or `Button`, and not a set of characters such as `0.`, `vV` or `abc`.
fn reads_as_a_word(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    let both_cases = letters
        .iter()
        .any(|c| c.is_lowercase() && c.to_uppercase().any(|upper| letters.contains(&upper)))
        && letters.len() < 4;
    // `abcdefghij` and `xyzXYZ` are alphabets.
    let is_alphabet = ["abc", "ABC", "xyz", "XYZ"]
        .iter()
        .any(|run| text.contains(run));
    if letters.len() < 2 || both_cases || is_alphabet {
        return false;
    }
    let is_word = text.chars().all(char::is_alphabetic);
    // A set of letters is usually written in order: `abc`, `aeiou`.
    let sorted = letters.windows(2).all(|pair| pair.first() <= pair.get(1));
    // `.,;x` is a set; `.png`, `res://` and `_name` are texts.
    let punctuation = text.chars().filter(|c| !c.is_alphanumeric()).count();
    if is_word {
        letters.len() > 2 && !sorted
    } else {
        punctuation < letters.len() || text.contains("://")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for call in [
            "s.lstrip(\"res://\")",
            "s.rstrip(\".png\")",
            "s.rstrip(\".gd\")",
            "s.lstrip(\"Button\")",
            "s.rstrip(\"_icon\")",
            "s.lstrip(PREFIX)",
        ] {
            let source = format!("const PREFIX = \"user://\"\nfunc f(s):\n\treturn {call}\n");
            assert_eq!(findings(&RULE, &source), [3], "{call}");
        }
    }

    #[test]
    fn stays_quiet() {
        for characters in [
            "0",
            "0.",
            " \\t\\n",
            "\\r\\n",
            "0123456789",
            "abc",
            "aeiou",
            "vV",
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "0123456789ABCDEFabcdef_",
            "xX",
            " .,;:!?",
            "-_ ",
            "[]",
        ] {
            let source = format!("func f(s):\n\treturn s.lstrip(\"{characters}\")\n");
            assert_eq!(findings(&RULE, &source), [], "{characters}");
        }
        let source = "func f(s, c):\n\treturn s.rstrip(c) + s.trim_suffix(\".png\")\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

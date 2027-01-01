//! `lstrip("res://")` removes every leading `r`, `e`, `s`, `:` and `/`, not that prefix.

use std::collections::HashSet;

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

/// Surely a prefix or a suffix, and not a set of characters such as `uUlL` or `aeiou`: a path
/// with `://`, an extension such as `.png`, or a word with a letter written twice.
fn reads_as_a_word(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if text.contains("://") {
        return true;
    }
    if let Some(extension) = text.strip_prefix('.') {
        let is_part = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.';
        return letters.len() > 1 && extension.chars().all(is_part);
    }
    let mut seen = HashSet::new();
    letters.len() > 2 && !letters.iter().all(|letter| seen.insert(letter))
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
            "uUlL",
            "fFlL",
            "aeiouAEIOU",
            "+-xXbB",
            "ntr ",
            ".eE",
            "_icon",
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

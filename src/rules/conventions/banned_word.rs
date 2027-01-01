//! Words listed in `[banned-words]` must not reach the text a player reads.

use gdsyntax::ast::{AstNode, CallExpr, DictEntry, Literal};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, called_name, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "banned-word",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let banned = &cx.project.settings.banned_words;
    if banned.is_empty() {
        return;
    }
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        // A single lowercase word is a key or an identifier, all capitals an environment
        // variable. A sentence or a capitalized word is a label.
        let Some(LiteralValue::String(text)) = literal.value() else {
            continue;
        };
        let is_label = text.starts_with(char::is_uppercase) && text.contains(char::is_lowercase);
        if !is_label && !text.trim().contains(' ') {
            continue;
        }
        let Some((word, better)) = find_banned(banned, &text) else {
            continue;
        };
        if is_for_developers(literal.syntax()) {
            continue;
        }
        findings.push(Finding {
            offset: start(literal.syntax()),
            message: format!("`{word}` in text the player reads: write `{better}`"),
        });
    }
}

/// Whole words only, singular or plural: `haystack` does not contain `stack`.
fn find_banned<'a>(banned: &'a [(String, String)], text: &str) -> Option<&'a (String, String)> {
    let text = text.to_lowercase();
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .find_map(|word| {
            let singular = word.strip_suffix('s').unwrap_or(word);
            banned.iter().find(|(b, _)| b == word || b == singular)
        })
}

/// Logs, assertions and dictionary keys are never shown to the player.
fn is_for_developers(node: &SyntaxNode) -> bool {
    let key = node
        .parent()
        .and_then(DictEntry::cast)
        .and_then(|e| e.key())
        .is_some_and(|k| k.syntax() == node);
    key || node.ancestors().any(|a| {
        a.kind() == SyntaxKind::ASSERT_STMT
            || CallExpr::cast(a)
                .and_then(|c| called_name(&c))
                .is_some_and(|n| {
                    n.starts_with("print") || matches!(n.as_str(), "push_error" | "push_warning")
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "const M := [[\"faith\", \"+1 tier\"]]\n\nfunc f():\n\
                      \tvar a = \"count one tier more\"\n\tvar b = \"Your stacks: %d\" % n\n\
                      \tvar c = \"Split\"\n\tvar d = { \"text\": \"the seed of the world\" }\n";
        assert_eq!(findings(&RULE, source), [1, 4, 5, 6, 7]);
        for line in ["l.push_back(\"A stack of soldiers\")", "b.text = \"Split\""] {
            assert_eq!(
                findings(&RULE, &format!("func f():\n\t{line}\n")),
                [2],
                "{line}"
            );
        }
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar a = d[\"stacks\"]\n\tb.connect(\"merge\")\n\
                      \tprint(\"seed of the world \", g)\n\tprinterr(\"a b bug\")\n\
                      \tpush_error(\"empty stack here\" % x)\n\tassert(a, \"a stack expected\")\n\
                      \tvar c = { \"the stack\": 1 }\n\tvar e = \"stacking and haystacks\" # the stack\n\
                      \tvar g = [\"SEED\"]\n\tvar h = \"stack\"\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
    }
}

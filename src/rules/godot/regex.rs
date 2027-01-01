//! A malformed pattern only shows at run time, as an invalid `RegEx` whose `search` returns `null`,
//! and a `search` that finds nothing returns `null` too.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr};

use super::runs_every_frame;
use crate::context::{
    Context, enclosing_named_function, is_call_to, receiver, receiver_code, string_value,
};
use crate::rules::{Finding, Rule, report};

pub const IN_LOOP: Rule = Rule {
    name: "regex-in-loop",
    skip_tests: true,
    check: in_loop,
};

pub const UNCHECKED_MATCH: Rule = Rule {
    name: "unchecked-regex-match",
    skip_tests: false,
    check: unchecked_match,
};

pub const INVALID: Rule = Rule {
    name: "invalid-regex",
    skip_tests: false,
    check: invalid,
};

/// Every compilation of a pattern written as a literal.
fn compiled_patterns<'a>(cx: &'a Context) -> impl Iterator<Item = (CallExpr, String)> + 'a {
    cx.calls(&["create_from_string", "compile"])
        .filter_map(|call| {
            let compiles = if is_call_to(&call, &["compile"]) {
                receiver(&call).is_some()
            } else {
                receiver_code(&call).as_deref() == Some("RegEx")
            };
            let pattern = string_value(call.arguments().next()?)?;
            compiles.then_some((call, pattern))
        })
}

fn in_loop(cx: &Context, findings: &mut Vec<Finding>) {
    for (call, _) in compiled_patterns(cx) {
        // Only the body repeats: what a `for` iterates over is evaluated once.
        let looped = call.syntax().ancestors().any(|a| {
            a.kind() == SyntaxKind::SUITE
                && a.parent().is_some_and(|p| {
                    matches!(p.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT)
                })
        });
        let every_frame =
            enclosing_named_function(call.syntax()).is_some_and(|f| runs_every_frame(&f));
        if looped || every_frame {
            report(
                findings,
                call.syntax(),
                "pattern compiled again on every pass: build the `RegEx` once and keep it",
            );
        }
    }
}

fn unchecked_match(cx: &Context, findings: &mut Vec<Finding>) {
    if cx.project.declares_function("search") {
        return;
    }
    for call in cx.calls(&["search"]) {
        // `TextEdit.search` has four arguments.
        let of_regex = (1..=3).contains(&call.arguments().count());
        let parent = call.syntax().parent();
        if of_regex && parent.is_some_and(|p| p.kind() == SyntaxKind::ATTRIBUTE) {
            report(
                findings,
                call.syntax(),
                "`search` returns `null` without a match: keep the result and test it",
            );
        }
    }
}

fn invalid(cx: &Context, findings: &mut Vec<Finding>) {
    for (call, pattern) in compiled_patterns(cx) {
        if let Some(fault) = fault(&pattern) {
            report(
                findings,
                call.syntax(),
                format!("invalid pattern, {fault}: fix or escape it"),
            );
        }
    }
}

/// Only what PCRE2 surely rejects; anything else passes.
fn fault(pattern: &str) -> Option<&'static str> {
    // Extended mode has comments, where anything goes.
    if pattern.contains("(?x") {
        return None;
    }
    let mut chars = pattern.chars().peekable();
    let mut open = 0usize;
    // At the start of the pattern, a group or a branch there is nothing to repeat.
    let mut at_start = true;
    while let Some(c) = chars.next() {
        let after_start = std::mem::replace(&mut at_start, false);
        match c {
            '\\' => match chars.next() {
                None => return Some("`\\` at the end"),
                // Everything in `\Q...\E` is literal.
                Some('Q') => {
                    while let Some(d) = chars.next() {
                        if d == '\\' && chars.next_if_eq(&'E').is_some() {
                            break;
                        }
                    }
                }
                Some(_) => {}
            },
            '[' => {
                chars.next_if_eq(&'^');
                chars.next_if_eq(&']');
                loop {
                    match chars.next() {
                        None => return Some("`[` never closed"),
                        Some(']') => break,
                        Some('\\') => {
                            chars.next();
                        }
                        // The `]` of `[:alpha:]` does not close the class, the one of `[:a]` does.
                        Some('[') if chars.peek() == Some(&':') => {
                            let rest: String = chars.clone().skip(1).collect();
                            let name = rest.split_once(":]").map(|(name, _)| name);
                            if name.is_some_and(|n| !n.contains(['[', ']'])) {
                                while chars.next().is_some_and(|d| d != ']') {}
                            }
                        }
                        Some(_) => {}
                    }
                }
            }
            '(' => {
                if chars.next_if_eq(&'*').is_some() {
                    // `(*UTF)` is a verb, `(*atomic:...)` a group like any other.
                    while chars
                        .next_if(|d| d.is_ascii_lowercase() || *d == '_')
                        .is_some()
                    {}
                    if chars.next_if_eq(&':').is_some() {
                        open += 1;
                        at_start = true;
                    } else {
                        while chars.next().is_some_and(|d| d != ')') {}
                    }
                    continue;
                }
                open += 1;
                at_start = true;
                if chars.next_if_eq(&'?').is_some() {
                    if chars.next_if_eq(&'#').is_some() {
                        while chars.next().is_some_and(|d| d != ')') {}
                        open -= 1;
                        at_start = false;
                    } else {
                        at_start = chars.next_if(|d| ":=!>|".contains(*d)).is_some();
                    }
                }
            }
            ')' => {
                let Some(fewer) = open.checked_sub(1) else {
                    return Some("`)` without `(`");
                };
                open = fewer;
            }
            '|' => at_start = true,
            '*' | '+' | '?' if after_start => return Some("quantifier with nothing to repeat"),
            '{' if after_start && chars.peek().is_some_and(char::is_ascii_digit) => {
                let rest: String = chars.clone().collect();
                let bounds = rest.split_once('}').map(|(b, _)| b);
                if bounds.is_some_and(|b| b.chars().all(|d| d.is_ascii_digit() || d == ',')) {
                    return Some("quantifier with nothing to repeat");
                }
            }
            _ => {}
        }
    }
    (open > 0).then_some("`(` never closed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tfor l in lines:\n\t\tvar r := RegEx.create_from_string(\"a\")\n\
                      \twhile x:\n\t\tre.compile(\"b\")\n\nfunc _draw():\n\tre.compile(\"c\")\n\n\
                      func _process(_d):\n\tre.compile(\"d\")\n\n\
                      func _physics_process(_d):\n\tre.compile(\"e\")\n";
        assert_eq!(findings(&IN_LOOP, source), [3, 5, 8, 11, 14]);
        let source = "func f():\n\tvar a = r.search(s).get_string()\n\
                      \tvar b = RegEx.create_from_string(\"a\").search(s).strings\n";
        assert_eq!(findings(&UNCHECKED_MATCH, source), [2, 3]);
        let source = "func f():\n\tRegEx.create_from_string(\"(a\")\n\tre.compile(\"a\")\n";
        assert_eq!(findings(&INVALID, source), [2]);
        // Godot 4.8 rejects these patterns and accepts the ones in `stays_quiet`.
        for pattern in [
            "(a",
            "a)",
            "[a",
            "*a",
            "+a",
            "?a",
            "a\\",
            "a|*b",
            "{2}a",
            "[[:alpha:",
            "(?:+a)",
            "(?=+)",
            "a|+",
        ] {
            assert!(fault(pattern).is_some(), "{pattern}");
        }
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar r := RegEx.create_from_string(\"a\")\n\
                      \tfor m in RegEx.create_from_string(\"a\").search_all(l):\n\t\tpass\n\
                      \tfor shape in shapes:\n\t\tpatterns.append(RegEx.create_from_string(shape))\n";
        assert_eq!(findings(&IN_LOOP, source), []);
        let source = "func f():\n\tvar m := r.search(s)\n\tif m:\n\t\tm.get_string()\n\
                      \tif r.search(s) != null:\n\t\tpass\n\tvar n = r.search_all(s).size()\n\
                      \tvar column = text_edit.search(s, 0, 1, 2).x\n";
        assert_eq!(findings(&UNCHECKED_MATCH, source), []);
        let own = "func f():\n\tvar a = index.search(s).name\n\nfunc search(s):\n\treturn s\n";
        assert_eq!(findings(&UNCHECKED_MATCH, own), []);
        for pattern in [
            "a]",
            "a{",
            "(?i)a",
            "[(]",
            "\\(",
            "[]a]",
            "[^]]",
            "a(?#x)",
            "\\Q(\\E",
            "[[:alpha:]]",
            "a*?",
            "\"(?:u:)?(%s)\"",
            "(?<!a)b",
            "(?<name>a)",
            "{a}",
            "(*atomic:(a))",
            "(*UTF)a",
            "[a[:b]",
            "[[:]",
            "[[:a[:]",
            "[[:a]:]",
            "(?x)a # (",
        ] {
            assert!(fault(pattern).is_none(), "{pattern}");
        }
    }
}

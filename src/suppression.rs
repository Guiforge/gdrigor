//! `# gdrigor: ignore=rule,rule (reason)` for a statement, `ignore-file=` for a file. The prefix is
//! ours because GDQuest's linter already reads `gdlint-ignore`.

use gdsyntax::ast::{self, AstNode, Func, Stmt};
use gdsyntax::rowan::TextRange;
use gdsyntax::{SyntaxKind, SyntaxNode, SyntaxToken, SyntaxTree};

use crate::context::{Context, start};
use crate::rules::{Edit, Finding, INVALID_IGNORE, UNUSED_IGNORE};

/// One rule named by an ignore comment.
struct Ignore {
    offset: usize,
    scope: Scope,
    rule: String,
    used: bool,
}

enum Scope {
    Lines(Vec<usize>),
    File,
}

/// Removes the silenced findings, adds the invalid and unused ignore comments, and returns how many
/// findings were silenced. `ran`: the rules that checked this file, the only ones whose ignore
/// comment can be called unused.
pub fn apply(
    cx: &Context,
    known: &[&str],
    ran: &[&str],
    findings: &mut Vec<(&'static str, Finding)>,
) -> usize {
    let mut ignores = Vec::new();
    let mut invalid = Vec::new();
    for (offset, comment, parsed) in ignore_comments(cx, known) {
        match parsed {
            Ok(parsed) => ignores.extend(parsed.rules.into_iter().map(|rule| Ignore {
                offset,
                scope: if parsed.whole_file {
                    Scope::File
                } else {
                    Scope::Lines(target_lines(cx.tree, comment))
                },
                rule,
                used: false,
            })),
            Err(message) => {
                let fix = Vec::new();
                invalid.push((
                    INVALID_IGNORE,
                    Finding {
                        offset,
                        message,
                        fix,
                    },
                ));
            }
        }
    }
    let before = findings.len();
    if !ignores.is_empty() {
        findings.retain(|(rule, finding)| {
            let mut lines = statement_lines(cx.tree, finding.offset);
            lines.push(cx.tree.position(finding.offset).line);
            let mut silenced = false;
            for ignore in ignores.iter_mut().filter(|i| i.rule == *rule) {
                if matches!(&ignore.scope, Scope::Lines(l) if l.iter().any(|l| lines.contains(l))) {
                    ignore.used = true;
                    silenced = true;
                }
            }
            // `ignore-file` is only used by what the line comments let through.
            if !silenced
                && let Some(ignore) = ignores
                    .iter_mut()
                    .find(|i| i.rule == *rule && matches!(i.scope, Scope::File))
            {
                ignore.used = true;
                silenced = true;
            }
            !silenced
        });
    }
    let silenced = before - findings.len();
    let is_stale = |i: &Ignore| !i.used && ran.contains(&i.rule.as_str());
    for ignore in &ignores {
        if is_stale(ignore) {
            let place = match ignore.scope {
                Scope::Lines(_) => "here",
                Scope::File => "in this file",
            };
            let message = format!(
                "`{}` reports nothing {place}: remove it from the comment",
                ignore.rule
            );
            let offset = ignore.offset;
            // One fix for the whole comment, which every stale rule of it carries.
            let kept: Vec<_> = ignores
                .iter()
                .filter(|i| i.offset == offset && !is_stale(i))
                .map(|i| i.rule.as_str())
                .collect();
            let fix = comment_fix(cx, known, offset, &kept);
            findings.push((
                UNUSED_IGNORE,
                Finding {
                    offset,
                    message,
                    fix,
                },
            ));
        }
    }
    findings.append(&mut invalid);
    silenced
}

/// Leaves only the `kept` rules in the comment at `offset`, or removes it when none is left.
fn comment_fix(cx: &Context, known: &[&str], offset: usize, kept: &[&str]) -> Vec<Edit> {
    let found = ignore_comments(cx, known)
        .into_iter()
        .find(|(o, _, _)| *o == offset);
    let Some((_, comment, Ok(parsed))) = found else {
        return Vec::new();
    };
    let text = comment.text();
    let end = offset + text.len();
    if !kept.is_empty() {
        let Some(list) = text.find("ignore").and_then(|at| {
            let equals = at + text.get(at..)?.find('=')?;
            Some(equals + 1..parsed.list_end)
        }) else {
            return Vec::new();
        };
        return vec![Edit::new(
            offset + list.start..offset + list.end,
            kept.join(","),
        )];
    }
    let source = cx.tree.source();
    let before = source.get(..offset).unwrap_or_default();
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let indent = before.get(line_start..).unwrap_or_default();
    let code = indent.trim_start_matches('\u{feff}');
    if code.trim().is_empty() {
        // Alone on its line, which goes away. A BOM stays.
        let start = line_start + indent.len() - code.len();
        let rest = source.get(end..).unwrap_or_default();
        let line_end = rest.find('\n').map_or(source.len(), |at| end + at + 1);
        vec![Edit::new(start..line_end, "")]
    } else {
        vec![Edit::new(before.trim_end().len()..end, "")]
    }
}

struct Parsed {
    whole_file: bool,
    rules: Vec<String>,
    /// Length of the text up to the end of the last rule name.
    list_end: usize,
}

/// The ignore comments of the file with their offset, and what is wrong with the invalid ones.
fn ignore_comments<'a>(
    cx: &Context<'a>,
    known: &[&str],
) -> Vec<(usize, &'a SyntaxToken, Result<Parsed, String>)> {
    let mut found = Vec::new();
    // `##` is documentation, never an ignore comment.
    for comment in cx
        .comments
        .iter()
        .filter(|c| c.kind() == SyntaxKind::COMMENT)
    {
        let text = comment.text().strip_prefix('#').unwrap_or_default();
        let Some(directive) = text.trim().strip_prefix("gdrigor:") else {
            continue;
        };
        let offset = usize::from(comment.text_range().start());
        let mut parsed = parse(directive, known);
        if let Ok(p) = &mut parsed {
            p.list_end += comment.text().find(directive).unwrap_or_default();
            // Further down, nobody would see it when opening the file.
            if p.whole_file && offset > first_function(cx) {
                parsed = Err("misplaced `ignore-file`: move it above the first function".into());
            }
        }
        found.push((offset, comment, parsed));
    }
    found
}

/// The offset of the first function, the limit for `ignore-file`.
pub fn first_function(cx: &Context) -> usize {
    cx.nodes::<Func>(SyntaxKind::FUNC)
        .next()
        .map_or(usize::MAX, |f| start(f.syntax()))
}

/// Where to add `,rule` to the first valid `ignore-file`, if there is one.
pub fn file_list_end(cx: &Context, known: &[&str]) -> Option<usize> {
    ignore_comments(cx, known)
        .into_iter()
        .filter_map(|(offset, _, parsed)| Some((offset, parsed.ok()?)))
        .find(|(_, parsed)| parsed.whole_file)
        .map(|(offset, parsed)| offset + parsed.list_end)
}

/// Reads what follows `gdrigor:`.
fn parse(directive: &str, known: &[&str]) -> Result<Parsed, String> {
    let usage = "write `# gdrigor: ignore=rule,rule (reason)` or `ignore-file=`";
    let (whole_file, rest) = [(false, "ignore="), (true, "ignore-file=")]
        .into_iter()
        .find_map(|(file, word)| Some((file, directive.trim_start().strip_prefix(word)?)))
        .ok_or_else(|| format!("unknown comment: {usage}"))?;
    let (list, reason) = rest.split_at(rest.find('(').unwrap_or(rest.len()));
    let mut rules = Vec::new();
    for rule in list.split(',').map(str::trim) {
        if !known.contains(&rule) {
            return Err(format!("unknown rule `{rule}`: {usage}"));
        }
        if !rules.iter().any(|r| r == rule) {
            rules.push(rule.to_string());
        }
    }
    let reason = reason
        .strip_prefix('(')
        .and_then(|r| r.trim_end().strip_suffix(')'));
    if reason.is_none_or(|r| r.trim().is_empty()) {
        return Err(format!("missing reason: {usage}"));
    }
    Ok(Parsed {
        whole_file,
        rules,
        list_end: directive.len() - rest.len() + list.trim_end().len(),
    })
}

/// The lines an ignore comment covers. Alone on its line: the comments just below and the next line
/// of code. After code: its own line, and the first line of the statement that ends there or opens
/// its block there, because the formatter splits long statements.
fn target_lines(tree: &SyntaxTree, comment: &SyntaxToken) -> Vec<usize> {
    let offset = usize::from(comment.text_range().start());
    let line_of = |offset: usize| tree.position(offset).line;
    let before = tree.source().get(..offset).unwrap_or_default();
    let line_start = before.rsplit('\n').next().unwrap_or("");
    if line_start.trim_start_matches('\u{feff}').trim().is_empty() {
        let mut lines: Vec<usize> = Vec::new();
        for token in std::iter::successors(comment.next_token(), SyntaxToken::next_token) {
            let line = line_of(token.text_range().start().into());
            if ast::is_code(&token) {
                lines.push(line);
                break;
            }
            if is_comment(&token) && lines.last().is_none_or(|l| l + 1 == line) {
                lines.push(line);
            }
        }
        return lines;
    }
    let mut lines = vec![line_of(offset)];
    let last_code =
        std::iter::successors(comment.prev_token(), SyntaxToken::prev_token).find(ast::is_code);
    if let Some(token) = last_code
        && let Some(statement) = token.parent_ancestors().find(is_statement)
    {
        let ends_here =
            ast::code_range(&statement).is_some_and(|r| r.end() == token.text_range().end());
        let opens_block = token.kind() == SyntaxKind::COLON
            && token.parent_ancestors().take(2).any(|a| a == statement);
        if ends_here || opens_block {
            lines.push(line_of(start(&statement)));
        }
    }
    lines
}

// `elif` counts on its own: an ignore comment on the `if` must not silence the next conditions.
fn is_statement(node: &SyntaxNode) -> bool {
    use SyntaxKind::{CLASS, ELIF_CLAUSE, ENUM, FUNC, SIGNAL};
    matches!(node.kind(), CLASS | ELIF_CLAUSE | ENUM | FUNC | SIGNAL)
        || Stmt::cast(node.clone()).is_some()
}

fn is_comment(token: &SyntaxToken) -> bool {
    matches!(token.kind(), SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT)
}

/// The first line of the smallest statement around the offset. When it is the whole body of a
/// lambda, also the first line of the statement that holds the lambda: the formatter unfolds it.
/// Nothing for a comment: only its own line counts, not the block around it.
pub fn statement_lines(tree: &SyntaxTree, offset: usize) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut node = u32::try_from(offset)
        .ok()
        .map(|o| TextRange::at(o.into(), 1.into()))
        .filter(|range| tree.root().text_range().contains_range(*range))
        // Not `token_at_offset`, which visits every statement of a block to find one.
        .and_then(|range| tree.root().covering_element(range).into_token())
        .filter(|t| !is_comment(t))
        .and_then(|t| t.parent_ancestors().find(is_statement));
    while let Some(statement) = node {
        lines.push(tree.position(start(&statement)).line);
        node = statement
            .parent()
            .and_then(|block| {
                let lambda = block.parent().filter(|p| p.kind() == SyntaxKind::LAMBDA)?;
                let statements = block.children().filter(|n| Stmt::cast(n.clone()).is_some());
                (statements.count() == 1).then_some(lambda)
            })
            .and_then(|lambda| lambda.ancestors().find(is_statement));
    }
    lines
}

/// A line that only holds an ignore comment: rules that count lines skip it.
pub fn is_ignore_line(line: &str) -> bool {
    let comment = line.trim_start().strip_prefix('#');
    comment.is_some_and(|c| c.trim_start().starts_with("gdrigor:"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Diagnostic, Rule, all};
    use crate::testing;

    fn run_rules(rules: &[&Rule], source: &str) -> (Vec<Diagnostic>, usize) {
        testing::run(rules, &[("a.gd", source)], "".as_ref())
    }

    /// The (line, rule) pairs left and how many findings were silenced.
    fn run(source: &str) -> (Vec<(usize, &'static str)>, usize) {
        // One rule only, so that a new rule never changes these tests.
        let active: Vec<_> = all().filter(|r| r.name == "size-zero").collect();
        let (left, silenced) = run_rules(&active, source);
        (left.iter().map(|d| (d.line, d.rule)).collect(), silenced)
    }

    #[test]
    fn invalid() {
        for comment in [
            "# gdrigor: ignore=size-zero",
            "# gdrigor: ignore=size-zero ()",
            "# gdrigor: ignore=unknown (r)",
            "# gdrigor: ignore=size-zero,unknown (r)",
            "# gdrigor: ignore=size-zero, (r)",
            "# gdrigor: ignore-file=size-zero",
            "# gdrigor: ignore-file=unknown (r)",
            // Below the first function.
            "# gdrigor: ignore-file=size-zero (r)",
            "# gdrigor: ignored",
        ] {
            let (left, silenced) = run(&format!("func f():\n\tvar a = l.size() == 0 {comment}\n"));
            assert_eq!(left, [(2, "size-zero"), (2, INVALID_IGNORE)], "{comment}");
            assert_eq!(silenced, 0);
        }
    }

    #[test]
    fn end_of_line() {
        let result = run(
            "func f():\n\tvar a = l.size() == 0 # gdrigor: ignore=size-zero (r)\n\tvar b = l.size() == 0\n",
        );
        assert_eq!(result, (vec![(3, "size-zero")], 1));
    }

    #[test]
    fn above_a_statement_on_several_lines() {
        let result = run(
            "func f():\n\t# gdrigor: ignore=size-zero (r)\n\n\t# other\n\tvar a = (\n\t\tx\n\t\tand l.size() == 0\n\t)\n\tvar b = l.size() == 0\n",
        );
        assert_eq!(result, (vec![(9, "size-zero")], 1));
    }

    #[test]
    fn not_in_a_string_or_documentation() {
        let result = run(
            "func f():\n\tvar s = \"# gdrigor: ignore=size-zero (r)\"\n\t## gdrigor: ignore=size-zero (r)\n\tvar a = l.size() == 0\n",
        );
        assert_eq!(result, (vec![(4, "size-zero")], 0));
    }

    #[test]
    fn end_of_line_after_the_formatter() {
        let result = run(
            "var m := (\n\tl.size() == 0\n) # gdrigor: ignore=size-zero (r)\n\nfunc f():\n\
             \tif (\n\t\tl.size() == 0\n\t): # gdrigor: ignore=size-zero (r)\n\t\tpass\n\
             \tg(\n\t\tl.size() == 0,\n\t) # gdrigor: ignore=size-zero (r)\n\
             \tg(\n\t\tfunc() -> bool:\n\t\t\treturn l.size() == 0,\n\t\t1,\n\t) # gdrigor: ignore=size-zero (r)\n\
             \t# gdrigor: ignore=size-zero (r)\n\tg(\n\t\tfunc() -> bool:\n\t\t\treturn l.size() == 0,\n\t)\n",
        );
        assert_eq!(result, (vec![], 5));
    }

    #[test]
    fn does_not_spill_over() {
        // A line inside a table, an `elif`, and a lambda with two statements.
        let (mut left, _) = run(
            "var t := {\n\t\"a\": l.size() == 0,\n\t\"b\": 1, # gdrigor: ignore=size-zero (r)\n}\n\n\
             func f():\n\t# gdrigor: ignore=size-zero (r)\n\tif l.size() == 0:\n\t\tpass\n\telif l.size() == 0:\n\t\tpass\n\
             \t# gdrigor: ignore=size-zero (r)\n\tg(func():\n\t\th()\n\t\treturn l.size() == 0\n\t)\n",
        );
        left.sort_unstable();
        assert_eq!(
            left,
            [
                (2, "size-zero"),
                (3, UNUSED_IGNORE),
                (10, "size-zero"),
                (12, UNUSED_IGNORE),
                (15, "size-zero"),
            ]
        );
    }

    #[test]
    fn unused() {
        // `in-keys` did not run: nobody knows whether its comment is useful.
        let source = "func f():\n\t# gdrigor: ignore=size-zero (r)\n\tpass\n\t# gdrigor: ignore=in-keys (r)\n\tpass\n";
        assert_eq!(run(source), (vec![(2, UNUSED_IGNORE)], 0));
    }

    #[test]
    fn unused_only_if_the_rule_checks_the_file() {
        for (skip_tests, file, count) in [
            (true, "test_x.gd", 0),
            (true, "level.gd", 1),
            (false, "test_x.gd", 1),
        ] {
            let quiet = Rule {
                name: "size-zero",
                skip_tests,
                check: |_, _| {},
            };
            for form in ["ignore", "ignore-file"] {
                let source = format!("# gdrigor: {form}=size-zero (r)\nvar a\n");
                let (left, _) = testing::run(&[&quiet], &[(file, &source)], "".as_ref());
                assert_eq!(left.len(), count, "{form} {file} {skip_tests}");
            }
        }
    }

    #[test]
    fn several_rules() {
        let source = "func f():\n\t# gdrigor: ignore=size-zero, in-keys (r)\n\tif l.size() == 0 or k in d.keys():\n\t\tpass\n";
        assert_eq!(run(source), (vec![], 1));
        let both: Vec<_> = all()
            .filter(|r| ["size-zero", "in-keys"].contains(&r.name))
            .collect();
        assert_eq!(run_rules(&both, source), (vec![], 2));
        // The message names the rule to remove.
        for form in ["ignore", "ignore-file"] {
            let source =
                format!("# gdrigor: {form}=size-zero,in-keys (r)\nvar a := l.size() == 0\n");
            let (left, silenced) = run_rules(&both, &source);
            assert_eq!((left.len(), left[0].rule, silenced), (1, UNUSED_IGNORE, 1));
            assert!(left[0].message.contains("`in-keys`"), "{}", left[0].message);
        }
    }

    #[test]
    fn split_declarations() {
        let reports_bad = Rule {
            name: "size-zero",
            skip_tests: false,
            check: |cx, findings| {
                for (offset, _) in cx.tree.source().match_indices("bad") {
                    let message = String::new();
                    findings.push(Finding {
                        offset,
                        message,
                        fix: Vec::new(),
                    });
                }
            },
        };
        let comment = "# gdrigor: ignore=size-zero (r)";
        for (head, body) in [
            ("func f(\n\tbad: int,\n) -> void:", "\n\tpass"),
            ("static func f(\n\tbad: int,\n):", "\n\tpass"),
            ("@rpc\nfunc bad() -> void:", "\n\tpass"),
            ("class A \\\n\textends bad:", "\n\tvar x"),
            ("signal s(\n\tbad: int,\n)", ""),
            ("enum E {\n\tbad,\n}", ""),
            ("const C := [\n\tbad,\n]", ""),
            ("var v := [\n\tbad,\n]", ""),
        ] {
            for source in [
                format!("{head} {comment}{body}\n"),
                format!("{comment}\n{head}{body}\n"),
            ] {
                assert_eq!(run_rules(&[&reports_bad], &source), (vec![], 1), "{source}");
            }
        }
        // The body is not part of the signature.
        let source = format!("{comment}\nfunc f():\n\tbad()\n\t# bad\n");
        let (left, _) = run_rules(&[&reports_bad], &source);
        let lines: Vec<_> = left.iter().map(|d| d.line).collect();
        assert_eq!(lines, [1, 3, 4]);
    }

    #[test]
    fn finding_on_a_comment() {
        let reports_bad_comment = Rule {
            name: "size-zero",
            skip_tests: false,
            check: |cx, findings| {
                for c in cx.comments.iter().filter(|c| c.text().contains("bad")) {
                    let offset = c.text_range().start().into();
                    let message = String::new();
                    findings.push(Finding {
                        offset,
                        message,
                        fix: Vec::new(),
                    });
                }
            },
        };
        let lines = |source: &str| {
            let (left, _) = run_rules(&[&reports_bad_comment], source);
            left.iter().map(|d| d.line).collect::<Vec<_>>()
        };
        let comment = "# gdrigor: ignore=size-zero (r)";
        // Covers the comments below it, down to the first blank line.
        let block = format!("func f():\n\t{comment}\n\t## a\n\t# bad\n\n\t# bad\n\tpass # bad\n");
        assert_eq!(lines(&block), [6]);
        assert!(lines(&format!("var a\n{comment}\n# bad\n")).is_empty());
        assert!(lines("# gdrigor: ignore-file=size-zero (r)\nvar a\n# bad\n\n# bad\n").is_empty());
    }

    #[test]
    fn whole_file() {
        let body = "\nfunc f():\n\tvar a = l.size() == 0\n\tvar b = l.size() == 0\n";
        for head in [
            "# gdrigor: ignore-file=size-zero (r)\nextends Node",
            "extends Node # gdrigor: ignore-file=size-zero (r)",
            "extends Node\n\n# gdrigor: ignore-file=size-zero (r)",
        ] {
            assert_eq!(run(&format!("{head}\n{body}")), (vec![], 2), "{head}");
        }
    }

    #[test]
    fn whole_file_only_for_what_is_left() {
        let source = "# gdrigor: ignore-file=size-zero (r)\nvar a = l.size() == 0 # gdrigor: ignore=size-zero (r)\n";
        assert_eq!(run(source), (vec![(1, UNUSED_IGNORE)], 1));
        let two = format!("{source}var b = l.size() == 0\n");
        assert_eq!(run(&two), (vec![], 2));
    }

    #[test]
    fn recognises_ignore_lines() {
        assert!(is_ignore_line("\t# gdrigor: ignore=a (r)") && is_ignore_line("#gdrigor: x"));
        assert!(!is_ignore_line("## gdrigor: ignore=a (r)") && !is_ignore_line("gdrigor:"));
    }
}

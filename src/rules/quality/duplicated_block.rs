//! The same block of code copied in two places: a fix made to one copy is missing from the other.
//!
//! Each thread keeps, for each run of statements long enough, a fingerprint of its tokens. The
//! fingerprints then meet in one map: no two files are ever compared.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use gdsyntax::ast::{self, AstNode, Func};
use gdsyntax::{SyntaxKind, SyntaxNode, SyntaxTree};

use crate::context::{Context, nodes};
use crate::index::Index;
use crate::project::{Project, Script};
use crate::rules::{Finding, Rule, is_generated};
use crate::settings::Settings;

pub const RULE: Rule = Rule {
    name: "duplicated-block",
    skip_tests: true,
    check,
};

/// A run of whole statements of one function, long enough to be worth sharing.
pub struct Window {
    fingerprint: u64,
    start: usize,
    end: usize,
    line: usize,
}

const MIN_TOKENS: usize = 70;
const MIN_LINES: usize = 7;
const MIN_STATEMENTS: usize = 3;

/// A code token, read once for all the windows that hold it.
struct Token {
    start: usize,
    end: usize,
    hash: u64,
    /// How many indented blocks hold it.
    depth: u32,
    line: usize,
}

/// The windows of a script, none for what this rule does not judge.
pub fn windows(tree: &SyntaxTree, index: &Index, path: &str, settings: &Settings) -> Vec<Window> {
    if !settings.is_enabled(RULE.name)
        || settings.is_test(path)
        || settings.excluded(path)
        || is_generated(tree.source())
    {
        return Vec::new();
    }
    // Copies across add-ons, or from an add-on into the game, are not for the author to merge.
    let mut parts = path.split('/');
    let add_on = (parts.next() == Some("addons"))
        .then(|| parts.next())
        .flatten();
    let mut found = Vec::new();
    for function in nodes::<Func>(index, SyntaxKind::FUNC) {
        // Most functions are too short to hold a window: not worth reading their tokens.
        let range = function.syntax().text_range();
        let text = tree
            .source()
            .get(usize::from(range.start())..usize::from(range.end()));
        if text.is_none_or(|t| t.lines().nth(MIN_LINES - 1).is_none()) {
            continue;
        }
        // A lambda is read with the function around it.
        let mut tokens: Vec<Token> = ast::code_tokens(function.syntax())
            .map(|t| {
                let mut hasher = DefaultHasher::new();
                t.text().hash(&mut hasher);
                Token {
                    start: t.text_range().start().into(),
                    end: t.text_range().end().into(),
                    hash: hasher.finish(),
                    depth: 0,
                    line: tree.position(t.text_range().start().into()).line,
                }
            })
            .collect();
        if tokens.len() < MIN_TOKENS {
            continue;
        }
        let blocks: Vec<SyntaxNode> = function
            .syntax()
            .descendants()
            .filter(|n| n.kind() == SyntaxKind::SUITE)
            .collect();
        for block in &blocks {
            let range = block.text_range();
            let before = |at: usize| tokens.partition_point(|t| t.start < at);
            let inside = before(range.start().into())..before(range.end().into());
            for token in tokens.get_mut(inside).into_iter().flatten() {
                token.depth += 1;
            }
        }
        for block in &blocks {
            add_block(block, &tokens, add_on, &mut found);
        }
    }
    found
}

fn add_block(block: &SyntaxNode, tokens: &[Token], add_on: Option<&str>, found: &mut Vec<Window>) {
    // The tokens of each statement.
    let statements: Vec<(usize, usize)> = block
        .children()
        .map(|s| {
            let range = s.text_range();
            let before = |at: usize| tokens.partition_point(|t| t.start < at);
            (before(range.start().into()), before(range.end().into()))
        })
        .collect();
    for (first, &(from, _)) in statements.iter().enumerate() {
        let Some(head) = tokens.get(from) else {
            continue;
        };
        // The shortest run from here that is long enough, in tokens and in lines: a copy gives the
        // same one.
        let long_enough =
            statements
                .iter()
                .skip(first + MIN_STATEMENTS - 1)
                .find_map(|&(_, to)| {
                    let run = tokens.get(from..to).filter(|r| r.len() >= MIN_TOKENS)?;
                    // Only the lines that hold code: a comment in one copy changes nothing.
                    let lines = run.chunk_by(|a, b| a.line == b.line).count();
                    (lines >= MIN_LINES).then_some((run, run.last()?.end))
                });
        let Some((run, end)) = long_enough else {
            return;
        };
        let mut hasher = DefaultHasher::new();
        add_on.hash(&mut hasher);
        for token in run {
            token.hash.hash(&mut hasher);
            // The same words, indented otherwise, are other code.
            token.depth.saturating_sub(head.depth).hash(&mut hasher);
        }
        found.push(Window {
            fingerprint: hasher.finish(),
            start: head.start,
            end,
            line: head.line,
        });
    }
}

/// A copy: where it starts and ends, and where the code was first.
pub struct Copied {
    start: usize,
    end: usize,
    message: String,
}

/// The copies of each script, by path. The first place, in the order of the paths, is the original.
pub fn copies(project: &Project) -> HashMap<String, Vec<Copied>> {
    let mut first: HashMap<u64, (&Script, &Window)> = HashMap::new();
    let mut found: HashMap<String, Vec<Copied>> = HashMap::new();
    for script in &project.scripts {
        // By start, the longest first: a window inside a copy already reported adds nothing.
        let mut windows: Vec<&Window> = script.windows.iter().collect();
        windows.sort_unstable_by_key(|w| (w.start, usize::MAX - w.end));
        let copies = found.entry(script.path.clone()).or_default();
        for window in windows {
            let (original, there) = *first.entry(window.fingerprint).or_insert((script, window));
            // The same place, or two runs of a repetition that overlap.
            if original.path == script.path && (there.start..there.end).contains(&window.start) {
                continue;
            }
            match copies.last_mut() {
                Some(last) if window.start <= last.end => last.end = last.end.max(window.end),
                _ => {
                    let place = format!("{}:{}", original.path, there.line);
                    copies.push(Copied {
                        start: window.start,
                        end: window.end,
                        message: format!(
                            "same code as {place}: keep one copy and call it from both"
                        ),
                    });
                }
            }
        }
    }
    found
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let all = cx.project.copies.get_or_init(|| copies(cx.project));
    for copy in all.get(cx.file).into_iter().flatten() {
        findings.push(Finding {
            offset: copy.start,
            message: copy.message.clone(),
            fix: Vec::new(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings, run};

    const BODY: &str = "\tvar total := 0
\tfor unit in units:
\t\tif unit.is_alive() and unit.team == team:
\t\t\ttotal += unit.strength * unit.morale
\t\telif unit.is_wounded() and unit.team == team:
\t\t\ttotal += unit.strength / 2
\tvar bonus := terrain.bonus_for(team)
\tif weather.is_raining():
\t\tbonus -= 1
\treturn max(total + bonus, 0)
";

    /// One alert for the whole copy, which names the other place.
    #[test]
    fn reports() {
        let a = format!("func power(units):\n{BODY}");
        // Comments, blank lines and line ends do not matter.
        let copy = BODY.replace("\tvar bonus", "\n\t# Ground.\n\tvar bonus");
        let b = format!("extends Node\n\nfunc strength(units):\n{copy}");
        let files = [("b.gd", b.as_str()), ("a.gd", a.as_str())];
        assert_eq!(project_findings(&RULE, &files), [("b.gd".to_string(), 4)]);
        let (found, _) = run(&[&RULE], &files, std::path::Path::new(""));
        assert!(found[0].message.contains("a.gd:2"), "{}", found[0].message);
        // In one file, and three times.
        let twice = format!("{a}\nfunc other(units):\n{BODY}\nfunc last(units):\n{BODY}");
        assert_eq!(findings(&RULE, &twice).len(), 2);
        // A run of statements inside longer functions.
        let inside = format!("func g(units):\n\tprint(1)\n{BODY}");
        let files = [("a.gd", a.as_str()), ("c.gd", inside.as_str())];
        assert_eq!(project_findings(&RULE, &files), [("c.gd".to_string(), 3)]);
    }

    /// The same tokens, but `bonus += 1` is in the `if` for one and in the `for` for the other.
    #[test]
    fn indentation_matters() {
        let halved = "\t\t\ttotal += unit.strength / 2\n";
        let [a, b] = ["\t\t\t", "\t\t"].map(|indent| {
            let body = BODY.replace(halved, &format!("{halved}{indent}count += 1\n"));
            format!("func power(units):\n{body}")
        });
        let files = [("a.gd", a.as_str()), ("b.gd", b.as_str())];
        assert_eq!(project_findings(&RULE, &files), []);
    }

    /// Seventy tokens that fit in five lines: the run goes on until it is long enough.
    #[test]
    fn dense_lines_are_extended() {
        let line =
            "\tvar v{} := compute(alpha, beta, gamma, delta, epsilon, zeta, eta, theta, iota)\n";
        let body: String = (0..12)
            .map(|i| line.replace("{}", &i.to_string()))
            .collect();
        let a = format!("func f():\n{body}");
        let files = [("a.gd", a.as_str()), ("b.gd", a.as_str())];
        assert_eq!(project_findings(&RULE, &files), [("b.gd".to_string(), 2)]);
        // Whatever the blank lines and the comments of one copy, the same place.
        let airy = format!("func f():\n{}", body.replace('\n', "\n\n\t# Why.\n"));
        let files = [("a.gd", a.as_str()), ("b.gd", airy.as_str())];
        let (found, _) = run(&[&RULE], &files, std::path::Path::new(""));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 2);
        assert!(found[0].message.contains("a.gd:2"), "{}", found[0].message);
    }

    #[test]
    fn stays_quiet() {
        let a = format!("func power(units):\n{BODY}");
        // Tests, excluded folders and add-ons.
        let files = [
            ("a.gd", a.as_str()),
            ("test_a.gd", a.as_str()),
            ("addons/x/a.gd", a.as_str()),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
        // Renamed, short, or only a table at class level.
        let renamed = a.replace("total", "sum");
        let files = [("a.gd", a.as_str()), ("b.gd", renamed.as_str())];
        assert_eq!(project_findings(&RULE, &files), []);
        let short = "func _ready():\n\tadd_to_group(\"a\")\n\thide()\n\tset_process(false)\n";
        let files = [("a.gd", short), ("b.gd", short)];
        assert_eq!(project_findings(&RULE, &files), []);
        let table = format!("const T := [\n{}]\n", "\t[1, 2, 3, 4, 5, 6],\n".repeat(12));
        let files = [("a.gd", table.as_str()), ("b.gd", table.as_str())];
        assert_eq!(project_findings(&RULE, &files), []);
        // A repetition overlaps itself.
        let repeats = format!(
            "func f():\n{}",
            "\tgrid.append([0, 0, 0, 0, 0, 0, 0, 0])\n".repeat(9)
        );
        assert_eq!(findings(&RULE, &repeats), []);
        // A generated file is neither judged nor an original.
        let generated = format!("# @generated\n{a}");
        let files = [("a.gd", generated.as_str()), ("b.gd", a.as_str())];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

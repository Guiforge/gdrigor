//! What a rule is, and the list of rule families.

use std::ops::Range;

use gdsyntax::{SyntaxNode, ast};

use crate::context::{Context, start};
use crate::project::Project;
use crate::suppression;

pub mod conventions;
#[cfg(test)]
mod docs_test;
pub mod general;
pub mod godot;
mod naming;
mod quality;
mod structure;
pub mod test_code;
pub mod typing;
pub mod unused;

pub struct Rule {
    pub name: &'static str,
    /// The rule skips tests and tools, see `Settings::is_test`.
    pub skip_tests: bool,
    pub check: fn(&Context, &mut Vec<Finding>),
}

/// What a rule reports. `check` adds the name of the rule and the position.
pub struct Finding {
    pub offset: usize,
    pub message: String,
    /// What `--fix` writes, empty when only a person can decide.
    pub fix: Vec<Edit>,
}

/// One replacement, in byte offsets of the file.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            start: range.start,
            end: range.end,
            text: text.into(),
        }
    }
}

/// Replaces `node` with `before`, then `kept`, one of its parts, then `after`. `kept` is not
/// rewritten. Nothing if `kept` has several lines: parentheses around it may hold them together.
pub fn keep(node: &SyntaxNode, kept: &SyntaxNode, before: &str, after: &str) -> Vec<Edit> {
    if kept.text().contains_char('\n') {
        return Vec::new();
    }
    let (Some(node), Some(kept)) = (ast::code_range(node), ast::code_range(kept)) else {
        return Vec::new();
    };
    vec![
        Edit::new(node.start().into()..kept.start().into(), before),
        Edit::new(kept.end().into()..node.end().into(), after),
    ]
}

/// Records a problem where the code of the node starts.
pub fn report(findings: &mut Vec<Finding>, node: &SyntaxNode, message: impl Into<String>) {
    report_fix(findings, node, message, Vec::new());
}

/// `report` for a problem that `--fix` can solve without changing what the code does.
pub fn report_fix(
    findings: &mut Vec<Finding>,
    node: &SyntaxNode,
    message: impl Into<String>,
    fix: Vec<Edit>,
) {
    findings.push(Finding {
        offset: start(node),
        message: message.into(),
        fix,
    });
}

/// A finding with its place. The order of the fields is the order of the output.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Diagnostic {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub rule: &'static str,
    pub message: String,
    pub fix: Vec<Edit>,
}

/// Not a rule: a file that could not be read or parsed. It cannot be silenced.
pub const READ_ERROR: &str = "read-error";
pub const INVALID_IGNORE: &str = "invalid-ignore";
pub const UNUSED_IGNORE: &str = "unused-ignore";

pub const FAMILIES: &[&[Rule]] = &[
    naming::RULES,
    structure::RULES,
    general::RULES,
    conventions::RULES,
    godot::RULES,
    typing::RULES,
    quality::RULES,
    unused::RULES,
    test_code::RULES,
];

/// Matters of style or design: off unless `enable` names them.
pub const OPT_IN: &[&str] = &[
    "global-random",
    "unseeded-rng",
    "button-without-focus-none",
    "undocumented-script",
    "find-child-unowned",
    "repeated-string",
    "variant-dictionary-value",
    "explicit-variant",
    "two-bool-parameters",
];

pub fn all() -> impl Iterator<Item = &'static Rule> {
    FAMILIES.iter().copied().flatten()
}

pub fn names() -> impl Iterator<Item = &'static str> {
    all().map(|r| r.name)
}

/// The diagnostics in the files that are not scripts: Godot rewrites them, so no comment can
/// silence these.
pub fn check_project(project: &Project, active: &[&Rule]) -> Vec<Diagnostic> {
    let is_on = |name| active.iter().any(|r| r.name == name);
    let mut diagnostics = Vec::new();
    if is_on(conventions::missing_res_path::RULE.name) {
        diagnostics.extend(conventions::missing_res_path::in_project_file(project));
    }
    if is_on(godot::missing_signal_method::RULE.name) {
        diagnostics.extend(godot::missing_signal_method::in_scenes(project));
    }
    diagnostics
}

/// The diagnostics of a file that no comment silences, and how many were silenced.
pub fn check(cx: &Context, active: &[&Rule]) -> (Vec<Diagnostic>, usize) {
    let is_test = cx.is_test();
    let mut ran = Vec::new();
    let mut findings = Vec::new();
    for rule in active.iter().filter(|r| !(r.skip_tests && is_test)) {
        let mut found = Vec::new();
        (rule.check)(cx, &mut found);
        findings.extend(found.into_iter().map(|f| (rule.name, f)));
        ran.push(rule.name);
    }
    // Every rule is known here, even those `--disable` turns off.
    let known: Vec<_> = names().collect();
    let silenced = suppression::apply(cx, &known, &ran, &mut findings);
    let diagnostics = findings
        .into_iter()
        .map(|(rule, finding)| {
            let position = cx.tree.position(finding.offset);
            Diagnostic {
                file: cx.file.to_string(),
                line: position.line,
                column: position.column,
                rule,
                message: finding.message,
                fix: finding.fix,
            }
        })
        .collect();
    (diagnostics, silenced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    #[test]
    fn names_are_unique() {
        let mut all_names: Vec<_> = names()
            .chain([INVALID_IGNORE, UNUSED_IGNORE, READ_ERROR])
            .collect();
        let count = all_names.len();
        all_names.sort_unstable();
        all_names.dedup();
        assert_eq!(all_names.len(), count);
    }

    #[test]
    fn opt_in_rules_exist() {
        assert!(OPT_IN.iter().all(|rule| names().any(|n| n == *rule)));
    }

    #[test]
    fn skip_tests() {
        fn always(_: &Context, findings: &mut Vec<Finding>) {
            findings.push(Finding {
                offset: 0,
                message: String::new(),
                fix: Vec::new(),
            });
        }
        let files = [
            ("test_x.gd", ""),
            ("a/screenshot.gd", ""),
            ("tool_y.gd", ""),
            ("bench.gd", ""),
            ("test/level.gd", ""),
        ];
        for (skip_tests, expected) in [(true, 1), (false, 5)] {
            let rule = Rule {
                name: "always",
                skip_tests,
                check: always,
            };
            assert_eq!(project_findings(&rule, &files).len(), expected);
        }
    }
}

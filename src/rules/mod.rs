//! What a rule is, and the list of rule families.

use std::ops::Range;

use gdsyntax::{Position, SyntaxNode, SyntaxTree, ast};

use crate::context::{Context, start};
use crate::project::Project;
use crate::settings::Settings;
use crate::suppression;

pub mod conventions;
#[cfg(test)]
mod docs_test;
pub mod engine;
pub mod general;
pub mod godot;
mod naming;
pub mod quality;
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

/// The names that `disable`, `enable` and `ignore-in` take for all the rules of a family.
pub const FAMILIES: &[(&str, &[Rule])] = &[
    ("naming", naming::RULES),
    ("structure", structure::RULES),
    ("general", general::RULES),
    ("conventions", conventions::RULES),
    ("godot", godot::RULES),
    ("typing", typing::RULES),
    ("quality", quality::RULES),
    ("unused", unused::RULES),
    ("test-code", test_code::RULES),
];

/// Rules about code that works and could be written better: off unless `strict = true`, or `enable`
/// names them. The others report code that misbehaves, crashes, does nothing or misleads.
pub const STRICT: &[&str] = &[
    // Naming.
    "function-name",
    "class-name",
    "signal-name",
    "variable-name",
    "function-argument-name",
    "loop-variable-name",
    "enum-name",
    "enum-member-name",
    "constant-name",
    "inner-class-name",
    // Typing and shape.
    "untyped-array",
    "untyped-dictionary",
    "untyped-nested-container",
    "tuple-return",
    "int-constants-as-enum",
    "incomplete-enum-match",
    // Size.
    "function-too-long",
    "too-complex",
    "deep-nesting",
    "file-too-long",
    "too-many-arguments",
    // Code that works and could read better.
    "duplicated-load",
    "no-else-return",
    "private-access",
    "unnecessary-pass",
    "unused-argument",
    "size-zero",
    "in-keys",
    "map-for-side-effect",
    "collapsible-else-if",
    "needless-bool",
    "range-zero-start",
    "identical-elif",
    "commented-out-code",
    "duplicated-block",
    "collapsible-if",
    "negated-comparison",
    "negated-operator",
    "non-augmented-assignment",
    "has-then-index",
    "nested-ternary",
    "duplicate-check-name",
    // Godot habits.
    "load-in-process",
    "allocation-in-draw",
    "regex-in-loop",
    "call-by-literal-name",
    "string-signal-connect",
    "fragile-node-path",
    "misplaced-doc-comment",
];

/// Rules that depend on the game, or are wrong too often: off unless `enable` names them, even with
/// `strict = true`.
pub const OPT_IN: &[&str] = &[
    // Of ten wrong alerts read on real projects, eight were its own.
    "dictionary-as-object",
    // Of six alerts read on real projects, none was useful.
    "dictionary-return",
    // Whether two calls overlap depends on time, which the code does not show.
    "tween-without-kill",
    // Real data, such as JSON, looks the same as an object.
    "parameter-read-by-keys",
    "global-random",
    "unseeded-rng",
    "button-without-focus-none",
    "undocumented-script",
    "find-child-unowned",
    "repeated-string",
    "variant-dictionary-value",
    "explicit-variant",
    "two-bool-parameters",
    "expression-from-data",
];

pub fn all() -> impl Iterator<Item = &'static Rule> {
    FAMILIES.iter().flat_map(|(_, rules)| rules.iter())
}

pub fn names() -> impl Iterator<Item = &'static str> {
    all().map(|r| r.name)
}

/// The family of a rule.
pub fn family(rule: &str) -> Option<&'static str> {
    FAMILIES
        .iter()
        .find(|(_, rules)| rules.iter().any(|r| r.name == rule))
        .map(|&(family, _)| family)
}

pub fn is_family(name: &str) -> bool {
    FAMILIES.iter().any(|&(family, _)| family == name)
}

/// The diagnostics in the files that are not scripts: Godot rewrites them, so no comment can
/// silence these.
pub fn check_project(project: &Project, active: &[&Rule]) -> Vec<Diagnostic> {
    let is_on = |name| active.iter().any(|r| r.name == name);
    let mut diagnostics = Vec::new();
    if is_on(conventions::missing_res_path::RULE.name) {
        diagnostics.extend(conventions::missing_res_path::in_project_file(project));
    }
    if is_on(conventions::invalid_uid::RULE.name) {
        diagnostics.extend(conventions::invalid_uid::in_files(project));
    }
    if is_on(godot::missing_signal_method::RULE.name) {
        diagnostics.extend(godot::missing_signal_method::in_scenes(project));
    }
    diagnostics.retain(|d| !project.settings.ignores(&d.file, d.rule));
    diagnostics
}

/// A BOM is no character of the first line: editors do not count it.
pub fn position(tree: &SyntaxTree, mut position: Position) -> Position {
    if position.line == 1 && tree.source().starts_with('\u{feff}') {
        position.column = position.column.saturating_sub(1).max(1);
    }
    position
}

/// A tool wrote this file, and says so in a banner before its first declaration: `@generated`, or
/// on one line or two in a row, one of `GENERATED` and an order to leave the file alone. Nobody
/// fixes such a file by hand.
fn is_generated(source: &str) -> bool {
    const GENERATED: &[&str] = &[
        "auto-generated",
        "autogenerated",
        "auto generated",
        "automatically generated",
        "code generated",
        "generated by",
        "this file is generated",
        "this file was generated",
    ];
    let mut header = Vec::new();
    // Where the `##` block that may belong to the next declaration starts.
    let mut doc = None;
    for line in source.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with("##") {
            doc.get_or_insert(header.len());
        } else if !line.starts_with('#') {
            let skipped = ["@tool", "class_name ", "extends "];
            if line.is_empty() || skipped.iter().any(|start| line.starts_with(start)) {
                doc = None;
            } else {
                header.truncate(doc.unwrap_or(header.len()));
                break;
            }
        }
        // A line of code or a blank one separates two comments.
        let comment = line
            .strip_prefix('#')
            .map(|l| l.trim_start_matches('#').trim());
        header.push(comment.unwrap_or_default().to_lowercase());
    }
    // So that a banner of one line has a window too.
    header.push(String::new());
    let banner = |lines: &[String]| {
        GENERATED
            .iter()
            .any(|words| lines.iter().any(|l| l.contains(words)))
            && lines.iter().any(|l| forbids_edits(l))
    };
    header.iter().any(|l| l.contains("@generated")) || header.windows(2).any(banner)
}

/// `do not edit`, about the file: not `do not modify the order`.
fn forbids_edits(line: &str) -> bool {
    const ORDERS: &[&str] = &["do not edit", "do not modify", "don't edit", "don't modify"];
    const OBJECTS: &[&str] = &["this file", "it", "manually", "by hand"];
    ORDERS.iter().any(|order| {
        line.split_once(order).is_some_and(|(_, rest)| {
            let rest = rest.trim_start();
            let ends = |text: &str| !text.starts_with(|c: char| c.is_alphanumeric());
            ends(rest)
                || OBJECTS
                    .iter()
                    .any(|o| rest.strip_prefix(o).is_some_and(ends))
        })
    })
}

/// Whether a rule about the whole project reads this file, as `check` would.
pub fn reads(rule: &Rule, tree: &SyntaxTree, path: &str, settings: &Settings) -> bool {
    settings.is_enabled(rule.name)
        && !settings.is_test(path)
        && !settings.excluded(path)
        && !is_generated(tree.source())
}

/// The diagnostics of a file that no comment silences, and how many were silenced.
pub fn check(cx: &Context, active: &[&Rule]) -> (Vec<Diagnostic>, usize) {
    // Its declarations and mentions still count for the other files.
    if is_generated(cx.tree.source()) {
        return (Vec::new(), 0);
    }
    let is_test = cx.is_test();
    let mut ran = Vec::new();
    let mut findings = Vec::new();
    // A rule that does not run here leaves its ignore comments alone.
    let runs =
        |r: &&&Rule| !(cx.project.settings.ignores(cx.file, r.name) || r.skip_tests && is_test);
    for rule in active.iter().filter(runs) {
        let mut found = Vec::new();
        (rule.check)(cx, &mut found);
        findings.extend(found.into_iter().map(|f| (rule.name, f)));
        ran.push(rule.name);
    }
    let silenced = suppression::apply(cx, &ran, &mut findings);
    let diagnostics = findings
        .into_iter()
        .map(|(rule, finding)| {
            let position = position(cx.tree, cx.tree.position(finding.offset));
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
            .chain(FAMILIES.iter().map(|&(family, _)| family))
            .collect();
        let count = all_names.len();
        all_names.sort_unstable();
        all_names.dedup();
        assert_eq!(all_names.len(), count);
    }

    #[test]
    fn opt_in_rules_exist() {
        assert!(OPT_IN.iter().all(|rule| names().any(|n| n == *rule)));
        assert!(
            STRICT
                .iter()
                .all(|rule| names().any(|n| n == *rule) && !OPT_IN.contains(rule))
        );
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
    #[test]
    fn stays_quiet_in_generated_files() {
        let rule = all().find(|r| r.name == "unused-constant").unwrap();
        let count = |header: &str| {
            let source = format!("{header}\nconst A := 1\n");
            project_findings(rule, &[("a.gd", &source)]).len()
        };
        for header in [
            "# Do not modify! Auto-generated file.",
            "@tool\n## Code generated by protoc. DO NOT EDIT.\n",
            "#\n# This file is automatically generated,\n# don't edit it.",
            "# @generated",
        ] {
            assert_eq!(count(header), 0, "{header}");
        }
        // One of the two is not enough, and a comment below the header says nothing.
        for header in [
            "# Do not edit this list.",
            "# Writes the auto-generated ids.",
            "extends Node\nvar x\n# Auto-generated, do not edit.",
        ] {
            assert!(count(header) > 0, "{header}");
        }
    }
    #[test]
    fn a_mention_of_generated_data_does_not_silence_the_file() {
        let rule = all().find(|r| r.name == "unused-constant").unwrap();
        for header in [
            "# Loads the levels generated by the editor tool.\n# Do not modify the order of the constants.",
            "## Seed generated by the server, do not modify it.",
            "# Auto-generated ids are read here.\n\n# Do not edit.",
            "# This file is generated.\n#\n#\n# Do not edit.",
            "var x\n# Auto-generated, do not edit.",
        ] {
            let source = format!("{header}\nconst A := 1\n");
            let found = project_findings(rule, &[("a.gd", &source)]);
            assert!(!found.is_empty(), "{header}");
        }
    }
}

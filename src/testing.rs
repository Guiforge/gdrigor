//! Helpers for the tests of rules, with every setting filled in. Ignore comments and `skip_tests`
//! apply as in a real run.

use std::path::{Path, PathBuf};

use gdsyntax::SyntaxTree;

use crate::context::Context;
use crate::index::Index;
use crate::project::{self, Project};
use crate::rules::{Diagnostic, Rule, check};
use crate::settings::Settings;

pub const SETTINGS: &str = r#"
strict = true
enable = ["global-random", "unseeded-rng", "button-without-focus-none", "undocumented-script"]
tests = ["test_*", "bench*", "tool_*", "*screenshot*"]
check-function = "check"
names = ["items.gd"]
palette = "theme_colors.gd"
spacings = "SPACINGS"
user-root = "SaveData.root()"
min-font-size = 14

[banned-words]
seed = "number"
tier = "level"
stack = "pile"
merge = "join"
split = "cut"
bug = "problem"
"#;

/// The lines the rule reports. Panics when the source has a syntax error.
pub fn findings(rule: &Rule, source: &str) -> Vec<usize> {
    project_findings(rule, &[("source.gd", source)])
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// The rule reports exactly the lines that end with `# reported`, as many times as they say it.
pub fn assert_marked(rule: &Rule, source: &str) {
    let marks = |line: &str| line.matches("# reported").count();
    let expected: Vec<usize> = (1..)
        .zip(source.lines())
        .flat_map(|(number, line)| std::iter::repeat_n(number, marks(line)))
        .collect();
    assert_eq!(findings(rule, source), expected, "{}", rule.name);
}

/// The messages of the rule on this source, sorted by line.
pub fn messages(rule: &Rule, source: &str) -> Vec<String> {
    let (found, _) = run(&[rule], &[("source.gd", source)], Path::new(""));
    found.into_iter().map(|d| d.message).collect()
}

/// The sorted (file, line) pairs the rule reports. A `.tscn`, a `.tres` or `project.godot` counts
/// as mentions; only the rules about the whole project report in them.
pub fn project_findings(rule: &Rule, files: &[(&str, &str)]) -> Vec<(String, usize)> {
    // `res://` is the folder of the linter: `res://src/main.rs` exists.
    run(&[rule], files, Path::new(env!("CARGO_MANIFEST_DIR")))
        .0
        .into_iter()
        .filter(|d| d.rule == rule.name)
        .map(|d| (d.file, d.line))
        .collect()
}

/// A whole run: the sorted diagnostics, those about ignore comments included, and how many were
/// silenced.
pub fn run(rules: &[&Rule], files: &[(&str, &str)], root: &Path) -> (Vec<Diagnostic>, usize) {
    let trees = trees(files);
    let indexes: Vec<_> = trees.iter().map(|(_, tree)| Index::new(tree)).collect();
    let project = build_project(&trees, &indexes, files, root.into());
    let mut diagnostics = crate::rules::check_project(&project, rules);
    let mut silenced = 0;
    for ((path, tree), index) in trees.iter().zip(&indexes) {
        let (found, count) = check(&Context::new(tree, index, path, &project), rules);
        diagnostics.extend(found);
        silenced += count;
    }
    diagnostics.sort();
    // A `\\` at the end of a line, instead of `\`, breaks a message in two.
    for d in &diagnostics {
        let message = &d.message;
        assert!(
            !message.contains('\n') && !message.contains("  "),
            "{message:?}"
        );
    }
    (diagnostics, silenced)
}

/// The project as rules would see it.
pub fn project(files: &[(&str, &str)]) -> Project {
    let trees = trees(files);
    let indexes: Vec<_> = trees.iter().map(|(_, tree)| Index::new(tree)).collect();
    build_project(&trees, &indexes, files, PathBuf::new())
}

fn is_script(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e == "gd")
}

fn trees<'a>(files: &[(&'a str, &str)]) -> Vec<(&'a str, SyntaxTree)> {
    files
        .iter()
        .filter(|(path, _)| is_script(path))
        .map(|&(path, source)| {
            let tree = gdsyntax::parse(source);
            assert!(!tree.has_errors(), "{path}: {:?}", tree.errors());
            (path, tree)
        })
        .collect()
}

fn build_project(
    trees: &[(&str, SyntaxTree)],
    indexes: &[Index],
    files: &[(&str, &str)],
    root: PathBuf,
) -> Project {
    let settings = Settings::read(SETTINGS).unwrap();
    let scripts = trees
        .iter()
        .zip(indexes)
        .map(|((path, tree), index)| project::script(tree, index, path, &settings))
        .collect();
    let others = files.iter().filter(|(path, _)| !is_script(path));
    let scenes: Vec<(String, String)> = others
        .clone()
        .map(|&(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let other_files = others.map(|(path, _)| root.join(path)).collect();
    Project::new(scripts, &scenes, other_files, root, settings)
}

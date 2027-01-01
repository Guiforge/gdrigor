//! `--add-ignores` silences today's findings with comments: a strict rule can be turned on in an old
//! project right away, and the old code cleaned up file by file.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::{fs, io};

use gdsyntax::rowan::NodeOrToken;
use gdsyntax::{Position, SyntaxKind, SyntaxTree};

use crate::context::{Context, start};
use crate::index::Index;
use crate::project::Project;
use crate::rules::{self, Diagnostic, Rule, UNUSED_IGNORE};
use crate::settings::Settings;
use crate::suppression::{file_list_end, first_function, statement_lines};
use crate::{Report, Sources, run};

const REASON: &str = "(existing, to fix)";
/// Above this, one comment per finding would drown the file.
const MAX_LINE_IGNORES: usize = 3;
/// A longer file is already too big: it does not grow by a single line, and only gets an
/// `ignore-file` at the end of an existing line.
const LONG_FILE: usize = 5000;

/// Writes the comments and returns the files left alone, with the reason. `report` then describes
/// the files on disk.
pub fn add_ignores(
    folder: &Path,
    sources: &mut Sources,
    active: &[&'static Rule],
    report: &mut Report,
) -> Vec<String> {
    // An unreadable file distorts what the rules know about the others.
    if report.errors > 0 {
        return vec!["the whole project: fix the read errors first".to_string()];
    }
    let mut refusals = Vec::new();
    let mut originals = BTreeMap::new();
    for file in &mut sources.files {
        let diagnostics: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.file == file.relative && active.iter().any(|r| r.name == d.rule))
            .collect();
        if file.excluded || diagnostics.is_empty() {
            continue;
        }
        match fs::read_to_string(&file.path) {
            Ok(original) => {
                file.text = Some(insert_ignores(&original, &diagnostics));
                originals.insert(file.relative.clone(), original);
            }
            Err(e) => refusals.push(format!("{}: {e}", file.relative)),
        }
    }
    let after = run(folder, sources, active);
    let mut written = BTreeSet::new();
    for file in &sources.files {
        let (Some(new), Some(original)) = (&file.text, originals.get(&file.relative)) else {
            continue;
        };
        let left = after.diagnostics.iter().find(|d| d.file == file.relative);
        let result = if let Some(d) = left {
            let first = if d.rule == UNUSED_IGNORE {
                ", run `--fix` first"
            } else {
                ""
            };
            Err(format!("line {}, {}: {}{first}", d.line, d.rule, d.message))
        } else if !same_code(original, new) {
            Err("the comments would change the code".to_string())
        } else {
            replace_file(&file.path, original, new).map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => {
                written.insert(file.relative.as_str());
            }
            Err(reason) => refusals.push(format!("{}: {reason}", file.relative)),
        }
    }
    let before = report.diagnostics.len();
    report
        .diagnostics
        .retain(|d| !written.contains(d.file.as_str()));
    report.silenced += before - report.diagnostics.len();
    // Scenes, `project.godot` and `.uid` files: Godot rewrites them, and their alerts stay.
    let scripts: BTreeSet<&str> = sources.files.iter().map(|f| f.relative.as_str()).collect();
    let others: BTreeSet<&str> = report
        .diagnostics
        .iter()
        .map(|d| d.file.as_str())
        .filter(|file| !scripts.contains(file))
        .collect();
    refusals.extend(others.into_iter().map(|file| {
        format!("{file}: no comment can silence it, `exclude` its folder or `disable` the rule")
    }));
    refusals
}

/// The text with a comment for each diagnostic.
fn insert_ignores(source: &str, diagnostics: &[&Diagnostic]) -> String {
    let tree = gdsyntax::parse(source);
    let mut by_rule: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for d in diagnostics {
        let position = Position {
            line: d.line,
            column: d.column,
        };
        let offset = tree.offset(position).unwrap_or_default();
        by_rule.entry(d.rule).or_default().push(offset);
    }
    // A finding at one of these offsets is about the whole file.
    let file_offsets = [0, start(tree.root())];
    let is_long = tree.line_count() > LONG_FILE;
    let mut file_rules = Vec::new();
    // The rules to silence at each place: offset of the new comment, and its indentation.
    let mut line_rules: BTreeMap<(usize, &str), BTreeSet<&str>> = BTreeMap::new();
    for (rule, offsets) in by_rule {
        // Places are only looked for when they are few: each search reads the file again.
        let few = !is_long
            && offsets.len() <= MAX_LINE_IGNORES
            && !offsets.iter().any(|o| file_offsets.contains(o));
        let places: Option<Vec<_>> = few
            .then(|| offsets.iter().map(|o| place_above(&tree, *o)).collect())
            .flatten();
        match places {
            Some(places) => {
                for place in places {
                    line_rules.entry(place).or_default().insert(rule);
                }
            }
            None => file_rules.push(rule),
        }
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut insertions = Vec::new();
    if !file_rules.is_empty() {
        let rules = file_rules.join(",");
        insertions.push(file_insertion(&tree, is_long, &rules, newline));
    }
    insertions.extend(line_rules.into_iter().map(|((offset, indent), rules)| {
        let rules = rules.into_iter().collect::<Vec<_>>().join(",");
        let comment = format!("{indent}# gdrigor: ignore={rules} {REASON}{newline}");
        (offset, comment)
    }));
    // Inserted from the end, so that the other offsets stay right. At the same offset, the
    // `ignore-file` goes in last, so it ends up on top.
    insertions.sort_by_key(|(offset, _)| *offset);
    let mut text = source.to_string();
    for (offset, insertion) in insertions.iter().rev() {
        text.insert_str(*offset, insertion);
    }
    text
}

/// Where and what to write to silence these rules in the whole file.
fn file_insertion(tree: &SyntaxTree, is_long: bool, rules: &str, newline: &str) -> (usize, String) {
    let index = Index::new(tree);
    let project = Project::new(Vec::new(), &[], Vec::new(), "".into(), Settings::default());
    let cx = Context::new(tree, &index, "", &project);
    let known: Vec<_> = rules::names().collect();
    if let Some(offset) = file_list_end(&cx, &known) {
        return (offset, format!(",{rules}"));
    }
    let comment = format!("# gdrigor: ignore-file={rules} {REASON}");
    if is_long && let Some(offset) = free_line_end(&cx) {
        return (offset, format!(" {comment}"));
    }
    (after_bom(tree), format!("{comment}{newline}"))
}

/// The first offset where text may go: a BOM stays first.
fn after_bom(tree: &SyntaxTree) -> usize {
    tree.source().len() - tree.source().trim_start_matches('\u{feff}').len()
}

/// The end of the first line of code without a comment, above the first function.
fn free_line_end(cx: &Context) -> Option<usize> {
    let limit = first_function(cx);
    cx.tree
        .root()
        .descendants_with_tokens()
        .filter_map(NodeOrToken::into_token)
        .take_while(|t| usize::from(t.text_range().start()) < limit)
        .filter(|t| t.kind() == SyntaxKind::NEWLINE)
        .find(|t| {
            t.prev_token().is_some_and(|before| {
                !before.kind().is_trivia() && before.kind() != SyntaxKind::SEMICOLON
            })
        })
        .map(|t| t.text_range().start().into())
}

/// Where to write a comment for this finding, and the indentation of its line. `None` when a
/// comment there would cut a string or a line continued with `\`.
fn place_above(tree: &SyntaxTree, offset: usize) -> Option<(usize, &str)> {
    let line = statement_lines(tree, offset)
        .first()
        .copied()
        .unwrap_or_else(|| tree.position(offset).line);
    let text = tree.line_text(line)?;
    let indent = text.get(..text.len() - text.trim_start().len())?;
    // Documentation, `# fmt: off` and GDQuest's ignore comments belong to the line below them: go
    // above.
    let is_attached = |l: usize| {
        let text = tree.line_text(l).unwrap_or_default().trim_start();
        text.starts_with("##") || text.contains("fmt: off") || text.contains("gdlint")
    };
    let is_comment = |l: &usize| {
        tree.line_text(*l)
            .is_some_and(|t| t.trim_start().starts_with('#'))
    };
    let top = (1..line)
        .rev()
        .take_while(is_comment)
        .filter(|l| is_attached(*l))
        .last()
        .unwrap_or(line);
    let place = tree.line_range(top)?.start;
    let Some(before) = place.checked_sub(1) else {
        return Some((after_bom(tree), indent));
    };
    let line_break = tree
        .root()
        .token_at_offset(u32::try_from(before).ok()?.into())
        .right_biased()?;
    let is_free = matches!(
        line_break.kind(),
        SyntaxKind::NEWLINE | SyntaxKind::LINE_BREAK
    ) && line_break
        .prev_token()
        .is_none_or(|t| t.kind() != SyntaxKind::LINE_CONTINUATION);
    is_free.then_some((place, indent))
}

/// Both texts have the same tree, comments and layout aside.
fn same_code(original: &str, new: &str) -> bool {
    let (a, b) = (gdsyntax::parse(original), gdsyntax::parse(new));
    let code = |tree: &SyntaxTree| {
        tree.root()
            .descendants_with_tokens()
            .filter(|e| !e.kind().is_trivia())
            .map(|e| (e.kind(), e.into_token().map(|t| t.text().to_string())))
    };
    !a.has_errors() && !b.has_errors() && code(&a).eq(code(&b))
}

/// All or nothing: writes a file next to it, then renames it.
pub fn replace_file(path: &Path, original: &str, new: &str) -> io::Result<()> {
    // It may lead to an excluded folder, or out of the project.
    if fs::symlink_metadata(path)?.is_symlink() {
        return Err(io::Error::other("a link: change the file it leads to"));
    }
    if fs::read(path)? != original.as_bytes() {
        return Err(io::Error::other("the file changed during the run"));
    }
    let permissions = fs::metadata(path)?.permissions();
    // A rename would not mind, but someone locked this file.
    if permissions.readonly() {
        return Err(io::Error::other("read-only"));
    }
    let mut temporary = path.as_os_str().to_os_string();
    temporary.push(".gdrigor-tmp");
    // Never over an existing file. Outside `write`, whose failure deletes the temporary file.
    let mut file = fs::File::create_new(&temporary)
        .map_err(|e| io::Error::other(format!("{}: {e}", temporary.display())))?;
    let mut write = || {
        file.write_all(new.as_bytes())?;
        file.set_permissions(permissions.clone())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silences `size-zero` and `in-keys` in a real folder. Returns the text written, the refusals
    /// and the report. A second run must change nothing.
    fn run_on_disk(name: &str, source: &str) -> (String, Vec<String>, Report) {
        let root =
            std::env::temp_dir().join(format!("gdrigor-ignores-{}-{name}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let file = root.join("a.gd");
        fs::write(&file, source).unwrap();
        let (refusals, report) = run_once(&root);
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(run_once(&root).0, refusals);
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            1,
            "temporary file left behind"
        );
        fs::remove_dir_all(&root).unwrap();
        (text, refusals, report)
    }

    fn run_once(root: &Path) -> (Vec<String>, Report) {
        let active: Vec<_> = rules::all()
            .filter(|r| ["size-zero", "in-keys"].contains(&r.name))
            .collect();
        let mut sources = Sources::read(root, Settings::default());
        let mut report = run(root, &sources, &active);
        let refusals = add_ignores(root, &mut sources, &active, &mut report);
        (refusals, report)
    }

    fn assert_silenced(name: &str, source: &str, expected: &str) {
        let (text, refusals, report) = run_on_disk(name, source);
        assert_eq!(text, expected);
        assert!(
            refusals.is_empty() && report.diagnostics.is_empty(),
            "{refusals:?}"
        );
    }

    #[test]
    fn above_the_statement() {
        assert_silenced(
            "line",
            "func f():\n\tif x:\n\t\tvar a = (\n\t\t\tl.size() == 0\n\t\t\tor k in d.keys()\n\t\t)\n",
            "func f():\n\tif x:\n\t\t# gdrigor: ignore=in-keys,size-zero (existing, to fix)\n\
             \t\tvar a = (\n\t\t\tl.size() == 0\n\t\t\tor k in d.keys()\n\t\t)\n",
        );
    }

    /// Godot rewrites these files: no comment can go there, and the alerts stay.
    #[test]
    fn says_what_no_comment_can_silence() {
        let root = std::env::temp_dir().join(format!("gdrigor-ignores-{}-uid", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.tscn"), "[gd_scene uid=\"uid://a_b\"]\n").unwrap();
        fs::write(root.join("a.gd"), "").unwrap();
        let active: Vec<_> = rules::all().filter(|r| r.name == "invalid-uid").collect();
        let mut sources = Sources::read(&root, Settings::default());
        let mut report = run(&root, &sources, &active);
        let refusals = add_ignores(&root, &mut sources, &active, &mut report);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            (report.diagnostics.len(), refusals.len()),
            (1, 1),
            "{refusals:?}"
        );
        assert!(
            refusals[0].starts_with("a.tscn: no comment"),
            "{refusals:?}"
        );
    }

    #[test]
    fn below_the_bom() {
        assert_silenced(
            "bom",
            "\u{feff}var a := l.size() == 0\n",
            "\u{feff}# gdrigor: ignore=size-zero (existing, to fix)\nvar a := l.size() == 0\n",
        );
    }

    #[test]
    fn above_documentation_and_fmt_off() {
        assert_silenced(
            "doc",
            "extends Node\n\n## Doc\n## more\n@export var a := l.size() == 0\n\n# note\nvar b := l.size() == 0\n# fmt: off\nvar c := [\n\tl.size() == 0,\n]\n# fmt: on\n",
            "extends Node\n\n# gdrigor: ignore=size-zero (existing, to fix)\n## Doc\n## more\n@export var a := l.size() == 0\n\n\
             # note\n# gdrigor: ignore=size-zero (existing, to fix)\nvar b := l.size() == 0\n\
             # gdrigor: ignore=size-zero (existing, to fix)\n# fmt: off\nvar c := [\n\tl.size() == 0,\n]\n# fmt: on\n",
        );
    }

    #[test]
    fn more_than_three_findings() {
        let body = "\nfunc f():\n".to_string() + &"\tg(l.size() == 0)\n".repeat(4);
        assert_silenced(
            "file",
            &format!("\u{feff}extends Node\r\n{body}"),
            &format!(
                "\u{feff}# gdrigor: ignore-file=size-zero (existing, to fix)\r\nextends Node\r\n{body}"
            ),
        );
        // An existing `ignore-file` gets the new rule and keeps its reason.
        assert_silenced(
            "extend",
            &format!(
                "extends Node # gdrigor: ignore-file=in-keys (wanted)\nvar k := a in d.keys()\n{body}"
            ),
            &format!(
                "extends Node # gdrigor: ignore-file=in-keys,size-zero (wanted)\nvar k := a in d.keys()\n{body}"
            ),
        );
    }

    #[test]
    fn long_file_does_not_grow() {
        let rest = "\n".repeat(LONG_FILE) + "func f():\n\tg(l.size() == 0)\n";
        assert_silenced(
            "long",
            &format!("# é\nclass_name A # the class\nextends Node\n{rest}"),
            &format!(
                "# é\nclass_name A # the class\nextends Node # gdrigor: ignore-file=size-zero (existing, to fix)\n{rest}"
            ),
        );
    }

    #[test]
    fn never_inside_a_string_or_a_continued_line() {
        // The line of the statement starts inside a string, or follows a `\`.
        for (name, source) in [
            (
                "string",
                "func f():\n\tvar s = \"\"\"a\n# b\n\"\"\"; g(l.size() == 0)\n",
            ),
            (
                "continued",
                "var m := { \"a\": 1, \\\n\t\"b\": func(): return l.size() == 0 }\n",
            ),
        ] {
            let expected = format!("# gdrigor: ignore-file=size-zero (existing, to fix)\n{source}");
            assert_silenced(name, source, &expected);
        }
    }

    fn insert_at(source: &str, line: usize, column: usize) -> String {
        let diagnostic = Diagnostic {
            file: String::new(),
            line,
            column,
            rule: "size-zero",
            message: String::new(),
            fix: Vec::new(),
        };
        insert_ignores(source, &[&diagnostic])
    }

    #[test]
    fn finding_on_the_whole_file() {
        let source = "# é\nextends Node\nvar a\n";
        let expected = format!("# gdrigor: ignore-file=size-zero {REASON}\n{source}");
        assert_eq!(insert_at(source, 1, 1), expected);
        assert_eq!(insert_at(source, 2, 1), expected);
    }

    /// Looking for a place above each finding took minutes, even when only a few are kept.
    #[test]
    fn many_findings_do_not_hang() {
        let source = "func f():\n".to_string() + &"\tpass\n".repeat(20_000);
        let diagnostics: Vec<_> = (2..20_002)
            .map(|line| Diagnostic {
                file: String::new(),
                line,
                column: 2,
                rule: "size-zero",
                message: String::new(),
                fix: Vec::new(),
            })
            .collect();
        let started = std::time::Instant::now();
        let text = insert_ignores(&source, &diagnostics.iter().collect::<Vec<_>>());
        assert!(text.starts_with("# gdrigor: ignore-file=size-zero"));
        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    }

    #[test]
    fn finding_on_a_comment() {
        let comment = format!("# gdrigor: ignore=size-zero {REASON}\n");
        // Documentation stays in one piece, an ordinary comment can be split.
        assert_eq!(
            insert_at("var b\n\n## a\n## b\nvar c\n", 4, 1),
            format!("var b\n\n{comment}## a\n## b\nvar c\n")
        );
        assert_eq!(
            insert_at("func f():\n\t# a\n\t# b\n\tpass\n", 3, 2),
            format!("func f():\n\t# a\n\t{comment}\t# b\n\tpass\n")
        );
    }

    #[test]
    fn refuses_when_something_is_left() {
        let source = "var a := l.size() == 0\nvar b # gdrigor: ignore=size-zero (r)\n";
        let (text, refusals, report) = run_on_disk("left", source);
        assert_eq!(text, source);
        assert!(
            refusals[0].starts_with("a.gd: line 3, unused-ignore"),
            "{refusals:?}"
        );
        assert!(refusals[0].contains("run `--fix` first"), "{refusals:?}");
        assert_eq!((report.diagnostics.len(), report.code()), (2, 1));
    }

    #[test]
    fn refuses_an_unreadable_project() {
        let source = "var a := l.size() == 0\nfunc f(:\n";
        let (text, refusals, report) = run_on_disk("unreadable", source);
        assert_eq!(
            (text.as_str(), refusals.len(), report.code()),
            (source, 1, 2)
        );
    }

    #[test]
    fn compares_code() {
        let source = "func f():\n\tg()\n";
        assert!(same_code(source, "# x\nfunc f():\n\n\tg() # y\n"));
        for other in [
            "func f():\n\tg(1)\n",
            "func f():\n\tpass\n\tg()\n",
            "var s = \"# x\"\n",
        ] {
            assert!(!same_code(source, other), "{other}");
        }
    }

    #[test]
    fn never_overwrites_a_change() {
        let path = std::env::temp_dir().join(format!("gdrigor-replace-{}.gd", std::process::id()));
        fs::write(&path, "b").unwrap();
        assert!(replace_file(&path, "a", "c").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "b");
        replace_file(&path, "b", "c").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "c");

        // A file that happens to have the temporary name is not ours.
        let temporary = path.with_extension("gd.gdrigor-tmp");
        fs::write(&temporary, "mine").unwrap();
        assert!(replace_file(&path, "c", "d").is_err());
        assert_eq!(fs::read_to_string(&temporary).unwrap(), "mine");
        fs::remove_file(&temporary).unwrap();

        // Someone locked it.
        let unlocked = fs::metadata(&path).unwrap().permissions();
        let mut locked = unlocked.clone();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked).unwrap();
        assert!(replace_file(&path, "c", "d").is_err());
        fs::set_permissions(&path, unlocked).unwrap();
        fs::remove_file(&path).unwrap();
    }
}

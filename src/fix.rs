//! `--fix` rewrites the findings that have only one right answer, and leaves the others reported.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use gdsyntax::rowan::NodeOrToken;
use gdsyntax::{SyntaxKind, SyntaxTree};

use crate::add_ignores::replace_file;
use crate::rules::{Diagnostic, Edit, Rule, UNUSED_IGNORE};
use crate::{Report, Sources, run};

/// A fix may make room for another one, over the same code. This bounds a rule that would undo
/// what it did.
const MAX_ROUNDS: usize = 10;

/// Fixes what it can, writes the files and returns how many fixes were written and the files left
/// alone, with the reason. `report` then describes the files on disk.
pub fn fix(
    folder: &Path,
    sources: &mut Sources,
    active: &[&'static Rule],
    report: &mut Report,
) -> (usize, Vec<String>) {
    // An unreadable file distorts what the rules know about the others.
    if report.errors > 0 {
        let refusal = "the whole project: fix the read errors first".to_string();
        return (0, vec![refusal]);
    }
    let mut refusals = Vec::new();
    // The files being fixed: their text on disk, and how many fixes it got.
    let mut originals: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut refused = BTreeSet::new();
    for _ in 0..MAX_ROUNDS {
        let mut changed = false;
        for file in &mut sources.files {
            let fixable: Vec<_> = report
                .diagnostics
                .iter()
                .filter(|d| d.file == file.relative && !d.fix.is_empty())
                .collect();
            if fixable.is_empty() || refused.contains(&file.relative) {
                continue;
            }
            let Some(text) = &file.text else {
                // First read it: the next round fixes what the rules say about this very text.
                match fs::read_to_string(&file.path) {
                    Ok(text) => {
                        originals.insert(file.relative.clone(), (text.clone(), 0));
                        file.text = Some(text);
                        changed = true;
                    }
                    Err(e) => {
                        refusals.push(format!("{}: {e}", file.relative));
                        refused.insert(file.relative.clone());
                    }
                }
                continue;
            };
            let (new, count) = apply(text, &fixable);
            if count == 0 {
                continue;
            }
            if gdsyntax::parse(new.as_str()).has_errors() {
                refusals.push(format!(
                    "{}: the fix would break the syntax: report it as a gdrigor bug",
                    file.relative
                ));
                refused.insert(file.relative.clone());
                continue;
            }
            file.text = Some(new);
            changed = true;
            if let Some((_, fixes)) = originals.get_mut(&file.relative) {
                *fixes += count;
            }
        }
        if !changed {
            break;
        }
        *report = run(folder, sources, active);
    }
    let mut total = 0;
    let mut changed = Vec::new();
    for file in &mut sources.files {
        let (Some(new), Some((original, count))) =
            (file.text.take(), originals.get(&file.relative))
        else {
            continue;
        };
        if new == *original {
            continue;
        }
        match replace_file(&file.path, original, &new) {
            Ok(()) => {
                total += count;
                changed.push((file.relative.clone(), *count));
            }
            Err(e) => refusals.push(format!("{}: {e}", file.relative)),
        }
    }
    if !originals.is_empty() {
        *report = run(folder, sources, active);
    }
    // `files` are the largest first.
    changed.sort();
    report.changed = changed;
    (total, refusals)
}

/// The text with the fixes that do not overlap and lose no comment, and how many there are.
fn apply(source: &str, diagnostics: &[&Diagnostic]) -> (String, usize) {
    let tree = gdsyntax::parse(source);
    let comments = comments(&tree);
    let loses_a_comment = |d: &Diagnostic| {
        d.fix.iter().any(|edit| {
            comments
                .iter()
                .any(|(start, end)| edit.start < *end && *start < edit.end)
        })
    };
    let mut fixes: Vec<_> = diagnostics
        .iter()
        // Removing an ignore comment is what `unused-ignore` is for.
        .filter(|d| d.rule == UNUSED_IGNORE || !loses_a_comment(d))
        .map(|d| d.fix.as_slice())
        .collect();
    fixes.sort_by_key(|fix| fix.first().map(|e| e.start));
    let mut edits: Vec<&Edit> = Vec::new();
    let mut count = 0;
    for fix in fixes {
        // The whole span of a fix: what is inside may depend on what is around.
        let start = fix.first().map_or(0, |e| e.start);
        if edits.last().is_none_or(|last| last.end <= start) {
            edits.extend(fix);
            count += 1;
        }
    }
    let mut text = source.to_string();
    // From the end, so that the other offsets stay right.
    for edit in edits.into_iter().rev() {
        text.replace_range(edit.start..edit.end, &edit.text);
    }
    (text, count)
}

/// Where the comments are, as offsets.
fn comments(tree: &SyntaxTree) -> Vec<(usize, usize)> {
    tree.root()
        .descendants_with_tokens()
        .filter_map(NodeOrToken::into_token)
        .filter(|t| matches!(t.kind(), SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT))
        .map(|t| {
            let range = t.text_range();
            (range.start().into(), range.end().into())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;
    use crate::settings::Settings;

    /// Fixes a real folder with every default rule. A second run must change nothing.
    fn fixed(name: &str, source: &str) -> (String, Vec<String>) {
        let root = std::env::temp_dir().join(format!("gdrigor-fix-{}-{name}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let file = root.join("a.gd");
        fs::write(&file, source).unwrap();
        let (_, refusals) = run_once(&root);
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(run_once(&root).0, 0, "{name}: not stable");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            1,
            "temporary file left behind"
        );
        fs::remove_dir_all(&root).unwrap();
        (text, refusals)
    }

    fn active() -> Vec<&'static Rule> {
        rules::all()
            .filter(|r| !rules::OPT_IN.contains(&r.name))
            .collect()
    }

    fn run_once(root: &Path) -> (usize, Vec<String>) {
        let active = active();
        let mut sources = Sources::read(root, Settings::default());
        let mut report = run(root, &sources, &active);
        fix(root, &mut sources, &active, &mut report)
    }

    /// One function per case, so that no rule looks at two cases at once.
    fn check(name: &str, cases: &[(&str, &str)]) {
        let file = |pick: fn(&(&str, &str)) -> String| {
            cases
                .iter()
                .enumerate()
                .map(|(i, case)| {
                    let body = pick(case).replace('\n', "\n\t");
                    format!("func f{i}(l, d, k, n, a, b):\n\t{body}\n")
                })
                .collect::<String>()
        };
        let (text, refusals) = fixed(name, &file(|c| c.0.to_string()));
        assert_eq!(text, file(|c| c.1.to_string()));
        assert!(refusals.is_empty(), "{refusals:?}");
    }

    /// Nothing changes.
    fn untouched(name: &str, cases: &[&str]) {
        let same: Vec<_> = cases.iter().map(|c| (*c, *c)).collect();
        check(name, &same);
    }

    #[test]
    fn size_zero() {
        check(
            "size",
            &[
                ("n = l.size() == 0", "n = l.is_empty()"),
                ("n = l.size() > 0", "n = not l.is_empty()"),
                ("n = 0 != a.b.size()", "n = not a.b.is_empty()"),
                ("n = (l.size()) >= (1)", "n = not l.is_empty()"),
                // `not` binds looser than what is around.
                ("n = l.size() > 0 == b", "n = (not l.is_empty()) == b"),
                ("n = b and l.size() > 0", "n = b and not l.is_empty()"),
                ("n = not l.size() > 0", "n = l.is_empty()"),
                ("n = not l.size() == 0", "n = not l.is_empty()"),
                (
                    "n = (\n\ta\n\tand l.size() == 0\n)",
                    "n = (\n\ta\n\tand l.is_empty()\n)",
                ),
            ],
        );
    }

    #[test]
    fn other_rules() {
        check(
            "others",
            &[
                (
                    "for i in range(0, n):\n\tprint(i)",
                    "for i in range(n):\n\tprint(i)",
                ),
                ("n = n + 1\nd[k] = d[k] * 2.5", "n += 1\nd[k] *= 2.5"),
                ("n = k in d.keys()", "n = k in d"),
                ("n = k not in (a.d.keys())", "n = k not in a.d"),
                ("n = true if a > b else false", "n = a > b"),
                ("n = false if a or b else true", "n = not (a or b)"),
                ("n = false if (k in d) else true", "n = (k not in d)"),
                // `not in` and `is not`.
                ("n = not k in d", "n = k not in d"),
                (
                    "n = !k in d or not a is Node",
                    "n = k not in d or a is not Node",
                ),
                ("n = not (k in d) and b", "n = (k not in d) and b"),
                ("n = not not k in d", "n = not k not in d"),
                ("n = a == not k in d", "n = a == not k in d"),
                (
                    "n = (\n\tnot # why\n\tk in d\n)",
                    "n = (\n\tnot # why\n\tk in d\n)",
                ),
                (
                    "if a == b:\n\treturn true\nelse:\n\treturn false",
                    "return a == b",
                ),
                (
                    "if not a:\n\treturn false\nelse:\n\treturn true",
                    "return not (not a)",
                ),
                // Two fixes on the same code: one, then the other.
                ("n = true if l.size() == 0 else false", "n = l.is_empty()"),
            ],
        );
    }

    #[test]
    fn keeps_comments_and_ignores() {
        untouched(
            "comments",
            &[
                "n = (\n\tl.size() # why\n\t== 0\n)",
                "if a == b:\n\t# why\n\treturn true\nelse:\n\treturn false",
                "n = l.size() == 0 # gdrigor: ignore=size-zero (r)",
                "# gdrigor: ignore=in-keys (r)\nn = k in d.keys()",
            ],
        );
    }

    /// Without its parentheses, a receiver on several lines would end at the first one.
    #[test]
    fn keeps_parentheses_around_line_breaks() {
        untouched(
            "lines",
            &[
                "n = (l\n[0].size()) == 0",
                "n = k in (d\n[\"a\"].keys())",
                "n = (l\n.items.size()) > 0",
            ],
        );
        // The rest of the file is fixed all the same.
        check(
            "beside",
            &[
                ("n = (l\n.a.size()) == 0", "n = (l\n.a.size()) == 0"),
                ("n = l.size() == 0", "n = l.is_empty()"),
            ],
        );
    }

    /// It may lead to an excluded folder, or out of the project.
    #[cfg(unix)]
    #[test]
    fn does_not_write_through_a_link() {
        let root = std::env::temp_dir().join(format!("gdrigor-fix-{}-link", std::process::id()));
        fs::create_dir_all(root.join("addons")).unwrap();
        let target = root.join("addons/a.gd");
        let source = "func f(l):\n\treturn l.size() == 0\n";
        fs::write(&target, source).unwrap();
        std::os::unix::fs::symlink(&target, root.join("b.gd")).unwrap();
        let (count, refusals) = run_once(&root);
        assert_eq!(fs::read_to_string(&target).unwrap(), source);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!((count, refusals.len()), (0, 1), "{refusals:?}");
    }

    #[test]
    fn keeps_what_may_change_behaviour() {
        untouched(
            "behaviour",
            &[
                // Godot may not infer the type of the condition alone.
                "var x := true if a == b else false\nprint(x)",
                // Godot infers a type from `d.keys()` that it does not infer from `d`.
                "var x := k in d.keys()\nprint(x)",
                // Nothing says that the call returns a boolean.
                "n = true if d.has(k) else false",
                // `and` does not take every type, and the block would move.
                "if a:\n\tif b:\n\t\tprint(k)",
            ],
        );
    }

    #[test]
    fn unused_ignores() {
        check(
            "unused",
            &[
                ("# gdrigor: ignore=size-zero (r)\nprint(l)", "print(l)"),
                (
                    "print(l) # gdrigor: ignore=size-zero,in-keys (r)",
                    "print(l)",
                ),
                (
                    "n = k in d.keys() # gdrigor: ignore=size-zero, in-keys (r)",
                    "n = k in d.keys() # gdrigor: ignore=in-keys (r)",
                ),
            ],
        );
    }

    #[test]
    fn keeps_bom_and_line_ends() {
        let (text, _) = fixed(
            "bytes",
            "\u{feff}# gdrigor: ignore=in-keys (r)\r\nfunc f(l):\r\n\t# gdrigor: ignore=in-keys (r)\r\n\treturn l.size() == 0\r\n",
        );
        assert_eq!(text, "\u{feff}func f(l):\r\n\treturn l.is_empty()\r\n");
    }

    /// `--fix` on a program that prints what it computes, then Godot must print the same.
    #[test]
    #[ignore = "needs `godot` in the PATH"]
    fn godot_prints_the_same() {
        let root = std::env::temp_dir().join(format!("gdrigor-godot-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("project.godot"), "").unwrap();
        let file = root.join("a.gd");
        fs::write(&file, include_str!("fix_godot.gd")).unwrap();
        let godot = || {
            let mut command = std::process::Command::new("godot");
            command.args(["--headless", "--path"]).arg(&root);
            let output = command.args(["-s", "a.gd"]).output().expect("`godot`");
            let errors = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(!errors.contains("SCRIPT ERROR"), "{errors}");
            String::from_utf8(output.stdout).unwrap()
        };
        let before = godot();
        let fixable: BTreeSet<_> =
            run(&root, &Sources::read(&root, Settings::default()), &active())
                .diagnostics
                .iter()
                .filter(|d| !d.fix.is_empty())
                .map(|d| d.rule)
                .collect();
        assert_eq!(fixable.len(), 7, "a rule is not covered: {fixable:?}");
        assert!(run_once(&root).0 > 50);
        let text = fs::read_to_string(&file).unwrap();
        let after = godot();
        fs::remove_dir_all(&root).unwrap();
        for (line, (a, b)) in before.lines().zip(after.lines()).enumerate() {
            assert_eq!(a, b, "output line {line}, in\n{text}");
        }
        assert_eq!(before, after);
        assert!(before.lines().count() > 50, "{before}");
    }

    #[test]
    fn refuses_an_unreadable_project() {
        let source = "var a := [].size() == 0\nfunc f(:\n";
        let (text, refusals) = fixed("unreadable", source);
        assert_eq!((text.as_str(), refusals.len()), (source, 1));
    }
}

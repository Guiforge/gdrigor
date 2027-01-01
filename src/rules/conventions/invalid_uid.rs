//! A `uid://` typed by hand, such as `uid://drill_effect`, that Godot cannot read: the link only
//! holds by the path written beside it, and breaks when the file moves.

use std::fs;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Literal};

use crate::context::{Context, string_value};
use crate::project::Project;
use crate::rules::{Diagnostic, Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "invalid-uid",
    skip_tests: true,
    check,
};

const PREFIX: &str = "uid://";

/// Godot cannot read this id, written without `uid://`. `ResourceUID.text_to_id` only takes `a` to
/// `z` and `0` to `9`. What it reads but never writes (`z`, `9`, more than 13 characters) is left
/// alone: such a link holds, and other tools write such ids.
fn is_unreadable(id: &str) -> bool {
    // A placeholder or a pattern, not an id: `uid://%s`, `uid://<invalid>`, `uid://...`.
    let looks_like_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    id.bytes().all(looks_like_id)
        && !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn message(id: &str) -> String {
    format!(
        "`{PREFIX}{id}` was not made by Godot, which cannot read it: the link breaks if the file \
         moves; copy the uid from the `.uid` file or the header of the target"
    )
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        // `"uid://ab" + x` is a part of an id.
        let joined = literal
            .syntax()
            .parent()
            .is_some_and(|p| p.kind() == SyntaxKind::BINARY_EXPR);
        let node = literal.syntax().clone();
        let Some(text) = string_value(gdsyntax::ast::Expr::Literal(literal)) else {
            continue;
        };
        // An autoload path may start with `*`.
        let text = text.trim_start_matches('*');
        if !joined
            && let Some(id) = text.strip_prefix(PREFIX)
            && is_unreadable(id)
        {
            report(findings, &node, message(id));
        }
    }
}

/// The wrong ids of a file that is not a script: a scene, a resource, `project.godot`.
pub fn in_text(file: &str, text: &str) -> impl Iterator<Item = Diagnostic> {
    text.match_indices(PREFIX).filter_map(move |(at, _)| {
        let before = text.get(..at)?;
        // A whole quoted string, or the line of a `.uid` file.
        let quoted = before.ends_with('"') || before.ends_with("\"*");
        let rest = text.get(at + PREFIX.len()..)?;
        let (id, after) = rest.split_at(rest.find(['"', '\r', '\n']).unwrap_or(rest.len()));
        if !(quoted && after.starts_with('"') || before.is_empty() && !after.starts_with('"')) {
            return None;
        }
        if !is_unreadable(id) {
            return None;
        }
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        Some(Diagnostic {
            file: file.to_string(),
            line: before.matches('\n').count() + 1,
            column: before
                .get(line_start..)?
                .trim_start_matches('\u{feff}')
                .chars()
                .count()
                + 1,
            rule: RULE.name,
            message: message(id),
            fix: Vec::new(),
        })
    })
}

/// In the files Godot rewrites: what the scan of the scenes found, then the `.uid` and `.import`
/// files, which only this rule reads.
pub fn in_files(project: &Project) -> Vec<Diagnostic> {
    let judged = |path: &str| !project.settings.excluded(path) && !project.settings.is_test(path);
    let mut found: Vec<Diagnostic> = project
        .bad_uids
        .iter()
        .filter(|d| judged(&d.file))
        .cloned()
        .collect();
    let beside = project
        .scripts
        .iter()
        .map(|s| format!("{}.uid", s.path))
        .chain(project.file_paths().values().flatten().filter_map(|path| {
            if path.ends_with(".import") {
                Some(path.clone())
            } else {
                path.ends_with(".gdshader").then(|| format!("{path}.uid"))
            }
        }));
    for path in beside.filter(|path| judged(path)) {
        if let Ok(text) = fs::read_to_string(project.root.join(&path)) {
            found.extend(in_text(&path, &text));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        for id in ["drill_effect", "my-uid", "Abc"] {
            let source = format!("var a = load(\"uid://{id}\")\n");
            assert_eq!(findings(&RULE, &source), [1], "{id}");
        }
        let scene = "[gd_scene format=3 uid=\"uid://main_menu\"]\n\n[ext_resource type=\"Script\" uid=\"uid://b_1\" path=\"res://a.gd\"]\n";
        let settings = "[autoload]\nA=\"*uid://game_state\"\n";
        let files = [("a.tscn", scene), ("project.godot", settings)];
        let lines = [("a.tscn", 1), ("a.tscn", 3), ("project.godot", 2)]
            .map(|(file, line)| (file.to_string(), line));
        assert_eq!(project_findings(&RULE, &files), lines);
        assert_eq!(in_text("a.gd.uid", "uid://nope_x\n").count(), 1);
    }

    #[test]
    fn stays_quiet() {
        for source in [
            // Made by `ResourceUID.id_to_text`, the largest id included.
            "var a = \"uid://d4n4ub6itg400\"\n",
            // Read by Godot, though it does not write them: tools do.
            "var a = [\"uid://b9z\", \"uid://bc2tn187qiatpcheck\", \"uid://e4tnwhionqsn2\"]\n",
            // Patterns, placeholders and parts of an id.
            "var a = s.begins_with(\"uid://\")\n",
            "var a = \"uid://%s\" % x\nvar b = \"uid://<invalid>\"\nvar c = \"uid://...\"\n",
            "var a = \"uid://c_\" + x\n",
            "var a = \"write uid://my_uid here\"\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
        assert_eq!(findings(&RULE, "func f():\n\tpass\n# uid://no_t\n"), []);
        let files = [
            ("a.tres", "text = \"say uid://a_b\"\n"),
            ("test_b.tscn", "[gd_scene uid=\"uid://a_b\"]\n"),
            ("addons/c.tscn", "[gd_scene uid=\"uid://a_b\"]\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

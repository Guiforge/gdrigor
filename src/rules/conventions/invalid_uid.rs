//! A `uid://` typed by hand, such as `uid://drill_effect`, that Godot cannot read: the link only
//! holds by the path written beside it, and breaks when the file moves.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use gdsyntax::ast::{AstNode, Expr, Literal};
use gdsyntax::{SyntaxKind, SyntaxTree};

use crate::context::{Context, call_with_argument, is_call_to, nodes, start, string_value};
use crate::index::Index;
use crate::project::Project;
use crate::rules::{Diagnostic, Finding, Rule, is_generated, position};
use crate::settings::Settings;

pub const RULE: Rule = Rule {
    name: "invalid-uid",
    skip_tests: true,
    check,
};

const PREFIX: &str = "uid://";
/// The methods whose argument may be a part of an id.
const PARTS: &[&str] = &[
    "begins_with",
    "contains",
    "find",
    "replace",
    "split",
    "trim_prefix",
];

/// Godot cannot read this id, written without `uid://`. `ResourceUID.text_to_id` only takes `a` to
/// `z` and `0` to `9`. What it reads but never writes (`z`, `9`, more than 13 characters) is left
/// alone: such a link holds, and other tools write such ids.
fn is_unreadable(id: &str) -> bool {
    // A placeholder or a pattern, not an id: `uid://%s`, `uid://<invalid>`, `uid://XXXXXXXX`.
    let looks_like_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let first = id.bytes().next();
    let written = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let example = id.contains("XXX") || id.len() > 2 && id.bytes().all(|b| Some(b) == first);
    id.bytes().all(looks_like_id) && !(id.bytes().all(written) || example)
}

/// One place that writes a wrong id.
pub struct Use {
    file: String,
    line: usize,
    column: usize,
    /// In a script, where `check` reports it.
    offset: usize,
    id: String,
    /// The `.uid` file or the header that gives this file its id.
    defines: bool,
}

/// The wrong ids a script writes as a text of its own.
pub fn in_script(tree: &SyntaxTree, index: &Index, path: &str, settings: &Settings) -> Vec<Use> {
    if !settings.is_enabled(RULE.name)
        || settings.is_test(path)
        || settings.excluded(path)
        || is_generated(tree.source())
    {
        return Vec::new();
    }
    let found = nodes::<Literal>(index, SyntaxKind::LITERAL).filter_map(|literal| {
        let node = literal.syntax().clone();
        // `"uid://ab" + x` and `begins_with("uid://C")` are about a part of an id.
        let partial = node
            .parent()
            .is_some_and(|p| p.kind() == SyntaxKind::BINARY_EXPR)
            || call_with_argument(&node).is_some_and(|c| is_call_to(&c, PARTS));
        if partial {
            return None;
        }
        let text = string_value(Expr::Literal(literal))?;
        // An autoload path may start with `*`.
        let id = text.trim_start_matches('*').strip_prefix(PREFIX)?;
        if !is_unreadable(id) {
            return None;
        }
        let offset = start(&node);
        let place = position(tree, tree.position(offset));
        Some(Use {
            file: path.to_string(),
            line: place.line,
            column: place.column,
            offset,
            id: id.to_string(),
            defines: false,
        })
    });
    found.collect()
}

/// The wrong ids of a file that is not a script: a scene, a resource, `project.godot`, a `.uid`.
pub fn in_text(file: &str, text: &str) -> Vec<Use> {
    let mut found = Vec::new();
    for (number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        for (at, _) in line.match_indices(PREFIX) {
            let (Some(head), Some(rest)) = (line.get(..at), line.get(at + PREFIX.len()..)) else {
                continue;
            };
            // A whole quoted string, or the line of a `.uid` file.
            let quoted = head.ends_with('"') || head.ends_with("\"*");
            let alone = number == 0 && head.is_empty();
            let id = match rest.split_once('"') {
                Some((id, _)) if quoted => id,
                None if alone => rest,
                _ => continue,
            };
            if !is_unreadable(id) {
                continue;
            }
            found.push(Use {
                file: file.to_string(),
                line: number + 1,
                column: head.chars().count() + 1,
                offset: 0,
                id: id.to_string(),
                defines: alone || head.starts_with("[gd_") && head.ends_with("uid=\""),
            });
        }
    }
    found
}

/// One alert for each wrong id: where it is defined, or else where it first appears.
pub struct Alert {
    offset: usize,
    diagnostic: Diagnostic,
}

fn alerts(project: &Project) -> Vec<Alert> {
    let judged = |path: &str| !project.settings.excluded(path) && !project.settings.is_test(path);
    let shaders = project.file_paths().values().flatten();
    let beside: Vec<Use> = project
        .scripts
        .iter()
        .map(|s| &s.path)
        .chain(shaders.filter(|path| path.ends_with(".gdshader")))
        .map(|path| format!("{path}.uid"))
        .filter(|path| judged(path))
        .filter_map(|path| {
            let text = fs::read_to_string(project.root.join(&path)).ok()?;
            Some(in_text(&path, &text))
        })
        .flatten()
        .collect();
    let uses = project
        .scripts
        .iter()
        .flat_map(|s| &s.uids)
        .chain(project.bad_uids.iter().filter(|u| judged(&u.file)))
        .chain(&beside);
    let mut ids: BTreeMap<&str, Vec<&Use>> = BTreeMap::new();
    for one in uses {
        ids.entry(&one.id).or_default().push(one);
    }
    let found = ids.into_iter().filter_map(|(id, uses)| {
        let at = uses
            .iter()
            .min_by_key(|u| (!u.defines, &u.file, u.line, u.column))?;
        Some(Alert {
            offset: at.offset,
            diagnostic: Diagnostic {
                file: at.file.clone(),
                line: at.line,
                column: at.column,
                rule: RULE.name,
                message: message(id, at, uses.len() - 1),
                fix: Vec::new(),
            },
        })
    });
    found.collect()
}

fn message(id: &str, at: &Use, others: usize) -> String {
    let what = if !at.defines {
        "the link breaks if the file moves; copy the uid from the `.uid` file or the header of the \
         target"
    } else if Path::new(&at.file).extension().is_some_and(|e| e == "uid") {
        "delete this file, and Godot writes a new one on the next import"
    } else {
        "remove `uid=` here and save the file in the editor, which writes a real one"
    };
    let others = match others {
        0 => String::new(),
        1 => " (1 other place has it)".to_string(),
        n => format!(" ({n} other places have it)"),
    };
    format!("`{PREFIX}{id}` was not made by Godot, which cannot read it: {what}{others}")
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let all = cx.project.uid_alerts.get_or_init(|| alerts(cx.project));
    for alert in all.iter().filter(|a| a.diagnostic.file == cx.file) {
        findings.push(Finding {
            offset: alert.offset,
            message: alert.diagnostic.message.clone(),
            fix: Vec::new(),
        });
    }
}

/// The alerts in the files that are not scripts.
pub fn in_files(project: &Project) -> Vec<Diagnostic> {
    let all = project.uid_alerts.get_or_init(|| alerts(project));
    let is_script = |file: &str| Path::new(file).extension().is_some_and(|e| e == "gd");
    all.iter()
        .filter(|a| !is_script(&a.diagnostic.file))
        .map(|a| a.diagnostic.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings, run};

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
        assert_eq!(in_text("a.gd.uid", "uid://nope_x\n").len(), 1);
    }

    /// One alert for each id, at its definition, with the number of the other places.
    #[test]
    fn one_alert_for_each_id() {
        let scene = "[gd_scene format=3 uid=\"uid://main_menu\"]\n";
        let user = "[ext_resource uid=\"uid://main_menu\" path=\"res://b.tscn\"]\n";
        let script = "const A := \"uid://main_menu\"\n";
        let files = [("a.gd", script), ("a.tscn", user), ("b.tscn", scene)];
        let (found, _) = run(&[&RULE], &files, Path::new(""));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].file.as_str(), found[0].line), ("b.tscn", 1));
        assert!(
            found[0].message.contains("remove `uid=`"),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("2 other places"));
        // Without a definition, the first place, and a script can silence it.
        let files = [("a.gd", script), ("b.gd", script)];
        assert_eq!(project_findings(&RULE, &files), [("a.gd".to_string(), 1)]);
        let ignored = format!("# gdrigor: ignore=invalid-uid (r)\n{script}");
        assert_eq!(findings(&RULE, &ignored), []);
        assert!(message("a_b", &in_text("a.gd.uid", "uid://a_b")[0], 0).contains("delete this"));
        let many = "[x uid=\"uid://a_b\"]\n".repeat(3);
        let lines: Vec<_> = in_text("a.tscn", &many)
            .iter()
            .map(|u| (u.line, u.column))
            .collect();
        assert_eq!(lines, [(1, 9), (2, 9), (3, 9)]);
        // Lines without an id, in between, and the line ends of Windows.
        for end in ["\n", "\r\n"] {
            let text = [
                "[x]",
                "",
                "[a uid=\"uid://a_b\"]",
                "",
                "",
                "é = \"uid://c_d\"",
                "",
            ]
            .join(end);
            let places: Vec<_> = in_text("a.tscn", &text)
                .iter()
                .map(|u| (u.line, u.column))
                .collect();
            assert_eq!(places, [(3, 9), (6, 6)]);
        }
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
            // An example, and a start that is compared.
            "var a = \"uid://XXXXXXXX\"\nvar b = \"uid://________\"\n",
            "func f(p):\n\treturn p.begins_with(\"uid://C\")\n",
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

//! A script or a shader is committed together with its `.uid` file.

use std::path::Path;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Literal};

use super::missing_res_path::full_path;
use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "missing-uid",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let root = &cx.project.root;
    if is_before_uids(root) {
        return;
    }
    if lacks_uid(&root.join(cx.file)) {
        findings.push(Finding {
            offset: cx.file_start(),
            message: "script without a `.uid`: run `godot --headless --import` and commit it"
                .to_string(),
        });
    }
    // shortcut: a shader is only seen when a script names it, walk the project if one loaded
    // only by a scene goes unnoticed.
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        if let Some((text, path)) = full_path(&literal)
            && path.ends_with(".gdshader")
            && lacks_uid(&root.join(&path))
        {
            findings.push(Finding {
                offset: start(literal.syntax()),
                message: format!("`{text}` has no `.uid`: import it and commit the file"),
            });
        }
    }
}

/// Godot writes `.uid` files since 4.4.
fn is_before_uids(root: &Path) -> bool {
    let project = std::fs::read_to_string(root.join("project.godot")).unwrap_or_default();
    let features = project.lines().find(|l| l.starts_with("config/features="));
    let minor = features
        .into_iter()
        .flat_map(|line| line.split('"'))
        .find_map(|feature| feature.strip_prefix("4.")?.parse::<u32>().ok());
    minor.is_some_and(|minor| minor < 4)
}

/// False for a missing file, which `missing-res-path` already reports.
fn lacks_uid(file: &Path) -> bool {
    let needs_uid = file
        .extension()
        .is_some_and(|e| e == "gd" || e == "gdshader");
    let mut uid = file.as_os_str().to_owned();
    uid.push(".uid");
    needs_uid && file.is_file() && !Path::new(&uid).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::run;

    /// The lines reported in a folder with these files.
    fn lines(name: &str, files: &[(&str, &str)]) -> Vec<usize> {
        let folder = std::env::temp_dir().join(format!("gdrigor-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (file, text) in files {
            std::fs::write(folder.join(file), text).unwrap();
        }
        let (found, _) = run(&[&RULE], files, &folder);
        std::fs::remove_dir_all(&folder).unwrap();
        found.iter().map(|d| d.line).collect()
    }

    const SCRIPT: &str = "extends Node\nconst S := preload(\"res://s.gdshader\")\n";

    #[test]
    fn reports() {
        let shader = ("s.gdshader", "");
        assert_eq!(lines("uid", &[("a.gd", SCRIPT), shader]), [1, 2]);
        let ignored = format!("# gdrigor: ignore=missing-uid (r)\n{SCRIPT}");
        assert_eq!(lines("uid-line", &[("a.gd", &ignored), shader]), [3]);
        let recent = "config/features=PackedStringArray(\"C#\", \"4.10\")\n";
        let files = [("a.gd", SCRIPT), ("project.godot", recent)];
        assert_eq!(lines("uid-recent", &files), [1]);
    }

    #[test]
    fn stays_quiet() {
        let shader = ("s.gdshader", "");
        let uids = [("a.gd.uid", ""), ("s.gdshader.uid", "")];
        assert_eq!(
            lines("uid-ok", &[("a.gd", SCRIPT), shader, uids[0], uids[1]]),
            []
        );
        let ignored = format!("# gdrigor: ignore-file=missing-uid (r)\n{SCRIPT}");
        assert_eq!(lines("uid-file", &[("a.gd", &ignored), shader]), []);
        let old = "config/features=PackedStringArray(\"4.3\", \"Mobile\")\n";
        let files = [("a.gd", SCRIPT), shader, ("project.godot", old)];
        assert_eq!(lines("uid-old", &files), []);
    }
}

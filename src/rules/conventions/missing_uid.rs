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

    #[test]
    fn reports() {
        let folder = std::env::temp_dir().join(format!("gdrigor-uid-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.gd"), "").unwrap();
        std::fs::write(folder.join("s.gdshader"), "").unwrap();
        let lines = |head: &str| {
            let source = format!("{head}extends Node\nconst S := preload(\"res://s.gdshader\")\n");
            let (found, _) = run(&[&RULE], &[("a.gd", &source)], &folder);
            found.iter().map(|d| d.line).collect::<Vec<_>>()
        };
        assert_eq!(lines(""), [1, 2]);
        assert_eq!(lines("# gdrigor: ignore=missing-uid (r)\n"), [3]);
        assert!(lines("# gdrigor: ignore-file=missing-uid (r)\n").is_empty());
        std::fs::write(folder.join("a.gd.uid"), "").unwrap();
        std::fs::write(folder.join("s.gdshader.uid"), "").unwrap();
        assert!(lines("").is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

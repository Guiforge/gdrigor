//! A complete `res://` path must point to something that exists.

use std::fs;
use std::path::Path;

use gdsyntax::ast::{
    AstNode, AttributeExpr, BinaryExpr, BinaryOp, CallExpr, Const, Literal, NameRef, Var,
};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{
    Context, call_with_argument, called_name, code, enclosing_function, nodes, receiver_code,
};
use crate::index::Index;
use crate::project::Project;
use crate::rules::{Diagnostic, Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "missing-res-path",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some((text, path)) = full_path(&literal) else {
            continue;
        };
        let Some(message) = problem(cx.project, &text, &path) else {
            continue;
        };
        if !is_handled(cx, &literal) {
            report(findings, literal.syntax(), message);
        }
    }
}

/// What is wrong with `path`, written `text`. A seen file is compared with its exact case: Windows
/// and macOS would say that it exists, and the exported game would not find it.
// shortcut: for a file that is not walked, in a `.gdignore` folder or a `.md`, the system answers.
fn problem(project: &Project, text: &str, path: &str) -> Option<String> {
    match project.file_paths().get(&path.to_lowercase()) {
        Some(found) if found.iter().any(|f| f == path) => None,
        Some(found) => Some(format!(
            "`{text}` has the wrong case, and the exported game will not find it: write \
             `res://{}`",
            found.first()?
        )),
        None if project.root.join(path).exists()
            || is_ignored_addon(project, path)
            || is_ignored(project, path) =>
        {
            None
        }
        None => Some(format!("`{text}` does not exist: fix the path")),
    }
}

/// `.gitignore` names this very file or a folder around it, from the project folder: each player
/// or build has its own. Add-ons are for `is_ignored_addon`.
fn is_ignored(project: &Project, path: &str) -> bool {
    let names = |line: &str| {
        let line = line.trim();
        let pattern = line.strip_prefix('/').unwrap_or(line);
        let pattern = pattern.trim_end_matches('*').trim_end_matches('/');
        path.strip_prefix(pattern)
            .is_some_and(|rest| !pattern.is_empty() && (rest.is_empty() || rest.starts_with('/')))
    };
    !path.starts_with("addons/")
        && fs::read_to_string(project.root.join(".gitignore"))
            .is_ok_and(|text| text.lines().any(names))
}

/// An add-on that is not there while `.gitignore` leaves add-ons out: it is installed apart.
// shortcut: patterns are not read, and only the `.gitignore` next to `project.godot`.
fn is_ignored_addon(project: &Project, path: &str) -> bool {
    let mut parts = path.split('/');
    let (Some("addons"), Some(addon)) = (parts.next(), parts.next()) else {
        return false;
    };
    let folder = format!("addons/{addon}");
    let leaves_out = |line: &str| {
        let line = line.trim();
        let pattern = line.strip_prefix('/').unwrap_or(line);
        ["addons", "addons/", "addons/*"].contains(&pattern)
            || pattern.trim_end_matches('*').trim_end_matches('/') == folder
    };
    !project.root.join(&folder).exists()
        && fs::read_to_string(project.root.join(".gitignore"))
            .is_ok_and(|text| text.lines().any(leaves_out))
}

/// The autoloads, main scene, icon and splash image of `project.godot`. Other settings may name
/// files that are written later, or never needed.
pub fn in_project_file(project: &Project) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    let mut section = "";
    for (number, line) in (1..).zip(project.godot_file.lines()) {
        if line.starts_with('[') {
            section = line.trim_end();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let used = match section {
            "[autoload]" => true,
            "[application]" => ["run/main_scene", "config/icon", "boot_splash/image"]
                .iter()
                .any(|k| key.starts_with(k)),
            _ => false,
        };
        let text = value.trim().trim_matches('"').trim_start_matches('*');
        let Some(path) = text.strip_prefix("res://").filter(|_| used) else {
            continue;
        };
        if let Some(message) = problem(project, text, path) {
            let before = line.split_once("res://").map_or("", |(before, _)| before);
            found.push(Diagnostic {
                file: "project.godot".to_string(),
                line: number,
                column: before.chars().count() + 1,
                rule: RULE.name,
                message,
                fix: Vec::new(),
            });
        }
    }
    found
}

/// The string and its path below `res://`, if the path is written in full.
pub(super) fn full_path(literal: &Literal) -> Option<(String, String)> {
    let LiteralValue::String(text) = literal.value()? else {
        return None;
    };
    let path = text.strip_prefix("res://")?.to_string();
    // A piece of a path, a template or a sentence cannot be checked.
    let composed = literal
        .syntax()
        .parent()
        .and_then(BinaryExpr::cast)
        .and_then(|b| b.op())
        .is_some_and(|op| matches!(op, BinaryOp::Add | BinaryOp::Modulo));
    let full =
        !composed && !path.contains(['%', '{', ' ']) && Path::new(&path).extension().is_some();
    full.then_some((text, path))
}

/// The project asks somewhere whether this path exists, or creates it: with the same text, or
/// through the variable that holds it.
fn is_handled(cx: &Context, literal: &Literal) -> bool {
    let text = code(literal.syntax());
    let mut ancestors = literal.syntax().ancestors();
    // `var PATH: get: return "res://a.tres" if x else y`
    let getter = ancestors.find(|a| a.kind() == SyntaxKind::GETTER);
    let property = getter.and_then(|g| g.ancestors().find(|a| a.kind() == SyntaxKind::VAR));
    let holder = property
        .or_else(|| literal.syntax().parent())
        .and_then(|p| {
            let constant = Const::cast(p.clone()).and_then(|c| c.name());
            constant.or_else(|| Var::cast(p)?.name())
        });
    let in_project = cx.project.scripts.iter().any(|s| {
        let named =
            |place: &String| *place == text || holder.as_ref().is_some_and(|h| h.text() == place);
        s.optional_paths.iter().any(named)
    });
    let same_name = |n: NameRef| {
        let is_holder = n
            .name()
            .zip(holder.as_ref())
            .is_some_and(|(n, h)| n.text() == h.text());
        is_holder && may_be_missing(n.syntax())
    };
    in_project || cx.nodes(SyntaxKind::NAME_REF).any(same_name)
}

/// The texts that a script tests or writes as a path, and the `b` of each `a.b` that it does so with.
pub fn optional_paths(index: &Index) -> Vec<String> {
    let texts = nodes::<Literal>(index, SyntaxKind::LITERAL)
        .filter(|l| may_be_missing(l.syntax()))
        .map(|l| code(l.syntax()));
    let members = nodes::<AttributeExpr>(index, SyntaxKind::ATTRIBUTE)
        .filter(|a| may_be_missing(a.syntax()))
        .filter_map(|a| Some(a.name()?.text().to_string()));
    texts.chain(members).collect()
}

/// Asking whether a missing file exists is the right thing to do, and so is creating it.
fn may_be_missing(node: &SyntaxNode) -> bool {
    call_with_argument(node).is_some_and(|c| {
        let is_on = |class: &str| receiver_code(&c).as_deref() == Some(class);
        let mode = || c.arguments().nth(1).map(|m| code(m.syntax()));
        let name = called_name(&c).unwrap_or_default();
        match name.as_str() {
            "file_exists" | "dir_exists" | "dir_exists_absolute" => true,
            "exists" => is_on("ResourceLoader"),
            "open" => {
                is_on("FileAccess") && mode().is_some_and(|m| m.starts_with("FileAccess . WRITE"))
            }
            // `if config.load(PATH) != OK:` handles the missing file.
            "load" => is_compared_with_ok(&c),
            _ => name.starts_with("save"),
        }
    })
}

/// `load(x) != OK`, or `var e = load(x)` then `e != OK` in the same function.
fn is_compared_with_ok(call: &CallExpr) -> bool {
    let Some(parent) = call.syntax().parent() else {
        return false;
    };
    let with_ok = |n: SyntaxNode, place: &str| {
        let text = code(&n);
        ["!=", "=="]
            .iter()
            .any(|op| text == format!("{place} {op} OK") || text == format!("OK {op} {place}"))
    };
    let stored = Var::cast(parent.clone()).and_then(|v| v.name());
    match stored {
        Some(name) => enclosing_function(call.syntax())
            .is_some_and(|f| f.descendants().any(|n| with_ok(n, name.text()))),
        None => with_ok(parent, &code(call.syntax())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings, run};

    #[test]
    fn reports() {
        let source = "const A := preload(\"res://absent.gd\")\n\nfunc f():\n\
                      \tvar b = load(\"res://src/absent.png\")\n\tother.exists(\"res://absent.png\")\n\
                      \tFileAccess.open(\"res://absent.txt\", FileAccess.READ)\n";
        assert_eq!(findings(&RULE, source), [1, 4, 5, 6]);
    }

    #[test]
    fn wrong_case() {
        // The same answer on every system: the file is compared with what was walked.
        let source = "var a = \"res://art/icon.png\"\n";
        let files = [("a.gd", source), ("Art/Icon.png", "")];
        let (found, _) = run(&[&RULE], &files, "nowhere".as_ref());
        let message = &found[0].message;
        assert!(message.ends_with("write `res://Art/Icon.png`"), "{message}");
        let right = [("a.gd", "var a = \"res://Art/Icon.png\"\n"), files[1]];
        assert_eq!(run(&[&RULE], &right, "nowhere".as_ref()).0, []);
    }

    #[test]
    fn project_file() {
        let project = "[application]\n\nrun/main_scene=\"res://Main.tscn\"\nconfig/icon=\"res://gone.svg\"\n\
                       config/project_settings_override=\"res://override.cfg\"\n\n[autoload]\n\n\
                       A=\"*res://a.gd\"\nB=\"*res://gone.gd\"\nC=\"*uid://abc\"\n";
        let files = [("a.gd", ""), ("main.tscn", ""), ("project.godot", project)];
        let (found, _) = run(&[&RULE], &files, "nowhere".as_ref());
        let places: Vec<_> = found.iter().map(|d| (d.line, d.column)).collect();
        assert_eq!(places, [(3, 17), (4, 14), (10, 5)]);
        assert!(found.iter().all(|d| d.file == "project.godot"));
    }

    #[test]
    fn stays_quiet() {
        // The root of the tests is the folder of the linter.
        let source = "const A := \"res://src/main.rs\"\n\nfunc f():\n\
                      \tvar b = \"res://ui/%s.png\" % n\n\tvar c = \"res://ui/a.\" + ext\n\
                      \tvar d = \"res://ui/\"\n\tDirAccess.open(\"res://.github\")\n\tvar e = \"res://{n}.png\" # res://absent.gd\n\
                      \tvar g = FOLDER + \"res://x.png\"\n\
                      \tFileAccess.file_exists(\"res://absent.png\")\n\
                      \tDirAccess.dir_exists_absolute(\"res://absent.d\")\n\
                      \tResourceLoader.exists(\"res://absent.png\")\n\
                      \timage.save_png(\"res://absent.png\")\n\
                      \tResourceSaver.save(r, \"res://absent.tres\")\n\
                      \tFileAccess.open(\"res://absent.txt\", FileAccess.WRITE)\n\
                      \tprint(\"res://src/main.rs is gone.\")\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
        for source in [
            "func f():\n\tif ResourceLoader.exists(\"res://absent.gd\"):\n\t\tload(\"res://absent.gd\")\n",
            "func f():\n\tResourceSaver.save(r, \"res://absent.tres\")\n\tload(\"res://absent.tres\")\n",
            "const A := \"res://absent.cfg\"\nfunc f():\n\tif FileAccess.file_exists(A):\n\t\tg(A)\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
        // Another script saves it, by its text or through the variable that holds it.
        for source in [
            "var a = \"res://absent.tres\"\n",
            "const OPTIONS := \"res://absent.cfg\"\n",
            "var OPTIONS:\n\tget:\n\t\treturn \"res://absent.cfg\" if x else y\n",
        ] {
            let other = "func f():\n\tResourceSaver.save(r, \"res://absent.tres\")\n\
                         \tFileAccess.file_exists(Paths.OPTIONS)\n";
            let files = [("a.gd", source), ("b.gd", other)];
            assert_eq!(project_findings(&RULE, &files), [], "{source}");
        }
    }
    #[test]
    fn stays_quiet_on_an_addon_installed_apart() {
        let source = "var a = \"res://addons/menu/a.tscn\"\nvar b = \"res://art/b.png\"\n";
        let lines = |ignore: &str, folder: &str| {
            let name = format!("gdrigor-ignore-{}", std::process::id());
            let root = std::env::temp_dir().join(name);
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::write(root.join(".gitignore"), ignore).unwrap();
            let found = run(&[&RULE], &[("a.gd", source)], &root).0;
            fs::remove_dir_all(&root).unwrap();
            found.iter().map(|d| d.line).collect::<Vec<_>>()
        };
        assert_eq!(lines("addons/*\n!addons/gd-plug/\n", ""), [2]);
        // The add-on is there, or nothing says that add-ons stay out of the repository.
        assert_eq!(lines("addons/*\n", "addons/menu"), [1, 2]);
        assert_eq!(lines("# addons\n*.log\n", ""), [1, 2]);
    }
    #[test]
    fn reports_when_gitignore_leaves_out_something_else() {
        let source = "var a = \"res://addons/menu/a.tscn\"\n";
        let count = |ignore: &str| {
            let name = format!("gdrigor-ignore2-{}", std::process::id());
            let root = std::env::temp_dir().join(name);
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join(".gitignore"), ignore).unwrap();
            let found = run(&[&RULE], &[("a.gd", source)], &root).0;
            fs::remove_dir_all(&root).unwrap();
            found.len()
        };
        for ignore in [
            "addons/*/bin/\n",
            "addons/gut/\n",
            "*.addons.log\n",
            "addons/menu/tmp\n",
        ] {
            assert_eq!(count(ignore), 1, "{ignore}");
        }
        for ignore in [
            "addons\n",
            "/addons/\n",
            "addons/*\n",
            "addons/menu\n",
            "/addons/menu/\n",
        ] {
            assert_eq!(count(ignore), 0, "{ignore}");
        }
    }

    #[test]
    fn stays_quiet_when_a_load_is_checked() {
        for source in [
            "func f(c):\n\tif c.load(\"res://gone.cfg\") != OK:\n\t\treturn\n",
            "func f(c):\n\tvar e = c.load(\"res://gone.cfg\")\n\tif e == OK:\n\t\tpass\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
        assert_eq!(
            findings(&RULE, "func f(c):\n\tc.load(\"res://gone.cfg\")\n"),
            [2]
        );
    }

    #[test]
    fn stays_quiet_on_what_gitignore_names() {
        let root = std::env::temp_dir().join(format!("gdrigor-named-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let files = [("a.gd", "var a = load(\"res://local/keys.tres\")\n")];
        for (ignored, count) in [
            ("local/keys.tres", 0),
            ("/local/keys.tres", 0),
            ("local/", 0),
            ("/local/*", 0),
            ("keys.tres.bak", 1),
            ("local/*.png", 1),
            ("!local/", 1),
        ] {
            fs::write(root.join(".gitignore"), ignored).unwrap();
            assert_eq!(run(&[&RULE], &files, &root).0.len(), count, "{ignored}");
        }
        fs::remove_dir_all(&root).unwrap();
    }
}

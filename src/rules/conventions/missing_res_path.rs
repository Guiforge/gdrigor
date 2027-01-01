//! A complete `res://` path must point to something that exists.

use std::path::Path;

use gdsyntax::ast::{AstNode, AttributeExpr, BinaryExpr, BinaryOp, Const, Literal, NameRef, Var};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, call_with_argument, called_name, code, nodes, receiver_code};
use crate::index::Index;
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "missing-res-path",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let root = &cx.project.root;
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some((text, path)) = full_path(&literal) else {
            continue;
        };
        if root.join(&path).exists() || is_handled(cx, &literal) {
            continue;
        }
        report(
            findings,
            literal.syntax(),
            format!("`{text}` does not exist: fix the path"),
        );
    }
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
            _ => name.starts_with("save"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let source = "const A := preload(\"res://absent.gd\")\n\nfunc f():\n\
                      \tvar b = load(\"res://src/absent.png\")\n\tother.exists(\"res://absent.png\")\n\
                      \tFileAccess.open(\"res://absent.txt\", FileAccess.READ)\n";
        assert_eq!(findings(&RULE, source), [1, 4, 5, 6]);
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
}

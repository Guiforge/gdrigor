//! A complete `res://` path must point to something that exists.

use std::path::Path;

use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Literal};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, called_name, receiver_code, start};
use crate::rules::conventions::call_with_argument;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "missing-res-path",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let root = &cx.project.root;
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some((text, path)) = full_path(&literal) else {
            continue;
        };
        // Asking whether a missing file exists is the right thing to do.
        if root.join(&path).exists() || checks_existence(literal.syntax()) {
            continue;
        }
        findings.push(Finding {
            offset: start(literal.syntax()),
            message: format!("`{text}` does not exist: fix the path"),
        });
    }
}

/// The string and its path below `res://`, if the path is written in full.
pub(super) fn full_path(literal: &Literal) -> Option<(String, String)> {
    let LiteralValue::String(text) = literal.value()? else {
        return None;
    };
    let path = text.strip_prefix("res://")?.to_string();
    // A piece of a path or a template cannot be checked.
    let composed = literal
        .syntax()
        .parent()
        .and_then(BinaryExpr::cast)
        .and_then(|b| b.op())
        .is_some_and(|op| matches!(op, BinaryOp::Add | BinaryOp::Modulo));
    let full = !composed && !path.contains(['%', '{']) && Path::new(&path).extension().is_some();
    full.then_some((text, path))
}

fn checks_existence(node: &SyntaxNode) -> bool {
    call_with_argument(node).is_some_and(|c| match called_name(&c).as_deref() {
        Some("file_exists" | "dir_exists" | "dir_exists_absolute") => true,
        Some("exists") => receiver_code(&c).as_deref() == Some("ResourceLoader"),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "const A := preload(\"res://absent.gd\")\n\nfunc f():\n\
                      \tvar b = load(\"res://src/absent.png\")\n\tother.exists(\"res://absent.png\")\n";
        assert_eq!(findings(&RULE, source), [1, 4, 5]);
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
                      \tResourceLoader.exists(\"res://absent.png\")\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
    }
}

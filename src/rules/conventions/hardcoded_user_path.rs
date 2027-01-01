//! A hardcoded `user://` path bypasses the `user-root` setting, so a test run would touch the
//! player's saved files.

use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Literal};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, called_name, receiver_code, start};
use crate::project::{Declaration, Kind};
use crate::rules::conventions::call_with_argument;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "hardcoded-user-path",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let Some(root) = &cx.project.settings.user_root else {
        return;
    };
    // The script that defines the root has to spell it out.
    let owner = root.split('.').next().unwrap_or_default();
    let is_owner = |d: &Declaration| d.kind == Kind::Class && d.name == owner;
    if cx.declarations().iter().any(is_owner) {
        return;
    }
    for literal in cx.nodes::<Literal>(SyntaxKind::LITERAL) {
        let Some(LiteralValue::String(text)) = literal.value() else {
            continue;
        };
        if text.starts_with("user://") && is_used_as_path(literal.syntax(), &text) {
            findings.push(Finding {
                offset: start(literal.syntax()),
                message: format!("hardcoded `user://`: start from `{root}`"),
            });
        }
    }
}

fn is_used_as_path(node: &SyntaxNode, text: &str) -> bool {
    use BinaryOp::{Add, Equal, In, Modulo, NotEqual, NotIn};
    let operator = node
        .parent()
        .and_then(BinaryExpr::cast)
        .and_then(|b| b.op());
    let call = call_with_argument(node);
    let name = call.as_ref().and_then(called_name).unwrap_or_default();
    // Comparing with the root or logging it writes nothing.
    if matches!(operator, Some(Equal | NotEqual | In | NotIn))
        || name == "begins_with"
        || name == "trim_prefix"
        || name.starts_with("print")
        || matches!(name.as_str(), "push_error" | "push_warning")
    {
        return false;
    }
    text != "user://"
        || matches!(operator, Some(Add | Modulo))
        || name.starts_with("save")
        || call
            .and_then(|c| receiver_code(&c))
            .is_some_and(|r| r == "FileAccess" || r == "DirAccess")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let source = "const C := \"user://settings.cfg\"\n\nfunc f():\n\
                      \tvar a = \"user://\" + name\n\tvar b = DirAccess.open(\"user://\")\n\
                      \timage.save_png(\"user://a.png\")\n\tvar c = \"user://p%d\" % n\n";
        assert_eq!(findings(&RULE, source), [1, 4, 5, 6, 7]);
        let source = "func f():\n\tl.push_back(\"user://a.sav\")\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tif SaveData.root() != \"user://\":\n\t\tpass\n\
                      \tvar a = c.begins_with(\"user://tests/\")\n\tprint(\"user://x\")\n\
                      \timage.save_png(env)\n\tvar b = SaveData.root() + \"a.cfg\"\n\
                      \tvar e = path.trim_prefix(\"user://tests/\")\n\
                      \tvar g = \"user://a.sav\" not in saves\n\
                      \tvar d = ProjectSettings.globalize_path(\"user://\")\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
        let definition =
            "class_name SaveData\nstatic func root() -> String:\n\treturn \"user://tests/\"\n";
        assert_eq!(project_findings(&RULE, &[("save_data.gd", definition)]), []);
    }
}

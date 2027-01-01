//! A resource from `user://` may carry a script, which runs on load.

use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};

use super::report;
use crate::context::{
    Context, called_name, receiver_code, string_content, string_value, strip_parens,
};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "load-user-resource",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["load", "load_threaded_request"]) {
        let loads = called_name(&call).as_deref() != Some("load")
            || matches!(call.callee(), Some(Expr::Name(_)))
            || receiver_code(&call).as_deref() == Some("ResourceLoader");
        if loads && call.arguments().next().is_some_and(|a| is_user_path(cx, a)) {
            report(
                findings,
                call.syntax(),
                "a resource from `user://` can run a script: read JSON or use `bytes_to_var`",
            );
        }
    }
}

/// A path starting with `user://`: literal, concatenated, formatted or a constant of this file.
fn is_user_path(cx: &Context, e: Expr) -> bool {
    if let Some(t) = string_value(e.clone()) {
        return t.starts_with("user://");
    }
    match strip_parens(e) {
        Expr::Binary(b) => leftmost(&b).is_some_and(|l| is_user_path(cx, l)),
        Expr::Name(n) => n.name().is_some_and(|n| {
            cx.project
                .script(cx.file)
                .into_iter()
                .flat_map(|f| &f.constants)
                .any(|(name, v)| {
                    name == n.text() && string_content(v).is_some_and(|v| v.starts_with("user://"))
                })
        }),
        _ => false,
    }
}

fn leftmost(b: &BinaryExpr) -> Option<Expr> {
    matches!(b.op(), Some(BinaryOp::Add | BinaryOp::Modulo)).then(|| b.lhs())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            "func f():\n\tvar a = load(\"user://a.tres\")\n",
            "func f():\n\tvar a = ResourceLoader.load(\"user://%s.res\" % n)\n",
            "func f():\n\tResourceLoader.load_threaded_request(\"user://a.tres\")\n",
            "const D := \"user://mods/\"\nfunc f():\n\tvar a = load(D + \"a.tres\")\n",
            "const D := 'user://mods/'\nfunc f():\n\tvar a = load(D + 'a.tres')\n",
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f():\n\tvar a = load(\"res://a.tres\")\n",
            "func f():\n\tvar a = load(path)\n",
            "func f():\n\tvar a = FileAccess.open(\"user://a\", 1)\n",
            "func f():\n\tvar a = json.load(\"user://a.json\")\n",
            "const D := \"res://\"\nfunc f():\n\tvar a = load(D + \"a.tres\")\n",
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

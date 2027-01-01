//! A method that changes nothing, called alone on its line, loses its result.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, ExprStmt};

use crate::context::{Context, declaration_of, declared_type};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "ignored-result",
    skip_tests: false,
    check,
};

// Only names the engine never gives to a method that mutates its object.
const PURE: &[&str] = &[
    "strip_edges",
    "lstrip",
    "rstrip",
    "trim_prefix",
    "trim_suffix",
    "replace",
    "to_upper",
    "to_lower",
    "capitalize",
    "substr",
    "split",
    "pad_zeros",
    "pad_decimals",
    "duplicate",
    "slice",
    "filter",
    "snapped",
    "lerp",
    "normalized",
    "rounded",
    "darkened",
    "lightened",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for statement in cx.nodes::<ExprStmt>(SyntaxKind::EXPR_STMT) {
        let Some(Expr::Call(call)) = statement.expr() else {
            continue;
        };
        let Some(Expr::Attribute(method)) = call.callee() else {
            continue;
        };
        let Some(name) = method.name() else { continue };
        let name = name.text();
        if PURE.contains(&name)
            && !cx.project.declares_function(name)
            && !may_be_javascript(cx, method.base())
        {
            report(
                findings,
                call.syntax(),
                format!(
                    "`{name}()` changes nothing: store its result in a variable or delete the line"
                ),
            );
        }
    }
}

/// `window.location.replace(url)`: in a file that talks to JavaScript, an object of unknown type
/// may be a `JavaScriptObject`, whose `replace` does change things.
fn may_be_javascript(cx: &Context, mut receiver: Option<Expr>) -> bool {
    if !cx.writes("JavaScriptBridge") && !cx.writes("JavaScriptObject") {
        return false;
    }
    while let Some(e) = receiver {
        receiver = match e {
            Expr::Attribute(a) => a.base(),
            Expr::Call(c) => c.callee(),
            Expr::Subscript(s) => s.base(),
            Expr::Name(n) => {
                let Some(name) = n.name() else { return false };
                return declaration_of(n.syntax(), name.text(), false)
                    .and_then(|d| declared_type(&d))
                    .is_none_or(|t| t.text().trim() == "JavaScriptObject");
            }
            _ => return false,
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        let source = "func f():\n\ts.strip_edges()\n\ta.b.duplicate()\n\tl.filter(g)\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
        // `s = s.split(",")` does not compile: the result has another type.
        let message = &messages(&RULE, "func f(s: String):\n\ts.split(\",\")\n")[0];
        assert!(message.contains("in a variable"), "{message}");
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\ts = s.strip_edges()\n\tl.erase(x)\n\tl.reverse()\n\
                      \treplace(a)\n\tg(s.to_upper())\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn stays_quiet_on_project_homonym() {
        let files = [
            ("a.gd", "func replace(x):\n\tpass\n"),
            ("b.gd", "func f():\n\tmap.replace(x)\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }

    #[test]
    fn stays_quiet_on_javascript_objects() {
        for source in [
            "var w = JavaScriptBridge.get_interface(\"window\")\nfunc f():\n\tw.location.replace(\"x\")\n",
            "func f(w: JavaScriptObject):\n\tw.replace(\"x\")\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
        let source =
            "var j = JavaScriptBridge\nfunc f(name: String):\n\tname.replace(\"a\", \"b\")\n";
        assert_eq!(findings(&RULE, source), [3]);
    }

    #[test]
    fn reads_the_declaration_in_scope() {
        let source = "var j = JavaScriptBridge\nfunc c(s: String):\n\tpass\n\
                      func a(s: JavaScriptObject):\n\ts.replace(\"a\", \"b\")\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

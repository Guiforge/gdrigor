//! `k in d.keys()` builds an array for nothing: `k in d` looks up the dictionary.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};

use crate::context::{Context, is_inferred, strip_parens};
use crate::rules::{Finding, Rule, keep, report_fix};

pub const RULE: Rule = Rule {
    name: "in-keys",
    skip_tests: false,
    check,
};

// `for ... in d.keys()` is left alone: the copy lets the loop modify `d`.
fn check(cx: &Context, findings: &mut Vec<Finding>) {
    if cx.project.declares_function("keys") {
        return;
    }
    for test in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        if !matches!(test.op(), Some(BinaryOp::In | BinaryOp::NotIn)) {
            continue;
        }
        let Some(Expr::Call(call)) = test.rhs().map(strip_parens) else {
            continue;
        };
        let Some(Expr::Attribute(method)) = call.callee() else {
            continue;
        };
        if method.name().is_some_and(|n| n.text() == "keys") && call.arguments().next().is_none() {
            // `var a := k in d.keys()` loads with an untyped `d`, `var a := k in d` does not.
            let fix = match (test.rhs(), method.base()) {
                (Some(rhs), Some(base)) if !is_inferred(test.syntax()) => {
                    keep(rhs.syntax(), base.syntax(), "", "")
                }
                _ => Vec::new(),
            };
            report_fix(
                findings,
                test.syntax(),
                "`in d.keys()` builds an array: write `in d`",
                fix,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = k in d.keys()\n\tvar _b = k not in m.d.keys()\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = k in d\n\tvar _b = k in d.values()\n\
                      \tfor k: String in d.keys():\n\t\tpass\n";
        assert_eq!(findings(&RULE, source), []);
        // A project class with its own `keys()` may not accept `in`.
        let files = [
            ("a.gd", "func keys():\n\treturn l\n"),
            ("b.gd", "func f():\n\tvar _a = k in o.keys()\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

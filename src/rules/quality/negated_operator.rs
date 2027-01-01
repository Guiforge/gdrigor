//! `not x in y` reads as `(not x) in y`: `x not in y` and `x is not T` say what happens.

use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr, UnaryExpr, UnaryOp};
use gdsyntax::{SyntaxElement, SyntaxKind, SyntaxNode};

use crate::context::{Context, start, strip_parens};
use crate::rules::{Edit, Finding, Rule, report_fix};

pub const RULE: Rule = Rule {
    name: "negated-operator",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for negation in cx.nodes::<UnaryExpr>(SyntaxKind::UNARY_EXPR) {
        if negation.op() != Some(UnaryOp::Not) || !is_loose(negation.syntax()) {
            continue;
        }
        let Some(operand) = negation.operand() else {
            continue;
        };
        let (instead, insertion) = match strip_parens(operand.clone()) {
            Expr::Binary(b) if b.op() == Some(BinaryOp::In) => (
                "x not in y",
                b.operator().map(|t| (t.text_range().start(), "not ")),
            ),
            // `a + b is T` may not group as it seems: only a simple left side.
            Expr::TypeTest(t)
                if !t.is_negated()
                    // `is not` came with Godot 4.3.
                    && !cx.project.is_before_4(3)
                    && !matches!(
                        t.operand(),
                        Some(Expr::Binary(_) | Expr::Unary(_) | Expr::Cast(_))
                    ) =>
            {
                let is = t
                    .syntax()
                    .children_with_tokens()
                    .filter_map(SyntaxElement::into_token)
                    .find(|token| token.kind() == SyntaxKind::IS_KW);
                ("x is not T", is.map(|t| (t.text_range().end(), " not")))
            }
            _ => continue,
        };
        let from = start(negation.syntax());
        // `and!x` would become `andx`.
        let is_glued = cx
            .tree
            .source()
            .get(..from)
            .and_then(|before| before.chars().next_back())
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let fix = match insertion {
            Some((at, text)) if !is_glued => {
                let at = at.into();
                vec![
                    Edit::new(from..start(operand.syntax()), ""),
                    Edit::new(at..at, text),
                ]
            }
            _ => Vec::new(),
        };
        report_fix(
            findings,
            negation.syntax(),
            format!("negated test: write `{instead}` instead"),
            fix,
        );
    }
}

/// Nothing around binds tighter than `not`: in `a == not b in c`, removing it would regroup.
fn is_loose(node: &SyntaxNode) -> bool {
    use SyntaxKind::{AWAIT_EXPR, BINARY_EXPR, CAST, TYPE_TEST, UNARY_EXPR};
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        BINARY_EXPR => BinaryExpr::cast(parent)
            .is_some_and(|b| matches!(b.op(), Some(BinaryOp::And | BinaryOp::Or))),
        UNARY_EXPR => UnaryExpr::cast(parent).is_some_and(|u| u.op() == Some(UnaryOp::Not)),
        CAST | TYPE_TEST | AWAIT_EXPR => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for test in [
            "not x in y",
            "!x in y",
            "not (x in y)",
            "a and not x in y",
            "not x is Node",
            "not (x.z is Node)",
        ] {
            let source = format!("func f(a, x, y):\n\treturn {test}\n");
            assert_eq!(findings(&RULE, &source), [2], "{test}");
        }
    }

    /// `is not` came with Godot 4.3.
    #[test]
    fn stays_quiet_on_is_before_4_3() {
        let old = "config/features=PackedStringArray(\"4.2\")\n";
        let source = "func f(x, y):\n\tvar _a = not x is Node\n\tvar _b = not x in y\n";
        let files = [("a.gd", source), ("project.godot", old)];
        let found = crate::testing::project_findings(&RULE, &files);
        assert_eq!(found, [("a.gd".to_string(), 3)]);
    }

    #[test]
    fn stays_quiet() {
        for test in [
            "x not in y",
            "x is not Node",
            "not x",
            "(not x) in y",
            "not (x in y and a)",
            "not x is Node == a",
            "a == not x in y",
            "not a + x is int",
        ] {
            let source = format!("func f(a, x, y):\n\treturn {test}\n");
            assert_eq!(findings(&RULE, &source), [], "{test}");
        }
    }
}

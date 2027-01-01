//! `x == 1 or 2` is `(x == 1) or 2`, always true. `name or "anon"` is a `bool`, not a name.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr, UnaryOp};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, literal, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "or-literal",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for binary in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        let message = match binary.op() {
            Some(BinaryOp::Or) => {
                "`or` gives `true` or `false`, never one of its values: compare each one, as in \
                 `x in [1, 2]`, or write `a if a else b` for a default"
            }
            Some(BinaryOp::And) => {
                "`and` gives `true` or `false`, never one of its values: compare this value with \
                 something"
            }
            _ => continue,
        };
        if [binary.lhs(), binary.rhs()]
            .into_iter()
            .flatten()
            .any(is_written_value)
        {
            report(findings, binary.syntax(), message);
        }
    }
}

/// A number or a text. `true`, `false` and `null` are switches that people write on purpose.
fn is_written_value(e: Expr) -> bool {
    let e = match strip_parens(e) {
        Expr::Unary(u) if u.op() == Some(UnaryOp::Negate) => {
            let Some(operand) = u.operand() else {
                return false;
            };
            operand
        }
        e => e,
    };
    !matches!(
        literal(e),
        None | Some(LiteralValue::Bool(_) | LiteralValue::Null)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for condition in [
            "x == 1 or 2",
            "x == \"a\" or \"b\"",
            "x == -1 or -2",
            "\"a\" || x",
            "name or \"anon\"",
            "x != 1 and (2)",
        ] {
            let source = format!("func f(x, name):\n\treturn {condition}\n");
            assert_eq!(findings(&RULE, &source), [2], "{condition}");
        }
    }

    #[test]
    fn stays_quiet() {
        for condition in [
            "x == 1 or x == 2",
            "x or true",
            "x and false",
            "x or null",
            "x or A",
            "x in [1, 2] or y",
            "x & 1 or y",
            "x | 2",
        ] {
            let source = format!("func f(x, y):\n\treturn {condition}\n");
            assert_eq!(findings(&RULE, &source), [], "{condition}");
        }
    }
}

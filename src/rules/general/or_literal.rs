//! `x == 1 or 2` is `(x == 1) or 2`, always true. `name or "anon"` is a `bool`, not a name.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr, UnaryOp};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, literal, start, string_value, strip_parens};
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
        let values: Vec<Expr> = [binary.lhs(), binary.rhs()]
            .into_iter()
            .flatten()
            .filter(|side| is_written_value(side.clone()))
            .collect();
        // `a or 2 or 3` starts twice at the same place: one alert is enough.
        let is_new = findings
            .last()
            .is_none_or(|last| last.offset != start(binary.syntax()));
        // `assert(ok and "why")` shows the text where it fails.
        let is_message = binary.op() == Some(BinaryOp::And)
            && values.iter().any(|v| string_value(v.clone()).is_some())
            && binary
                .syntax()
                .ancestors()
                .any(|a| a.kind() == SyntaxKind::ASSERT_STMT);
        if !values.is_empty() && is_new && !is_message {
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
    fn one_alert_for_one_place() {
        let source = "func f(a):\n\treturn a or 2.5 or &\"b\"\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    /// The text of an `assert`, written where Godot shows it.
    #[test]
    fn stays_quiet_on_assert_messages() {
        let source = "func f(ok):\n\tassert(ok and \"msg\")\n\tassert(false and \"unreachable\")\n";
        assert_eq!(findings(&RULE, source), []);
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

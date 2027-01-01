//! `0.1` has no exact binary form: a computation that "equals" 0.1 often differs from it.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};

use crate::context::{Context, code, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "inexact-float-equality",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for comparison in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        if !matches!(comparison.op(), Some(BinaryOp::Equal | BinaryOp::NotEqual)) {
            continue;
        }
        let literal = [comparison.lhs(), comparison.rhs()]
            .into_iter()
            .flatten()
            .find_map(inexact);
        if let Some(literal) = literal {
            let not = if comparison.op() == Some(BinaryOp::NotEqual) {
                "not "
            } else {
                ""
            };
            report(
                findings,
                comparison.syntax(),
                format!(
                    "`{literal}` is inexact in binary: use `{not}is_equal_approx(x, {literal})`"
                ),
            );
        }
    }
}

/// The text of a float literal that binary cannot hold exactly.
fn inexact(e: Expr) -> Option<String> {
    let e = strip_parens(e);
    if !matches!(e, Expr::Literal(_) | Expr::Unary(_)) {
        return None;
    }
    let literal = code(e.syntax());
    let literal = literal.replace("- ", "-");
    let digits = literal
        .trim_start_matches('-')
        .replace('_', "")
        .to_lowercase();
    // `is_equal_approx` takes any two numbers this small for equal.
    if digits.parse().is_ok_and(|n: f64| n < 1e-5) {
        return None;
    }
    // Only a number starts with a digit or a dot. `0x1e` and `0b1` fail the base 10 parse below.
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let (mantissa, exponent) = digits.split_once('e').unwrap_or((&digits, "0"));
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    // `n / 10^d` is exact in binary if `5^d` divides `n`.
    let decimals = i64::try_from(fraction.len()).ok()? - exponent.parse::<i64>().ok()?;
    let decimals = u32::try_from(decimals).ok()?;
    let n: u128 = format!("{integer}{fraction}").parse().ok()?;
    let exact = n == 0
        || 5_u128
            .checked_pow(decimals)
            .is_some_and(|p| n.is_multiple_of(p));
    (!exact).then_some(literal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    #[test]
    fn reports() {
        for condition in [
            "x == 1.1",
            "x != -0.3",
            "(0.1) == x",
            "x == 1e-1",
            "x == .2",
        ] {
            let source = format!("func f(x):\n\tif {condition}:\n\t\tpass\n");
            assert_eq!(findings(&RULE, &source), [2], "{source}");
        }
    }

    #[test]
    fn the_advice_keeps_the_meaning() {
        let source = "func f(x):\n\tif x != -0.3:\n\t\tpass\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("`not is_equal_approx(x, -0.3)`"));
    }

    #[test]
    fn stays_quiet() {
        for condition in [
            "x == 0.0",
            "x == 0.5",
            "x != -1.75",
            "x == 1.50",
            "x == 25e-2",
            "x == 1e3",
            // `is_equal_approx(0.0, 0.000001)` is true.
            "x == 0.000001",
            "x == 1",
            "x == 0x1e",
            "x == \"1.1\"",
            "x < 0.1",
        ] {
            let source = format!("func f(x):\n\tif {condition}:\n\t\tpass\n");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }
}

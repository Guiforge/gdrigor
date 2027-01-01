//! The spacings of a UI come from one list, the palette constant named by the `spacings` setting.

use gdsyntax::ast::{AstNode, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, start, strip_parens};
use crate::rules::conventions::{palette, string_value};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "off-scale-spacing",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let Some(scale) = scale(cx) else { return };
    for call in cx.calls(&["add_theme_constant_override"]) {
        let mut args = call.arguments();
        let (Some(name), Some(Expr::Literal(value))) = (args.next(), args.next()) else {
            continue;
        };
        let Some(LiteralValue::Int(n)) = value.value() else {
            continue;
        };
        // A negative spacing tightens two lines on purpose.
        if n > 0 && is_spacing(&name) && !scale.contains(&n) {
            findings.push(Finding {
                offset: start(value.syntax()),
                message: format!("spacing {n} is off the scale: pick one of `{scale:?}`"),
            });
        }
    }
}

fn scale(cx: &Context) -> Option<Vec<i64>> {
    let wanted = cx.project.settings.spacings.as_ref()?;
    let (_, value) = palette(cx)?
        .constants
        .iter()
        .find(|(name, _)| name == wanted)?;
    value
        .split(' ')
        .filter(|t| !matches!(*t, "[" | "]" | ","))
        .map(|t| t.parse().ok())
        .collect()
}

/// `"separation"`, `"margin_top"`, and also `"margin_" + side`.
fn is_spacing(name: &Expr) -> bool {
    match strip_parens(name.clone()) {
        Expr::Literal(l) => string_value(&l).is_some_and(|s| {
            matches!(s.as_str(), "separation" | "h_separation" | "v_separation")
                || s.starts_with("margin_")
        }),
        Expr::Binary(b) => matches!(
            b.lhs(),
            Some(Expr::Literal(l)) if string_value(&l).is_some_and(|s| s.starts_with("margin_"))
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    const PALETTE: (&str, &str) = (
        "theme_colors.gd",
        "const SPACINGS: Array[int] = [0, 2, 4, 8, 12, 16, 24]\n",
    );

    fn source(calls: &[&str]) -> String {
        let body: String = calls
            .iter()
            .map(|a| format!("\tx.add_theme_constant_override({a})\n"))
            .collect();
        format!("func f():\n{body}")
    }

    fn count(calls: &[&str]) -> usize {
        project_findings(&RULE, &[PALETTE, ("a.gd", &source(calls))]).len()
    }

    #[test]
    fn reports() {
        let off_scale = [
            "\"margin_top\", 5",
            "\"separation\", 9",
            "\"h_separation\", 26",
            "\"margin_\" + side, 10",
        ];
        assert_eq!(count(&off_scale), off_scale.len());
    }

    #[test]
    fn stays_quiet() {
        let fine = [
            "\"separation\", 8",
            "\"separation\", 0",
            "\"separation\", -3",
            "\"margin_left\", margin",
            "\"outline_size\", 5",
        ];
        assert_eq!(count(&fine), 0);
        // Without a palette script there is no scale.
        let a = source(&["\"separation\", 9"]);
        assert_eq!(project_findings(&RULE, &[("a.gd", &a)]), []);
    }
}

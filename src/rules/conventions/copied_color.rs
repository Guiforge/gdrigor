//! A palette color is referred to by name (`Palette.TEXT`), not copied.

use gdsyntax::ast::{AstNode, Expr};

use crate::context::{Context, code, start};
use crate::rules::conventions::{class_or_path, palette};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "copied-color",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let Some(script) = palette(cx) else { return };
    if script.path == cx.file {
        return;
    }
    // Normalized once: a project can hold thousands of colors.
    let named: Vec<(&str, Vec<String>)> = script
        .constants
        .iter()
        .filter(|(_, value)| value.starts_with("Color "))
        .map(|(name, value)| (name.as_str(), normalize(value)))
        .collect();
    for call in cx.calls(&["Color"]) {
        if !matches!(call.callee(), Some(Expr::Name(_))) {
            continue;
        }
        let color = normalize(&code(call.syntax()));
        if let Some((name, _)) = named.iter().find(|(_, c)| same_color(c, &color)) {
            findings.push(Finding {
                offset: start(call.syntax()),
                message: format!(
                    "copied palette color: write `{}.{name}`",
                    class_or_path(script)
                ),
            });
        }
    }
}

/// Token by token, numbers by value: `1` and `1.0` give the same color.
#[expect(
    clippy::float_cmp,
    reason = "the same number written twice gives the same `f64`"
)]
fn same_color(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x == y || matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
        })
}

/// The tokens of a color, without a redundant alpha of 1, and with `"#16201F"` spelled `"16201f`.
fn normalize(color: &str) -> Vec<String> {
    let mut tokens: Vec<String> = color
        .split(' ')
        .map(|t| match t.strip_prefix('"') {
            Some(hex) => format!("\"{}", hex.trim_start_matches('#').to_lowercase()),
            None => t.to_string(),
        })
        .collect();
    let arguments = tokens.iter().filter(|t| *t == ",").count() + 1;
    let has_alpha =
        arguments == 4 || (arguments == 2 && tokens.get(2).is_some_and(|t| t.starts_with('"')));
    let n = tokens.len();
    if has_alpha
        && let [_, .., comma, alpha, _] = tokens.as_slice()
        && alpha.parse() == Ok(1.0_f64)
        && comma == ","
    {
        tokens.drain(n - 3..n - 1);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::project_findings;

    const PALETTE: (&str, &str) = (
        "theme_colors.gd",
        "const TEXT := Color(0.97, 0.93, 0.84)\nconst RED := Color(1.0, 0.58, 0.5)\n\
         const SLATE := Color(\"16201f\")\nconst COPY := Color(0.97, 0.93, 0.84)\n",
    );

    #[test]
    fn reports() {
        for (source, lines) in [
            (
                "func line(c := Color(0.97, 0.93, 0.84)):\n\tvar a = Color(1, 0.58, 0.50)\n\
                 \tvar b = Color(\"16201f\")\n",
                [1, 2, 3],
            ),
            (
                "func f():\n\tvar a = Color(0.97, 0.93, 0.84, 1.0)\n\
                 \tvar b = Color(\"#16201F\")\n\tvar c = Color(\"16201f\", 1)\n",
                [2, 3, 4],
            ),
        ] {
            let found = project_findings(&RULE, &[PALETTE, ("a.gd", source)]);
            assert_eq!(found, lines.map(|l| ("a.gd".to_string(), l)));
        }
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar a = Color(0.97, 0.93, 0.84, 0.5)\n\tvar b = Color(0.1, 0.2, 0.3)\n\
                      \tvar c = Palette.TEXT\n\tvar d = Color(x, 0.93, 0.84) # Color(0.97, 0.93, 0.84)\n";
        assert_eq!(project_findings(&RULE, &[PALETTE, ("a.gd", source)]), []);
        // Without a palette script there is nothing to copy.
        let source = "var a = Color(0.97, 0.93, 0.84)\n";
        assert_eq!(project_findings(&RULE, &[("a.gd", source)]), []);
    }
}

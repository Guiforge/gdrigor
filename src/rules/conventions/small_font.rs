//! No text smaller than the `min-font-size` setting.

use gdsyntax::ast::{AstNode, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, called_name, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "small-font",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let Some(min) = cx.project.settings.min_font_size else {
        return;
    };
    for call in cx.calls(&[
        "add_theme_font_size_override",
        "draw_string",
        "draw_string_outline",
    ]) {
        // Where each of these methods takes the font size.
        let index = if called_name(&call).as_deref() == Some("add_theme_font_size_override") {
            1
        } else {
            5
        };
        let Some(Expr::Literal(size)) = call.arguments().nth(index) else {
            continue;
        };
        if let Some(LiteralValue::Int(n)) = size.value()
            && n < min
        {
            findings.push(Finding {
                offset: start(size.syntax()),
                message: format!("{n} px text: use at least {min} px"),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tl.add_theme_font_size_override(\"font_size\", 12)\n\
                      \tdraw_string(p, v, t, 0, -1, 13)\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
    }

    #[test]
    fn stays_quiet() {
        // Functions of the project that take a size are not checked.
        let source = "func f():\n\tl.add_theme_font_size_override(\"font_size\", 14)\n\
                      \tl.add_theme_font_size_override(\"font_size\", size)\n\
                      \tdraw_string(p, v, t, 0, -1)\n\tvar a = Theming.label(T)\n\
                      \tvar b = sheet.button(\"a\", act)\n\tother(\"a\", 3)\n\
                      \tTheming.label(T, 12, c)\n\tbutton(\"a\", 13)\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
    }
}

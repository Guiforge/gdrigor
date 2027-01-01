//! `tr` looks its text up in the translations: a text with its values already in it is never there.

use gdsyntax::ast::{AstNode, BinaryOp, Expr};

use crate::context::{Context, constant_string, is_call_to, receiver, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "tr-formatted",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["tr", "atr"]) {
        let Some(text) = call.arguments().next().and_then(|a| template(cx, a)) else {
            continue;
        };
        if is_sentence(&text) && !cx.project.declares_function("tr") {
            report(
                findings,
                call.syntax(),
                "the values are already in the text, so no translation has it: translate first, \
                 as in `tr(text) % values` or `tr(text).format(values)`",
            );
        }
    }
}

/// The written text of `"..." % values` or `"...".format(values)`.
fn template(cx: &Context, e: Expr) -> Option<String> {
    match strip_parens(e) {
        Expr::Binary(b) if b.op() == Some(BinaryOp::Modulo) => constant_string(cx, b.lhs()?),
        Expr::Call(call) if is_call_to(&call, &["format"]) => constant_string(cx, receiver(&call)?),
        _ => None,
    }
}

/// A space and a letter of its own: `"ITEM_%s" % id` builds the key of a translation.
fn is_sentence(text: &str) -> bool {
    let mut inside = false;
    let mut placeholder = false;
    let own_letter = text.chars().any(|c| {
        match c {
            '{' => inside = true,
            '}' => inside = false,
            '%' => placeholder = !placeholder,
            c if placeholder && c.is_alphabetic() => placeholder = false,
            c if placeholder && (c.is_ascii_digit() || "-+.*".contains(c)) => {}
            c => {
                placeholder = false;
                return !inside && c.is_alphabetic();
            }
        }
        false
    });
    own_letter && text.trim().contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for call in [
            "tr(\"Score: %d\" % x)",
            "atr(\"%d coins\" % x)",
            "tr(\"Hello {name}\".format(x))",
            "self.tr(TEXT % x, \"menu\")",
        ] {
            let source = format!("const TEXT = \"Level %s\"\nfunc f(x):\n\t{call}\n");
            assert_eq!(findings(&RULE, &source), [3], "{call}");
        }
    }

    #[test]
    fn stays_quiet() {
        for call in [
            "tr(\"Score: %d\") % x",
            "tr(\"ITEM_%s\" % x)",
            "tr(\"ITEM_\" + x)",
            "tr(\"{kind}_NAME\".format(x))",
            "tr(\"%s / %s\" % x)",
            "tr(\"{a} {b}\".format(x))",
            "tr(\"%5.2f %%\" % x)",
            "tr(x % 2)",
            "tr(x)",
        ] {
            let source = format!("func f(x):\n\t{call}\n");
            assert_eq!(findings(&RULE, &source), [], "{call}");
        }
    }
}

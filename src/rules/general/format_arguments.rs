//! A format string given the wrong number of values shows up broken at runtime.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, BinaryExpr, BinaryOp, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, start, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "format-arguments",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for binary in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        if binary.op() != Some(BinaryOp::Modulo) {
            continue;
        }
        let Some(Expr::Literal(text)) = binary.lhs().map(strip_parens) else {
            continue;
        };
        let Some(LiteralValue::String(text)) = text.value() else {
            continue;
        };
        let message = match (placeholders(&text), binary.rhs().map(strip_parens)) {
            (None, _) => {
                "malformed placeholder, the text will show as is: double every `%` meant literally"
                    .to_string()
            }
            (Some(expected), Some(Expr::Array(values)))
                if expected != values.elements().count() =>
            {
                format!(
                    "the string expects {expected} value(s) but the array has {}: make the `%` and the array match",
                    values.elements().count()
                )
            }
            _ => continue,
        };
        findings.push(Finding {
            offset: start(binary.syntax()),
            message,
        });
    }
}

/// How many values the string asks for; `None` if a placeholder is malformed.
fn placeholders(text: &str) -> Option<usize> {
    let mut count = 0;
    let mut chars_left = text.chars();
    while let Some(c) = chars_left.next() {
        if c != '%' {
            continue;
        }
        loop {
            match chars_left.next()? {
                // `%*d` also takes its width from the array.
                '*' => count += 1,
                // What Godot 4.8 accepts: no space, no `#`, `i`, `u` or `e`.
                '+' | '-' | '.' | '0'..='9' => {}
                '%' => break,
                's' | 'c' | 'd' | 'o' | 'x' | 'X' | 'f' | 'v' => {
                    count += 1;
                    break;
                }
                _ => return None,
            }
        }
    }
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    fn lines(expressions: &[&str]) -> usize {
        let body: String = expressions
            .iter()
            .map(|e| format!("\tvar _a = {e}\n"))
            .collect();
        findings(&RULE, &format!("func f():\n{body}")).len()
    }

    #[test]
    fn reports() {
        let faulty = [
            r#""%s %d" % [a]"#,
            r#""%s" % [a, b]"#,
            r#""100 %%" % [a]"#,
            r#""%*d" % [a]"#,
            r#""nothing" % [a]"#,
            r#"("%5.1f and %-3s") % [a]"#,
            r#""+20 % naïve %s" % [a]"#,
            r#""+20 % damage %s" % [a, a]"#,
            r#""%q" % [a, b]"#,
            r#""%i" % [a]"#,
            r#""%u" % [a]"#,
            r#""100 %" % [a]"#,
            r#""100 %" % a"#,
        ];
        assert_eq!(lines(&faulty), faulty.len());
    }

    #[test]
    fn stays_quiet() {
        let clean = [
            r#""%s %d" % [a, b]"#,
            r#""%d %% %s" % [a, b]"#,
            r#""%*d" % [4, a]"#,
            r#""%05.2f %+d" % [a, b]"#,
            r#""%s %s" % a"#,
            r#""%s %s" % values"#,
            r#"text % [a]"#,
            r#"("%s" + "%s") % [a, b]"#,
            "7 % 2",
            r#""%c %v %x %X %o %-s %.s %5%" % [a, b, c, d, e, f, g]"#,
        ];
        assert_eq!(lines(&clean), 0);
    }
}

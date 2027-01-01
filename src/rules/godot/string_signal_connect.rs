//! A signal named by a string hides a typo until run time.

use gdsyntax::ast::{AstNode, Expr};

use super::report;
use crate::context::{Context, called_name, receiver, string_value};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "string-signal-connect",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["emit_signal", "connect", "disconnect", "is_connected"]) {
        let mut arguments = call.arguments();
        let Some(signal) = arguments.next().and_then(string_value) else {
            continue;
        };
        let Some(name) = called_name(&call) else {
            continue;
        };
        let verb = match name.as_str() {
            "emit_signal" => "emit",
            // `connect("host", 80)` is not a signal: the second argument of one is a `Callable`.
            method
                if arguments
                    .next()
                    .is_some_and(|a| !matches!(a, Expr::Literal(_))) =>
            {
                method
            }
            _ => continue,
        };
        let owner = receiver(&call)
            .map(|r| format!("{}.", r.syntax().text().to_string().trim()))
            .unwrap_or_default();
        report(
            findings,
            call.syntax(),
            format!(
                "signal named by a string: write `{owner}{signal}.{verb}(...)`, which Godot checks"
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            r#"func f():
	emit_signal("done", 1)
"#,
            r#"func f():
	b.connect("pressed", g)
"#,
            r#"func f():
	b.disconnect(&"pressed", g)
"#,
            r#"func f():
	if b.is_connected("pressed", g):
		pass
"#,
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	done.emit()
"#,
            r#"func f():
	done.connect(g)
"#,
            r#"func f():
	emit_signal(title)
"#,
            r#"func f():
	base.connect("host", 80)
"#,
            r#"func f():
	o.call("refresh")
"#,
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }

    #[test]
    fn suggests_the_typed_form() {
        let source = "func f():\n\tb.connect(\"pressed\", g)\n";
        let (diagnostics, _) = crate::testing::run(&[&RULE], &[("a.gd", source)], "".as_ref());
        assert!(
            diagnostics[0].message.contains("`b.pressed.connect(...)`"),
            "{}",
            diagnostics[0].message
        );
    }
}

//! A signal named by a string hides a typo until run time.

use gdsyntax::ast::{AstNode, Expr};

use crate::context::{Context, called_name, receiver, string_value};
use crate::rules::{Finding, Rule, report};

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
        // Only a string can name a signal made while the game runs.
        let mut scripts = cx.project.scripts.iter();
        if scripts.any(|s| s.user_signals.contains(&signal)) {
            continue;
        }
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
    use crate::testing::{findings, messages, project_findings};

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
            assert_eq!(findings(&RULE, source), [2], "{source}");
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
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn signals_made_while_running() {
        let source = "func f(o):\n\to.connect(\"made\", g)\n\to.emit_signal(\"other\")\n";
        let made = "func g(o):\n\to.add_user_signal(\"made\")\n\to.add_user_signal(name)\n";
        let found = project_findings(&RULE, &[("a.gd", source), ("b.gd", made)]);
        assert_eq!(found, [("a.gd".to_string(), 3)]);
    }

    #[test]
    fn suggests_the_typed_form() {
        let source = "func f():\n\tb.connect(\"pressed\", g)\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("`b.pressed.connect(...)`"), "{message}");
    }
}

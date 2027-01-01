//! `connect("pressed", self, "_on_pressed")` is Godot 3: in Godot 4 the line is an error and the
//! signal is not connected.
//!
//! Only with `self` as the target and a method name in quotes after it: other classes have a
//! `connect` too, and Godot 4 takes neither there.

use gdsyntax::ast::{AstNode, CallExpr, Expr};

use crate::context::{Context, called_name, receiver, string_value, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "godot3-connect",
    skip_tests: false,
    check,
};

const METHODS: &[&str] = &["connect", "disconnect", "is_connected"];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(METHODS) {
        let Some((signal, method)) = old_form(cx, &call) else {
            continue;
        };
        let owner = receiver(&call)
            .map(|r| format!("{}.", r.syntax().text().to_string().trim()))
            .unwrap_or_default();
        // `x.pressed.connect("pressed", self, "f")`, half converted: the signal is already there.
        let written = format!("{signal}.");
        let signal = if owner == written || owner.ends_with(&format!(".{written}")) {
            String::new()
        } else {
            written
        };
        let Some(name) = called_name(&call) else {
            continue;
        };
        // Without this, following the advice would drop the binds.
        let binds = if call.arguments().count() > 3 {
            format!(", with the binds in `{method}.bind(...)`")
        } else {
            String::new()
        };
        report(
            findings,
            call.syntax(),
            format!(
                "`{name}` as in Godot 3, which fails in Godot 4: write \
                 `{owner}{signal}{name}({method})`{binds}"
            ),
        );
    }
}

/// The signal and the method of a call written for Godot 3.
pub(super) fn old_form(cx: &Context, call: &CallExpr) -> Option<(String, String)> {
    let name = called_name(call)?;
    let mut arguments = call.arguments();
    let signal = arguments.next().and_then(string_value)?;
    let target = strip_parens(arguments.next()?);
    let method = arguments.next().and_then(string_value)?;
    // `connect` also takes an array of binds and flags.
    let most = if name == "connect" { 2 } else { 0 };
    let old = METHODS.contains(&name.as_str())
        && matches!(target, Expr::SelfExpr(_))
        && is_identifier(&signal)
        && is_identifier(&method)
        && arguments.count() <= most
        && !cx.project.declares_function(&name)
        // A project still in Godot 3.
        && !cx.project.godot_file.lines().any(|l| l.trim() == "config_version=4");
    old.then_some((signal, method))
}

fn is_identifier(text: &str) -> bool {
    !text.starts_with(|c: char| c.is_ascii_digit())
        && !text.is_empty()
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        for line in [
            "b.connect(\"pressed\", self, \"_on_pressed\")",
            "b.connect('pressed', self, '_on_pressed', [1, 2])",
            "b.connect(&\"pressed\", self, \"_on_pressed\", [], CONNECT_ONESHOT)",
            "connect(\"ready\", self, \"_on_ready\")",
            "b.disconnect(\"pressed\", self, \"_on_pressed\")",
            "if b.is_connected(\"pressed\", (self), \"_on_pressed\"):\n\t\tpass",
        ] {
            let source = format!("func f(b):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source), [2], "{line}");
        }
        let source = "func f(b):\n\tb.connect(\"pressed\", self, \"_go\")\n";
        assert!(messages(&RULE, source)[0].ends_with("`b.pressed.connect(_go)`"));
        let source = "func f(b):\n\tb.pressed.connect(\"pressed\", self, \"_go\")\n";
        assert!(messages(&RULE, source)[0].ends_with("`b.pressed.connect(_go)`"));
        let source = "func f(b):\n\tb.connect(\"pressed\", self, \"_go\", [1])\n";
        assert!(messages(&RULE, source)[0].ends_with("`_go.bind(...)`"));
    }

    #[test]
    fn stays_quiet() {
        for line in [
            "b.connect(\"pressed\", _on_pressed)",
            "b.connect(\"pressed\", self._on_pressed, CONNECT_ONE_SHOT)",
            "b.pressed.connect(_on_pressed)",
            // A server, a database, a class of an extension.
            "db.connect(\"localhost\", \"user\", \"password\")",
            "db.connect(\"localhost\", 80, \"name\")",
            "bus.connect(\"pressed\", other, \"_on_pressed\")",
            "db.connect(\"127.0.0.1\", self, \"x\")",
            "bus.connect(\"pressed\", self, \"not a method\")",
            "bus.connect(name, self, \"_on_pressed\")",
            "b.disconnect(\"pressed\", self, \"_on_pressed\", 1)",
        ] {
            let source = format!("func f(b, db, bus, other, name):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source), [], "{line}");
        }
        let old = "func f(b):\n\tb.connect(\"pressed\", self, \"_go\")\n";
        // The project has its own `connect`.
        let own = "func connect(a, b, c):\n\tpass\n";
        assert_eq!(project_findings(&RULE, &[("a.gd", old), ("b.gd", own)]), []);
        let godot_3 = ("project.godot", "config_version=4\n");
        assert_eq!(project_findings(&RULE, &[("a.gd", old), godot_3]), []);
    }
}

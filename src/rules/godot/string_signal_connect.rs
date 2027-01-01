//! A signal named by a string hides a typo until run time.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, Param, Var};

use crate::context::{Context, called_name, code, receiver, string_value};
use crate::project::{Declaration, Kind};
use crate::rules::godot::godot3_connect;
use crate::rules::{Finding, Rule, engine, report};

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
        // `godot3-connect` says more about this line.
        if godot3_connect::old_form(cx, &call).is_some() {
            continue;
        }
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
        if !is_declared(cx, receiver(&call), &signal) {
            continue;
        }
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

/// On `self`, Godot checks the signal. On another object, only if its type has it.
fn is_declared(cx: &Context, object: Option<Expr>, signal: &str) -> bool {
    let name = match object {
        None | Some(Expr::SelfExpr(_)) => return true,
        Some(Expr::Name(n)) => n.name(),
        _ => return false,
    };
    let Some(name) = name else { return false };
    let typed = cx.tree.root().descendants().find_map(|node| {
        let (found, written, value) = match node.kind() {
            SyntaxKind::VAR => {
                let v = Var::cast(node)?;
                (v.name(), v.declared_type(), v.initializer())
            }
            SyntaxKind::PARAM => {
                let p = Param::cast(node)?;
                (p.name(), p.declared_type(), p.default_value())
            }
            _ => return None,
        };
        if found?.text() != name.text() {
            return None;
        }
        // `var t := Timer.new()`.
        let made = || {
            let value = code(value?.syntax());
            Some(value.strip_suffix(" . new ( )")?.to_string())
        };
        written.map(|t| t.text().trim().to_string()).or_else(made)
    });
    let class = typed.unwrap_or_else(|| name.text().to_string());
    let mut scripts = cx.project.scripts.iter();
    match scripts.find(|s| s.class_name.as_deref() == Some(class.as_str())) {
        Some(script) => {
            let (chain, base) = engine::lineage(cx.project, script);
            let declares = |d: &Declaration| d.kind == Kind::Signal && d.name == signal;
            chain.iter().any(|s| s.declarations.iter().any(declares))
                || base.is_some_and(|b| engine::has_member(b, signal))
        }
        None => engine::has_member(&class, signal),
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
            r#"func f(b: Button):
	b.connect("pressed", g)
"#,
            r#"func f(b: Button):
	b.disconnect(&"pressed", g)
"#,
            r#"func f(b: Button):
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
            r#"func f(b: Button):
	b.connect("pressed", self, "_on_pressed")
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn signals_made_while_running() {
        let source = "func f(o):\n\to.connect(\"made\", g)\n\temit_signal(\"other\")\n";
        let made = "func g(o):\n\to.add_user_signal(\"made\")\n\to.add_user_signal(name)\n";
        let found = project_findings(&RULE, &[("a.gd", source), ("b.gd", made)]);
        assert_eq!(found, [("a.gd".to_string(), 3)]);
    }

    #[test]
    fn suggests_the_typed_form() {
        let source = "func f(b: Button):\n\tb.connect(\"pressed\", g)\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("`b.pressed.connect(...)`"), "{message}");
    }

    #[test]
    fn stays_quiet_when_nothing_shows_the_signal() {
        for source in [
            "func f(a):\n\ta.connect(\"done\", f)\n",
            "func f(a: Node):\n\ta.connect(\"pressed\", f)\n",
            "func f():\n\t$B.emit_signal(\"done\")\n",
            "class_name A\nfunc f(a: A):\n\ta.connect(\"gone\", f)\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn reports_a_signal_that_the_type_declares() {
        for source in [
            "func f(a: Button):\n\ta.connect(\"pressed\", f)\n",
            "func f(a: Button):\n\ta.connect(\"tree_exited\", f)\n",
            "class_name A\nsignal done\nfunc f(a: A):\n\ta.emit_signal(\"done\")\n",
            "func f():\n\tvar t := Timer.new()\n\tt.connect(\"timeout\", f)\n",
            "func f():\n\tself.connect(\"pressed\", f)\n",
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet_when_the_name_is_not_a_signal_of_the_class() {
        let source = "class_name A\nsignal other\nvar done := 1\nfunc f(a: A):\n\
                      \ta.connect(\"done\", f)\n\ta.connect(\"gone\", f)\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

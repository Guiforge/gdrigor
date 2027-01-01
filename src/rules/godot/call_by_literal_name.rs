//! Nothing checks a method name written as text: a typo only shows while playing.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Expr, Param, Type, Var};

use crate::context::{
    Context, OBJECT_METHODS, called_name, code, enclosing_named_function, is_call_to, is_local,
    receiver, receiver_code, string_value, strip_parens,
};
use crate::project::Kind;
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "call-by-literal-name",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["call", "call_deferred", "callv", "has_method"]) {
        let name = call.arguments().next().and_then(string_value);
        let (Some(method), Some(name)) = (called_name(&call), name) else {
            continue;
        };
        // Not an identifier: it is an argument of a `Callable`, not a name.
        if name.is_empty()
            || !name.chars().all(|c| c.is_alphanumeric() || c == '_')
            || receiver(&call).is_some_and(|r| may_be_callable(cx, &r) || is_engine(&r))
            || method == "has_method"
                && (receiver(&call).is_some_and(|r| is_singleton(&r))
                    // A plugin may bring this method: there is no type to test.
                    // No script of the game has it, or several unrelated ones: no type to test.
                    || owners(cx, &name) != 1)
            // `if x.has_method("hook"): x.call("hook")`, for a method nobody in the game has.
            || owners(cx, &name) == 0 && is_guarded(cx, &call, &name)
            || receiver_code(&call).is_some_and(|r| !matches!(r.as_str(), "self" | "super"))
                && unknown_methods_are_errors(cx)
        {
            continue;
        }
        report(findings, call.syntax(), message(&call, &method, &name));
    }
}

/// `DisplayServer.call("file_dialog_show")`: the only way to call what an older version of Godot
/// does not have.
fn is_engine(r: &Expr) -> bool {
    const CLASSES: &[&str] = &[
        "AudioServer",
        "ClassDB",
        "DirAccess",
        "DisplayServer",
        "Engine",
        "EditorInterface",
        "FileAccess",
        "Input",
        "InputMap",
        "JavaScriptBridge",
        "NavigationServer2D",
        "NavigationServer3D",
        "OS",
        "PhysicsServer2D",
        "PhysicsServer3D",
        "ProjectSettings",
        "RenderingServer",
        "ResourceLoader",
        "ResourceSaver",
        "Time",
        "TranslationServer",
        "XRServer",
    ];
    matches!(r, Expr::Name(_)) && CLASSES.contains(&code(r.syntax()).as_str())
}

/// `x.emit_signal` or `x.done`: a method or a signal, that no variable shares its name with.
fn is_method(cx: &Context, name: &str) -> bool {
    let mut declared = cx.project.declarations_of(name).peekable();
    let known = OBJECT_METHODS.contains(&name) || declared.peek().is_some();
    known && declared.all(|(_, d)| matches!(d.kind, Kind::Function | Kind::Signal))
}

/// The same function asks the same object `has_method` for this name.
fn is_guarded(cx: &Context, call: &CallExpr, name: &str) -> bool {
    let place = |c: &CallExpr| {
        let object = receiver_code(c).filter(|r| r != "self");
        let function = enclosing_named_function(c.syntax()).map(|f| f.syntax().text_range());
        (object, function)
    };
    cx.calls(&["has_method"]).any(|c| {
        c.arguments().next().and_then(string_value).as_deref() == Some(name)
            && place(&c) == place(call)
    })
}

/// Godot then refuses `x.method()` when the type of `x` does not have it: the name has to be text.
// shortcut: quiet even if the type has the method, until gdrigor knows the types of the engine.
fn unknown_methods_are_errors(cx: &Context) -> bool {
    let settings = cx.project.section("[debug]");
    let mut warnings = settings.iter();
    warnings.any(|(name, level)| name == "gdscript/warnings/unsafe_method_access" && level == "2")
}

/// How many scripts or inner classes of the game declare this function, overrides aside.
fn owners(cx: &Context, function: &str) -> usize {
    cx.project
        .declarations_of(function)
        .filter(|(script, d)| {
            d.kind == Kind::Function
                && !script.is_test
                && (d.parent.is_some() || cx.project.overridden(&script.path, function).is_none())
        })
        .count()
}

/// `DisplayServer.has_method(...)` asks what this version of Godot can do: there is no other way.
fn is_singleton(r: &Expr) -> bool {
    matches!(r, Expr::Name(_)) && code(r.syntax()).starts_with(|c: char| c.is_ascii_uppercase())
}

fn message(call: &CallExpr, method: &str, name: &str) -> String {
    let problem = format!("nothing checks `\"{name}\"`");
    if method == "has_method" {
        return format!("{problem}: type the object and test it with `is`");
    }
    let object = receiver(call).map(|r| r.syntax().text().to_string().trim().to_string());
    let other = object
        .as_deref()
        .filter(|o| !matches!(*o, "self" | "super"));
    // Advising `other._name` would set off `private-access`.
    if name.starts_with('_') && other.is_some() {
        return format!("{problem}: go through a public method, without `_`");
    }
    let prefix = object.as_ref().map(|o| format!("{o}.")).unwrap_or_default();
    let suffix = if method == "call" {
        String::new()
    } else {
        format!(".{method}")
    };
    // The receiver has an unknown type: it may be a `Callable`, whose `call` takes values.
    let unless = other
        .filter(|_| matches!(receiver(call), Some(Expr::Name(_) | Expr::Attribute(_))))
        .map(|o| format!(", unless `{o}` is a `Callable`"))
        .unwrap_or_default();
    // `emit_signal.call_deferred("done")` would leave the signal as text.
    let signal = (name == "emit_signal")
        .then(|| call.arguments().nth(1).and_then(string_value))
        .flatten();
    let name = signal.map_or_else(|| name.to_string(), |signal| format!("{signal}.emit"));
    format!("{problem}: write `{prefix}{name}{suffix}(...)`{unless}")
}

fn is_variable(cx: &Context, place: &Expr, name: &str) -> bool {
    enclosing_named_function(place.syntax()).is_some_and(|f| is_local(f.syntax(), name))
        || cx
            .project
            .declarations_of(name)
            .any(|(_, d)| d.kind == Kind::Variable)
}

/// Is the receiver possibly a `Callable`, whose `call` takes values?
fn may_be_callable(cx: &Context, r: &Expr) -> bool {
    let r = &strip_parens(r.clone());
    let name = match r {
        Expr::Name(_) => {
            let name = code(r.syntax());
            // `emit_signal.call_deferred("done")`: a name that no variable bears is a method.
            if !is_singleton(r) && !is_variable(cx, r, &name) {
                return true;
            }
            name
        }
        Expr::Attribute(a) => {
            let name = a.name().map(|n| n.text().to_string()).unwrap_or_default();
            if is_method(cx, &name) {
                return true;
            }
            name
        }
        // `actions[i]` or a lambda: often a `Callable`.
        Expr::Subscript(_) | Expr::Lambda(_) => return true,
        Expr::Call(c) => return is_call_to(c, &["Callable", "bind"]),
        _ => return false,
    };
    let holds_callable = |declared: Option<Type>, value: Option<Expr>| {
        declared.is_some_and(|t| t.text().trim() == "Callable")
            || value.is_some_and(|v| {
                matches!(v, Expr::Lambda(_)) || code(v.syntax()).starts_with("Callable (")
            })
    };
    // Another class may declare the member.
    let elsewhere = matches!(r, Expr::Attribute(_))
        && cx
            .project
            .declarations_of(&name)
            .any(|(_, d)| d.declared_type.as_deref() == Some("Callable"));
    elsewhere
        || cx.nodes::<Var>(SyntaxKind::VAR).any(|v| {
            v.name().is_some_and(|n| n.text() == name)
                && holds_callable(v.declared_type(), v.initializer())
        })
        || cx.nodes::<Param>(SyntaxKind::PARAM).any(|p| {
            p.name().is_some_and(|n| n.text() == name) && holds_callable(p.declared_type(), None)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings, run};
    use std::fs;

    #[test]
    fn reports() {
        for call in [
            "call(\"update\")",
            "call_deferred(&\"update\", 1)",
            "x.has_method(\"update\")",
            "x.callv(\"update\", [])",
            "(x as Object).has_method(\"update\")",
            "Global.call(\"update\")",
            "member.call(\"update\")",
        ] {
            let source = format!("func f(x):\n\t{call}\nvar member\nfunc update():\n\tpass\n");
            assert_eq!(findings(&RULE, &source), [2], "{source}");
        }
    }

    #[test]
    fn advises() {
        let message = |call: &str| {
            let source = format!("func f(x, k):\n\t{call}\n");
            messages(&RULE, &source).remove(0)
        };
        let m = message("k.callback.call(\"peace\")");
        assert!(m.contains("unless `k.callback` is a `Callable`"), "{m}");
        let m = message("(x as Object).call(\"peace\")");
        assert!(!m.contains("unless"), "{m}");
        let m = message("x.call(\"_update\")");
        assert!(
            m.contains("public method") && !m.contains("x._update"),
            "{m}"
        );
        // `emit_signal.call_deferred("done")` would leave the signal as text.
        let m = message("x.call_deferred(\"emit_signal\", \"done\", 1)");
        assert!(m.contains("`x.done.emit.call_deferred(...)`"), "{m}");
        let m = message("call(\"emit_signal\", k)");
        assert!(m.contains("`emit_signal(...)`"), "{m}");
        for call in ["call(\"_update\")", "self.call_deferred(\"_update\")"] {
            let m = message(call);
            assert!(m.contains("_update") && !m.contains("public"), "{m}");
        }
    }

    #[test]
    fn stays_quiet() {
        for call in [
            "update.call_deferred()",
            "emit_signal.call_deferred(\"done\")",
            "set_deferred(\"size\", v)",
            "callback.call(\"peace\")",
            "_r.call(\"peace\")",
            "actions[0].call(\"peace\")",
            "g.call(\"two words\")",
            "Callable(x, \"m\").call(\"peace\")",
            "x.m.bind(1).call(\"peace\")",
            "r.call(\"peace\")",
            "x.callback.call(\"peace\")",
            "x.call(method)",
            "DisplayServer.has_method(\"f\")",
            // No script has this method.
            "x.has_method(\"optional_hook\")",
        ] {
            let source = format!(
                "var _r: Callable\nvar callback: Callable\nvar r := func(): pass\n\
                 func f(callback: Callable, x, g):\n\t{call}\n"
            );
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
        // Two unrelated scripts have the method: no type covers both.
        let lines = |second: &str| {
            let files = [
                ("a.gd", "func f(x):\n\tx.has_method(\"edit\")\n"),
                ("b.gd", "class_name B\nfunc edit():\n\tpass\n"),
                ("c.gd", second),
            ];
            project_findings(&RULE, &files).len()
        };
        assert_eq!(lines("func edit():\n\tpass\n"), 0);
        assert_eq!(lines("extends B\nfunc edit():\n\tpass\n"), 1);
        assert_eq!(lines("class_name C\n"), 1);
        // Here a call on an unknown type does not compile: writing its name is the only way.
        let strict = |name: &str, call: &str| {
            let root = std::env::temp_dir().join(format!("gdrigor-{name}-{}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let settings = "[debug]\n\ngdscript/warnings/unsafe_method_access=2\n";
            fs::write(root.join("project.godot"), settings).unwrap();
            let source = format!("func f(x: Object):\n\t{call}\nfunc edit():\n\tpass\n");
            let (found, _) = run(&[&RULE], &[("a.gd", &source)], &root);
            fs::remove_dir_all(&root).unwrap();
            found.len()
        };
        assert_eq!(strict("strict", "x.call(\"edit\")"), 0);
        assert_eq!(strict("strict-self", "self.call(\"edit\")"), 1);
        // The member is declared as a `Callable` by another script.
        let files = [
            ("a.gd", "func f(k):\n\tk.callback.call(\"peace\")\n"),
            ("b.gd", "var callback: Callable\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }
    #[test]
    fn stays_quiet_on_an_optional_hook() {
        let lines = |source: &str, other: &str| {
            let files = [("a.gd", source), ("test_mock.gd", other)];
            project_findings(&RULE, &files).len()
        };
        let guarded = "func f(x):\n\tif x.has_method(\"hook\"):\n\t\tx.call(\"hook\")\n";
        // No script of the game has it: a test double is not a type to test with `is`.
        assert_eq!(lines(guarded, "func hook():\n\tpass\n"), 0);
        assert_eq!(lines(guarded, ""), 0);
        // Without the guard, or with a script of the game that has it.
        assert_eq!(lines("func f(x):\n\tx.call(\"hook\")\n", ""), 1);
        let source = format!("{guarded}func hook():\n\tpass\n");
        assert_eq!(lines(&source, ""), 2);
    }
    #[test]
    fn stays_quiet_when_the_name_is_an_argument() {
        let lines = |call: &str| {
            let source =
                format!("signal done\nvar member\nfunc f(x):\n\t{call}\nfunc update():\n\tpass\n");
            findings(&RULE, &source)
        };
        for call in [
            "x.emit_signal.call_deferred(\"resized\")",
            "x.update.call(\"update\")",
            "x.done.call_deferred(\"update\")",
            "DisplayServer.call(\"file_dialog_show\", 1)",
            "Engine.call_deferred(\"update\")",
            "OS.callv(\"update\", [])",
        ] {
            assert_eq!(lines(call), [0; 0], "{call}");
        }
        // A variable or an autoload may be an object of the project.
        for call in ["x.member.call(\"update\")", "Global.call(\"update\")"] {
            assert_eq!(lines(call), [4], "{call}");
        }
    }
    #[test]
    fn a_guard_covers_its_own_object_and_function() {
        let lines = |source: &str| findings(&RULE, source);
        let other = "func f(x, y):\n\tif x.has_method(\"hook\"):\n\t\ty.call(\"hook\")\n";
        assert_eq!(lines(other), [3]);
        let elsewhere = "func f(x):\n\tx.has_method(\"hook\")\nfunc g(x):\n\tx.call(\"hook\")\n";
        assert_eq!(lines(elsewhere), [4]);
        let same = "func f():\n\tif has_method(\"hook\"):\n\t\tself.call(\"hook\")\n";
        assert_eq!(lines(same), [0; 0]);
    }
}

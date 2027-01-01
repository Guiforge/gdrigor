//! A parameter the body never reads is named `_name`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Func, NameRef, Stmt};

use crate::context::{Context, enclosing_named_function, start};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "unused-argument",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        let (Some(params), Some(body)) = (function.params(), function.body()) else {
            continue;
        };
        let Some(name) = function.name() else {
            continue;
        };
        let has_namesake = cx.project.declarations_of(name.text()).count() > 1;
        // A stub, or a method for the child classes to write.
        if body
            .statements()
            .all(|s| matches!(s, Stmt::Pass(_)) || has_namesake && returns_constant(&s))
        {
            continue;
        }
        let advice = || {
            if !has_namesake && is_only_called_here(cx, name.text()) {
                "remove it or "
            } else {
                ""
            }
        };
        // In `obj.x`, `x` is not a `NameRef`. Lambdas are part of the body, and a default value
        // (`b = a`) reads a parameter too.
        let is_read = |name: &str| {
            body.syntax()
                .descendants()
                .chain(params.syntax().descendants())
                .filter_map(NameRef::cast)
                .any(|n| n.name().is_some_and(|token| token.text() == name))
        };
        for param in params.params().filter(|p| !p.is_rest()) {
            let Some(name) = param.name() else { continue };
            if !name.text().starts_with('_')
                && !is_read(name.text())
                && !cx.is_warning_ignored("unused_parameter", start(param.syntax()))
            {
                report(
                    findings,
                    param.syntax(),
                    format!(
                        "parameter `{0}` is never read: {1}name it `_{0}`",
                        name.text(),
                        advice()
                    ),
                );
            }
        }
    }
}

fn returns_constant(s: &Stmt) -> bool {
    let Stmt::Return(r) = s else { return false };
    r.value().is_none_or(|value| {
        let mut nodes = value.syntax().descendants();
        nodes.all(|n| {
            matches!(
                n.kind(),
                SyntaxKind::LITERAL | SyntaxKind::UNARY_EXPR | SyntaxKind::ARRAY | SyntaxKind::DICT
            )
        })
    })
}

/// Every mention of the function is a direct call in this file. Otherwise it may be an override, or
/// given to `connect`: without the parameter, it would not compile or the signal would fail.
fn is_only_called_here(cx: &Context, function: &str) -> bool {
    let mentions = cx.project.mentions(function);
    let in_code = mentions.code + mentions.test_code;
    // Like `mentions`, leave out what the function says of itself.
    let is_outside = |call: &CallExpr| {
        let around = enclosing_named_function(call.syntax()).and_then(|f| f.name());
        around.is_none_or(|name| name.text() != function)
    };
    mentions.strings + mentions.test_strings + mentions.scenes == 0
        && in_code > 0
        && in_code == cx.calls(&[function]).filter(is_outside).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        let source = "func f(a, b: int = 0):\n\tprint()\n\nfunc g(o, x):\n\to.x = o.x()\n";
        assert_eq!(findings(&RULE, source), [1, 1, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(a, _b, c, d, e, ...rest):\n\ta.g(c[0])\n\tvar _h = func(): return d\n\th(func():\n\t\tif true:\n\t\t\te += 1\n\t)\n\nfunc g():\n\tvar _i = func(w): pass\n";
        assert_eq!(findings(&RULE, source), [], "{:?}", findings(&RULE, source));
        for source in [
            // A stub, or a method for the child classes to write.
            "func f(a):\n\tpass # later\n",
            "@warning_ignore(\"unused_parameter\")\nfunc f(a):\n\tprint()\n",
            "extends Node\n@warning_ignore_start(\"unused_parameter\")\nfunc f(a):\n\tprint()\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    /// The child classes read what the stub ignores.
    #[test]
    fn stubs_that_others_write() {
        let child = "func f(a):\n\treturn a\n";
        for (body, count) in [
            ("return null", 0),
            ("return", 0),
            ("return -1", 0),
            ("return []", 0),
            ("return g()", 1),
            ("print()\n\treturn 1", 1),
        ] {
            let source = format!("func f(a):\n\t{body}\n");
            let files = [("a.gd", source.as_str()), ("b.gd", child)];
            assert_eq!(project_findings(&RULE, &files).len(), count, "{body}");
            assert_eq!(findings(&RULE, &source), [1], "{body}");
        }
    }

    /// Without the parameter, an override does not compile and a signal fails.
    #[test]
    fn advises_to_remove_only_what_is_called_directly() {
        for (usage, removes) in [
            ("f(1)", true),
            ("f(1)\n\tf(2)", true),
            ("hit.connect(f)", false),
            ("f(1)\n\thit.connect(f)", false),
            ("o.call(\"f\", 1)", false),
            ("pass", false),
        ] {
            let source = format!("func f(a):\n\tprint()\nfunc g():\n\t{usage}\n");
            let message = messages(&RULE, &source).remove(0);
            assert!(message.contains("name it `_a`"), "{message}");
            assert_eq!(message.contains("remove it"), removes, "{usage}");
        }
        // Its call to itself does not make up for the `connect`.
        let source = "func f(a):\n\tf(1)\nfunc g():\n\thit.connect(f)\n";
        let message = messages(&RULE, source).remove(0);
        assert!(!message.contains("remove it"), "{message}");
    }

    #[test]
    fn reports_past_another_ignored_warning() {
        for source in [
            "@warning_ignore(\"unused_parameter\")\nfunc f(a):\n\tprint()\nfunc g(a):\n\tprint()\n",
            "extends Node\n\n@warning_ignore(\"unused_signal\")\nfunc g(a):\n\tprint()\n",
        ] {
            assert_eq!(findings(&RULE, source), [4], "{source}");
        }
    }

    #[test]
    fn reads_init_and_default_values() {
        assert_eq!(findings(&RULE, "func _init(a: int):\n\tprint()\n"), [1]);
        assert_eq!(findings(&RULE, "func f(a, b = a):\n\tg(b)\n"), []);
    }
}

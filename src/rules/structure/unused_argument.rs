//! A parameter the body never reads is named `_name`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Func, NameRef, Stmt};

use crate::context::{Context, start};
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
        // A stub, or a method for the child classes to write.
        if body.statements().all(|s| matches!(s, Stmt::Pass(_))) {
            continue;
        }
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
                        "parameter `{0}` is never read: remove it or name it `_{0}`",
                        name.text()
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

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

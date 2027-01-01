//! A parameter the body never reads is named `_name`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Func, NameRef};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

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
            if !name.text().starts_with('_') && !is_read(name.text()) {
                findings.push(Finding {
                    offset: start(param.syntax()),
                    message: format!(
                        "parameter `{0}` is never read: remove it or name it `_{0}`",
                        name.text()
                    ),
                });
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
        let source = "func f(a, b: int = 0):\n\tpass\n\nfunc g(o, x):\n\to.x = o.x()\n";
        assert_eq!(findings(&RULE, source), [1, 1, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(a, _b, c, d, e, ...rest):\n\ta.g(c[0])\n\tvar _h = func(): return d\n\th(func():\n\t\tif true:\n\t\t\te += 1\n\t)\n\nfunc g():\n\tvar _i = func(w): pass\n";
        assert!(
            findings(&RULE, source).is_empty(),
            "{:?}",
            findings(&RULE, source)
        );
    }

    #[test]
    fn reads_init_and_default_values() {
        assert_eq!(findings(&RULE, "func _init(a: int):\n\tpass\n"), [1]);
        assert!(findings(&RULE, "func f(a, b = a):\n\tg(b)\n").is_empty());
    }
}

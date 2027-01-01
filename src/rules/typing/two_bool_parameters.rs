//! Nobody can read `f(true, false)`, and swapping the two raises no error.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, Func, Param};
use gdsyntax::literal::LiteralValue;

use super::{is_virtual, type_name};
use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "two-bool-parameters",
    skip_tests: false,
    check,
};

const MAXIMUM: usize = 1;

/// The other virtual methods with several booleans (`Texture2D`, `AnimationNode`).
const VIRTUAL_METHODS: &[&str] = &["_draw_rect", "_draw_rect_region", "_process"];

fn is_bool(p: &Param) -> bool {
    match p.declared_type() {
        Some(t) => type_name(&t) == "bool",
        None => matches!(p.default_value(), Some(Expr::Literal(l))
            if matches!(l.value(), Some(LiteralValue::Bool(_)))),
    }
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        let name = function.name();
        if is_virtual(&function) || name.is_some_and(|n| VIRTUAL_METHODS.contains(&n.text())) {
            continue;
        }
        let names: Vec<String> = function
            .params()
            .into_iter()
            .flat_map(|l| l.params().collect::<Vec<_>>())
            .filter(is_bool)
            .filter_map(|p| p.name())
            .map(|name| format!("`{}`", name.text()))
            .collect();
        if names.len() > MAXIMUM {
            findings.push(Finding {
                offset: start(function.syntax()),
                message: format!(
                    "{} boolean parameters ({}), at most {MAXIMUM}: use an enum, or one function \
                     per case",
                    names.len(),
                    names.join(", ")
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        assert_eq!(
            findings(&RULE, "func f(a: bool, b := false):\n\tpass\n"),
            [1]
        );
    }

    #[test]
    fn stays_quiet() {
        assert!(findings(&RULE, "func f(a: bool, b: int, c = 1):\n\tpass\n").is_empty());
        let imposed = "func _process(t: float, s: bool, e: bool, u: bool) -> float:\n\treturn t\nfunc _commit_handle(g: Node, i: int, s: bool, r: Variant, c: bool):\n\tpass\n";
        assert!(findings(&RULE, imposed).is_empty());
    }
}

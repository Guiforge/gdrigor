//! A path loaded twice in a file deserves a constant.

use std::collections::BTreeMap;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Expr, PreloadExpr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "duplicated-load",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Bare `load` only: `ResourceLoader.load` has its own cache options.
    let loads = cx
        .calls(&["load"])
        .filter(|a| matches!(a.callee(), Some(Expr::Name(_))))
        .filter_map(|a| a.arguments().next());
    let preloads = cx
        .nodes::<PreloadExpr>(SyntaxKind::PRELOAD)
        .filter_map(|p| p.path());
    let mut paths: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for argument in loads.chain(preloads) {
        let Expr::Literal(literal) = &argument else {
            continue;
        };
        if let Some(LiteralValue::String(path)) = literal.value() {
            paths
                .entry(path)
                .or_default()
                .push(start(argument.syntax()));
        }
    }
    for (path, offsets) in paths {
        if offsets.len() > 1 {
            findings.extend(offsets.into_iter().map(|offset| Finding {
                offset,
                message: format!("`{path}` loaded more than once: keep it in a constant"),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source =
            "const A = preload(\"res://a.gd\")\nfunc f():\n\tvar _b = load('res://a.gd')\n";
        assert_eq!(findings(&RULE, source), [1, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "const A = preload(\"res://a.gd\")\nfunc f(c: String):\n\tvar _b = load(\"res://b.gd\")\n\tvar _c = load(c)\n\tvar _d = load(c)\n\tvar _e = ResourceLoader.load(\"res://a.gd\")\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

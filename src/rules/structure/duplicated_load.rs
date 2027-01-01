//! A path loaded twice in a file deserves a constant.

use std::collections::BTreeMap;

use gdsyntax::ast::{Expr, PreloadExpr};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, start, string_value};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "duplicated-load",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Bare `load` only: `ResourceLoader.load` has its own cache options.
    let loads = cx
        .calls(&["load"])
        .filter(|call| matches!(call.callee(), Some(Expr::Name(_))))
        .filter_map(|call| call.arguments().next());
    let preloads = cx
        .nodes::<PreloadExpr>(SyntaxKind::PRELOAD)
        .filter_map(|p| p.path());
    let mut paths: BTreeMap<String, Vec<(usize, Option<SyntaxNode>)>> = BTreeMap::new();
    for argument in loads.chain(preloads) {
        let found = (start(argument.syntax()), table(argument.syntax()));
        if let Some(path) = string_value(argument) {
            paths.entry(path).or_default().push(found);
        }
    }
    for (path, found) in paths {
        // A table of sounds or of levels lists the same file again on purpose.
        let in_one_table = found
            .first()
            .and_then(|(_, first)| first.as_ref())
            .is_some_and(|first| found.iter().all(|(_, t)| t.as_ref() == Some(first)));
        if found.len() > 1 && !in_one_table {
            let offsets = found.into_iter().map(|(offset, _)| offset);
            findings.extend(offsets.map(|offset| Finding { fix: Vec::new(),
                offset,
                message: format!(
                    "`{path}` loaded more than once: keep it in a constant, or just its path if that \
                     file loads this one too"
                ),
            }));
        }
    }
}

/// The outermost array or dictionary literal around the node.
fn table(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.ancestors()
        .filter(|a| matches!(a.kind(), SyntaxKind::ARRAY | SyntaxKind::DICT))
        .last()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        let source =
            "const A = preload(\"res://a.gd\")\nfunc f():\n\tvar _b = load('res://a.gd')\n";
        assert_eq!(findings(&RULE, source), [1, 3]);
    }

    /// Two scenes whose scripts `preload` each other do not load.
    #[test]
    fn advice_warns_about_a_cycle() {
        let source = "func f():\n\tgo(load(\"res://b.tscn\"))\n\tgo(load(\"res://b.tscn\"))\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("just its path if"), "{message}");
    }

    #[test]
    fn stays_quiet() {
        let source = "const A = preload(\"res://a.gd\")\nfunc f(c: String):\n\tvar _b = load(\"res://b.gd\")\n\tvar _c = load(c)\n\tvar _d = load(c)\n\tvar _e = ResourceLoader.load(\"res://a.gd\")\n";
        assert_eq!(findings(&RULE, source), []);
        let twice = "func f():\n\tg(load(\"a\"))\n\tg(load(\"a\"))\n";
        assert_eq!(project_findings(&RULE, &[("test_a.gd", twice)]), []);
    }
    #[test]
    fn stays_quiet_in_one_table() {
        let table = "var t := {\n\t\"a\": [preload(\"res://a.gd\")],\n\t\"b\": {scene = load(\"res://a.gd\")},\n}\n";
        assert_eq!(findings(&RULE, table), []);
        // Two tables, or a table and a line elsewhere.
        for other in [
            "var u := [preload(\"res://a.gd\")]\n",
            "var u = preload(\"res://a.gd\")\n",
        ] {
            let source = format!("{table}{other}");
            assert_eq!(findings(&RULE, &source).len(), 3, "{other}");
        }
    }
}

//! By default `find_child` skips the nodes created by code.

use gdsyntax::ast::AstNode;

use super::report;
use crate::context::{Context, called_name};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "find-child-unowned",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["find_child", "find_children"]) {
        // `owned` is the last parameter.
        let (arity, fix) = match called_name(&call).as_deref() {
            Some("find_child") => (3, "find_child(name, true, false)"),
            Some("find_children") => (4, "find_children(name, type, true, false)"),
            _ => continue,
        };
        if (1..arity).contains(&call.arguments().count()) {
            report(
                findings,
                call.syntax(),
                format!("nodes created by code are skipped: write `{fix}`"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for call in [
            "n.find_child(\"A\")",
            "find_child(\"A\", true)",
            "n.find_children(\"*\", \"Control\", true)",
        ] {
            let source = format!("func f():\n\t{call}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for call in [
            "n.find_child(\"A\", true, false)",
            "n.find_child(\"A\", true, true)",
            "n.find_children(\"*\", \"Control\", true, false)",
            "n.find(\"A\")",
        ] {
            let source = format!("func f():\n\t{call}\n");
            assert_eq!(findings(&RULE, &source), [0usize; 0], "{source}");
        }
    }
}

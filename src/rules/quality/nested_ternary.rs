//! A ternary inside a ternary can no longer be read at a glance.

use gdsyntax::ast::{AstNode, TernaryExpr};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "nested-ternary",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // One finding per expression, on the outermost ternary.
    let mut offsets: Vec<usize> = cx
        .nodes::<TernaryExpr>(SyntaxKind::TERNARY_EXPR)
        .filter_map(|t| enclosing_ternaries(t.syntax()).last())
        .map(|outermost| start(&outermost))
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    findings.extend(offsets.into_iter().map(|offset| Finding {
        fix: Vec::new(),
        offset,
        message: "nested ternary: use an `if`, a `match` or an intermediate variable".to_string(),
    }));
}

/// The ternaries that hold this one through operators and parentheses only: a call or a
/// collection in between keeps it readable.
fn enclosing_ternaries(node: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    node.ancestors()
        .skip(1)
        .take_while(|a| {
            matches!(
                a.kind(),
                SyntaxKind::TERNARY_EXPR
                    | SyntaxKind::PAREN_EXPR
                    | SyntaxKind::UNARY_EXPR
                    | SyntaxKind::BINARY_EXPR
            )
        })
        .filter(|a| a.kind() == SyntaxKind::TERNARY_EXPR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = 1 if a else 2 if b else 3 if c else 4\n\
                      \tvar _b = 1 + (x if a else y) if b else 3\n\
                      \tvar _c = not (x if a else y) if b else z\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = 1 if a else 2\n\
                      \tvar _b = g(1 if a else 2) if b else 3\n\
                      \tvar _c = (1 if a else 2) + (3 if b else 4)\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

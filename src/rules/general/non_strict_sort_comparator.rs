//! `sort_custom` asks for "strictly before": `<=`, `>=` or randomness make the sort inconsistent.

use gdsyntax::ast::{
    AstNode, BinaryExpr, BinaryOp, CallExpr, ElifClause, Expr, IfStmt, ReturnStmt,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::in_lambda;
use crate::context::{Context, called_name, code, start, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "non-strict-sort-comparator",
    skip_tests: false,
    check,
};

// shortcut: only inline lambdas are read; follow functions passed by name if bugs hide there.
fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["sort_custom"]) {
        let Some(Expr::Lambda(comparator)) = call.arguments().next() else {
            continue;
        };
        let Some(body) = comparator.body() else {
            continue;
        };
        let loose = body
            .syntax()
            .descendants()
            .filter_map(ReturnStmt::cast)
            .filter(|r| !in_lambda(r.syntax(), body.syntax()))
            .filter_map(|r| Some((r.value()?, r)))
            .any(|(v, r)| {
                BinaryExpr::cast(strip_parens(v).syntax().clone()).is_some_and(|b| {
                    matches!(b.op(), Some(BinaryOp::LessEqual | BinaryOp::GreaterEqual))
                        && !guarded_by_not_equal(&b, r.syntax())
                })
            });
        if loose || draws_random(body.syntax()) {
            findings.push(Finding {
                offset: start(call.syntax()),
                message: "inconsistent sort comparator: return `<` or `>` with no randomness (to shuffle, draw one key per element first)"
                    .to_string(),
            });
        }
    }
}

fn draws_random(node: &SyntaxNode) -> bool {
    node.descendants()
        .filter_map(CallExpr::cast)
        .filter_map(|call| called_name(&call))
        .any(|name| name.starts_with("rand") || name == "pick_random")
}

/// Under `if x != y:`, `x <= y` is already strict.
fn guarded_by_not_equal(comparison: &BinaryExpr, return_stmt: &SyntaxNode) -> bool {
    let sides = |b: &BinaryExpr| Some((code(b.lhs()?.syntax()), code(b.rhs()?.syntax())));
    let Some((left, right)) = sides(comparison) else {
        return false;
    };
    return_stmt
        .ancestors()
        .filter(|a| a.kind() == SyntaxKind::SUITE)
        .filter_map(|block| block.parent())
        .filter_map(|p| {
            IfStmt::cast(p.clone())
                .and_then(|if_stmt| if_stmt.condition())
                .or_else(|| ElifClause::cast(p)?.condition())
        })
        .filter_map(|c| BinaryExpr::cast(strip_parens(c).syntax().clone()))
        .filter(|c| c.op() == Some(BinaryOp::NotEqual))
        .filter_map(|c| sides(&c))
        .any(|(a, b)| (a == left && b == right) || (a == right && b == left))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f():\n\tl.sort_custom(func(a, b): return a.v <= b.v)\n\
                      \tl.sort_custom(func(a, b): return (a >= b))\n\
                      \tl.sort_custom(func(a, b): return rng.randf() < 0.5)\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tl.sort_custom(func(a, b): return a.v < b.v)\n\
                      \tl.sort_custom(func(a, b): return a.v > b.v or a.n <= 2)\n\
                      \tl.sort_custom(by_value)\n\tl.filter(func(a): return a <= 1)\n\
                      \tl.sort_custom(func(a, b): return a.l.any(func(x): return x <= 1) < b.v)\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn stays_quiet_under_a_not_equal_guard() {
        let source = "func f():\n\tl.sort_custom(func(a, b):\n\t\tif a.x != b.x:\n\t\t\treturn a.x <= b.x\n\t\treturn a.y < b.y\n\t)\n";
        assert_eq!(findings(&RULE, source), []);
        let other_key = "func f():\n\tl.sort_custom(func(a, b):\n\t\tif a.y != b.y:\n\t\t\treturn a.x <= b.x\n\t\treturn a.y < b.y\n\t)\n";
        assert_eq!(findings(&RULE, other_key), [2]);
    }
}

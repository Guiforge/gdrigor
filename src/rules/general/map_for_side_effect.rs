//! `l.map(f)` alone on its line is a loop that builds an array only to throw it away.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, ExprStmt};

use crate::context::{Context, is_call_to, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "map-for-side-effect",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for statement in cx.nodes::<ExprStmt>(SyntaxKind::EXPR_STMT) {
        let Some(Expr::Call(call)) = statement.expr() else {
            continue;
        };
        if matches!(call.callee(), Some(Expr::Attribute(_)))
            && is_call_to(&call, &["map"])
            && call.arguments().count() == 1
            && !cx.project.declares_function("map")
        {
            findings.push(Finding {
                offset: start(call.syntax()),
                message: "result of `map()` thrown away: write a `for x in ...:` loop".to_string(),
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
        let source = "func f():\n\tl.map(g)\n\ta.b().map(func(x): x.queue_free())\n";
        assert_eq!(findings(&RULE, source), [2, 3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = l.map(g)\n\tg(l.map(h))\n\tmap(g)\n\
                      \tgrid.map(a, b)\n\treturn l.map(g)\n";
        assert_eq!(findings(&RULE, source), []);
        // A project method named `map`.
        let source = "func f():\n\tgrid.map(g)\nfunc map(g):\n\tpass\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

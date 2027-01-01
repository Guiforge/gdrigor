//! A computation or a value alone on its line does nothing.

use gdsyntax::ast::{AstNode, BinaryOp, Expr, ExprStmt, StringStatement};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "standalone-expression",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let statements = cx
        .nodes::<ExprStmt>(SyntaxKind::EXPR_STMT)
        .filter(|s| s.expr().is_some_and(|e| has_no_effect(&e)) && !is_loop_body(s.syntax()))
        .filter_map(|s| s.expr())
        .map(|e| finding(e.syntax()));
    // At class level, a string used as a comment has its own node kind.
    let strings = cx
        .nodes::<StringStatement>(SyntaxKind::STRING_STATEMENT)
        .map(|s| finding(s.syntax()));
    findings.extend(statements.chain(strings));
}

/// Alone in a loop, it is there on purpose: to fill it, or to measure its time.
fn is_loop_body(statement: &SyntaxNode) -> bool {
    let suite = statement.parent();
    suite.is_some_and(|s| {
        let owner = s.parent().map(|p| p.kind());
        s.children().count() == 1
            && matches!(owner, Some(SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT))
    })
}

fn has_no_effect(e: &Expr) -> bool {
    match e {
        // `ready and start()` is a short `if`.
        Expr::Binary(b) if matches!(b.op(), Some(BinaryOp::And | BinaryOp::Or)) => {
            !matches!(b.rhs(), Some(Expr::Call(_) | Expr::Await(_)))
        }
        Expr::Binary(_) | Expr::TypeTest(_) | Expr::Cast(_) => true,
        Expr::Literal(l) => !matches!(
            l.value(),
            Some(LiteralValue::StringName(_) | LiteralValue::NodePath(_))
        ),
        _ => false,
    }
}

fn finding(node: &SyntaxNode) -> Finding {
    Finding {
        fix: Vec::new(),
        offset: start(node),
        message:
            "line with no effect: assign or use the value, or delete it (comments start with `#`)"
                .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "\"\"\"doc\"\"\"\n\nfunc f(a):\n\ta == 1\n\t1\n\t\"x\"\n\ttrue\n\ta is Node\n";
        assert_eq!(findings(&RULE, source), [1, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn reports_the_value_line() {
        // The statement starts at its annotation; the finding points at the value.
        let source = "func f():\n\t@warning_ignore(\"unused_variable\")\n\t1\n";
        assert_eq!(findings(&RULE, source), [3]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f(a):\n\ta = 1\n\ta += 1\n\tg(a)\n\ta.h()\n\tawait a.i()\n\ta.j\n\ta and g()\n\tvar _b = a == 1\n";
        assert_eq!(findings(&RULE, source), []);
        // The loop needs a body, and a benchmark measures it.
        let source = "func f():\n\tfor i in 9:\n\t\t\"%d\" % i\n\twhile g():\n\t\t1\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

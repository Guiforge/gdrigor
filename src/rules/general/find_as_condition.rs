//! `find` gives a position: -1, which is true, when absent, and 0, which is false, at the start.

use gdsyntax::ast::{
    AssertStmt, AstNode, BinaryExpr, BinaryOp, ElifClause, Expr, IfStmt, TernaryExpr, UnaryExpr,
    UnaryOp, WhileStmt,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, called_name, receiver};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "find-as-condition",
    skip_tests: false,
    check,
};

const SEARCHES: &[&str] = &["find", "findn", "rfind", "rfindn"];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(SEARCHES) {
        let (Some(name), Some(_)) = (called_name(&call), receiver(&call)) else {
            continue;
        };
        let arguments = call.arguments().count();
        if !(1..=2).contains(&arguments)
            || !is_condition(call.syntax())
            || cx.project.declares_function(&name)
        {
            continue;
        }
        let negated = call
            .syntax()
            .ancestors()
            .skip(1)
            .find(|a| a.kind() != SyntaxKind::PAREN_EXPR)
            .is_some_and(|a| a.kind() == SyntaxKind::UNARY_EXPR);
        if negated {
            report(
                findings,
                call.syntax(),
                format!(
                    "`not {name}` is true only at position 0, false when absent: write \
                     `== 0` to keep that, or `== -1` to test for absence"
                ),
            );
            continue;
        }
        // `in` minds the case and searches from the start.
        let instead = if arguments == 1 && (name == "find" || name == "rfind") {
            "write `x in s`, or compare the result with -1"
        } else {
            "compare the result, as in `!= -1`"
        };
        report(
            findings,
            call.syntax(),
            format!(
                "`{name}` gives -1, which is true, when absent and 0, which is false, at the \
                 start: {instead}"
            ),
        );
    }
}

/// The value is only read as true or false.
fn is_condition(node: &SyntaxNode) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let is_node = |e: Option<Expr>| e.is_some_and(|e| e.syntax() == node);
    match parent.kind() {
        SyntaxKind::PAREN_EXPR => is_condition(&parent),
        SyntaxKind::IF_STMT => IfStmt::cast(parent).is_some_and(|s| is_node(s.condition())),
        SyntaxKind::ELIF_CLAUSE => ElifClause::cast(parent).is_some_and(|s| is_node(s.condition())),
        SyntaxKind::WHILE_STMT => WhileStmt::cast(parent).is_some_and(|s| is_node(s.condition())),
        SyntaxKind::TERNARY_EXPR => {
            TernaryExpr::cast(parent).is_some_and(|s| is_node(s.condition()))
        }
        SyntaxKind::ARG_LIST => parent
            .parent()
            .and_then(AssertStmt::cast)
            .is_some_and(|s| is_node(s.condition())),
        SyntaxKind::UNARY_EXPR => {
            UnaryExpr::cast(parent).is_some_and(|u| u.op() == Some(UnaryOp::Not))
        }
        SyntaxKind::BINARY_EXPR => BinaryExpr::cast(parent)
            .is_some_and(|b| matches!(b.op(), Some(BinaryOp::And | BinaryOp::Or))),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for body in [
            "if s.find(x):\n\t\tpass",
            "if a:\n\t\tpass\n\telif (s.find(x)):\n\t\tpass",
            "while s.rfind(x):\n\t\tpass",
            "var v = not s.findn(x)",
            "var v = a and s.find(x, 2)",
            "var v = 1 if s.find(x) else 2",
            "assert(s.find(x))",
        ] {
            let source = format!("func f(s, x, a):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{body}");
        }
    }

    /// `not s.find(x)` means "at the start", not "absent".
    #[test]
    fn says_what_not_does() {
        let source = "func f(s, x):\n\treturn not s.find(x)\n";
        assert!(crate::testing::messages(&RULE, source)[0].contains("== 0"));
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "if s.find(x) > 0:\n\t\tpass",
            "if s.find(x) != -1:\n\t\tpass",
            "if not s.find(x) >= 0:\n\t\tpass",
            "var v = s.find(x)",
            "var v = s.find(x) if a else 0",
            "if find(x):\n\t\tpass",
            "if s.find():\n\t\tpass",
            "if s.find_child(x):\n\t\tpass",
        ] {
            let source = format!("func f(s, x, a):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [], "{body}");
        }
        let source = "func find(x):\n\treturn null\n\nfunc f(s, x):\n\tif s.find(x):\n\t\tpass\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

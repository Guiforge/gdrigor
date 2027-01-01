//! `a = a + 1` repeats the target, `a += 1` does not. Only with a number on the right: on an array,
//! `a = a + [x]` makes a copy while `a += [x]` changes the original.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{self, AssignOp, Assignment, AstNode, BinaryOp, Expr};
use gdsyntax::literal::LiteralValue;

use crate::context::{Context, may_change, same_code};
use crate::rules::{Edit, Finding, Rule, report_fix};

pub const RULE: Rule = Rule {
    name: "non-augmented-assignment",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for assignment in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        let (Some(AssignOp::Assign), Some(target), Some(Expr::Binary(operation))) =
            (assignment.op(), assignment.target(), assignment.value())
        else {
            continue;
        };
        let augmented = match operation.op() {
            Some(BinaryOp::Add) => "+=",
            Some(BinaryOp::Subtract) => "-=",
            Some(BinaryOp::Multiply) => "*=",
            Some(BinaryOp::Divide) => "/=",
            Some(BinaryOp::Modulo) => "%=",
            _ => continue,
        };
        let (Some(left), Some(Expr::Literal(right))) = (operation.lhs(), operation.rhs()) else {
            continue;
        };
        let is_number = matches!(
            right.value(),
            Some(LiteralValue::Int(_) | LiteralValue::Float(_))
        );
        // A call in the target may pick another element the second time.
        if is_number && !may_change(target.syntax()) && same_code(target.syntax(), left.syntax()) {
            // From the end of the target to the number: ` = a + ` becomes ` += `.
            // shortcut: `a.b.c += 1` calls the getter of `b` once rather than twice, which
            // only a getter with side effects can tell.
            let fix = match (
                ast::code_range(target.syntax()),
                operation.rhs().and_then(|r| ast::code_range(r.syntax())),
            ) {
                (Some(target), Some(number)) => vec![Edit::new(
                    target.end().into()..number.start().into(),
                    format!(" {augmented} "),
                )],
                _ => Vec::new(),
            };
            report_fix(
                findings,
                assignment.syntax(),
                format!("variable repeated on the right: use `{augmented}`"),
                fix,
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
        let source = "func f():\n\ta = a + 1\n\tv.x[i] = v.x[i] * 2.5\n\tb = b - 1\n\tb = b / 2\n\tb = b % 3\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4, 5, 6]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\ta = a + [1]\n\ta = a + b\n\ta = 1 + a\n\ta = b + 1\n\
                      \ta = a * 2 + 1\n\ta[g()] = a[g()] + 1\n\ta += 1\n\ta = a + \"s\"\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

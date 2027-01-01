//! `x = x` does nothing: another name was probably meant.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AssignOp, Assignment, AstNode};

use crate::context::{Context, same_code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "self-assignment",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for assignment in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        let (Some(AssignOp::Assign), Some(target), Some(value)) =
            (assignment.op(), assignment.target(), assignment.value())
        else {
            continue;
        };
        // Two identical calls can return two different objects.
        let has_call = target
            .syntax()
            .descendants()
            .any(|n| n.kind() == SyntaxKind::CALL);
        if !has_call && same_code(target.syntax(), value.syntax()) {
            findings.push(Finding {
                offset: start(assignment.syntax()),
                message: "value assigned to itself: fix one side or delete the line".to_string(),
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
        let source = "func f():\n\tcity = city\n\tself.a = self.a\n\tl[i].x = l[i].x\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tself.city = city\n\tx += x\n\ta().b = a().b\n\tx = y\n\
                      \tvar _z = x == x\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

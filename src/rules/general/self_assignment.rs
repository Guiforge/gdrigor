//! `x = x` does nothing, unless `x` has a setter: another name was probably meant.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, code, enclosing_function, is_local, same_code, start, strip_self};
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
        if same_code(target.syntax(), value.syntax())
            && is_plain_variable(cx, strip_self(&code(target.syntax())), assignment.syntax())
        {
            findings.push(Finding {
                offset: start(assignment.syntax()),
                message: "value assigned to itself: fix one side or delete the line".to_string(),
            });
        }
    }
}

/// A variable of this script without a setter. `value = value` runs a setter on purpose, and an
/// inherited or foreign property (`size`, `slider.value`) may well have one.
fn is_plain_variable(cx: &Context, name: &str, node: &SyntaxNode) -> bool {
    let mut members = cx
        .nodes::<Var>(SyntaxKind::VAR)
        .filter(|v| v.name().is_some_and(|token| token.text() == name))
        .peekable();
    let is_local = || enclosing_function(node).is_some_and(|f| is_local(&f, name));
    (members.peek().is_some() || is_local()) && members.all(|v| v.property().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "var a\nfunc f(city):\n\tcity = city\n\tself.a = self.a\n";
        assert_eq!(findings(&RULE, source), [3, 4]);
    }

    #[test]
    fn stays_quiet() {
        let source = "var x\nvar city\nfunc f(y):\n\tself.city = y\n\tx += x\n\ta().b = a().b\n\
                      \tx = y\n\tvar _z = x == x\n";
        assert_eq!(findings(&RULE, source), []);
        // Each of these may run a setter.
        let source = "var v: int:\n\tset(n):\n\t\tv = n\nvar w: set = set_w\n\nfunc f(slider):\n\
                      \tv = v\n\tself.w = w\n\tw = w\n\tsize = size\n\tslider.value = slider.value\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

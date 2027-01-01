//! A tween made by the tree outlives the node it animates.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, Var};

use super::{descendants_of, report};
use crate::context::{Context, called_name, code, enclosing_function, receiver, receiver_code};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "unbound-tree-tween",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["create_tween"]) {
        let from_tree = matches!(receiver(&call), Some(Expr::Call(a)) if called_name(&a).as_deref() == Some("get_tree"));
        if from_tree && !is_bound(&call) {
            report(
                findings,
                call.syntax(),
                "a tree tween outlives its node: call `create_tween()` on the node or add `.bind_node`",
            );
        }
    }
}

fn is_bound(call: &CallExpr) -> bool {
    let mut chain = call.syntax().clone();
    while let Some(p) = chain
        .parent()
        .filter(|p| matches!(p.kind(), SyntaxKind::ATTRIBUTE | SyntaxKind::CALL))
    {
        chain = p;
        if CallExpr::cast(chain.clone())
            .is_some_and(|c| called_name(&c).as_deref() == Some("bind_node"))
        {
            return true;
        }
    }
    // Or bound later, through the variable that keeps it.
    let Some(name) = chain.parent().and_then(|p| match Var::cast(p.clone()) {
        Some(v) => v.name().map(|t| t.text().to_string()),
        None => Assignment::cast(p)?.target().map(|t| code(t.syntax())),
    }) else {
        return false;
    };
    enclosing_function(&chain).is_some_and(|f| {
        descendants_of::<CallExpr>(&f).any(|c| {
            called_name(&c).as_deref() == Some("bind_node")
                && receiver_code(&c).is_some_and(|r| r == name)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            r#"func f():
	var t := get_tree().create_tween()
"#,
            r#"func f():
	get_tree().create_tween().tween_property(n, p, 1, 1)
"#,
            r#"func f():
	var t := n.get_tree().create_tween()
	other.bind_node(n)
"#,
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	create_tween().tween_property(n, p, 1, 1)
"#,
            r#"func f():
	var t := get_tree().create_tween().bind_node(n)
"#,
            r#"func f():
	var t := get_tree().create_tween().set_trans(1).bind_node(n)
"#,
            r#"func f():
	var t := get_tree().create_tween()
	t.bind_node(n)
"#,
            r#"func f():
	var t := n.create_tween()
"#,
            r#"func f():
	var a: Tween
	a = get_tree().create_tween()
	a.bind_node(self)
"#,
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

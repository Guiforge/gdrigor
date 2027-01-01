//! `map` returns an untyped array: assigning it to an `Array[T]` fails at run time.

use gdsyntax::ast::{
    AssignOp, Assignment, AstNode, Expr, Func, LambdaExpr, Param, ReturnStmt, Type, Var,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{Context, enclosing_function, is_call_to, receiver, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "typed-array-from-map",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    if !cx.writes("map") {
        return;
    }
    let mut inspect = |value: Option<Expr>| {
        let Some(Expr::Call(call)) = value.map(strip_parens) else {
            return;
        };
        if is_call_to(&call, &["map"])
            && receiver(&call).is_some()
            // A project's own `map` may return a typed array.
            && !cx.project.declares_function("map")
            && call.arguments().count() == 1
        {
            report(
                findings,
                call.syntax(),
                "`map` returns an untyped `Array`: write `target.assign(source.map(f))`",
            );
        }
    };
    for v in cx.nodes::<Var>(SyntaxKind::VAR) {
        if v.declared_type().is_some_and(|t| is_typed_array(&t)) {
            inspect(v.initializer());
        }
    }
    for a in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        let declared = match (a.op(), a.target()) {
            (Some(AssignOp::Assign), Some(Expr::Name(n))) => n
                .name()
                .and_then(|name| variable_type(cx, a.syntax(), name.text())),
            (Some(AssignOp::Assign), Some(Expr::Attribute(x)))
                if matches!(x.base(), Some(Expr::SelfExpr(_))) =>
            {
                x.name().and_then(|name| member_type(cx, name.text()))
            }
            _ => None,
        };
        if declared.is_some_and(|t| is_typed_array(&t)) {
            inspect(a.value());
        }
    }
    for r in cx.nodes::<ReturnStmt>(SyntaxKind::RETURN_STMT) {
        let returned =
            enclosing_function(r.syntax()).and_then(|f| match LambdaExpr::cast(f.clone()) {
                Some(l) => l.return_type(),
                None => Func::cast(f)?.return_type(),
            });
        if returned.is_some_and(|t| is_typed_array(&t)) {
            inspect(r.value());
        }
    }
}

fn is_typed_array(t: &Type) -> bool {
    t.names().next().is_some_and(|n| n.text() == "Array")
        && t.arguments()
            .next()
            .is_some_and(|a| a.text().trim() != "Variant")
}

/// The written type of a variable: the local one first, else the member.
fn variable_type(cx: &Context, node: &SyntaxNode, name: &str) -> Option<Type> {
    let named = |v: &Var| v.name().is_some_and(|n| n.text() == name);
    if let Some(f) = enclosing_function(node) {
        if let Some(v) = descendants_of::<Var>(&f).find(named) {
            return v.declared_type();
        }
        if let Some(p) =
            descendants_of::<Param>(&f).find(|p| p.name().is_some_and(|n| n.text() == name))
        {
            return p.declared_type();
        }
    }
    member_type(cx, name)
}

fn member_type(cx: &Context, name: &str) -> Option<Type> {
    cx.nodes::<Var>(SyntaxKind::VAR)
        .find(|v| {
            enclosing_function(v.syntax()).is_none() && v.name().is_some_and(|n| n.text() == name)
        })?
        .declared_type()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (source, line) in [
            (
                r#"func f():
	var a: Array[int] = l.map(g)
"#,
                2,
            ),
            (
                r#"var a: Array[int]
func f():
	a = l.map(g)
"#,
                3,
            ),
            (
                r#"func f(a: Array[int]):
	a = (l.map(g))
"#,
                2,
            ),
            (
                r#"func f() -> Array[int]:
	return l.map(g)
"#,
                2,
            ),
            (
                r#"var list: Array[int]
func f():
	self.list = l.map(g)
"#,
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	var a: Array = l.map(g)
"#,
            r#"func f():
	var a := l.map(g)
"#,
            r#"func f():
	var a: Array[int] = []
	a.assign(l.map(g))
"#,
            r#"func f():
	var a: Array[int] = l.filter(g)
"#,
            r#"var a: Array[int]
func f():
	var a: Array
	a = l.map(g)
"#,
            r#"func f() -> Array:
	return l.map(g)
"#,
            r#"func f():
	var a: Array[Variant] = l.map(g)
"#,
            r#"class C:
	func map(g) -> Array[int]:
		return []

func f():
	var a: Array[int] = c.map(g)
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

//! `map` returns an untyped array: assigning it to an `Array[T]` fails at run time. So does the
//! `[...]` of a ternary, or of the default of `get`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AssignOp, Assignment, AstNode, Expr, Func, LambdaExpr, ReturnStmt, Type, Var};

use super::{member_type, variable_type};
use crate::context::{Context, enclosing_function, is_call_to, receiver, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "typed-array-from-map",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let mut inspect = |value: Option<Expr>| {
        let Some(value) = value.map(strip_parens) else {
            return;
        };
        if let Some(message) = untyped_value(cx, &value) {
            report(findings, value.syntax(), message);
        }
    };
    for v in cx.nodes::<Var>(SyntaxKind::VAR) {
        if v.declared_type().is_some_and(|t| is_typed_array(&t)) {
            inspect(v.initializer());
        }
    }
    for a in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        // First: looking for the type may read every variable of the file.
        if a.value()
            .and_then(|v| untyped_value(cx, &strip_parens(v)))
            .is_none()
        {
            continue;
        }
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
        // A `return` converts the other untyped arrays, but not the result of `map`.
        let is_map =
            matches!(r.value().map(strip_parens), Some(Expr::Call(c)) if is_call_to(&c, &["map"]));
        if is_map && returned.is_some_and(|t| is_typed_array(&t)) {
            inspect(r.value());
        }
    }
}

/// Why storing this value in an `Array[T]` stops the game, if it does.
fn untyped_value(cx: &Context, value: &Expr) -> Option<&'static str> {
    match value {
        Expr::Call(call) => {
            receiver(call)?;
            let mut arguments = call.arguments();
            let (first, second) = (arguments.next(), arguments.next());
            if arguments.next().is_some() {
                return None;
            }
            // A project's own `map` or `get` may return a typed array.
            if is_call_to(call, &["map"])
                && second.is_none()
                && !cx.project.declares_function("map")
            {
                first?;
                Some("`map` returns an untyped `Array`: write `target.assign(source.map(f))`")
            } else if is_call_to(call, &["get"])
                && matches!(second.map(strip_parens), Some(Expr::Array(_)))
                && !cx.project.declares_function("get")
            {
                Some(
                    "when the key is missing, `get` returns this untyped `[]` and the game stops: \
                     test the key with `in`, then read it",
                )
            } else {
                None
            }
        }
        Expr::Ternary(ternary) => {
            let literal = |side: Option<Expr>| {
                side.is_some_and(|side| matches!(strip_parens(side), Expr::Array(_)))
            };
            match (
                literal(ternary.true_value()),
                literal(ternary.false_value()),
            ) {
                (true, true) => Some(
                    "the `[...]` of a ternary is an untyped `Array`, so this always stops the \
                     game: write an `if` and assign in each branch",
                ),
                (false, false) => None,
                _ => Some(
                    "the game stops when the ternary picks its `[...]`, an untyped `Array`: write \
                     an `if` and assign in each branch",
                ),
            }
        }
        _ => None,
    }
}

fn is_typed_array(t: &Type) -> bool {
    t.names().next().is_some_and(|n| n.text() == "Array")
        && t.arguments()
            .next()
            .is_some_and(|a| a.text().trim() != "Variant")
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
            ("func f(x):\n\tvar a: Array[int] = [1] if x else []\n", 2),
            (
                "var a: Array[int]\nfunc f(x, b):\n\ta = (b if x else [])\n",
                3,
            ),
            ("func f(d, k):\n\tvar a: Array[int] = d.get(k, [])\n", 2),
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
	var a: Array[int] = map(g)
"#,
            r#"func f():
	var a: Array[int] = grid.map(g, 2)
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
            "func f(x) -> Array[int]:\n\treturn [1] if x else []\n",
            "func f(x, b, c):\n\tvar a: Array[int] = b if x else c\n\tvar d: Array = [1] if x else []\n",
            "func f(d, k, b):\n\tvar a: Array[int] = d.get(k, b)\n\tvar c: Array[int] = d.get(k)\n",
            "func f(d, k):\n\tvar a: Array = d.get(k, [])\n\tvar b: Array[int] = d.get(k, [] as Array[int])\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

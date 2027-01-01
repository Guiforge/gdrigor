//! A function that returns several things returns a class, not a bag: a misspelled key or a wrong
//! index only fails at run time.

use gdsyntax::ast::{ArrayExpr, AstNode, BinaryExpr, BinaryOp, DictEntry, Expr, ReturnStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::serialization::is_saved;
use super::{
    enclosing_loose_virtual, expected_type, infer, is_container, is_object, or_fractions,
    returned_values, returns_of, text_keys,
};
use crate::context::{Context, called_name, enclosing_named_function, is_call_to, strip_parens};
use crate::rules::general::has_imposed_signature;
use crate::rules::{Finding, Rule, report};

pub const DICTIONARY_RETURN: Rule = Rule {
    name: "dictionary-return",
    skip_tests: false,
    check: check_dictionary,
};

pub const TUPLE_RETURN: Rule = Rule {
    name: "tuple-return",
    skip_tests: false,
    check: check_tuple,
};

/// Longer than that, it is a list.
const MAXIMUM: usize = 4;

/// An array literal that stores different things by position.
pub fn is_tuple(cx: &Context, a: &ArrayExpr) -> bool {
    (2..=MAXIMUM).contains(&a.elements().count()) && !expected_type::is_typed_list(cx, a.syntax())
}

/// Each `return`, with the first of its values that `pick` keeps.
fn returned<T>(
    cx: &Context,
    pick: impl Fn(Expr) -> Option<T>,
) -> impl Iterator<Item = (ReturnStmt, T)> {
    cx.nodes::<ReturnStmt>(SyntaxKind::RETURN_STMT)
        .filter_map(move |r| {
            let value = returned_values(&r).into_iter().find_map(&pick)?;
            Some((r, value))
        })
}

fn check_dictionary(cx: &Context, findings: &mut Vec<Finding>) {
    let objects = returned(cx, |v| match v {
        Expr::Dict(d) if is_object(cx, &d) && !is_saved(cx, &d) => Some(d),
        _ => None,
    });
    for (statement, d) in objects {
        if is_format_of_a_caller(&statement) {
            continue;
        }
        let fields: Vec<String> = text_keys(&d)
            .into_iter()
            .map(|(key, t)| match t {
                Some(t) => format!("`{key}: {t}`"),
                None => format!("`{key}`"),
            })
            .collect();
        report(
            findings,
            statement.syntax(),
            format!(
                "dictionary returned as an object: write a small typed class ({}, and any field \
                 added later)",
                fields.join(", ")
            ),
        );
    }
}

fn check_tuple(cx: &Context, findings: &mut Vec<Finding>) {
    let tuples = returned(cx, |v| match v {
        Expr::Array(a) if is_tuple(cx, &a) => Some(a),
        _ => None,
    });
    for (statement, a) in tuples {
        // The engine imposes the return type: `_get_configuration_warnings` gives a
        // `PackedStringArray`, and `Array[String]` does not compile.
        if enclosing_named_function(statement.syntax()).is_some_and(|f| has_imposed_signature(&f))
            || is_format_of_a_caller(&statement)
            || is_stored(cx, &statement)
            || is_sort_key(cx, &statement)
        {
            continue;
        }
        let types: Vec<Option<String>> = a.elements().map(|e| element_type(cx, e)).collect();
        let list = format!("Array[{}]", shared_type(&types).unwrap_or("T"));
        report(
            findings,
            statement.syntax(),
            format!(
                "{} values stored by position: write a small class with named fields, or if it is \
                 a list, declare `-> {list}`{}",
                types.len(),
                or_fractions(&list)
            ),
        );
    }
}

/// `[y, x]` compared with `<`: arrays compare value by value, a class does not.
fn is_sort_key(cx: &Context, statement: &ReturnStmt) -> bool {
    let function = enclosing_named_function(statement.syntax()).and_then(|f| f.name());
    function.is_some_and(|name| {
        let name = name.text();
        let is_ours = |e: Option<Expr>| matches!(e.map(strip_parens), Some(Expr::Call(c)) if is_call_to(&c, &[name]));
        name.contains("sort_key")
            || cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR).any(|b| {
                matches!(
                    b.op(),
                    Some(
                        BinaryOp::Less
                            | BinaryOp::Greater
                            | BinaryOp::LessEqual
                            | BinaryOp::GreaterEqual
                    )
                ) && (is_ours(b.lhs()) || is_ours(b.rhs()))
            })
    })
}

/// The engine, or a library such as a logger, calls this function and expects this shape.
fn is_format_of_a_caller(statement: &ReturnStmt) -> bool {
    let function = enclosing_named_function(statement.syntax()).and_then(|f| f.name());
    // `to_pretty` is what the logger `Log.gd` calls.
    function.is_some_and(|n| n.text() == "to_pretty")
        || enclosing_loose_virtual(statement.syntax()).is_some()
}

/// `{"with": f()}`: what `f` returns is a part of this data, often saved with it.
fn is_stored(cx: &Context, statement: &ReturnStmt) -> bool {
    let function = enclosing_named_function(statement.syntax()).and_then(|f| f.name());
    function.is_some_and(|name| {
        cx.nodes::<DictEntry>(SyntaxKind::DICT_ENTRY)
            .filter_map(|e| e.value())
            .any(|v| matches!(strip_parens(v), Expr::Call(c) if is_call_to(&c, &[name.text()])))
    })
}

/// The type that every `return` of this function gives.
pub fn returned_type(cx: &Context, f: &SyntaxNode) -> Option<String> {
    let types: Vec<_> = returns_of(f)
        .flat_map(|r| match returned_values(&r) {
            values if values.is_empty() => vec![None],
            values => values.into_iter().map(|v| element_type(cx, v)).collect(),
        })
        .collect();
    shared_type(&types)
        .filter(|t| *t != "Variant")
        .map(str::to_string)
}

/// The type the value shows, or the one returned by the project function it calls.
fn element_type(cx: &Context, e: Expr) -> Option<String> {
    if let Expr::Call(call) = &e
        && let Some(t) = called_name(call).and_then(|n| cx.project.return_type(&n))
    {
        return Some(t.to_string());
    }
    infer(e)
}

fn shared_type(types: &[Option<String>]) -> Option<&str> {
    let first = types.first()?.as_deref()?;
    let all_same = types.iter().all(|t| t.as_deref() == Some(first));
    (all_same && !is_container(first)).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{assert_marked, findings, messages};

    #[test]
    fn dictionary_return() {
        assert_marked(&DICTIONARY_RETURN, include_str!("dictionary_return.gd"));
    }

    #[test]
    fn tuple_advice_gives_the_type() {
        let calls = "func r() -> Choice:\n\treturn null\nfunc f() -> Array:\n\treturn [r(), r()]\n";
        assert_eq!(findings(&TUPLE_RETURN, calls), [4]);
        let message = &messages(&TUPLE_RETURN, "func f():\n\treturn [1, 2]\n")[0];
        assert!(
            message.contains("`-> Array[int]`, or `Array[float]`"),
            "{message}"
        );
    }

    #[test]
    fn a_tuple_stored_in_a_dictionary_is_data() {
        let source = |body: &str| format!("func f():\n\treturn [1, x]\nfunc g():\n\t{body}\n");
        for body in ["return {\"with\": f()}", "s.data = {\"with\": (self.f())}"] {
            assert_eq!(findings(&TUPLE_RETURN, &source(body)), [], "{body}");
        }
        for body in ["return {\"with\": f()[0]}", "return {f(): 1}", "return f()"] {
            assert_eq!(findings(&TUPLE_RETURN, &source(body)), [2], "{body}");
        }
    }

    #[test]
    fn tuple_return() {
        assert_marked(&TUPLE_RETURN, include_str!("tuple_return.gd"));
    }
    #[test]
    fn stays_quiet_when_a_caller_outside_chose_the_format() {
        for name in ["to_pretty", "_get_property_list"] {
            let source = format!("func {name}():\n\treturn [1, \"a\"]\n");
            assert_eq!(findings(&TUPLE_RETURN, &source), [], "{name}");
            let source = format!("func {name}():\n\treturn {{\"a\": x, \"b\": 1}}\n");
            assert_eq!(findings(&DICTIONARY_RETURN, &source), [], "{name}");
        }
        let source = "func _to_entry():\n\treturn [1, \"a\"]\n";
        assert_eq!(findings(&TUPLE_RETURN, source), [2]);
        let source = "func to_entry():\n\treturn {\"a\": x, \"b\": 1}\n";
        assert_eq!(findings(&DICTIONARY_RETURN, source), [2]);
    }

    #[test]
    fn stays_quiet_on_sort_keys() {
        for source in [
            "func _sort_key(a):\n\treturn [a.x, a.y]\n",
            "func rank(a):\n\treturn [a.x, a.y]\nfunc f(a, b):\n\treturn rank(a) < rank(b)\n",
        ] {
            assert_eq!(findings(&TUPLE_RETURN, source), [], "{source}");
        }
        let source =
            "func rank(a):\n\treturn [a.x, a.y]\nfunc f(a, b):\n\treturn rank(a) == rank(b)\n";
        assert_eq!(findings(&TUPLE_RETURN, source), [2]);
    }
}

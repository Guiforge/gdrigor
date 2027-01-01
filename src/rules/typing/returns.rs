//! A function that returns several things returns a class, not a bag: a misspelled key or a wrong
//! index only fails at run time.

use gdsyntax::ast::{ArrayExpr, AstNode, Expr, ReturnStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::serialization::is_saved;
use super::{
    enclosing_loose_virtual, expected_type, infer, is_container, is_object, or_fractions,
    returned_values, returns_of, text_keys,
};
use crate::context::{Context, called_name, enclosing_named_function, start};
use crate::rules::general::has_imposed_signature;
use crate::rules::{Finding, Rule};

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
        let fields: Vec<String> = text_keys(&d)
            .into_iter()
            .map(|(key, t)| match t {
                Some(t) => format!("`{key}: {t}`"),
                None => format!("`{key}`"),
            })
            .collect();
        findings.push(Finding {
            offset: start(statement.syntax()),
            message: format!(
                "dictionary returned as an object: write a small typed class ({})",
                fields.join(", ")
            ),
        });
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
            || enclosing_loose_virtual(statement.syntax()).is_some()
        {
            continue;
        }
        let types: Vec<Option<String>> = a.elements().map(|e| element_type(cx, e)).collect();
        let list = format!("Array[{}]", shared_type(&types).unwrap_or("T"));
        findings.push(Finding {
            offset: start(statement.syntax()),
            message: format!(
                "{} values stored by position: write a small class with named fields, or if it is \
                 a list, declare `-> {list}`{}",
                types.len(),
                or_fractions(&list)
            ),
        });
    }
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
    fn tuple_return() {
        assert_marked(&TUPLE_RETURN, include_str!("tuple_return.gd"));
    }
}

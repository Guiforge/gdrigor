//! A function that returns several things returns a class, not a bag: a misspelled key or a wrong
//! index only fails at run time.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{ArrayExpr, AstNode, Expr, ReturnStmt};

use super::{
    enclosing_loose_virtual, expected_type, infer, is_container, is_object, or_fractions,
    returned_values, text_keys,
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
        Expr::Dict(d) if is_object(cx, &d) => Some(d),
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
    use crate::testing::{findings, messages};

    #[test]
    fn dictionary_reports() {
        let source = "func f():\n\treturn {\"a\": 1, \"b\": x}\nfunc g() -> Dictionary:\n\treturn ({a = 1, b = 2})\n";
        assert_eq!(findings(&DICTIONARY_RETURN, source), [2, 4]);
    }

    #[test]
    fn dictionary_stays_quiet() {
        // A single key, a typed table, a virtual method, computed keys.
        let source = "func f():\n\treturn {\"a\": 1}\nfunc g() -> Dictionary[String, int]:\n\treturn {\"a\": 1, \"b\": 2}\nfunc _get_state() -> Dictionary:\n\treturn {\"a\": 1, \"b\": 2}\nfunc h():\n\treturn {R.GOLD: 1, R.WOOD: 2}\n";
        assert_eq!(findings(&DICTIONARY_RETURN, source), []);
    }

    #[test]
    fn tuple_reports() {
        let source = "func f():\n\treturn [a, 2]\nfunc g() -> Array:\n\treturn [a, b, 3, 4]\n";
        assert_eq!(findings(&TUPLE_RETURN, source), [2, 4]);
        let calls = "func r() -> Choice:\n\treturn null\nfunc f() -> Array:\n\treturn [r(), r()]\n";
        assert_eq!(findings(&TUPLE_RETURN, calls), [4]);
        let message = &messages(&TUPLE_RETURN, "func f():\n\treturn [1, 2]\n")[0];
        assert!(
            message.contains("`-> Array[int]`, or `Array[float]`"),
            "{message}"
        );
    }

    #[test]
    fn tuple_stays_quiet() {
        // A typed list, one value, a long list, a virtual method, a packed array.
        let source = "func f() -> Array[Vector2i]:\n\treturn [a, b]\nfunc g():\n\treturn [a]\nfunc h():\n\treturn [1, 2, 3, 4, 5]\nfunc _structured_text_parser(a, t):\n\treturn [a, t]\nfunc i() -> PackedInt32Array:\n\treturn [1, 2]\n";
        assert_eq!(findings(&TUPLE_RETURN, source), []);
        // The engine declares `-> PackedStringArray`: no other type compiles.
        let source = "func _get_configuration_warnings():\n\treturn [\"a\", \"b\"]\n";
        assert_eq!(findings(&TUPLE_RETURN, source), []);
    }
}

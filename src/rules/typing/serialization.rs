//! The passage between a class and its data: `from_data(d) -> Report` and `to_data()`. There the
//! dictionary is the saved format, not an object in disguise. Shapes decide, never function names.

use gdsyntax::ast::{AstNode, Class, DictExpr, Expr, Func, NameRef, Param};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{is_returned, text_key, type_name};
use crate::context::{Context, called_name, enclosing_function, is_local, receiver, strip_parens};

/// The static function around the node, if it returns its own class.
pub fn enclosing_loader(cx: &Context, node: &SyntaxNode) -> Option<Func> {
    let function = enclosing_function(node)
        .and_then(Func::cast)
        .filter(Func::is_static)?;
    let class_name = match function.syntax().ancestors().find_map(Class::cast) {
        Some(c) => c.name(),
        None => cx.tree.file().class_name()?.name(),
    }?;
    let returned = function.return_type()?.names().last()?;
    (returned.text() == class_name.text()).then_some(function)
}

/// A parameter of a loading function, or a variable taken from one.
pub fn is_loaded_data(cx: &Context, holder: &SyntaxNode) -> bool {
    let Some(function) = enclosing_loader(cx, holder) else {
        return false;
    };
    if holder.kind() == SyntaxKind::PARAM {
        return true;
    }
    let data: Vec<String> = function
        .params()
        .into_iter()
        .flat_map(|l| l.params().collect::<Vec<Param>>())
        .filter(|p| {
            p.declared_type()
                .is_some_and(|t| type_name(&t) == "Dictionary")
        })
        .filter_map(|p| Some(p.name()?.text().to_string()))
        .collect();
    holder.children().find_map(Expr::cast).is_some_and(|v| {
        let mut names = v.syntax().descendants().filter_map(NameRef::cast);
        names.any(|n| {
            n.name()
                .is_some_and(|token| data.iter().any(|d| d == token.text()))
        })
    })
}

/// A returned dictionary where each value is the field named by its key.
pub fn writes_own_fields(cx: &Context, d: &DictExpr) -> bool {
    let Some(function) = enclosing_function(d.syntax()) else {
        return false;
    };
    is_returned(d.syntax())
        && d.entries().next().is_some()
        && d.entries().all(|e| {
            text_key(&e)
                .zip(e.value())
                .is_some_and(|(key, value)| is_own_field(cx, &function, &key, value))
        })
}

/// `x`, `self.x`, its copy, or its own data when it is an object or a list of objects.
fn is_own_field(cx: &Context, function: &SyntaxNode, key: &str, value: Expr) -> bool {
    match strip_parens(value) {
        Expr::Name(n) => {
            n.name().is_some_and(|name| name.text() == key) && !is_local(function, key)
        }
        Expr::Attribute(a) => {
            matches!(a.base(), Some(Expr::SelfExpr(_)))
                && a.name().is_some_and(|name| name.text() == key)
        }
        Expr::Call(call) => {
            receiver(&call).is_some_and(|r| is_own_field(cx, function, key, r))
                && called_name(&call).is_some_and(|n| {
                    let mut return_types = cx
                        .project
                        .declarations_of(&n)
                        .filter_map(|(_, d)| d.declared_type.as_ref());
                    matches!(n.as_str(), "duplicate" | "map")
                        || return_types.any(|t| t.starts_with("Dictionary"))
                })
        }
        // An object that may be missing: `{} if x == null else x.to_data()`.
        Expr::Ternary(t) => [t.true_value(), t.false_value()]
            .into_iter()
            .flatten()
            .all(|v| is_nothing(&v) || is_own_field(cx, function, key, v)),
        _ => false,
    }
}

fn is_nothing(e: &Expr) -> bool {
    match e {
        Expr::Dict(d) => d.entries().next().is_none(),
        Expr::Literal(l) => l.value() == Some(LiteralValue::Null),
        _ => false,
    }
}

// What must stay quiet is in `well_typed.gd`.
#[cfg(test)]
mod tests {
    use crate::rules::typing::{
        annotations, dictionary_as_object, parameter_read_by_keys, returns,
    };
    use crate::testing::findings;

    #[test]
    fn loading() {
        let source = |header: &str| {
            format!(
                r#"class_name Report
{header}:
	var r := Report.new()
	r.a = d["a"] + d["c"]
	return r
"#
            )
        };
        let loader = source("static func from_data(d: Dictionary) -> Report");
        assert_eq!(findings(&parameter_read_by_keys::RULE, &loader), []);
        // Not static, or not its own class.
        for header in [
            "func from_data(d: Dictionary) -> Report",
            "static func from_data(d: Dictionary) -> City",
        ] {
            assert_eq!(
                findings(&parameter_read_by_keys::RULE, &source(header)),
                [2]
            );
        }
        // A working dictionary that does not come from the data.
        let source = r#"class_name Report
static func from_data(d: Dictionary, c: String) -> Report:
	var x: Dictionary = d["x"]
	var y: Dictionary = elsewhere(c)
	return null
"#;
        assert_eq!(findings(&annotations::UNTYPED_DICTIONARY, source), [4]);
    }

    #[test]
    fn saving() {
        let source = |values: &str| {
            format!(
                r#"var a: int
var o: Report
func other(o: Report) -> Array[int]:
	return l
func to_data(x: int) -> Dictionary:
	return {{{values}}}
"#
            )
        };
        let saved = source("\"a\": a, \"o\": null if a else o");
        assert_eq!(findings(&returns::DICTIONARY_RETURN, &saved), []);
        // Another value, another field, a parameter, a computation, an object left out.
        for values in [
            "\"a\": a, \"b\": 2",
            "\"a\": a, \"b\": a",
            "\"a\": a, \"b\": self.a",
            "\"a\": a, \"x\": x",
            "\"a\": a, \"o\": o.other()",
            "\"a\": a, \"o\": 0 if a else o",
            "\"a\": a, \"o\": {\"z\": 1} if a else o",
        ] {
            assert_eq!(
                findings(&returns::DICTIONARY_RETURN, &source(values)),
                [6],
                "{values}"
            );
        }
        // Nothing written, or a dictionary that goes elsewhere than in a `return`.
        assert_eq!(findings(&annotations::UNTYPED_DICTIONARY, &source("")), [5]);
        let source = r#"var a: int
var b: int
func f() -> void:
	var d := {"a": a, "b": b}
func g() -> Dictionary:
	return {"z": l.map(func(d) -> Dictionary: return h(d))}
"#;
        assert_eq!(findings(&dictionary_as_object::RULE, source), [4]);
        assert_eq!(findings(&annotations::UNTYPED_DICTIONARY, source), [5, 6]);
    }
}

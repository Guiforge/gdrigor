//! The passage between a class and its data: `from_data(d) -> Report` and `to_data()`. There the
//! dictionary is the saved format, not an object in disguise.

use gdsyntax::ast::{AstNode, Class, DictExpr, Expr, Func, NameRef, Param};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::dictionary_as_object::EXPORTS;
use super::{is_returned, text_key, type_name};
use crate::context::{
    Context, called_name, enclosing_function, enclosing_named_function, is_call_to, is_local,
    receiver, strip_parens,
};
use crate::project::Declaration;

/// The usual names, without a leading `_`, of functions that write a class as data.
const SAVERS: &[&str] = &[
    "get_config",
    "get_save_data",
    "save",
    "serialize",
    "to_data",
    "to_dict",
    "to_dictionary",
    "to_json",
];

/// The same for functions that read it back.
const LOADERS: &[&str] = &[
    "deserialize",
    "from_data",
    "from_dict",
    "from_dictionary",
    "from_json",
    "set_config",
];

/// In a function that writes a class as data.
pub fn is_in_saver(cx: &Context, node: &SyntaxNode) -> bool {
    let name = enclosing_named_function(node).and_then(|f| f.name());
    name.is_some_and(|name| {
        let usual = name.text().trim_start_matches('_');
        SAVERS.contains(&usual) || usual.starts_with("save_") || is_result_exported(cx, name.text())
    })
}

/// The dictionary is written as data, or returned by an override: its parent returns a
/// `Dictionary`, and Godot refuses a class there.
pub fn is_saved(cx: &Context, d: &DictExpr) -> bool {
    let is_text = |value: Expr| match strip_parens(value) {
        Expr::Call(call) => is_call_to(&call, &["var_to_str"]),
        _ => false,
    };
    let parent = || overridden(cx, d.syntax())?.declared_type.as_deref();
    is_in_saver(cx, d.syntax())
        || d.entries().filter_map(|e| e.value()).any(is_text)
        || is_returned(d.syntax()) && parent().is_some_and(|t| t.starts_with("Dictionary"))
}

/// `JSON.stringify(results())`: what `results` builds is data.
fn is_result_exported(cx: &Context, function: &str) -> bool {
    cx.calls(EXPORTS)
        .flat_map(|export| export.arguments().collect::<Vec<_>>())
        .any(|e| matches!(strip_parens(e), Expr::Call(call) if is_call_to(&call, &[function])))
}

/// The method of a parent script that the function around the node overrides.
pub fn overridden<'a>(cx: &Context<'a>, node: &SyntaxNode) -> Option<&'a Declaration> {
    let function = enclosing_function(node).and_then(Func::cast)?;
    // The methods of an inner class override those of another parent.
    if function
        .syntax()
        .ancestors()
        .any(|a| a.kind() == SyntaxKind::CLASS)
    {
        return None;
    }
    cx.project.overridden(cx.file, function.name()?.text())
}

/// The function around the node, if it reads data: a static one that returns its own class, or one
/// of the usual names.
pub fn enclosing_loader(cx: &Context, node: &SyntaxNode) -> Option<Func> {
    let function = enclosing_function(node).and_then(Func::cast)?;
    let name = function.name()?;
    let usual = name.text().trim_start_matches('_').to_lowercase();
    if LOADERS.contains(&usual.as_str()) || usual.starts_with("load_") {
        return Some(function);
    }
    if !function.is_static() {
        return None;
    }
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
    use crate::testing::{findings, project_findings};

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
            "func read(d: Dictionary) -> Report",
            "static func read(d: Dictionary) -> City",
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
func report(x: int) -> Dictionary:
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

    #[test]
    fn functions_named_after_saving() {
        let source = |name: &str| {
            format!(
                r#"func {name}():
	l.append({{"a": x.a, "b": x.b}})
	return {{"a": x.a, "b": 1}}
"#
            )
        };
        for name in ["serialize", "_to_dict", "get_config", "save", "save_game"] {
            let source = source(name);
            assert_eq!(findings(&dictionary_as_object::RULE, &source), [], "{name}");
            assert_eq!(findings(&returns::DICTIONARY_RETURN, &source), [], "{name}");
        }
        for name in ["serializer", "saved_places"] {
            let source = source(name);
            assert_eq!(findings(&dictionary_as_object::RULE, &source), [2]);
            assert_eq!(findings(&returns::DICTIONARY_RETURN, &source), [3]);
        }
        // `var_to_str` writes data, whatever the function is called.
        let source = "func f():\n\treturn {\"a\": var_to_str(x.a), \"b\": 1}\n";
        assert_eq!(findings(&returns::DICTIONARY_RETURN, source), []);
    }

    #[test]
    fn functions_named_after_loading() {
        for name in [
            "deserialize",
            "_from_json",
            "from_JSON",
            "set_config",
            "load_layer",
        ] {
            let source = format!("func {name}(d: Dictionary):\n\ta = d.a\n\tb = d.b\n");
            for rule in [
                &parameter_read_by_keys::RULE,
                &annotations::UNTYPED_DICTIONARY,
            ] {
                assert_eq!(findings(rule, &source), [], "{name} {}", rule.name);
            }
        }
    }

    #[test]
    fn optional_keys_are_data() {
        let reads = |body: &str| {
            let source = format!("func f(d: Dictionary):\n\t{body}\n");
            assert_eq!(findings(&annotations::UNTYPED_DICTIONARY, &source), []);
            findings(&parameter_read_by_keys::RULE, &source)
        };
        assert_eq!(reads("g(d.get(\"a\", 1), d.get(\"b\", 2), d.c)"), []);
        assert_eq!(
            reads("if d.has(\"a\") and d.has(\"b\"):\n\t\tg(d.a, d.b)"),
            []
        );
        assert_eq!(reads("g(d.get(\"a\", 1), d.b)"), [1]);
        assert_eq!(reads("g(d.get(\"a\"), d.get(\"b\"))"), [1]);
    }

    /// Godot refuses an override that takes or returns a class instead of a `Dictionary`.
    #[test]
    fn overrides() {
        let base = "class_name Base\nfunc f(p: Dictionary) -> Dictionary:\n\treturn p\nfunc g(p):\n\tpass\n";
        let middle = "class_name Middle\nextends Base\n";
        for (parent, returned, read) in [
            ("Base", vec![], vec![4]),
            ("Middle", vec![], vec![4]),
            ("\"res://base.gd\"", vec![], vec![4]),
            ("Node", vec![3], vec![2, 4]),
        ] {
            let source = format!(
                "extends {parent}\nfunc f(p: Dictionary) -> Dictionary:\n\treturn {{\"a\": p.a, \"b\": p.b}}\nfunc g(p):\n\tprint(p[\"a\"], p[\"b\"])\n"
            );
            let files = [
                ("a.gd", source.as_str()),
                ("base.gd", base),
                ("middle.gd", middle),
            ];
            let lines = |rule| -> Vec<usize> {
                let found = project_findings(rule, &files);
                found.into_iter().map(|(_, line)| line).collect()
            };
            assert_eq!(lines(&returns::DICTIONARY_RETURN), returned, "{parent}");
            assert_eq!(lines(&parameter_read_by_keys::RULE), read, "{parent}");
        }
    }
}

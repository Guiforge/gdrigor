//! Written types that let anything through. One reading of each type serves five rules.

use std::collections::HashSet;

use gdsyntax::ast::{
    AstNode, BinaryExpr, BinaryOp, CallExpr, Const, DictExpr, Expr, Func, Param, Type,
    TypeTestExpr, Var,
};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::dictionary_as_object::is_exported;
use super::expected_type::{is_typed_source, name_and_type};
use super::parameter_read_by_keys::keys_read;
use super::serialization::{is_in_saver, is_loaded_data, writes_own_fields};
use super::{
    common_type, enclosing_loose_virtual, infer, is_container, is_loose_virtual, is_object,
    or_fractions, returns, returns_any, shares_its_name, type_name,
};
use crate::context::{
    Context, called_name, code, enclosing_function, is_call_to, is_name, receiver_code, same_code,
    start, strip_parens, strip_self,
};
use crate::rules::{Finding, Rule, report};

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Array,
    Dictionary,
    VariantValue,
    NestedContainer,
    Variant,
}

/// Methods of the classes of Godot 4.8 that return a `Dictionary` or a bare `Array`, one per line.
const ENGINE_RETURNS: &str = include_str!("engine_returns.txt");

/// The others: typed arrays of dictionaries, and parsed JSON.
const ENGINE_METHODS: &[&str] = &[
    "get_global_class_list",
    "get_incoming_connections",
    "get_method_list",
    "get_property_list",
    "get_signal_connection_list",
    "get_signal_list",
    "intersect_shape",
    "parse_string",
];

/// Engine methods whose result is a bare `Array`.
const ENGINE_ARRAYS: &[&str] = &[
    "get_bound_arguments",
    "get_connections",
    "get_stack",
    "keys",
    "map",
    "values",
];

macro_rules! rule {
    ($constant:ident, $name:literal, $fault:ident) => {
        pub const $constant: Rule = Rule {
            name: $name,
            skip_tests: false,
            check: |cx, findings| check(cx, findings, Fault::$fault),
        };
    };
}

rule!(UNTYPED_ARRAY, "untyped-array", Array);
rule!(UNTYPED_DICTIONARY, "untyped-dictionary", Dictionary);
rule!(VARIANT_VALUE, "variant-dictionary-value", VariantValue);
rule!(
    NESTED_CONTAINER,
    "untyped-nested-container",
    NestedContainer
);
rule!(EXPLICIT_VARIANT, "explicit-variant", Variant);

fn classify(t: &Type) -> Option<Fault> {
    let args: Vec<String> = t.arguments().map(|a| type_name(&a)).collect();
    match type_name(t).as_str() {
        "Variant" => Some(Fault::Variant),
        "Array" => match args.first() {
            None => Some(Fault::Array),
            // `Array[Variant]` is written on purpose.
            Some(a) if a == "Variant" => None,
            Some(a) if is_container(a) => Some(Fault::NestedContainer),
            Some(_) => None,
        },
        "Dictionary" => match args.as_slice() {
            [k, v] if k != "Variant" || v != "Variant" => {
                if is_container(k) || is_container(v) {
                    Some(Fault::NestedContainer)
                } else if v == "Variant" {
                    Some(Fault::VariantValue)
                } else {
                    (k == "Variant").then_some(Fault::Dictionary)
                }
            }
            [_, _] => None,
            _ => Some(Fault::Dictionary),
        },
        _ => None,
    }
}

fn advice(fault: Fault, t: &Type, inferred: Option<&str>) -> String {
    let written = t.text().trim().to_string();
    let or_inferred = |general: &str| match inferred {
        Some(precise) => format!("write `{precise}`"),
        None => general.to_string(),
    };
    match fault {
        Fault::Array => format!(
            "untyped `{written}`: {}",
            or_inferred("write `Array[T]` (`Array[City]`), or a class if the positions differ")
        ),
        Fault::Dictionary => format!(
            "untyped `{written}`: {}",
            or_inferred("write `Dictionary[K, T]` for a table, a small class for an object")
        ),
        Fault::VariantValue => {
            format!("`{written}` accepts any value: write the type of the values, or a small class")
        }
        Fault::NestedContainer => {
            let typed = if type_name(t) == "Array" {
                "Array[SomeClass]".to_string()
            } else {
                let key = t
                    .arguments()
                    .next()
                    .map(|a| type_name(&a))
                    .filter(|k| !is_container(k))
                    .unwrap_or_else(|| "SomeClass".to_string());
                format!("Dictionary[{key}, SomeClass]")
            };
            // A constant holds no object, and misreads packed arrays: `packed-array-in-constant`.
            let in_constant = t
                .syntax()
                .parent()
                .is_some_and(|p| p.kind() == SyntaxKind::CONST);
            let first = if in_constant {
                "make it a `static var`, then "
            } else {
                ""
            };
            format!(
                "`{written}` leaves its content untyped, and Godot refuses nested typed \
                 containers: {first}write `{typed}` with a small class (or a `PackedInt32Array` for \
                 lists of integers)"
            )
        }
        Fault::Variant => "`Variant` accepts anything: write the precise type".to_string(),
    }
}

/// `x as Array[T]` fails at run time when `x` is an untyped container (checked in 4.8).
fn cast_advice(t: &Type) -> String {
    let (typed, source, copy) = if type_name(t) == "Array" {
        ("Array[T]", "array", "list")
    } else {
        ("Dictionary[K, T]", "dictionary", "table")
    };
    format!(
        "`as {}` gives no content type: type the source (or write a small class); `as {typed}` \
         crashes on an untyped {source}, copy it with `{copy}.assign(x)`",
        t.text().trim()
    )
}

/// `Array[int]` or `Dictionary[String, int]`, read from a literal or a call to the project.
fn inferred_type(cx: &Context, value: Option<Expr>) -> Option<String> {
    let is_plain = |t: &String| !is_container(t);
    match strip_parens(value?) {
        Expr::Array(a) => common_type(a.elements().map(Some))
            .filter(is_plain)
            .map(|t| format!("Array[{t}]")),
        Expr::Dict(d) => {
            let key = common_type(d.entries().map(|e| e.key())).filter(is_plain)?;
            let value = common_type(d.entries().map(|e| e.value())).filter(is_plain)?;
            Some(format!("Dictionary[{key}, {value}]"))
        }
        Expr::Call(call) => cx
            .project
            .return_type(&called_name(&call)?)
            .filter(|t| t.ends_with(']') && !t.contains("Variant"))
            .map(str::to_string),
        _ => None,
    }
}

/// The value comes from an engine method, and no project function shares its name.
fn is_from_engine(cx: &Context, value: Expr) -> bool {
    match strip_parens(value) {
        // `get_stack()[0]` is a dictionary.
        Expr::Subscript(s) => {
            matches!(s.base(), Some(Expr::Call(c)) if is_call_to(&c, &["get_stack"]))
        }
        Expr::Call(call) => called_name(&call).is_some_and(|n| {
            (ENGINE_METHODS.contains(&n.as_str()) || ENGINE_RETURNS.lines().any(|m| m == n))
                && cx.project.return_type(&n).is_none()
                && !is_own_function(cx, &call, &n)
        }),
        // `json.data`, unless it is the `data` of a project class.
        Expr::Attribute(a) => {
            a.name().is_some_and(|n| n.text() == "data")
                && cx.writes("JSON")
                && cx.project.declarations_of("data").next().is_none()
        }
        _ => false,
    }
}

/// `get_names()` in a script that declares it: the project can give it a type.
fn is_own_function(cx: &Context, call: &CallExpr, name: &str) -> bool {
    receiver_code(call).is_none_or(|r| r == "self")
        && cx.declarations().iter().any(|d| d.name == name)
}

fn is_engine_array(cx: &Context, value: &Expr) -> bool {
    matches!(value, Expr::Call(call) if called_name(call).is_some_and(|n| {
        ENGINE_ARRAYS.contains(&n.as_str()) && cx.project.return_type(&n).is_none()
    }))
}

/// Under `if data is Dictionary:`, the value was a `Variant`, such as parsed JSON: nothing says
/// what it contains.
fn is_type_tested(value: &Expr) -> bool {
    enclosing_function(value.syntax())
        .iter()
        .flat_map(SyntaxNode::descendants)
        .filter_map(TypeTestExpr::cast)
        .filter_map(|test| test.operand())
        .any(|operand| same_code(operand.syntax(), value.syntax()))
}

/// `arrays.resize(Mesh.ARRAY_MAX)`: each position has its own type, and the engine wants a bare
/// `Array`.
fn is_mesh_array(cx: &Context, holder: &SyntaxNode) -> bool {
    let Some((name, _)) = name_and_type(holder) else {
        return false;
    };
    let function = enclosing_function(holder);
    cx.writes("ARRAY_MAX")
        && cx.calls(&["resize"]).any(|call| {
            receiver_code(&call).is_some_and(|r| strip_self(&r) == name.text())
                && call
                    .arguments()
                    .any(|a| code(a.syntax()).ends_with("ARRAY_MAX"))
                && (function.is_none() || enclosing_function(call.syntax()) == function)
        })
}

/// The value given to a variable, a constant or a parameter, parentheses aside.
fn value_of(holder: &SyntaxNode) -> Option<Expr> {
    holder.children().find_map(Expr::cast).map(strip_parens)
}

/// A parameter of this file, or a member of the project, declared as a `Variant`.
fn is_variant(cx: &Context, e: Expr) -> bool {
    let name = match strip_parens(e) {
        Expr::Name(n) => n.name(),
        Expr::Attribute(a) => a.name(),
        _ => None,
    };
    name.is_some_and(|name| {
        cx.nodes::<Param>(SyntaxKind::PARAM).any(|p| {
            p.name().is_some_and(|n| n.text() == name.text())
                && p.declared_type()
                    .is_some_and(|t| type_name(&t) == "Variant")
        }) || cx
            .project
            .declarations_of(name.text())
            .any(|(_, d)| d.declared_type.as_deref() == Some("Variant"))
    })
}

/// The code tests the type of this `Variant`, whether it is null or equal to another `Variant`, or
/// whether it is still alive: its type really varies, or it is a node that may be freed, and a
/// `Node` type would crash.
fn is_narrowed(cx: &Context, holder: &SyntaxNode) -> bool {
    // A member can be tested anywhere in the file.
    let scope = enclosing_function(holder).or_else(|| holder.ancestors().last());
    let (Some(scope), Some((name, _))) = (scope, name_and_type(holder)) else {
        return false;
    };
    let is_named = |e: Option<Expr>| {
        matches!(e.map(strip_parens), Some(Expr::Name(n))
            if n.name().is_some_and(|token| token.text() == name.text()))
    };
    let is_open = |e: Expr| is_null(e.clone()) || is_variant(cx, e);
    scope.descendants().any(|n| match n.kind() {
        SyntaxKind::TYPE_TEST => TypeTestExpr::cast(n).is_some_and(|t| is_named(t.operand())),
        SyntaxKind::CALL => CallExpr::cast(n).is_some_and(|call| {
            is_call_to(&call, &["typeof", "is_instance_valid"]) && is_named(call.arguments().next())
        }),
        SyntaxKind::BINARY_EXPR => BinaryExpr::cast(n).is_some_and(|b| {
            matches!(b.op(), Some(BinaryOp::Equal | BinaryOp::NotEqual))
                && (is_named(b.lhs()) && b.rhs().is_some_and(is_open)
                    || is_named(b.rhs()) && b.lhs().is_some_and(is_open))
        }),
        _ => false,
    })
}

fn is_null(e: Expr) -> bool {
    matches!(e, Expr::Literal(l) if l.value() == Some(LiteralValue::Null))
}

/// `Variant` is the right type: the value varies, or nothing proves that it does not.
fn is_fair_variant(cx: &Context, holder: &SyntaxNode) -> bool {
    match holder.kind() {
        // Only the callers know what a parameter receives.
        SyntaxKind::PARAM => true,
        // Another function of this name may be an override that returns something else.
        SyntaxKind::RETURN_TYPE => holder.parent().is_none_or(|f| {
            let name = Func::cast(f.clone()).and_then(|f| f.name());
            name.is_some_and(|n| cx.project.declarations_of(n.text()).count() > 1)
                || returns::returned_type(cx, &f).is_none()
        }),
        SyntaxKind::VAR => {
            let value = value_of(holder);
            // A value or nothing: `GDScript` has no other way to write an `int` that may be missing.
            is_narrowed(cx, holder)
                || value.is_some_and(|v| {
                    is_null(v.clone()) || is_variant(cx, v.clone()) || gives_variant(cx, v)
                })
        }
        // `for x: Variant in list` is honest when nothing says what an untyped `list` holds.
        SyntaxKind::FOR_STMT => {
            is_narrowed(cx, holder)
                || !value_of(holder).is_some_and(|list| {
                    inferred_type(cx, Some(list.clone())).is_some() || is_typed_source(cx, &list)
                })
        }
        _ => false,
    }
}

/// A call that returns a `Variant`, or an engine method: most return a precise type, but nobody
/// writes `Variant` for these.
fn gives_variant(cx: &Context, value: Expr) -> bool {
    let value = match strip_parens(value) {
        Expr::Await(a) => a.operand(),
        value => Some(value),
    };
    let Some(value @ Expr::Call(call)) = &value else {
        return false;
    };
    called_name(call).is_some_and(|n| match n.as_str() {
        _ if cx.project.declares_function(&n) => cx.project.return_type(&n) == Some("Variant"),
        // `get(k)` gives the value or nothing; with a default, the type can be written.
        "get" => call.arguments().count() == 1,
        // A copy has the type of the original.
        "duplicate" => false,
        _ => infer(value.clone()).is_none(),
    })
}

/// `list.sort_custom(func(a: Dictionary, b: Dictionary): ...)`: the type of `list` decides, and a
/// more precise one here fails at run time.
fn is_callback_parameter(holder: &SyntaxNode) -> bool {
    let lambda = holder.parent().and_then(|list| list.parent());
    lambda.is_some_and(|l| {
        l.kind() == SyntaxKind::LAMBDA
            && l.parent().is_some_and(|p| p.kind() == SyntaxKind::ARG_LIST)
    })
}

/// The type is accounted for: imposed by the engine, or reported by a more precise rule.
fn is_covered(cx: &Context, t: &Type, holder: &SyntaxNode, fault: Fault) -> bool {
    let may_be_data = matches!(fault, Fault::Dictionary | Fault::VariantValue);
    if may_be_data && is_loaded_data(cx, holder)
        || may_be_data && holder.kind() == SyntaxKind::PARAM && shares_its_name(cx, holder)
        || fault == Fault::Variant && is_fair_variant(cx, holder)
    {
        return true;
    }
    let is_array = type_name(t) == "Array";
    match holder.kind() {
        // A typed loop variable refuses the untyped elements of the list (checked in 4.8).
        SyntaxKind::FOR_STMT if matches!(fault, Fault::Array | Fault::Dictionary) => true,
        SyntaxKind::PARAM => Param::cast(holder.clone()).is_some_and(|p| {
            let function = holder.parent().and_then(|list| list.parent());
            // Godot refuses a typed `...rest: Array`.
            p.is_rest()
                || function
                    .and_then(Func::cast)
                    .is_some_and(|f| is_loose_virtual(&f))
                || !is_array && keys_read(cx, &p).is_some()
                || is_callback_parameter(holder)
                || is_array && is_called_by_javascript(cx, holder)
        }),
        SyntaxKind::RETURN_TYPE => holder
            .parent()
            .is_some_and(|f| is_covered_return(cx, &f, is_array, may_be_data)),
        _ => {
            // The list a virtual method builds before returning it.
            let is_for_engine = fault == Fault::NestedContainer
                && enclosing_loose_virtual(holder)
                    .and_then(|f| f.return_type())
                    .is_some_and(|r| r.text().trim() == t.text().trim());
            is_for_engine
                || is_array && is_mesh_array(cx, holder)
                || is_exported(cx, holder)
                || fault == Fault::NestedContainer && is_in_saver(cx, holder)
                || value_of(holder).is_some_and(|v| match v {
                    Expr::Dict(d) => !is_array && is_object(cx, &d),
                    v => {
                        is_type_tested(&v)
                            || is_array && is_engine_array(cx, &v)
                            || is_from_engine(cx, v)
                    }
                })
        }
    }
}

/// `JavaScriptBridge.create_callback(f)`: JavaScript gives `f` a bare `Array`.
fn is_called_by_javascript(cx: &Context, parameter: &SyntaxNode) -> bool {
    let Some(function) = enclosing_function(parameter) else {
        return false;
    };
    let name = Func::cast(function.clone()).and_then(|f| f.name());
    cx.calls(&["create_callback"])
        .filter_map(|c| c.arguments().next())
        .any(|a| {
            a.syntax() == &function
                || name
                    .as_ref()
                    .is_some_and(|n| strip_self(&code(a.syntax())) == n.text())
        })
}

/// See `is_covered`, for what the function or lambda `f` returns.
fn is_covered_return(cx: &Context, f: &SyntaxNode, is_array: bool, may_be_data: bool) -> bool {
    Func::cast(f.clone()).is_some_and(|f| is_loose_virtual(&f))
        || returns_any(f, |e| match e {
            Expr::Dict(d) => !is_array && (is_object(cx, &d) || writes_own_fields(cx, &d)),
            Expr::Array(a) => is_array && returns::is_tuple(cx, &a),
            e => is_array && is_engine_array(cx, &e) || is_from_engine(cx, e),
        })
        // `"duels": duels.map(func(d: Duel) -> Dictionary: return d.to_data())`
        || may_be_data
            && f.ancestors()
                .filter_map(DictExpr::cast)
                .any(|d| writes_own_fields(cx, &d))
}

fn check(cx: &Context, findings: &mut Vec<Finding>, wanted: Fault) {
    if wanted == Fault::Dictionary && cx.project.is_before_4(4) {
        return;
    }
    let mut nested = HashSet::new();
    for t in cx.nodes::<Type>(SyntaxKind::TYPE) {
        if classify(&t) != Some(wanted) {
            continue;
        }
        let Some(holder) = t.syntax().parent() else {
            continue;
        };
        // A type argument is judged with its container, and `is Array` is a fair test.
        if matches!(holder.kind(), SyntaxKind::TYPE_ARGS | SyntaxKind::TYPE_TEST)
            || is_covered(cx, &t, &holder, wanted)
            // The same small class replaces them all.
            || wanted == Fault::NestedContainer && !nested.insert(code(t.syntax()))
        {
            continue;
        }
        let message = if holder.kind() == SyntaxKind::CAST && wanted != Fault::Variant {
            cast_advice(&t)
        } else {
            // The expression of a `for` is the list, not the value of the variable.
            let value = (holder.kind() != SyntaxKind::FOR_STMT)
                .then(|| value_of(&holder))
                .flatten();
            // Anything but a literal may be untyped, and assigning it would crash.
            let may_be_untyped = value
                .as_ref()
                .is_some_and(|v| !matches!(v, Expr::Array(_) | Expr::Dict(_) | Expr::Literal(_)));
            let inferred = inferred_type(cx, value);
            let mut message = advice(wanted, &t, inferred.as_deref());
            if may_be_untyped && matches!(wanted, Fault::Array | Fault::Dictionary) {
                message.push_str("; if the source is untyped, copy it with `assign()`");
            } else if holder.kind() != SyntaxKind::CONST {
                message.push_str(&inferred.map(|t| or_fractions(&t)).unwrap_or_default());
                if matches!(wanted, Fault::Array | Fault::Dictionary) {
                    message.push_str(refuses_untyped(&holder));
                }
            }
            message
        };
        report(findings, t.syntax(), message);
    }
    if matches!(wanted, Fault::Array | Fault::Dictionary) {
        check_untyped_literals(cx, findings, wanted);
    }
}

/// Once typed, a parameter, a member or a function refuses an untyped value at run time (checked in
/// 4.8).
fn refuses_untyped(holder: &SyntaxNode) -> &'static str {
    if holder.kind() == SyntaxKind::RETURN_TYPE
        && holder.parent().is_some_and(|f| returns_bare_variable(&f))
    {
        return "; type the returned variable too";
    }
    let is_member = holder.kind() == SyntaxKind::VAR && enclosing_function(holder).is_none();
    if is_member || holder.kind() == SyntaxKind::PARAM {
        "; type what it receives too, or copy it with `assign()`"
    } else {
        ""
    }
}

/// `var l = []` then `return l`: with `var l := []`, Godot converts the value.
fn returns_bare_variable(f: &SyntaxNode) -> bool {
    returns_any(f, |e| {
        f.descendants().filter_map(Var::cast).any(|v| {
            v.declared_type().is_none()
                && !v.is_inferred()
                && v.name().is_some_and(|n| is_name(&e, n.text()))
        })
    })
}

/// With `:=`, or a `const` or parameter without a type, a literal gives an untyped container.
fn check_untyped_literals(cx: &Context, findings: &mut Vec<Finding>, wanted: Fault) {
    let variables = cx
        .nodes::<Var>(SyntaxKind::VAR)
        .filter(Var::is_inferred)
        .map(|v| v.syntax().clone());
    let parameters = cx
        .nodes::<Param>(SyntaxKind::PARAM)
        .filter(|p| p.declared_type().is_none())
        .map(|p| p.syntax().clone());
    let constants = cx
        .nodes::<Const>(SyntaxKind::CONST)
        .filter(|c| c.declared_type().is_none())
        .map(|c| c.syntax().clone());
    for holder in variables.chain(parameters).chain(constants) {
        let Some(value) = holder.children().find_map(Expr::cast) else {
            continue;
        };
        let (container, general) = match (wanted, strip_parens(value.clone())) {
            (Fault::Array, Expr::Array(_)) if !is_mesh_array(cx, &holder) => {
                ("Array", "write `: Array[T] =`")
            }
            (Fault::Dictionary, Expr::Dict(d)) if !is_object(cx, &d) => (
                "Dictionary",
                "write `: Dictionary[K, T] =`, or a small class",
            ),
            _ => continue,
        };
        if is_exported(cx, &holder) {
            continue;
        }
        let offset = start(value.syntax());
        let advice = match inferred_type(cx, Some(value)) {
            None => general.to_string(),
            Some(t) if holder.kind() == SyntaxKind::CONST => format!("write `: {t} =`"),
            Some(t) => format!("write `: {t} =`{}", or_fractions(&t)),
        };
        let receives = refuses_untyped(&holder);
        findings.push(Finding {
            fix: Vec::new(),
            offset,
            message: format!("literal stored as an untyped `{container}`: {advice}{receives}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::typing::dictionary_as_object;
    use crate::testing::{assert_marked, findings, messages, project_findings};

    #[test]
    fn untyped_array() {
        assert_marked(&UNTYPED_ARRAY, include_str!("untyped_array.gd"));
    }

    #[test]
    fn project_function_named_like_an_engine_method() {
        let source = "func get_property_list() -> Array[int]:\n\treturn l\nfunc f(o):\n\tvar a: Array = o.get_property_list()\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), [4]);
    }

    #[test]
    fn own_function_without_a_type_named_like_an_engine_method() {
        let source = "func get_names():\n\treturn l\nfunc f(o):\n\tvar a: Array = get_names()\n\t\
                      var b: Array = o.get_names()\n";
        // `o` may be an object of the engine.
        assert_eq!(findings(&UNTYPED_ARRAY, source), [4]);
    }

    #[test]
    fn untyped_dictionary() {
        assert_marked(&UNTYPED_DICTIONARY, include_str!("untyped_dictionary.gd"));
    }

    /// `Dictionary[K, T]` exists since Godot 4.4.
    #[test]
    fn no_typed_dictionary_before_godot_4_4() {
        let source = "var a: Dictionary\nvar b := {1: 2}\n";
        for (version, lines) in [("4.3", vec![]), ("4.4", vec![1, 2])] {
            let project = format!("config/features=PackedStringArray(\"{version}\")\n");
            let files = [("a.gd", source), ("project.godot", project.as_str())];
            let found = project_findings(&UNTYPED_DICTIONARY, &files);
            let found: Vec<_> = found.into_iter().map(|(_, line)| line).collect();
            assert_eq!(found, lines, "{version}");
        }
    }

    #[test]
    fn variant_value() {
        // `dictionary-as-object` reports the literal with fixed keys.
        let source = "var a: Dictionary[String, Variant]\nvar b: Dictionary[String, int]\nvar c: Dictionary[String, Variant] = {\"x\": 1, \"y\": 2}\n";
        assert_eq!(findings(&VARIANT_VALUE, source), [1]);
        assert_eq!(findings(&UNTYPED_DICTIONARY, source), []);
    }

    /// A constant holds no object, and Godot misreads the packed arrays it contains.
    #[test]
    fn nested_container_in_a_constant() {
        for line in [
            "const A: Array[Array] = [[1]]",
            "const A: Dictionary[String, Array] = {\"a\": [1]}",
        ] {
            let message = &messages(&NESTED_CONTAINER, &format!("{line}\n"))[0];
            assert!(message.contains("make it a `static var`"), "{message}");
        }
        let message = &messages(&NESTED_CONTAINER, "var a: Array[Array]\n")[0];
        assert!(!message.contains("static"), "{message}");
    }

    #[test]
    fn nested_container() {
        let source = "var a: Array[Dictionary]\nvar b: Array[Array]\nvar c: Dictionary[String, Array]\nvar d: Array[City]\nvar e: Dictionary[Array, int]\n";
        assert_eq!(findings(&NESTED_CONTAINER, source), [1, 2, 3, 5]);
        // One class replaces them all: once per file is enough.
        let repeated =
            "func f(a: Array[Array]) -> Array[Array]:\n\treturn a\nvar b: Array[Dictionary]\n";
        assert_eq!(findings(&NESTED_CONTAINER, repeated), [1, 3]);
        assert_eq!(findings(&UNTYPED_ARRAY, source), []);
        let imposed = "func _get_property_list() -> Array[Dictionary]:\n\tvar l: Array[Dictionary] = []\n\treturn l\n";
        assert_eq!(findings(&NESTED_CONTAINER, imposed), []);
        let source = |value: &str| format!("func f(s) -> Array[Dictionary]:\n\treturn {value}\n");
        let passed_on = source("s.intersect_shape(q)");
        assert_eq!(findings(&NESTED_CONTAINER, &passed_on), []);
        assert_eq!(findings(&NESTED_CONTAINER, &source("s.search(q)")), [1]);
        // What is saved stays made of dictionaries.
        let saver =
            "func to_dict() -> Dictionary:\n\tvar l: Array[Dictionary] = []\n\treturn g(l)\n";
        assert_eq!(findings(&NESTED_CONTAINER, saver), []);
        let other = saver.replace("to_dict", "gather");
        assert_eq!(findings(&NESTED_CONTAINER, &other), [2]);
    }

    #[test]
    fn explicit_variant() {
        assert_marked(&EXPLICIT_VARIANT, include_str!("explicit_variant.gd"));
    }

    #[test]
    fn variant_returned_by_an_override() {
        let base = "class_name Base\nfunc f() -> Variant:\n\treturn 1\n";
        let child = "extends Base\nfunc f() -> Variant:\n\treturn \"a\"\n";
        let other = "extends Base\n";
        let files = [("a.gd", base), ("b.gd", child)];
        assert_eq!(project_findings(&EXPLICIT_VARIANT, &files), []);
        let files = [("a.gd", base), ("b.gd", other)];
        let found = project_findings(&EXPLICIT_VARIANT, &files);
        assert_eq!(found, [("a.gd".into(), 2)]);
    }

    #[test]
    fn advice_fits_the_source() {
        // An untyped source is copied, a project call gives its type, a typed `as` crashes.
        let source = "func f() -> Array[int]:\n\treturn l\nfunc g(o):\n\tvar a: Array = o.x\n\tvar b: Array = f()\n\tprint(o as Array)\n";
        let [a, b, c] = &messages(&UNTYPED_ARRAY, source)[..] else {
            panic!()
        };
        assert!(a.ends_with("copy it with `assign()`"), "{a}");
        assert!(b.contains("write `Array[int]`"), "{b}");
        assert!(c.contains("`as Array[T]` crashes"), "{c}");
        // A typed parameter or member refuses an untyped value at run time.
        for source in [
            "func f(a: Array):\n\tpass\n",
            "func f(a = [1]):\n\tpass\n",
            "var a: Array\n",
            "var a := [1]\n",
        ] {
            let message = messages(&UNTYPED_ARRAY, source).remove(0);
            assert!(message.contains("type what it receives too"), "{message}");
        }
        for source in ["func f():\n\tvar a: Array\n", "const A := [1]\n"] {
            let message = messages(&UNTYPED_ARRAY, source).remove(0);
            assert!(!message.contains("receives"), "{message}");
        }
        // `var l = []` is a `Variant`: a typed signature refuses it at run time.
        for (body, advised) in [
            ("var l = []\n\treturn l", true),
            ("var l := []\n\treturn l", false),
            ("return o.foo()", false),
        ] {
            let source = format!("func f(o) -> Array:\n\t{body}\n");
            let message = messages(&UNTYPED_ARRAY, &source).remove(0);
            let found = message.contains("type the returned variable too");
            assert_eq!(found, advised, "{message}");
        }
        // The list is not the value of the loop variable.
        let source = "func f():\n\tfor x: Variant in [1, 2]:\n\t\tprint(x)\n";
        let message = messages(&EXPLICIT_VARIANT, source).remove(0);
        assert!(!message.contains("Array["), "{message}");
        let d = messages(
            &UNTYPED_DICTIONARY,
            "func f(o):\n\tprint(o as Dictionary)\n",
        );
        assert!(d[0].contains("`as Dictionary[K, T]` crashes"), "{d:?}");
        assert!(!d[0].contains("Array"), "{d:?}");
    }

    /// `var c: Array[int] = [0]` then `c[0] += 0.1` stays at 0, without an error.
    #[test]
    fn advice_keeps_fractions() {
        let advice = |rule: &Rule, source: &str| messages(rule, source).remove(0);
        for (source, other) in [
            ("var a := [0, 1]\n", "`Array[float]`"),
            ("var a: Array = [0, 1]\n", "`Array[float]`"),
            ("func f(a = [0, 1]):\n\tpass\n", "`Array[float]`"),
        ] {
            let message = advice(&UNTYPED_ARRAY, source);
            assert!(message.contains("Array[int]"), "{message}");
            assert!(message.contains(other), "{message}");
        }
        let message = advice(&UNTYPED_DICTIONARY, "var a := {1: 0, 2: 5}\n");
        assert!(message.contains("`Dictionary[int, float]`"), "{message}");
        // A constant does not change, and a class may be named `Point`.
        for source in [
            "const A := [0, 1]\n",
            "const A: Array = [0, 1]\n",
            "var a := [Point.new()]\n",
            "var a := [\"x\"]\n",
            "func l() -> Array[int]:\n\treturn x\nvar a: Array = l()\n",
        ] {
            let message = advice(&UNTYPED_ARRAY, source);
            assert!(!message.contains("fractions"), "{message}");
        }
    }

    #[test]
    fn a_returned_ternary_is_reported_once() {
        let source = "func f(c) -> Dictionary:\n\treturn {\"a\": 1, \"b\": 2} if c else {}\nfunc g(c) -> Array:\n\treturn [1, c] if c else []\n";
        assert_eq!(findings(&UNTYPED_DICTIONARY, source), []);
        assert_eq!(findings(&UNTYPED_ARRAY, source), []);
        assert_eq!(findings(&returns::DICTIONARY_RETURN, source), [2]);
        assert_eq!(findings(&returns::TUPLE_RETURN, source), [4]);
        assert_eq!(findings(&dictionary_as_object::RULE, source), []);
    }

    #[test]
    fn stays_quiet_on_what_cannot_or_would_not_be_typed() {
        for source in [
            "var a: Array[Variant]\nvar b: Dictionary[Variant, Variant]\n",
            "var cb := JavaScriptBridge.create_callback(_on_js)\nfunc _on_js(args: Array):\n\tprint(args)\n",
            "var cb := JavaScriptBridge.create_callback(func(args: Array): print(args))\n",
            "func f(d: Dictionary[int, int]):\n\tvar k: Array = d.keys()\n\tvar s: Array = get_stack()\n\tprint(k, s)\n",
        ] {
            for rule in [&UNTYPED_ARRAY, &UNTYPED_DICTIONARY] {
                assert_eq!(findings(rule, source), [], "{source}");
            }
        }
    }

    #[test]
    fn stays_quiet_on_the_signatures_of_the_engine() {
        for source in [
            "func _surface_get_arrays(i) -> Array:\n\treturn []\n",
            "func _surface_get_lods(i) -> Dictionary:\n\treturn {}\n",
            "func _set_format(i: int, options: Dictionary) -> bool:\n\treturn true\n",
            "func f():\n\tvar d: Dictionary = Time.get_date_dict_from_unix_time(0)\n",
            "func f():\n\tvar d: Dictionary = OS.execute_with_pipe(\"ls\", [])\n",
            "func f(c: ShapeCast2D):\n\tvar a: Array = c.get_collision_result()\n",
        ] {
            assert_eq!(findings(&UNTYPED_ARRAY, source), [], "{source}");
            assert_eq!(findings(&UNTYPED_DICTIONARY, source), [], "{source}");
        }
    }

    #[test]
    fn reports_the_untyped_next_to_them() {
        for source in [
            "var a: Array\n",
            "var cb := JavaScriptBridge.create_callback(_on_js)\nfunc _on_js(_a):\n\tpass\nfunc g(args: Array):\n\tprint(args)\n",
            "func f(l: Array[int]):\n\tvar k: Array = l.duplicate()\n\tprint(k)\n",
        ] {
            assert_eq!(findings(&UNTYPED_ARRAY, source).len(), 1, "{source}");
        }
    }
}

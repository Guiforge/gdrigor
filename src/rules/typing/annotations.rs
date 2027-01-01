//! Written types that let anything through. One reading of each type serves five rules.

use gdsyntax::ast::{
    AstNode, BinaryExpr, BinaryOp, CallExpr, Const, DictExpr, Expr, Func, Param, Signal, Type,
    TypeTestExpr, Var,
};
use gdsyntax::literal::LiteralValue;
use gdsyntax::rowan::Direction;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::dictionary_as_object::EXPORTS;
use super::expected_type::name_and_type;
use super::parameter_read_by_keys::keys_read;
use super::serialization::{is_loaded_data, writes_own_fields};
use super::{
    common_type, enclosing_loose_virtual, infer, is_container, is_foreign_callback,
    is_loose_virtual, is_object, or_fractions, returns, returns_any, type_name,
};
use crate::context::{
    Context, called_name, code, enclosing_function, is_call_to, receiver_code, start, strip_parens,
    strip_self,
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

/// Engine methods that return dictionaries or the arrays of a mesh: no other type can be written.
const ENGINE_METHODS: &[&str] = &[
    "commit_to_arrays",
    "get_date_dict_from_system",
    "get_datetime_dict_from_system",
    "get_datetime_dict_from_unix_time",
    "get_global_class_list",
    "get_incoming_connections",
    "get_memory_info",
    "get_mesh_arrays",
    "get_method_list",
    "get_property_list",
    "get_rest_info",
    "get_signal_connection_list",
    "get_signal_list",
    "get_time_dict_from_system",
    "get_version_info",
    "intersect_ray",
    "intersect_shape",
    "surface_get_arrays",
];

/// Engine methods that take the name of something, then a value of any type.
const GENERIC_SETTERS: &[&str] = &[
    "set",
    "set_deferred",
    "set_indexed",
    "set_meta",
    "set_metadata",
    "set_setting",
    "set_shader_parameter",
    "set_value",
    "tween_property",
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
            Some(a) if a == "Variant" => Some(Fault::Array),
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
            format!(
                "`{written}` leaves its content untyped, and Godot refuses nested typed \
                 containers: write `{typed}` with a small class (or a `PackedInt32Array` for \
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
    matches!(strip_parens(value), Expr::Call(call)
        if called_name(&call).is_some_and(|n| ENGINE_METHODS.contains(&n.as_str())
            && cx.project.return_type(&n).is_none()))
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

/// The code tests the type of this `Variant`, whether it is null, or whether it is still alive:
/// its type really varies, or it is a node that may be freed, and a `Node` type would crash.
fn is_narrowed(holder: &SyntaxNode) -> bool {
    let is_variable = matches!(holder.kind(), SyntaxKind::VAR | SyntaxKind::FOR_STMT);
    let scope = match holder.kind() {
        SyntaxKind::RETURN_TYPE => holder.parent(),
        SyntaxKind::PARAM => holder.parent().and_then(|l| l.parent()),
        // A member can be tested anywhere in the file.
        _ if is_variable => enclosing_function(holder).or_else(|| holder.ancestors().last()),
        _ => None,
    };
    let Some(scope) = scope else { return false };
    let names: Vec<String> = if is_variable {
        vec![name_and_type(holder)]
    } else {
        // Testing one parameter also explains the returned `Variant`.
        let params = scope.children().flat_map(|l| l.children());
        params
            .filter(|p| p.kind() == SyntaxKind::PARAM)
            .map(|p| name_and_type(&p))
            .filter(|p| matches!(p, Some((_, Some(t))) if type_name(t) == "Variant"))
            .collect()
    }
    .into_iter()
    .flatten()
    .map(|(name, _)| name.text().to_string())
    .collect();
    let is_named = |e: Option<Expr>| {
        matches!(e.map(strip_parens), Some(Expr::Name(n))
            if n.name().is_some_and(|token| names.iter().any(|name| name == token.text())))
    };
    scope.descendants().any(|n| match n.kind() {
        SyntaxKind::TYPE_TEST => TypeTestExpr::cast(n).is_some_and(|t| is_named(t.operand())),
        SyntaxKind::CALL => CallExpr::cast(n).is_some_and(|call| {
            is_call_to(&call, &["typeof", "is_instance_valid"]) && is_named(call.arguments().next())
        }),
        SyntaxKind::BINARY_EXPR => BinaryExpr::cast(n).is_some_and(|b| {
            matches!(b.op(), Some(BinaryOp::Equal | BinaryOp::NotEqual))
                && (is_named(b.lhs()) && b.rhs().is_some_and(is_null)
                    || is_named(b.rhs()) && b.lhs().is_some_and(is_null))
        }),
        _ => false,
    })
}

fn is_null(e: Expr) -> bool {
    matches!(e, Expr::Literal(l) if l.value() == Some(LiteralValue::Null))
}

/// A value or nothing: `GDScript` has no other way to write an `int` that may be missing.
fn is_nullable(holder: &SyntaxNode) -> bool {
    match holder.kind() {
        SyntaxKind::VAR | SyntaxKind::PARAM => {
            holder.children().find_map(Expr::cast).is_some_and(is_null)
        }
        SyntaxKind::RETURN_TYPE => holder.parent().is_some_and(|f| returns_any(&f, is_null)),
        _ => false,
    }
}

/// A call that returns a `Variant`, or an engine method: most return a precise type, but nobody
/// writes `Variant` for these.
fn gives_variant(cx: &Context, value: Expr) -> bool {
    let value = strip_parens(value);
    let Expr::Call(call) = &value else {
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

/// The engine chooses the value of this parameter, or takes any value.
fn is_imposed_parameter(cx: &Context, p: &Param) -> bool {
    let (Some(name), Some(owner)) = (p.name(), p.syntax().parent().and_then(|l| l.parent())) else {
        return false;
    };
    let is_name = |e: Expr| code(e.syntax()) == name.text();
    if let Some(signal) = Signal::cast(owner.clone()).and_then(|s| s.name()) {
        // `received.emit(bytes_to_var(packet))`
        let position = p.syntax().siblings(Direction::Prev).skip(1);
        let position = position.filter_map(Param::cast).count();
        return cx.calls(&["emit"]).any(|call| {
            receiver_code(&call).is_some_and(|r| strip_self(&r) == signal.text())
                && call
                    .arguments()
                    .nth(position)
                    .is_some_and(|v| gives_variant(cx, v))
        });
    }
    let is_connected_in_scene = Func::cast(owner.clone())
        .and_then(|f| f.name())
        .is_some_and(|f| cx.project.mentions(f.text()).scenes > 0);
    is_connected_in_scene
        || is_foreign_callback(cx, &owner)
        || cx
            .calls(GENERIC_SETTERS)
            .map(|call| (call, 1))
            .chain(cx.calls(EXPORTS).map(|call| (call, 0)))
            .any(|(call, before_value)| {
                enclosing_function(call.syntax()).as_ref() == Some(&owner)
                    && call.arguments().skip(before_value).any(is_name)
            })
}

/// The type is accounted for: imposed by the engine, or reported by a more precise rule.
fn is_covered(cx: &Context, t: &Type, holder: &SyntaxNode, fault: Fault) -> bool {
    let is_array = type_name(t) == "Array";
    let may_be_data = matches!(fault, Fault::Dictionary | Fault::VariantValue);
    if may_be_data && is_loaded_data(cx, holder) {
        return true;
    }
    if fault == Fault::Variant
        && (is_narrowed(holder)
            || is_nullable(holder)
            || holder.kind() == SyntaxKind::VAR
                && holder
                    .children()
                    .find_map(Expr::cast)
                    .is_some_and(|v| gives_variant(cx, v))
            || Param::cast(holder.clone()).is_some_and(|p| is_imposed_parameter(cx, &p)))
    {
        return true;
    }
    match holder.kind() {
        SyntaxKind::PARAM => {
            let param = Param::cast(holder.clone());
            enclosing_loose_virtual(holder).is_some_and(|f| {
                holder.parent().and_then(|l| l.parent()).as_ref() == Some(f.syntax())
            }) || param.is_some_and(|p| {
                // Godot refuses a typed `...rest: Array`.
                p.is_rest() || !is_array && keys_read(cx, &p).is_some()
            })
        }
        SyntaxKind::RETURN_TYPE => holder.parent().is_some_and(|f| {
            Func::cast(f.clone()).is_some_and(|f| is_loose_virtual(&f))
                || returns_any(&f, |e| is_from_engine(cx, e))
                || returns_any(&f, |e| match e {
                    Expr::Dict(d) => !is_array && (is_object(cx, &d) || writes_own_fields(cx, &d)),
                    Expr::Array(a) => is_array && returns::is_tuple(cx, &a),
                    _ => false,
                })
                // `"duels": duels.map(func(d: Duel) -> Dictionary: return d.to_data())`
                || may_be_data
                    && f.ancestors()
                        .filter_map(DictExpr::cast)
                        .any(|d| writes_own_fields(cx, &d))
        }),
        _ => {
            // The list a virtual method builds before returning it.
            if fault == Fault::NestedContainer
                && enclosing_loose_virtual(holder)
                    .and_then(|f| f.return_type())
                    .is_some_and(|r| r.text().trim() == t.text().trim())
            {
                return true;
            }
            let value = holder.children().find_map(Expr::cast);
            !is_array
                && matches!(value.clone().map(strip_parens), Some(Expr::Dict(d)) if is_object(cx, &d))
                || value.is_some_and(|v| is_from_engine(cx, v))
                || is_array && is_mesh_array(cx, holder)
        }
    }
}

fn check(cx: &Context, findings: &mut Vec<Finding>, wanted: Fault) {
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
        {
            continue;
        }
        let message = if holder.kind() == SyntaxKind::CAST && wanted != Fault::Variant {
            cast_advice(&t)
        } else {
            // The expression of a `for` is the list, not the value of the variable.
            let value = (holder.kind() != SyntaxKind::FOR_STMT)
                .then(|| holder.children().find_map(Expr::cast))
                .flatten();
            // Anything but a literal may be untyped, and assigning it would crash.
            let may_be_untyped = value.clone().is_some_and(|v| {
                !matches!(
                    strip_parens(v),
                    Expr::Array(_) | Expr::Dict(_) | Expr::Literal(_)
                )
            });
            let inferred = inferred_type(cx, value);
            let mut message = advice(wanted, &t, inferred.as_deref());
            if may_be_untyped && matches!(wanted, Fault::Array | Fault::Dictionary) {
                message.push_str("; if the source is untyped, copy it with `assign()`");
            } else if holder.kind() != SyntaxKind::CONST {
                message.push_str(&inferred.map(|t| or_fractions(&t)).unwrap_or_default());
            }
            message
        };
        report(findings, t.syntax(), message);
    }
    if matches!(wanted, Fault::Array | Fault::Dictionary) {
        check_untyped_literals(cx, findings, wanted);
    }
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
        let offset = start(value.syntax());
        let advice = match inferred_type(cx, Some(value)) {
            None => general.to_string(),
            Some(t) if holder.kind() == SyntaxKind::CONST => format!("write `: {t} =`"),
            Some(t) => format!("write `: {t} =`{}", or_fractions(&t)),
        };
        findings.push(Finding {
            offset,
            message: format!("literal stored as an untyped `{container}`: {advice}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::typing::dictionary_as_object;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn array_reports() {
        let source = "var a: Array\nconst B := [1, 2]\nfunc f(c: Array) -> Array:\n\tvar d := []\n\tfor e: Array in c:\n\t\tpass\n\tvar g: Array[Variant] = d as Array\n\treturn c\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), [1, 2, 3, 3, 4, 5, 7, 7]);
        // Godot refuses `...a: Array[int]`, but not `a: Array[int]`.
        let source = "func f(...a: Array) -> void:\n\tpass\nfunc g(a: Array) -> void:\n\tpass\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), [3]);
        // A project function that shares the name of an engine method.
        let source = "func get_property_list() -> Array[int]:\n\treturn l\nfunc f(o):\n\tvar a: Array = o.get_property_list()\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), [4]);
    }

    #[test]
    fn array_stays_quiet() {
        let source = "var a: Array[int] = [1]\nfunc f(v):\n\tif v is Array:\n\t\tpass\nfunc _get_property_list() -> Array:\n\treturn []\nfunc _iter_init(i: Array) -> bool:\n\treturn true\nfunc g() -> Array:\n\treturn [1, 2]\nfunc h(l):\n\tl.map(func(p) -> Array: return [p, 1])\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), []);
    }

    #[test]
    fn mesh_arrays() {
        // `add_surface_from_arrays` wants a bare `Array`: each position has its own type.
        let source = "var m := []\nfunc f():\n\tself.m.resize(ArrayMesh.ARRAY_MAX)\n\
                      func g(mesh):\n\tvar a := []\n\ta.resize(Mesh.ARRAY_MAX)\n\
                      \tvar b: Array = []\n\tb.resize(Mesh.ARRAY_MAX)\n\
                      \tvar c: Array = mesh.surface_get_arrays(0)\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), []);
        // Another size, or the namesake of another function.
        let source = "func f():\n\tvar a := []\n\ta.resize(3)\n\tvar b := []\n\
                      func g(b):\n\tb.resize(Mesh.ARRAY_MAX)\n";
        assert_eq!(findings(&UNTYPED_ARRAY, source), [2, 4]);
    }

    #[test]
    fn dictionary_reports() {
        let source = "var a: Dictionary\nfunc f():\n\tvar b := {}\n\tvar c: Dictionary[Variant, Variant] = {}\n\tvar d: Dictionary[Variant, int] = {}\n";
        assert_eq!(findings(&UNTYPED_DICTIONARY, source), [1, 3, 4, 5]);
    }

    #[test]
    fn dictionary_stays_quiet() {
        // An object literal, a parameter read by keys, a returned object, the engine, a virtual
        // method.
        let source = "var a: Dictionary = {\"x\": 1, \"y\": 2}\nfunc f(p: Dictionary):\n\tprint(p[\"a\"], p[\"b\"])\nfunc g() -> Dictionary:\n\treturn {\"x\": 1, \"y\": 2}\nfunc h(o):\n\tfor p: Dictionary in o.get_property_list():\n\t\tpass\nfunc _validate_property(p: Dictionary):\n\tpass\nvar b: Dictionary[String, int] = {}\nfunc i():\n\tvar c := {\"x\": 1, \"y\": 2}\n";
        assert_eq!(findings(&UNTYPED_DICTIONARY, source), []);
    }

    #[test]
    fn variant_value() {
        // `dictionary-as-object` reports the literal with fixed keys.
        let source = "var a: Dictionary[String, Variant]\nvar b: Dictionary[String, int]\nvar c: Dictionary[String, Variant] = {\"x\": 1, \"y\": 2}\n";
        assert_eq!(findings(&VARIANT_VALUE, source), [1]);
        assert_eq!(findings(&UNTYPED_DICTIONARY, source), []);
    }

    #[test]
    fn nested_container() {
        let source = "var a: Array[Dictionary]\nvar b: Array[Array]\nvar c: Dictionary[String, Array]\nvar d: Array[City]\nvar e: Dictionary[Array, int]\n";
        assert_eq!(findings(&NESTED_CONTAINER, source), [1, 2, 3, 5]);
        assert_eq!(findings(&UNTYPED_ARRAY, source), []);
        let imposed = "func _get_property_list() -> Array[Dictionary]:\n\tvar l: Array[Dictionary] = []\n\treturn l\n";
        assert_eq!(findings(&NESTED_CONTAINER, imposed), []);
        let source = |value: &str| format!("func f(s) -> Array[Dictionary]:\n\treturn {value}\n");
        let passed_on = source("s.intersect_shape(q)");
        assert_eq!(findings(&NESTED_CONTAINER, &passed_on), []);
        assert_eq!(findings(&NESTED_CONTAINER, &source("s.search(q)")), [1]);
    }

    #[test]
    fn variant_reports() {
        let source = "var a: Variant\nfunc f(b: Variant) -> Variant:\n\treturn b\n";
        assert_eq!(findings(&EXPLICIT_VARIANT, source), [1, 2, 2]);
        let with_default = "func f(d):\n\tvar a: Variant = d.get(1, 0)\n";
        assert_eq!(findings(&EXPLICIT_VARIANT, with_default), [2]);
        // Testing another name, or comparing with something else than `null`, says nothing.
        let source = "func g(l, e) -> void:\n\tvar a: Variant = l[0]\n\tif a == 1 or e is int or is_instance_valid(e):\n\t\tpass\n\tfor b: Variant in l:\n\t\tprint(b)\n";
        assert_eq!(findings(&EXPLICIT_VARIANT, source), [2, 5]);
        // The type of a copy, of a new object or of a project function can be written.
        let calls = "func v() -> Variant:\n\treturn null\nfunc f(o):\n\tvar a: Variant = v()\n\tvar b: Variant = o.segment_intersects_segment(1)\n\tvar c: Variant = o.w()\n\tvar d: Variant = o.duplicate()\n\tvar e: Variant = City.new()\nfunc w() -> int:\n\treturn 1\n";
        assert_eq!(findings(&EXPLICIT_VARIANT, calls), [6, 7, 8]);
        // A handler of a project signal, a callback of a project list, a value emitted by the
        // project, one it only prints, and the name given to a setter.
        let source = "signal hit(v: Variant)\nfunc _ready() -> void:\n\thit.connect(on_hit)\n\tCity.all.map(each)\n\tCity.visit(each)\n\thit.emit(3)\n\
                      func on_hit(v: Variant) -> void:\n\tpass\nfunc each(v: Variant) -> void:\n\tpass\n\
                      func show(v: Variant) -> void:\n\tprint(v)\n\
                      func name(v: Variant) -> void:\n\tset_meta(v, 1)\n\
                      func save(v: Variant) -> void:\n\tpass\nfunc load(v: int) -> void:\n\tset_meta(&\"a\", v)\n\
                      func visit(f: Callable) -> void:\n\tpass\n";
        assert_eq!(findings(&EXPLICIT_VARIANT, source), [1, 7, 9, 11, 13, 15]);
    }

    /// The engine chooses the value, or takes any value.
    #[test]
    fn variant_stays_quiet_around_the_engine() {
        for source in [
            "func f(s, c):\n\tvar a: Variant = JSON.parse_string(s)\n\tvar b: Variant = c.get_value(\"a\", \"b\")\n",
            "func _ready():\n\tmeta_clicked.connect(on_meta)\nfunc on_meta(m: Variant) -> void:\n\tpass\n",
            "func _ready():\n\tlabel.connect(\"meta_clicked\", on_meta.bind(1))\nfunc on_meta(m: Variant, i: int) -> void:\n\tpass\n",
            "func _ready():\n\tlabel.meta_clicked.connect(func(m: Variant): print(m))\n",
            "func _ready():\n\tDisplayServer.accessibility_update_add_action(e, a, on_action.bind(1))\nfunc on_action(d: Variant, i: int) -> void:\n\tpass\n",
            "func save(key: String, value: Variant) -> void:\n\tconfig.set_value(\"s\", key, value)\n",
            "func save(value: Variant) -> void:\n\tfile.store_var(value)\n",
            "signal got(id: int, message: Variant)\nfunc poll() -> void:\n\tgot.emit(1, bytes_to_var(p))\n",
        ] {
            assert_eq!(findings(&EXPLICIT_VARIANT, source), [], "{source}");
        }
        let scene = "[connection signal=\"meta_clicked\" from=\"L\" to=\".\" method=\"on_meta\"]\n";
        let source = "func on_meta(m: Variant) -> void:\n\tpass\n";
        let files = [("a.gd", source), ("a.tscn", scene)];
        assert_eq!(project_findings(&EXPLICIT_VARIANT, &files), []);
    }

    #[test]
    fn variant_stays_quiet() {
        let imposed = "func _set(p: StringName, v: Variant) -> bool:\n\treturn false\nfunc _get(p: StringName) -> Variant:\n\treturn null\n";
        let type_tested = "func f(v: Variant) -> Variant:\n\tif v is Array:\n\t\tpass\n\treturn v\nfunc g(v: Variant):\n\tmatch typeof(v):\n\t\t_:\n\t\t\tpass\n";
        let nullable = "var a: Variant = null\nfunc f(b: Variant = null) -> Variant:\n\tif b:\n\t\treturn null\n\treturn 1\n";
        let received = "func f(d, c):\n\tvar a: Variant = d.get(1)\n\tvar b: Variant = c.call()\n";
        // A node that may be freed, a value or nothing, a type test: parameter, `var`, `for`,
        // member.
        let varies = "var m: Variant\nfunc f(n: Variant) -> void:\n\tif is_instance_valid(n) or m is int:\n\t\tpass\nfunc g(l) -> void:\n\tvar a: Variant = l[0]\n\tif a != null:\n\t\tpass\n\tfor b: Variant in l:\n\t\tif null == (b):\n\t\t\tpass\n\tfor c: Variant in l:\n\t\tif not is_instance_valid(c):\n\t\t\tpass\n\tvar d: Variant = l[1]\n\tif d is int:\n\t\tpass\n";
        for source in [imposed, type_tested, nullable, received, varies] {
            assert_eq!(findings(&EXPLICIT_VARIANT, source), [], "{source}");
        }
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
}

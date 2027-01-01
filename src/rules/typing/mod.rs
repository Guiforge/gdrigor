//! Strong typing: classes and typed containers.
//! One mistake gives one finding: the most precise rule reports it, the others stay quiet.

use gdsyntax::ast::{
    AstNode, CallExpr, DictEntry, DictExpr, Expr, Func, NameRef, ReturnStmt, Type, UnaryOp,
};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::Rule;
use crate::context::{
    Context, called_name, code, enclosing_function, is_call_to, receiver_code, string_value,
    strip_parens,
};
use crate::project::Kind;

mod annotations;
mod dictionary_as_object;
mod expected_type;
mod int_constants_as_enum;
mod parameter_read_by_keys;
mod returns;
mod serialization;
mod two_bool_parameters;
pub mod walked;

pub const RULES: &[Rule] = &[
    annotations::UNTYPED_ARRAY,
    annotations::UNTYPED_DICTIONARY,
    annotations::VARIANT_VALUE,
    annotations::NESTED_CONTAINER,
    annotations::EXPLICIT_VARIANT,
    returns::DICTIONARY_RETURN,
    returns::TUPLE_RETURN,
    parameter_read_by_keys::RULE,
    dictionary_as_object::RULE,
    int_constants_as_enum::RULE,
    two_bool_parameters::RULE,
];

/// The function around the node is called on an object with a number of arguments that the
/// function of another script takes too: in `state.enter(ctx)`, changing the type of one parameter
/// alone breaks the call.
// shortcut: quiet even where every caller types `state`, until gdrigor knows the types of values.
fn shares_its_name(cx: &Context, node: &SyntaxNode) -> bool {
    let function = enclosing_function(node).and_then(Func::cast);
    // A static function is called on its class, whose type is known.
    let method = function.filter(|f| !f.is_static());
    method.and_then(|f| f.name()).is_some_and(|name| {
        let name = name.text();
        let takes = |count: usize| {
            cx.project
                .declarations_of(name)
                .filter(|(script, d)| d.kind == Kind::Function && !script.is_test)
                .filter(|(_, d)| (d.required..=d.parameters.len()).contains(&count))
                .nth(1)
                .is_some()
        };
        cx.project
            .scripts
            .iter()
            .flat_map(|s| &s.called_on_objects)
            .any(|(called, count)| called == name && takes(*count))
    })
}

/// Virtual methods of Godot 4.8 whose signature imposes `Array`, `Dictionary` or `Variant`
/// (taken from `ClassDB`, without the `*Extension` classes).
const LOOSELY_TYPED_VIRTUALS: &[&str] = &[
    "_add_frame",
    "_can_drop_data",
    "_capture",
    "_commit_handle",
    "_commit_subgizmos",
    "_create_mesh_array",
    "_customize_strings",
    "_drop_data",
    "_export_get_property_list",
    "_export_node",
    "_filter_code_completion_candidates",
    "_generate",
    "_generate_from_path",
    "_get",
    "_get_camera_offsets",
    "_get_camera_projections",
    "_get_child_nodes",
    "_get_code",
    "_get_diff",
    "_get_drag_data",
    "_get_export_options",
    "_get_export_options_overrides",
    "_get_formats",
    "_get_handle_value",
    "_get_import_options",
    "_get_input_port_default_value",
    "_get_internal_option_update_view_required",
    "_get_internal_option_visibility",
    "_get_line_diff",
    "_get_line_syntax_highlighting",
    "_get_menu_options",
    "_get_modified_files_data",
    "_get_option_visibility",
    "_get_parameter",
    "_get_parameter_default_value",
    "_get_parameter_list",
    "_get_previous_commits",
    "_get_property_list",
    "_get_requested_extensions",
    "_get_state",
    "_get_tags",
    "_get_viewport_composition_layer_extension_properties",
    "_get_viewport_composition_layer_extension_property_defaults",
    "_import",
    "_import_node",
    "_import_scene",
    "_iter_get",
    "_iter_init",
    "_iter_next",
    "_load",
    "_log_error",
    "_make_tooltip_for_path",
    "_parse_file",
    "_parse_node_extensions",
    "_post_process_key_value",
    "_property_get_revert",
    "_rename_dependencies",
    "_set",
    "_set_android_surface_swapchain_create_info_and_get_next_pointer",
    "_set_format",
    "_set_parameter",
    "_set_state",
    "_set_viewport_composition_layer_and_get_next_pointer",
    "_structured_text_parser",
    "_subgizmos_intersect_frustum",
    "_surface_get_arrays",
    "_surface_get_blend_shape_arrays",
    "_surface_get_lods",
    "_toggle",
    "_update_cells",
    "_validate_property",
];

/// Built-in types whose constructor call gives the type away.
const CONSTRUCTORS: &[&str] = &[
    "Vector2",
    "Vector2i",
    "Vector3",
    "Vector3i",
    "Color",
    "Rect2",
    "Rect2i",
    "Transform2D",
    "Transform3D",
];

fn is_loose_virtual(f: &Func) -> bool {
    f.name()
        .is_some_and(|n| LOOSELY_TYPED_VIRTUALS.contains(&n.text()))
}

/// The virtual method around the node.
fn enclosing_loose_virtual(node: &SyntaxNode) -> Option<Func> {
    node.ancestors()
        .filter_map(Func::cast)
        .find(is_loose_virtual)
}

/// The engine or a plugin calls this function and chooses its arguments: it is connected to a
/// signal the project does not declare, or given to a singleton.
fn is_foreign_callback(cx: &Context, function: &SyntaxNode) -> bool {
    let Some(name) = Func::cast(function.clone()).and_then(|f| f.name()) else {
        return is_given_away(cx, function);
    };
    cx.nodes::<NameRef>(SyntaxKind::NAME_REF)
        .filter(|n| n.name().is_some_and(|token| token.text() == name.text()))
        .any(|n| is_given_away(cx, n.syntax()))
}

/// `meta_clicked.connect(f)`, `plugin.connect("paid", f)` or `DisplayServer.add_action(f.bind(1))`.
fn is_given_away(cx: &Context, callable: &SyntaxNode) -> bool {
    let Some(parent) = callable.parent() else {
        return false;
    };
    let Some(call) = parent.parent().and_then(CallExpr::cast) else {
        return false;
    };
    if parent.kind() != SyntaxKind::ARG_LIST {
        return is_call_to(&call, &["bind", "unbind"]) && is_given_away(cx, call.syntax());
    }
    let (first, owner) = (call.arguments().next(), receiver_code(&call));
    let owner = owner.unwrap_or_default();
    if is_call_to(&call, &["connect"]) {
        let signal = first
            .and_then(string_value)
            .or_else(|| owner.rsplit(' ').next().map(str::to_string));
        return signal.is_some_and(|s| {
            let mut declared = cx.project.declarations_of(&s);
            !declared.any(|(_, d)| d.kind == Kind::Signal)
        });
    }
    owner.starts_with(char::is_uppercase)
        && !owner.contains(' ')
        && called_name(&call).is_some_and(|n| !cx.project.declares_function(&n))
}

/// The type without its arguments: `Dictionary` for `Dictionary[String, int]`.
fn type_name(t: &Type) -> String {
    t.names()
        .map(|n| n.text().to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// The whole type without spaces: `Dictionary[String,int]`.
fn type_code(t: &Type) -> String {
    code(t.syntax()).replace(' ', "")
}

fn is_container(t: &str) -> bool {
    matches!(t, "Array" | "Dictionary")
}

/// Lets nothing untyped through.
fn is_closed(t: &str) -> bool {
    t != "Variant" && !is_container(t)
}

/// A container typed all the way down.
fn is_precise(t: &str) -> bool {
    match t.trim_end_matches(']').rsplit_once(['[', ',']) {
        Some((_, content)) => is_closed(content),
        None => t.starts_with("Packed"),
    }
}

/// The type a value shows by itself.
fn infer(e: Expr) -> Option<String> {
    let name = match strip_parens(e) {
        Expr::Literal(l) => match l.value()? {
            LiteralValue::Int(_) => "int",
            LiteralValue::Float(_) => "float",
            LiteralValue::String(_) => "String",
            LiteralValue::StringName(_) => "StringName",
            LiteralValue::NodePath(_) => "NodePath",
            LiteralValue::Bool(_) => "bool",
            LiteralValue::Null => return None,
        },
        Expr::Unary(u) if u.op() == Some(UnaryOp::Not) => "bool",
        Expr::Unary(u) => return u.operand().and_then(infer),
        Expr::Array(_) => "Array",
        Expr::Dict(_) => "Dictionary",
        Expr::Call(call) => return constructed_type(&call),
        _ => return None,
    };
    Some(name.to_string())
}

fn constructed_type(call: &CallExpr) -> Option<String> {
    let name = called_name(call)?;
    if name == "new" {
        return receiver_code(call)
            .filter(|r| r.starts_with(|c: char| c.is_ascii_uppercase()) && !r.contains(' '));
    }
    (matches!(call.callee(), Some(Expr::Name(_))) && CONSTRUCTORS.contains(&name.as_str()))
        .then_some(name)
}

/// What to add to the advice of a type read from a literal. In an `Array[int]`, `a[0] += 0.1` adds
/// nothing and raises no error.
fn or_fractions(container: &str) -> String {
    match container.strip_suffix("int]") {
        Some(start) if start.ends_with(['[', ' ']) => {
            format!(", or `{start}float]` if it will hold fractions")
        }
        _ => String::new(),
    }
}

/// The type shared by all the values; `int` mixed with `float` gives `float`.
fn common_type(values: impl Iterator<Item = Option<Expr>>) -> Option<String> {
    let is_number = |t: &str| matches!(t, "int" | "float");
    let mut common: Option<String> = None;
    for value in values {
        let t = value.and_then(infer)?;
        common = Some(match common {
            None => t,
            Some(previous) if previous == t => t,
            Some(previous) if is_number(&previous) && is_number(&t) => "float".to_string(),
            Some(_) => return None,
        });
    }
    common
}

/// The key could become a field: `"2"` or `"a b"` belong to a table.
fn is_field_name(key: &str) -> bool {
    !key.starts_with(|c: char| c.is_ascii_digit())
        && key.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !key.is_empty()
}

/// The hard-coded key of an entry: `"a": 1` or `a = 1`.
fn text_key(e: &DictEntry) -> Option<String> {
    match e.key()? {
        Expr::Name(n) if e.is_lua_style() => Some(n.name()?.text().to_string()),
        key => string_value(key),
    }
}

/// The hard-coded keys of a literal, each with the type its value shows.
fn text_keys(d: &DictExpr) -> Vec<(String, Option<String>)> {
    d.entries()
        .filter_map(|e| Some((text_key(&e)?, e.value().and_then(infer))))
        .collect()
}

/// Every value is a dictionary: a table, not an object.
fn is_table_of_dicts(d: &DictExpr) -> bool {
    d.entries()
        .all(|e| matches!(e.value(), Some(Expr::Dict(_))))
}

/// A literal used as an object: text keys, and neither a constant table, a typed table, saved
/// data nor a format the engine imposes.
fn is_object(cx: &Context, d: &DictExpr) -> bool {
    let node = d.syntax();
    let keys = text_keys(d);
    keys.len() >= 2
        // A computed key (`{KEY: 1, "a": 2}`) makes it a table.
        && keys.len() == d.entries().count()
        && keys.iter().all(|(key, _)| is_field_name(key))
        && !is_table_of_dicts(d)
        && !node.ancestors().any(|a| a.kind() == SyntaxKind::CONST)
        && enclosing_loose_virtual(node).is_none()
        && !serialization::writes_own_fields(cx, d)
        && !expected_type::is_typed_table(cx, node)
}

/// The function or lambda itself returns such a value; the lambdas inside it do not count.
fn returns_any(f: &SyntaxNode, test: impl Fn(Expr) -> bool) -> bool {
    returns_of(f).any(|r| returned_values(&r).into_iter().any(&test))
}

fn returns_of(f: &SyntaxNode) -> impl Iterator<Item = ReturnStmt> {
    f.descendants()
        .filter(|n| {
            n.kind() == SyntaxKind::RETURN_STMT && enclosing_function(n).as_ref() == Some(f)
        })
        .filter_map(ReturnStmt::cast)
}

/// What a `return` can give back: one value, or each branch of a ternary.
fn returned_values(statement: &ReturnStmt) -> Vec<Expr> {
    let mut pending: Vec<Expr> = statement.value().into_iter().collect();
    let mut values = Vec::new();
    while let Some(e) = pending.pop() {
        match strip_parens(e) {
            Expr::Ternary(t) => {
                pending.extend([t.false_value(), t.true_value()].into_iter().flatten());
            }
            e => values.push(e),
        }
    }
    values
}

/// The reverse of `returned_values`: a `return` gives this value back as it is.
fn is_returned(value: &SyntaxNode) -> bool {
    value
        .ancestors()
        .skip(1)
        .find(|a| !matches!(a.kind(), SyntaxKind::PAREN_EXPR | SyntaxKind::TERNARY_EXPR))
        .is_some_and(|a| a.kind() == SyntaxKind::RETURN_STMT)
}

#[cfg(test)]
mod tests {
    use super::RULES;
    use crate::testing::findings;

    /// What the rules ask for. It compiles in Godot 4.8 with strict warnings.
    const WELL_TYPED: &str = include_str!("well_typed.gd");

    #[test]
    fn well_typed_code_stays_quiet() {
        for rule in RULES {
            assert_eq!(findings(rule, WELL_TYPED), [], "{}", rule.name);
        }
    }
}

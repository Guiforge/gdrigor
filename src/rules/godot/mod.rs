//! Rules about Godot practices.

use gdsyntax::ast::{
    Assignment, AstNode, CallExpr, ElifClause, Expr, ForStmt, Func, IfStmt, Param, Type, Var,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::Rule;
use crate::context::{Context, code, enclosing_function, is_call_to, receiver_code};
use crate::project::Kind;

mod allocation_in_draw;
mod archive_path_traversal;
mod assert_with_side_effect;
mod await_emitted_signal;
mod await_in_callback;
pub mod await_in_live_iteration;
mod await_in_process;
mod await_killable_tween;
mod call_by_literal_name;
mod expression_from_data;
mod find_child_unowned;
mod fragile_node_path;
mod godot3_connect;
mod inexact_float_equality;
mod is_class_script_name;
mod load_in_process;
mod load_user_resource;
mod misplaced_doc_comment;
pub mod missing_node_path;
pub mod missing_signal_method;
mod objects_from_file;
mod packed_array_in_constant;
mod regex;
mod remove_child_without_free;
mod repeated_lambda_connect;
mod shallow_nested_copy;
mod shared_resource_mutation;
mod string_signal_connect;
mod thread_not_joined;
mod tr_formatted;
mod tween_without_kill;
mod typed_array_from_map;
pub mod unawaited_task;
mod unbound_tree_tween;
mod unchecked_file_open;
mod use_after_free;

pub const RULES: &[Rule] = &[
    objects_from_file::RULE,
    load_user_resource::RULE,
    expression_from_data::RULE,
    archive_path_traversal::RULE,
    tr_formatted::RULE,
    is_class_script_name::RULE,
    unchecked_file_open::RULE,
    await_killable_tween::RULE,
    tween_without_kill::RULE,
    unbound_tree_tween::RULE,
    await_in_process::RULE,
    load_in_process::RULE,
    typed_array_from_map::RULE,
    packed_array_in_constant::RULE,
    shallow_nested_copy::RULE,
    assert_with_side_effect::RULE,
    godot3_connect::RULE,
    string_signal_connect::RULE,
    fragile_node_path::RULE,
    find_child_unowned::RULE,
    shared_resource_mutation::RULE,
    allocation_in_draw::RULE,
    await_in_live_iteration::RULE,
    regex::IN_LOOP,
    regex::UNCHECKED_MATCH,
    regex::INVALID,
    misplaced_doc_comment::RULE,
    await_emitted_signal::RULE,
    await_in_callback::RULE,
    use_after_free::RULE,
    thread_not_joined::RULE,
    unawaited_task::RULE,
    repeated_lambda_connect::RULE,
    remove_child_without_free::RULE,
    call_by_literal_name::RULE,
    inexact_float_equality::RULE,
    missing_signal_method::RULE,
    missing_node_path::RULE,
];

fn descendants_of<N: AstNode>(node: &SyntaxNode) -> impl Iterator<Item = N> {
    node.descendants().filter_map(N::cast)
}

/// Like `descendants_of`, but skips lambdas: their body does not run where it is written.
fn descendants_outside_lambdas<N: AstNode>(node: &SyntaxNode) -> impl Iterator<Item = N> {
    node.descendants()
        .filter(move |n| enclosing_function(n).is_none_or(|f| f.kind() != SyntaxKind::LAMBDA))
        .filter_map(N::cast)
}

fn runs_every_frame(f: &Func) -> bool {
    f.name()
        .is_some_and(|n| matches!(n.text(), "_process" | "_physics_process" | "_draw"))
}

/// A constant or an exported variable: its text is written in the project, not read from a file.
fn is_of_the_project(cx: &Context, text: &Expr) -> bool {
    let Expr::Name(n) = text else { return false };
    n.name().is_some_and(|name| {
        cx.declarations()
            .iter()
            .any(|d| d.name == name.text() && (d.kind == Kind::Constant || d.exported))
    })
}

/// The names of the variables and parameters that hold a `class`, such as a `ConfigFile`.
fn holders(cx: &Context, class: &str) -> Vec<String> {
    if !cx.writes(class) {
        return Vec::new();
    }
    let is_class = |t: Option<Type>| t.is_some_and(|t| t.text().trim() == class);
    let new = format!("{class} . new ( )");
    let variables = cx.nodes::<Var>(SyntaxKind::VAR).filter(|v| {
        is_class(v.declared_type()) || v.initializer().is_some_and(|i| code(i.syntax()) == new)
    });
    let parameters = cx
        .nodes::<Param>(SyntaxKind::PARAM)
        .filter(|p| is_class(p.declared_type()));
    variables
        .filter_map(|v| v.name())
        .chain(parameters.filter_map(|p| p.name()))
        .map(|name| name.text().to_string())
        .collect()
}

/// `load(...)` or `ResourceLoader.load(...)`: a `load` method of another object is not it.
fn is_load(call: &CallExpr) -> bool {
    is_call_to(call, &["load"]) && receiver_code(call).is_none_or(|r| r == "ResourceLoader")
}

/// Inside an `if` that saw the value missing or a key just pressed, so it is only built once.
fn under_one_time_guard(node: &SyntaxNode) -> bool {
    let target = node
        .ancestors()
        .find_map(Assignment::cast)
        .and_then(|a| a.target())
        .map(|t| code(t.syntax()));
    let runs_once = |n: SyntaxNode| {
        let text = code(&n);
        text.ends_with("== null")
            || text.starts_with("null ==")
            || text.starts_with("not is_instance_valid (")
            || target.as_ref().is_some_and(|t| text == format!("not {t}"))
    };
    under_just_pressed(node)
        || conditions_around(node).any(|c| c.syntax().descendants().any(runs_once))
}

/// Under `if Input.is_action_just_pressed(...)`, or a function of the project with such a name.
fn under_just_pressed(node: &SyntaxNode) -> bool {
    conditions_around(node).any(|c| code(c.syntax()).contains("action_just_"))
}

/// The conditions of each `if` and `elif` that holds the node in its body.
fn conditions_around(node: &SyntaxNode) -> impl Iterator<Item = Expr> {
    let branches = node.ancestors().filter_map(|a| {
        let elif = ElifClause::cast(a.clone()).map(|e| (e.condition(), e.body()));
        elif.or_else(|| IfStmt::cast(a).map(|i| (i.condition(), i.body())))
    });
    branches
        // The `else` of `if x == null:` is not guarded.
        .filter(|(_, body)| {
            body.as_ref()
                .is_some_and(|b| b.syntax().text_range().contains_range(node.text_range()))
        })
        .filter_map(|(condition, _)| condition)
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

/// Everything the function puts in `name`: declaration, assignment or loop.
fn sources(f: &SyntaxNode, name: &str) -> Vec<Expr> {
    let declarations = descendants_of::<Var>(f)
        .filter(|v| v.name().is_some_and(|n| n.text() == name))
        .filter_map(|v| v.initializer());
    let assignments = descendants_of::<Assignment>(f)
        .filter(|a| a.target().is_some_and(|t| code(t.syntax()) == name))
        .filter_map(|a| a.value());
    let loops = descendants_of::<ForStmt>(f)
        .filter(|for_loop| for_loop.variable().is_some_and(|n| n.text() == name))
        .filter_map(|for_loop| for_loop.iterable());
    declarations.chain(assignments).chain(loops).collect()
}

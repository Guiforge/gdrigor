//! Rules about Godot practices.

use gdsyntax::ast::{Assignment, AstNode, Expr, Func, IfStmt};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{Finding, Rule};
use crate::context::{code, enclosing_function, start, strip_parens};

mod allocation_in_draw;
mod assert_with_side_effect;
mod await_emitted_signal;
mod await_in_live_iteration;
mod await_in_process;
mod await_killable_tween;
mod call_by_literal_name;
mod find_child_unowned;
mod fragile_node_path;
mod inexact_float_equality;
mod load_in_process;
mod load_user_resource;
mod misplaced_doc_comment;
mod objects_from_file;
mod regex;
mod remove_child_without_free;
mod repeated_lambda_connect;
mod shallow_nested_copy;
mod shared_resource_mutation;
mod string_signal_connect;
mod tween_without_kill;
mod typed_array_from_map;
mod unbound_tree_tween;
mod unchecked_file_open;
mod use_after_free;

pub const RULES: &[Rule] = &[
    objects_from_file::RULE,
    load_user_resource::RULE,
    unchecked_file_open::RULE,
    await_killable_tween::RULE,
    tween_without_kill::RULE,
    unbound_tree_tween::RULE,
    await_in_process::RULE,
    load_in_process::RULE,
    typed_array_from_map::RULE,
    shallow_nested_copy::RULE,
    assert_with_side_effect::RULE,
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
    use_after_free::RULE,
    repeated_lambda_connect::RULE,
    remove_child_without_free::RULE,
    call_by_literal_name::RULE,
    inexact_float_equality::RULE,
];

fn report(findings: &mut Vec<Finding>, node: &SyntaxNode, message: impl Into<String>) {
    findings.push(Finding {
        offset: start(node),
        message: message.into(),
    });
}

/// The value of a literal string, `&"name"` or `^"path"`.
fn text(e: &Expr) -> Option<String> {
    let Expr::Literal(l) = strip_parens(e.clone()) else {
        return None;
    };
    match l.value()? {
        LiteralValue::String(s) | LiteralValue::StringName(s) | LiteralValue::NodePath(s) => {
            Some(s)
        }
        _ => None,
    }
}

fn function(node: &SyntaxNode) -> Option<Func> {
    node.ancestors().find_map(Func::cast)
}

fn descendants_of<N: AstNode>(node: &SyntaxNode) -> impl Iterator<Item = N> {
    node.descendants().filter_map(N::cast)
}

/// Like `descendants_of`, but skips lambdas: their body does not run where it is written.
fn direct_children<N: AstNode>(node: &SyntaxNode) -> impl Iterator<Item = N> {
    node.descendants()
        .filter(move |n| enclosing_function(n).is_none_or(|c| c.kind() != SyntaxKind::LAMBDA))
        .filter_map(N::cast)
}

/// Inside an `if` that saw the value missing, so it is only built once.
fn under_null_guard(node: &SyntaxNode) -> bool {
    let target = node
        .ancestors()
        .find_map(Assignment::cast)
        .and_then(|a| a.target())
        .map(|t| code(t.syntax()));
    let tests_absence = |n: SyntaxNode| {
        let text = code(&n);
        text.ends_with("== null")
            || text.starts_with("null ==")
            || text.starts_with("not is_instance_valid (")
            || target.as_ref().is_some_and(|t| text == format!("not {t}"))
    };
    node.ancestors()
        .filter_map(IfStmt::cast)
        // The `else` of `if x == null:` is not guarded.
        .filter(|i| {
            i.body()
                .is_some_and(|b| b.syntax().text_range().contains_range(node.text_range()))
        })
        .filter_map(|i| i.condition())
        .any(|c| c.syntax().descendants().any(tests_absence))
}

//! General anti-patterns.

use gdsyntax::ast::Func;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::Rule;
use super::unused::VIRTUAL_METHODS;

mod collapsible_else_if;
mod duplicate_condition;
mod duplicate_match_pattern;
mod find_as_condition;
mod format_arguments;
pub(super) mod identical_branches;
mod ignored_result;
mod in_keys;
mod loop_variable_overwrite;
mod map_for_side_effect;
mod modified_while_iterating;
mod nan_comparison;
pub(super) mod needless_bool;
mod non_strict_sort_comparator;
pub(super) mod null_check_on_value;
mod or_literal;
mod range_zero_start;
pub mod repeated_string;
mod self_assignment;
mod size_zero;
mod strip_characters;
pub mod too_many_arguments;

pub const RULES: &[Rule] = &[
    size_zero::RULE,
    self_assignment::RULE,
    duplicate_match_pattern::RULE,
    duplicate_condition::RULE,
    in_keys::RULE,
    strip_characters::RULE,
    or_literal::RULE,
    find_as_condition::RULE,
    modified_while_iterating::RULE,
    ignored_result::RULE,
    map_for_side_effect::RULE,
    format_arguments::RULE,
    loop_variable_overwrite::RULE,
    non_strict_sort_comparator::RULE,
    nan_comparison::RULE,
    null_check_on_value::RULE,
    collapsible_else_if::RULE,
    needless_bool::RULE,
    identical_branches::RULE,
    range_zero_start::RULE,
    repeated_string::RULE,
    too_many_arguments::RULE,
];

/// The engine imposes the signature of this method. `_init` chooses its own parameters.
pub(super) fn has_imposed_signature(function: &Func) -> bool {
    function
        .name()
        .is_some_and(|n| n.text() != "_init" && VIRTUAL_METHODS.lines().any(|v| v == n.text()))
}

fn in_lambda(node: &SyntaxNode, limit: &SyntaxNode) -> bool {
    node.ancestors()
        .take_while(|a| a != limit)
        .any(|a| a.kind() == SyntaxKind::LAMBDA)
}

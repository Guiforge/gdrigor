//! Size, complexity and readability: code that is harder to follow than it needs to be.

use super::Rule;

mod collapsible_if;
mod commented_out_code;
pub mod duplicated_block;
pub mod file_too_long;
pub mod functions;
mod has_then_index;
mod identical_elif;
mod inner_class_name;
mod negated_comparison;
mod negated_operator;
mod nested_ternary;
mod non_augmented_assignment;
mod unknown_doc_param;

pub const RULES: &[Rule] = &[
    functions::TOO_LONG,
    functions::TOO_COMPLEX,
    functions::DEEP_NESTING,
    file_too_long::RULE,
    identical_elif::RULE,
    commented_out_code::RULE,
    duplicated_block::RULE,
    inner_class_name::RULE,
    collapsible_if::RULE,
    negated_comparison::RULE,
    negated_operator::RULE,
    non_augmented_assignment::RULE,
    has_then_index::RULE,
    nested_ternary::RULE,
    unknown_doc_param::RULE,
];

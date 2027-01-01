//! Structure rules taken from the GDQuest linter, with its flaws fixed.

use crate::rules::Rule;

mod comparison_with_itself;
mod duplicated_load;
pub(super) mod no_else_return;
mod private_access;
mod standalone_expression;
mod unnecessary_pass;
mod unused_argument;

pub const RULES: &[Rule] = &[
    comparison_with_itself::RULE,
    duplicated_load::RULE,
    no_else_return::RULE,
    private_access::RULE,
    standalone_expression::RULE,
    unnecessary_pass::RULE,
    unused_argument::RULE,
];

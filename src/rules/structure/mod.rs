//! Rules about what is written and does nothing, most taken from the GDQuest linter.

use crate::rules::Rule;

mod comparison_with_itself;
mod duplicated_load;
pub(super) mod no_else_return;
mod private_access;
mod standalone_expression;
mod unnecessary_pass;
mod unused_argument;
mod unused_variable;

pub const RULES: &[Rule] = &[
    comparison_with_itself::RULE,
    duplicated_load::RULE,
    no_else_return::RULE,
    private_access::RULE,
    standalone_expression::RULE,
    unnecessary_pass::RULE,
    unused_argument::RULE,
    unused_variable::RULE,
];

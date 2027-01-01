//! The tests of the project. The `check-function` setting names the function they check with;
//! without it, these rules do nothing.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Expr, Var};

use super::Rule;
use super::unused::VIRTUAL_METHODS;
use crate::context::{Context, called_name, receiver};
use call_graph::Reachability;

mod always_true_check;
pub mod call_graph;
mod duplicate_check_name;
mod test_never_run;
mod test_without_check;

pub const RULES: &[Rule] = &[
    test_never_run::RULE,
    test_without_check::RULE,
    always_true_check::RULE,
    duplicate_check_name::RULE,
];

/// The position of this script in the project, and what its tests reach. `None` outside tests.
fn reachability<'a>(cx: &Context<'a>) -> Option<(usize, &'a Reachability)> {
    let project = cx.project;
    if !cx.is_test() || project.settings.check_function.is_none() {
        return None;
    }
    let script = project
        .scripts
        .binary_search_by(|s| s.path.as_str().cmp(cx.file))
        .ok()?;
    let reachability = project
        .reachability
        .get_or_init(|| call_graph::reachability(project, VIRTUAL_METHODS));
    Some((script, reachability))
}

/// The checks of a test file: `check(...)`, and `c.call(...)` after `var c := Checks.check`.
/// Empty outside tests.
fn checks(cx: &Context) -> Vec<CallExpr> {
    let Some(check_function) = &cx.project.settings.check_function else {
        return Vec::new();
    };
    if !cx.is_test() || !cx.writes(check_function) {
        return Vec::new();
    }
    let name = |e: Expr| match e {
        Expr::Name(n) => n.name(),
        Expr::Attribute(a) => a.name(),
        _ => None,
    };
    let aliases: Vec<String> = cx
        .nodes::<Var>(SyntaxKind::VAR)
        .filter(|v| {
            let value = v.syntax().children().find_map(Expr::cast);
            value
                .and_then(name)
                .is_some_and(|token| token.text() == check_function)
        })
        .filter_map(|v| Some(v.name()?.text().to_string()))
        .collect();
    cx.calls(&[check_function, "call"])
        .filter(|call| {
            called_name(call).as_ref() == Some(check_function)
                || receiver(call)
                    .and_then(name)
                    .is_some_and(|token| aliases.iter().any(|a| a == token.text()))
        })
        .collect()
}

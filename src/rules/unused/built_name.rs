//! `o.call("create_menu_" + name)`: a function called by a name that the code builds.

use std::collections::HashSet;

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, BinaryExpr, BinaryOp, CallExpr, Expr, Var};

use crate::context::{is_call_to, nodes, string_value};
use crate::index::Index;
use crate::project::Project;

/// The texts that start or end with `_` and are joined into the name of a called function:
/// `create_menu_` for `o.call("create_menu_" + name)` or `o.call("create_menu_%s" % name)`,
/// directly or through a variable.
pub fn parts(index: &Index) -> Vec<String> {
    const CALLS: [&str; 5] = ["call", "callv", "call_deferred", "has_method", "Callable"];
    if !CALLS.iter().any(|name| index.names.contains_key(name)) {
        return Vec::new();
    }
    let calls = nodes::<CallExpr>(index, SyntaxKind::CALL).filter(|c| is_call_to(c, &CALLS));
    let arguments: Vec<Expr> = calls
        .flat_map(|c| c.arguments().collect::<Vec<_>>())
        .collect();
    let name = |e: &Expr| match e {
        Expr::Name(n) => n.name().map(|token| token.text().to_string()),
        _ => None,
    };
    let called: HashSet<String> = arguments.iter().filter_map(name).collect();
    let declared = nodes::<Var>(index, SyntaxKind::VAR)
        .filter(|v| v.name().is_some_and(|n| called.contains(n.text())))
        .filter_map(|v| v.initializer());
    let assigned = nodes::<Assignment>(index, SyntaxKind::ASSIGNMENT)
        .filter(|a| {
            a.target()
                .and_then(|t| name(&t))
                .is_some_and(|n| called.contains(&n))
        })
        .filter_map(|a| a.value());
    let joined = arguments
        .into_iter()
        .chain(declared)
        .chain(assigned)
        .flat_map(|e| {
            let binaries = e.syntax().descendants().filter_map(BinaryExpr::cast);
            binaries
                .filter(|b| matches!(b.op(), Some(BinaryOp::Add | BinaryOp::Modulo)))
                .collect::<Vec<_>>()
        });
    let texts = joined
        .flat_map(|b| [b.lhs(), b.rhs()])
        .flatten()
        .filter_map(string_value);
    let parts = texts.flat_map(|text| text.split("%s").map(str::to_string).collect::<Vec<_>>());
    // `"get_" + name` or `"_on_" + name` would spare half of the project.
    parts
        .filter(|part| part.starts_with('_') || part.ends_with('_'))
        .filter(|part| part.trim_matches('_').len() > 3)
        .collect()
}

pub fn may_call(project: &Project, function: &str) -> bool {
    has_listed_prefix(project, function) || has_joined_part(project, function)
}

/// A runner lists the methods, and a string such as `"benchmark_"` says which ones it calls.
fn has_listed_prefix(project: &Project, function: &str) -> bool {
    let lists = ["get_method_list", "get_script_method_list"].map(|name| project.mentions(name));
    lists.iter().any(|m| m.code + m.test_code > 0)
        && function.match_indices('_').any(|(end, _)| {
            let prefix = function.get(..=end).unwrap_or_default();
            prefix.trim_matches('_').len() > 3 && project.is_in_data(prefix)
        })
}

fn has_joined_part(project: &Project, function: &str) -> bool {
    let mut parts = project.scripts.iter().flat_map(|s| &s.name_parts);
    parts.any(|part| {
        part.ends_with('_') && function.starts_with(part.as_str())
            || part.starts_with('_') && function.ends_with(part.as_str())
    })
}

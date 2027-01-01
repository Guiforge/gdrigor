//! Dictionaries read key by key, like shader parameters: `for k in params`. A class has no keys to
//! walk.

use std::collections::HashSet;

use gdsyntax::ast::{AstNode, CallExpr, Expr, ForStmt, NameRef, ParamList, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{
    Context, called_name, code, enclosing_function, enclosing_named_function, is_call_to, nodes,
    receiver,
};
use crate::index::Index;

/// The function and the position of each parameter it walks, or hands to a function of the same
/// file that does.
pub fn walked_parameters(index: &Index) -> HashSet<(String, usize)> {
    let mut walked: HashSet<_> = nodes::<ForStmt>(index, SyntaxKind::FOR_STMT)
        .filter_map(|f| parameter(&walked_value(&f)?))
        .collect();
    let mut count = 0;
    while walked.len() > count {
        count = walked.len();
        let handed: Vec<_> = nodes::<CallExpr>(index, SyntaxKind::CALL)
            .filter_map(|call| Some((called_name(&call)?, call)))
            .flat_map(|(name, call)| {
                let arguments = call.arguments().enumerate();
                let arguments = arguments.filter(|(i, _)| walked.contains(&(name.clone(), *i)));
                arguments
                    .filter_map(|(_, a)| parameter(&a))
                    .collect::<Vec<_>>()
            })
            .collect();
        walked.extend(handed);
    }
    walked
}

/// The `d` of `for k in d` or `for k in d.keys()`.
fn walked_value(f: &ForStmt) -> Option<Expr> {
    match f.iterable()? {
        Expr::Call(call) if is_call_to(&call, &["keys"]) => receiver(&call),
        value => Some(value),
    }
}

/// The function around this name and the position of the parameter it reads.
fn parameter(value: &Expr) -> Option<(String, usize)> {
    let function = enclosing_named_function(value.syntax())?;
    let name = code(value.syntax());
    let position = function
        .params()
        .iter()
        .flat_map(ParamList::params)
        .position(|p| p.name().is_some_and(|token| token.text() == name))?;
    Some((function.name()?.text().to_string(), position))
}

/// The dictionary, or the variable that holds it, is walked here or by the function it is given to.
pub fn is_walked(cx: &Context, d: &SyntaxNode) -> bool {
    let (Some(variable), Some(function)) = (d.parent().and_then(Var::cast), enclosing_function(d))
    else {
        return is_given_to_walker(cx, d);
    };
    let Some(name) = variable.name() else {
        return false;
    };
    function.descendants().any(|n| match n.kind() {
        SyntaxKind::FOR_STMT => ForStmt::cast(n)
            .and_then(|f| walked_value(&f))
            .is_some_and(|value| code(value.syntax()) == name.text()),
        SyntaxKind::NAME_REF => {
            is_given_to_walker(cx, &n)
                && NameRef::cast(n)
                    .and_then(|n| n.name())
                    .is_some_and(|token| token.text() == name.text())
        }
        _ => false,
    })
}

fn is_given_to_walker(cx: &Context, argument: &SyntaxNode) -> bool {
    let call = argument
        .parent()
        .filter(|list| list.kind() == SyntaxKind::ARG_LIST)
        .and_then(|list| list.parent())
        .and_then(CallExpr::cast);
    let Some((name, call)) = call.and_then(|call| Some((called_name(&call)?, call))) else {
        return false;
    };
    let position = call.arguments().position(|a| a.syntax() == argument);
    position.is_some_and(|position| {
        let parameter = (name, position);
        let mut scripts = cx.project.scripts.iter();
        scripts.any(|script| script.walked_parameters.contains(&parameter))
    })
}

//! The type already written where a value lands, in this file or elsewhere in the project.

use gdsyntax::ast::{
    Assignment, AstNode, CallExpr, Class, Expr, ForStmt, Func, LambdaExpr, Param, Type, Var,
};
use gdsyntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use super::{is_closed, is_precise, type_code};
use crate::context::{Context, called_name, is_call_to, receiver};
use crate::project::{Declaration, Kind};

/// One entry per possible declaration, `None` when it writes no type. Empty: nothing is known.
type Candidates = Vec<Option<String>>;

/// Every possible declaration is precise, and at least one takes a dictionary.
pub fn is_typed_table(cx: &Context, node: &SyntaxNode) -> bool {
    let types = expected_types(cx, node);
    let is_complete = |t: &str| {
        if t.contains('[') {
            is_precise(t)
        } else {
            is_closed(t)
        }
    };
    types.iter().all(|t| t.as_deref().is_some_and(is_complete))
        && types.iter().flatten().any(|t| t.starts_with("Dictionary"))
}

/// A possible declaration gives the type of the elements.
pub fn is_typed_list(cx: &Context, node: &SyntaxNode) -> bool {
    let types = expected_types(cx, node);
    types.iter().flatten().any(|t| is_precise(t))
}

/// A possible declaration of this variable gives the type of its elements. In
/// `for k in table.keys()`, the type of `table` does.
pub fn is_typed_source(cx: &Context, source: &Expr) -> bool {
    if let Expr::Call(call) = source
        && is_call_to(call, &["keys", "values"])
    {
        return receiver(call).is_some_and(|table| is_typed_source(cx, &table));
    }
    let types = target_types(cx, source);
    types.iter().flatten().any(|t| is_precise(t))
}

fn expected_types(cx: &Context, node: &SyntaxNode) -> Candidates {
    let Some(parent) = node.parent() else {
        return Vec::new();
    };
    let single = |t: Option<Type>| vec![t.as_ref().map(type_code)];
    match parent.kind() {
        SyntaxKind::PAREN_EXPR | SyntaxKind::TERNARY_EXPR => expected_types(cx, &parent),
        SyntaxKind::VAR | SyntaxKind::CONST | SyntaxKind::PARAM => {
            single(parent.children().find_map(Type::cast))
        }
        SyntaxKind::RETURN_STMT => single(enclosing_return_type(&parent)),
        SyntaxKind::ASSIGNMENT => Assignment::cast(parent)
            .and_then(|a| a.target())
            .map_or_else(Vec::new, |target| target_types(cx, &target)),
        SyntaxKind::ARG_LIST => {
            let position = parent
                .children()
                .filter_map(Expr::cast)
                .position(|e| e.syntax() == node);
            let call = parent.parent().and_then(CallExpr::cast);
            call.zip(position)
                .and_then(|(call, position)| argument_types(cx, &call, position))
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// What the function, lambda or `get:` around a `return` declares.
fn enclosing_return_type(statement: &SyntaxNode) -> Option<Type> {
    statement.ancestors().find_map(|a| match a.kind() {
        SyntaxKind::FUNC => Some(Func::cast(a)?.return_type()),
        SyntaxKind::LAMBDA => Some(LambdaExpr::cast(a)?.return_type()),
        SyntaxKind::GETTER => Some(a.ancestors().find_map(Var::cast)?.declared_type()),
        _ => None,
    })?
}

/// The name and type of a variable, a parameter or a loop variable.
pub fn name_and_type(n: &SyntaxNode) -> Option<(SyntaxToken, Option<Type>)> {
    let name = match n.kind() {
        SyntaxKind::VAR => Var::cast(n.clone())?.name(),
        SyntaxKind::PARAM => Param::cast(n.clone())?.name(),
        SyntaxKind::FOR_STMT => ForStmt::cast(n.clone())?.variable(),
        _ => None,
    }?;
    Some((name, n.children().find_map(Type::cast)))
}

/// The types declared for an assigned name or field.
fn target_types(cx: &Context, target: &Expr) -> Candidates {
    let node = target.syntax();
    let (name, is_own) = match target {
        Expr::Name(n) => (n.name(), true),
        Expr::Attribute(a) => (a.name(), matches!(a.base(), Some(Expr::SelfExpr(_)))),
        _ => return Vec::new(),
    };
    let Some(name) = name else { return Vec::new() };
    if matches!(target, Expr::Name(_)) {
        // A local hides the member of the same name, and a lambda sees the locals around it.
        let functions = node
            .ancestors()
            .filter(|a| matches!(a.kind(), SyntaxKind::FUNC | SyntaxKind::LAMBDA));
        for function in functions {
            let locals: Candidates = function
                .descendants()
                .filter_map(|n| name_and_type(&n))
                .filter(|(n, _)| n.text() == name.text())
                .map(|(_, t)| t.as_ref().map(type_code))
                .collect();
            if !locals.is_empty() {
                return locals;
            }
        }
    }
    members(cx, node, name.text(), Kind::Variable, is_own)
        .into_iter()
        .map(|d| d.declared_type.clone())
        .collect()
}

/// The types of the parameter that receives the argument at this position.
fn argument_types(cx: &Context, call: &CallExpr, position: usize) -> Option<Candidates> {
    let name = called_name(call)?;
    let base = receiver(call);
    // The methods of `Dictionary` that take a dictionary of the same type.
    if matches!(name.as_str(), "merge" | "merged" | "assign")
        && !cx.project.declares_function(&name)
    {
        return Some(target_types(cx, &base?));
    }
    let functions = if name == "new" {
        let class_name = match base? {
            Expr::Name(n) => n.name(),
            Expr::Attribute(a) => a.name(),
            _ => None,
        }?;
        constructors(cx, class_name.text())
    } else {
        let is_own = matches!(base, None | Some(Expr::SelfExpr(_)));
        members(cx, call.syntax(), &name, Kind::Function, is_own)
    };
    let parameter = |d: &Declaration| d.parameters.get(position).cloned().flatten();
    Some(functions.into_iter().map(parameter).collect())
}

/// The `_init` of an inner class or of a `class_name`.
fn constructors<'a>(cx: &'a Context, class_name: &str) -> Vec<&'a Declaration> {
    cx.project
        .declarations_of("_init")
        .filter(|(script, d)| match &d.parent {
            Some(parent) => parent == class_name,
            // `class_name` is always the first declaration of its script.
            None => script
                .declarations
                .first()
                .is_some_and(|c| c.name == class_name),
        })
        .map(|(_, d)| d)
        .collect()
}

/// The members with this name: those of the class around the node when `is_own`; otherwise, or
/// when they are inherited, those of the whole project.
fn members<'a>(
    cx: &'a Context,
    node: &SyntaxNode,
    name: &str,
    kind: Kind,
    is_own: bool,
) -> Vec<&'a Declaration> {
    if is_own {
        let class = node.ancestors().find_map(Class::cast);
        let class_name = class.and_then(|c| c.name());
        let own: Vec<&Declaration> = cx
            .declarations()
            .iter()
            .filter(|d| d.name == name)
            .filter(|d| d.parent.as_deref() == class_name.as_ref().map(SyntaxToken::text))
            .collect();
        if !own.is_empty() {
            return own;
        }
    }
    cx.project
        .declarations_of(name)
        .map(|(_, d)| d)
        .filter(|d| d.kind == kind)
        .collect()
}

//! Functions that only accept a dictionary: they walk its keys, like `for k in params`, or call its
//! methods. A class has neither.

use std::collections::HashSet;

use gdsyntax::ast::{
    AstNode, CallExpr, Expr, ForStmt, NameRef, Param, ParamList, TypeTestExpr, Var,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::type_code;
use crate::context::{
    Context, call_with_argument, called_name, code, enclosing_function, enclosing_named_function,
    is_call_to, nodes, receiver,
};
use crate::index::Index;
use crate::project::{Kind, Script};
use crate::rules::engine;

/// Which of the two sets of `walked_parameters` of a script to read.
pub type Parameters = fn(&Script) -> &HashSet<(String, usize)>;

/// The function and the position of each parameter it walks, tests with `is Dictionary`, `has` or
/// `erase`, declares as a `Dictionary`, or hands to a function of the same file that does.
/// With `only_loops`, the walked ones alone: their keys are data.
pub fn walked_parameters(index: &Index, only_loops: bool) -> HashSet<(String, usize)> {
    let is_dictionary = |t| type_code(&t) == "Dictionary";
    let tested = nodes::<TypeTestExpr>(index, SyntaxKind::TYPE_TEST)
        .filter(|test| test.tested_type().is_some_and(is_dictionary))
        .filter_map(|test| parameter(test.operand()?.syntax()));
    let asked = nodes::<CallExpr>(index, SyntaxKind::CALL)
        .filter(|call| is_call_to(call, &["has", "erase"]))
        .filter_map(|call| parameter(receiver(&call)?.syntax()));
    // `arg := {}` declares it too.
    let is_inferred = |p: &Param| {
        matches!(p.default_value(), Some(Expr::Dict(_)))
            && p.syntax().text().to_string().contains(":=")
    };
    let declared = nodes::<Param>(index, SyntaxKind::PARAM)
        .filter(|p| p.declared_type().is_some_and(is_dictionary) || is_inferred(p))
        .filter_map(|p| parameter(p.syntax()));
    let mut walked: HashSet<_> = nodes::<ForStmt>(index, SyntaxKind::FOR_STMT)
        .filter_map(|f| parameter(walked_value(&f)?.syntax()))
        .chain(tested.chain(asked).chain(declared).filter(|_| !only_loops))
        .collect();
    let mut count = 0;
    while walked.len() > count {
        count = walked.len();
        let handed: Vec<_> = nodes::<CallExpr>(index, SyntaxKind::CALL)
            .filter_map(|call| Some((called_name(&call)?, call)))
            .flat_map(|(name, call)| {
                let arguments = call.arguments().enumerate();
                let arguments = arguments
                    .filter(|(_, a)| matches!(a, Expr::Name(_)))
                    .filter(|(i, _)| walked.contains(&(name.clone(), *i)));
                arguments
                    .filter_map(|(_, a)| parameter(a.syntax()))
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

/// The function around this name, or around the parameter itself, and the position of the parameter.
fn parameter(node: &SyntaxNode) -> Option<(String, usize)> {
    let name = match Param::cast(node.clone()) {
        Some(p) => p.name()?,
        None => NameRef::cast(node.clone())?.name()?,
    };
    let function = enclosing_named_function(node)?;
    let position = function
        .params()
        .iter()
        .flat_map(ParamList::params)
        .position(|p| p.name().is_some_and(|token| token.text() == name.text()))?;
    Some((function.name()?.text().to_string(), position))
}

/// The dictionary, or the variable that holds it, is walked here or by the function it is given to.
pub fn is_walked(cx: &Context, d: &SyntaxNode, parameters: Parameters) -> bool {
    let (Some(variable), Some(function)) = (d.parent().and_then(Var::cast), enclosing_function(d))
    else {
        return is_given_to_walker(cx, d, parameters);
    };
    let Some(name) = variable.name() else {
        return false;
    };
    function.descendants().any(|n| match n.kind() {
        SyntaxKind::FOR_STMT => ForStmt::cast(n)
            .and_then(|f| walked_value(&f))
            .is_some_and(|value| code(value.syntax()) == name.text()),
        SyntaxKind::NAME_REF => {
            NameRef::cast(n.clone())
                .and_then(|n| n.name())
                .is_some_and(|token| token.text() == name.text())
                && is_given_to_walker(cx, &n, parameters)
        }
        _ => false,
    })
}

fn is_given_to_walker(cx: &Context, node: &SyntaxNode, parameters: Parameters) -> bool {
    // `paste({"nodes": [{"x": 1, "y": 2}]})`: what such a dictionary holds is data too.
    let argument = &literals_around(node)
        .last()
        .filter(|outer| outer.kind() == SyntaxKind::DICT)
        .unwrap_or_else(|| node.clone());
    let Some((name, call)) =
        call_with_argument(argument).and_then(|call| Some((called_name(&call)?, call)))
    else {
        return false;
    };
    let position = call.arguments().position(|a| a.syntax() == argument);
    position.is_some_and(|position| {
        let parameter = (name.clone(), position);
        let walks = |script: &Script| parameters(script).contains(&parameter);
        let declares = |script: &Script| {
            let mut all = script.declarations.iter();
            all.any(|d| d.kind == Kind::Function && d.name == name)
        };
        // The callee, if the code shows it. Else all its namesakes must walk.
        let known = known_callee(cx, &call).and_then(|script| {
            let (chain, _) = engine::lineage(cx.project, script);
            chain.into_iter().find(|s| declares(s))
        });
        if let Some(script) = known {
            return walks(script);
        }
        let scripts = cx.project.scripts.iter().filter(|s| !s.is_test);
        let mut namesakes = scripts.filter(|s| declares(s)).peekable();
        namesakes.peek().is_some() && namesakes.all(walks)
    })
}

/// The script of `f()`, `self.f()`, `City.f()`, or `city.f()` where `city` is declared as a `City`.
fn known_callee<'a>(cx: &Context<'a>, call: &CallExpr) -> Option<&'a Script> {
    let Some(object) = receiver(call) else {
        return cx.project.script(cx.file);
    };
    let name = match &object {
        Expr::SelfExpr(_) => return cx.project.script(cx.file),
        Expr::Name(n) => n.name()?,
        _ => return None,
    };
    let declared = |node: &SyntaxNode| {
        let (found, t) = match node.kind() {
            SyntaxKind::VAR => Var::cast(node.clone()).map(|v| (v.name(), v.declared_type()))?,
            SyntaxKind::PARAM => {
                Param::cast(node.clone()).map(|p| (p.name(), p.declared_type()))?
            }
            _ => return None,
        };
        (found?.text() == name.text()).then_some(t?)
    };
    let typed = cx.tree.root().descendants().find_map(|n| declared(&n));
    let class = typed.map_or_else(|| name.text().to_string(), |t| type_code(&t));
    let mut scripts = cx.project.scripts.iter();
    scripts.find(|s| s.class_name.as_deref() == Some(class.as_str()))
}

/// The dictionaries and lists that hold this node, the closest first.
pub fn literals_around(node: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    node.ancestors().skip(1).take_while(|a| {
        matches!(
            a.kind(),
            SyntaxKind::DICT
                | SyntaxKind::DICT_ENTRY
                | SyntaxKind::ARRAY
                | SyntaxKind::PAREN_EXPR
                | SyntaxKind::TERNARY_EXPR
        )
    })
}

//! Conventions of a project, mostly set in `gdrigor.toml`, and the helpers they share.

use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, Literal, Var};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, code, enclosing_function, is_local};
use crate::project::{Kind, Script};
use crate::rules::Rule;

mod banned_word;
mod button_without_focus_none;
mod copied_color;
mod copied_name;
mod global_random;
mod hardcoded_user_path;
mod missing_res_path;
mod missing_uid;
mod off_scale_spacing;
mod small_font;
mod unconditional_redraw;
mod undocumented_script;
mod unseeded_rng;

pub const RULES: &[Rule] = &[
    global_random::RULE,
    copied_name::RULE,
    unseeded_rng::RULE,
    copied_color::RULE,
    off_scale_spacing::RULE,
    button_without_focus_none::RULE,
    banned_word::RULE,
    hardcoded_user_path::RULE,
    small_font::RULE,
    unconditional_redraw::RULE,
    missing_res_path::RULE,
    missing_uid::RULE,
    undocumented_script::RULE,
];

fn string_value(literal: &Literal) -> Option<String> {
    match literal.value()? {
        LiteralValue::String(s) => Some(s),
        _ => None,
    }
}

/// The call that has this node as a direct argument.
fn call_with_argument(node: &SyntaxNode) -> Option<CallExpr> {
    let list = node.parent()?;
    (list.kind() == SyntaxKind::ARG_LIST).then_some(())?;
    CallExpr::cast(list.parent()?)
}

/// `self.x` and `x` are the same member.
fn strip_self(name: &str) -> &str {
    name.strip_prefix("self . ").unwrap_or(name)
}

/// The `member` of `object.member`.
fn member_of(expr: Option<Expr>, object: &str) -> Option<String> {
    let Some(Expr::Attribute(attribute)) = expr else {
        return None;
    };
    let base = code(attribute.base()?.syntax());
    (strip_self(&base) == object).then(|| attribute.name().map(|n| n.text().to_string()))?
}

/// Is the value of `call` stored in a name that some assignment or call then configures?
/// A local is searched for in its function. A member is often configured elsewhere, in `_ready`
/// for instance, so the whole file is searched.
fn configured_later(
    cx: &Context,
    call: &CallExpr,
    configures: impl Fn(SyntaxNode, &str) -> bool,
) -> bool {
    let Some(parent) = call.syntax().parent() else {
        return false;
    };
    let name = if let Some(var) = Var::cast(parent.clone()) {
        var.name().map(|n| n.text().to_string())
    } else {
        Assignment::cast(parent)
            .and_then(|a| a.target())
            .map(|t| code(t.syntax()))
    };
    let Some(name) = name else { return false };
    let local = enclosing_function(call.syntax()).filter(|f| is_local(f, &name));
    let name = strip_self(&name);
    match local {
        Some(function) => function.descendants().any(|n| configures(n, name)),
        None => {
            cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT)
                .any(|a| configures(a.syntax().clone(), name))
                || cx
                    .nodes::<CallExpr>(SyntaxKind::CALL)
                    .any(|c| configures(c.syntax().clone(), name))
        }
    }
}

/// The script named by the `palette` setting.
fn palette<'a>(cx: &Context<'a>) -> Option<&'a Script> {
    cx.project.script(cx.project.settings.palette.as_ref()?)
}

/// The `class_name` of a script, or its path when it has none.
fn class_or_path(script: &Script) -> &str {
    let class = script
        .declarations
        .iter()
        .find(|d| d.kind == Kind::Class && d.parent.is_none());
    class.map_or(&script.path, |d| &d.name)
}

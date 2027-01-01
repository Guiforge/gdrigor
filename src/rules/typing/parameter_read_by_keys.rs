//! A parameter read by several hard-coded keys is an object in disguise: a misspelled key only
//! fails at run time.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, CallExpr, Expr, Param, SubscriptExpr};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{
    enclosing_loose_virtual, is_foreign_callback, is_precise, serialization, type_code, type_name,
};
use crate::context::{Context, enclosing_function, is_call_to, receiver, start, string_value};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "parameter-read-by-keys",
    skip_tests: false,
    check,
};

const MINIMUM: usize = 2;

fn is_name(e: Option<Expr>, name: &str) -> bool {
    matches!(e, Some(Expr::Name(n)) if n.name().is_some_and(|token| token.text() == name))
}

/// `p["a"] = 1` does not read the key; `p["a"] += 1` does.
fn is_only_written(n: &SyntaxNode) -> bool {
    n.parent().and_then(Assignment::cast).is_some_and(|a| {
        a.op() == Some(AssignOp::Assign) && a.target().is_some_and(|target| target.syntax() == n)
    })
}

/// The key of `name` that this node reads.
fn key_read(n: &SyntaxNode, name: &str, is_dictionary: bool) -> Option<String> {
    match n.kind() {
        SyntaxKind::SUBSCRIPT => {
            let s = SubscriptExpr::cast(n.clone())?;
            (is_name(s.base(), name) && !is_only_written(n)).then(|| string_value(s.index()?))?
        }
        SyntaxKind::CALL => {
            let call = CallExpr::cast(n.clone())?;
            (is_call_to(&call, &["get"]) && is_name(receiver(&call), name))
                .then(|| string_value(call.arguments().next()?))?
        }
        // `p.x` is a key only on a declared `Dictionary`, and `p.x()` never is.
        SyntaxKind::ATTRIBUTE if is_dictionary => {
            let Some(Expr::Attribute(a)) = Expr::cast(n.clone()) else {
                return None;
            };
            let is_called = n
                .parent()
                .and_then(CallExpr::cast)
                .is_some_and(|call| call.callee().is_some_and(|f| f.syntax() == n));
            (is_name(a.base(), name) && !is_called && !is_only_written(n))
                .then(|| a.name().map(|token| token.text().to_string()))?
        }
        _ => None,
    }
}

/// Is this node in a lambda of `function` that has its own parameter of this name?
fn is_shadowed(n: &SyntaxNode, name: &str, function: &SyntaxNode) -> bool {
    n.ancestors()
        .take_while(|a| a != function)
        .filter(|a| a.kind() == SyntaxKind::LAMBDA)
        .any(|lambda| {
            let mut params = lambda.descendants().filter_map(Param::cast);
            params.any(|p| {
                p.name().is_some_and(|token| token.text() == name)
                    && enclosing_function(p.syntax()).as_ref() == Some(&lambda)
            })
        })
}

/// The distinct keys read, when there are enough of them to make an object.
pub fn keys_read(cx: &Context, p: &Param) -> Option<Vec<String>> {
    let declared = p.declared_type();
    let declared_name = declared.as_ref().map(type_name);
    if !matches!(
        declared_name.as_deref(),
        None | Some("Dictionary" | "Variant")
    ) || declared.is_some_and(|t| is_precise(&type_code(&t)))
        || serialization::enclosing_loader(cx, p.syntax()).is_some()
    {
        return None;
    }
    let name = p.name()?;
    let function = enclosing_function(p.syntax())?;
    let is_dictionary = declared_name.as_deref() == Some("Dictionary");
    let mut keys: Vec<String> = Vec::new();
    for n in function.descendants() {
        if let Some(key) = key_read(&n, name.text(), is_dictionary)
            && !is_shadowed(&n, name.text(), &function)
            && !keys.contains(&key)
        {
            keys.push(key);
        }
    }
    (keys.len() >= MINIMUM && enclosing_loose_virtual(p.syntax()).is_none()).then_some(keys)
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for p in cx.nodes::<Param>(SyntaxKind::PARAM) {
        let (Some(keys), Some(name)) = (keys_read(cx, &p), p.name()) else {
            continue;
        };
        if enclosing_function(p.syntax()).is_some_and(|f| is_foreign_callback(cx, &f)) {
            continue;
        }
        let name = name.text();
        let quoted: Vec<String> = keys.iter().map(|key| format!("`\"{key}\"`")).collect();
        findings.push(Finding {
            offset: start(p.syntax()),
            message: format!(
                "`{name}` is read by the keys {}: make it a small typed class and read \
                 `{name}.{}`",
                quoted.join(", "),
                keys.first().map_or("", String::as_str)
            ),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{assert_marked, findings};

    #[test]
    fn marked_lines() {
        assert_marked(&RULE, include_str!("parameter_read_by_keys.gd"));
    }

    #[test]
    fn handler() {
        let source = |signal: &str| {
            format!(
                "signal bought(d: Dictionary)\nvar purchases_updated: int\nfunc _ready():\n\tshop.{signal}.connect(on_bought)\n\
                 func on_bought(d: Dictionary):\n\tprint(d.id, d.price)\n"
            )
        };
        assert_eq!(findings(&RULE, &source("bought")), [5]);
        // A plugin chose this format.
        assert_eq!(findings(&RULE, &source("purchases_updated")), []);
    }

    #[test]
    fn a_lambda_parameter_hides_the_outer_one() {
        let source = "func f(p: Dictionary):\n\tvar g := func(\n\t\tp: Dictionary\n\t):\n\t\tprint(p[\"a\"], p[\"b\"])\n\tg.call(p)\n";
        assert_eq!(findings(&RULE, source), [3]);
    }
}

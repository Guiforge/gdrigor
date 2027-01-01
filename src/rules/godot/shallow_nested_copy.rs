//! `duplicate()` shares the second level with the original.

use gdsyntax::ast::{Assignment, AstNode, Expr, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{
    Context, bool_value, code, enclosing_function, is_call_to, receiver, start, strip_parens,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "shallow-nested-copy",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for v in cx.nodes::<Var>(SyntaxKind::VAR) {
        if let Some(name) = v.name()
            && v.initializer().is_some_and(is_shallow_copy)
        {
            check_writes(v.syntax(), name.text(), findings);
        }
    }
    for a in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        if let Some(Expr::Name(n)) = a.target()
            && let Some(name) = n.name()
            && a.value().is_some_and(is_shallow_copy)
        {
            check_writes(a.syntax(), name.text(), findings);
        }
    }
}

/// The expression without parentheses and casts.
fn unwrapped(mut e: Expr) -> Expr {
    loop {
        e = strip_parens(e);
        match &e {
            Expr::Cast(c) => match c.operand() {
                Some(operand) => e = operand,
                None => return e,
            },
            _ => return e,
        }
    }
}

/// `x.duplicate()` or `x.duplicate(false)`.
fn is_shallow_copy(e: Expr) -> bool {
    matches!(unwrapped(e), Expr::Call(call) if is_call_to(&call, &["duplicate"])
        && receiver(&call).is_some()
        && call.arguments().all(|x| bool_value(x) == Some(false)))
}

fn check_writes(origin: &SyntaxNode, copy: &str, findings: &mut Vec<Finding>) {
    let Some(f) = enclosing_function(origin) else {
        return;
    };
    // First level keys already replaced, which the original no longer shares.
    let mut replaced = Vec::new();
    for a in descendants_of::<Assignment>(&f).filter(|a| start(a.syntax()) > start(origin)) {
        let Some(target) = a.target() else { continue };
        let mut e = unwrapped(target);
        let mut keys = Vec::new();
        // A `.property` may lead to an object or a value type, which `duplicate(true)` would not
        // copy any better: only subscripts count.
        let mut through_attribute = false;
        loop {
            let (base, key) = match &e {
                Expr::Attribute(x) => {
                    through_attribute = true;
                    (x.base(), x.name().map(|n| n.text().to_string()))
                }
                Expr::Subscript(x) => (
                    x.base(),
                    x.index()
                        .map(|i| code(i.syntax()).trim_matches('"').to_string()),
                ),
                _ => break,
            };
            let (Some(base), Some(key)) = (base, key) else {
                break;
            };
            keys.push(key);
            e = unwrapped(base);
        }
        if code(e.syntax()) != copy {
            continue;
        }
        let Some(first) = keys.last() else {
            // The variable gets something else: it is no longer the copy.
            return;
        };
        if keys.len() == 1 {
            replaced.push(first.clone());
        } else if !through_attribute && !replaced.contains(first) {
            report(
                findings,
                a.syntax(),
                format!(
                    "`{copy}` shares this level with the original: copy with `duplicate(true)`"
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (source, line) in [
            (
                r#"func f():
	var c := d.duplicate()
	c["a"]["b"] = 1
"#,
                3,
            ),
            (
                r#"func f():
	var c = d.duplicate(false) as Array
	c[0][1] += 1
"#,
                3,
            ),
            (
                r#"func f():
	var c: Dictionary
	c = d.duplicate()
	c["a"]["k"] = 1
"#,
                4,
            ),
            (
                r#"func f():
	var c := d.duplicate()
	(c["a"] as Dictionary)["b"] = 1
"#,
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	var c := d.duplicate(true)
	c.a.k = 1
"#,
            r#"func f():
	var c := d.duplicate()
	c["a"] = 1
	c.a = 2
"#,
            r#"func f():
	var c := d.duplicate()
	c["pos"].x = 1
"#,
            r#"func f():
	var c := d.duplicate()
	c["a"] = c["a"].duplicate()
	c["a"]["b"] = 1
"#,
            r#"func f():
	var c := d.duplicate()
	c = {}
	c.a.k = 1
"#,
            r#"func f():
	var c := d.duplicate()
	d.a.k = 1
"#,
            r#"func f():
	var c := d.duplicate()
func g(c):
	c.a.k = 1
"#,
            r#"func f():
	var n := self.duplicate()
	n.material.resource_name = "a"
"#,
            r#"func f():
	var c := l.duplicate()
	c[0].label = "a"
"#,
            r#"func f():
	var d := e.duplicate()
	d["r"].position = v
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

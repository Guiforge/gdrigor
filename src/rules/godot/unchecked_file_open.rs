//! `FileAccess.open` returns `null` when opening fails.

use gdsyntax::ast::{
    AstNode, BinaryExpr, BinaryOp, CallExpr, Expr, MatchStmt, TernaryExpr, TypeTestExpr, UnaryExpr,
    UnaryOp,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{
    Context, code, constant_string, enclosing_function, is_call_to, receiver_code, start,
    strip_parens,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "unchecked-file-open",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&[
        "open",
        "open_compressed",
        "open_encrypted",
        "open_encrypted_with_pass",
    ]) {
        if receiver_code(&call).as_deref() == Some("FileAccess")
            && !reads_game_file(cx, &call)
            && is_unchecked(call.syntax())
        {
            report(
                findings,
                call.syntax(),
                "opening can return `null`: keep the file in a variable and test it against \
                 `null` before use",
            );
        }
    }
}

/// A fixed `res://` path: the file ships with the game.
fn reads_game_file(cx: &Context, call: &CallExpr) -> bool {
    let mut arguments = call.arguments();
    let path = arguments.next().and_then(|p| constant_string(cx, p));
    path.is_some_and(|p| p.starts_with("res://"))
        && arguments
            .next()
            .is_some_and(|mode| code(mode.syntax()) == "FileAccess . READ")
}

fn is_unchecked(call: &SyntaxNode) -> bool {
    let Some(parent) = call.parent() else {
        return false;
    };
    let name = match parent.kind() {
        // `FileAccess.open(...).store_string(...)`
        SyntaxKind::ATTRIBUTE => return true,
        SyntaxKind::VAR => gdsyntax::ast::Var::cast(parent)
            .and_then(|v| v.name())
            .map(|token| token.text().to_string()),
        SyntaxKind::ASSIGNMENT => gdsyntax::ast::Assignment::cast(parent)
            .and_then(|a| a.target())
            .map(|t| code(t.syntax())),
        _ => None,
    };
    let (Some(name), Some(body)) = (name, enclosing_function(call)) else {
        return false;
    };
    let end = usize::from(call.text_range().end());
    let later = || body.descendants().filter(|n| start(n) >= end);
    let Some(first_use) = later().find(|n| {
        let base = match Expr::cast(n.clone()) {
            Some(Expr::Attribute(a)) => a.base(),
            Some(Expr::Subscript(s)) => s.base(),
            _ => None,
        };
        base.is_some_and(|b| code(b.syntax()) == name)
    }) else {
        return false;
    };
    let tested_first = later()
        .take_while(|n| start(n) < start(&first_use))
        .any(|n| {
            CallExpr::cast(n.clone()).is_some_and(|c| is_call_to(&c, &["get_open_error"]))
                || is_test_of(&n, &name)
        });
    // `match f:` with a `null:` branch.
    let matched = body.descendants().filter_map(MatchStmt::cast).any(|m| {
        start(m.syntax()) >= end
            && start(m.syntax()) < start(&first_use)
            && m.subject().is_some_and(|s| code(s.syntax()) == name)
    });
    // `f.get_as_text() if f != null else ""`: the test comes after the use in the text.
    let ternary = first_use
        .ancestors()
        .filter_map(TernaryExpr::cast)
        .filter_map(|t| t.condition())
        .any(|c| {
            is_name(c.clone(), &name) || c.syntax().descendants().any(|n| is_test_of(&n, &name))
        });
    !tested_first && !ternary && !matched
}

fn is_name(e: Expr, name: &str) -> bool {
    code(strip_parens(e).syntax()) == name
}

/// The bare name where `null` gets noticed: a condition, a comparison, `is` or `is_instance_valid`.
fn is_test_of(n: &SyntaxNode, name: &str) -> bool {
    let bare = |e: Option<Expr>| e.is_some_and(|e| is_name(e, name));
    if let Some(b) = BinaryExpr::cast(n.clone()) {
        use BinaryOp::{And, Equal, NotEqual, Or};
        return matches!(b.op(), Some(Equal | NotEqual | And | Or))
            && (bare(b.lhs()) || bare(b.rhs()));
    }
    if let Some(u) = UnaryExpr::cast(n.clone()) {
        return u.op() == Some(UnaryOp::Not) && bare(u.operand());
    }
    if let Some(t) = TypeTestExpr::cast(n.clone()) {
        return bare(t.operand());
    }
    if let Some(c) = CallExpr::cast(n.clone()) {
        return is_call_to(&c, &["is_instance_valid"])
            && descendants_of::<gdsyntax::ast::NameRef>(c.syntax())
                .any(|r| code(r.syntax()) == name);
    }
    // `if f:` and `assert(f)`
    let Some(e) = Expr::cast(n.clone()) else {
        return false;
    };
    bare(Some(e))
        && (n.parent().is_some_and(|p| {
            matches!(
                p.kind(),
                SyntaxKind::IF_STMT | SyntaxKind::ELIF_CLAUSE | SyntaxKind::WHILE_STMT
            )
        }) || n
            .ancestors()
            .take(3)
            .any(|a| a.kind() == SyntaxKind::ASSERT_STMT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            r#"func f():
	FileAccess.open(p, 1).store_string(s)
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	h.store_string(s)
"#,
            r#"func f():
	h = FileAccess.open_compressed(p, 1)
	h.store_string(s)
	if h == null:
		pass
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if h.eof_reached():
		return
"#,
            r#"func f():
	FileAccess.open("res://a", FileAccess.WRITE).store_string(s)
"#,
            r#"func f():
	FileAccess.open("user://a", FileAccess.READ).get_as_text()
"#,
        ] {
            assert_eq!(findings(&RULE, source), [2], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	var h := FileAccess.open(p, 1)
	if h == null:
		return
	h.store_string(s)
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if not h:
		return
	h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if h:
		h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if is_instance_valid(h):
		h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if FileAccess.get_open_error() != OK:
		return
	h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	assert(h != null)
	h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	var t := h.get_as_text() if h != null else ""
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	return h
"#,
            r#"func f():
	h = FileAccess.open(p, 1)
	if h == null or h.eof_reached():
		return
"#,
            r#"func f():
	var d := DirAccess.open(p)
	d.list_dir_begin()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	var t := h.get_as_text() if h else ""
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if (h):
		h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	if h is FileAccess:
		h.close()
"#,
            r#"func f():
	var h := FileAccess.open(p, 1)
	match h:
		null:
			return
	h.close()
"#,
            // Shipped with the game.
            r#"func f():
	FileAccess.open("res://a", FileAccess.READ).get_as_text()
"#,
            r#"const A := "res://a"
func f():
	var h := FileAccess.open(A, FileAccess.READ)
	h.close()
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

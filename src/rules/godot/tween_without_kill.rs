//! Replacing a stored tween without killing it leaves both animating at once.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AssignOp, Assignment, AstNode, CallExpr, Expr, Var, code_tokens};

use crate::context::{
    Context, enclosing_named_function, is_call_to, is_local, receiver_code, start, strip_self,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "tween-without-kill",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    if !cx.writes("create_tween") {
        return;
    }
    let members: Vec<String> = cx
        .nodes::<Var>(SyntaxKind::VAR)
        .filter(|v| {
            v.syntax().parent().is_some_and(|p| {
                matches!(p.kind(), SyntaxKind::SOURCE_FILE | SyntaxKind::CLASS_BODY)
            })
        })
        .filter_map(|v| v.name().map(|token| token.text().to_string()))
        .collect();
    for assignment in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        let (Some(AssignOp::Assign), Some(target), Some(value), Some(f)) = (
            assignment.op(),
            assignment.target(),
            assignment.value(),
            enclosing_named_function(assignment.syntax()),
        ) else {
            continue;
        };
        // These run only once.
        if f.name()
            .is_some_and(|n| matches!(n.text(), "_ready" | "_init" | "setup"))
        {
            continue;
        }
        let (name, explicit) = match target {
            Expr::Name(n) => (n.name(), false),
            Expr::Attribute(a) if matches!(a.base(), Some(Expr::SelfExpr(_))) => (a.name(), true),
            _ => continue,
        };
        let Some(name) = name.map(|token| token.text().to_string()) else {
            continue;
        };
        if !members.contains(&name) || (!explicit && is_local(f.syntax(), &name)) {
            continue;
        }
        let creates = value
            .syntax()
            .descendants()
            .filter_map(CallExpr::cast)
            .any(|c| is_call_to(&c, &["create_tween"]));
        // `if t: return`, `await t.finished`: the function knows about the old tween.
        let read_before = || {
            code_tokens(f.syntax())
                .take_while(|t| usize::from(t.text_range().start()) < start(assignment.syntax()))
                .any(|t| t.text() == name)
        };
        // A `kill` in another function may well run before this one.
        let killed = || {
            cx.calls(&["kill"])
                .any(|c| receiver_code(&c).is_some_and(|r| strip_self(&r) == name))
        };
        if creates && !read_before() && !killed() {
            report(
                findings,
                assignment.syntax(),
                format!(
                    "the old tween keeps running: write `if {name}: {name}.kill()` before this"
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
                r#"var t: Tween
func f():
	t = create_tween()
"#,
                3,
            ),
            (
                r#"var t: Tween
func f():
	t = node.create_tween().set_trans(Tween.TRANS_SINE)
	t.play()
"#,
                3,
            ),
            (
                r#"var t: Tween
func f():
	other.kill()
	self.t = create_tween()
"#,
                4,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"var t: Tween
func f():
	t = create_tween()
func stop():
	self.t.kill()
"#,
            r#"var t: Tween
func f():
	if t:
		await t.finished
	t = create_tween()
"#,
            r#"func f():
	inherited = create_tween()
"#,
            r#"var t: Tween
func setup():
	t = create_tween()
"#,
            r#"var t: Tween
func f():
	if t != null:
		t.kill()
	t = create_tween()
"#,
            r#"var t: Tween
func f():
	if t and t.is_running():
		return
	t = create_tween()
"#,
            r#"var t: Tween
func _ready():
	t = create_tween()
"#,
            r#"func f():
	var t: Tween
	t = create_tween()
"#,
            r#"func f():
	var t := create_tween()
"#,
            r#"var t: Tween
func f():
	var t: Tween
	t = create_tween()
"#,
            r#"var t: Tween
func f():
	t = other
"#,
            r#"var t: Tween
func f():
	if t and t.is_valid():
		return
	t = create_tween()
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

//! Replacing a stored tween without killing it leaves both animating at once.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, AwaitExpr, Expr, Func, Var, code_tokens};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{
    Context, code, enclosing_named_function, is_call_to, is_local, receiver_code, start, strip_self,
};
use crate::project::Mentions;
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "tween-without-kill",
    skip_tests: false,
    check,
};

const STEPS: &[&str] = &[
    "tween_callback",
    "tween_interval",
    "tween_method",
    "tween_property",
    "tween_subtween",
];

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
        // These run only once, and so does what `called_once` finds.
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
        let calls = |names| descendants_of(value.syntax()).any(|c| is_call_to(&c, names));
        // `create_tween().tween_property(...)` is a step of the tween, which has no `kill`.
        let creates = calls(&["create_tween"]) && !calls(STEPS);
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
        let over = || {
            let finished = format!("{name} . finished");
            awaited_in_loop(assignment.syntax(), &finished) || handles(cx, &f, &finished)
        };
        if creates && !read_before() && !killed() && !over() && !called_once(cx, &f) {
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

/// The only mention of the function in the project is a call in `_ready` or `_init`, outside a loop.
fn called_once(cx: &Context, f: &Func) -> bool {
    let Some(name) = f.name() else { return false };
    let one_call = Mentions {
        code: 1,
        ..Mentions::default()
    };
    // `mentions` does not count what the function says of itself: `timeout.connect(f)`.
    let mut inside = code_tokens(f.syntax()).filter(|t| t.text() == name.text());
    cx.project.mentions(name.text()) == one_call
        && inside.nth(1).is_none()
        && cx.calls(&[name.text()]).any(|call| {
            let mut around = call.syntax().ancestors();
            around
                .find(|a| {
                    use SyntaxKind::{FOR_STMT, FUNC, LAMBDA, WHILE_STMT};
                    matches!(a.kind(), FOR_STMT | FUNC | LAMBDA | WHILE_STMT)
                })
                .and_then(Func::cast)
                .and_then(|f| f.name())
                .is_some_and(|n| matches!(n.text(), "_ready" | "_init"))
        })
}

/// The next turn of the loop waits for the end of this tween.
fn awaited_in_loop(assignment: &SyntaxNode, finished: &str) -> bool {
    let is_wait = |wait: AwaitExpr| {
        let waited = wait.operand().map(|o| code(o.syntax()));
        start(wait.syntax()) > start(assignment)
            && waited.is_some_and(|w| strip_self(&w) == finished)
    };
    assignment
        .ancestors()
        .take_while(|a| !matches!(a.kind(), SyntaxKind::FUNC | SyntaxKind::LAMBDA))
        .filter(|a| matches!(a.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT))
        .any(|a| descendants_of(&a).any(is_wait))
}

/// `tween.finished.connect(f)`: when `f` runs, the tween is over.
fn handles(cx: &Context, f: &Func, finished: &str) -> bool {
    cx.calls(&["connect"]).any(|c| {
        let handler = c.arguments().next().map(|a| code(a.syntax()));
        receiver_code(&c).is_some_and(|r| strip_self(&r) == finished)
            && handler
                .zip(f.name())
                .is_some_and(|(h, f)| strip_self(&h) == f.text())
    })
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
            // `_ready` calls it again and again.
            (
                r#"var t: Tween
func _ready():
	for i in 3:
		f()
func f():
	t = create_tween()
"#,
                6,
            ),
            (
                r#"var t: Tween
func _ready():
	b.pressed.connect(func(): f())
func f():
	t = create_tween()
"#,
                5,
            ),
            (
                r#"var t: Tween
func _ready():
	f()
func g():
	f()
func f():
	t = create_tween()
"#,
                7,
            ),
            (
                r#"var t: Tween
func _ready():
	f()
func f():
	t = create_tween()
	t.tween_callback(f)
"#,
                5,
            ),
            // The next call does not wait for this one.
            (
                r#"var t: Tween
func f():
	t = create_tween()
	await t.finished
"#,
                3,
            ),
            (
                r#"var t: Tween
func f():
	while x:
		t = create_tween()
		await other.finished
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
            // This holds the step, which has no `kill`.
            r#"var t
func f():
	t = create_tween().set_trans(Tween.TRANS_SINE).tween_property(self, "x", 1, 1)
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
            r#"var t: Tween
func f():
	while x:
		t = create_tween()
		await t.finished
"#,
            r#"var t: Tween
func _ready():
	t = create_tween()
	t.finished.connect(f)
func f():
	t = create_tween()
"#,
            r#"var t: Tween
func _ready():
	await wait()
	self.f()
func f():
	t = create_tween()
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

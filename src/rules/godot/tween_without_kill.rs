//! Replacing a stored tween without killing it leaves both animating at once.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AssignOp, Assignment, AstNode, CallExpr, Expr, Var};

use super::{descendants_of, function, report};
use crate::context::{Context, called_name, is_local, receiver_code, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "tween-without-kill",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let members: Vec<String> = cx
        .nodes::<Var>(SyntaxKind::VAR)
        .filter(|v| {
            v.syntax().parent().is_some_and(|p| {
                matches!(p.kind(), SyntaxKind::SOURCE_FILE | SyntaxKind::CLASS_BODY)
            })
        })
        .filter_map(|v| v.name().map(|j| j.text().to_string()))
        .collect();
    for assignment in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        let (Some(AssignOp::Assign), Some(target), Some(value), Some(f)) = (
            assignment.op(),
            assignment.target(),
            assignment.value(),
            function(assignment.syntax()),
        ) else {
            continue;
        };
        // `_ready` and `_init` run only once.
        if f.name()
            .is_some_and(|n| matches!(n.text(), "_ready" | "_init"))
        {
            continue;
        }
        let (name, explicit) = match target {
            Expr::Name(n) => (n.name(), false),
            Expr::Attribute(a) if matches!(a.base(), Some(Expr::SelfExpr(_))) => (a.name(), true),
            _ => continue,
        };
        let Some(name) = name.map(|j| j.text().to_string()) else {
            continue;
        };
        if !members.contains(&name) || (!explicit && is_local(f.syntax(), &name)) {
            continue;
        }
        let creates = value
            .syntax()
            .descendants()
            .filter_map(CallExpr::cast)
            .any(|c| called_name(&c).as_deref() == Some("create_tween"));
        // shortcut: a `kill` done by a function called earlier is not seen; follow calls if that
        // shows up.
        let with_self = format!("self . {name}");
        let guarded = descendants_of::<CallExpr>(f.syntax()).any(|c| {
            start(c.syntax()) < start(assignment.syntax())
                && matches!(
                    called_name(&c).as_deref(),
                    Some("kill" | "is_running" | "is_valid")
                )
                && receiver_code(&c).is_some_and(|r| r == name || r == with_self)
        });
        if creates && !guarded {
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
        for source in [
            r#"var t: Tween
func f():
	t = create_tween()
"#,
            r#"var t: Tween
func f():
	t = node.create_tween().set_trans(Tween.TRANS_SINE)
	t.kill()
"#,
            r#"var t: Tween
func f():
	other.kill()
	self.t = create_tween()
"#,
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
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
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

//! A killed tween never emits `finished`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, AwaitExpr, Expr};

use super::descendants_of;
use crate::context::{
    Context, code, enclosing_function, enclosing_named_function, is_local, receiver_code, start,
    strip_parens,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "await-killable-tween",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for wait in cx.nodes::<AwaitExpr>(SyntaxKind::AWAIT_EXPR) {
        let Some(Expr::Attribute(a)) = wait.operand().map(strip_parens) else {
            continue;
        };
        if a.name().is_none_or(|n| n.text() != "finished") {
            continue;
        }
        let Some(tween) = a.base().map(|b| code(b.syntax())) else {
            continue;
        };
        let mut kills = cx
            .calls(&["kill"])
            .filter(|c| receiver_code(c).is_some_and(|r| r == tween));
        let function = enclosing_named_function(wait.syntax());
        let local = function
            .as_ref()
            .is_some_and(|f| is_local(f.syntax(), &tween));
        let killed = kills.any(|kill| {
            // Only its own function can kill a local, anyone can kill a member.
            if function != enclosing_named_function(kill.syntax()) {
                return !local;
            }
            if enclosing_function(kill.syntax()) != enclosing_function(wait.syntax()) {
                return true;
            }
            let (kill, wait) = (start(kill.syntax()), start(wait.syntax()));
            if kill > wait {
                // A later call of this function reaches the `kill` of a member.
                return !local;
            }
            // `tween.kill()`, `tween = create_tween()`, `await tween.finished`: the old one dies.
            let replaces = |a: Assignment| {
                (kill..wait).contains(&start(a.syntax()))
                    && a.target().is_some_and(|t| code(t.syntax()) == tween)
            };
            !function
                .iter()
                .flat_map(|f| descendants_of(f.syntax()))
                .any(replaces)
        });
        if killed {
            report(
                findings,
                wait.syntax(),
                format!(
                    "`{tween}.kill()` never emits `finished`, so this may wait forever: run what \
                     follows where you kill it too, or await something else"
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
                "var t: Tween\nfunc f():\n\tawait t.finished\nfunc g():\n\tt.kill()\n",
                3,
            ),
            (
                "func f():\n\tvar t := create_tween()\n\tbutton.pressed.connect(func(): t.kill())\n\tawait t.finished\n",
                4,
            ),
            (
                "var t: Tween\nfunc f():\n\tawait t.finished\nfunc g():\n\tt.kill()\n\tt = create_tween()\n",
                3,
            ),
            (
                "var t: Tween\nfunc f():\n\tt = create_tween()\n\tt.kill()\n\tawait t.finished\n",
                5,
            ),
            // The lambda kills the new tween as well.
            (
                "var t: Tween\nfunc f():\n\tx.connect(func(): t.kill())\n\tt = create_tween()\n\tawait t.finished\n",
                5,
            ),
            // A member may be killed by a later call of this same function.
            (
                "var t: Tween\nfunc f():\n\tawait t.finished\n\tt.kill()\n",
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f():\n\tawait t.finished\n",
            "var t: Tween\nfunc f():\n\tawait t.finished\nfunc g():\n\tother.kill()\n",
            "func f():\n\tvar t := create_tween()\n\tawait t.finished\nfunc g():\n\tvar t := create_tween()\n\tt.kill()\n",
            "func f():\n\tt.kill()\n\tawait t.step_finished\n",
            "var t: Tween\nfunc f():\n\tif t:\n\t\tt.kill()\n\tt = create_tween()\n\tawait t.finished\n",
            "func f():\n\tvar x := create_tween()\n\tawait x.finished\n\tx.kill()\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

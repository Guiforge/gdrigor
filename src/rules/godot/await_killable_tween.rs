//! A killed tween never emits `finished`.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, AwaitExpr, Expr};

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
        // Only its own function can kill a local, anyone can kill a member.
        let killed = match enclosing_named_function(wait.syntax()) {
            // Past the wait and outside a lambda, `kill` comes too late to cut it.
            Some(f) if is_local(f.syntax(), &tween) => kills.any(|c| {
                let too_late = start(c.syntax()) > start(wait.syntax())
                    && enclosing_function(c.syntax()) == enclosing_function(wait.syntax());
                !too_late
                    && f.syntax()
                        .text_range()
                        .contains_range(c.syntax().text_range())
            }),
            _ => kills.next().is_some(),
        };
        if killed {
            report(
                findings,
                wait.syntax(),
                format!(
                    "`{tween}` is killed elsewhere and then never emits `finished`: chain with \
                     `tween_callback`"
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
            "func f():\n\tvar x := create_tween()\n\tawait x.finished\n\tx.kill()\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

//! A local `Thread` that is started and then dropped: Godot warns that it was destroyed without
//! its completion, and what the function returned is lost.
//!
//! Only when the variable is used for nothing but `t.start(...)` and questions: anything else may
//! hand the thread to code that waits for it.

use gdsyntax::ast::{AstNode, AttributeExpr, CallExpr, Expr, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, code, enclosing_function, is_call_to, start};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "thread-not-joined",
    skip_tests: false,
    check,
};

/// The methods that leave the thread to be joined.
const HARMLESS: &[&str] = &["start", "is_started", "is_alive", "get_id"];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    if !cx.writes("Thread") {
        return;
    }
    for var in cx.nodes::<Var>(SyntaxKind::VAR) {
        let Some(function) = enclosing_function(var.syntax()) else {
            continue;
        };
        let is_thread = var
            .initializer()
            .is_some_and(|i| code(i.syntax()) == "Thread . new ( )");
        let Some(name) = var.name().filter(|_| is_thread) else {
            continue;
        };
        let name = name.text();
        let declared = start(var.syntax());
        let end = usize::from(function.text_range().end());
        let mut started = false;
        let only_started = cx
            .written_offsets(name)
            .iter()
            .filter(|&&at| at > declared && at < end)
            .filter_map(|&at| cx.name_ref_at(at))
            .all(|n| {
                // A lambda may wait for it later.
                if enclosing_function(&n).as_ref() != Some(&function) {
                    return false;
                }
                let Some(method) = harmless_call(&n) else {
                    return false;
                };
                started |= method == "start";
                true
            });
        if started && only_started {
            report(
                findings,
                var.syntax(),
                format!(
                    "thread `{name}` is never joined, so Godot warns when it is destroyed: keep \
                     it in a member, and call `wait_to_finish()` on it later, as in `_exit_tree`"
                ),
            );
        }
    }
}

/// The `start` of `t.start(...)`, when it is one of `HARMLESS`.
fn harmless_call(name: &SyntaxNode) -> Option<&'static str> {
    let attribute = name.parent().and_then(AttributeExpr::cast)?;
    if !matches!(attribute.base(), Some(Expr::Name(ref n)) if n.syntax() == name) {
        return None;
    }
    let call = attribute.syntax().parent().and_then(CallExpr::cast)?;
    HARMLESS
        .iter()
        .copied()
        .find(|method| is_call_to(&call, &[method]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for body in [
            "var t := Thread.new()\n\tt.start(work)",
            "var t = Thread.new()\n\tvar e = t.start(work.bind(1))\n\tprint(e)",
            "var t: Thread = Thread.new()\n\tif t.start(work) != OK:\n\t\treturn\n\tprint(t.is_alive())",
        ] {
            let source = format!("func f(work):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [2], "{body}");
        }
    }

    #[test]
    fn stays_quiet() {
        for body in [
            "var t := Thread.new()\n\tt.start(work)\n\tt.wait_to_finish()",
            "var t := Thread.new()\n\tt.start(work)\n\treturn t",
            "var t := Thread.new()\n\tt.start(work)\n\t_threads.append(t)",
            "var t := Thread.new()\n\tt.start(work)\n\t_thread = t",
            "var t := Thread.new()\n\tt.start(work.bind(t))",
            "var t := Thread.new()\n\tt.start(work)\n\tjoin(t)",
            "var t := Thread.new()\n\tt.start(work)\n\tvar all = [t]\n\tprint(all)",
            "var t := Thread.new()\n\tt.start(work)\n\tdone.connect(func(): t.wait_to_finish())",
            "var t := Thread.new()\n\tt.start(work)\n\tt.call_deferred(\"wait_to_finish\")",
            "var t := Thread.new()\n\tt.start(work)\n\tdone.connect(t.wait_to_finish)",
            "var t := Thread.new()\n\tt = null",
            // Never started: nothing to join.
            "var t := Thread.new()",
            "var t := Mutex.new()\n\tt.start(work)",
        ] {
            let source =
                format!("var _threads\nvar _thread: Thread\nfunc f(work, done):\n\t{body}\n");
            assert_eq!(findings(&RULE, &source), [], "{body}");
        }
        // A member is joined elsewhere.
        let source = "var t := Thread.new()\nfunc f(work):\n\tt.start(work)\n";
        assert_eq!(findings(&RULE, source), []);
    }
}

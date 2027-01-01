//! The number that `add_task` returns is the only way to wait for the task. Godot keeps a task that
//! nobody waited for in memory until it quits, and says nothing.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Expr, ExprStmt};

use crate::context::{Context, called_name, receiver_code};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "unawaited-task",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // A task can keep its own number, for another line to wait on.
    let reads = |name| {
        let mentions = cx.project.mentions(name);
        mentions.by_game() || mentions.by_tests()
    };
    if reads("get_caller_task_id") || reads("get_caller_group_id") {
        return;
    }
    for statement in cx.nodes::<ExprStmt>(SyntaxKind::EXPR_STMT) {
        let Some(Expr::Call(call)) = statement.expr() else {
            continue;
        };
        let Some((name, wait)) = task(&call) else {
            continue;
        };
        report(
            findings,
            call.syntax(),
            format!(
                "the number of the task is thrown away, so nothing can wait for it and Godot keeps \
                 it in memory: store it, as in `_task = WorkerThreadPool.{name}(...)` (in a list if \
                 this runs more than once), and call `WorkerThreadPool.{wait}(_task)` later"
            ),
        );
    }
}

/// `add_task` or `add_group_task` of `WorkerThreadPool`, with the method that waits for it.
pub fn task(call: &CallExpr) -> Option<(&'static str, &'static str)> {
    if receiver_code(call)? != "WorkerThreadPool" {
        return None;
    }
    match called_name(call)?.as_str() {
        "add_task" => Some(("add_task", "wait_for_task_completion")),
        "add_group_task" => Some(("add_group_task", "wait_for_group_task_completion")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        for line in [
            "WorkerThreadPool.add_task(work)",
            "WorkerThreadPool.add_task(work.bind(1), true, \"load\")",
            "WorkerThreadPool.add_group_task(work, 8)",
            "if work:\n\t\tWorkerThreadPool.add_task(work)",
        ] {
            let source = format!("func f(work):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{line}");
        }
        let source = "func f(work):\n\tWorkerThreadPool.add_group_task(work, 8)\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("in a list"), "{message}");
        assert!(
            message.contains("wait_for_group_task_completion"),
            "{message}"
        );
    }

    #[test]
    fn stays_quiet() {
        for line in [
            "var id := WorkerThreadPool.add_task(work)",
            "_id = WorkerThreadPool.add_task(work)",
            "_ids.append(WorkerThreadPool.add_task(work))",
            "return WorkerThreadPool.add_task(work)",
            "WorkerThreadPool.wait_for_task_completion(WorkerThreadPool.add_task(work))",
            "pool.add_task(work)",
            "_pool.WorkerThreadPool.add_task(work)",
            "add_task(work)",
            "WorkerThreadPool.is_task_completed(1)",
        ] {
            let source = format!("func f(work, pool):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source), [], "{line}");
        }
        // The task hands its own number to whoever waits for it.
        let source = "func f():\n\tWorkerThreadPool.add_task(g)\nfunc g():\n\t\
                      _id = WorkerThreadPool.get_caller_task_id()\n";
        assert_eq!(findings(&RULE, source), []);
        let adds = "func f(w):\n\tWorkerThreadPool.add_task(w.run)\n";
        let reads = "func run():\n\t_id = WorkerThreadPool.get_caller_task_id()\n";
        assert_eq!(
            project_findings(&RULE, &[("a.gd", adds), ("b.gd", reads)]),
            []
        );
    }
}

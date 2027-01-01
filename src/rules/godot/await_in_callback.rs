//! `filter`, `any`, `all`, `reduce`, `sort_custom` and `bsearch_custom` do not wait for a
//! coroutine: they take its state object as the answer.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, AwaitExpr, Expr};

use super::descendants_of;
use crate::context::{Context, called_name, enclosing_function, receiver, strip_parens};
use crate::project::{Declaration, Kind};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "await-in-callback",
    skip_tests: false,
    check,
};

// `map` is left out: starting every task, then awaiting each state it returns, is correct.
const METHODS: &[&str] = &[
    "all",
    "any",
    "bsearch_custom",
    "filter",
    "reduce",
    "sort_custom",
];

// shortcut: only inline lambdas are read; follow functions passed by name if bugs hide there.
fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(METHODS) {
        let (Some(method), Some(_)) = (called_name(&call), receiver(&call)) else {
            continue;
        };
        let position = usize::from(method == "bsearch_custom");
        let Some(Expr::Lambda(lambda)) = call.arguments().nth(position).map(strip_parens) else {
            continue;
        };
        // A `filter` of the project may well wait.
        if declared(cx, &method).next().is_some() {
            continue;
        }
        // `await list.reduce(...)` waits for the last call: a chain of coroutines can be right.
        let parent = call.syntax().parent();
        if method == "reduce" && parent.is_some_and(|p| p.kind() == SyntaxKind::AWAIT_EXPR) {
            continue;
        }
        let waits = descendants_of::<AwaitExpr>(lambda.syntax()).any(|wait| {
            enclosing_function(wait.syntax()).as_ref() == Some(lambda.syntax())
                && may_suspend(cx, &wait)
        });
        if waits {
            report(
                findings,
                call.syntax(),
                format!(
                    "`{method}` does not wait for its lambda: if this `await` suspends, it gets a \
                     coroutine state instead of the answer, use a `for` loop"
                ),
            );
        }
    }
}

/// `false` only for a call to functions of the project that all return at once. A signal, or a
/// function this cannot see, may well suspend.
fn may_suspend(cx: &Context, wait: &AwaitExpr) -> bool {
    let Some(Expr::Call(call)) = wait.operand().map(strip_parens) else {
        return true;
    };
    let Some(name) = called_name(&call) else {
        return true;
    };
    let mut functions = declared(cx, &name).peekable();
    functions.peek().is_none() || functions.any(|d| d.awaits)
}

fn declared<'a>(cx: &'a Context, name: &'a str) -> impl Iterator<Item = &'a Declaration> {
    cx.project
        .declarations_of(name)
        .map(|(_, declaration)| declaration)
        .filter(|d| d.kind == Kind::Function)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        for line in [
            "l.filter(func(x): return await check(x))",
            "l.any(func(x): return await done)",
            "l.all(func(x):\n\t\tawait get_tree().process_frame\n\t\treturn x)",
            "l.reduce(func(a, x): return a + await cost(x), 0)",
            "l.sort_custom(func(a, b): return await less(a, b))",
            "l.bsearch_custom(v, func(a, b): return await less(a, b))",
            "l.map(g).filter((func(x): return await check(x)))",
            "await l.any(func(x): return await check(x))",
        ] {
            let source = format!("func f(l, v):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source).len(), 1, "{line}");
        }
        let source = "func f(l):\n\tl.filter(func(x): return await check(x))\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("`filter`"), "{message}");
        assert!(message.contains("`for` loop"), "{message}");
        // The awaited function of the project is a coroutine.
        let source = "func f(l):\n\tl.filter(func(x): return await check(x))\n";
        let other = "func check(x):\n\tawait done\n\treturn x\n";
        assert_eq!(
            project_findings(&RULE, &[("a.gd", source), ("b.gd", other)]).len(),
            1
        );
    }

    #[test]
    fn stays_quiet() {
        for line in [
            "l.map(func(x): return await check(x))",
            "l.filter(func(x): return check(x))",
            "l.filter(func(x):\n\t\tvar g = func(): await done\n\t\tg.call()\n\t\treturn x)",
            "filter(func(x): return await check(x))",
            "l.filter((func(x): return await check(x)).bind(1))",
            "l.connect(func(x): await check(x))",
            "l.find_custom(func(x): return await check(x))",
            // Awaiting `reduce` waits for the last call: a chain of coroutines can be right.
            "await l.reduce(func(a, x): return await check(x), null)",
        ] {
            let source = format!("func f(l):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source), [], "{line}");
        }
        // It never suspends, the `await` returns its value at once.
        let source = "func f(l):\n\tl.filter(func(x): return await check(x))\n\
                      func check(x):\n\tvar later = func(): await done\n\treturn x\n";
        assert_eq!(findings(&RULE, source), []);
        // A method of the project may well wait.
        let source = "func f(q):\n\tq.filter(func(x): return await check(x))\n";
        let query = "func filter(predicate):\n\tpass\n";
        assert_eq!(
            project_findings(&RULE, &[("a.gd", source), ("b.gd", query)]),
            []
        );
    }
}

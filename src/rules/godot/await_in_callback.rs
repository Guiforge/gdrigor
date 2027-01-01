//! `filter`, `any`, `all`, `reduce`, `sort_custom` and `bsearch_custom` do not wait for a
//! coroutine: they take its state object as the answer.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, AwaitExpr, Expr, LambdaExpr};

use super::descendants_of;
use crate::context::{
    Context, called_name, code, enclosing_function, receiver, receiver_code, strip_parens,
};
use crate::project::{Declaration, Kind};
use crate::rules::engine;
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
        // A `filter` of the project that can take the lambda may well wait.
        if declared(cx, &method).any(|(_, d)| takes_callable(d, position)) {
            continue;
        }
        // `await list.reduce(...)` waits for the last call: a chain that awaits the accumulator is
        // right, and only that one.
        let parent = call.syntax().parent();
        if method == "reduce"
            && parent.is_some_and(|p| p.kind() == SyntaxKind::AWAIT_EXPR)
            && awaits_first_parameter(&lambda)
        {
            continue;
        }
        let waits = descendants_of::<AwaitExpr>(lambda.syntax()).any(|wait| {
            enclosing_function(wait.syntax()).as_ref() == Some(lambda.syntax())
                && may_suspend(cx, &wait)
        });
        if waits {
            // A `for` loop does not help to sort.
            let advice = match method.as_str() {
                "sort_custom" => "`await` what it needs first, then sort",
                "bsearch_custom" => "`await` what it needs first, then search",
                _ => "use a `for` loop",
            };
            report(
                findings,
                call.syntax(),
                format!(
                    "`{method}` does not wait for its lambda: if this `await` suspends, it gets a \
                     coroutine state instead of the answer, {advice}"
                ),
            );
        }
    }
}

/// A parameter at `position` that a lambda fits: `func filter(opts: Dictionary)` takes none.
fn takes_callable(function: &Declaration, position: usize) -> bool {
    function
        .parameters
        .get(position)
        .is_some_and(|t| matches!(t.as_deref(), None | Some("Callable" | "Variant")))
}

/// `await a` or `await a.completed`, where `a` is the first parameter.
fn awaits_first_parameter(lambda: &LambdaExpr) -> bool {
    let first = lambda.params().and_then(|list| list.params().next());
    let Some(first) = first.and_then(|p| p.name()) else {
        return false;
    };
    let first = first.text();
    descendants_of::<AwaitExpr>(lambda.syntax()).any(|wait| {
        enclosing_function(wait.syntax()).as_ref() == Some(lambda.syntax())
            && wait.operand().is_some_and(|operand| {
                let operand = code(strip_parens(operand).syntax());
                operand == first || operand == format!("{first} . completed")
            })
    })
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
    let mut functions: Vec<_> = declared(cx, &name).collect();
    // `check(x)` and `self.check(x)` run the function of this script, of one it extends, or the
    // override of one that extends it. A namesake elsewhere says nothing.
    // shortcut: inner classes count as their script; tell them apart if that gives a false alarm.
    if receiver_code(&call).is_none_or(|r| r == "self") {
        let related = |a: &str, b: &str| {
            cx.project.script(a).is_some_and(|script| {
                let (chain, _) = engine::lineage(cx.project, script);
                chain.iter().any(|s| s.path == b)
            })
        };
        let own =
            |(path, _): &(&str, &Declaration)| related(cx.file, path) || related(path, cx.file);
        // None: it comes from a class this cannot see.
        if functions.iter().any(own) {
            functions.retain(own);
        }
    }
    functions.is_empty() || functions.iter().any(|(_, d)| d.awaits)
}

fn declared<'a>(
    cx: &'a Context,
    name: &'a str,
) -> impl Iterator<Item = (&'a str, &'a Declaration)> {
    cx.project
        .declarations_of(name)
        .map(|(script, declaration)| (script.path.as_str(), declaration))
        .filter(|(_, d)| d.kind == Kind::Function)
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
            // The accumulator is a coroutine state that only `await a` reads.
            "await l.reduce(func(a, x): return a + await lazy(x), 0)",
            "l.reduce(func(a, x): return await a + await lazy(x), 0)",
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
    fn reports_with_unrelated_namesakes() {
        let source = "func f(l):\n\tl.filter(func(x): return await check(x))\n";
        // None of these can take the lambda.
        for namesake in [
            "func filter():\n\tpass\n",
            "func filter(opts: Dictionary):\n\tpass\n",
        ] {
            let found = project_findings(&RULE, &[("a.gd", source), ("b.gd", namesake)]);
            assert_eq!(found.len(), 1, "{namesake}");
        }
        // `check` of the parent, then the override of a child, may wait.
        let waits = "func check(x):\n\tawait done\n";
        let returns = "func check(x):\n\treturn x\n";
        let child = format!("extends \"res://a.gd\"\n{waits}");
        let parent = format!("extends \"res://b.gd\"\n{source}");
        let own = format!("{source}{returns}");
        for files in [
            [("a.gd", parent.as_str()), ("b.gd", waits)],
            [("a.gd", own.as_str()), ("c.gd", child.as_str())],
        ] {
            assert_eq!(project_findings(&RULE, &files).len(), 1, "{files:?}");
        }
    }

    #[test]
    fn stays_quiet_when_the_script_runs_its_own_function() {
        let unrelated = "func check(x):\n\tawait done\n";
        let returns = "func check(x):\n\treturn x\n";
        for call in ["check(x)", "self.check(x)"] {
            let source = format!("func f(l):\n\tl.filter(func(x): return await {call})\n");
            let own = format!("{source}{returns}");
            let files = [("a.gd", own.as_str()), ("b.gd", unrelated)];
            assert_eq!(project_findings(&RULE, &files), [], "{call}");
            let child = format!("extends \"res://c.gd\"\n{source}");
            let files = [
                ("a.gd", child.as_str()),
                ("b.gd", unrelated),
                ("c.gd", returns),
            ];
            assert_eq!(project_findings(&RULE, &files), [], "{call}");
        }
    }

    #[test]
    fn advises_sorting_after_the_awaits() {
        for (method, then) in [("sort_custom", "sort"), ("bsearch_custom", "search")] {
            let source =
                format!("func f(l, v):\n\tl.{method}(v, func(a, b): return await less(a, b))\n");
            let source = if then == "sort" {
                source.replace("v, func", "func")
            } else {
                source
            };
            let message = &messages(&RULE, &source)[0];
            let advice = format!("`await` what it needs first, then {then}");
            assert!(message.ends_with(&advice), "{message}");
        }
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
            // Awaiting `reduce` waits for the last call: a chain that awaits `a` is right.
            "await l.reduce(func(a, x): return await a + await check(x), 0)",
            "await l.reduce(func(a, x):\n\t\tif a is Object:\n\t\t\ta = await a.completed\n\t\treturn a + await check(x), 0)",
        ] {
            let source = format!("func f(l):\n\t{line}\n");
            assert_eq!(findings(&RULE, &source), [], "{line}");
        }
        // It never suspends, the `await` returns its value at once.
        let source = "func f(l):\n\tl.filter(func(x): return await check(x))\n\
                      func check(x):\n\tvar later = func(): await done\n\treturn x\n";
        assert_eq!(findings(&RULE, source), []);
        // A method of the project that can take the lambda may well wait.
        let source = "func f(q):\n\tq.filter(func(x): return await check(x))\n";
        for query in [
            "predicate",
            "predicate: Callable",
            "predicate: Variant, n := 1",
        ] {
            let query = format!("func filter({query}):\n\tpass\n");
            let files = [("a.gd", source), ("b.gd", query.as_str())];
            assert_eq!(project_findings(&RULE, &files), [], "{query}");
        }
    }
}

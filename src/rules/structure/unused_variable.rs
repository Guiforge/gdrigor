//! A local variable that nothing reads: what was computed is lost, or a name was mistyped.
//! Godot warns about it in the editor, but nothing stops the commit.

use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, called_name, code, receiver, start, strip_parens};
use crate::project::{Declaration, Kind};
use crate::rules::general::null_check_on_value::VALUES;
use crate::rules::godot::unawaited_task;
use crate::rules::{Finding, Rule, engine, report};

pub const RULE: Rule = Rule {
    name: "unused-variable",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for var in cx.nodes::<Var>(SyntaxKind::VAR) {
        // Members are for the `unused-*` rules, which look at every file.
        let Some(block) = var.syntax().parent() else {
            continue;
        };
        if block.kind() != SyntaxKind::SUITE {
            continue;
        }
        let Some(name) = var.name() else { continue };
        let name = name.text();
        if name.starts_with('_') {
            continue;
        }
        // Like Godot: every mention is a read, except the target of `=`, `+=`... A namesake that
        // hides it, in a lambda, also counts as a read: that only keeps the rule quiet.
        let declared = start(var.syntax());
        let mut writes = Vec::new();
        // Only where the name is written, not the whole block: some are thousands of lines long.
        let end = usize::from(block.text_range().end());
        let read = cx
            .written_offsets(name)
            .iter()
            .filter(|&&at| at > declared && at < end)
            .filter_map(|&at| cx.name_ref_at(at))
            .any(|n| {
                let assignment = n.parent().and_then(Assignment::cast);
                match assignment.filter(|a| is_target(a, &n)) {
                    Some(a) => {
                        writes.extend(a.value());
                        false
                    }
                    None => true,
                }
            });
        if read || is_ignored(cx, &var) {
            continue;
        }
        let value = var.syntax().children().find_map(Expr::cast);
        let calls: Vec<_> = value
            .iter()
            .chain(&writes)
            .filter(|e| has_call(e.syntax()))
            .collect();
        let and_writes = if writes.is_empty() {
            ""
        } else {
            " and what writes it"
        };
        // The worst of what the calls create, `None` when one of them does something else.
        let made: Option<Vec<_>> = calls.iter().map(|e| creation(cx, e)).collect();
        let task = calls
            .iter()
            .find_map(|e| unawaited_task::task(&made_by(e)?));
        let advice = match made.map(|made| made.into_iter().max()) {
            _ if task.is_some() => {
                let wait = task.map_or("", |(_, wait)| wait);
                format!("wait for the task with this number: `WorkerThreadPool.{wait}({name})`")
            }
            // No call at all, or only objects that free themselves and do nothing.
            Some(None | Some(Made::Freed)) => format!("remove it{and_writes}"),
            Some(Some(Made::Instance)) => format!(
                "use it, or remove it{and_writes} unless creating it does something needed: a node \
                 that nothing uses is never freed"
            ),
            Some(Some(Made::Orphan { runs_init })) => {
                let unless = if runs_init {
                    " unless `_init` does something needed"
                } else {
                    ""
                };
                format!("what it holds is never freed: use it, or remove it{and_writes}{unless}")
            }
            None => format!(
                "remove `var {name} =`{and_writes} but keep the call, or name it `_{name}` if the \
                 result must stay alive"
            ),
        };
        report(
            findings,
            var.syntax(),
            format!("local variable `{name}` is never read: {advice}"),
        );
    }
}

/// What `X.new()` or `scene.instantiate()` makes, from the least to the most to say.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Made {
    Freed,
    /// What a scene makes.
    Instance,
    /// Not `RefCounted`: it stays in memory until `free()`.
    Orphan {
        runs_init: bool,
    },
}

/// The call that gives the value, whatever casts it.
fn made_by(value: &Expr) -> Option<CallExpr> {
    let mut value = strip_parens(value.clone());
    while let Expr::Cast(cast) = &value {
        value = strip_parens(cast.operand()?);
    }
    match value {
        Expr::Call(call) => Some(call),
        _ => None,
    }
}

/// `None` for any other call, and when an argument calls something.
fn creation(cx: &Context, value: &Expr) -> Option<Made> {
    let call = made_by(value)?;
    if call.arguments().any(|a| has_call(a.syntax())) {
        return None;
    }
    let of = receiver(&call)?;
    // `ClassDB.instantiate("Resource")` makes what frees itself.
    if code(of.syntax()) == "ClassDB" {
        return None;
    }
    match called_name(&call)?.as_str() {
        // `load("a.tscn").instantiate()` only loads besides.
        "instantiate" => Some(Made::Instance),
        "new" => match &of {
            Expr::Name(n) => class_made(cx, n.name()?.text()),
            _ => None,
        },
        _ => None,
    }
}

fn class_made(cx: &Context, class: &str) -> Option<Made> {
    let mut scripts = cx.project.scripts.iter();
    let script = scripts.find(|s| s.class_name.as_deref() == Some(class));
    let (base, runs_init) = match script {
        Some(script) => {
            let (chain, base) = engine::lineage(cx.project, script);
            let init = |d: &Declaration| d.kind == Kind::Function && d.name == "_init";
            let runs_init = chain.iter().any(|s| s.declarations.iter().any(init));
            // A script without `extends` is `RefCounted`.
            (base.unwrap_or("RefCounted"), runs_init)
        }
        None => (class, false),
    };
    match engine::is_a(base, "RefCounted") {
        Some(false) => Some(Made::Orphan { runs_init }),
        // A constructor of the project may do anything, and so may an unknown class: keep the call.
        Some(true) => script.is_none().then_some(Made::Freed),
        None => None,
    }
}

fn is_target(a: &Assignment, node: &SyntaxNode) -> bool {
    a.target().is_some_and(|target| target.syntax() == node)
}

/// A call that may do something, or `await`: removing the variable must keep it. `Vector2(1, 2)`
/// only builds a value, and what a lambda calls runs later, or never.
fn has_call(value: &SyntaxNode) -> bool {
    match value.kind() {
        SyntaxKind::LAMBDA => return false,
        SyntaxKind::AWAIT_EXPR => return true,
        _ => {}
    }
    let builds = |name: String| VALUES.contains(&name.as_str());
    CallExpr::cast(value.clone()).is_some_and(|c| !called_name(&c).is_some_and(builds))
        || value.children().any(|child| has_call(&child))
}

/// `@warning_ignore("unused_variable")` on the statement, the function, or from there on.
fn is_ignored(cx: &Context, var: &Var) -> bool {
    var.annotations()
        .any(|a| code(a.syntax()).contains("unused_variable"))
        || cx.is_warning_ignored("unused_variable", start(var.syntax()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{assert_marked, messages, run};

    /// The cases Godot 4.8 reports with `UNUSED_VARIABLE`.
    #[test]
    fn reports() {
        assert_marked(
            &RULE,
            "func f():
\tvar only_declared # reported
\tvar assigned = 0 # reported
\tassigned = 1
\tvar compound := 0 # reported
\tcompound += 1
\tvar array := [] # reported
\tarray += [1]
\tvar lambda_writes = 0 # reported
\tvar g = func(): lambda_writes = 1 # reported
\tvar other := 0 # reported
\tif true:
\t\tvar other_2 = 2 # reported
\tfor i in 3:
\t\tvar inside = i # reported

var member = func():
\tvar x = 1 # reported
",
        );
    }

    #[test]
    fn stays_quiet() {
        let source = "var member := 0

func f(o):
\tvar attribute = {}
\tattribute.x = 1
\tvar index := {}
\tindex[\"a\"] = 1
\tvar appended := []
\tappended.append(1)
\tvar captured := 0
\tvar call := func(): return captured
\tcall.call()
\tvar itself := 0
\titself = itself + 1
\tvar formatted := 1
\tprint(\"%s\" % formatted)
\tvar added := 0
\tadded += 1
\treturn added
\tvar counted := 1
\t@warning_ignore(\"unused_local_constant\", \"unused_variable\")
\tvar ignored := 2
\tassert(counted)
\tvar _kept = o.make()
\tvar matched := 1
\tmatch o:
\t\tmatched:
\t\t\tpass

@warning_ignore(\"unused_variable\")
func g():
\tvar x = 1
";
        assert_marked(&RULE, source);
    }

    /// Keeping only the call would leave a node that nothing frees.
    #[test]
    fn does_not_keep_an_orphan() {
        let classes = [
            ("enemy.gd", "class_name Enemy\nextends Node2D\n"),
            (
                "boss.gd",
                "class_name Boss\nextends Enemy\nfunc _init():\n\tpass\n",
            ),
            ("data.gd", "class_name Data\nfunc _init():\n\tpass\n"),
        ];
        let message = |value: &str| {
            let source = format!("func f(scene, a):\n\tvar x = {value}\n");
            let mut files = vec![("a.gd", source.as_str())];
            files.extend(classes);
            let (found, _) = run(&[&RULE], &files, "".as_ref());
            found
                .into_iter()
                .next()
                .map(|d| d.message)
                .unwrap_or_default()
        };
        for value in [
            "Timer.new()",
            "Object.new()",
            "Node.new() as Node",
            "Enemy.new(a)",
        ] {
            let found = message(value);
            assert!(found.ends_with("use it, or remove it"), "{value}: {found}");
            assert!(found.contains("never freed"), "{value}: {found}");
        }
        assert!(message("Boss.new()").ends_with("unless `_init` does something needed"));
        for value in [
            "scene.instantiate()",
            "load(a).instantiate()",
            "a.B.instantiate()",
        ] {
            let found = message(value);
            assert!(found.contains("unless creating it"), "{value}: {found}");
        }
        assert!(message("RandomNumberGenerator.new()").ends_with("never read: remove it"));
        // A constructor of the project, an unknown class, a call in the arguments.
        for value in [
            "Unknown.new()",
            "Data.new()",
            "Timer.new(a.make())",
            "a.b.new()",
        ] {
            let found = message(value);
            assert!(found.contains("keep the call"), "{value}: {found}");
        }
    }

    /// The call is in the lambda, which nothing runs.
    #[test]
    fn a_lambda_is_not_a_call() {
        let source = "func f():\n\tvar x = func(): return boom()\n";
        assert!(messages(&RULE, source)[0].ends_with("remove it"));
    }

    /// The number is what waits for the task: keeping the call alone would lose it for good.
    #[test]
    fn waits_for_the_task() {
        for (body, wait) in [
            (
                "var id := WorkerThreadPool.add_task(a)",
                "wait_for_task_completion(id)",
            ),
            (
                "var id = WorkerThreadPool.add_group_task(a, 2)",
                "wait_for_group_task_completion(id)",
            ),
            (
                "var id := WorkerThreadPool.add_task(a) as int",
                "wait_for_task_completion(id)",
            ),
            (
                "var id = 0\n\tid = WorkerThreadPool.add_task(a)",
                "wait_for_task_completion(id)",
            ),
        ] {
            let found = messages(&RULE, &format!("func f(a):\n\t{body}\n"));
            assert!(
                found[0].contains(wait) && !found[0].contains("keep the call"),
                "{found:?}"
            );
        }
    }

    /// `ClassDB` may make a `Resource`, which frees itself.
    #[test]
    fn says_nothing_of_what_class_db_makes() {
        let source = "func f():\n\tvar x = ClassDB.instantiate(\"Resource\")\n";
        let found = messages(&RULE, source);
        assert!(found[0].contains("keep the call"), "{found:?}");
    }

    #[test]
    fn keeps_the_call() {
        let source = "func f(a):
\tvar x = a.make()
\tvar y = Vector2(1, 2)
\tvar z = 0
\tz = await a.done
";
        let found = messages(&RULE, source);
        assert!(found[0].contains("keep the call"), "{found:?}");
        assert!(found[1].ends_with("remove it"), "{found:?}");
        assert!(
            found[2].contains("and what writes it but keep"),
            "{found:?}"
        );
    }
}

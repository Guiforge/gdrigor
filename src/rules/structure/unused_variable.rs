//! A local variable that nothing reads: what was computed is lost, or a name was mistyped.
//! Godot warns about it in the editor, but nothing stops the commit.

use gdsyntax::ast::{Assignment, AstNode, Expr, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, called_name, code, start};
use crate::rules::general::null_check_on_value::VALUES;
use crate::rules::{Finding, Rule, report};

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
        let calls = value.iter().chain(&writes).any(|e| has_call(e.syntax()));
        let and_writes = if writes.is_empty() {
            ""
        } else {
            " and what writes it"
        };
        let advice = if calls {
            format!(
                "remove `var {name} =`{and_writes} but keep the call, or name it `_{name}` if the \
                 result must stay alive"
            )
        } else {
            format!("remove it{and_writes}")
        };
        report(
            findings,
            var.syntax(),
            format!("local variable `{name}` is never read: {advice}"),
        );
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
    gdsyntax::ast::CallExpr::cast(value.clone())
        .is_some_and(|c| !called_name(&c).is_some_and(builds))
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
    use crate::testing::{assert_marked, messages};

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

    /// The call is in the lambda, which nothing runs.
    #[test]
    fn a_lambda_is_not_a_call() {
        let source = "func f():\n\tvar x = func(): return boom()\n";
        assert!(messages(&RULE, source)[0].ends_with("remove it"));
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

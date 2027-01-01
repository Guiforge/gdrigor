//! Assigning to a `for` variable does not change the list.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, Expr, ForStmt, NameRef};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::in_lambda;
use crate::context::{Context, is_call_to, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "loop-variable-overwrite",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for for_loop in cx.nodes::<ForStmt>(SyntaxKind::FOR_STMT) {
        let (Some(variable), Some(iterable), Some(body)) =
            (for_loop.variable(), for_loop.iterable(), for_loop.body())
        else {
            continue;
        };
        let name = variable.text();
        let body = body.syntax();
        let fix = match &iterable {
            Expr::Name(_) => {
                "write into the list (`list[i] = ...`), or use a `while` if it counts to a number"
            }
            _ if is_count(&iterable) => "use a `while` to choose the next number",
            _ => "write into the list (`list[i] = ...`)",
        };
        for assignment in body.descendants().filter_map(Assignment::cast) {
            let node = assignment.syntax();
            if assignment
                .target()
                .is_some_and(|target| is_name(&target, name))
                && !in_lambda(node, body)
                && !is_shadowed(node, body, name)
                && !is_read(node, body, name)
            {
                findings.push(Finding {
                    offset: start(node),
                    message: format!("`{name}` is the loop variable, so this value is lost: {fix}"),
                });
            }
        }
    }
}

/// `5`, `range(5)` or `l.size()`: there is no list to write into.
fn is_count(iterable: &Expr) -> bool {
    match iterable {
        Expr::Literal(_) => true,
        Expr::Call(call) => is_call_to(call, &["range", "size"]),
        _ => false,
    }
}

fn is_name(e: &Expr, name: &str) -> bool {
    matches!(e, Expr::Name(n) if n.name().is_some_and(|token| token.text() == name))
}

/// An inner loop with the same name has its own variable.
fn is_shadowed(node: &SyntaxNode, body: &SyntaxNode, name: &str) -> bool {
    node.ancestors()
        .take_while(|a| a != body)
        .filter_map(ForStmt::cast)
        .any(|f| f.variable().is_some_and(|v| v.text() == name))
}

/// Read after the write, or anywhere in an inner loop that runs the write again.
fn is_read(assignment: &SyntaxNode, body: &SyntaxNode, name: &str) -> bool {
    let restart = assignment
        .ancestors()
        .take_while(|a| a != body)
        .filter(|a| matches!(a.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT))
        .last();
    let from = restart.map_or(assignment.text_range().end(), |outer| {
        outer.text_range().start()
    });
    body.descendants()
        .filter(|n| n.text_range().start() >= from)
        .filter_map(NameRef::cast)
        .filter(|n| n.name().is_some_and(|token| token.text() == name))
        .any(|n| !is_written(n.syntax()))
}

/// The target of a plain `=` is not read.
fn is_written(name: &SyntaxNode) -> bool {
    name.parent().and_then(Assignment::cast).is_some_and(|a| {
        a.op() == Some(AssignOp::Assign) && a.target().is_some_and(|target| target.syntax() == name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    fn lines(for_loop: &str) -> Vec<usize> {
        findings(&RULE, &format!("func f():\n{for_loop}"))
    }

    #[test]
    fn reports() {
        assert_eq!(lines("\tfor s in l:\n\t\ts = \"x\"\n"), [3]);
        assert_eq!(lines("\tfor s in l:\n\t\tg(s)\n\t\ts += 1\n"), [4]);
        assert_eq!(lines("\tfor s in l:\n\t\ts = 1\n\t\ts = 2\n"), [3, 4]);
        // Once, for the inner loop: its `s` hides the outer one.
        let inner = "\tfor s in l:\n\t\tfor s in m:\n\t\t\ts = 1\n";
        assert_eq!(lines(inner), [4]);
    }

    #[test]
    fn a_counter_has_no_list_to_write_into() {
        for iterable in ["5", "n.size()", "range(5)", "range(0, n)", "n", "o.l"] {
            let source = format!("func f():\n\tfor i in {iterable}:\n\t\ti += 1\n");
            let message = &messages(&RULE, &source)[0];
            // `n` may be a number or a list.
            assert_eq!(message.contains("`while`"), iterable != "o.l", "{message}");
            let may_be_list = matches!(iterable, "n" | "o.l");
            assert_eq!(message.contains("list[i]"), may_be_list, "{message}");
        }
    }

    #[test]
    fn stays_quiet() {
        let clean = [
            "\tfor s in l:\n\t\ts = s.strip_edges()\n\t\tg(s)\n",
            "\tfor s in l:\n\t\ts.x = 1\n\t\ts[0] = 1\n",
            "\tfor s in l:\n\t\twhile s > 0:\n\t\t\ts -= 1\n",
            "\tfor s in l:\n\t\tvar g = func(s): s = 1\n",
            "\tfor s in l:\n\t\tother = s\n",
        ];
        for source in clean {
            assert_eq!(lines(source), [], "{source}");
        }
    }
}

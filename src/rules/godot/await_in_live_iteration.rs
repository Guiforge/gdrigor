//! Others may add or remove elements during an `await`, and the loop then skips some.

use gdsyntax::ast::{AstNode, AwaitExpr, Expr, ForStmt};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::descendants_of;
use crate::context::{
    Context, code, enclosing_function, enclosing_named_function, is_local, strip_parens,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "await-in-live-iteration",
    skip_tests: true,
    check,
};

/// They make a loop over the list skip an element, or read one twice. Adding at the end is
/// harmless, and sometimes intended. `clear` ends the loop, and skips nothing.
pub const REMOVALS: &[&str] = &[
    "erase",
    "insert",
    "pop_at",
    "pop_back",
    "pop_front",
    "push_front",
    "remove_at",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for for_loop in cx.nodes::<ForStmt>(SyntaxKind::FOR_STMT) {
        let (Some(iterable), Some(body)) = (for_loop.iterable(), for_loop.body()) else {
            continue;
        };
        let iterable = strip_parens(iterable);
        let Some(list) = shared_name(&for_loop, &iterable) else {
            continue;
        };
        let mut game = cx.project.scripts.iter().filter(|s| !s.is_test);
        if !game.any(|s| s.shrunk.contains(&list)) {
            continue;
        }
        let owner = enclosing_function(for_loop.syntax());
        let waits = descendants_of::<AwaitExpr>(body.syntax()).any(|a| {
            enclosing_function(a.syntax()) == owner && !leaves_after(a.syntax(), for_loop.syntax())
        });
        if waits {
            let name = code(iterable.syntax()).replace(" . ", ".");
            report(
                findings,
                for_loop.syntax(),
                format!(
                    "`await` while looping over `{name}`, which other code shortens: \
                     loop over `{name}.duplicate()` and check each element again"
                ),
            );
        }
    }
}

/// The name of a member or a property: not a local variable, a constant or a call.
fn shared_name(for_loop: &ForStmt, iterable: &Expr) -> Option<String> {
    let name = match iterable {
        Expr::Name(n) => {
            let name = n.name()?;
            let function = enclosing_named_function(for_loop.syntax());
            if function.is_some_and(|f| is_local(f.syntax(), name.text())) {
                return None;
            }
            name
        }
        Expr::Attribute(a) => a.name()?,
        _ => return None,
    };
    let name = name.text();
    name.chars()
        .any(char::is_lowercase)
        .then(|| name.to_string())
}

/// Is the loop left right after the wait?
fn leaves_after(wait: &SyntaxNode, for_loop: &SyntaxNode) -> bool {
    // The `break` of an inner loop does not leave this one.
    let breaks_this_loop = |n: &SyntaxNode| {
        n.ancestors()
            .find(|a| matches!(a.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT))
            .is_some_and(|a| &a == for_loop)
    };
    for statement in wait
        .ancestors()
        .take_while(|a| a != for_loop)
        .filter(|a| a.parent().is_some_and(|p| p.kind() == SyntaxKind::SUITE))
    {
        if statement.kind() == SyntaxKind::RETURN_STMT {
            return true;
        }
        if let Some(next) = statement.next_sibling() {
            return next.kind() == SyntaxKind::RETURN_STMT
                || next.kind() == SyntaxKind::BREAK_STMT && breaks_this_loop(&next);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    const CHANGED: &str = "\nfunc g(u, l):\n\tgame_units.erase(u)\n\tm.offers.erase(u)\n\tunits.pop_back()\n\tl.erase(u)\n";

    #[test]
    fn reports() {
        for source in [
            "func f():\n\tfor u in game_units:\n\t\tawait animate(u)\n",
            "func f():\n\tfor u in m.offers:\n\t\tif u:\n\t\t\tawait animate(u)\n\t\tnotify(u)\n",
            "func f():\n\tfor u in units:\n\t\tfor q in [1]:\n\t\t\tawait animate(q)\n\t\t\tbreak\n",
        ] {
            let source = format!("{source}{CHANGED}");
            assert_eq!(findings(&RULE, &source), [2], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        // No code of the game removes anything from it.
        let source = "var l := []\nfunc f():\n\tl.append(1)\n\tfor u in l:\n\t\tawait animate(u)\n";
        let test = ("test_a.gd", "func g(a):\n\ta.l.erase(1)\n");
        assert_eq!(project_findings(&RULE, &[("a.gd", source), test]), []);
        // Once emptied, the loop ends: it skips nothing.
        let source = "var l := []\nfunc f():\n\tfor u in l:\n\t\tawait animate(u)\n\tl.clear()\n";
        assert_eq!(findings(&RULE, source), []);
        for source in [
            "func f():\n\tvar l := units.duplicate()\n\tfor u in l:\n\t\tawait animate(u)\n",
            "func f(l):\n\tfor u in l:\n\t\tawait animate(u)\n",
            "func f():\n\tfor u in units.duplicate():\n\t\tawait animate(u)\n",
            "func f():\n\tfor u in Units.ALL:\n\t\tawait animate(u)\n",
            "func f():\n\tfor u in 3:\n\t\tawait animate(u)\n",
            "func f():\n\tfor u in units:\n\t\tanimate(u)\n",
            "func f():\n\tfor u in units:\n\t\tb.pressed.connect(func(): await animate(u))\n",
            "func f():\n\tfor u in units:\n\t\tif u:\n\t\t\tawait animate(u)\n\t\t\treturn\n",
            "func f():\n\tfor u in units:\n\t\tif u:\n\t\t\tawait animate(u)\n\t\tbreak\n",
            "func f():\n\tfor u in units:\n\t\treturn await animate(u)\n",
        ] {
            let source = format!("{source}{CHANGED}");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
    }
}

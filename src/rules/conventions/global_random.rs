//! The global random state cannot be replayed: use a generator with a fixed seed.

use gdsyntax::ast::{AstNode, Expr};

use crate::context::{Context, called_name, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "global-random",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&[
        "randf",
        "randi",
        "randf_range",
        "randi_range",
        "randfn",
        "randomize",
        "shuffle",
        "pick_random",
    ]) {
        let Some(name) = called_name(&call) else {
            continue;
        };
        let global = match call.callee() {
            Some(Expr::Name(_)) => matches!(
                name.as_str(),
                "randf" | "randi" | "randf_range" | "randi_range" | "randfn" | "randomize"
            ),
            // These `Array` methods draw from the global state, whatever the array.
            _ => matches!(name.as_str(), "shuffle" | "pick_random"),
        };
        if global {
            findings.push(Finding {
                offset: start(call.syntax()),
                message: format!(
                    "`{name}` uses the global random state: use a `RandomNumberGenerator` with a \
                     fixed seed"
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "func f(l: Array):\n\tvar a = randf()\n\trandomize()\n\tl.shuffle()\n\
                      \tvar b = l.pick_random()\n\tvar c = randi_range(1, 2)\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4, 5, 6]);
    }

    #[test]
    fn stays_quiet() {
        // `brandish` contains `randi`: a text search would fall for it.
        let source = "func f(r: RandomNumberGenerator, game: Game):\n\tr.randomize()\n\
                      \tvar a = game.dice.randf()\n\tvar b = r.randi_range(1, 2)\n\
                      \tMap.brandish(a)\n\tvar c = \"randf()\" # randi()\n";
        assert_eq!(findings(&RULE, source), [0; 0]);
    }
}

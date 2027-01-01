//! In Godot 4 a new `RandomNumberGenerator` gets a random seed, so a run cannot be replayed.

use gdsyntax::SyntaxNode;
use gdsyntax::ast::{Assignment, AstNode, CallExpr};

use crate::context::{Context, enclosing_function, receiver_code, start};
use crate::rules::conventions::{configured_later, member_of};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "unseeded-rng",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["new"]) {
        if receiver_code(&call).as_deref() != Some("RandomNumberGenerator") {
            continue;
        }
        // A class member is seeded wherever its class sees fit.
        if enclosing_function(call.syntax()).is_none() || configured_later(cx, &call, seeds) {
            continue;
        }
        findings.push(Finding {
            offset: start(call.syntax()),
            message: "random generator without a seed: set `.seed`, or call `randomize()` if \
                      chance is wanted"
                .to_string(),
        });
    }
}

fn seeds(node: SyntaxNode, generator: &str) -> bool {
    if let Some(a) = Assignment::cast(node.clone()) {
        matches!(
            member_of(a.target(), generator).as_deref(),
            Some("seed" | "state")
        )
    } else {
        CallExpr::cast(node).is_some_and(|c| {
            matches!(
                member_of(c.callee(), generator).as_deref(),
                Some("randomize" | "set_seed")
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let source = "func f():\n\tvar r := RandomNumberGenerator.new()\n\treturn r.randi()\n\
                      \nfunc g(world: World):\n\tworld.roll(RandomNumberGenerator.new())\n\
                      \nfunc h():\n\tvar r := RandomNumberGenerator.new()\n\tvar s := Thing.new()\n\
                      \ts.seed = 1\n";
        assert_eq!(findings(&RULE, source), [2, 6, 9]);
        let other_seeded = "var rng\nfunc f():\n\trng = RandomNumberGenerator.new()\nfunc g():\n\tother.seed = 2\n";
        assert_eq!(findings(&RULE, other_seeded), [3]);
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "var rng := RandomNumberGenerator.new()\n\
             \nclass Maths:\n\tvar r := RandomNumberGenerator.new()\n\
             \nfunc f():\n\tvar r := RandomNumberGenerator.new()\n\tr.seed = 99\n\
             \nfunc g():\n\tvar r := RandomNumberGenerator.new()\n\tr.randomize()\n\
             \nfunc h():\n\tvar r: RandomNumberGenerator\n\
             \tr = RandomNumberGenerator.new()\n\tr.state = 4\n",
            "func f():\n\tself.rng = RandomNumberGenerator.new()\n\trng.seed = 1\n",
            "func f():\n\trng = RandomNumberGenerator.new()\n\tself.rng.seed = 1\n",
            "var rng\nfunc f():\n\trng = RandomNumberGenerator.new()\nfunc g():\n\trng.seed = 2\n",
            "func f():\n\tvar r := RandomNumberGenerator.new()\n\tr.set_seed(1)\n",
        ] {
            assert_eq!(findings(&RULE, source), [0; 0], "{source}");
        }
        // Test and tool scripts may leave chance free.
        let source = "func f():\n\tvar r := RandomNumberGenerator.new()\n";
        for file in ["test_a.gd", "bench_a.gd", "tool_a.gd"] {
            assert_eq!(project_findings(&RULE, &[(file, source)]), []);
        }
    }
}

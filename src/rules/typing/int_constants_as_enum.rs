//! Constants that count 0, 1, 2 are an enum: its type then checks the values.

use gdsyntax::ast::{AstNode, Const};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::type_name;
use crate::context::{Context, literal, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "int-constants-as-enum",
    skip_tests: false,
    check,
};

const MINIMUM: usize = 3;

fn int_constant(n: &SyntaxNode) -> Option<(String, i64)> {
    let c = Const::cast(n.clone())?;
    if c.declared_type().is_some_and(|t| type_name(&t) != "int") {
        return None;
    }
    match literal(c.initializer()?)? {
        LiteralValue::Int(v) => Some((c.name()?.text().to_string(), v)),
        _ => None,
    }
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for first in cx.nodes::<Const>(SyntaxKind::CONST) {
        // A run starts at 0 and goes on without a gap.
        let run = std::iter::successors(Some(first.syntax().clone()), SyntaxNode::next_sibling);
        let names: Vec<String> = run
            .zip(0..)
            .map_while(|(node, expected)| {
                int_constant(&node)
                    .filter(|(_, value)| *value == expected)
                    .map(|(name, _)| name)
            })
            .collect();
        if names.len() >= MINIMUM {
            findings.push(Finding {
                offset: start(first.syntax()),
                message: format!(
                    "{} constants that count from 0: write `enum Name {{{}}}`, same values, \
                     or `enum {{...}}` without a name if other files read them",
                    names.len(),
                    // No enum name taken from the prefix (`NODE_` would hide `Node`), and no
                    // shortened member (`2D` is not a name).
                    names.join(", ")
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{assert_marked, messages};

    #[test]
    fn marked_lines() {
        assert_marked(&RULE, include_str!("int_constants_as_enum.gd"));
    }

    #[test]
    fn message_keeps_the_names() {
        // `enum Node {A, B, 2D}` does not compile.
        let source = "const NODE_A := 0\nconst NODE_B := 1\nconst NODE_2D := 2\n";
        let message = &messages(&RULE, source)[0];
        assert!(
            message.contains("`enum Name {NODE_A, NODE_B, NODE_2D}`"),
            "{message}"
        );
    }
}

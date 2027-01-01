//! Constants that count 0, 1, 2 are an enum: its type then checks the values.

use gdsyntax::ast::{AstNode, Const, Expr, Literal};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::type_name;
use crate::context::{Context, start, strip_parens};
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
    let Expr::Literal(l) = strip_parens(c.initializer()?) else {
        return None;
    };
    match Literal::value(&l)? {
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
                    "{} constants that count from 0: write `enum Name {{{}}}`, same values",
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
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "const T_SEA := 0\n# meadow\nconst T_MEADOW := 1\nconst T_HILL: int = 2\nclass C:\n\tconst A = 0\n\tconst B = 1\n\tconst C = 2\n";
        assert_eq!(findings(&RULE, source), [1, 6]);
    }

    #[test]
    fn stays_quiet() {
        // Only two, a gap, a cut, settings, a start at 1.
        let source = "const A := 0\nconst B := 1\nvar x\nconst C := 2\nconst D := 0\nconst E := 2\nconst F := 3\nconst G := 10\nconst H := 11\nconst I := 12\nvar y\nconst J := 1\nconst K := 2\nconst L := 3\n";
        assert!(findings(&RULE, source).is_empty());
        let source = "const A: float = 0\nconst B: float = 1\nconst C: float = 2\n";
        assert!(findings(&RULE, source).is_empty());
    }

    #[test]
    fn message_keeps_the_names() {
        // `enum Node {A, B, 2D}` does not compile.
        let source = "const NODE_A := 0\nconst NODE_B := 1\nconst NODE_2D := 2\n";
        let root = std::path::Path::new("");
        let (found, _) = crate::testing::run(&[&RULE], &[("source.gd", source)], root);
        let message = &found[0].message;
        assert!(
            message.contains("`enum Name {NODE_A, NODE_B, NODE_2D}`"),
            "{message}"
        );
    }
}

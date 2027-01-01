//! A `pass` next to another statement is useless.

use gdsyntax::ast::{AstNode, ClassBody, Extends, Member, Stmt, Suite};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "unnecessary-pass",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Annotations alone on their line are not statements.
    let blocks = cx
        .nodes::<Suite>(SyntaxKind::SUITE)
        .map(|s| s.syntax().clone());
    let classes = cx
        .nodes::<ClassBody>(SyntaxKind::CLASS_BODY)
        .map(|c| c.syntax().clone());
    for block in blocks.chain(classes) {
        let (passes, others): (Vec<SyntaxNode>, Vec<SyntaxNode>) = block
            .children()
            .filter(|n| n.kind() != SyntaxKind::ANNOTATION_NODE)
            .filter(|n| {
                Stmt::cast(n.clone()).is_some()
                    || Member::cast(n.clone()).is_some()
                    || Extends::cast(n.clone()).is_some()
            })
            .partition(|n| n.kind() == SyntaxKind::PASS_STMT);
        // With nothing else in the block, one `pass` is needed.
        let needed = usize::from(others.is_empty());
        findings.extend(passes.iter().skip(needed).map(|p| Finding {
            offset: start(p),
            message: "useless `pass` next to another statement: delete it".to_string(),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for statement in [
            "f()",
            "while true:\n\t\tf()",
            "match x:\n\t\t1:\n\t\t\tf()",
            "var _a = 1",
        ] {
            let source = format!("func g(x):\n\tpass\n\t{statement}\n");
            assert_eq!(findings(&RULE, &source), [2], "{statement}");
        }
        let source = "func g():\n\tfor i in 2:\n\t\tbreak\n\t\tpass\n\twhile true:\n\t\tcontinue\n\t\tpass\n";
        assert_eq!(findings(&RULE, source), [4, 7]);
        assert_eq!(findings(&RULE, "class A:\n\tpass\n\tvar a = 1\n"), [2]);
    }

    #[test]
    fn stays_quiet() {
        let source = "pass\n\nvar a = 1\n\nclass A:\n\tpass\n\nfunc f():\n\t# nothing\n\tpass\n\nfunc g(x):\n\tmatch x:\n\t\t1:\n\t\t\tpass\n\tif x:\n\t\t@warning_ignore_start(\"unused_variable\")\n\t\tpass\n";
        assert!(findings(&RULE, source).is_empty());
    }

    #[test]
    fn reports_after_extends_and_double_pass() {
        assert_eq!(findings(&RULE, "class A:\n\textends Node\n\tpass\n"), [3]);
        assert_eq!(findings(&RULE, "func f():\n\tpass;pass\n"), [2]);
        assert!(findings(&RULE, "class A extends Node:\n\tpass\n").is_empty());
    }
}

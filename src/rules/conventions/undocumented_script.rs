//! A script says what it is for in a `##` comment at the top.

use gdsyntax::SyntaxKind;

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "undocumented-script",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let first = cx.tree.file().members().next();
    let limit = first.map_or(usize::MAX, |m| start(m.syntax()));
    let documented = cx.comments.iter().any(|c| {
        c.kind() == SyntaxKind::DOC_COMMENT && usize::from(c.text_range().start()) < limit
    });
    if !documented {
        findings.push(Finding {
            fix: Vec::new(),
            offset: cx.file_start(),
            message: "script without a `##` comment at the top: say in one line what it is for"
                .to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "extends Node\n# no\nvar v\n## late\nvar w\n";
        assert_eq!(findings(&RULE, source), [1]);
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "## The market.\nextends Node\nvar v\n",
            "class_name A\nextends Node\n\n## The market.\n\nvar v\n",
        ] {
            assert_eq!(findings(&RULE, source), [0; 0], "{source}");
        }
    }
}

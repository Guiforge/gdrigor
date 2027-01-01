//! A `[param x]` that names no parameter means the documentation no longer matches the code.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Func, ParamList, Signal};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "unknown-doc-param",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let lines: Vec<&str> = cx.tree.source().lines().map(str::trim).collect();
    for f in cx.nodes::<Func>(SyntaxKind::FUNC) {
        // Report on the `func` line: a suppression cannot target a documentation line.
        let offset = f
            .func_token()
            .map_or_else(|| start(f.syntax()), |t| t.text_range().start().into());
        let first_line = cx.tree.position(start(f.syntax())).line;
        judge(&lines, first_line, f.params().as_ref(), offset, findings);
    }
    for s in cx.nodes::<Signal>(SyntaxKind::SIGNAL) {
        let offset = start(s.syntax());
        let first_line = cx.tree.position(offset).line;
        judge(&lines, first_line, s.params().as_ref(), offset, findings);
    }
}

/// `first_line` is where the declaration starts, annotations included.
fn judge(
    lines: &[&str],
    first_line: usize,
    params: Option<&ParamList>,
    offset: usize,
    findings: &mut Vec<Finding>,
) {
    let names: Vec<_> = params
        .into_iter()
        .flat_map(ParamList::params)
        .filter_map(|p| p.name())
        .collect();
    // Read from the text: the tree puts documentation that follows a body inside that body.
    let documentation = lines
        .iter()
        .take(first_line - 1)
        .rev()
        .take_while(|l| l.starts_with("##"));
    for line in documentation {
        for after_tag in line.split("[param ").skip(1) {
            let Some((name, _)) = after_tag.split_once(']') else {
                continue;
            };
            let name = name.trim();
            if !names.iter().any(|n| n.text() == name) {
                findings.push(Finding {
                    offset,
                    message: format!(
                        "`[param {name}]` in the documentation is not a parameter: fix the name"
                    ),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "## Pays [param cost].\n@warning_ignore(\"x\")\nfunc pay(price):\n\tpass\n\
                      \n## [param a]\nsignal done\n\n## [param b]\nfunc g():\n\tpass\n\
                      \n## [param c]\nfunc h():\n\tpass\n\
                      \n## [param d]\n@warning_ignore(\"x\")\nsignal s\n";
        assert_eq!(findings(&RULE, source), [3, 7, 10, 14, 18]);
    }

    #[test]
    fn stays_quiet() {
        let source = "## Pays [param price] to [param city].\nstatic func pay(price, city):\n\tpass\n\
                      \n## [param x]\nvar v\n";
        assert!(findings(&RULE, source).is_empty());
    }
}

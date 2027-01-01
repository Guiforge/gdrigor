//! A long, branchy or deeply nested function is hard to follow and to test. Reported on the `func`
//! line, so that a suppression comment fits there.

use std::collections::{HashMap, HashSet};

use gdsyntax::ast::{AstNode, MatchStmt, code_range};
use gdsyntax::rowan::TextSize;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, enclosing_function, start};
use crate::rules::{Finding, Rule};
use crate::suppression::is_ignore_line;

pub const TOO_LONG: Rule = Rule {
    name: "function-too-long",
    skip_tests: false,
    check: too_long,
};
pub const TOO_COMPLEX: Rule = Rule {
    name: "too-complex",
    skip_tests: false,
    check: too_complex,
};
pub const DEEP_NESTING: Rule = Rule {
    name: "deep-nesting",
    skip_tests: false,
    check: deep_nesting,
};

const MAX_LINES: usize = 80;
const MAX_COMPLEXITY: usize = 15;
const MAX_DEPTH: usize = 4;

/// Every function and lambda, with the offset of its `func` keyword.
fn functions(cx: &Context) -> impl Iterator<Item = (SyntaxNode, usize)> {
    [SyntaxKind::FUNC, SyntaxKind::LAMBDA]
        .into_iter()
        .flat_map(|kind| cx.nodes::<AnyNode>(kind))
        .filter_map(|AnyNode(node)| {
            let keyword = node
                .children_with_tokens()
                .filter_map(gdsyntax::SyntaxElement::into_token)
                .find(|t| t.kind() == SyntaxKind::FUNC_KW)?;
            let offset = keyword.text_range().start().into();
            Some((node, offset))
        })
}

/// Lets `cx.nodes` return untyped nodes.
struct AnyNode(SyntaxNode);

impl AstNode for AnyNode {
    fn cast(node: SyntaxNode) -> Option<Self> {
        Some(Self(node))
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

/// These nodes grouped by function or lambda, so that a lambda counts apart. Read from the index:
/// walking every function again costs far more.
fn by_function(
    cx: &Context,
    kinds: impl IntoIterator<Item = SyntaxKind>,
) -> HashMap<SyntaxNode, Vec<SyntaxNode>> {
    let mut groups: HashMap<_, Vec<_>> = HashMap::new();
    for AnyNode(node) in kinds.into_iter().flat_map(|kind| cx.nodes(kind)) {
        if let Some(function) = enclosing_function(&node) {
            groups.entry(function).or_default().push(node);
        }
    }
    groups
}

/// The statements that open a block.
const BLOCKS: [SyntaxKind; 4] = [
    SyntaxKind::IF_STMT,
    SyntaxKind::FOR_STMT,
    SyntaxKind::WHILE_STMT,
    SyntaxKind::MATCH_STMT,
];

fn too_long(cx: &Context, findings: &mut Vec<Finding>) {
    let source: Vec<&str> = cx.tree.source().lines().collect();
    for (function, offset) in functions(cx) {
        let first = cx.tree.position(offset).line;
        let line_of = |end: TextSize| cx.tree.position(end.into()).line;
        // The node ends at or after its code: if it is short enough, skip the costly `code_range`.
        if line_of(function.text_range().end()) < first + MAX_LINES {
            continue;
        }
        let Some(range) = code_range(&function) else {
            continue;
        };
        let last = line_of(range.end());
        if last < first + MAX_LINES {
            continue;
        }
        let data = table_lines(cx, &function);
        let count = (first..=last)
            .filter(|l| !data.contains(l))
            .filter(|l| {
                source
                    .get(l - 1)
                    .is_some_and(|t| !t.trim().is_empty() && !is_ignore_line(t))
            })
            .count();
        if count > MAX_LINES {
            findings.push(Finding {
                offset,
                message: format!(
                    "function of {count} lines (at most {MAX_LINES}): move parts into named \
                     functions"
                ),
            });
        }
    }
}

/// The inner lines of multiline arrays and dictionaries: data rather than code, unless they hold
/// lambdas.
fn table_lines(cx: &Context, function: &SyntaxNode) -> HashSet<usize> {
    function
        .descendants()
        .filter(|n| matches!(n.kind(), SyntaxKind::ARRAY | SyntaxKind::DICT))
        .filter(|n| !n.descendants().any(|d| d.kind() == SyntaxKind::LAMBDA))
        .filter_map(|n| code_range(&n))
        .flat_map(|r| {
            let opening = cx.tree.position(r.start().into()).line;
            let closing = cx.tree.position(r.end().into()).line;
            opening + 1..closing
        })
        .collect()
}

fn too_complex(cx: &Context, findings: &mut Vec<Finding>) {
    let branches = by_function(cx, BLOCKS.into_iter().chain([SyntaxKind::ELIF_CLAUSE]));
    for (function, offset) in functions(cx) {
        // McCabe as in Ruff C901: `and`, `or` and ternaries do not count.
        let count: usize = 1 + branches
            .get(&function)
            .into_iter()
            .flatten()
            .map(|n| match MatchStmt::cast(n.clone()) {
                Some(m) => m.branches().count().saturating_sub(1),
                None => 1,
            })
            .sum::<usize>();
        if count > MAX_COMPLEXITY {
            findings.push(Finding {
                offset,
                message: format!(
                    "complexity {count} (at most {MAX_COMPLEXITY}): split the function, or replace \
                     branches with a table"
                ),
            });
        }
    }
}

fn deep_nesting(cx: &Context, findings: &mut Vec<Finding>) {
    let blocks = by_function(cx, BLOCKS);
    for (function, offset) in functions(cx) {
        let deepest = blocks
            .get(&function)
            .into_iter()
            .flatten()
            .map(|n| {
                // `ancestors` starts at `n`, so the count includes the block itself.
                let depth = n
                    .ancestors()
                    .take_while(|a| a != &function)
                    .filter(|a| BLOCKS.contains(&a.kind()))
                    .count();
                (depth, start(n))
            })
            .max_by_key(|&(depth, _)| depth);
        if let Some((depth, block)) = deepest
            && depth > MAX_DEPTH
        {
            let line = cx.tree.position(block).line;
            findings.push(Finding {
                offset,
                message: format!(
                    "{depth} nested blocks at line {line} (at most {MAX_DEPTH}): exit early with \
                     `return` or `continue`, or extract a function"
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    fn long(lines: usize) -> String {
        format!("func f():\n\n{}", "\tg()\n\n".repeat(lines - 1))
    }

    #[test]
    fn too_long_reports() {
        assert_eq!(findings(&TOO_LONG, &long(81)), [1]);
        let lambda = format!("var v = func():\n{}", "\tg()\n".repeat(80));
        assert_eq!(findings(&TOO_LONG, &lambda), [1]);
        // A table of lambdas is code.
        let source = format!(
            "func f():\n\treturn [\n{}\t]\n",
            "\t\tfunc(): g(),\n".repeat(80)
        );
        assert_eq!(findings(&TOO_LONG, &source), [1]);
    }

    #[test]
    fn too_long_stays_quiet() {
        assert!(findings(&TOO_LONG, &long(80)).is_empty());
        let table = format!(
            "func f():\n\treturn {{\n{}\t}}\n",
            (0..100)
                .map(|i| format!("\t\t{i}: Color({i}),\n"))
                .collect::<String>()
        );
        assert!(findings(&TOO_LONG, &table).is_empty());
        // Suppressing another finding adds a line, which must not create this one.
        let suppression = "\t# gdrigor: ignore=size-zero (test)\n\tg()\n";
        assert!(findings(&TOO_LONG, &(long(79) + suppression)).is_empty());
    }

    fn ifs(count: usize) -> String {
        format!(
            "func f():\n{}",
            "\tif a and b or c:\n\t\tg()\n".repeat(count)
        )
    }

    fn match_of(branches: usize) -> String {
        let branches: String = (0..branches)
            .map(|i| format!("\t\t{i}:\n\t\t\tg()\n"))
            .collect();
        format!("func f():\n\tmatch x:\n{branches}")
    }

    #[test]
    fn too_complex_reports() {
        assert_eq!(findings(&TOO_COMPLEX, &ifs(15)), [1]);
        assert_eq!(findings(&TOO_COMPLEX, &match_of(17)), [1]);
        let one_too_many =
            |block: &str| format!("func f():\n{}{block}", "\tif a:\n\t\tg()\n".repeat(14));
        for block in [
            "\tfor x in l:\n\t\tg()\n",
            "\twhile a:\n\t\tg()\n",
            "\tmatch a:\n\t\t1:\n\t\t\tg()\n\t\t2:\n\t\t\tg()\n",
        ] {
            assert_eq!(findings(&TOO_COMPLEX, &one_too_many(block)), [1], "{block}");
        }
        let elif = format!(
            "func f():\n\tif a:\n\t\tg()\n{}",
            "\telif b:\n\t\tg()\n".repeat(14)
        );
        assert_eq!(findings(&TOO_COMPLEX, &elif), [1]);
    }

    #[test]
    fn too_complex_stays_quiet() {
        assert!(findings(&TOO_COMPLEX, &ifs(14)).is_empty());
        assert!(findings(&TOO_COMPLEX, &match_of(15)).is_empty());
        // Lambdas count apart.
        let lambda = "\t\t\tif a:\n\t\t\t\tg()\n".repeat(8);
        let source = format!("{}\tg(func():\n{lambda}\t)\n", ifs(8));
        assert!(findings(&TOO_COMPLEX, &source).is_empty());
    }

    fn nested(depth: usize) -> String {
        let body: String = (0..depth)
            .map(|i| format!("{}for x{i} in l:\n", "\t".repeat(i + 1)))
            .collect();
        format!("func f():\n{body}{}g()\n", "\t".repeat(depth + 1))
    }

    #[test]
    fn deep_nesting_reports() {
        assert_eq!(findings(&DEEP_NESTING, &nested(5)), [1]);
        for block in ["if a:", "while a:", "match a:\n\t\t\t\t\t\t_:"] {
            let source = nested(4).replace(
                "\t\t\t\t\tg()",
                &format!("\t\t\t\t\t{block}\n\t\t\t\t\t\t\tg()"),
            );
            assert_eq!(findings(&DEEP_NESTING, &source), [1], "{source}");
        }
    }

    #[test]
    fn deep_nesting_stays_quiet() {
        assert!(findings(&DEEP_NESTING, &nested(4)).is_empty());
        let elif = "func f():\n\tif a:\n\t\tpass\n\telif b:\n\t\tif c:\n\t\t\tif d:\n\t\t\t\tif e:\n\t\t\t\t\tpass\n";
        assert!(findings(&DEEP_NESTING, elif).is_empty());
    }
}

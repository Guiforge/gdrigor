//! Commented-out code rots because nobody reads it again, and git already keeps it.

use gdsyntax::ast::{AssignOp, Assignment, AstNode, CallExpr, Expr, is_code};
use gdsyntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use crate::context::{Context, called_name};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "commented-out-code",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    // Consecutive comment lines are judged as one block, so that an example introduced by a
    // sentence stays quiet.
    let mut block: Vec<(usize, &str)> = Vec::new();
    let mut next_line = 0;
    let mut is_introduced = false;
    for comment in cx.comments {
        let Some(text) = own_line_text(comment) else {
            continue;
        };
        let offset = usize::from(comment.text_range().start());
        let line = cx.tree.position(offset).line;
        let blank = text.trim().is_empty();
        if line != next_line || blank {
            // `# Usage:`, an empty `#` line, then the code.
            is_introduced |= block.last().is_some_and(|(_, t)| introduces(t));
            if !is_introduced {
                judge(&block, findings);
            }
            is_introduced &= line == next_line;
            block.clear();
        }
        if !blank {
            block.push((offset, text));
        }
        next_line = line + 1;
    }
    if !is_introduced {
        judge(&block, findings);
    }
}

/// `Usage:` or `Use it like so:`, and not `else:`, `State.IDLE:` nor `func f(a):`.
fn introduces(text: &str) -> bool {
    let text = text.trim();
    text.starts_with(char::is_uppercase)
        && text.contains(char::is_lowercase)
        && text.ends_with(':')
        && !text.contains(['(', '=', '.'])
}

/// The text of a `#` comment alone on its line, unless it talks to a tool.
fn own_line_text(comment: &SyntaxToken) -> Option<&str> {
    if std::iter::successors(comment.prev_token(), SyntaxToken::prev_token)
        .take_while(|t| !t.text().contains('\n'))
        .any(|t| is_code(&t))
    {
        return None;
    }
    let text = comment.text().strip_prefix('#')?;
    // A `##` doc comment keeps a `#` here, so it never parses as code.
    let for_tool = ["region", "endregion", "!"]
        .iter()
        .any(|p| text.starts_with(p))
        || ["fmt:", "gdrigor:", "gdlint", "noqa"]
            .iter()
            .any(|p| text.trim_start().starts_with(p));
    (!for_tool).then_some(text)
}

fn judge(block: &[(usize, &str)], findings: &mut Vec<Finding>) {
    let Some(&(offset, _)) = block.first() else {
        return;
    };
    let indent = block
        .iter()
        .map(|(_, t)| t.chars().take_while(|&c| c == ' ' || c == '\t').count())
        .min()
        .unwrap_or(0);
    let lines: Vec<&str> = block.iter().filter_map(|(_, t)| t.get(indent..)).collect();
    // All code that `is_unmistakable` accepts has one of these. Prose often has none, and a `##`
    // line never is code: do not parse them.
    let is_prose = |l: &&str| l.starts_with('#') || !l.contains(['(', '=', ':']);
    if lines.iter().all(is_prose) || lines.iter().any(|l| offers_a_choice(l)) {
        return;
    }
    let unit = if lines.iter().any(|l| l.starts_with(' ')) {
        "    "
    } else {
        "\t"
    };
    let in_function: String = std::iter::once("func _f():\n".to_string())
        .chain(lines.iter().map(|l| format!("{unit}{l}\n")))
        .collect();
    // Try the block as class members, then as statements inside a function.
    let is_commented_code = [(lines.join("\n") + "\n", 0), (in_function, 1)]
        .into_iter()
        .any(|(source, wrappers)| {
            let tree = gdsyntax::parse(source);
            !tree.has_errors() && is_unmistakable(tree.root(), wrappers)
        });
    if is_commented_code {
        findings.push(Finding {
            fix: Vec::new(),
            offset,
            message: "commented-out code: delete it, git keeps it".to_string(),
        });
    }
}

/// `Uncomment to trace`, `or`, `Alternative:`: the code is there to be chosen.
fn offers_a_choice(line: &str) -> bool {
    let line = line.trim().to_lowercase();
    ["uncomment", "d\u{e9}commenter", "alternatively"]
        .iter()
        .any(|word| line.contains(word))
        || line.starts_with("alternative")
        || line == "or"
        || line == "or:"
        || line.starts_with("or ")
}

/// A single word is valid `GDScript` too, so require a construct that prose does not have.
/// `wrappers` counts the functions added around the block.
fn is_unmistakable(root: &SyntaxNode, wrappers: usize) -> bool {
    let functions = root
        .descendants()
        .filter(|n| n.kind() == SyntaxKind::FUNC)
        .count();
    functions > wrappers
        || root.descendants().any(|n| match n.kind() {
            // `var comment` may be prose: require a type or a value.
            SyntaxKind::VAR | SyntaxKind::SIGNAL => n.children().next().is_some(),
            // `world = capital`, `x = 1` or `cost = 3 * level` may be notes.
            SyntaxKind::ASSIGNMENT => Assignment::cast(n).is_some_and(|a| {
                a.op() != Some(AssignOp::Assign)
                    || !matches!(a.target(), Some(Expr::Name(_)))
                    || a.value().is_some_and(|v| {
                        v.syntax().descendants().any(|d| {
                            matches!(
                                d.kind(),
                                SyntaxKind::CALL
                                    | SyntaxKind::ATTRIBUTE
                                    | SyntaxKind::SUBSCRIPT
                                    | SyntaxKind::ARRAY
                                    | SyntaxKind::DICT
                            )
                        })
                    })
            }),
            SyntaxKind::CONST
            | SyntaxKind::IF_STMT
            | SyntaxKind::FOR_STMT
            | SyntaxKind::WHILE_STMT
            | SyntaxKind::MATCH_STMT => true,
            SyntaxKind::CALL => has_tight_paren(&n) && !is_constructor(n),
            _ => false,
        })
}

/// `Vector2(x, y)` alone does nothing, so it is a note.
fn is_constructor(call: SyntaxNode) -> bool {
    CallExpr::cast(call).is_some_and(|c| {
        matches!(c.callee(), Some(Expr::Name(_)))
            && called_name(&c).is_some_and(|n| n.starts_with(|l: char| l.is_uppercase()))
    })
}

/// `f(x)` is a call, `capital (Rome)` is prose.
fn has_tight_paren(call: &SyntaxNode) -> bool {
    call.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| t.kind() == SyntaxKind::PARENTHESIS_OPEN)
        .and_then(|t| t.prev_token())
        .is_some_and(|t| t.kind() != SyntaxKind::WHITESPACE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for block in [
            "#var a = 1\n",
            "# a.position = Vector2(1, 2)\n",
            "# g()\n",
            "# if a:\n# \tg()\n",
            "#if a:\n#    g()\n",
            "# func g():\n# \tpass\n",
            "# @export var x: int\n",
            "# await get_tree().process_frame\n",
            "# await world.wait()\n",
        ] {
            assert_eq!(findings(&RULE, block), [1], "{block}");
        }
        let indented = "func f():\n\tpass\n\t#x += 1\n\t#return f(x)\n";
        assert_eq!(findings(&RULE, indented), [3]);
        // A tool comment or an empty `#` line does not hide the code next to it.
        for (source, line) in [
            ("#region Cities\n#var a = 1\n", 2),
            ("# fmt: off\n#var a = 1\n", 2),
            ("# Done.\n#\n# var a = 1\n", 3),
            ("# if a:\n#\n# g()\n", 3),
            ("# match a:\n# \tB.ONE:\n#\n# g()\n", 4),
            ("# Example:\n\n# var a = 1\n", 3),
            ("# pos = Vector2(1, 2)\n", 1),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for block in [
            "# pass\n",
            "# Restart\n",
            "# The capital (Rome) pays double.\n",
            "# capital (see above)\n",
            "# capital (Rome)\n",
            "# - a city\n",
            "# return value\n",
            "# var comment\n",
            "# Example:\n# var a = 1\n",
            "# Usage:\n#\n# var a = 1\n# a.f()\n#\n# a.g()\n",
            "## var a = 1\n",
            "#region Cities\n#endregion\n",
            "# fmt: off\n# fmt: on\n",
            "var b = 1 # a = 2\n",
            "# world = capital\n",
            "# cost = 3 * level\n",
            "# x = 1\n",
            "# f(x) = a * x\n",
            "# noqa(x)\n",
            "# Vector2(x, y)\n",
            // French prose on purpose: comments in other languages must not be reported either.
            "# Commentaire\n",
            "# La fonction (voir plus bas) compte double.\n",
            "# fonction (voir plus haut)\n",
            "# Exemple :\n# var a = 1\n",
        ] {
            assert_eq!(findings(&RULE, block), [], "{block}");
        }
    }

    #[test]
    fn stays_quiet_on_code_offered_as_a_choice() {
        for source in [
            "# Uncomment to trace:\n# print(x)\n",
            "# d\u{e9}commenter pour voir\n# print(x)\n",
            "# print(x)\n# or\n# printerr(x)\n",
            "# Alternative\n# print(x)\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
        assert_eq!(findings(&RULE, "# print(x or y)\n"), [1]);
    }
}

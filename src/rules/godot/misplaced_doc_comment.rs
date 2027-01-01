//! Godot attaches a `##` block only to a declaration on the very next line, otherwise the
//! documentation vanishes without a word (checked with `--doctool` on 4.8).

use gdsyntax::ast::is_code;
use gdsyntax::{SyntaxKind, SyntaxToken};

use crate::context::{Context, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "misplaced-doc-comment",
    skip_tests: false,
    check,
};

// These annotations stand alone: a `##` above them documents nothing.
const STANDALONE_ANNOTATIONS: &[&str] = &[
    "@export_category",
    "@export_group",
    "@export_subgroup",
    "@warning_ignore_start",
    "@warning_ignore_restore",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let lines: Vec<&str> = cx.tree.source().lines().map(str::trim).collect();
    let docs: Vec<(usize, &SyntaxToken)> = cx
        .comments
        .iter()
        .filter(|c| c.kind() == SyntaxKind::DOC_COMMENT)
        .filter_map(|c| {
            let line = cx.tree.position(c.text_range().start().into()).line;
            let row = line.checked_sub(1)?;
            // Godot keeps a trailing `##`, unless it follows an annotation on its own line.
            (lines.get(row)?.starts_with("##") || follows_annotation(c)).then_some((row, c))
        })
        .collect();
    let header = header_end(cx);
    let blocks = docs.chunk_by(|a, b| a.0 + 1 == b.0);
    for (index, block) in blocks.enumerate() {
        let (Some(&(first, comment)), Some(&(last, _))) = (block.first(), block.last()) else {
            continue;
        };
        // The first block of the header documents the script, even when detached.
        let of_script = index == 0 && usize::from(comment.text_range().start()) < header;
        let banner = block.iter().any(|(_, c)| is_banner(c.text()));
        if of_script || banner || is_plain_comment(cx, comment) {
            continue;
        }
        let cause = if is_between_annotation_and_declaration(comment) {
            "it comes after the annotation, move it above"
        } else {
            match lines.get(last + 1) {
                None => "nothing follows it, remove it or write `#`",
                Some(&"") if is_title(lines.get(last + 2)) => {
                    "it reads as a section title, write `#`"
                }
                Some(&"") => "a blank line follows it, attach it to its declaration",
                Some(l) if goes_on(lines.get(last), l) => {
                    "the sentence goes on in a `#` comment, write `##` there"
                }
                Some(l) if l.starts_with('#') => {
                    "a `#` comment follows it, move that comment (or `# fmt: off`) above"
                }
                Some(l)
                    if STANDALONE_ANNOTATIONS
                        .iter()
                        .any(|a| l.split(['(', ' ']).next() == Some(a)) =>
                {
                    "a group annotation follows it, move it below the annotation"
                }
                Some(_) => continue,
            }
        };
        findings.push(Finding {
            fix: Vec::new(),
            offset: comment.text_range().start().into(),
            message: format!("Godot ignores this `##` (line {}): {cause}", first + 1),
        });
    }
}

/// `## The speed of the` then `# ship.`: one sentence.
fn goes_on(doc: Option<&&str>, next: &str) -> bool {
    let cut = doc.is_some_and(|d| !d.ends_with(['.', ':', '!', '?']));
    next.strip_prefix("# ")
        .is_some_and(|rest| cut && rest.starts_with(char::is_lowercase))
}

/// `## vars ######` or `## ---- x ----` decorates the file, it documents nothing. `###` too.
fn is_banner(comment: &str) -> bool {
    let decoration = |text: &str| {
        let mut chars = text.chars();
        chars.next().is_some_and(|first| {
            "#-=*~".contains(first) && chars.take(2).filter(|c| *c == first).count() == 2
        })
    };
    let text = comment.trim_start_matches("##").trim();
    let backwards: String = text.chars().rev().take(3).collect();
    comment.starts_with("###") || decoration(text) || decoration(&backwards)
}

/// After a `##` block and a blank line: another blank line, or the block that documents what follows.
fn is_title(next: Option<&&str>) -> bool {
    next.is_none_or(|l| l.is_empty() || l.starts_with("##"))
}

/// `@export ## d` then `var a`: Godot loses that documentation.
fn follows_annotation(comment: &SyntaxToken) -> bool {
    std::iter::successors(comment.prev_token(), SyntaxToken::prev_token)
        .find(is_code)
        .is_some_and(|t| {
            t.parent_ancestors()
                .any(|a| a.kind() == SyntaxKind::ANNOTATION_NODE)
        })
        && is_between_annotation_and_declaration(comment)
}

/// The offset of the first declaration other than `class_name` and `extends`.
fn header_end(cx: &Context) -> usize {
    cx.tree
        .root()
        .children()
        .find(|n| {
            !matches!(
                n.kind(),
                SyntaxKind::CLASS_NAME | SyntaxKind::EXTENDS | SyntaxKind::ANNOTATION_NODE
            )
        })
        .map_or(usize::MAX, |n| start(&n))
}

/// In a function body or a literal, `##` is an ordinary comment.
fn is_plain_comment(cx: &Context, comment: &SyntaxToken) -> bool {
    let column = |offset: usize| cx.tree.position(offset).column;
    let indent = column(comment.text_range().start().into());
    comment.parent_ancestors().any(|a| match a.kind() {
        SyntaxKind::DICT | SyntaxKind::ARRAY | SyntaxKind::ARG_LIST => true,
        // The tree also puts in a function the comments that follow it.
        SyntaxKind::FUNC | SyntaxKind::LAMBDA | SyntaxKind::PROPERTY => indent > column(start(&a)),
        _ => false,
    })
}

fn is_between_annotation_and_declaration(comment: &SyntaxToken) -> bool {
    let Some(parent) = comment.parent() else {
        return false;
    };
    matches!(
        parent.kind(),
        SyntaxKind::VAR | SyntaxKind::FUNC | SyntaxKind::CONST | SyntaxKind::SIGNAL
    ) && parent.children().any(|n| {
        n.kind() == SyntaxKind::ANNOTATION_NODE
            && n.text_range().end() <= comment.text_range().start()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    const HEADER: &str = "extends Node\nconst Z := 1\n";

    #[test]
    fn reports() {
        for (rest, line) in [
            ("## d\n\nconst A := 1\n", 3),
            ("## d\n# fmt: off\nconst A := 1\n# fmt: on\n", 3),
            ("## d\n# note\nfunc f():\n\tpass\n", 3),
            ("## d\n@export_group(\"g\")\nvar a := 1\n", 3),
            ("@export\n## d\nvar a := 1\n", 4),
            ("@export_range(0, 1) ## d\nvar a := 1\n", 3),
            ("@export ## d\nvar a := 1\n", 3),
            ("func f():\n\tpass\n## d\n\nfunc g():\n\tpass\n", 5),
            ("enum E {\n\t## d\n\t# x\n\tONE,\n}\n", 4),
            ("class I:\n\t## d\n\n\tvar a := 1\n", 4),
            ("var a := 1\n## d\n", 4),
        ] {
            let source = format!("{HEADER}{rest}");
            assert_eq!(findings(&RULE, &source), [line], "{source}");
        }
        // The second header block no longer documents the script.
        assert_eq!(findings(&RULE, "## s\n\n## d\n\nextends Node\n"), [3]);
    }

    #[test]
    fn a_section_title_is_not_lost_documentation() {
        for (rest, title) in [
            ("## d\n\n\nconst A := 1\n", true),
            ("## d\n\n## e\nconst A := 1\n", true),
            ("## d\n\nconst A := 1\n", false),
        ] {
            let message = &messages(&RULE, &format!("{HEADER}{rest}"))[0];
            assert_eq!(message.contains("write `#`"), title, "{message}");
            assert_eq!(message.contains("attach"), !title, "{message}");
        }
    }

    #[test]
    fn stays_quiet() {
        for rest in [
            "## d\nconst A := 1\n",
            "# fmt: off\n## d\nconst A := 1\n# fmt: on\n",
            "## d\n@onready\n\nvar a := 1\n",
            "## d\n@export\n# note\nvar a := 1\n",
            "const A := 1 ## d\n# x\n",
            "@export var a := 1 ## d\n",
            "var a := 1:\n\tget:\n\t\t## d\n\n\t\treturn a\n",
            "# gdrigor: ignore=misplaced-doc-comment (x)\n## d\n\nconst A := 1\n",
            "### Banner\n\nconst A := 1\n",
            "func f():\n\t## d\n\n\tpass\n",
            "const T := [\n\t## d\n\n\t1,\n]\n",
            // After a function, the tree puts the `##` in its body.
            "func f():\n\tpass\n\n## d\nfunc g():\n\tpass\n",
            "class I:\n\tfunc f():\n\t\tpass\n\t## d\n\tvar a := 1\n",
        ] {
            let source = format!("{HEADER}{rest}");
            assert_eq!(findings(&RULE, &source), [], "{source}");
        }
        for source in [
            "extends Node\n\n## script\n\nconst A := 1\n",
            "## script\n# note\nextends Node\n",
            "extends Node\n## script\n# fmt: off\nconst A := 1\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
    #[test]
    fn stays_quiet_on_banners() {
        for banner in ["## vars ######", "## ---- x ----", "## ==== x", "## x ~~~"] {
            let source = format!("{HEADER}{banner}\n\nconst A := 1\n");
            assert_eq!(findings(&RULE, &source), [], "{banner}");
        }
        // Two characters are not a banner.
        let source = format!("{HEADER}## see --fix\n\nconst A := 1\n");
        assert_eq!(findings(&RULE, &source), [3]);
    }

    #[test]
    fn advises_to_go_on_with_two_hashes() {
        let cut = "extends Node\n\nvar a\n## The speed of the\n# ship, in knots.\nvar speed := 1\n";
        let found = messages(&RULE, cut);
        assert!(found[0].contains("write `##` there"), "{found:?}");
        let other = "extends Node\n\nvar a\n## The speed.\n# TODO: tune\nvar speed := 1\n";
        let found = messages(&RULE, other);
        assert!(found[0].contains("move that comment"), "{found:?}");
    }
}

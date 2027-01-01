//! The content of a syntax tree, sorted in a single walk that everything else relies on.

use std::collections::HashMap;

use gdsyntax::rowan::NodeOrToken;
use gdsyntax::{SyntaxKind, SyntaxNode, SyntaxToken, SyntaxTree};

pub struct Index<'a> {
    /// By kind number: hashing every node would cost more.
    pub nodes: Vec<Vec<SyntaxNode>>,
    /// In source order.
    pub comments: Vec<SyntaxToken>,
    /// The offsets where each identifier is written, in no order.
    pub names: HashMap<&'a str, Vec<usize>>,
    /// How many times each word is written inside a string.
    pub words: HashMap<&'a str, usize>,
    /// The tree gives the file back byte for byte.
    pub faithful: bool,
}

impl<'a> Index<'a> {
    pub fn new(tree: &'a SyntaxTree) -> Self {
        let source = tree.source();
        let mut index = Self {
            nodes: Vec::new(),
            comments: Vec::new(),
            names: HashMap::new(),
            words: HashMap::new(),
            faithful: usize::from(tree.root().text_range().end()) == source.len(),
        };
        for node in tree.root().descendants() {
            let mut offset = usize::from(node.text_range().start());
            let mut has_comment = false;
            // Tokens are read from the green tree: each `SyntaxToken` would be an allocation.
            for child in node.green().children() {
                let start = offset;
                offset += usize::from(child.text_len());
                let NodeOrToken::Token(token) = child else {
                    continue;
                };
                let text = source.get(start..offset).unwrap_or_default();
                index.faithful &= text == token.text();
                match SyntaxKind::from_raw(token.kind().0) {
                    // The keywords and constants that Godot also accepts as a name: `var when := 1`.
                    Some(
                        SyntaxKind::IDENTIFIER
                        | SyntaxKind::MATCH_KW
                        | SyntaxKind::WHEN_KW
                        | SyntaxKind::CONST_PI
                        | SyntaxKind::CONST_TAU
                        | SyntaxKind::CONST_INF
                        | SyntaxKind::CONST_NAN,
                    ) => {
                        index.names.entry(text).or_default().push(start);
                    }
                    Some(SyntaxKind::STRING | SyntaxKind::STRING_NAME | SyntaxKind::NODE_PATH) => {
                        for word in words(text) {
                            *index.words.entry(word).or_default() += 1;
                        }
                    }
                    Some(SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT) => has_comment = true,
                    _ => {}
                }
            }
            if has_comment {
                index.comments.extend(
                    node.children_with_tokens()
                        .filter_map(NodeOrToken::into_token)
                        .filter(|t| {
                            matches!(t.kind(), SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT)
                        }),
                );
            }
            let kind = node.kind() as usize;
            if kind >= index.nodes.len() {
                index.nodes.resize_with(kind + 1, Vec::new);
            }
            if let Some(same_kind) = index.nodes.get_mut(kind) {
                same_kind.push(node);
            }
        }
        // A node comes before its children, and so do the comments written after them.
        index
            .comments
            .sort_unstable_by_key(|c| c.text_range().start());
        index
    }
}

/// The words that look like a name. The `n` of `\n` is not part of one.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut escaped = false;
    text.split(move |c: char| {
        let separator = escaped || !(c.is_alphanumeric() || c == '_');
        escaped = c == '\\' && !escaped;
        separator
    })
    .filter(|word| word.starts_with(|c: char| c.is_alphabetic() || c == '_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_string() {
        let found: Vec<_> = words("\"%s_a\\nsee /root/Ünit 3x\\\\end\"").collect();
        assert_eq!(found, ["s_a", "see", "root", "Ünit", "end"]);
    }

    #[test]
    fn names_words_and_comments() {
        let tree = gdsyntax::parse(
            "# one\nfunc f(): # two\n\ta.f(\"f g\", &\"g\")\n\t# three\n\n# four\n",
        );
        let index = Index::new(&tree);
        assert!(index.faithful);
        assert_eq!(index.names["f"].len(), 2);
        assert_eq!((index.words["f"], index.words["g"]), (1, 2));
        let comments: Vec<_> = index.comments.iter().map(SyntaxToken::text).collect();
        assert_eq!(comments, ["# one", "# two", "# three", "# four"]);
    }
}

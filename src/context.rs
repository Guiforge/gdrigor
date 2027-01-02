//! What a rule receives for a file, and the helpers rules share.

use gdsyntax::ast::{self, AssignOp, Assignment, AstNode, BinaryOp, CallExpr, Expr};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, SyntaxTree};

use crate::index::Index;
use crate::project::{Declaration, Project};

/// The methods of `Object` that a project is likely to name.
pub const OBJECT_METHODS: &[&str] = &[
    "add_user_signal",
    "call",
    "call_deferred",
    "callv",
    "connect",
    "disconnect",
    "emit_signal",
    "free",
    "get",
    "get_class",
    "get_meta",
    "get_script",
    "has_meta",
    "has_method",
    "has_signal",
    "is_class",
    "is_connected",
    "notification",
    "remove_meta",
    "set",
    "set_deferred",
    "set_meta",
    "set_script",
    "to_string",
    "tr",
];

pub struct Context<'a> {
    pub tree: &'a SyntaxTree,
    /// Relative to the project folder, with `/` on every system.
    pub file: &'a str,
    pub project: &'a Project,
    /// In source order, `##` included.
    pub comments: &'a [SyntaxToken],
    index: &'a Index<'a>,
}

impl<'a> Context<'a> {
    pub fn new(
        tree: &'a SyntaxTree,
        index: &'a Index<'a>,
        file: &'a str,
        project: &'a Project,
    ) -> Self {
        Context {
            tree,
            file,
            project,
            comments: &index.comments,
            index,
        }
    }

    /// The nodes of a kind, in source order.
    pub fn nodes<N: AstNode>(&self, kind: SyntaxKind) -> impl Iterator<Item = N> {
        nodes(self.index, kind)
    }

    /// The code of this file uses the name, strings and comments aside.
    pub fn writes(&self, name: &str) -> bool {
        self.index.names.contains_key(name)
    }

    /// Where the name is written in the code of this file.
    pub fn written_offsets(&self, name: &str) -> &[usize] {
        self.index.names.get(name).map_or(&[], Vec::as_slice)
    }

    /// The `NAME_REF` whose identifier starts here.
    pub fn name_ref_at(&self, offset: usize) -> Option<SyntaxNode> {
        let at = u32::try_from(offset).ok()?;
        let token = self.tree.root().token_at_offset(at.into()).right_biased()?;
        token.parent().filter(|p| p.kind() == SyntaxKind::NAME_REF)
    }

    /// The calls `name(...)` and `x.name(...)` to one of these names, in source order. Almost free
    /// when the file writes none of them: prefer it to `nodes(SyntaxKind::CALL)`.
    pub fn calls(&self, names: &[&str]) -> impl Iterator<Item = CallExpr> {
        names
            .iter()
            .any(|name| self.writes(name))
            .then(|| self.nodes::<CallExpr>(SyntaxKind::CALL))
            .into_iter()
            .flatten()
            .filter(|call| is_call_to(call, names))
    }

    /// What this file declares, in source order.
    pub fn declarations(&self) -> &'a [Declaration] {
        self.project
            .script(self.file)
            .map_or(&[], |script| &script.declarations)
    }

    /// See `Settings::is_test`.
    pub fn is_test(&self) -> bool {
        self.project.settings.is_test(self.file)
    }

    /// The function or signal at this offset is under `@warning_ignore("...")`, or after
    /// `@warning_ignore_start("...")`, for this warning of Godot.
    pub fn is_warning_ignored(&self, warning: &str, offset: usize) -> bool {
        let mut ignored = false;
        for a in self.nodes::<ast::Annotation>(SyntaxKind::ANNOTATION_NODE) {
            if start(a.syntax()) > offset || !code(a.syntax()).contains(warning) {
                continue;
            }
            let name = a.name();
            match name.as_ref().map(|n| n.text().trim_start_matches('@')) {
                Some("warning_ignore_start") => ignored = true,
                Some("warning_ignore_restore") => ignored = false,
                _ => {
                    let on = a.syntax().parent().filter(|p| {
                        matches!(p.kind(), SyntaxKind::FUNC | SyntaxKind::SIGNAL)
                            && usize::from(p.text_range().end()) > offset
                    });
                    if on.is_some() {
                        return true;
                    }
                }
            }
        }
        ignored
    }

    /// Where to report a problem with the whole file: an ignore comment always fits above.
    pub fn file_start(&self) -> usize {
        start(self.tree.root())
    }
}

/// See `Context::nodes`.
pub fn nodes<N: AstNode>(index: &Index, kind: SyntaxKind) -> impl Iterator<Item = N> {
    index
        .nodes
        .get(kind as usize)
        .into_iter()
        .flatten()
        .filter_map(|node| N::cast(node.clone()))
}

pub fn strip_parens(mut e: Expr) -> Expr {
    while let Expr::Paren(p) = &e {
        let Some(inner) = p.inner() else { break };
        e = inner;
    }
    e
}

/// The value of a literal, parentheses aside.
pub fn literal(e: Expr) -> Option<LiteralValue> {
    match strip_parens(e) {
        Expr::Literal(l) => l.value(),
        _ => None,
    }
}

/// The text of `"text"` or `&"text"`.
pub fn string_value(e: Expr) -> Option<String> {
    match literal(e)? {
        LiteralValue::String(s) | LiteralValue::StringName(s) => Some(s),
        _ => None,
    }
}

/// The text of a literal, or of a constant at the top of a script: `PATH` or `Paths.SAVE`.
pub fn constant_string(cx: &Context, e: Expr) -> Option<String> {
    let e = strip_parens(e);
    let name = match &e {
        Expr::Name(n) => n.name()?,
        Expr::Attribute(a) => a.name()?,
        _ => return string_value(e),
    };
    let is_here = matches!(e, Expr::Name(_));
    let mut scripts = cx
        .project
        .declarations_of(name.text())
        .map(|(script, _)| script)
        .filter(|script| !is_here || script.path == cx.file);
    let script = scripts.next()?;
    // Nothing says which of two namesakes this is.
    if scripts.next().is_some() {
        return None;
    }
    let (_, value) = script.constants.iter().find(|(n, _)| n == name.text())?;
    string_content(value).map(str::to_string)
}

pub fn bool_value(e: Expr) -> Option<bool> {
    match literal(e)? {
        LiteralValue::Bool(b) => Some(b),
        _ => None,
    }
}

/// The code tokens joined by one space, so that layout does not matter when comparing.
pub fn code(node: &SyntaxNode) -> String {
    let mut code = String::new();
    for token in ast::code_tokens(node) {
        if !code.is_empty() {
            code.push(' ');
        }
        code.push_str(token.text());
    }
    code
}

/// `code(a) == code(b)`, without building either text.
pub fn same_code(a: &SyntaxNode, b: &SyntaxNode) -> bool {
    let (mut a, mut b) = (ast::code_tokens(a), ast::code_tokens(b));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x.text() == y.text() => {}
            _ => return false,
        }
    }
}

/// The `f` of `f(...)` or `x.f(...)`.
pub fn called_name(call: &CallExpr) -> Option<String> {
    called_token(call).map(|t| t.text().to_string())
}

/// The call is `name(...)` or `x.name(...)`, with one of these names.
pub fn is_call_to(call: &CallExpr, names: &[&str]) -> bool {
    called_token(call).is_some_and(|t| names.contains(&t.text()))
}

fn called_token(call: &CallExpr) -> Option<SyntaxToken> {
    match call.callee()? {
        Expr::Name(n) => n.name(),
        Expr::Attribute(a) => a.name(),
        _ => None,
    }
}

/// The `x` of `x.f(...)`.
pub fn receiver(call: &CallExpr) -> Option<Expr> {
    match call.callee()? {
        Expr::Attribute(a) => a.base(),
        _ => None,
    }
}

pub fn receiver_code(call: &CallExpr) -> Option<String> {
    receiver(call).map(|r| code(r.syntax()))
}

/// The call that has this node as a direct argument.
pub fn call_with_argument(node: &SyntaxNode) -> Option<CallExpr> {
    let list = node.parent()?;
    (list.kind() == SyntaxKind::ARG_LIST).then_some(())?;
    CallExpr::cast(list.parent()?)
}

/// The `code` of a member, where `self.x` and `x` are the same.
pub fn strip_self(code: &str) -> &str {
    code.strip_prefix("self . ").unwrap_or(code)
}

pub fn is_name(e: &Expr, name: &str) -> bool {
    matches!(e, Expr::Name(n) if n.name().is_some_and(|token| token.text() == name))
}

/// The target of a plain `=` is written, not read. `x += 1` reads `x`.
pub fn is_only_written(node: &SyntaxNode) -> bool {
    node.parent().and_then(Assignment::cast).is_some_and(|a| {
        a.op() == Some(AssignOp::Assign) && a.target().is_some_and(|target| target.syntax() == node)
    })
}

/// In the value of a `:=`: Godot infers a type there, and does not infer it from every way of
/// writing the same value.
pub fn is_inferred(node: &SyntaxNode) -> bool {
    use SyntaxKind::{COLON, CONST, EQUAL, PARAM, VAR};
    node.ancestors()
        .filter(|a| matches!(a.kind(), VAR | CONST | PARAM))
        .any(|declaration| {
            let mut kinds = declaration
                .children_with_tokens()
                .map(|e| e.kind())
                .filter(|kind| !kind.is_trivia());
            let mut previous = None;
            kinds.any(|kind| previous.replace(kind) == Some(COLON) && kind == EQUAL)
        })
}

/// The closest function or lambda, `None` for a class member.
pub fn enclosing_function(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.ancestors()
        .find(|a| matches!(a.kind(), SyntaxKind::FUNC | SyntaxKind::LAMBDA))
}

/// The `VAR`, `CONST`, `PARAM`, `FOR_STMT` or `MATCH_BRANCH` that declares what `name` reads at
/// `node`. `of_self`: `self.name`. A member of a parent class is not looked up.
pub fn declaration_of(node: &SyntaxNode, name: &str, of_self: bool) -> Option<SyntaxNode> {
    let offset = start(node);
    let is_name = |t: Option<SyntaxToken>| t.is_some_and(|t| t.text() == name);
    for around in node.ancestors().skip(1) {
        let kind = around.kind();
        let is_class = matches!(kind, SyntaxKind::SOURCE_FILE | SyntaxKind::CLASS_BODY);
        if !is_class && of_self {
            continue;
        }
        match kind {
            // A local is visible after its declaration, a member everywhere in its class.
            SyntaxKind::SUITE | SyntaxKind::SOURCE_FILE | SyntaxKind::CLASS_BODY => {
                for child in around.children() {
                    if !is_class && start(&child) >= offset {
                        break;
                    }
                    if ast::Var::cast(child.clone()).is_some_and(|v| is_name(v.name()))
                        || ast::Const::cast(child.clone()).is_some_and(|c| is_name(c.name()))
                    {
                        return Some(child);
                    }
                }
                if is_class {
                    return None;
                }
            }
            SyntaxKind::FOR_STMT => {
                if ast::ForStmt::cast(around.clone()).is_some_and(|f| is_name(f.variable())) {
                    return Some(around);
                }
            }
            SyntaxKind::MATCH_BRANCH => {
                let binds = around
                    .descendants()
                    .any(|n| ast::BindPattern::cast(n).is_some_and(|b| is_name(b.name())));
                if binds {
                    return Some(around);
                }
            }
            SyntaxKind::FUNC | SyntaxKind::LAMBDA | SyntaxKind::SETTER => {
                let param = around
                    .children()
                    .filter(|c| c.kind() == SyntaxKind::PARAM_LIST)
                    .flat_map(|list| list.children())
                    .find(|p| ast::Param::cast(p.clone()).is_some_and(|p| is_name(p.name())));
                if param.is_some() {
                    return param;
                }
            }
            _ => {}
        }
    }
    None
}

/// The written type of a `VAR`, a `PARAM` or the variable of a `FOR_STMT`.
pub fn declared_type(declaration: &SyntaxNode) -> Option<ast::Type> {
    let node = declaration.clone();
    match node.kind() {
        SyntaxKind::VAR => ast::Var::cast(node)?.declared_type(),
        SyntaxKind::PARAM => ast::Param::cast(node)?.declared_type(),
        SyntaxKind::FOR_STMT => ast::ForStmt::cast(node)?.declared_type(),
        _ => None,
    }
}

/// The function around the node. Lambdas do not count: they see the locals of that function.
pub fn enclosing_named_function(node: &SyntaxNode) -> Option<ast::Func> {
    node.ancestors().find_map(ast::Func::cast)
}

/// The function declares this name as a parameter, a variable or a loop variable.
pub fn is_local(function: &SyntaxNode, name: &str) -> bool {
    function.descendants().any(|n| {
        let declared = match n.kind() {
            SyntaxKind::VAR => ast::Var::cast(n).and_then(|v| v.name()),
            SyntaxKind::PARAM => ast::Param::cast(n).and_then(|p| p.name()),
            SyntaxKind::FOR_STMT => ast::ForStmt::cast(n).and_then(|f| f.variable()),
            _ => None,
        };
        declared.is_some_and(|t| t.text() == name)
    })
}

/// `x == "name"`, `x in ["name"]`, `d.has("name")` or a `match` branch. Elsewhere the same word
/// may mean something else.
pub fn is_compared(literal: &SyntaxNode) -> bool {
    let mut node = literal.clone();
    let is_comparison = |n: Option<SyntaxNode>| {
        let op = n.and_then(ast::BinaryExpr::cast).and_then(|b| b.op());
        op.is_some_and(|op| {
            matches!(
                op,
                BinaryOp::Equal | BinaryOp::NotEqual | BinaryOp::In | BinaryOp::NotIn
            )
        })
    };
    while let Some(parent) = node.parent() {
        match parent.kind() {
            SyntaxKind::PAREN_EXPR | SyntaxKind::TERNARY_EXPR => node = parent,
            SyntaxKind::BINARY_EXPR => return is_comparison(Some(parent)),
            SyntaxKind::ARRAY => return is_comparison(parent.parent()),
            // An array pattern such as `["name", 0]` is a composite key.
            SyntaxKind::EXPR_PATTERN => {
                return parent
                    .parent()
                    .is_some_and(|p| p.kind() != SyntaxKind::ARRAY_PATTERN);
            }
            SyntaxKind::ARG_LIST => {
                let call = parent.parent().and_then(CallExpr::cast);
                return call.is_some_and(|c| is_call_to(&c, &["has"]));
            }
            _ => return false,
        }
    }
    false
}

/// Evaluating this code twice can give two answers: a random draw, `f.get_8()`, a signal.
pub fn may_change(node: &SyntaxNode) -> bool {
    node.descendants()
        .any(|n| matches!(n.kind(), SyntaxKind::CALL | SyntaxKind::AWAIT_EXPR))
}

/// Where to report a function: on its `func` line, below the annotations, an ignore comment fits.
pub fn func_offset(function: &SyntaxNode) -> usize {
    function
        .children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| t.kind() == SyntaxKind::FUNC_KW)
        .map_or_else(|| start(function), |t| t.text_range().start().into())
}

/// The offset of the first code token: the node itself may start with blanks.
pub fn start(node: &SyntaxNode) -> usize {
    // Not `ast::code_range`, which reads the whole node to find its end.
    ast::code_tokens(node)
        .next()
        .map_or_else(|| node.text_range(), |token| token.text_range())
        .start()
        .into()
}

/// The type without its arguments: `Dictionary` for `Dictionary[String, int]`.
pub fn type_name(t: &ast::Type) -> String {
    t.names()
        .map(|n| n.text().to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// The text of a string constant as `Script::constants` holds it, whatever its quotes.
pub fn string_content(code: &str) -> Option<&str> {
    ['"', '\''].iter().find_map(|quote| {
        code.strip_prefix(*quote)
            .and_then(|rest| rest.strip_suffix(*quote))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        let tree = gdsyntax::parse("# d\nfunc f():\n\t((a.b(1,  # c\n\t\t2)))\n\tc()\n");
        let index = Index::new(&tree);
        let project = crate::testing::project(&[]);
        let cx = Context::new(&tree, &index, "a.gd", &project);
        let call: CallExpr = cx.nodes(SyntaxKind::CALL).next().unwrap();
        assert!(is_call_to(&call, &["z", "b"]) && !is_call_to(&call, &["a"]));
        assert_eq!(called_name(&call).as_deref(), Some("b"));
        assert_eq!(code(call.syntax()), "a . b ( 1 , 2 )");
        assert!(same_code(call.syntax(), call.syntax()));
        let other: CallExpr = cx.nodes(SyntaxKind::CALL).nth(1).unwrap();
        assert!(!same_code(call.syntax(), other.syntax()));
        assert_eq!(cx.comments.len(), 2);
        let paren = cx.nodes(SyntaxKind::PAREN_EXPR).next().unwrap();
        let inner = strip_parens(Expr::Paren(paren));
        assert_eq!(start(inner.syntax()), start(call.syntax()));
        assert_eq!(cx.file_start(), 4);
        assert!(cx.writes("a") && !cx.writes("d"));
        let calls = |names: &[&str]| cx.calls(names).count();
        assert_eq!(
            [calls(&["b", "c"]), calls(&["a"]), calls(&["z"])],
            [2, 0, 0]
        );
        assert!(cx.declarations().is_empty());
    }
}

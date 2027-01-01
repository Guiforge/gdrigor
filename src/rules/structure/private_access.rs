//! A `_name` member is only read or called from its own class, or from the file that declares it.

use gdsyntax::ast::{
    AstNode, AttributeExpr, BinaryExpr, BinaryOp, CallExpr, Class, ClassName, ElifClause, Expr,
    ForStmt, IfStmt, LambdaExpr, ParamList, Type, Var,
};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, OBJECT_METHODS, same_code, strip_parens};
use crate::project::Kind;
use crate::rules::unused::VIRTUAL_METHODS;
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "private-access",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let file = cx.nodes::<ClassName>(SyntaxKind::CLASS_NAME).next();
    let file = file
        .and_then(|c| c.name())
        .map(|token| token.text().to_string());
    let declared = cx.declarations().iter().filter(|d| d.kind == Kind::Class);
    let in_file: Vec<String> = declared.map(|d| d.name.clone()).collect();
    for access in cx.nodes::<AttributeExpr>(SyntaxKind::ATTRIBUTE) {
        let (Some(name), Some(base)) = (access.name(), access.base()) else {
            continue;
        };
        if !name.text().starts_with('_') || matches!(base, Expr::SelfExpr(_)) {
            continue;
        }
        if hides_a_method_of_object(cx, &access) {
            continue;
        }
        // `super` parses as an ordinary name.
        let base = strip_parens(base);
        if name_text(&base).as_deref() == Some("super") {
            continue;
        }
        let classes: Vec<String> = access
            .syntax()
            .ancestors()
            .filter_map(Class::cast)
            .filter_map(|c| c.name())
            .map(|token| token.text().to_string())
            .chain(file.clone())
            .collect();
        if is_own_class(cx, &base, access.syntax(), &classes, &in_file) {
            continue;
        }
        findings.push(Finding {
            fix: Vec::new(),
            offset: name.text_range().start().into(),
            message: format!(
                "`{}` is private to its class: go through a public method, or drop the `_`",
                name.text()
            ),
        });
    }
}

/// `U._connect(a, b)`, a static function: the `_` only avoids the name of `Object.connect`.
fn hides_a_method_of_object(cx: &Context, access: &AttributeExpr) -> bool {
    let node = access.syntax();
    let is_called = node
        .parent()
        .and_then(CallExpr::cast)
        .is_some_and(|c| c.callee().is_some_and(|f| f.syntax() == node));
    access.name().is_some_and(|n| {
        // `_get` and `_set` are virtual methods: calling them from outside is the fault.
        is_called
            && !VIRTUAL_METHODS.lines().any(|v| v == n.text())
            && n.text()
                .strip_prefix('_')
                .is_some_and(|name| OBJECT_METHODS.contains(&name))
            && is_static_only(cx, n.text())
    })
}

/// The project declares this function as `static` only: a utility, not the state of an object.
fn is_static_only(cx: &Context, name: &str) -> bool {
    let mut declared = cx
        .project
        .declarations_of(name)
        .filter(|(_, d)| d.kind == Kind::Function)
        .peekable();
    declared.peek().is_some() && declared.all(|(script, _)| script.statics.contains(name))
}

fn name_text(e: &Expr) -> Option<String> {
    let Expr::Name(n) = e else { return None };
    n.name().map(|token| token.text().to_string())
}

/// Is `base` one of the classes of this file, or a value the code says has one of these types?
/// `classes`: those around `from`, the closest first.
fn is_own_class(
    cx: &Context,
    base: &Expr,
    from: &SyntaxNode,
    classes: &[String],
    in_file: &[String],
) -> bool {
    type_of(cx, base, from, classes).is_some_and(|t| in_file.contains(&t))
        || from.ancestors().any(|a| is_tested(&a, base, in_file))
}

/// The type the code shows for a value used at `from`.
fn type_of(cx: &Context, e: &Expr, from: &SyntaxNode, classes: &[String]) -> Option<String> {
    let of = |e: Option<Expr>| type_of(cx, &strip_parens(e?), from, classes);
    match e {
        // Without a declaration, the name is the class itself.
        Expr::Name(_) => {
            let name = name_text(e)?;
            declaration(cx, &name, from, classes).unwrap_or(Some(name))
        }
        Expr::SelfExpr(_) => classes.first().cloned(),
        Expr::Attribute(a) => {
            let (owner, name) = (of(a.base())?, a.name()?);
            let field = cx.declarations().iter().find(|d| {
                // Only the class of the file, the last one, has no parent.
                d.name == name.text() && d.parent.as_ref().or(classes.last()) == Some(&owner)
            });
            field?.declared_type.clone()
        }
        Expr::Subscript(s) => element(of(s.base())),
        _ => written_type(e),
    }
}

/// `Inventory` for `Array[Inventory]`.
fn element(list: Option<String>) -> Option<String> {
    let list = list?;
    let element = list.strip_prefix("Array[")?.strip_suffix(']')?;
    Some(element.to_string())
}

/// `node` only runs when `base` has one of `classes`: the body of `if base is Inventory:`, or what
/// follows `base is Inventory and`.
fn is_tested(node: &SyntaxNode, base: &Expr, classes: &[String]) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let condition = match (parent.kind(), node.kind()) {
        (SyntaxKind::IF_STMT, SyntaxKind::SUITE) => {
            IfStmt::cast(parent).and_then(|i| i.condition())
        }
        (SyntaxKind::ELIF_CLAUSE, SyntaxKind::SUITE) => {
            ElifClause::cast(parent).and_then(|e| e.condition())
        }
        (SyntaxKind::BINARY_EXPR, _) => BinaryExpr::cast(parent)
            .filter(|b| b.op() == Some(BinaryOp::And))
            .and_then(|b| b.lhs())
            .filter(|left| left.syntax() != node),
        _ => None,
    };
    condition.is_some_and(|c| proves(c, base, classes))
}

fn proves(condition: Expr, base: &Expr, classes: &[String]) -> bool {
    match strip_parens(condition) {
        Expr::Binary(b) if b.op() == Some(BinaryOp::And) => [b.lhs(), b.rhs()]
            .into_iter()
            .flatten()
            .any(|side| proves(side, base, classes)),
        Expr::TypeTest(t) => {
            !t.is_negated()
                && t.operand()
                    .is_some_and(|o| same_code(o.syntax(), base.syntax()))
                && t.tested_type()
                    .is_some_and(|t| classes.contains(&type_text(&t)))
        }
        _ => false,
    }
}

/// The type spelled out by a value: `X.new()` or `v as X`.
fn written_type(e: &Expr) -> Option<String> {
    match e {
        Expr::Cast(c) => c.target_type().map(|t| type_text(&t)),
        Expr::Call(call) => constructed(call),
        _ => None,
    }
}

fn constructed(call: &CallExpr) -> Option<String> {
    let Expr::Attribute(method) = call.callee()? else {
        return None;
    };
    if method.name()?.text() != "new" {
        return None;
    }
    name_text(&method.base()?)
}

fn type_text(t: &Type) -> String {
    t.text().trim().to_string()
}

/// The closest declaration of `name`: `Some` if found, holding its type if it has one.
#[expect(
    clippy::option_option,
    reason = "found without a type and not found are two answers"
)]
fn declaration(
    cx: &Context,
    name: &str,
    from: &SyntaxNode,
    classes: &[String],
) -> Option<Option<String>> {
    for ancestor in from.ancestors() {
        let params: Option<ParamList> = match ancestor.kind() {
            SyntaxKind::FUNC => ancestor.children().find_map(ParamList::cast),
            SyntaxKind::LAMBDA => LambdaExpr::cast(ancestor.clone()).and_then(|l| l.params()),
            _ => None,
        };
        let param = params.and_then(|p| {
            p.params()
                .find(|p| p.name().is_some_and(|token| token.text() == name))
        });
        if let Some(param) = param {
            return Some(param.declared_type().map(|t| type_text(&t)));
        }
        if let Some(for_loop) = ForStmt::cast(ancestor.clone())
            && for_loop
                .variable()
                .is_some_and(|token| token.text() == name)
        {
            let declared = for_loop.declared_type().map(|t| type_text(&t));
            // The list is read before the variable exists.
            let item = || {
                let outside = for_loop.syntax().parent()?;
                element(type_of(cx, &for_loop.iterable()?, &outside, classes))
            };
            return Some(declared.or_else(item));
        }
        let variable = ancestor
            .children()
            .filter_map(Var::cast)
            .find(|v| v.name().is_some_and(|token| token.text() == name));
        if let Some(v) = variable {
            let declared = v.declared_type().map(|t| type_text(&t));
            return Some(declared.or_else(|| v.initializer().and_then(|e| written_type(&e))));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        let source = "class_name Me\n\nfunc f(a, t: Other):\n\ta._x()\n\ta.b._y = 1\n\ta._z.w()\n\tt._v()\n\tself.b._u()\n\tOther.new()._t()\n";
        assert_eq!(findings(&RULE, source), [4, 5, 6, 7, 8, 9]);
        // The closest declaration wins over a class member of the same name.
        let source = "class_name Me\n\nvar a: Me\n\nfunc f(a: Other):\n\ta._x()\n";
        assert_eq!(findings(&RULE, source), [6]);
    }

    #[test]
    fn stays_quiet_in_tests() {
        let source = "func f(a):\n\ta._x()\n";
        assert_eq!(project_findings(&RULE, &[("test_a.gd", source)]), []);
    }

    #[test]
    fn stays_quiet_when_the_code_shows_the_class() {
        for body in [
            "if other is Me:\n\t\tother._x = 1",
            "if c:\n\t\tpass\n\telif c and (other is Me):\n\t\tother._x = 1",
            "return other is Me and c and other._x",
            "next.next._x = 1",
            "self.next._x = 1",
            "for o in l:\n\t\to._x = 1",
            "for l in l:\n\t\tl._x = 1",
            "l[0].next._x = 1",
        ] {
            let source = format!(
                "class_name Me\nvar next: Me\nvar l: Array[Me]\nfunc f(other, c):\n\t{body}\n"
            );
            assert_eq!(findings(&RULE, &source), [], "{body}");
        }
    }

    #[test]
    fn reports_another_class_or_an_unproven_one() {
        for body in [
            "if other is You: other._x = 1",
            "if other is not Me: other._x = 1",
            "if other is Me or c: other._x = 1",
            "if not other is Me: other._x = 1",
            "if c is Me: other._x = 1",
            "return other._x and other is Me and c",
            "return other is Me or other._x",
            "next.you._x = 1",
            "you.next._x = 1",
            "for o in m: o._x = 1",
            "m[0]._x = 1",
            "for l in l: l.you._x = 1",
        ] {
            let source = format!(
                "class_name Me\nvar next: Me\nvar you: You\nvar l: Array[Me]\nvar m: Array[You]\n\
                 func f(other, c):\n\t{body}\n"
            );
            assert_eq!(findings(&RULE, &source), [7], "{body}");
        }
        // The `else` of the test.
        let source = "class_name Me\nfunc f(o):\n\tif o is Me:\n\t\tpass\n\telse:\n\t\to._x = 1\n";
        assert_eq!(findings(&RULE, source), [6]);
    }

    #[test]
    fn stays_quiet() {
        let source = "class_name Me\n\nvar m: Me\n\nstatic func f(o: Me):\n\to._x = 1\n\tm._x = 2\n\tMe._y()\n\tMe.new()._x = 3\n\tvar n := Me.new()\n\tn._x = 4\n\tvar p = o as Me\n\tp._x = 5\n\tfor q: Me in []:\n\t\tq._x = 6\n\t(func(r: Me): r._x = 7).call(o)\n\nfunc g():\n\tself._x = 1\n\tsuper._ready()\n\nclass Inner:\n\tfunc h(d: Inner, m: Me):\n\t\td._x = 1\n\t\tm._x = 2\n";
        assert_eq!(findings(&RULE, source), [], "{:?}", findings(&RULE, source));
        // A file may use the private members of its own inner classes.
        let source = "var l: Array[Inner]\n\nfunc f(d: Inner, o):\n\td._x = 1\n\tfor i in l:\n\t\ti._x = 2\n\tif o is Inner:\n\t\to._x = 3\n\nclass Inner:\n\tvar _x\n";
        assert_eq!(findings(&RULE, source), [], "{:?}", findings(&RULE, source));
    }

    #[test]
    fn reports_the_inner_class_of_another_file() {
        let files = [
            ("a.gd", "func f(d: Inner):\n\td._x = 1\n"),
            ("b.gd", "class Inner:\n\tvar _x\n"),
        ];
        assert_eq!(project_findings(&RULE, &files), [("a.gd".to_string(), 2)]);
    }
    #[test]
    fn stays_quiet_when_the_underscore_only_avoids_a_method_of_object() {
        let lines = |call: &str| {
            let source = format!("func f(u, s):\n\t{call}\n");
            let util = "static func _connect(a):\n\tpass\nstatic func _emit_signal(a):\n\tpass\n";
            let files = [("a.gd", source.as_str()), ("u.gd", util)];
            let found = project_findings(&RULE, &files);
            found
                .into_iter()
                .filter(|(f, _)| f == "a.gd")
                .map(|(_, line)| line)
                .collect::<Vec<_>>()
        };
        assert_eq!(lines("u._connect(s)"), []);
        assert_eq!(lines("u._emit_signal(s)"), []);
        // A virtual method, another name, or not a call.
        for call in ["u._set(s, 1)", "u._connection(s)", "print(u._connect)"] {
            assert_eq!(lines(call), [2], "{call}");
        }
    }
    #[test]
    fn reports_a_private_method_that_is_not_static() {
        let files = [
            ("a.gd", "func f(net):\n\tnet._disconnect()\n"),
            ("net.gd", "func _disconnect():\n\tpass\n"),
        ];
        assert_eq!(project_findings(&RULE, &files).len(), 1);
    }
}

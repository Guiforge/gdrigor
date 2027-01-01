//! A `_name` member is only read or called from its own class.

use gdsyntax::ast::{AstNode, AttributeExpr, CallExpr, Class, ClassName, Expr, ForStmt};
use gdsyntax::ast::{LambdaExpr, ParamList, Type, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, strip_parens};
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
    for access in cx.nodes::<AttributeExpr>(SyntaxKind::ATTRIBUTE) {
        let (Some(name), Some(base)) = (access.name(), access.base()) else {
            continue;
        };
        if !name.text().starts_with('_') || matches!(base, Expr::SelfExpr(_)) {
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
        if is_own_class(&base, access.syntax(), &classes) {
            continue;
        }
        findings.push(Finding {
            offset: name.text_range().start().into(),
            message: format!(
                "`{}` is private to its class: go through a public method, or drop the `_`",
                name.text()
            ),
        });
    }
}

fn name_text(e: &Expr) -> Option<String> {
    let Expr::Name(n) = e else { return None };
    n.name().map(|token| token.text().to_string())
}

/// Is `base` one of `classes`, or a value the code says has one of these types?
fn is_own_class(base: &Expr, from: &SyntaxNode, classes: &[String]) -> bool {
    let known_type = match name_text(base) {
        // Without a declaration, the name is the class itself.
        Some(name) => declaration(&name, from).unwrap_or(Some(name)),
        None => written_type(base),
    };
    known_type.is_some_and(|t| classes.contains(&t))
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
fn declaration(name: &str, from: &SyntaxNode) -> Option<Option<String>> {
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
            return Some(for_loop.declared_type().map(|t| type_text(&t)));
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
    fn stays_quiet() {
        let source = "class_name Me\n\nvar m: Me\n\nstatic func f(o: Me):\n\to._x = 1\n\tm._x = 2\n\tMe._y()\n\tMe.new()._x = 3\n\tvar n := Me.new()\n\tn._x = 4\n\tvar p = o as Me\n\tp._x = 5\n\tfor q: Me in []:\n\t\tq._x = 6\n\t(func(r: Me): r._x = 7).call(o)\n\nfunc g():\n\tself._x = 1\n\tsuper._ready()\n\nclass Inner:\n\tfunc h(d: Inner, m: Me):\n\t\td._x = 1\n\t\tm._x = 2\n";
        assert_eq!(findings(&RULE, source), [], "{:?}", findings(&RULE, source));
    }
}

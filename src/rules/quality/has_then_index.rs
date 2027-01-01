//! `d[k] if d.has(k) else x` looks the key up twice and repeats it: `d.get(k, x)` says the same.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, TernaryExpr, UnaryOp};

use crate::context::{Context, is_call_to, receiver, same_code, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "has-then-index",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for ternary in cx.nodes::<TernaryExpr>(SyntaxKind::TERNARY_EXPR) {
        if looks_up_twice(&ternary) == Some(true) {
            report(
                findings,
                ternary.syntax(),
                "key looked up twice: use `get(key, default)`, with a type on the left \
                          instead of `:=`",
            );
        }
    }
}

fn looks_up_twice(ternary: &TernaryExpr) -> Option<bool> {
    let mut condition = strip_parens(ternary.condition()?);
    let (mut present, mut absent) = (ternary.true_value()?, ternary.false_value()?);
    if let Expr::Unary(u) = &condition
        && u.op() == Some(UnaryOp::Not)
    {
        condition = strip_parens(u.operand()?);
        std::mem::swap(&mut present, &mut absent);
    }
    // `"x" in obj` works on objects, whose `get` takes no default: only trust `has`.
    let Expr::Call(call) = condition else {
        return None;
    };
    if !is_call_to(&call, &["has"]) {
        return None;
    }
    let (dict, key) = (receiver(&call)?, call.arguments().next()?);
    let Expr::Subscript(access) = strip_parens(present) else {
        return None;
    };
    // `get` always evaluates the default: a call would cost, or act, every time.
    Some(
        is_literal_or_name(absent)
            && same_code(access.base()?.syntax(), dict.syntax())
            && same_code(access.index()?.syntax(), key.syntax()),
    )
}

fn is_literal_or_name(e: Expr) -> bool {
    match strip_parens(e) {
        Expr::Literal(_) | Expr::Name(_) => true,
        Expr::Unary(u) => {
            u.op() == Some(UnaryOp::Negate) && matches!(u.operand(), Some(Expr::Literal(_)))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    #[test]
    fn reports() {
        let source = "func f():\n\tvar _a = d[k] if d.has(k) else 0\n\
                      \tvar _b = v.d[\"x\"] if v.d.has(\"x\") else fallback\n\
                      \tvar _c = -1 if not d.has(k) else d[k]\n";
        assert_eq!(findings(&RULE, source), [2, 3, 4]);
    }

    /// `:=` cannot infer a type from `get`, so the advice has to say it.
    #[test]
    fn advice_mentions_the_type() {
        let source = "func f(d):\n\tvar a := d[0] if d.has(0) else 0\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("type on the left"), "{message}");
    }

    #[test]
    fn stays_quiet() {
        let source = "func f():\n\tvar _a = d[k] if d.has(k) else g()\n\
                      \tvar _b = d[k] if e.has(k) else 0\n\tvar _c = d[j] if d.has(k) else 0\n\
                      \tvar _d = d[k].x if d.has(k) else 0\n\tvar _e = d[k] if k not in d else 0\n\
                      \tvar _f = d[k] if d.has(k) else V.ZERO\n\
                      \tvar _g = o[\"x\"] if \"x\" in o else 0\n";
        assert_eq!(findings(&RULE, source), []);
    }

    /// `-k` is a cheap default, `not k` is work that `get` would always do.
    #[test]
    fn only_a_minus_keeps_the_default_cheap() {
        let minus = "func f():\n\tvar _a = d[k] if d.has(k) else - 1\n";
        assert_eq!(findings(&RULE, minus), [2]);
        let not = "func f():\n\tvar _a = d[k] if d.has(k) else not true\n";
        assert_eq!(findings(&RULE, not), []);
    }
}

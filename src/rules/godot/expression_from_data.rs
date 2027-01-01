//! `Expression` runs the text it parses: with a received text, that can be any code, such as
//! `str_to_var` of an object that carries a script.

use gdsyntax::ast::{AstNode, BinaryOp, Expr};

use super::{holders, is_of_the_project, sources};
use crate::context::{
    Context, called_name, constant_string, enclosing_function, literal, receiver_code, strip_parens,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "expression-from-data",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let expressions = holders(cx, "Expression");
    if expressions.is_empty() {
        return;
    }
    for call in cx.calls(&["parse"]) {
        let Some(text) = call.arguments().next() else {
            continue;
        };
        if receiver_code(&call).is_some_and(|r| expressions.contains(&r))
            && !is_written(cx, text, true)
        {
            report(
                findings,
                call.syntax(),
                "`Expression` can run any code from this text: never give it a text from a save, \
                 the network or another player",
            );
        }
    }
}

/// The text is written in the project: a literal, a constant, or made of them. `follow` looks
/// once at what a local variable received.
fn is_written(cx: &Context, text: Expr, follow: bool) -> bool {
    let text = strip_parens(text);
    if literal(text.clone()).is_some()
        || constant_string(cx, text.clone()).is_some()
        || is_of_the_project(cx, &text)
    {
        return true;
    }
    match &text {
        Expr::Binary(b) if matches!(b.op(), Some(BinaryOp::Add | BinaryOp::Modulo)) => {
            [b.lhs(), b.rhs()]
                .into_iter()
                .all(|side| side.is_some_and(|side| is_written(cx, side, follow)))
        }
        Expr::Array(a) => a.elements().all(|e| is_written(cx, e, follow)),
        Expr::Subscript(s) => s.base().is_some_and(|base| is_written(cx, base, follow)),
        Expr::Call(call) if called_name(call).as_deref() == Some("str") => {
            call.arguments().all(|a| is_written(cx, a, follow))
        }
        Expr::Name(n) if follow => {
            let (Some(name), Some(function)) = (n.name(), enclosing_function(text.syntax())) else {
                return false;
            };
            let values = sources(&function, name.text());
            !values.is_empty() && values.into_iter().all(|v| is_written(cx, v, false))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for (source, line) in [
            (
                "func f(text):\n\tvar e := Expression.new()\n\te.parse(text)\n",
                3,
            ),
            (
                "var e = Expression.new()\nfunc f():\n\te.parse(line_edit.text)\n",
                3,
            ),
            ("func f(e: Expression, x):\n\te.parse(\"2 * %s\" % x)\n", 2),
            (
                "func f(x):\n\tvar e := Expression.new()\n\tvar text = x\n\te.parse(text)\n",
                4,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f():\n\tvar e := Expression.new()\n\te.parse(\"1 + 2\")\n",
            "const A = \"x\"\nfunc f():\n\tvar e := Expression.new()\n\te.parse(A + \" * %d\" % 2)\n",
            "@export var formula: String\nfunc f():\n\tvar e := Expression.new()\n\te.parse(formula)\n",
            "func f():\n\tvar e := Expression.new()\n\tvar text := \"1\"\n\ttext += \"+2\"\n\te.parse(text)\n",
            "func f(json, t):\n\tjson.parse(t)\n",
            "const T = [\"1\"]\nfunc f():\n\tvar e := Expression.new()\n\te.parse(T[0])\n",
            "const T = [\"1\"]\nfunc f():\n\tvar e := Expression.new()\n\tfor t in T:\n\t\te.parse(t)\n",
            "func f():\n\tvar e := Expression.new()\n\te.parse(\"1 + \" + str(5))\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

//! Writing to a loaded resource changes it for everyone who loads it.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, Var};

use super::{descendants_of, report};
use crate::context::{
    Context, called_name, code, enclosing_function, receiver_code, start, string_value,
    strip_parens,
};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "shared-resource-mutation",
    skip_tests: false,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for v in cx.nodes::<Var>(SyntaxKind::VAR) {
        let (Some(name), Some(value), Some(f)) =
            (v.name(), v.initializer(), enclosing_function(v.syntax()))
        else {
            continue;
        };
        let name = name.text();
        if !is_loaded_resource(value) {
            continue;
        }
        // Writing to a script or scene that gets instantiated is not editing a resource.
        let instantiated = descendants_of::<CallExpr>(&f).any(|c| {
            matches!(called_name(&c).as_deref(), Some("new" | "instantiate"))
                && receiver_code(&c).is_some_and(|r| r == name)
        });
        if instantiated {
            continue;
        }
        for a in descendants_of::<Assignment>(&f).filter(|a| start(a.syntax()) > start(v.syntax()))
        {
            let Some(mut e) = a.target().map(strip_parens) else {
                continue;
            };
            // The first step from the variable must be a property.
            let mut property = false;
            loop {
                let base = match &e {
                    Expr::Attribute(x) => {
                        property = true;
                        x.base()
                    }
                    Expr::Subscript(x) => {
                        property = false;
                        x.base()
                    }
                    _ => break,
                };
                let Some(base) = base else { break };
                e = strip_parens(base);
            }
            if code(e.syntax()) != name {
                continue;
            }
            if matches!(a.target(), Some(Expr::Name(_))) {
                // The variable gets something else, usually a copy.
                break;
            }
            if property {
                report(
                    findings,
                    a.syntax(),
                    format!("`{name}` is shared by every load: call `duplicate()` first"),
                );
            }
        }
    }
}

/// `load(...)`, `preload(...)` or `ResourceLoader.load(...)`, except scripts and scenes.
fn is_loaded_resource(value: Expr) -> bool {
    let mut e = strip_parens(value);
    if let Expr::Cast(c) = &e
        && let Some(operand) = c.operand()
    {
        e = strip_parens(operand);
    }
    let path = match &e {
        Expr::Preload(p) => p.path().and_then(string_value),
        Expr::Call(a)
            if called_name(a).as_deref() == Some("load")
                && (matches!(a.callee(), Some(Expr::Name(_)))
                    || receiver_code(a).as_deref() == Some("ResourceLoader")) =>
        {
            a.arguments().next().and_then(string_value)
        }
        _ => return false,
    };
    !path.is_some_and(|c| [".gd", ".tscn", ".scn"].iter().any(|x| c.ends_with(x)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            "func f():\n\tvar s: StyleBoxFlat = load(p)\n\ts.bg_color = c\n",
            "func f():\n\tvar s := preload(\"res://a.tres\")\n\ts.bg_color.a = 0.5\n",
            "func f():\n\tvar s = ResourceLoader.load(p) as StyleBox\n\ts.margin += 1\n",
        ] {
            assert_eq!(findings(&RULE, source), [3], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f():\n\tvar s = load(p).duplicate()\n\ts.a = 1\n",
            "func f():\n\tvar s = load(p)\n\ts = s.duplicate()\n\ts.a = 1\n",
            "func f():\n\tvar s = load(p)\n\ts = other\n\ts.a = 1\n",
            "func f():\n\tvar S = load(\"res://a.gd\")\n\tS.count = 1\n",
            "func f():\n\tvar S = preload(\"res://a.tscn\")\n\tS.a = 1\n",
            "func f():\n\tvar S = load(p)\n\tvar n = S.new()\n\tS.count = 1\n",
            "func f():\n\tvar S = load(p)\n\tadd_child(S.instantiate())\n\tS.a = 1\n",
            "func f():\n\tvar s = load(p)\n\tprint(s.a)\n\tother.a = s\n",
            "func f():\n\tvar s = load(p)\nfunc g(s):\n\ts.a = 1\n",
            "func f():\n\tvar s = cfg.load(p)\n\ts.a = 1\n",
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

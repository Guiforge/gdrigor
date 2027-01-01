//! Writing to a loaded resource changes it for everyone who loads it.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr, Var};

use super::{descendants_of, is_load};
use crate::context::{
    Context, code, constant_string, enclosing_function, is_call_to, receiver_code, start,
    strip_parens,
};
use crate::rules::{Finding, Rule, report};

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
        if !is_loaded_resource(cx, value) {
            continue;
        }
        // Writing to a script or scene that gets instantiated is not editing a resource, and a
        // tool that saves the resource means to change it for everyone.
        let intended = descendants_of::<CallExpr>(&f).any(|c| {
            let given = || {
                c.arguments()
                    .next()
                    .is_some_and(|a| code(a.syntax()) == name)
            };
            match receiver_code(&c) {
                Some(r) if r == name => is_call_to(&c, &["new", "instantiate"]),
                Some(r) => r == "ResourceSaver" && is_call_to(&c, &["save"]) && given(),
                None => false,
            }
        });
        if intended {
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

/// `load(...)`, `preload(...)` or `ResourceLoader.load(...)` of a file of the game, except scripts
/// and scenes. A file of the player is a document: changing it is the point.
fn is_loaded_resource(cx: &Context, value: Expr) -> bool {
    let mut e = strip_parens(value);
    if let Expr::Cast(c) = &e
        && let Some(operand) = c.operand()
    {
        e = strip_parens(operand);
    }
    let path = match &e {
        Expr::Preload(p) => p.path(),
        // The third argument is a cache mode: `CACHE_MODE_IGNORE` gives a private copy.
        Expr::Call(c) if is_load(c) && c.arguments().count() < 3 => c.arguments().next(),
        _ => None,
    };
    path.and_then(|p| constant_string(cx, p)).is_some_and(|p| {
        // The theme of the project: changing it for everyone is the point.
        !cx.project
            .godot_file
            .contains(&format!("theme/custom=\"{p}\""))
            && !p.starts_with("user://")
            && ![".gd", ".tscn", ".scn"]
                .iter()
                .any(|suffix| p.ends_with(suffix))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    #[test]
    fn reports() {
        for source in [
            "func f():\n\tvar s: StyleBoxFlat = load(\"res://p.tres\")\n\ts.bg_color = c\n",
            "func f():\n\tvar s := preload(\"res://a.tres\")\n\ts.bg_color.a = 0.5\n",
            "func f():\n\tvar s = ResourceLoader.load(\"res://p.tres\") as StyleBox\n\ts.margin += 1\n",
            "func f():\n\tvar s = load(P)\n\ts.a = 1\nconst P := \"uid://abc\"\n",
        ] {
            assert_eq!(findings(&RULE, source), [3], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "func f():\n\tvar s = load(\"res://p.tres\").duplicate()\n\ts.a = 1\n",
            "func f():\n\tvar s = load(\"res://p.tres\")\n\ts = s.duplicate()\n\ts.a = 1\n",
            "func f():\n\tvar s = load(\"res://p.tres\")\n\ts = other\n\ts.a = 1\n",
            "func f():\n\tvar S = load(\"res://a.gd\")\n\tS.count = 1\n",
            "func f():\n\tvar S = preload(\"res://a.tscn\")\n\tS.a = 1\n",
            "func f():\n\tvar S = load(\"res://p.tres\")\n\tvar n = S.new()\n\tS.count = 1\n",
            "func f():\n\tvar S = load(\"res://p.tres\")\n\tadd_child(S.instantiate())\n\tS.a = 1\n",
            "func f():\n\tvar s = load(\"res://p.tres\")\n\tprint(s.a)\n\tother.a = s\n",
            "func f():\n\tvar s = ResourceLoader.load(\"res://p.tres\", \"\", ResourceLoader.CACHE_MODE_IGNORE)\n\ts.a = 1\n",
            "func f():\n\tvar s = load(\"res://p.tres\")\n\ts.a = 1\n\tResourceSaver.save(s, p)\n",
            "func f():\n\tvar s = load(\"res://p.tres\")\nfunc g(s):\n\ts.a = 1\n",
            // A document of the player, or a path that may lead to one: it is changed on purpose.
            "func f():\n\tvar s = load(\"user://p.tres\")\n\ts.a = 1\n",
            "func f():\n\tvar s = load(P)\n\ts.a = 1\nconst P := \"user://p.tres\"\n",
            "func f(p):\n\tvar s = load(p)\n\ts.a = 1\n",
            "func f():\n\tvar s = load(\"res://\" + p)\n\ts.a = 1\n",
            "func f():\n\tvar s = cfg.load(\"res://p.tres\")\n\ts.a = 1\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn stays_quiet_on_the_theme_of_the_project() {
        let source =
            "func f():\n\tvar t = load(\"res://ui/main.tres\")\n\tt.default_font_size = 20\n";
        let project = |theme: &str| format!("[gui]\ntheme/custom=\"{theme}\"\n");
        for (theme, lines) in [("res://ui/main.tres", 0), ("res://ui/other.tres", 1)] {
            let files = [("a.gd", source), ("project.godot", &project(theme))];
            assert_eq!(project_findings(&RULE, &files).len(), lines, "{theme}");
        }
    }
}

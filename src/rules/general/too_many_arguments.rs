//! Past six parameters, a call can no longer be read.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, Func};

use super::has_imposed_signature;
use crate::context::{Context, code, func_offset, strip_self};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "too-many-arguments",
    skip_tests: false,
    check,
};

pub const MAXIMUM: usize = 6;

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let max = cx.project.settings.limit(RULE.name);
    for function in cx.nodes::<Func>(SyntaxKind::FUNC) {
        // A call may leave out those with a default value.
        let count = function.params().map_or(0, |p| {
            p.params().filter(|p| p.default_value().is_none()).count()
        });
        if count <= max {
            continue;
        }
        // Filling the fields of a class is the whole job of a constructor.
        let constructor = function.name().is_some_and(|n| n.text() == "_init");
        if !constructor && !has_imposed_signature(&function) && !follows_another(cx, &function) {
            findings.push(Finding { fix: Vec::new(),
                offset: func_offset(function.syntax()),
                message: format!(
                    "{count} required parameters (at most {max}): group those that belong together in a small class"
                ),
            });
        }
    }
}

/// The parameters are those of the connected signal, or of the overridden function.
// shortcut: a `connect` in another script is not seen, index them if a project needs it.
fn follows_another(cx: &Context, function: &Func) -> bool {
    let Some(name) = function.name() else {
        return false;
    };
    let name = name.text();
    let is_handler = |call: CallExpr| {
        let handler = call.arguments().next().map(|a| code(a.syntax()));
        handler.is_some_and(|h| strip_self(&h).split(" . ").next() == Some(name))
    };
    cx.project.mentions(name).scenes > 0
        || cx.project.overridden(cx.file, name).is_some()
        || cx.calls(&["connect"]).any(is_handler)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, project_findings};

    fn source(count: usize) -> String {
        let params: Vec<String> = (0..count).map(|i| format!("p{i}")).collect();
        format!("func f({}):\n\tpass\n", params.join(", "))
    }

    #[test]
    fn reports() {
        assert_eq!(findings(&RULE, &source(7)), [1]);
        let annotated = format!("@warning_ignore(\"x\")\n{}", source(7));
        assert_eq!(findings(&RULE, &annotated), [2]);
    }

    #[test]
    fn stays_quiet() {
        assert_eq!(findings(&RULE, &source(6)), []);
        let with_default = source(7).replace("p6", "p6 := true");
        assert_eq!(findings(&RULE, &with_default), []);
        for name in ["_init", "_log_error", "_parse_property"] {
            let imposed = source(8).replace("func f", &format!("func {name}"));
            assert_eq!(findings(&RULE, &imposed), [], "{name}");
        }
        // The signal or the parent script chooses the parameters.
        for handler in ["f", "self.f", "f.bind(1)"] {
            let connected = format!("{}\tx.saved.connect({handler})\n", source(7));
            assert_eq!(findings(&RULE, &connected), [], "{handler}");
        }
        let scene = "[connection signal=\"saved\" from=\".\" to=\".\" method=\"f\"]\n";
        let files = [("a.gd", source(7)), ("a.tscn", scene.to_string())];
        let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
        assert_eq!(project_findings(&RULE, &files), []);
        let child = format!("extends \"res://a.gd\"\n{}", source(7));
        let files = [("a.gd", source(7)), ("b.gd", child)];
        let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
        assert_eq!(project_findings(&RULE, &files), [("a.gd".to_string(), 1)]);
        let child = format!("extends \"a.gd\"\n{}", source(7));
        let files = [("x/a.gd", source(7)), ("x/b.gd", child)];
        let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
        assert_eq!(project_findings(&RULE, &files), [("x/a.gd".to_string(), 1)]);
    }
}

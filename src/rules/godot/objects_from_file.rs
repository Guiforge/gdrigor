//! Reading an object from a file someone else wrote can run their script.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, Param, Type, Var};
use gdsyntax::literal::LiteralValue;

use super::{report, text};
use crate::context::{Context, called_name, code, receiver_code, strip_parens};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "objects-from-file",
    skip_tests: true,
    check,
};

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    let is_config_file = |t: Option<Type>| t.is_some_and(|t| t.text().trim() == "ConfigFile");
    let variables = cx.nodes::<Var>(SyntaxKind::VAR).filter_map(|v| {
        let typed = is_config_file(v.declared_type())
            || v.initializer()
                .is_some_and(|i| code(i.syntax()) == "ConfigFile . new ( )");
        v.name().filter(|_| typed)
    });
    let parameters = cx
        .nodes::<Param>(SyntaxKind::PARAM)
        .filter_map(|p| p.name().filter(|_| is_config_file(p.declared_type())));
    // The iterators are lazy: a file that never says `ConfigFile` is not walked.
    let config_files: Vec<String> = if cx.writes("ConfigFile") {
        variables
            .chain(parameters)
            .map(|t| t.text().to_string())
            .collect()
    } else {
        Vec::new()
    };
    for call in cx.calls(&[
        "str_to_var",
        "bytes_to_var_with_objects",
        "get_var",
        "load",
        "parse",
        "load_encrypted",
        "load_encrypted_pass",
    ]) {
        let (Some(name), Some(argument)) = (called_name(&call), call.arguments().next()) else {
            continue;
        };
        let bare = matches!(call.callee(), Some(Expr::Name(_)));
        let unsafe_read = match name.as_str() {
            "str_to_var" | "bytes_to_var_with_objects" => bare && text(&argument).is_none(),
            "get_var" => !bare && is_true(&argument),
            "load" | "parse" | "load_encrypted" | "load_encrypted_pass" => {
                receiver_code(&call).is_some_and(|r| config_files.contains(&r))
                    && !text(&argument).is_some_and(|t| name == "parse" || t.starts_with("res://"))
            }
            _ => false,
        };
        if unsafe_read {
            report(
                findings,
                call.syntax(),
                format!(
                    "`{name}` can create an object and run its script: read JSON or use \
                     `bytes_to_var`, or reject `Object` and `Resource` first"
                ),
            );
        }
    }
}

fn is_true(e: &Expr) -> bool {
    matches!(strip_parens(e.clone()), Expr::Literal(l) if l.value() == Some(LiteralValue::Bool(true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        for source in [
            r#"func f():
	var a = str_to_var(t)
"#,
            r#"func f():
	var a = bytes_to_var_with_objects(o)
"#,
            r#"func f():
	var a = stream.get_var(true)
"#,
            r#"func f():
	var c := ConfigFile.new()
	c.load(path)
"#,
            r#"func f():
	var c: ConfigFile
	c.parse(t)
"#,
            r#"func f():
	var c := ConfigFile.new()
	c.load("user://a.cfg")
"#,
        ] {
            assert_eq!(findings(&RULE, source).len(), 1, "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	var a = str_to_var("[1, 2]")
"#,
            r#"func f():
	var a = bytes_to_var(o)
"#,
            r#"func f():
	var a = stream.get_var()
"#,
            r#"func f():
	var a = stream.get_var(false)
"#,
            r#"func f():
	var c := ConfigFile.new()
	c.parse("[a]")
	c.load("res://a.cfg")
	c.save(path)
"#,
            r#"func f():
	var a = scene.load(path)
	json.parse(t)
"#,
        ] {
            assert_eq!(findings(&RULE, source), [0usize; 0], "{source}");
        }
    }
}

//! Reading an object from a file someone else wrote can run their script.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Expr, Param, Type, Var};

use crate::context::{Context, bool_value, called_name, code, receiver_code, string_value};
use crate::rules::{Finding, Rule, report};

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
            "str_to_var" | "bytes_to_var_with_objects" => bare && string_value(argument).is_none(),
            "get_var" => !bare && bool_value(argument) == Some(true),
            "load" | "parse" | "load_encrypted" | "load_encrypted_pass" => {
                receiver_code(&call).is_some_and(|r| config_files.contains(&r))
                    && !string_value(argument)
                        .is_some_and(|t| name == "parse" || t.starts_with("res://"))
            }
            _ => false,
        };
        if unsafe_read {
            // Nearly every game reads its settings this way.
            let condition = if name.starts_with("load") {
                ", if players can share this file"
            } else {
                ""
            };
            report(
                findings,
                call.syntax(),
                format!(
                    "`{name}` can create an object and run its script{condition}: read JSON or \
                     use `bytes_to_var`, or reject `Object` and `Resource` first"
                ),
            );
        }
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
                r#"func f():
	var a = str_to_var(t)
"#,
                2,
            ),
            (
                r#"func f():
	var a = bytes_to_var_with_objects(o)
"#,
                2,
            ),
            (
                r#"func f():
	var a = stream.get_var(true)
"#,
                2,
            ),
            (
                r#"func f():
	var c := ConfigFile.new()
	c.load(path)
"#,
                3,
            ),
            (
                r#"func f():
	var c: ConfigFile
	c.parse(t)
"#,
                3,
            ),
            (
                r#"func f():
	var c := ConfigFile.new()
	c.load("user://a.cfg")
"#,
                3,
            ),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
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
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }
}

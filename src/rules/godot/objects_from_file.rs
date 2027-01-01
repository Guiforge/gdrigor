//! Reading an object from a file someone else wrote can run their script.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{Assignment, AstNode, Expr, Param, Type, Var};

use crate::context::{
    Context, bool_value, called_name, code, constant_string, receiver_code, string_value,
};
use crate::project::Kind;
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "objects-from-file",
    skip_tests: true,
    check,
};

/// Types whose text cannot contain an object (checked in 4.8 with hostile texts).
const VALUE_TYPES: &[&str] = &[
    "AABB",
    "Basis",
    "Color",
    "Plane",
    "Projection",
    "Quaternion",
    "Rect2",
    "Rect2i",
    "Transform2D",
    "Transform3D",
    "Vector2",
    "Vector2i",
    "Vector3",
    "Vector3i",
    "Vector4",
    "Vector4i",
];

/// A fixed text, or one that starts as a value: `"Color" + text`.
fn gives_value(text: Expr) -> bool {
    let mut first = text;
    let mut is_fixed = true;
    while let Expr::Binary(b) = &first {
        let Some(left) = b.lhs() else { return false };
        is_fixed = false;
        first = left;
    }
    string_value(first).is_some_and(|t| {
        let name = t.split('(').next().unwrap_or_default();
        is_fixed || VALUE_TYPES.contains(&name)
    })
}

/// A constant or an exported variable: its text is written in the project, not read from a file.
fn is_of_the_project(cx: &Context, text: &Expr) -> bool {
    let Expr::Name(n) = text else { return false };
    n.name().is_some_and(|name| {
        cx.declarations()
            .iter()
            .any(|d| d.name == name.text() && (d.kind == Kind::Constant || d.exported))
    })
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    object_decoding(cx, findings);
    let config_files = config_files(cx);
    for call in cx.calls(&[
        "str_to_var",
        "bytes_to_var_with_objects",
        "get_var",
        "load",
        "parse",
        "load_encrypted",
        "load_encrypted_pass",
        "to_native",
    ]) {
        let (Some(name), Some(argument)) = (called_name(&call), call.arguments().next()) else {
            continue;
        };
        let bare = matches!(call.callee(), Some(Expr::Name(_)));
        let unsafe_read = match name.as_str() {
            "str_to_var" | "bytes_to_var_with_objects" => {
                bare && !is_of_the_project(cx, &argument) && !gives_value(argument)
            }
            "get_var" => !bare && bool_value(argument) == Some(true),
            "to_native" => {
                let allows = call.arguments().nth(1).and_then(bool_value) == Some(true);
                allows
                    && receiver_code(&call).is_some_and(|r| r == "JSON")
                    && !is_of_the_project(cx, &argument)
            }
            "load" | "parse" | "load_encrypted" | "load_encrypted_pass" => {
                receiver_code(&call).is_some_and(|r| config_files.contains(&r))
                    // `user://settings.cfg`: the game itself wrote it.
                    && !constant_string(cx, argument).is_some_and(|t| {
                        name == "parse" || t.starts_with("res://") || t.starts_with("user://")
                    })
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
            if name == "to_native" {
                report(
                    findings,
                    call.syntax(),
                    "`to_native(x, true)` can create an object and run its script: leave \
                     `allow_objects` off",
                );
                continue;
            }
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

/// `multiplayer.allow_object_decoding = true`: every peer may then send a script.
fn object_decoding(cx: &Context, findings: &mut Vec<Finding>) {
    let name = "allow_object_decoding";
    if !cx.writes(name) || cx.project.declarations_of(name).next().is_some() {
        return;
    }
    for a in cx.nodes::<Assignment>(SyntaxKind::ASSIGNMENT) {
        let (Some(target), Some(value)) = (a.target(), a.value()) else {
            continue;
        };
        let member = match &target {
            Expr::Attribute(x) => x.name(),
            Expr::Name(n) => n.name(),
            _ => None,
        };
        if member.is_some_and(|m| m.text() == name) && bool_value(value) == Some(true) {
            report(
                findings,
                a.syntax(),
                "`allow_object_decoding` lets a peer send an object that runs its script: leave \
                 it off",
            );
        }
    }
}

/// The names of the variables and parameters that hold a `ConfigFile`.
fn config_files(cx: &Context) -> Vec<String> {
    if !cx.writes("ConfigFile") {
        return Vec::new();
    }
    let is_config_file = |t: Option<Type>| t.is_some_and(|t| t.text().trim() == "ConfigFile");
    let variables = cx.nodes::<Var>(SyntaxKind::VAR).filter(|v| {
        is_config_file(v.declared_type())
            || v.initializer()
                .is_some_and(|i| code(i.syntax()) == "ConfigFile . new ( )")
    });
    let parameters = cx
        .nodes::<Param>(SyntaxKind::PARAM)
        .filter(|p| is_config_file(p.declared_type()));
    variables
        .filter_map(|v| v.name())
        .chain(parameters.filter_map(|p| p.name()))
        .map(|name| name.text().to_string())
        .collect()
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
                r#"const FOLDER := "user://"
func f(name):
	var c := ConfigFile.new()
	c.load(FOLDER + name)
"#,
                4,
            ),
            (
                r#"const PATH := "/tmp/a.cfg"
func f():
	var c := ConfigFile.new()
	c.load(PATH)
"#,
                4,
            ),
            (
                r#"func f():
	var a = str_to_var("Object" + t)
"#,
                2,
            ),
            (
                r#"func f():
	var a = str_to_var("Array" + t)
"#,
                2,
            ),
            // A closing parenthesis in `t` does not help: only the start counts.
            (
                r#"func f():
	var a = str_to_var(t + "Color")
"#,
                2,
            ),
            ("func f(d):\n\tvar a = JSON.to_native(d, true)\n", 2),
            ("func f():\n\tmultiplayer.allow_object_decoding = true\n", 2),
        ] {
            assert_eq!(findings(&RULE, source), [line], "{source}");
        }
    }

    #[test]
    fn stays_quiet() {
        for source in [
            r#"func f():
	var a = str_to_var("Color" + t)
	var b = str_to_var("Vector2" + t + u)
	var c = str_to_var("Vector3(%s)" % t)
"#,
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
	c.load("user://a.cfg")
	c.save(path)
"#,
            r#"const PATH := "user://a.cfg"
func f():
	var c := ConfigFile.new()
	c.load(PATH)
	c.load_encrypted_pass(PATH, key)
"#,
            "const DATA = {}\nfunc f(d):\n\tvar a = JSON.to_native(d)\n\tvar b = JSON.to_native(d, false)\n\
             \tvar c = JSON.to_native(DATA, true)\n\tvar e = codec.to_native(d, true)\n",
            "func f(on):\n\tmultiplayer.allow_object_decoding = false\n\tm.allow_object_decoding = on\n",
            r#"func f():
	var a = scene.load(path)
	json.parse(t)
"#,
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn stays_quiet_on_texts_of_the_project() {
        for source in [
            "@export var saved: String\nfunc f():\n\treturn str_to_var(saved)\n",
            "const DATA = \"[1]\"\nfunc f():\n\treturn str_to_var(DATA)\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
        let source = "var saved: String\nfunc f():\n\treturn str_to_var(saved)\n";
        assert_eq!(findings(&RULE, source), [3]);
    }
}

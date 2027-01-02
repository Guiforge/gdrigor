//! A `const` typed as a container of packed arrays keeps its `[...]` literals as `Array`, then
//! reads them as packed arrays: wrong sizes, zeros, or a crash. Seen in Godot 4.8.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, Const, Expr};

use crate::context::{Context, strip_parens, type_name};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "packed-array-in-constant",
    skip_tests: false,
    check,
};

// Only the literals: Godot converts a named constant, and a key. Even `[]` is read wrong.
// shortcut: quiet on `= OTHER_TABLE`, `["a"] + ["b"]` and `["a"] if A else ["b"]`, which break too;
// follow them if bugs hide there.
fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for constant in cx.nodes::<Const>(SyntaxKind::CONST) {
        let Some(declared) = constant.declared_type() else {
            continue;
        };
        let mut types: Vec<String> = declared.arguments().map(|t| type_name(&t)).collect();
        let container = type_name(&declared);
        // The element of an `Array`, the value of a `Dictionary`.
        let Some(element) = types.last_mut() else {
            continue;
        };
        if !(element.starts_with("Packed") && element.ends_with("Array")) {
            continue;
        }
        let holds_literal = match constant.initializer().map(strip_parens) {
            Some(Expr::Array(a)) => a.elements().any(is_array),
            Some(Expr::Dict(d)) => d.entries().filter_map(|e| e.value()).any(is_array),
            _ => false,
        };
        if holds_literal {
            let written = format!("{container}[{}]", types.join(", "));
            if let Some(element) = types.last_mut() {
                *element = "Array".to_string();
            }
            report(
                findings,
                constant.syntax(),
                format!(
                    "a `const` `{written}` keeps `[...]` as `Array`, so Godot reads wrong sizes \
                     and values, or crashes: use a `static var` of the class, or \
                     `{container}[{}]`",
                    types.join(", ")
                ),
            );
        }
    }
}

fn is_array(e: Expr) -> bool {
    matches!(strip_parens(e), Expr::Array(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, messages};

    #[test]
    fn reports() {
        for line in [
            r#"const T: Dictionary[String, PackedStringArray] = {"x": ["a"]}"#,
            r#"const T: Dictionary[String, PackedStringArray] = {x = ["a"]}"#,
            r#"const T: Dictionary[String, PackedStringArray] = {"x": (["a"])}"#,
            r#"const T: Dictionary[String, PackedStringArray] = {"x": A, "y": []}"#,
            r#"const T: Dictionary[int, PackedInt32Array] = {1: [1], 2: [2]}"#,
            r#"const T: Array[PackedStringArray] = ([["a"]])"#,
            "const T: Array[PackedColorArray] = [[Color.RED]]",
            "const T: Array[PackedByteArray] = [[]]",
        ] {
            let constant = format!("{line}\n");
            assert_eq!(findings(&RULE, &constant), [1], "{line}");
            let local = format!("func f():\n\t{line}\n");
            assert_eq!(findings(&RULE, &local), [2], "{line}");
            let inner = format!("class C:\n\t{line}\n");
            assert_eq!(findings(&RULE, &inner), [2], "{line}");
        }
        let source = "const T: Array[PackedInt32Array] = [[1]]\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("`Array[PackedInt32Array]`"), "{message}");
        assert!(message.contains("`static var`"), "{message}");
        assert!(message.contains("`Array[Array]`"), "{message}");
        let source = "const T: Dictionary[String, PackedInt32Array] = {\"x\": [1]}\n";
        let message = &messages(&RULE, source)[0];
        assert!(message.contains("`Dictionary[String, Array]`"), "{message}");
    }

    #[test]
    fn stays_quiet() {
        for line in [
            r#"static var T: Dictionary[String, PackedStringArray] = {"x": ["a"]}"#,
            r#"var T: Array[PackedStringArray] = [["a"]]"#,
            r#"const T: PackedStringArray = ["a"]"#,
            "const T: Dictionary[String, PackedStringArray] = {}",
            "const T: Array[PackedStringArray] = []",
            // Godot converts a named constant.
            r#"const T: Dictionary[String, PackedStringArray] = {"x": A}"#,
            "const T: Array[PackedStringArray] = [A, B.C, D[0]]",
            // And the keys.
            r#"const T: Dictionary[PackedStringArray, int] = {["a"]: 1}"#,
            r#"const T: Dictionary[String, Array] = {"x": ["a"]}"#,
            r#"const T: Array[Array] = [["a"]]"#,
            r#"const T: Dictionary = {"x": ["a"]}"#,
            r#"const T := {"x": ["a"]}"#,
            r#"const T = [["a"]]"#,
            // shortcut: a whole table named, or built by an operator.
            "const T: Array[PackedStringArray] = OTHER",
            r#"const T: Array[PackedStringArray] = [["a"] + ["b"]]"#,
        ] {
            let source = format!("{line}\n");
            assert_eq!(findings(&RULE, &source), [], "{line}");
        }
    }
}

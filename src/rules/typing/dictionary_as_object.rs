//! A dictionary with hard-coded keys is an object in disguise: a misspelled key only fails at run
//! time.

use gdsyntax::SyntaxKind;
use gdsyntax::ast::{AstNode, CallExpr, DictExpr};

use super::expected_type::name_and_type;
use super::{
    common_type, is_container, is_object, is_returned, is_table_of_dicts, or_fractions, text_keys,
};
use crate::context::{Context, called_name, code, enclosing_function, start};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "dictionary-as-object",
    skip_tests: true,
    check,
};

/// Calls that hand the dictionary back to the project.
const GIVEN_BACK: &[&str] = &[
    "append",
    "assign",
    "bind",
    "call",
    "call_deferred",
    "emit",
    "emit_signal",
    "erase",
    "fill",
    "find",
    "get",
    "get_or_add",
    "has",
    "insert",
    "merge",
    "merged",
    "new",
    "push_back",
    "push_front",
    "rpc",
    "rpc_id",
    "set",
    "set_deferred",
    "set_meta",
    "set_metadata",
    "super",
];

/// Calls that turn a dictionary into data.
pub const EXPORTS: &[&str] = &[
    "put_var",
    "query_string_from_dict",
    "store_var",
    "stringify",
    "var_to_bytes",
    "var_to_str",
];

/// The engine or a plugin chose the format: `text.format({...})`, `JSON.stringify({...})`, or
/// `var data := {...}` followed by `file.store_var(data)`.
fn is_imposed(cx: &Context, d: &DictExpr) -> bool {
    // What an imposed dictionary or list holds is imposed too.
    let parent = d.syntax().ancestors().find(|a| {
        !matches!(
            a.kind(),
            SyntaxKind::DICT
                | SyntaxKind::DICT_ENTRY
                | SyntaxKind::ARRAY
                | SyntaxKind::PAREN_EXPR
                | SyntaxKind::TERNARY_EXPR
        )
    });
    match parent {
        Some(list) if list.kind() == SyntaxKind::ARG_LIST => list
            .parent()
            .and_then(CallExpr::cast)
            .and_then(|call| called_name(&call))
            .is_some_and(|n| {
                !GIVEN_BACK.contains(&n.as_str()) && !cx.project.declares_function(&n)
            }),
        Some(holder) => {
            let (Some((name, _)), Some(function)) =
                (name_and_type(&holder), enclosing_function(&holder))
            else {
                return false;
            };
            cx.calls(EXPORTS).any(|call| {
                enclosing_function(call.syntax()).as_ref() == Some(&function)
                    && call.arguments().any(|a| code(a.syntax()) == name.text())
            })
        }
        None => false,
    }
}

/// A list or a table of similar objects is one mistake: only its first object is reported.
fn follows_another(cx: &Context, d: &DictExpr) -> bool {
    let Some(parent) = d.syntax().parent() else {
        return false;
    };
    let list = match parent.kind() {
        SyntaxKind::ARRAY => Some(parent),
        SyntaxKind::DICT_ENTRY => parent
            .parent()
            .filter(|t| DictExpr::cast(t.clone()).is_some_and(|t| is_table_of_dicts(&t))),
        _ => None,
    };
    list.is_some_and(|list| {
        list.descendants()
            .filter(|n| n != d.syntax())
            .take_while(|n| n.text_range().start() < d.syntax().text_range().start())
            .filter_map(DictExpr::cast)
            .any(|other| {
                other
                    .syntax()
                    .parent()
                    .is_some_and(|p| p == list || p.parent().as_ref() == Some(&list))
                    && is_object(cx, &other)
            })
    })
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for d in cx.nodes::<DictExpr>(SyntaxKind::DICT) {
        // `dictionary-return` reports the returned ones.
        if is_returned(d.syntax())
            || !is_object(cx, &d)
            || is_imposed(cx, &d)
            || follows_another(cx, &d)
        {
            continue;
        }
        let keys = text_keys(&d);
        let names: Vec<String> = keys.iter().map(|(key, _)| format!("`{key}`")).collect();
        let fields: Vec<String> = keys
            .iter()
            .map(|(key, t)| match t {
                Some(t) => format!("`var {key}: {t}`"),
                None => format!("`var {key}`"),
            })
            .collect();
        let table = common_type(d.entries().map(|e| e.value()))
            .filter(|t| !is_container(t))
            .map(|t| format!("Dictionary[String, {t}]"))
            .map(|t| format!(", or if it is a table, declare `{t}`{}", or_fractions(&t)))
            .unwrap_or_default();
        findings.push(Finding {
            offset: start(d.syntax()),
            message: format!(
                "dictionary with fixed keys ({}): write a small class ({}){table}",
                names.join(", "),
                fields.join(", ")
            ),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::typing::returns;
    use crate::testing::{findings, messages, project_findings};

    #[test]
    fn reports() {
        let source = "func place(p):\n\tpass\nfunc f(v):\n\tv.place({\"from\": 1, \"what\": \"peace\"})\n\tvar a: Dictionary = {x = 1, y = 2}\n\tvar b: Dictionary[String, Variant] = {\"x\": 1, \"y\": 2}\n";
        assert_eq!(findings(&RULE, source), [4, 5, 6]);
    }

    #[test]
    fn reports_what_comes_back_to_the_project() {
        for call in [
            "l.append(L)",
            "s.emit(L)",
            "City.new(L)",
            "super(L)",
            "d.get(k, L)",
        ] {
            let source = format!("func f(l, s, d, k):\n\t{call}\n");
            let source = source.replace('L', "{\"a\": 1, \"b\": 2}");
            assert_eq!(findings(&RULE, &source), [2], "{call}");
        }
    }

    #[test]
    fn stays_quiet_where_only_a_dictionary_is_accepted() {
        for body in [
            "print(\"{a}\".format(L))",
            "p.create_data_channel(\"chat\", L)",
            "p.add_all([L, L])",
            "send(JSON.stringify({\"x\": 1, \"y\": L}))",
            "var d := L\n\tfile.store_var(d)",
            "var d: Dictionary = {\"x\": 1, \"y\": L}\n\tsend(JSON.stringify(d))",
        ] {
            let source = format!("func send(t):\n\tpass\nfunc f(p, file):\n\t{body}\n");
            let source = source.replace('L', "{\"a\": 1, \"b\": 2}");
            assert_eq!(findings(&RULE, &source), [], "{body}");
        }
        // The variable of another function.
        let source = "func f():\n\tvar d := {\"a\": 1, \"b\": 2}\n\tsend(d)\nfunc g(d):\n\tJSON.stringify(d)\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    #[test]
    fn advice_keeps_fractions() {
        let message = &messages(&RULE, "var a := {\"x\": 1, \"y\": 2}\n")[0];
        let table = "`Dictionary[String, int]`, or `Dictionary[String, float]`";
        assert!(message.contains(table), "{message}");
    }

    #[test]
    fn reports_a_list_of_objects_once() {
        let source = "var l := [\n\t{\"a\": 1, \"b\": 2},\n\t{\"a\": 3, \"b\": 4},\n]\nvar t := {\n\t\"u\": {\"a\": 1, \"b\": 2},\n\t\"v\": {\"a\": 3, \"b\": 4},\n}\n";
        assert_eq!(findings(&RULE, source), [2, 6]);
    }

    #[test]
    fn stays_quiet_in_tests() {
        let source = "var a := {\"x\": 1, \"y\": 2}\n";
        assert_eq!(project_findings(&RULE, &[("test_a.gd", source)]), []);
    }

    #[test]
    fn stays_quiet() {
        // A constant, a typed table (declared, assigned), a single key, a returned value.
        let source = "func g(d):\n\tpass\nconst R := {\"a\": 1, \"b\": {\"c\": 2, \"d\": 3}}\nvar t: Dictionary[String, int] = {\"a\": 1, \"b\": 2}\nfunc f():\n\tt = {\"a\": 1, \"b\": 2}\n\tg({\"a\": 1})\n\tg({\"2\": 1, \"a b\": 2})\n\treturn {\"a\": 1, \"b\": 2}\n";
        assert_eq!(findings(&RULE, source), []);
        // Keys that cannot be fields, a computed key.
        let source = "func h(d):\n\tpass\nfunc f():\n\th({R.X: 1, \"a\": 2, \"b\": 3})\n\th({\"2\": 1, \"3\": 2})\n\th({\"a b\": 1, \"c d\": 2})\n";
        assert_eq!(findings(&RULE, source), []);
    }

    #[test]
    fn stays_quiet_when_the_target_is_typed() {
        // Each line stores the same literal where a precise type is already written.
        let city = "class_name City\nvar price: Dictionary[String, int]\nfunc _init(p: Dictionary[String, int] = {}) -> void:\n\tpass\nfunc place(n: int, p: Dictionary[String, int]) -> void:\n\tpass\n";
        let lines = [
            "self.table = L",
            "table = L",
            "table.merge(L)",
            "self.table.assign(L)",
            "print(table.merged(L))",
            "inherited = L",
            "v.price = L",
            "v.price.merge(L if v else {})",
            "v.place(1, L)",
            "City.new(L)",
            "Inner.new(L)",
            "here(L)",
            "self.here(L)",
            "var l: Dictionary[String, int] = {}\n\tvar g := func() -> void: l.merge(L)",
            "for l: Dictionary[String, int] in v:\n\t\tl.merge(L)",
        ];
        let base = "class_name Base\nvar inherited: Dictionary[String, int]\n";
        for line in lines {
            let line = line.replace('L', "{\"a\": 1, \"b\": 2}");
            let source = format!(
                "extends Base\nvar table: Dictionary[String, int]:\n\tget:\n\t\treturn {{\"a\": 1, \"b\": 2}}\nfunc here(p: Dictionary[String, int]) -> void:\n\tpass\nfunc f(v) -> void:\n\t{line}\nclass Inner:\n\tfunc _init(p: Dictionary[String, int]) -> void:\n\t\tpass\nclass Other:\n\tfunc _init(p: Dictionary) -> void:\n\t\tpass\n"
            );
            let files = [
                ("a.gd", source.as_str()),
                ("city.gd", city),
                ("base.gd", base),
            ];
            assert_eq!(project_findings(&RULE, &files), [], "{line}");
            // The `get:` of `table`.
            assert_eq!(project_findings(&returns::DICTIONARY_RETURN, &files), []);
        }
    }

    #[test]
    fn reports_a_missing_or_ambiguous_type() {
        let source = "var table: Dictionary[String, int]\nclass C:\n\tvar table: Dictionary\n\tfunc g() -> void:\n\t\tself.table = {\"a\": 1, \"b\": 2}\nfunc f(v, bare: Dictionary) -> void:\n\tvar table: Dictionary = {}\n\ttable = {\"a\": 1, \"b\": 2}\n\tself.table = {\"a\": 1, \"b\": 2}\n\tv.price = {\"a\": 1, \"b\": 2}\n\tbare.merge({\"a\": 1, \"b\": 2})\n\tv.place({\"a\": 1, \"b\": 2})\n\tv.unknown = {\"a\": 1, \"b\": 2}\n";
        let precise = "var price: Dictionary[String, int]\nfunc place(p: Dictionary[String, int]) -> void:\n\tpass\n";
        let lines = |other: &str| -> Vec<usize> {
            let files = [("a.gd", source), ("b.gd", precise), ("c.gd", other)];
            let found = project_findings(&RULE, &files);
            found.into_iter().map(|(_, line)| line).collect()
        };
        // Namesakes that are all precise stay quiet, even with different types.
        let typed = "var price: Dictionary[int, float]\nfunc place(p: int) -> void:\n\tpass\n";
        assert_eq!(lines(typed), [5, 8, 11, 13]);
        // A single untyped one is enough to let a misspelled key through.
        let untyped = "var price: Dictionary\nfunc place(p) -> void:\n\tpass\n";
        assert_eq!(lines(untyped), [5, 8, 10, 11, 12, 13]);
        // `price` has a precise type, but it takes no dictionary, or it is a function.
        let number = "var price: int\n";
        let function = "func price() -> Dictionary[String, int]:\n\treturn t\n";
        for other in [number, function] {
            let source = "func f(v):\n\tv.price = {\"a\": 1, \"b\": 2}\n";
            let found = project_findings(&RULE, &[("a.gd", source), ("b.gd", other)]);
            assert_eq!(found.len(), 1, "{other}");
        }
        // The field, function or constructor of another class says nothing about this one, and
        // neither does a project function named `assign`.
        let source = "class_name A\nvar price: Dictionary\nfunc _init(p: Dictionary) -> void:\n\tpass\nfunc place(p: Dictionary) -> void:\n\tpass\nclass C:\n\tvar price: Dictionary[String, int]\n\tfunc _init(p: Dictionary[String, int]) -> void:\n\t\tpass\n\tfunc place(p: Dictionary[String, int]) -> void:\n\t\tpass\n\tfunc assign(p) -> void:\n\t\tpass\n\tfunc g(o) -> void:\n\t\tprice.assign({\"a\": 1, \"b\": 2})\n\t\tplace({\"a\": 1, \"b\": 2})\n\t\to.place({\"a\": 1, \"b\": 2})\n\t\to.price = {\"a\": 1, \"b\": 2}\n\t\tC.new({\"a\": 1, \"b\": 2})\n\t\tA.new({\"a\": 1, \"b\": 2})\n";
        assert_eq!(findings(&RULE, source), [16, 18, 19, 21]);
    }
}

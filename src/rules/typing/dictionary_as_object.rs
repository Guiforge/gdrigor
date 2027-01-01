//! A dictionary with hard-coded keys is an object in disguise: a misspelled key only fails at run
//! time.

use gdsyntax::ast::{Assignment, AstNode, CallExpr, DictExpr, Expr, Func, NameRef, Var};
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::expected_type::name_and_type;
use super::serialization::is_saved;
use super::walked::{is_walked, literals_around};
use super::{
    common_type, infer, is_container, is_object, is_returned, is_table_of_dicts, or_fractions,
    returns_any, text_keys, type_code,
};
use crate::context::{
    Context, called_name, code, enclosing_function, is_call_to, is_name, receiver, receiver_code,
    string_value, strip_self,
};
use crate::rules::{Finding, Rule, report};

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
    "set",
    "set_deferred",
    "set_meta",
    "set_metadata",
    "super",
];

/// Calls that turn a dictionary into data.
pub const EXPORTS: &[&str] = &[
    // What the network or `String` reads is data.
    "format",
    "put_var",
    "query_string_from_dict",
    "rpc",
    "rpc_id",
    "store_var",
    "stringify",
    "var_to_bytes",
    "var_to_str",
];

/// The engine or a plugin chose the format: `text.format({...})`, `JSON.stringify({...})`, or
/// `var data := {...}` followed by `file.store_var(data)`.
fn is_imposed(cx: &Context, d: &DictExpr) -> bool {
    let Some(parent) = outside_literals(d.syntax()) else {
        return false;
    };
    if parent.kind() != SyntaxKind::ARG_LIST {
        return is_exported(cx, &parent);
    }
    let Some(call) = parent.parent().and_then(CallExpr::cast) else {
        return false;
    };
    // `saved.append({...})`, then `JSON.stringify(saved)`.
    let fills_exported = || {
        is_call_to(&call, &["append", "push_back"])
            && receiver_code(&call).is_some_and(|list| is_name_exported(cx, d.syntax(), &list))
    };
    called_name(&call)
        .is_some_and(|n| !GIVEN_BACK.contains(&n.as_str()) && !cx.project.declares_function(&n))
        || fills_exported()
}

/// The variable becomes data in its function: `JSON.stringify(data)`, or
/// `file.store_var({"items": items})`.
pub fn is_exported(cx: &Context, holder: &SyntaxNode) -> bool {
    name_and_type(holder).is_some_and(|(name, _)| is_name_exported(cx, holder, name.text()))
}

fn is_name_exported(cx: &Context, place: &SyntaxNode, name: &str) -> bool {
    let Some(function) = enclosing_function(place) else {
        return false;
    };
    // Not `cx.calls`, which would read every call of the file for each dictionary.
    if !EXPORTS.iter().any(|name| cx.writes(name)) {
        return false;
    }
    let holders = holders(&function, name);
    function
        .descendants()
        .filter_map(CallExpr::cast)
        .filter(|call| is_call_to(call, EXPORTS))
        .filter(|call| enclosing_function(call.syntax()).as_ref() == Some(&function))
        .any(|call| {
            let mut names = call.syntax().descendants().filter_map(NameRef::cast);
            names.any(|n| {
                n.name()
                    .is_some_and(|token| holders.iter().any(|h| h == token.text()))
                    && outside_literals(n.syntax())
                        .and_then(|list| list.parent())
                        .as_ref()
                        == Some(call.syntax())
            })
        })
}

/// `name`, and what it goes into: `list.push_back(name)`, then `result.items = list`.
fn holders(function: &SyntaxNode, name: &str) -> Vec<String> {
    let is_in = |held: &[String], e: Option<Expr>| {
        matches!(e, Some(Expr::Name(n))
            if n.name().is_some_and(|token| held.iter().any(|h| h == token.text())))
    };
    let first_name = |e: Option<Expr>| e?.syntax().descendants().find_map(NameRef::cast)?.name();
    let mut held = vec![name.to_string()];
    let mut count = 0;
    while held.len() > count {
        count = held.len();
        for n in function.descendants() {
            let into = match n.kind() {
                SyntaxKind::CALL => CallExpr::cast(n)
                    .filter(|c| is_call_to(c, &["append", "push_back"]))
                    .filter(|c| is_in(&held, c.arguments().next()))
                    .and_then(|c| first_name(receiver(&c))),
                SyntaxKind::ASSIGNMENT => Assignment::cast(n)
                    .filter(|a| is_in(&held, a.value()))
                    .and_then(|a| first_name(a.target())),
                // `var copy := name`.
                SyntaxKind::VAR => Var::cast(n)
                    .filter(|v| is_in(&held, v.initializer()))
                    .and_then(|v| v.name()),
                _ => None,
            };
            if let Some(into) = into
                && !held.iter().any(|h| h == into.text())
            {
                held.push(into.text().to_string());
            }
        }
    }
    held
}

/// The first parent that is not a dictionary or a list: what an imposed one holds is imposed too.
fn outside_literals(node: &SyntaxNode) -> Option<SyntaxNode> {
    literals_around(node)
        .last()
        .as_ref()
        .unwrap_or(node)
        .parent()
}

/// `var d := {...}`, then `d.note = text` under an `if`, and `return d` as a `Dictionary`: a class
/// always has its fields, and the caller tells by `has` which ones are there.
fn gains_optional_keys(d: &DictExpr) -> bool {
    let variable = d.syntax().parent().and_then(Var::cast);
    let (Some(name), Some(function)) = (
        variable.and_then(|v| v.name()),
        enclosing_function(d.syntax()).and_then(Func::cast),
    ) else {
        return false;
    };
    let keys = text_keys(d);
    let is_new = |key: Option<String>| !keys.iter().any(|(k, _)| Some(k) == key.as_ref());
    let is_key_added =
        |n| Assignment::cast(n).is_some_and(|a| is_key_write(&a, name.text(), is_new));
    function
        .return_type()
        .is_some_and(|t| type_code(&t) == "Dictionary")
        && returns_any(function.syntax(), |e| is_name(&e, name.text()))
        && function
            .syntax()
            .descendants()
            .filter(|n| n.kind() == SyntaxKind::IF_STMT)
            .filter(|n| !n.text_range().contains_range(d.syntax().text_range()))
            .any(|n| n.descendants().any(is_key_added))
}

/// `d.key = ...` or `d["key"] = ...`, for such a key: `None` when it is computed.
fn is_key_write(a: &Assignment, name: &str, test: impl Fn(Option<String>) -> bool) -> bool {
    let is_ours = |e: Option<Expr>| e.is_some_and(|e| strip_self(&code(e.syntax())) == name);
    match a.target() {
        Some(Expr::Attribute(t)) => {
            test(t.name().map(|token| token.text().to_string())) && is_ours(t.base())
        }
        Some(Expr::Subscript(s)) => test(s.index().and_then(string_value)) && is_ours(s.base()),
        _ => false,
    }
}

/// Every later `d.key = ...` shows this type too. With `var x: int`, `d.x = 0.5` stores 0.
fn is_type_kept(cx: &Context, d: &DictExpr, key: &str, key_type: &str) -> bool {
    let variable = d.syntax().parent().and_then(Var::cast);
    let Some(name) = variable.and_then(|v| v.name()) else {
        return true;
    };
    let function = enclosing_function(d.syntax()).map(|f| f.text_range());
    let mut writes = cx
        .nodes::<Assignment>(SyntaxKind::ASSIGNMENT)
        .filter(|a| function.is_none_or(|f| f.contains_range(a.syntax().text_range())))
        .filter(|a| is_key_write(a, name.text(), |k| k.as_deref() == Some(key)));
    writes.all(|a| a.value().and_then(infer).as_deref() == Some(key_type))
}

/// `var d := {...}` or `d["x"] = {...}`, then `return d` as a `Dictionary`, in a file that writes
/// such data: `JSON.stringify(data)`.
fn is_part_of_saved(cx: &Context, d: &DictExpr) -> bool {
    if cx.calls(&["stringify", "store_var"]).next().is_none() {
        return false;
    }
    let holder = outside_literals(d.syntax());
    let name = holder.and_then(|h| match Var::cast(h.clone()) {
        Some(v) => v.name(),
        None => Assignment::cast(h)?
            .target()?
            .syntax()
            .descendants()
            .find_map(NameRef::cast)?
            .name(),
    });
    let function = enclosing_function(d.syntax()).and_then(Func::cast);
    name.zip(function).is_some_and(|(name, f)| {
        f.return_type()
            .is_some_and(|t| type_code(&t) == "Dictionary")
            && returns_any(f.syntax(), |e| is_name(&e, name.text()))
    })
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
            || is_saved(cx, &d)
            || is_part_of_saved(cx, &d)
            || gains_optional_keys(&d)
            || follows_another(cx, &d)
        {
            continue;
        }
        let keys = text_keys(&d);
        let names: Vec<String> = keys.iter().map(|(key, _)| format!("`{key}`")).collect();
        let fields: Vec<String> = keys
            .iter()
            .map(|(key, t)| match t {
                Some(t) if is_type_kept(cx, &d, key, t) => format!("`var {key}: {t}`"),
                _ => format!("`var {key}`"),
            })
            .collect();
        let table = common_type(d.entries().map(|e| e.value()))
            .filter(|t| !is_container(t) && !cx.project.is_before_4(4))
            .map(|t| format!("Dictionary[String, {t}]"))
            .map(|t| format!(", or if it is a table, declare `{t}`{}", or_fractions(&t)))
            .unwrap_or_default();
        // A table can still get a precise type, except where `for key in params:` reads it: the
        // keys are data, and the parameter is where to type them.
        if table.is_empty() && is_walked(cx, d.syntax(), |s| &s.walked_parameters)
            || is_walked(cx, d.syntax(), |s| &s.looped_parameters)
        {
            continue;
        }
        report(
            findings,
            d.syntax(),
            format!(
                "dictionary with fixed keys ({}): write a small class ({}, and a field for any key \
                 added later){table}",
                names.join(", "),
                fields.join(", ")
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::typing::returns;
    use crate::testing::{assert_marked, findings, messages, project_findings, run};
    use std::path::Path;

    #[test]
    fn marked_lines() {
        assert_marked(&RULE, include_str!("dictionary_as_object.gd"));
    }

    #[test]
    fn stays_quiet_when_the_list_becomes_json() {
        let source = "func publish(file: FileAccess) -> void:\n\tvar saved := []\n\tvar kept := []\n\tsaved.append(L)\n\tkept.append(L)\n\tkept.append(L.size())\n\tfile.store_line(JSON.stringify({\"version\": 1, \"saved\": saved, \"count\": kept.size()}))\n";
        let source = source.replace('L', "{\"a\": 1, \"b\": 2}");
        assert_eq!(findings(&RULE, &source), [5, 6]);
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
        // The function that builds it gives it to `JSON.stringify`.
        let source = "func f():\n\tvar d := {\"x\": L, \"y\": 1}\n\treturn d\nfunc g():\n\tsend(JSON.stringify(FUN(1)))\n";
        let source = source.replace('L', "{\"a\": 1, \"b\": 2}");
        for (call, lines) in [("f", vec![]), ("self.f", vec![]), ("h", vec![2, 2])] {
            let source = source.replace("FUN", call);
            assert_eq!(findings(&RULE, &source), lines, "{call}");
        }
        let private = source.replace("func f", "func _f").replace("FUN", "_f");
        assert_eq!(findings(&RULE, &private), []);
        // The variable of another function.
        let source = "func f():\n\tvar d := {\"a\": 1, \"b\": 2}\n\tsend(d)\nfunc g(d):\n\tJSON.stringify(d)\n";
        assert_eq!(findings(&RULE, source), [2]);
    }

    #[test]
    fn stays_quiet_when_the_keys_are_walked() {
        // `handle` walks the keys, `generate` only hands the dictionary over.
        let shader = r#"class_name Shaders
func generate(image, params: Dictionary) -> void:
	handle(params)
func handle(params: Dictionary) -> void:
	for key in params:
		material.set_shader_parameter(key, params[key])
func typed(d: Dictionary) -> void:
	pass
func tested(d) -> void:
	assert(d is Dictionary)
func looked_up(d) -> void:
	print(d.has("a"))
func emptied(d) -> void:
	d.erase("a")
func all(items) -> void:
	for item in items:
		pass
"#;
        let lines = |body: &str| -> Vec<usize> {
            let source = format!("func f(s):\n\t{body}\n");
            let source = source.replace('L', "{\"a\": s.a, \"b\": s.b}");
            let found = project_findings(&RULE, &[("a.gd", &source), ("b.gd", shader)]);
            found.into_iter().map(|(_, line)| line).collect()
        };
        for body in [
            "s.handle(L)",
            "s.generate(1, L)",
            "var p := L\n\ts.generate(1, p)",
            "var p := L\n\tfor k in p:\n\t\tset(k, p[k])",
            "var p := L\n\tfor k in p.keys():\n\t\tset(k, p[k])",
            // The function only accepts a dictionary.
            "s.typed(L)",
            "s.tested(L)",
            "s.looked_up(L)",
            "s.emptied(L)",
            "s.typed({\"x\": [L], \"y\": s})",
        ] {
            assert_eq!(lines(body), [], "{body}");
        }
        // Another parameter, a list of objects, and a table whose precise type can be written.
        assert_eq!(lines("s.generate(L, 1)"), [2]);
        assert_eq!(lines("s.all([L])"), [2]);
        // The keys are data, even where a typed table could be written.
        assert_eq!(lines("s.handle({\"a\": 1, \"b\": 2})"), []);
    }

    #[test]
    fn advice_keeps_fractions() {
        let message = &messages(&RULE, "var a := {\"x\": 1, \"y\": 2}\n")[0];
        let table = "`Dictionary[String, int]`, or `Dictionary[String, float]`";
        assert!(message.contains(table), "{message}");
    }

    #[test]
    fn stays_quiet_where_the_file_writes_data() {
        let source = |returned: &str, call: &str| {
            format!(
                "func collect() -> {returned}:\n\tvar d := {{\"at\": {{\"x\": 1, \"y\": 2}}}}\n\treturn d\nfunc write(data):\n\t{call}(data)\n"
            )
        };
        for call in ["JSON.stringify", "file.store_var"] {
            assert_eq!(findings(&RULE, &source("Dictionary", call)), []);
            assert_eq!(findings(&RULE, &source("City", call)), [2]);
        }
        assert_eq!(findings(&RULE, &source("Dictionary", "send")), [2]);
        let filled = "func collect() -> Dictionary:\n\tvar d := {}\n\td[\"at\"] = {\"x\": 1, \"y\": 2}\n\tl.append({\"x\": 1, \"y\": 2})\n\treturn d\nfunc write(d):\n\tJSON.stringify(d)\n";
        assert_eq!(findings(&RULE, filled), [4]);
    }

    #[test]
    fn advice_gives_a_type_only_when_every_write_agrees() {
        for (write, field) in [
            ("d.x = 3", "`var x: int`"),
            ("d.y = 0.5", "`var x: int`"),
            ("e.x = 0.5", "`var x: int`"),
            ("d.x = 0.5", "`var x`"),
            ("d[\"x\"] += step", "`var x`"),
        ] {
            let source =
                format!("func f(e, step):\n\tvar d := {{\"x\": 1, \"y\": \"a\"}}\n\t{write}\n");
            let message = &messages(&RULE, &source)[0];
            assert!(message.contains(field), "{write}: {message}");
        }
        let member = "var d := {\"x\": 1, \"y\": \"a\"}\nfunc f():\n\tself.d.x = 0.5\n";
        let message = &messages(&RULE, member)[0];
        assert!(message.contains("`var x`"), "{message}");
    }

    #[test]
    fn advice_before_godot_4_4_names_only_the_class() {
        let old = "config/features=PackedStringArray(\"4.3\")\n";
        let files = [
            ("a.gd", "var a := {\"x\": 1, \"y\": 2}\n"),
            ("project.godot", old),
        ];
        let (found, _) = run(&[&RULE], &files, Path::new(""));
        assert!(found[0].message.contains("small class"), "{found:?}");
        assert!(!found[0].message.contains("Dictionary["), "{found:?}");
    }

    #[test]
    fn stays_quiet_in_tests() {
        let source = "var a := {\"x\": 1, \"y\": 2}\n";
        assert_eq!(project_findings(&RULE, &[("test_a.gd", source)]), []);
    }

    #[test]
    fn stays_quiet_when_the_target_is_typed() {
        // Each line stores the same literal where a precise type is already written.
        let city = r#"class_name City
var price: Dictionary[String, int]
func _init(p: Dictionary[String, int] = {}) -> void:
	pass
func place(n: int, p: Dictionary[String, int]) -> void:
	pass
"#;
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
                r#"extends Base
var table: Dictionary[String, int]:
	get:
		return {{"a": 1, "b": 2}}
func here(p: Dictionary[String, int]) -> void:
	pass
func f(v) -> void:
	{line}
class Inner:
	func _init(p: Dictionary[String, int]) -> void:
		pass
class Other:
	func _init(p: Dictionary) -> void:
		pass
"#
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
        let source = r#"var table: Dictionary[String, int]
class C:
	var table: Dictionary
	func g() -> void:
		self.table = {"a": 1, "b": 2}
func f(v, bare: Dictionary) -> void:
	var table: Dictionary = {}
	table = {"a": 1, "b": 2}
	self.table = {"a": 1, "b": 2}
	v.price = {"a": 1, "b": 2}
	bare.merge({"a": 1, "b": 2})
	v.place({"a": 1, "b": 2})
	v.unknown = {"a": 1, "b": 2}
"#;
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
    }
    #[test]
    fn stays_quiet_when_the_data_travels_to_json() {
        let source = "func merge(file: FileAccess, result: Dictionary):\n\tvar list := []\n\tvar item := {\"a\": x, \"b\": y}\n\tlist.push_back(item)\n\tresult.items = list\n\tfile.store_string(JSON.stringify(result))\n";
        assert_eq!(findings(&RULE, source), []);
        let kept = source.replace("result.items = list", "result.items = other");
        assert_eq!(findings(&RULE, &kept), [3]);
    }
    #[test]
    fn a_namesake_that_walks_does_not_speak_for_the_callee() {
        let walker = "func apply(p):\n\tfor key in p:\n\t\tset(key, p[key])\n";
        let reader = "func apply(p):\n\tprint(p.a)\n";
        let lines = |a: &str, files: &[(&str, &str)]| {
            let mut all = vec![("a.gd", a), ("b.gd", walker)];
            all.extend_from_slice(files);
            let found = project_findings(&RULE, &all);
            found.into_iter().filter(|(f, _)| f == "a.gd").count()
        };
        let literal = "{\"a\": x, \"b\": y}";
        // The callee is known: this script, `self`, or a class.
        let own = format!(
            "func apply(p):\n\tprint(p.a)\nfunc f():\n\tapply({literal})\n\tself.apply({literal})\n"
        );
        assert_eq!(lines(&own, &[]), 2);
        let typed =
            format!("func f(r: Reader):\n\tr.apply({literal})\n\tReader.apply({literal})\n");
        let class = format!("class_name Reader\n{reader}");
        assert_eq!(lines(&typed, &[("c.gd", &class)]), 2);
        // Unknown: quiet only if all of them walk.
        let unknown = format!("func f(r):\n\tr.apply({literal})\n");
        assert_eq!(lines(&unknown, &[]), 0);
        assert_eq!(lines(&unknown, &[("c.gd", reader)]), 1);
    }

    #[test]
    fn stays_quiet_on_data_that_leaves_the_game() {
        for source in [
            "func f(p):\n\tp.rpc({\"a\": 1, \"b\": 2})\n",
            "func f(p):\n\tp.rpc_id(1, {\"a\": 1, \"b\": 2})\n",
            "func f(p):\n\tvar d := {\"a\": 1, \"b\": 2}\n\tp.rpc(d)\n",
            "func f():\n\tvar d := {\"a\": 1, \"b\": 2}\n\tprint(\"{a}\".format(d))\n",
        ] {
            assert_eq!(findings(&RULE, source), [], "{source}");
        }
    }

    #[test]
    fn does_not_claim_to_list_every_field() {
        let source = "func f(p):\n\tp.keep({\"a\": 1, \"b\": 2})\n\nfunc keep(d):\n\tpass\n";
        let found = messages(&RULE, source);
        assert!(found[0].contains("any key added later"), "{found:?}");
    }

    #[test]
    fn stays_quiet_when_the_dictionary_is_inferred_or_inherited() {
        let machine = (
            "machine.gd",
            "func transit(n, ctx: Dictionary = {}):\n\tpass\n",
        );
        let state = (
            "state.gd",
            "class_name State\nvar m\nfunc transit(n, arg := {}):\n\tm.transit(n, arg)\n",
        );
        let attack = (
            "attack.gd",
            "extends State\nfunc f():\n\ttransit(\"a\", {\"x\": 1, \"y\": \"b\"})\n",
        );
        assert_eq!(project_findings(&RULE, &[machine, state, attack]), []);
        let keeps = (
            "state.gd",
            "class_name State\nfunc transit(n, arg = null):\n\tpass\n",
        );
        let found = project_findings(&RULE, &[machine, keeps, attack]);
        assert_eq!(found, [("attack.gd".to_string(), 3)]);
    }

    #[test]
    fn stays_quiet_on_a_variable_on_the_way_to_json() {
        let source = "func f():\n\tvar d := {\"a\": 1, \"b\": \"x\"}\n\tvar w := d\n\treturn JSON.stringify(w)\n";
        assert_eq!(findings(&RULE, source), []);
        let other = "func f():\n\tvar d := {\"a\": 1, \"b\": \"x\"}\n\tvar w := d.a\n\treturn JSON.stringify(w)\n";
        assert_eq!(findings(&RULE, other), [2]);
    }

    #[test]
    fn finds_the_callee_from_the_declaration_in_scope() {
        let walker =
            "class_name Walker\nfunc take(d: Dictionary):\n\tfor key in d:\n\t\tprint(key)\n";
        let holder = "class_name Holder\nfunc take(d):\n\tpass\n";
        let user = "func c(x: Holder):\n\tpass\nfunc a(x: Walker):\n\tx.take({\"a\": 1, \"b\": 2, \"c\": 3})\n";
        let files = [
            ("walker.gd", walker),
            ("holder.gd", holder),
            ("user.gd", user),
        ];
        assert_eq!(project_findings(&RULE, &files), []);
    }
}

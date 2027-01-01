//! A parameter read by several hard-coded keys is an object in disguise: a misspelled key only
//! fails at run time.

use gdsyntax::ast::{AstNode, CallExpr, Expr, Func, LambdaExpr, Param, SubscriptExpr};
use gdsyntax::rowan::Direction;
use gdsyntax::{SyntaxKind, SyntaxNode};

use super::{
    enclosing_loose_virtual, is_foreign_callback, is_precise, serialization, shares_its_name,
    type_code, type_name,
};
use crate::context::{
    Context, call_with_argument, called_name, code, enclosing_function, is_call_to, is_name,
    is_only_written, receiver, string_value, strip_self,
};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "parameter-read-by-keys",
    skip_tests: false,
    check,
};

const MINIMUM: usize = 2;

/// The key of `name` that this node reads.
fn key_read(n: &SyntaxNode, name: &str, is_dictionary: bool) -> Option<String> {
    let is_ours = |e: Option<Expr>| e.is_some_and(|e| is_name(&e, name));
    match n.kind() {
        SyntaxKind::SUBSCRIPT => {
            let s = SubscriptExpr::cast(n.clone())?;
            (is_ours(s.base()) && !is_only_written(n)).then(|| string_value(s.index()?))?
        }
        SyntaxKind::CALL => {
            let call = CallExpr::cast(n.clone())?;
            (is_call_to(&call, &["get"]) && is_ours(receiver(&call)))
                .then(|| string_value(call.arguments().next()?))?
        }
        // `p.x` is a key only on a declared `Dictionary`, and `p.x()` never is.
        SyntaxKind::ATTRIBUTE if is_dictionary => {
            let Some(Expr::Attribute(a)) = Expr::cast(n.clone()) else {
                return None;
            };
            let is_called = n
                .parent()
                .and_then(CallExpr::cast)
                .is_some_and(|call| call.callee().is_some_and(|f| f.syntax() == n));
            (is_ours(a.base()) && !is_called && !is_only_written(n))
                .then(|| a.name().map(|token| token.text().to_string()))?
        }
        _ => None,
    }
}

/// Is this node in a lambda of `function` that has its own parameter of this name?
fn is_shadowed(n: &SyntaxNode, name: &str, function: &SyntaxNode) -> bool {
    n.ancestors()
        .take_while(|a| a != function)
        .filter(|a| a.kind() == SyntaxKind::LAMBDA)
        .any(|lambda| {
            let mut params = lambda.descendants().filter_map(Param::cast);
            params.any(|p| {
                p.name().is_some_and(|token| token.text() == name)
                    && enclosing_function(p.syntax()).as_ref() == Some(&lambda)
            })
        })
}

/// The distinct keys read, when there are enough of them to make an object.
pub fn keys_read(cx: &Context, p: &Param) -> Option<Vec<String>> {
    let declared = p.declared_type();
    let declared_name = declared.as_ref().map(type_name);
    if !matches!(
        declared_name.as_deref(),
        None | Some("Dictionary" | "Variant")
    ) || declared.is_some_and(|t| is_precise(&type_code(&t)))
        || serialization::enclosing_loader(cx, p.syntax()).is_some()
    {
        return None;
    }
    let name = p.name()?;
    let function = enclosing_function(p.syntax())?;
    let is_dictionary = declared_name.as_deref() == Some("Dictionary");
    let mut keys: Vec<String> = Vec::new();
    for n in function.descendants() {
        if let Some(key) = key_read(&n, name.text(), is_dictionary)
            && !is_shadowed(&n, name.text(), &function)
            && !keys.contains(&key)
        {
            keys.push(key);
        }
    }
    (keys.len() >= MINIMUM && enclosing_loose_virtual(p.syntax()).is_none()).then_some(keys)
}

/// `func set_state(d: Dictionary)` in a parent script: Godot refuses a class in the override.
fn is_type_inherited(cx: &Context, p: &Param) -> bool {
    let position = p.syntax().siblings(Direction::Prev).skip(1);
    let position = position.filter_map(Param::cast).count();
    serialization::overridden(cx, p.syntax())
        .and_then(|parent| parent.parameters.get(position))
        .is_some_and(Option::is_some)
}

/// Methods that a small class does not have.
const DICTIONARY_METHODS: &[&str] = &[
    "duplicate",
    "erase",
    "find_key",
    "has",
    "has_all",
    "is_empty",
    "keys",
    "merge",
    "merged",
    "size",
    "values",
];

/// `save(d)` or `d.duplicate()`: other code needs the dictionary itself.
fn is_used_whole(function: &SyntaxNode, name: &str) -> bool {
    let is_ours = |e: Expr| is_name(&e, name);
    let mut calls = function.descendants().filter_map(CallExpr::cast);
    calls.any(|call| {
        let is_log = called_name(&call).is_some_and(|n| n.starts_with("print"));
        !is_log && call.arguments().any(is_ours)
            || is_call_to(&call, DICTIONARY_METHODS) && receiver(&call).is_some_and(is_ours)
    })
}

/// Most of these keys may be missing: `d.get("a", 0)`. This is data from a file or a plugin, and a
/// class always has its fields.
fn are_optional(function: &SyntaxNode, name: &str, keys: &[String]) -> bool {
    let optional: Vec<String> = function
        .descendants()
        .filter_map(CallExpr::cast)
        .filter(|call| {
            is_call_to(call, &["get"])
                && call.arguments().count() == 2
                && receiver(call).is_some_and(|r| is_name(&r, name))
        })
        .filter_map(|call| string_value(call.arguments().next()?))
        .collect();
    keys.iter().filter(|key| optional.contains(key)).count() * 2 > keys.len()
}

/// Keys of `get_property_list()` and `get_method_list()`.
const ENGINE_KEYS: &[&str] = &[
    "args",
    "class_name",
    "default_args",
    "flags",
    "hint",
    "hint_string",
    "id",
    "name",
    "return",
    "type",
    "usage",
];

/// A property or a method as the engine describes it: one key that says so, or two that may.
fn are_engine_keys(keys: &[String]) -> bool {
    let count = |among: &[&str]| keys.iter().filter(|k| among.contains(&k.as_str())).count();
    keys.iter().all(|k| ENGINE_KEYS.contains(&k.as_str()))
        && (count(&["default_args", "hint_string", "usage"]) > 0
            || count(&["class_name", "flags", "hint"]) > 1)
}

/// `list.filter(f)`, `list.map(func(d): ...)`: the list decides what the parameter is.
fn is_run_by_a_list(cx: &Context, function: &SyntaxNode, p: &Param) -> bool {
    const METHODS: &[&str] = &[
        "all",
        "any",
        "bsearch_custom",
        "filter",
        "find_custom",
        "map",
        "reduce",
        "rfind_custom",
        "sort_custom",
    ];
    if function.kind() == SyntaxKind::LAMBDA {
        return call_with_argument(function).is_some_and(|c| is_call_to(&c, METHODS));
    }
    let Some(name) = Func::cast(function.clone()).and_then(|f| f.name()) else {
        return false;
    };
    // `f`, `self.f`, or `f.bind(x)` whose last parameters come from `bind`, not from the list.
    let siblings = p.syntax().siblings(Direction::Next).skip(1);
    let after = siblings.filter_map(Param::cast).count();
    let is_ours = |e: Expr| {
        let bound = match &e {
            Expr::Call(c) if is_call_to(c, &["bind"]) => Some((receiver(c), c.arguments().count())),
            _ => None,
        };
        let (function, count) = match bound {
            Some((function, count)) => (function, count),
            None => (Some(e), 0),
        };
        after >= count && function.is_some_and(|f| strip_self(&code(f.syntax())) == name.text())
    };
    cx.calls(METHODS).any(|c| c.arguments().any(is_ours))
}

/// `list.sort_custom(func(a, b): ...)`, or a lambda that compares two values: the list decides what
/// they are.
fn is_comparator(function: &SyntaxNode) -> bool {
    let Some(lambda) = LambdaExpr::cast(function.clone()) else {
        return false;
    };
    let is_pair = lambda.params().is_some_and(|l| l.params().count() == 2);
    let gives_bool = lambda
        .return_type()
        .is_some_and(|t| type_name(&t) == "bool");
    let sorts = call_with_argument(function)
        .is_some_and(|call| is_call_to(&call, &["sort_custom", "bsearch_custom"]));
    is_pair && (gives_bool || sorts)
}

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for p in cx.nodes::<Param>(SyntaxKind::PARAM) {
        let (Some(keys), Some(name)) = (keys_read(cx, &p), p.name()) else {
            continue;
        };
        let Some(function) = enclosing_function(p.syntax()) else {
            continue;
        };
        let name = name.text();
        if is_comparator(&function)
            || is_run_by_a_list(cx, &function, &p)
            || are_engine_keys(&keys)
            || is_foreign_callback(cx, &function)
            || is_type_inherited(cx, &p)
            || shares_its_name(cx, p.syntax())
            || is_used_whole(&function, name)
            || are_optional(&function, name, &keys)
        {
            continue;
        }
        let quoted: Vec<String> = keys.iter().map(|key| format!("`\"{key}\"`")).collect();
        report(
            findings,
            p.syntax(),
            format!(
                "`{name}` is read by the keys {}: make it a small typed class and read \
                 `{name}.{}`",
                quoted.join(", "),
                keys.first().map_or("", String::as_str)
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{assert_marked, findings, project_findings};

    #[test]
    fn marked_lines() {
        assert_marked(&RULE, include_str!("parameter_read_by_keys.gd"));
    }

    #[test]
    fn handler() {
        let source = |signal: &str| {
            format!(
                "signal bought(d: Dictionary)\nvar purchases_updated: int\nfunc _ready():\n\tshop.{signal}.connect(on_bought)\n\
                 func on_bought(d: Dictionary):\n\tprint(d.id, d.price)\n"
            )
        };
        assert_eq!(findings(&RULE, &source("bought")), [5]);
        // A plugin chose this format.
        assert_eq!(findings(&RULE, &source("purchases_updated")), []);
    }

    #[test]
    fn a_lambda_parameter_hides_the_outer_one() {
        let source = "func f(p: Dictionary):\n\tvar g := func(\n\t\tp: Dictionary\n\t):\n\t\tprint(p[\"a\"], p[\"b\"])\n\tg.call(p)\n";
        assert_eq!(findings(&RULE, source), [3]);
    }
    #[test]
    fn stays_quiet_when_scripts_share_a_method_called_on_any_object() {
        let state = "func enter(ctx: Dictionary):\n\tprint(ctx.a, ctx.b)\n";
        let lines = |other: &str, call: &str| {
            let machine = format!("func go(state):\n\t{call}\n");
            let files = [("a.gd", state), ("b.gd", other), ("c.gd", &machine)];
            let dictionary = &crate::rules::typing::annotations::UNTYPED_DICTIONARY;
            [&RULE, dictionary].map(|rule| {
                let found = project_findings(rule, &files);
                found.iter().filter(|(file, _)| file == "a.gd").count()
            })
        };
        let namesake = "func enter(ctx):\n\tpass\n";
        assert_eq!(lines(namesake, "state.enter({})"), [0, 0]);
        // Only one script has it, or nothing calls it through an object.
        assert_eq!(lines("func leave():\n\tpass\n", "state.enter({})"), [1, 0]);
        assert_eq!(lines(namesake, "enter({})"), [1, 0]);
        // A static function is called on its class, whose type is known.
        let files = [
            ("a.gd", "static func parse(d: Dictionary):\n\tpass\n"),
            (
                "b.gd",
                "func parse():\n\tpass\nfunc go(json):\n\tjson.parse()\n",
            ),
        ];
        let dictionary = &crate::rules::typing::annotations::UNTYPED_DICTIONARY;
        assert_eq!(project_findings(dictionary, &files).len(), 1);
        let plain = "func enter(ctx: Dictionary):\n\tpass\n";
        let files = [("a.gd", plain), ("b.gd", "func go(s):\n\ts.enter({})\n")];
        let dictionary = &crate::rules::typing::annotations::UNTYPED_DICTIONARY;
        assert_eq!(project_findings(dictionary, &files).len(), 1);
    }
    #[test]
    fn stays_quiet_when_the_caller_of_a_callback_chooses_the_dictionary() {
        let body = "\tprint(d[\"a\"], d[\"b\"])\n\treturn true\n";
        for call in ["l.filter(keep)", "l.map(self.keep)", "l.sort_custom(keep)"] {
            let source = format!("func keep(d: Dictionary):\n{body}func f(l):\n\t{call}\n");
            assert_eq!(findings(&RULE, &source), [], "{call}");
        }
        let source = "func f(l):\n\tl.map(func(d): return [d[\"a\"], d[\"b\"]])\n";
        assert_eq!(findings(&RULE, source), []);
        // Called by name, or stored.
        for call in ["keep(l)", "l.append(keep)", "l.filter(other)"] {
            let source = format!("func keep(d: Dictionary):\n{body}func f(l):\n\t{call}\n");
            assert_eq!(findings(&RULE, &source), [1], "{call}");
        }
    }

    #[test]
    fn stays_quiet_on_the_keys_of_the_engine() {
        let source = |a: &str, b: &str| format!("func f(d):\n\tprint(d[\"{a}\"], d[\"{b}\"])\n");
        for (a, b) in [
            ("name", "usage"),
            ("class_name", "flags"),
            ("default_args", "name"),
        ] {
            assert_eq!(findings(&RULE, &source(a, b)), [], "{a} {b}");
        }
        // `name` and `type` alone could be anyone's, and another key is not the engine's.
        for (a, b) in [("name", "type"), ("usage", "price")] {
            assert_eq!(findings(&RULE, &source(a, b)), [1], "{a} {b}");
        }
    }
    #[test]
    fn a_namesake_that_cannot_take_the_call_does_not_count() {
        let state = "func enter(ctx: Dictionary):\n\tprint(ctx.a, ctx.b)\n";
        let lines = |namesake: &str| {
            let files = [
                ("a.gd", state),
                ("b.gd", namesake),
                ("c.gd", "func go(s):\n\ts.enter({})\n"),
            ];
            let found = project_findings(&RULE, &files);
            found.iter().filter(|(file, _)| file == "a.gd").count()
        };
        assert_eq!(lines("func enter():\n\tpass\n"), 1);
        assert_eq!(lines("func enter(a, b):\n\tpass\n"), 1);
        assert_eq!(lines("func enter(a, b = 1):\n\tpass\n"), 0);
    }

    #[test]
    fn reports_the_bound_parameters_of_a_callback() {
        let lines = |params: &str, call: &str| {
            let source = format!(
                "func keep({params}):\n\tprint(c[\"a\"], c[\"b\"])\nfunc f(l, x):\n\t{call}\n"
            );
            findings(&RULE, &source)
        };
        assert_eq!(lines("v, c: Dictionary", "l.filter(keep.bind(x))"), [1]);
        assert_eq!(lines("c: Dictionary, v", "l.filter(keep.bind(x))"), [0; 0]);
        assert_eq!(lines("v, c: Dictionary", "l.filter(keep)"), [0; 0]);
    }

    #[test]
    fn reports_keys_the_engine_may_not_have_chosen() {
        let lines = |a: &str, b: &str| {
            let source = format!("func f(d):\n\tprint(d[\"{a}\"], d[\"{b}\"])\n");
            findings(&RULE, &source)
        };
        for (a, b) in [("class_name", "name"), ("flags", "id"), ("hint", "type")] {
            assert_eq!(lines(a, b), [1], "{a} {b}");
        }
        for (a, b) in [("class_name", "hint"), ("hint_string", "type")] {
            assert_eq!(lines(a, b), [0; 0], "{a} {b}");
        }
    }
}

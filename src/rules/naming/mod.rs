//! The naming rules of the GDQuest linter, with the same names and a few more accepted cases.

use gdsyntax::ast::{
    ClassName, Const, Enum, EnumValue, Expr, ForStmt, Func, ParamList, Signal, Var,
};
use gdsyntax::{SyntaxKind, SyntaxToken};

use super::{Finding, Rule};
use crate::context::{Context, is_call_to};
use crate::project::{Declaration, Kind};

const FUNCTION: Rule = Rule {
    name: "function-name",
    skip_tests: false,
    check: function,
};
const CLASS: Rule = Rule {
    name: "class-name",
    skip_tests: false,
    check: class,
};
const SIGNAL: Rule = Rule {
    name: "signal-name",
    skip_tests: false,
    check: signal,
};
const VARIABLE: Rule = Rule {
    name: "variable-name",
    skip_tests: false,
    check: variable,
};
const ARGUMENT: Rule = Rule {
    name: "function-argument-name",
    skip_tests: false,
    check: argument,
};
const LOOP_VARIABLE: Rule = Rule {
    name: "loop-variable-name",
    skip_tests: false,
    check: loop_variable,
};
const ENUM: Rule = Rule {
    name: "enum-name",
    skip_tests: false,
    check: enumeration,
};
const ENUM_MEMBER: Rule = Rule {
    name: "enum-member-name",
    skip_tests: false,
    check: enum_member,
};
const CONSTANT: Rule = Rule {
    name: "constant-name",
    skip_tests: false,
    check: constant,
};

pub const RULES: &[Rule] = &[
    FUNCTION,
    CLASS,
    SIGNAL,
    VARIABLE,
    ARGUMENT,
    LOOP_VARIABLE,
    ENUM,
    ENUM_MEMBER,
    CONSTANT,
];

fn function(cx: &Context, findings: &mut Vec<Finding>) {
    for f in cx.nodes::<Func>(SyntaxKind::FUNC) {
        judge(cx, findings, f.name(), snake, |name| {
            let scene = if cx.project.mentions(name).scenes > 0 {
                ", and in the scene that connects it"
            } else {
                ""
            };
            format!("function `{name}`: name it in snake_case{scene}")
        });
    }
}

fn class(cx: &Context, findings: &mut Vec<Finding>) {
    for c in cx.nodes::<ClassName>(SyntaxKind::CLASS_NAME) {
        judge(cx, findings, c.name(), pascal, |name| {
            format!("class `{name}`: name it in PascalCase")
        });
    }
}

fn signal(cx: &Context, findings: &mut Vec<Finding>) {
    for s in cx.nodes::<Signal>(SyntaxKind::SIGNAL) {
        judge(cx, findings, s.name(), snake, |name| {
            format!("signal `{name}`: name it in snake_case")
        });
    }
}

fn variable(cx: &Context, findings: &mut Vec<Finding>) {
    for v in cx.nodes::<Var>(SyntaxKind::VAR) {
        judge(
            cx,
            findings,
            v.name(),
            |name| snake(name) || pascal(name) && holds_class(v.initializer()),
            |name| format!("variable `{name}`: name it in snake_case"),
        );
    }
}

fn argument(cx: &Context, findings: &mut Vec<Finding>) {
    for f in cx.nodes::<Func>(SyntaxKind::FUNC) {
        // Like GDQuest: skip the constructor and `...rest`.
        if f.name().is_some_and(|n| n.text() == "_init") {
            continue;
        }
        for p in f.params().iter().flat_map(ParamList::params) {
            if !p.is_rest() {
                judge(cx, findings, p.name(), snake, |name| {
                    format!("argument `{name}`: name it in snake_case")
                });
            }
        }
    }
}

fn loop_variable(cx: &Context, findings: &mut Vec<Finding>) {
    for for_stmt in cx.nodes::<ForStmt>(SyntaxKind::FOR_STMT) {
        judge(cx, findings, for_stmt.variable(), snake, |name| {
            format!("loop variable `{name}`: name it in snake_case")
        });
    }
}

fn enumeration(cx: &Context, findings: &mut Vec<Finding>) {
    for e in cx.nodes::<Enum>(SyntaxKind::ENUM) {
        judge(
            cx,
            findings,
            e.name(),
            |name| pascal(name.trim_start_matches('_')),
            |name| format!("enum `{name}`: name it in PascalCase"),
        );
    }
}

fn enum_member(cx: &Context, findings: &mut Vec<Finding>) {
    for v in cx.nodes::<EnumValue>(SyntaxKind::ENUM_VALUE) {
        judge(cx, findings, v.name(), constant_case, |name| {
            format!("enum member `{name}`: name it in CONSTANT_CASE")
        });
    }
}

fn constant(cx: &Context, findings: &mut Vec<Finding>) {
    for c in cx.nodes::<Const>(SyntaxKind::CONST) {
        judge(
            cx,
            findings,
            c.name(),
            |name| {
                constant_case(name.trim_start_matches('_'))
                    || pascal(name) && holds_class(c.initializer())
            },
            |name| format!("constant `{name}`: name it in CONSTANT_CASE"),
        );
    }
}

/// Reports the name if `is_valid` refuses it, where it is written.
fn judge(
    cx: &Context,
    findings: &mut Vec<Finding>,
    token: Option<SyntaxToken>,
    is_valid: impl Fn(&str) -> bool,
    message: impl Fn(&str) -> String,
) {
    // `__` says that the value is not used.
    if let Some(token) = token
        && token.text().contains(|c| c != '_')
        && !is_valid(token.text())
    {
        let offset = token.text_range().start().into();
        // Local names are not declarations.
        let member = cx.declarations().iter().find(|d| d.offset == offset);
        if member.is_some_and(|d| is_reached_by_name(cx, d)) {
            return;
        }
        findings.push(Finding {
            fix: Vec::new(),
            offset,
            message: message(token.text()),
        });
    }
}

/// Renaming this member may break, without an error, code that does not show its type:
/// `o.get("Speed")`, the `Speed = 3` of a scene, or `shape.name` for several shapes.
fn is_reached_by_name(cx: &Context, d: &Declaration) -> bool {
    match d.kind {
        Kind::Class | Kind::Enum => false,
        Kind::EnumMember => cx.project.is_in_data(&d.name),
        // Nobody reads a constant by a string, and a private member belongs to one class.
        _ => {
            d.kind != Kind::Constant && cx.project.is_in_data(&d.name)
                || !d.name.starts_with('_')
                    && cx
                        .project
                        .script(cx.file)
                        .is_some_and(|s| cx.project.is_shared(s, d))
        }
    }
}

/// The value is a class, an enum or a scene, and a name like `Direction` says so: `preload(...)`,
/// `load(...)`, or a path such as `Enums.Direction`.
fn holds_class(value: Option<Expr>) -> bool {
    let name = match value {
        Some(Expr::Preload(_)) => return true,
        Some(Expr::Call(call)) => {
            return matches!(call.callee(), Some(Expr::Name(_))) && is_call_to(&call, &["load"]);
        }
        Some(Expr::Attribute(a)) => a.name(),
        Some(Expr::Name(n)) => n.name(),
        _ => None,
    };
    // `Vector2.ZERO` is a value.
    name.is_some_and(|n| pascal(n.text()) && !constant_case(n.text()))
}

/// `snake_case`, with or without leading `_`. Godot accepts accents and any alphabet.
fn snake(name: &str) -> bool {
    !name.contains(char::is_uppercase)
}

/// `CONSTANT_CASE`, without leading `_`.
fn constant_case(name: &str) -> bool {
    !name.starts_with('_') && !name.contains(char::is_lowercase)
}

pub(super) fn pascal(name: &str) -> bool {
    !name.starts_with(char::is_lowercase) && !name.contains('_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{findings, run};
    use std::path::Path;

    /// Each faulty source gives one finding, on the line written before it; each clean one none.
    fn check_cases(rule: &Rule, faulty: &[(usize, &str)], clean: &[&str]) {
        for (line, source) in faulty {
            assert_eq!(findings(rule, source), [*line], "should report: {source}");
        }
        for source in clean {
            assert_eq!(
                findings(rule, source),
                Vec::<usize>::new(),
                "should stay quiet: {source}"
            );
        }
    }

    #[test]
    fn functions() {
        check_cases(
            &FUNCTION,
            &[
                (1, "func DoIt():\n\tpass\n"),
                (1, "func _on_Button_pressed():\n\tpass\n"),
                (2, "class A:\n\tstatic func doA():\n\t\tpass\n"),
                (1, "func Évaluate():\n\tpass\n"),
            ],
            &[
                "func do_it2():\n\tpass\n",
                "func __private():\n\tpass\n",
                "func évaluate():\n\tpass\n",
                "func _init():\n\tpass\n",
                "var f := func Name(): pass\n",
            ],
        );
    }

    /// The editor does not rename the method of a connection.
    #[test]
    fn function_connected_in_a_scene() {
        let scene =
            "[connection signal=\"pressed\" from=\"B\" to=\".\" method=\"_on_B_pressed\"]\n";
        let source = "func _on_B_pressed():\n\tpass\nfunc Other():\n\tpass\n";
        let files = [("a.gd", source), ("a.tscn", scene)];
        let (found, _) = run(&[&FUNCTION], &files, Path::new(""));
        let mentions_scene = found.iter().map(|d| d.message.contains("in the scene"));
        assert_eq!(mentions_scene.collect::<Vec<_>>(), [true, false]);
    }

    /// Renaming it breaks what reaches it by its name, without an error.
    #[test]
    fn members_reached_by_name() {
        let source = "@export var Speed := 1\nfunc f():\n\tvar Speed := 2\n";
        for (path, text, lines) in [
            ("b.gd", "var x = o.get(\"Speed\")\n", vec![3]),
            ("b.gd", "var x = {&\"Speed\": 1}\n", vec![3]),
            ("b.tscn", "[node name=\"A\"]\nSpeed = 3\n", vec![3]),
            ("b.gd", "var x = \"Speed of light\"\n", vec![1, 3]),
            ("b.tscn", "[node name=\"Speed\"]\n", vec![1, 3]),
        ] {
            let (found, _) = run(
                &[&VARIABLE],
                &[("a.gd", source), (path, text)],
                Path::new(""),
            );
            let found: Vec<_> = found.into_iter().map(|d| d.line).collect();
            assert_eq!(found, lines, "{text}");
        }
    }

    /// `shape.name` reads either class.
    #[test]
    fn constants_shared_by_sibling_classes() {
        let base = ("base.gd", "class_name Shape\nextends RefCounted\n");
        let line = ("line.gd", "extends Shape\nconst name = \"line\"\n");
        for (sibling, count) in [
            ("extends Shape\nvar name: String\n", 0),
            ("extends RefCounted\nvar name: String\n", 1),
            ("extends Shape\nvar title: String\n", 1),
            ("var x := \"name\"\n", 1),
        ] {
            let files = [base, line, ("other.gd", sibling)];
            let (found, _) = run(&[&CONSTANT], &files, Path::new(""));
            assert_eq!(found.len(), count, "{sibling}");
        }
        let inner = "class Line:\n\tconst name = 1\nclass Arc:\n\tconst name = 2\n";
        assert_eq!(findings(&CONSTANT, inner), []);
        let handlers = "class A:\n\tfunc _on_B():\n\t\tpass\nclass B:\n\tfunc _on_B():\n\t\tpass\n";
        assert_eq!(findings(&FUNCTION, handlers), [2, 5]);
    }

    #[test]
    fn classes() {
        check_cases(
            &CLASS,
            &[(1, "class_name my_city\n"), (1, "class_name My_City\n")],
            &["class_name MyCity2\n", "class inner:\n\tpass\n"],
        );
    }

    #[test]
    fn signals() {
        check_cases(
            &SIGNAL,
            &[(1, "signal Done\n")],
            &["signal done(A)\n", "signal _done\n"],
        );
    }

    #[test]
    fn variables() {
        check_cases(
            &VARIABLE,
            &[
                (1, "var myVar = 1\n"),
                (1, "@export var Speed := 1\n"),
                (1, "@onready var Child = $A\n"),
                (1, "static var A := 1\n"),
                (2, "func f():\n\tvar Local := 1\n"),
                (1, "var MY_SCENE = load(\"a\")\n"),
                (1, "var Scene = load(\"a\").instantiate()\n"),
                (1, "var Scene = x.load(\"a\")\n"),
                (1, "var _Scene = preload(\"a\")\n"),
            ],
            &[
                "var my_var = 1\n",
                "var _x2 := 1\n",
                "var Scene = load(\"a\")\n",
                "var Scene := preload(\"a\")\n",
                "var été := 1\n",
                "var DiffTool = Utils.DiffTool\n",
                "func f(x):\n\tmatch x:\n\t\tvar Other:\n\t\t\tpass\n",
            ],
        );
    }

    #[test]
    fn arguments() {
        check_cases(
            &ARGUMENT,
            &[
                (1, "func f(City):\n\tpass\n"),
                (1, "func f(a, B: int):\n\tpass\n"),
                (1, "func f(myCity := 1):\n\tpass\n"),
            ],
            &[
                "func f(city, _v: int, w = 1):\n\tpass\n",
                "func f(__):\n\tpass\n",
                "func _init(A):\n\tpass\n",
                "func f(...Rest):\n\tpass\n",
                "signal s(A)\n",
                "var f := func(A): pass\n",
                "var x:\n\tset(V):\n\t\tx = V\n",
            ],
        );
    }

    #[test]
    fn loop_variables() {
        check_cases(
            &LOOP_VARIABLE,
            &[
                (2, "func f(l):\n\tfor V in l:\n\t\tpass\n"),
                (2, "func f(l):\n\tfor myV: int in l:\n\t\tpass\n"),
            ],
            &[
                "func f(l):\n\tfor v: int in l:\n\t\tpass\n",
                "func f(l):\n\tfor _v in l:\n\t\tpass\n",
                "func f(l):\n\tfor __ in l:\n\t\tpass\n",
            ],
        );
    }

    #[test]
    fn enums() {
        check_cases(
            &ENUM,
            &[
                (1, "enum state { A }\n"),
                (1, "enum STATE_X { A }\n"),
                (1, "enum _state { A }\n"),
            ],
            &["enum State { a }\n", "enum { a }\n", "enum _State { a }\n"],
        );
    }

    #[test]
    fn enum_members() {
        check_cases(
            &ENUM_MEMBER,
            &[
                (1, "enum E { a }\n"),
                (1, "enum { A, _B }\n"),
                (1, "enum { Ab = 2 }\n"),
            ],
            &["enum e { A, B_2 = 3 }\n", "enum E {}\n"],
        );
    }

    #[test]
    fn constants() {
        check_cases(
            &CONSTANT,
            &[
                (1, "const limit = 1\n"),
                (1, "const Limit = 1\n"),
                (1, "const Down = Enums.Direction.DOWN\n"),
                (1, "const direction = Enums.Direction\n"),
                (1, "const scene = preload(\"a\")\n"),
                (1, "const Scene = preload(\"a\").CONSTANT\n"),
                (2, "func f():\n\tconst local = 1\n"),
            ],
            &[
                "const LIMIT = 1\n",
                "const _LIMIT_2 := 1\n",
                "const Scene = preload(\"a\")\n",
                "const SCENE := preload(\"a\")\n",
                "const Direction = Enums.Direction\n",
                "const Alias = City\n",
                "const ÉTÉ = 1\n",
            ],
        );
    }
}

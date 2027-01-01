//! The naming rules of the GDQuest linter, with the same names and the same cases.

use gdsyntax::ast::{
    ClassName, Const, Enum, EnumValue, Expr, ForStmt, Func, ParamList, Signal, Var,
};
use gdsyntax::{SyntaxKind, SyntaxToken};

use super::{Finding, Rule};
use crate::context::Context;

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
        judge(findings, f.name(), snake, |name| {
            format!("function `{name}`: name it in snake_case")
        });
    }
}

fn class(cx: &Context, findings: &mut Vec<Finding>) {
    for c in cx.nodes::<ClassName>(SyntaxKind::CLASS_NAME) {
        judge(findings, c.name(), pascal, |name| {
            format!("class `{name}`: name it in PascalCase")
        });
    }
}

fn signal(cx: &Context, findings: &mut Vec<Finding>) {
    for s in cx.nodes::<Signal>(SyntaxKind::SIGNAL) {
        judge(findings, s.name(), snake, |name| {
            format!("signal `{name}`: name it in snake_case")
        });
    }
}

fn variable(cx: &Context, findings: &mut Vec<Finding>) {
    for v in cx.nodes::<Var>(SyntaxKind::VAR) {
        // A variable holding a script or a scene may be named like a class.
        let loaded = match v.initializer() {
            Some(Expr::Preload(_)) => true,
            Some(Expr::Call(call)) => matches!(
                call.callee(),
                Some(Expr::Name(n)) if n.name().is_some_and(|token| token.text() == "load")
            ),
            _ => false,
        };
        judge(
            findings,
            v.name(),
            |name| snake(name) || loaded && pascal(name),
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
                judge(findings, p.name(), snake, |name| {
                    format!("argument `{name}`: name it in snake_case")
                });
            }
        }
    }
}

fn loop_variable(cx: &Context, findings: &mut Vec<Finding>) {
    for for_stmt in cx.nodes::<ForStmt>(SyntaxKind::FOR_STMT) {
        // A lone `_` needs no exception: Godot refuses `for _ in`.
        judge(findings, for_stmt.variable(), snake, |name| {
            format!("loop variable `{name}`: name it in snake_case")
        });
    }
}

fn enumeration(cx: &Context, findings: &mut Vec<Finding>) {
    for e in cx.nodes::<Enum>(SyntaxKind::ENUM) {
        judge(findings, e.name(), pascal, |name| {
            format!("enum `{name}`: name it in PascalCase")
        });
    }
}

fn enum_member(cx: &Context, findings: &mut Vec<Finding>) {
    for v in cx.nodes::<EnumValue>(SyntaxKind::ENUM_VALUE) {
        judge(findings, v.name(), constant_case, |name| {
            format!("enum member `{name}`: name it in CONSTANT_CASE")
        });
    }
}

fn constant(cx: &Context, findings: &mut Vec<Finding>) {
    for c in cx.nodes::<Const>(SyntaxKind::CONST) {
        // `preload` only, not `load`: GDQuest's choice.
        let loaded = matches!(c.initializer(), Some(Expr::Preload(_)));
        judge(
            findings,
            c.name(),
            |name| constant_case(name.trim_start_matches('_')) || loaded && pascal(name),
            |name| format!("constant `{name}`: name it in CONSTANT_CASE"),
        );
    }
}

/// Reports the name if `is_valid` refuses it, where it is written.
fn judge(
    findings: &mut Vec<Finding>,
    token: Option<SyntaxToken>,
    is_valid: impl Fn(&str) -> bool,
    message: impl Fn(&str) -> String,
) {
    if let Some(token) = token
        && !is_valid(token.text())
    {
        findings.push(Finding {
            offset: token.text_range().start().into(),
            message: message(token.text()),
        });
    }
}

/// `snake_case`, with or without leading `_`.
fn snake(name: &str) -> bool {
    let name = name.trim_start_matches('_');
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `CONSTANT_CASE`, without leading `_`.
fn constant_case(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

pub(super) fn pascal(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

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
                (1, "func évaluate():\n\tpass\n"),
            ],
            &[
                "func do_it2():\n\tpass\n",
                "func __private():\n\tpass\n",
                "func _init():\n\tpass\n",
                "var f := func Name(): pass\n",
            ],
        );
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
                (2, "func f(l):\n\tfor __ in l:\n\t\tpass\n"),
            ],
            &[
                "func f(l):\n\tfor v: int in l:\n\t\tpass\n",
                "func f(l):\n\tfor _v in l:\n\t\tpass\n",
            ],
        );
    }

    #[test]
    fn enums() {
        check_cases(
            &ENUM,
            &[(1, "enum state { A }\n"), (1, "enum STATE_X { A }\n")],
            &["enum State { a }\n", "enum { a }\n"],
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
                (1, "const Scene = load(\"a\")\n"),
                (1, "const scene = preload(\"a\")\n"),
                (1, "const Scene = preload(\"a\").CONSTANT\n"),
                (2, "func f():\n\tconst local = 1\n"),
            ],
            &[
                "const LIMIT = 1\n",
                "const _LIMIT_2 := 1\n",
                "const Scene = preload(\"a\")\n",
                "const SCENE := preload(\"a\")\n",
            ],
        );
    }
}

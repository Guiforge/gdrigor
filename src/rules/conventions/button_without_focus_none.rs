//! A button that takes the focus steals Tab, Enter and Space from the game.

use gdsyntax::SyntaxNode;
use gdsyntax::ast::{Assignment, AstNode, CallExpr, Expr};

use crate::context::{Context, code, receiver_code, start};
use crate::rules::conventions::{configured_later, member_of};
use crate::rules::{Finding, Rule};

pub const RULE: Rule = Rule {
    name: "button-without-focus-none",
    skip_tests: true,
    check,
};

// `CheckBox` is left out on purpose: it is often set up by the theme or when added.
const BUTTONS: [&str; 7] = [
    "Button",
    "CheckButton",
    "OptionButton",
    "MenuButton",
    "LinkButton",
    "TextureButton",
    "HSlider",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for call in cx.calls(&["new"]) {
        let Some(kind) = receiver_code(&call).filter(|r| BUTTONS.contains(&r.as_str())) else {
            continue;
        };
        if configured_later(cx, &call, disables_focus) {
            continue;
        }
        findings.push(Finding {
            offset: start(call.syntax()),
            message: format!("new `{kind}` takes focus: set `focus_mode = Control.FOCUS_NONE`"),
        });
    }
}

fn disables_focus(node: SyntaxNode, button: &str) -> bool {
    let is_focus_none =
        |e: Option<Expr>| e.is_some_and(|v| code(v.syntax()).ends_with("FOCUS_NONE"));
    if let Some(a) = Assignment::cast(node.clone()) {
        member_of(a.target(), button).as_deref() == Some("focus_mode") && is_focus_none(a.value())
    } else {
        CallExpr::cast(node).is_some_and(|c| {
            member_of(c.callee(), button).as_deref() == Some("set_focus_mode")
                && is_focus_none(c.arguments().next())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::findings;

    #[test]
    fn reports() {
        let source = "var member := Button.new()\n\nfunc f():\n\tvar b := OptionButton.new()\n\
                      \tb.text = \"a\"\n\tadd_child(HSlider.new())\n\tvar c := Button.new()\n\
                      \tc.focus_mode = Control.FOCUS_ALL\n\
                      \nfunc g():\n\tvar b := Button.new()\n\tother.focus_mode = Control.FOCUS_NONE\n\
                      \nfunc h():\n\tvar d := Button.new()\n\nfunc i(d: Button):\n\
                      \td.focus_mode = Control.FOCUS_NONE\n";
        assert_eq!(findings(&RULE, source), [1, 4, 6, 7, 11, 15]);
    }

    #[test]
    fn stays_quiet() {
        for source in [
            "var member := Button.new()\nvar other: Button\n\nfunc _ready():\n\
             \tmember.focus_mode = Control.FOCUS_NONE\n\tother = Button.new()\n\
             \nfunc f():\n\tvar b := CheckButton.new()\n\tb.text = \"a\"\n\
             \tb.focus_mode = Control.FOCUS_NONE\n\tvar c := CheckBox.new()\n\
             \tvar s := SpinBox.new()\n\tvar l := LineEdit.new()\n\
             \nfunc g():\n\tother.focus_mode = Control.FOCUS_NONE\n",
            "func f():\n\tself.b = Button.new()\n\tb.focus_mode = Control.FOCUS_NONE\n",
            "func f():\n\tvar c := Button.new()\n\tc.set_focus_mode(Control.FOCUS_NONE)\n",
        ] {
            assert_eq!(findings(&RULE, source), [0; 0], "{source}");
        }
    }
}

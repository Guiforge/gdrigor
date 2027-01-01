//! A typed value such as a `String` is never null: `path == null` is always false, and the case
//! it was meant to catch, an empty path, goes through.

use gdsyntax::ast::{
    AstNode, BinaryExpr, BinaryOp, Const, Expr, ForStmt, Param, Type, UnaryOp, Var,
};
use gdsyntax::literal::LiteralValue;
use gdsyntax::{SyntaxKind, SyntaxNode};

use crate::context::{Context, code, literal, start, strip_parens};
use crate::rules::{Finding, Rule, report};

pub const RULE: Rule = Rule {
    name: "null-check-on-value",
    skip_tests: false,
    check,
};

/// The built-in types of Godot, all but `Variant`: a variable of one never holds null, unlike one of
/// an object. Godot gives it a default value, and refuses null later.
pub(in crate::rules) const VALUES: &[&str] = &[
    "bool",
    "int",
    "float",
    "String",
    "StringName",
    "NodePath",
    "Vector2",
    "Vector2i",
    "Vector3",
    "Vector3i",
    "Vector4",
    "Vector4i",
    "Rect2",
    "Rect2i",
    "Transform2D",
    "Transform3D",
    "Plane",
    "Quaternion",
    "AABB",
    "Basis",
    "Projection",
    "Color",
    "RID",
    "Callable",
    "Signal",
    "Dictionary",
    "Array",
    "PackedByteArray",
    "PackedInt32Array",
    "PackedInt64Array",
    "PackedFloat32Array",
    "PackedFloat64Array",
    "PackedStringArray",
    "PackedVector2Array",
    "PackedVector3Array",
    "PackedColorArray",
    "PackedVector4Array",
];

fn check(cx: &Context, findings: &mut Vec<Finding>) {
    for binary in cx.nodes::<BinaryExpr>(SyntaxKind::BINARY_EXPR) {
        let always = match binary.op() {
            Some(BinaryOp::Equal) => "false",
            Some(BinaryOp::NotEqual) => "true",
            _ => continue,
        };
        let (Some(left), Some(right)) = (binary.lhs(), binary.rhs()) else {
            continue;
        };
        let (left, right) = (strip_parens(left), strip_parens(right));
        let value = if is_null(&right) {
            left
        } else if is_null(&left) {
            right
        } else {
            continue;
        };
        let Some((name, of_self)) = plain_name(&value) else {
            continue;
        };
        let Some(written) = declared_type(value.syntax(), &name, of_self) else {
            continue;
        };
        // `Array[int]` is an `Array`.
        let base = written.split('[').next().unwrap_or(&written).trim();
        if !VALUES.contains(&base) {
            continue;
        }
        let article = if base == "int" || base.starts_with('A') {
            "an"
        } else {
            "a"
        };
        report(
            findings,
            binary.syntax(),
            format!(
                "`{name}` is {article} `{base}`, never null: this is always {always}{}",
                instead(base)
            ),
        );
    }
}

/// What the author may have meant.
fn instead(base: &str) -> &'static str {
    match base {
        "String" | "StringName" | "NodePath" | "Array" | "Dictionary" => {
            ", use `is_empty()` if empty means missing"
        }
        _ if base.starts_with("Packed") => ", use `is_empty()` if empty means missing",
        "Callable" => ", use `is_valid()` to test that it can be called",
        "Signal" => ", use `is_null()` to test that it is empty",
        "RID" => ", use `is_valid()` to test that it points to something",
        _ => ", compare with the value that means missing",
    }
}

fn is_null(e: &Expr) -> bool {
    matches!(literal(e.clone()), Some(LiteralValue::Null))
}

/// `x`, or `self.x`, and whether it is the second.
fn plain_name(e: &Expr) -> Option<(String, bool)> {
    match e {
        Expr::Name(n) => Some((n.name()?.text().to_string(), false)),
        Expr::Attribute(a) => {
            let base = a.base()?;
            (code(base.syntax()) == "self").then_some(())?;
            Some((a.name()?.text().to_string(), true))
        }
        _ => None,
    }
}

/// The type of the variable, parameter or member that `name` reads at `node`, when the code says
/// it. A member of a parent class is not looked up.
fn declared_type(node: &SyntaxNode, name: &str, of_self: bool) -> Option<String> {
    let offset = start(node);
    let is_name = |t: Option<gdsyntax::SyntaxToken>| t.is_some_and(|t| t.text() == name);
    for around in node.ancestors().skip(1) {
        let kind = around.kind();
        let is_class = matches!(kind, SyntaxKind::SOURCE_FILE | SyntaxKind::CLASS_BODY);
        if !is_class && of_self {
            continue;
        }
        match kind {
            // A local is visible after its declaration, a member everywhere in its class.
            SyntaxKind::SUITE | SyntaxKind::SOURCE_FILE | SyntaxKind::CLASS_BODY => {
                for child in around.children() {
                    if !is_class && start(&child) >= offset {
                        break;
                    }
                    if let Some(v) = Var::cast(child.clone())
                        && is_name(v.name())
                    {
                        return type_of(v.syntax(), v.declared_type());
                    }
                    if Const::cast(child).is_some_and(|c| is_name(c.name())) {
                        return None;
                    }
                }
                if is_class {
                    return None;
                }
            }
            SyntaxKind::FOR_STMT => {
                let for_stmt = ForStmt::cast(around)?;
                if is_name(for_stmt.variable()) {
                    return for_stmt.declared_type().map(|t| written(&t));
                }
            }
            SyntaxKind::MATCH_BRANCH => {
                let binds = around.descendants().any(|n| {
                    gdsyntax::ast::BindPattern::cast(n).is_some_and(|b| is_name(b.name()))
                });
                if binds {
                    return None;
                }
            }
            SyntaxKind::FUNC | SyntaxKind::LAMBDA | SyntaxKind::SETTER => {
                let param = around
                    .children()
                    .filter(|c| c.kind() == SyntaxKind::PARAM_LIST)
                    .flat_map(|list| list.children().filter_map(Param::cast))
                    .find(|p| is_name(p.name()));
                if let Some(param) = param {
                    return type_of(param.syntax(), param.declared_type());
                }
            }
            _ => {}
        }
    }
    None
}

fn written(t: &Type) -> String {
    code(t.syntax()).replace(' ', "")
}

/// The written type, or the one `:=` takes from a literal or a constructor. Anything else may be an
/// object.
fn type_of(declaration: &SyntaxNode, declared: Option<Type>) -> Option<String> {
    if let Some(t) = declared {
        return Some(written(&t));
    }
    let tokens: Vec<SyntaxKind> = declaration
        .children_with_tokens()
        .map(|e| e.kind())
        .filter(|kind| !kind.is_trivia())
        .collect();
    if !tokens
        .windows(2)
        .any(|pair| pair == [SyntaxKind::COLON, SyntaxKind::EQUAL])
    {
        return None;
    }
    let mut value = strip_parens(declaration.children().find_map(Expr::cast)?);
    if let Expr::Unary(u) = &value
        && u.op() == Some(UnaryOp::Negate)
    {
        value = u.operand()?;
    }
    let found = match value {
        Expr::Array(_) => "Array",
        Expr::Dict(_) => "Dictionary",
        Expr::Literal(l) => match l.value()? {
            LiteralValue::Bool(_) => "bool",
            LiteralValue::Int(_) => "int",
            LiteralValue::Float(_) => "float",
            LiteralValue::String(_) => "String",
            LiteralValue::StringName(_) => "StringName",
            _ => return None,
        },
        Expr::Call(call) => {
            let Expr::Name(callee) = call.callee()? else {
                return None;
            };
            let name = callee.name()?;
            let name = if name.text() == "str" {
                "String"
            } else {
                name.text()
            };
            return VALUES.contains(&name).then(|| name.to_string());
        }
        _ => return None,
    };
    Some(found.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{assert_marked, messages};

    #[test]
    fn reports() {
        assert_marked(
            &RULE,
            "var s: String
var a: Array[int] = []
var v := Vector2.ZERO
var w := Vector2(1, 2)

func f(p: Color, q := \"\"):
\tvar x := -1
\tif s == null: # reported
\t\tpass
\tif null != a: # reported
\t\tpass
\tif self.s == null: # reported
\t\tpass
\tif p == null or (q) != null: # reported # reported
\t\tpass
\tif x == null or w == null: # reported # reported
\t\tpass
\tfor i: int in 3:
\t\tprint(i == null) # reported
\treturn func(): return s == null # reported

class Inner:
\tvar d: Dictionary
\tfunc g():
\t\treturn d == null # reported
",
        );
        for (written, article) in [
            ("int", "an `int`"),
            ("Array", "an `Array`"),
            ("AABB", "an `AABB`"),
        ] {
            let source = format!("func f(x: {written}):\n\treturn x != null\n");
            assert!(messages(&RULE, &source)[0].contains(article), "{written}");
        }
        let message = messages(&RULE, "func f(s: String):\n\treturn s != null\n").remove(0);
        assert!(message.contains("always true") && message.contains("is_empty"));
    }

    /// Objects, untyped values and names declared again with another type.
    #[test]
    fn stays_quiet() {
        assert_marked(
            &RULE,
            "var s: String
var n: Node
var o: MyClass
var e: Mode
var v: Variant
var u
var i := make()
var c := Color.RED
var p: int = 0

class Inner:
\tfunc g():
\t\treturn s == null

func f(s, q: Object):
\tif s == null or q == null or n == null or o == null or e == null:
\t\tpass
\tif v == null or u == null or i == null or missing == null:
\t\tpass

func h():
\tvar p = d.get(1)
\tif p == null:
\t\tpass
\tfor s in list:
\t\tif s == null:
\t\t\tpass
\tmatch p:
\t\tvar s:
\t\t\treturn s == null
\treturn func(s): return s == null

func k():
\tif s == \"\" or s == other or p.length == null:
\t\treturn
\tvar t = s.get(0)
\treturn t == null

var w:
\tset(s):
\t\tif s == null:
\t\t\tpass
",
        );
        // Before its declaration, a name reads the member.
        assert_marked(
            &RULE,
            "var x\nfunc f():\n\tif x == null:\n\t\tpass\n\tvar x := 0\n",
        );
    }
}

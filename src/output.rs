//! How the findings are written: lines for a person, annotations for GitHub, or JSON.

use std::fmt::Write;

use crate::rules::Diagnostic;

#[derive(Clone, Copy, Default)]
pub enum Format {
    #[default]
    Text,
    Github,
    Json,
}

impl Format {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "text" => Some(Self::Text),
            "github" => Some(Self::Github),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

/// The whole output. `path` gives the file of a finding as seen from the current folder.
pub fn write(
    format: Format,
    diagnostics: &[Diagnostic],
    path: impl Fn(&Diagnostic) -> String,
) -> String {
    let mut out = String::new();
    for (i, d) in diagnostics.iter().enumerate() {
        let (file, line, column, rule, message) = (path(d), d.line, d.column, d.rule, &d.message);
        // Writing to a `String` cannot fail.
        let _ = match format {
            Format::Text => writeln!(out, "{file}:{line}:{column}: {rule}: {message}"),
            Format::Github => writeln!(
                out,
                "::error file={},line={line},col={column}::{rule}: {}",
                property(&file),
                data(message)
            ),
            Format::Json => {
                let comma = if i == 0 { "[\n" } else { ",\n" };
                write!(
                    out,
                    "{comma}  {{\"file\": {}, \"line\": {line}, \"column\": {column}, \"rule\": {}, \"message\": {}}}",
                    string(&file),
                    string(rule),
                    string(message)
                )
            }
        };
    }
    if matches!(format, Format::Json) {
        out.push_str(if diagnostics.is_empty() {
            "[]\n"
        } else {
            "\n]\n"
        });
    }
    out
}

/// The message of a GitHub annotation, on one line.
fn data(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// A property of a GitHub annotation, which `:` and `,` would end.
fn property(text: &str) -> String {
    data(text).replace(':', "%3A").replace(',', "%2C")
}

/// A JSON string, quotes included.
fn string(text: &str) -> String {
    let mut json = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => json.extend(['\\', c]),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(json, "\\u{:04x}", u32::from(c));
            }
            c => json.push(c),
        }
    }
    json.push('"');
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(format: Format, count: usize) -> String {
        let diagnostic = Diagnostic {
            file: "a:b,c%.gd".to_string(),
            line: 2,
            column: 3,
            rule: "size-zero",
            message: "a \"b\" \\ 10% :, \r\n\t\u{1} é".to_string(),
            fix: Vec::new(),
        };
        write(format, &vec![diagnostic; count], |d| d.file.clone())
    }

    #[test]
    fn text() {
        assert_eq!(written(Format::Text, 0), "");
        assert!(written(Format::Text, 1).starts_with("a:b,c%.gd:2:3: size-zero: a \"b\""));
    }

    #[test]
    fn github_escapes() {
        assert_eq!(
            written(Format::Github, 1),
            "::error file=a%3Ab%2Cc%25.gd,line=2,col=3::size-zero: a \"b\" \\ 10%25 :, %0D%0A\t\u{1} é\n"
        );
        assert_eq!(written(Format::Github, 0), "");
    }

    #[test]
    fn json_escapes() {
        let one = "  {\"file\": \"a:b,c%.gd\", \"line\": 2, \"column\": 3, \"rule\": \"size-zero\", \"message\": \"a \\\"b\\\" \\\\ 10% :, \\r\\n\\t\\u0001 é\"}";
        assert_eq!(written(Format::Json, 0), "[]\n");
        assert_eq!(written(Format::Json, 2), format!("[\n{one},\n{one}\n]\n"));
    }
}

//! `--explain RULE` prints the section of a rule, from `RULES.md`, the only place that describes it.

const DOC: &str = include_str!("../RULES.md");

/// The section of the rule, heading included. `None` when no rule has this name.
pub fn section(rule: &str) -> Option<String> {
    let mut lines = DOC
        .lines()
        .skip_while(|line| line.strip_prefix("### ") != Some(rule));
    let mut text = vec![lines.next()?];
    // A `##` in an example is GDScript documentation, not a heading.
    let mut in_code = false;
    for line in lines {
        if !in_code && (line.starts_with("## ") || line.starts_with("### ")) {
            break;
        }
        in_code ^= line.starts_with("```");
        text.push(line);
    }
    Some(text.join("\n").trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;

    #[test]
    fn every_rule_has_its_own_section() {
        for rule in rules::names().chain([rules::UNUSED_IGNORE, rules::INVALID_IGNORE]) {
            let text = section(rule).unwrap();
            assert!(text.starts_with(&format!("### {rule}\n")), "{rule}");
            assert!(text.ends_with("```"), "{rule}: {text}");
            assert_eq!(text.matches("\n### ").count(), 0, "{rule}");
        }
    }

    #[test]
    fn unknown_rule() {
        for name in ["", "size", "read-error", "Summary"] {
            assert_eq!(section(name), None, "{name}");
        }
    }
}

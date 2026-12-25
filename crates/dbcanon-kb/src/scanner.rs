use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretFinding {
    pub rule: String,
    pub line: usize,
    pub column: usize,
    pub match_preview: String,
}

fn mask_preview(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}****{tail}")
}

fn is_digit_boundary(text: &str, start: usize, end: usize) -> bool {
    let before_ok = text[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    let after_ok = text[end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    before_ok && after_ok
}

fn secret_rules() -> Vec<(&'static str, Regex, bool)> {
    vec![
        (
            "private-key",
            Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----").expect("valid regex"),
            false,
        ),
        (
            "aws-access-key",
            Regex::new(r"AKIA[0-9A-Z]{16}").expect("valid regex"),
            true,
        ),
        (
            "api-secret-key",
            Regex::new(r"sk-[A-Za-z0-9_-]{16,}").expect("valid regex"),
            true,
        ),
        (
            "jdbc-password",
            Regex::new(r#"(?i)jdbc:[^\s"']*(?:password|pwd)=[^&\s"';]+"#).expect("valid regex"),
            false,
        ),
        (
            "cn-id-card",
            Regex::new(r"\d{17}[\dXx]").expect("valid regex"),
            true,
        ),
        (
            "cn-mobile",
            Regex::new(r"1[3-9]\d{9}").expect("valid regex"),
            true,
        ),
    ]
}

pub fn scan_kb_secrets(text: &str) -> Vec<SecretFinding> {
    let rules = secret_rules();
    let mut findings = Vec::new();
    for (line_idx, line) in text.lines().enumerate() {
        for (rule_name, regex, check_boundary) in &rules {
            for mat in regex.find_iter(line) {
                if *check_boundary && !is_digit_boundary(line, mat.start(), mat.end()) {
                    continue;
                }
                findings.push(SecretFinding {
                    rule: (*rule_name).to_string(),
                    line: line_idx + 1,
                    column: mat.start() + 1,
                    match_preview: mask_preview(mat.as_str()),
                });
            }
        }
    }
    findings
}

pub fn redact_kb_text(text: &str) -> (String, usize) {
    let rules = secret_rules();
    let mut total_redactions = 0usize;
    let mut redacted_lines = Vec::new();

    for line in text.lines() {
        let mut current = line.to_string();
        for (rule_name, regex, check_boundary) in &rules {
            let mut spans: Vec<(usize, usize)> = regex
                .find_iter(&current)
                .filter(|m| !*check_boundary || is_digit_boundary(&current, m.start(), m.end()))
                .map(|m| (m.start(), m.end()))
                .collect();
            spans.reverse();
            for (start, end) in spans {
                current.replace_range(start..end, &format!("[REDACTED:{rule_name}]"));
                total_redactions += 1;
            }
        }
        redacted_lines.push(current);
    }

    let mut result = redacted_lines.join("\n");
    if text.ends_with('\n') {
        result.push('\n');
    }
    (result, total_redactions)
}

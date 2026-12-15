pub const ISSUE_KIND_SEMANTIC_MISMATCH: &str = "semantic_mismatch";
pub const EVIDENCE_KIND_SEMANTIC_MISMATCH: &str = "semantic_mismatch";
pub const EVIDENCE_KIND_SEMANTIC_SIGNATURE: &str = "semantic_signature";
pub const EVIDENCE_KIND_ISSUE_RESOLUTION: &str = "issue_resolution";
pub const ACTION_CONFIRMED: &str = "confirmed";
pub const ACTION_IGNORED: &str = "ignored";
pub const LABEL_CONFIRMED: &str = "已核对，无问题";
pub const LABEL_IGNORED: &str = "忽略";

use crate::Issue;

pub fn resolution_label(action: &str) -> Option<&'static str> {
    match action {
        ACTION_CONFIRMED => Some(LABEL_CONFIRMED),
        ACTION_IGNORED => Some(LABEL_IGNORED),
        _ => None,
    }
}

pub fn resolution_summary(action: &str, note: Option<&str>) -> Option<String> {
    let label = resolution_label(action)?;
    let note = note.map(str::trim).filter(|value| !value.is_empty());
    Some(match note {
        Some(note) => format!("{label}：{note}"),
        None => label.to_string(),
    })
}

pub fn resolution_action(summary: &str) -> Option<&'static str> {
    let trimmed = summary.trim_start();
    if trimmed.starts_with(LABEL_CONFIRMED) {
        Some(ACTION_CONFIRMED)
    } else if trimmed.starts_with(LABEL_IGNORED) {
        Some(ACTION_IGNORED)
    } else {
        None
    }
}

pub fn resolution_note(summary: &str) -> Option<String> {
    let action = resolution_action(summary)?;
    let label = resolution_label(action)?;
    let rest = summary.trim_start().strip_prefix(label)?.trim_start();
    let rest = rest
        .strip_prefix('：')
        .or_else(|| rest.strip_prefix(':'))
        .unwrap_or(rest)
        .trim();
    (!rest.is_empty()).then(|| rest.to_string())
}

pub fn issue_field_key(issue: &Issue) -> Option<String> {
    issue
        .evidence
        .iter()
        .find(|entry| entry.kind == EVIDENCE_KIND_SEMANTIC_MISMATCH)
        .and_then(|entry| entry.source.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn issue_signature(issue: &Issue) -> Option<String> {
    issue
        .evidence
        .iter()
        .find(|entry| entry.kind == EVIDENCE_KIND_SEMANTIC_SIGNATURE)
        .map(|entry| entry.summary.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn issue_resolution_pair(issue: &Issue) -> Option<(String, Option<String>)> {
    let entry = issue
        .evidence
        .iter()
        .find(|entry| entry.kind == EVIDENCE_KIND_ISSUE_RESOLUTION)?;
    let action = resolution_action(&entry.summary)?;
    Some((action.to_string(), resolution_note(&entry.summary)))
}

use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::{ExportLang, Issue, ScanSnapshot};
use serde::{Deserialize, Serialize};

pub const ISSUES_TITLE_ZH: &str = "# 问题清单";
pub const ISSUES_TITLE_EN: &str = "# Issue list";

pub fn count_columns(snapshot: &ScanSnapshot) -> usize {
    snapshot
        .catalog
        .tables
        .iter()
        .map(|table| table.columns.len())
        .sum()
}

pub fn changeset_markdown(changes: &ChangeSet, lang: ExportLang) -> String {
    dbcanon_core::changeset::render_changeset_markdown_with_lang(changes, lang)
}

pub fn first_baseline_markdown(entry_id: &str, lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => format!(
            "# 变更集\n\n- 本期：{entry_id}\n- 上期：无（这是首期基线，后续巡查会与本期对比）\n"
        ),
        ExportLang::En => format!(
            "# ChangeSet\n\n- Current: {entry_id}\n- Previous: none (first baseline; later patrols compare against this entry)\n"
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueTypeCount {
    pub kind: String,
    pub count: usize,
}

pub fn issue_type_counts(issues: &[Issue]) -> Vec<IssueTypeCount> {
    let mut counts: Vec<IssueTypeCount> = Vec::new();
    for issue in issues {
        match counts.iter_mut().find(|row| row.kind == issue.kind) {
            Some(row) => row.count += 1,
            None => counts.push(IssueTypeCount {
                kind: issue.kind.clone(),
                count: 1,
            }),
        }
    }
    counts.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.kind.cmp(&right.kind))
    });
    counts
}

fn severity_count(issues: &[Issue], severity: &str) -> usize {
    issues
        .iter()
        .filter(|issue| issue.severity == severity)
        .count()
}

fn status_count(issues: &[Issue], status: dbcanon_types::AssetStatus) -> usize {
    issues.iter().filter(|issue| issue.status == status).count()
}

fn issue_status_label(status: dbcanon_types::AssetStatus) -> &'static str {
    match status {
        dbcanon_types::AssetStatus::Confirmed => "confirmed",
        dbcanon_types::AssetStatus::Inferred => "inferred",
        dbcanon_types::AssetStatus::Conflict => "conflict",
        dbcanon_types::AssetStatus::Pending => "pending",
    }
}

fn evidence_line(evidence: &dbcanon_types::Evidence) -> String {
    let score = evidence
        .score
        .map(|value| format!("{value:.2}"))
        .unwrap_or_else(|| "none".to_string());
    format!(
        "[{}] {} score={} source={} data_verified={}",
        evidence.kind,
        evidence.summary,
        score,
        evidence.source.as_deref().unwrap_or("none"),
        evidence.data_verified
    )
}

pub fn issues_markdown(
    issues: &[Issue],
    entry_id: &str,
    created_at: &str,
    lang: ExportLang,
) -> String {
    let title = match lang {
        ExportLang::Zh => ISSUES_TITLE_ZH,
        ExportLang::En => ISSUES_TITLE_EN,
    };
    let mut out = String::new();
    out.push_str(title);
    out.push_str("\n\n");
    match lang {
        ExportLang::Zh => {
            out.push_str(&format!("- 本期：{entry_id}\n- 生成时间：{created_at}\n"));
            out.push_str(&format!("- 合计：{}\n", issues.len()));
            out.push_str(&format!(
                "- 级别：high {} / medium {} / low {}\n",
                severity_count(issues, "high"),
                severity_count(issues, "medium"),
                severity_count(issues, "low")
            ));
            out.push_str(&format!(
                "- 状态：待处理 {} / 已确认 {} / 推断 {} / 冲突 {}\n",
                status_count(issues, dbcanon_types::AssetStatus::Pending),
                status_count(issues, dbcanon_types::AssetStatus::Confirmed),
                status_count(issues, dbcanon_types::AssetStatus::Inferred),
                status_count(issues, dbcanon_types::AssetStatus::Conflict)
            ));
        }
        ExportLang::En => {
            out.push_str(&format!(
                "- Entry: {entry_id}\n- Generated at: {created_at}\n"
            ));
            out.push_str(&format!("- Total: {}\n", issues.len()));
            out.push_str(&format!(
                "- Severity: high {} / medium {} / low {}\n",
                severity_count(issues, "high"),
                severity_count(issues, "medium"),
                severity_count(issues, "low")
            ));
            out.push_str(&format!(
                "- Status: pending {} / confirmed {} / inferred {} / conflict {}\n",
                status_count(issues, dbcanon_types::AssetStatus::Pending),
                status_count(issues, dbcanon_types::AssetStatus::Confirmed),
                status_count(issues, dbcanon_types::AssetStatus::Inferred),
                status_count(issues, dbcanon_types::AssetStatus::Conflict)
            ));
        }
    }
    out.push('\n');

    let counts = issue_type_counts(issues);
    if !counts.is_empty() {
        match lang {
            ExportLang::Zh => out.push_str("## 按类型\n\n"),
            ExportLang::En => out.push_str("## By kind\n\n"),
        }
        for row in &counts {
            out.push_str(&format!("- {}: {}\n", row.kind, row.count));
        }
        out.push('\n');
    }

    match lang {
        ExportLang::Zh => out.push_str("## 明细\n\n"),
        ExportLang::En => out.push_str("## Details\n\n"),
    }
    for issue in issues {
        out.push_str(&format!("### {}\n\n", issue.id));
        out.push_str(&format!("- kind: {}\n", issue.kind));
        out.push_str(&format!("- severity: {}\n", issue.severity));
        out.push_str(&format!("- status: {}\n", issue_status_label(issue.status)));
        out.push_str(&format!(
            "- source: {}\n",
            issue.source.as_deref().unwrap_or("none")
        ));
        if issue.evidence.is_empty() {
            out.push_str("- evidence: none\n");
        }
        for evidence in &issue.evidence {
            out.push_str(&format!("- evidence: {}\n", evidence_line(evidence)));
        }
        out.push('\n');
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

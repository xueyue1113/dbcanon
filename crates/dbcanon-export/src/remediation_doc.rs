use dbcanon_types::ExportLang;

use crate::impact::describe_use;
use crate::remediation::{
    ReconciledItem, RemediationItem, KIND_CLEANUP_TEMPORARY, KIND_ISSUE_RESOLUTION,
    KIND_SUPPLEMENT_COMMENT, REASON_ISSUE_STILL_OPEN, REASON_NOT_RESCANNED, REASON_OBJECT_REMOVED,
    REASON_SOURCE_COMMENT_ADDED, REASON_SOURCE_ISSUE_GONE, REASON_SOURCE_TABLE_REMOVED,
    REASON_STILL_MISSING, REASON_TABLE_STILL_PRESENT,
};

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn state_text(code: &str, lang: ExportLang) -> &'static str {
    match (lang, code) {
        (ExportLang::Zh, "no_comment") => "源库无注释",
        (ExportLang::Zh, "conflicting_comments") => "源库中同名字段仍有多重注释",
        (ExportLang::Zh, "present") => "源库中仍存在",
        (ExportLang::En, "no_comment") => "no comment in source",
        (ExportLang::En, "conflicting_comments") => {
            "the same column name still carries several comments in source"
        }
        (ExportLang::En, "present") => "still present in source",
        (_, _) => "",
    }
}

fn suggestion_text(code: &str, lang: ExportLang) -> &'static str {
    match (lang, code) {
        (ExportLang::Zh, "add_source_comment") => "在源库为该字段补充注释，内容与本地说明一致",
        (ExportLang::Zh, "unify_in_source") => "在源库统一这些字段的注释或改名，使含义唯一",
        (ExportLang::Zh, "drop_when_unreferenced") => "确认无人使用后清理该临时表",
        (ExportLang::Zh, "move_consumers_first") => "先改掉下游引用，再清理该临时表",
        (ExportLang::En, "add_source_comment") => {
            "add the comment in the source database, matching the local note"
        }
        (ExportLang::En, "unify_in_source") => {
            "unify or rename these columns in source so the meaning is unique"
        }
        (ExportLang::En, "drop_when_unreferenced") => {
            "drop the temporary table once nobody uses it"
        }
        (ExportLang::En, "move_consumers_first") => {
            "change the downstream references first, then drop the temporary table"
        }
        (_, _) => "",
    }
}

fn reason_text(code: &str, lang: ExportLang) -> &'static str {
    match (lang, code) {
        (ExportLang::Zh, REASON_SOURCE_COMMENT_ADDED) => "源库已补注释",
        (ExportLang::Zh, REASON_OBJECT_REMOVED) => "源库已无该字段",
        (ExportLang::Zh, REASON_SOURCE_TABLE_REMOVED) => "源库已无该表",
        (ExportLang::Zh, REASON_SOURCE_ISSUE_GONE) => "重扫后该问题已消失",
        (ExportLang::Zh, REASON_STILL_MISSING) => "源库仍无注释",
        (ExportLang::Zh, REASON_TABLE_STILL_PRESENT) => "源库中仍存在",
        (ExportLang::Zh, REASON_ISSUE_STILL_OPEN) => "重扫后问题仍在",
        (ExportLang::Zh, REASON_NOT_RESCANNED) => "未提供重扫结果",
        (ExportLang::En, REASON_SOURCE_COMMENT_ADDED) => "comment added in source",
        (ExportLang::En, REASON_OBJECT_REMOVED) => "column no longer in source",
        (ExportLang::En, REASON_SOURCE_TABLE_REMOVED) => "table no longer in source",
        (ExportLang::En, REASON_SOURCE_ISSUE_GONE) => "issue gone after rescan",
        (ExportLang::En, REASON_STILL_MISSING) => "still no comment in source",
        (ExportLang::En, REASON_TABLE_STILL_PRESENT) => "still present in source",
        (ExportLang::En, REASON_ISSUE_STILL_OPEN) => "issue still open after rescan",
        (ExportLang::En, REASON_NOT_RESCANNED) => "no rescan result provided",
        (_, _) => "",
    }
}

fn issue_kind_label(kind: &str, lang: ExportLang) -> &'static str {
    match (lang, kind) {
        (ExportLang::Zh, "same_name_different_meaning") => "同名字段不同含义",
        (ExportLang::Zh, "metric_conflict") => "指标口径冲突",
        (ExportLang::Zh, "sql_parse_failure") => "SQL 解析失败",
        (ExportLang::En, "same_name_different_meaning") => "same column name, different meanings",
        (ExportLang::En, "metric_conflict") => "metric conflict",
        (ExportLang::En, "sql_parse_failure") => "SQL parse failure",
        (_, _) => "",
    }
}

fn downstream_cell(item: &RemediationItem, lang: ExportLang) -> String {
    if item.downstream.is_empty() {
        return match lang {
            ExportLang::Zh => "已解析的视图与 SQL 文件中没有引用".to_string(),
            ExportLang::En => "no reference in parsed views or SQL files".to_string(),
        };
    }
    let mut text = item
        .downstream
        .iter()
        .take(3)
        .map(|reference| describe_use(reference, lang))
        .collect::<Vec<_>>()
        .join(match lang {
            ExportLang::Zh => "；",
            ExportLang::En => "; ",
        });
    let rest = item.downstream.len().saturating_sub(3);
    if rest > 0 {
        text.push_str(&match lang {
            ExportLang::Zh => format!("；另有 {rest} 处"),
            ExportLang::En => format!("; {rest} more"),
        });
    }
    text
}

fn status_cell(entry: &ReconciledItem, lang: ExportLang) -> String {
    let reason = reason_text(&entry.reason, lang);
    match (lang, entry.verified_at.as_deref()) {
        (ExportLang::Zh, Some(time)) => format!("源库已核销（{time}）：{reason}"),
        (ExportLang::En, Some(time)) => format!("verified in source ({time}): {reason}"),
        (ExportLang::Zh, None) => format!("未核销：{reason}"),
        (ExportLang::En, None) => format!("not verified: {reason}"),
    }
}

fn header(columns: &[&str]) -> String {
    let mut line = format!("| {} |\n", columns.join(" | "));
    line.push_str(&format!(
        "|{}|\n",
        columns.iter().map(|_| "---").collect::<Vec<_>>().join("|")
    ));
    line
}

fn row(columns: &[String]) -> String {
    format!(
        "| {} |\n",
        columns
            .iter()
            .map(|value| cell(value))
            .collect::<Vec<_>>()
            .join(" | ")
    )
}

pub fn render_remediation_markdown(items: &[ReconciledItem], lang: ExportLang) -> String {
    let zh = lang == ExportLang::Zh;
    let verified = items.iter().filter(|entry| entry.verified).count();
    let open = items.len() - verified;
    let mut out = String::new();
    out.push_str(if zh {
        "# 整改说明\n\n本文汇总本地补充的说明、已记录的问题处理结论和临时表清理建议，每条写明源库现状、建议调整和对下游的影响。\n\n"
    } else {
        "# Remediation Notes\n\nThis file collects locally added notes, recorded issue resolutions and temporary-table cleanup suggestions. Each row states the source state, the suggested change and the downstream impact.\n\n"
    });
    out.push_str(if zh {
        "本文只是说明，不含可执行的改库语句；任何改动由负责人在源库执行。\n\n"
    } else {
        "This is a description only. It contains no executable database statements; a person applies any change in the source database.\n\n"
    });
    out.push_str(&if zh {
        format!(
            "共 {} 条：待处理 {open} 条，源库已核销 {verified} 条。\n\n",
            items.len()
        )
    } else {
        format!(
            "{} items: {open} open, {verified} verified in source.\n\n",
            items.len()
        )
    });
    let of_kind = |kind: &str| {
        items
            .iter()
            .filter(|entry| entry.item.kind == kind)
            .collect::<Vec<_>>()
    };
    let comments = of_kind(KIND_SUPPLEMENT_COMMENT);
    out.push_str(if zh {
        "## 一、本地补充的缺注释说明\n\n"
    } else {
        "## 1. Locally added comments missing in source\n\n"
    });
    if comments.is_empty() {
        out.push_str(if zh { "暂无。\n\n" } else { "None.\n\n" });
    } else {
        out.push_str(&header(if zh {
            &[
                "表.字段",
                "源库现状",
                "本地补充说明",
                "建议调整",
                "下游影响",
                "核销状态",
            ]
        } else {
            &[
                "Table.column",
                "Source state",
                "Local note",
                "Suggested change",
                "Downstream impact",
                "Verification",
            ]
        }));
        for entry in comments {
            let item = &entry.item;
            out.push_str(&row(&[
                format!("{}.{}", item.table, item.column.clone().unwrap_or_default()),
                state_text(&item.source_state, lang).to_string(),
                item.local_text.clone(),
                suggestion_text(&item.suggestion, lang).to_string(),
                downstream_cell(item, lang),
                status_cell(entry, lang),
            ]));
        }
        out.push('\n');
    }
    let resolutions = of_kind(KIND_ISSUE_RESOLUTION);
    out.push_str(if zh {
        "## 二、已记录的问题处理结论\n\n"
    } else {
        "## 2. Recorded issue resolutions\n\n"
    });
    if resolutions.is_empty() {
        out.push_str(if zh { "暂无。\n\n" } else { "None.\n\n" });
    } else {
        out.push_str(&header(if zh {
            &[
                "问题",
                "涉及字段",
                "源库现状",
                "处理结论",
                "建议调整",
                "下游影响",
                "核销状态",
            ]
        } else {
            &[
                "Issue",
                "Columns",
                "Source state",
                "Resolution",
                "Suggested change",
                "Downstream impact",
                "Verification",
            ]
        }));
        for entry in resolutions {
            let item = &entry.item;
            let kind = item.issue_kind.clone().unwrap_or_default();
            let label = issue_kind_label(&kind, lang);
            let issue = if label.is_empty() {
                format!("{} · {}", kind, item.id)
            } else {
                format!("{label} · {}", item.id)
            };
            out.push_str(&row(&[
                issue,
                item.fields.join(if zh { "、" } else { ", " }),
                state_text(&item.source_state, lang).to_string(),
                item.local_text.clone(),
                suggestion_text(&item.suggestion, lang).to_string(),
                downstream_cell(item, lang),
                status_cell(entry, lang),
            ]));
        }
        out.push('\n');
    }
    let cleanup = of_kind(KIND_CLEANUP_TEMPORARY);
    out.push_str(if zh {
        "## 三、临时表清理建议\n\n"
    } else {
        "## 3. Temporary table cleanup\n\n"
    });
    if cleanup.is_empty() {
        out.push_str(if zh { "暂无。\n\n" } else { "None.\n\n" });
    } else {
        out.push_str(&header(if zh {
            &["表", "源库现状", "建议调整", "下游影响", "核销状态"]
        } else {
            &[
                "Table",
                "Source state",
                "Suggested change",
                "Downstream impact",
                "Verification",
            ]
        }));
        for entry in cleanup {
            let item = &entry.item;
            out.push_str(&row(&[
                item.table.clone(),
                state_text(&item.source_state, lang).to_string(),
                suggestion_text(&item.suggestion, lang).to_string(),
                downstream_cell(item, lang),
                status_cell(entry, lang),
            ]));
        }
        out.push('\n');
    }
    out.push_str(if zh {
        "## 边界\n\n"
    } else {
        "## Boundaries\n\n"
    });
    let notes: [&str; 3] = if zh {
        [
            "下游影响只统计已解析的视图与 SQL 文件；未解析或解析失败的来源不在其中。",
            "核销只依据重扫结果：源库已补注释、字段或临时表已删除、重扫后问题不再出现。没有重扫结果时一律记为未核销。",
            "AI 建议的注释不算源库已补；核销要求注释来自源库或人工。",
        ]
    } else {
        [
            "Downstream impact covers parsed views and SQL files only; sources that were not parsed are excluded.",
            "Verification relies only on a rescan: a comment added in source, a dropped column or temporary table, or an issue that no longer appears. Without a rescan everything stays unverified.",
            "An AI suggestion does not count as a source comment; verification requires a source or human comment.",
        ]
    };
    for note in notes {
        out.push_str(&format!("- {note}\n"));
    }
    out
}

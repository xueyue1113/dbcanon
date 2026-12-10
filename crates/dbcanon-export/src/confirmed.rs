use std::collections::BTreeMap;

use dbcanon_types::{DbCanonError, ExportLang};

use crate::markdown::{decode_cell, escape_cell, is_separator_row, render_row, split_row};

pub const CONFIRMED_CONTRACT_FILE: &str = "已确认口径.md";
pub const REPORT_FORMAT_VERSION: &str = "v1.0";

pub const SOURCE_HUMAN: &str = "人工";
pub const SOURCE_AI: &str = "AI建议";
pub const SOURCE_DB: &str = "源库";

pub const HEADER_FIELD: &str = "字段";
pub const HEADER_MEANING: &str = "中文含义";
pub const HEADER_DEFINITION: &str = "口径";
pub const HEADER_SOURCE: &str = "来源";
pub const HEADER_CONFIRMED_AT: &str = "确认时间";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfirmedFieldRow {
    pub field: String,
    pub meaning: String,
    pub definition: String,
    pub source: String,
    pub confirmed_at: String,
}

pub fn split_field_ref(field: &str) -> Option<(String, String)> {
    let (table, column) = field.trim().rsplit_once('.')?;
    let table = table.trim();
    let column = column.trim();
    if table.is_empty() || column.is_empty() {
        None
    } else {
        Some((table.to_string(), column.to_string()))
    }
}

fn contract_header(confirmed: usize, lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => format!(
            "# 05-1 · 已确认口径\n\n> **文档**　05-1 已确认口径　｜　**报告**　数据资产报告 {REPORT_FORMAT_VERSION}\n> **数据**　人工确认清单 {confirmed} 个字段　｜　唯一人工编辑入口\n> **密级**　内部 · 含客户数据库结构与字段口径，仅在项目内流转\n\n"
        ),
        ExportLang::En => format!(
            "# 05-1 · Confirmed semantics\n\n> **Document**　05-1 Confirmed semantics　｜　**Report**　Data asset report {REPORT_FORMAT_VERSION}\n> **Data**　{confirmed} human-confirmed fields　｜　the only human editing entry\n> **Classification**　Internal · contains customer schema and field semantics, keep it inside the project\n\n"
        ),
    }
}

fn contract_toc(confirmed: usize, lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => format!(
            "**目录**\n\n1. 这是什么\n2. 怎么填\n3. 当前状态：{confirmed} 条\n4. 填写示例（非本版数据，仅示范格式）\n5. 确认之后会发生什么\n\n"
        ),
        ExportLang::En => format!(
            "**Contents**\n\n1. What this is\n2. How to fill it in\n3. Current state: {confirmed} rows\n4. Format example (not this release's data)\n5. What happens after a confirmation\n\n"
        ),
    }
}

fn contract_intro(lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => "## 这是什么\n\n这是「已确认口径」的**唯一人工编辑入口**。你在这里写的东西，会被应用读回、作为人工确认写进下一版报告；重新扫描或发布时会给出变更对比，不会静默覆盖。\n\n优先级是：**源库注释 > 人工确认 > AI 建议**。源库已有的注释不会被这里改掉；这里只补「源库没有」和「要给个统一说法」的部分。\n\n".to_string(),
        ExportLang::En => "## What this is\n\nThis is the **only human editing entry** for confirmed semantics. Whatever is written here is read back by the tool and lands in the next report as a human confirmation; a rescan or publish shows a change diff instead of silently overwriting it.\n\nThe precedence is: **source comment > human confirmation > AI suggestion**. Comments that already exist in the source are never rewritten here; this file only fills in what the source lacks and gives shared wording one home.\n\n".to_string(),
    }
}

fn contract_how_to(lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => "## 怎么填\n\n1. 一行为一个字段，「字段」列写 `表名.字段名`（例：`DWD_MEMBER_NEWREORT.CODE_ID`）。\n2. 「中文含义」写给业务看的人话；「口径」写清怎么算、包含/排除什么（例：仅统计已支付订单、金额含税）。\n3. 「来源」填 `人工`；「确认时间」用 ISO8601（例 `2026-12-10T03:00:00Z`），可留空。\n4. 删掉整行**不会**自动取消确认，会在下一版变更对比里提示——避免误删，取消请显式改写。\n\n".to_string(),
        ExportLang::En => "## How to fill it in\n\n1. One row per field; the field column holds `table.column` (for example `DWD_MEMBER_NEWREORT.CODE_ID`).\n2. Meaning is plain language for the business; the definition says how it is computed and what is included or excluded (for example: paid orders only, amounts include tax).\n3. Source is `人工` (human); the confirmation time is ISO8601 (for example `2026-12-10T03:00:00Z`) and may stay empty.\n4. Deleting a whole row does **not** withdraw a confirmation; the next change diff flags it. To withdraw on purpose, rewrite the row explicitly.\n\n".to_string(),
    }
}

fn contract_status(rows: &[ConfirmedFieldRow], lang: ExportLang) -> String {
    let mut out = String::new();
    match lang {
        ExportLang::Zh => {
            out.push_str(&format!("## 当前状态：{} 条\n\n", rows.len()));
            if rows.is_empty() {
                out.push_str(
                    "本版采集时，还没有任何字段经过人工确认。下表为空，直接从下一行开始填：\n\n",
                );
            } else {
                out.push_str("本版这些字段已经过人工确认，可以直接改写或续填：\n\n");
            }
            out.push_str(&render_row(
                &[
                    HEADER_FIELD,
                    HEADER_MEANING,
                    HEADER_DEFINITION,
                    HEADER_SOURCE,
                    HEADER_CONFIRMED_AT,
                ]
                .iter()
                .map(|cell| cell.to_string())
                .collect::<Vec<String>>(),
            ));
        }
        ExportLang::En => {
            out.push_str(&format!("## Current state: {} rows\n\n", rows.len()));
            if rows.is_empty() {
                out.push_str("No field has been confirmed by a human at scan time. The table below is empty; start filling from the next row:\n\n");
            } else {
                out.push_str(
                    "These fields are already confirmed; edit them in place or keep appending:\n\n",
                );
            }
            out.push_str(&render_row(
                &["Field", "Meaning", "Definition", "Source", "Confirmed at"]
                    .iter()
                    .map(|cell| cell.to_string())
                    .collect::<Vec<String>>(),
            ));
        }
    }
    out.push('\n');
    out.push_str("| --- | --- | --- | --- | --- |\n");
    let mut sorted: Vec<&ConfirmedFieldRow> = rows.iter().collect();
    sorted.sort_by(|left, right| left.field.cmp(&right.field));
    for row in sorted {
        out.push_str(&render_row(&[
            escape_cell(&row.field),
            escape_cell(&row.meaning),
            escape_cell(&row.definition),
            escape_cell(&row.source),
            escape_cell(&row.confirmed_at),
        ]));
        out.push('\n');
    }
    out.push('\n');
    out
}

fn contract_example(lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => "## 填写示例（非本版数据，仅示范格式）\n\n下面两行示范一行应该长什么样，**不属于本版数据**，不要直接照抄进正式报告：\n\n- `DWD_MEMBER_NEWREORT.CODE_ID`　｜　会员编码　｜　会员唯一编码　｜　人工　｜　2026-12-10T06:10:00Z\n- `DWD_MEMBER_NEWREORT.NUM_ID`　｜　会员ID　｜　会员主键　｜　人工　｜　2026-12-10T06:40:00Z\n\n".to_string(),
        ExportLang::En => "## Format example (not this release's data)\n\nThe two lines below show what a filled row looks like. They are **not part of this release**; do not copy them into a real report:\n\n- `DWD_MEMBER_NEWREORT.CODE_ID`　｜　member code　｜　the unique member code　｜　人工　｜　2026-12-10T06:10:00Z\n- `DWD_MEMBER_NEWREORT.NUM_ID`　｜　member id　｜　the member primary key　｜　人工　｜　2026-12-10T06:40:00Z\n\n".to_string(),
    }
}

fn contract_after(lang: ExportLang) -> String {
    match lang {
        ExportLang::Zh => "## 确认之后会发生什么\n\n- 重新生成报告时，这些字段在字段字典 CSV 的后四列（已确认口径 / 口径说明 / 来源 / 确认时间）被填上。\n- `knowledge/` 里对应表文档的「已确认口径」列同步更新，AI 读到的是确认后的版本。\n- 与上一版不一致的地方会在变更记录里列出，供你复核。\n".to_string(),
        ExportLang::En => "## What happens after a confirmation\n\n- On regeneration the last four columns of the field dictionary CSV (confirmed meaning / definition / source / confirmed at) are filled in for those fields.\n- The confirmed-meaning column of the matching table documents under `knowledge/` is updated, so AI reads the confirmed version.\n- Anything that differs from the previous release is listed in the change log for review.\n".to_string(),
    }
}

pub fn render_confirmed_contract(rows: &[ConfirmedFieldRow], lang: ExportLang) -> String {
    let mut out = String::new();
    out.push_str(&contract_header(rows.len(), lang));
    out.push_str(&contract_toc(rows.len(), lang));
    out.push_str(&contract_intro(lang));
    out.push_str(&contract_how_to(lang));
    out.push_str(&contract_status(rows, lang));
    out.push_str(&contract_example(lang));
    out.push_str(&contract_after(lang));
    out
}

pub fn parse_confirmed_contract(text: &str) -> Result<Vec<ConfirmedFieldRow>, DbCanonError> {
    let mut by_field: BTreeMap<String, ConfirmedFieldRow> = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        if is_separator_row(trimmed) {
            continue;
        }
        let cells = split_row(trimmed);
        if cells.is_empty() {
            continue;
        }
        let field = decode_cell(&cells[0]).unwrap_or_default();
        if field == HEADER_FIELD || !field.contains('.') {
            continue;
        }
        let meaning = cells
            .get(1)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .unwrap_or_default();
        let definition = cells
            .get(2)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .unwrap_or_default();
        let source = cells
            .get(3)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .unwrap_or_default();
        let confirmed_at = cells
            .get(4)
            .map(|cell| decode_cell(cell).unwrap_or_default())
            .unwrap_or_default();
        let row = ConfirmedFieldRow {
            field,
            meaning,
            definition,
            source,
            confirmed_at,
        };
        by_field.insert(row.field.clone(), row);
    }
    Ok(by_field.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<ConfirmedFieldRow> {
        vec![
            ConfirmedFieldRow {
                field: "orders.amount".to_string(),
                meaning: "订单金额".to_string(),
                definition: "含税成交金额".to_string(),
                source: SOURCE_HUMAN.to_string(),
                confirmed_at: "2026-12-10T03:00:00Z".to_string(),
            },
            ConfirmedFieldRow {
                field: "orders.note".to_string(),
                meaning: "备注|说明".to_string(),
                definition: String::new(),
                source: SOURCE_HUMAN.to_string(),
                confirmed_at: String::new(),
            },
        ]
    }

    #[test]
    fn contract_round_trips_through_parse() {
        let rows = sample();
        let text = render_confirmed_contract(&rows, ExportLang::Zh);
        let parsed = parse_confirmed_contract(&text).unwrap();
        assert_eq!(parsed.len(), 2);
        let amount = parsed
            .iter()
            .find(|row| row.field == "orders.amount")
            .unwrap();
        assert_eq!(amount.meaning, "订单金额");
        assert_eq!(amount.definition, "含税成交金额");
        assert_eq!(amount.confirmed_at, "2026-12-10T03:00:00Z");
        let note = parsed
            .iter()
            .find(|row| row.field == "orders.note")
            .unwrap();
        assert_eq!(note.meaning, "备注|说明");
        assert!(note.definition.is_empty());
    }

    #[test]
    fn contract_carries_the_standard_sections() {
        let rows = sample();
        let zh = render_confirmed_contract(&rows, ExportLang::Zh);
        assert!(zh.starts_with("# 05-1 · 已确认口径"));
        assert!(zh.contains("> **文档**"));
        assert!(zh.contains("> **数据**"));
        assert!(zh.contains("> **密级**"));
        assert!(zh.contains("## 这是什么"));
        assert!(zh.contains("## 怎么填"));
        assert!(zh.contains("## 当前状态：2 条"));
        assert!(zh.contains("## 填写示例"));
        assert!(zh.contains("## 确认之后会发生什么"));
        let en = render_confirmed_contract(&rows, ExportLang::En);
        assert!(en.starts_with("# 05-1 · Confirmed semantics"));
        assert!(en.contains("## What this is"));
    }

    #[test]
    fn empty_contract_still_parses_to_no_rows() {
        let text = render_confirmed_contract(&[], ExportLang::Zh);
        assert!(text.contains("## 当前状态：0 条"));
        assert!(parse_confirmed_contract(&text).unwrap().is_empty());
    }

    #[test]
    fn parse_ignores_header_separator_and_blank_lines() {
        let text = "\n| 字段 | 中文含义 | 口径 | 来源 | 确认时间 |\n| --- | --- | --- | --- | --- |\n| a.b | 甲 | 乙 | 人工 |\n";
        let parsed = parse_confirmed_contract(text).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].field, "a.b");
    }

    #[test]
    fn last_edit_wins_for_duplicate_fields() {
        let text = "| 字段 | 中文含义 | 口径 | 来源 | 确认时间 |\n| --- | --- | --- | --- | --- |\n| a.b | 旧 | | 人工 |\n| a.b | 新 | | 人工 |\n";
        let parsed = parse_confirmed_contract(text).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].meaning, "新");
    }

    #[test]
    fn split_field_ref_needs_table_and_column() {
        assert_eq!(
            split_field_ref("analytics.orders.amount"),
            Some(("analytics.orders".to_string(), "amount".to_string()))
        );
        assert!(split_field_ref("no_dot").is_none());
        assert!(split_field_ref(".x").is_none());
    }
}

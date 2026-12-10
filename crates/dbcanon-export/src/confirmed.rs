use std::collections::BTreeMap;

use dbcanon_types::DbCanonError;

use crate::markdown::{decode_cell, escape_cell, is_separator_row, render_row, split_row};

pub const CONFIRMED_CONTRACT_FILE: &str = "已确认口径.md";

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

pub fn render_confirmed_contract(rows: &[ConfirmedFieldRow]) -> String {
    let mut out = String::new();
    out.push_str("# 已确认口径\n\n");
    out.push_str("> 本文件是「已确认口径」的唯一人工编辑入口，应用会把它读回作为人工确认。\n");
    out.push_str("> 直接改「中文含义 / 口径 / 来源」即可；重新扫描或发布时会把修改摄入为人工确认，并给出变更对比，不会静默覆盖。\n");
    out.push_str("> 字段列格式为 `表名.字段名`。删除整行不会自动取消确认（会在变更对比里提示），以免误删。\n");
    out.push_str(
        "> 来源列建议填「人工」。确认时间建议用 ISO8601（如 2026-12-10T03:00:00Z），可留空。\n\n",
    );
    out.push_str(&render_row(&[
        HEADER_FIELD.to_string(),
        HEADER_MEANING.to_string(),
        HEADER_DEFINITION.to_string(),
        HEADER_SOURCE.to_string(),
        HEADER_CONFIRMED_AT.to_string(),
    ]));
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
        let text = render_confirmed_contract(&rows);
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

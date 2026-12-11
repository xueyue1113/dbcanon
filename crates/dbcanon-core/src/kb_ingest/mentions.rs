use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::kb_ingest::frontmatter::Frontmatter;
use crate::kb_ingest::MENTION_STATUS_UNCONFIRMED;

const FILE_SUFFIXES: [&str; 20] = [
    "md", "markdown", "json", "yaml", "yml", "toml", "sql", "csv", "tsv", "txt", "log", "html",
    "htm", "xml", "pdf", "png", "jpg", "jpeg", "svg", "rs",
];

/// Where a table/column mention was written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionOrigin {
    Frontmatter,
    Body,
}

/// One explicit mention of a table or a table.column inside a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub evidence: String,
    pub origin: MentionOrigin,
    pub status: String,
}

/// Collects mentions declared in frontmatter plus `table.column` occurrences in the body.
pub fn collect(frontmatter: &Frontmatter, body: &str) -> Vec<Mention> {
    let mut mentions: BTreeMap<(String, Option<String>), Mention> = BTreeMap::new();
    for table in &frontmatter.tables {
        let trimmed = table.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mention = Mention {
            table: trimmed.to_string(),
            column: None,
            evidence: format!("frontmatter tables: {trimmed}"),
            origin: MentionOrigin::Frontmatter,
            status: MENTION_STATUS_UNCONFIRMED.to_string(),
        };
        mentions
            .entry((trimmed.to_ascii_lowercase(), None))
            .or_insert(mention);
    }
    for entry in &frontmatter.columns {
        let trimmed = entry.trim();
        let Some((table, column)) = trimmed.split_once('.') else {
            continue;
        };
        let (table, column) = (table.trim(), column.trim());
        if table.is_empty() || column.is_empty() {
            continue;
        }
        let mention = Mention {
            table: table.to_string(),
            column: Some(column.to_string()),
            evidence: format!("frontmatter columns: {table}.{column}"),
            origin: MentionOrigin::Frontmatter,
            status: MENTION_STATUS_UNCONFIRMED.to_string(),
        };
        mentions
            .entry((
                table.to_ascii_lowercase(),
                Some(column.to_ascii_lowercase()),
            ))
            .or_insert(mention);
    }
    for (table, column, evidence) in body_mentions(body) {
        mentions
            .entry((
                table.to_ascii_lowercase(),
                Some(column.to_ascii_lowercase()),
            ))
            .or_insert(Mention {
                table,
                column: Some(column),
                evidence,
                origin: MentionOrigin::Body,
                status: MENTION_STATUS_UNCONFIRMED.to_string(),
            });
    }
    mentions.into_values().collect()
}

fn body_mentions(body: &str) -> Vec<(String, String, String)> {
    let chars: Vec<char> = body.chars().collect();
    let mut found = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !is_identifier_start(chars[index]) {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && is_identifier_char(chars[index]) {
            index += 1;
        }
        if index >= chars.len() || chars[index] != '.' {
            continue;
        }
        let dot = index;
        let mut end = dot + 1;
        if end >= chars.len() || !is_identifier_start(chars[end]) {
            continue;
        }
        while end < chars.len() && is_identifier_char(chars[end]) {
            end += 1;
        }
        let table: String = chars[start..dot].iter().collect();
        let column: String = chars[dot + 1..end].iter().collect();
        let before = start.checked_sub(1).and_then(|value| chars.get(value));
        let after = chars.get(end);
        let looks_like_path = before.is_some_and(|value| is_path_separator(*value))
            || after.is_some_and(|value| is_path_separator(*value));
        let looks_like_file = FILE_SUFFIXES.contains(&column.to_ascii_lowercase().as_str());
        if !looks_like_path && !looks_like_file {
            let evidence: String = chars[start..end].iter().collect();
            found.push((table, column, evidence));
        }
        index = end;
    }
    found
}

fn is_identifier_start(value: char) -> bool {
    value.is_ascii_alphabetic() || value == '_'
}

fn is_identifier_char(value: char) -> bool {
    value.is_ascii_alphanumeric() || value == '_'
}

fn is_path_separator(value: char) -> bool {
    matches!(value, '/' | '\\' | '.' | '-' | '@')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_pairs(body: &str) -> Vec<(String, String)> {
        body_mentions(body)
            .into_iter()
            .map(|(table, column, _)| (table, column))
            .collect()
    }

    #[test]
    fn table_column_in_prose_is_a_mention() {
        assert_eq!(
            body_pairs("主键取自 bseg.mandt，客户字段。"),
            vec![("bseg".to_string(), "mandt".to_string())]
        );
    }

    #[test]
    fn file_names_and_paths_are_not_mentions() {
        assert!(body_pairs("详见 docs/readme.md 与 report.json").is_empty());
        assert!(body_pairs("路径 wiki/bseg/mandt.md").is_empty());
        assert!(body_pairs("版本 v1.2 已发布").is_empty());
        assert!(body_pairs("见 e.g. 示例").is_empty());
    }

    #[test]
    fn frontmatter_declarations_become_mentions() {
        let frontmatter = Frontmatter {
            tables: vec!["bseg".to_string()],
            columns: vec!["vbrk.vbeln".to_string(), "broken".to_string()],
            ..Frontmatter::default()
        };
        let mentions = collect(&frontmatter, "");
        assert_eq!(mentions.len(), 2);
        assert_eq!(mentions[0].table, "bseg");
        assert_eq!(mentions[0].column, None);
        assert_eq!(mentions[0].origin, MentionOrigin::Frontmatter);
        assert_eq!(mentions[1].table, "vbrk");
        assert_eq!(mentions[1].column.as_deref(), Some("vbeln"));
        assert!(mentions
            .iter()
            .all(|mention| mention.status == MENTION_STATUS_UNCONFIRMED));
    }

    #[test]
    fn a_mention_appearing_twice_is_recorded_once() {
        let mentions = collect(
            &Frontmatter::default(),
            "bseg.mandt 是客户字段。再次出现 BSEG.MANDT 时仍是一条。",
        );
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].evidence, "bseg.mandt");
        assert_eq!(mentions[0].origin, MentionOrigin::Body);
    }

    #[test]
    fn every_mention_carries_the_unconfirmed_status() {
        let mentions = collect(&Frontmatter::default(), "vbrk.vbeln 是销售凭证号");
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].status, MENTION_STATUS_UNCONFIRMED);
    }
}

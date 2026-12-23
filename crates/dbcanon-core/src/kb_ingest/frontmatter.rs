use crate::kb_ingest::SourceType;

const FRONTMATTER_FENCE: &str = "---";
const FRONTMATTER_END_ALTERNATIVE: &str = "...";

/// The frontmatter fields this product reads; every other key is ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frontmatter {
    pub source_type: Option<SourceType>,
    pub declared_source_type: Option<String>,
    pub title: Option<String>,
    pub declared_source_path: Option<String>,
    pub tables: Vec<String>,
    pub columns: Vec<String>,
    pub notes: Vec<String>,
}

/// Splits a Markdown file into its YAML frontmatter block and the body text.
pub fn split(text: &str) -> (Option<String>, String) {
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return (None, String::new());
    };
    if first.trim_end() != FRONTMATTER_FENCE {
        return (None, text);
    }
    let mut block = String::new();
    let mut consumed = first.len();
    for line in lines {
        let trimmed = line.trim_end();
        consumed += line.len();
        if trimmed == FRONTMATTER_FENCE || trimmed == FRONTMATTER_END_ALTERNATIVE {
            let body = text[consumed..].trim_start_matches('\n').to_string();
            return (Some(block), body);
        }
        block.push_str(line);
    }
    (None, text)
}

/// Reads the known keys out of a frontmatter block; unknown or malformed YAML never fails.
pub fn parse(block: &str) -> Frontmatter {
    let mut parsed = Frontmatter::default();
    let value: serde_yaml::Value = match serde_yaml::from_str(block) {
        Ok(value) => value,
        Err(error) => {
            parsed
                .notes
                .push(format!("frontmatter 解析失败，按未声明处理：{error}"));
            return parsed;
        }
    };
    let Some(mapping) = value.as_mapping() else {
        parsed
            .notes
            .push("frontmatter 不是键值结构，按未声明处理".to_string());
        return parsed;
    };
    let lookup = |keys: &[&str]| -> Option<&serde_yaml::Value> {
        keys.iter().find_map(|key| mapping.get(*key))
    };
    if let Some(raw) = lookup(&["source_type", "source-type", "sourceType"]).and_then(as_text) {
        match SourceType::parse(&raw) {
            Some(kind) => parsed.source_type = Some(kind),
            None => parsed
                .notes
                .push(format!("frontmatter 声明的来源类型无法识别：{raw}")),
        }
        parsed.declared_source_type = Some(raw);
    }
    parsed.title = lookup(&["title"]).and_then(as_text);
    parsed.declared_source_path = lookup(&[
        "source_path",
        "source-path",
        "sourcePath",
        "original_path",
        "path",
    ])
    .and_then(as_text);
    parsed.tables = lookup(&["tables", "table"])
        .map(text_list)
        .unwrap_or_default();
    parsed.columns = lookup(&["columns", "column"])
        .map(text_list)
        .unwrap_or_default();
    parsed
}

fn as_text(value: &serde_yaml::Value) -> Option<String> {
    match value {
        serde_yaml::Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        serde_yaml::Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn text_list(value: &serde_yaml::Value) -> Vec<String> {
    match value {
        serde_yaml::Value::Sequence(items) => items.iter().filter_map(as_text).collect(),
        serde_yaml::Value::String(text) => text
            .split([',', '，', ' ', '\n'])
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_block_is_split_from_the_body() {
        let text = "---\nsource_type: table_doc\ntitle: BSEG\n---\n# 表说明\n正文\n";
        let (block, body) = split(text);
        assert_eq!(
            block.as_deref(),
            Some("source_type: table_doc\ntitle: BSEG\n")
        );
        assert_eq!(body, "# 表说明\n正文\n");
    }

    #[test]
    fn a_file_without_frontmatter_keeps_the_whole_text_as_body() {
        let (block, body) = split("# 只有正文\n会员编码\n");
        assert!(block.is_none());
        assert_eq!(body, "# 只有正文\n会员编码\n");
    }

    #[test]
    fn crlf_and_bom_are_normalised() {
        let text = "\u{feff}---\r\nsource_type: etl_sql\r\n---\r\n正文\r\n";
        let (block, body) = split(text);
        assert_eq!(block.as_deref(), Some("source_type: etl_sql\n"));
        assert_eq!(body, "正文\n");
    }

    #[test]
    fn an_unterminated_block_is_treated_as_body() {
        let text = "---\nsource_type: etl_sql\n正文没有结束标记\n";
        let (block, body) = split(text);
        assert!(block.is_none());
        assert_eq!(body, text);
    }

    #[test]
    fn known_keys_are_read_and_unknown_keys_are_ignored() {
        let block = "source_type: business_note\ntitle: 会员口径\nsource_path: etl/member.sql\ntables:\n  - bseg\n  - vbrk\ncolumns: [bseg.mandt, vbrk.vbeln]\nowner: nobody\n";
        let parsed = parse(block);
        assert_eq!(parsed.source_type, Some(SourceType::BusinessNote));
        assert_eq!(parsed.title.as_deref(), Some("会员口径"));
        assert_eq!(
            parsed.declared_source_path.as_deref(),
            Some("etl/member.sql")
        );
        assert_eq!(parsed.tables, vec!["bseg", "vbrk"]);
        assert_eq!(parsed.columns, vec!["bseg.mandt", "vbrk.vbeln"]);
        assert!(parsed.notes.is_empty());
    }

    #[test]
    fn chinese_source_type_names_are_accepted() {
        assert_eq!(
            parse("source_type: 表文档\n").source_type,
            Some(SourceType::TableDoc)
        );
        assert_eq!(
            parse("source_type: 业务说明\n").source_type,
            Some(SourceType::BusinessNote)
        );
    }

    #[test]
    fn an_unknown_source_type_is_reported_and_left_unset() {
        let parsed = parse("source_type: spreadsheet\n");
        assert_eq!(parsed.source_type, None);
        assert_eq!(parsed.declared_source_type.as_deref(), Some("spreadsheet"));
        assert!(parsed.notes[0].contains("无法识别"), "{:?}", parsed.notes);
    }

    #[test]
    fn malformed_yaml_is_reported_instead_of_failing() {
        let parsed = parse("source_type: [unclosed\n");
        assert_eq!(parsed.source_type, None);
        assert!(parsed.notes[0].contains("解析失败"), "{:?}", parsed.notes);
    }

    #[test]
    fn a_scalar_tables_value_is_split_on_commas() {
        let parsed = parse("tables: bseg, vbrk\n");
        assert_eq!(parsed.tables, vec!["bseg", "vbrk"]);
    }

    #[test]
    fn kb_wiki_frontmatter_roundtrips_with_kb_ingest() {
        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![
                    dbcanon_types::TableMeta {
                        name: "dwd_order".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单宽表".to_string()),
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            primary_key: true,
                            unique: true,
                            comment: Some("订单号".to_string()),
                            comment_source: Some("source_db".to_string()),
                        }],
                    },
                    dbcanon_types::TableMeta {
                        name: "ods_order".to_string(),
                        kind: "table".to_string(),
                        comment: Some("原始订单".to_string()),
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            primary_key: true,
                            unique: true,
                            comment: Some("订单号".to_string()),
                            comment_source: Some("source_db".to_string()),
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let fks = [dbcanon_export::relations::ForeignKey {
            table: "dwd_order".to_string(),
            column: "order_id".to_string(),
            ref_table: "ods_order".to_string(),
            ref_column: "order_id".to_string(),
        }];
        let bundle = dbcanon_export::presets::render_preset_bundle(
            &snapshot,
            None,
            None,
            &fks,
            None,
            dbcanon_export::presets::PresetRenderOptions {
                preset: dbcanon_export::ExportPreset::KbWiki,
                audience: dbcanon_export::ExportAudience::Full,
                wiki_link_style: dbcanon_export::WikiLinkStyle::Relative,
                lang: dbcanon_types::ExportLang::Zh,
                generated_at: "2026-12-23T00:00:00Z",
                source_label: "demo",
                max_rag_chunk_tokens: None,
            },
        );
        let dwd_md = bundle
            .files
            .iter()
            .find(|(path, _)| path == "tables/dwd_order.md")
            .map(|(_, body)| body.as_str())
            .expect("dwd_order.md missing");
        let (block, body) = split(dwd_md);
        let block = block.expect("frontmatter block missing");
        assert!(block.contains("upstream:"));
        assert!(block.contains("downstream:"));
        assert!(block.contains("layer:"));
        assert!(block.contains("updated_at:"));
        assert!(block.contains("tags:"));
        assert!(block.contains("issue_count:"));
        assert!(block.contains("schema:"));
        assert!(body.contains("# dwd_order"));
        let parsed = parse(&block);
        assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
        assert_eq!(parsed.source_type, Some(SourceType::TableDoc));
        assert_eq!(parsed.title.as_deref(), Some("dwd_order"));
        assert_eq!(parsed.tables, vec!["dwd_order"]);
    }
}

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::KbError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SectionKind {
    Prose,
    Table,
    Sql,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeFence {
    pub language: String,
    pub code: String,
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedSection {
    pub breadcrumb: Vec<String>,
    pub kind: SectionKind,
    pub text: String,
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedDocument {
    pub source_path: String,
    pub format: String,
    pub title: String,
    pub frontmatter: BTreeMap<String, String>,
    pub headings: Vec<Heading>,
    pub wiki_links: Vec<String>,
    pub sql_fences: Vec<CodeFence>,
    pub tables: Vec<MarkdownTable>,
    pub sections: Vec<ParsedSection>,
    pub raw_text: String,
}

pub fn parse_document(source_path: &str, content: &str) -> Result<ParsedDocument, KbError> {
    let ext = Path::new(source_path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" => Ok(parse_markdown(source_path, content)),
        "txt" => Ok(parse_text(source_path, content)),
        "csv" => Ok(parse_csv(source_path, content)),
        "json" => parse_json(source_path, content),
        other => Err(KbError::Unsupported(format!(
            "unsupported knowledge document extension '.{other}'"
        ))),
    }
}

fn extract_frontmatter(lines: &[&str]) -> (BTreeMap<String, String>, usize) {
    let mut map = BTreeMap::new();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return (map, 0);
    }
    let mut end_idx = None;
    for (idx, line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            end_idx = Some(idx);
            break;
        }
    }
    let Some(end) = end_idx else {
        return (map, 0);
    };
    let yaml_block = lines[1..end].join("\n");
    if let Ok(serde_yaml::Value::Mapping(entries)) =
        serde_yaml::from_str::<serde_yaml::Value>(&yaml_block)
    {
        for (k, v) in entries {
            let key = match k {
                serde_yaml::Value::String(s) => s,
                other => format!("{other:?}"),
            };
            let val = match v {
                serde_yaml::Value::String(s) => s,
                serde_yaml::Value::Number(n) => n.to_string(),
                serde_yaml::Value::Bool(b) => b.to_string(),
                serde_yaml::Value::Sequence(seq) => seq
                    .into_iter()
                    .map(|item| match item {
                        serde_yaml::Value::String(s) => s,
                        other => format!("{other:?}"),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                serde_yaml::Value::Null => String::new(),
                other => format!("{other:?}"),
            };
            map.insert(key, val);
        }
    }
    (map, end + 1)
}

fn extract_wiki_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut cursor = 0;
    while let Some(open_rel) = text[cursor..].find("[[") {
        let start = cursor + open_rel + 2;
        let Some(close_rel) = text[start..].find("]]") else {
            break;
        };
        let inner = text[start..start + close_rel].trim();
        let target = inner
            .split('|')
            .next()
            .unwrap_or(inner)
            .split('#')
            .next()
            .unwrap_or(inner)
            .trim();
        if !target.is_empty() && !links.contains(&target.to_string()) {
            links.push(target.to_string());
        }
        cursor = start + close_rel + 2;
    }
    links
}

fn parse_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_matches('|');
    trimmed.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c == '|' || c == '-' || c == ':' || c.is_whitespace())
}

fn parse_heading(line: &str) -> Option<(u8, String)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &line[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim().to_string();
    if text.is_empty() {
        return None;
    }
    Some((hashes as u8, text))
}

fn flush_prose(
    sections: &mut Vec<ParsedSection>,
    buf: &mut Vec<String>,
    breadcrumb: &[String],
    start_line: usize,
    end_line: usize,
) {
    let text = buf.join("\n").trim().to_string();
    buf.clear();
    if !text.is_empty() {
        sections.push(ParsedSection {
            breadcrumb: breadcrumb.to_vec(),
            kind: SectionKind::Prose,
            text,
            start_line,
            end_line,
        });
    }
}

pub fn parse_markdown(source_path: &str, content: &str) -> ParsedDocument {
    let lines: Vec<&str> = content.lines().collect();
    let (frontmatter, start_idx) = extract_frontmatter(&lines);
    let mut headings = Vec::new();
    let mut sql_fences = Vec::new();
    let mut tables = Vec::new();
    let mut sections = Vec::new();
    let mut breadcrumb_stack: Vec<(u8, String)> = Vec::new();
    let mut prose_buf: Vec<String> = Vec::new();
    let mut prose_start = start_idx + 1;

    let current_breadcrumb =
        |stack: &[(u8, String)]| -> Vec<String> { stack.iter().map(|(_, t)| t.clone()).collect() };

    let mut i = start_idx;
    while i < lines.len() {
        let line = lines[i];
        let line_no = i + 1;
        let trimmed = line.trim();

        if let Some(fence_rest) = trimmed.strip_prefix("```") {
            flush_prose(
                &mut sections,
                &mut prose_buf,
                &current_breadcrumb(&breadcrumb_stack),
                prose_start,
                line_no.saturating_sub(1),
            );
            let lang = fence_rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let fence_start = line_no;
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            let fence_end = i + 1;
            let code = code_lines.join("\n");
            let is_sql = matches!(
                lang.as_str(),
                "sql"
                    | "mysql"
                    | "postgres"
                    | "postgresql"
                    | "sqlite"
                    | "clickhouse"
                    | "doris"
                    | "starrocks"
                    | "mssql"
                    | "tsql"
            );
            if is_sql {
                sql_fences.push(CodeFence {
                    language: lang.clone(),
                    code: code.clone(),
                    start_line: fence_start,
                    end_line: fence_end,
                });
                sections.push(ParsedSection {
                    breadcrumb: current_breadcrumb(&breadcrumb_stack),
                    kind: SectionKind::Sql,
                    text: code,
                    start_line: fence_start,
                    end_line: fence_end,
                });
            } else if !code.trim().is_empty() {
                sections.push(ParsedSection {
                    breadcrumb: current_breadcrumb(&breadcrumb_stack),
                    kind: SectionKind::Prose,
                    text: code,
                    start_line: fence_start,
                    end_line: fence_end,
                });
            }
            i += 1;
            prose_start = i + 1;
            continue;
        }

        if let Some((level, text)) = parse_heading(trimmed) {
            flush_prose(
                &mut sections,
                &mut prose_buf,
                &current_breadcrumb(&breadcrumb_stack),
                prose_start,
                line_no.saturating_sub(1),
            );
            headings.push(Heading {
                level,
                text: text.clone(),
                line: line_no,
            });
            while breadcrumb_stack
                .last()
                .is_some_and(|(lvl, _)| *lvl >= level)
            {
                breadcrumb_stack.pop();
            }
            breadcrumb_stack.push((level, text));
            i += 1;
            prose_start = i + 1;
            continue;
        }

        if trimmed.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]) {
            flush_prose(
                &mut sections,
                &mut prose_buf,
                &current_breadcrumb(&breadcrumb_stack),
                prose_start,
                line_no.saturating_sub(1),
            );
            let tbl_start = line_no;
            let headers = parse_table_row(line);
            let mut tbl_lines = vec![line.to_string(), lines[i + 1].to_string()];
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim().contains('|') && !lines[i].trim().is_empty() {
                rows.push(parse_table_row(lines[i]));
                tbl_lines.push(lines[i].to_string());
                i += 1;
            }
            let tbl_end = i;
            tables.push(MarkdownTable {
                headers,
                rows,
                start_line: tbl_start,
                end_line: tbl_end,
            });
            sections.push(ParsedSection {
                breadcrumb: current_breadcrumb(&breadcrumb_stack),
                kind: SectionKind::Table,
                text: tbl_lines.join("\n"),
                start_line: tbl_start,
                end_line: tbl_end,
            });
            prose_start = i + 1;
            continue;
        }

        if prose_buf.is_empty() {
            prose_start = line_no;
        }
        prose_buf.push(line.to_string());
        i += 1;
    }

    flush_prose(
        &mut sections,
        &mut prose_buf,
        &current_breadcrumb(&breadcrumb_stack),
        prose_start,
        lines.len(),
    );

    let wiki_links = extract_wiki_links(content);
    let title = frontmatter
        .get("title")
        .cloned()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| headings.first().map(|h| h.text.clone()))
        .unwrap_or_else(|| default_title(source_path));

    ParsedDocument {
        source_path: source_path.to_string(),
        format: "markdown".to_string(),
        title,
        frontmatter,
        headings,
        wiki_links,
        sql_fences,
        tables,
        sections,
        raw_text: content.to_string(),
    }
}

pub fn parse_text(source_path: &str, content: &str) -> ParsedDocument {
    let line_count = content.lines().count().max(1);
    let title = default_title(source_path);
    ParsedDocument {
        source_path: source_path.to_string(),
        format: "text".to_string(),
        title: title.clone(),
        frontmatter: BTreeMap::new(),
        headings: Vec::new(),
        wiki_links: extract_wiki_links(content),
        sql_fences: Vec::new(),
        tables: Vec::new(),
        sections: vec![ParsedSection {
            breadcrumb: vec![title],
            kind: SectionKind::Prose,
            text: content.to_string(),
            start_line: 1,
            end_line: line_count,
        }],
        raw_text: content.to_string(),
    }
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                cells.push(current.trim().to_string());
                current.clear();
            }
            other => current.push(other),
        }
    }
    cells.push(current.trim().to_string());
    cells
}

pub fn parse_csv(source_path: &str, content: &str) -> ParsedDocument {
    let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
    let title = default_title(source_path);
    let mut tables = Vec::new();
    let mut flattened = Vec::new();
    if let Some((first, rest)) = lines.split_first() {
        let headers = split_csv_line(first);
        let rows: Vec<Vec<String>> = rest.iter().map(|l| split_csv_line(l)).collect();
        for row in &rows {
            let pairs: Vec<String> = headers
                .iter()
                .zip(row.iter())
                .map(|(h, v)| format!("{h}: {v}"))
                .collect();
            flattened.push(pairs.join(" | "));
        }
        tables.push(MarkdownTable {
            headers,
            rows,
            start_line: 1,
            end_line: lines.len(),
        });
    }
    ParsedDocument {
        source_path: source_path.to_string(),
        format: "csv".to_string(),
        title: title.clone(),
        frontmatter: BTreeMap::new(),
        headings: Vec::new(),
        wiki_links: Vec::new(),
        sql_fences: Vec::new(),
        tables,
        sections: vec![ParsedSection {
            breadcrumb: vec![title],
            kind: SectionKind::Table,
            text: flattened.join("\n"),
            start_line: 1,
            end_line: lines.len().max(1),
        }],
        raw_text: content.to_string(),
    }
}

fn flatten_json_value(prefix: &str, val: &Value, out: &mut Vec<String>) {
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_json_value(&key, v, out);
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                let key = format!("{prefix}[{idx}]");
                flatten_json_value(&key, item, out);
            }
        }
        Value::String(s) => out.push(format!("{prefix}: {s}")),
        Value::Number(n) => out.push(format!("{prefix}: {n}")),
        Value::Bool(b) => out.push(format!("{prefix}: {b}")),
        Value::Null => {}
    }
}

pub fn parse_json(source_path: &str, content: &str) -> Result<ParsedDocument, KbError> {
    let value: Value =
        serde_json::from_str(content).map_err(|e| KbError::Parse(format!("invalid json: {e}")))?;
    let mut lines = Vec::new();
    flatten_json_value("", &value, &mut lines);
    let title = default_title(source_path);
    let end_line = lines.len().max(1);
    Ok(ParsedDocument {
        source_path: source_path.to_string(),
        format: "json".to_string(),
        title: title.clone(),
        frontmatter: BTreeMap::new(),
        headings: Vec::new(),
        wiki_links: Vec::new(),
        sql_fences: Vec::new(),
        tables: Vec::new(),
        sections: vec![ParsedSection {
            breadcrumb: vec![title],
            kind: SectionKind::Prose,
            text: lines.join("\n"),
            start_line: 1,
            end_line,
        }],
        raw_text: content.to_string(),
    })
}

fn default_title(source_path: &str) -> String {
    Path::new(source_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(source_path)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_markdown_recognizes_doris_starrocks_mssql_and_tsql_fences() {
        let md = "\
# SQL Notes

```doris
SELECT 1 FROM dwd_a;
```

```starrocks
SELECT 2 FROM dwd_b;
```

```mssql
SELECT TOP 1 * FROM dbo.orders;
```

```tsql
SELECT TOP 1 * FROM dbo.users;
```
";
        let doc = parse_markdown("notes.md", md);
        let langs: Vec<&str> = doc.sql_fences.iter().map(|f| f.language.as_str()).collect();
        assert_eq!(langs, vec!["doris", "starrocks", "mssql", "tsql"]);
    }
}

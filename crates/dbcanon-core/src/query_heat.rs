use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::time::now_iso8601;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlparser::ast::{
    BinaryOperator, Expr, JoinOperator, Query, SetExpr, Statement, TableFactor, TableObject,
};
use sqlparser::dialect::{GenericDialect, MySqlDialect, PostgreSqlDialect};
use sqlparser::parser::Parser;

use crate::lineage::parse_files::split_csv_line;

pub const QUERY_HEAT_FILE: &str = ".dbcanon/query-heat.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableHeatEntry {
    pub table: String,
    pub query_count: u64,
    pub select_count: u64,
    pub write_count: u64,
    pub join_count: u64,
    pub heat_score: u8,
    pub tier: String,
    pub last_seen: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequentJoinPair {
    pub left_table: String,
    pub right_table: String,
    pub join_columns: Vec<String>,
    pub frequency: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryLogLineageEdge {
    pub source_table: String,
    pub target_table: String,
    pub frequency: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryHeatReport {
    pub generated_at: String,
    pub source_format: String,
    pub total_queries_parsed: u64,
    pub hot_count: usize,
    pub warm_count: usize,
    pub cold_count: usize,
    pub zombie_count: usize,
    pub tables: Vec<TableHeatEntry>,
    pub frequent_joins: Vec<FrequentJoinPair>,
    pub inferred_lineage: Vec<QueryLogLineageEdge>,
    pub zombie_tables: Vec<String>,
    pub warnings: Vec<String>,
}

struct QueryRecord {
    sql: String,
    calls: u64,
    last_seen: Option<String>,
}

#[derive(Default)]
struct TableStats {
    display: String,
    query_count: u64,
    select_count: u64,
    write_count: u64,
    join_count: u64,
    last_seen: Option<String>,
}

struct ParsedQueryRefs {
    read_tables: BTreeSet<String>,
    write_tables: BTreeSet<String>,
    joins: Vec<(String, String, Vec<String>)>,
}

fn bare_table_name(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_end_matches(';')
        .trim_matches(|c: char| matches!(c, '`' | '"' | '[' | ']'));
    cleaned
        .rsplit('.')
        .next()
        .unwrap_or(cleaned)
        .trim_matches(|c: char| matches!(c, '`' | '"' | '[' | ']'))
        .to_ascii_lowercase()
}

fn is_valid_table_ident(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    let reserved = [
        "select", "from", "where", "join", "inner", "left", "right", "full", "cross", "on", "as",
        "group", "order", "by", "having", "limit", "offset", "union", "all", "values", "set",
        "into", "dual", "unnest", "lateral", "with", "case", "when", "then", "else", "end",
        "distinct", "and", "or", "not", "null", "true", "false", "exists", "in", "like", "between",
    ];
    if reserved.contains(&name) {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$'))
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn parse_record_value(val: &Value) -> Option<QueryRecord> {
    let obj = val.as_object()?;
    let sql = ["sql", "query", "digest_text", "statement", "query_text"]
        .iter()
        .find_map(|k| {
            obj.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;
    let calls = ["calls", "count", "executions", "exec_count", "frequency"]
        .iter()
        .find_map(|k| {
            obj.get(*k).and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
            })
        })
        .unwrap_or(1)
        .max(1);
    let last_seen = ["last_seen", "timestamp", "event_time", "last_seen_at", "ts"]
        .iter()
        .find_map(|k| {
            obj.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
    Some(QueryRecord {
        sql: sql.to_string(),
        calls,
        last_seen,
    })
}

fn detect_format(content: &str, hint: Option<&str>) -> String {
    if let Some(h) = hint.map(|s| s.trim().to_ascii_lowercase()) {
        if !h.is_empty() && h != "auto" {
            return match h.as_str() {
                "jsonl" | "ndjson" => "jsonl".to_string(),
                "json" => "json".to_string(),
                "csv" | "tsv" => "csv".to_string(),
                _ => "sql".to_string(),
            };
        }
    }
    let trimmed = content.trim();
    if trimmed.starts_with('[') {
        return "json".to_string();
    }
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if val.as_object().is_some_and(|o| {
                o.get("queries").is_some_and(Value::is_array)
                    || o.get("records").is_some_and(Value::is_array)
                    || o.get("rows").is_some_and(Value::is_array)
                    || o.get("data").is_some_and(Value::is_array)
            }) {
                return "json".to_string();
            }
        }
        return "jsonl".to_string();
    }
    if let Some(first_line) = trimmed.lines().find(|l| !l.trim().is_empty()) {
        let cols: Vec<String> = split_csv_line(first_line.trim_start_matches('\u{feff}'))
            .into_iter()
            .map(|c| c.trim().to_ascii_lowercase())
            .collect();
        if cols.len() >= 2
            && cols
                .iter()
                .any(|c| matches!(c.as_str(), "sql" | "query" | "digest_text" | "statement"))
        {
            return "csv".to_string();
        }
    }
    "sql".to_string()
}

fn parse_csv_records(content: &str, warnings: &mut Vec<String>) -> Vec<QueryRecord> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let stripped = content.trim_start_matches('\u{feff}');
    let first_line = stripped.lines().next().unwrap_or_default();
    let delim = if first_line.chars().filter(|c| *c == '\t').count()
        > first_line.chars().filter(|c| *c == ',').count()
    {
        '\t'
    } else {
        ','
    };
    let mut chars = stripped.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            c if c == delim && !in_quotes => {
                current_row.push(std::mem::take(&mut field));
            }
            '\n' if !in_quotes => {
                current_row.push(std::mem::take(&mut field));
                if current_row.iter().any(|c| !c.trim().is_empty()) {
                    rows.push(std::mem::take(&mut current_row));
                } else {
                    current_row.clear();
                }
            }
            '\r' if !in_quotes => {}
            other => field.push(other),
        }
    }
    if !field.is_empty() || !current_row.is_empty() {
        current_row.push(field);
        if current_row.iter().any(|c| !c.trim().is_empty()) {
            rows.push(current_row);
        }
    }
    if rows.is_empty() {
        return Vec::new();
    }
    let header: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let Some(sql_idx) = header.iter().position(|h| {
        matches!(
            h.as_str(),
            "sql" | "query" | "digest_text" | "statement" | "query_text"
        )
    }) else {
        warnings.push("CSV header missing sql/query/digest_text column".to_string());
        return Vec::new();
    };
    let calls_idx = header.iter().position(|h| {
        matches!(
            h.as_str(),
            "calls" | "count" | "executions" | "exec_count" | "frequency"
        )
    });
    let ts_idx = header.iter().position(|h| {
        matches!(
            h.as_str(),
            "last_seen" | "timestamp" | "event_time" | "last_seen_at" | "ts"
        )
    });
    let mut records = Vec::new();
    for row in rows.iter().skip(1) {
        let Some(sql) = row.get(sql_idx).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let calls = calls_idx
            .and_then(|i| row.get(i))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(1)
            .max(1);
        let last_seen = ts_idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        records.push(QueryRecord {
            sql: sql.to_string(),
            calls,
            last_seen,
        });
    }
    records
}

fn split_sql_statements(content: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut buf = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                buf.push(ch);
            }
            '"' if !in_single => {
                in_double = !in_double;
                buf.push(ch);
            }
            '-' if !in_single && !in_double && chars.peek() == Some(&'-') => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        buf.push('\n');
                        break;
                    }
                }
            }
            ';' if !in_single && !in_double => {
                let stmt = buf.trim().to_string();
                if !stmt.is_empty() {
                    statements.push(stmt);
                }
                buf.clear();
            }
            other => buf.push(other),
        }
    }
    let tail = buf.trim();
    if !tail.is_empty() {
        statements.push(tail.to_string());
    }
    if statements.len() == 1 && statements[0].contains('\n') {
        let lines: Vec<&str> = statements[0]
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let sql_lines = lines
            .iter()
            .filter(|l| {
                let head = l
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                matches!(
                    head.as_str(),
                    "SELECT" | "INSERT" | "UPDATE" | "CREATE" | "WITH" | "DELETE" | "MERGE"
                )
            })
            .count();
        if sql_lines >= 2 && sql_lines == lines.len() {
            return lines.into_iter().map(str::to_string).collect();
        }
    }
    statements
}

fn load_records(content: &str, format: &str, warnings: &mut Vec<String>) -> Vec<QueryRecord> {
    match format {
        "json" => match serde_json::from_str::<Value>(content.trim()) {
            Ok(Value::Array(items)) => items.iter().filter_map(parse_record_value).collect(),
            Ok(Value::Object(obj)) => {
                let arr = ["queries", "records", "rows", "data"]
                    .iter()
                    .find_map(|k| obj.get(*k).and_then(Value::as_array));
                if let Some(items) = arr {
                    items.iter().filter_map(parse_record_value).collect()
                } else {
                    parse_record_value(&Value::Object(obj))
                        .into_iter()
                        .collect()
                }
            }
            Ok(_) => Vec::new(),
            Err(err) => {
                warnings.push(format!("Failed to parse JSON query log: {err}"));
                Vec::new()
            }
        },
        "jsonl" => {
            let mut records = Vec::new();
            for (idx, line) in content.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(trimmed) {
                    Ok(val) => {
                        if let Some(rec) = parse_record_value(&val) {
                            records.push(rec);
                        }
                    }
                    Err(err) => {
                        if warnings.len() < 10 {
                            warnings.push(format!("Line {}: invalid JSON ({err})", idx + 1));
                        }
                    }
                }
            }
            records
        }
        "csv" => parse_csv_records(content, warnings),
        _ => split_sql_statements(content)
            .into_iter()
            .map(|sql| QueryRecord {
                sql,
                calls: 1,
                last_seen: None,
            })
            .collect(),
    }
}

fn collect_on_columns(expr: &Expr, cols: &mut BTreeSet<String>) {
    match expr {
        Expr::BinaryOp { left, op, right } => match op {
            BinaryOperator::Eq => {
                let mut left_col = None;
                let mut right_col = None;
                if let Expr::CompoundIdentifier(parts) = left.as_ref() {
                    left_col = parts.last().map(|i| i.value.to_ascii_lowercase());
                } else if let Expr::Identifier(ident) = left.as_ref() {
                    left_col = Some(ident.value.to_ascii_lowercase());
                }
                if let Expr::CompoundIdentifier(parts) = right.as_ref() {
                    right_col = parts.last().map(|i| i.value.to_ascii_lowercase());
                } else if let Expr::Identifier(ident) = right.as_ref() {
                    right_col = Some(ident.value.to_ascii_lowercase());
                }
                if let Some(l) = left_col {
                    if let Some(r) = right_col {
                        if l == r {
                            cols.insert(l);
                        } else {
                            cols.insert(format!("{l}={r}"));
                        }
                    }
                }
            }
            BinaryOperator::And | BinaryOperator::Or => {
                collect_on_columns(left, cols);
                collect_on_columns(right, cols);
            }
            _ => {}
        },
        Expr::Nested(inner) => collect_on_columns(inner, cols),
        _ => {}
    }
}

fn factor_table_name(factor: &TableFactor) -> Option<String> {
    match factor {
        TableFactor::Table { name, .. } => {
            let bare = bare_table_name(&name.to_string());
            is_valid_table_ident(&bare).then_some(bare)
        }
        _ => None,
    }
}

fn extract_from_table_factor(
    factor: &TableFactor,
    ctes: &BTreeSet<String>,
    refs: &mut ParsedQueryRefs,
) {
    match factor {
        TableFactor::Table { name, .. } => {
            let bare = bare_table_name(&name.to_string());
            if is_valid_table_ident(&bare) && !ctes.contains(&bare) {
                refs.read_tables.insert(bare);
            }
        }
        TableFactor::Derived { subquery, .. } => {
            extract_from_query(subquery, ctes, refs);
        }
        TableFactor::NestedJoin {
            table_with_joins, ..
        } => {
            extract_from_table_factor(&table_with_joins.relation, ctes, refs);
            let mut prev =
                factor_table_name(&table_with_joins.relation).filter(|t| !ctes.contains(t));
            for join in &table_with_joins.joins {
                extract_from_table_factor(&join.relation, ctes, refs);
                let right = factor_table_name(&join.relation).filter(|t| !ctes.contains(t));
                if let (Some(l), Some(r)) = (prev.as_deref(), right.as_deref()) {
                    if l != r {
                        let cols = extract_join_cols(&join.join_operator);
                        let (a, b) = if l <= r {
                            (l.to_string(), r.to_string())
                        } else {
                            (r.to_string(), l.to_string())
                        };
                        refs.joins.push((a, b, cols));
                    }
                }
                if right.is_some() && prev.is_none() {
                    prev = right;
                }
            }
        }
        _ => {}
    }
}

fn extract_join_cols(op: &JoinOperator) -> Vec<String> {
    let constraint = match op {
        JoinOperator::Join(c)
        | JoinOperator::Inner(c)
        | JoinOperator::Left(c)
        | JoinOperator::LeftOuter(c)
        | JoinOperator::Right(c)
        | JoinOperator::RightOuter(c)
        | JoinOperator::FullOuter(c)
        | JoinOperator::LeftSemi(c)
        | JoinOperator::RightSemi(c)
        | JoinOperator::LeftAnti(c)
        | JoinOperator::RightAnti(c)
        | JoinOperator::StraightJoin(c) => Some(c),
        _ => None,
    };
    let Some(constraint) = constraint else {
        return Vec::new();
    };
    let mut cols = BTreeSet::new();
    match constraint {
        sqlparser::ast::JoinConstraint::On(expr) => collect_on_columns(expr, &mut cols),
        sqlparser::ast::JoinConstraint::Using(idents) => {
            for ident in idents {
                cols.insert(ident.to_string().to_ascii_lowercase());
            }
        }
        _ => {}
    }
    cols.into_iter().collect()
}

fn extract_from_set_expr(body: &SetExpr, ctes: &BTreeSet<String>, refs: &mut ParsedQueryRefs) {
    match body {
        SetExpr::Select(select) => {
            for twj in &select.from {
                extract_from_table_factor(&twj.relation, ctes, refs);
                let mut seen_left = Vec::new();
                if let Some(t) = factor_table_name(&twj.relation).filter(|t| !ctes.contains(t)) {
                    seen_left.push(t);
                }
                for join in &twj.joins {
                    extract_from_table_factor(&join.relation, ctes, refs);
                    if let Some(right) =
                        factor_table_name(&join.relation).filter(|t| !ctes.contains(t))
                    {
                        let cols = extract_join_cols(&join.join_operator);
                        if let Some(left) = seen_left.first() {
                            if left != &right {
                                let (a, b) = if left <= &right {
                                    (left.clone(), right.clone())
                                } else {
                                    (right.clone(), left.clone())
                                };
                                refs.joins.push((a, b, cols));
                            }
                        }
                        seen_left.push(right);
                    }
                }
            }
        }
        SetExpr::Query(q) => extract_from_query(q, ctes, refs),
        SetExpr::SetOperation { left, right, .. } => {
            extract_from_set_expr(left, ctes, refs);
            extract_from_set_expr(right, ctes, refs);
        }
        _ => {}
    }
}

fn extract_from_query(query: &Query, outer_ctes: &BTreeSet<String>, refs: &mut ParsedQueryRefs) {
    let mut ctes = outer_ctes.clone();
    if let Some(with) = &query.with {
        for cte in &with.cte_tables {
            ctes.insert(cte.alias.name.value.to_ascii_lowercase());
            extract_from_query(&cte.query, &ctes, refs);
        }
    }
    extract_from_set_expr(&query.body, &ctes, refs);
}

fn parse_with_sqlparser(sql: &str) -> Option<ParsedQueryRefs> {
    let dialects: [&dyn sqlparser::dialect::Dialect; 3] =
        [&GenericDialect {}, &MySqlDialect {}, &PostgreSqlDialect {}];
    let mut stmts = None;
    for dialect in dialects {
        if let Ok(parsed) = Parser::parse_sql(dialect, sql) {
            if !parsed.is_empty() {
                stmts = Some(parsed);
                break;
            }
        }
    }
    let stmts = stmts?;
    let mut refs = ParsedQueryRefs {
        read_tables: BTreeSet::new(),
        write_tables: BTreeSet::new(),
        joins: Vec::new(),
    };
    let empty_ctes = BTreeSet::new();
    for stmt in stmts {
        match stmt {
            Statement::Query(q) => extract_from_query(&q, &empty_ctes, &mut refs),
            Statement::Insert(ins) => {
                if let TableObject::TableName(name) = ins.table {
                    let bare = bare_table_name(&name.to_string());
                    if is_valid_table_ident(&bare) {
                        refs.write_tables.insert(bare);
                    }
                }
                if let Some(src) = ins.source {
                    extract_from_query(&src, &empty_ctes, &mut refs);
                }
            }
            Statement::CreateTable(ct) => {
                let bare = bare_table_name(&ct.name.to_string());
                if is_valid_table_ident(&bare) {
                    refs.write_tables.insert(bare);
                }
                if let Some(q) = ct.query {
                    extract_from_query(&q, &empty_ctes, &mut refs);
                }
            }
            Statement::CreateView { name, query, .. } => {
                let bare = bare_table_name(&name.to_string());
                if is_valid_table_ident(&bare) {
                    refs.write_tables.insert(bare);
                }
                extract_from_query(&query, &empty_ctes, &mut refs);
            }
            Statement::Update { table, from, .. } => {
                if let Some(t) = factor_table_name(&table.relation) {
                    refs.write_tables.insert(t);
                }
                for join in &table.joins {
                    extract_from_table_factor(&join.relation, &empty_ctes, &mut refs);
                }
                if let Some(from) = from {
                    let twjs = match from {
                        sqlparser::ast::UpdateTableFromKind::BeforeSet(v)
                        | sqlparser::ast::UpdateTableFromKind::AfterSet(v) => v,
                    };
                    for twj in twjs {
                        extract_from_table_factor(&twj.relation, &empty_ctes, &mut refs);
                        for join in &twj.joins {
                            extract_from_table_factor(&join.relation, &empty_ctes, &mut refs);
                        }
                    }
                }
            }
            Statement::Delete(del) => {
                let from_tables = match del.from {
                    sqlparser::ast::FromTable::WithFromKeyword(v)
                    | sqlparser::ast::FromTable::WithoutKeyword(v) => v,
                };
                for twj in from_tables {
                    if let Some(t) = factor_table_name(&twj.relation) {
                        refs.write_tables.insert(t);
                    }
                }
            }
            _ => {}
        }
    }
    if refs.read_tables.is_empty() && refs.write_tables.is_empty() {
        return None;
    }
    Some(refs)
}

fn parse_with_fallback(sql: &str) -> ParsedQueryRefs {
    let mut refs = ParsedQueryRefs {
        read_tables: BTreeSet::new(),
        write_tables: BTreeSet::new(),
        joins: Vec::new(),
    };
    let tokens: Vec<String> = sql
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | ';'))
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let mut prev_read: Option<String> = None;
    let mut i = 0;
    while i < tokens.len() {
        let up = tokens[i].to_ascii_uppercase();
        if (up == "FROM" || up == "JOIN") && i + 1 < tokens.len() {
            let tbl = bare_table_name(&tokens[i + 1]);
            if is_valid_table_ident(&tbl) {
                refs.read_tables.insert(tbl.clone());
                if up == "JOIN" {
                    if let Some(left) = &prev_read {
                        if left != &tbl {
                            let (a, b) = if left <= &tbl {
                                (left.clone(), tbl.clone())
                            } else {
                                (tbl.clone(), left.clone())
                            };
                            refs.joins.push((a, b, Vec::new()));
                        }
                    }
                } else {
                    prev_read = Some(tbl);
                }
            }
        } else if (up == "INTO" || up == "UPDATE") && i + 1 < tokens.len() {
            let next_up = tokens[i + 1].to_ascii_uppercase();
            let target_idx = if next_up == "TABLE" && i + 2 < tokens.len() {
                i + 2
            } else {
                i + 1
            };
            let tbl = bare_table_name(&tokens[target_idx]);
            if is_valid_table_ident(&tbl) {
                refs.write_tables.insert(tbl);
            }
        } else if up == "CREATE" && i + 2 < tokens.len() {
            let next_up = tokens[i + 1].to_ascii_uppercase();
            if next_up == "TABLE" || next_up == "VIEW" {
                let tbl = bare_table_name(&tokens[i + 2]);
                if is_valid_table_ident(&tbl) {
                    refs.write_tables.insert(tbl);
                }
            }
        }
        i += 1;
    }
    refs
}

fn update_last_seen(slot: &mut Option<String>, candidate: Option<&str>) {
    let Some(cand) = candidate else {
        return;
    };
    if slot.as_deref().is_none_or(|cur| cand > cur) {
        *slot = Some(cand.to_string());
    }
}

fn compute_heat_score(count: u64, max_count: u64) -> u8 {
    if count == 0 {
        return 0;
    }
    if max_count <= 1 {
        return 100;
    }
    let score = (((count as f64 + 1.0).ln() / (max_count as f64 + 1.0).ln()) * 100.0).round();
    score.clamp(1.0, 100.0) as u8
}

fn classify_tier(count: u64, score: u8) -> &'static str {
    if count == 0 {
        "zombie"
    } else if score >= 70 {
        "hot"
    } else if score >= 20 {
        "warm"
    } else {
        "cold"
    }
}

pub fn analyze_query_log(
    content: &str,
    format_hint: Option<&str>,
    catalog_tables: &[String],
) -> QueryHeatReport {
    let source_format = detect_format(content, format_hint);
    let mut warnings = Vec::new();
    let records = load_records(content, &source_format, &mut warnings);

    let mut stats: BTreeMap<String, TableStats> = BTreeMap::new();
    let mut join_map: BTreeMap<(String, String), (u64, BTreeSet<String>)> = BTreeMap::new();
    let mut lineage_map: BTreeMap<(String, String), u64> = BTreeMap::new();
    let mut total_queries_parsed = 0u64;

    for record in &records {
        let parsed =
            parse_with_sqlparser(&record.sql).unwrap_or_else(|| parse_with_fallback(&record.sql));
        if parsed.read_tables.is_empty() && parsed.write_tables.is_empty() {
            continue;
        }
        total_queries_parsed += record.calls;
        let is_write = !parsed.write_tables.is_empty();
        let joined_tables: BTreeSet<String> = parsed
            .joins
            .iter()
            .flat_map(|(a, b, _)| [a.clone(), b.clone()])
            .collect();

        for tbl in &parsed.read_tables {
            let entry = stats.entry(tbl.clone()).or_insert_with(|| TableStats {
                display: tbl.clone(),
                ..TableStats::default()
            });
            entry.query_count += record.calls;
            entry.select_count += record.calls;
            if joined_tables.contains(tbl) {
                entry.join_count += record.calls;
            }
            update_last_seen(&mut entry.last_seen, record.last_seen.as_deref());
        }

        for tbl in &parsed.write_tables {
            let entry = stats.entry(tbl.clone()).or_insert_with(|| TableStats {
                display: tbl.clone(),
                ..TableStats::default()
            });
            entry.query_count += record.calls;
            entry.write_count += record.calls;
            update_last_seen(&mut entry.last_seen, record.last_seen.as_deref());
        }

        for (left, right, cols) in &parsed.joins {
            let entry = join_map
                .entry((left.clone(), right.clone()))
                .or_insert_with(|| (0, BTreeSet::new()));
            entry.0 += record.calls;
            for c in cols {
                entry.1.insert(c.clone());
            }
        }

        if is_write {
            for tgt in &parsed.write_tables {
                for src in &parsed.read_tables {
                    if src != tgt {
                        *lineage_map.entry((src.clone(), tgt.clone())).or_insert(0) += record.calls;
                    }
                }
            }
        }
    }

    let mut catalog_lookup: BTreeMap<String, String> = BTreeMap::new();
    for cat_tbl in catalog_tables {
        let bare = bare_table_name(cat_tbl);
        if !bare.is_empty() {
            catalog_lookup
                .entry(bare)
                .or_insert_with(|| cat_tbl.clone());
        }
    }

    for (bare, original) in &catalog_lookup {
        if let Some(entry) = stats.get_mut(bare) {
            entry.display = original.clone();
        }
    }

    let max_count = stats.values().map(|s| s.query_count).max().unwrap_or(0);
    let mut tables = Vec::new();
    let mut hot_count = 0usize;
    let mut warm_count = 0usize;
    let mut cold_count = 0usize;
    let mut zombie_tables = Vec::new();

    for entry in stats.values() {
        let score = compute_heat_score(entry.query_count, max_count);
        let tier = classify_tier(entry.query_count, score);
        match tier {
            "hot" => hot_count += 1,
            "warm" => warm_count += 1,
            "cold" => cold_count += 1,
            _ => {}
        }
        tables.push(TableHeatEntry {
            table: entry.display.clone(),
            query_count: entry.query_count,
            select_count: entry.select_count,
            write_count: entry.write_count,
            join_count: entry.join_count,
            heat_score: score,
            tier: tier.to_string(),
            last_seen: entry.last_seen.clone(),
        });
    }

    for (bare, original) in &catalog_lookup {
        if !stats.contains_key(bare) {
            zombie_tables.push(original.clone());
            tables.push(TableHeatEntry {
                table: original.clone(),
                query_count: 0,
                select_count: 0,
                write_count: 0,
                join_count: 0,
                heat_score: 0,
                tier: "zombie".to_string(),
                last_seen: None,
            });
        }
    }
    zombie_tables.sort();
    let zombie_count = zombie_tables.len();

    tables.sort_by(|a, b| {
        b.query_count
            .cmp(&a.query_count)
            .then_with(|| a.table.cmp(&b.table))
    });

    let mut frequent_joins: Vec<FrequentJoinPair> = join_map
        .into_iter()
        .map(|((left, right), (freq, cols))| FrequentJoinPair {
            left_table: catalog_lookup.get(&left).cloned().unwrap_or(left),
            right_table: catalog_lookup.get(&right).cloned().unwrap_or(right),
            join_columns: cols.into_iter().collect(),
            frequency: freq,
        })
        .collect();
    frequent_joins.sort_by(|a, b| {
        b.frequency
            .cmp(&a.frequency)
            .then_with(|| a.left_table.cmp(&b.left_table))
            .then_with(|| a.right_table.cmp(&b.right_table))
    });
    frequent_joins.truncate(100);

    let mut inferred_lineage: Vec<QueryLogLineageEdge> = lineage_map
        .into_iter()
        .map(|((src, tgt), freq)| QueryLogLineageEdge {
            source_table: catalog_lookup.get(&src).cloned().unwrap_or(src),
            target_table: catalog_lookup.get(&tgt).cloned().unwrap_or(tgt),
            frequency: freq,
        })
        .collect();
    inferred_lineage.sort_by(|a, b| {
        b.frequency
            .cmp(&a.frequency)
            .then_with(|| a.source_table.cmp(&b.source_table))
            .then_with(|| a.target_table.cmp(&b.target_table))
    });
    inferred_lineage.truncate(200);

    QueryHeatReport {
        generated_at: now_iso8601(),
        source_format,
        total_queries_parsed,
        hot_count,
        warm_count,
        cold_count,
        zombie_count,
        tables,
        frequent_joins,
        inferred_lineage,
        zombie_tables,
        warnings,
    }
}

pub fn save_query_heat(project_root: &Path, report: &QueryHeatReport) -> Result<PathBuf, String> {
    let path = project_root.join(QUERY_HEAT_FILE);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
    }
    let body = serde_json::to_string_pretty(report)
        .map_err(|err| format!("failed to serialize query heat report: {err}"))?;
    fs::write(&path, body).map_err(|err| format!("failed to write {}: {err}", path.display()))?;
    Ok(path)
}

pub fn load_query_heat(project_root: &Path) -> Option<QueryHeatReport> {
    let path = project_root.join(QUERY_HEAT_FILE);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn system_query_log_templates() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "postgres",
            "SELECT query AS sql, calls, NULL::text AS last_seen FROM pg_stat_statements WHERE calls > 0 ORDER BY calls DESC LIMIT 500;",
        ),
        (
            "mysql",
            "SELECT DIGEST_TEXT AS sql, COUNT_STAR AS calls, CAST(LAST_SEEN AS CHAR) AS last_seen FROM performance_schema.events_statements_summary_by_digest WHERE DIGEST_TEXT IS NOT NULL ORDER BY COUNT_STAR DESC LIMIT 500;",
        ),
        (
            "clickhouse",
            "SELECT query AS sql, count() AS calls, toString(max(event_time)) AS last_seen FROM system.query_log WHERE type = 'QueryFinish' AND event_date >= today() - 7 GROUP BY query ORDER BY calls DESC LIMIT 500;",
        ),
        (
            "doris",
            "SELECT stmt AS sql, count(*) AS calls, CAST(max(time) AS CHAR) AS last_seen FROM __internal_schema.audit_log WHERE state = 'EOF' GROUP BY stmt ORDER BY calls DESC LIMIT 500;",
        ),
        (
            "starrocks",
            "SELECT stmt AS sql, count(*) AS calls, CAST(max(timestamp) AS CHAR) AS last_seen FROM starrocks_audit_db__.starrocks_audit_tbl__ WHERE state = 'EOF' GROUP BY stmt ORDER BY calls DESC LIMIT 500;",
        ),
        (
            "mssql",
            "SELECT TOP 500 st.text AS sql, qs.execution_count AS calls, CONVERT(VARCHAR(30), qs.last_execution_time, 126) AS last_seen FROM sys.dm_exec_query_stats qs CROSS APPLY sys.dm_exec_sql_text(qs.sql_handle) st WHERE st.text IS NOT NULL ORDER BY qs.execution_count DESC;",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonl_joins_lineage_and_zombies() {
        let log = r#"{"sql":"SELECT o.id, u.name FROM ods_orders o JOIN ods_users u ON o.user_id = u.user_id","calls":100,"last_seen":"2026-12-30T10:00:00Z"}
{"sql":"INSERT INTO dwd_orders SELECT id, user_id FROM ods_orders","calls":20,"last_seen":"2026-12-30T02:00:00Z"}
{"sql":"SELECT * FROM dim_shop","calls":1,"last_seen":"2026-12-01T00:00:00Z"}"#;
        let catalog = vec![
            "ods_orders".to_string(),
            "ods_users".to_string(),
            "dwd_orders".to_string(),
            "dim_shop".to_string(),
            "ods_zombie".to_string(),
        ];
        let report = analyze_query_log(log, None, &catalog);
        assert_eq!(report.source_format, "jsonl");
        assert_eq!(report.total_queries_parsed, 121);
        assert_eq!(report.zombie_tables, vec!["ods_zombie".to_string()]);
        assert_eq!(report.zombie_count, 1);
        assert!(report.hot_count >= 1);
        assert_eq!(report.tables[0].table, "ods_orders");
        assert_eq!(report.tables[0].tier, "hot");
        assert!(!report.frequent_joins.is_empty());
        assert_eq!(
            report.frequent_joins[0].join_columns,
            vec!["user_id".to_string()]
        );
        assert_eq!(report.inferred_lineage.len(), 1);
        assert_eq!(report.inferred_lineage[0].source_table, "ods_orders");
        assert_eq!(report.inferred_lineage[0].target_table, "dwd_orders");
    }

    #[test]
    fn parses_csv_and_sql_formats() {
        let csv = "sql,calls,last_seen\n\"SELECT * FROM t_a JOIN t_b ON t_a.id = t_b.id\",15,2026-12-20\n";
        let report = analyze_query_log(csv, None, &[]);
        assert_eq!(report.source_format, "csv");
        assert_eq!(report.total_queries_parsed, 15);
        assert_eq!(report.frequent_joins.len(), 1);

        let sql = "SELECT * FROM alpha;\nCREATE TABLE beta AS SELECT * FROM alpha;";
        let sql_report = analyze_query_log(sql, Some("sql"), &[]);
        assert_eq!(sql_report.total_queries_parsed, 2);
        assert_eq!(sql_report.inferred_lineage.len(), 1);
        assert_eq!(sql_report.inferred_lineage[0].target_table, "beta");
    }

    #[test]
    fn provides_six_system_log_templates() {
        let templates = system_query_log_templates();
        let names: Vec<&str> = templates.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            names,
            vec![
                "postgres",
                "mysql",
                "clickhouse",
                "doris",
                "starrocks",
                "mssql"
            ]
        );
    }
}

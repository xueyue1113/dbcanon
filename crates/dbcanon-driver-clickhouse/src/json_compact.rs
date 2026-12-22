use dbcanon_types::{
    CellValue, DbCanonError, QueryColumn, QueryLimits, QueryResultView, TruncationReason,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
pub struct JsonCompactColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JsonCompactResponse {
    #[serde(default)]
    pub meta: Vec<JsonCompactColumn>,
    #[serde(default)]
    pub data: Vec<Vec<Value>>,
    #[serde(default)]
    pub rows: Option<u64>,
    #[serde(default)]
    pub rows_before_limit_at_least: Option<u64>,
}

pub fn parse_json_compact_response(body: &str) -> Result<JsonCompactResponse, DbCanonError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Ok(JsonCompactResponse {
            meta: Vec::new(),
            data: Vec::new(),
            rows: Some(0),
            rows_before_limit_at_least: None,
        });
    }
    serde_json::from_str::<JsonCompactResponse>(trimmed).map_err(|error| {
        DbCanonError::Parse(format!("ClickHouse JSONCompact parse failed: {error}"))
    })
}

pub fn json_compact_to_metadata_rows(
    response: JsonCompactResponse,
    row_limit: usize,
) -> Result<Vec<Vec<Option<String>>>, DbCanonError> {
    if response.data.len() > row_limit {
        return Err(DbCanonError::Database(format!(
            "ClickHouse metadata query returned more than {row_limit} rows and was refused instead of truncated"
        )));
    }
    let mut rows = Vec::with_capacity(response.data.len());
    for raw_row in response.data {
        let mut cells = Vec::with_capacity(raw_row.len());
        for value in raw_row {
            cells.push(value_to_optional_string(&value));
        }
        rows.push(cells);
    }
    Ok(rows)
}

pub fn json_compact_to_view(
    response: JsonCompactResponse,
    limits: QueryLimits,
    elapsed_ms: u64,
) -> QueryResultView {
    let max_rows = limits.max_rows as usize;
    let max_bytes = usize::try_from(limits.max_result_bytes).unwrap_or(usize::MAX);
    let columns: Vec<QueryColumn> = response
        .meta
        .iter()
        .map(|col| QueryColumn::new(col.name.clone(), col.data_type.clone()))
        .collect();
    let type_kinds: Vec<ChTypeKind> = response
        .meta
        .iter()
        .map(|col| classify_ch_type(&col.data_type))
        .collect();

    let mut rows = Vec::with_capacity(response.data.len().min(max_rows));
    let mut truncation = TruncationReason::None;
    let mut bytes = 0usize;

    for raw_row in response.data {
        if rows.len() >= max_rows {
            truncation = TruncationReason::MaxRows;
            break;
        }
        let mut typed = Vec::with_capacity(raw_row.len());
        for (idx, value) in raw_row.iter().enumerate() {
            let kind = type_kinds.get(idx).copied().unwrap_or(ChTypeKind::Text);
            typed.push(value_to_cell(value, kind));
        }
        let row_bytes: usize = typed.iter().map(|cell| cell.byte_len() + 1).sum();
        if bytes.saturating_add(row_bytes) > max_bytes {
            truncation = TruncationReason::MaxBytes;
            break;
        }
        bytes += row_bytes;
        rows.push(typed);
    }

    QueryResultView {
        columns,
        rows,
        truncation,
        elapsed_ms,
        has_more: truncation.has_more(),
    }
}

pub fn is_nullable_ch_type(data_type: &str) -> bool {
    let mut current = data_type.trim();
    loop {
        if let Some(inner) = strip_wrapper(current, "LowCardinality") {
            current = inner;
            continue;
        }
        if strip_wrapper(current, "Nullable").is_some() {
            return true;
        }
        return false;
    }
}

pub fn unwrap_ch_type(data_type: &str) -> &str {
    let mut current = data_type.trim();
    loop {
        if let Some(inner) = strip_wrapper(current, "LowCardinality") {
            current = inner;
            continue;
        }
        if let Some(inner) = strip_wrapper(current, "Nullable") {
            current = inner;
            continue;
        }
        return current;
    }
}

fn strip_wrapper<'a>(text: &'a str, wrapper: &str) -> Option<&'a str> {
    let trimmed = text.trim();
    if trimmed.len() <= wrapper.len() + 2 {
        return None;
    }
    let prefix = &trimmed[..wrapper.len()];
    if !prefix.eq_ignore_ascii_case(wrapper) {
        return None;
    }
    let rest = &trimmed[wrapper.len()..];
    if rest.starts_with('(') && rest.ends_with(')') {
        Some(rest[1..rest.len() - 1].trim())
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChTypeKind {
    Number,
    Boolean,
    Text,
}

fn classify_ch_type(data_type: &str) -> ChTypeKind {
    let inner = unwrap_ch_type(data_type);
    let base = inner
        .split(['(', '<', ' '])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match base.as_str() {
        "bool" | "boolean" => ChTypeKind::Boolean,
        "int8" | "int16" | "int32" | "int64" | "int128" | "int256" | "uint8" | "uint16"
        | "uint32" | "uint64" | "uint128" | "uint256" | "float32" | "float64" | "decimal"
        | "decimal32" | "decimal64" | "decimal128" | "decimal256" => ChTypeKind::Number,
        _ => ChTypeKind::Text,
    }
}

fn value_to_optional_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(num) => Some(num.to_string()),
        Value::Array(_) | Value::Object(_) => Some(value.to_string()),
    }
}

fn value_to_cell(value: &Value, kind: ChTypeKind) -> CellValue {
    match value {
        Value::Null => CellValue::Null,
        Value::Bool(flag) => CellValue::boolean(*flag),
        Value::Number(num) => match kind {
            ChTypeKind::Boolean => CellValue::boolean(num.as_i64().unwrap_or(0) != 0),
            _ => CellValue::number(num.to_string()),
        },
        Value::String(text) => match kind {
            ChTypeKind::Number => CellValue::number(text.clone()),
            ChTypeKind::Boolean => {
                let lowered = text.trim().to_ascii_lowercase();
                if matches!(lowered.as_str(), "true" | "1") {
                    CellValue::boolean(true)
                } else if matches!(lowered.as_str(), "false" | "0") {
                    CellValue::boolean(false)
                } else {
                    CellValue::text(text.clone())
                }
            }
            ChTypeKind::Text => CellValue::text(text.clone()),
        },
        Value::Array(_) | Value::Object(_) => CellValue::text(value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_nullable_and_unwraps_nested_clickhouse_types() {
        assert!(is_nullable_ch_type("Nullable(String)"));
        assert!(is_nullable_ch_type("LowCardinality(Nullable(String))"));
        assert!(!is_nullable_ch_type("LowCardinality(String)"));
        assert!(!is_nullable_ch_type("UInt64"));
        assert_eq!(
            unwrap_ch_type("LowCardinality(Nullable(DateTime64(3)))"),
            "DateTime64(3)"
        );
    }

    #[test]
    fn parses_json_compact_with_typed_cells_and_max_row_truncation() {
        let payload = r#"{
            "meta": [
                {"name": "id", "type": "UInt64"},
                {"name": "active", "type": "Bool"},
                {"name": "note", "type": "Nullable(String)"},
                {"name": "tags", "type": "Array(String)"}
            ],
            "data": [
                ["9007199254740993", true, null, ["a", "b"]],
                ["9007199254740994", false, "ok", []]
            ],
            "rows": 2
        }"#;
        let parsed = parse_json_compact_response(payload).unwrap();
        let limits = QueryLimits {
            max_rows: 1,
            timeout_seconds: 10,
            max_result_bytes: 1024 * 1024,
        };
        let view = json_compact_to_view(parsed, limits, 12);
        assert_eq!(view.columns.len(), 4);
        assert_eq!(view.columns[0], QueryColumn::new("id", "UInt64"));
        assert_eq!(view.rows.len(), 1);
        assert_eq!(
            view.rows[0],
            vec![
                CellValue::number("9007199254740993"),
                CellValue::boolean(true),
                CellValue::Null,
                CellValue::text("[\"a\",\"b\"]"),
            ]
        );
        assert_eq!(view.truncation, TruncationReason::MaxRows);
        assert!(view.has_more);
        assert_eq!(view.elapsed_ms, 12);
    }

    #[test]
    fn enforces_max_result_bytes_truncation() {
        let payload = r#"{
            "meta": [{"name": "body", "type": "String"}],
            "data": [["1234567890"], ["abcdefghij"]],
            "rows": 2
        }"#;
        let parsed = parse_json_compact_response(payload).unwrap();
        let limits = QueryLimits {
            max_rows: 100,
            timeout_seconds: 10,
            max_result_bytes: 12,
        };
        let view = json_compact_to_view(parsed, limits, 5);
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.truncation, TruncationReason::MaxBytes);
        assert!(view.has_more);
    }
}

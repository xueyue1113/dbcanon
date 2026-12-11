use serde::Serialize;
use serde_json::Value;

pub const AI_INFERENCE_LABEL: &str = "AI 推断·未确认";
pub const MAX_FIELDS_PER_REQUEST: usize = 60;

pub const FORBIDDEN_KEYS: &[&str] = &[
    "rows",
    "row",
    "raw_rows",
    "sample_rows",
    "samples",
    "data_rows",
    "records",
    "values",
    "password",
    "api_key",
    "apikey",
    "secret",
    "token",
    "authorization",
    "connection_string",
    "dsn",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardError {
    ForbiddenKey { path: String, key: String },
    RowArray { path: String },
    TooManyFields { count: usize, max: usize },
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ForbiddenKey { path, key } => {
                write!(f, "隐私护栏拦截：请求体 {path} 出现不允许外发的字段 {key}")
            }
            Self::RowArray { path } => {
                write!(
                    f,
                    "隐私护栏拦截：请求体 {path} 含有疑似原始行数据的二维数组"
                )
            }
            Self::TooManyFields { count, max } => {
                write!(f, "隐私护栏拦截：单次请求字段数 {count} 超过上限 {max}")
            }
        }
    }
}

impl std::error::Error for GuardError {}

fn walk(value: &Value, path: &str, violations: &mut Vec<GuardError>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let lowered = key.to_ascii_lowercase();
                if FORBIDDEN_KEYS.contains(&lowered.as_str()) {
                    violations.push(GuardError::ForbiddenKey {
                        path: path.to_string(),
                        key: key.clone(),
                    });
                }
                let child_path = format!("{path}.{key}");
                walk(child, &child_path, violations);
            }
        }
        Value::Array(items) => {
            let all_rows = !items.is_empty() && items.iter().all(Value::is_array);
            if all_rows {
                violations.push(GuardError::RowArray {
                    path: path.to_string(),
                });
            }
            for (index, child) in items.iter().enumerate() {
                let child_path = format!("{path}[{index}]");
                walk(child, &child_path, violations);
            }
        }
        _ => {}
    }
}

pub fn assert_metadata_payload(value: &Value) -> Result<(), GuardError> {
    let mut violations = Vec::new();
    walk(value, "payload", &mut violations);
    if let Some(first) = violations.into_iter().next() {
        return Err(first);
    }
    Ok(())
}

pub fn assert_metadata_record<T: Serialize>(record: &T) -> Result<Value, GuardError> {
    let value = serde_json::to_value(record).map_err(|error| GuardError::ForbiddenKey {
        path: "payload".to_string(),
        key: format!("serialize:{error}"),
    })?;
    assert_metadata_payload(&value)?;
    Ok(value)
}

pub fn assert_field_limit(count: usize, max: usize) -> Result<(), GuardError> {
    if count > max {
        return Err(GuardError::TooManyFields { count, max });
    }
    Ok(())
}

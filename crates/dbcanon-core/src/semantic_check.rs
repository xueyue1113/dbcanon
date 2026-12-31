use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use dbcanon_driver::{Driver, QueryExecutionContext};
use dbcanon_export::csv::render_csv;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{
    CellValue, ColumnMeta, DbCanonError, DriverKind, Evidence, Issue, QueryLimits, QueryResultView,
    ScanSnapshot, TableMeta,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::project::ProjectPaths;

pub const DEFAULT_SAMPLE_ROWS: usize = 200;
pub const DEFAULT_MAX_TABLES: usize = 30;
pub const MAX_SAMPLE_ROWS: usize = 10000;
pub const DEFAULT_CONCURRENCY: usize = 1;
pub const MAX_CONCURRENCY: usize = 4;
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 30;
pub const MAX_TIMEOUT_SECONDS: u64 = 120;
pub const DEFAULT_BATCH_COLUMNS: usize = 60;
pub const MAX_PAUSE_MS: u64 = 2000;
const FULL_TABLE_SAMPLE_ROWS: usize = 0;
const FULL_TABLE_DISTINCT_LIMIT: usize = 2000;
const MAX_OBSERVED_VALUES: usize = 8;
const MAX_VALUE_CHARS: usize = 80;
const MAX_COLUMNS_PER_QUERY: usize = 60;
const AI_PROMPT_MAX_ROWS: usize = 400;
const SAMPLE_SEGMENTS: usize = 4;
const SAMPLE_OFFSET_STRIDE: usize = 4;
const MIN_SAMPLE_ROWS_FOR_MISMATCH: u64 = 10;
const MISMATCH_MIN_VIOLATIONS: u64 = 3;
const MISMATCH_MIN_RATIO: f64 = 0.01;
const MISMATCH_STRONG_RATIO: f64 = 0.05;
const MANUAL_CONFIRMATION_KIND: &str = "manual_confirmation";

fn default_concurrency() -> usize {
    DEFAULT_CONCURRENCY
}

fn default_timeout_seconds() -> u64 {
    DEFAULT_TIMEOUT_SECONDS
}

fn default_batch_columns() -> usize {
    DEFAULT_BATCH_COLUMNS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticCheckTuning {
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: u64,
    #[serde(default = "default_batch_columns")]
    pub batch_columns: usize,
    #[serde(default)]
    pub pause_ms: u64,
}

impl Default for SemanticCheckTuning {
    fn default() -> Self {
        Self {
            concurrency: DEFAULT_CONCURRENCY,
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            batch_columns: DEFAULT_BATCH_COLUMNS,
            pause_ms: 0,
        }
    }
}

impl SemanticCheckTuning {
    pub fn normalized(self) -> Self {
        Self {
            concurrency: self.concurrency.clamp(1, MAX_CONCURRENCY),
            timeout_seconds: self.timeout_seconds.clamp(1, MAX_TIMEOUT_SECONDS),
            batch_columns: self.batch_columns.clamp(1, MAX_COLUMNS_PER_QUERY),
            pause_ms: self.pause_ms.min(MAX_PAUSE_MS),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumDeclaration {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedValue {
    pub value: String,
    pub count: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticFieldStats {
    pub sampled: u64,
    pub non_null: u64,
    pub nulls: u64,
    pub empty: u64,
    pub distinct: u64,
    pub duplicates: u64,
    pub min_value: Option<String>,
    pub max_value: Option<String>,
    pub min_length: Option<u64>,
    pub max_length: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticFieldPreview {
    pub table: String,
    pub column: String,
    pub data_type: String,
    pub comment: String,
    pub source: String,
    pub rules: Vec<String>,
    #[serde(default)]
    pub primary_key: bool,
    #[serde(default)]
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticCheckRow {
    pub table: String,
    pub column: String,
    pub data_type: String,
    pub comment: String,
    pub source: String,
    pub declared: Vec<EnumDeclaration>,
    pub observed: Vec<ObservedValue>,
    pub null_samples: u64,
    pub unexpected: Vec<String>,
    pub missing: Vec<String>,
    pub status: String,
    pub note: Option<String>,
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub rule_issues: Vec<String>,
    #[serde(default)]
    pub stats: SemanticFieldStats,
    #[serde(default)]
    pub issue_key: String,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub resolved: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticCheckReport {
    pub project_root: String,
    pub generated_at: String,
    pub sample_rows: usize,
    #[serde(default)]
    pub full_table: bool,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: u64,
    #[serde(default = "default_batch_columns")]
    pub batch_columns: usize,
    #[serde(default)]
    pub pause_ms: u64,
    pub max_tables: usize,
    pub queries: usize,
    pub sampled_tables: usize,
    pub checked_fields: usize,
    pub skipped_fields: usize,
    #[serde(default)]
    pub auto_skipped_fields: usize,
    pub mismatch_fields: usize,
    #[serde(default)]
    pub partial_fields: usize,
    pub resolved_fields: usize,
    pub ok_fields: usize,
    pub info_fields: usize,
    pub unknown_fields: usize,
    pub rows: Vec<SemanticCheckRow>,
}

impl SemanticCheckReport {
    pub fn suspicious(&self) -> impl Iterator<Item = &SemanticCheckRow> {
        self.rows
            .iter()
            .filter(|row| row.status == "mismatch" && row.resolved.is_none())
    }

    pub fn open_mismatch_count(&self) -> usize {
        self.mismatch_fields.saturating_sub(self.resolved_fields)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticResolution {
    pub key: String,
    pub table: String,
    pub column: String,
    pub action: String,
    pub note: Option<String>,
    pub actor: String,
    pub at: String,
    pub signature: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticChanges {
    pub new_keys: Vec<String>,
    pub gone_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticAuditState {
    pub version: u32,
    pub generated_at: String,
    pub report: SemanticCheckReport,
    #[serde(default, skip_serializing)]
    pub resolutions: Vec<SemanticResolution>,
    pub changes: SemanticChanges,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticAuditView {
    pub report: SemanticCheckReport,
    pub changes: SemanticChanges,
}

#[derive(Debug, Clone, Copy)]
enum FormatClaim {
    Phone,
    Email,
    IdCard,
    Date8,
    Date14,
    DateYmd,
}

impl FormatClaim {
    fn rule_key(self) -> &'static str {
        match self {
            FormatClaim::Phone => "phone",
            FormatClaim::Email => "email",
            FormatClaim::IdCard => "id_card",
            FormatClaim::Date8 => "date8",
            FormatClaim::Date14 => "date14",
            FormatClaim::DateYmd => "date_ymd",
        }
    }

    fn expected_label(self) -> &'static str {
        match self {
            FormatClaim::Phone => "手机号",
            FormatClaim::Email => "邮箱",
            FormatClaim::IdCard => "身份证号",
            FormatClaim::Date8 => "YYYYMMDD",
            FormatClaim::Date14 => "YYYYMMDDhhmmss",
            FormatClaim::DateYmd => "YYYY-MM-DD",
        }
    }

    fn accepts(self, value: &str) -> bool {
        match self {
            FormatClaim::Phone => {
                value.len() == 11
                    && value.starts_with('1')
                    && value.chars().all(|ch| ch.is_ascii_digit())
            }
            FormatClaim::Email => {
                let Some((local, domain)) = value.split_once('@') else {
                    return false;
                };
                !local.is_empty()
                    && domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
                    && !value.chars().any(char::is_whitespace)
            }
            FormatClaim::IdCard => {
                value.len() == 18
                    && value.chars().enumerate().all(|(index, ch)| {
                        ch.is_ascii_digit() || (index == 17 && (ch == 'x' || ch == 'X'))
                    })
            }
            FormatClaim::Date8 => value.len() == 8 && value.chars().all(|ch| ch.is_ascii_digit()),
            FormatClaim::Date14 => value.len() == 14 && value.chars().all(|ch| ch.is_ascii_digit()),
            FormatClaim::DateYmd => {
                value.len() == 10
                    && value.chars().enumerate().all(|(index, ch)| {
                        if index == 4 || index == 7 {
                            ch == '-' || ch == '/'
                        } else {
                            ch.is_ascii_digit()
                        }
                    })
                    && (value.as_bytes()[4] == value.as_bytes()[7])
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Claims {
    rules: Vec<String>,
    boolean: bool,
    formats: Vec<FormatClaim>,
    length: Option<(usize, usize)>,
    percent: bool,
    range: Option<(f64, f64)>,
    unique: bool,
    non_null: bool,
}

impl Claims {
    fn push_rule(&mut self, rule: &str) {
        if !self.rules.iter().any(|item| item == rule) {
            self.rules.push(rule.to_string());
        }
    }
}

struct Candidate {
    table: String,
    column: String,
    data_type: String,
    comment: String,
    source: String,
    declared: Vec<EnumDeclaration>,
    claims: Claims,
}

#[derive(Clone)]
struct FieldText {
    text: String,
    source: String,
}

fn normalize_text(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '：' => ':',
            '＝' => '=',
            '，' => ',',
            '；' => ';',
            '、' => ',',
            '\u{3000}' => ' ',
            '‘' | '’' => '\'',
            '“' | '”' => '"',
            other => other,
        })
        .collect()
}

fn is_delimiter(ch: char) -> bool {
    matches!(ch, ',' | ';' | '|' | '\n' | '\r')
}

fn is_code_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

fn value_token_allowed(token: &str) -> bool {
    if token.is_empty() || token.len() > 12 {
        return false;
    }
    let digits = token.chars().all(|ch| ch.is_ascii_digit());
    let short_letters = token.len() <= 2 && token.chars().all(|ch| ch.is_ascii_alphabetic());
    digits || short_letters
}

fn looks_like_pair_start(chars: &[char], index: usize) -> bool {
    if index >= chars.len() || !is_code_char(chars[index]) {
        return false;
    }
    if index > 0 && is_code_char(chars[index - 1]) {
        return false;
    }
    let mut end = index;
    while end < chars.len() && is_code_char(chars[end]) {
        end += 1;
    }
    let token: String = chars[index..end].iter().collect();
    if !value_token_allowed(&token) {
        return false;
    }
    let mut next = end;
    while next < chars.len() && chars[next].is_whitespace() {
        next += 1;
    }
    if next >= chars.len() {
        return false;
    }
    let ch = chars[next];
    if matches!(ch, ':' | '=' | '-' | '—' | '–' | '是' | '为') {
        return next + 1 < chars.len() && !is_delimiter(chars[next + 1]);
    }
    if next > end {
        return next + 1 < chars.len() && !is_delimiter(ch) && ch != '(';
    }
    !is_delimiter(ch)
        && !ch.is_whitespace()
        && !matches!(ch, '(' | ')' | '（' | '）' | ':' | '=' | '-' | '—' | '–')
}

fn fallback_whitespace_pairs(chars: &[char]) -> Vec<EnumDeclaration> {
    let text: String = chars.iter().collect();
    let tokens: Vec<&str> = text
        .split(|ch: char| ch.is_whitespace() || is_delimiter(ch))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.len() < 4 || !tokens.len().is_multiple_of(2) {
        return Vec::new();
    }
    let mut pairs = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let value = tokens[index];
        let label = tokens[index + 1];
        if !value_token_allowed(value) || value_token_allowed(label) {
            return Vec::new();
        }
        pairs.push(EnumDeclaration {
            value: value.to_string(),
            label: label.to_string(),
        });
        index += 2;
    }
    dedup_declarations(pairs)
}

fn dedup_declarations(pairs: Vec<EnumDeclaration>) -> Vec<EnumDeclaration> {
    let mut out: Vec<EnumDeclaration> = Vec::new();
    for pair in pairs {
        if !out
            .iter()
            .any(|item| item.value.eq_ignore_ascii_case(&pair.value))
        {
            out.push(pair);
        }
    }
    out
}

fn read_quoted_value(chars: &[char], index: usize) -> Option<(String, usize)> {
    let quote = *chars.get(index)?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut end = index + 1;
    let mut value = String::new();
    while end < chars.len() && chars[end] != quote {
        value.push(chars[end]);
        end += 1;
    }
    if end >= chars.len()
        || value.is_empty()
        || value.chars().count() > 12
        || !value.chars().all(is_code_char)
    {
        return None;
    }
    Some((value, end + 1))
}

fn read_enum_label(chars: &[char], label_from: usize) -> (String, usize) {
    let mut cursor = label_from;
    let mut label_end = label_from;
    while cursor < chars.len() {
        let ch = chars[cursor];
        if is_delimiter(ch) {
            break;
        }
        if ch.is_whitespace() {
            let mut next = cursor;
            while next < chars.len() && chars[next].is_whitespace() {
                next += 1;
            }
            if looks_like_pair_start(chars, next) || read_quoted_value(chars, next).is_some() {
                break;
            }
        }
        cursor += 1;
        label_end = cursor;
    }
    let mut label: String = chars[label_from..label_end]
        .iter()
        .collect::<String>()
        .trim()
        .trim_end_matches(',')
        .trim()
        .to_string();
    loop {
        let opens = label.chars().filter(|ch| *ch == '(' || *ch == '（').count();
        let closes = label.chars().filter(|ch| *ch == ')' || *ch == '）').count();
        if closes > opens && matches!(label.chars().last(), Some(')' | '）')) {
            label.pop();
            label = label.trim().to_string();
        } else {
            break;
        }
    }
    (label, label_end)
}

pub fn parse_enum_declaration(comment: &str) -> Vec<EnumDeclaration> {
    let normalized = normalize_text(comment);
    let chars: Vec<char> = normalized.chars().collect();
    let mut pairs: Vec<EnumDeclaration> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if let Some((value, after)) = read_quoted_value(&chars, index) {
            let mut sep = after;
            while sep < chars.len() && chars[sep].is_whitespace() {
                sep += 1;
            }
            let explicit = sep < chars.len()
                && matches!(chars[sep], ':' | '=' | '-' | '—' | '–' | '是' | '为');
            if !explicit {
                index += 1;
                continue;
            }
            let mut label_from = sep + 1;
            while label_from < chars.len() && chars[label_from].is_whitespace() {
                label_from += 1;
            }
            if label_from >= chars.len() || is_delimiter(chars[label_from]) {
                index = after;
                continue;
            }
            let (label, label_end) = read_enum_label(&chars, label_from);
            if !label.is_empty() {
                pairs.push(EnumDeclaration { value, label });
            }
            index = label_end.max(after);
            while index < chars.len() && is_delimiter(chars[index]) {
                index += 1;
            }
            continue;
        }
        if !looks_like_pair_start(&chars, index) {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && is_code_char(chars[index]) {
            index += 1;
        }
        let value: String = chars[start..index].iter().collect();
        let mut sep = index;
        while sep < chars.len() && chars[sep].is_whitespace() {
            sep += 1;
        }
        if sep >= chars.len() {
            break;
        }
        let explicit = matches!(chars[sep], ':' | '=' | '-' | '—' | '–' | '是' | '为');
        let label_from = if explicit {
            let mut next = sep + 1;
            while next < chars.len() && chars[next].is_whitespace() {
                next += 1;
            }
            next
        } else if !is_delimiter(chars[sep]) && chars[sep] != '(' {
            sep
        } else {
            index = start + 1;
            continue;
        };
        if label_from >= chars.len() || is_delimiter(chars[label_from]) {
            index = start + 1;
            continue;
        }
        let (label, label_end) = read_enum_label(&chars, label_from);
        if !label.is_empty() {
            pairs.push(EnumDeclaration { value, label });
        }
        index = label_end.max(start + 1);
        while index < chars.len() && is_delimiter(chars[index]) {
            index += 1;
        }
    }
    if pairs.len() < 2 {
        fallback_whitespace_pairs(&chars)
    } else {
        dedup_declarations(pairs)
    }
}

fn parse_length_range(comment: &str) -> Option<(usize, usize)> {
    const EXCLUSIONS: [&str; 5] = ["非长度", "不是长度", "长度说明", "长度备注", "不限制长度"];
    if EXCLUSIONS.iter().any(|word| comment.contains(word)) {
        return None;
    }
    let chars: Vec<char> = normalize_text(comment).chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        if !chars[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && chars[index].is_ascii_digit() {
            index += 1;
        }
        let Ok(min) = chars[start..index]
            .iter()
            .collect::<String>()
            .parse::<usize>()
        else {
            continue;
        };
        let mut sep = index;
        while sep < chars.len() && chars[sep].is_whitespace() {
            sep += 1;
        }
        if sep >= chars.len() || !matches!(chars[sep], '~' | '～' | '-' | '至' | '到') {
            continue;
        }
        let mut cursor = sep + 1;
        while cursor < chars.len() && chars[cursor].is_whitespace() {
            cursor += 1;
        }
        let second_start = cursor;
        while cursor < chars.len() && chars[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if cursor == second_start {
            continue;
        }
        let Ok(max) = chars[second_start..cursor]
            .iter()
            .collect::<String>()
            .parse::<usize>()
        else {
            continue;
        };
        while cursor < chars.len() && chars[cursor].is_whitespace() {
            cursor += 1;
        }
        let rest: String = chars[cursor..].iter().take(4).collect();
        let prefix: String = chars[start.saturating_sub(6)..start].iter().collect();
        let has_unit =
            rest.starts_with("个字") || rest.starts_with("字符") || rest.starts_with('位');
        let has_keyword =
            prefix.contains("长度") || prefix.contains("最长") || prefix.contains("最多");
        if prefix.contains('第') {
            continue;
        }
        if min <= max && max > 0 && (has_unit || has_keyword) {
            return Some((min, max));
        }
    }
    None
}

fn parse_number_at(chars: &[char], from: usize) -> Option<(f64, usize)> {
    let mut index = from;
    while index < chars.len()
        && (chars[index].is_whitespace() || matches!(chars[index], ':' | '=' | '：' | '＝'))
    {
        index += 1;
    }
    let start = index;
    let mut seen_dot = false;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_ascii_digit() {
            index += 1;
        } else if ch == '.'
            && !seen_dot
            && index + 1 < chars.len()
            && chars[index + 1].is_ascii_digit()
        {
            seen_dot = true;
            index += 1;
        } else {
            break;
        }
    }
    if index == start {
        return None;
    }
    let text: String = chars[start..index].iter().collect();
    let value = text.parse::<f64>().ok()?;
    if value.is_finite() {
        Some((value, index))
    } else {
        None
    }
}

fn find_chars(haystack: &[char], needle: &str) -> Option<usize> {
    let needle_chars: Vec<char> = needle.chars().collect();
    haystack
        .windows(needle_chars.len())
        .position(|window| window == needle_chars.as_slice())
}

fn parse_numeric_range(comment: &str) -> Option<(f64, f64)> {
    const EXCLUSIONS: [&str; 9] = [
        "非取值范围",
        "不是取值范围",
        "范围说明",
        "区间说明",
        "非区间",
        "不是区间",
        "非介于",
        "不是介于",
        "取值范围说明",
    ];
    if EXCLUSIONS.iter().any(|word| comment.contains(word)) {
        return None;
    }
    let chars: Vec<char> = normalize_text(comment).chars().collect();
    for word in ["取值范围", "范围", "区间", "介于"] {
        let Some(pos) = find_chars(&chars, word) else {
            continue;
        };
        let prefix: String = chars[pos.saturating_sub(4)..pos].iter().collect();
        if prefix.contains("长度") {
            continue;
        }
        let cursor = pos + word.chars().count();
        let Some((min, after)) = parse_number_at(&chars, cursor) else {
            continue;
        };
        let mut sep = after;
        while sep < chars.len() && chars[sep].is_whitespace() {
            sep += 1;
        }
        if sep >= chars.len() || !matches!(chars[sep], '~' | '～' | '-' | '—' | '至' | '到') {
            continue;
        }
        let Some((max, end)) = parse_number_at(&chars, sep + 1) else {
            continue;
        };
        if min > max {
            continue;
        }
        let mut tail = end;
        while tail < chars.len() && chars[tail].is_whitespace() {
            tail += 1;
        }
        let rest: String = chars[tail..].iter().take(2).collect();
        if rest.starts_with("个字") || rest.starts_with("字符") || rest.starts_with('位') {
            continue;
        }
        return Some((min, max));
    }
    None
}

fn strip_phrases(text: &str, phrases: &[&str]) -> String {
    let mut cleaned = text.to_string();
    for phrase in phrases {
        cleaned = cleaned.replace(phrase, " ");
    }
    cleaned
}

fn declares_boolean(comment: &str, declared_count: usize) -> bool {
    if declared_count >= 2 || !comment.contains("是否") {
        return false;
    }
    const DESCRIPTIVE: [&str; 8] = [
        "说明", "描述", "表示", "记录", "备注", "用于", "含义", "判断",
    ];
    let trimmed = comment.trim();
    if DESCRIPTIVE.iter().any(|word| trimmed.contains(word)) {
        return false;
    }
    trimmed.chars().count() <= 16
}

fn declares_phone(comment: &str, lower: &str) -> bool {
    const EXCLUSIONS: [&str; 10] = [
        "手机品牌",
        "手机型号",
        "手机厂商",
        "手机名称",
        "手机颜色",
        "手机内存",
        "手机配置",
        "手机壳",
        "智能手机",
        "smartphone",
    ];
    if EXCLUSIONS
        .iter()
        .any(|word| comment.contains(word) || lower.contains(word))
    {
        return false;
    }
    let cleaned = strip_phrases(
        comment,
        &[
            "非手机号",
            "不是手机号",
            "非手机号码",
            "不是手机号码",
            "非联系电话",
            "不是联系电话",
        ],
    );
    let cleaned_lower = cleaned.to_lowercase();
    ["手机号", "手机号码", "联系电话", "移动电话", "联系手机"]
        .iter()
        .any(|word| cleaned.contains(word))
        || ["phone", "mobile", "telephone"]
            .iter()
            .any(|word| cleaned_lower.contains(word))
}

fn declares_email(comment: &str, lower: &str) -> bool {
    const EXCLUSIONS: [&str; 9] = [
        "邮箱验证码",
        "邮箱后缀",
        "邮箱类型",
        "邮箱服务商",
        "非邮箱",
        "不是邮箱",
        "email type",
        "email domain",
        "email suffix",
    ];
    if EXCLUSIONS
        .iter()
        .any(|word| comment.contains(word) || lower.contains(word))
    {
        return false;
    }
    let cleaned = strip_phrases(comment, &["非邮箱", "不是邮箱"]);
    let cleaned_lower = cleaned.to_lowercase();
    cleaned.contains("邮箱") || cleaned_lower.contains("email") || cleaned_lower.contains("e-mail")
}

fn declares_id_card(comment: &str) -> bool {
    const EXCLUSIONS: [&str; 5] = [
        "身份证类型",
        "身份证地址",
        "身份证签发",
        "非身份证号",
        "不是身份证号",
    ];
    if EXCLUSIONS.iter().any(|word| comment.contains(word)) {
        return false;
    }
    comment.contains("身份证号") || comment.contains("身份证号码")
}

fn declares_percent(comment: &str) -> bool {
    const EXCLUSIONS: [&str; 8] = [
        "百分比说明",
        "百分比描述",
        "百分比备注",
        "百分比规则",
        "非百分比",
        "不是百分比",
        "不含百分比",
        "无百分比",
    ];
    if EXCLUSIONS.iter().any(|word| comment.contains(word)) {
        return false;
    }
    comment.contains('%')
        || comment.contains('％')
        || comment.contains("百分比")
        || comment.contains("百分率")
}

fn declares_unique(comment: &str) -> bool {
    const REMOVALS: [&str; 17] = [
        "非唯一",
        "不唯一",
        "不是唯一",
        "不要求唯一",
        "无需唯一",
        "不做唯一",
        "非主键",
        "不是主键",
        "关联主键",
        "引用主键",
        "外键",
        "非 unique",
        "非unique",
        "not unique",
        "non-unique",
        "non unique",
        "unique 说明",
    ];
    let cleaned = strip_phrases(comment, &REMOVALS);
    let cleaned_lower = cleaned.to_lowercase();
    cleaned.contains("唯一")
        || cleaned.contains("主键")
        || cleaned_lower.contains("unique")
        || cleaned_lower.contains("primary key")
}

fn declares_non_null(comment: &str, lower: &str) -> bool {
    const EXCLUSIONS: [&str; 6] = [
        "非空说明",
        "非空校验",
        "非空判断",
        "可为空",
        "允许为空",
        "not null 说明",
    ];
    if EXCLUSIONS
        .iter()
        .any(|word| comment.contains(word) || lower.contains(word))
    {
        return false;
    }
    comment.contains("非空")
        || comment.contains("不能为空")
        || comment.contains("不为空")
        || lower.contains("not null")
}

fn claims_for(
    comment: &str,
    declared_count: usize,
    primary_key: bool,
    unique_meta: bool,
) -> Claims {
    let mut claims = Claims::default();
    if declared_count >= 2 {
        claims.push_rule("enum");
    }
    if declares_boolean(comment, declared_count) {
        claims.boolean = true;
        claims.push_rule("boolean");
    }
    let lower = comment.to_lowercase();
    let encrypted = ["加密", "脱敏", "掩码", "mask", "encrypt"]
        .iter()
        .any(|word| lower.contains(word));
    if declares_phone(comment, &lower) && !encrypted {
        claims.formats.push(FormatClaim::Phone);
        claims.push_rule(FormatClaim::Phone.rule_key());
    }
    if declares_email(comment, &lower) && !encrypted {
        claims.formats.push(FormatClaim::Email);
        claims.push_rule(FormatClaim::Email.rule_key());
    }
    if declares_id_card(comment) {
        claims.formats.push(FormatClaim::IdCard);
        claims.push_rule(FormatClaim::IdCard.rule_key());
    }
    if lower.contains("yyyymmddhhmmss") {
        claims.formats.push(FormatClaim::Date14);
        claims.push_rule(FormatClaim::Date14.rule_key());
    } else if lower.contains("yyyymmdd") {
        claims.formats.push(FormatClaim::Date8);
        claims.push_rule(FormatClaim::Date8.rule_key());
    }
    if lower.contains("yyyy-mm-dd") || lower.contains("yyyy/mm/dd") {
        claims.formats.push(FormatClaim::DateYmd);
        claims.push_rule(FormatClaim::DateYmd.rule_key());
    }
    if let Some(range) = parse_length_range(comment) {
        claims.length = Some(range);
        claims.push_rule("length");
    }
    if declares_percent(comment) {
        claims.percent = true;
        claims.push_rule("percent");
    }
    if let Some(range) = parse_numeric_range(comment) {
        claims.range = Some(range);
        claims.push_rule("range");
    }
    if primary_key || unique_meta || declares_unique(comment) {
        claims.unique = true;
        claims.push_rule("unique");
    }
    if declares_non_null(comment, &lower) {
        claims.non_null = true;
        claims.push_rule("non_null");
    }
    claims
}

fn rule_label_zh(rule: &str) -> &str {
    match rule {
        "enum" => "枚举映射",
        "boolean" => "是否/布尔",
        "phone" => "手机号",
        "email" => "邮箱",
        "id_card" => "身份证号",
        "date8" => "日期YYYYMMDD",
        "date14" => "日期YYYYMMDDhhmmss",
        "date_ymd" => "日期YYYY-MM-DD",
        "length" => "长度范围",
        "percent" => "百分比",
        "range" => "取值范围",
        "unique" => "唯一/主键",
        "non_null" => "非空",
        other => other,
    }
}

fn rules_text(rules: &[String]) -> String {
    rules
        .iter()
        .map(|rule| rule_label_zh(rule))
        .collect::<Vec<_>>()
        .join("、")
}

fn stats_text(stats: &SemanticFieldStats) -> String {
    let mut parts = vec![
        format!("样本 {} 行", stats.sampled),
        format!("空值 {}", stats.nulls),
    ];
    if stats.empty > 0 {
        parts.push(format!("空串 {}", stats.empty));
    }
    parts.push(format!("去重 {}", stats.distinct));
    if let (Some(min), Some(max)) = (stats.min_length, stats.max_length) {
        parts.push(format!("长度 {}~{}", min, max));
    }
    if let (Some(min), Some(max)) = (&stats.min_value, &stats.max_value) {
        parts.push(format!("最小 {} / 最大 {}", min, max));
    }
    parts.join("；")
}

fn normalize_value_key(value: &str) -> String {
    let trimmed = value.trim();
    if let Ok(number) = trimmed.parse::<f64>() {
        if number.is_finite() && number.fract() == 0.0 {
            return format!("{}", number as i64);
        }
    }
    trimmed.to_ascii_lowercase()
}

fn status_label(status: &str, lang: &str) -> &'static str {
    match (status, lang) {
        ("mismatch", "en") => "Sampled values outside the comment",
        ("mismatch", _) => "样本出现注释未列出的值",
        ("partial", "en") => "A few sampled values outside the comment",
        ("partial", _) => "少量样本值不在注释范围内",
        ("empty", "en") => "No non-null values in sample",
        ("empty", _) => "样本全为空值",
        ("no_sample", "en") => "No rows sampled",
        ("no_sample", _) => "未取到样本",
        ("ok", "en") => "Sampled values within the comment",
        ("ok", _) => "样本值均在注释范围内",
        ("info", "en") => "Sampled only; no explicit rule",
        ("info", _) => "仅采样，注释无明确规则",
        ("error", "en") => "Sample query failed",
        ("error", _) => "采样失败",
        (_, "en") => "Unknown",
        _ => "未知",
    }
}

fn mapping_text(declared: &[EnumDeclaration]) -> String {
    declared
        .iter()
        .map(|item| format!("{}={}", item.value, item.label))
        .collect::<Vec<_>>()
        .join("; ")
}

fn observed_text(observed: &[ObservedValue]) -> String {
    if observed.is_empty() {
        return "—".to_string();
    }
    observed
        .iter()
        .map(|item| format!("{} ({})", item.value, item.count))
        .collect::<Vec<_>>()
        .join("; ")
}

fn markdown_escape(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn row_findings(row: &SemanticCheckRow) -> String {
    let mut parts = row.rule_issues.clone();
    if let Some(note) = row.note.as_ref().filter(|value| !value.trim().is_empty()) {
        parts.push(note.clone());
    }
    parts.join("；")
}

pub fn render_checklist_markdown(report: &SemanticCheckReport) -> String {
    let mut out = String::new();
    out.push_str("# 字段语义 AI 核对清单（采样证据）\n\n");
    let sampling_note = if report.full_table {
        format!(
            "全表去重统计：对每个字段执行只读 `GROUP BY` 统计全表全部取值（不写库、不排序）；每字段最多保留 {} 个不同取值；最多检查 {} 张表（本次 {} 张表、{} 条查询）",
            FULL_TABLE_DISTINCT_LIMIT, report.max_tables, report.sampled_tables, report.queries
        )
    } else {
        format!(
            "只读轻量采样，按列分批执行 `SELECT ... LIMIT ...`（不排序、不 COUNT、不写库）；小表整表覆盖，大表按存储顺序分段偏移补采。样本非严格随机、存在顺序偏置；每表最多采样 {} 行，最多检查 {} 张表（本次 {} 张表、{} 条查询）",
            report.sample_rows, report.max_tables, report.sampled_tables, report.queries
        )
    };
    out.push_str(&format!(
"- 生成时间：{}\n- 清单范围：有注释字段 {} 个；其中样本出现注释未列出的值 {} 个（已人工处理 {} 个）、少量超出 {} 个、样本值在注释范围内 {} 个、仅采样 {} 个、无法判断 {} 个\n- 采样方式：{}\n- 性能设置：并发查询 {}，单次超时 {} 秒，每批 {} 个字段，查询间隔 {} 毫秒\n- 清单性质：只陈述注释与采样事实，不做语义对错判定；提示规则只帮助发现可疑取值，是否与业务语义一致请把本清单交给 AI 或人工判断。样本少于 10 行仅作提示；超出样本占比超过 5%，或达到 3 行且占比超过 1% 才列为优先核对；注释声明的枚举值未在样本中出现仅供人工/AI 参考\n\n",
        report.generated_at,
        report.checked_fields,
        report.mismatch_fields,
        report.resolved_fields,
        report.partial_fields,
        report.ok_fields,
        report.info_fields,
        report.unknown_fields,
        sampling_note,
        report.concurrency,
        report.timeout_seconds,
        report.batch_columns,
        report.pause_ms
    ));
    if report.skipped_fields > 0 {
        out.push_str(&format!(
            "- 注意：超过 {} 张表上限，另有 {} 个有注释字段未采样；可分批调整范围后再生成清单\n",
            report.max_tables, report.skipped_fields
        ));
    }
    if report.auto_skipped_fields > 0 {
        out.push_str(&format!(
            "- 默认跳过：{} 个主键 / UUID 等标识字段未参与核对；如需核对请在字段选择中手动勾选\n",
            report.auto_skipped_fields
        ));
    }
    out.push_str("\n## 优先交给 AI 核对：样本中出现注释未列出的值\n\n");
    let suspicious: Vec<&SemanticCheckRow> = report
        .rows
        .iter()
        .filter(|row| row.status == "mismatch" && row.resolved.is_none())
        .collect();
    if suspicious.is_empty() {
        out.push_str("本次样本中未发现注释未列出的值；这不代表语义一定正确，仍建议把完整清单交给 AI 判断。\n\n");
    } else {
        for row in &suspicious {
            out.push_str(&format!(
                "- `{}.{}`（{}）：{}。{}；样本实际值：{}",
                row.table,
                row.column,
                status_label(&row.status, "zh"),
                row.comment,
                if row.rules.is_empty() {
                    "提示规则：无".to_string()
                } else {
                    format!("提示规则：{}", rules_text(&row.rules))
                },
                observed_text(&row.observed)
            ));
            if !row.declared.is_empty() {
                out.push_str(&format!("；注释声明：{}", mapping_text(&row.declared)));
            }
            if !row.unexpected.is_empty() {
                out.push_str(&format!("；注释未列出的值：{}", row.unexpected.join("、")));
            }
            if !row.missing.is_empty() {
                out.push_str(&format!("；样本未出现：{}", row.missing.join("、")));
            }
            let findings = row_findings(row);
            if !findings.is_empty() {
                out.push_str(&format!("；规则提示/备注：{}", findings));
            }
            out.push('\n');
        }
        out.push('\n');
    }

    out.push_str("## 逐字段清单\n\n");
    out.push_str("| 表 | 字段 | 类型 | 字段注释 | 提示规则 | 注释声明 | 样本实际值（次数） | 样本概况 | 采样观察（供 AI 判断） | 规则提示/备注 | 确认后的口径 / 备注 |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for row in &report.rows {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |  |\n",
            markdown_escape(&row.table),
            markdown_escape(&row.column),
            markdown_escape(&row.data_type),
            markdown_escape(&row.comment),
            markdown_escape(&rules_text(&row.rules)),
            markdown_escape(&mapping_text(&row.declared)),
            markdown_escape(&observed_text(&row.observed)),
            markdown_escape(&stats_text(&row.stats)),
            status_label(&row.status, "zh"),
            markdown_escape(&row_findings(row))
        ));
    }
    out
}

pub fn render_ai_prompt(report: &SemanticCheckReport) -> String {
    let mut out = String::new();
    out.push_str("请基于下面的字段注释与采样样本清单，帮我判断这些数据库字段的语义口径是否与取值一致。清单只陈述注释、样本值与提示规则，不包含语义对错结论；提示规则只帮助发现可疑取值，不是最终判定。\n");
    out.push_str("请逐条给出：1) 注释与样本值是否一致、哪里可能有问题；2) 哪些值缺少解释或可能被误用；3) 建议的修正注释/口径是什么。\n");
    out.push_str("约束：只能依据给出的注释和样本值判断，样本有限，不确定的地方请明确标注「需查库确认」，不要编造业务规则。\n\n");
    out.push_str(&format!(
        "背景：每表最多采样 {} 行、最多 {} 张表（本次实际 {} 张表、{} 个有注释字段）；样本按存储顺序分段偏移抽取，非严格随机，存在顺序偏置，少量异常只作提示。\n\n",
        report.sample_rows, report.max_tables, report.sampled_tables, report.checked_fields
    ));
    if report.skipped_fields > 0 {
        out.push_str(&format!(
            "注意：另有 {} 个有注释字段因表数量上限未采样，本清单只覆盖已采样字段。\n",
            report.skipped_fields
        ));
    }
    let total_rows = report.rows.len();
    let shown = total_rows.min(AI_PROMPT_MAX_ROWS);
    if total_rows > shown {
        out.push_str(&format!(
            "注意：清单共 {} 条，以下按优先核对顺序仅列出前 {} 条；完整内容请查看 semantic-checklist.md / csv。\n",
            total_rows, shown
        ));
    }
    out.push_str("清单：\n");
    for row in report.rows.iter().take(shown) {
        let filtered = row.status == "mismatch" || row.status == "partial";
        out.push_str(&format!(
            "- {}{}.{}（{}）：注释「{}」→ 提示规则 {}；声明 {}；样本值 {}；{} [{}]",
            if filtered { "[重点] " } else { "" },
            row.table,
            row.column,
            row.data_type,
            row.comment,
            if row.rules.is_empty() {
                "无".to_string()
            } else {
                rules_text(&row.rules)
            },
            if row.declared.is_empty() {
                "无".to_string()
            } else {
                mapping_text(&row.declared)
            },
            observed_text(&row.observed),
            stats_text(&row.stats),
            status_label(&row.status, "zh")
        ));
        if !row.unexpected.is_empty() {
            out.push_str(&format!("；注释未列出的值：{}", row.unexpected.join("、")));
        }
        if !row.missing.is_empty() {
            out.push_str(&format!("；样本未出现：{}", row.missing.join("、")));
        }
        let findings = row_findings(row);
        if !findings.is_empty() {
            out.push_str(&format!("；规则提示/备注：{}", findings));
        }
        out.push('\n');
    }
    if total_rows > shown {
        out.push_str(&format!(
            "\n（以上省略 {} 条，完整清单见项目目录 semantic-check/semantic-checklist.md 与 .csv）\n",
            total_rows - shown
        ));
    }
    out
}

pub fn render_checklist_csv(report: &SemanticCheckReport) -> String {
    let header = [
        "表",
        "字段",
        "类型",
        "字段注释",
        "提示规则",
        "注释声明",
        "样本实际值(次数)",
        "样本概况",
        "空值样本数",
        "注释未列出的值",
        "未出现声明值",
        "规则提示/备注",
        "采样观察（供 AI 判断）",
        "确认后的口径/备注",
    ];
    let rows: Vec<Vec<String>> = report
        .rows
        .iter()
        .map(|row| {
            vec![
                row.table.clone(),
                row.column.clone(),
                row.data_type.clone(),
                row.comment.clone(),
                rules_text(&row.rules),
                mapping_text(&row.declared),
                observed_text(&row.observed),
                stats_text(&row.stats),
                row.null_samples.to_string(),
                row.unexpected.join("; "),
                row.missing.join("; "),
                row_findings(row),
                status_label(&row.status, "zh").to_string(),
                String::new(),
            ]
        })
        .collect();
    render_csv(&header, &rows)
}

fn manual_confirmation_note(mapping: &dbcanon_types::FieldMapping) -> Option<String> {
    mapping
        .evidence
        .iter()
        .rev()
        .find(|entry| {
            entry.kind == MANUAL_CONFIRMATION_KIND && entry.source.as_deref() == Some("manual")
        })
        .map(|entry| entry.summary.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn field_texts(
    snapshot: &ScanSnapshot,
    paths: &ProjectPaths,
) -> HashMap<(String, String), FieldText> {
    let mut texts: HashMap<(String, String), FieldText> = HashMap::new();
    for table in &snapshot.catalog.tables {
        for column in &table.columns {
            if let Some(comment) = column
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                texts.insert(
                    (table.name.clone(), column.name.clone()),
                    FieldText {
                        text: comment.to_string(),
                        source: "schema".to_string(),
                    },
                );
            }
        }
    }
    if let Ok(annotations) = paths.load_project_annotations() {
        for entry in annotations {
            if entry.source != dbcanon_types::annotations::AnnotationSource::Human {
                continue;
            }
            let (Some(column), Some(comment)) = (entry.column, entry.comment) else {
                continue;
            };
            let text = comment.trim();
            if !text.is_empty() {
                texts.insert(
                    (entry.table, column),
                    FieldText {
                        text: text.to_string(),
                        source: "annotation".to_string(),
                    },
                );
            }
        }
    }
    if let Ok(registry) = paths.load_registry() {
        for mapping in &registry.field_mappings {
            let key = (mapping.field.table.clone(), mapping.field.column.clone());
            if let Some(note) = manual_confirmation_note(mapping) {
                texts.insert(
                    key,
                    FieldText {
                        text: note,
                        source: "confirmed".to_string(),
                    },
                );
            } else if let Some(comment) = mapping
                .draft
                .as_ref()
                .and_then(|draft| draft.comment.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                texts.entry(key).or_insert_with(|| FieldText {
                    text: comment.to_string(),
                    source: "draft".to_string(),
                });
            }
        }
    }
    texts
}

fn default_skip_reason(column: &ColumnMeta) -> Option<&'static str> {
    let name = column.name.to_ascii_lowercase();
    let data_type = column.data_type.to_ascii_lowercase();
    let type_tokens: Vec<&str> = data_type
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    if column.primary_key {
        Some("primary_key")
    } else if name == "uuid"
        || name.ends_with("_uuid")
        || name == "guid"
        || name.ends_with("_guid")
        || type_tokens.contains(&"uuid")
        || type_tokens.contains(&"uniqueidentifier")
    {
        Some("uuid")
    } else if name == "id" {
        Some("identifier")
    } else if is_time_type(&type_tokens) {
        Some("time")
    } else {
        None
    }
}

fn is_time_type(tokens: &[&str]) -> bool {
    tokens.iter().any(|token| {
        matches!(
            *token,
            "date" | "time" | "datetime" | "timestamp" | "timestamptz" | "year"
        ) || token.starts_with("date")
            || token.starts_with("datetime")
            || token.starts_with("timestamp")
            || token.starts_with("time")
            || token.contains("datetime")
    })
}

fn candidate_for(table: &TableMeta, column: &ColumnMeta, text: &FieldText) -> Candidate {
    let declared = parse_enum_declaration(&text.text);
    let claims = claims_for(
        &text.text,
        declared.len(),
        column.primary_key,
        column.unique,
    );
    Candidate {
        table: table.name.clone(),
        column: column.name.clone(),
        data_type: column.data_type.clone(),
        comment: text.text.clone(),
        source: text.source.clone(),
        declared,
        claims,
    }
}

pub fn list_semantic_fields(
    root: &Path,
    tables: Option<&[String]>,
) -> Result<Vec<SemanticFieldPreview>, DbCanonError> {
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let snapshot = paths.load_snapshot()?;
    let texts = field_texts(&snapshot, &paths);
    let table_filter: Option<HashSet<&str>> = tables
        .map(|names| names.iter().map(String::as_str).collect())
        .filter(|set: &HashSet<&str>| !set.is_empty());
    let mut previews = Vec::new();
    for table in &snapshot.catalog.tables {
        if table.kind != "table" {
            continue;
        }
        if let Some(filter) = &table_filter {
            if !filter.contains(table.name.as_str()) {
                continue;
            }
        }
        for column in &table.columns {
            let Some(text) = texts.get(&(table.name.clone(), column.name.clone())) else {
                continue;
            };
            let candidate = candidate_for(table, column, text);
            previews.push(SemanticFieldPreview {
                table: candidate.table,
                column: candidate.column,
                data_type: candidate.data_type,
                comment: candidate.comment,
                source: candidate.source,
                rules: candidate.claims.rules,
                primary_key: column.primary_key,
                skip_reason: default_skip_reason(column).map(str::to_string),
            });
        }
    }
    previews.sort_by(|left, right| {
        left.table
            .cmp(&right.table)
            .then_with(|| left.column.cmp(&right.column))
    });
    Ok(previews)
}

fn collect_candidates(
    snapshot: &ScanSnapshot,
    texts: &HashMap<(String, String), FieldText>,
    max_tables: usize,
    tables: Option<&[String]>,
    fields: Option<&[(String, String)]>,
) -> (Vec<Candidate>, usize, usize) {
    let table_filter: Option<HashSet<&str>> = tables
        .map(|names| names.iter().map(String::as_str).collect())
        .filter(|set: &HashSet<&str>| !set.is_empty());
    let field_filter: Option<HashSet<(&str, &str)>> = fields
        .map(|items| {
            items
                .iter()
                .map(|(table, column)| (table.as_str(), column.as_str()))
                .collect()
        })
        .filter(|set: &HashSet<(&str, &str)>| !set.is_empty());
    let mut candidates = Vec::new();
    let mut total_commented_fields = 0usize;
    let mut auto_skipped_fields = 0usize;
    let mut used_tables: BTreeMap<String, usize> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        if table.kind != "table" {
            continue;
        }
        if let Some(filter) = &table_filter {
            if !filter.contains(table.name.as_str()) {
                continue;
            }
        }
        for column in &table.columns {
            if let Some(filter) = &field_filter {
                if !filter.contains(&(table.name.as_str(), column.name.as_str())) {
                    continue;
                }
            }
            let key = (table.name.clone(), column.name.clone());
            let explicit = field_filter.is_some();
            let text = match texts.get(&key) {
                Some(text) => text.clone(),
                None if explicit => FieldText {
                    text: String::new(),
                    source: "missing".to_string(),
                },
                None => continue,
            };
            total_commented_fields += 1;
            if field_filter.is_none() && default_skip_reason(column).is_some() {
                auto_skipped_fields += 1;
                continue;
            }
            if !used_tables.contains_key(&table.name) && used_tables.len() >= max_tables {
                continue;
            }
            *used_tables.entry(table.name.clone()).or_insert(0) += 1;
            candidates.push(candidate_for(table, column, &text));
        }
    }
    (candidates, total_commented_fields, auto_skipped_fields)
}

fn quote_identifier(kind: DriverKind, identifier: &str) -> String {
    match kind {
        DriverKind::Mysql | DriverKind::Doris | DriverKind::StarRocks | DriverKind::ClickHouse => {
            format!("`{}`", identifier.replace('`', "``"))
        }
        DriverKind::Mssql => format!("[{}]", identifier.replace(']', "]]")),
        _ => format!("\"{}\"", identifier.replace('"', "\"\"")),
    }
}

fn display_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.chars().count() <= MAX_VALUE_CHARS {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(MAX_VALUE_CHARS).collect();
        out.push('…');
        out
    }
}

fn observe_cell(
    value: &CellValue,
    counts: &mut BTreeMap<String, u64>,
    nulls: &mut u64,
    empties: &mut u64,
) {
    match value {
        CellValue::Null => *nulls += 1,
        CellValue::Boolean { value } => {
            let text = if *value { "1" } else { "0" };
            *counts.entry(text.to_string()).or_insert(0) += 1;
        }
        CellValue::Text { value } | CellValue::Number { value } | CellValue::Binary { value } => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                *empties += 1;
                return;
            }
            *counts.entry(display_value(trimmed)).or_insert(0) += 1;
        }
    }
}

fn count_cell(value: &CellValue) -> u64 {
    match value {
        CellValue::Null => 0,
        CellValue::Boolean { value } => u64::from(*value),
        CellValue::Number { value } | CellValue::Text { value } | CellValue::Binary { value } => {
            value.trim().parse::<u64>().unwrap_or(1)
        }
    }
}

fn observe_weighted(
    value: &CellValue,
    weight: u64,
    counts: &mut BTreeMap<String, u64>,
    nulls: &mut u64,
    empties: &mut u64,
) {
    if weight == 0 {
        return;
    }
    match value {
        CellValue::Null => *nulls += weight,
        CellValue::Boolean { value } => {
            let text = if *value { "1" } else { "0" };
            *counts.entry(text.to_string()).or_insert(0) += weight;
        }
        CellValue::Text { value } | CellValue::Number { value } | CellValue::Binary { value } => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                *empties += weight;
                return;
            }
            *counts.entry(display_value(trimmed)).or_insert(0) += weight;
        }
    }
}

fn top_observed(counts: &BTreeMap<String, u64>) -> (Vec<ObservedValue>, usize) {
    let mut entries: Vec<ObservedValue> = counts
        .iter()
        .map(|(value, count)| ObservedValue {
            value: value.clone(),
            count: *count,
        })
        .collect();
    entries.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.value.cmp(&right.value))
    });
    let overflow = entries.len().saturating_sub(MAX_OBSERVED_VALUES);
    entries.truncate(MAX_OBSERVED_VALUES);
    (entries, overflow)
}

fn is_numeric_type(data_type: &str) -> bool {
    let lower = data_type.to_lowercase();
    [
        "tinyint",
        "smallint",
        "mediumint",
        "int",
        "integer",
        "bigint",
        "decimal",
        "numeric",
        "double",
        "float",
        "real",
        "number",
    ]
    .iter()
    .any(|kind| lower.starts_with(kind))
}

fn build_stats(
    data_type: &str,
    sampled: u64,
    nulls: u64,
    empties: u64,
    counts: &BTreeMap<String, u64>,
) -> SemanticFieldStats {
    let numeric_field = is_numeric_type(data_type);
    let mut min_length: Option<u64> = None;
    let mut max_length: Option<u64> = None;
    let mut all_numeric = numeric_field && !counts.is_empty();
    let mut numeric: Vec<(f64, String)> = Vec::new();
    for value in counts.keys() {
        if !numeric_field {
            let length = value.chars().count() as u64;
            min_length = Some(min_length.map_or(length, |current| current.min(length)));
            max_length = Some(max_length.map_or(length, |current| current.max(length)));
        }
        if all_numeric {
            match value.parse::<f64>() {
                Ok(number) if number.is_finite() => numeric.push((number, value.clone())),
                _ => all_numeric = false,
            }
        }
    }
    let (min_value, max_value) = if all_numeric && !numeric.is_empty() {
        let mut min_pair = &numeric[0];
        let mut max_pair = &numeric[0];
        for pair in &numeric[1..] {
            if pair.0 < min_pair.0 {
                min_pair = pair;
            }
            if pair.0 > max_pair.0 {
                max_pair = pair;
            }
        }
        (Some(min_pair.1.clone()), Some(max_pair.1.clone()))
    } else {
        (None, None)
    };
    SemanticFieldStats {
        sampled,
        non_null: sampled.saturating_sub(nulls),
        nulls,
        empty: empties,
        distinct: counts.len() as u64,
        duplicates: counts.values().filter(|count| **count > 1).count() as u64,
        min_value,
        max_value,
        min_length,
        max_length,
    }
}

fn summarize_values(values: &[String]) -> String {
    let shown: Vec<String> = values.iter().take(3).cloned().collect();
    let mut text = shown.join("、");
    if values.len() > shown.len() {
        text.push_str(&format!(" 等{}个", values.len()));
    }
    text
}

fn is_boolean_value(value: &str) -> bool {
    matches!(
        normalize_value_key(value).as_str(),
        "0" | "1" | "true" | "false" | "y" | "n" | "t" | "f" | "是" | "否"
    )
}

fn format_issue_message(claim: FormatClaim, values: &[String]) -> String {
    match claim {
        FormatClaim::Phone | FormatClaim::Email | FormatClaim::IdCard => {
            format!(
                "{}格式不符：{}",
                claim.expected_label(),
                summarize_values(values)
            )
        }
        _ => format!(
            "日期格式不符（应为 {}）：{}",
            claim.expected_label(),
            summarize_values(values)
        ),
    }
}

fn format_bound(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViolationSeverity {
    None,
    SmallSample,
    Minor,
    Mismatch,
}

fn violation_severity(invalid: u64, total: u64) -> ViolationSeverity {
    if invalid == 0 {
        return ViolationSeverity::None;
    }
    if total < MIN_SAMPLE_ROWS_FOR_MISMATCH {
        return ViolationSeverity::SmallSample;
    }
    let ratio = invalid as f64 / total as f64;
    if (invalid >= MISMATCH_MIN_VIOLATIONS && ratio > MISMATCH_MIN_RATIO)
        || ratio > MISMATCH_STRONG_RATIO
    {
        ViolationSeverity::Mismatch
    } else {
        ViolationSeverity::Minor
    }
}

#[derive(Default)]
struct RuleTally {
    mismatch: bool,
    minor: bool,
    issues: Vec<String>,
    notes: Vec<String>,
}

impl RuleTally {
    fn add(&mut self, message: String, invalid: u64, total: u64) {
        match violation_severity(invalid, total) {
            ViolationSeverity::None => {}
            ViolationSeverity::SmallSample => {
                self.minor = true;
                self.notes.push(format!(
                    "样本仅 {} 行（少于 {} 行），暂不作疑点结论：{}",
                    total, MIN_SAMPLE_ROWS_FOR_MISMATCH, message
                ));
            }
            ViolationSeverity::Minor => {
                self.minor = true;
                self.notes
                    .push(format!("个别样本异常（{invalid}/{total} 行）：{message}"));
            }
            ViolationSeverity::Mismatch => {
                self.mismatch = true;
                self.issues.push(message);
            }
        }
    }
}

fn push_finding_note(row: &mut SemanticCheckRow, note: String) {
    if note.trim().is_empty() {
        return;
    }
    match row.note.as_mut() {
        Some(existing) if !existing.trim().is_empty() => {
            existing.push('；');
            existing.push_str(&note);
        }
        _ => row.note = Some(note),
    }
}

fn count_where(counts: &BTreeMap<String, u64>, mut predicate: impl FnMut(&str) -> bool) -> u64 {
    counts
        .iter()
        .filter(|(value, _)| predicate(value))
        .map(|(_, count)| *count)
        .sum()
}

fn classify_row(row: &mut SemanticCheckRow, claims: &Claims, counts: &BTreeMap<String, u64>) {
    row.unexpected.clear();
    row.missing.clear();
    row.rule_issues.clear();
    let all_keys: Vec<String> = counts.keys().cloned().collect();
    let has_values = !all_keys.is_empty();
    let total_values: u64 = counts.values().sum();
    let total_rows = row.stats.sampled;
    let mut tally = RuleTally::default();
    if has_values && row.declared.len() >= 2 {
        let declared_keys: Vec<String> = row
            .declared
            .iter()
            .map(|item| normalize_value_key(&item.value))
            .collect();
        let observed_keys: Vec<String> = all_keys
            .iter()
            .map(|value| normalize_value_key(value))
            .collect();
        row.unexpected = all_keys
            .iter()
            .filter(|value| !declared_keys.contains(&normalize_value_key(value)))
            .take(MAX_OBSERVED_VALUES)
            .cloned()
            .collect();
        row.missing = row
            .declared
            .iter()
            .filter(|item| !observed_keys.contains(&normalize_value_key(&item.value)))
            .map(|item| item.value.clone())
            .collect();
        if !row.unexpected.is_empty() {
            let invalid = count_where(counts, |value| {
                !declared_keys.contains(&normalize_value_key(value))
            });
            let message = format!("注释未列出的值：{}", summarize_values(&row.unexpected));
            match violation_severity(invalid, total_values) {
                ViolationSeverity::Mismatch => tally.mismatch = true,
                ViolationSeverity::None => {}
                ViolationSeverity::SmallSample => {
                    tally.minor = true;
                    tally.notes.push(format!(
                        "样本仅 {} 行（少于 {} 行），暂不作疑点结论：{}",
                        total_values, MIN_SAMPLE_ROWS_FOR_MISMATCH, message
                    ));
                }
                ViolationSeverity::Minor => {
                    tally.minor = true;
                    tally.notes.push(format!(
                        "个别样本异常（{invalid}/{total_values} 行）：{message}"
                    ));
                }
            }
        }
    }
    if has_values && claims.boolean {
        let invalid: Vec<String> = all_keys
            .iter()
            .filter(|value| !is_boolean_value(value))
            .cloned()
            .collect();
        if !invalid.is_empty() {
            let invalid_count = count_where(counts, |value| !is_boolean_value(value));
            tally.add(
                format!("非布尔取值：{}", summarize_values(&invalid)),
                invalid_count,
                total_values,
            );
        }
    }
    if has_values {
        for format in &claims.formats {
            let invalid: Vec<String> = all_keys
                .iter()
                .filter(|value| !format.accepts(value.trim()))
                .cloned()
                .collect();
            if !invalid.is_empty() {
                let invalid_count = count_where(counts, |value| !format.accepts(value.trim()));
                tally.add(
                    format_issue_message(*format, &invalid),
                    invalid_count,
                    total_values,
                );
            }
        }
        if let Some((min, max)) = claims.length {
            let invalid: Vec<String> = all_keys
                .iter()
                .filter(|value| {
                    let length = value.chars().count();
                    length < min || length > max
                })
                .map(|value| format!("{}（{}字）", display_value(value), value.chars().count()))
                .collect();
            if !invalid.is_empty() {
                let invalid_count = count_where(counts, |value| {
                    let length = value.chars().count();
                    length < min || length > max
                });
                tally.add(
                    format!(
                        "长度不符（应为 {}~{}）：{}",
                        min,
                        max,
                        summarize_values(&invalid)
                    ),
                    invalid_count,
                    total_values,
                );
            }
        }
        if claims.percent {
            let all_numeric = all_keys
                .iter()
                .all(|value| matches!(value.parse::<f64>(), Ok(number) if number.is_finite()));
            if all_numeric {
                let invalid: Vec<String> = all_keys
                    .iter()
                    .filter(|value| {
                        value
                            .parse::<f64>()
                            .map(|number| number < 0.0 || number > 100.0)
                            .unwrap_or(false)
                    })
                    .cloned()
                    .collect();
                if !invalid.is_empty() {
                    let invalid_count = count_where(
                        counts,
                        |value| matches!(value.parse::<f64>(), Ok(number) if number.is_finite() && (number < 0.0 || number > 100.0)),
                    );
                    tally.add(
                        format!("百分比超出 0~100：{}", summarize_values(&invalid)),
                        invalid_count,
                        total_values,
                    );
                }
            }
        }
        if let Some((min, max)) = claims.range {
            let mut out_of_range: Vec<String> = Vec::new();
            let mut non_numeric: Vec<String> = Vec::new();
            for value in all_keys.iter() {
                match value.trim().parse::<f64>() {
                    Ok(number) if number.is_finite() => {
                        if number < min || number > max {
                            out_of_range.push(value.clone());
                        }
                    }
                    _ => non_numeric.push(value.clone()),
                }
            }
            if !out_of_range.is_empty() {
                let invalid_count = count_where(
                    counts,
                    |value| matches!(value.trim().parse::<f64>(), Ok(number) if number.is_finite() && (number < min || number > max)),
                );
                tally.add(
                    format!(
                        "取值超出范围 {}~{}：{}",
                        format_bound(min),
                        format_bound(max),
                        summarize_values(&out_of_range)
                    ),
                    invalid_count,
                    total_values,
                );
            }
            if !non_numeric.is_empty() {
                let invalid_count = count_where(
                    counts,
                    |value| !matches!(value.trim().parse::<f64>(), Ok(number) if number.is_finite()),
                );
                tally.add(
                    format!(
                        "非数值取值（应为 {}~{}）：{}",
                        format_bound(min),
                        format_bound(max),
                        summarize_values(&non_numeric)
                    ),
                    invalid_count,
                    total_values,
                );
            }
        }
    }
    if claims.unique && has_values {
        let duplicate_groups = counts.values().filter(|count| **count > 1).count();
        if duplicate_groups > 0 {
            let duplicate_rows: u64 = counts.values().filter(|count| **count > 1).sum();
            tally.add(
                format!("样本中出现重复值（{duplicate_groups} 组）"),
                duplicate_rows,
                total_values,
            );
        }
    }
    if claims.non_null && row.stats.nulls > 0 {
        tally.add(
            format!("存在空值样本 {} 行", row.stats.nulls),
            row.stats.nulls,
            total_rows.max(total_values),
        );
    }
    row.rule_issues.extend(tally.issues);
    for note in tally.notes {
        push_finding_note(row, note);
    }
    let has_explicit_rules = !row.rules.is_empty();
    row.status = if tally.mismatch {
        "mismatch".to_string()
    } else if !has_values {
        if row.stats.sampled == 0 {
            "no_sample".to_string()
        } else {
            "empty".to_string()
        }
    } else if tally.minor {
        "partial".to_string()
    } else if has_explicit_rules {
        "ok".to_string()
    } else {
        "info".to_string()
    };
    row.issue_key = format!("{}.{}", row.table, row.column);
    row.signature = if row.status == "mismatch" {
        finding_signature(row)
    } else {
        String::new()
    };
    row.resolved = None;
}

fn finding_signature(row: &SemanticCheckRow) -> String {
    let mut hasher = DefaultHasher::new();
    row.table.hash(&mut hasher);
    row.column.hash(&mut hasher);
    row.status.hash(&mut hasher);
    row.unexpected.hash(&mut hasher);
    row.rule_issues.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn status_rank(status: &str) -> u8 {
    match status {
        "mismatch" => 0,
        "partial" => 1,
        "ok" => 2,
        "info" => 3,
        "empty" => 4,
        "error" => 5,
        "no_sample" => 6,
        _ => 7,
    }
}

pub trait SemanticCheckSink: Send + Sync {
    fn progress(&self, phase: &str, current: usize, total: usize, detail: Option<&str>);
    fn canceled(&self) -> bool;
}

fn report_semantic_progress(
    sink: Option<&dyn SemanticCheckSink>,
    phase: &str,
    current: usize,
    total: usize,
    detail: Option<&str>,
) {
    if let Some(sink) = sink {
        sink.progress(phase, current, total, detail);
    }
}

fn semantic_check_canceled(sink: Option<&dyn SemanticCheckSink>) -> bool {
    sink.map(|item| item.canceled()).unwrap_or(false)
}

fn canceled_error() -> DbCanonError {
    DbCanonError::Io("semantic check canceled".to_string())
}
fn offset_windows(sample_rows: usize) -> (usize, Vec<usize>) {
    if sample_rows < SAMPLE_SEGMENTS * 2 {
        return (sample_rows, Vec::new());
    }
    let window = (sample_rows / SAMPLE_SEGMENTS).max(1);
    let mut offsets = Vec::with_capacity(SAMPLE_SEGMENTS - 1);
    let mut offset = sample_rows;
    for _ in 1..SAMPLE_SEGMENTS {
        offsets.push(offset);
        offset = offset.saturating_mul(SAMPLE_OFFSET_STRIDE);
    }
    (window, offsets)
}

fn sample_sql(
    kind: DriverKind,
    table: &str,
    columns: &[String],
    limit: usize,
    offset: Option<usize>,
) -> String {
    let columns = columns.join(", ");
    let table = quote_identifier(kind, table);
    if kind == DriverKind::Mssql {
        return match offset {
            Some(offset) if offset > 0 => format!(
                "SELECT {columns} FROM {table} ORDER BY (SELECT NULL) OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"
            ),
            _ => format!("SELECT TOP {limit} {columns} FROM {table}"),
        };
    }
    match offset {
        Some(offset) if offset > 0 => {
            format!("SELECT {columns} FROM {table} LIMIT {limit} OFFSET {offset}")
        }
        _ => format!("SELECT {columns} FROM {table} LIMIT {limit}"),
    }
}

#[allow(clippy::too_many_arguments)]
async fn collect_sample_rows(
    driver: &dyn Driver,
    sink: Option<&dyn SemanticCheckSink>,
    kind: DriverKind,
    table: &str,
    columns: &[String],
    sample_rows: usize,
    limits: QueryLimits,
    pause_ms: u64,
    primary: QueryResultView,
    queries: &mut usize,
) -> Result<(Vec<Vec<CellValue>>, bool), DbCanonError> {
    if primary.rows.len() < sample_rows {
        return Ok((primary.rows, false));
    }
    let (window, offsets) = offset_windows(sample_rows);
    if offsets.is_empty() {
        return Ok((primary.rows, false));
    }
    let mut rows: Vec<Vec<CellValue>> = primary.rows.iter().take(window).cloned().collect();
    let mut failed = false;
    for offset in offsets {
        if semantic_check_canceled(sink) {
            return Err(canceled_error());
        }
        let sql = sample_sql(kind, table, columns, window, Some(offset));
        *queries += 1;
        let window_limits = QueryLimits {
            max_rows: window as u32,
            ..limits
        };
        let outcome = driver
            .execute_readonly_with(&sql, window_limits, &QueryExecutionContext::new())
            .await;
        if pause_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(pause_ms)).await;
        }
        match outcome {
            Ok(extra) => {
                rows.extend(extra.rows.into_iter().take(window));
            }
            Err(_) => {
                failed = true;
                break;
            }
        }
    }
    if failed {
        return Ok((primary.rows, true));
    }
    if rows.len() < sample_rows {
        let remaining = sample_rows - rows.len();
        rows.extend(primary.rows.iter().skip(window).take(remaining).cloned());
    }
    rows.truncate(sample_rows);
    Ok((rows, false))
}

enum SemanticJob {
    Distinct {
        table: String,
        index: usize,
        column: String,
    },
    Chunk {
        table: String,
        indexes: Vec<usize>,
        columns: Vec<String>,
    },
}

struct SemanticJobOutcome {
    table: String,
    detail: String,
    queries: usize,
    sampled: bool,
    findings: Vec<SemanticFinding>,
}

struct SemanticFinding {
    index: usize,
    result: SemanticFindingResult,
}

enum SemanticFindingResult {
    Observed {
        counts: BTreeMap<String, u64>,
        null_samples: u64,
        empties: u64,
        sampled: u64,
        fallback: bool,
        truncated: bool,
    },
    Failed(String),
}

#[allow(clippy::too_many_arguments)]
async fn execute_semantic_job(
    driver: &dyn Driver,
    sink: Option<&dyn SemanticCheckSink>,
    kind: DriverKind,
    sample_rows: usize,
    limits: QueryLimits,
    tuning: SemanticCheckTuning,
    job: SemanticJob,
) -> Result<SemanticJobOutcome, DbCanonError> {
    if semantic_check_canceled(sink) {
        return Err(canceled_error());
    }
    match job {
        SemanticJob::Distinct {
            table,
            index,
            column,
        } => {
            let column_sql = quote_identifier(kind, &column);
            let table_sql = quote_identifier(kind, &table);
            let sql = format!(
                "SELECT {column_sql} AS value, COUNT(*) AS cnt FROM {table_sql} GROUP BY {column_sql} LIMIT {}",
                FULL_TABLE_DISTINCT_LIMIT + 1
            );
            let full_limits = QueryLimits {
                max_rows: (FULL_TABLE_DISTINCT_LIMIT + 1) as u32,
                timeout_seconds: tuning.timeout_seconds as u32,
                max_result_bytes: 8 * 1024 * 1024,
            };
            let result = driver
                .execute_readonly_with(&sql, full_limits, &QueryExecutionContext::new())
                .await;
            if tuning.pause_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(tuning.pause_ms)).await;
            }
            let detail = format!("{table}.{column}");
            match result {
                Ok(result) => {
                    let truncated = result.rows.len() > FULL_TABLE_DISTINCT_LIMIT;
                    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
                    let mut nulls = 0u64;
                    let mut empties = 0u64;
                    let mut total = 0u64;
                    for row in result.rows.iter().take(FULL_TABLE_DISTINCT_LIMIT) {
                        let Some(value) = row.first() else {
                            continue;
                        };
                        let weight = row.get(1).map(count_cell).unwrap_or(1);
                        if weight == 0 {
                            continue;
                        }
                        total = total.saturating_add(weight);
                        observe_weighted(value, weight, &mut counts, &mut nulls, &mut empties);
                    }
                    Ok(SemanticJobOutcome {
                        table,
                        detail,
                        queries: 1,
                        sampled: true,
                        findings: vec![SemanticFinding {
                            index,
                            result: SemanticFindingResult::Observed {
                                counts,
                                null_samples: nulls,
                                empties,
                                sampled: total,
                                fallback: false,
                                truncated,
                            },
                        }],
                    })
                }
                Err(error) => Ok(SemanticJobOutcome {
                    table,
                    detail,
                    queries: 1,
                    sampled: false,
                    findings: vec![SemanticFinding {
                        index,
                        result: SemanticFindingResult::Failed(format!(
                            "full-table distinct query failed: {error}"
                        )),
                    }],
                }),
            }
        }
        SemanticJob::Chunk {
            table,
            indexes,
            columns,
        } => {
            let sql = sample_sql(kind, &table, &columns, sample_rows, None);
            let outcome = driver
                .execute_readonly_with(&sql, limits, &QueryExecutionContext::new())
                .await;
            if tuning.pause_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(tuning.pause_ms)).await;
            }
            let primary = match outcome {
                Ok(result) => result,
                Err(error) => {
                    let message = format!("sample query failed: {error}");
                    return Ok(SemanticJobOutcome {
                        detail: table.clone(),
                        table,
                        queries: 1,
                        sampled: false,
                        findings: indexes
                            .into_iter()
                            .map(|index| SemanticFinding {
                                index,
                                result: SemanticFindingResult::Failed(message.clone()),
                            })
                            .collect(),
                    });
                }
            };
            let mut local_queries = 1usize;
            let (sampled_rows, sampling_fallback) = collect_sample_rows(
                driver,
                sink,
                kind,
                &table,
                &columns,
                sample_rows,
                limits,
                tuning.pause_ms,
                primary,
                &mut local_queries,
            )
            .await?;
            let mut observed: Vec<BTreeMap<String, u64>> = vec![BTreeMap::new(); indexes.len()];
            let mut nulls: Vec<u64> = vec![0; indexes.len()];
            let mut empties: Vec<u64> = vec![0; indexes.len()];
            for row in &sampled_rows {
                for (position, _index) in indexes.iter().enumerate() {
                    match row.get(position) {
                        Some(value) => observe_cell(
                            value,
                            &mut observed[position],
                            &mut nulls[position],
                            &mut empties[position],
                        ),
                        None => nulls[position] += 1,
                    }
                }
            }
            let sampled = sampled_rows.len() as u64;
            let findings = indexes
                .into_iter()
                .zip(observed)
                .enumerate()
                .map(|(position, (index, counts))| SemanticFinding {
                    index,
                    result: SemanticFindingResult::Observed {
                        counts,
                        null_samples: nulls[position],
                        empties: empties[position],
                        sampled,
                        fallback: sampling_fallback,
                        truncated: false,
                    },
                })
                .collect();
            Ok(SemanticJobOutcome {
                detail: table.clone(),
                table,
                queries: local_queries,
                sampled: true,
                findings,
            })
        }
    }
}

fn apply_semantic_finding(
    rows: &mut [SemanticCheckRow],
    candidates: &[Candidate],
    finding: SemanticFinding,
    full_table: bool,
    sample_rows: usize,
) {
    let Some(row) = rows.get_mut(finding.index) else {
        return;
    };
    match finding.result {
        SemanticFindingResult::Failed(message) => {
            row.status = "error".to_string();
            row.note = Some(message);
        }
        SemanticFindingResult::Observed {
            counts,
            null_samples,
            empties,
            sampled,
            fallback,
            truncated,
        } => {
            let candidate = &candidates[finding.index];
            let (entries, overflow) = top_observed(&counts);
            row.observed = entries;
            row.null_samples = null_samples;
            row.stats = build_stats(
                &candidate.data_type,
                sampled,
                null_samples,
                empties,
                &counts,
            );
            if truncated {
                row.note = Some(format!(
                    "全表去重值超过 {} 个，仅统计前 {} 个不同取值，请结合完整数据确认",
                    FULL_TABLE_DISTINCT_LIMIT, FULL_TABLE_DISTINCT_LIMIT
                ));
            } else if overflow > 0 {
                row.note = Some(if full_table {
                    format!(
                        "全表另有 {} 个取值未在清单展开，请结合完整数据确认",
                        overflow
                    )
                } else {
                    format!(
                        "样本中另有 {} 个取值未在清单展开，请结合完整数据确认",
                        overflow
                    )
                });
            }
            if fallback {
                push_finding_note(
                    row,
                    format!(
                        "偏移补充采样失败，本次退回前 {} 行顺序样本（存在顺序偏置）",
                        sample_rows
                    ),
                );
            }
            classify_row(row, &candidate.claims, &counts);
        }
    }
}

pub async fn sample_semantic_fields(
    driver: &dyn Driver,
    root: &Path,
    fields: &[(String, String)],
    sample_rows: usize,
    tuning: SemanticCheckTuning,
) -> Result<Vec<SemanticCheckRow>, DbCanonError> {
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    let report = run_semantic_check_observed_with_tuning(
        driver,
        root,
        sample_rows,
        200,
        None,
        Some(fields),
        tuning,
        None,
    )
    .await?;
    Ok(report.rows)
}

pub async fn run_semantic_check(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
) -> Result<SemanticCheckReport, DbCanonError> {
    run_semantic_check_with_tables(driver, root, sample_rows, max_tables, None).await
}

pub async fn run_semantic_check_with_tables(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
    tables: Option<&[String]>,
) -> Result<SemanticCheckReport, DbCanonError> {
    run_semantic_check_scoped(driver, root, sample_rows, max_tables, tables, None).await
}

pub async fn run_semantic_check_scoped(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
    tables: Option<&[String]>,
    fields: Option<&[(String, String)]>,
) -> Result<SemanticCheckReport, DbCanonError> {
    run_semantic_check_observed(driver, root, sample_rows, max_tables, tables, fields, None).await
}

pub async fn run_semantic_check_observed(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
    tables: Option<&[String]>,
    fields: Option<&[(String, String)]>,
    sink: Option<&dyn SemanticCheckSink>,
) -> Result<SemanticCheckReport, DbCanonError> {
    run_semantic_check_observed_with_tuning(
        driver,
        root,
        sample_rows,
        max_tables,
        tables,
        fields,
        SemanticCheckTuning::default(),
        sink,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_semantic_check_observed_with_tuning(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
    tables: Option<&[String]>,
    fields: Option<&[(String, String)]>,
    tuning: SemanticCheckTuning,
    sink: Option<&dyn SemanticCheckSink>,
) -> Result<SemanticCheckReport, DbCanonError> {
    let tuning = tuning.normalized();
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let snapshot = paths.load_snapshot()?;
    let full_table = sample_rows == FULL_TABLE_SAMPLE_ROWS;
    let sample_rows = if full_table {
        FULL_TABLE_SAMPLE_ROWS
    } else {
        sample_rows.clamp(1, MAX_SAMPLE_ROWS)
    };
    let max_tables = max_tables.clamp(1, 200);
    let texts = field_texts(&snapshot, &paths);
    let (candidates, total_commented_fields, auto_skipped_fields) =
        collect_candidates(&snapshot, &texts, max_tables, tables, fields);
    let mut by_table: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        by_table
            .entry(candidate.table.clone())
            .or_default()
            .push(index);
    }
    let mut rows: Vec<SemanticCheckRow> = candidates
        .iter()
        .map(|candidate| SemanticCheckRow {
            table: candidate.table.clone(),
            column: candidate.column.clone(),
            data_type: candidate.data_type.clone(),
            comment: candidate.comment.clone(),
            source: candidate.source.clone(),
            declared: candidate.declared.clone(),
            observed: Vec::new(),
            null_samples: 0,
            unexpected: Vec::new(),
            missing: Vec::new(),
            status: "no_sample".to_string(),
            note: None,
            rules: candidate.claims.rules.clone(),
            rule_issues: Vec::new(),
            stats: SemanticFieldStats::default(),
            issue_key: format!("{}.{}", candidate.table, candidate.column),
            signature: String::new(),
            resolved: None,
        })
        .collect();
    let kind = driver.kind();
    let limits = QueryLimits {
        max_rows: sample_rows.max(1) as u32,
        timeout_seconds: tuning.timeout_seconds as u32,
        max_result_bytes: 2 * 1024 * 1024,
    };
    let mut queries = 0usize;
    let total_fields = candidates.len();
    let mut jobs: Vec<SemanticJob> = Vec::new();
    for (table, indexes) in &by_table {
        if full_table {
            for index in indexes {
                jobs.push(SemanticJob::Distinct {
                    table: table.clone(),
                    index: *index,
                    column: candidates[*index].column.clone(),
                });
            }
        } else {
            for chunk in indexes.chunks(tuning.batch_columns) {
                let columns = chunk
                    .iter()
                    .map(|index| quote_identifier(kind, &candidates[*index].column))
                    .collect();
                jobs.push(SemanticJob::Chunk {
                    table: table.clone(),
                    indexes: chunk.to_vec(),
                    columns,
                });
            }
        }
    }
    let mut sampled_table_names: BTreeSet<String> = BTreeSet::new();
    let mut done_fields = 0usize;
    report_semantic_progress(sink, "prepare", 0, by_table.len(), None);
    if semantic_check_canceled(sink) {
        return Err(canceled_error());
    }
    report_semantic_progress(sink, "sample", 0, total_fields, None);
    let mut stream = futures_util::stream::iter(jobs.into_iter().map(|job| async move {
        execute_semantic_job(driver, sink, kind, sample_rows, limits, tuning, job).await
    }))
    .buffer_unordered(tuning.concurrency.max(1));
    while let Some(outcome) = stream.next().await {
        let outcome = outcome?;
        queries += outcome.queries;
        if outcome.sampled {
            sampled_table_names.insert(outcome.table.clone());
        }
        for finding in outcome.findings {
            apply_semantic_finding(&mut rows, &candidates, finding, full_table, sample_rows);
            done_fields += 1;
        }
        report_semantic_progress(
            sink,
            "sample",
            done_fields,
            total_fields,
            Some(&outcome.detail),
        );
        if semantic_check_canceled(sink) {
            return Err(canceled_error());
        }
    }
    let sampled_tables = sampled_table_names.len();
    report_semantic_progress(sink, "render", total_fields, total_fields, None);
    if semantic_check_canceled(sink) {
        return Err(canceled_error());
    }
    rows.sort_by(|left, right| {
        status_rank(&left.status)
            .cmp(&status_rank(&right.status))
            .then_with(|| left.table.cmp(&right.table))
            .then_with(|| left.column.cmp(&right.column))
    });
    let checked_fields = rows.len();
    let mismatch_fields = rows.iter().filter(|row| row.status == "mismatch").count();
    let partial_fields = rows.iter().filter(|row| row.status == "partial").count();
    let resolved_fields = 0usize;
    let ok_fields = rows.iter().filter(|row| row.status == "ok").count();
    let info_fields = rows.iter().filter(|row| row.status == "info").count();
    let unknown_fields =
        checked_fields.saturating_sub(mismatch_fields + partial_fields + ok_fields + info_fields);
    Ok(SemanticCheckReport {
        project_root: root.to_string_lossy().into_owned(),
        generated_at: dbcanon_types::time::now_iso8601(),
        sample_rows,
        full_table,
        concurrency: tuning.concurrency,
        timeout_seconds: tuning.timeout_seconds,
        batch_columns: tuning.batch_columns,
        pause_ms: tuning.pause_ms,
        max_tables,
        queries,
        sampled_tables,
        checked_fields,
        skipped_fields: total_commented_fields
            .saturating_sub(checked_fields)
            .saturating_sub(auto_skipped_fields),
        auto_skipped_fields,
        mismatch_fields,
        partial_fields,
        resolved_fields,
        ok_fields,
        info_fields,
        unknown_fields,
        rows,
    })
}

pub const AUDIT_STATE_VERSION: u32 = 2;
pub const AUDIT_STATE_DIR: &str = "semantic-check";
pub const AUDIT_STATE_FILE: &str = "semantic-audit.json";
pub const RESOLUTION_CONFIRMED: &str = "confirmed";
pub const RESOLUTION_IGNORED: &str = "ignored";

pub fn state_path(root: &Path) -> std::path::PathBuf {
    root.join(AUDIT_STATE_DIR).join(AUDIT_STATE_FILE)
}

fn save_state_file(root: &Path, state: &SemanticAuditState) -> Result<(), DbCanonError> {
    let path = state_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    let text =
        serde_json::to_string_pretty(state).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let temp = path.with_extension(format!("json.tmp.{}.{}", std::process::id(), nanos));
    std::fs::write(&temp, &text).map_err(|error| DbCanonError::Io(error.to_string()))?;
    if let Err(first_err) = std::fs::rename(&temp, &path) {
        if path.exists() {
            let _ = std::fs::remove_file(&path);
            if let Err(second_err) = std::fs::rename(&temp, &path) {
                let _ = std::fs::remove_file(&temp);
                return Err(DbCanonError::Io(second_err.to_string()));
            }
        } else {
            let _ = std::fs::remove_file(&temp);
            return Err(DbCanonError::Io(first_err.to_string()));
        }
    }
    Ok(())
}

fn read_state_file(root: &Path) -> Option<SemanticAuditState> {
    let text = std::fs::read_to_string(state_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

fn semantic_row_key(row: &SemanticCheckRow) -> String {
    if row.issue_key.is_empty() {
        format!("{}.{}", row.table, row.column)
    } else {
        row.issue_key.clone()
    }
}

fn semantic_issue_id(key: &str) -> String {
    let cleaned: String = key
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    format!("issue_semantic_mismatch_{cleaned}")
}

fn semantic_issue_summary(row: &SemanticCheckRow) -> String {
    let mut parts = vec![format!(
        "{}.{} 注释「{}」",
        row.table,
        row.column,
        row.comment.trim()
    )];
    if !row.declared.is_empty() {
        parts.push(format!("声明 {}", mapping_text(&row.declared)));
    }
    if !row.observed.is_empty() {
        parts.push(format!("样本 {}", observed_text(&row.observed)));
    }
    if !row.unexpected.is_empty() {
        parts.push(format!("注释未列出的值 {}", row.unexpected.join("、")));
    }
    if !row.missing.is_empty() {
        parts.push(format!("样本未出现 {}", row.missing.join("、")));
    }
    let findings = row_findings(row);
    if !findings.is_empty() {
        parts.push(findings);
    }
    parts.join("；")
}

fn build_semantic_issue(
    row: &SemanticCheckRow,
    key: &str,
    signature: &str,
    resolution: Option<(String, Option<String>)>,
) -> Issue {
    let mut evidence = vec![
        Evidence {
            kind: dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_MISMATCH.to_string(),
            summary: semantic_issue_summary(row),
            source: Some(key.to_string()),
            score: None,
            data_verified: false,
        },
        Evidence {
            kind: dbcanon_types::semantic::EVIDENCE_KIND_SEMANTIC_SIGNATURE.to_string(),
            summary: signature.to_string(),
            source: None,
            score: None,
            data_verified: false,
        },
    ];
    let mut status = dbcanon_types::AssetStatus::Pending;
    if let Some((action, note)) = resolution {
        if let Some(summary) = dbcanon_types::semantic::resolution_summary(&action, note.as_deref())
        {
            evidence.push(Evidence {
                kind: dbcanon_types::semantic::EVIDENCE_KIND_ISSUE_RESOLUTION.to_string(),
                summary,
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            });
            status = dbcanon_types::AssetStatus::Confirmed;
        }
    }
    Issue {
        id: semantic_issue_id(key),
        kind: dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH.to_string(),
        severity: "medium".to_string(),
        evidence,
        status,
        source: Some("semantic_check".to_string()),
    }
}

fn semantic_issue_index(registry: &RegistryDocument, key: &str) -> Option<usize> {
    registry.issues.iter().position(|issue| {
        issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH
            && dbcanon_types::semantic::issue_field_key(issue).as_deref() == Some(key)
    })
}

fn existing_resolution(issue: &Issue, signature: &str) -> Option<(String, Option<String>)> {
    if dbcanon_types::semantic::issue_signature(issue).as_deref() != Some(signature) {
        return None;
    }
    dbcanon_types::semantic::issue_resolution_pair(issue)
}

fn legacy_resolution_for(
    legacy: &[SemanticResolution],
    key: &str,
    signature: &str,
) -> Option<(String, Option<String>)> {
    legacy
        .iter()
        .find(|item| item.key == key && item.signature == signature)
        .map(|item| (item.action.clone(), item.note.clone()))
}

fn resolutions_from_registry(registry: &RegistryDocument) -> Vec<SemanticResolution> {
    let mut resolutions = Vec::new();
    for issue in &registry.issues {
        if issue.kind != dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH {
            continue;
        }
        let Some(key) = dbcanon_types::semantic::issue_field_key(issue) else {
            continue;
        };
        let Some(signature) = dbcanon_types::semantic::issue_signature(issue) else {
            continue;
        };
        let Some((action, note)) = dbcanon_types::semantic::issue_resolution_pair(issue) else {
            continue;
        };
        let (table, column) = key
            .split_once('.')
            .map(|(table, column)| (table.to_string(), column.to_string()))
            .unwrap_or_else(|| (key.clone(), String::new()));
        resolutions.push(SemanticResolution {
            key,
            table,
            column,
            action,
            note,
            actor: String::new(),
            at: String::new(),
            signature,
        });
    }
    resolutions
}

fn load_registry_or_new(paths: &ProjectPaths) -> Result<RegistryDocument, DbCanonError> {
    if paths.has_registry() {
        paths.load_registry()
    } else {
        Ok(RegistryDocument::new())
    }
}

fn apply_resolutions(report: &mut SemanticCheckReport, resolutions: &[SemanticResolution]) {
    for row in report.rows.iter_mut() {
        row.resolved = None;
        if row.status != "mismatch" || row.signature.is_empty() {
            continue;
        }
        let key = semantic_row_key(row);
        if let Some(hit) = resolutions
            .iter()
            .find(|item| item.key == key && item.signature == row.signature)
        {
            row.resolved = Some(hit.action.clone());
        }
    }
    report.mismatch_fields = report
        .rows
        .iter()
        .filter(|row| row.status == "mismatch")
        .count();
    report.resolved_fields = report
        .rows
        .iter()
        .filter(|row| row.status == "mismatch" && row.resolved.is_some())
        .count();
}

pub fn load_audit_view(root: &Path) -> Option<SemanticAuditView> {
    let mut state = read_state_file(root)?;
    let paths = ProjectPaths::new(root);
    let resolutions = match load_registry_or_new(&paths).ok() {
        Some(mut registry) => {
            let legacy = state.resolutions.clone();
            let mut changed = false;
            for item in &legacy {
                let Some(row) = state.report.rows.iter().find(|row| {
                    row.status == "mismatch"
                        && semantic_row_key(row) == item.key
                        && row.signature == item.signature
                }) else {
                    continue;
                };
                let resolution = Some((item.action.clone(), item.note.clone()));
                match semantic_issue_index(&registry, &item.key) {
                    Some(index) => {
                        if dbcanon_types::semantic::issue_resolution_pair(&registry.issues[index])
                            .is_none()
                        {
                            registry.issues[index] =
                                build_semantic_issue(row, &item.key, &row.signature, resolution);
                            changed = true;
                        }
                    }
                    None => {
                        registry.issues.push(build_semantic_issue(
                            row,
                            &item.key,
                            &row.signature,
                            resolution,
                        ));
                        changed = true;
                    }
                }
            }
            let mut save_ok = true;
            if changed && paths.save_registry_replace(&registry).is_err() {
                save_ok = false;
            }
            let stored = legacy.iter().all(|item| {
                semantic_issue_index(&registry, &item.key).is_some_and(|index| {
                    let issue = &registry.issues[index];
                    dbcanon_types::semantic::issue_signature(issue).as_deref()
                        == Some(item.signature.as_str())
                        && dbcanon_types::semantic::issue_resolution_pair(issue)
                            .is_some_and(|(action, _)| action == item.action)
                })
            });
            if save_ok && stored && !legacy.is_empty() {
                state.version = AUDIT_STATE_VERSION;
                state.resolutions.clear();
                let _ = save_state_file(root, &state);
            }
            let mut resolutions = resolutions_from_registry(&registry);
            if !(save_ok && stored) {
                for item in &legacy {
                    if !resolutions
                        .iter()
                        .any(|hit| hit.key == item.key && hit.signature == item.signature)
                    {
                        resolutions.push(item.clone());
                    }
                }
            }
            resolutions
        }
        None => state.resolutions.clone(),
    };
    apply_resolutions(&mut state.report, &resolutions);
    Some(SemanticAuditView {
        report: state.report,
        changes: state.changes,
    })
}

pub fn record_audit(
    root: &Path,
    report: &mut SemanticCheckReport,
) -> Result<SemanticChanges, DbCanonError> {
    let previous = read_state_file(root);
    let previous_open: Vec<String> = previous
        .as_ref()
        .map(|state| {
            state
                .report
                .rows
                .iter()
                .filter(|row| row.status == "mismatch")
                .map(semantic_row_key)
                .collect()
        })
        .unwrap_or_default();
    let current_keys: Vec<String> = report
        .rows
        .iter()
        .filter(|row| row.status == "mismatch")
        .map(semantic_row_key)
        .collect();
    let changes = SemanticChanges {
        new_keys: current_keys
            .iter()
            .filter(|key| !previous_open.contains(key))
            .cloned()
            .collect(),
        gone_keys: previous_open
            .iter()
            .filter(|key| !current_keys.contains(key))
            .cloned()
            .collect(),
    };
    let paths = ProjectPaths::new(root);
    let mut registry = load_registry_or_new(&paths)?;
    let legacy = previous
        .as_ref()
        .map(|state| state.resolutions.clone())
        .unwrap_or_default();
    let mut changed = false;
    for row in report.rows.iter() {
        let key = semantic_row_key(row);
        if row.status == "mismatch" {
            let existing_index = semantic_issue_index(&registry, &key);
            let resolution = existing_index
                .and_then(|index| existing_resolution(&registry.issues[index], &row.signature))
                .or_else(|| legacy_resolution_for(&legacy, &key, &row.signature));
            let desired = build_semantic_issue(row, &key, &row.signature, resolution);
            match existing_index {
                Some(index) => {
                    if registry.issues[index] != desired {
                        registry.issues[index] = desired;
                        changed = true;
                    }
                }
                None => {
                    registry.issues.push(desired);
                    changed = true;
                }
            }
        } else if let Some(index) = semantic_issue_index(&registry, &key) {
            registry.issues.remove(index);
            changed = true;
        }
    }
    if changed {
        paths.save_registry_replace(&registry)?;
    }
    let resolutions = resolutions_from_registry(&registry);
    apply_resolutions(report, &resolutions);
    let state = SemanticAuditState {
        version: AUDIT_STATE_VERSION,
        generated_at: report.generated_at.clone(),
        report: report.clone(),
        resolutions: Vec::new(),
        changes: changes.clone(),
    };
    save_state_file(root, &state)?;
    Ok(changes)
}

fn require_state(root: &Path) -> Result<SemanticAuditState, DbCanonError> {
    read_state_file(root).ok_or_else(|| {
        DbCanonError::InvalidInput("no semantic audit result in project".to_string())
    })
}

pub fn resolve_finding(
    root: &Path,
    table: &str,
    column: &str,
    action: &str,
    note: Option<&str>,
    actor: &str,
) -> Result<SemanticAuditView, DbCanonError> {
    let normalized = match action.trim() {
        RESOLUTION_CONFIRMED => RESOLUTION_CONFIRMED,
        RESOLUTION_IGNORED => RESOLUTION_IGNORED,
        other => {
            return Err(DbCanonError::InvalidInput(format!(
                "unsupported resolution action: {other}"
            )))
        }
    };
    let _ = actor;
    let mut state = require_state(root)?;
    let key = format!("{}.{}", table.trim(), column.trim());
    let row = state
        .report
        .rows
        .iter()
        .find(|row| row.status == "mismatch" && semantic_row_key(row) == key)
        .cloned()
        .ok_or_else(|| DbCanonError::InvalidInput(format!("no open semantic finding for {key}")))?;
    let note = note
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let resolution = Some((normalized.to_string(), note));
    let paths = ProjectPaths::new(root);
    let mut registry = load_registry_or_new(&paths)?;
    let issue = build_semantic_issue(&row, &key, &row.signature, resolution);
    match semantic_issue_index(&registry, &key) {
        Some(index) => registry.issues[index] = issue,
        None => registry.issues.push(issue),
    }
    paths.save_registry_replace(&registry)?;
    let resolutions = resolutions_from_registry(&registry);
    apply_resolutions(&mut state.report, &resolutions);
    let view = SemanticAuditView {
        report: state.report.clone(),
        changes: state.changes.clone(),
    };
    save_state_file(root, &state)?;
    Ok(view)
}

pub fn reopen_finding(
    root: &Path,
    table: &str,
    column: &str,
) -> Result<SemanticAuditView, DbCanonError> {
    let mut state = require_state(root)?;
    let key = format!("{}.{}", table.trim(), column.trim());
    let row = state
        .report
        .rows
        .iter()
        .find(|row| row.status == "mismatch" && semantic_row_key(row) == key)
        .cloned();
    let paths = ProjectPaths::new(root);
    let mut registry = load_registry_or_new(&paths)?;
    let mut changed = false;
    if let Some(row) = &row {
        let issue = build_semantic_issue(row, &key, &row.signature, None);
        match semantic_issue_index(&registry, &key) {
            Some(index) => {
                if registry.issues[index] != issue {
                    registry.issues[index] = issue;
                    changed = true;
                }
            }
            None => {
                registry.issues.push(issue);
                changed = true;
            }
        }
    } else if let Some(index) = semantic_issue_index(&registry, &key) {
        let issue = &mut registry.issues[index];
        let before = issue.evidence.len();
        issue
            .evidence
            .retain(|entry| entry.kind != dbcanon_types::semantic::EVIDENCE_KIND_ISSUE_RESOLUTION);
        issue.status = dbcanon_types::AssetStatus::Pending;
        changed = issue.evidence.len() != before;
    }
    if changed {
        paths.save_registry_replace(&registry)?;
    }
    let resolutions = resolutions_from_registry(&registry);
    apply_resolutions(&mut state.report, &resolutions);
    let view = SemanticAuditView {
        report: state.report.clone(),
        changes: state.changes.clone(),
    };
    save_state_file(root, &state)?;
    Ok(view)
}

pub fn resolve_findings_batch(
    root: &Path,
    items: &[(String, String)],
    action: &str,
    note: Option<&str>,
    actor: &str,
) -> Result<SemanticAuditView, DbCanonError> {
    let normalized = match action.trim() {
        RESOLUTION_CONFIRMED => RESOLUTION_CONFIRMED,
        RESOLUTION_IGNORED => RESOLUTION_IGNORED,
        other => {
            return Err(DbCanonError::InvalidInput(format!(
                "unsupported resolution action: {other}"
            )))
        }
    };
    if items.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "at least one semantic finding is required".to_string(),
        ));
    }
    let _ = actor;
    let mut state = require_state(root)?;
    let note = note
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let paths = ProjectPaths::new(root);
    let mut registry = load_registry_or_new(&paths)?;
    let mut changed = false;
    for (table, column) in items {
        let key = format!("{}.{}", table.trim(), column.trim());
        let Some(row) = state
            .report
            .rows
            .iter()
            .find(|row| row.status == "mismatch" && semantic_row_key(row) == key)
            .cloned()
        else {
            continue;
        };
        let issue = build_semantic_issue(
            &row,
            &key,
            &row.signature,
            Some((normalized.to_string(), note.clone())),
        );
        match semantic_issue_index(&registry, &key) {
            Some(index) => {
                if registry.issues[index] != issue {
                    registry.issues[index] = issue;
                    changed = true;
                }
            }
            None => {
                registry.issues.push(issue);
                changed = true;
            }
        }
    }
    if changed {
        paths.save_registry_replace(&registry)?;
    }
    let resolutions = resolutions_from_registry(&registry);
    apply_resolutions(&mut state.report, &resolutions);
    let view = SemanticAuditView {
        report: state.report.clone(),
        changes: state.changes.clone(),
    };
    save_state_file(root, &state)?;
    Ok(view)
}

pub fn reopen_findings_batch(
    root: &Path,
    items: &[(String, String)],
) -> Result<SemanticAuditView, DbCanonError> {
    if items.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "at least one semantic finding is required".to_string(),
        ));
    }
    let mut state = require_state(root)?;
    let paths = ProjectPaths::new(root);
    let mut registry = load_registry_or_new(&paths)?;
    let mut changed = false;
    for (table, column) in items {
        let key = format!("{}.{}", table.trim(), column.trim());
        let Some(row) = state
            .report
            .rows
            .iter()
            .find(|row| row.status == "mismatch" && semantic_row_key(row) == key)
            .cloned()
        else {
            continue;
        };
        let issue = build_semantic_issue(&row, &key, &row.signature, None);
        match semantic_issue_index(&registry, &key) {
            Some(index) => {
                if registry.issues[index] != issue {
                    registry.issues[index] = issue;
                    changed = true;
                }
            }
            None => {
                registry.issues.push(issue);
                changed = true;
            }
        }
    }
    if changed {
        paths.save_registry_replace(&registry)?;
    }
    let resolutions = resolutions_from_registry(&registry);
    apply_resolutions(&mut state.report, &resolutions);
    let view = SemanticAuditView {
        report: state.report.clone(),
        changes: state.changes.clone(),
    };
    save_state_file(root, &state)?;
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{
        ColumnMeta, ConnectionStatus, ProfileRequest, Routine, TableMeta, TableProfile,
    };

    #[test]
    fn parses_colon_equals_and_chinese_style_enum_comments() {
        let colon = parse_enum_declaration("状态：0:待支付 1:已支付 2:已取消");
        assert_eq!(
            colon,
            vec![
                EnumDeclaration {
                    value: "0".into(),
                    label: "待支付".into()
                },
                EnumDeclaration {
                    value: "1".into(),
                    label: "已支付".into()
                },
                EnumDeclaration {
                    value: "2".into(),
                    label: "已取消".into()
                },
            ]
        );
        let chinese = parse_enum_declaration("0是草稿 1是发布");
        assert_eq!(
            chinese,
            vec![
                EnumDeclaration {
                    value: "0".into(),
                    label: "草稿".into()
                },
                EnumDeclaration {
                    value: "1".into(),
                    label: "发布".into()
                },
            ]
        );
        let spaced = parse_enum_declaration("1=男; 2=女");
        assert_eq!(spaced.len(), 2);
        assert_eq!(spaced[0].label, "男");
        let compact = parse_enum_declaration("通知状态 0 初始化 1通知成功 2 通知失败");
        assert_eq!(
            compact,
            vec![
                EnumDeclaration {
                    value: "0".into(),
                    label: "初始化".into()
                },
                EnumDeclaration {
                    value: "1".into(),
                    label: "通知成功".into()
                },
                EnumDeclaration {
                    value: "2".into(),
                    label: "通知失败".into()
                },
            ]
        );
        let category = parse_enum_declaration(
            "门店性质（0 预包装 1 现烤 2 现制  3全品类 4 预包装预留现烤 5现烤加裱花）",
        );
        assert_eq!(
            category
                .iter()
                .map(|item| item.value.as_str())
                .collect::<Vec<_>>(),
            vec!["0", "1", "2", "3", "4", "5"]
        );
        assert_eq!(category[3].label, "全品类");
        let quoted = parse_enum_declaration("控制方式(‘01’：赠送积分；‘02’：兑换积分)");
        assert_eq!(
            quoted,
            vec![
                EnumDeclaration {
                    value: "01".into(),
                    label: "赠送积分".into()
                },
                EnumDeclaration {
                    value: "02".into(),
                    label: "兑换积分".into()
                },
            ]
        );
        let plain = parse_enum_declaration("金额，单位元，保留两位小数");
        assert!(plain.is_empty());
    }

    #[test]
    fn classifies_unexpected_and_missing_values() {
        let mut row = SemanticCheckRow {
            table: "orders".into(),
            column: "status".into(),
            data_type: "int".into(),
            comment: "0:待支付 1:已支付".into(),
            source: "schema".into(),
            declared: parse_enum_declaration("0:待支付 1:已支付"),
            observed: vec![
                ObservedValue {
                    value: "0".into(),
                    count: 10,
                },
                ObservedValue {
                    value: "2".into(),
                    count: 2,
                },
            ],
            null_samples: 0,
            unexpected: vec![],
            missing: vec![],
            status: "no_sample".into(),
            note: None,
            rules: vec!["enum".into()],
            rule_issues: vec![],
            stats: SemanticFieldStats::default(),
            issue_key: String::new(),
            signature: String::new(),
            resolved: None,
        };
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        counts.insert("0".into(), 10);
        counts.insert("2".into(), 2);
        row.stats = SemanticFieldStats {
            sampled: 12,
            non_null: 12,
            ..Default::default()
        };
        classify_row(&mut row, &Claims::default(), &counts);
        assert_eq!(row.status, "mismatch");
        assert_eq!(row.unexpected, vec!["2"]);
        assert_eq!(row.missing, vec!["1"]);

        row.observed = vec![ObservedValue {
            value: "0".into(),
            count: 10,
        }];
        row.stats = SemanticFieldStats {
            sampled: 10,
            non_null: 10,
            ..Default::default()
        };
        counts.clear();
        counts.insert("0".into(), 10);
        classify_row(&mut row, &Claims::default(), &counts);
        assert_eq!(row.status, "ok");
        assert_eq!(row.missing, vec!["1"]);
        row.observed.push(ObservedValue {
            value: "1".into(),
            count: 3,
        });
        counts.insert("1".into(), 3);
        classify_row(&mut row, &Claims::default(), &counts);
        assert_eq!(row.status, "ok");
    }

    #[test]
    fn renders_markdown_and_csv_with_blank_confirmation_column() {
        let report = SemanticCheckReport {
            project_root: "E:/demo".into(),
            generated_at: "2026-12-15T10:00:00Z".into(),
            sample_rows: 200,
            full_table: false,
            concurrency: 1,
            timeout_seconds: 30,
            batch_columns: 60,
            pause_ms: 0,
            max_tables: 30,
            queries: 1,
            sampled_tables: 1,
            checked_fields: 1,
            skipped_fields: 0,
            auto_skipped_fields: 0,
            mismatch_fields: 1,
            partial_fields: 0,
            resolved_fields: 0,
            ok_fields: 0,
            info_fields: 0,
            unknown_fields: 0,
            rows: vec![SemanticCheckRow {
                table: "orders".into(),
                column: "status".into(),
                data_type: "int".into(),
                comment: "0:待支付 1:已支付".into(),
                source: "schema".into(),
                declared: parse_enum_declaration("0:待支付 1:已支付"),
                observed: vec![ObservedValue {
                    value: "3".into(),
                    count: 5,
                }],
                null_samples: 1,
                unexpected: vec!["3".into()],
                missing: vec!["0".into(), "1".into()],
                status: "mismatch".into(),
                note: None,
                rules: vec!["enum".into()],
                rule_issues: vec![],
                stats: SemanticFieldStats::default(),
                issue_key: "orders.status".into(),
                signature: "sig".into(),
                resolved: None,
            }],
        };
        let markdown = render_checklist_markdown(&report);
        assert!(markdown.contains("字段语义 AI 核对清单"));
        assert!(markdown.contains("`orders.status`"));
        assert!(markdown.contains("确认后的口径 / 备注"));
        assert!(markdown.contains("| 字段注释 |"));
        assert!(!markdown.contains("AI 草稿"));
        let prompt = render_ai_prompt(&report);
        assert!(prompt.contains("需查库确认"));
        assert!(prompt.contains("[重点] orders.status"));
        let csv = render_checklist_csv(&report);
        assert!(csv.contains("\"确认后的口径/备注\""));
        assert!(csv.contains("\"orders\""));
        assert!(!csv.contains("注释来源"));
        assert!(!csv.contains("AI 草稿"));
    }

    struct FakeDriver {
        rows: Vec<Vec<CellValue>>,
    }

    #[async_trait::async_trait]
    impl Driver for FakeDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }
        fn try_from_config(
            _config: &dbcanon_types::ConnectionTarget,
        ) -> Result<Self, DbCanonError> {
            Err(DbCanonError::NotImplemented("fake".into()))
        }
        fn info(&self) -> dbcanon_driver::DriverInfo {
            dbcanon_driver::DriverInfo {
                kind: DriverKind::Sqlite,
                name: "fake".into(),
                description: "fake".into(),
                default_port: None,
            }
        }
        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: String::new(),
            })
        }
        async fn catalog(&self) -> Result<dbcanon_types::Catalog, DbCanonError> {
            Ok(dbcanon_types::Catalog::default())
        }
        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }
        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            Ok(TableProfile::default())
        }
        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<dbcanon_types::QueryResult, DbCanonError> {
            Err(DbCanonError::NotImplemented("fake".into()))
        }
        async fn execute_readonly_with(
            &self,
            _sql: &str,
            _limits: QueryLimits,
            _context: &QueryExecutionContext,
        ) -> Result<dbcanon_types::QueryResultView, DbCanonError> {
            Ok(dbcanon_types::QueryResultView {
                columns: Vec::new(),
                rows: self.rows.clone(),
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn audits_snapshot_with_one_query_per_table() {
        let dir = std::env::temp_dir().join(format!("dbcanon-semantic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let column = ColumnMeta {
            name: "status".into(),
            data_type: "int".into(),
            nullable: true,
            comment: Some("0:待支付 1:已支付".into()),
            primary_key: false,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![column],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let mut sample_rows: Vec<Vec<CellValue>> =
            vec![vec![CellValue::Number { value: "0".into() }]; 8];
        sample_rows.extend(vec![vec![CellValue::Number { value: "7".into() }]; 3]);
        sample_rows.push(vec![CellValue::Null]);
        let driver = FakeDriver { rows: sample_rows };
        let report = run_semantic_check(&driver, &dir, 500, 30).await.unwrap();
        assert_eq!(report.checked_fields, 1);
        assert_eq!(report.queries, 1);
        assert_eq!(report.mismatch_fields, 1);
        let row = &report.rows[0];
        assert_eq!(row.status, "mismatch");
        assert_eq!(row.unexpected, vec!["7"]);
        assert_eq!(row.null_samples, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn scopes_semantic_check_to_selected_tables() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let table = |name: &str| TableMeta {
            name: name.into(),
            kind: "table".into(),
            comment: None,
            columns: vec![ColumnMeta {
                name: "status".into(),
                data_type: "int".into(),
                nullable: true,
                comment: Some("0:待支付 1:已支付".into()),
                primary_key: false,
                unique: false,
                comment_source: None,
            }],
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![table("orders"), table("users")],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let driver = FakeDriver {
            rows: vec![vec![CellValue::Number { value: "2".into() }]],
        };
        let all = run_semantic_check(&driver, &dir, 200, 30).await.unwrap();
        assert_eq!(all.checked_fields, 2);
        assert_eq!(all.queries, 2);
        let scoped =
            run_semantic_check_with_tables(&driver, &dir, 200, 30, Some(&["users".to_string()]))
                .await
                .unwrap();
        assert_eq!(scoped.checked_fields, 1);
        assert_eq!(scoped.queries, 1);
        assert_eq!(scoped.rows[0].table, "users");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn audits_real_sqlite_values_with_a_single_lightweight_query() {
        let (database, _guard) = dbcanon_driver_sqlite::build_test_database(
            "semantic-check",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, status INTEGER);",
            "INSERT INTO orders (id, status) VALUES (1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 2), (10, 2), (11, 2), (12, NULL);",
        );
        let driver = dbcanon_driver_sqlite::SqliteDriver::new(dbcanon_types::ConnectionConfig {
            name: "semantic".into(),
            db_type: DriverKind::Sqlite,
            database: Some(database.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        })
        .unwrap();
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-sqlite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            data_type: "INTEGER".into(),
                            nullable: false,
                            comment: Some("主键".into()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "status".into(),
                            data_type: "INTEGER".into(),
                            nullable: true,
                            comment: Some("状态：0:待支付 1:已支付".into()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let report = run_semantic_check(&driver, &dir, 100, 10).await.unwrap();
        assert_eq!(report.checked_fields, 1);
        assert_eq!(report.auto_skipped_fields, 1);
        assert_eq!(report.skipped_fields, 0);
        assert_eq!(report.queries, 1);
        assert_eq!(report.mismatch_fields, 1);
        assert_eq!(report.ok_fields, 0);
        let row = &report.rows[0];
        assert_eq!(row.table, "orders");
        assert_eq!(row.column, "status");
        assert_eq!(row.observed.len(), 2);
        assert_eq!(row.unexpected, vec!["2"]);
        assert_eq!(row.missing, vec!["1"]);
        assert_eq!(row.null_samples, 1);
        assert_eq!(row.stats.sampled, 12);
        assert_eq!(row.stats.non_null, 11);
        assert_eq!(row.stats.nulls, 1);
        assert!(report.rows.iter().all(|item| item.column != "id"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn checks_all_commented_fields_with_rule_claims_and_stats() {
        let dir = std::env::temp_dir().join(format!("dbcanon-semantic-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let column = |name: &str, data_type: &str, comment: &str, primary_key: bool| ColumnMeta {
            name: name.into(),
            data_type: data_type.into(),
            nullable: true,
            comment: Some(comment.into()),
            primary_key,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![
                        column("id", "bigint", "主键", true),
                        column("status", "int", "0:待支付 1:已支付", false),
                        column("is_active", "int", "是否有效", false),
                        column("mobile", "varchar", "手机号", false),
                        column("name", "varchar", "店铺名称", false),
                        column("code", "varchar", "渠道编码（2~6个字）", false),
                        column("ratio", "decimal", "完成率（%）", false),
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let text = |value: &str| CellValue::Text {
            value: value.into(),
        };
        let mut rows: Vec<Vec<CellValue>> = Vec::new();
        for index in 0..12 {
            let good = index < 9;
            rows.push(vec![
                CellValue::Number {
                    value: (index + 1).to_string(),
                },
                CellValue::Number {
                    value: if index < 6 { "0".into() } else { "2".into() },
                },
                CellValue::Number {
                    value: if index % 2 == 0 {
                        "1".into()
                    } else {
                        "0".into()
                    },
                },
                text(if good { "13800138000" } else { "123" }),
                text(if index % 2 == 0 { "店铺A" } else { "店铺B" }),
                text(if good { "AB" } else { "ABCDEFG" }),
                text(if good { "50" } else { "120" }),
            ]);
        }
        let driver = FakeDriver { rows };
        let fields: Vec<(String, String)> = [
            "id",
            "status",
            "is_active",
            "mobile",
            "name",
            "code",
            "ratio",
        ]
        .iter()
        .map(|name| ("orders".to_string(), name.to_string()))
        .collect();
        let report =
            run_semantic_check_scoped(&driver, &dir, 200, 30, None, Some(fields.as_slice()))
                .await
                .unwrap();
        assert_eq!(report.checked_fields, 7);
        assert_eq!(report.queries, 1);
        assert_eq!(report.mismatch_fields, 4);
        assert_eq!(report.ok_fields, 2);
        assert_eq!(report.info_fields, 1);
        let find = |name: &str| report.rows.iter().find(|row| row.column == name).unwrap();
        let id = find("id");
        assert_eq!(id.status, "ok");
        assert_eq!(id.stats.sampled, 12);
        assert_eq!(id.stats.distinct, 12);
        let status = find("status");
        assert_eq!(status.status, "mismatch");
        assert_eq!(status.unexpected, vec!["2"]);
        assert_eq!(status.missing, vec!["1"]);
        let active = find("is_active");
        assert_eq!(active.status, "ok");
        assert!(active.rules.contains(&"boolean".to_string()));
        let mobile = find("mobile");
        assert_eq!(mobile.status, "mismatch");
        assert!(mobile.rule_issues[0].contains("手机号格式不符"));
        let name = find("name");
        assert_eq!(name.status, "info");
        assert!(name.rules.is_empty());
        assert_eq!(name.stats.min_length, Some(3));
        assert_eq!(name.stats.max_length, Some(3));
        let code = find("code");
        assert_eq!(code.status, "mismatch");
        assert!(code.rule_issues[0].contains("长度不符"));
        let ratio = find("ratio");
        assert_eq!(ratio.status, "mismatch");
        assert!(ratio.rule_issues[0].contains("百分比超出"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn field_filter_and_preview_list_narrow_the_check_scope() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-fields-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let column = |name: &str, data_type: &str, comment: Option<&str>| ColumnMeta {
            name: name.into(),
            data_type: data_type.into(),
            nullable: true,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![
                    TableMeta {
                        name: "orders".into(),
                        kind: "table".into(),
                        comment: None,
                        columns: vec![
                            column("status", "int", Some("0:待支付 1:已支付")),
                            column("channel", "varchar", Some("线上/线下")),
                            column("note", "varchar", None),
                        ],
                    },
                    TableMeta {
                        name: "users".into(),
                        kind: "table".into(),
                        comment: None,
                        columns: vec![column("mobile", "varchar", Some("手机号"))],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let previews = list_semantic_fields(&dir, None).unwrap();
        assert_eq!(previews.len(), 3);
        let status = previews
            .iter()
            .find(|item| item.column == "status")
            .unwrap();
        assert_eq!(status.rules, vec!["enum".to_string()]);
        let orders_only = list_semantic_fields(&dir, Some(&["orders".to_string()])).unwrap();
        assert_eq!(orders_only.len(), 2);
        assert!(orders_only.iter().all(|item| item.table == "orders"));

        let texts = field_texts(&snapshot, &paths);
        let (all, total, auto_skipped) = collect_candidates(&snapshot, &texts, 30, None, None);
        assert_eq!(all.len(), 3);
        assert_eq!(total, 3);
        assert_eq!(auto_skipped, 0);
        let (scoped, scoped_total, _) = collect_candidates(
            &snapshot,
            &texts,
            30,
            Some(&["orders".to_string()]),
            Some(&[("orders".to_string(), "status".to_string())]),
        );
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped_total, 1);
        assert_eq!(scoped[0].column, "status");
        assert_eq!(scoped[0].declared.len(), 2);
        let (unfiltered_fields, _, _) = collect_candidates(
            &snapshot,
            &texts,
            30,
            Some(&["orders".to_string()]),
            Some(&[]),
        );
        assert_eq!(unfiltered_fields.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct RecordingSink {
        canceled: std::sync::atomic::AtomicBool,
        phases: std::sync::Mutex<Vec<String>>,
    }

    impl SemanticCheckSink for RecordingSink {
        fn progress(&self, phase: &str, _current: usize, _total: usize, _detail: Option<&str>) {
            if let Ok(mut phases) = self.phases.lock() {
                phases.push(phase.to_string());
            }
        }

        fn canceled(&self) -> bool {
            self.canceled.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    #[tokio::test]
    async fn semantic_check_reports_progress_and_stops_when_canceled() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "status".into(),
                        data_type: "int".into(),
                        nullable: true,
                        comment: Some("0:待支付 1:已支付".into()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let sink = RecordingSink {
            canceled: std::sync::atomic::AtomicBool::new(true),
            phases: std::sync::Mutex::new(Vec::new()),
        };
        let driver = FakeDriver { rows: Vec::new() };
        let error = run_semantic_check_observed(&driver, &dir, 100, 10, None, None, Some(&sink))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("canceled"));
        assert_eq!(sink.phases.lock().unwrap().as_slice(), ["prepare"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_keyword_ranges_and_extended_length_claims() {
        let range = claims_for("取值范围 0~100", 0, false, false);
        assert_eq!(range.range, Some((0.0, 100.0)));
        assert!(range.rules.iter().any(|rule| rule == "range"));
        assert!(parse_numeric_range("长度范围1~20个字").is_none());
        let length = claims_for("长度 2~10", 0, false, false);
        assert_eq!(length.length, Some((2, 10)));
        let mut row = audit_row("orders", "score", "no_sample", "");
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        counts.insert("50".into(), 5);
        counts.insert("150".into(), 5);
        row.stats = SemanticFieldStats {
            sampled: 10,
            non_null: 10,
            ..Default::default()
        };
        let claims = Claims {
            range: Some((0.0, 100.0)),
            ..Claims::default()
        };
        classify_row(&mut row, &claims, &counts);
        assert_eq!(row.status, "mismatch");
        assert!(row.rule_issues[0].contains("超出范围"));
    }

    #[test]
    fn keyword_rules_ignore_negated_and_descriptive_comments() {
        for comment in ["手机品牌", "手机型号", "手机厂商", "手机名称"] {
            let claims = claims_for(comment, 0, false, false);
            assert!(!claims.rules.contains(&"phone".to_string()), "{comment}");
        }
        for comment in ["手机号码", "联系电话", "移动电话"] {
            let claims = claims_for(comment, 0, false, false);
            assert!(claims.rules.contains(&"phone".to_string()), "{comment}");
        }
        assert!(!claims_for("非唯一", 0, false, false).unique);
        assert!(!claims_for("不唯一", 0, false, false).unique);
        assert!(!claims_for("非主键", 0, false, false).unique);
        assert!(claims_for("唯一", 0, false, false).unique);
        assert!(claims_for("主键", 0, false, false).unique);
        assert!(!claims_for("记录该用户是否已实名", 0, false, false).boolean);
        assert!(claims_for("是否有效", 0, false, false).boolean);
        assert!(!claims_for("百分比说明", 0, false, false).percent);
        assert!(claims_for("完成率（%）", 0, false, false).percent);
        assert!(!claims_for("邮箱验证码", 0, false, false)
            .rules
            .contains(&"email".to_string()));
        assert!(claims_for("邮箱", 0, false, false)
            .rules
            .contains(&"email".to_string()));
        assert!(!claims_for("身份证地址", 0, false, false)
            .rules
            .contains(&"id_card".to_string()));
        assert!(claims_for("取第 2~6 位", 0, false, false).length.is_none());
        assert!(claims_for("范围说明 0~100", 0, false, false)
            .range
            .is_none());
        assert!(!claims_for("允许为空", 0, false, false).non_null);
    }

    #[test]
    fn single_outlier_in_large_sample_is_demoted_to_minor_note() {
        let claims = claims_for("手机号", 0, false, false);
        let mut row = audit_row("orders", "mobile", "no_sample", "");
        row.rules = claims.rules.clone();
        row.stats = SemanticFieldStats {
            sampled: 200,
            non_null: 200,
            ..Default::default()
        };
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        counts.insert("13800138000".into(), 199);
        counts.insert("bad".into(), 1);
        classify_row(&mut row, &claims, &counts);
        assert_eq!(row.status, "partial");
        assert!(row.rule_issues.is_empty());
        let note = row.note.unwrap();
        assert!(note.contains("个别样本异常"));
        assert!(note.contains("1/200"));

        let mut many = audit_row("orders", "mobile", "no_sample", "");
        many.rules = claims.rules.clone();
        many.stats = SemanticFieldStats {
            sampled: 200,
            non_null: 200,
            ..Default::default()
        };
        let mut many_counts: BTreeMap<String, u64> = BTreeMap::new();
        many_counts.insert("13800138000".into(), 150);
        many_counts.insert("bad".into(), 50);
        classify_row(&mut many, &claims, &many_counts);
        assert_eq!(many.status, "mismatch");
        assert!(many.rule_issues[0].contains("手机号格式不符"));
    }

    #[test]
    fn small_samples_never_report_mismatch() {
        let claims = claims_for("手机号", 0, false, false);
        let mut row = audit_row("orders", "mobile", "no_sample", "");
        row.rules = claims.rules.clone();
        row.stats = SemanticFieldStats {
            sampled: 3,
            non_null: 3,
            ..Default::default()
        };
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        counts.insert("bad".into(), 3);
        classify_row(&mut row, &claims, &counts);
        assert_eq!(row.status, "partial");
        assert!(row.rule_issues.is_empty());
        assert!(row.note.unwrap().contains("少于 10 行"));
    }

    #[test]
    fn sample_sql_shapes_and_readonly_guard_for_all_dialects() {
        assert_eq!(offset_windows(200), (50, vec![200, 800, 3200]));
        assert_eq!(offset_windows(4), (4, Vec::new()));
        for kind in [
            DriverKind::Sqlite,
            DriverKind::Mysql,
            DriverKind::Doris,
            DriverKind::Postgres,
        ] {
            let columns = vec![quote_identifier(kind, "status")];
            let primary = sample_sql(kind, "orders", &columns, 200, None);
            assert!(primary.ends_with("LIMIT 200"), "{primary}");
            let offset_sql = sample_sql(kind, "orders", &columns, 50, Some(200));
            assert!(offset_sql.ends_with("LIMIT 50 OFFSET 200"), "{offset_sql}");
            let dialect = dbcanon_sql::dialect::SqlDialect::for_driver(kind);
            assert!(
                dbcanon_sql::check_readonly_sql(&offset_sql, dialect).is_ok(),
                "{kind:?}: {offset_sql}"
            );
        }
    }

    struct RecordingDriver {
        sqls: std::sync::Mutex<Vec<String>>,
        small: bool,
    }

    #[async_trait::async_trait]
    impl Driver for RecordingDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }
        fn try_from_config(
            _config: &dbcanon_types::ConnectionTarget,
        ) -> Result<Self, DbCanonError> {
            Err(DbCanonError::NotImplemented("recording".into()))
        }
        fn info(&self) -> dbcanon_driver::DriverInfo {
            dbcanon_driver::DriverInfo {
                kind: DriverKind::Sqlite,
                name: "recording".into(),
                description: "recording".into(),
                default_port: None,
            }
        }
        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: String::new(),
            })
        }
        async fn catalog(&self) -> Result<dbcanon_types::Catalog, DbCanonError> {
            Ok(dbcanon_types::Catalog::default())
        }
        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }
        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            Ok(TableProfile::default())
        }
        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<dbcanon_types::QueryResult, DbCanonError> {
            Err(DbCanonError::NotImplemented("recording".into()))
        }
        async fn execute_readonly_with(
            &self,
            sql: &str,
            _limits: QueryLimits,
            _context: &QueryExecutionContext,
        ) -> Result<dbcanon_types::QueryResultView, DbCanonError> {
            self.sqls.lock().unwrap().push(sql.to_string());
            if self.small {
                let rows = vec![vec![CellValue::Number { value: "0".into() }]; 5];
                return Ok(dbcanon_types::QueryResultView {
                    columns: Vec::new(),
                    rows,
                    ..Default::default()
                });
            }
            let value = if sql.contains("OFFSET 800") { "9" } else { "0" };
            let count = if sql.contains("OFFSET 3200") {
                0
            } else if sql.contains("OFFSET") {
                50
            } else {
                200
            };
            let rows = vec![
                vec![CellValue::Number {
                    value: value.into()
                }];
                count
            ];
            Ok(dbcanon_types::QueryResultView {
                columns: Vec::new(),
                rows,
                ..Default::default()
            })
        }
    }

    fn write_orders_snapshot(dir: &Path) {
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "status".into(),
                        data_type: "int".into(),
                        nullable: true,
                        comment: Some("0:待支付 1:已支付".into()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn samples_spread_offset_windows_for_large_tables() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-offset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_orders_snapshot(&dir);
        let driver = RecordingDriver {
            sqls: std::sync::Mutex::new(Vec::new()),
            small: false,
        };
        let report = run_semantic_check(&driver, &dir, 200, 30).await.unwrap();
        let sqls = driver.sqls.lock().unwrap().clone();
        assert_eq!(sqls.len(), 4);
        assert!(sqls[0].ends_with("LIMIT 200"));
        assert!(!sqls[0].contains("OFFSET"));
        assert!(sqls[1].ends_with("LIMIT 50 OFFSET 200"));
        assert!(sqls[2].ends_with("LIMIT 50 OFFSET 800"));
        assert!(sqls[3].ends_with("LIMIT 50 OFFSET 3200"));
        assert_eq!(report.queries, 4);
        let row = &report.rows[0];
        assert_eq!(row.stats.sampled, 200);
        assert_eq!(row.status, "mismatch");
        assert!(row.unexpected.contains(&"9".to_string()));
        assert!(row
            .observed
            .iter()
            .any(|item| item.value == "9" && item.count == 50));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn small_tables_are_sampled_without_offset_queries() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-small-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_orders_snapshot(&dir);
        let driver = RecordingDriver {
            sqls: std::sync::Mutex::new(Vec::new()),
            small: true,
        };
        let report = run_semantic_check(&driver, &dir, 200, 30).await.unwrap();
        let sqls = driver.sqls.lock().unwrap().clone();
        assert_eq!(sqls.len(), 1);
        assert!(!sqls[0].contains("OFFSET"));
        assert_eq!(report.queries, 1);
        let row = &report.rows[0];
        assert_eq!(row.stats.sampled, 5);
        assert_eq!(row.status, "ok");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn audit_row(table: &str, column: &str, status: &str, signature: &str) -> SemanticCheckRow {
        SemanticCheckRow {
            table: table.into(),
            column: column.into(),
            data_type: "int".into(),
            comment: "0:待支付 1:已支付".into(),
            source: "schema".into(),
            declared: Vec::new(),
            observed: Vec::new(),
            null_samples: 0,
            unexpected: Vec::new(),
            missing: Vec::new(),
            status: status.into(),
            note: None,
            rules: Vec::new(),
            rule_issues: Vec::new(),
            stats: SemanticFieldStats::default(),
            issue_key: format!("{table}.{column}"),
            signature: signature.into(),
            resolved: None,
        }
    }

    fn audit_report(rows: Vec<SemanticCheckRow>) -> SemanticCheckReport {
        let mismatch_fields = rows.iter().filter(|row| row.status == "mismatch").count();
        let partial_fields = rows.iter().filter(|row| row.status == "partial").count();
        let checked_fields = rows.len();
        SemanticCheckReport {
            project_root: String::new(),
            generated_at: "2026-12-16T00:00:00Z".into(),
            sample_rows: 200,
            full_table: false,
            concurrency: 1,
            timeout_seconds: 30,
            batch_columns: 60,
            pause_ms: 0,
            max_tables: 30,
            queries: 1,
            sampled_tables: 1,
            checked_fields,
            skipped_fields: 0,
            auto_skipped_fields: 0,
            mismatch_fields,
            partial_fields,
            resolved_fields: 0,
            ok_fields: checked_fields - mismatch_fields - partial_fields,
            info_fields: 0,
            unknown_fields: 0,
            rows,
        }
    }

    #[test]
    fn audit_state_persists_resolutions_and_tracks_changes() {
        let root =
            std::env::temp_dir().join(format!("dbcanon-semantic-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut first = audit_report(vec![
            audit_row("orders", "status", "mismatch", "sig-a"),
            audit_row("orders", "channel", "mismatch", "sig-x"),
        ]);
        let changes = record_audit(&root, &mut first).unwrap();
        assert_eq!(changes.new_keys, vec!["orders.status", "orders.channel"]);
        assert!(changes.gone_keys.is_empty());

        let view = resolve_finding(
            &root,
            "orders",
            "status",
            "ignored",
            Some("人工确认"),
            "tester",
        )
        .unwrap();
        assert_eq!(view.report.rows[0].resolved.as_deref(), Some("ignored"));
        assert_eq!(view.report.open_mismatch_count(), 1);
        let restored = load_audit_view(&root).unwrap();
        assert_eq!(restored.report.rows[0].resolved.as_deref(), Some("ignored"));

        let mut second = audit_report(vec![
            audit_row("orders", "status", "mismatch", "sig-a"),
            audit_row("orders", "pay", "mismatch", "sig-b"),
        ]);
        let changes = record_audit(&root, &mut second).unwrap();
        assert_eq!(changes.new_keys, vec!["orders.pay"]);
        assert_eq!(changes.gone_keys, vec!["orders.channel"]);
        assert_eq!(second.rows[0].resolved.as_deref(), Some("ignored"));
        assert_eq!(second.rows[1].resolved, None);

        let mut third = audit_report(vec![audit_row("orders", "status", "mismatch", "sig-c")]);
        record_audit(&root, &mut third).unwrap();
        assert_eq!(third.rows[0].resolved, None);
        let reopened = reopen_finding(&root, "orders", "status");
        assert!(reopened.is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn semantic_resolution_is_stored_in_registry_and_survives_reload_and_reopen() {
        let root =
            std::env::temp_dir().join(format!("dbcanon-semantic-registry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paths = ProjectPaths::new(&root);
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        let mut report = audit_report(vec![audit_row("orders", "status", "mismatch", "sig-a")]);
        record_audit(&root, &mut report).unwrap();
        let registry = paths.load_registry().unwrap();
        let issue = registry
            .issues
            .iter()
            .find(|issue| issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH)
            .unwrap();
        assert_eq!(issue.status, dbcanon_types::AssetStatus::Pending);
        assert_eq!(
            dbcanon_types::semantic::issue_field_key(issue).as_deref(),
            Some("orders.status")
        );
        assert!(dbcanon_types::semantic::issue_resolution_pair(issue).is_none());

        let view = resolve_finding(
            &root,
            "orders",
            "status",
            "confirmed",
            Some("核对过"),
            "tester",
        )
        .unwrap();
        assert_eq!(view.report.rows[0].resolved.as_deref(), Some("confirmed"));
        let registry = paths.load_registry().unwrap();
        let issue = registry
            .issues
            .iter()
            .find(|issue| issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH)
            .unwrap();
        assert_eq!(issue.status, dbcanon_types::AssetStatus::Confirmed);
        let (action, note) = dbcanon_types::semantic::issue_resolution_pair(issue).unwrap();
        assert_eq!(action, "confirmed");
        assert_eq!(note.as_deref(), Some("核对过"));
        let state_text = std::fs::read_to_string(state_path(&root)).unwrap();
        assert!(!state_text.contains("\"resolutions\""));

        let reloaded = load_audit_view(&root).unwrap();
        assert_eq!(
            reloaded.report.rows[0].resolved.as_deref(),
            Some("confirmed")
        );
        let reopened = reopen_finding(&root, "orders", "status").unwrap();
        assert_eq!(reopened.report.rows[0].resolved, None);
        let registry = paths.load_registry().unwrap();
        let issue = registry
            .issues
            .iter()
            .find(|issue| issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH)
            .unwrap();
        assert_eq!(issue.status, dbcanon_types::AssetStatus::Pending);
        assert!(dbcanon_types::semantic::issue_resolution_pair(issue).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn semantic_resolution_invalidates_when_signature_changes() {
        let root =
            std::env::temp_dir().join(format!("dbcanon-semantic-sig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paths = ProjectPaths::new(&root);
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        let mut first = audit_report(vec![audit_row("orders", "status", "mismatch", "sig-a")]);
        record_audit(&root, &mut first).unwrap();
        resolve_finding(&root, "orders", "status", "ignored", None, "tester").unwrap();
        let mut second = audit_report(vec![audit_row("orders", "status", "mismatch", "sig-b")]);
        record_audit(&root, &mut second).unwrap();
        assert_eq!(second.rows[0].resolved, None);
        let registry = paths.load_registry().unwrap();
        let issue = registry
            .issues
            .iter()
            .find(|issue| issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH)
            .unwrap();
        assert_eq!(issue.status, dbcanon_types::AssetStatus::Pending);
        assert_eq!(
            dbcanon_types::semantic::issue_signature(issue).as_deref(),
            Some("sig-b")
        );
        assert!(dbcanon_types::semantic::issue_resolution_pair(issue).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_audit_resolutions_migrate_into_registry_once() {
        let root =
            std::env::temp_dir().join(format!("dbcanon-semantic-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paths = ProjectPaths::new(&root);
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        let report = audit_report(vec![audit_row("orders", "status", "mismatch", "sig-a")]);
        let legacy = serde_json::json!({
            "version": 1,
            "generated_at": "2026-12-15T00:00:00Z",
            "report": report,
            "resolutions": [{
                "key": "orders.status",
                "table": "orders",
                "column": "status",
                "action": "confirmed",
                "note": "旧备注",
                "actor": "legacy",
                "at": "2026-12-15T00:00:00Z",
                "signature": "sig-a"
            }],
            "changes": {"new_keys": ["orders.status"], "gone_keys": []}
        });
        let path = state_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();
        let view = load_audit_view(&root).unwrap();
        assert_eq!(view.report.rows[0].resolved.as_deref(), Some("confirmed"));
        let registry = paths.load_registry().unwrap();
        let issue = registry
            .issues
            .iter()
            .find(|issue| issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH)
            .unwrap();
        assert_eq!(issue.status, dbcanon_types::AssetStatus::Confirmed);
        let (action, note) = dbcanon_types::semantic::issue_resolution_pair(issue).unwrap();
        assert_eq!(action, "confirmed");
        assert_eq!(note.as_deref(), Some("旧备注"));
        let state_text = std::fs::read_to_string(state_path(&root)).unwrap();
        assert!(!state_text.contains("\"resolutions\""));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn write_single_table_snapshot(
        dir: &std::path::Path,
        table: &str,
        column: &str,
        data_type: &str,
        comment: &str,
    ) {
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: table.into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: column.into(),
                        data_type: data_type.into(),
                        nullable: true,
                        comment: Some(comment.into()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn semantic_tuning_is_clamped_and_reported() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-tuning-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_single_table_snapshot(&dir, "orders", "status", "int", "0:待支付 1:已支付");
        let rows = vec![
            vec![CellValue::Number { value: "0".into() }],
            vec![CellValue::Number { value: "0".into() }],
            vec![CellValue::Number { value: "1".into() }],
        ];
        let driver = FakeDriver { rows };
        let tuning = SemanticCheckTuning {
            concurrency: 99,
            timeout_seconds: 999,
            batch_columns: 999,
            pause_ms: 99999,
        };
        let report = run_semantic_check_observed_with_tuning(
            &driver, &dir, 100, 30, None, None, tuning, None,
        )
        .await
        .unwrap();
        assert_eq!(report.concurrency, 4);
        assert_eq!(report.timeout_seconds, 120);
        assert_eq!(report.batch_columns, 60);
        assert_eq!(report.pause_ms, 2000);
        assert!(!report.full_table);
        assert_eq!(report.checked_fields, 1);
        assert_eq!(report.queries, 1);
        assert_eq!(report.rows[0].observed.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn full_table_mode_counts_all_distinct_values() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-full-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_single_table_snapshot(&dir, "orders", "status", "int", "0:待支付 1:已支付");
        let rows = vec![
            vec![
                CellValue::Number { value: "0".into() },
                CellValue::Number { value: "70".into() },
            ],
            vec![
                CellValue::Number { value: "1".into() },
                CellValue::Number { value: "20".into() },
            ],
            vec![
                CellValue::Number { value: "2".into() },
                CellValue::Number { value: "5".into() },
            ],
        ];
        let driver = FakeDriver { rows };
        let report = run_semantic_check_observed_with_tuning(
            &driver,
            &dir,
            FULL_TABLE_SAMPLE_ROWS,
            30,
            None,
            None,
            SemanticCheckTuning {
                concurrency: 2,
                timeout_seconds: 60,
                batch_columns: 40,
                pause_ms: 0,
            },
            None,
        )
        .await
        .unwrap();
        assert!(report.full_table);
        assert_eq!(report.sample_rows, 0);
        assert_eq!(report.queries, 1);
        assert_eq!(report.concurrency, 2);
        let row = &report.rows[0];
        assert_eq!(row.stats.sampled, 95);
        assert_eq!(row.observed[0].value, "0");
        assert_eq!(row.observed[0].count, 70);
        assert!(row.unexpected.contains(&"2".to_string()));
        assert_eq!(row.status, "mismatch");
        let markdown = render_checklist_markdown(&report);
        assert!(markdown.contains("全表去重统计"));
        assert!(markdown.contains("并发查询 2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_excludes_primary_key_and_uuid_fields_unless_requested() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let column = |name: &str, data_type: &str, comment: &str, primary_key: bool| ColumnMeta {
            name: name.into(),
            data_type: data_type.into(),
            nullable: true,
            comment: Some(comment.into()),
            primary_key,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![
                        column("id", "bigint", "主键", true),
                        column("order_uuid", "varchar", "订单UUID", false),
                        column("create_time", "datetime", "创建时间", false),
                        column("status", "int", "0:待支付 1:已支付", false),
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let previews = list_semantic_fields(&dir, None).unwrap();
        let find = |name: &str| previews.iter().find(|item| item.column == name).unwrap();
        assert_eq!(find("id").skip_reason.as_deref(), Some("primary_key"));
        assert!(find("id").primary_key);
        assert_eq!(find("order_uuid").skip_reason.as_deref(), Some("uuid"));
        assert_eq!(find("create_time").skip_reason.as_deref(), Some("time"));
        assert_eq!(find("status").skip_reason, None);
        let texts = field_texts(&snapshot, &paths);
        let (candidates, total, auto_skipped) =
            collect_candidates(&snapshot, &texts, 30, None, None);
        assert_eq!(total, 4);
        assert_eq!(auto_skipped, 3);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].column, "status");
        let explicit = vec![
            ("orders".to_string(), "id".to_string()),
            ("orders".to_string(), "status".to_string()),
        ];
        let (chosen, _, auto_skipped_explicit) =
            collect_candidates(&snapshot, &texts, 30, None, Some(explicit.as_slice()));
        assert_eq!(auto_skipped_explicit, 0);
        assert_eq!(chosen.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn explicit_missing_comment_fields_are_sampled_without_rules() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_single_table_snapshot(&dir, "legacy", "flag", "varchar", "");
        let rows = vec![
            vec![CellValue::Text {
                value: "VIP".into(),
            }],
            vec![CellValue::Text {
                value: "NEW".into(),
            }],
            vec![CellValue::Text {
                value: "VIP".into(),
            }],
        ];
        let driver = FakeDriver { rows };
        let fields = vec![("legacy".to_string(), "flag".to_string())];
        let sampled = sample_semantic_fields(
            &driver,
            &dir,
            &fields,
            100,
            SemanticCheckTuning {
                concurrency: 1,
                timeout_seconds: 60,
                batch_columns: 40,
                pause_ms: 0,
            },
        )
        .await
        .unwrap();
        assert_eq!(sampled.len(), 1);
        let row = &sampled[0];
        assert_eq!(row.comment, "");
        assert_eq!(row.source, "missing");
        assert_eq!(row.status, "info");
        assert_eq!(row.stats.sampled, 3);
        assert!(row
            .observed
            .iter()
            .any(|item| item.value == "VIP" && item.count == 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_resolution_and_reopen_update_every_selected_finding() {
        let root =
            std::env::temp_dir().join(format!("dbcanon-semantic-batch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paths = ProjectPaths::new(&root);
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        let mut report = audit_report(vec![
            audit_row("orders", "status", "mismatch", "sig-a"),
            audit_row("orders", "channel", "mismatch", "sig-b"),
        ]);
        record_audit(&root, &mut report).unwrap();
        let items = vec![
            ("orders".to_string(), "status".to_string()),
            ("orders".to_string(), "channel".to_string()),
        ];
        let view = resolve_findings_batch(&root, &items, "ignored", None, "tester").unwrap();
        assert_eq!(view.report.resolved_fields, 2);
        assert!(view
            .report
            .rows
            .iter()
            .all(|row| row.resolved.as_deref() == Some("ignored")));
        let registry = paths.load_registry().unwrap();
        assert_eq!(
            registry
                .issues
                .iter()
                .filter(|issue| issue.kind == dbcanon_types::semantic::ISSUE_KIND_SEMANTIC_MISMATCH)
                .filter(|issue| issue.status == dbcanon_types::AssetStatus::Confirmed)
                .count(),
            2
        );
        let reopened = reopen_findings_batch(&root, &items).unwrap();
        assert_eq!(reopened.report.resolved_fields, 0);
        assert!(reopened
            .report
            .rows
            .iter()
            .all(|row| row.resolved.is_none()));
        let bad = resolve_findings_batch(&root, &[], "confirmed", None, "").unwrap_err();
        assert!(matches!(bad, DbCanonError::InvalidInput(_)));
        let unknown = resolve_findings_batch(&root, &items, "delete", None, "").unwrap_err();
        assert!(matches!(unknown, DbCanonError::InvalidInput(_)));
        let _ = std::fs::remove_dir_all(&root);
    }
}

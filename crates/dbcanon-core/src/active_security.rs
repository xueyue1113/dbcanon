use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dbcanon_sql::column_lineage::ColumnEdge;
use dbcanon_types::active_gov::{ColumnMaskBinding, MaskAlgorithm, MaskingSpec};
use dbcanon_types::digest::sha256_hex;
use dbcanon_types::governance::SecurityLevel;
use dbcanon_types::{DbCanonError, TableMeta};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const DBCANON_DIR: &str = ".dbcanon";
pub const MASKING_FILE: &str = "masking.yaml";

static ACTIVE_SEC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtendedSensitiveHit {
    pub table: String,
    pub column: String,
    pub category: String,
    pub suggested_level: SecurityLevel,
    pub suggested_algorithm: MaskAlgorithm,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuasiIdentifierRisk {
    pub rule_id: String,
    pub columns: Vec<String>,
    pub severity: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaintedColumn {
    pub table: String,
    pub column: String,
    pub level: SecurityLevel,
    pub source_table: String,
    pub source_column: String,
    pub sanitized: bool,
    pub sanitizer: Option<String>,
    pub hops: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TaintReport {
    pub tainted: Vec<TaintedColumn>,
    pub unsanitized_leaks: Vec<TaintedColumn>,
    pub blast_radius: BTreeMap<String, usize>,
}

pub(crate) fn load_yaml_or_default<T>(path: &Path) -> Result<T, DbCanonError>
where
    T: DeserializeOwned + Default,
{
    if !path.is_file() {
        return Ok(T::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|err| DbCanonError::Io(format!("failed to read {}: {err}", path.display())))?;
    if text.trim().is_empty() {
        return Ok(T::default());
    }
    serde_yaml::from_str(&text)
        .map_err(|err| DbCanonError::Parse(format!("failed to parse {}: {err}", path.display())))
}

pub(crate) fn save_yaml_atomic<T>(path: &Path, doc: &T) -> Result<(), DbCanonError>
where
    T: Serialize,
{
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            DbCanonError::Io(format!("failed to create {}: {err}", parent.display()))
        })?;
    }
    let body = serde_yaml::to_string(doc)
        .map_err(|err| DbCanonError::Parse(format!("failed to serialize yaml: {err}")))?;
    let file_name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("active_gov.yaml");
    let seq = ACTIVE_SEC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.tmp.{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::write(&tmp_path, &body).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        DbCanonError::Io(format!("failed to write {}: {err}", tmp_path.display()))
    })?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        #[cfg(windows)]
        if path.exists() {
            let backup = path.with_file_name(format!(
                ".{file_name}.bak.{}-{nanos}-{seq}",
                std::process::id()
            ));
            if fs::rename(path, &backup).is_ok() {
                match fs::rename(&tmp_path, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup);
                        return Ok(());
                    }
                    Err(swap_err) => {
                        let _ = fs::rename(&backup, path);
                        let _ = fs::remove_file(&tmp_path);
                        return Err(DbCanonError::Io(format!(
                            "failed to swap {}: {swap_err}",
                            path.display()
                        )));
                    }
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(DbCanonError::Io(format!(
            "failed to rename {} to {}: {rename_err}",
            tmp_path.display(),
            path.display()
        )));
    }
    Ok(())
}

pub fn load_masking_spec(root: &Path) -> Result<MaskingSpec, DbCanonError> {
    let mut spec: MaskingSpec = load_yaml_or_default(&root.join(DBCANON_DIR).join(MASKING_FILE))?;
    spec.normalize_sorted();
    Ok(spec)
}

pub fn save_masking_spec(root: &Path, spec: &MaskingSpec) -> Result<PathBuf, DbCanonError> {
    let mut normalized = spec.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(MASKING_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn validate_cn_id_card(s: &str) -> bool {
    let trimmed = s.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 18 {
        return false;
    }
    if !bytes[..17].iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let month: u32 = match trimmed[10..12].parse() {
        Ok(m) if (1..=12).contains(&m) => m,
        _ => return false,
    };
    let day: u32 = match trimmed[12..14].parse() {
        Ok(d) if (1..=31).contains(&d) => d,
        _ => return false,
    };
    if matches!(month, 4 | 6 | 9 | 11) && day > 30 {
        return false;
    }
    if month == 2 && day > 29 {
        return false;
    }
    const WEIGHTS: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    const CHECK_CHARS: [u8; 11] = *b"10X98765432";
    let sum: u32 = bytes[..17]
        .iter()
        .zip(WEIGHTS.iter())
        .map(|(b, w)| (b - b'0') as u32 * w)
        .sum();
    let expected = CHECK_CHARS[(sum % 11) as usize];
    bytes[17].to_ascii_uppercase() == expected
}

pub fn validate_luhn(s: &str) -> bool {
    let digits: Vec<u32> = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .filter_map(|c| c.to_digit(10))
        .collect();
    let clean_len = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .count();
    if digits.len() != clean_len || !(13..=19).contains(&digits.len()) {
        return false;
    }
    if digits.iter().all(|&d| d == 0) {
        return false;
    }
    let mut sum = 0u32;
    for (idx, &d) in digits.iter().rev().enumerate() {
        if idx % 2 == 1 {
            let doubled = d * 2;
            sum += if doubled > 9 { doubled - 9 } else { doubled };
        } else {
            sum += d;
        }
    }
    sum.is_multiple_of(10)
}

pub fn validate_cn_uscc(s: &str) -> bool {
    const CHARSET: &[u8] = b"0123456789ABCDEFGHJKLMNPQRTUWXY";
    const WEIGHTS: [u32; 17] = [
        1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28,
    ];
    let trimmed = s.trim().to_ascii_uppercase();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 18 {
        return false;
    }
    let mut sum = 0u32;
    for (&b, &w) in bytes[..17].iter().zip(WEIGHTS.iter()) {
        let Some(pos) = CHARSET.iter().position(|&c| c == b) else {
            return false;
        };
        sum += (pos as u32) * w;
    }
    let check_idx = (31 - (sum % 31)) % 31;
    bytes[17] == CHARSET[check_idx as usize]
}

pub fn detect_sensitive_column_extended(
    table: &str,
    col: &str,
    comment: Option<&str>,
) -> Option<ExtendedSensitiveHit> {
    let col_low = col.trim().to_ascii_lowercase();
    let cmt_low = comment.unwrap_or("").trim().to_ascii_lowercase();
    let combined = format!("{col_low} {cmt_low}");

    let hit = |category: &str, level: SecurityLevel, alg: MaskAlgorithm, reason: &str| {
        Some(ExtendedSensitiveHit {
            table: table.to_string(),
            column: col.to_string(),
            category: category.to_string(),
            suggested_level: level,
            suggested_algorithm: alg,
            reason: reason.to_string(),
        })
    };

    if matches_any(
        &col_low,
        &[
            "password_plain",
            "plain_password",
            "raw_password",
            "secret_key",
            "access_token",
            "refresh_token",
            "private_key",
            "api_secret",
            "client_secret",
            "auth_secret",
        ],
    ) || contains_any(&cmt_low, &["明文密码", "私钥", "访问令牌"])
    {
        return hit(
            "credential_plain",
            SecurityLevel::L4,
            MaskAlgorithm::Nullify,
            "plaintext credential or secret column",
        );
    }
    if contains_any(
        &combined,
        &[
            "id_card",
            "idcard",
            "identity_no",
            "citizen_id",
            "cert_no",
            "身份证",
        ],
    ) {
        return hit(
            "cn_id_card",
            SecurityLevel::L4,
            MaskAlgorithm::PartialMask,
            "CN resident ID card column",
        );
    }
    if contains_any(&combined, &["passport", "travel_doc", "护照"]) {
        return hit(
            "passport",
            SecurityLevel::L4,
            MaskAlgorithm::PartialMask,
            "passport number column",
        );
    }
    if contains_any(
        &combined,
        &[
            "mobile",
            "phone",
            "tel_no",
            "telephone",
            "contact_tel",
            "手机号",
            "电话",
        ],
    ) {
        return hit(
            "cn_mobile",
            SecurityLevel::L3,
            MaskAlgorithm::PartialMask,
            "mobile or telephone number column",
        );
    }
    if contains_any(
        &combined,
        &[
            "plate_no",
            "license_plate",
            "car_plate",
            "vehicle_plate",
            "车牌",
        ],
    ) {
        return hit(
            "license_plate",
            SecurityLevel::L3,
            MaskAlgorithm::PartialMask,
            "vehicle license plate column",
        );
    }
    if contains_any(
        &combined,
        &[
            "diagnosis",
            "medical",
            "disease",
            "icd_code",
            "health_record",
            "patient_note",
            "诊断",
            "病历",
            "疾病",
        ],
    ) {
        return hit(
            "medical",
            SecurityLevel::L4,
            MaskAlgorithm::Nullify,
            "medical or health record column",
        );
    }
    if contains_any(
        &combined,
        &[
            "uscc",
            "credit_code",
            "social_credit",
            "tax_no",
            "统一社会信用代码",
            "信用代码",
        ],
    ) {
        return hit(
            "cn_uscc",
            SecurityLevel::L3,
            MaskAlgorithm::PartialMask,
            "unified social credit code column",
        );
    }
    if matches_any(
        &col_low,
        &[
            "lat",
            "lng",
            "lon",
            "latitude",
            "longitude",
            "gps_lat",
            "gps_lng",
        ],
    ) || contains_any(&cmt_low, &["经度", "纬度", "坐标"])
    {
        return hit(
            "geo_coord",
            SecurityLevel::L3,
            MaskAlgorithm::NumericJitter,
            "latitude/longitude geolocation column",
        );
    }
    None
}

pub fn detect_quasi_identifiers(columns: &[&str]) -> Vec<QuasiIdentifierRisk> {
    let mut birth_cols = Vec::new();
    let mut loc_cols = Vec::new();
    let mut demo_cols = Vec::new();

    for &col in columns {
        let low = col.trim().to_ascii_lowercase();
        if contains_any(&low, &["birth", "dob", "birthday", "age"]) {
            birth_cols.push(col.to_string());
        } else if contains_any(
            &low,
            &[
                "zip",
                "postal",
                "district",
                "county",
                "town",
                "street",
                "city_code",
                "area_code",
            ],
        ) {
            loc_cols.push(col.to_string());
        } else if contains_any(
            &low,
            &[
                "gender",
                "sex",
                "occupation",
                "job_title",
                "profession",
                "ethnic",
            ],
        ) {
            demo_cols.push(col.to_string());
        }
    }

    let mut risks = Vec::new();
    if !birth_cols.is_empty() && !loc_cols.is_empty() && !demo_cols.is_empty() {
        let mut cols = Vec::new();
        cols.extend(birth_cols);
        cols.extend(loc_cols);
        cols.extend(demo_cols);
        risks.push(QuasiIdentifierRisk {
            rule_id: "quasi_id_reidentification_triple".to_string(),
            columns: cols,
            severity: "high".to_string(),
            reason: "birth date + zip/district + gender/occupation enables re-identification"
                .to_string(),
        });
    } else if !birth_cols.is_empty() && !loc_cols.is_empty() {
        let mut cols = Vec::new();
        cols.extend(birth_cols);
        cols.extend(loc_cols);
        risks.push(QuasiIdentifierRisk {
            rule_id: "quasi_id_birth_location".to_string(),
            columns: cols,
            severity: "medium".to_string(),
            reason: "birth date combined with zip/district narrows individual identity".to_string(),
        });
    }
    risks
}

pub fn detect_json_sensitive_keys(keys: &[&str]) -> Vec<String> {
    const SENSITIVE_FRAGMENTS: &[&str] = &[
        "phone",
        "mobile",
        "tel",
        "id_card",
        "idcard",
        "ssn",
        "passport",
        "email",
        "password",
        "passwd",
        "secret",
        "token",
        "private_key",
        "bank_card",
        "card_no",
        "cvv",
        "address",
        "lat",
        "lng",
        "longitude",
        "latitude",
        "uscc",
    ];
    let mut hits: BTreeSet<String> = BTreeSet::new();
    for &key in keys {
        let leaf = key
            .rsplit(['.', '[', ']'])
            .find(|s| !s.is_empty())
            .unwrap_or(key)
            .to_ascii_lowercase();
        if SENSITIVE_FRAGMENTS.iter().any(|f| leaf.contains(f)) {
            hits.insert(key.to_string());
        }
    }
    hits.into_iter().collect()
}

pub fn apply_mask_value(value: &str, alg: MaskAlgorithm) -> String {
    match alg {
        MaskAlgorithm::Nullify => "NULL".to_string(),
        MaskAlgorithm::PartialMask => apply_partial_mask(value),
        MaskAlgorithm::SaltedHash => {
            let digest = sha256_hex(format!("dbcanon_salt_v1:{value}").as_bytes());
            format!("h_{}", &digest[..16])
        }
        MaskAlgorithm::Pseudonym => {
            let digest = sha256_hex(format!("dbcanon_pseudo_v1:{value}").as_bytes());
            format!("P-{}", digest[..8].to_ascii_uppercase())
        }
        MaskAlgorithm::DateTruncate => apply_date_truncate(value),
        MaskAlgorithm::RangeBucket => apply_range_bucket(value),
        MaskAlgorithm::NumericJitter => apply_numeric_jitter(value),
    }
}

fn apply_partial_mask(value: &str) -> String {
    if let Some(at_pos) = value.find('@') {
        let local = &value[..at_pos];
        let domain = &value[at_pos..];
        let local_chars: Vec<char> = local.chars().collect();
        if local_chars.len() <= 1 {
            return format!("***{domain}");
        }
        return format!("{}***{domain}", local_chars[0]);
    }
    let chars: Vec<char> = value.chars().collect();
    let len = chars.len();
    if len == 0 {
        return String::new();
    }
    if len <= 2 {
        return "*".repeat(len);
    }
    if len == 11 && chars.iter().all(|c| c.is_ascii_digit()) {
        let head: String = chars[..3].iter().collect();
        let tail: String = chars[7..].iter().collect();
        return format!("{head}****{tail}");
    }
    if len == 18 && chars[..17].iter().all(|c| c.is_ascii_digit()) {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[14..].iter().collect();
        return format!("{head}**********{tail}");
    }
    let keep_head = if len >= 8 { 2 } else { 1 };
    let keep_tail = if len >= 8 { 2 } else { 1 };
    let mid_len = len.saturating_sub(keep_head + keep_tail);
    let head: String = chars[..keep_head].iter().collect();
    let tail: String = chars[len - keep_tail..].iter().collect();
    format!("{head}{}{tail}", "*".repeat(mid_len.max(1)))
}

fn apply_date_truncate(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() >= 7
        && trimmed.as_bytes()[..4].iter().all(|b| b.is_ascii_digit())
        && trimmed.as_bytes()[4] == b'-'
        && trimmed.as_bytes()[5..7].iter().all(|b| b.is_ascii_digit())
    {
        return trimmed[..7].to_string();
    }
    if trimmed.len() >= 4 && trimmed.as_bytes()[..4].iter().all(|b| b.is_ascii_digit()) {
        return trimmed[..4].to_string();
    }
    "REDACTED_DATE".to_string()
}

fn apply_range_bucket(value: &str) -> String {
    let Ok(n) = value.trim().parse::<f64>() else {
        let len = value.chars().count();
        let lo = (len / 5) * 5;
        return format!("len:[{lo},{})", lo + 5);
    };
    let abs = n.abs();
    let step = if abs < 100.0 {
        10.0
    } else if abs < 1_000.0 {
        100.0
    } else if abs < 10_000.0 {
        1_000.0
    } else {
        10_000.0
    };
    let lo = (n / step).floor() * step;
    let hi = lo + step;
    format!("[{lo:.0},{hi:.0})")
}

fn apply_numeric_jitter(value: &str) -> String {
    let Ok(n) = value.trim().parse::<f64>() else {
        return apply_partial_mask(value);
    };
    let digest = sha256_hex(format!("dbcanon_jitter_v1:{value}").as_bytes());
    let seed = u32::from_str_radix(&digest[..8], 16).unwrap_or(0);
    let ratio = ((seed as f64 / u32::MAX as f64) * 2.0 - 1.0) * 0.05;
    let jittered = if n.abs() < 1e-9 { n } else { n * (1.0 + ratio) };
    if value.contains('.') {
        let decimals = value
            .split('.')
            .nth(1)
            .map(|p| p.trim().len().clamp(1, 6))
            .unwrap_or(2);
        format!("{jittered:.decimals$}")
    } else {
        format!("{:.0}", jittered.round())
    }
}

pub fn generate_masking_view_sql(
    table: &TableMeta,
    bindings: &[ColumnMaskBinding],
    dialect: &str,
) -> String {
    let d_low = dialect.trim().to_ascii_lowercase();
    let backtick = matches!(
        d_low.as_str(),
        "mysql" | "mariadb" | "doris" | "starrocks" | "clickhouse"
    );
    let is_mssql = matches!(d_low.as_str(), "mssql" | "sqlserver" | "tsql");
    let quote = |ident: &str| {
        if backtick {
            format!("`{}`", ident.replace('`', "``"))
        } else if is_mssql {
            format!("[{}]", ident.replace(']', "]]"))
        } else {
            format!("\"{}\"", ident.replace('"', "\"\""))
        }
    };
    let bare_table = table.name.rsplit('.').next().unwrap_or(&table.name);
    let view_name = format!("v_masked_{bare_table}");

    let binding_map: BTreeMap<String, MaskAlgorithm> = bindings
        .iter()
        .filter(|b| {
            b.enabled
                && (b.table.eq_ignore_ascii_case(&table.name)
                    || b.table.eq_ignore_ascii_case(bare_table))
        })
        .map(|b| (b.column.to_ascii_lowercase(), b.algorithm))
        .collect();

    let projections: Vec<String> = table
        .columns
        .iter()
        .map(|col| {
            let qcol = quote(&col.name);
            let Some(&alg) = binding_map.get(&col.name.to_ascii_lowercase()) else {
                return qcol;
            };
            let expr = match alg {
                MaskAlgorithm::Nullify => "NULL".to_string(),
                MaskAlgorithm::SaltedHash => {
                    if backtick {
                        format!("SHA2(CONCAT('salt:', {qcol}), 256)")
                    } else if is_mssql {
                        format!(
                            "CONVERT(VARCHAR(64), HASHBYTES('SHA2_256', CONCAT('salt:', {qcol})), 2)"
                        )
                    } else if d_low.contains("postgres") {
                        format!(
                            "ENCODE(SHA256(CONVERT_TO(CONCAT('salt:', {qcol}), 'UTF8')), 'hex')"
                        )
                    } else {
                        format!("HASH({qcol})")
                    }
                }
                MaskAlgorithm::PartialMask => {
                    if is_mssql {
                        format!("CONCAT(LEFT({qcol}, 3), '****', RIGHT({qcol}, 2))")
                    } else {
                        format!("CONCAT(SUBSTR({qcol}, 1, 3), '****', SUBSTR({qcol}, -2))")
                    }
                }
                MaskAlgorithm::DateTruncate => {
                    if is_mssql {
                        format!("CONVERT(VARCHAR(7), {qcol}, 120)")
                    } else if d_low.contains("postgres") {
                        format!("DATE_TRUNC('month', {qcol})")
                    } else {
                        format!("SUBSTR({qcol}, 1, 7)")
                    }
                }
                MaskAlgorithm::RangeBucket => format!("FLOOR({qcol} / 100) * 100"),
                MaskAlgorithm::NumericJitter => format!("ROUND({qcol}, 1)"),
                MaskAlgorithm::Pseudonym => {
                    if is_mssql {
                        format!(
                            "CONCAT('P-', LEFT(CONVERT(VARCHAR(32), HASHBYTES('MD5', {qcol}), 2), 8))"
                        )
                    } else {
                        format!("CONCAT('P-', SUBSTR(MD5({qcol}), 1, 8))")
                    }
                }
            };
            format!("{expr} AS {qcol}")
        })
        .collect();

    format!(
        "CREATE VIEW {} AS\nSELECT {}\nFROM {};",
        quote(&view_name),
        projections.join(",\n       "),
        quote(&table.name)
    )
}

pub fn propagate_taint(
    edges: &[ColumnEdge],
    seed_levels: &BTreeMap<(String, String), SecurityLevel>,
) -> TaintReport {
    let mut adj: BTreeMap<(String, String), Vec<&ColumnEdge>> = BTreeMap::new();
    for edge in edges {
        let key = (
            edge.source_table.to_ascii_lowercase(),
            edge.source_column.to_ascii_lowercase(),
        );
        adj.entry(key).or_default().push(edge);
    }

    let mut best: BTreeMap<(String, String, String, String), TaintedColumn> = BTreeMap::new();
    let mut blast_counts: BTreeMap<String, BTreeSet<(String, String)>> = BTreeMap::new();

    for ((src_tbl, src_col), &level) in seed_levels {
        let src_key = (src_tbl.to_ascii_lowercase(), src_col.to_ascii_lowercase());
        let seed_label = format!("{src_tbl}.{src_col}");
        type QueueItem = ((String, String), bool, Option<String>, usize);
        let mut queue: VecDeque<QueueItem> = VecDeque::new();
        let mut visited: BTreeSet<((String, String), bool)> = BTreeSet::new();

        queue.push_back((src_key.clone(), false, None, 0));
        visited.insert((src_key, false));

        while let Some((node, sanitized_so_far, sanitizer_so_far, hops)) = queue.pop_front() {
            let Some(next_edges) = adj.get(&node) else {
                continue;
            };
            for edge in next_edges {
                let next_key = (
                    edge.target_table.to_ascii_lowercase(),
                    edge.target_column.to_ascii_lowercase(),
                );
                let next_san = sanitized_so_far || edge.is_sanitized;
                let next_sanitizer = sanitizer_so_far.clone().or_else(|| edge.sanitizer.clone());
                let entry_key = (
                    edge.target_table.to_ascii_lowercase(),
                    edge.target_column.to_ascii_lowercase(),
                    src_tbl.to_ascii_lowercase(),
                    src_col.to_ascii_lowercase(),
                );
                let candidate = TaintedColumn {
                    table: edge.target_table.clone(),
                    column: edge.target_column.clone(),
                    level,
                    source_table: src_tbl.clone(),
                    source_column: src_col.clone(),
                    sanitized: next_san,
                    sanitizer: next_sanitizer.clone(),
                    hops: hops + 1,
                };
                best.entry(entry_key)
                    .and_modify(|existing| {
                        let prefer_candidate = (existing.sanitized && !candidate.sanitized)
                            || (existing.sanitized == candidate.sanitized
                                && candidate.hops < existing.hops);
                        if prefer_candidate {
                            *existing = candidate.clone();
                        }
                    })
                    .or_insert(candidate);
                blast_counts
                    .entry(seed_label.clone())
                    .or_default()
                    .insert(next_key.clone());
                if visited.insert((next_key.clone(), next_san)) {
                    queue.push_back((next_key, next_san, next_sanitizer, hops + 1));
                }
            }
        }
    }

    let tainted: Vec<TaintedColumn> = best.into_values().collect();
    let unsanitized_leaks: Vec<TaintedColumn> = tainted
        .iter()
        .filter(|t| !t.sanitized && t.level >= SecurityLevel::L3)
        .cloned()
        .collect();
    let blast_radius = blast_counts
        .into_iter()
        .map(|(k, set)| (k, set.len()))
        .collect();

    TaintReport {
        tainted,
        unsanitized_leaks,
        blast_radius,
    }
}

fn matches_any(value: &str, candidates: &[&str]) -> bool {
    candidates.iter().any(|c| value == *c || value.ends_with(c))
}

fn contains_any(value: &str, fragments: &[&str]) -> bool {
    fragments.iter().any(|f| value.contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::ColumnMeta;

    #[test]
    fn validates_cn_id_luhn_and_uscc() {
        assert!(validate_cn_id_card("11010519491231002X"));
        assert!(validate_cn_id_card("11010519491231002x"));
        assert!(!validate_cn_id_card("110105194912310020"));
        assert!(!validate_cn_id_card("11010519491331002X"));

        assert!(validate_luhn("4532015112830366"));
        assert!(validate_luhn("4532 0151 1283 0366"));
        assert!(!validate_luhn("4532015112830367"));
        assert!(!validate_luhn("0000000000000000"));

        assert!(validate_cn_uscc("91350100M000100Y43"));
        assert!(!validate_cn_uscc("91350100M000100Y40"));
    }

    #[test]
    fn detects_extended_sensitive_quasi_ids_and_json_keys() {
        let hit = detect_sensitive_column_extended("users", "password_plain", None).unwrap();
        assert_eq!(hit.suggested_level, SecurityLevel::L4);
        assert_eq!(hit.suggested_algorithm, MaskAlgorithm::Nullify);

        let plate = detect_sensitive_column_extended("cars", "plate_no", None).unwrap();
        assert_eq!(plate.category, "license_plate");

        let quasi = detect_quasi_identifiers(&["birth_date", "zip_code", "gender", "order_amt"]);
        assert_eq!(quasi.len(), 1);
        assert_eq!(quasi[0].severity, "high");

        let keys =
            detect_json_sensitive_keys(&["profile.phone", "meta.version", "auth.access_token"]);
        assert_eq!(keys, vec!["auth.access_token", "profile.phone"]);
    }

    #[test]
    fn masks_utf8_and_all_algorithms_deterministically() {
        assert_eq!(
            apply_mask_value("13812345678", MaskAlgorithm::PartialMask),
            "138****5678"
        );
        assert_eq!(
            apply_mask_value("张伟强", MaskAlgorithm::PartialMask),
            "张*强"
        );
        assert_eq!(
            apply_mask_value("alice@example.com", MaskAlgorithm::PartialMask),
            "a***@example.com"
        );
        assert_eq!(apply_mask_value("secret", MaskAlgorithm::Nullify), "NULL");
        assert_eq!(
            apply_mask_value("2026-12-25 10:00:00", MaskAlgorithm::DateTruncate),
            "2026-12"
        );
        assert_eq!(
            apply_mask_value("250", MaskAlgorithm::RangeBucket),
            "[200,300)"
        );
        let h1 = apply_mask_value("13812345678", MaskAlgorithm::SaltedHash);
        let h2 = apply_mask_value("13812345678", MaskAlgorithm::SaltedHash);
        assert_eq!(h1, h2);
        assert!(h1.starts_with("h_"));
        let p = apply_mask_value("user_1", MaskAlgorithm::Pseudonym);
        assert!(p.starts_with("P-"));
        let j = apply_mask_value("100.50", MaskAlgorithm::NumericJitter);
        assert!(j.parse::<f64>().is_ok());
    }

    #[test]
    fn generates_masking_view_and_propagates_taint() {
        let table = TableMeta {
            name: "users".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                ColumnMeta {
                    name: "id".to_string(),
                    data_type: "INT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "phone".to_string(),
                    data_type: "VARCHAR".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        };
        let bindings = vec![ColumnMaskBinding {
            table: "users".to_string(),
            column: "phone".to_string(),
            rule: None,
            algorithm: MaskAlgorithm::PartialMask,
            enabled: true,
            note: None,
        }];
        let sql = generate_masking_view_sql(&table, &bindings, "mysql");
        assert!(sql.contains("CREATE VIEW `v_masked_users`"));
        assert!(sql.contains("SUBSTR(`phone`, 1, 3)"));

        let edges = vec![
            ColumnEdge {
                source_table: "users".to_string(),
                source_column: "phone".to_string(),
                target_table: "stg_users".to_string(),
                target_column: "tel".to_string(),
                expression: "phone".to_string(),
                is_sanitized: false,
                sanitizer: None,
            },
            ColumnEdge {
                source_table: "stg_users".to_string(),
                source_column: "tel".to_string(),
                target_table: "dim_users".to_string(),
                target_column: "tel_hash".to_string(),
                expression: "SHA256(tel)".to_string(),
                is_sanitized: true,
                sanitizer: Some("SHA256".to_string()),
            },
            ColumnEdge {
                source_table: "dim_users".to_string(),
                source_column: "tel_hash".to_string(),
                target_table: "stg_users".to_string(),
                target_column: "tel".to_string(),
                expression: "tel_hash".to_string(),
                is_sanitized: false,
                sanitizer: None,
            },
        ];
        let seeds = BTreeMap::from([(
            ("users".to_string(), "phone".to_string()),
            SecurityLevel::L3,
        )]);
        let report = propagate_taint(&edges, &seeds);
        assert_eq!(report.unsanitized_leaks.len(), 1);
        assert_eq!(report.unsanitized_leaks[0].table, "stg_users");
        assert_eq!(report.blast_radius.get("users.phone"), Some(&2));
    }

    #[test]
    fn masking_view_sql_covers_all_seven_drivers_and_tsql_syntax() {
        let table = TableMeta {
            name: "users".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                ColumnMeta {
                    name: "id".to_string(),
                    data_type: "bigint".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "phone".to_string(),
                    data_type: "varchar(32)".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "email".to_string(),
                    data_type: "varchar(64)".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "birth_date".to_string(),
                    data_type: "date".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        };
        let bindings = vec![
            ColumnMaskBinding {
                table: "users".to_string(),
                column: "phone".to_string(),
                rule: None,
                algorithm: MaskAlgorithm::PartialMask,
                enabled: true,
                note: None,
            },
            ColumnMaskBinding {
                table: "users".to_string(),
                column: "email".to_string(),
                rule: None,
                algorithm: MaskAlgorithm::SaltedHash,
                enabled: true,
                note: None,
            },
            ColumnMaskBinding {
                table: "users".to_string(),
                column: "birth_date".to_string(),
                rule: None,
                algorithm: MaskAlgorithm::DateTruncate,
                enabled: true,
                note: None,
            },
        ];

        for dialect in [
            "mysql",
            "doris",
            "starrocks",
            "clickhouse",
            "postgres",
            "sqlite",
            "mssql",
            "sqlserver",
        ] {
            let sql = generate_masking_view_sql(&table, &bindings, dialect);
            assert!(
                sql.contains("CREATE VIEW"),
                "missing CREATE VIEW for {dialect}"
            );
            assert!(
                sql.contains("v_masked_users"),
                "missing view name for {dialect}"
            );
        }

        let sr = generate_masking_view_sql(&table, &bindings, "starrocks");
        let doris = generate_masking_view_sql(&table, &bindings, "doris");
        assert_eq!(sr, doris);

        let mssql = generate_masking_view_sql(&table, &bindings, "mssql");
        let sqlserver = generate_masking_view_sql(&table, &bindings, "sqlserver");
        assert_eq!(mssql, sqlserver);
        assert!(mssql.contains("CREATE VIEW [v_masked_users]"));
        assert!(mssql.contains("FROM [users]"));
        assert!(mssql.contains("LEFT([phone], 3)"));
        assert!(mssql.contains("RIGHT([phone], 2)"));
        assert!(mssql.contains("HASHBYTES('SHA2_256'"));
        assert!(mssql.contains("CONVERT(VARCHAR(7), [birth_date], 120)"));
    }
}

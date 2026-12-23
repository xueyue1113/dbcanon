//! Deterministic governance debt baseline and expiring waiver evaluation.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub const BASELINE_DIR: &str = ".dbcanon";
pub const BASELINE_FILE: &str = "baseline.json";
pub const BASELINE_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaiverRule {
    pub key: String,
    pub reason: String,
    pub owner: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineDocument {
    pub schema_version: String,
    pub generated_at: String,
    pub finding_keys: BTreeSet<String>,
    #[serde(default)]
    pub waivers: Vec<WaiverRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineFilterResult {
    pub new_keys: Vec<String>,
    pub baselined_keys: Vec<String>,
    pub waived_keys: Vec<String>,
    pub expired_waivers: Vec<WaiverRule>,
}

pub fn baseline_path(root: &Path) -> PathBuf {
    root.join(BASELINE_DIR).join(BASELINE_FILE)
}

pub fn build_baseline(keys: impl IntoIterator<Item = String>, now: &str) -> BaselineDocument {
    let finding_keys = keys
        .into_iter()
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
        .collect();
    BaselineDocument {
        schema_version: BASELINE_SCHEMA_VERSION.to_string(),
        generated_at: now.trim().to_string(),
        finding_keys,
        waivers: Vec::new(),
    }
}

pub fn load_baseline(root: &Path) -> Result<Option<BaselineDocument>, DbCanonError> {
    load_baseline_from_path(&baseline_path(root))
}

pub fn load_baseline_from_path(path: &Path) -> Result<Option<BaselineDocument>, DbCanonError> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(path).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let mut doc: BaselineDocument = serde_json::from_str(&text).map_err(|error| {
        DbCanonError::InvalidInput(format!("baseline {}: {error}", path.display()))
    })?;
    sort_waivers(&mut doc.waivers);
    Ok(Some(doc))
}

pub fn save_baseline(root: &Path, doc: &BaselineDocument) -> Result<bool, DbCanonError> {
    save_baseline_to_path(&baseline_path(root), doc)
}

pub fn save_baseline_to_path(path: &Path, doc: &BaselineDocument) -> Result<bool, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.finding_keys = normalized
        .finding_keys
        .into_iter()
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
        .collect();
    sort_waivers(&mut normalized.waivers);
    let mut json = serde_json::to_string_pretty(&normalized)
        .map_err(|error| DbCanonError::InvalidInput(format!("baseline serialize: {error}")))?;
    json.push('\n');
    let bytes = json.as_bytes();
    if path.is_file() {
        if let Ok(existing) = fs::read(path) {
            if existing == bytes {
                return Ok(false);
            }
        }
    }
    write_bytes_atomically(path, bytes)?;
    Ok(true)
}

pub fn filter_findings(
    doc: &BaselineDocument,
    keys: impl IntoIterator<Item = String>,
    today: &str,
) -> BaselineFilterResult {
    let mut active_waivers: BTreeMap<String, &WaiverRule> = BTreeMap::new();
    let mut expired_waivers: Vec<WaiverRule> = Vec::new();
    for rule in &doc.waivers {
        let key = rule.key.trim();
        if key.is_empty() {
            continue;
        }
        if is_waiver_expired(&rule.expires_at, today) {
            expired_waivers.push(rule.clone());
        } else {
            active_waivers.entry(key.to_string()).or_insert(rule);
        }
    }
    sort_waivers(&mut expired_waivers);

    let sorted_keys: BTreeSet<String> = keys
        .into_iter()
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
        .collect();

    let mut new_keys = Vec::new();
    let mut baselined_keys = Vec::new();
    let mut waived_keys = Vec::new();
    for key in sorted_keys {
        if active_waivers.contains_key(&key) {
            waived_keys.push(key);
        } else if doc.finding_keys.contains(&key) {
            baselined_keys.push(key);
        } else {
            new_keys.push(key);
        }
    }

    BaselineFilterResult {
        new_keys,
        baselined_keys,
        waived_keys,
        expired_waivers,
    }
}

fn sort_waivers(waivers: &mut [WaiverRule]) {
    waivers.sort_by(|left, right| {
        (
            left.key.as_str(),
            left.expires_at.as_str(),
            left.owner.as_str(),
            left.reason.as_str(),
        )
            .cmp(&(
                right.key.as_str(),
                right.expires_at.as_str(),
                right.owner.as_str(),
                right.reason.as_str(),
            ))
    });
}

fn write_bytes_atomically(path: &Path, bytes: &[u8]) -> Result<(), DbCanonError> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&temp, bytes).map_err(|error| DbCanonError::Io(error.to_string()))?;
    if path.exists() {
        fs::remove_file(path).map_err(|error| {
            let _ = fs::remove_file(&temp);
            DbCanonError::Io(error.to_string())
        })?;
    }
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        DbCanonError::Io(error.to_string())
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParsedTime {
    Date((i64, u64, u64)),
    Instant(i64),
}

fn is_waiver_expired(expires_at: &str, today: &str) -> bool {
    let Some(expiry) = parse_date_or_rfc3339(expires_at.trim()) else {
        return true;
    };
    let Some(current) = parse_date_or_rfc3339(today.trim()) else {
        return false;
    };
    match (expiry, current) {
        (ParsedTime::Instant(exp_secs), ParsedTime::Instant(now_secs)) => exp_secs < now_secs,
        (ParsedTime::Date(exp_date), ParsedTime::Date(now_date)) => exp_date < now_date,
        (ParsedTime::Instant(exp_secs), ParsedTime::Date((y, m, d))) => {
            let day_start = days_from_civil(y, m, d) * 86_400;
            exp_secs < day_start
        }
        (ParsedTime::Date((y, m, d)), ParsedTime::Instant(now_secs)) => {
            let exp_end = (days_from_civil(y, m, d) + 1) * 86_400 - 1;
            exp_end < now_secs
        }
    }
}

fn parse_date_or_rfc3339(text: &str) -> Option<ParsedTime> {
    if text.len() == 10 {
        let date = parse_iso_date(text)?;
        return Some(ParsedTime::Date(date));
    }
    if text.len() < 20 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[10] != b'T' && bytes[10] != b't' {
        return None;
    }
    let (year, month, day) = parse_iso_date(&text[0..10])?;
    let hour = parse_digits(&text[11..13])?;
    let minute = parse_digits(&text[14..16])?;
    let second = parse_digits(&text[17..19])?;
    if bytes[13] != b':' || bytes[16] != b':' || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = &text[19..];
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if frac_len == 0 {
            return None;
        }
        rest = &after_dot[frac_len..];
    }
    let offset_secs: i64 = if rest == "Z" || rest == "z" {
        0
    } else if rest.len() == 6 && (rest.starts_with('+') || rest.starts_with('-')) {
        if rest.as_bytes()[3] != b':' {
            return None;
        }
        let sign = if rest.starts_with('+') { 1i64 } else { -1i64 };
        let off_h = i64::try_from(parse_digits(&rest[1..3])?).ok()?;
        let off_m = i64::try_from(parse_digits(&rest[4..6])?).ok()?;
        if off_h > 23 || off_m > 59 {
            return None;
        }
        sign * (off_h * 3_600 + off_m * 60)
    } else {
        return None;
    };
    let day_secs = days_from_civil(year, month, day).checked_mul(86_400)?;
    let tod = i64::try_from(hour * 3_600 + minute * 60 + second).ok()?;
    Some(ParsedTime::Instant(day_secs + tod - offset_secs))
}

fn parse_iso_date(text: &str) -> Option<(i64, u64, u64)> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = i64::try_from(parse_digits(&text[0..4])?).ok()?;
    let month = parse_digits(&text[5..7])?;
    let day = parse_digits(&text[8..10])?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

fn parse_digits(slice: &str) -> Option<u64> {
    if slice.is_empty() || !slice.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    slice.parse::<u64>().ok()
}

fn days_from_civil(year: i64, month: u64, day: u64) -> i64 {
    let month = i64::try_from(month).unwrap_or(1);
    let day = i64::try_from(day).unwrap_or(1);
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_separates_new_existing_and_expired_waivers() {
        let mut doc = build_baseline(
            vec!["debt.existing".to_string(), "debt.old_waived".to_string()],
            "2026-01-01T00:00:00Z",
        );
        doc.waivers = vec![
            WaiverRule {
                key: "waived.active_date".to_string(),
                reason: "scheduled backfill".to_string(),
                owner: "alice".to_string(),
                expires_at: "2026-12-31".to_string(),
            },
            WaiverRule {
                key: "waived.active_rfc3339".to_string(),
                reason: "migration window".to_string(),
                owner: "bob".to_string(),
                expires_at: "2026-12-23T18:00:00Z".to_string(),
            },
            WaiverRule {
                key: "waived.expired".to_string(),
                reason: "legacy exemption".to_string(),
                owner: "carol".to_string(),
                expires_at: "2026-06-01".to_string(),
            },
        ];

        let result = filter_findings(
            &doc,
            vec![
                "brand.new".to_string(),
                "debt.existing".to_string(),
                "waived.active_date".to_string(),
                "waived.active_rfc3339".to_string(),
                "waived.expired".to_string(),
            ],
            "2026-12-23T12:00:00Z",
        );

        assert_eq!(result.new_keys, vec!["brand.new", "waived.expired"]);
        assert_eq!(result.baselined_keys, vec!["debt.existing"]);
        assert_eq!(
            result.waived_keys,
            vec!["waived.active_date", "waived.active_rfc3339"]
        );
        assert_eq!(result.expired_waivers.len(), 1);
        assert_eq!(result.expired_waivers[0].key, "waived.expired");
        assert_eq!(result.expired_waivers[0].owner, "carol");
    }

    #[test]
    fn baseline_write_is_deterministic() {
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-baseline-deterministic-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let mut doc_a = build_baseline(
            vec!["z.key".to_string(), "a.key".to_string()],
            "2026-12-23T00:00:00Z",
        );
        doc_a.waivers = vec![
            WaiverRule {
                key: "k2".to_string(),
                reason: "r2".to_string(),
                owner: "o2".to_string(),
                expires_at: "2027-01-01".to_string(),
            },
            WaiverRule {
                key: "k1".to_string(),
                reason: "r1".to_string(),
                owner: "o1".to_string(),
                expires_at: "2027-02-01".to_string(),
            },
        ];

        let mut doc_b = build_baseline(
            vec!["a.key".to_string(), "z.key".to_string()],
            "2026-12-23T00:00:00Z",
        );
        doc_b.waivers = vec![doc_a.waivers[1].clone(), doc_a.waivers[0].clone()];

        assert!(save_baseline(&dir, &doc_a).unwrap());
        let first_bytes = fs::read(baseline_path(&dir)).unwrap();

        assert!(!save_baseline(&dir, &doc_b).unwrap());
        let second_bytes = fs::read(baseline_path(&dir)).unwrap();
        assert_eq!(first_bytes, second_bytes);

        let loaded = load_baseline(&dir).unwrap().unwrap();
        assert_eq!(loaded.finding_keys, doc_a.finding_keys);
        assert_eq!(loaded.waivers[0].key, "k1");
        assert_eq!(loaded.waivers[1].key, "k2");

        let _ = fs::remove_dir_all(&dir);
    }
}

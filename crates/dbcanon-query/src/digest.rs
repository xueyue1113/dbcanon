use std::time::Instant;

pub use dbcanon_types::digest::sha256_hex;

pub fn normalize_sql(sql: &str) -> String {
    sql.split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn sql_digest(sql: &str) -> String {
    format!("sha256:{}", sha256_hex(normalize_sql(sql).as_bytes()))
}

pub use dbcanon_types::time::{iso8601_utc, now_iso8601};

pub fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

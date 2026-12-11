use std::time::{SystemTime, UNIX_EPOCH};

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

fn split_seconds(now: SystemTime) -> (i64, u32, u32, u32, u32, i64) {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default();
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    (
        year,
        month,
        day,
        (rest / 3_600) as u32,
        ((rest % 3_600) / 60) as u32,
        rest % 60,
    )
}

pub fn entry_id(now: SystemTime) -> String {
    let (year, month, day, hour, minute, second) = split_seconds(now);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

pub fn created_at(now: SystemTime) -> String {
    let (year, month, day, hour, minute, second) = split_seconds(now);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub fn created_at_from_entry_id(id: &str) -> Option<String> {
    let bytes = id.as_bytes();
    if bytes.len() < 16 || bytes[8] != b'T' || bytes[15] != b'Z' {
        return None;
    }
    let date = &id[0..8];
    let time = &id[9..15];
    Some(format!(
        "{}-{}-{}T{}:{}:{}Z",
        &date[0..4],
        &date[4..6],
        &date[6..8],
        &time[0..2],
        &time[2..4],
        &time[4..6]
    ))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn entry_ids_follow_the_utc_compact_format() {
        let now = UNIX_EPOCH + Duration::from_secs(1_796_998_500);
        assert_eq!(entry_id(now), "20261211T141500Z");
        assert_eq!(created_at(now), "2026-12-11T14:15:00Z");
        assert_eq!(
            created_at_from_entry_id("20261211T141500Z").as_deref(),
            Some("2026-12-11T14:15:00Z")
        );
    }
}

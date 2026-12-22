use dbcanon_types::DbCanonError;

pub const QUOTE: char = '`';
pub const LINE_COMMENT_START: &[char] = &['-', '-'];
pub const BLOCK_COMMENT_END: &str = concat!("*", "/");

pub fn quote_identifier(value: &str) -> Result<String, DbCanonError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "empty SQL identifier is not allowed".to_string(),
        ));
    }
    if trimmed
        .chars()
        .any(|character| character == QUOTE || character == '\0' || character.is_control())
    {
        return Err(DbCanonError::InvalidInput(format!(
            "identifier cannot be quoted safely: {trimmed}"
        )));
    }
    Ok(format!("{QUOTE}{trimmed}{QUOTE}"))
}

pub fn qualified(database: &str, object: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "{}.{}",
        quote_identifier(database)?,
        quote_identifier(object)?
    ))
}

pub fn string_literal(value: &str) -> Result<String, DbCanonError> {
    if value
        .chars()
        .any(|character| character == '\0' || character.is_control())
    {
        return Err(DbCanonError::InvalidInput(
            "string literal contains a control character".to_string(),
        ));
    }
    if value.trim().is_empty() {
        return Err(DbCanonError::InvalidInput(
            "string literal must not be blank".to_string(),
        ));
    }
    let escaped = value.replace('\\', "\\\\").replace('\'', "\\'");
    Ok(format!("'{escaped}'"))
}

pub fn statement_head(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        rest = rest.trim_start();
        if rest.starts_with(LINE_COMMENT_START) {
            rest = match rest.find('\n') {
                Some(index) => &rest[index + 1..],
                None => "",
            };
            continue;
        }
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0] == b'/' && bytes[1] == b'*' {
            rest = match rest[2..].find(BLOCK_COMMENT_END) {
                Some(index) => &rest[2 + index + BLOCK_COMMENT_END.len()..],
                None => "",
            };
            continue;
        }
        return rest;
    }
}

pub fn starts_with_read_keyword(sql: &str) -> bool {
    let head = statement_head(sql);
    if head.starts_with('(') {
        return true;
    }
    let lowered: String = head
        .chars()
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    lowered.starts_with("select") || lowered.starts_with("with")
}

pub fn strip_trailing_semicolon(sql: &str) -> &str {
    sql.trim().trim_end_matches(';').trim_end()
}

pub fn reject_output_override(sql: &str) -> Result<(), DbCanonError> {
    let tokens = unquoted_upper_tokens(sql);
    for window in tokens.windows(2) {
        if window[0] == "INTO" && window[1] == "OUTFILE" {
            return Err(DbCanonError::InvalidInput(
                "INTO OUTFILE is forbidden in read-only ClickHouse queries".to_string(),
            ));
        }
    }
    if tokens.len() >= 2 && tokens[tokens.len() - 2] == "FORMAT" {
        return Err(DbCanonError::InvalidInput(
            "explicit FORMAT clause is managed automatically by dbcanon".to_string(),
        ));
    }
    Ok(())
}

fn unquoted_upper_tokens(sql: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' || ch == '"' || ch == '`' {
            let quote = ch;
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch == '-' && i + 1 < chars.len() && chars[i + 1] == '-' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i]
                .iter()
                .map(|c| c.to_ascii_uppercase())
                .collect();
            tokens.push(word);
            continue;
        }
        i += 1;
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_escapes_clickhouse_identifiers_and_literals() {
        assert_eq!(quote_identifier("events").unwrap(), "`events`");
        assert_eq!(
            qualified("analytics", "page_views").unwrap(),
            "`analytics`.`page_views`"
        );
        assert_eq!(string_literal("a'b\\c").unwrap(), "'a\\'b\\\\c'");
        assert!(quote_identifier("bad`name").is_err());
        assert!(string_literal("   ").is_err());
    }

    #[test]
    fn rejects_into_outfile_and_trailing_format_clauses() {
        assert!(reject_output_override("SELECT 1 INTO OUTFILE '/tmp/x'").is_err());
        assert!(reject_output_override("SELECT 1 FORMAT TabSeparated").is_err());
        assert!(reject_output_override("SELECT 'FORMAT JSON' AS label FROM t").is_ok());
        assert!(reject_output_override("SELECT format_name FROM reports").is_ok());
    }

    #[test]
    fn accepts_select_and_with_after_comments() {
        assert!(starts_with_read_keyword("-- note\nSELECT 1"));
        assert!(starts_with_read_keyword(
            "WITH cte AS (SELECT 1) SELECT * FROM cte"
        ));
        assert!(!starts_with_read_keyword("INSERT INTO t VALUES (1)"));
    }
}

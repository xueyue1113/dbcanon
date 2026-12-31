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
    let escaped = value.replace('\\', "\\\\").replace('\'', "''");
    Ok(format!("'{escaped}'"))
}

pub fn statement_head(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        rest = rest.trim_start();
        if rest.starts_with('#') || rest.starts_with(LINE_COMMENT_START) {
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
        .take(6)
        .collect::<String>()
        .to_ascii_lowercase();
    lowered.starts_with("select") || lowered.starts_with("with")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_rejects_identifiers() {
        assert_eq!(quote_identifier("orders").unwrap(), "`orders`");
        assert_eq!(
            qualified("analytics", "mv_daily").unwrap(),
            "`analytics`.`mv_daily`"
        );
        assert!(quote_identifier("").is_err());
        assert!(quote_identifier("or`ders").is_err());
        assert!(quote_identifier("ord\0ers").is_err());
    }

    #[test]
    fn escapes_string_literals() {
        assert_eq!(string_literal("a'b\\c").unwrap(), "'a''b\\\\c'");
        assert!(string_literal(" ").is_err());
        assert!(string_literal("bad\0x").is_err());
    }

    #[test]
    fn recognizes_read_heads() {
        assert!(starts_with_read_keyword("SELECT 1"));
        assert!(starts_with_read_keyword(
            "WITH c AS (SELECT 1) SELECT * FROM c"
        ));
        assert!(!starts_with_read_keyword("DROP TABLE t"));
        assert!(!starts_with_read_keyword("INSERT INTO t VALUES (1)"));
    }
}

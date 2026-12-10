use dbcanon_types::DbCanonError;

pub const QUOTE: char = '"';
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

pub fn split_schema_table(name: &str) -> Result<(String, String), DbCanonError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "table name must not be blank".to_string(),
        ));
    }
    match trimmed.split_once('.') {
        Some((schema, table)) => {
            let schema = schema.trim();
            let table = table.trim();
            if schema.is_empty() || table.is_empty() {
                return Err(DbCanonError::InvalidInput(format!(
                    "qualified table name is invalid: {trimmed}"
                )));
            }
            Ok((schema.to_string(), table.to_string()))
        }
        None => Ok(("public".to_string(), trimmed.to_string())),
    }
}

pub fn qualified(schema: &str, object: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "{}.{}",
        quote_identifier(schema)?,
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
    let escaped = value.replace('\'', "''");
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
        .take(6)
        .collect::<String>()
        .to_ascii_lowercase();
    lowered.starts_with("select") || lowered.starts_with("with")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_comment_prefix() -> String {
        concat!("-", "-").to_string()
    }

    fn block_comment(body: &str) -> String {
        format!("{}{body}{}", concat!("/", "*"), BLOCK_COMMENT_END)
    }

    #[test]
    fn quotes_plain_and_qualified_identifiers() {
        assert_eq!(quote_identifier("orders").unwrap(), "\"orders\"");
        assert_eq!(
            qualified("analytics", "orders").unwrap(),
            "\"analytics\".\"orders\""
        );
    }

    #[test]
    fn splits_schema_and_table_with_public_default() {
        assert_eq!(
            split_schema_table("orders").unwrap(),
            ("public".to_string(), "orders".to_string())
        );
        assert_eq!(
            split_schema_table("analytics.orders").unwrap(),
            ("analytics".to_string(), "orders".to_string())
        );
        assert_eq!(
            split_schema_table(" analytics . orders ").unwrap(),
            ("analytics".to_string(), "orders".to_string())
        );
        assert!(split_schema_table("").is_err());
        assert!(split_schema_table(".orders").is_err());
        assert!(split_schema_table("analytics.").is_err());
    }

    #[test]
    fn rejects_unsafe_identifiers() {
        assert!(quote_identifier("").is_err());
        assert!(quote_identifier("   ").is_err());
        assert!(quote_identifier("or\"ders").is_err());
        assert!(quote_identifier("ord\0ers").is_err());
        assert!(quote_identifier("ord\ners").is_err());
        assert!(qualified("public", "bad\"name").is_err());
    }

    #[test]
    fn escapes_string_literals() {
        assert_eq!(string_literal("public").unwrap(), "'public'");
        assert_eq!(string_literal("sa'les").unwrap(), "'sa''les'");
        assert!(string_literal("bad\0value").is_err());
        assert!(string_literal("  ").is_err());
    }

    #[test]
    fn recognizes_read_only_statement_heads() {
        assert!(starts_with_read_keyword("SELECT version()"));
        assert!(starts_with_read_keyword("  \n select 1"));
        assert!(starts_with_read_keyword(
            "WITH recent AS (SELECT 1) SELECT * FROM recent"
        ));
        assert!(starts_with_read_keyword("(SELECT 1)"));
        assert!(!starts_with_read_keyword("INSERT INTO orders VALUES (1)"));
        assert!(!starts_with_read_keyword("DELETE FROM orders"));
        let line_comment = format!("{} draft\nSELECT 1", line_comment_prefix());
        assert!(starts_with_read_keyword(&line_comment));
        let block = format!("{} SELECT 1", block_comment("a"));
        assert!(starts_with_read_keyword(&block));
        let commented_write = format!("{} note\nDELETE FROM orders", line_comment_prefix());
        assert!(!starts_with_read_keyword(&commented_write));
    }
}

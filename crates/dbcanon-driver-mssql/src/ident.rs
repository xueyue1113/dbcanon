use dbcanon_types::DbCanonError;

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
        .any(|character| character == '\0' || character.is_control())
    {
        return Err(DbCanonError::InvalidInput(format!(
            "identifier cannot be quoted safely: {trimmed}"
        )));
    }
    Ok(format!("[{}]", trimmed.replace(']', "]]")))
}

pub fn qualified(schema: &str, object: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "{}.{}",
        quote_identifier(schema)?,
        quote_identifier(object)?
    ))
}

pub fn split_schema_table(name: &str) -> (String, String) {
    let trimmed = name.trim();
    if let Some((schema, table)) = trimmed.split_once('.') {
        let s = schema.trim().trim_matches(|c| matches!(c, '[' | ']' | '"'));
        let t = table.trim().trim_matches(|c| matches!(c, '[' | ']' | '"'));
        if !s.is_empty() && !t.is_empty() {
            return (s.to_string(), t.to_string());
        }
    }
    let t = trimmed.trim_matches(|c| matches!(c, '[' | ']' | '"'));
    ("dbo".to_string(), t.to_string())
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
    Ok(format!("N'{escaped}'"))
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

    #[test]
    fn quotes_bracket_identifiers_and_escapes_closing_bracket() {
        assert_eq!(quote_identifier("orders").unwrap(), "[orders]");
        assert_eq!(quote_identifier("bad]name").unwrap(), "[bad]]name]");
        assert_eq!(qualified("dbo", "orders").unwrap(), "[dbo].[orders]");
        assert!(quote_identifier("").is_err());
        assert!(quote_identifier("a\0b").is_err());
    }

    #[test]
    fn splits_schema_and_table_with_dbo_default() {
        assert_eq!(
            split_schema_table("orders"),
            ("dbo".to_string(), "orders".to_string())
        );
        assert_eq!(
            split_schema_table("[sales].[orders]"),
            ("sales".to_string(), "orders".to_string())
        );
    }

    #[test]
    fn formats_unicode_string_literals() {
        assert_eq!(string_literal("O'Brien").unwrap(), "N'O''Brien'");
        assert!(string_literal(" ").is_err());
    }

    #[test]
    fn recognizes_read_only_heads() {
        assert!(starts_with_read_keyword("SELECT TOP 10 * FROM [dbo].[t]"));
        assert!(starts_with_read_keyword(
            "WITH cte AS (SELECT 1 AS a) SELECT * FROM cte"
        ));
        assert!(!starts_with_read_keyword("EXEC sp_who2"));
        assert!(!starts_with_read_keyword(
            "INSERT INTO [dbo].[t] VALUES (1)"
        ));
        assert!(!starts_with_read_keyword("DROP TABLE [dbo].[t]"));
    }
}

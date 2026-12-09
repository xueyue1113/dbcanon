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

    fn line_comment_prefix() -> String {
        concat!("-", "-").to_string()
    }

    fn block_comment(body: &str) -> String {
        format!("{}{body}{}", concat!("/", "*"), BLOCK_COMMENT_END)
    }

    #[test]
    fn quotes_plain_identifiers() {
        assert_eq!(quote_identifier("orders").unwrap(), "`orders`");
        assert_eq!(
            quote_identifier(" order_refunds ").unwrap(),
            "`order_refunds`"
        );
        assert_eq!(
            qualified("sales", "v_monthly_sales").unwrap(),
            "`sales`.`v_monthly_sales`"
        );
    }

    #[test]
    fn rejects_identifiers_that_cannot_be_quoted() {
        assert!(quote_identifier("").is_err());
        assert!(quote_identifier("   ").is_err());
        assert!(quote_identifier("or`ders").is_err());
        assert!(quote_identifier("ord\0ers").is_err());
        assert!(quote_identifier("ord\ters").is_err());
        assert!(qualified("sales", "bad`name").is_err());
    }

    #[test]
    fn escapes_string_literals() {
        assert_eq!(string_literal("sales").unwrap(), "'sales'");
        assert_eq!(string_literal("sa'les").unwrap(), "'sa''les'");
        assert_eq!(string_literal("sa\\les").unwrap(), "'sa\\\\les'");
        assert_eq!(string_literal("a' OR 1=1").unwrap(), "'a'' OR 1=1'");
        assert!(string_literal("bad\0value").is_err());
    }

    #[test]
    fn recognizes_read_only_statement_heads() {
        assert!(starts_with_read_keyword("SELECT VERSION()"));
        assert!(starts_with_read_keyword("  \n select 1"));
        assert!(starts_with_read_keyword(
            "WITH recent AS (SELECT 1) SELECT * FROM recent"
        ));
        assert!(starts_with_read_keyword("(SELECT 1)"));
        assert!(!starts_with_read_keyword("INSERT INTO orders VALUES (1)"));
        assert!(!starts_with_read_keyword("DELETE FROM orders"));
        assert!(!starts_with_read_keyword("SHOW CREATE VIEW `sales`.`v`"));
        assert!(!starts_with_read_keyword(""));
    }

    #[test]
    fn skips_leading_comments_before_the_statement_head() {
        let line_comment = format!("{} draft metric\nSELECT 1", line_comment_prefix());
        assert!(starts_with_read_keyword(&line_comment));
        let block_lead = format!(
            "{} metric {} SELECT 1",
            concat!("/", "*"),
            BLOCK_COMMENT_END
        );
        assert!(starts_with_read_keyword(&block_lead));
        let two_blocks = format!(
            "{} {} with x as (select 1) select * from x",
            block_comment("a"),
            block_comment("b")
        );
        assert!(starts_with_read_keyword(&two_blocks));
        assert!(starts_with_read_keyword("# note\nSELECT 1"));
        assert_eq!(statement_head(&block_lead), "SELECT 1");
        assert_eq!(statement_head("SELECT 1"), "SELECT 1");
        let unterminated = format!("{} never closed", concat!("/", "*"));
        assert_eq!(statement_head(&unterminated), "");
        let unterminated_line = format!("{} never closed", line_comment_prefix());
        assert_eq!(statement_head(&unterminated_line), "");
        let commented_write = format!("{} note\nDELETE FROM orders", line_comment_prefix());
        assert!(!starts_with_read_keyword(&commented_write));
    }
}

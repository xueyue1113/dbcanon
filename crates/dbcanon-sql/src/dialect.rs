use std::fmt;

use dbcanon_types::DriverKind;
use sqlparser::ast::Statement;
use sqlparser::dialect::{
    ClickHouseDialect, Dialect, GenericDialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect,
    SQLiteDialect,
};
use sqlparser::parser::Parser;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SqlDialect {
    #[default]
    Sqlite,
    Mysql,
    Doris,
    StarRocks,
    Generic,
    PostgreSql,
    ClickHouse,
    Mssql,
}

impl SqlDialect {
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" => Ok(Self::Sqlite),
            "mysql" | "mariadb" => Ok(Self::Mysql),
            "doris" => Ok(Self::Doris),
            "starrocks" | "star-rocks" | "star_rocks" => Ok(Self::StarRocks),
            "generic" | "ansi" => Ok(Self::Generic),
            "postgres" | "postgresql" | "pg" => Ok(Self::PostgreSql),
            "clickhouse" | "ch" => Ok(Self::ClickHouse),
            "mssql" | "sqlserver" | "sql-server" | "sql_server" | "tsql" | "azuresql" => {
                Ok(Self::Mssql)
            }
            other => Err(format!("unsupported SQL dialect: {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
            Self::Doris => "doris",
            Self::StarRocks => "starrocks",
            Self::Generic => "generic",
            Self::PostgreSql => "postgresql",
            Self::ClickHouse => "clickhouse",
            Self::Mssql => "mssql",
        }
    }
    pub fn for_driver(kind: DriverKind) -> Self {
        match kind {
            DriverKind::Sqlite => Self::Sqlite,
            DriverKind::Mysql => Self::Mysql,
            DriverKind::Postgres => Self::PostgreSql,
            DriverKind::Doris => Self::Doris,
            DriverKind::StarRocks => Self::StarRocks,
            DriverKind::ClickHouse => Self::ClickHouse,
            DriverKind::Mssql => Self::Mssql,
        }
    }

    pub fn for_driver_name(kind: DriverKind) -> &'static str {
        Self::for_driver(kind).as_str()
    }

    pub fn parser_dialect(self) -> Box<dyn Dialect> {
        match self {
            Self::Sqlite => Box::new(SQLiteDialect {}),
            Self::Mysql => Box::new(MySqlDialect {}),
            Self::Doris | Self::StarRocks => Box::new(MySqlDialect {}),
            Self::Generic => Box::new(GenericDialect {}),
            Self::PostgreSql => Box::new(PostgreSqlDialect {}),
            Self::ClickHouse => Box::new(ClickHouseDialect {}),
            Self::Mssql => Box::new(MsSqlDialect {}),
        }
    }
}

pub fn parse_statements(text: &str, dialect: SqlDialect) -> Result<Vec<Statement>, String> {
    let prepared = normalize_for_parser(text, dialect);
    let parser_dialect = dialect.parser_dialect();
    Parser::parse_sql(parser_dialect.as_ref(), &prepared).map_err(|error| {
        let message = error.to_string();
        message
            .strip_prefix("sql parser error: ")
            .unwrap_or(&message)
            .to_string()
    })
}

pub fn is_parseable(sql: &str, dialect: SqlDialect) -> bool {
    let text = sql.trim();
    if text.is_empty() {
        return false;
    }
    parse_statements(text, dialect).is_ok()
}

pub fn normalize_for_parser(text: &str, dialect: SqlDialect) -> String {
    match dialect {
        SqlDialect::Mysql => space_line_comment_marker(text),
        SqlDialect::Doris | SqlDialect::StarRocks => {
            let comments = space_line_comment_marker(text);
            drop_ordering_before_set_operator(&comments)
        }
        _ => text.to_string(),
    }
}

fn space_line_comment_marker(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        if is_quote(current) {
            let end = skip_quoted(&chars, index);
            out.extend(&chars[index..end]);
            index = end;
            continue;
        }
        if current == '-'
            && chars.get(index + 1) == Some(&'-')
            && starts_line_comment(&chars, index)
        {
            out.push('-');
            out.push('-');
            index += 2;
            if let Some(marker) = chars.get(index).copied() {
                if !marker.is_whitespace() {
                    out.push(' ');
                }
            }
            while index < chars.len() && chars[index] != '\n' {
                out.push(chars[index]);
                index += 1;
            }
            continue;
        }
        if current == '/' && chars.get(index + 1) == Some(&'*') {
            let end = skip_block_comment(&chars, index);
            out.extend(&chars[index..end]);
            index = end;
            continue;
        }
        out.push(current);
        index += 1;
    }
    out
}

fn drop_ordering_before_set_operator(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let tokens = scan_tokens(&chars);
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        if !is_set_operator(token) {
            continue;
        }
        let mut ordering: Option<(usize, usize)> = None;
        let mut cursor = position;
        while cursor > 0 {
            cursor -= 1;
            let candidate = &tokens[cursor];
            if candidate.depth < token.depth {
                break;
            }
            if candidate.depth > token.depth || is_set_operator(candidate) {
                continue;
            }
            if candidate.word && candidate.text == "ORDER" {
                if let Some(next) = tokens.get(cursor + 1) {
                    if next.word && next.text == "BY" && next.depth == candidate.depth {
                        ordering = Some((candidate.start, token.start));
                    }
                }
            }
        }
        if let Some(range) = ordering {
            cuts.push(range);
        }
    }
    if cuts.is_empty() {
        return text.to_string();
    }
    let mut keep = vec![true; chars.len()];
    for (start, end) in cuts {
        for slot in keep.iter_mut().take(end).skip(start) {
            *slot = false;
        }
    }
    chars
        .iter()
        .zip(keep)
        .filter(|(_, kept)| *kept)
        .map(|(ch, _)| *ch)
        .collect()
}

#[derive(Debug)]
struct ScanToken {
    text: String,
    word: bool,
    start: usize,
    depth: usize,
}

fn scan_tokens(chars: &[char]) -> Vec<ScanToken> {
    let mut tokens: Vec<ScanToken> = Vec::new();
    let mut depth: usize = 0;
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        if is_quote(current) {
            index = skip_quoted(chars, index);
            continue;
        }
        if current == '-' && chars.get(index + 1) == Some(&'-') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if current == '/' && chars.get(index + 1) == Some(&'*') {
            index = skip_block_comment(chars, index);
            continue;
        }
        if current == '(' {
            tokens.push(ScanToken {
                text: "(".to_string(),
                word: false,
                start: index,
                depth,
            });
            depth += 1;
            index += 1;
            continue;
        }
        if current == ')' {
            depth = depth.saturating_sub(1);
            tokens.push(ScanToken {
                text: ")".to_string(),
                word: false,
                start: index,
                depth,
            });
            index += 1;
            continue;
        }
        if is_word_char(current) {
            let start = index;
            while index < chars.len() && is_word_char(chars[index]) {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            tokens.push(ScanToken {
                text: word.to_ascii_uppercase(),
                word: true,
                start,
                depth,
            });
            continue;
        }
        index += 1;
    }
    tokens
}

fn is_set_operator(token: &ScanToken) -> bool {
    token.word && matches!(token.text.as_str(), "UNION" | "INTERSECT" | "EXCEPT")
}

fn starts_line_comment(chars: &[char], index: usize) -> bool {
    match index
        .checked_sub(1)
        .and_then(|previous| chars.get(previous))
    {
        None => true,
        Some(previous) => previous.is_whitespace() || matches!(previous, '(' | ',' | ';'),
    }
}

fn is_quote(ch: char) -> bool {
    matches!(ch, '\'' | '"' | '`')
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn skip_quoted(chars: &[char], start: usize) -> usize {
    let quote = chars[start];
    let mut index = start + 1;
    while index < chars.len() {
        if chars[index] == '\\' && quote != '`' {
            index += 2;
            continue;
        }
        if chars[index] == quote {
            if chars.get(index + 1) == Some(&quote) {
                index += 2;
                continue;
            }
            return index + 1;
        }
        index += 1;
    }
    chars.len()
}

fn skip_block_comment(chars: &[char], start: usize) -> usize {
    let mut index = start + 2;
    while index + 1 < chars.len() {
        if chars[index] == '*' && chars[index + 1] == '/' {
            return index + 2;
        }
        index += 1;
    }
    chars.len()
}

impl fmt::Display for SqlDialect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_supported_dialects() {
        assert_eq!(
            SqlDialect::from_name(" SQLite ").unwrap(),
            SqlDialect::Sqlite
        );
        assert_eq!(SqlDialect::from_name("mysql").unwrap(), SqlDialect::Mysql);
        assert_eq!(SqlDialect::from_name("doris").unwrap(), SqlDialect::Doris);
        assert_eq!(
            SqlDialect::from_name("starrocks").unwrap(),
            SqlDialect::StarRocks
        );
        assert_eq!(
            SqlDialect::from_name("sqlserver").unwrap(),
            SqlDialect::Mssql
        );
        assert_eq!(
            SqlDialect::from_name("postgresql").unwrap(),
            SqlDialect::PostgreSql
        );
        assert_eq!(
            SqlDialect::from_name("generic").unwrap(),
            SqlDialect::Generic
        );
    }

    #[test]
    fn maps_every_registered_driver_to_its_dialect() {
        assert_eq!(
            SqlDialect::for_driver(DriverKind::Sqlite),
            SqlDialect::Sqlite
        );
        assert_eq!(SqlDialect::for_driver(DriverKind::Mysql), SqlDialect::Mysql);
        assert_eq!(
            SqlDialect::for_driver(DriverKind::Postgres),
            SqlDialect::PostgreSql
        );
        assert_eq!(SqlDialect::for_driver(DriverKind::Doris), SqlDialect::Doris);
        assert_eq!(SqlDialect::for_driver_name(DriverKind::Doris), "doris");
        assert_eq!(
            SqlDialect::for_driver(DriverKind::StarRocks),
            SqlDialect::StarRocks
        );
        assert_eq!(
            SqlDialect::for_driver_name(DriverKind::StarRocks),
            "starrocks"
        );
        assert_eq!(SqlDialect::for_driver(DriverKind::Mssql), SqlDialect::Mssql);
        assert_eq!(SqlDialect::for_driver_name(DriverKind::Mssql), "mssql");
        for kind in DriverKind::ALL {
            assert_eq!(
                SqlDialect::from_name(SqlDialect::for_driver_name(*kind)).unwrap(),
                SqlDialect::for_driver(*kind)
            );
        }
    }

    #[test]
    fn driver_dialect_keeps_doris_apart_from_mysql() {
        assert_ne!(
            SqlDialect::for_driver(DriverKind::Doris),
            SqlDialect::for_driver(DriverKind::Mysql)
        );
        assert_eq!(
            SqlDialect::for_driver(DriverKind::Doris).as_str(),
            DriverKind::Doris.as_str()
        );
    }

    #[test]
    fn rejects_unknown_dialect() {
        let err = SqlDialect::from_name("oracle").unwrap_err();
        assert!(err.contains("unsupported SQL dialect"));
    }

    #[test]
    fn select_statements_are_parseable_and_blank_is_not() {
        assert!(is_parseable(
            "SELECT id, amount FROM orders",
            SqlDialect::Sqlite
        ));
        assert!(!is_parseable("   ", SqlDialect::Sqlite));
        assert!(!is_parseable("SELECT FROM WHERE", SqlDialect::Sqlite));
    }

    #[test]
    fn line_comment_marker_gets_a_space_only_at_comment_position() {
        assert_eq!(
            normalize_for_parser("SELECT 1 --x\nFROM t", SqlDialect::Doris),
            "SELECT 1 -- x\nFROM t"
        );
        assert_eq!(
            normalize_for_parser("SELECT 1--2", SqlDialect::Doris),
            "SELECT 1--2"
        );
        assert_eq!(
            normalize_for_parser("SELECT '--x' FROM t", SqlDialect::Doris),
            "SELECT '--x' FROM t"
        );
    }

    #[test]
    fn view_definition_with_tight_line_comments_is_parseable() {
        let sql = "SELECT pt, sum(sale_amt) AS sale_amt FROM ads_shop group by pt\n--部门口径说明\nUNION ALL SELECT pt, sum(sale_amt) AS sale_amt FROM dwd_trade group by pt";
        assert!(normalize_for_parser(sql, SqlDialect::Doris).contains("-- 部门口径说明"));
        assert!(is_parseable(sql, SqlDialect::Doris));
        assert!(is_parseable(sql, SqlDialect::Mysql));
        assert!(is_parseable(sql, SqlDialect::Generic));
    }

    #[test]
    fn doris_drops_ordering_before_set_operator() {
        let sql = "WITH t AS (SELECT a FROM x ORDER BY a\nUNION\nSELECT a FROM y) SELECT * FROM t";
        let normalized = normalize_for_parser(sql, SqlDialect::Doris);
        assert!(!normalized.contains("ORDER BY"), "{normalized}");
        assert!(is_parseable(sql, SqlDialect::Doris));
        assert!(!is_parseable(sql, SqlDialect::Generic));
    }

    #[test]
    fn window_ordering_is_kept() {
        let sql = "SELECT SUM(a) OVER (ORDER BY d) AS s FROM x UNION SELECT SUM(a) AS s FROM y";
        let normalized = normalize_for_parser(sql, SqlDialect::Doris);
        assert!(normalized.contains("OVER (ORDER BY d)"), "{normalized}");
        assert!(is_parseable(sql, SqlDialect::Doris));
    }

    #[test]
    fn parse_errors_drop_the_parser_prefix() {
        let error = parse_statements("SELECT FROM WHERE", SqlDialect::Sqlite).unwrap_err();
        assert!(!error.starts_with("sql parser error"), "{error}");
        assert!(
            error.contains("Expected") || error.contains("found"),
            "{error}"
        );
    }
}

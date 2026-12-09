use std::fmt;

use dbcanon_types::DriverKind;
use sqlparser::dialect::{Dialect, GenericDialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect};
use sqlparser::parser::Parser;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SqlDialect {
    #[default]
    Sqlite,
    Mysql,
    Doris,
    Generic,
    PostgreSql,
}

impl SqlDialect {
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" => Ok(Self::Sqlite),
            "mysql" | "mariadb" => Ok(Self::Mysql),
            "doris" => Ok(Self::Doris),
            "generic" | "ansi" => Ok(Self::Generic),
            "postgres" | "postgresql" | "pg" => Ok(Self::PostgreSql),
            other => Err(format!("unsupported SQL dialect: {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
            Self::Doris => "doris",
            Self::Generic => "generic",
            Self::PostgreSql => "postgresql",
        }
    }
    pub fn for_driver(kind: DriverKind) -> Self {
        match kind {
            DriverKind::Sqlite => Self::Sqlite,
            DriverKind::Mysql => Self::Mysql,
            DriverKind::Postgres => Self::PostgreSql,
            DriverKind::Doris => Self::Doris,
        }
    }

    pub fn for_driver_name(kind: DriverKind) -> &'static str {
        Self::for_driver(kind).as_str()
    }

    pub fn parser_dialect(self) -> Box<dyn Dialect> {
        match self {
            Self::Sqlite => Box::new(SQLiteDialect {}),
            Self::Mysql => Box::new(MySqlDialect {}),
            Self::Doris => Box::new(MySqlDialect {}),
            Self::Generic => Box::new(GenericDialect {}),
            Self::PostgreSql => Box::new(PostgreSqlDialect {}),
        }
    }
}

pub fn is_parseable(sql: &str, dialect: SqlDialect) -> bool {
    let text = sql.trim();
    if text.is_empty() {
        return false;
    }
    let parsed = dialect.parser_dialect();
    Parser::parse_sql(parsed.as_ref(), text).is_ok()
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
}

use dbcanon_types::DbCanonError;

use crate::ident::{qualified, quote_identifier, string_literal};

pub const TEST_SQL: &str = "SELECT VERSION()";
pub const CONNECTION_ID_SQL: &str = "SELECT CONNECTION_ID()";

pub fn kill_query_sql(connection_id: u64) -> String {
    format!("KILL QUERY {connection_id}")
}

pub fn catalog_tables_sql(database: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT t.TABLE_NAME, t.TABLE_TYPE, t.TABLE_COMMENT \
         FROM information_schema.tables AS t \
         WHERE t.TABLE_SCHEMA = {} \
         ORDER BY t.TABLE_NAME",
        string_literal(database)?
    ))
}

pub fn catalog_columns_sql(database: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT c.TABLE_NAME, c.COLUMN_NAME, c.DATA_TYPE, c.IS_NULLABLE, c.COLUMN_COMMENT \
         FROM information_schema.columns AS c \
         WHERE c.TABLE_SCHEMA = {} \
         ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION",
        string_literal(database)?
    ))
}

pub fn schema_exists_sql(database: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT COUNT(*) FROM information_schema.schemata WHERE SCHEMA_NAME = {}",
        string_literal(database)?
    ))
}

pub fn catalog_foreign_keys_sql(database: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT kcu.TABLE_NAME, kcu.COLUMN_NAME, kcu.REFERENCED_TABLE_NAME, kcu.REFERENCED_COLUMN_NAME, kcu.CONSTRAINT_NAME \
         FROM information_schema.key_column_usage AS kcu \
         JOIN information_schema.referential_constraints AS rc \
           ON rc.CONSTRAINT_SCHEMA = kcu.CONSTRAINT_SCHEMA \
          AND rc.TABLE_NAME = kcu.TABLE_NAME \
          AND rc.CONSTRAINT_NAME = kcu.CONSTRAINT_NAME \
         WHERE kcu.TABLE_SCHEMA = {} \
           AND kcu.REFERENCED_COLUMN_NAME IS NOT NULL \
         ORDER BY kcu.TABLE_NAME, kcu.CONSTRAINT_NAME, kcu.ORDINAL_POSITION",
        string_literal(database)?
    ))
}

pub fn views_sql(database: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT v.TABLE_NAME, v.VIEW_DEFINITION \
         FROM information_schema.views AS v \
         WHERE v.TABLE_SCHEMA = {} \
         ORDER BY v.TABLE_NAME",
        string_literal(database)?
    ))
}

pub fn show_create_view_sql(database: &str, view: &str) -> Result<String, DbCanonError> {
    Ok(format!("SHOW CREATE VIEW {}", qualified(database, view)?))
}

pub fn table_kind_sql(database: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT t.TABLE_TYPE FROM information_schema.tables AS t \
         WHERE t.TABLE_SCHEMA = {} AND t.TABLE_NAME = {}",
        string_literal(database)?,
        string_literal(table)?
    ))
}

pub fn table_columns_sql(database: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT c.COLUMN_NAME, c.DATA_TYPE FROM information_schema.columns AS c \
         WHERE c.TABLE_SCHEMA = {} AND c.TABLE_NAME = {} \
         ORDER BY c.ORDINAL_POSITION",
        string_literal(database)?,
        string_literal(table)?
    ))
}

pub fn row_count_sql(database: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT COUNT(*) FROM {}",
        qualified(database, table)?
    ))
}

pub fn column_aggregate_sql(
    database: &str,
    table: &str,
    column: &str,
    include_bounds: bool,
) -> Result<String, DbCanonError> {
    let column = quote_identifier(column)?;
    let target = qualified(database, table)?;
    if include_bounds {
        Ok(format!(
            "SELECT COUNT({column}), COUNT(DISTINCT {column}), \
             CAST(MIN({column}) AS STRING), CAST(MAX({column}) AS STRING) FROM {target}"
        ))
    } else {
        Ok(format!(
            "SELECT COUNT({column}), COUNT(DISTINCT {column}) FROM {target}"
        ))
    }
}

pub fn column_enum_sql(
    database: &str,
    table: &str,
    column: &str,
    limit: u32,
) -> Result<String, DbCanonError> {
    let column = quote_identifier(column)?;
    let target = qualified(database, table)?;
    let limit = limit.saturating_add(1);
    Ok(format!(
        "SELECT CAST({column} AS STRING), COUNT(*) FROM {target} WHERE {column} IS NOT NULL \
         GROUP BY {column} ORDER BY COUNT(*) DESC, 1 LIMIT {limit}"
    ))
}

pub fn supports_bounds(data_type: &str) -> bool {
    let lowered = data_type.trim().to_ascii_lowercase();
    let base = lowered.split(['(', ' ', '<']).next().unwrap_or("");
    matches!(
        base,
        "tinyint"
            | "smallint"
            | "int"
            | "integer"
            | "bigint"
            | "largeint"
            | "float"
            | "double"
            | "decimal"
            | "decimalv2"
            | "decimalv3"
            | "date"
            | "datev2"
            | "datetime"
            | "datetimev2"
            | "char"
            | "varchar"
            | "string"
            | "text"
            | "boolean"
            | "bool"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_lightweight_test_statement() {
        assert_eq!(TEST_SQL, "SELECT VERSION()");
        assert_eq!(CONNECTION_ID_SQL, "SELECT CONNECTION_ID()");
    }

    #[test]
    fn builds_a_numeric_kill_query_statement() {
        assert_eq!(kill_query_sql(1234), "KILL QUERY 1234");
        assert_eq!(kill_query_sql(u64::MAX), "KILL QUERY 18446744073709551615");
    }

    #[test]
    fn builds_catalog_table_and_column_statements_with_stable_order() {
        let tables = catalog_tables_sql("sales").unwrap();
        assert!(tables.contains("FROM information_schema.tables"));
        assert!(tables.contains("WHERE t.TABLE_SCHEMA = 'sales'"));
        assert!(tables.contains("t.TABLE_NAME, t.TABLE_TYPE, t.TABLE_COMMENT"));
        assert!(tables.ends_with("ORDER BY t.TABLE_NAME"));
        assert!(!tables.contains("SELECT *"));

        let columns = catalog_columns_sql("sales").unwrap();
        assert!(columns.contains("FROM information_schema.columns"));
        assert!(columns.contains("c.DATA_TYPE"));
        assert!(columns.contains("c.IS_NULLABLE"));
        assert!(columns.contains("c.COLUMN_COMMENT"));
        assert!(columns.ends_with("ORDER BY c.TABLE_NAME, c.ORDINAL_POSITION"));
        assert!(!columns.contains("SELECT *"));

        assert_eq!(
            schema_exists_sql("sales").unwrap(),
            "SELECT COUNT(*) FROM information_schema.schemata WHERE SCHEMA_NAME = 'sales'"
        );
    }

    #[test]
    fn escapes_schema_in_catalog_statements() {
        let tables = catalog_tables_sql("sa'les").unwrap();
        assert!(tables.contains("WHERE t.TABLE_SCHEMA = 'sa''les'"));
        assert!(views_sql("sa'les").unwrap().contains("'sa''les'"));
        assert!(table_kind_sql("sales", "or'ders")
            .unwrap()
            .contains("AND t.TABLE_NAME = 'or''ders'"));
    }

    #[test]
    fn builds_view_routine_statements() {
        let views = views_sql("sales").unwrap();
        assert!(views.contains("FROM information_schema.views"));
        assert!(views.contains("v.VIEW_DEFINITION"));
        assert!(views.ends_with("ORDER BY v.TABLE_NAME"));
        assert_eq!(
            show_create_view_sql("sales", "v_monthly_sales").unwrap(),
            "SHOW CREATE VIEW `sales`.`v_monthly_sales`"
        );
    }

    #[test]
    fn builds_whitelisted_profile_statements() {
        assert_eq!(
            table_kind_sql("sales", "orders").unwrap(),
            "SELECT t.TABLE_TYPE FROM information_schema.tables AS t \
             WHERE t.TABLE_SCHEMA = 'sales' AND t.TABLE_NAME = 'orders'"
        );
        assert_eq!(
            table_columns_sql("sales", "orders").unwrap(),
            "SELECT c.COLUMN_NAME, c.DATA_TYPE FROM information_schema.columns AS c \
             WHERE c.TABLE_SCHEMA = 'sales' AND c.TABLE_NAME = 'orders' \
             ORDER BY c.ORDINAL_POSITION"
        );
        assert_eq!(
            row_count_sql("sales", "orders").unwrap(),
            "SELECT COUNT(*) FROM `sales`.`orders`"
        );
        assert_eq!(
            column_aggregate_sql("sales", "orders", "amount", false).unwrap(),
            "SELECT COUNT(`amount`), COUNT(DISTINCT `amount`) FROM `sales`.`orders`"
        );
        assert_eq!(
            column_aggregate_sql("sales", "orders", "amount", true).unwrap(),
            "SELECT COUNT(`amount`), COUNT(DISTINCT `amount`), \
             CAST(MIN(`amount`) AS STRING), CAST(MAX(`amount`) AS STRING) FROM `sales`.`orders`"
        );
        assert!(column_aggregate_sql("sales", "orders", "amount", false)
            .unwrap()
            .contains("COUNT(DISTINCT"));
        assert!(!column_aggregate_sql("sales", "orders", "amount", false)
            .unwrap()
            .contains("SELECT *"));
    }

    #[test]
    fn rejects_unsafe_identifiers_in_profile_statements() {
        assert!(row_count_sql("sales", "orders`; DROP TABLE x").is_err());
        assert!(column_aggregate_sql("sales", "orders", "amount`", true).is_err());
        assert!(table_columns_sql("sales", "  ").is_err());
    }

    #[test]
    fn classifies_types_that_support_bounds() {
        assert!(supports_bounds("varchar(64)"));
        assert!(supports_bounds("datetime"));
        assert!(supports_bounds("decimalv3(18, 2)"));
        assert!(supports_bounds("largeint"));
        assert!(supports_bounds("STRING"));
        assert!(!supports_bounds("array<int>"));
        assert!(!supports_bounds("bitmap"));
        assert!(!supports_bounds("hll"));
        assert!(!supports_bounds("json"));
        assert!(!supports_bounds(""));
    }
}

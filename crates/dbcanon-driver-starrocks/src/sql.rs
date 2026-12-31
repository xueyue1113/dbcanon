use dbcanon_types::DbCanonError;

use crate::ident::{qualified, quote_identifier, string_literal};

pub const TEST_SQL: &str = "SELECT CURRENT_VERSION()";
pub const TEST_FALLBACK_SQL: &str = "SELECT VERSION()";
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

pub fn catalog_materialized_views_sql(database: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT mv.TABLE_NAME, mv.MATERIALIZED_VIEW_DEFINITION \
         FROM information_schema.materialized_views AS mv \
         WHERE mv.TABLE_SCHEMA = {} \
         ORDER BY mv.TABLE_NAME",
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

pub fn show_create_table_sql(database: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!("SHOW CREATE TABLE {}", qualified(database, table)?))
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
    dbcanon_driver::bounds_allowed(data_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_catalog_and_mv_sql() {
        assert!(catalog_tables_sql("analytics")
            .unwrap()
            .contains("information_schema.tables"));
        assert!(catalog_materialized_views_sql("analytics")
            .unwrap()
            .contains("information_schema.materialized_views"));
        assert_eq!(
            show_create_table_sql("analytics", "orders").unwrap(),
            "SHOW CREATE TABLE `analytics`.`orders`"
        );
        assert_eq!(kill_query_sql(42), "KILL QUERY 42");
    }

    #[test]
    fn builds_profile_aggregates() {
        let agg = column_aggregate_sql("analytics", "orders", "amount", true).unwrap();
        assert!(agg.contains("MIN(`amount`)"));
        let e = column_enum_sql("analytics", "orders", "status", 10).unwrap();
        assert!(e.contains("LIMIT 11"));
    }
}

use dbcanon_types::DbCanonError;

use crate::ident::{qualified, quote_identifier, string_literal};

pub const TEST_SQL: &str = "SELECT version()";

pub fn database_exists_sql(database: &str) -> Result<String, DbCanonError> {
    let db = string_literal(database)?;
    Ok(format!(
        "SELECT count() FROM system.databases WHERE name = {db}"
    ))
}

pub fn catalog_tables_sql(database: &str) -> Result<String, DbCanonError> {
    let db = string_literal(database)?;
    Ok(format!(
        "SELECT name, engine, comment \
         FROM system.tables \
         WHERE database = {db} AND is_temporary = 0 \
         ORDER BY name ASC"
    ))
}

pub fn catalog_columns_sql(database: &str) -> Result<String, DbCanonError> {
    let db = string_literal(database)?;
    Ok(format!(
        "SELECT table, name, type, is_in_primary_key, comment \
         FROM system.columns \
         WHERE database = {db} \
         ORDER BY table ASC, position ASC"
    ))
}

pub fn routines_sql(database: &str) -> Result<String, DbCanonError> {
    let db = string_literal(database)?;
    Ok(format!(
        "SELECT name, engine, create_table_query \
         FROM system.tables \
         WHERE database = {db} AND engine IN ('View', 'MaterializedView') AND is_temporary = 0 \
         ORDER BY name ASC"
    ))
}

pub fn table_columns_sql(database: &str, table: &str) -> Result<String, DbCanonError> {
    let db = string_literal(database)?;
    let tbl = string_literal(table)?;
    Ok(format!(
        "SELECT name, type \
         FROM system.columns \
         WHERE database = {db} AND table = {tbl} \
         ORDER BY position ASC"
    ))
}

pub fn column_profile_sql(
    database: &str,
    table: &str,
    column: &str,
    include_bounds: bool,
) -> Result<String, DbCanonError> {
    let target = qualified(database, table)?;
    let col = quote_identifier(column)?;
    if include_bounds {
        Ok(format!(
            "SELECT count(), count({col}), uniqExact({col}), \
             if(count({col}) > 0, toString(min({col})), NULL), \
             if(count({col}) > 0, toString(max({col})), NULL) \
             FROM {target}"
        ))
    } else {
        Ok(format!(
            "SELECT count(), count({col}), uniqExact({col}), NULL, NULL \
             FROM {target}"
        ))
    }
}

pub fn column_enum_sql(
    database: &str,
    table: &str,
    column: &str,
    threshold: u32,
) -> Result<String, DbCanonError> {
    let target = qualified(database, table)?;
    let col = quote_identifier(column)?;
    let limit = u64::from(threshold).saturating_add(1);
    Ok(format!(
        "SELECT toString({col}) AS val, count() AS cnt \
         FROM {target} \
         WHERE isNotNull({col}) \
         GROUP BY val \
         ORDER BY cnt DESC, val ASC \
         LIMIT {limit}"
    ))
}

pub fn kill_query_sql(query_id: &str) -> Result<String, DbCanonError> {
    let id = string_literal(query_id)?;
    Ok(format!("KILL QUERY WHERE query_id = {id} ASYNC"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_system_catalog_and_profile_queries() {
        let tables = catalog_tables_sql("analytics").unwrap();
        assert!(tables.contains("system.tables"));
        assert!(tables.contains("database = 'analytics'"));

        let cols = catalog_columns_sql("analytics").unwrap();
        assert!(cols.contains("system.columns"));
        assert!(cols.contains("is_in_primary_key"));

        let profile = column_profile_sql("analytics", "events", "amount", true).unwrap();
        assert!(profile.contains("uniqExact(`amount`)"));
        assert!(profile.contains("toString(min(`amount`))"));
        assert!(profile.contains("FROM `analytics`.`events`"));

        let enum_sql = column_enum_sql("analytics", "events", "status", 20).unwrap();
        assert!(enum_sql.contains("LIMIT 21"));
    }
}

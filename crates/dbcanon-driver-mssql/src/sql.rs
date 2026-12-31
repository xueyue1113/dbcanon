use dbcanon_types::DbCanonError;

use crate::ident::{qualified, quote_identifier, string_literal};

pub const TEST_SQL: &str = "SELECT 1 AS ok";
pub const VERSION_SQL: &str = "SELECT CAST(SERVERPROPERTY('ProductVersion') AS NVARCHAR(128))";

pub fn catalog_tables_sql() -> String {
    "SELECT s.name, o.name, o.type, CAST(ep.value AS NVARCHAR(MAX)) \
     FROM sys.objects AS o \
     JOIN sys.schemas AS s ON s.schema_id = o.schema_id \
     LEFT JOIN sys.extended_properties AS ep \
       ON ep.major_id = o.object_id AND ep.minor_id = 0 AND ep.class = 1 AND ep.name = N'MS_Description' \
     WHERE o.type IN ('U', 'V') \
       AND o.is_ms_shipped = 0 \
       AND s.name NOT IN (N'sys', N'INFORMATION_SCHEMA') \
     ORDER BY s.name, o.name"
        .to_string()
}

pub fn catalog_columns_sql() -> String {
    "SELECT s.name, o.name, c.name, ty.name, c.is_nullable, \
       CAST(ep.value AS NVARCHAR(MAX)), \
       CAST(CASE WHEN pk.column_id IS NOT NULL THEN 1 ELSE 0 END AS INT), \
       CAST(CASE WHEN uq.column_id IS NOT NULL THEN 1 ELSE 0 END AS INT) \
     FROM sys.objects AS o \
     JOIN sys.schemas AS s ON s.schema_id = o.schema_id \
     JOIN sys.columns AS c ON c.object_id = o.object_id \
     JOIN sys.types AS ty ON ty.user_type_id = c.user_type_id \
     LEFT JOIN sys.extended_properties AS ep \
       ON ep.major_id = o.object_id AND ep.minor_id = c.column_id AND ep.class = 1 AND ep.name = N'MS_Description' \
     LEFT JOIN ( \
       SELECT DISTINCT ic.object_id, ic.column_id \
       FROM sys.indexes AS i \
       JOIN sys.index_columns AS ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
       WHERE i.is_primary_key = 1 \
     ) AS pk ON pk.object_id = c.object_id AND pk.column_id = c.column_id \
     LEFT JOIN ( \
       SELECT DISTINCT ic.object_id, ic.column_id \
       FROM sys.indexes AS i \
       JOIN sys.index_columns AS ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
       WHERE i.is_unique = 1 OR i.is_unique_constraint = 1 \
     ) AS uq ON uq.object_id = c.object_id AND uq.column_id = c.column_id \
     WHERE o.type IN ('U', 'V') \
       AND o.is_ms_shipped = 0 \
       AND s.name NOT IN (N'sys', N'INFORMATION_SCHEMA') \
     ORDER BY s.name, o.name, c.column_id"
        .to_string()
}

pub fn catalog_foreign_keys_sql() -> String {
    "SELECT fs.name, ft.name, fc.name, rs.name, rt.name, rc.name, fk.name \
     FROM sys.foreign_keys AS fk \
     JOIN sys.foreign_key_columns AS fkc ON fkc.constraint_object_id = fk.object_id \
     JOIN sys.tables AS ft ON ft.object_id = fkc.parent_object_id \
     JOIN sys.schemas AS fs ON fs.schema_id = ft.schema_id \
     JOIN sys.columns AS fc ON fc.object_id = fkc.parent_object_id AND fc.column_id = fkc.parent_column_id \
     JOIN sys.tables AS rt ON rt.object_id = fkc.referenced_object_id \
     JOIN sys.schemas AS rs ON rs.schema_id = rt.schema_id \
     JOIN sys.columns AS rc ON rc.object_id = fkc.referenced_object_id AND rc.column_id = fkc.referenced_column_id \
     WHERE ft.is_ms_shipped = 0 \
     ORDER BY fs.name, ft.name, fk.name, fkc.constraint_column_id"
        .to_string()
}

pub fn views_sql() -> String {
    "SELECT s.name, v.name, m.definition \
     FROM sys.views AS v \
     JOIN sys.schemas AS s ON s.schema_id = v.schema_id \
     LEFT JOIN sys.sql_modules AS m ON m.object_id = v.object_id \
     WHERE v.is_ms_shipped = 0 \
       AND s.name NOT IN (N'sys', N'INFORMATION_SCHEMA') \
     ORDER BY s.name, v.name"
        .to_string()
}

pub fn table_exists_sql(schema: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT o.type FROM sys.objects AS o \
         JOIN sys.schemas AS s ON s.schema_id = o.schema_id \
         WHERE o.type IN ('U', 'V') AND s.name = {} AND o.name = {}",
        string_literal(schema)?,
        string_literal(table)?
    ))
}

pub fn table_columns_sql(schema: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT c.name, ty.name FROM sys.objects AS o \
         JOIN sys.schemas AS s ON s.schema_id = o.schema_id \
         JOIN sys.columns AS c ON c.object_id = o.object_id \
         JOIN sys.types AS ty ON ty.user_type_id = c.user_type_id \
         WHERE o.type IN ('U', 'V') AND s.name = {} AND o.name = {} \
         ORDER BY c.column_id",
        string_literal(schema)?,
        string_literal(table)?
    ))
}

pub fn row_count_sql(schema: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT CAST(COUNT_BIG(*) AS BIGINT) FROM {}",
        qualified(schema, table)?
    ))
}

pub fn column_aggregate_sql(
    schema: &str,
    table: &str,
    column: &str,
    include_bounds: bool,
) -> Result<String, DbCanonError> {
    let column = quote_identifier(column)?;
    let target = qualified(schema, table)?;
    if include_bounds {
        Ok(format!(
            "SELECT CAST(COUNT_BIG({column}) AS BIGINT), CAST(COUNT_BIG(DISTINCT {column}) AS BIGINT), \
             CAST(MIN({column}) AS NVARCHAR(256)), CAST(MAX({column}) AS NVARCHAR(256)) FROM {target}"
        ))
    } else {
        Ok(format!(
            "SELECT CAST(COUNT_BIG({column}) AS BIGINT), CAST(COUNT_BIG(DISTINCT {column}) AS BIGINT) FROM {target}"
        ))
    }
}

pub fn column_enum_sql(
    schema: &str,
    table: &str,
    column: &str,
    limit: u32,
) -> Result<String, DbCanonError> {
    let column = quote_identifier(column)?;
    let target = qualified(schema, table)?;
    let limit = limit.saturating_add(1);
    Ok(format!(
        "SELECT TOP {limit} CAST({column} AS NVARCHAR(256)), CAST(COUNT_BIG(*) AS BIGINT) \
         FROM {target} WHERE {column} IS NOT NULL \
         GROUP BY {column} ORDER BY COUNT_BIG(*) DESC, 1"
    ))
}

pub fn supports_bounds(data_type: &str) -> bool {
    dbcanon_driver::bounds_allowed(data_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_sys_metadata_queries_with_ms_description() {
        let tables = catalog_tables_sql();
        assert!(tables.contains("sys.objects"));
        assert!(tables.contains("MS_Description"));
        let cols = catalog_columns_sql();
        assert!(cols.contains("sys.columns"));
        assert!(cols.contains("is_primary_key"));
        assert!(catalog_foreign_keys_sql().contains("sys.foreign_keys"));
        assert!(views_sql().contains("sys.sql_modules"));
    }

    #[test]
    fn builds_top_and_count_big_profile_queries() {
        assert_eq!(
            row_count_sql("dbo", "orders").unwrap(),
            "SELECT CAST(COUNT_BIG(*) AS BIGINT) FROM [dbo].[orders]"
        );
        let enum_sql = column_enum_sql("sales", "orders", "status", 10).unwrap();
        assert!(enum_sql.starts_with("SELECT TOP 11 "));
        assert!(enum_sql.contains("[sales].[orders]"));
    }
}

use dbcanon_types::DbCanonError;

use crate::ident::{qualified, quote_identifier, string_literal};

pub const TEST_SQL: &str = "SELECT version()";
pub const BACKEND_PID_SQL: &str = "SELECT pg_backend_pid()";
pub const CANCEL_BACKEND_SQL: &str = "SELECT pg_cancel_backend($1)";
pub const BEGIN_READ_ONLY_SQL: &str = "BEGIN READ ONLY";
pub const ROLLBACK_SQL: &str = "ROLLBACK";

pub const CATALOG_TABLES_SQL: &str =
    "SELECT n.nspname, c.relname, c.relkind::text, pg_catalog.obj_description(c.oid, 'pg_class') \
     FROM pg_catalog.pg_class AS c \
     JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') \
       AND n.nspname NOT LIKE 'pg_%' \
       AND c.relkind IN ('r', 'p', 'f', 'v', 'm') \
     ORDER BY n.nspname, c.relname";

pub const CATALOG_COLUMNS_SQL: &str = "SELECT n.nspname, c.relname, a.attname, \
            pg_catalog.format_type(a.atttypid, a.atttypmod), \
            NOT a.attnotnull, \
            pg_catalog.col_description(c.oid, a.attnum) \
     FROM pg_catalog.pg_attribute AS a \
     JOIN pg_catalog.pg_class AS c ON c.oid = a.attrelid \
     JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
     WHERE a.attnum > 0 \
       AND NOT a.attisdropped \
       AND n.nspname NOT IN ('pg_catalog', 'information_schema') \
       AND n.nspname NOT LIKE 'pg_%' \
       AND c.relkind IN ('r', 'p', 'f', 'v', 'm') \
     ORDER BY n.nspname, c.relname, a.attnum";

pub const CATALOG_INDEXES_SQL: &str = "SELECT n.nspname, c.relname, a.attname, i.indisprimary, \
            (i.indisunique AND i.indnkeyatts = 1) \
     FROM pg_catalog.pg_index AS i \
     JOIN pg_catalog.pg_class AS c ON c.oid = i.indrelid \
     JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
     CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k(attnum, ord) \
     JOIN pg_catalog.pg_attribute AS a ON a.attrelid = c.oid AND a.attnum = k.attnum \
     WHERE (i.indisprimary OR (i.indisunique AND i.indnkeyatts = 1)) \
       AND k.ord <= i.indnkeyatts \
       AND n.nspname NOT IN ('pg_catalog', 'information_schema') \
       AND n.nspname NOT LIKE 'pg_%' \
       AND c.relkind IN ('r', 'p', 'f', 'v', 'm') \
     ORDER BY n.nspname, c.relname, a.attnum";

pub const CATALOG_FOREIGN_KEYS_SQL: &str = "SELECT n.nspname, c.relname, a.attname, fn.nspname, fc.relname, fa.attname, con.conname \
            FROM pg_catalog.pg_constraint AS con \
            JOIN pg_catalog.pg_class AS c ON c.oid = con.conrelid \
            JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
            JOIN pg_catalog.pg_class AS fc ON fc.oid = con.confrelid \
            JOIN pg_catalog.pg_namespace AS fn ON fn.oid = fc.relnamespace \
            CROSS JOIN LATERAL unnest(con.conkey, con.confkey) WITH ORDINALITY AS k(att, fatt, ord) \
            JOIN pg_catalog.pg_attribute AS a ON a.attrelid = c.oid AND a.attnum = k.att \
            JOIN pg_catalog.pg_attribute AS fa ON fa.attrelid = fc.oid AND fa.attnum = k.fatt \
            WHERE con.contype = 'f' \
              AND NOT a.attisdropped AND NOT fa.attisdropped \
              AND n.nspname NOT IN ('pg_catalog', 'information_schema') \
              AND n.nspname NOT LIKE 'pg_%' \
              AND fn.nspname NOT IN ('pg_catalog', 'information_schema') \
              AND fn.nspname NOT LIKE 'pg_%' \
            ORDER BY n.nspname, c.relname, con.conname, k.ord";

pub const VIEWS_SQL: &str =
    "SELECT n.nspname, c.relname, c.relkind::text, pg_catalog.pg_get_viewdef(c.oid, true) \
     FROM pg_catalog.pg_class AS c \
     JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
     WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') \
       AND n.nspname NOT LIKE 'pg_%' \
       AND c.relkind IN ('v', 'm') \
     ORDER BY n.nspname, c.relname";

pub fn table_kind_sql(schema: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT c.relkind::text \
         FROM pg_catalog.pg_class AS c \
         JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
         WHERE n.nspname = {} AND c.relname = {} \
           AND c.relkind IN ('r', 'p', 'f', 'v', 'm')",
        string_literal(schema)?,
        string_literal(table)?
    ))
}

pub fn table_columns_sql(schema: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT a.attname, pg_catalog.format_type(a.atttypid, a.atttypmod) \
         FROM pg_catalog.pg_attribute AS a \
         JOIN pg_catalog.pg_class AS c ON c.oid = a.attrelid \
         JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace \
         WHERE a.attnum > 0 AND NOT a.attisdropped \
           AND n.nspname = {} AND c.relname = {} \
         ORDER BY a.attnum",
        string_literal(schema)?,
        string_literal(table)?
    ))
}

pub fn row_count_sql(schema: &str, table: &str) -> Result<String, DbCanonError> {
    Ok(format!(
        "SELECT COUNT(*) FROM {}",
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
            "SELECT COUNT({column}), COUNT(DISTINCT {column}), \
             MIN({column})::text, MAX({column})::text FROM {target}"
        ))
    } else {
        Ok(format!(
            "SELECT COUNT({column}), COUNT(DISTINCT {column}) FROM {target}"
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
        "SELECT {column}::text, COUNT(*) FROM {target} WHERE {column} IS NOT NULL \
         GROUP BY {column} ORDER BY COUNT(*) DESC, 1 LIMIT {limit}"
    ))
}

pub fn supports_bounds(data_type: &str) -> bool {
    let lowered = data_type.trim().to_ascii_lowercase();
    if lowered.is_empty() || lowered.ends_with("[]") {
        return false;
    }
    let base = lowered.split(['(', '[']).next().unwrap_or("").trim();
    matches!(
        base,
        "smallint"
            | "integer"
            | "int"
            | "int2"
            | "int4"
            | "int8"
            | "bigint"
            | "real"
            | "float4"
            | "float8"
            | "double precision"
            | "numeric"
            | "decimal"
            | "money"
            | "oid"
            | "date"
            | "time"
            | "time without time zone"
            | "time with time zone"
            | "timetz"
            | "timestamp"
            | "timestamp without time zone"
            | "timestamp with time zone"
            | "timestamptz"
            | "character varying"
            | "varchar"
            | "character"
            | "char"
            | "bpchar"
            | "text"
            | "citext"
            | "name"
            | "uuid"
            | "boolean"
            | "bool"
            | "inet"
            | "cidr"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_session_and_cancel_statements() {
        assert_eq!(TEST_SQL, "SELECT version()");
        assert_eq!(BACKEND_PID_SQL, "SELECT pg_backend_pid()");
        assert_eq!(CANCEL_BACKEND_SQL, "SELECT pg_cancel_backend($1)");
        assert_eq!(BEGIN_READ_ONLY_SQL, "BEGIN READ ONLY");
        assert_eq!(ROLLBACK_SQL, "ROLLBACK");
    }

    #[test]
    fn catalog_queries_exclude_system_schemas_and_order_deterministically() {
        assert!(CATALOG_TABLES_SQL.contains("nspname NOT IN ('pg_catalog', 'information_schema')"));
        assert!(CATALOG_TABLES_SQL.contains("nspname NOT LIKE 'pg_%'"));
        assert!(CATALOG_TABLES_SQL.contains("obj_description"));
        assert!(CATALOG_TABLES_SQL.ends_with("ORDER BY n.nspname, c.relname"));
        assert!(CATALOG_COLUMNS_SQL.contains("format_type"));
        assert!(CATALOG_COLUMNS_SQL.contains("col_description"));
        assert!(CATALOG_INDEXES_SQL.contains("indisprimary"));
        assert!(CATALOG_INDEXES_SQL.contains("indisunique AND i.indnkeyatts = 1"));
        assert!(VIEWS_SQL.contains("pg_get_viewdef(c.oid, true)"));
    }

    #[test]
    fn builds_whitelisted_profile_statements_with_text_bounds() {
        assert_eq!(
            row_count_sql("analytics", "orders").unwrap(),
            "SELECT COUNT(*) FROM \"analytics\".\"orders\""
        );
        assert_eq!(
            column_aggregate_sql("public", "orders", "amount", true).unwrap(),
            "SELECT COUNT(\"amount\"), COUNT(DISTINCT \"amount\"), \
             MIN(\"amount\")::text, MAX(\"amount\")::text FROM \"public\".\"orders\""
        );
        assert_eq!(
            column_aggregate_sql("analytics", "orders", "amount", false).unwrap(),
            "SELECT COUNT(\"amount\"), COUNT(DISTINCT \"amount\") FROM \"analytics\".\"orders\""
        );
    }

    #[test]
    fn rejects_unsafe_identifiers_in_profile_statements() {
        assert!(row_count_sql("public", "orders\"; DROP TABLE x").is_err());
        assert!(column_aggregate_sql("public", "orders", "amount\"", true).is_err());
        assert!(table_columns_sql("public", "  ").is_err());
    }

    #[test]
    fn classifies_bound_capable_postgres_types() {
        assert!(supports_bounds("character varying(64)"));
        assert!(supports_bounds("numeric(18,2)"));
        assert!(supports_bounds("timestamp with time zone"));
        assert!(supports_bounds("double precision"));
        assert!(supports_bounds("uuid"));
        assert!(supports_bounds("boolean"));
        assert!(!supports_bounds("jsonb"));
        assert!(!supports_bounds("json"));
        assert!(!supports_bounds("bytea"));
        assert!(!supports_bounds("text[]"));
        assert!(!supports_bounds("integer[]"));
        assert!(!supports_bounds("tsvector"));
        assert!(!supports_bounds(""));
    }
}

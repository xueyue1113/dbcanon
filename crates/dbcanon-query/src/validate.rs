use dbcanon_sql::{check_readonly_sql, dialect::SqlDialect};
use dbcanon_types::{ConnectionTarget as DriverTarget, DriverKind, QueryLimits};

use crate::dto::{error_kind, ConnectionTarget, QueryError, QueryExecuteInput};
use crate::digest::sql_digest;
use crate::saved::sanitize_relative;

pub struct PreparedQuery {
    pub kind: DriverKind,
    pub driver_target: DriverTarget,
    pub sql: String,
    pub limits: QueryLimits,
    pub digest: String,
}

pub fn prepare(input: &QueryExecuteInput) -> Result<PreparedQuery, QueryError> {
    let execution_id = input.execution_id.trim();
    if execution_id.is_empty() {
        return Err(validation("execution_id is required"));
    }
    let sql = input.sql.trim();
    if sql.is_empty() {
        return Err(validation("sql is required"));
    }
    if let Some(sql_file) = input.sql_file.as_deref() {
        sanitize_relative(sql_file).map_err(|error| validation(error.to_string()))?;
    }
    if input.limits.max_rows == 0 {
        return Err(validation("limits.max_rows must be greater than zero"));
    }
    if input.limits.timeout_seconds == 0 {
        return Err(validation(
            "limits.timeout_seconds must be greater than zero",
        ));
    }
    if input.limits.max_result_bytes == 0 {
        return Err(validation(
            "limits.max_result_bytes must be greater than zero",
        ));
    }
    let kind = input.target.driver_kind().map_err(|error| {
        QueryError::new(
            error_kind::UNSUPPORTED,
            format!(
                "cannot execute against db_type={}: {error}",
                input.target.db_type.trim()
            ),
        )
    })?;
    check_readonly_sql(&input.sql, SqlDialect::for_driver(kind)).map_err(|reason| {
        validation(format!("read-only SQL validation failed: {reason}")).with_reason(&reason)
    })?;
    let driver_target = input
        .target
        .to_driver_target(kind)
        .map_err(|error| validation(error.to_string()))?;
    Ok(PreparedQuery {
        kind,
        driver_target,
        sql: input.sql.clone(),
        limits: input.limits,
        digest: sql_digest(&input.sql),
    })
}

fn validation(message: impl Into<String>) -> QueryError {
    QueryError::new(error_kind::VALIDATION, message)
}

pub fn audit_target(target: &ConnectionTarget) -> (String, String) {
    let db_type = target
        .driver_kind()
        .map(|kind| kind.as_str().to_string())
        .unwrap_or_else(|_| target.db_type.trim().to_string());
    let name = target.connection_name.trim();
    let connection_name = if name.is_empty() {
        db_type.clone()
    } else {
        name.to_string()
    };
    (db_type, connection_name)
}

pub fn audit_database(target: &ConnectionTarget) -> Option<String> {
    target
        .sqlite_path
        .as_deref()
        .or(target.database.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{QueryExecuteInput, QuerySource};

    fn input(sql: &str) -> QueryExecuteInput {
        QueryExecuteInput {
            execution_id: "e1".to_string(),
            target: ConnectionTarget {
                db_type: "sqlite".to_string(),
                connection_name: "demo".to_string(),
                connection_id: None,
                database: None,
                sqlite_path: Some("demo.db".to_string()),
                host: None,
                port: None,
                username: None,
            },
            sql: sql.to_string(),
            limits: QueryLimits::default(),
            source: QuerySource::Adhoc,
            project_root: None,
            sql_file: None,
        }
    }

    #[test]
    fn a_select_prepares_a_driver_target() {
        let prepared = prepare(&input("SELECT 1")).unwrap();
        assert_eq!(prepared.kind, DriverKind::Sqlite);
        assert_eq!(prepared.driver_target.config.db_type, DriverKind::Sqlite);
        assert!(prepared.digest.starts_with("sha256:"));
    }

    #[test]
    fn writes_are_rejected_before_a_target_is_built() {
        for sql in [
            "DELETE FROM demo",
            "UPDATE demo SET id = 1",
            "INSERT INTO demo VALUES (1)",
            "CREATE TABLE demo (id INT)",
            "DROP TABLE demo",
            "SELECT 1; SELECT 2",
            "BEGIN",
            "PRAGMA writable_schema = 1",
        ] {
            let error = prepare(&input(sql)).err().expect("must reject");
            assert_eq!(error.kind, error_kind::VALIDATION, "{sql}");
        }
    }

    #[test]
    fn dangerous_functions_are_rejected_before_a_target_is_built() {
        let error = prepare(&input("SELECT load_extension('x')"))
            .err()
            .expect("must reject");
        assert_eq!(error.kind, error_kind::VALIDATION);
        assert!(error.message.contains("load_extension"), "{error:?}");
    }

    #[test]
    fn a_with_select_is_accepted() {
        prepare(&input(
            "WITH recent AS (SELECT 1 AS id) SELECT id FROM recent",
        ))
        .expect("a read-only CTE is a valid query");
    }

    #[test]
    fn an_unknown_db_type_is_reported_as_unsupported() {
        let mut request = input("SELECT 1");
        request.target.db_type = "oracle".to_string();
        let error = prepare(&request).err().expect("must reject");
        assert_eq!(error.kind, error_kind::UNSUPPORTED);
        assert!(error.message.contains("oracle"), "{error:?}");
    }

    #[test]
    fn required_fields_and_limits_are_checked() {
        let mut request = input("SELECT 1");
        request.execution_id = "  ".to_string();
        assert_eq!(
            prepare(&request).unwrap_err().message,
            "execution_id is required"
        );

        let mut request = input("   ");
        request.execution_id = "e1".to_string();
        assert_eq!(prepare(&request).unwrap_err().message, "sql is required");

        let mut request = input("SELECT 1");
        request.limits.max_rows = 0;
        assert!(prepare(&request).is_err());

        let mut request = input("SELECT 1");
        request.limits.timeout_seconds = 0;
        assert!(prepare(&request).is_err());

        let mut request = input("SELECT 1");
        request.limits.max_result_bytes = 0;
        assert!(prepare(&request).is_err());
    }

    #[test]
    fn a_missing_connection_field_is_a_validation_error() {
        let mut request = input("SELECT 1");
        request.target.sqlite_path = None;
        let error = prepare(&request).err().expect("must reject");
        assert_eq!(error.kind, error_kind::VALIDATION);
        assert!(error.message.contains("sqlite_path"), "{error:?}");
    }

    #[test]
    fn subquery_limit_keeps_validation_kind_and_adds_code_and_suggestion() {
        let error = prepare(&input(
            "SELECT * FROM (SELECT id FROM demo LIMIT 5) x",
        ))
        .err()
        .expect("must reject");
        assert_eq!(error.kind, error_kind::VALIDATION);
        assert!(error.message.contains("read-only SQL validation failed"));
        assert!(error.message.contains("LIMIT/FETCH inside a subquery"));
        assert_eq!(error.code.as_deref(), Some("limit_in_subquery"));
        assert!(error
            .suggestion
            .as_deref()
            .unwrap_or_default()
            .contains("ROW_NUMBER() OVER"));
    }

    #[test]
    fn other_rejections_keep_code_and_suggestion_empty() {
        let error = prepare(&input("DELETE FROM demo")).err().expect("must reject");
        assert_eq!(error.kind, error_kind::VALIDATION);
        assert_eq!(error.code, None);
        assert_eq!(error.suggestion, None);
    }

    #[test]
    fn a_sql_file_path_must_stay_inside_the_project() {
        let mut request = input("SELECT 1");
        request.sql_file = Some("../escape.sql".to_string());
        assert!(prepare(&request).is_err());
        request.sql_file = Some("queries/ok.sql".to_string());
        prepare(&request).expect("a project-relative saved SQL path is valid");
    }

    #[test]
    fn the_audit_target_falls_back_to_the_raw_db_type() {
        let mut target = input("SELECT 1").target;
        assert_eq!(
            audit_target(&target),
            ("sqlite".to_string(), "demo".to_string())
        );
        target.connection_name = "  ".to_string();
        assert_eq!(audit_target(&target).1, "sqlite");
        target.db_type = "oracle".to_string();
        assert_eq!(audit_target(&target).0, "oracle");
        assert_eq!(audit_database(&target), Some("demo.db".to_string()));
    }
}

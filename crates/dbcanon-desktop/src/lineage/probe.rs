use std::collections::BTreeMap;
use std::sync::Arc;

use dbcanon_core::project::ProjectPaths;
use dbcanon_core::quality_probe::{
    evaluate_probe_metrics, generate_table_probe_sql, ProbeDialect, ProbeOptions,
    TableProbeSqlPlan, TableQualityProbeReport,
};
use dbcanon_query::{
    CellValue, ConnectionTarget as QueryConnectionTarget, QueryExecuteInput, QueryService,
    QuerySource, QueryStatus,
};
use dbcanon_types::connection::ConnectionProfile;
use dbcanon_types::{QueryLimits, QueryResultView, TableMeta};
use uuid::Uuid;

use crate::command_result;
use crate::connections::{app_data_dir, ConnectionStore};
use crate::query::KeyringQueryExecutor;

use super::scale::matches_table_name;
use super::types::*;

pub(crate) fn table_quality_probe_plan_sync(
    input: TableQualityProbeInput,
) -> Result<TableProbeSqlPlan, String> {
    let target = input.table.trim().to_string();
    if target.is_empty() {
        return Err("表名不能为空".to_string());
    }
    command_result(|| {
        let paths = ProjectPaths::new(input.project_root.trim());
        let snapshot = paths.load_snapshot()?;
        let table_meta = snapshot
            .catalog
            .tables
            .iter()
            .find(|table| table.name.trim().eq_ignore_ascii_case(&target))
            .or_else(|| {
                snapshot
                    .catalog
                    .tables
                    .iter()
                    .find(|table| matches_table_name(&table.name, &target))
            })
            .ok_or_else(|| {
                dbcanon_types::DbCanonError::InvalidInput(format!("未在快照中找到表：{target}"))
            })?;
        let dialect = match input
            .dialect
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(raw) => ProbeDialect::parse(raw).ok_or_else(|| {
                dbcanon_types::DbCanonError::InvalidInput(format!("不支持的数据库方言：{raw}"))
            })?,
            None => paths
                .load_meta()
                .ok()
                .and_then(|meta| ProbeDialect::parse(meta.dialect_name()))
                .unwrap_or(ProbeDialect::Sqlite),
        };
        let defaults = ProbeOptions::default();
        let opts = ProbeOptions {
            sample_limit: input.sample_limit.unwrap_or(defaults.sample_limit),
            max_columns: input.max_columns.unwrap_or(defaults.max_columns),
        };
        Ok(generate_table_probe_sql(dialect, table_meta, opts))
    })
}

pub(super) async fn table_quality_probe_plan_impl(
    input: TableQualityProbeInput,
) -> Result<TableProbeSqlPlan, String> {
    tauri::async_runtime::spawn_blocking(move || table_quality_probe_plan_sync(input))
        .await
        .map_err(|error| format!("table_quality_probe_plan task failed: {error}"))?
}

fn push_unique_probe_column(target: &mut Vec<String>, candidate: &str) {
    if !target
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(candidate))
    {
        target.push(candidate.to_string());
    }
}

fn select_probe_columns(
    table: &TableMeta,
    plan: &TableProbeSqlPlan,
    max_columns: usize,
) -> Vec<String> {
    let opts = ProbeOptions {
        sample_limit: plan.sample_limit,
        max_columns,
    }
    .normalized();
    let mut selected_columns: Vec<String> = Vec::new();
    for pk in &plan.pk_columns {
        if selected_columns.len() >= opts.max_columns {
            break;
        }
        push_unique_probe_column(&mut selected_columns, pk);
    }
    if let Some(ref fresh) = plan.freshness_column {
        if selected_columns.len() < opts.max_columns {
            push_unique_probe_column(&mut selected_columns, fresh);
        }
    }
    for col in &table.columns {
        if selected_columns.len() >= opts.max_columns {
            break;
        }
        push_unique_probe_column(&mut selected_columns, &col.name);
    }
    selected_columns
}

fn profile_to_query_target(profile: &ConnectionProfile) -> QueryConnectionTarget {
    QueryConnectionTarget {
        db_type: profile.type_key.clone(),
        connection_name: profile.name.clone(),
        connection_id: Some(profile.id.clone()),
        database: profile.database.clone(),
        sqlite_path: profile.sqlite_path.clone(),
        host: profile.host.clone(),
        port: profile.port,
        username: profile.username.clone(),
    }
}

fn parse_u64_cell(cell: &CellValue, column: &str) -> Result<u64, String> {
    match cell {
        CellValue::Null => Ok(0),
        CellValue::Number { value } | CellValue::Text { value } => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(0);
            }
            if let Ok(parsed) = trimmed.parse::<u64>() {
                return Ok(parsed);
            }
            if let Ok(parsed) = trimmed.parse::<i64>() {
                return Ok(parsed.max(0) as u64);
            }
            if let Ok(parsed) = trimmed.parse::<f64>() {
                if parsed.is_finite() && parsed >= 0.0 {
                    return Ok(parsed.round() as u64);
                }
            }
            Err(format!("探查列 {column} 的值无法解析为非负整数：{value}"))
        }
        CellValue::Boolean { value } => Ok(u64::from(*value)),
        CellValue::Binary { .. } => Err(format!("探查列 {column} 返回了不支持的二进制值")),
    }
}

fn parse_optional_text_cell(cell: &CellValue) -> Option<String> {
    match cell {
        CellValue::Null => None,
        other => {
            let text = other.to_plain_text();
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
    }
}

fn parse_probe_result_view(
    view: &QueryResultView,
    plan: &TableProbeSqlPlan,
    selected_columns: &[String],
) -> Result<TableQualityProbeReport, String> {
    let row = view
        .rows
        .first()
        .ok_or_else(|| "质量探查查询未返回聚合行".to_string())?;
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, col) in view.columns.iter().enumerate() {
        index.insert(col.name.trim().to_ascii_lowercase(), idx);
    }
    let cell_at = |alias: &str| -> Option<&CellValue> {
        index
            .get(&alias.to_ascii_lowercase())
            .and_then(|&idx| row.get(idx))
    };

    let sampled_rows = match cell_at("_sampled_rows") {
        Some(cell) => parse_u64_cell(cell, "_sampled_rows")?,
        None => return Err("质量探查结果缺少 _sampled_rows 列".to_string()),
    };
    let latest_freshness = if plan.freshness_column.is_some() {
        cell_at("_latest_freshness").and_then(parse_optional_text_cell)
    } else {
        None
    };
    let pk_duplicate_count = if !plan.pk_columns.is_empty() {
        match cell_at("_pk_dup_count") {
            Some(cell) => Some(parse_u64_cell(cell, "_pk_dup_count")?),
            None => return Err("质量探查结果缺少 _pk_dup_count 列".to_string()),
        }
    } else {
        None
    };

    let mut raw_columns = Vec::with_capacity(selected_columns.len());
    for (idx, col_name) in selected_columns.iter().enumerate() {
        let null_alias = format!("_null_{idx}");
        let distinct_alias = format!("_distinct_{idx}");
        let null_count = match cell_at(&null_alias) {
            Some(cell) => parse_u64_cell(cell, &null_alias)?,
            None => return Err(format!("质量探查结果缺少 {null_alias} 列")),
        };
        let distinct_count = match cell_at(&distinct_alias) {
            Some(cell) => parse_u64_cell(cell, &distinct_alias)?,
            None => return Err(format!("质量探查结果缺少 {distinct_alias} 列")),
        };
        raw_columns.push((col_name.clone(), null_count, distinct_count));
    }

    Ok(evaluate_probe_metrics(
        &plan.table,
        sampled_rows,
        plan.freshness_column.clone(),
        latest_freshness,
        pk_duplicate_count,
        raw_columns,
    ))
}

pub(crate) async fn run_table_probe_on_target(
    table_meta: &TableMeta,
    dialect: ProbeDialect,
    target: QueryConnectionTarget,
    sample_limit: Option<u64>,
    max_columns: Option<usize>,
) -> Result<TableQualityProbeReport, String> {
    let defaults = ProbeOptions::default();
    let opts = ProbeOptions {
        sample_limit: sample_limit.unwrap_or(defaults.sample_limit),
        max_columns: max_columns.unwrap_or(defaults.max_columns),
    }
    .normalized();
    let plan = generate_table_probe_sql(dialect, table_meta, opts);
    let selected_columns = select_probe_columns(table_meta, &plan, opts.max_columns);

    let service = QueryService::new(Arc::new(KeyringQueryExecutor::new(
        crate::registered_driver_factories(),
    )));
    let outcome = service
        .execute(QueryExecuteInput {
            execution_id: format!("quality-probe-{}", Uuid::new_v4()),
            target,
            sql: plan.sql.clone(),
            limits: QueryLimits {
                max_rows: 1,
                timeout_seconds: 10,
                ..QueryLimits::default()
            },
            source: QuerySource::Adhoc,
            project_root: None,
            sql_file: None,
        })
        .await;

    if outcome.status != QueryStatus::Succeeded {
        let message = outcome
            .error
            .map(|error| error.message)
            .unwrap_or_else(|| "质量探查查询执行失败".to_string());
        return Err(message);
    }

    let result = outcome
        .result
        .ok_or_else(|| "质量探查查询未返回结果集".to_string())?;
    parse_probe_result_view(&result, &plan, &selected_columns)
}

pub(super) async fn table_quality_probe_run_impl(
    input: TableQualityProbeRunInput,
) -> Result<TableQualityProbeReport, String> {
    let target_table = input.table.trim().to_string();
    if target_table.is_empty() {
        return Err("表名不能为空".to_string());
    }
    let connection_id = input.connection_id.trim().to_string();
    if connection_id.is_empty() {
        return Err("连接 ID 不能为空".to_string());
    }
    let project_root = input.project_root.trim().to_string();

    let (table_meta, dialect, query_target) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            command_result(|| {
                let paths = ProjectPaths::new(&project_root);
                let snapshot = paths.load_snapshot()?;
                let table_meta = snapshot
                    .catalog
                    .tables
                    .iter()
                    .find(|table| table.name.trim().eq_ignore_ascii_case(&target_table))
                    .or_else(|| {
                        snapshot
                            .catalog
                            .tables
                            .iter()
                            .find(|table| matches_table_name(&table.name, &target_table))
                    })
                    .cloned()
                    .ok_or_else(|| {
                        dbcanon_types::DbCanonError::InvalidInput(format!(
                            "未在快照中找到表：{target_table}"
                        ))
                    })?;
                let store = ConnectionStore::open_for_read(&app_data_dir())?;
                let profile = store.get(&connection_id)?.ok_or_else(|| {
                    dbcanon_types::DbCanonError::InvalidInput(format!(
                        "未找到连接配置：{connection_id}"
                    ))
                })?;
                let dialect = ProbeDialect::parse(&profile.type_key).ok_or_else(|| {
                    dbcanon_types::DbCanonError::InvalidInput(format!(
                        "不支持的数据库方言：{}",
                        profile.type_key
                    ))
                })?;
                Ok((table_meta, dialect, profile_to_query_target(&profile)))
            })
        })
        .await
        .map_err(|error| format!("table_quality_probe_run task failed: {error}"))??;

    run_table_probe_on_target(
        &table_meta,
        dialect,
        query_target,
        input.sample_limit,
        input.max_columns,
    )
    .await
}

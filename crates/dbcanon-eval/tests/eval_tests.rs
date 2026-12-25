use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_eval::benchmark::run_synthetic_benchmark;
use dbcanon_eval::cache::{
    jaccard_similarity, normalize_query, tokenize_query, CacheError, SemanticQueryCache,
};
use dbcanon_eval::scorer::{evaluate_suite, passes_min_score, score_case, CaseSubmission};
use dbcanon_eval::suite::{
    builtin_sample_eval_suite, load_eval_suite, save_eval_suite, EvalCase, EvalSuite,
};
use dbcanon_sql::dialect::SqlDialect;

fn unique_temp_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "dbcanon-eval-{}-{nanos}-{name}",
        std::process::id()
    ))
}

#[test]
fn eval_suite_roundtrip_yaml() {
    let suite = builtin_sample_eval_suite();
    let path = unique_temp_path("sample.yaml");
    save_eval_suite(&path, &suite).expect("save suite");
    let loaded = load_eval_suite(&path).expect("load suite");
    let _ = fs::remove_file(&path);
    assert_eq!(loaded, suite);
    assert!(loaded.cases.len() >= 3);
}

#[test]
fn eval_suite_rejects_duplicate_case_ids() {
    let suite = EvalSuite {
        schema_version: "1.0".to_string(),
        name: "dup".to_string(),
        description: String::new(),
        cases: vec![
            EvalCase {
                id: "c1".to_string(),
                question: "q1".to_string(),
                expected_tables: vec![],
                expected_columns: vec![],
                expected_metric: None,
                expected_sql: None,
                tags: vec![],
            },
            EvalCase {
                id: "c1".to_string(),
                question: "q2".to_string(),
                expected_tables: vec![],
                expected_columns: vec![],
                expected_metric: None,
                expected_sql: None,
                tags: vec![],
            },
        ],
    };
    let path = unique_temp_path("dup.yaml");
    assert!(save_eval_suite(&path, &suite).is_err());
}

#[test]
fn score_case_perfect_and_unsafe_sql() {
    let suite = builtin_sample_eval_suite();
    let case = &suite.cases[0];

    let perfect = score_case(
        case,
        &["DWD_ORDERS".to_string()],
        &[
            "order_date".to_string(),
            "pay_status".to_string(),
            "order_amount_cents".to_string(),
        ],
        case.expected_sql.as_deref(),
        &[],
    );
    assert_eq!(perfect.table_recall, 1.0);
    assert_eq!(perfect.column_recall, 1.0);
    assert!(perfect.sql_readonly_safe);
    assert_eq!(perfect.grounding_rate, 1.0);
    assert!((perfect.composite_score - 1.0).abs() < 1e-9);

    let unsafe_res = score_case(
        case,
        &["dwd_orders".to_string()],
        &["order_date".to_string()],
        Some("DELETE FROM dwd_orders"),
        &["fake_table".to_string()],
    );
    assert!(!unsafe_res.sql_readonly_safe);
    assert!(unsafe_res.sql_safety_error.is_some());
    assert_eq!(unsafe_res.hallucinated_count, 1);
    assert!(unsafe_res.composite_score < 0.7);
}

#[test]
fn evaluate_suite_and_threshold_gate() {
    let suite = builtin_sample_eval_suite();
    let submissions: Vec<CaseSubmission> = suite
        .cases
        .iter()
        .map(|case| CaseSubmission {
            case_id: case.id.clone(),
            actual_tables: case.expected_tables.clone(),
            actual_columns: case.expected_columns.clone(),
            actual_sql: case.expected_sql.clone(),
            hallucinated_entities: vec![],
        })
        .collect();

    let summary = evaluate_suite(&suite, &submissions);
    assert_eq!(summary.total_cases, suite.cases.len());
    assert_eq!(summary.total_hallucinations, 0);
    assert!((summary.sql_safety_rate - 1.0).abs() < 1e-9);
    assert!(passes_min_score(&summary, 0.99));
}

#[test]
fn semantic_query_cache_normalizes_and_hits_jaccard() {
    assert_eq!(
        normalize_query("  Show, Daily Paid GMV!! "),
        "show daily paid gmv"
    );
    let a = tokenize_query("show daily paid order gmv last seven days");
    let b = tokenize_query("show daily paid order gmv last seven days total");
    assert!(jaccard_similarity(&a, &b) >= 0.85);

    let mut cache = SemanticQueryCache::default();
    let err = cache
        .insert_verified(
            "drop orders table",
            "DROP TABLE dwd_orders",
            SqlDialect::Generic,
        )
        .expect_err("must reject unsafe SQL");
    assert!(matches!(err, CacheError::UnsafeSql(_)));

    cache
        .insert_verified(
            "show daily paid order gmv for the last 7 days",
            "SELECT order_date, SUM(order_amount_cents) FROM dwd_orders GROUP BY order_date",
            SqlDialect::Generic,
        )
        .expect("insert safe sql");

    let exact_hit = cache
        .lookup("SHOW, daily paid order gmv for the last 7 days?")
        .expect("exact hit");
    assert!(exact_hit.exact);
    assert_eq!(exact_hit.similarity, 1.0);
    assert_eq!(exact_hit.entry.hit_count, 1);

    let fuzzy_hit = cache
        .lookup("show daily paid order gmv for the last 7 days please")
        .expect("fuzzy hit >= 0.85");
    assert!(!fuzzy_hit.exact);
    assert!(fuzzy_hit.similarity >= 0.85);

    let miss = cache.lookup("count active users by country");
    assert!(miss.is_none());

    let path = unique_temp_path("cache.json");
    cache.save_json(&path).expect("save cache");
    let reloaded = SemanticQueryCache::load_json(&path).expect("load cache");
    let _ = fs::remove_file(&path);
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded.entries[0].hit_count, 2);
}

#[test]
fn synthetic_benchmark_runs_cleanly() {
    let report = run_synthetic_benchmark(100, 12);
    assert_eq!(report.stats.table_count, 100);
    assert_eq!(report.stats.cols_per_table, 12);
    assert_eq!(report.stats.total_columns, 1200);
    assert!(report.stats.index_token_count > 0);
    assert!(report.stats.approx_bytes > 0);
    assert_eq!(report.lookup_queries, 50);
    assert!(report.total_hits > 0);
}

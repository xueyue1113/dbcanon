use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dbcanon_sql::dialect::SqlDialect;
use dbcanon_sql::extract_referenced_identifiers;
use dbcanon_types::time::now_iso8601;
use serde::{Deserialize, Serialize};

use crate::project::ProjectPaths;
use crate::semantic_recall::{expand_query_terms, score_text_with_synonyms, tokenize_raw};
use crate::standards::{load_standards_bundle, DBCANON_DIR};

pub const EVAL_SUITE_FILE: &str = "eval-suite.yaml";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldenEvalCaseResult {
    pub id: String,
    pub question: String,
    pub source: String,
    pub expected_tables: Vec<String>,
    pub baseline_hits: Vec<String>,
    pub dbcanon_hits: Vec<String>,
    pub baseline_recall: f64,
    pub dbcanon_recall: f64,
    pub synonym_boosted: bool,
    pub passed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldenEvalReport {
    pub generated_at: String,
    pub total_cases: usize,
    pub passed_cases: usize,
    pub baseline_avg_recall: f64,
    pub dbcanon_avg_recall: f64,
    pub recall_gain_pct: f64,
    pub governance_readiness_score: u8,
    pub overall_score: u8,
    pub cases: Vec<GoldenEvalCaseResult>,
    pub summary: String,
}

#[derive(Debug, Clone, Deserialize)]
struct EvalSuiteCaseInput {
    #[serde(default)]
    id: String,
    question: String,
    #[serde(default)]
    expected_tables: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct EvalSuiteDoc {
    #[serde(default)]
    cases: Vec<EvalSuiteCaseInput>,
}

struct EvalCase {
    id: String,
    question: String,
    source: String,
    expected_tables: Vec<String>,
}

struct TableSearchDoc {
    name: String,
    bare_lower: String,
    enriched_text: String,
}

fn bare_lower(name: &str) -> String {
    name.trim()
        .rsplit('.')
        .next()
        .unwrap_or(name)
        .trim_matches(|c: char| matches!(c, '`' | '"' | '[' | ']'))
        .to_ascii_lowercase()
}

fn load_eval_suite(project_root: &Path) -> Vec<EvalCase> {
    let path = project_root.join(DBCANON_DIR).join(EVAL_SUITE_FILE);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let raw_cases = if let Ok(doc) = serde_yaml::from_str::<EvalSuiteDoc>(&text) {
        doc.cases
    } else if let Ok(list) = serde_yaml::from_str::<Vec<EvalSuiteCaseInput>>(&text) {
        list
    } else {
        return Vec::new();
    };
    raw_cases
        .into_iter()
        .enumerate()
        .filter(|(_, c)| !c.question.trim().is_empty() && !c.expected_tables.is_empty())
        .map(|(i, c)| EvalCase {
            id: if c.id.trim().is_empty() {
                format!("suite_{}", i + 1)
            } else {
                c.id
            },
            question: c.question,
            source: "eval_suite".to_string(),
            expected_tables: c.expected_tables,
        })
        .collect()
}

fn extract_sql_tables(sql: &str, catalog_set: &BTreeSet<String>) -> Vec<String> {
    let mut found = BTreeSet::new();
    for dialect in [
        SqlDialect::PostgreSql,
        SqlDialect::Mysql,
        SqlDialect::Sqlite,
    ] {
        if let Ok(idents) = extract_referenced_identifiers(sql, dialect) {
            for (_schema, table) in idents {
                let b = bare_lower(&table);
                if catalog_set.contains(&b) {
                    found.insert(b);
                }
            }
            if !found.is_empty() {
                return found.into_iter().collect();
            }
        }
    }
    let lower = sql.to_ascii_lowercase();
    for tbl in catalog_set {
        if lower.contains(tbl) {
            found.insert(tbl.clone());
        }
    }
    found.into_iter().collect()
}

fn load_saved_sql_cases(
    project_root: &Path,
    catalog_set: &BTreeSet<String>,
) -> (Vec<EvalCase>, usize) {
    let queries_dir = project_root.join("queries");
    let Ok(entries) = fs::read_dir(&queries_dir) else {
        return (Vec::new(), 0);
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("sql"))
        .collect();
    paths.sort();
    let count = paths.len();
    let mut cases = Vec::new();
    for path in paths {
        let Ok(sql) = fs::read_to_string(&path) else {
            continue;
        };
        let expected = extract_sql_tables(&sql, catalog_set);
        if expected.is_empty() {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("query")
            .to_string();
        let comment_title = sql
            .lines()
            .find_map(|line| {
                let t = line.trim();
                t.strip_prefix("--")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_string);
        let question = comment_title.unwrap_or_else(|| stem.replace('_', " "));
        cases.push(EvalCase {
            id: format!("sql_{stem}"),
            question,
            source: "saved_sql".to_string(),
            expected_tables: expected,
        });
    }
    (cases, count)
}

fn round1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn round3(val: f64) -> f64 {
    (val * 1000.0).round() / 1000.0
}

pub fn run_golden_eval(project_root: &Path) -> Result<GoldenEvalReport, String> {
    let paths = ProjectPaths::new(project_root);
    let snapshot = paths
        .annotated_snapshot()
        .map_err(|err| format!("failed to load project snapshot: {err}"))?;
    let bundle = load_standards_bundle(project_root).unwrap_or_default();

    let mut catalog_set = BTreeSet::new();
    let mut total_cols = 0usize;
    let mut commented_tables = 0usize;
    let mut commented_cols = 0usize;

    let glossary_aliases: Vec<(String, Vec<String>)> = bundle
        .glossary
        .terms
        .iter()
        .map(|term| {
            let mut aliases = vec![term.en_name.clone()];
            if !term.abbr.trim().is_empty() {
                aliases.push(term.abbr.clone());
            }
            aliases.extend(term.synonyms.clone());
            (term.cn_name.clone(), aliases)
        })
        .collect();

    let mut docs = Vec::with_capacity(snapshot.catalog.tables.len());
    for table in &snapshot.catalog.tables {
        let b = bare_lower(&table.name);
        catalog_set.insert(b.clone());
        let has_tbl_comment = table
            .comment
            .as_deref()
            .is_some_and(|c| !c.trim().is_empty());
        if has_tbl_comment {
            commented_tables += 1;
        }
        let mut enriched = format!(
            "{} {}",
            table.name,
            table.comment.as_deref().unwrap_or_default()
        );
        for col in &table.columns {
            total_cols += 1;
            if col.comment.as_deref().is_some_and(|c| !c.trim().is_empty()) {
                commented_cols += 1;
            }
            enriched.push(' ');
            enriched.push_str(&col.name);
            if let Some(comment) = col.comment.as_deref() {
                enriched.push(' ');
                enriched.push_str(comment);
            }
        }
        for term in &bundle.glossary.terms {
            let lower_en = term.en_name.to_ascii_lowercase();
            let hit = (!lower_en.is_empty() && enriched.to_ascii_lowercase().contains(&lower_en))
                || (!term.cn_name.is_empty() && enriched.contains(&term.cn_name));
            if hit {
                enriched.push(' ');
                enriched.push_str(&term.cn_name);
                enriched.push(' ');
                enriched.push_str(&term.en_name);
                for syn in &term.synonyms {
                    enriched.push(' ');
                    enriched.push_str(syn);
                }
            }
        }
        docs.push(TableSearchDoc {
            name: table.name.clone(),
            bare_lower: b,
            enriched_text: enriched,
        });
    }

    let mut cases = load_eval_suite(project_root);
    let (sql_cases, saved_sql_count) = load_saved_sql_cases(project_root, &catalog_set);
    cases.extend(sql_cases);

    for metric in &bundle.metrics.metrics {
        let expected: Vec<String> = metric
            .base_tables
            .iter()
            .map(|t| bare_lower(t))
            .filter(|t| catalog_set.contains(t))
            .collect();
        if expected.is_empty() {
            continue;
        }
        let mut q = metric.name.clone();
        if let Some(domain) = metric.domain.as_deref().filter(|s| !s.trim().is_empty()) {
            q.push(' ');
            q.push_str(domain);
        }
        if let Some(proc_name) = metric.process.as_deref().filter(|s| !s.trim().is_empty()) {
            q.push(' ');
            q.push_str(proc_name);
        }
        cases.push(EvalCase {
            id: format!("metric_{}", metric.id),
            question: q,
            source: "metric".to_string(),
            expected_tables: expected,
        });
    }

    if cases.len() < 5 {
        for table in &snapshot.catalog.tables {
            if cases.len() >= 5 {
                break;
            }
            if let Some(comment) = table
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty())
            {
                let b = bare_lower(&table.name);
                if cases
                    .iter()
                    .any(|c| c.expected_tables.len() == 1 && bare_lower(&c.expected_tables[0]) == b)
                {
                    continue;
                }
                cases.push(EvalCase {
                    id: format!("table_{b}"),
                    question: comment.to_string(),
                    source: "table_comment".to_string(),
                    expected_tables: vec![table.name.clone()],
                });
            }
        }
    }

    let mut case_results = Vec::with_capacity(cases.len());
    let mut baseline_sum = 0.0f64;
    let mut dbcanon_sum = 0.0f64;
    let mut passed_cases = 0usize;

    for case in cases {
        let raw_tokens = tokenize_raw(&case.question);
        let expanded_tokens = expand_query_terms(&case.question, &glossary_aliases);
        let expected_set: BTreeSet<String> =
            case.expected_tables.iter().map(|t| bare_lower(t)).collect();

        let mut baseline_scored: Vec<(u32, &TableSearchDoc)> = docs
            .iter()
            .filter_map(|doc| {
                let (score, _) = score_text_with_synonyms(&doc.name, &raw_tokens, &raw_tokens);
                (score > 0).then_some((score, doc))
            })
            .collect();
        baseline_scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let baseline_hits: Vec<String> = baseline_scored
            .into_iter()
            .take(5)
            .map(|(_, doc)| doc.name.clone())
            .collect();

        let mut dbcanon_scored: Vec<(u32, bool, &TableSearchDoc)> = docs
            .iter()
            .filter_map(|doc| {
                let (score, syns) =
                    score_text_with_synonyms(&doc.enriched_text, &raw_tokens, &expanded_tokens);
                let (name_score, name_syns) =
                    score_text_with_synonyms(&doc.name, &raw_tokens, &expanded_tokens);
                let total = score + name_score;
                (total > 0).then_some((total, !syns.is_empty() || !name_syns.is_empty(), doc))
            })
            .collect();
        dbcanon_scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.name.cmp(&b.2.name)));
        let dbcanon_top: Vec<(bool, &TableSearchDoc)> = dbcanon_scored
            .into_iter()
            .take(5)
            .map(|(_, used_syn, doc)| (used_syn, doc))
            .collect();
        let dbcanon_hits: Vec<String> = dbcanon_top
            .iter()
            .map(|(_, doc)| doc.name.clone())
            .collect();

        let denom = expected_set.len().max(1) as f64;
        let baseline_matched = baseline_hits
            .iter()
            .filter(|h| expected_set.contains(&bare_lower(h)))
            .count() as f64;
        let dbcanon_matched = dbcanon_top
            .iter()
            .filter(|(_, doc)| expected_set.contains(&doc.bare_lower))
            .count() as f64;
        let syn_used_on_hit = dbcanon_top
            .iter()
            .any(|(used_syn, doc)| *used_syn && expected_set.contains(&doc.bare_lower));

        let baseline_recall = round3(baseline_matched / denom);
        let dbcanon_recall = round3(dbcanon_matched / denom);
        let synonym_boosted = dbcanon_recall > baseline_recall || syn_used_on_hit;
        let passed = dbcanon_recall >= 0.5;
        if passed {
            passed_cases += 1;
        }
        baseline_sum += baseline_recall;
        dbcanon_sum += dbcanon_recall;

        case_results.push(GoldenEvalCaseResult {
            id: case.id,
            question: case.question,
            source: case.source,
            expected_tables: case.expected_tables,
            baseline_hits,
            dbcanon_hits,
            baseline_recall,
            dbcanon_recall,
            synonym_boosted,
            passed,
        });
    }

    let total_cases = case_results.len();
    let baseline_avg_recall = if total_cases == 0 {
        0.0
    } else {
        round3(baseline_sum / total_cases as f64)
    };
    let dbcanon_avg_recall = if total_cases == 0 {
        0.0
    } else {
        round3(dbcanon_sum / total_cases as f64)
    };
    let recall_gain_pct = round1((dbcanon_avg_recall - baseline_avg_recall) * 100.0);

    let table_cov = if snapshot.catalog.tables.is_empty() {
        0.0
    } else {
        commented_tables as f64 / snapshot.catalog.tables.len() as f64
    };
    let col_cov = if total_cols == 0 {
        0.0
    } else {
        commented_cols as f64 / total_cols as f64
    };
    let has_glossary = !bundle.glossary.terms.is_empty();
    let has_metrics = !bundle.metrics.metrics.is_empty();
    let has_lineage = project_root.join("lineage").join("index.json").is_file();
    let readiness_f = (table_cov * 25.0)
        + (col_cov * 25.0)
        + if has_glossary { 15.0 } else { 0.0 }
        + if has_metrics { 15.0 } else { 0.0 }
        + if has_lineage { 10.0 } else { 0.0 }
        + if saved_sql_count > 0 { 10.0 } else { 0.0 };
    let governance_readiness_score = readiness_f.round().clamp(0.0, 100.0) as u8;

    let overall_score = ((dbcanon_avg_recall * 100.0 * 0.6)
        + (governance_readiness_score as f64 * 0.4))
        .round()
        .clamp(0.0, 100.0) as u8;

    let summary = format!(
        "Evaluated {total_cases} cases: passed {passed_cases}/{total_cases}, baseline avg recall {:.1}% -> dbcanon {:.1}% ({:+.1} pp), readiness {governance_readiness_score}/100, overall {overall_score}/100.",
        baseline_avg_recall * 100.0,
        dbcanon_avg_recall * 100.0,
        recall_gain_pct
    );

    Ok(GoldenEvalReport {
        generated_at: now_iso8601(),
        total_cases,
        passed_cases,
        baseline_avg_recall,
        dbcanon_avg_recall,
        recall_gain_pct,
        governance_readiness_score,
        overall_score,
        cases: case_results,
        summary,
    })
}

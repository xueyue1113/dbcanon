use std::fs;
use std::path::PathBuf;

use clap::Args;
use dbcanon_core::project::ProjectPaths;
use dbcanon_export::ai_kb::{
    build_ai_kb_bundle_with_context, AiKbContext, AiKbOptions, CHUNKS_JSONL_FILE,
    EVAL_PAIRS_JSONL_FILE, KB_MANIFEST_JSON_FILE, L0_INDEX_MD_FILE,
};
use dbcanon_export::impact::analyze_downstream;
use dbcanon_export::write_text_atomic;
use dbcanon_types::governance::SecurityLevel;
use dbcanon_types::ExportLang;

use crate::CliResult;

#[derive(Debug, Args)]
pub struct AiKbArgs {
    #[arg(
        value_name = "PROJECT_DIR",
        help = "Project directory written by scan --project-dir."
    )]
    pub project: String,
    #[arg(
        long,
        value_name = "DIR",
        help = "Output directory for AI Knowledge Base 2.0 files; defaults to <PROJECT_DIR>/ai-kb."
    )]
    pub out: Option<String>,
    #[arg(
        long = "max-level",
        value_name = "LEVEL",
        default_value = "L4",
        help = "Maximum table security level to include: L1, L2, L3, or L4."
    )]
    pub max_level: String,
    #[arg(
        long,
        value_name = "LANG",
        default_value = "en",
        help = "Output language: en (default) or zh."
    )]
    pub lang: String,
    #[arg(long, help = "Print the generated kb-manifest.json summary to stdout.")]
    pub json: bool,
    #[arg(
        long,
        help = "Validate eval-pairs.jsonl offline and write eval-report.json."
    )]
    pub eval: bool,
    #[arg(
        long,
        help = "Exit non-zero if any eval pair fails validation (requires --eval)."
    )]
    pub strict: bool,
}

pub fn ai_kb_command(args: &AiKbArgs) -> CliResult {
    let max_security_level = SecurityLevel::parse(&args.max_level).ok_or_else(|| {
        format!(
            "invalid --max-level {:?}; expected L1, L2, L3, or L4",
            args.max_level
        )
    })?;
    let lang = ExportLang::parse(&args.lang)?;
    let paths = ProjectPaths::new(args.project.trim());
    if !paths.has_snapshot() {
        return Err(format!(
            "no scan snapshot in project {}; run scan --project-dir first",
            paths.root.display()
        )
        .into());
    }
    let snapshot = paths.annotated_snapshot()?;
    let governance = paths.load_governance().ok();
    let registry = paths.load_registry().ok();
    let dialect = paths
        .load_meta()
        .map(|meta| meta.dialect_name().to_string())
        .unwrap_or_else(|_| "sqlite".to_string());
    let sql_docs = paths
        .load_sql_documents()
        .map(|stored| stored.documents)
        .unwrap_or_default();
    let downstream =
        analyze_downstream(&snapshot.catalog, &snapshot.routines, &dialect, &sql_docs).ok();
    let bundle = build_ai_kb_bundle_with_context(
        &snapshot,
        AiKbContext {
            governance: governance.as_ref(),
            registry: registry.as_ref(),
            downstream: downstream.as_ref(),
            lineage_edges: None,
        },
        AiKbOptions {
            max_security_level,
            lang,
        },
    )?;

    let out_dir = args
        .out
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths.root.join("ai-kb"));
    fs::create_dir_all(&out_dir)?;

    write_text_atomic(&out_dir.join(CHUNKS_JSONL_FILE), &bundle.chunks_jsonl)?;
    write_text_atomic(&out_dir.join(L0_INDEX_MD_FILE), &bundle.l0_index_md)?;
    let scorecard = dbcanon_export::ai_kb::build_ai_kb_scorecard(&bundle, &snapshot);
    let scorecard_json = serde_json::to_string_pretty(&scorecard)
        .map_err(|e| format!("failed to serialize scorecard.json: {e}"))?;
    write_text_atomic(&out_dir.join("scorecard.json"), &scorecard_json)?;
    write_text_atomic(
        &out_dir.join(EVAL_PAIRS_JSONL_FILE),
        &bundle.eval_pairs_jsonl,
    )?;
    if args.eval {
        let report = dbcanon_export::ai_kb::validate_ai_kb_eval_pairs(&bundle, &snapshot);
        let report_json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed to serialize eval-report.json: {e}"))?;
        write_text_atomic(&out_dir.join("eval-report.json"), &report_json)?;
        if args.strict && report.failed > 0 {
            return Err(format!(
                "AI KB eval validation failed: {}/{} pairs failed",
                report.failed, report.total_pairs
            )
            .into());
        }
    }
    write_text_atomic(&out_dir.join(KB_MANIFEST_JSON_FILE), &bundle.manifest_json)?;

    if args.json {
        println!("{}", bundle.manifest_json);
    } else {
        println!(
            "wrote AI Knowledge Base 2.0 -> {} (max_level={}, included_tables={}, excluded_by_security={}, chunks={}, tokens=~{}, eval_pairs={}, enum_cols={}, metrics={}, lineage_tables={})",
            out_dir.display(),
            bundle.manifest.max_security_level,
            bundle.manifest.included_tables,
            bundle.manifest.excluded_tables_by_security,
            bundle.manifest.total_chunks,
            bundle.manifest.total_tokens,
            bundle.manifest.eval_pair_count,
            bundle.manifest.profiled_enum_columns,
            bundle.manifest.metric_chunks,
            bundle.manifest.lineage_linked_tables
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    use dbcanon_core::governance::save_governance;
    use dbcanon_types::governance::{
        ColumnGovernance, GovernanceDocument, MaskPolicy, PiiCategory, PiiState, TableGovernance,
    };
    use dbcanon_types::{Catalog, ColumnMeta, ScanSnapshot, TableMeta};

    fn temp_project(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-aikb-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ai_kb_command_writes_bundle_and_enforces_max_security_level() {
        let dir = temp_project("l2");
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "public_catalog".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Product list".to_string()),
                        columns: vec![ColumnMeta {
                            name: "id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("Primary key".to_string()),
                            primary_key: true,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                    TableMeta {
                        name: "hr_payroll".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Salaries".to_string()),
                        columns: vec![ColumnMeta {
                            name: "bank_card".to_string(),
                            data_type: "varchar".to_string(),
                            nullable: false,
                            comment: Some("Account".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths.ensure_layout().unwrap();
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();

        let mut gov = GovernanceDocument::default();
        gov.tables.insert(
            "public_catalog".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L1),
                owner: Some("catalog-team".to_string()),
                domain: Some("Catalog".to_string()),
                tags: Vec::new(),
                columns: BTreeMap::new(),
            },
        );
        let mut payroll_cols = BTreeMap::new();
        payroll_cols.insert(
            "bank_card".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L4),
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::BankCard),
                mask_policy: Some(MaskPolicy::Redact),
                reviewed_by: Some("sec".to_string()),
                reviewed_at: Some("2026-12-22T00:00:00Z".to_string()),
            },
        );
        gov.tables.insert(
            "hr_payroll".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L4),
                owner: Some("hr-team".to_string()),
                domain: Some("HR".to_string()),
                tags: Vec::new(),
                columns: payroll_cols,
            },
        );
        save_governance(&paths.governance_path(), &gov).unwrap();

        let args = AiKbArgs {
            project: dir.to_string_lossy().into_owned(),
            out: None,
            max_level: "L2".to_string(),
            lang: "en".to_string(),
            json: false,
            eval: false,
            strict: false,
        };
        ai_kb_command(&args).unwrap();

        let out_dir = dir.join("ai-kb");
        for name in [
            CHUNKS_JSONL_FILE,
            L0_INDEX_MD_FILE,
            EVAL_PAIRS_JSONL_FILE,
            KB_MANIFEST_JSON_FILE,
        ] {
            assert!(out_dir.join(name).is_file(), "missing {name}");
        }
        let chunks = fs::read_to_string(out_dir.join(CHUNKS_JSONL_FILE)).unwrap();
        assert!(chunks.contains("public_catalog"));
        assert!(!chunks.contains("hr_payroll"));
        assert!(!chunks.contains("bank_card"));
        let _ = fs::remove_dir_all(&dir);
    }
}

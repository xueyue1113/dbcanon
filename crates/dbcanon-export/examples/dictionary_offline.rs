use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use dbcanon_export::dictionary::{render_dictionary_html, DictionaryOptions};
use dbcanon_export::impact::{analyze_downstream, DownstreamReport};
use dbcanon_export::remediation::{build_remediations, reconcile_remediations, RemediationInput};
use dbcanon_export::remediation_doc::render_remediation_markdown;
use dbcanon_types::{ExportLang, ScanSnapshot, SqlDocument};

#[derive(serde::Deserialize)]
struct StoredDocuments {
    #[serde(default)]
    documents: Vec<SqlDocument>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: dictionary_offline <assets-dir> <out-dir> [lang] [sql-dir]");
        std::process::exit(2);
    }
    let assets = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    let lang = match args.get(3).map(String::as_str) {
        Some("en") => ExportLang::En,
        _ => ExportLang::Zh,
    };
    let snapshot: ScanSnapshot =
        serde_json::from_str(&fs::read_to_string(assets.join("snapshot.json")).unwrap()).unwrap();
    let registry = dbcanon_export::read_registry_json(assets.join("registry.json")).ok();
    let dialect = fs::read_to_string(assets.join("project.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<BTreeMap<String, String>>(&text).ok())
        .and_then(|meta| meta.get("db_type").cloned())
        .unwrap_or_else(|| "doris".to_string());
    let mut documents: Vec<SqlDocument> = Vec::new();
    let stored = fs::read_to_string(assets.join("sql_documents.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<StoredDocuments>(&text).ok());
    if let Some(stored) = stored {
        documents = stored.documents;
    }
    for path in args.iter().skip(4) {
        if let Ok(text) = fs::read_to_string(path) {
            documents.push(SqlDocument {
                source_kind: dbcanon_types::SourceKind::SqlFile,
                source_name: Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone()),
                relative_path: Some(path.clone()),
                dialect: dialect.clone(),
                text,
            });
        }
    }
    let started = std::time::Instant::now();
    let downstream =
        analyze_downstream(&snapshot.catalog, &snapshot.routines, &dialect, &documents);
    let report = match downstream {
        Ok(report) => report,
        Err(error) => {
            eprintln!("downstream analysis failed: {error}");
            DownstreamReport::default()
        }
    };
    let generated_at = iso_now();
    let html = render_dictionary_html(
        &snapshot,
        registry.as_ref(),
        Some(&report),
        &[],
        DictionaryOptions {
            lang,
            generated_at: &generated_at,
            source_label: "snapshot.json",
        },
    );
    fs::create_dir_all(out).unwrap();
    fs::write(out.join("dictionary.html"), &html).unwrap();
    fs::write(
        out.join("downstream.md"),
        dbcanon_export::impact::render_downstream_markdown(&report, lang),
    )
    .unwrap();
    let remediations = build_remediations(&RemediationInput {
        snapshot: &snapshot,
        registry: registry.as_ref(),
        downstream: Some(&report),
    });
    let reconciled = reconcile_remediations(&remediations, None, None, &generated_at);
    fs::write(
        out.join("remediation.md"),
        render_remediation_markdown(&reconciled, lang),
    )
    .unwrap();
    let mut verified = 0;
    if let Ok(path) = std::env::var("RESCAN_SNAPSHOT") {
        let rescan: ScanSnapshot =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let rescan_registry = std::env::var("RESCAN_REGISTRY")
            .ok()
            .and_then(|path| dbcanon_export::read_registry_json(path).ok());
        let rescanned = reconcile_remediations(
            &remediations,
            Some(&rescan),
            rescan_registry.as_ref(),
            &generated_at,
        );
        verified = rescanned.iter().filter(|entry| entry.verified).count();
        fs::write(
            out.join("remediation-rescanned.md"),
            render_remediation_markdown(&rescanned, lang),
        )
        .unwrap();
    }
    let relations =
        dbcanon_export::relations::build_relations(&snapshot.catalog, Some(&report), &[]);
    println!(
        "tables {} fields {} html {} bytes downstream tables {} partial {} failures {} relations {} remediation {} verified {} in {:?}",
        snapshot.catalog.tables.len(),
        snapshot
            .catalog
            .tables
            .iter()
            .map(|table| table.columns.len())
            .sum::<usize>(),
        html.len(),
        report.tables.len(),
        report.partial_statements,
        report.failures.len(),
        relations.relations.len(),
        reconciled.len(),
        verified,
        started.elapsed()
    );
}

fn iso_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0);
    let days = (seconds / 86400) as i64;
    let clock = seconds % 86400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        clock / 3600,
        clock % 3600 / 60,
        clock % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let day_of_era = z - era * 146097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

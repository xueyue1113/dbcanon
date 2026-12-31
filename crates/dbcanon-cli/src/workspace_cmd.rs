use std::path::Path;

use clap::Subcommand;
use dbcanon_core::ai_requests::{
    dismiss_request, list_requests, resolve_request, AiRequestFilter, AiRequestStatus,
};
use dbcanon_core::annotations::set_human_annotation_with_meta;
use dbcanon_types::time::now_iso8601;
use serde_json::{json, Value};

use crate::mcp::asset_tools::read_saved_sql_entries;
use crate::mcp::write_tools::save_sql_query_file;
use crate::CliResult;

const ANNOTATIONS_FILE: &str = "annotations.yaml";
const TABLE_NOTE_COLUMN: &str = "__table__";

#[derive(Debug, Subcommand)]
pub enum AiRequestsCommand {
    #[command(about = "List AI-to-human governance review requests in the project.")]
    List {
        #[arg(
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Project directory."
        )]
        project_dir: String,
        #[arg(
            long,
            value_name = "STATUS",
            default_value = "all",
            help = "Filter by status: open, resolved, dismissed, or all."
        )]
        status: String,
        #[arg(long, help = "Print JSON output.")]
        json: bool,
    },
    #[command(
        about = "Resolve an AI review request and optionally write back the answer to annotations.yaml."
    )]
    Resolve {
        #[arg(
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Project directory."
        )]
        project_dir: String,
        #[arg(long, value_name = "ID", help = "AI request identifier.")]
        id: String,
        #[arg(long, value_name = "TEXT", help = "Resolution answer text.")]
        answer: String,
        #[arg(
            long,
            help = "Write the resolution into annotations.yaml as a confirmed human note (column-level or __table__ for table-level requests)."
        )]
        apply_note: bool,
    },
    #[command(about = "Dismiss an AI review request with an optional reason.")]
    Dismiss {
        #[arg(
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Project directory."
        )]
        project_dir: String,
        #[arg(long, value_name = "ID", help = "AI request identifier.")]
        id: String,
        #[arg(long, value_name = "TEXT", help = "Optional dismissal reason.")]
        reason: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum QueriesCommand {
    #[command(about = "List saved SQL snippets from queries/*.sql.")]
    List {
        #[arg(
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Project directory."
        )]
        project_dir: String,
        #[arg(long, help = "Print JSON output.")]
        json: bool,
    },
    #[command(
        about = "Save a reusable SQL snippet into queries/<slug>.sql with sidecar metadata."
    )]
    Save {
        #[arg(
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Project directory."
        )]
        project_dir: String,
        #[arg(long, value_name = "TITLE", help = "Human-readable query title.")]
        title: String,
        #[arg(long, value_name = "SQL", help = "SQL query body.")]
        sql: String,
        #[arg(long, value_name = "TEXT", help = "Optional query description.")]
        description: Option<String>,
    },
}

pub(crate) fn parse_status_filter(raw: &str) -> Result<Option<AiRequestStatus>, String> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "" | "all" => Ok(None),
        "open" => Ok(Some(AiRequestStatus::Open)),
        "resolved" => Ok(Some(AiRequestStatus::Resolved)),
        "dismissed" => Ok(Some(AiRequestStatus::Dismissed)),
        _ => Err(format!(
            "invalid status '{raw}': expected open, resolved, dismissed, or all"
        )),
    }
}

pub(crate) fn run_ai_requests_resolve(
    project_root: &Path,
    id: &str,
    answer: &str,
    apply_note: bool,
) -> Result<Value, String> {
    let resolved = resolve_request(project_root, id, answer, "human").map_err(|e| e.to_string())?;
    let note_column = if apply_note {
        let col_key = resolved
            .column
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .unwrap_or(TABLE_NOTE_COLUMN);
        let annotations_path = project_root.join(ANNOTATIONS_FILE);
        let now = now_iso8601();
        set_human_annotation_with_meta(
            &annotations_path,
            &resolved.table,
            col_key,
            Some(answer),
            Some(&now),
            Some("human"),
        )
        .map_err(|e| e.to_string())?;
        Some(col_key.to_string())
    } else {
        None
    };
    Ok(json!({
        "request": resolved,
        "applied_note": apply_note,
        "note_column": note_column,
    }))
}

pub fn run_ai_requests(command: AiRequestsCommand) -> CliResult {
    match command {
        AiRequestsCommand::List {
            project_dir,
            status,
            json: as_json,
        } => {
            let status_filter = parse_status_filter(&status)?;
            let filter = AiRequestFilter {
                status: status_filter,
                ..AiRequestFilter::default()
            };
            let items = list_requests(Path::new(&project_dir), &filter)?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "total": items.len(),
                        "requests": items,
                    }))?
                );
            } else if items.is_empty() {
                println!("No AI review requests found.");
            } else {
                for item in items {
                    let target = match item.column.as_deref().filter(|c| !c.is_empty()) {
                        Some(col) => format!("{}.{}", item.table, col),
                        None => item.table.clone(),
                    };
                    println!(
                        "[{}] {} ({}) {} - {}",
                        item.status.as_str(),
                        item.id,
                        item.priority.as_str(),
                        target,
                        item.question
                    );
                }
            }
        }
        AiRequestsCommand::Resolve {
            project_dir,
            id,
            answer,
            apply_note,
        } => {
            let result =
                run_ai_requests_resolve(Path::new(&project_dir), &id, &answer, apply_note)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        AiRequestsCommand::Dismiss {
            project_dir,
            id,
            reason,
        } => {
            let updated =
                dismiss_request(Path::new(&project_dir), &id, reason.as_deref(), "human")?;
            println!("{}", serde_json::to_string_pretty(&updated)?);
        }
    }
    Ok(())
}

pub fn run_queries(command: QueriesCommand) -> CliResult {
    match command {
        QueriesCommand::List {
            project_dir,
            json: as_json,
        } => {
            let items = read_saved_sql_entries(Path::new(&project_dir));
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "total": items.len(),
                        "queries": items,
                    }))?
                );
            } else if items.is_empty() {
                println!("No saved SQL queries found.");
            } else {
                for item in items {
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                    let title = item.get("title").and_then(Value::as_str).unwrap_or(name);
                    let file = item.get("file").and_then(Value::as_str).unwrap_or("");
                    println!("{name}\t{title}\t{file}");
                }
            }
        }
        QueriesCommand::Save {
            project_dir,
            title,
            sql,
            description,
        } => {
            let result = save_sql_query_file(
                Path::new(&project_dir),
                &title,
                &sql,
                description.as_deref(),
                &[],
                None,
            )?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
    }
    Ok(())
}

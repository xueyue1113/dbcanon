use std::path::Path;

use clap::Subcommand;
use dbcanon_core::kb_ingest::{
    self, IngestOutcome, IngestStatus, KbIndexDocument, SearchHit, ShownDocument,
};
use dbcanon_types::DbCanonError;

use crate::{CliResult, OutputFormat};

const TEXT_FILE_LIMIT: usize = 40;
const DIGEST_PREVIEW: usize = 12;

#[derive(Debug, Subcommand)]
pub enum KbCommand {
    #[command(
        about = "Ingest a directory of Markdown files (frontmatter-declared source, content hash, inverted index)."
    )]
    Ingest {
        #[arg(
            long,
            value_name = "DIR",
            help = "Directory holding the Markdown files; subdirectories are read recursively."
        )]
        dir: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory that receives kb/docs/<sha256>.json and kb/index.json."
        )]
        project: String,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
        format: OutputFormat,
    },
    #[command(about = "List ingested documents with source type, path, version count and time.")]
    List {
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory holding kb/index.json."
        )]
        project: String,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
        format: OutputFormat,
    },
    #[command(about = "Search the ingested documents and print snippets with source evidence.")]
    Search {
        #[arg(
            long,
            value_name = "QUERY",
            help = "Words or characters to search for."
        )]
        q: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory holding kb/index.json."
        )]
        project: String,
        #[arg(
            long,
            default_value_t = 10,
            help = "Maximum number of documents to print."
        )]
        limit: usize,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
        format: OutputFormat,
    },
    #[command(about = "Print one document: metadata, versions, mentions and body.")]
    Show {
        #[arg(value_name = "ID", help = "Document id printed by kb list.")]
        id: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory holding kb/index.json."
        )]
        project: String,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
        format: OutputFormat,
    },
    #[command(about = "Make an older stored version of one document current again.")]
    Rollback {
        #[arg(value_name = "ID", help = "Document id printed by kb list.")]
        id: String,
        #[arg(
            long,
            value_name = "SHA256",
            help = "Digest of the version to restore; kb show lists every stored digest."
        )]
        to: String,
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory holding kb/index.json."
        )]
        project: String,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
        format: OutputFormat,
    },
    #[command(about = "Rebuild kb/index.json from the stored document versions.")]
    Reindex {
        #[arg(long, value_name = "DIR", help = "Project directory holding kb/docs.")]
        project: String,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text, help = "Output format.")]
        format: OutputFormat,
    },
}

pub fn run_kb(command: KbCommand) -> CliResult {
    match command {
        KbCommand::Ingest {
            dir,
            project,
            format,
        } => {
            let outcome = kb_ingest::ingest_dir(Path::new(&project), Path::new(&dir))?;
            match format {
                OutputFormat::Json => print_json(&outcome)?,
                OutputFormat::Text => print_ingest(&outcome),
            }
        }
        KbCommand::List { project, format } => {
            let documents = kb_ingest::list_documents(Path::new(&project))?;
            match format {
                OutputFormat::Json => print_json(&documents)?,
                OutputFormat::Text => print_list(&documents),
            }
        }
        KbCommand::Search {
            q,
            project,
            limit,
            format,
        } => {
            let hits = kb_ingest::search_documents(Path::new(&project), &q, limit)?;
            match format {
                OutputFormat::Json => print_json(&hits)?,
                OutputFormat::Text => print_search(&q, &hits),
            }
        }
        KbCommand::Show {
            id,
            project,
            format,
        } => {
            let shown = kb_ingest::show_document(Path::new(&project), &id)?;
            match format {
                OutputFormat::Json => print_json(&shown)?,
                OutputFormat::Text => print_show(&shown),
            }
        }
        KbCommand::Rollback {
            id,
            to,
            project,
            format,
        } => {
            let shown = kb_ingest::rollback_document(Path::new(&project), &id, &to)?;
            match format {
                OutputFormat::Json => print_json(&shown)?,
                OutputFormat::Text => print_rollback(&shown),
            }
        }
        KbCommand::Reindex { project, format } => {
            let summary = kb_ingest::reindex(Path::new(&project))?;
            match format {
                OutputFormat::Json => print_json(&summary)?,
                OutputFormat::Text => println!(
                    "重建索引完成：文档 {} 篇 · 版本 {} 个 · 索引词 {} 个\n  写入 {}",
                    summary.document_count,
                    summary.version_count,
                    summary.token_count,
                    summary.kb_dir
                ),
            }
        }
    }
    Ok(())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), DbCanonError> {
    let text = serde_json::to_string_pretty(value).map_err(|error| {
        DbCanonError::InvalidInput(format!("json serialization failed: {error}"))
    })?;
    println!("{text}");
    Ok(())
}

fn print_ingest(outcome: &IngestOutcome) {
    println!("摄入 {} 个 Markdown 文件", outcome.scanned);
    println!(
        "  新增文档 {} · 新版本 {} · 未变化 {} · 内容重复 {} · 失败 {}",
        outcome.ingested,
        outcome.new_versions,
        outcome.unchanged,
        outcome.duplicates,
        outcome.failed
    );
    println!(
        "  文档 {} 篇 · 版本 {} 个 · 索引词 {} 个",
        outcome.document_count, outcome.version_count, outcome.token_count
    );
    println!("  写入 {}", outcome.kb_dir);
    for file in outcome.files.iter().take(TEXT_FILE_LIMIT) {
        let mut line = format!(
            "  [{}] {} {}",
            status_label(file.status),
            short_digest(&file.sha256),
            file.path
        );
        if let Some(note) = &file.note {
            line.push_str(&format!(" — {note}"));
        }
        println!("{line}");
    }
    if outcome.files.len() > TEXT_FILE_LIMIT {
        println!(
            "  …其余 {} 个文件省略（用 --format json 看全部）",
            outcome.files.len() - TEXT_FILE_LIMIT
        );
    }
}

fn print_list(documents: &[KbIndexDocument]) {
    let versions: usize = documents
        .iter()
        .map(|document| document.versions.len())
        .sum();
    println!("共 {} 篇文档 · {} 个版本", documents.len(), versions);
    for document in documents {
        println!(
            "  {}  {}  {}  {}  {} 个版本  {}",
            document.id,
            document.source_type.label(),
            document.source_path,
            document.title,
            document.versions.len(),
            document.ingested_at
        );
    }
}

fn print_search(query: &str, hits: &[SearchHit]) {
    println!("命中 {} 篇（查询：{query}）", hits.len());
    for (index, hit) in hits.iter().enumerate() {
        println!(
            "[{}] 得分 {}  {}  {}  {}  sha256:{}  {}",
            index + 1,
            hit.score,
            hit.id,
            hit.source_path,
            hit.source_type.label(),
            short_digest(&hit.sha256),
            hit.source_mtime.as_deref().unwrap_or("来源时间未知")
        );
        for snippet in &hit.snippets {
            println!("    {snippet}");
        }
    }
}

fn print_show(shown: &ShownDocument) {
    let document = &shown.document;
    println!("{}  {}", document.id, document.title);
    println!(
        "  来源类型：{}{}",
        document.source_type.label(),
        if document.source_type_declared {
            "（frontmatter 声明）"
        } else {
            "（来源未声明）"
        }
    );
    println!("  来源路径：{}", document.source_path);
    if let Some(declared) = &document.declared_source_path {
        println!("  原始路径：{declared}");
    }
    println!("  sha256：{}", document.sha256);
    println!(
        "  来源时间：{}",
        document.source_mtime.as_deref().unwrap_or("未知")
    );
    println!("  摄入时间：{}", document.ingested_at);
    println!("  版本：{} 个", shown.versions.len());
    for sha in &shown.versions {
        let marker = if sha == &document.sha256 {
            " ← 当前"
        } else {
            ""
        };
        println!("    {sha}{marker}");
    }
    if document.mentions.is_empty() {
        println!("  提及：无");
    } else {
        println!("  提及（{}）：", kb_ingest::MENTION_STATUS_UNCONFIRMED);
        for mention in &document.mentions {
            println!("    {} — {}", mention_path(mention), mention.evidence);
        }
    }
    for note in &document.notes {
        println!("  备注：{note}");
    }
    println!("---");
    println!("{}", document.body);
}

fn print_rollback(shown: &ShownDocument) {
    println!(
        "已回滚 {} 到版本 {}\n  当前版本：{}\n  可用版本：{}",
        shown.document.id,
        short_digest(&shown.document.sha256),
        short_digest(&shown.document.sha256),
        shown
            .versions
            .iter()
            .map(|sha| short_digest(sha))
            .collect::<Vec<String>>()
            .join(", ")
    );
}

fn mention_path(mention: &kb_ingest::Mention) -> String {
    match &mention.column {
        Some(column) => format!("{}.{column}", mention.table),
        None => mention.table.clone(),
    }
}

fn short_digest(sha256: &str) -> String {
    if sha256.len() <= DIGEST_PREVIEW {
        return sha256.to_string();
    }
    format!("{}…", &sha256[..DIGEST_PREVIEW])
}

fn status_label(status: IngestStatus) -> &'static str {
    match status {
        IngestStatus::Ingested => "新增",
        IngestStatus::NewVersion => "新版本",
        IngestStatus::Unchanged => "未变化",
        IngestStatus::Duplicate => "重复",
        IngestStatus::Failed => "失败",
    }
}

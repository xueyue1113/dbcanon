use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::parser::{ParsedDocument, SectionKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChunkKind {
    Prose,
    Table,
    Sql,
}

impl From<SectionKind> for ChunkKind {
    fn from(value: SectionKind) -> Self {
        match value {
            SectionKind::Prose => Self::Prose,
            SectionKind::Table => Self::Table,
            SectionKind::Sql => Self::Sql,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentChunk {
    pub id: String,
    pub source_path: String,
    pub title: String,
    pub breadcrumb: Vec<String>,
    pub kind: ChunkKind,
    pub text: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content_hash: String,
    pub frontmatter: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkOptions {
    pub max_chars: usize,
    pub overlap_chars: usize,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_chars: 1200,
            overlap_chars: 120,
        }
    }
}

fn hash_text(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn chunk_document(doc: &ParsedDocument, options: &ChunkOptions) -> Vec<DocumentChunk> {
    let mut chunks = Vec::new();
    let max_chars = options.max_chars.max(64);
    let mut seq = 0usize;

    for section in &doc.sections {
        let trimmed = section.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let kind: ChunkKind = section.kind.into();
        if kind != ChunkKind::Prose || trimmed.chars().count() <= max_chars {
            let hash = hash_text(trimmed);
            chunks.push(DocumentChunk {
                id: format!("{}#chunk-{seq}", doc.source_path),
                source_path: doc.source_path.clone(),
                title: doc.title.clone(),
                breadcrumb: section.breadcrumb.clone(),
                kind,
                text: trimmed.to_string(),
                start_line: section.start_line,
                end_line: section.end_line.max(section.start_line),
                content_hash: hash,
                frontmatter: doc.frontmatter.clone(),
            });
            seq += 1;
            continue;
        }

        let lines: Vec<&str> = section.text.lines().collect();
        let mut cur_lines: Vec<&str> = Vec::new();
        let mut cur_len = 0usize;
        let mut cur_start = section.start_line;
        for (offset, line) in lines.iter().enumerate() {
            let line_len = line.chars().count() + 1;
            if !cur_lines.is_empty() && cur_len + line_len > max_chars {
                let text = cur_lines.join("\n").trim().to_string();
                let end_line = section.start_line + offset.saturating_sub(1);
                if !text.is_empty() {
                    let hash = hash_text(&text);
                    chunks.push(DocumentChunk {
                        id: format!("{}#chunk-{seq}", doc.source_path),
                        source_path: doc.source_path.clone(),
                        title: doc.title.clone(),
                        breadcrumb: section.breadcrumb.clone(),
                        kind,
                        text,
                        start_line: cur_start,
                        end_line: end_line.max(cur_start),
                        content_hash: hash,
                        frontmatter: doc.frontmatter.clone(),
                    });
                    seq += 1;
                }
                let mut overlap_lines = Vec::new();
                let mut overlap_len = 0usize;
                for prev in cur_lines.iter().rev() {
                    if overlap_len + prev.chars().count() > options.overlap_chars {
                        break;
                    }
                    overlap_len += prev.chars().count() + 1;
                    overlap_lines.push(*prev);
                }
                overlap_lines.reverse();
                cur_start = (section.start_line + offset).saturating_sub(overlap_lines.len());
                cur_len = overlap_lines.iter().map(|s| s.chars().count() + 1).sum();
                cur_lines = overlap_lines;
            }
            cur_lines.push(line);
            cur_len += line_len;
        }
        let tail = cur_lines.join("\n").trim().to_string();
        if !tail.is_empty() {
            let hash = hash_text(&tail);
            chunks.push(DocumentChunk {
                id: format!("{}#chunk-{seq}", doc.source_path),
                source_path: doc.source_path.clone(),
                title: doc.title.clone(),
                breadcrumb: section.breadcrumb.clone(),
                kind,
                text: tail,
                start_line: cur_start,
                end_line: section.end_line.max(cur_start),
                content_hash: hash,
                frontmatter: doc.frontmatter.clone(),
            });
            seq += 1;
        }
    }
    chunks
}

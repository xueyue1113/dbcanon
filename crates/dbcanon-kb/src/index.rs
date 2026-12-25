use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::chunker::{ChunkKind, DocumentChunk};
use crate::config::KbError;

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0xF900..=0xFAFF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

pub fn tokenize_cjk(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii_buf = String::new();
    let mut cjk_run: Vec<char> = Vec::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if !buf.is_empty() {
            out.push(buf.to_ascii_lowercase());
            buf.clear();
        }
    };
    let flush_cjk = |run: &mut Vec<char>, out: &mut Vec<String>| {
        for ch in run.iter() {
            out.push(ch.to_string());
        }
        for pair in run.windows(2) {
            let mut bigram = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
            bigram.push(pair[0]);
            bigram.push(pair[1]);
            out.push(bigram);
        }
        run.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            flush_cjk(&mut cjk_run, &mut tokens);
            ascii_buf.push(ch);
        } else if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut tokens);
            cjk_run.push(ch);
        } else {
            flush_ascii(&mut ascii_buf, &mut tokens);
            flush_cjk(&mut cjk_run, &mut tokens);
        }
    }
    flush_ascii(&mut ascii_buf, &mut tokens);
    flush_cjk(&mut cjk_run, &mut tokens);
    tokens
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub chunk_id: String,
    pub source_path: String,
    pub title: String,
    pub breadcrumb: Vec<String>,
    pub kind: ChunkKind,
    pub start_line: usize,
    pub end_line: usize,
    pub score: f32,
    pub snippet: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Bm25Index {
    chunks: Vec<DocumentChunk>,
    doc_lens: Vec<usize>,
    avgdl: f32,
    postings: BTreeMap<String, Vec<(usize, u32)>>,
    id_to_idx: BTreeMap<String, usize>,
    content_hashes: BTreeMap<String, String>,
}

impl Bm25Index {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn chunks(&self) -> &[DocumentChunk] {
        &self.chunks
    }

    pub fn upsert_chunks(&mut self, incoming: Vec<DocumentChunk>) -> usize {
        let mut updated = 0usize;
        let mut changed = false;
        for chunk in incoming {
            if let Some(prev_hash) = self.content_hashes.get(&chunk.id) {
                if prev_hash == &chunk.content_hash {
                    continue;
                }
            }
            self.content_hashes
                .insert(chunk.id.clone(), chunk.content_hash.clone());
            if let Some(&idx) = self.id_to_idx.get(&chunk.id) {
                self.chunks[idx] = chunk;
            } else {
                let idx = self.chunks.len();
                self.id_to_idx.insert(chunk.id.clone(), idx);
                self.chunks.push(chunk);
            }
            updated += 1;
            changed = true;
        }
        if changed {
            self.rebuild_postings();
        }
        updated
    }

    pub fn remove_source(&mut self, source_path: &str) -> usize {
        let before = self.chunks.len();
        self.chunks.retain(|c| c.source_path != source_path);
        let removed = before.saturating_sub(self.chunks.len());
        if removed > 0 {
            self.id_to_idx.clear();
            self.content_hashes.clear();
            for (idx, chunk) in self.chunks.iter().enumerate() {
                self.id_to_idx.insert(chunk.id.clone(), idx);
                self.content_hashes
                    .insert(chunk.id.clone(), chunk.content_hash.clone());
            }
            self.rebuild_postings();
        }
        removed
    }

    fn rebuild_postings(&mut self) {
        self.postings.clear();
        self.doc_lens.clear();
        let mut total_len = 0usize;
        for (doc_idx, chunk) in self.chunks.iter().enumerate() {
            let combined = format!(
                "{} {} {}",
                chunk.title,
                chunk.breadcrumb.join(" "),
                chunk.text
            );
            let tokens = tokenize_cjk(&combined);
            let doc_len = tokens.len();
            self.doc_lens.push(doc_len);
            total_len += doc_len;
            let mut tf: HashMap<String, u32> = HashMap::new();
            for tok in tokens {
                *tf.entry(tok).or_insert(0) += 1;
            }
            for (term, freq) in tf {
                self.postings.entry(term).or_default().push((doc_idx, freq));
            }
        }
        self.avgdl = if self.chunks.is_empty() {
            0.0
        } else {
            total_len as f32 / self.chunks.len() as f32
        };
    }

    pub fn search(&self, query: &str, top_k: usize) -> Vec<SearchHit> {
        if self.chunks.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let q_tokens = tokenize_cjk(query);
        if q_tokens.is_empty() {
            return Vec::new();
        }
        let k1 = 1.5_f32;
        let b = 0.75_f32;
        let n_docs = self.chunks.len() as f32;
        let avgdl = self.avgdl.max(1.0);
        let mut scores: HashMap<usize, f32> = HashMap::new();

        for term in &q_tokens {
            let Some(posting) = self.postings.get(term) else {
                continue;
            };
            let df = posting.len() as f32;
            let idf = ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln();
            for &(doc_idx, tf) in posting {
                let dl = self.doc_lens[doc_idx] as f32;
                let tf_f = tf as f32;
                let denom = tf_f + k1 * (1.0 - b + b * (dl / avgdl));
                let score = idf * ((tf_f * (k1 + 1.0)) / denom);
                *scores.entry(doc_idx).or_insert(0.0) += score;
            }
        }

        let mut ranked: Vec<(usize, f32)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.truncate(top_k);

        ranked
            .into_iter()
            .map(|(doc_idx, score)| {
                let chunk = &self.chunks[doc_idx];
                SearchHit {
                    chunk_id: chunk.id.clone(),
                    source_path: chunk.source_path.clone(),
                    title: chunk.title.clone(),
                    breadcrumb: chunk.breadcrumb.clone(),
                    kind: chunk.kind,
                    start_line: chunk.start_line,
                    end_line: chunk.end_line,
                    score,
                    snippet: make_snippet(&chunk.text, 180),
                }
            })
            .collect()
    }

    pub fn save_json(&self, path: &Path) -> Result<(), KbError> {
        let json = serde_json::to_vec(self).map_err(|e| KbError::Serialization(e.to_string()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_file_name(format!(
            ".{}.tmp-{}",
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("bm25.json"),
            std::process::id()
        ));
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load_json(path: &Path) -> Result<Self, KbError> {
        let raw = fs::read_to_string(path)?;
        serde_json::from_str(&raw).map_err(|e| KbError::Serialization(e.to_string()))
    }
}

fn make_snippet(text: &str, max_chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in flat.chars().enumerate() {
        if idx >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

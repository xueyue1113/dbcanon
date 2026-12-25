use std::fs;
use std::path::PathBuf;

use dbcanon_kb::config::SourceKind;
use dbcanon_kb::index::Bm25Index;
use dbcanon_kb::scanner::redact_kb_text;
use serde_json::{json, Map, Value};

use crate::storage_cmd::{kb_index_path, load_kb_or_default, resolve_source_dir};

use super::handlers::{optional_positive_int_arg, required_string_arg};
use super::protocol::{jsonrpc_error, tool_result_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

const DEFAULT_KB_LIMIT: usize = 10;
const MAX_KB_LIMIT: usize = 50;
const DEFAULT_MAX_CHARS: usize = 8000;
const MAX_DOC_CHARS: usize = 32000;

impl<'a> McpServer<'a> {
    pub(super) fn call_search_knowledge_base(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let query = match required_string_arg(args, "query") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let limit = match optional_positive_int_arg(args, "limit", MAX_KB_LIMIT as u64) {
            Ok(v) => v.map(|n| n as usize).unwrap_or(DEFAULT_KB_LIMIT),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let idx_path = kb_index_path(&self.context.root_dir);
        if !idx_path.exists() {
            let payload = json!({
                "query": query,
                "indexed": false,
                "hits": [],
                "note": "No local KB index found. Configure .dbcanon/knowledge-sources.yaml and run `dbcanon kb-source index`.",
            });
            return tool_result_ok(req_id, &payload);
        }
        let index = match Bm25Index::load_json(&idx_path) {
            Ok(idx) => idx,
            Err(err) => {
                return tool_result_error(req_id, format!("Failed to load KB index: {err}"));
            }
        };
        let hits = index.search(&query, limit);
        let payload = json!({
            "query": query,
            "indexed": true,
            "total_chunks": index.len(),
            "hit_count": hits.len(),
            "hits": hits,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_read_knowledge_doc(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let requested_path = match required_string_arg(args, "path") {
            Ok(v) => v,
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let max_chars = match optional_positive_int_arg(args, "max_chars", MAX_DOC_CHARS as u64) {
            Ok(v) => v.map(|n| n as usize).unwrap_or(DEFAULT_MAX_CHARS),
            Err(m) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, m),
        };
        let config = load_kb_or_default(&self.context.root_dir);
        let allowed_roots: Vec<PathBuf> = config
            .sources
            .iter()
            .filter(|s| s.enabled && s.kind == SourceKind::LocalDir)
            .map(|s| resolve_source_dir(&self.context.root_dir, &s.uri))
            .filter_map(|p| fs::canonicalize(p).ok())
            .collect();
        if allowed_roots.is_empty() {
            return tool_result_error(
                req_id,
                "No enabled local-dir knowledge sources configured.".to_string(),
            );
        }
        let rel = PathBuf::from(&requested_path);
        let candidate = if rel.is_absolute() {
            rel
        } else {
            self.context.root_dir.join(rel)
        };
        let canonical = match fs::canonicalize(&candidate) {
            Ok(p) => p,
            Err(_) => {
                return tool_result_error(
                    req_id,
                    format!("Knowledge document not found or inaccessible: {requested_path}"),
                );
            }
        };
        if !allowed_roots.iter().any(|root| canonical.starts_with(root)) {
            return tool_result_error(
                req_id,
                "Access denied: path is outside configured knowledge sources.".to_string(),
            );
        }
        let raw = match fs::read_to_string(&canonical) {
            Ok(text) => text,
            Err(err) => {
                return tool_result_error(req_id, format!("Failed to read document: {err}"));
            }
        };
        let (redacted, redaction_count) = redact_kb_text(&raw);
        let total_chars = redacted.chars().count();
        let truncated = total_chars > max_chars;
        let content: String = if truncated {
            redacted.chars().take(max_chars).collect()
        } else {
            redacted
        };
        let payload = json!({
            "path": requested_path,
            "redaction_count": redaction_count,
            "truncated": truncated,
            "total_chars": total_chars,
            "content": content,
        });
        tool_result_ok(req_id, &payload)
    }
}

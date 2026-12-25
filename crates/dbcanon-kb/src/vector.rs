use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::KbError;
use crate::index::SearchHit;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuantizedVector {
    pub dims: usize,
    pub scale: f32,
    pub values: Vec<i8>,
}

pub fn quantize_f32_to_i8(vec: &[f32]) -> QuantizedVector {
    let max_abs = vec
        .iter()
        .map(|v| v.abs())
        .fold(0.0_f32, |acc, v| acc.max(v));
    if max_abs == 0.0 || vec.is_empty() {
        return QuantizedVector {
            dims: vec.len(),
            scale: 1.0,
            values: vec![0; vec.len()],
        };
    }
    let scale = max_abs / 127.0;
    let values = vec
        .iter()
        .map(|v| (v / scale).round().clamp(-127.0, 127.0) as i8)
        .collect();
    QuantizedVector {
        dims: vec.len(),
        scale,
        values,
    }
}

pub fn cosine_i8(a: &QuantizedVector, b: &QuantizedVector) -> f32 {
    if a.dims != b.dims || a.dims == 0 {
        return 0.0;
    }
    let mut dot = 0_i64;
    let mut norm_a = 0_i64;
    let mut norm_b = 0_i64;
    for (&x, &y) in a.values.iter().zip(b.values.iter()) {
        let xi = x as i64;
        let yi = y as i64;
        dot += xi * yi;
        norm_a += xi * xi;
        norm_b += yi * yi;
    }
    if norm_a == 0 || norm_b == 0 {
        return 0.0;
    }
    dot as f32 / ((norm_a as f32).sqrt() * (norm_b as f32).sqrt())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorHit {
    pub chunk_id: String,
    pub score: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VectorIndex {
    vectors: BTreeMap<String, QuantizedVector>,
}

impl VectorIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert(&mut self, chunk_id: impl Into<String>, vec: &[f32]) {
        self.vectors
            .insert(chunk_id.into(), quantize_f32_to_i8(vec));
    }

    pub fn remove(&mut self, chunk_id: &str) {
        self.vectors.remove(chunk_id);
    }

    pub fn len(&self) -> usize {
        self.vectors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vectors.is_empty()
    }

    pub fn search(&self, query: &[f32], top_k: usize) -> Vec<VectorHit> {
        if top_k == 0 || self.vectors.is_empty() {
            return Vec::new();
        }
        let q = quantize_f32_to_i8(query);
        let mut hits: Vec<VectorHit> = self
            .vectors
            .iter()
            .map(|(id, v)| VectorHit {
                chunk_id: id.clone(),
                score: cosine_i8(&q, v),
            })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(top_k);
        hits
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
                .unwrap_or("vectors.json"),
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusedHit {
    pub chunk_id: String,
    pub rrf_score: f32,
    pub bm25_rank: Option<usize>,
    pub vec_rank: Option<usize>,
}

pub fn rrf_fuse(
    bm25_hits: &[SearchHit],
    vec_hits: &[VectorHit],
    k: f32,
    top_n: usize,
) -> Vec<FusedHit> {
    let smooth = if k > 0.0 { k } else { 60.0 };
    let mut map: HashMap<String, FusedHit> = HashMap::new();

    for (idx, hit) in bm25_hits.iter().enumerate() {
        let rank = idx + 1;
        let entry = map.entry(hit.chunk_id.clone()).or_insert(FusedHit {
            chunk_id: hit.chunk_id.clone(),
            rrf_score: 0.0,
            bm25_rank: None,
            vec_rank: None,
        });
        entry.bm25_rank = Some(rank);
        entry.rrf_score += 1.0 / (smooth + rank as f32);
    }

    for (idx, hit) in vec_hits.iter().enumerate() {
        let rank = idx + 1;
        let entry = map.entry(hit.chunk_id.clone()).or_insert(FusedHit {
            chunk_id: hit.chunk_id.clone(),
            rrf_score: 0.0,
            bm25_rank: None,
            vec_rank: None,
        });
        entry.vec_rank = Some(rank);
        entry.rrf_score += 1.0 / (smooth + rank as f32);
    }

    let mut fused: Vec<FusedHit> = map.into_values().collect();
    fused.sort_by(|a, b| {
        b.rrf_score
            .total_cmp(&a.rrf_score)
            .then_with(|| a.chunk_id.cmp(&b.chunk_id))
    });
    fused.truncate(top_n);
    fused
}

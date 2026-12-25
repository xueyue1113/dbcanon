use std::collections::{BTreeSet, HashMap};
use std::mem::size_of;
use std::time::Instant;

use serde::{Deserialize, Serialize};

const DOMAINS: &[&str] = &[
    "orders",
    "users",
    "payments",
    "inventory",
    "ledger",
    "merchants",
    "logistics",
    "events",
    "refunds",
    "settlements",
];

const COL_SUFFIXES: &[&str] = &[
    "id",
    "amount_cents",
    "status",
    "created_at",
    "updated_at",
    "region_code",
    "currency",
    "channel",
    "tenant_id",
    "remark",
];

const LOOKUP_QUERY_COUNT: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntheticCatalogStats {
    pub table_count: usize,
    pub cols_per_table: usize,
    pub total_columns: usize,
    pub index_token_count: usize,
    pub approx_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkReport {
    pub stats: SyntheticCatalogStats,
    pub catalog_build_us: u128,
    pub index_build_us: u128,
    pub lookup_queries: usize,
    pub lookup_total_us: u128,
    pub lookup_avg_us: f64,
    pub lookup_total_ms: f64,
    pub total_hits: usize,
}

struct SyntheticTable {
    name: String,
    columns: Vec<String>,
}

fn split_tokens(ident: &str) -> Vec<String> {
    ident
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

pub fn run_synthetic_benchmark(table_count: usize, cols_per_table: usize) -> BenchmarkReport {
    let catalog_start = Instant::now();
    let mut tables = Vec::with_capacity(table_count);
    for t in 0..table_count {
        let domain = DOMAINS[t % DOMAINS.len()];
        let name = format!("dwd_{domain}_{t:05}");
        let mut columns = Vec::with_capacity(cols_per_table);
        for c in 0..cols_per_table {
            let suffix = COL_SUFFIXES[c % COL_SUFFIXES.len()];
            columns.push(format!("{domain}_{suffix}_{c}"));
        }
        tables.push(SyntheticTable { name, columns });
    }
    let catalog_build_us = catalog_start.elapsed().as_micros();

    let index_start = Instant::now();
    let mut inverted_index: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, table) in tables.iter().enumerate() {
        let mut tokens = BTreeSet::new();
        for tok in split_tokens(&table.name) {
            tokens.insert(tok);
        }
        for col in &table.columns {
            for tok in split_tokens(col) {
                tokens.insert(tok);
            }
        }
        for tok in tokens {
            inverted_index.entry(tok).or_default().push(idx);
        }
    }
    let index_build_us = index_start.elapsed().as_micros();

    let lookup_start = Instant::now();
    let mut total_hits = 0usize;
    for q in 0..LOOKUP_QUERY_COUNT {
        let domain = DOMAINS[q % DOMAINS.len()];
        let suffix = COL_SUFFIXES[(q * 3) % COL_SUFFIXES.len()];
        let first_hits = inverted_index.get(domain);
        let second_hits = inverted_index.get(suffix);
        if let (Some(left), Some(right)) = (first_hits, second_hits) {
            let right_set: BTreeSet<usize> = right.iter().copied().collect();
            total_hits += left.iter().filter(|id| right_set.contains(id)).count();
        }
    }
    let lookup_total_us = lookup_start.elapsed().as_micros();

    let mut approx_bytes = tables.capacity() * size_of::<SyntheticTable>();
    for table in &tables {
        approx_bytes += table.name.capacity();
        approx_bytes += table.columns.capacity() * size_of::<String>();
        for col in &table.columns {
            approx_bytes += col.capacity();
        }
    }
    approx_bytes += inverted_index.len() * (size_of::<String>() + size_of::<Vec<usize>>());
    for (token, postings) in &inverted_index {
        approx_bytes += token.capacity();
        approx_bytes += postings.capacity() * size_of::<usize>();
    }

    let total_columns = table_count.saturating_mul(cols_per_table);
    let lookup_avg_us = lookup_total_us as f64 / LOOKUP_QUERY_COUNT as f64;
    let lookup_total_ms = lookup_total_us as f64 / 1000.0;

    BenchmarkReport {
        stats: SyntheticCatalogStats {
            table_count,
            cols_per_table,
            total_columns,
            index_token_count: inverted_index.len(),
            approx_bytes,
        },
        catalog_build_us,
        index_build_us,
        lookup_queries: LOOKUP_QUERY_COUNT,
        lookup_total_us,
        lookup_avg_us,
        lookup_total_ms,
        total_hits,
    }
}

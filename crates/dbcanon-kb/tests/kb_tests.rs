use std::collections::BTreeMap;

use dbcanon_kb::chunker::{chunk_document, ChunkKind, ChunkOptions};
use dbcanon_kb::config::{
    load_kb_config, save_kb_config, KnowledgeSource, KnowledgeSourcesConfig, SecurityLevel,
    SourceKind,
};
use dbcanon_kb::connectors::{
    normalize_obsidian_markdown, normalize_wiki_html_to_markdown, validate_source_connector,
};
use dbcanon_kb::drift::{detect_conflicting_docs, detect_doc_schema_drift, DriftKind};
use dbcanon_kb::index::{tokenize_cjk, Bm25Index};
use dbcanon_kb::links::link_docs_to_tables;
use dbcanon_kb::parser::parse_document;
use dbcanon_kb::scanner::{redact_kb_text, scan_kb_secrets};
use dbcanon_kb::vector::{cosine_i8, quantize_f32_to_i8, rrf_fuse, VectorIndex};

#[test]
fn parse_markdown_frontmatter_wikilinks_tables_and_sql() {
    let md = "\
---\n\
title: 订单核心口径\n\
updated: 2026-01-10\n\
---\n\
\n\
# 订单表说明\n\
参考 [[用户域定义|用户]] 和 [[支付对账#口径]].\n\
\n\
| 字段 | 含义 |\n\
| --- | --- |\n\
| order_id | 订单主键 |\n\
| user_id | 下单用户 |\n\
\n\
```sql\n\
SELECT o.order_id, o.bad_col FROM orders o JOIN old_payments p ON o.id = p.oid;\n\
```\n";
    let doc = parse_document("docs/order.md", md).expect("parse md");
    assert_eq!(doc.title, "订单核心口径");
    assert_eq!(
        doc.frontmatter.get("updated").map(String::as_str),
        Some("2026-01-10")
    );
    assert_eq!(doc.wiki_links, vec!["用户域定义", "支付对账"]);
    assert_eq!(doc.tables.len(), 1);
    assert_eq!(doc.tables[0].rows.len(), 2);
    assert_eq!(doc.sql_fences.len(), 1);

    let chunks = chunk_document(&doc, &ChunkOptions::default());
    assert!(chunks.iter().any(|c| c.kind == ChunkKind::Table));
    assert!(chunks.iter().any(|c| c.kind == ChunkKind::Sql));
    assert!(chunks.iter().all(|c| !c.content_hash.is_empty()));

    let json_doc =
        parse_document("meta/dict.json", "{\"table\":{\"name\":\"orders\"}}").expect("json");
    assert!(json_doc.sections[0].text.contains("table.name: orders"));

    let csv_doc = parse_document("meta/codes.csv", "code,label\n1,paid\n2,refunded").expect("csv");
    assert_eq!(csv_doc.tables[0].rows.len(), 2);
}

#[test]
fn bm25_cjk_search_and_incremental_update_and_persistence() {
    let tokens = tokenize_cjk("订单GMV口径 order_id");
    assert!(tokens.contains(&"订".to_string()));
    assert!(tokens.contains(&"订单".to_string()));
    assert!(tokens.contains(&"gmv".to_string()));
    assert!(tokens.contains(&"order_id".to_string()));

    let doc1 = parse_document(
        "kb/orders.md",
        "# 订单口径\nGMV统计包含已支付订单，不包含退款单。",
    )
    .expect("doc1");
    let doc2 = parse_document(
        "kb/users.md",
        "# 用户指标\n日活跃用户数 DAU 按自然日去重统计。",
    )
    .expect("doc2");

    let mut idx = Bm25Index::new();
    let c1 = chunk_document(&doc1, &ChunkOptions::default());
    let c2 = chunk_document(&doc2, &ChunkOptions::default());
    assert_eq!(idx.upsert_chunks(c1.clone()), c1.len());
    assert_eq!(idx.upsert_chunks(c1), 0);
    idx.upsert_chunks(c2);

    let hits = idx.search("GMV 退款", 3);
    assert!(!hits.is_empty());
    assert_eq!(hits[0].source_path, "kb/orders.md");

    let dir = tempfile::tempdir().expect("tempdir");
    let save_path = dir.path().join("bm25.json");
    idx.save_json(&save_path).expect("save");
    let loaded = Bm25Index::load_json(&save_path).expect("load");
    assert_eq!(loaded.len(), idx.len());
}

#[test]
fn quantized_vector_cosine_and_rrf_fusion() {
    let q1 = quantize_f32_to_i8(&[1.0, 0.5, -0.25]);
    let q2 = quantize_f32_to_i8(&[1.0, 0.5, -0.25]);
    let sim = cosine_i8(&q1, &q2);
    assert!(sim > 0.99);

    let mut vidx = VectorIndex::new();
    vidx.upsert("a.md#chunk-0", &[1.0, 0.0, 0.0]);
    vidx.upsert("b.md#chunk-0", &[0.0, 1.0, 0.0]);
    let vhits = vidx.search(&[0.9, 0.1, 0.0], 2);
    assert_eq!(vhits[0].chunk_id, "a.md#chunk-0");

    let doc = parse_document("a.md", "hello alpha beta").expect("doc");
    let mut bm = Bm25Index::new();
    bm.upsert_chunks(chunk_document(&doc, &ChunkOptions::default()));
    let bhits = bm.search("alpha", 2);

    let fused = rrf_fuse(&bhits, &vhits, 60.0, 5);
    assert!(!fused.is_empty());
    assert_eq!(fused[0].chunk_id, "a.md#chunk-0");
    assert_eq!(fused[0].bm25_rank, Some(1));
    assert_eq!(fused[0].vec_rank, Some(1));
}

#[test]
fn secret_scanner_and_redaction() {
    let text = "\
aws=AKIAIOSFODNN7EXAMPLE\n\
key=sk-1234567890abcdefghijklmn\n\
-----BEGIN RSA PRIVATE KEY-----\n\
url=jdbc:mysql://db/app?user=root&password=supersecret\n\
tel=13800138000\n\
id=11010119900101123X\n";
    let findings = scan_kb_secrets(text);
    let rules: Vec<&str> = findings.iter().map(|f| f.rule.as_str()).collect();
    assert!(rules.contains(&"aws-access-key"));
    assert!(rules.contains(&"api-secret-key"));
    assert!(rules.contains(&"private-key"));
    assert!(rules.contains(&"jdbc-password"));
    assert!(rules.contains(&"cn-mobile"));
    assert!(rules.contains(&"cn-id-card"));

    let (redacted, count) = redact_kb_text(text);
    assert!(count >= 6);
    assert!(!redacted.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(!redacted.contains("supersecret"));
    assert!(!redacted.contains("13800138000"));
    assert!(!redacted.contains("11010119900101123X"));
}

#[test]
fn drift_conflicts_links_and_connectors() {
    let doc_a = parse_document(
        "kb/order_v1.md",
        "---\ntitle: 订单口径\nupdated: 2025-12-01\n---\n```sql\nSELECT orders.order_id, orders.ghost_col FROM orders JOIN deleted_tbl ON 1=1;\n```\n",
    )
    .expect("doc a");
    let doc_b = parse_document(
        "kb/order_v2.md",
        "---\ntitle: 订单口径\nupdated: 2026-02-01\n---\n说明 orders 表字段。\n",
    )
    .expect("doc b");
    let mut chunks = chunk_document(&doc_a, &ChunkOptions::default());
    chunks.extend(chunk_document(&doc_b, &ChunkOptions::default()));

    let mut cols = BTreeMap::new();
    cols.insert("orders".to_string(), vec!["order_id".to_string()]);
    let drift = detect_doc_schema_drift(&chunks, &["orders".to_string()], &cols);
    assert!(drift
        .iter()
        .any(|d| d.drift_kind == DriftKind::UnknownTable && d.identifier == "deleted_tbl"));
    assert!(drift
        .iter()
        .any(|d| d.drift_kind == DriftKind::UnknownColumn && d.identifier == "orders.ghost_col"));

    let conflicts = detect_conflicting_docs(&chunks);
    assert_eq!(conflicts.len(), 1);

    let links = link_docs_to_tables(&chunks, &["orders".to_string()]);
    assert_eq!(links.table_to_docs.get("orders").map(Vec::len), Some(2));
    assert_eq!(
        links.doc_to_tables.get("kb/order_v1.md").map(Vec::len),
        Some(1)
    );

    let bad_source = KnowledgeSource {
        id: "cf".to_string(),
        name: "Confluence".to_string(),
        kind: SourceKind::Confluence,
        uri: "https://u:p@wiki.local/space".to_string(),
        classification: SecurityLevel::L2,
        readonly: false,
        include_globs: Vec::new(),
        exclude_globs: Vec::new(),
        credential_ref: None,
        enabled: true,
    };
    let errs = validate_source_connector(&bad_source);
    assert_eq!(errs.len(), 3);

    let obs = normalize_obsidian_markdown("%%hidden%%\n> [!NOTE] hello\n[[Target]]");
    assert!(!obs.contains("hidden"));
    assert!(obs.contains("**NOTE**: hello"));
    assert!(obs.contains("[[Target]]"));

    let html = normalize_wiki_html_to_markdown("<p>Hello&nbsp;<b>World</b></p><div>Next</div>");
    assert_eq!(html, "Hello World\nNext");

    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join("knowledge-sources.yaml");
    let cfg = KnowledgeSourcesConfig {
        version: 1,
        sources: vec![KnowledgeSource {
            id: "local".to_string(),
            name: "Local Docs".to_string(),
            kind: SourceKind::LocalDir,
            uri: "file:///docs".to_string(),
            classification: SecurityLevel::L1,
            readonly: true,
            include_globs: vec!["**/*.md".to_string()],
            exclude_globs: Vec::new(),
            credential_ref: None,
            enabled: true,
        }],
    };
    save_kb_config(&cfg_path, &cfg).expect("save");
    assert_eq!(load_kb_config(&cfg_path).expect("load"), cfg);
}

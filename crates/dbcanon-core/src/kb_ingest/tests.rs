use std::fs;
use std::path::{Path, PathBuf};

use super::*;

fn temp_root(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("dbcanon-kb-ingest-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn write_doc(dir: &Path, name: &str, content: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

const TABLE_DOC: &str = "---\nsource_type: table_doc\ntitle: BSEG 表说明\ntables: [bseg]\ncolumns: [bseg.mandt]\n---\n# BSEG 表说明\n\n会员编码是会员唯一标识，取自 bseg.mandt。\n客户字段为 MANDT，属于 Client。\n";

const BUSINESS_NOTE: &str = "---\nsource_type: business_note\ntitle: 开票口径\n---\n销售凭证号取自 vbrk.vbeln，用于开票核对。\n";

#[test]
fn frontmatter_declares_the_source_and_a_missing_block_is_reported() {
    let root = temp_root("frontmatter");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    write_doc(&source, "loose.md", "# 没有 frontmatter\n一段自由说明。\n");

    let outcome = ingest_dir(&root, &source).unwrap();
    assert_eq!(outcome.scanned, 2);
    assert_eq!(outcome.ingested, 2);
    assert_eq!(outcome.failed, 0);

    let documents = list_documents(&root).unwrap();
    let bseg = documents
        .iter()
        .find(|document| document.source_path == "bseg.md")
        .unwrap();
    assert_eq!(bseg.source_type, SourceType::TableDoc);
    assert!(bseg.source_type_declared);
    assert_eq!(bseg.title, "BSEG 表说明");

    let loose = documents
        .iter()
        .find(|document| document.source_path == "loose.md")
        .unwrap();
    assert_eq!(loose.source_type, SourceType::Other);
    assert!(!loose.source_type_declared);
    let shown = show_document(&root, &loose.id).unwrap();
    assert_eq!(shown.document.title, "没有 frontmatter");
    assert!(shown
        .document
        .notes
        .iter()
        .any(|note| note == SOURCE_UNDECLARED_NOTE));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_second_run_and_identical_content_are_counted_not_duplicated() {
    let root = temp_root("dedupe");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);

    let first = ingest_dir(&root, &source).unwrap();
    assert_eq!(first.ingested, 1);
    let second = ingest_dir(&root, &source).unwrap();
    assert_eq!(second.scanned, 1);
    assert_eq!(second.unchanged, 1);
    assert_eq!(second.ingested, 0);
    assert_eq!(second.document_count, 1);
    assert_eq!(second.version_count, 1);

    write_doc(&source, "copy.md", TABLE_DOC);
    let third = ingest_dir(&root, &source).unwrap();
    assert_eq!(third.duplicates, 1);
    assert_eq!(third.ingested, 0);
    assert_eq!(third.document_count, 1);
    assert_eq!(third.files[1].status, IngestStatus::Duplicate);
    assert!(third.files[1].note.as_deref().unwrap().contains("rollback"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_changed_file_becomes_a_new_version_and_keeps_the_old_one() {
    let root = temp_root("versions");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    let first = ingest_dir(&root, &source).unwrap();
    let first_sha = first.files[0].sha256.clone();
    let id = first.files[0].id.clone().unwrap();

    write_doc(&source, "bseg.md", BUSINESS_NOTE);
    let second = ingest_dir(&root, &source).unwrap();
    assert_eq!(second.new_versions, 1);
    assert_eq!(second.ingested, 0);
    assert_eq!(second.version_count, 2);
    assert_ne!(second.files[0].sha256, first_sha);
    assert_eq!(second.files[0].id.as_deref(), Some(id.as_str()));

    let paths = KbPaths::new(&root);
    assert!(paths.version_path(&first_sha).unwrap().is_file());
    let shown = show_document(&root, &id).unwrap();
    assert_eq!(shown.versions.len(), 2);
    assert!(shown.versions.contains(&first_sha));
    assert_eq!(shown.document.sha256, second.files[0].sha256);
    assert!(shown.document.body.contains("销售凭证号"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn chinese_search_hits_the_right_document_with_a_snippet() {
    let root = temp_root("search");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    write_doc(&source, "note.md", BUSINESS_NOTE);
    ingest_dir(&root, &source).unwrap();

    let hits = search_documents(&root, "会员编码", 10).unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].source_path, "bseg.md");
    assert_eq!(hits[0].source_type, SourceType::TableDoc);
    assert!(!hits[0].sha256.is_empty());
    assert!(hits[0].source_mtime.is_some());
    assert!(hits[0].snippets[0].contains("会员编码"), "{hits:?}");
    assert!(hits[0].matched_tokens.contains(&"编码".to_string()));
    assert!(hits[0].matched_tokens.contains(&"会员".to_string()));

    let english = search_documents(&root, "client", 10).unwrap();
    assert_eq!(english.len(), 1);
    assert_eq!(english[0].source_path, "bseg.md");

    let other = search_documents(&root, "销售凭证", 10).unwrap();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].source_path, "note.md");

    assert!(search_documents(&root, "完全不存在", 10)
        .unwrap()
        .is_empty());
    assert!(search_documents(&root, "!!", 10).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_index_holds_tokens_and_ids_but_never_a_body() {
    let root = temp_root("index-body");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    ingest_dir(&root, &source).unwrap();

    let index_text = fs::read_to_string(KbPaths::new(&root).index_path()).unwrap();
    assert!(index_text.contains("会员"));
    assert!(
        !index_text.contains("会员编码是会员唯一标识"),
        "{index_text}"
    );
    assert!(!index_text.contains("客户字段为 MANDT"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn rollback_restores_the_previous_version_and_rebuilds_that_entry() {
    let root = temp_root("rollback");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    let first = ingest_dir(&root, &source).unwrap();
    let first_sha = first.files[0].sha256.clone();
    let id = first.files[0].id.clone().unwrap();

    write_doc(&source, "bseg.md", BUSINESS_NOTE);
    let second = ingest_dir(&root, &source).unwrap();
    let second_sha = second.files[0].sha256.clone();
    assert!(search_documents(&root, "会员编码", 10).unwrap().is_empty());
    assert_eq!(search_documents(&root, "销售凭证", 10).unwrap().len(), 1);

    let rolled = rollback_document(&root, &id, &first_sha).unwrap();
    assert_eq!(rolled.document.sha256, first_sha);
    assert!(rolled.document.current);
    assert!(rolled.document.body.contains("会员编码"));
    assert_eq!(rolled.versions.len(), 2);

    let hits = search_documents(&root, "会员编码", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].sha256, first_sha);
    assert!(search_documents(&root, "销售凭证", 10).unwrap().is_empty());

    let stored_new = store::read_version(&KbPaths::new(&root), &second_sha).unwrap();
    assert!(!stored_new.current);

    let missing = rollback_document(&root, &id, &"0".repeat(64)).unwrap_err();
    assert!(missing.to_string().contains("没有版本"), "{missing}");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn reindex_rebuilds_a_deleted_or_damaged_index() {
    let root = temp_root("reindex");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    write_doc(&source, "note.md", BUSINESS_NOTE);
    let ingested = ingest_dir(&root, &source).unwrap();
    let paths = KbPaths::new(&root);

    fs::remove_file(paths.index_path()).unwrap();
    let rebuilt = reindex(&root).unwrap();
    assert_eq!(rebuilt.document_count, ingested.document_count);
    assert_eq!(rebuilt.version_count, ingested.version_count);
    assert_eq!(rebuilt.token_count, ingested.token_count);

    fs::write(paths.index_path(), "{ not json").unwrap();
    let hits = search_documents(&root, "会员编码", 10).unwrap();
    assert_eq!(hits.len(), 1);

    write_doc(
        &source,
        "bseg.md",
        "---\nsource_type: table_doc\n---\n会员编码改为会员编号。\n",
    );
    ingest_dir(&root, &source).unwrap();
    fs::write(paths.index_path(), "{}").unwrap();
    let healed = reindex(&root).unwrap();
    assert_eq!(healed.document_count, 2);
    assert_eq!(healed.version_count, 3);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mentions_are_explicit_and_never_reach_the_confirmed_layer() {
    let root = temp_root("mentions");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    write_doc(
        &source,
        "loose.md",
        "# 随手记\n详见 docs/readme.md 与 report.json，版本 v1.2。\n",
    );
    ingest_dir(&root, &source).unwrap();

    let documents = list_documents(&root).unwrap();
    let bseg = documents
        .iter()
        .find(|document| document.source_path == "bseg.md")
        .unwrap();
    let shown = show_document(&root, &bseg.id).unwrap();
    let pairs: Vec<(&str, Option<&str>)> = shown
        .document
        .mentions
        .iter()
        .map(|mention| (mention.table.as_str(), mention.column.as_deref()))
        .collect();
    assert_eq!(pairs, vec![("bseg", None), ("bseg", Some("mandt"))]);
    assert!(shown
        .document
        .mentions
        .iter()
        .all(|mention| mention.status == MENTION_STATUS_UNCONFIRMED));

    let loose = documents
        .iter()
        .find(|document| document.source_path == "loose.md")
        .unwrap();
    assert!(show_document(&root, &loose.id)
        .unwrap()
        .document
        .mentions
        .is_empty());

    let hits = mentions_for(&root, "bseg", Some("mandt")).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source_path, "bseg.md");
    assert_eq!(hits[0].mention.status, MENTION_STATUS_UNCONFIRMED);
    assert!(mentions_for(&root, "readme", Some("md"))
        .unwrap()
        .is_empty());
    assert!(mentions_for(&root, "vbrk", Some("vbeln"))
        .unwrap()
        .is_empty());

    assert!(!root.join("registry.json").exists());
    assert!(!root.join("registry.yaml").exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn non_markdown_files_and_hidden_directories_are_ignored() {
    let root = temp_root("filter");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "bseg.md", TABLE_DOC);
    write_doc(&source, "notes.txt", "会员编码 不应被摄入");
    write_doc(&source, ".hidden/secret.md", "# 隐藏目录\n会员编码");

    let outcome = ingest_dir(&root, &source).unwrap();
    assert_eq!(outcome.scanned, 1);
    assert_eq!(list_documents(&root).unwrap().len(), 1);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn nested_directories_keep_a_relative_source_path() {
    let root = temp_root("nested");
    let source = root.join("md");
    fs::create_dir_all(&source).unwrap();
    write_doc(&source, "tables/bseg.md", TABLE_DOC);
    let outcome = ingest_dir(&root, &source).unwrap();
    assert_eq!(outcome.files[0].path, "tables/bseg.md");
    assert_eq!(
        list_documents(&root).unwrap()[0].source_path,
        "tables/bseg.md"
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn ingesting_a_missing_directory_is_an_error() {
    let root = temp_root("missing-dir");
    let error = ingest_dir(&root, &root.join("nope")).unwrap_err();
    assert!(error.to_string().contains("摄入目录"), "{error}");
    fs::remove_dir_all(&root).unwrap();
}

use std::collections::BTreeMap;
use std::sync::Arc;

use dbcanon_storage::backend::{StorageBackend, StorageError};
use dbcanon_storage::cache::OfflineCache;
use dbcanon_storage::config::{
    interpolate_path_vars, load_storage_config, save_storage_config, validate_mount_security,
    SecuritySeverity, StorageConfig, StorageKind, StorageMount, StorageRoute,
};
use dbcanon_storage::crypto::{
    decrypt_bytes, decrypt_from_base64, derive_key_from_passphrase, encrypt_bytes,
    encrypt_to_base64,
};
use dbcanon_storage::local::LocalFsBackend;
use dbcanon_storage::manifest::{
    export_manifest, import_manifest_to_storage_config, strip_uri_credentials, SanitizedKbSource,
};
use dbcanon_storage::remote::{S3CompatBackend, SftpCliBackend, StorageRouter, WebDavBackend};
use dbcanon_storage::sync::{
    build_remote_activity_feed, check_storage_health, migrate_local_to_target,
};

#[test]
fn e2ee_roundtrip_and_wrong_key() {
    let key = derive_key_from_passphrase("correct-horse-battery-staple");
    let wrong = derive_key_from_passphrase("wrong-passphrase");
    let nonce = [7u8; 12];
    let plaintext = b"sensitive governance snapshot";
    let blob = encrypt_bytes(plaintext, &key, &nonce);
    assert_ne!(&blob[..], plaintext);
    let decrypted = decrypt_bytes(&blob, &key).expect("decrypt ok");
    assert_eq!(decrypted, plaintext);
    assert!(matches!(
        decrypt_bytes(&blob, &wrong),
        Err(StorageError::Crypto(_))
    ));

    let b64 = encrypt_to_base64(plaintext, &key, &nonce);
    assert_eq!(decrypt_from_base64(&b64, &key).expect("b64 ok"), plaintext);
}

#[test]
fn path_traversal_rejected_and_lock_ttl() {
    let dir = tempfile::tempdir().expect("tempdir");
    let backend = LocalFsBackend::new("local-main", dir.path()).expect("local backend");
    assert!(matches!(
        backend.resolve_safe_path("../outside.txt"),
        Err(StorageError::PathTraversal(_))
    ));
    assert!(matches!(
        backend.resolve_safe_path("/etc/passwd"),
        Err(StorageError::PathTraversal(_))
    ));
    assert!(matches!(
        backend.resolve_safe_path("a\\..\\..\\b"),
        Err(StorageError::PathTraversal(_))
    ));

    let lock = backend
        .acquire_lock("governance/catalog.json", "alice", 5_000, 1_000)
        .expect("acquire");
    assert_eq!(lock.expires_at_ms, 6_000);
    assert!(matches!(
        backend.acquire_lock("governance/catalog.json", "bob", 5_000, 2_000),
        Err(StorageError::LockHeld { .. })
    ));
    let takeover = backend
        .acquire_lock("governance/catalog.json", "bob", 5_000, 6_500)
        .expect("expired lock takeover");
    assert_eq!(takeover.holder, "bob");
    backend
        .release_lock("governance/catalog.json", "bob")
        .expect("release");
}

#[test]
fn offline_cache_etag_conflict_detection() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = OfflineCache::new(dir.path()).expect("cache");
    cache
        .put(
            "governance/rules.yaml",
            b"v1",
            Some("etag-1".to_string()),
            100,
        )
        .expect("put");
    let (meta, bytes) = cache
        .get("governance/rules.yaml")
        .expect("get")
        .expect("hit");
    assert_eq!(meta.etag, "etag-1");
    assert_eq!(bytes, b"v1");

    cache
        .queue_dirty_write(
            "governance/rules.yaml",
            b"v2-local",
            Some("etag-1".to_string()),
            200,
        )
        .expect("queue");
    assert_eq!(cache.list_dirty().expect("list").len(), 1);
    assert!(cache
        .check_conflict("governance/rules.yaml", Some("etag-1"))
        .is_ok());
    let conflict = cache.check_conflict("governance/rules.yaml", Some("etag-remote-2"));
    assert!(matches!(conflict, Err(StorageError::Conflict { .. })));

    cache
        .clear_dirty("governance/rules.yaml", "etag-3", 300)
        .expect("clear");
    assert!(cache.list_dirty().expect("list").is_empty());
}

#[test]
fn config_security_and_interpolation_and_manifest_stripping() {
    let mut vars = BTreeMap::new();
    vars.insert("ENV".to_string(), "prod".to_string());
    vars.insert("TEAM".to_string(), "data-gov".to_string());
    assert_eq!(
        interpolate_path_vars("/mnt/${ENV}/${TEAM}/${UNKNOWN}", &vars),
        "/mnt/prod/data-gov/${UNKNOWN}"
    );

    let mut extra = BTreeMap::new();
    extra.insert("api_key".to_string(), "plain-secret".to_string());
    let insecure_mount = StorageMount {
        id: "bad".to_string(),
        kind: StorageKind::S3Compat,
        uri: "http://user:pass123@storage.internal.local/bucket".to_string(),
        base_path: "/".to_string(),
        credential_ref: Some("sk-1234567890abcdef".to_string()),
        readonly: false,
        e2ee_enabled: false,
        proxy_jump: None,
        ssh_key_path: None,
        region: Some("us-east-1".to_string()),
        bucket: Some("gov".to_string()),
        branch: None,
        allow_insecure_http: false,
        extra,
    };
    let findings = validate_mount_security(&insecure_mount);
    assert!(findings
        .iter()
        .any(|f| f.code == "plaintext-secret-extra" && f.severity == SecuritySeverity::Error));
    assert!(findings
        .iter()
        .any(|f| f.code == "embedded-uri-password" && f.severity == SecuritySeverity::Error));
    assert!(findings
        .iter()
        .any(|f| f.code == "plaintext-credential-ref" && f.severity == SecuritySeverity::Error));
    assert!(findings.iter().any(|f| f.code == "insecure-http"));
    assert!(findings.iter().any(|f| f.code == "root-mount-path"));

    assert_eq!(
        strip_uri_credentials("https://alice:secret@s3.example.com/bucket?token=xyz"),
        "https://s3.example.com/bucket"
    );

    let config = StorageConfig {
        version: 1,
        mounts: vec![insecure_mount],
        routes: vec![StorageRoute {
            prefix: "governance".to_string(),
            mount_id: "bad".to_string(),
            fallback_local_cache: true,
        }],
        default_mount: Some("bad".to_string()),
    };
    let manifest = export_manifest(
        "demo",
        &config,
        vec![SanitizedKbSource {
            id: "wiki".to_string(),
            kind: "confluence".to_string(),
            uri: "https://user:pw@wiki.example.com/space?key=abc".to_string(),
            classification: "L2".to_string(),
            readonly: true,
            include_globs: vec!["**/*.md".to_string()],
            exclude_globs: Vec::new(),
        }],
        1_000,
    );
    let manifest_json = serde_json::to_string(&manifest).expect("json");
    assert!(!manifest_json.contains("pass123"));
    assert!(!manifest_json.contains("plain-secret"));
    assert!(!manifest_json.contains("sk-1234567890abcdef"));
    assert!(!manifest_json.contains("token=xyz"));
    assert!(!manifest_json.contains("key=abc"));
    let imported = import_manifest_to_storage_config(&manifest);
    assert_eq!(imported.mounts[0].credential_ref, None);
    assert!(imported.mounts[0].extra.is_empty());

    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join("storage.yaml");
    assert!(save_storage_config(&cfg_path, &config).is_err());

    let clean_cfg = StorageConfig {
        version: 1,
        mounts: vec![StorageMount {
            id: "local".to_string(),
            kind: StorageKind::Local,
            uri: "file:///data/gov".to_string(),
            base_path: "gov".to_string(),
            credential_ref: None,
            readonly: false,
            e2ee_enabled: true,
            proxy_jump: None,
            ssh_key_path: None,
            region: None,
            bucket: None,
            branch: None,
            allow_insecure_http: false,
            extra: BTreeMap::new(),
        }],
        routes: vec![],
        default_mount: Some("local".to_string()),
    };
    save_storage_config(&cfg_path, &clean_cfg).expect("save clean");
    let loaded = load_storage_config(&cfg_path).expect("load clean");
    assert_eq!(loaded, clean_cfg);
}

#[test]
fn sftp_s3_webdav_validators() {
    assert!(SftpCliBackend::new("s1", "-oProxyCommand=bad", "/srv").is_err());
    let sftp = SftpCliBackend::new("s1", "gov.example.com", "/srv/dbcanon")
        .expect("sftp")
        .with_user("auditor")
        .expect("user")
        .with_proxy_jump("bastion.example.com")
        .expect("jump")
        .with_port(2222);
    let args = sftp.build_sftp_args(None).expect("args");
    assert!(args.contains(&"bastion.example.com".to_string()));
    assert!(args.contains(&"auditor@gov.example.com".to_string()));

    let s3 = S3CompatBackend::new(
        "s3",
        "https://minio.local:9000",
        "gov-bucket",
        "prod",
        "us-east-1",
        Some("DBCANON_MISSING_TEST_TOKEN".to_string()),
        true,
    )
    .expect("s3");
    assert_eq!(
        s3.build_object_url("patrol/2026.json").expect("url"),
        "https://minio.local:9000/gov-bucket/prod/patrol/2026.json"
    );
    assert!(s3.build_object_url("../secret").is_err());
    assert!(matches!(
        s3.resolve_bearer_token(),
        Err(StorageError::MissingCredential(_))
    ));

    let xml = "<d:multistatus><d:response><d:href>/dav/kb/</d:href></d:response><d:response><d:href>/dav/kb/spec.md</d:href></d:response></d:multistatus>";
    let parsed = WebDavBackend::parse_multistatus_hrefs(xml);
    assert_eq!(parsed.len(), 2);
    assert!(parsed[0].is_dir);
    assert_eq!(parsed[1].path, "/dav/kb/spec.md");
}

#[tokio::test]
async fn router_sync_and_health_with_local_backends() {
    let src_dir = tempfile::tempdir().expect("src");
    let dst_dir = tempfile::tempdir().expect("dst");
    let cache_dir = tempfile::tempdir().expect("cache");
    let src = Arc::new(LocalFsBackend::new("src", src_dir.path()).expect("src"));
    let dst = Arc::new(LocalFsBackend::new("dst", dst_dir.path()).expect("dst"));
    let cache = OfflineCache::new(cache_dir.path()).expect("cache");

    src.write("governance/a.json", b"{\"ok\":true}")
        .await
        .expect("write");
    let health = check_storage_health(src.as_ref(), "governance").await;
    assert!(health.ok);

    let feed = build_remote_activity_feed(src.as_ref(), "governance", 10)
        .await
        .expect("feed");
    assert_eq!(feed.len(), 1);
    assert_eq!(feed[0].path, "governance/a.json");

    let report = migrate_local_to_target(src.as_ref(), dst.as_ref(), "governance", false)
        .await
        .expect("migrate");
    assert_eq!(report.pushed, 1);
    let report_skip = migrate_local_to_target(src.as_ref(), dst.as_ref(), "governance", false)
        .await
        .expect("migrate again");
    assert_eq!(report_skip.skipped, 1);

    let mut mounts: BTreeMap<String, Arc<dyn StorageBackend>> = BTreeMap::new();
    mounts.insert("src".to_string(), src);
    mounts.insert("dst".to_string(), dst);
    let router = StorageRouter::new(
        mounts,
        vec![StorageRoute {
            prefix: "governance".to_string(),
            mount_id: "dst".to_string(),
            fallback_local_cache: true,
        }],
        Some("src".to_string()),
        Some(cache),
    );
    let read_bytes = router
        .read_with_fallback("governance/a.json")
        .await
        .expect("read");
    assert_eq!(read_bytes, b"{\"ok\":true}");
}

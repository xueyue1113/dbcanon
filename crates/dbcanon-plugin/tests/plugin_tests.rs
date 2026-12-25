use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_plugin::manifest::{
    compute_sha256_hex, load_plugins_config, save_plugins_config, verify_plugin_sha256,
    PluginError, PluginKind, PluginManifest, PluginPermission, PluginsConfig,
};
use dbcanon_plugin::registry::{BundleFormat, PluginBundle, PluginRegistry};
use dbcanon_plugin::sandbox::{
    execute_detector_plugin_bounded, execute_rule_plugin_bounded, ColumnMeta,
    DeclarativeDetectorPlugin, DeclarativeRulePlugin, DetectorDefinition, RuleDefinition,
    SandboxError, SandboxLimits,
};
use dbcanon_plugin::schema_lock::{
    check_schema_compatibility, generate_default_schema_lock, load_schema_lock,
    migrate_contract_version_hint, save_schema_lock, ContractCompatStatus,
};

fn unique_temp_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "dbcanon-plugin-{}-{nanos}-{name}",
        std::process::id()
    ))
}

fn rule_manifest(id: &str) -> PluginManifest {
    PluginManifest {
        id: id.to_string(),
        name: format!("Plugin {id}"),
        version: "1.0.0".to_string(),
        kind: PluginKind::RulePack,
        description: "Declarative rule pack".to_string(),
        permissions: vec![
            PluginPermission::ReadMetadata,
            PluginPermission::EmitFindings,
        ],
        requested_raw_permissions: vec![],
        enabled: true,
    }
}

#[test]
fn plugins_config_roundtrip_and_sha256_verification() {
    let payload = br#"{"rule":"no_missing_comment"}"#;
    let digest = compute_sha256_hex(payload);
    assert!(verify_plugin_sha256("p1", payload, &digest).is_ok());
    let mismatch = verify_plugin_sha256("p1", payload, &"0".repeat(64));
    assert!(matches!(mismatch, Err(PluginError::HashMismatch { .. })));

    let config = PluginsConfig {
        schema_version: "1.0".to_string(),
        plugins: vec![rule_manifest("comment-guard")],
        lock: vec![],
    };
    let path = unique_temp_path("plugins.yaml");
    save_plugins_config(&path, &config).expect("save plugins config");
    let loaded = load_plugins_config(&path).expect("load plugins config");
    let _ = fs::remove_file(&path);
    assert_eq!(loaded, config);
}

#[test]
fn sandbox_rejects_forbidden_permissions() {
    for bad in ["write_disk", "net_connect", "exec_shell", "db_write"] {
        let mut manifest = rule_manifest("evil");
        manifest.requested_raw_permissions = vec![bad.to_string()];
        let plugin = DeclarativeRulePlugin {
            manifest,
            rules: vec![],
        };
        let err = execute_rule_plugin_bounded(&plugin, &[], &SandboxLimits::default())
            .expect_err("must reject forbidden permission");
        assert!(matches!(err, SandboxError::ForbiddenPermission(_)));
    }
}

#[test]
fn sandbox_executes_rule_and_detector_plugins_with_bounds() {
    let rule_plugin = DeclarativeRulePlugin {
        manifest: rule_manifest("comment-guard"),
        rules: vec![RuleDefinition {
            id: "r1".to_string(),
            title: "Sensitive column requires comment".to_string(),
            severity: "high".to_string(),
            table_pattern: Some("^dwd_".to_string()),
            column_pattern: Some("email|phone".to_string()),
            require_comment: true,
        }],
    };
    let cols = vec![
        ColumnMeta {
            table: "dwd_user".to_string(),
            column: "email".to_string(),
            comment: None,
            data_type: Some("varchar".to_string()),
        },
        ColumnMeta {
            table: "dwd_user".to_string(),
            column: "phone".to_string(),
            comment: Some("contact phone".to_string()),
            data_type: Some("varchar".to_string()),
        },
    ];
    let exec = execute_rule_plugin_bounded(&rule_plugin, &cols, &SandboxLimits::default())
        .expect("rule execution succeeds");
    assert_eq!(exec.output.len(), 1);
    assert_eq!(exec.output[0].column, "email");
    assert!(exec.steps_used > 0);
    assert!(exec.estimated_memory_bytes > 0);

    let tiny_steps = SandboxLimits {
        max_memory_bytes: 16 * 1024 * 1024,
        max_steps: 1,
    };
    let step_err = execute_rule_plugin_bounded(&rule_plugin, &cols, &tiny_steps)
        .expect_err("must trip step limit");
    assert!(matches!(step_err, SandboxError::StepLimitExceeded { .. }));

    let tiny_mem = SandboxLimits {
        max_memory_bytes: 32,
        max_steps: 100_000,
    };
    let mem_err = execute_rule_plugin_bounded(&rule_plugin, &cols, &tiny_mem)
        .expect_err("must trip memory limit");
    assert!(matches!(mem_err, SandboxError::MemoryLimitExceeded { .. }));

    let det_plugin = DeclarativeDetectorPlugin {
        manifest: PluginManifest {
            id: "pii-det".to_string(),
            name: "PII Detector".to_string(),
            version: "1.0.0".to_string(),
            kind: PluginKind::SensitiveDetector,
            description: String::new(),
            permissions: vec![
                PluginPermission::ReadMetadata,
                PluginPermission::EmitFindings,
            ],
            requested_raw_permissions: vec![],
            enabled: true,
        },
        detectors: vec![DetectorDefinition {
            id: "email_v1".to_string(),
            label: "Email".to_string(),
            severity: "high".to_string(),
            value_pattern: r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}".to_string(),
        }],
    };
    let samples = vec![
        (
            "contact".to_string(),
            "ops@example.com, admin@example.org".to_string(),
        ),
        ("note".to_string(), "no pii here".to_string()),
    ];
    let det_exec =
        execute_detector_plugin_bounded(&det_plugin, &samples, &SandboxLimits::default())
            .expect("detector execution succeeds");
    assert_eq!(det_exec.output.len(), 1);
    assert_eq!(det_exec.output[0].match_count, 2);
}

#[test]
fn plugin_registry_install_lifecycle_and_yaml_bundle() {
    let bundle = PluginBundle {
        manifest: rule_manifest("naming-kit"),
        payload_json: r#"{"rules":[]}"#.to_string(),
    };
    let json_bytes = serde_json::to_vec(&bundle).expect("serialize bundle");
    let sha = compute_sha256_hex(&json_bytes);

    let mut registry = PluginRegistry::new();
    let bad = registry.install_bundle_bytes(&json_bytes, BundleFormat::Json, &"a".repeat(64));
    assert!(matches!(bad, Err(PluginError::HashMismatch { .. })));

    let lock = registry
        .install_bundle_bytes(&json_bytes, BundleFormat::Json, &sha)
        .expect("install verified json bundle");
    assert_eq!(lock.id, "naming-kit");
    assert_eq!(registry.list().len(), 1);
    assert!(registry.inspect("naming-kit").is_some());

    registry.disable("naming-kit").expect("disable");
    assert!(
        !registry
            .inspect("naming-kit")
            .expect("present")
            .manifest
            .enabled
    );
    registry.enable("naming-kit").expect("enable");
    assert!(
        registry
            .inspect("naming-kit")
            .expect("present")
            .manifest
            .enabled
    );

    let cfg = registry.to_plugins_config();
    assert_eq!(cfg.lock.len(), 1);

    let yaml_bundle_path = unique_temp_path("bundle.yaml");
    let yaml_bytes = serde_yaml::to_string(&bundle)
        .expect("yaml bundle")
        .into_bytes();
    let yaml_sha = compute_sha256_hex(&yaml_bytes);
    fs::write(&yaml_bundle_path, &yaml_bytes).expect("write yaml bundle");
    registry
        .install_from_path(&yaml_bundle_path, &yaml_sha)
        .expect("install yaml bundle");
    let _ = fs::remove_file(&yaml_bundle_path);

    let removed = registry.remove("naming-kit").expect("remove");
    assert_eq!(removed.manifest.id, "naming-kit");
    assert!(registry.list().is_empty());
}

#[test]
fn schema_lock_roundtrip_and_compat_report() {
    let lock = generate_default_schema_lock();
    assert!(lock.contracts.len() >= 8);
    let path = unique_temp_path("schema-lock.json");
    save_schema_lock(&path, &lock).expect("save schema lock");
    let reloaded = load_schema_lock(&path).expect("load schema lock");
    let _ = fs::remove_file(&path);
    assert_eq!(reloaded, lock);

    let mut actual = BTreeMap::new();
    actual.insert(".dbcanon/governance.yaml".to_string(), "1.0".to_string());
    actual.insert(".dbcanon/plugins.yaml".to_string(), "2.0".to_string());
    let report = check_schema_compatibility(&lock, &actual);
    assert!(!report.all_compatible);

    let gov = report
        .results
        .iter()
        .find(|r| r.file_pattern == ".dbcanon/governance.yaml")
        .expect("gov entry");
    assert_eq!(gov.status, ContractCompatStatus::Compatible);

    let plug = report
        .results
        .iter()
        .find(|r| r.file_pattern == ".dbcanon/plugins.yaml")
        .expect("plugins entry");
    assert_eq!(plug.status, ContractCompatStatus::Incompatible);
    assert!(plug.hint.is_some());

    let evals = report
        .results
        .iter()
        .find(|r| r.file_pattern == ".dbcanon/evals/*.yaml")
        .expect("evals entry");
    assert_eq!(evals.status, ContractCompatStatus::Missing);

    let hint = migrate_contract_version_hint("plugins", "1.0", "2.0");
    assert!(hint.contains("plugins"));
}

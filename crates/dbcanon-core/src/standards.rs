//! Standards contract loading, deterministic persistence, pack initialization, and compliance linting.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dbcanon_sql::dialect::SqlDialect;
use dbcanon_sql::extract_referenced_identifiers;
use dbcanon_types::governance::{GovernanceDocument, SecurityLevel};
use dbcanon_types::standards::{
    CodeValue, Codeset, CodesetDocument, GlossaryDocument, GlossaryTerm, LayerSpec, LayersDocument,
    MetricsDocument, OwnerGroup, OwnersDocument, RelationStatus, RelationsDocument,
    StandardLintFinding, StandardLintReport, StandardsBundle, SubjectDomain, WordRoot,
};
use dbcanon_types::{Catalog, DbCanonError, DriverKind};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::field_standards::{audit_field_standards, FindingSeverity};
use crate::semantic_check::parse_enum_declaration;

pub const DBCANON_DIR: &str = ".dbcanon";
pub const GLOSSARY_FILE: &str = "glossary.yaml";
pub const CODESETS_FILE: &str = "codesets.yaml";
pub const METRICS_FILE: &str = "metrics.yaml";
pub const LAYERS_FILE: &str = "layers.yaml";
pub const RELATIONS_FILE: &str = "relations.yaml";
pub const OWNERS_FILE: &str = "owners.yaml";

pub const RULE_WORD_ROOT_FORBIDDEN_ABBR: &str = "word_root_forbidden_abbr";
pub const RULE_WORD_ROOT_UNKNOWN_TOKEN: &str = "word_root_unknown_token";
pub const RULE_GLOSSARY_FORBIDDEN_WORD: &str = "glossary_forbidden_word";
pub const RULE_CODESET_UNREGISTERED_VALUE: &str = "codeset_unregistered_value";
pub const RULE_CODESET_DEPRECATED_VALUE: &str = "codeset_deprecated_value";
pub const RULE_CODESET_LABEL_CONFLICT: &str = "codeset_label_conflict";
pub const RULE_METRIC_INVALID_SQL: &str = "metric_invalid_sql";
pub const RULE_METRIC_UNKNOWN_TABLE: &str = "metric_unknown_table";
pub const RULE_METRIC_UNKNOWN_COLUMN: &str = "metric_unknown_column";

static STANDARDS_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn standards_dir(root: &Path) -> PathBuf {
    root.join(DBCANON_DIR)
}

fn load_yaml_or_default<T>(path: &Path) -> Result<T, DbCanonError>
where
    T: DeserializeOwned + Default,
{
    if !path.is_file() {
        return Ok(T::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|err| DbCanonError::Io(format!("failed to read {}: {err}", path.display())))?;
    if text.trim().is_empty() {
        return Ok(T::default());
    }
    serde_yaml::from_str(&text)
        .map_err(|err| DbCanonError::Parse(format!("failed to parse {}: {err}", path.display())))
}

fn save_yaml_atomic<T>(path: &Path, doc: &T) -> Result<(), DbCanonError>
where
    T: Serialize,
{
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            DbCanonError::Io(format!("failed to create {}: {err}", parent.display()))
        })?;
    }
    let body = serde_yaml::to_string(doc)
        .map_err(|err| DbCanonError::Parse(format!("failed to serialize yaml: {err}")))?;
    let file_name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("standards.yaml");
    let seq = STANDARDS_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.tmp.{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::write(&tmp_path, &body).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        DbCanonError::Io(format!("failed to write {}: {err}", tmp_path.display()))
    })?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        #[cfg(windows)]
        if path.exists() {
            let backup = path.with_file_name(format!(
                ".{file_name}.bak.{}-{nanos}-{seq}",
                std::process::id()
            ));
            if fs::rename(path, &backup).is_ok() {
                match fs::rename(&tmp_path, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup);
                        return Ok(());
                    }
                    Err(swap_err) => {
                        let _ = fs::rename(&backup, path);
                        let _ = fs::remove_file(&tmp_path);
                        return Err(DbCanonError::Io(format!(
                            "failed to swap {}: {swap_err}",
                            path.display()
                        )));
                    }
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(DbCanonError::Io(format!(
            "failed to rename {} to {}: {rename_err}",
            tmp_path.display(),
            path.display()
        )));
    }
    Ok(())
}

/// Loads all `.dbcanon/*.yaml` standards contracts, defaulting missing files to empty documents.
pub fn load_standards_bundle(root: &Path) -> Result<StandardsBundle, DbCanonError> {
    let dir = standards_dir(root);
    let mut bundle = StandardsBundle {
        glossary: load_yaml_or_default(&dir.join(GLOSSARY_FILE))?,
        codesets: load_yaml_or_default(&dir.join(CODESETS_FILE))?,
        metrics: load_yaml_or_default(&dir.join(METRICS_FILE))?,
        layers: load_yaml_or_default(&dir.join(LAYERS_FILE))?,
        relations: load_yaml_or_default(&dir.join(RELATIONS_FILE))?,
        owners: load_yaml_or_default(&dir.join(OWNERS_FILE))?,
    };
    bundle.normalize_sorted();
    Ok(bundle)
}

pub fn save_glossary(root: &Path, doc: &GlossaryDocument) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = standards_dir(root).join(GLOSSARY_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn save_codesets(root: &Path, doc: &CodesetDocument) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = standards_dir(root).join(CODESETS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn save_metrics(root: &Path, doc: &MetricsDocument) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = standards_dir(root).join(METRICS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn save_layers(root: &Path, doc: &LayersDocument) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = standards_dir(root).join(LAYERS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn save_relations(root: &Path, doc: &RelationsDocument) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = standards_dir(root).join(RELATIONS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn save_owners(root: &Path, doc: &OwnersDocument) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = standards_dir(root).join(OWNERS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

/// Initializes a starter standards pack (`warehouse`, `finance`, `ecommerce`, or `saas`).
pub fn init_standards_pack(root: &Path, pack: &str) -> Result<Vec<PathBuf>, DbCanonError> {
    let (glossary, codesets, layers, owners) = match pack.trim().to_ascii_lowercase().as_str() {
        "warehouse" => build_warehouse_pack(),
        "finance" => build_finance_pack(),
        "ecommerce" => build_ecommerce_pack(),
        "saas" => build_saas_pack(),
        other => {
            return Err(DbCanonError::InvalidInput(format!(
                "unsupported standards pack '{other}'; expected one of warehouse, finance, ecommerce, saas"
            )));
        }
    };
    let written = vec![
        save_glossary(root, &glossary)?,
        save_codesets(root, &codesets)?,
        save_layers(root, &layers)?,
        save_owners(root, &owners)?,
    ];
    Ok(written)
}

fn default_common_roots() -> Vec<WordRoot> {
    vec![
        WordRoot {
            root: "user".to_string(),
            cn_name: "用户".to_string(),
            en_name: "user".to_string(),
            forbidden_abbrs: vec!["usr".to_string(), "u".to_string()],
        },
        WordRoot {
            root: "order".to_string(),
            cn_name: "订单".to_string(),
            en_name: "order".to_string(),
            forbidden_abbrs: vec!["ord".to_string(), "o".to_string()],
        },
        WordRoot {
            root: "amount".to_string(),
            cn_name: "金额".to_string(),
            en_name: "amount".to_string(),
            forbidden_abbrs: vec!["amt".to_string(), "mny".to_string()],
        },
        WordRoot {
            root: "status".to_string(),
            cn_name: "状态".to_string(),
            en_name: "status".to_string(),
            forbidden_abbrs: vec!["stat".to_string(), "sts".to_string()],
        },
        WordRoot {
            root: "created".to_string(),
            cn_name: "创建".to_string(),
            en_name: "created".to_string(),
            forbidden_abbrs: vec!["crt".to_string()],
        },
        WordRoot {
            root: "updated".to_string(),
            cn_name: "更新".to_string(),
            en_name: "updated".to_string(),
            forbidden_abbrs: vec!["upd".to_string()],
        },
        WordRoot {
            root: "id".to_string(),
            cn_name: "标识".to_string(),
            en_name: "identifier".to_string(),
            forbidden_abbrs: vec![],
        },
        WordRoot {
            root: "at".to_string(),
            cn_name: "时间点".to_string(),
            en_name: "at".to_string(),
            forbidden_abbrs: vec![],
        },
        WordRoot {
            root: "date".to_string(),
            cn_name: "日期".to_string(),
            en_name: "date".to_string(),
            forbidden_abbrs: vec![],
        },
        WordRoot {
            root: "is".to_string(),
            cn_name: "是否".to_string(),
            en_name: "is".to_string(),
            forbidden_abbrs: vec![],
        },
    ]
}

fn default_pack_layers(domains: Vec<SubjectDomain>) -> LayersDocument {
    LayersDocument {
        schema_version: dbcanon_types::standards::STANDARDS_SCHEMA_VERSION.to_string(),
        naming_template: Some("{layer}_{domain}_{entity}_{freq}".to_string()),
        layers: vec![
            LayerSpec {
                code: "ODS".to_string(),
                name: "操作数据层".to_string(),
                prefixes: vec!["ods_".to_string(), "raw_".to_string()],
                order: 1,
                allowed_upstream: vec![],
                ttl_days: Some(365),
            },
            LayerSpec {
                code: "DWD".to_string(),
                name: "明细数据层".to_string(),
                prefixes: vec!["dwd_".to_string()],
                order: 2,
                allowed_upstream: vec!["ODS".to_string(), "DIM".to_string()],
                ttl_days: Some(730),
            },
            LayerSpec {
                code: "DIM".to_string(),
                name: "维度数据层".to_string(),
                prefixes: vec!["dim_".to_string()],
                order: 2,
                allowed_upstream: vec!["ODS".to_string(), "DWD".to_string()],
                ttl_days: None,
            },
            LayerSpec {
                code: "DWS".to_string(),
                name: "汇总数据层".to_string(),
                prefixes: vec!["dws_".to_string()],
                order: 3,
                allowed_upstream: vec!["DWD".to_string(), "DIM".to_string()],
                ttl_days: Some(730),
            },
            LayerSpec {
                code: "ADS".to_string(),
                name: "应用数据层".to_string(),
                prefixes: vec!["ads_".to_string(), "rpt_".to_string(), "dm_".to_string()],
                order: 4,
                allowed_upstream: vec!["DWS".to_string(), "DWD".to_string(), "DIM".to_string()],
                ttl_days: Some(365),
            },
        ],
        domains,
    }
}

fn build_warehouse_pack() -> (
    GlossaryDocument,
    CodesetDocument,
    LayersDocument,
    OwnersDocument,
) {
    let glossary = GlossaryDocument {
        roots: default_common_roots(),
        terms: vec![
            GlossaryTerm {
                id: "term_user".to_string(),
                cn_name: "用户".to_string(),
                en_name: "user".to_string(),
                abbr: "user".to_string(),
                roots: vec!["user".to_string()],
                definition: "系统注册或访问的业务主体账号".to_string(),
                synonyms: vec!["member".to_string(), "customer".to_string()],
                forbidden_words: vec!["usr".to_string()],
                domain: Some("usr".to_string()),
                security_level: Some(SecurityLevel::L2),
                status: "active".to_string(),
            },
            GlossaryTerm {
                id: "term_phone".to_string(),
                cn_name: "手机号".to_string(),
                en_name: "phone".to_string(),
                abbr: "phone".to_string(),
                roots: vec!["phone".to_string()],
                definition: "绑定用户的移动联系电话".to_string(),
                synonyms: vec!["mobile".to_string()],
                forbidden_words: vec!["tel_no".to_string()],
                domain: Some("usr".to_string()),
                security_level: Some(SecurityLevel::L3),
                status: "active".to_string(),
            },
        ],
        ..Default::default()
    };
    let codesets = CodesetDocument {
        codesets: vec![Codeset {
            id: "common_status".to_string(),
            name: "通用启用状态".to_string(),
            domain: None,
            description: "通用记录启停与删除标识".to_string(),
            values: vec![
                CodeValue {
                    code: "0".to_string(),
                    label: "禁用".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "1".to_string(),
                    label: "启用".to_string(),
                    active: true,
                    deprecated_to: None,
                },
            ],
            status: "active".to_string(),
        }],
        ..Default::default()
    };
    let layers = default_pack_layers(vec![
        SubjectDomain {
            code: "usr".to_string(),
            name: "用户域".to_string(),
            prefixes: vec!["usr_".to_string(), "user_".to_string()],
            owner: Some("data_platform".to_string()),
        },
        SubjectDomain {
            code: "trd".to_string(),
            name: "交易域".to_string(),
            prefixes: vec!["trd_".to_string(), "ord_".to_string()],
            owner: Some("data_platform".to_string()),
        },
    ]);
    let owners = OwnersDocument {
        groups: vec![OwnerGroup {
            id: "data_platform".to_string(),
            name: "数据平台组".to_string(),
            handles: vec!["@data-platform".to_string()],
            domains: vec!["usr".to_string(), "trd".to_string()],
        }],
        members: vec![],
        ..Default::default()
    };
    (glossary, codesets, layers, owners)
}

fn build_finance_pack() -> (
    GlossaryDocument,
    CodesetDocument,
    LayersDocument,
    OwnersDocument,
) {
    let mut roots = default_common_roots();
    roots.push(WordRoot {
        root: "balance".to_string(),
        cn_name: "余额".to_string(),
        en_name: "balance".to_string(),
        forbidden_abbrs: vec!["bal".to_string()],
    });
    roots.push(WordRoot {
        root: "account".to_string(),
        cn_name: "账户".to_string(),
        en_name: "account".to_string(),
        forbidden_abbrs: vec!["acct".to_string()],
    });
    let glossary = GlossaryDocument {
        roots,
        terms: vec![
            GlossaryTerm {
                id: "term_account".to_string(),
                cn_name: "资金账户".to_string(),
                en_name: "account".to_string(),
                abbr: "account".to_string(),
                roots: vec!["account".to_string()],
                definition: "承载资产记账与清结算的账户实体".to_string(),
                synonyms: vec!["ledger_account".to_string()],
                forbidden_words: vec!["acct".to_string()],
                domain: Some("fin".to_string()),
                security_level: Some(SecurityLevel::L4),
                status: "active".to_string(),
            },
            GlossaryTerm {
                id: "term_balance".to_string(),
                cn_name: "账户余额".to_string(),
                en_name: "balance".to_string(),
                abbr: "balance".to_string(),
                roots: vec!["balance".to_string()],
                definition: "以 DECIMAL 存储的当前可用余额".to_string(),
                synonyms: vec!["avail_amount".to_string()],
                forbidden_words: vec!["bal".to_string()],
                domain: Some("fin".to_string()),
                security_level: Some(SecurityLevel::L4),
                status: "active".to_string(),
            },
        ],
        ..Default::default()
    };
    let codesets = CodesetDocument {
        codesets: vec![Codeset {
            id: "currency_code".to_string(),
            name: "币种代码".to_string(),
            domain: Some("fin".to_string()),
            description: "ISO 4217 常用币种".to_string(),
            values: vec![
                CodeValue {
                    code: "CNY".to_string(),
                    label: "人民币".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "USD".to_string(),
                    label: "美元".to_string(),
                    active: true,
                    deprecated_to: None,
                },
            ],
            status: "active".to_string(),
        }],
        ..Default::default()
    };
    let layers = default_pack_layers(vec![
        SubjectDomain {
            code: "fin".to_string(),
            name: "财务域".to_string(),
            prefixes: vec!["fin_".to_string()],
            owner: Some("finance_data".to_string()),
        },
        SubjectDomain {
            code: "rsk".to_string(),
            name: "风控域".to_string(),
            prefixes: vec!["rsk_".to_string()],
            owner: Some("finance_data".to_string()),
        },
    ]);
    let owners = OwnersDocument {
        groups: vec![OwnerGroup {
            id: "finance_data".to_string(),
            name: "财经数据团队".to_string(),
            handles: vec!["@finance-data".to_string()],
            domains: vec!["fin".to_string(), "rsk".to_string()],
        }],
        members: vec![],
        ..Default::default()
    };
    (glossary, codesets, layers, owners)
}

fn build_ecommerce_pack() -> (
    GlossaryDocument,
    CodesetDocument,
    LayersDocument,
    OwnersDocument,
) {
    let mut roots = default_common_roots();
    roots.push(WordRoot {
        root: "sku".to_string(),
        cn_name: "最小存货单元".to_string(),
        en_name: "sku".to_string(),
        forbidden_abbrs: vec![],
    });
    roots.push(WordRoot {
        root: "pay".to_string(),
        cn_name: "支付".to_string(),
        en_name: "pay".to_string(),
        forbidden_abbrs: vec![],
    });
    let glossary = GlossaryDocument {
        roots,
        terms: vec![
            GlossaryTerm {
                id: "term_gmv".to_string(),
                cn_name: "商品交易总额".to_string(),
                en_name: "gmv".to_string(),
                abbr: "gmv".to_string(),
                roots: vec!["order".to_string(), "amount".to_string()],
                definition: "统计周期内下单金额总和（含未支付与退款前）".to_string(),
                synonyms: vec!["order_amount".to_string()],
                forbidden_words: vec!["gross_amt".to_string()],
                domain: Some("trd".to_string()),
                security_level: Some(SecurityLevel::L2),
                status: "active".to_string(),
            },
            GlossaryTerm {
                id: "term_order_status".to_string(),
                cn_name: "订单状态".to_string(),
                en_name: "order_status".to_string(),
                abbr: "order_status".to_string(),
                roots: vec!["order".to_string(), "status".to_string()],
                definition: "电商订单履约生命周期状态".to_string(),
                synonyms: vec![],
                forbidden_words: vec!["ord_stat".to_string()],
                domain: Some("trd".to_string()),
                security_level: Some(SecurityLevel::L1),
                status: "active".to_string(),
            },
        ],
        ..Default::default()
    };
    let codesets = CodesetDocument {
        codesets: vec![Codeset {
            id: "order_status".to_string(),
            name: "订单状态".to_string(),
            domain: Some("trd".to_string()),
            description: "订单从创建到完成的枚举值".to_string(),
            values: vec![
                CodeValue {
                    code: "1".to_string(),
                    label: "待支付".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "2".to_string(),
                    label: "已支付".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "3".to_string(),
                    label: "已完成".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "9".to_string(),
                    label: "已取消".to_string(),
                    active: true,
                    deprecated_to: None,
                },
            ],
            status: "active".to_string(),
        }],
        ..Default::default()
    };
    let layers = default_pack_layers(vec![
        SubjectDomain {
            code: "trd".to_string(),
            name: "交易域".to_string(),
            prefixes: vec!["trd_".to_string(), "ord_".to_string()],
            owner: Some("ec_data".to_string()),
        },
        SubjectDomain {
            code: "prd".to_string(),
            name: "商品域".to_string(),
            prefixes: vec!["prd_".to_string(), "sku_".to_string()],
            owner: Some("ec_data".to_string()),
        },
    ]);
    let owners = OwnersDocument {
        groups: vec![OwnerGroup {
            id: "ec_data".to_string(),
            name: "电商数据团队".to_string(),
            handles: vec!["@ec-data".to_string()],
            domains: vec!["trd".to_string(), "prd".to_string()],
        }],
        members: vec![],
        ..Default::default()
    };
    (glossary, codesets, layers, owners)
}

fn build_saas_pack() -> (
    GlossaryDocument,
    CodesetDocument,
    LayersDocument,
    OwnersDocument,
) {
    let mut roots = default_common_roots();
    roots.push(WordRoot {
        root: "tenant".to_string(),
        cn_name: "租户".to_string(),
        en_name: "tenant".to_string(),
        forbidden_abbrs: vec!["tnt".to_string()],
    });
    roots.push(WordRoot {
        root: "plan".to_string(),
        cn_name: "套餐".to_string(),
        en_name: "plan".to_string(),
        forbidden_abbrs: vec![],
    });
    let glossary = GlossaryDocument {
        roots,
        terms: vec![GlossaryTerm {
            id: "term_tenant".to_string(),
            cn_name: "租户".to_string(),
            en_name: "tenant".to_string(),
            abbr: "tenant".to_string(),
            roots: vec!["tenant".to_string()],
            definition: "SaaS 多租户隔离的企业客户主体".to_string(),
            synonyms: vec!["org".to_string(), "workspace".to_string()],
            forbidden_words: vec!["tnt".to_string()],
            domain: Some("tnt".to_string()),
            security_level: Some(SecurityLevel::L2),
            status: "active".to_string(),
        }],
        ..Default::default()
    };
    let codesets = CodesetDocument {
        codesets: vec![Codeset {
            id: "tenant_status".to_string(),
            name: "租户状态".to_string(),
            domain: Some("tnt".to_string()),
            description: "租户订阅状态".to_string(),
            values: vec![
                CodeValue {
                    code: "trial".to_string(),
                    label: "试用".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "active".to_string(),
                    label: "正式生效".to_string(),
                    active: true,
                    deprecated_to: None,
                },
                CodeValue {
                    code: "suspended".to_string(),
                    label: "已暂停".to_string(),
                    active: true,
                    deprecated_to: None,
                },
            ],
            status: "active".to_string(),
        }],
        ..Default::default()
    };
    let layers = default_pack_layers(vec![
        SubjectDomain {
            code: "tnt".to_string(),
            name: "租户域".to_string(),
            prefixes: vec!["tnt_".to_string()],
            owner: Some("saas_data".to_string()),
        },
        SubjectDomain {
            code: "bil".to_string(),
            name: "计费域".to_string(),
            prefixes: vec!["bil_".to_string()],
            owner: Some("saas_data".to_string()),
        },
    ]);
    let owners = OwnersDocument {
        groups: vec![OwnerGroup {
            id: "saas_data".to_string(),
            name: "SaaS 数据组".to_string(),
            handles: vec!["@saas-data".to_string()],
            domains: vec!["tnt".to_string(), "bil".to_string()],
        }],
        members: vec![],
        ..Default::default()
    };
    (glossary, codesets, layers, owners)
}

/// Splits `snake_case`, `camelCase`, `kebab-case`, and mixed identifiers into lowercase tokens.
pub fn decompose_column_tokens(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.trim().chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    for (idx, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                tokens.push(current.to_ascii_lowercase());
                current.clear();
            }
            continue;
        }
        if ch.is_ascii_uppercase() && idx > 0 {
            let prev = chars[idx - 1];
            let next_is_lower = chars
                .get(idx + 1)
                .map(|c| c.is_ascii_lowercase())
                .unwrap_or(false);
            if (prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_is_lower))
                && !current.is_empty()
            {
                tokens.push(current.to_ascii_lowercase());
                current.clear();
            }
        }
        current.push(ch);
    }
    if !current.is_empty() {
        tokens.push(current.to_ascii_lowercase());
    }
    tokens
}

/// Runs unified standards linting across field standards, word roots, codesets, and metric AST checks.
pub fn lint_standards(
    catalog: &Catalog,
    annotations: Option<&BTreeMap<(String, String), String>>,
    bundle: &StandardsBundle,
) -> StandardLintReport {
    let field_report = audit_field_standards(catalog, annotations);
    let mut findings: Vec<StandardLintFinding> = field_report
        .findings
        .into_iter()
        .map(|f| StandardLintFinding {
            severity: match f.severity {
                FindingSeverity::Error => "error".to_string(),
                FindingSeverity::Warning => "warning".to_string(),
                FindingSeverity::Info => "info".to_string(),
            },
            rule_code: f.rule_code,
            table: f.table,
            column: f.column,
            message: f.message,
            suggestion: f.suggestion,
        })
        .collect();

    let mut forbidden_abbr_map: BTreeMap<String, String> = BTreeMap::new();
    let mut known_roots: BTreeSet<String> = BTreeSet::new();
    for root in &bundle.glossary.roots {
        known_roots.insert(root.root.trim().to_ascii_lowercase());
        for abbr in &root.forbidden_abbrs {
            let a = abbr.trim().to_ascii_lowercase();
            if !a.is_empty() {
                forbidden_abbr_map.insert(a, root.root.clone());
            }
        }
    }
    let mut forbidden_term_words: Vec<(String, String)> = Vec::new();
    for term in &bundle.glossary.terms {
        for fw in &term.forbidden_words {
            let clean = fw.trim().to_ascii_lowercase();
            if !clean.is_empty() {
                forbidden_term_words.push((clean, term.en_name.clone()));
            }
        }
    }

    let mut total_tokens = 0usize;
    let mut bad_tokens = 0usize;
    let mut checked_codeset_enums = 0usize;
    let mut matched_codeset_enums = 0usize;

    let codeset_by_id: BTreeMap<String, &Codeset> = bundle
        .codesets
        .codesets
        .iter()
        .map(|cs| (cs.id.to_ascii_lowercase(), cs))
        .collect();

    for table in &catalog.tables {
        for col in &table.columns {
            let tokens = decompose_column_tokens(&col.name);
            let col_lower = col.name.trim().to_ascii_lowercase();

            if !bundle.glossary.roots.is_empty() {
                for tok in &tokens {
                    if tok.chars().all(|c| c.is_ascii_digit()) {
                        continue;
                    }
                    total_tokens += 1;
                    if let Some(preferred) = forbidden_abbr_map.get(tok) {
                        bad_tokens += 1;
                        findings.push(StandardLintFinding {
                            severity: "warning".to_string(),
                            rule_code: RULE_WORD_ROOT_FORBIDDEN_ABBR.to_string(),
                            table: table.name.clone(),
                            column: col.name.clone(),
                            message: format!(
                                "Column '{}' uses forbidden abbreviation '{tok}'",
                                col.name
                            ),
                            suggestion: Some(preferred.clone()),
                        });
                    } else if !known_roots.contains(tok) {
                        bad_tokens += 1;
                        findings.push(StandardLintFinding {
                            severity: "info".to_string(),
                            rule_code: RULE_WORD_ROOT_UNKNOWN_TOKEN.to_string(),
                            table: table.name.clone(),
                            column: col.name.clone(),
                            message: format!(
                                "Token '{tok}' in column '{}' is not registered in glossary word roots",
                                col.name
                            ),
                            suggestion: Some(
                                "Register the word root in .dbcanon/glossary.yaml or rename the column"
                                    .to_string(),
                            ),
                        });
                    }
                }
            }

            for (bad_word, replacement) in &forbidden_term_words {
                if col_lower == *bad_word || tokens.iter().any(|t| t == bad_word) {
                    findings.push(StandardLintFinding {
                        severity: "warning".to_string(),
                        rule_code: RULE_GLOSSARY_FORBIDDEN_WORD.to_string(),
                        table: table.name.clone(),
                        column: col.name.clone(),
                        message: format!(
                            "Column '{}' contains forbidden term '{bad_word}'",
                            col.name
                        ),
                        suggestion: Some(replacement.clone()),
                    });
                }
            }

            let comment_text = annotations
                .and_then(|map| {
                    map.get(&(table.name.clone(), col.name.clone()))
                        .or_else(|| {
                            map.get(&(
                                table.name.to_ascii_lowercase(),
                                col.name.to_ascii_lowercase(),
                            ))
                        })
                })
                .map(String::as_str)
                .or(col.comment.as_deref());

            if let Some(comment) = comment_text {
                let declared = parse_enum_declaration(comment);
                if !declared.is_empty() {
                    if let Some(codeset) = find_matching_codeset(&col_lower, &codeset_by_id) {
                        let value_map: BTreeMap<String, &CodeValue> = codeset
                            .values
                            .iter()
                            .map(|v| (v.code.to_ascii_lowercase(), v))
                            .collect();
                        for entry in declared {
                            checked_codeset_enums += 1;
                            let key = entry.value.trim().to_ascii_lowercase();
                            match value_map.get(&key) {
                                None => {
                                    findings.push(StandardLintFinding {
                                        severity: "warning".to_string(),
                                        rule_code: RULE_CODESET_UNREGISTERED_VALUE.to_string(),
                                        table: table.name.clone(),
                                        column: col.name.clone(),
                                        message: format!(
                                            "Enum value '{}' ({}) is not registered in codeset '{}'",
                                            entry.value, entry.label, codeset.id
                                        ),
                                        suggestion: Some(format!(
                                            "Add '{}' to codeset '{}' in .dbcanon/codesets.yaml",
                                            entry.value, codeset.id
                                        )),
                                    });
                                }
                                Some(cv) if !cv.active => {
                                    let hint = cv
                                        .deprecated_to
                                        .as_deref()
                                        .map(|to| format!("Use '{to}' instead"))
                                        .unwrap_or_else(|| "Replace deprecated value".to_string());
                                    findings.push(StandardLintFinding {
                                        severity: "warning".to_string(),
                                        rule_code: RULE_CODESET_DEPRECATED_VALUE.to_string(),
                                        table: table.name.clone(),
                                        column: col.name.clone(),
                                        message: format!(
                                            "Enum value '{}' in codeset '{}' is deprecated",
                                            entry.value, codeset.id
                                        ),
                                        suggestion: Some(hint),
                                    });
                                }
                                Some(cv) => {
                                    let label_a = entry.label.trim().to_ascii_lowercase();
                                    let label_b = cv.label.trim().to_ascii_lowercase();
                                    if !label_a.is_empty()
                                        && !label_b.is_empty()
                                        && label_a != label_b
                                    {
                                        findings.push(StandardLintFinding {
                                            severity: "info".to_string(),
                                            rule_code: RULE_CODESET_LABEL_CONFLICT.to_string(),
                                            table: table.name.clone(),
                                            column: col.name.clone(),
                                            message: format!(
                                                "Enum label conflict for '{}' in codeset '{}': comment says '{}', codeset says '{}'",
                                                entry.value, codeset.id, entry.label, cv.label
                                            ),
                                            suggestion: Some(cv.label.clone()),
                                        });
                                    } else {
                                        matched_codeset_enums += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let (metric_valid_pct, metric_findings) = validate_metrics_ast(catalog, bundle);
    findings.extend(metric_findings);

    let root_compliance_pct = if total_tokens == 0 {
        100.0
    } else {
        round_pct((total_tokens.saturating_sub(bad_tokens) as f64 / total_tokens as f64) * 100.0)
    };
    let codeset_match_pct = if checked_codeset_enums == 0 {
        100.0
    } else {
        round_pct((matched_codeset_enums as f64 / checked_codeset_enums as f64) * 100.0)
    };

    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
    for f in &findings {
        *by_rule.entry(f.rule_code.clone()).or_insert(0) += 1;
    }

    StandardLintReport {
        root_compliance_pct,
        codeset_match_pct,
        metric_valid_pct,
        field_score_pct: field_report.score_pct,
        by_rule,
        findings,
    }
}

fn find_matching_codeset<'a>(
    col_lower: &str,
    codeset_by_id: &'a BTreeMap<String, &'a Codeset>,
) -> Option<&'a Codeset> {
    if let Some(cs) = codeset_by_id.get(col_lower) {
        return Some(*cs);
    }
    codeset_by_id
        .iter()
        .find(|(id, _)| col_lower.ends_with(id.as_str()) || id.ends_with(col_lower))
        .map(|(_, cs)| *cs)
}

fn validate_metrics_ast(
    catalog: &Catalog,
    bundle: &StandardsBundle,
) -> (f64, Vec<StandardLintFinding>) {
    if bundle.metrics.metrics.is_empty() {
        return (100.0, Vec::new());
    }
    let table_map: BTreeMap<String, BTreeSet<String>> = catalog
        .tables
        .iter()
        .map(|t| {
            let cols = t
                .columns
                .iter()
                .map(|c| c.name.to_ascii_lowercase())
                .collect();
            (t.name.to_ascii_lowercase(), cols)
        })
        .collect();
    let dialect = SqlDialect::for_driver(DriverKind::Postgres);
    let mut findings = Vec::new();
    let mut valid_count = 0usize;

    for metric in &bundle.metrics.metrics {
        let mut ok = true;
        for table_name in &metric.base_tables {
            if !table_map.contains_key(&table_name.to_ascii_lowercase()) {
                ok = false;
                findings.push(StandardLintFinding {
                    severity: "error".to_string(),
                    rule_code: RULE_METRIC_UNKNOWN_TABLE.to_string(),
                    table: table_name.clone(),
                    column: metric.id.clone(),
                    message: format!(
                        "Metric '{}' references missing base table '{table_name}'",
                        metric.id
                    ),
                    suggestion: Some(
                        "Update base_tables in .dbcanon/metrics.yaml or scan the missing table"
                            .to_string(),
                    ),
                });
            }
        }

        let mut sql_parts = Vec::new();
        if !metric.formula_sql.trim().is_empty() {
            sql_parts.push(metric.formula_sql.as_str());
        }
        if let Some(filter) = metric.filter_sql.as_deref() {
            if !filter.trim().is_empty() {
                sql_parts.push(filter);
            }
        }

        for expr in sql_parts {
            match extract_referenced_identifiers(expr, dialect) {
                Err(err) => {
                    ok = false;
                    findings.push(StandardLintFinding {
                        severity: "error".to_string(),
                        rule_code: RULE_METRIC_INVALID_SQL.to_string(),
                        table: metric.base_tables.first().cloned().unwrap_or_default(),
                        column: metric.id.clone(),
                        message: format!("Metric '{}' has invalid SQL '{expr}': {err}", metric.id),
                        suggestion: Some("Fix SQL syntax in .dbcanon/metrics.yaml".to_string()),
                    });
                }
                Ok(idents) => {
                    for (qualifier, col_name) in idents {
                        let col_low = col_name.to_ascii_lowercase();
                        if let Some(tbl) = qualifier {
                            let tbl_low = tbl.to_ascii_lowercase();
                            match table_map.get(&tbl_low) {
                                Some(cols) if cols.contains(&col_low) => {}
                                Some(_) => {
                                    ok = false;
                                    findings.push(StandardLintFinding {
                                        severity: "error".to_string(),
                                        rule_code: RULE_METRIC_UNKNOWN_COLUMN.to_string(),
                                        table: tbl,
                                        column: col_name.clone(),
                                        message: format!(
                                            "Metric '{}' references unknown column '{col_name}'",
                                            metric.id
                                        ),
                                        suggestion: None,
                                    });
                                }
                                None => {
                                    let exists_in_base = metric.base_tables.iter().any(|bt| {
                                        table_map
                                            .get(&bt.to_ascii_lowercase())
                                            .is_some_and(|cols| cols.contains(&col_low))
                                    });
                                    if !exists_in_base {
                                        ok = false;
                                        findings.push(StandardLintFinding {
                                            severity: "warning".to_string(),
                                            rule_code: RULE_METRIC_UNKNOWN_COLUMN.to_string(),
                                            table: tbl,
                                            column: col_name.clone(),
                                            message: format!(
                                                "Metric '{}' references unresolved column '{col_name}'",
                                                metric.id
                                            ),
                                            suggestion: None,
                                        });
                                    }
                                }
                            }
                        } else if !metric.base_tables.is_empty() {
                            let found_in_any = metric.base_tables.iter().any(|bt| {
                                table_map
                                    .get(&bt.to_ascii_lowercase())
                                    .is_some_and(|cols| cols.contains(&col_low))
                            });
                            if !found_in_any {
                                ok = false;
                                findings.push(StandardLintFinding {
                                    severity: "error".to_string(),
                                    rule_code: RULE_METRIC_UNKNOWN_COLUMN.to_string(),
                                    table: metric.base_tables.join(","),
                                    column: col_name.clone(),
                                    message: format!(
                                        "Metric '{}' references column '{col_name}' not found in base_tables",
                                        metric.id
                                    ),
                                    suggestion: None,
                                });
                            }
                        }
                    }
                }
            }
        }
        if ok {
            valid_count += 1;
        }
    }

    let pct = round_pct((valid_count as f64 / bundle.metrics.metrics.len() as f64) * 100.0);
    (pct, findings)
}

/// Validates cross-file references and duplicate IDs across a standards bundle.
pub fn validate_standards_cross_refs(bundle: &StandardsBundle) -> Vec<String> {
    let mut issues = Vec::new();
    let domain_ids: BTreeSet<String> = check_unique_ids(
        bundle.layers.domains.iter().map(|d| d.code.as_str()),
        "domain",
        &mut issues,
    );
    let layer_codes: BTreeSet<String> = check_unique_ids(
        bundle.layers.layers.iter().map(|l| l.code.as_str()),
        "layer",
        &mut issues,
    );
    let owner_ids: BTreeSet<String> = check_unique_ids(
        bundle
            .owners
            .groups
            .iter()
            .map(|g| g.id.as_str())
            .chain(bundle.owners.members.iter().map(|m| m.id.as_str())),
        "owner",
        &mut issues,
    );
    let _ = check_unique_ids(
        bundle.glossary.terms.iter().map(|t| t.id.as_str()),
        "glossary term",
        &mut issues,
    );
    let _ = check_unique_ids(
        bundle.codesets.codesets.iter().map(|c| c.id.as_str()),
        "codeset",
        &mut issues,
    );
    let _ = check_unique_ids(
        bundle.metrics.metrics.iter().map(|m| m.id.as_str()),
        "metric",
        &mut issues,
    );

    if !domain_ids.is_empty() {
        for term in &bundle.glossary.terms {
            if let Some(domain) = &term.domain {
                if !domain_ids.contains(&domain.to_ascii_lowercase()) {
                    issues.push(format!(
                        "glossary term '{}' references unknown domain '{domain}'",
                        term.id
                    ));
                }
            }
        }
        for cs in &bundle.codesets.codesets {
            if let Some(domain) = &cs.domain {
                if !domain_ids.contains(&domain.to_ascii_lowercase()) {
                    issues.push(format!(
                        "codeset '{}' references unknown domain '{domain}'",
                        cs.id
                    ));
                }
            }
        }
        for metric in &bundle.metrics.metrics {
            if let Some(domain) = &metric.domain {
                if !domain_ids.contains(&domain.to_ascii_lowercase()) {
                    issues.push(format!(
                        "metric '{}' references unknown domain '{domain}'",
                        metric.id
                    ));
                }
            }
        }
        for group in &bundle.owners.groups {
            for domain in &group.domains {
                if !domain_ids.contains(&domain.to_ascii_lowercase()) {
                    issues.push(format!(
                        "owner group '{}' references unknown domain '{domain}'",
                        group.id
                    ));
                }
            }
        }
    }

    if !owner_ids.is_empty() {
        for domain in &bundle.layers.domains {
            if let Some(owner) = &domain.owner {
                if !owner_ids.contains(&owner.to_ascii_lowercase()) {
                    issues.push(format!(
                        "domain '{}' references unknown owner '{owner}'",
                        domain.code
                    ));
                }
            }
        }
        for metric in &bundle.metrics.metrics {
            if let Some(owner) = &metric.owner {
                if !owner_ids.contains(&owner.to_ascii_lowercase()) {
                    issues.push(format!(
                        "metric '{}' references unknown owner '{owner}'",
                        metric.id
                    ));
                }
            }
        }
    }

    for layer in &bundle.layers.layers {
        for up in &layer.allowed_upstream {
            if !layer_codes.contains(&up.to_ascii_lowercase()) {
                issues.push(format!(
                    "layer '{}' references unknown upstream layer '{up}'",
                    layer.code
                ));
            }
        }
    }

    let group_ids: BTreeSet<String> = bundle
        .owners
        .groups
        .iter()
        .map(|g| g.id.to_ascii_lowercase())
        .collect();
    for member in &bundle.owners.members {
        for group in &member.groups {
            if !group_ids.contains(&group.to_ascii_lowercase()) {
                issues.push(format!(
                    "owner member '{}' references unknown group '{group}'",
                    member.id
                ));
            }
        }
    }

    issues
}

fn check_unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
    issues: &mut Vec<String>,
) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for id in ids {
        let low = id.trim().to_ascii_lowercase();
        if low.is_empty() {
            issues.push(format!("empty {kind} id detected"));
            continue;
        }
        if !seen.insert(low) {
            issues.push(format!("duplicate {kind} id: '{id}'"));
        }
    }
    seen
}

/// Suggests column-level security classifications (L1-L4) inherited from glossary terms.
pub fn suggest_term_security_level(
    catalog: &Catalog,
    bundle: &StandardsBundle,
    governance: &GovernanceDocument,
) -> Vec<(String, String, SecurityLevel, String)> {
    let mut term_levels: Vec<(String, SecurityLevel, String)> = Vec::new();
    for term in &bundle.glossary.terms {
        let Some(level) = term.security_level else {
            continue;
        };
        let reason = format!("glossary term '{}' ({})", term.id, term.cn_name);
        if !term.en_name.trim().is_empty() {
            term_levels.push((
                term.en_name.trim().to_ascii_lowercase(),
                level,
                reason.clone(),
            ));
        }
        if !term.abbr.trim().is_empty() {
            term_levels.push((term.abbr.trim().to_ascii_lowercase(), level, reason.clone()));
        }
        for syn in &term.synonyms {
            if !syn.trim().is_empty() {
                term_levels.push((syn.trim().to_ascii_lowercase(), level, reason.clone()));
            }
        }
    }

    let mut suggestions = Vec::new();
    for table in &catalog.tables {
        let tbl_gov = governance.tables.get(&table.name);
        for col in &table.columns {
            let existing = tbl_gov
                .and_then(|t| t.columns.get(&col.name))
                .and_then(|c| c.security_level);
            let col_low = col.name.trim().to_ascii_lowercase();
            let tokens = decompose_column_tokens(&col.name);
            let best = term_levels
                .iter()
                .filter(|(needle, _, _)| col_low == *needle || tokens.iter().any(|t| t == needle))
                .max_by_key(|(_, level, _)| *level);
            if let Some((_, level, reason)) = best {
                if existing.map(|curr| curr < *level).unwrap_or(true) {
                    suggestions.push((
                        table.name.clone(),
                        col.name.clone(),
                        *level,
                        reason.clone(),
                    ));
                }
            }
        }
    }
    suggestions
}

/// Computes the effective table security level as the maximum of declared table and column levels.
pub fn rollup_table_security_level(
    governance: &GovernanceDocument,
    table: &str,
) -> Option<SecurityLevel> {
    let table_low = table.trim().to_ascii_lowercase();
    let table_gov = governance.tables.get(table).or_else(|| {
        governance
            .tables
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == table_low)
            .map(|(_, v)| v)
    })?;
    let mut best = table_gov.security_level;
    for col in table_gov.columns.values() {
        if let Some(level) = col.security_level {
            best = Some(best.map_or(level, |curr| curr.max(level)));
        }
    }
    best
}

fn round_pct(value: f64) -> f64 {
    (value.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

pub fn relation_is_rejected(
    relations: &RelationsDocument,
    from_table: &str,
    from_column: &str,
    to_table: &str,
    to_column: &str,
) -> bool {
    relations.relations.iter().any(|r| {
        r.status == RelationStatus::Rejected
            && r.from_table.eq_ignore_ascii_case(from_table)
            && r.from_column.eq_ignore_ascii_case(from_column)
            && r.to_table.eq_ignore_ascii_case(to_table)
            && r.to_column.eq_ignore_ascii_case(to_column)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnMeta, ForeignKeys, TableMeta};

    fn make_col(name: &str, data_type: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: false,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    #[test]
    fn decomposes_mixed_case_and_snake_case_tokens() {
        assert_eq!(
            decompose_column_tokens("usrOrderAmt"),
            vec!["usr", "order", "amt"]
        );
        assert_eq!(
            decompose_column_tokens("order_total_amount"),
            vec!["order", "total", "amount"]
        );
        assert_eq!(
            decompose_column_tokens("HTTPStatusCode"),
            vec!["http", "status", "code"]
        );
    }

    #[test]
    fn init_pack_and_lint_standards_detects_roots_codesets_and_metrics() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-standards-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let written = init_standards_pack(&dir, "ecommerce").expect("init pack");
        assert_eq!(written.len(), 4);

        let mut bundle = load_standards_bundle(&dir).expect("load bundle");
        bundle
            .metrics
            .metrics
            .push(dbcanon_types::standards::MetricSpec {
                id: "gmv".to_string(),
                name: "GMV".to_string(),
                kind: dbcanon_types::standards::MetricKind::Atomic,
                domain: Some("trd".to_string()),
                process: Some("order_pay".to_string()),
                period: Some("1d".to_string()),
                modifiers: vec![],
                formula_sql: "SUM(orders.amount) + SUM(orders.missing_col)".to_string(),
                filter_sql: Some("order_status = 2".to_string()),
                base_tables: vec!["orders".to_string()],
                owner: Some("ec_data".to_string()),
                status: "active".to_string(),
            });
        save_metrics(&dir, &bundle.metrics).expect("save metrics");

        let reloaded = load_standards_bundle(&dir).expect("reload bundle");
        assert!(validate_standards_cross_refs(&reloaded).is_empty());

        let catalog = Catalog {
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: Some("订单表".to_string()),
                columns: vec![
                    make_col("usr_id", "bigint", Some("用户ID")),
                    make_col("amount", "decimal(18,2)", Some("订单金额")),
                    make_col("order_status", "int", Some("1:待付款, 2:已支付, 8:未知")),
                ],
            }],
            foreign_keys: ForeignKeys::default(),
        };

        let report = lint_standards(&catalog, None, &reloaded);
        assert!(report.root_compliance_pct < 100.0);
        assert!(report.codeset_match_pct < 100.0);
        assert_eq!(report.metric_valid_pct, 0.0);
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_WORD_ROOT_FORBIDDEN_ABBR && f.column == "usr_id"));
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_CODESET_UNREGISTERED_VALUE));
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_CODESET_LABEL_CONFLICT));
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_METRIC_UNKNOWN_COLUMN && f.column == "missing_col"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_builtin_standards_packs_have_valid_cross_refs() {
        for pack in ["warehouse", "finance", "ecommerce", "saas"] {
            let dir = std::env::temp_dir().join(format!(
                "dbcanon-standards-pack-{pack}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            let written = init_standards_pack(&dir, pack).expect("init pack");
            assert_eq!(written.len(), 4, "pack {pack} should write 4 yaml files");
            let bundle = load_standards_bundle(&dir).expect("load bundle");
            let issues = validate_standards_cross_refs(&bundle);
            assert!(
                issues.is_empty(),
                "pack {pack} has cross-ref issues: {issues:?}"
            );
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn cross_ref_check_and_security_rollup_work() {
        let mut bundle = StandardsBundle::default();
        bundle.glossary.terms.push(GlossaryTerm {
            id: "phone".to_string(),
            cn_name: "手机号".to_string(),
            en_name: "phone".to_string(),
            abbr: "phone".to_string(),
            roots: vec!["phone".to_string()],
            definition: "手机号".to_string(),
            synonyms: vec!["mobile".to_string()],
            forbidden_words: vec![],
            domain: Some("missing_domain".to_string()),
            security_level: Some(SecurityLevel::L3),
            status: "active".to_string(),
        });
        bundle.layers.domains.push(SubjectDomain {
            code: "usr".to_string(),
            name: "用户".to_string(),
            prefixes: vec!["usr_".to_string()],
            owner: None,
        });
        let issues = validate_standards_cross_refs(&bundle);
        assert!(issues.iter().any(|m| m.contains("missing_domain")));

        let catalog = Catalog {
            tables: vec![TableMeta {
                name: "users".to_string(),
                kind: "table".to_string(),
                comment: Some("用户".to_string()),
                columns: vec![make_col("user_mobile", "varchar(32)", Some("手机"))],
            }],
            foreign_keys: ForeignKeys::default(),
        };
        let mut gov = GovernanceDocument::default();
        let suggestions = suggest_term_security_level(&catalog, &bundle, &gov);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].2, SecurityLevel::L3);

        let mut tgov = dbcanon_types::governance::TableGovernance {
            security_level: Some(SecurityLevel::L1),
            ..Default::default()
        };
        tgov.columns.insert(
            "user_mobile".to_string(),
            dbcanon_types::governance::ColumnGovernance {
                security_level: Some(SecurityLevel::L3),
                ..Default::default()
            },
        );
        gov.tables.insert("users".to_string(), tgov);
        assert_eq!(
            rollup_table_security_level(&gov, "users"),
            Some(SecurityLevel::L3)
        );
    }
}

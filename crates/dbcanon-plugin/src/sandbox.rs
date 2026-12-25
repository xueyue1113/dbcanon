use std::mem::size_of;

use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::manifest::{validate_manifest, validate_permission_name, PluginKind, PluginManifest};

pub const DEFAULT_MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;
pub const DEFAULT_MAX_STEPS: u64 = 100_000;
pub const FORBIDDEN_PERMISSIONS: &[&str] = &["write_disk", "net_connect", "exec_shell", "db_write"];

#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("forbidden permission requested: {0}")]
    ForbiddenPermission(String),
    #[error("memory limit exceeded: used {used} bytes, limit {limit} bytes")]
    MemoryLimitExceeded { used: usize, limit: usize },
    #[error("step limit exceeded: used {used}, limit {limit}")]
    StepLimitExceeded { used: u64, limit: u64 },
    #[error("invalid regex pattern '{name}': {error}")]
    InvalidPattern { name: String, error: String },
    #[error("invalid plugin manifest: {0}")]
    ManifestInvalid(String),
    #[error("wrong plugin kind: expected {expected}, actual {actual}")]
    WrongPluginKind { expected: String, actual: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxLimits {
    pub max_memory_bytes: usize,
    pub max_steps: u64,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
            max_steps: DEFAULT_MAX_STEPS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDefinition {
    pub id: String,
    pub title: String,
    pub severity: String,
    #[serde(default)]
    pub table_pattern: Option<String>,
    #[serde(default)]
    pub column_pattern: Option<String>,
    #[serde(default)]
    pub require_comment: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeRulePlugin {
    pub manifest: PluginManifest,
    #[serde(default)]
    pub rules: Vec<RuleDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMeta {
    pub table: String,
    pub column: String,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub data_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFinding {
    pub plugin_id: String,
    pub rule_id: String,
    pub table: String,
    pub column: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectorDefinition {
    pub id: String,
    pub label: String,
    pub severity: String,
    pub value_pattern: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeDetectorPlugin {
    pub manifest: PluginManifest,
    #[serde(default)]
    pub detectors: Vec<DetectorDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectorMatch {
    pub plugin_id: String,
    pub detector_id: String,
    pub label: String,
    pub severity: String,
    pub field_name: String,
    pub match_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxExecution<T> {
    pub output: T,
    pub steps_used: u64,
    pub estimated_memory_bytes: usize,
}

pub fn check_permissions_allowed(raw_permissions: &[String]) -> Result<(), SandboxError> {
    for raw in raw_permissions {
        let lower = raw.trim().to_ascii_lowercase();
        if FORBIDDEN_PERMISSIONS.contains(&lower.as_str()) {
            return Err(SandboxError::ForbiddenPermission(lower));
        }
        validate_permission_name(&lower).map_err(|_| SandboxError::ForbiddenPermission(lower))?;
    }
    Ok(())
}

fn validate_plugin_manifest_for_sandbox(
    manifest: &PluginManifest,
    expected_kind: PluginKind,
) -> Result<(), SandboxError> {
    check_permissions_allowed(&manifest.requested_raw_permissions)?;
    validate_manifest(manifest).map_err(|err| SandboxError::ManifestInvalid(err.to_string()))?;
    if manifest.kind != expected_kind {
        return Err(SandboxError::WrongPluginKind {
            expected: expected_kind.as_str().to_string(),
            actual: manifest.kind.as_str().to_string(),
        });
    }
    Ok(())
}

fn charge_step(steps: &mut u64, delta: u64, limits: &SandboxLimits) -> Result<(), SandboxError> {
    *steps = steps.saturating_add(delta);
    if *steps > limits.max_steps {
        return Err(SandboxError::StepLimitExceeded {
            used: *steps,
            limit: limits.max_steps,
        });
    }
    Ok(())
}

fn charge_memory(
    used: &mut usize,
    delta: usize,
    limits: &SandboxLimits,
) -> Result<(), SandboxError> {
    *used = used.saturating_add(delta);
    if *used > limits.max_memory_bytes {
        return Err(SandboxError::MemoryLimitExceeded {
            used: *used,
            limit: limits.max_memory_bytes,
        });
    }
    Ok(())
}

struct CompiledRule<'a> {
    def: &'a RuleDefinition,
    table_re: Option<Regex>,
    column_re: Option<Regex>,
}

pub fn execute_rule_plugin_bounded(
    plugin: &DeclarativeRulePlugin,
    columns: &[ColumnMeta],
    limits: &SandboxLimits,
) -> Result<SandboxExecution<Vec<RuleFinding>>, SandboxError> {
    validate_plugin_manifest_for_sandbox(&plugin.manifest, PluginKind::RulePack)?;

    let mut steps = 0_u64;
    let mut mem = 0_usize;

    let mut compiled = Vec::with_capacity(plugin.rules.len());
    for rule in &plugin.rules {
        charge_step(&mut steps, 1, limits)?;
        let table_re = match rule.table_pattern.as_deref() {
            Some(pat) if !pat.is_empty() => {
                charge_memory(&mut mem, pat.len().saturating_mul(16), limits)?;
                Some(Regex::new(pat).map_err(|err| SandboxError::InvalidPattern {
                    name: format!("{}.table_pattern", rule.id),
                    error: err.to_string(),
                })?)
            }
            _ => None,
        };
        let column_re = match rule.column_pattern.as_deref() {
            Some(pat) if !pat.is_empty() => {
                charge_memory(&mut mem, pat.len().saturating_mul(16), limits)?;
                Some(Regex::new(pat).map_err(|err| SandboxError::InvalidPattern {
                    name: format!("{}.column_pattern", rule.id),
                    error: err.to_string(),
                })?)
            }
            _ => None,
        };
        compiled.push(CompiledRule {
            def: rule,
            table_re,
            column_re,
        });
    }

    let mut findings = Vec::new();
    for col in columns {
        charge_memory(
            &mut mem,
            col.table.len()
                + col.column.len()
                + col.comment.as_deref().map_or(0, str::len)
                + col.data_type.as_deref().map_or(0, str::len),
            limits,
        )?;
        for rule in &compiled {
            charge_step(&mut steps, 1, limits)?;
            let table_match = rule
                .table_re
                .as_ref()
                .is_none_or(|re| re.is_match(&col.table));
            if !table_match {
                continue;
            }
            let column_match = rule
                .column_re
                .as_ref()
                .is_none_or(|re| re.is_match(&col.column));
            if !column_match {
                continue;
            }
            let triggered = if rule.def.require_comment {
                col.comment
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
            } else {
                true
            };
            if triggered {
                let message = if rule.def.require_comment {
                    format!("column '{}.{}' is missing a comment", col.table, col.column)
                } else {
                    rule.def.title.clone()
                };
                let finding_bytes = size_of::<RuleFinding>()
                    + plugin.manifest.id.len()
                    + rule.def.id.len()
                    + col.table.len()
                    + col.column.len()
                    + rule.def.severity.len()
                    + message.len();
                charge_memory(&mut mem, finding_bytes, limits)?;
                findings.push(RuleFinding {
                    plugin_id: plugin.manifest.id.clone(),
                    rule_id: rule.def.id.clone(),
                    table: col.table.clone(),
                    column: col.column.clone(),
                    severity: rule.def.severity.clone(),
                    message,
                });
            }
        }
    }

    Ok(SandboxExecution {
        output: findings,
        steps_used: steps,
        estimated_memory_bytes: mem,
    })
}

pub fn execute_detector_plugin_bounded(
    plugin: &DeclarativeDetectorPlugin,
    samples: &[(String, String)],
    limits: &SandboxLimits,
) -> Result<SandboxExecution<Vec<DetectorMatch>>, SandboxError> {
    validate_plugin_manifest_for_sandbox(&plugin.manifest, PluginKind::SensitiveDetector)?;

    let mut steps = 0_u64;
    let mut mem = 0_usize;

    let mut compiled = Vec::with_capacity(plugin.detectors.len());
    for det in &plugin.detectors {
        charge_step(&mut steps, 1, limits)?;
        charge_memory(&mut mem, det.value_pattern.len().saturating_mul(16), limits)?;
        let regex = Regex::new(&det.value_pattern).map_err(|err| SandboxError::InvalidPattern {
            name: det.id.clone(),
            error: err.to_string(),
        })?;
        compiled.push((det, regex));
    }

    let mut matches = Vec::new();
    for (field_name, value) in samples {
        charge_memory(&mut mem, field_name.len() + value.len(), limits)?;
        for (det, regex) in &compiled {
            charge_step(&mut steps, 1, limits)?;
            let count = regex.find_iter(value).count();
            if count > 0 {
                let bytes = size_of::<DetectorMatch>()
                    + plugin.manifest.id.len()
                    + det.id.len()
                    + det.label.len()
                    + det.severity.len()
                    + field_name.len();
                charge_memory(&mut mem, bytes, limits)?;
                matches.push(DetectorMatch {
                    plugin_id: plugin.manifest.id.clone(),
                    detector_id: det.id.clone(),
                    label: det.label.clone(),
                    severity: det.severity.clone(),
                    field_name: field_name.clone(),
                    match_count: count,
                });
            }
        }
    }

    Ok(SandboxExecution {
        output: matches,
        steps_used: steps,
        estimated_memory_bytes: mem,
    })
}

use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument,
};
use dbcanon_types::{ColumnMeta, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

pub const DEFAULT_RULEPACK_VERSION: &str = "1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RuleSeverity {
    Info,
    #[default]
    Warning,
    Error,
}

impl RuleSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            Self::Error => 0,
            Self::Warning => 1,
            Self::Info => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleTarget {
    Table,
    Column,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomRule {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub severity: RuleSeverity,
    pub target: RuleTarget,
    #[serde(default)]
    pub name_prefix: Option<String>,
    #[serde(default)]
    pub name_suffix: Option<String>,
    #[serde(default)]
    pub forbid_contains: Vec<String>,
    #[serde(default)]
    pub require_comment: bool,
    #[serde(default)]
    pub require_owner: bool,
    #[serde(default)]
    pub require_security_level: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub suggestion: Option<String>,
}

fn default_rulepack_version() -> String {
    DEFAULT_RULEPACK_VERSION.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulepackDocument {
    #[serde(default = "default_rulepack_version")]
    pub version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub rules: Vec<CustomRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleViolation {
    pub rule_id: String,
    pub rule_name: String,
    pub severity: RuleSeverity,
    pub table: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleEvalReport {
    pub evaluated_rules: usize,
    pub violations: Vec<RuleViolation>,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub passed: bool,
}

/// Parses and validates a single YAML rulepack document.
pub fn parse_rulepack_yaml(content: &str) -> Result<RulepackDocument, String> {
    if content.trim().is_empty() {
        return Err("rulepack YAML content is empty".to_string());
    }
    let doc: RulepackDocument =
        serde_yaml::from_str(content).map_err(|error| format!("invalid rulepack YAML: {error}"))?;
    if doc.name.trim().is_empty() {
        return Err("rulepack 'name' must not be empty".to_string());
    }
    for (idx, rule) in doc.rules.iter().enumerate() {
        if rule.id.trim().is_empty() {
            return Err(format!("rule at index {idx} has an empty 'id'"));
        }
        if rule.name.trim().is_empty() {
            return Err(format!("rule '{}' has an empty 'name'", rule.id.trim()));
        }
    }
    Ok(doc)
}

fn is_yaml_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"))
}

fn collect_yaml_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|error| {
        format!(
            "failed to read rulepack directory {}: {error}",
            dir.display()
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "failed to read directory entry in {}: {error}",
                dir.display()
            )
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files(&path, out)?;
        } else if path.is_file() && is_yaml_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// Loads one YAML rulepack file or recursively loads all YAML rulepacks in a directory in deterministic order.
pub fn load_rulepack_path(path: &Path) -> Result<Vec<RulepackDocument>, String> {
    if !path.exists() {
        return Err(format!("rulepack path does not exist: {}", path.display()));
    }
    let files = if path.is_file() {
        vec![path.to_path_buf()]
    } else if path.is_dir() {
        let mut collected = Vec::new();
        collect_yaml_files(path, &mut collected)?;
        collected.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
        collected
    } else {
        return Err(format!(
            "rulepack path is neither a file nor a directory: {}",
            path.display()
        ));
    };

    let mut docs = Vec::with_capacity(files.len());
    for file in files {
        let text = fs::read_to_string(&file)
            .map_err(|error| format!("failed to read rulepack {}: {error}", file.display()))?;
        let doc = parse_rulepack_yaml(&text)
            .map_err(|error| format!("failed to load rulepack {}: {error}", file.display()))?;
        docs.push(doc);
    }
    Ok(docs)
}

fn bare_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn clean_non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn violation_message(rule: &CustomRule, default_msg: String) -> String {
    clean_non_empty(rule.message.as_deref())
        .map(str::to_string)
        .unwrap_or(default_msg)
}

fn violation_suggestion(rule: &CustomRule) -> Option<String> {
    clean_non_empty(rule.suggestion.as_deref()).map(str::to_string)
}

fn push_violation(
    out: &mut Vec<RuleViolation>,
    rule: &CustomRule,
    table: &str,
    column: Option<&str>,
    default_msg: String,
) {
    out.push(RuleViolation {
        rule_id: rule.id.trim().to_string(),
        rule_name: rule.name.trim().to_string(),
        severity: rule.severity,
        table: table.to_string(),
        column: column.map(str::to_string),
        message: violation_message(rule, default_msg),
        suggestion: violation_suggestion(rule),
    });
}

fn check_naming_rules(
    out: &mut Vec<RuleViolation>,
    rule: &CustomRule,
    table: &str,
    column: Option<&str>,
    display_label: &str,
    ident: &str,
) {
    let lower = ident.to_ascii_lowercase();
    if let Some(prefix) = clean_non_empty(rule.name_prefix.as_deref()) {
        if !lower.starts_with(&prefix.to_ascii_lowercase()) {
            push_violation(
                out,
                rule,
                table,
                column,
                format!("{display_label} '{ident}' must start with prefix '{prefix}'"),
            );
        }
    }
    if let Some(suffix) = clean_non_empty(rule.name_suffix.as_deref()) {
        if !lower.ends_with(&suffix.to_ascii_lowercase()) {
            push_violation(
                out,
                rule,
                table,
                column,
                format!("{display_label} '{ident}' must end with suffix '{suffix}'"),
            );
        }
    }
    for raw in &rule.forbid_contains {
        if let Some(needle) = clean_non_empty(Some(raw.as_str())) {
            if lower.contains(&needle.to_ascii_lowercase()) {
                push_violation(
                    out,
                    rule,
                    table,
                    column,
                    format!("{display_label} '{ident}' must not contain '{needle}'"),
                );
            }
        }
    }
}

fn evaluate_table_rule(
    out: &mut Vec<RuleViolation>,
    rule: &CustomRule,
    table: &TableMeta,
    governance: Option<&GovernanceDocument>,
) {
    let ident = bare_name(&table.name);
    check_naming_rules(out, rule, &table.name, None, "table", ident);

    if rule.require_comment && clean_non_empty(table.comment.as_deref()).is_none() {
        push_violation(
            out,
            rule,
            &table.name,
            None,
            format!("table '{}' is missing a comment", table.name),
        );
    }

    let table_gov = governance.and_then(|doc| lookup_table_governance(doc, &table.name));
    if rule.require_owner {
        let has_owner = table_gov
            .and_then(|gov| clean_non_empty(gov.owner.as_deref()))
            .is_some();
        if !has_owner {
            push_violation(
                out,
                rule,
                &table.name,
                None,
                format!("table '{}' is missing a governance owner", table.name),
            );
        }
    }

    if rule.require_security_level {
        let col_names: Vec<&str> = table.columns.iter().map(|col| col.name.as_str()).collect();
        if effective_table_security_level(&table.name, &col_names, governance).is_none() {
            push_violation(
                out,
                rule,
                &table.name,
                None,
                format!(
                    "table '{}' is missing a security level classification",
                    table.name
                ),
            );
        }
    }
}

fn evaluate_column_rule(
    out: &mut Vec<RuleViolation>,
    rule: &CustomRule,
    table: &TableMeta,
    column: &ColumnMeta,
    governance: Option<&GovernanceDocument>,
) {
    check_naming_rules(
        out,
        rule,
        &table.name,
        Some(&column.name),
        "column",
        &column.name,
    );

    if rule.require_comment && clean_non_empty(column.comment.as_deref()).is_none() {
        push_violation(
            out,
            rule,
            &table.name,
            Some(&column.name),
            format!(
                "column '{}.{}' is missing a comment",
                table.name, column.name
            ),
        );
    }

    if rule.require_owner || rule.require_security_level {
        let eff = resolve_column_governance(&table.name, &column.name, governance);
        if rule.require_owner && clean_non_empty(eff.owner.as_deref()).is_none() {
            push_violation(
                out,
                rule,
                &table.name,
                Some(&column.name),
                format!(
                    "column '{}.{}' is missing a governance owner on its table",
                    table.name, column.name
                ),
            );
        }
        if rule.require_security_level && eff.security_level.is_none() {
            push_violation(
                out,
                rule,
                &table.name,
                Some(&column.name),
                format!(
                    "column '{}.{}' is missing a security level classification",
                    table.name, column.name
                ),
            );
        }
    }
}

/// Evaluates all rules across the provided rulepacks against a scan snapshot and optional governance document.
pub fn evaluate_rulepacks(
    rulepacks: &[RulepackDocument],
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
) -> RuleEvalReport {
    let rules: Vec<&CustomRule> = rulepacks
        .iter()
        .flat_map(|pack| pack.rules.iter())
        .collect();
    let evaluated_rules = rules.len();

    let mut tables: Vec<&TableMeta> = snapshot.catalog.tables.iter().collect();
    tables.sort_by(|a, b| a.name.cmp(&b.name));

    let mut violations = Vec::new();
    for rule in rules {
        match rule.target {
            RuleTarget::Table => {
                for table in &tables {
                    evaluate_table_rule(&mut violations, rule, table, governance);
                }
            }
            RuleTarget::Column => {
                for table in &tables {
                    let mut columns: Vec<&ColumnMeta> = table.columns.iter().collect();
                    columns.sort_by(|a, b| a.name.cmp(&b.name));
                    for column in columns {
                        evaluate_column_rule(&mut violations, rule, table, column, governance);
                    }
                }
            }
        }
    }

    violations.sort_by(|a, b| {
        a.severity
            .sort_rank()
            .cmp(&b.severity.sort_rank())
            .then_with(|| a.rule_id.cmp(&b.rule_id))
            .then_with(|| a.table.cmp(&b.table))
            .then_with(|| {
                a.column
                    .as_deref()
                    .unwrap_or("")
                    .cmp(b.column.as_deref().unwrap_or(""))
            })
            .then_with(|| a.message.cmp(&b.message))
    });

    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut info_count = 0usize;
    for violation in &violations {
        match violation.severity {
            RuleSeverity::Error => error_count += 1,
            RuleSeverity::Warning => warning_count += 1,
            RuleSeverity::Info => info_count += 1,
        }
    }

    RuleEvalReport {
        evaluated_rules,
        violations,
        error_count,
        warning_count,
        info_count,
        passed: error_count == 0,
    }
}

fn escape_markdown_cell(value: &str) -> String {
    value
        .replace('\r', "")
        .replace('\n', " ")
        .replace('|', "\\|")
}

/// Renders a deterministic Markdown summary suitable for pull request comments.
pub fn render_rule_eval_markdown(report: &RuleEvalReport) -> String {
    let status = if report.passed { "PASSED" } else { "FAILED" };
    let mut out = String::new();
    out.push_str("## Policy Rule Check\n\n");
    out.push_str(&format!("**Status:** {status}\n\n"));
    out.push_str(&format!(
        "- Evaluated rules: {}\n- Errors: {}\n- Warnings: {}\n- Info: {}\n",
        report.evaluated_rules, report.error_count, report.warning_count, report.info_count
    ));

    if report.violations.is_empty() {
        out.push_str("\nNo rule violations found.\n");
        return out;
    }

    out.push_str("\n| Severity | Rule | Target | Message | Suggestion |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for v in &report.violations {
        let target = match v.column.as_deref() {
            Some(col) => format!("{}.{col}", v.table),
            None => v.table.clone(),
        };
        let suggestion = v.suggestion.as_deref().unwrap_or("-");
        out.push_str(&format!(
            "| {} | `{}` | `{}` | {} | {} |\n",
            v.severity.as_str().to_ascii_uppercase(),
            escape_markdown_cell(&v.rule_id),
            escape_markdown_cell(&target),
            escape_markdown_cell(&v.message),
            escape_markdown_cell(suggestion)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use dbcanon_types::governance::{SecurityLevel, TableGovernance};
    use dbcanon_types::Catalog;

    use super::*;

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "analytics.dwd_orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("Order detail".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "order_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: Some("Order identifier".to_string()),
                                primary_key: true,
                                unique: false,
                                comment_source: None,
                            },
                            ColumnMeta {
                                name: "tmp_note".to_string(),
                                data_type: "text".to_string(),
                                nullable: true,
                                comment: None,
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                        ],
                    },
                    TableMeta {
                        name: "legacy_tmp_users".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "user_code".to_string(),
                            data_type: "varchar".to_string(),
                            nullable: false,
                            comment: Some("User code".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-custom-rules-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_rulepack_yaml_validates_required_fields() {
        let yaml = r#"
version: "1"
name: warehouse-standards
description: Core warehouse naming rules
rules:
  - id: tbl-prefix
    name: Require DWD prefix
    severity: error
    target: table
    name_prefix: dwd_
    suggestion: Rename table with dwd_ prefix
"#;
        let doc = parse_rulepack_yaml(yaml).unwrap();
        assert_eq!(doc.name, "warehouse-standards");
        assert_eq!(doc.rules.len(), 1);
        assert_eq!(doc.rules[0].severity, RuleSeverity::Error);
        assert_eq!(doc.rules[0].target, RuleTarget::Table);
        assert_eq!(doc.rules[0].name_prefix.as_deref(), Some("dwd_"));
        assert!(!doc.rules[0].require_comment);

        assert!(parse_rulepack_yaml("   ").is_err());
        assert!(parse_rulepack_yaml("name: ''\nrules: []\n").is_err());
        assert!(parse_rulepack_yaml(
            "name: ok\nrules:\n  - id: ''\n    name: bad\n    target: table\n"
        )
        .is_err());
        assert!(parse_rulepack_yaml(
            "name: ok\nrules:\n  - id: r1\n    name: '  '\n    target: column\n"
        )
        .is_err());
    }

    #[test]
    fn evaluate_rulepacks_checks_naming_and_metadata_requirements() {
        let pack = parse_rulepack_yaml(
            r#"
name: governance-pack
rules:
  - id: tbl-prefix
    name: DWD prefix
    severity: error
    target: table
    name_prefix: dwd_
  - id: tbl-suffix
    name: Orders suffix
    severity: info
    target: table
    name_suffix: _orders
  - id: tbl-forbid
    name: No tmp tables
    severity: warning
    target: table
    forbid_contains:
      - tmp
      - bak
  - id: tbl-comment
    name: Table comment required
    severity: warning
    target: table
    require_comment: true
  - id: tbl-owner
    name: Table owner required
    severity: error
    target: table
    require_owner: true
  - id: tbl-level
    name: Table security level required
    severity: error
    target: table
    require_security_level: true
  - id: col-forbid
    name: No tmp columns
    severity: warning
    target: column
    forbid_contains:
      - tmp
  - id: col-comment
    name: Column comment required
    severity: info
    target: column
    require_comment: true
"#,
        )
        .unwrap();

        let mut gov = GovernanceDocument::default();
        gov.tables.insert(
            "dwd_orders".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L2),
                owner: Some("data-eng".to_string()),
                domain: None,
                tags: Vec::new(),
                columns: BTreeMap::new(),
            },
        );

        let report = evaluate_rulepacks(&[pack], &sample_snapshot(), Some(&gov));
        assert_eq!(report.evaluated_rules, 8);
        assert!(!report.passed);
        assert_eq!(report.error_count, 3);
        assert_eq!(report.warning_count, 3);
        assert_eq!(report.info_count, 2);

        let error_rules: Vec<&str> = report
            .violations
            .iter()
            .filter(|v| v.severity == RuleSeverity::Error)
            .map(|v| v.rule_id.as_str())
            .collect();
        assert_eq!(error_rules, vec!["tbl-level", "tbl-owner", "tbl-prefix"]);
        assert!(report
            .violations
            .iter()
            .all(|v| v.severity != RuleSeverity::Error || v.table == "legacy_tmp_users"));

        assert!(report
            .violations
            .iter()
            .any(|v| v.rule_id == "col-forbid" && v.column.as_deref() == Some("tmp_note")));
        assert!(report
            .violations
            .iter()
            .any(|v| v.rule_id == "col-comment" && v.column.as_deref() == Some("tmp_note")));
    }

    #[test]
    fn evaluate_rulepacks_passes_when_only_warnings_and_info_exist() {
        let pack = parse_rulepack_yaml(
            r#"
name: advisory
rules:
  - id: tbl-comment
    name: Recommend comment
    severity: warning
    target: table
    require_comment: true
  - id: col-comment
    name: Info comment
    severity: info
    target: column
    require_comment: true
"#,
        )
        .unwrap();

        let report = evaluate_rulepacks(&[pack], &sample_snapshot(), None);
        assert!(report.passed);
        assert_eq!(report.error_count, 0);
        assert_eq!(report.warning_count, 1);
        assert_eq!(report.info_count, 1);
    }

    #[test]
    fn evaluate_rulepacks_supports_column_prefix_suffix_owner_and_level() {
        let pack = parse_rulepack_yaml(
            r#"
name: col-standards
rules:
  - id: col-prefix
    name: Prefix id
    severity: error
    target: column
    name_prefix: order_
  - id: col-suffix
    name: Suffix id
    severity: warning
    target: column
    name_suffix: _id
  - id: col-owner
    name: Owner required
    severity: error
    target: column
    require_owner: true
  - id: col-level
    name: Level required
    severity: error
    target: column
    require_security_level: true
    message: Missing classification
    suggestion: Run dbcanon policy set-table
"#,
        )
        .unwrap();

        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "order_id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };

        let report = evaluate_rulepacks(&[pack], &snapshot, None);
        assert!(!report.passed);
        assert_eq!(report.error_count, 2);
        assert_eq!(report.warning_count, 0);
        assert!(report.violations.iter().any(|v| {
            v.rule_id == "col-level"
                && v.message == "Missing classification"
                && v.suggestion.as_deref() == Some("Run dbcanon policy set-table")
        }));
    }

    #[test]
    fn load_rulepack_path_loads_directory_recursively_in_sorted_order() {
        let dir = temp_dir("dir-load");
        let nested = dir.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            dir.join("b.yml"),
            "name: second\nrules:\n  - id: b1\n    name: B\n    target: table\n",
        )
        .unwrap();
        fs::write(
            nested.join("a.yaml"),
            "name: first\nrules:\n  - id: a1\n    name: A\n    target: table\n",
        )
        .unwrap();
        fs::write(dir.join("ignore.txt"), "not yaml").unwrap();

        let docs = load_rulepack_path(&dir).unwrap();
        assert_eq!(docs.len(), 2);
        let names: Vec<&str> = docs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["second", "first"]);

        let single = load_rulepack_path(&nested.join("a.yaml")).unwrap();
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].name, "first");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_rule_eval_markdown_is_deterministic_and_escapes_pipes() {
        let report = RuleEvalReport {
            evaluated_rules: 2,
            violations: vec![RuleViolation {
                rule_id: "r1".to_string(),
                rule_name: "Check".to_string(),
                severity: RuleSeverity::Error,
                table: "orders".to_string(),
                column: Some("note".to_string()),
                message: "bad | value\nline2".to_string(),
                suggestion: Some("fix | now".to_string()),
            }],
            error_count: 1,
            warning_count: 0,
            info_count: 0,
            passed: false,
        };
        let md1 = render_rule_eval_markdown(&report);
        let md2 = render_rule_eval_markdown(&report);
        assert_eq!(md1, md2);
        assert!(md1.contains("**Status:** FAILED"));
        assert!(
            md1.contains("| ERROR | `r1` | `orders.note` | bad \\| value line2 | fix \\| now |")
        );

        let clean = RuleEvalReport {
            evaluated_rules: 2,
            violations: Vec::new(),
            error_count: 0,
            warning_count: 0,
            info_count: 0,
            passed: true,
        };
        let clean_md = render_rule_eval_markdown(&clean);
        assert!(clean_md.contains("**Status:** PASSED"));
        assert!(clean_md.contains("No rule violations found."));
    }
}

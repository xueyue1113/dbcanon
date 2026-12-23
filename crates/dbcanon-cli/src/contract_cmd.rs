use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use dbcanon_core::project::ProjectPaths;
use dbcanon_export::contracts::{render_dbt_schema_yml, render_odcs_bundle};
use dbcanon_types::governance::{lookup_table_governance, GovernanceDocument};
use dbcanon_types::{ColumnMeta, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

use crate::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ContractFormat {
    Odcs,
    Dbt,
    Text,
    Json,
}

#[derive(Debug, Args)]
pub struct ContractArgs {
    #[arg(
        value_name = "PROJECT_DIR",
        help = "Project directory written by scan --project-dir."
    )]
    pub project: String,
    #[arg(
        long,
        value_enum,
        help = "Format: odcs (default) or dbt for export; text (default) or json for --check."
    )]
    pub format: Option<ContractFormat>,
    #[arg(
        long,
        value_name = "PATH",
        help = "Output directory (for odcs) or file path (for dbt). Omit to print to stdout."
    )]
    pub out: Option<String>,
    #[arg(
        long,
        value_name = "NAME",
        default_value = "dbcanon",
        help = "Source or dataset prefix name embedded in exported contracts."
    )]
    pub source_name: String,
    #[arg(
        long,
        value_name = "PATH",
        help = "Validate ODCS v3.0.2 contract YAML file or directory against the project snapshot."
    )]
    pub check: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OdcsContractDoc {
    #[serde(default, rename = "apiVersion")]
    pub api_version: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub description: Option<OdcsDescriptionDoc>,
    #[serde(default)]
    pub team: Vec<OdcsTeamMemberDoc>,
    #[serde(default)]
    pub schema: Vec<OdcsSchemaObjectDoc>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum OdcsDescriptionDoc {
    Text(String),
    Object {
        #[serde(default)]
        purpose: Option<String>,
    },
}

impl OdcsDescriptionDoc {
    fn non_empty_text(&self) -> Option<&str> {
        let raw = match self {
            Self::Text(text) => Some(text.as_str()),
            Self::Object { purpose } => purpose.as_deref(),
        };
        raw.map(str::trim).filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OdcsTeamMemberDoc {
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

impl OdcsTeamMemberDoc {
    fn identifier(&self) -> Option<&str> {
        self.username
            .as_deref()
            .or(self.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OdcsSchemaObjectDoc {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "physicalType")]
    pub physical_type: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub properties: Vec<OdcsPropertyDoc>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OdcsPropertyDoc {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "logicalType")]
    pub logical_type: Option<String>,
    #[serde(default, rename = "physicalType")]
    pub physical_type: Option<String>,
    #[serde(default)]
    pub required: Option<bool>,
    #[serde(default, rename = "primaryKey")]
    pub primary_key: Option<bool>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractViolation {
    pub file: String,
    pub table: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub kind: String,
    pub severity: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractCheckReport {
    pub checked_files: usize,
    pub violations: Vec<ContractViolation>,
    pub breaking_count: usize,
    pub warning_count: usize,
    pub passed: bool,
}

pub fn contract_command(args: &ContractArgs) -> CliResult {
    let paths = ProjectPaths::new(args.project.trim());
    if !paths.has_snapshot() {
        return Err(format!(
            "no scan snapshot in project {}; run scan --project-dir first",
            paths.root.display()
        )
        .into());
    }
    let snapshot = paths.annotated_snapshot()?;
    let governance = paths.load_governance().ok();

    if let Some(check_path) = args.check.as_deref() {
        let output_format = match args.format.unwrap_or(ContractFormat::Text) {
            ContractFormat::Text => ContractFormat::Text,
            ContractFormat::Json => ContractFormat::Json,
            ContractFormat::Odcs | ContractFormat::Dbt => {
                return Err(
                    "--format odcs/dbt is not supported with --check; use text or json".into(),
                );
            }
        };
        let files = collect_contract_files(Path::new(check_path.trim()))?;
        let report = check_contracts(&files, &snapshot, governance.as_ref())?;
        match output_format {
            ContractFormat::Json => {
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
            _ => {
                print!("{}", render_contract_check_text(&report));
            }
        }
        if report.breaking_count > 0 {
            return Err(format!(
                "contract check failed with {} breaking violation(s)",
                report.breaking_count
            )
            .into());
        }
        return Ok(());
    }

    let export_format = match args.format.unwrap_or(ContractFormat::Odcs) {
        ContractFormat::Odcs => ContractFormat::Odcs,
        ContractFormat::Dbt => ContractFormat::Dbt,
        ContractFormat::Text | ContractFormat::Json => {
            return Err(
                "--format text/json is only supported with --check; use odcs or dbt".into(),
            );
        }
    };

    match export_format {
        ContractFormat::Dbt => {
            let yaml = render_dbt_schema_yml(&snapshot, governance.as_ref(), &args.source_name)?;
            if let Some(out_path) = args.out.as_deref() {
                let target = PathBuf::from(out_path);
                if let Some(parent) = target.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                fs::write(&target, yaml)?;
                println!("wrote dbt schema.yml -> {}", target.display());
            } else {
                print!("{yaml}");
            }
        }
        ContractFormat::Odcs => {
            let bundle = render_odcs_bundle(&snapshot, governance.as_ref(), &args.source_name)?;
            if let Some(out_dir) = args.out.as_deref() {
                let dir = PathBuf::from(out_dir);
                fs::create_dir_all(&dir)?;
                for (filename, yaml) in &bundle {
                    fs::write(dir.join(filename), yaml)?;
                }
                println!(
                    "wrote {} ODCS v3.0.2 data contracts -> {}",
                    bundle.len(),
                    dir.display()
                );
            } else {
                for (filename, yaml) in &bundle {
                    println!("# --- {filename} ---");
                    print!("{yaml}");
                }
            }
        }
        ContractFormat::Text | ContractFormat::Json => unreachable!(),
    }
    Ok(())
}

pub fn parse_odcs_contract(yaml: &str) -> Result<OdcsContractDoc, String> {
    serde_yaml::from_str::<OdcsContractDoc>(yaml)
        .map_err(|err| format!("failed to parse ODCS YAML: {err}"))
}

pub fn collect_contract_files(path: &Path) -> Result<Vec<PathBuf>, String> {
    if !path.exists() {
        return Err(format!("contract path not found: {}", path.display()));
    }
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut files = Vec::new();
    collect_yaml_recursive(path, &mut files)?;
    files.sort();
    if files.is_empty() {
        return Err(format!(
            "no ODCS YAML contract files (.yaml/.yml) found in {}",
            path.display()
        ));
    }
    Ok(files)
}

fn collect_yaml_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|err| format!("failed to read directory {}: {err}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_recursive(&path, out)?;
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if lower == "yaml" || lower == "yml" {
                out.push(path);
            }
        }
    }
    Ok(())
}

pub fn check_contracts(
    files: &[PathBuf],
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
) -> Result<ContractCheckReport, String> {
    let mut violations = Vec::new();
    for file in files {
        let text = fs::read_to_string(file)
            .map_err(|err| format!("failed to read contract {}: {err}", file.display()))?;
        let doc = parse_odcs_contract(&text).map_err(|err| format!("{}: {err}", file.display()))?;
        let label = file.display().to_string();
        violations.extend(check_contract_against_snapshot(
            &label, &doc, snapshot, governance,
        ));
    }
    let breaking_count = violations
        .iter()
        .filter(|v| v.severity == "breaking")
        .count();
    let warning_count = violations
        .iter()
        .filter(|v| v.severity == "warning")
        .count();
    Ok(ContractCheckReport {
        checked_files: files.len(),
        violations,
        breaking_count,
        warning_count,
        passed: breaking_count == 0,
    })
}

pub fn check_contract_against_snapshot(
    file_label: &str,
    contract: &OdcsContractDoc,
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
) -> Vec<ContractViolation> {
    let mut violations = Vec::new();
    let fallback_name = contract.name.as_deref().map(str::trim).unwrap_or_default();

    let owned_fallback;
    let schemas: &[OdcsSchemaObjectDoc] = if contract.schema.is_empty() {
        if fallback_name.is_empty() {
            return violations;
        }
        owned_fallback = [OdcsSchemaObjectDoc {
            name: fallback_name.to_string(),
            physical_type: None,
            description: contract
                .description
                .as_ref()
                .and_then(OdcsDescriptionDoc::non_empty_text)
                .map(str::to_string),
            properties: Vec::new(),
        }];
        &owned_fallback
    } else {
        &contract.schema
    };

    for schema_obj in schemas {
        let table_name = if schema_obj.name.trim().is_empty() {
            fallback_name
        } else {
            schema_obj.name.trim()
        };
        if table_name.is_empty() {
            continue;
        }
        let Some(table) = find_table(&snapshot.catalog.tables, table_name) else {
            violations.push(ContractViolation {
                file: file_label.to_string(),
                table: table_name.to_string(),
                column: None,
                kind: "missing_table".to_string(),
                severity: "breaking".to_string(),
                message: format!(
                    "table '{table_name}' defined in contract is missing from snapshot"
                ),
                expected: Some(table_name.to_string()),
                actual: None,
            });
            continue;
        };

        let table_desc_required = schema_obj
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                contract
                    .description
                    .as_ref()
                    .and_then(OdcsDescriptionDoc::non_empty_text)
            })
            .is_some();
        let actual_table_comment = table
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if table_desc_required && actual_table_comment.is_none() {
            violations.push(ContractViolation {
                file: file_label.to_string(),
                table: table.name.clone(),
                column: None,
                kind: "missing_description".to_string(),
                severity: "warning".to_string(),
                message: format!(
                    "table '{}' requires a description per contract, but snapshot comment is empty",
                    table.name
                ),
                expected: Some("non-empty description".to_string()),
                actual: None,
            });
        }

        check_owner_alignment(
            file_label,
            contract,
            &table.name,
            governance,
            &mut violations,
        );

        for prop in &schema_obj.properties {
            let prop_name = prop.name.trim();
            if prop_name.is_empty() {
                continue;
            }
            let Some(column) = find_column(&table.columns, prop_name) else {
                violations.push(ContractViolation {
                    file: file_label.to_string(),
                    table: table.name.clone(),
                    column: Some(prop_name.to_string()),
                    kind: "missing_column".to_string(),
                    severity: "breaking".to_string(),
                    message: format!(
                        "column '{}.{prop_name}' defined in contract is missing from snapshot",
                        table.name
                    ),
                    expected: Some(prop_name.to_string()),
                    actual: None,
                });
                continue;
            };

            check_column_type(file_label, &table.name, prop, column, &mut violations);

            let col_desc_required = prop
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some();
            let actual_col_comment = column
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if col_desc_required && actual_col_comment.is_none() {
                violations.push(ContractViolation {
                    file: file_label.to_string(),
                    table: table.name.clone(),
                    column: Some(column.name.clone()),
                    kind: "missing_description".to_string(),
                    severity: "warning".to_string(),
                    message: format!(
                        "column '{}.{}' requires a description per contract, but snapshot comment is empty",
                        table.name, column.name
                    ),
                    expected: Some("non-empty description".to_string()),
                    actual: None,
                });
            }
        }
    }

    violations
}

fn check_owner_alignment(
    file_label: &str,
    contract: &OdcsContractDoc,
    table_name: &str,
    governance: Option<&GovernanceDocument>,
    violations: &mut Vec<ContractViolation>,
) {
    let Some(gov) = governance else {
        return;
    };
    let Some(table_gov) = lookup_table_governance(gov, table_name) else {
        return;
    };
    let Some(gov_owner) = table_gov
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    let contract_owners: Vec<&str> = contract
        .team
        .iter()
        .filter(|member| {
            member
                .role
                .as_deref()
                .map(|r| r.to_ascii_lowercase().contains("owner"))
                .unwrap_or(true)
        })
        .filter_map(OdcsTeamMemberDoc::identifier)
        .collect();
    if contract_owners.is_empty() {
        return;
    }
    if !contract_owners
        .iter()
        .any(|owner| owner.eq_ignore_ascii_case(gov_owner))
    {
        violations.push(ContractViolation {
            file: file_label.to_string(),
            table: table_name.to_string(),
            column: None,
            kind: "owner_mismatch".to_string(),
            severity: "warning".to_string(),
            message: format!(
                "table '{table_name}' owner in governance ('{gov_owner}') does not match contract team ({})",
                contract_owners.join(", ")
            ),
            expected: Some(contract_owners.join(", ")),
            actual: Some(gov_owner.to_string()),
        });
    }
}

fn check_column_type(
    file_label: &str,
    table_name: &str,
    prop: &OdcsPropertyDoc,
    column: &ColumnMeta,
    violations: &mut Vec<ContractViolation>,
) {
    let expected_phys = prop
        .physical_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let expected_logic = prop
        .logical_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let actual_type = column.data_type.trim();

    if let Some(phys) = expected_phys {
        let norm_expected = normalize_physical_type(phys);
        let norm_actual = normalize_physical_type(actual_type);
        if norm_expected == norm_actual {
            return;
        }
        let expected_family = logical_type_family(phys);
        let actual_family = logical_type_family(actual_type);
        let severity = if expected_family == actual_family {
            "warning"
        } else {
            "breaking"
        };
        violations.push(ContractViolation {
            file: file_label.to_string(),
            table: table_name.to_string(),
            column: Some(column.name.clone()),
            kind: "type_mismatch".to_string(),
            severity: severity.to_string(),
            message: format!(
                "column '{}.{}' type mismatch: contract expects '{phys}', snapshot has '{actual_type}'",
                table_name, column.name
            ),
            expected: Some(phys.to_string()),
            actual: Some(actual_type.to_string()),
        });
        return;
    }

    if let Some(logic) = expected_logic {
        let expected_family = logical_type_family(logic);
        let actual_family = logical_type_family(actual_type);
        if expected_family != actual_family {
            violations.push(ContractViolation {
                file: file_label.to_string(),
                table: table_name.to_string(),
                column: Some(column.name.clone()),
                kind: "type_mismatch".to_string(),
                severity: "breaking".to_string(),
                message: format!(
                    "column '{}.{}' logical type mismatch: contract expects '{logic}', snapshot has '{actual_type}'",
                    table_name, column.name
                ),
                expected: Some(logic.to_string()),
                actual: Some(actual_type.to_string()),
            });
        }
    }
}

fn find_table<'a>(tables: &'a [TableMeta], name: &str) -> Option<&'a TableMeta> {
    if let Some(exact) = tables.iter().find(|t| t.name == name) {
        return Some(exact);
    }
    if let Some(ci) = tables.iter().find(|t| t.name.eq_ignore_ascii_case(name)) {
        return Some(ci);
    }
    if !name.contains('.') {
        let mut matches = tables.iter().filter(|t| {
            t.name
                .rsplit('.')
                .next()
                .map(|bare| bare.eq_ignore_ascii_case(name))
                .unwrap_or(false)
        });
        if let Some(first) = matches.next() {
            if matches.next().is_none() {
                return Some(first);
            }
        }
    }
    None
}

fn find_column<'a>(columns: &'a [ColumnMeta], name: &str) -> Option<&'a ColumnMeta> {
    columns
        .iter()
        .find(|c| c.name == name)
        .or_else(|| columns.iter().find(|c| c.name.eq_ignore_ascii_case(name)))
}

fn unwrap_wrapper_type(raw: &str) -> String {
    let mut current = raw.trim().to_ascii_lowercase();
    loop {
        let trimmed = current.trim();
        let next = trimmed
            .strip_prefix("nullable(")
            .and_then(|s| s.strip_suffix(')'))
            .or_else(|| {
                trimmed
                    .strip_prefix("lowcardinality(")
                    .and_then(|s| s.strip_suffix(')'))
            });
        match next {
            Some(inner) => current = inner.trim().to_string(),
            None => return trimmed.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }
}

pub fn normalize_physical_type(raw: &str) -> String {
    let unwrapped = unwrap_wrapper_type(raw);
    let cleaned = unwrapped
        .strip_suffix(" unsigned")
        .unwrap_or(unwrapped.as_str())
        .trim();
    let (base_raw, args_raw) = match cleaned.split_once('(') {
        Some((base, rest)) => (
            base.trim(),
            rest.strip_suffix(')')
                .map(|inner| {
                    inner
                        .chars()
                        .filter(|ch| !ch.is_whitespace())
                        .collect::<String>()
                })
                .filter(|s| !s.is_empty()),
        ),
        None => (cleaned, None),
    };

    let (base, drop_width) = match base_raw {
        "bool" | "boolean" => ("boolean", true),
        "tinyint" | "int1" => ("tinyint", true),
        "smallint" | "int2" | "smallserial" => ("smallint", true),
        "mediumint" => ("mediumint", true),
        "int" | "int4" | "integer" | "serial" | "int32" => ("int", true),
        "bigint" | "int8" | "bigserial" | "int64" => ("bigint", true),
        "float" | "float32" => ("float", false),
        "real" | "float4" => ("real", false),
        "double" | "double precision" | "float8" | "float64" => ("double", false),
        "decimal" | "numeric" | "dec" | "fixed" => ("decimal", false),
        "character varying" | "varchar" | "varchar2" | "nvarchar" | "nvarchar2" => {
            ("varchar", false)
        }
        "character" | "char" | "nchar" => ("char", false),
        "text" | "string" | "tinytext" | "mediumtext" | "longtext" | "clob" => ("text", true),
        "datetime" | "datetime2" | "smalldatetime" => ("datetime", false),
        "timestamp with time zone" | "timestamptz" => ("timestamptz", false),
        "timestamp without time zone" | "timestamp" => ("timestamp", false),
        "json" => ("json", true),
        "jsonb" => ("jsonb", true),
        "bytea" | "blob" | "bytes" => ("bytes", true),
        other => (other, false),
    };

    if drop_width {
        base.to_string()
    } else if let Some(args) = args_raw {
        format!("{base}({args})")
    } else {
        base.to_string()
    }
}

pub fn logical_type_family(raw: &str) -> &'static str {
    let lowered = unwrap_wrapper_type(raw);
    if lowered.contains("bool") || lowered == "bit" {
        return "boolean";
    }
    if lowered.contains("date") || lowered.contains("time") {
        return "date";
    }
    if lowered.contains("array") || lowered.starts_with("list") {
        return "array";
    }
    if lowered.contains("json")
        || lowered.contains("map")
        || lowered.contains("struct")
        || lowered == "object"
        || lowered == "record"
    {
        return "object";
    }
    if lowered.contains("blob")
        || lowered.contains("binary")
        || lowered.contains("bytea")
        || lowered == "bytes"
    {
        return "bytes";
    }
    if lowered.contains("int") || lowered.contains("serial") || lowered == "long" {
        return "integer";
    }
    if lowered.contains("float")
        || lowered.contains("double")
        || lowered.contains("decimal")
        || lowered.contains("numeric")
        || lowered == "real"
        || lowered == "number"
        || lowered == "dec"
        || lowered == "fixed"
    {
        return "number";
    }
    "string"
}

pub fn render_contract_check_text(report: &ContractCheckReport) -> String {
    let mut out = String::new();
    let status = if report.passed { "PASSED" } else { "FAILED" };
    out.push_str(&format!(
        "Contract check {status}: {} file(s), {} breaking, {} warning(s)\n",
        report.checked_files, report.breaking_count, report.warning_count
    ));
    for violation in &report.violations {
        let level = if violation.severity == "breaking" {
            "BREAKING"
        } else {
            "WARN"
        };
        let target = match violation.column.as_deref() {
            Some(col) => format!("{}.{}", violation.table, col),
            None => violation.table.clone(),
        };
        out.push_str(&format!(
            "  [{level}] {} ({}): {} [{}]\n",
            violation.kind, target, violation.message, violation.file
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_export::contracts::render_odcs_contract_yaml;
    use dbcanon_types::{Catalog, DriverKind};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-contract-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn make_col(
        name: &str,
        ty: &str,
        nullable: bool,
        pk: bool,
        comment: Option<&str>,
    ) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: ty.to_string(),
            nullable,
            comment: comment.map(str::to_string),
            primary_key: pk,
            unique: false,
            comment_source: None,
        }
    }

    fn make_snapshot(tables: Vec<TableMeta>) -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables,
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn compliant_odcs_contract_passes_with_zero_violations() {
        let table = TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: Some("Order header table".to_string()),
            columns: vec![
                make_col("id", "BIGINT", false, true, Some("Order ID")),
                make_col(
                    "amount",
                    "DECIMAL(12, 2)",
                    false,
                    false,
                    Some("Total amount"),
                ),
                make_col("note", "TEXT", true, false, None),
            ],
        };
        let yaml = render_odcs_contract_yaml(&table, None, "acme").unwrap();
        let doc = parse_odcs_contract(&yaml).unwrap();
        let snapshot = make_snapshot(vec![table]);

        let violations = check_contract_against_snapshot("orders.odcs.yaml", &doc, &snapshot, None);
        assert!(
            violations.is_empty(),
            "unexpected violations: {violations:?}"
        );
    }

    #[test]
    fn missing_table_and_missing_column_trigger_breaking_violations() {
        let yaml = r#"
apiVersion: v3.0.2
kind: DataContract
id: acme-orders
name: orders
schema:
  - name: orders
    physicalType: table
    properties:
      - name: id
        logicalType: integer
        physicalType: BIGINT
        required: true
        primaryKey: true
        description: Order ID
      - name: tenant_id
        logicalType: string
        physicalType: VARCHAR(64)
        required: true
  - name: payments
    physicalType: table
    properties:
      - name: id
        logicalType: integer
        physicalType: BIGINT
"#;
        let doc = parse_odcs_contract(yaml).unwrap();
        let snapshot = make_snapshot(vec![TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![make_col("id", "bigint", false, true, None)],
        }]);

        let root = temp_dir("breaking");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("orders.odcs.yaml");
        fs::write(&file, yaml).unwrap();

        let report = check_contracts(&[file], &snapshot, None).unwrap();
        assert!(!report.passed);
        assert_eq!(report.checked_files, 1);
        assert_eq!(report.breaking_count, 2);
        assert_eq!(report.warning_count, 1);
        assert!(report
            .violations
            .iter()
            .any(|v| v.kind == "missing_column" && v.severity == "breaking"));
        assert!(report
            .violations
            .iter()
            .any(|v| v.kind == "missing_table" && v.severity == "breaking"));
        assert!(report
            .violations
            .iter()
            .any(|v| v.kind == "missing_description" && v.severity == "warning"));
        assert!(!doc.schema.is_empty());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn type_normalization_handles_case_and_aliases() {
        assert_eq!(
            normalize_physical_type("INT"),
            normalize_physical_type("integer")
        );
        assert_eq!(
            normalize_physical_type("INT4"),
            normalize_physical_type("INT(11)")
        );
        assert_eq!(
            normalize_physical_type("BIGINT"),
            normalize_physical_type("int8")
        );
        assert_eq!(
            normalize_physical_type("DECIMAL(10, 2)"),
            normalize_physical_type("numeric(10,2)")
        );
        assert_eq!(
            normalize_physical_type("CHARACTER VARYING(64)"),
            normalize_physical_type("varchar(64)")
        );
        assert_eq!(
            normalize_physical_type("BOOL"),
            normalize_physical_type("boolean")
        );
        assert_eq!(
            normalize_physical_type("TEXT"),
            normalize_physical_type("string")
        );
        assert_eq!(
            normalize_physical_type("Nullable(Int64)"),
            normalize_physical_type("bigint")
        );

        let yaml = r#"
apiVersion: v3.0.2
kind: DataContract
name: users
schema:
  - name: users
    properties:
      - name: id
        logicalType: integer
        physicalType: INTEGER
      - name: active
        logicalType: boolean
        physicalType: BOOL
      - name: score
        logicalType: number
        physicalType: DECIMAL(10, 2)
      - name: email
        logicalType: string
        physicalType: TEXT
      - name: age
        logicalType: integer
        physicalType: INT
      - name: flag
        logicalType: boolean
        physicalType: BOOLEAN
"#;
        let doc = parse_odcs_contract(yaml).unwrap();
        let snapshot = make_snapshot(vec![TableMeta {
            name: "users".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                make_col("id", "int4", false, true, None),
                make_col("active", "boolean", false, false, None),
                make_col("score", "numeric(10,2)", true, false, None),
                make_col("email", "string", true, false, None),
                make_col("age", "BIGINT", true, false, None),
                make_col("flag", "VARCHAR(16)", true, false, None),
            ],
        }]);

        let violations = check_contract_against_snapshot("users.odcs.yaml", &doc, &snapshot, None);
        assert_eq!(violations.len(), 2, "unexpected violations: {violations:?}");
        assert!(violations.iter().any(|v| v.column.as_deref() == Some("age")
            && v.kind == "type_mismatch"
            && v.severity == "warning"));
        assert!(violations
            .iter()
            .any(|v| v.column.as_deref() == Some("flag")
                && v.kind == "type_mismatch"
                && v.severity == "breaking"));
    }

    #[test]
    fn contract_command_check_fails_with_nonzero_error_on_breaking_violation() {
        let root = temp_dir("cmd-check");
        let paths = ProjectPaths::new(&root);
        let snap = make_snapshot(vec![TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![make_col("id", "BIGINT", false, true, None)],
        }]);
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snap,
                &StoredSqlDocuments::default(),
            )
            .unwrap();

        let contract_dir = root.join("contracts");
        fs::create_dir_all(&contract_dir).unwrap();
        let contract_file = contract_dir.join("orders.odcs.yaml");
        fs::write(
            &contract_file,
            "apiVersion: v3.0.2\nkind: DataContract\nname: orders\nschema:\n  - name: orders\n    properties:\n      - name: id\n        physicalType: bigint\n      - name: missing_col\n        physicalType: text\n",
        )
        .unwrap();

        let err = contract_command(&ContractArgs {
            project: root.to_string_lossy().into_owned(),
            format: Some(ContractFormat::Json),
            out: None,
            source_name: "dbcanon".to_string(),
            check: Some(contract_dir.to_string_lossy().into_owned()),
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains("1 breaking violation"), "{err}");

        fs::remove_dir_all(&root).unwrap();
    }
}

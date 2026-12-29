use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use dbcanon_core::lineage::scale::{
    build_catalog_lineage_overview, extract_ego_lineage, EgoDirection, EgoLineageOptions,
};
use dbcanon_export::ai_kb::AiKbChunk;
use dbcanon_sql::check_readonly_sql;
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::governance::{
    lookup_table_governance, resolve_column_governance, MaskPolicy, PiiState, SecurityLevel,
};
use dbcanon_types::schema::SchemaTable;
use dbcanon_types::ForeignKey;
use serde::Serialize;
use serde_json::{json, Map, Value};

use super::protocol::{jsonrpc_error, tool_result_ok, ERR_INVALID_PARAMS};
use super::*;

const DEFAULT_MAX_HOPS: usize = 3;
const MAX_ALLOWED_HOPS: usize = 5;

#[derive(Debug, Clone, Serialize)]
pub(super) struct GovernanceFinding {
    severity: &'static str,
    rule: &'static str,
    target: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    recommended_mask_policy: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
struct JoinEdgeStep {
    from_table: String,
    from_column: String,
    to_table: String,
    to_column: String,
    source: &'static str,
    join_sql: String,
}

impl<'a> McpServer<'a> {
    pub(super) fn table_governance_json(&self, table: &SchemaTable) -> Value {
        let gov = &self.context.governance;
        let table_gov = lookup_table_governance(gov, &table.name);
        let mut max_level = table_gov
            .and_then(|t| t.security_level)
            .unwrap_or(SecurityLevel::L2);
        let mut columns = Vec::with_capacity(table.columns.len());
        for col in &table.columns {
            let eff = resolve_column_governance(&table.name, &col.name, Some(gov));
            let col_level = eff.security_level.unwrap_or(SecurityLevel::L2);
            if col_level > max_level {
                max_level = col_level;
            }
            columns.push(json!({
                "name": col.name,
                "security_level": col_level.as_str(),
                "pii_state": eff.pii_state.map(|s| s.as_str()),
                "pii_category": eff.pii_category.map(|c| c.as_str()),
                "mask_policy": eff.mask_policy.as_str(),
            }));
        }
        json!({
            "security_level": max_level.as_str(),
            "owner": table_gov.and_then(|t| t.owner.clone()),
            "domain": table_gov.and_then(|t| t.domain.clone()),
            "tags": table_gov.map(|t| t.tags.clone()).unwrap_or_default(),
            "columns": columns,
        })
    }

    pub(super) fn call_lint_sql_governance(
        &self,
        req_id: Value,
        args: &Map<String, Value>,
    ) -> Value {
        let sql = match args.get("sql").and_then(Value::as_str).map(str::trim) {
            Some(text) if !text.is_empty() => text,
            _ => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'sql' must be a non-empty string".to_string(),
                );
            }
        };
        let dialect = match args.get("dialect").and_then(Value::as_str) {
            Some(name) if !name.trim().is_empty() => match SqlDialect::from_name(name) {
                Ok(parsed) => parsed,
                Err(error) => return jsonrpc_error(req_id, ERR_INVALID_PARAMS, error),
            },
            _ => self
                .readonly
                .as_ref()
                .map(|engine| engine.dialect)
                .unwrap_or(SqlDialect::Generic),
        };

        let mut findings: Vec<GovernanceFinding> = Vec::new();
        let readonly_ok = match check_readonly_sql(sql, dialect) {
            Ok(_) => true,
            Err(reason) => {
                findings.push(GovernanceFinding {
                    severity: "high",
                    rule: "readonly_violation",
                    target: "sql".to_string(),
                    message: format!("SQL failed read-only safety validation: {reason}"),
                    recommended_mask_policy: None,
                });
                false
            }
        };

        let tokens = extract_sql_identifiers(sql);
        let sql_lower = sql.to_ascii_lowercase();
        let where_tokens = sql_lower
            .split_once("where")
            .map(|(_, after_where)| extract_sql_identifiers(after_where))
            .unwrap_or_default();
        let selects_star = contains_select_star(sql);
        let gov = &self.context.governance;
        let mut referenced_tables: Vec<String> = Vec::new();

        for table in &self.context.tables {
            let bare = table
                .name
                .rsplit_once('.')
                .map(|(_, right)| right)
                .unwrap_or(&table.name);
            if !tokens.contains(&table.name.to_ascii_lowercase())
                && !tokens.contains(&bare.to_ascii_lowercase())
            {
                continue;
            }
            referenced_tables.push(table.name.clone());

            if table.temporary {
                findings.push(GovernanceFinding {
                    severity: "medium",
                    rule: "temporary_table_access",
                    target: table.name.clone(),
                    message: format!(
                        "Table '{}' is marked temporary/backup and should not be used for production metrics.",
                        table.name
                    ),
                    recommended_mask_policy: None,
                });
            }

            let table_gov = lookup_table_governance(gov, &table.name);
            let mut max_level = table_gov
                .and_then(|t| t.security_level)
                .unwrap_or(SecurityLevel::L2);

            for col in &table.columns {
                let eff = resolve_column_governance(&table.name, &col.name, Some(gov));
                let col_level = eff.security_level.unwrap_or(SecurityLevel::L2);
                if col_level > max_level {
                    max_level = col_level;
                }
                let col_touched = selects_star || tokens.contains(&col.name.to_ascii_lowercase());
                if !col_touched {
                    continue;
                }
                if let Some(pii_state @ (PiiState::Confirmed | PiiState::Suspected)) = eff.pii_state
                {
                    let severity =
                        if col_level == SecurityLevel::L4 || pii_state == PiiState::Confirmed {
                            "high"
                        } else {
                            "medium"
                        };
                    findings.push(GovernanceFinding {
                        severity,
                        rule: "pii_column_access",
                        target: format!("{}.{}", table.name, col.name),
                        message: format!(
                            "Column '{}.{}' has security level {} and PII state '{}' ({}); apply '{}' masking or omit from raw output.",
                            table.name,
                            col.name,
                            col_level.as_str(),
                            pii_state.as_str(),
                            eff.pii_category.map(|c| c.as_str()).unwrap_or("pii"),
                            eff.mask_policy.as_str()
                        ),
                        recommended_mask_policy: (eff.mask_policy != MaskPolicy::None)
                            .then_some(eff.mask_policy.as_str()),
                    });
                } else if matches!(col_level, SecurityLevel::L3 | SecurityLevel::L4) {
                    findings.push(GovernanceFinding {
                        severity: if col_level == SecurityLevel::L4 {
                            "high"
                        } else {
                            "medium"
                        },
                        rule: "sensitive_column_access",
                        target: format!("{}.{}", table.name, col.name),
                        message: format!(
                            "Column '{}.{}' is classified {}; avoid exposing unaggregated values.",
                            table.name,
                            col.name,
                            col_level.as_str()
                        ),
                        recommended_mask_policy: (eff.mask_policy != MaskPolicy::None)
                            .then_some(eff.mask_policy.as_str()),
                    });
                }
            }

            if matches!(max_level, SecurityLevel::L3 | SecurityLevel::L4) {
                let has_owner = table_gov
                    .and_then(|t| t.owner.as_deref())
                    .is_some_and(|owner| !owner.trim().is_empty());
                if !has_owner {
                    findings.push(GovernanceFinding {
                        severity: "low",
                        rule: "unowned_sensitive_table",
                        target: table.name.clone(),
                        message: format!(
                            "Sensitive table '{}' ({}) has no assigned Data Owner in governance.yaml.",
                            table.name,
                            max_level.as_str()
                        ),
                        recommended_mask_policy: None,
                    });
                }
            }

            if selects_star && table.columns.len() >= 20 {
                findings.push(GovernanceFinding {
                    severity: "medium",
                    rule: "select_star_on_wide_table",
                    target: table.name.clone(),
                    message: format!(
                        "Table '{}' has {} columns; avoid SELECT * and project only required columns.",
                        table.name,
                        table.columns.len()
                    ),
                    recommended_mask_policy: None,
                });
            }

            let soft_delete_cols: Vec<&str> = table
                .columns
                .iter()
                .map(|c| c.name.as_str())
                .filter(|name| {
                    let low = name.to_ascii_lowercase();
                    low == "is_deleted" || low == "deleted_at" || low == "is_active"
                })
                .collect();
            for sd_col in soft_delete_cols {
                if !where_tokens.contains(&sd_col.to_ascii_lowercase()) {
                    findings.push(GovernanceFinding {
                        severity: "medium",
                        rule: "missing_soft_delete_filter",
                        target: format!("{}.{}", table.name, sd_col),
                        message: format!(
                            "Table '{}' has soft-delete/status guard column '{}', which is not referenced in this SQL.",
                            table.name, sd_col
                        ),
                        recommended_mask_policy: None,
                    });
                }
            }
        }

        if tokens.contains("join") && referenced_tables.len() >= 2 {
            let no_pk_tables: Vec<String> = self
                .context
                .tables
                .iter()
                .filter(|t| referenced_tables.contains(&t.name) && t.primary_key.is_empty())
                .map(|t| t.name.clone())
                .collect();
            if !no_pk_tables.is_empty() {
                findings.push(GovernanceFinding {
                    severity: "low",
                    rule: "fanout_join_risk",
                    target: no_pk_tables.join(", "),
                    message: format!(
                        "JOIN involves table(s) without a declared PRIMARY KEY ({}); verify join key cardinality to prevent fan-out duplication.",
                        no_pk_tables.join(", ")
                    ),
                    recommended_mask_policy: None,
                });
            }
        }

        let has_blocking = !readonly_ok || findings.iter().any(|f| f.severity == "high");
        let payload = json!({
            "safe_for_ai_execution": !has_blocking,
            "readonly_ok": readonly_ok,
            "dialect": dialect.as_str(),
            "referenced_tables": referenced_tables,
            "finding_count": findings.len(),
            "findings": findings,
        });
        tool_result_ok(req_id, &payload)
    }

    pub(super) fn call_find_join_path(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let from_raw = match args
            .get("from_table")
            .and_then(Value::as_str)
            .map(str::trim)
        {
            Some(text) if !text.is_empty() => text,
            _ => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'from_table' must be a non-empty string".to_string(),
                );
            }
        };
        let to_raw = match args.get("to_table").and_then(Value::as_str).map(str::trim) {
            Some(text) if !text.is_empty() => text,
            _ => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'to_table' must be a non-empty string".to_string(),
                );
            }
        };
        let max_hops = match args.get("max_hops") {
            None | Some(Value::Null) => DEFAULT_MAX_HOPS,
            Some(Value::Number(num)) => {
                match num.as_u64() {
                    Some(v) if (1..=MAX_ALLOWED_HOPS as u64).contains(&v) => v as usize,
                    _ => {
                        return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        format!("Invalid params: 'max_hops' must be between 1 and {MAX_ALLOWED_HOPS}"),
                    );
                    }
                }
            }
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'max_hops' must be an integer".to_string(),
                );
            }
        };

        let Some(from_table) = resolve_table_name(&self.context.tables, from_raw) else {
            return tool_result_ok(
                req_id,
                &json!({
                    "found": false,
                    "reason": format!("from_table not found: {from_raw}"),
                    "steps": [],
                }),
            );
        };
        let Some(to_table) = resolve_table_name(&self.context.tables, to_raw) else {
            return tool_result_ok(
                req_id,
                &json!({
                    "found": false,
                    "reason": format!("to_table not found: {to_raw}"),
                    "steps": [],
                }),
            );
        };

        if from_table == to_table {
            return tool_result_ok(
                req_id,
                &json!({
                    "found": true,
                    "from_table": from_table,
                    "to_table": to_table,
                    "hops": 0,
                    "steps": [],
                    "suggested_join_clause": format!("FROM {from_table}"),
                }),
            );
        }

        let graph = build_join_graph(&self.context.tables, &self.context.foreign_keys);
        let path = bfs_shortest_path(&graph, &from_table, &to_table, max_hops);

        match path {
            Some(steps) => {
                let mut clause = format!("FROM {from_table}");
                for step in &steps {
                    clause.push('\n');
                    clause.push_str(&step.join_sql);
                }
                tool_result_ok(
                    req_id,
                    &json!({
                        "found": true,
                        "from_table": from_table,
                        "to_table": to_table,
                        "hops": steps.len(),
                        "steps": steps,
                        "suggested_join_clause": clause,
                    }),
                )
            }
            None => tool_result_ok(
                req_id,
                &json!({
                    "found": false,
                    "from_table": from_table,
                    "to_table": to_table,
                    "max_hops": max_hops,
                    "reason": "no verified foreign-key or PK/FK naming join path found within max_hops",
                    "steps": [],
                }),
            ),
        }
    }
}

fn extract_sql_identifiers(sql: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let chars: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if chars[i] == '\'' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i]
                .iter()
                .map(|c| c.to_ascii_lowercase())
                .collect();
            set.insert(ident);
            continue;
        }
        i += 1;
    }
    set
}

fn contains_select_star(sql: &str) -> bool {
    let compact: String = sql
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    compact.contains("select*") || compact.contains(".*")
}

fn resolve_table_name(tables: &[SchemaTable], query: &str) -> Option<String> {
    tables
        .iter()
        .find(|t| t.name == query)
        .or_else(|| tables.iter().find(|t| t.name.eq_ignore_ascii_case(query)))
        .or_else(|| {
            let matches: Vec<&SchemaTable> = tables
                .iter()
                .filter(|t| {
                    t.name
                        .rsplit_once('.')
                        .map(|(_, bare)| bare.eq_ignore_ascii_case(query))
                        .unwrap_or(false)
                })
                .collect();
            (matches.len() == 1).then_some(matches[0])
        })
        .map(|t| t.name.clone())
}

fn build_join_graph(
    tables: &[SchemaTable],
    foreign_keys: &[ForeignKey],
) -> BTreeMap<String, Vec<JoinEdgeStep>> {
    let mut graph: BTreeMap<String, Vec<JoinEdgeStep>> = BTreeMap::new();
    let mut seen: BTreeSet<(String, String, String, String)> = BTreeSet::new();

    let mut add_bidirectional =
        |from_t: &str, from_c: &str, to_t: &str, to_c: &str, source: &'static str| {
            let key = (
                from_t.to_string(),
                from_c.to_string(),
                to_t.to_string(),
                to_c.to_string(),
            );
            if !seen.insert(key) {
                return;
            }
            graph
                .entry(from_t.to_string())
                .or_default()
                .push(JoinEdgeStep {
                    from_table: from_t.to_string(),
                    from_column: from_c.to_string(),
                    to_table: to_t.to_string(),
                    to_column: to_c.to_string(),
                    source,
                    join_sql: format!("JOIN {to_t} ON {from_t}.{from_c} = {to_t}.{to_c}"),
                });
            graph
                .entry(to_t.to_string())
                .or_default()
                .push(JoinEdgeStep {
                    from_table: to_t.to_string(),
                    from_column: to_c.to_string(),
                    to_table: from_t.to_string(),
                    to_column: from_c.to_string(),
                    source,
                    join_sql: format!("JOIN {from_t} ON {to_t}.{to_c} = {from_t}.{from_c}"),
                });
        };

    for fk in foreign_keys {
        if let (Some(from_c), Some(to_c)) = (fk.from_columns.first(), fk.to_columns.first()) {
            add_bidirectional(&fk.from_table, from_c, &fk.to_table, to_c, "foreign_key");
        }
    }

    let mut pk_by_entity: HashMap<String, (String, String)> = HashMap::new();
    for table in tables {
        if table.temporary {
            continue;
        }
        let bare = table
            .name
            .rsplit_once('.')
            .map(|(_, right)| right)
            .unwrap_or(&table.name)
            .to_ascii_lowercase();
        let singular = bare.strip_suffix('s').unwrap_or(&bare).to_string();
        if let Some(pk) = table.primary_key.first() {
            pk_by_entity.insert(format!("{singular}_id"), (table.name.clone(), pk.clone()));
            pk_by_entity.insert(format!("{bare}_id"), (table.name.clone(), pk.clone()));
            if pk.ends_with("_id") {
                pk_by_entity.insert(pk.to_ascii_lowercase(), (table.name.clone(), pk.clone()));
            }
        }
    }

    for table in tables {
        if table.temporary {
            continue;
        }
        for col in &table.columns {
            let lowered = col.name.to_ascii_lowercase();
            if let Some((target_table, target_pk)) = pk_by_entity.get(&lowered) {
                if target_table != &table.name {
                    add_bidirectional(
                        &table.name,
                        &col.name,
                        target_table,
                        target_pk,
                        "pk_fk_convention",
                    );
                }
            }
        }
    }

    graph
}

fn bfs_shortest_path(
    graph: &BTreeMap<String, Vec<JoinEdgeStep>>,
    start: &str,
    goal: &str,
    max_hops: usize,
) -> Option<Vec<JoinEdgeStep>> {
    let mut queue: VecDeque<(String, Vec<JoinEdgeStep>)> = VecDeque::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    visited.insert(start.to_string());
    queue.push_back((start.to_string(), Vec::new()));

    while let Some((node, path)) = queue.pop_front() {
        if path.len() >= max_hops {
            continue;
        }
        let Some(edges) = graph.get(&node) else {
            continue;
        };
        for edge in edges {
            if edge.to_table == goal {
                let mut next = path.clone();
                next.push(edge.clone());
                return Some(next);
            }
            if visited.insert(edge.to_table.clone()) {
                let mut next = path.clone();
                next.push(edge.clone());
                queue.push_back((edge.to_table.clone(), next));
            }
        }
    }
    None
}

const DEFAULT_EGO_DEPTH: usize = 2;
const DEFAULT_EGO_NODES: usize = 40;
const DEFAULT_KB_LIMIT: usize = 8;
const MAX_KB_LIMIT: usize = 50;

impl<'a> McpServer<'a> {
    pub(super) fn call_lineage_impact(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let Some(snapshot) = self.context.snapshot.as_ref() else {
            return tool_result_ok(
                req_id,
                &json!({
                    "mode": "unavailable",
                    "reason": "snapshot.json is not present in this MCP context directory",
                }),
            );
        };

        let table_raw = match args.get("table") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'table' must be a string".to_string(),
                );
            }
        };

        let Some(focus_raw) = table_raw else {
            let overview = build_catalog_lineage_overview(
                snapshot,
                Some(&self.context.governance),
                self.context.downstream.as_ref(),
                &self.context.lineage_graphs,
            );
            return tool_result_ok(
                req_id,
                &json!({
                    "mode": "catalog_overview",
                    "total_tables": overview.total_tables,
                    "total_edges": overview.total_edges,
                    "is_large_catalog": overview.is_large_catalog,
                    "recommended_mode": overview.recommended_mode,
                    "domains": overview.domains,
                    "domain_flows": overview.domain_flows,
                    "hub_tables": overview.hub_tables,
                    "layer_distribution": overview.layer_distribution,
                    "health": overview.health,
                    "pii_propagation_alerts": overview.pii_propagation_alerts,
                }),
            );
        };

        let direction = match args.get("direction") {
            None | Some(Value::Null) => EgoDirection::Both,
            Some(Value::String(s)) => EgoDirection::parse(s),
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'direction' must be a string".to_string(),
                );
            }
        };

        let max_depth = match args.get("max_depth") {
            None | Some(Value::Null) => DEFAULT_EGO_DEPTH,
            Some(Value::Number(num)) => match num.as_u64() {
                Some(v) if (1..=4).contains(&v) => v as usize,
                _ => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'max_depth' must be between 1 and 4".to_string(),
                    );
                }
            },
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'max_depth' must be an integer".to_string(),
                );
            }
        };

        let max_nodes = match args.get("max_nodes") {
            None | Some(Value::Null) => DEFAULT_EGO_NODES,
            Some(Value::Number(num)) => match num.as_u64() {
                Some(v) if (10..=200).contains(&v) => v as usize,
                _ => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        "Invalid params: 'max_nodes' must be between 10 and 200".to_string(),
                    );
                }
            },
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'max_nodes' must be an integer".to_string(),
                );
            }
        };

        let resolved = resolve_table_name(&self.context.tables, &focus_raw).unwrap_or(focus_raw);
        let ego = extract_ego_lineage(
            snapshot,
            Some(&self.context.governance),
            self.context.downstream.as_ref(),
            &self.context.lineage_graphs,
            &EgoLineageOptions {
                focus_table: resolved,
                direction,
                max_depth,
                max_nodes,
            },
        );

        let node_names: HashMap<&str, &str> = ego
            .graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();

        let nodes: Vec<Value> = ego
            .graph
            .nodes
            .iter()
            .map(|n| {
                json!({
                    "id": n.id,
                    "name": n.name,
                    "kind": n.kind,
                    "schema": n.schema,
                    "description": n.description,
                })
            })
            .collect();

        let edges: Vec<Value> = ego
            .graph
            .edges
            .iter()
            .map(|e| {
                json!({
                    "source": node_names.get(e.source_node_id.as_str()).copied().unwrap_or(e.source_node_id.as_str()),
                    "target": node_names.get(e.target_node_id.as_str()).copied().unwrap_or(e.target_node_id.as_str()),
                    "relation_type": e.relation_type,
                    "evidence_type": e.evidence_type,
                    "expression": e.expression,
                })
            })
            .collect();

        tool_result_ok(
            req_id,
            &json!({
                "mode": "ego",
                "focus_table": ego.focus_table,
                "focus_layer": ego.focus_layer,
                "risk_tier": ego.risk_tier,
                "pii_alerts": ego.pii_alerts,
                "reverse_layer_violations": ego.reverse_layer_violations,
                "impact_brief_markdown": ego.impact_brief_markdown,
                "matched_nodes": ego.matched_nodes,
                "rendered_nodes": ego.rendered_nodes,
                "truncated_nodes": ego.truncated_nodes,
                "truncated_edges": ego.truncated_edges,
                "max_depth": ego.max_depth,
                "max_nodes": ego.max_nodes,
                "nodes": nodes,
                "edges": edges,
            }),
        )
    }

    pub(super) fn call_get_governance_conflicts(
        &self,
        req_id: Value,
        _args: &Map<String, Value>,
    ) -> Value {
        let Some(snapshot) = self.context.snapshot.as_ref() else {
            return tool_result_ok(
                req_id,
                &json!({
                    "mode": "unavailable",
                    "conflicts": [],
                    "conflict_count": 0,
                }),
            );
        };
        let conflicts = dbcanon_core::governance::diagnose_governance_conflicts(
            snapshot,
            &self.context.governance,
        );
        tool_result_ok(
            req_id,
            &json!({
                "mode": "ok",
                "conflict_count": conflicts.len(),
                "conflicts": conflicts,
                "pii_ignore_count": self.context.governance.pii_ignore.len(),
            }),
        )
    }

    pub(super) fn call_explain_metric(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let query = match args.get("metric").and_then(Value::as_str).map(str::trim) {
            Some(text) if !text.is_empty() => text,
            _ => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'metric' must be a non-empty string".to_string(),
                );
            }
        };
        let q_low = query.to_ascii_lowercase();
        let exact = self
            .context
            .ai_kb_chunks
            .iter()
            .filter(|c| c.tier == "L1_metric")
            .find(|c| {
                c.related_metrics
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(query))
                    || c.id.to_ascii_lowercase().contains(&q_low)
            });
        if let Some(chunk) = exact {
            return tool_result_ok(
                req_id,
                &json!({
                    "found": true,
                    "metric": query,
                    "id": chunk.id,
                    "domain": chunk.domain,
                    "security_level": chunk.security_level,
                    "related_metrics": chunk.related_metrics,
                    "content": chunk.content,
                }),
            );
        }
        let suggestions: Vec<Value> = self
            .context
            .ai_kb_chunks
            .iter()
            .filter(|c| c.tier == "L1_metric")
            .filter(|c| {
                c.content.to_ascii_lowercase().contains(&q_low)
                    || c.id.to_ascii_lowercase().contains(&q_low)
            })
            .take(5)
            .map(|c| {
                json!({
                    "id": c.id,
                    "domain": c.domain,
                    "related_metrics": c.related_metrics,
                })
            })
            .collect();
        tool_result_ok(
            req_id,
            &json!({
                "found": false,
                "metric": query,
                "suggestions": suggestions,
            }),
        )
    }

    pub(super) fn call_search_ai_kb(&self, req_id: Value, args: &Map<String, Value>) -> Value {
        let query = match args.get("query").and_then(Value::as_str).map(str::trim) {
            Some(text) if !text.is_empty() => text,
            _ => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'query' must be a non-empty string".to_string(),
                );
            }
        };

        let tier_filter = match args.get("tier") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_ascii_lowercase())
                }
            }
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'tier' must be a string".to_string(),
                );
            }
        };

        let max_level = match args.get("max_security_level") {
            None | Some(Value::Null) => SecurityLevel::L4,
            Some(Value::String(s)) if !s.trim().is_empty() => match SecurityLevel::parse(s) {
                Some(parsed) => parsed,
                None => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        format!("Invalid params: unknown security level '{s}' (expected L1, L2, L3, or L4)"),
                    );
                }
            },
            Some(Value::String(_)) => SecurityLevel::L4,
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'max_security_level' must be a string".to_string(),
                );
            }
        };

        let limit = match args.get("limit") {
            None | Some(Value::Null) => DEFAULT_KB_LIMIT,
            Some(Value::Number(num)) => match num.as_u64() {
                Some(v) if (1..=MAX_KB_LIMIT as u64).contains(&v) => v as usize,
                _ => {
                    return jsonrpc_error(
                        req_id,
                        ERR_INVALID_PARAMS,
                        format!("Invalid params: 'limit' must be between 1 and {MAX_KB_LIMIT}"),
                    );
                }
            },
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    ERR_INVALID_PARAMS,
                    "Invalid params: 'limit' must be an integer".to_string(),
                );
            }
        };

        let tokens: Vec<String> = query
            .to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '_' && !c.is_alphabetic())
            .filter(|part| !part.is_empty())
            .map(ToString::to_string)
            .collect();
        let q_lower = query.to_ascii_lowercase();

        let mut scored: Vec<(usize, &AiKbChunk)> = Vec::new();
        for chunk in &self.context.ai_kb_chunks {
            if let Some(ref wanted_tier) = tier_filter {
                if chunk.tier.to_ascii_lowercase() != *wanted_tier {
                    continue;
                }
            }
            let chunk_level =
                SecurityLevel::parse(&chunk.security_level).unwrap_or(SecurityLevel::L2);
            if chunk_level > max_level {
                continue;
            }
            let score = score_ai_kb_chunk(chunk, &q_lower, &tokens);
            if score > 0 {
                scored.push((score, chunk));
            }
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        let total_matched = scored.len();
        let chunks: Vec<Value> = scored
            .into_iter()
            .take(limit)
            .map(|(score, chunk)| {
                json!({
                    "score": score,
                    "id": chunk.id,
                    "tier": chunk.tier,
                    "kind": chunk.kind,
                    "table": chunk.table,
                    "domain": chunk.domain,
                    "security_level": chunk.security_level,
                    "owner": chunk.owner,
                    "table_comment": chunk.table_comment,
                    "enum_columns": chunk.enum_columns,
                    "confirmed_concepts": chunk.confirmed_concepts,
                    "related_metrics": chunk.related_metrics,
                    "tags": chunk.tags,
                    "pii_columns": chunk.pii_columns,
                    "join_targets": chunk.join_targets,
                    "lineage_consumers": chunk.lineage_consumers,
                    "table_role": chunk.table_role,
                    "grain": chunk.grain,
                    "primary_time_key": chunk.primary_time_key,
                    "default_filters": chunk.default_filters,
                    "tenant_keys": chunk.tenant_keys,
                    "unit_hints": chunk.unit_hints,
                    "column_roles": chunk.column_roles,
                    "quality_alerts": chunk.quality_alerts,
                    "token_count": chunk.token_count,
                    "content": chunk.content,
                })
            })
            .collect();

        tool_result_ok(
            req_id,
            &json!({
                "query": query,
                "max_security_level": max_level.as_str(),
                "total_kb_chunks": self.context.ai_kb_chunks.len(),
                "matched": total_matched,
                "returned": chunks.len(),
                "chunks": chunks,
            }),
        )
    }
}

fn score_ai_kb_chunk(chunk: &AiKbChunk, q_lower: &str, tokens: &[String]) -> usize {
    let mut score = 0usize;
    if let Some(ref table) = chunk.table {
        let lower = table.to_ascii_lowercase();
        if lower == q_lower {
            score += 100;
        } else if lower.contains(q_lower) {
            score += 60;
        }
    }
    if chunk.id.to_ascii_lowercase().contains(q_lower)
        || chunk.domain.to_ascii_lowercase().contains(q_lower)
    {
        score += 30;
    }
    if chunk
        .table_comment
        .as_deref()
        .is_some_and(|c| c.to_ascii_lowercase().contains(q_lower))
    {
        score += 40;
    }
    if chunk
        .confirmed_concepts
        .iter()
        .chain(chunk.related_metrics.iter())
        .chain(chunk.lineage_consumers.iter())
        .any(|item| item.to_ascii_lowercase().contains(q_lower))
    {
        score += 40;
    }
    if chunk.enum_columns.iter().any(|(col, vals)| {
        col.to_ascii_lowercase().contains(q_lower)
            || vals
                .iter()
                .any(|v| v.to_ascii_lowercase().contains(q_lower))
    }) {
        score += 35;
    }
    if chunk
        .table_role
        .as_deref()
        .is_some_and(|r| r.to_ascii_lowercase() == q_lower)
    {
        score += 20;
    }
    if chunk.column_roles.iter().any(|(col, role)| {
        col.to_ascii_lowercase().contains(q_lower) || role.to_ascii_lowercase() == q_lower
    }) {
        score += 15;
    }
    let content_lower = chunk.content.to_ascii_lowercase();
    if content_lower.contains(q_lower) {
        score += 25;
    }
    for token in tokens {
        if content_lower.contains(token.as_str()) {
            score += 8;
        }
    }
    score
}

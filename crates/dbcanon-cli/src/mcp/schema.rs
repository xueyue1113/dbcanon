use serde_json::{json, Value};

use super::*;

impl<'a> McpServer<'a> {
    pub(super) fn tool_definitions(&self) -> Vec<Value> {
        let mut tools = vec![
            json!({
                "name": "list_tables",
                "description": "List tables and views from the local dbcanon semantic context.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string", "description": "Optional case-insensitive substring filter on table name or comment." },
                        "kind": { "type": "string", "description": "Optional object kind filter, e.g. table or view." },
                        "include_temporary": { "type": "boolean", "description": "Include temporary/backup objects (default false)." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Maximum number of tables to return (default 200, max 1000)." },
                        "offset": { "type": "integer", "minimum": 0, "description": "Zero-based pagination offset (default 0)." },
                        "compact": { "type": "boolean", "description": "Return compact rows with name, kind, layer, and column_count only (default false)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "describe_table",
                "description": "Describe columns, keys, comments, and confirmed semantics for one table or view.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Table or view name." }
                    },
                    "required": ["table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "search_semantics",
                "description": "Search confirmed concepts, metrics, tables, and columns by keyword.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query string." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum matches per category (default 20)." }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_traps",
                "description": "List semantic traps, metric conflicts, parse failures, and temporary object warnings.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "description": "Optional trap kind filter." },
                        "severity": { "type": "string", "description": "Optional severity filter (high, medium, low)." },
                        "include_resolved": { "type": "boolean", "description": "Include resolved traps (default false)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_metrics",
                "description": "List governed or inferred SQL metrics with expressions, definitions, and sources.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Optional case-insensitive substring filter on metric name or id." },
                        "status": { "type": "string", "description": "Optional status filter: confirmed, inferred, conflict, pending." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "lint_sql_governance",
                "description": "Audit a SQL query before execution for read-only safety, L3/L4 sensitive columns, PII masking requirements, temporary table usage, and unowned sensitive tables.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "SQL query text to audit." },
                        "dialect": { "type": "string", "description": "Optional SQL dialect (sqlite, mysql, postgres, doris, clickhouse, starrocks, mssql, generic)." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "find_join_path",
                "description": "Find the shortest verified JOIN path between two tables using foreign keys and PK/FK naming conventions.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "from_table": { "type": "string", "description": "Starting table name." },
                        "to_table": { "type": "string", "description": "Target table name." },
                        "max_hops": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Maximum join hops to search (default 3)." }
                    },
                    "required": ["from_table", "to_table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "lineage_impact",
                "description": "Inspect catalog-scale table lineage overview (domains and Top-30 blast-radius hubs) or extract a bounded N-hop ego-graph around one focus table.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Optional focus table name. Omit to get L0 domain clusters and Top-30 hub tables." },
                        "direction": { "type": "string", "description": "Traversal direction for ego mode: both, upstream, or downstream (default both)." },
                        "max_depth": { "type": "integer", "minimum": 1, "maximum": 4, "description": "Maximum hop depth in ego mode (default 2)." },
                        "max_nodes": { "type": "integer", "minimum": 10, "maximum": 200, "description": "Node cap in ego mode for large catalogs (default 40)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "search_ai_kb",
                "description": "Search security-filtered AI Knowledge Base 2.0 RAG chunks (table comments, top enum values, verified metrics, and lineage evidence).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Keyword or business term to search across AI KB chunks." },
                        "tier": { "type": "string", "description": "Optional chunk tier filter: L0_index, L1_domain, L1_metric, or L2_table." },
                        "max_security_level": { "type": "string", "description": "Maximum security level to include: L1, L2, L3, or L4 (default L4)." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Maximum ranked chunks to return (default 8)." }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "explain_metric",
                "description": "Look up a confirmed business metric definition, SQL formula, domain, and security level from the AI Knowledge Base.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "metric": { "type": "string", "description": "Metric name or keyword to explain." }
                    },
                    "required": ["metric"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_governance_conflicts",
                "description": "Diagnose contradictions in governance.yaml (unmasked PII, column level above table level, unclassified sensitive comments).",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_table_lineage",
                "description": "Read stored lineage graphs under .dbcanon/lineage/ and return bounded upstream/downstream lineage for one table without connecting to a database.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Table name to inspect." },
                        "direction": { "type": "string", "description": "Traversal direction: upstream, downstream, or both (default both)." },
                        "depth": { "type": "integer", "minimum": 1, "maximum": 6, "description": "Maximum traversal depth (default 2)." }
                    },
                    "required": ["table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "list_lineage_issues",
                "description": "List stored lineage issues and reverse warehouse layer dependencies from .dbcanon/lineage/ without connecting to a database.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "severity": { "type": "string", "description": "Optional severity filter: error, warning, or info." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum issues to return (default 50)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_column_impact",
                "description": "Trace bounded downstream column-level blast radius and sensitive data propagation across stored lineage graphs under .dbcanon/lineage/.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Source table name." },
                        "column": { "type": "string", "description": "Source column name." },
                        "max_depth": { "type": "integer", "minimum": 1, "maximum": 6, "description": "Maximum downstream hop depth (default 4)." }
                    },
                    "required": ["table", "column"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "request_human_review",
                "description": "Submit an unconfirmed business meaning, conflicting metric, field standard question, ambiguous lineage, or masking decision to .dbcanon/ai-requests/ for human review instead of guessing. Duplicate questions are automatically deduplicated.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "description": "Request kind: missing_meaning, conflicting_metric, field_standard, ambiguous_lineage, masking_decision, or custom." },
                        "priority": { "type": "string", "description": "Optional priority: high, medium, or low (default medium)." },
                        "table": { "type": "string", "description": "Related table name." },
                        "column": { "type": "string", "description": "Optional related column name." },
                        "question": { "type": "string", "description": "Clear, human-readable question requiring governance review." },
                        "context": { "type": "string", "description": "Optional SQL snippet or task background (automatically truncated)." },
                        "candidates": { "type": "array", "items": { "type": "string" }, "description": "Optional candidate definitions or standardized names." },
                        "requested_by": { "type": "string", "description": "Optional caller identifier such as cursor, claude-code, codex, or agent (default agent)." }
                    },
                    "required": ["kind", "table", "question"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "list_ai_requests",
                "description": "List AI-to-human governance review requests stored under .dbcanon/ai-requests/ with optional status, kind, or table filters and summary counts.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "status": { "type": "string", "description": "Optional status filter: open, resolved, or dismissed." },
                        "kind": { "type": "string", "description": "Optional kind filter: missing_meaning, conflicting_metric, field_standard, ambiguous_lineage, masking_decision, or custom." },
                        "table": { "type": "string", "description": "Optional case-insensitive table name filter." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "audit_field_standards",
                "description": "Audit catalog columns for naming consistency, time/boolean type conventions, missing comments, cross-table *_id/*_code/*_key physical type drift, and synonym naming clusters.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "rule_code": { "type": "string", "description": "Optional rule code filter (non_snake_case, time_suffix_mismatch, boolean_prefix_missing, missing_comment, id_code_type_drift, synonym_naming_drift)." },
                        "table": { "type": "string", "description": "Optional case-insensitive table name filter." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum findings to return (default 100)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_lineage_feedback",
                "description": "Compute evidence-backed comment propagation suggestions, sensitivity upgrade suggestions, and table-level lineage role profiles from stored lineage graphs under .dbcanon/lineage/.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Optional case-insensitive table name filter." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "check_custom_rules",
                "description": "Evaluate Policy-as-Code YAML rulepacks from .dbcanon/rules, rules, or an explicit rules_path against the local catalog and governance.yaml without connecting to a database.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "rules_path": { "type": "string", "description": "Optional rulepack YAML file or directory path (defaults to .dbcanon/rules or rules under the project root)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "diff_environments",
                "description": "Compare two local dbcanon project snapshots for table additions, removals, column type drift, and breaking changes.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "from_project_root": { "type": "string", "description": "Baseline project directory path." },
                        "to_project_root": { "type": "string", "description": "Target project directory path." },
                        "from_label": { "type": "string", "description": "Optional display label for the baseline environment." },
                        "to_label": { "type": "string", "description": "Optional display label for the target environment." }
                    },
                    "required": ["from_project_root", "to_project_root"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "lookup_glossary_and_metrics",
                "description": "Search .dbcanon/glossary.yaml word roots/terms, codesets.yaml enums, and metrics.yaml formulas with optional keyword and domain filters.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Optional case-insensitive keyword filter." },
                        "domain": { "type": "string", "description": "Optional subject domain filter." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_warehouse_architecture",
                "description": "Return warehouse layers.yaml definitions, subject domains, bus matrix, layer health, reverse/layer violations, and cycle paths.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_governance_scorecard",
                "description": "Compute the 6-dimension data governance scorecard (0-100) and overall summary score.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "trace_column_lineage",
                "description": "Trace column-level upstream/downstream lineage and sanitization status for a table column.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Table name." },
                        "column": { "type": "string", "description": "Column name." },
                        "sql": { "type": "string", "description": "Optional SQL statement to extract column lineage from." },
                        "direction": { "type": "string", "description": "Trace direction: up, down, or both (default both)." }
                    },
                    "required": ["table", "column"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "audit_sql_security_risk",
                "description": "Audit a SQL query for hardcoded secrets, sensitive column exposure, and taint propagation.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "SQL query to audit." },
                        "dialect": { "type": "string", "description": "Optional SQL dialect." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "analyze_column_impact",
                "description": "Analyze downstream column and metric impact when changing a table column.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Table name." },
                        "column": { "type": "string", "description": "Column name." }
                    },
                    "required": ["table", "column"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_table_quality_status",
                "description": "Return configured quality.yaml rules and recommended quality checks for one table.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Table name." }
                    },
                    "required": ["table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "find_bloat_tables",
                "description": "Detect bloat tables and shadow copy groups in the catalog.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Optional maximum bloat findings to return." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "lint_ddl_draft",
                "description": "Run shift-left security and column lineage lint on a DDL or SQL draft.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "SQL DDL draft text." },
                        "dialect": { "type": "string", "description": "Optional SQL dialect." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "resolve_metric_sql",
                "description": "Resolve a governed metric name into its canonical SQL formula.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "metric_name": { "type": "string", "description": "Metric ID or name." }
                    },
                    "required": ["metric_name"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "validate_ai_generated_sql",
                "description": "Validate an AI-generated SQL query with read-only AST safety, security lint, taint propagation, and metric alignment checks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "SQL query text to validate." },
                        "dialect": { "type": "string", "description": "Optional SQL dialect." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "check_compliance_gap",
                "description": "Evaluate a built-in compliance pack (pipl, dsl, gdpr, soc2, pci-dss, hipaa) and return control gaps.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "pack": { "type": "string", "description": "Compliance pack ID (defaults to pipl)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "locate_data_subject_columns",
                "description": "Locate personal data and data-subject-linked columns across the catalog for DSAR workflows.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "subject_key": { "type": "string", "description": "Data subject identifier column, e.g. user_id." }
                    },
                    "required": ["subject_key"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "plan_backfill_dag",
                "description": "Compute a wave-by-wave backfill DAG plan starting from a root table using stored lineage graphs.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Root table name for backfill planning." }
                    },
                    "required": ["table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "audit_oltp_to_ods_parity",
                "description": "Audit schema parity across cross-database OLTP-to-ODS sync edges defined in .dbcanon/federation.yaml.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "verify_sql_metric_alignment",
                "description": "Verify whether a SQL query aligns with governed metric definitions in .dbcanon/metrics.yaml.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "SQL query text to verify." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "propose_table_model",
                "description": "Propose a standards-aligned table model and DDL draft for a business entity.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "entity_desc": { "type": "string", "description": "Entity name or description." },
                        "domain": { "type": "string", "description": "Business domain name." },
                        "layer": { "type": "string", "description": "Warehouse layer (e.g. ods, dwd, dws, ads, dim)." },
                        "dialect": { "type": "string", "description": "Optional target SQL dialect (defaults to postgres)." }
                    },
                    "required": ["entity_desc", "domain", "layer"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "search_knowledge_base",
                "description": "Search the local BM25-indexed knowledge base (supports CJK and English).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query string." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Maximum number of hits to return (default 10)." }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "read_knowledge_doc",
                "description": "Read one document inside configured local knowledge sources with path-traversal protection and secret redaction.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to the knowledge document inside a configured local-dir source." },
                        "max_chars": { "type": "integer", "minimum": 1, "maximum": 32000, "description": "Maximum characters to return (default 8000)." }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_project_assets",
                "description": "Scan the workspace and return a unified JSON inventory of all assets produced by Desktop and CLI (catalog, lineage, saved SQL, patrol, semantic audit, governance, waivers, AI requests, standards, exports) with recommended next tools.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "assemble_task_context",
                "description": "One-shot bilingual (ASCII + CJK bigram) context assembler that returns matched tables with human notes and governance, lineage neighbors, glossary/metrics/codesets, saved SQL snippets, active waivers, traps, and open AI review requests.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Business question, metric request, or table/column keywords." },
                        "tables": { "type": "array", "items": { "type": "string" }, "description": "Optional explicit table names to include." },
                        "max_tables": { "type": "integer", "minimum": 1, "maximum": 15, "description": "Maximum matched tables to return (default 6)." },
                        "include_saved_sql": { "type": "boolean", "description": "Whether to include matching saved SQL snippets (default true)." }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "list_saved_sql",
                "description": "List and search saved SQL snippets from queries/*.sql with optional sidecar metadata from queries/.saved/*.json.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Optional keyword filter across name, title, description, tags, and SQL body." },
                        "name": { "type": "string", "description": "Optional exact query name filter." },
                        "include_sql": { "type": "boolean", "description": "Include SQL body text (default true when name is set or <= 10 results)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_patrol_history",
                "description": "Read patrol configuration, archive history, selected/latest diff.md and issues.md, and snapshot.previous.json vs snapshot.json drift summary.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum archive entries to return (default 10)." },
                        "archive_id": { "type": "string", "description": "Optional archive entry id to load markdown reports for." },
                        "include_diff": { "type": "boolean", "description": "Include diff.md and issues.md content (default true)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_semantic_audit",
                "description": "Read semantic-check/semantic-audit.json findings and summary counts.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "status": { "type": "string", "enum": ["all", "mismatch", "resolved", "ignored"], "description": "Filter by audit status bucket (default all)." },
                        "table": { "type": "string", "description": "Optional substring filter on table or issue key." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Maximum findings to return (default 50)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "list_governance_waivers",
                "description": "Read active governance waivers from .dbcanon/waivers.yaml and optional AI lineage cleaning rules from .dbcanon/lineage-cleaning-rules.json.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "include_cleaning_rules": { "type": "boolean", "description": "Include AI lineage cleaning rules (default true)." }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_masking_view_sql",
                "description": "Generate ready-to-run CREATE OR REPLACE VIEW masking SQL for sensitive/PII columns combining .dbcanon/masking.yaml and governance.yaml policies.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Target table name (full or bare)." },
                        "dialect": { "type": "string", "description": "Target SQL dialect (default mysql)." }
                    },
                    "required": ["table"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "save_sql_query",
                "description": "Save a reusable SQL snippet into queries/<slug>.sql with sidecar metadata in queries/.saved/<slug>.json. Never touches any live database.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Human-readable query title." },
                        "sql": { "type": "string", "description": "SQL query body to save." },
                        "description": { "type": "string", "description": "Optional query description." },
                        "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional list of tags." },
                        "filename": { "type": "string", "description": "Optional safe filename slug (no path separators or '..')." }
                    },
                    "required": ["title", "sql"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "propose_annotation_note",
                "description": "Write an unconfirmed AI annotation proposal into annotations.yaml for a column or table (__table__). Never overwrites an already-confirmed human annotation.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "table": { "type": "string", "description": "Target table name." },
                        "column": { "type": "string", "description": "Optional column name; omit for table-level (__table__) note." },
                        "note": { "type": "string", "description": "Proposed business meaning or note." },
                        "reason": { "type": "string", "description": "Optional rationale or evidence source." }
                    },
                    "required": ["table", "note"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "save_lineage_cleaning_rule",
                "description": "Upsert a project lineage cleaning rule in .dbcanon/lineage-cleaning-rules.json matching Desktop's LineageCleaningRulesStore schema (max 50 rules, deduplicated by id).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Rule display name." },
                        "hint": { "type": "string", "description": "Lineage cleaning instruction or prompt hint." },
                        "id": { "type": "string", "description": "Optional rule id for updating an existing rule." },
                        "set_active": { "type": "boolean", "description": "Whether to set this rule as active_rule_id (default true)." }
                    },
                    "required": ["name", "hint"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "get_table_heat_and_joins",
                "description": "Load table query heat tiers (hot/warm/cold/zombie), frequent JOIN pairs, and query-log-inferred lineage from .dbcanon/query-heat.json. When missing, returns read-only system log SQL templates.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tier": {
                            "type": "string",
                            "enum": ["hot", "warm", "cold", "zombie", "all"],
                            "description": "Optional heat tier filter (default 'all')."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 500,
                            "description": "Maximum number of table heat entries to return (default 50)."
                        }
                    },
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "compile_metric_sql",
                "description": "Compile a governed metric from .dbcanon/metrics.yaml into dialect-aware read-only SELECT SQL with optional dimensions, date bounds, filters, and limit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "metric": { "type": "string", "description": "Metric id, name, or alias from .dbcanon/metrics.yaml." },
                        "dimensions": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Optional GROUP BY dimension columns."
                        },
                        "date_from": { "type": "string", "description": "Optional inclusive lower date bound (e.g. '2026-01-01')." },
                        "date_to": { "type": "string", "description": "Optional inclusive upper date bound (e.g. '2026-01-31')." },
                        "time_column": { "type": "string", "description": "Optional time column override for date bounds." },
                        "where_clauses": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Optional safe WHERE filter predicates."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 100000,
                            "description": "Optional LIMIT row count."
                        },
                        "dialect": { "type": "string", "description": "Optional SQL dialect override (sqlite, mysql, postgres, doris, clickhouse, starrocks, mssql)." }
                    },
                    "required": ["metric"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "run_golden_sql_eval",
                "description": "Run the golden SQL recall and governance readiness benchmark on the project root and return baseline vs dbcanon recall metrics.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }),
        ];
        if self.readonly.is_some() {
            tools.push(json!({
                "name": "query_readonly",
                "description": "Execute one AST-validated read-only SELECT query against the configured target.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "Single read-only SELECT or WITH ... SELECT statement." },
                        "max_rows": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Row limit clamped to <= 1000." },
                        "timeout_seconds": { "type": "integer", "minimum": 1, "maximum": 30, "description": "Execution timeout clamped to <= 30 seconds." }
                    },
                    "required": ["sql"],
                    "additionalProperties": false
                }
            }));
        }
        for tool in &mut tools {
            if let Some(obj) = tool.as_object_mut() {
                let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
                let is_write = matches!(
                    name,
                    "request_human_review"
                        | "save_sql_query"
                        | "propose_annotation_note"
                        | "save_lineage_cleaning_rule"
                );
                let annotations = if is_write {
                    json!({
                        "readOnlyHint": false,
                        "destructiveHint": false,
                        "idempotentHint": false,
                        "openWorldHint": false
                    })
                } else {
                    json!({
                        "readOnlyHint": true,
                        "destructiveHint": false,
                        "idempotentHint": true,
                        "openWorldHint": false
                    })
                };
                obj.insert("annotations".to_string(), annotations);
            }
        }
        tools
    }
}

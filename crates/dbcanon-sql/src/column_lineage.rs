use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sqlparser::ast::{
    Expr, Function, FunctionArg, FunctionArgExpr, FunctionArguments, Ident, ObjectName, Query,
    Select, SelectItem, SetExpr, Statement, TableFactor, TableObject, TableWithJoins, Value,
    WindowType,
};

use crate::dialect::{parse_statements, SqlDialect};

const SANITIZER_FUNCTIONS: &[&str] = &[
    "SHA2",
    "SHA256",
    "SHA1",
    "SHA512",
    "MD5",
    "MASK",
    "REDACT",
    "HASH",
    "HMAC",
    "ENCRYPT",
    "TOKENIZE",
    "ANONYMIZE",
    "MASK_PHONE",
    "MASK_EMAIL",
    "MASK_ID",
];

const TRUNCATION_FUNCTIONS: &[&str] = &["LEFT", "SUBSTR", "SUBSTRING"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnEdge {
    pub source_table: String,
    pub source_column: String,
    pub target_table: String,
    pub target_column: String,
    pub expression: String,
    pub is_sanitized: bool,
    pub sanitizer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ColumnLineageResult {
    pub edges: Vec<ColumnEdge>,
    pub tables_read: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqlSecurityFinding {
    pub rule_id: String,
    pub severity: String,
    pub message: String,
    pub snippet: String,
}

#[derive(Debug, Clone)]
struct ColumnRefExpr {
    qualifier: Option<String>,
    column: String,
    is_sanitized: bool,
    sanitizer: Option<String>,
}

#[derive(Debug, Clone)]
struct ResolvedColSource {
    source_table: String,
    source_column: String,
    is_sanitized: bool,
    sanitizer: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct VirtualTable {
    columns: BTreeMap<String, Vec<ResolvedColSource>>,
}

#[derive(Debug, Clone)]
enum TableBinding {
    Base(String),
    Virtual(String),
}

struct LineageContext {
    ctes: BTreeMap<String, VirtualTable>,
    derived: BTreeMap<String, VirtualTable>,
    next_derived: usize,
    tables_read: BTreeSet<String>,
    warnings: Vec<String>,
}

impl LineageContext {
    fn new() -> Self {
        Self {
            ctes: BTreeMap::new(),
            derived: BTreeMap::new(),
            next_derived: 0,
            tables_read: BTreeSet::new(),
            warnings: Vec::new(),
        }
    }

    fn alloc_derived(&mut self, table: VirtualTable) -> String {
        let name = format!("__subquery_{}", self.next_derived);
        self.next_derived += 1;
        self.derived.insert(name.clone(), table);
        name
    }
}

pub fn extract_column_lineage(
    sql: &str,
    dialect: SqlDialect,
    target_table: Option<&str>,
) -> ColumnLineageResult {
    let statements = match parse_statements(sql, dialect) {
        Ok(stmts) => stmts,
        Err(err) => {
            return ColumnLineageResult {
                edges: Vec::new(),
                tables_read: Vec::new(),
                warnings: vec![format!("parse error: {err}")],
            };
        }
    };

    let mut ctx = LineageContext::new();
    let mut edges = Vec::new();
    let default_target = target_table
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("<output>");

    for stmt in &statements {
        match stmt {
            Statement::Query(query) => {
                if let SetExpr::Insert(inner) = query.body.as_ref() {
                    let saved_ctes = ctx.ctes.clone();
                    register_with_ctes(&mut ctx, query);
                    if let Statement::Insert(insert) = inner {
                        let target = match &insert.table {
                            TableObject::TableName(name) => object_name_str(name),
                            other => other.to_string(),
                        };
                        let target_cols: Vec<String> =
                            insert.columns.iter().map(ident_name).collect();
                        if let Some(source) = &insert.source {
                            let out_edges =
                                resolve_query_edges(&mut ctx, source, &target, &target_cols);
                            edges.extend(out_edges);
                        }
                    }
                    ctx.ctes = saved_ctes;
                } else {
                    let output_target = target_table
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(default_target);
                    let out_edges = resolve_query_edges(&mut ctx, query, output_target, &[]);
                    edges.extend(out_edges);
                }
            }
            Statement::Insert(insert) => {
                let target = match &insert.table {
                    TableObject::TableName(name) => object_name_str(name),
                    other => other.to_string(),
                };
                let target_cols: Vec<String> = insert.columns.iter().map(ident_name).collect();
                if let Some(source) = &insert.source {
                    let out_edges = resolve_query_edges(&mut ctx, source, &target, &target_cols);
                    edges.extend(out_edges);
                }
            }
            Statement::CreateView {
                name,
                columns,
                query,
                ..
            } => {
                let target = object_name_str(name);
                let target_cols: Vec<String> =
                    columns.iter().map(|c| ident_name(&c.name)).collect();
                let out_edges = resolve_query_edges(&mut ctx, query, &target, &target_cols);
                edges.extend(out_edges);
            }
            Statement::CreateTable(create_table) => {
                if let Some(query) = &create_table.query {
                    let target = object_name_str(&create_table.name);
                    let target_cols: Vec<String> = create_table
                        .columns
                        .iter()
                        .map(|c| ident_name(&c.name))
                        .collect();
                    let out_edges = resolve_query_edges(&mut ctx, query, &target, &target_cols);
                    edges.extend(out_edges);
                }
            }
            _ => {
                ctx.warnings
                    .push("statement ignored for column lineage extraction".to_string());
            }
        }
    }

    dedup_edges(&mut edges);

    ColumnLineageResult {
        edges,
        tables_read: ctx.tables_read.into_iter().collect(),
        warnings: ctx.warnings,
    }
}

fn dedup_edges(edges: &mut Vec<ColumnEdge>) {
    let mut seen = BTreeSet::new();
    edges.retain(|e| {
        let key = (
            e.source_table.to_ascii_lowercase(),
            e.source_column.to_ascii_lowercase(),
            e.target_table.to_ascii_lowercase(),
            e.target_column.to_ascii_lowercase(),
            e.is_sanitized,
            e.sanitizer.clone().unwrap_or_default(),
        );
        seen.insert(key)
    });
    edges.sort_by(|a, b| {
        (
            a.target_table.to_ascii_lowercase(),
            a.target_column.to_ascii_lowercase(),
            a.source_table.to_ascii_lowercase(),
            a.source_column.to_ascii_lowercase(),
        )
            .cmp(&(
                b.target_table.to_ascii_lowercase(),
                b.target_column.to_ascii_lowercase(),
                b.source_table.to_ascii_lowercase(),
                b.source_column.to_ascii_lowercase(),
            ))
    });
}

fn resolve_query_edges(
    ctx: &mut LineageContext,
    query: &Query,
    target_table: &str,
    target_columns: &[String],
) -> Vec<ColumnEdge> {
    let vtable = resolve_query_virtual(ctx, query);
    let mut edges = Vec::new();
    for (idx, (col_name, sources)) in vtable.ordered_columns().into_iter().enumerate() {
        let out_col = target_columns
            .get(idx)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or(col_name);
        for src in sources {
            edges.push(ColumnEdge {
                source_table: src.source_table,
                source_column: src.source_column,
                target_table: target_table.to_string(),
                target_column: out_col.clone(),
                expression: src.expression,
                is_sanitized: src.is_sanitized,
                sanitizer: src.sanitizer,
            });
        }
    }
    edges
}

#[derive(Debug, Clone)]
struct ProjectedSource {
    source_table: String,
    source_column: String,
    expression: String,
    is_sanitized: bool,
    sanitizer: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct QueryProjection {
    cols: Vec<(String, Vec<ProjectedSource>)>,
}

impl QueryProjection {
    fn into_virtual(self) -> VirtualTable {
        let mut columns: BTreeMap<String, Vec<ResolvedColSource>> = BTreeMap::new();
        for (name, sources) in self.cols {
            let key = name.to_ascii_lowercase();
            let entry = columns.entry(key).or_default();
            for s in sources {
                entry.push(ResolvedColSource {
                    source_table: s.source_table,
                    source_column: s.source_column,
                    is_sanitized: s.is_sanitized,
                    sanitizer: s.sanitizer,
                });
            }
        }
        VirtualTable { columns }
    }

    fn ordered_columns(self) -> Vec<(String, Vec<ProjectedSource>)> {
        self.cols
    }
}

fn register_with_ctes(ctx: &mut LineageContext, query: &Query) {
    if let Some(with) = &query.with {
        for cte in &with.cte_tables {
            let cte_name = ident_name(&cte.alias.name).to_ascii_lowercase();
            let mut proj = resolve_query_virtual(ctx, &cte.query);
            if !cte.alias.columns.is_empty() {
                for (idx, col_alias) in cte.alias.columns.iter().enumerate() {
                    if let Some(entry) = proj.cols.get_mut(idx) {
                        entry.0 = ident_name(&col_alias.name);
                    }
                }
            }
            ctx.ctes.insert(cte_name, proj.into_virtual());
        }
    }
}

fn resolve_query_virtual(ctx: &mut LineageContext, query: &Query) -> QueryProjection {
    let saved_ctes = ctx.ctes.clone();
    register_with_ctes(ctx, query);
    let result = resolve_set_expr(ctx, &query.body);
    ctx.ctes = saved_ctes;
    result
}

fn resolve_set_expr(ctx: &mut LineageContext, set_expr: &SetExpr) -> QueryProjection {
    match set_expr {
        SetExpr::Select(select) => resolve_select(ctx, select),
        SetExpr::Query(inner) => resolve_query_virtual(ctx, inner),
        SetExpr::SetOperation { left, right, .. } => {
            let mut left_proj = resolve_set_expr(ctx, left);
            let right_proj = resolve_set_expr(ctx, right);
            for (idx, (_name, sources)) in right_proj.cols.into_iter().enumerate() {
                if let Some(left_col) = left_proj.cols.get_mut(idx) {
                    left_col.1.extend(sources);
                } else {
                    left_proj.cols.push((format!("col_{idx}"), sources));
                }
            }
            left_proj
        }
        _ => QueryProjection::default(),
    }
}

fn resolve_select(ctx: &mut LineageContext, select: &Select) -> QueryProjection {
    let mut bindings: Vec<(Option<String>, TableBinding)> = Vec::new();
    for from_item in &select.from {
        collect_table_bindings(ctx, from_item, &mut bindings);
    }

    let mut cols: Vec<(String, Vec<ProjectedSource>)> = Vec::new();

    for (idx, item) in select.projection.iter().enumerate() {
        match item {
            SelectItem::UnnamedExpr(expr) => {
                let target_col = infer_output_column_name(expr, idx);
                let expr_text = expr.to_string();
                let sources = resolve_expr_sources(ctx, expr, &bindings, &expr_text);
                cols.push((target_col, sources));
            }
            SelectItem::ExprWithAlias { expr, alias } => {
                let target_col = ident_name(alias);
                let expr_text = expr.to_string();
                let sources = resolve_expr_sources(ctx, expr, &bindings, &expr_text);
                cols.push((target_col, sources));
            }
            SelectItem::Wildcard(_) => {
                for (_alias, binding) in &bindings {
                    expand_wildcard(ctx, binding, &mut cols);
                }
            }
            SelectItem::QualifiedWildcard(kind, _) => {
                let qualifier = kind.to_string();
                let bare_q = qualifier
                    .rsplit('.')
                    .next()
                    .unwrap_or(&qualifier)
                    .to_ascii_lowercase();
                for (alias, binding) in &bindings {
                    if binding_matches(alias.as_deref(), binding, &bare_q) {
                        expand_wildcard(ctx, binding, &mut cols);
                    }
                }
            }
        }
    }

    QueryProjection { cols }
}

fn expand_wildcard(
    ctx: &LineageContext,
    binding: &TableBinding,
    cols: &mut Vec<(String, Vec<ProjectedSource>)>,
) {
    match binding {
        TableBinding::Base(table) => {
            cols.push((
                "*".to_string(),
                vec![ProjectedSource {
                    source_table: table.clone(),
                    source_column: "*".to_string(),
                    expression: format!("{table}.*"),
                    is_sanitized: false,
                    sanitizer: None,
                }],
            ));
        }
        TableBinding::Virtual(vname) => {
            if let Some(vt) = lookup_virtual(ctx, vname) {
                for (col_name, srcs) in &vt.columns {
                    let mapped: Vec<ProjectedSource> = srcs
                        .iter()
                        .map(|s| ProjectedSource {
                            source_table: s.source_table.clone(),
                            source_column: s.source_column.clone(),
                            expression: col_name.clone(),
                            is_sanitized: s.is_sanitized,
                            sanitizer: s.sanitizer.clone(),
                        })
                        .collect();
                    cols.push((col_name.clone(), mapped));
                }
            }
        }
    }
}

fn collect_table_bindings(
    ctx: &mut LineageContext,
    twj: &TableWithJoins,
    out: &mut Vec<(Option<String>, TableBinding)>,
) {
    collect_table_factor(ctx, &twj.relation, out);
    for join in &twj.joins {
        collect_table_factor(ctx, &join.relation, out);
    }
}

fn collect_table_factor(
    ctx: &mut LineageContext,
    factor: &TableFactor,
    out: &mut Vec<(Option<String>, TableBinding)>,
) {
    match factor {
        TableFactor::Table { name, alias, .. } => {
            let raw = object_name_str(name);
            let lower = raw.to_ascii_lowercase();
            let alias_name = alias
                .as_ref()
                .map(|a| ident_name(&a.name).to_ascii_lowercase());
            if ctx.ctes.contains_key(&lower) {
                out.push((
                    alias_name.or_else(|| Some(lower.clone())),
                    TableBinding::Virtual(lower),
                ));
            } else {
                ctx.tables_read.insert(raw.clone());
                out.push((alias_name, TableBinding::Base(raw)));
            }
        }
        TableFactor::Derived {
            subquery, alias, ..
        } => {
            let proj = resolve_query_virtual(ctx, subquery);
            let vname = ctx.alloc_derived(proj.into_virtual());
            let alias_name = alias
                .as_ref()
                .map(|a| ident_name(&a.name).to_ascii_lowercase());
            out.push((alias_name, TableBinding::Virtual(vname)));
        }
        TableFactor::NestedJoin {
            table_with_joins, ..
        } => {
            collect_table_bindings(ctx, table_with_joins, out);
        }
        _ => {}
    }
}

fn resolve_expr_sources(
    ctx: &LineageContext,
    expr: &Expr,
    bindings: &[(Option<String>, TableBinding)],
    expr_text: &str,
) -> Vec<ProjectedSource> {
    let mut refs = Vec::new();
    collect_column_refs(expr, None, &mut refs);
    let mut out = Vec::new();
    for r in refs {
        let resolved = resolve_single_ref(ctx, &r, bindings);
        for src in resolved {
            out.push(ProjectedSource {
                source_table: src.source_table,
                source_column: src.source_column,
                expression: expr_text.to_string(),
                is_sanitized: r.is_sanitized || src.is_sanitized,
                sanitizer: r.sanitizer.clone().or(src.sanitizer),
            });
        }
    }
    out
}

fn resolve_single_ref(
    ctx: &LineageContext,
    col_ref: &ColumnRefExpr,
    bindings: &[(Option<String>, TableBinding)],
) -> Vec<ResolvedColSource> {
    if let Some(q) = &col_ref.qualifier {
        let q_low = q.to_ascii_lowercase();
        for (alias, binding) in bindings {
            if binding_matches(alias.as_deref(), binding, &q_low) {
                return resolve_from_binding(ctx, binding, &col_ref.column);
            }
        }
    }
    if bindings.len() == 1 {
        return resolve_from_binding(ctx, &bindings[0].1, &col_ref.column);
    }
    let mut matched = Vec::new();
    for (_alias, binding) in bindings {
        if let TableBinding::Virtual(vname) = binding {
            if let Some(vt) = lookup_virtual(ctx, vname) {
                if let Some(srcs) = vt.columns.get(&col_ref.column.to_ascii_lowercase()) {
                    matched.extend(srcs.clone());
                }
            }
        }
    }
    if !matched.is_empty() {
        return matched;
    }
    if let Some((_, first)) = bindings.first() {
        return resolve_from_binding(ctx, first, &col_ref.column);
    }
    vec![ResolvedColSource {
        source_table: "<unknown>".to_string(),
        source_column: col_ref.column.clone(),
        is_sanitized: col_ref.is_sanitized,
        sanitizer: col_ref.sanitizer.clone(),
    }]
}

fn resolve_from_binding(
    ctx: &LineageContext,
    binding: &TableBinding,
    column: &str,
) -> Vec<ResolvedColSource> {
    match binding {
        TableBinding::Base(table) => vec![ResolvedColSource {
            source_table: table.clone(),
            source_column: column.to_string(),
            is_sanitized: false,
            sanitizer: None,
        }],
        TableBinding::Virtual(vname) => {
            if let Some(vt) = lookup_virtual(ctx, vname) {
                if let Some(srcs) = vt.columns.get(&column.to_ascii_lowercase()) {
                    return srcs.clone();
                }
                if let Some(wild) = vt.columns.get("*") {
                    return wild
                        .iter()
                        .map(|s| ResolvedColSource {
                            source_table: s.source_table.clone(),
                            source_column: column.to_string(),
                            is_sanitized: s.is_sanitized,
                            sanitizer: s.sanitizer.clone(),
                        })
                        .collect();
                }
            }
            vec![ResolvedColSource {
                source_table: vname.clone(),
                source_column: column.to_string(),
                is_sanitized: false,
                sanitizer: None,
            }]
        }
    }
}

fn lookup_virtual<'a>(ctx: &'a LineageContext, name: &str) -> Option<&'a VirtualTable> {
    ctx.ctes.get(name).or_else(|| ctx.derived.get(name))
}

fn binding_matches(alias: Option<&str>, binding: &TableBinding, query: &str) -> bool {
    if let Some(a) = alias {
        if a.eq_ignore_ascii_case(query) {
            return true;
        }
    }
    match binding {
        TableBinding::Base(t) | TableBinding::Virtual(t) => {
            let bare = t.rsplit('.').next().unwrap_or(t);
            t.eq_ignore_ascii_case(query) || bare.eq_ignore_ascii_case(query)
        }
    }
}

fn collect_column_refs(expr: &Expr, sanitizer: Option<&str>, out: &mut Vec<ColumnRefExpr>) {
    match expr {
        Expr::Identifier(ident) => out.push(ColumnRefExpr {
            qualifier: None,
            column: ident_name(ident),
            is_sanitized: sanitizer.is_some(),
            sanitizer: sanitizer.map(str::to_string),
        }),
        Expr::CompoundIdentifier(idents) if !idents.is_empty() => {
            let column = ident_name(&idents[idents.len() - 1]);
            let qualifier = if idents.len() >= 2 {
                Some(ident_name(&idents[idents.len() - 2]))
            } else {
                None
            };
            out.push(ColumnRefExpr {
                qualifier,
                column,
                is_sanitized: sanitizer.is_some(),
                sanitizer: sanitizer.map(str::to_string),
            });
        }
        Expr::Function(func) => {
            let detected = detect_sanitizer(func);
            let next_san = detected.as_deref().or(sanitizer);
            if let FunctionArguments::List(list) = &func.args {
                for arg in &list.args {
                    let arg_expr = match arg {
                        FunctionArg::Unnamed(FunctionArgExpr::Expr(e))
                        | FunctionArg::Named {
                            arg: FunctionArgExpr::Expr(e),
                            ..
                        } => Some(e),
                        _ => None,
                    };
                    if let Some(e) = arg_expr {
                        collect_column_refs(e, next_san, out);
                    }
                }
            }
            if let Some(filter) = &func.filter {
                collect_column_refs(filter, sanitizer, out);
            }
            if let Some(WindowType::WindowSpec(spec)) = &func.over {
                for p in &spec.partition_by {
                    collect_column_refs(p, sanitizer, out);
                }
                for o in &spec.order_by {
                    collect_column_refs(&o.expr, sanitizer, out);
                }
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_column_refs(left, sanitizer, out);
            collect_column_refs(right, sanitizer, out);
        }
        Expr::UnaryOp { expr: inner, .. }
        | Expr::Nested(inner)
        | Expr::Cast { expr: inner, .. }
        | Expr::IsNull(inner)
        | Expr::IsNotNull(inner) => {
            collect_column_refs(inner, sanitizer, out);
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            if let Some(op) = operand {
                collect_column_refs(op, sanitizer, out);
            }
            for cw in conditions {
                collect_column_refs(&cw.condition, sanitizer, out);
                collect_column_refs(&cw.result, sanitizer, out);
            }
            if let Some(el) = else_result {
                collect_column_refs(el, sanitizer, out);
            }
        }
        Expr::Between {
            expr: inner,
            low,
            high,
            ..
        } => {
            collect_column_refs(inner, sanitizer, out);
            collect_column_refs(low, sanitizer, out);
            collect_column_refs(high, sanitizer, out);
        }
        Expr::InList {
            expr: inner, list, ..
        } => {
            collect_column_refs(inner, sanitizer, out);
            for e in list {
                collect_column_refs(e, sanitizer, out);
            }
        }
        _ => {}
    }
}

fn detect_sanitizer(func: &Function) -> Option<String> {
    let raw_name = func.name.to_string();
    let bare = raw_name
        .rsplit('.')
        .next()
        .unwrap_or(&raw_name)
        .to_ascii_uppercase();
    if SANITIZER_FUNCTIONS.contains(&bare.as_str()) {
        return Some(bare);
    }
    if TRUNCATION_FUNCTIONS.contains(&bare.as_str()) {
        if let FunctionArguments::List(list) = &func.args {
            if let Some(FunctionArg::Unnamed(FunctionArgExpr::Expr(Expr::Value(v)))) =
                list.args.last()
            {
                if let Value::Number(num_str, _) = &v.value {
                    if let Ok(len) = num_str.parse::<u32>() {
                        if len <= 6 {
                            return Some(bare);
                        }
                    }
                }
            }
        }
    }
    None
}

fn infer_output_column_name(expr: &Expr, idx: usize) -> String {
    match expr {
        Expr::Identifier(ident) => ident_name(ident),
        Expr::CompoundIdentifier(idents) => idents
            .last()
            .map(ident_name)
            .unwrap_or_else(|| format!("col_{idx}")),
        _ => format!("col_{idx}"),
    }
}

fn ident_name(ident: &Ident) -> String {
    ident.value.clone()
}

fn object_name_str(name: &ObjectName) -> String {
    name.0
        .iter()
        .map(|part| match part {
            sqlparser::ast::ObjectNamePart::Identifier(id) => id.value.clone(),
            sqlparser::ast::ObjectNamePart::Function(f) => f.name.value.clone(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

pub fn lint_sql_security(
    sql: &str,
    dialect: SqlDialect,
    sensitive_tables: &[String],
    sensitive_columns: &[(String, String)],
) -> Vec<SqlSecurityFinding> {
    let mut findings = Vec::new();
    let sensitive_table_set: BTreeSet<String> = sensitive_tables
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let sensitive_col_set: BTreeSet<(String, String)> = sensitive_columns
        .iter()
        .map(|(t, c)| (t.trim().to_ascii_lowercase(), c.trim().to_ascii_lowercase()))
        .collect();

    scan_hardcoded_literals(sql, &mut findings);

    let statements = match parse_statements(sql, dialect) {
        Ok(stmts) => stmts,
        Err(_) => return findings,
    };

    for stmt in &statements {
        match stmt {
            Statement::Query(query) => {
                check_query_security(query, &sensitive_table_set, &mut findings);
            }
            Statement::CreateView { name, .. } => {
                let view_name = object_name_str(name);
                let lineage = extract_column_lineage(sql, dialect, Some(&view_name));
                for edge in &lineage.edges {
                    let src_tbl = edge.source_table.to_ascii_lowercase();
                    let src_bare = src_tbl.rsplit('.').next().unwrap_or(&src_tbl).to_string();
                    let src_col = edge.source_column.to_ascii_lowercase();
                    let is_sensitive = sensitive_col_set
                        .contains(&(src_tbl.clone(), src_col.clone()))
                        || sensitive_col_set.contains(&(src_bare, src_col));
                    if is_sensitive && !edge.is_sanitized {
                        findings.push(SqlSecurityFinding {
                            rule_id: "sql_view_exposes_sensitive".to_string(),
                            severity: "high".to_string(),
                            message: format!(
                                "view {} exposes sensitive column {}.{} without sanitizer",
                                view_name, edge.source_table, edge.source_column
                            ),
                            snippet: edge.expression.clone(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    findings
}

fn check_query_security(
    query: &Query,
    sensitive_tables: &BTreeSet<String>,
    findings: &mut Vec<SqlSecurityFinding>,
) {
    let mut query_tables = BTreeSet::new();
    let mut has_star = false;
    collect_select_security(&query.body, &mut query_tables, &mut has_star);
    let touches_sensitive = query_tables.iter().any(|t| {
        let low = t.to_ascii_lowercase();
        let bare = low.rsplit('.').next().unwrap_or(&low);
        sensitive_tables.contains(&low) || sensitive_tables.contains(bare)
    });
    if !touches_sensitive {
        return;
    }
    if has_star {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_select_star_sensitive".to_string(),
            severity: "high".to_string(),
            message: "SELECT * on sensitive table is disallowed".to_string(),
            snippet: "SELECT *".to_string(),
        });
    }
    if query.limit_clause.is_none() && query.fetch.is_none() {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_missing_limit_sensitive".to_string(),
            severity: "medium".to_string(),
            message: "query on sensitive table is missing LIMIT/FETCH".to_string(),
            snippet: query.to_string().chars().take(80).collect::<String>(),
        });
    }
}

fn collect_select_security(set_expr: &SetExpr, tables: &mut BTreeSet<String>, has_star: &mut bool) {
    match set_expr {
        SetExpr::Select(select) => {
            for item in &select.projection {
                if matches!(
                    item,
                    SelectItem::Wildcard(_) | SelectItem::QualifiedWildcard(_, _)
                ) {
                    *has_star = true;
                }
            }
            for twj in &select.from {
                collect_tables_from_factor(&twj.relation, tables);
                for join in &twj.joins {
                    collect_tables_from_factor(&join.relation, tables);
                }
            }
        }
        SetExpr::Query(inner) => {
            collect_select_security(&inner.body, tables, has_star);
        }
        SetExpr::SetOperation { left, right, .. } => {
            collect_select_security(left, tables, has_star);
            collect_select_security(right, tables, has_star);
        }
        _ => {}
    }
}

fn collect_tables_from_factor(factor: &TableFactor, tables: &mut BTreeSet<String>) {
    match factor {
        TableFactor::Table { name, .. } => {
            tables.insert(object_name_str(name));
        }
        TableFactor::Derived { subquery, .. } => {
            let mut ignore = false;
            collect_select_security(&subquery.body, tables, &mut ignore);
        }
        TableFactor::NestedJoin {
            table_with_joins, ..
        } => {
            collect_tables_from_factor(&table_with_joins.relation, tables);
            for join in &table_with_joins.joins {
                collect_tables_from_factor(&join.relation, tables);
            }
        }
        _ => {}
    }
}

fn scan_hardcoded_literals(sql: &str, findings: &mut Vec<SqlSecurityFinding>) {
    let mut i = 0;
    let bytes = sql.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            let start = i + 1;
            i = start;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            if let Some(lit) = sql.get(start..i) {
                check_literal_secret(lit, findings);
            }
            i += 1;
        } else {
            i += 1;
        }
    }
}

fn check_literal_secret(lit: &str, findings: &mut Vec<SqlSecurityFinding>) {
    let trimmed = lit.trim();
    if trimmed.is_empty() {
        return;
    }
    if is_cn_mobile_literal(trimmed) {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_hardcoded_cn_mobile".to_string(),
            severity: "high".to_string(),
            message: "hardcoded 11-digit CN mobile number detected in SQL literal".to_string(),
            snippet: mask_snippet(trimmed),
        });
    } else if is_cn_id_literal(trimmed) {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_hardcoded_cn_id".to_string(),
            severity: "high".to_string(),
            message: "hardcoded 18-char CN ID card pattern detected in SQL literal".to_string(),
            snippet: mask_snippet(trimmed),
        });
    } else if trimmed.starts_with("eyJ") && trimmed.matches('.').count() == 2 && trimmed.len() >= 24
    {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_hardcoded_jwt".to_string(),
            severity: "critical".to_string(),
            message: "hardcoded JWT token detected in SQL literal".to_string(),
            snippet: mask_snippet(trimmed),
        });
    } else if trimmed.starts_with("AKIA")
        && trimmed.len() == 20
        && trimmed[4..].bytes().all(|b| b.is_ascii_alphanumeric())
    {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_hardcoded_aws_key".to_string(),
            severity: "critical".to_string(),
            message: "hardcoded AKIA access key detected in SQL literal".to_string(),
            snippet: mask_snippet(trimmed),
        });
    } else if trimmed.starts_with("sk-") && trimmed.len() >= 20 {
        findings.push(SqlSecurityFinding {
            rule_id: "sql_hardcoded_api_key".to_string(),
            severity: "critical".to_string(),
            message: "hardcoded sk- API key detected in SQL literal".to_string(),
            snippet: mask_snippet(trimmed),
        });
    }
}

fn is_cn_mobile_literal(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 11
        && b[0] == b'1'
        && (b'3'..=b'9').contains(&b[1])
        && b.iter().all(|c| c.is_ascii_digit())
}

fn is_cn_id_literal(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 18
        && b[..17].iter().all(|c| c.is_ascii_digit())
        && (b[17].is_ascii_digit() || b[17] == b'X' || b[17] == b'x')
}

fn mask_snippet(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 6 {
        return "***".to_string();
    }
    let head: String = chars[..3].iter().collect();
    let tail: String = chars[chars.len() - 2..].iter().collect();
    format!("{head}***{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_cte_and_sanitizer_lineage() {
        let sql =
            "WITH base AS (SELECT u.id, SHA256(u.phone) AS phone_hash, u.email FROM users u) \
                   INSERT INTO dim_users (user_id, phone_h, email) \
                   SELECT id, phone_hash, email FROM base";
        let result = extract_column_lineage(sql, SqlDialect::Generic, None);
        assert!(result.tables_read.contains(&"users".to_string()));
        let phone_edge = result
            .edges
            .iter()
            .find(|e| e.target_column == "phone_h")
            .expect("phone_h edge");
        assert_eq!(phone_edge.source_table, "users");
        assert_eq!(phone_edge.source_column, "phone");
        assert!(phone_edge.is_sanitized);
        assert_eq!(phone_edge.sanitizer.as_deref(), Some("SHA256"));

        let email_edge = result
            .edges
            .iter()
            .find(|e| e.target_column == "email")
            .expect("email edge");
        assert!(!email_edge.is_sanitized);
    }

    #[test]
    fn extracts_union_all_and_window_and_case() {
        let sql = "SELECT CASE WHEN status = 'a' THEN phone ELSE mobile END AS contact, \
                   ROW_NUMBER() OVER (PARTITION BY id ORDER BY updated_at) AS rn \
                   FROM t1 \
                   UNION ALL \
                   SELECT tel AS contact, 1 AS rn FROM t2";
        let result = extract_column_lineage(sql, SqlDialect::Generic, Some("out_tbl"));
        let contact_sources: BTreeSet<String> = result
            .edges
            .iter()
            .filter(|e| e.target_column == "contact")
            .map(|e| format!("{}.{}", e.source_table, e.source_column))
            .collect();
        assert!(contact_sources.contains("t1.phone"));
        assert!(contact_sources.contains("t1.mobile"));
        assert!(contact_sources.contains("t2.tel"));
        assert!(result
            .edges
            .iter()
            .any(|e| e.target_column == "rn" && e.source_column == "updated_at"));
    }

    #[test]
    fn lints_select_star_limit_literals_and_view() {
        let sens_tables = vec!["users".to_string()];
        let sens_cols = vec![("users".to_string(), "phone".to_string())];

        let q = "SELECT * FROM users WHERE phone = '13812345678'";
        let findings = lint_sql_security(q, SqlDialect::Generic, &sens_tables, &sens_cols);
        let rules: BTreeSet<String> = findings.into_iter().map(|f| f.rule_id).collect();
        assert!(rules.contains("sql_select_star_sensitive"));
        assert!(rules.contains("sql_missing_limit_sensitive"));
        assert!(rules.contains("sql_hardcoded_cn_mobile"));

        let v = "CREATE VIEW v_users AS SELECT id, phone FROM users";
        let v_findings = lint_sql_security(v, SqlDialect::Generic, &sens_tables, &sens_cols);
        assert!(v_findings
            .iter()
            .any(|f| f.rule_id == "sql_view_exposes_sensitive"));

        let v_safe = "CREATE VIEW v_users_safe AS SELECT id, SHA256(phone) AS phone FROM users";
        let safe_findings =
            lint_sql_security(v_safe, SqlDialect::Generic, &sens_tables, &sens_cols);
        assert!(!safe_findings
            .iter()
            .any(|f| f.rule_id == "sql_view_exposes_sensitive"));
    }

    #[test]
    fn lints_jwt_aws_and_api_keys() {
        let sql = "SELECT 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc123456', 'AKIAIOSFODNN7EXAMPLE', 'sk-1234567890abcdefghij'";
        let findings = lint_sql_security(sql, SqlDialect::Generic, &[], &[]);
        let rules: BTreeSet<String> = findings.into_iter().map(|f| f.rule_id).collect();
        assert!(rules.contains("sql_hardcoded_jwt"));
        assert!(rules.contains("sql_hardcoded_aws_key"));
        assert!(rules.contains("sql_hardcoded_api_key"));
    }
}

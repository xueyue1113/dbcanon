//! Deterministic SQL lineage extraction on top of `sqlparser`.
//!
//! Every relation this module emits is backed by the statement text it came from, and every
//! construct it cannot resolve turns into an issue instead of a guess.

use std::collections::HashMap;

use sqlparser::ast::{
    Expr, FunctionArg, FunctionArgExpr, FunctionArguments, Ident, JoinOperator, ObjectName,
    ObjectNamePart, Query, Select, SelectItem, SetExpr, Statement, TableFactor, TableObject,
};
use sqlparser::dialect::{GenericDialect, MySqlDialect, PostgreSqlDialect};
use sqlparser::parser::Parser;

use crate::lineage::builder::{extract_container_task_name, GraphBuilder};
use crate::lineage::model::{
    edge_id, find_field, normalize_name, ConfidenceLevel, EvidenceRef, EvidenceType, FieldOrigin,
    IssueSeverity, LineageEdge, LineageFileRef, LineageGraph, NodeKind, RelationType,
    TransformType, VerificationStatus,
};

/// Parser name recorded on every SQL edge.
pub const PARSER_NAME: &str = "sqlparser";
/// Parser version recorded on every SQL edge.
pub const PARSER_VERSION: &str = "0.59";
/// Parser label recorded on the file reference.
pub const PARSER_LABEL: &str = "sqlparser-0.59";

const AGGREGATE_FUNCTIONS: [&str; 8] = [
    "SUM",
    "COUNT",
    "AVG",
    "MIN",
    "MAX",
    "TOTAL",
    "GROUP_CONCAT",
    "STDDEV",
];

const DYNAMIC_MARKERS: [&str; 7] = [
    "PREPARE ",
    "EXECUTE ",
    "EXECUTE IMMEDIATE",
    "SP_EXECUTESQL",
    "CREATE PROCEDURE",
    "CREATE FUNCTION",
    "DELIMITER ",
];

const QUOTED_STATEMENT_MARKERS: [&str; 4] = ["'SELECT", "'INSERT", "'UPDATE", "'DELETE"];

const SESSION_CONTROL: [&str; 15] = [
    "SET",
    "USE",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "START",
    "SHOW",
    "DESCRIBE",
    "DESC",
    "EXPLAIN",
    "ANALYZE",
    "OPTIMIZE",
    "MSCK",
    "REFRESH",
    "DELIMITER",
];

/// One SQL statement sliced out of the file, with the lines it occupies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementChunk {
    pub text: String,
    pub start_line: usize,
    pub end_line: usize,
}

/// What one SQL file contributed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SqlFileReport {
    pub statements: usize,
    pub parsed_statements: usize,
    pub failed_statements: usize,
}

/// A base column a value ultimately comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub node_id: String,
    pub field: String,
}

/// One column produced by a SELECT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputColumn {
    pub name: Option<String>,
    pub origins: Vec<Origin>,
    pub transform: TransformType,
    pub expression: Option<String>,
    pub ambiguous: bool,
}

/// A base table read by a query, with the join shape that brought it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRef {
    pub node_id: String,
    pub join_kind: String,
}

/// Everything a query produces once CTEs and subqueries are expanded.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedSelect {
    pub outputs: Vec<OutputColumn>,
    pub reads: Vec<ReadRef>,
    pub wildcard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SourceKind {
    Table,
    Projected(Vec<OutputColumn>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScopeEntry {
    node_id: String,
    qualifier: String,
    kind: SourceKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldMatch {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lookup {
    origins: Vec<Origin>,
    ambiguous: bool,
    expression: Option<String>,
    transform: TransformType,
}

impl Default for Lookup {
    fn default() -> Self {
        Self {
            origins: Vec::new(),
            ambiguous: false,
            expression: None,
            transform: TransformType::Unknown,
        }
    }
}

impl Lookup {
    fn from_origin(origin: Origin) -> Self {
        Self {
            origins: vec![origin],
            ..Self::default()
        }
    }

    fn merge(&mut self, other: Lookup) {
        for origin in other.origins {
            if !self.origins.contains(&origin) {
                self.origins.push(origin);
            }
        }
        self.ambiguous |= other.ambiguous;
        match (&self.expression, &other.expression) {
            (None, Some(_)) => {
                self.expression = other.expression;
                self.transform = other.transform;
            }
            (Some(left), Some(right)) if left != right => {
                self.expression = None;
                self.transform = TransformType::Unknown;
            }
            _ => {}
        }
    }
}

/// Splits a SQL file into statements, keeping line numbers and verbatim text.
pub fn split_statements(content: &str) -> Vec<StatementChunk> {
    let chars: Vec<char> = content.chars().collect();
    let mut chunks = Vec::new();
    let mut index = 0usize;
    let mut start = 0usize;
    let mut depth = 0usize;
    while index < chars.len() {
        let current = chars[index];
        if current == '\'' || current == '"' || current == '`' {
            index = skip_quoted(&chars, index);
            continue;
        }
        if current == '-' && chars.get(index + 1) == Some(&'-') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if current == '/' && chars.get(index + 1) == Some(&'*') {
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            index = (index + 2).min(chars.len());
            continue;
        }
        if current == '(' {
            depth += 1;
        } else if current == ')' {
            depth = depth.saturating_sub(1);
        } else if current == ';' && depth == 0 {
            if let Some(chunk) = slice_chunk(&chars, start, index) {
                chunks.push(chunk);
            }
            start = index + 1;
        }
        index += 1;
    }
    if let Some(chunk) = slice_chunk(&chars, start, chars.len()) {
        chunks.push(chunk);
    }
    chunks
}

fn skip_quoted(chars: &[char], start: usize) -> usize {
    let quote = chars[start];
    let mut index = start + 1;
    while index < chars.len() {
        if chars[index] == '\\' && quote != '`' {
            index += 2;
            continue;
        }
        if chars[index] == quote {
            if chars.get(index + 1) == Some(&quote) {
                index += 2;
                continue;
            }
            return index + 1;
        }
        index += 1;
    }
    chars.len()
}

fn slice_chunk(chars: &[char], from: usize, to: usize) -> Option<StatementChunk> {
    let slice = chars.get(from..to)?;
    let first = slice.iter().position(|ch| !ch.is_whitespace())?;
    let last = slice.iter().rposition(|ch| !ch.is_whitespace())?;
    let text: String = slice[first..=last].iter().collect();
    let line_of = |offset: usize| -> usize {
        chars[..from + offset]
            .iter()
            .filter(|ch| **ch == '\n')
            .count()
            + 1
    };
    Some(StatementChunk {
        text,
        start_line: line_of(first),
        end_line: line_of(last),
    })
}

/// Parses one SQL file and pushes nodes, edges and issues into the graph.
pub fn parse_sql_file(
    graph: &mut LineageGraph,
    file: &LineageFileRef,
    content: &str,
    run_id: &str,
    now: &str,
) -> SqlFileReport {
    let container_task = extract_container_task_name(&file.name);
    let mut extractor = Extractor {
        builder: GraphBuilder::new(graph, run_id, now),
        file: file.clone(),
        ctes: Vec::new(),
        job_node: None,
        container_task,
        evidence: EvidenceRef {
            file_id: file.file_id.clone(),
            file_version: file.sha256.clone(),
            start_line: 0,
            end_line: 0,
            quote: String::new(),
        },
    };
    extractor.run(content)
}

struct Extractor<'a> {
    builder: GraphBuilder<'a>,
    file: LineageFileRef,
    ctes: Vec<HashMap<String, Vec<OutputColumn>>>,
    job_node: Option<String>,
    container_task: Option<String>,
    evidence: EvidenceRef,
}

impl<'a> Extractor<'a> {
    fn run(&mut self, content: &str) -> SqlFileReport {
        let mut report = SqlFileReport::default();
        let chunks = split_statements(content);
        if chunks.is_empty() {
            self.builder.push_issue(
                IssueSeverity::Warning,
                "unparsed_file",
                format!("SQL 文件没有任何可解析的语句：{}", self.file.name),
                Some(&self.file.file_id),
                None,
                None,
            );
            return report;
        }
        for chunk in chunks {
            report.statements += 1;
            let statements = match parse_with_fallback(&chunk.text) {
                Ok(statements) => statements,
                Err(message) => {
                    if is_session_control(&chunk.text) && dynamic_reason(&chunk.text).is_none() {
                        report.statements -= 1;
                        continue;
                    }
                    let recovered = split_missing_semicolons(&chunk);
                    if recovered.len() >= 2 {
                        let parsed_list: Vec<_> = recovered
                            .iter()
                            .map(|sub| parse_with_fallback(&sub.text))
                            .collect();
                        if parsed_list.iter().any(|res| res.is_ok()) {
                            report.statements -= 1;
                            for (sub, res) in recovered.into_iter().zip(parsed_list) {
                                report.statements += 1;
                                match res {
                                    Ok(stmts) if stmts.is_empty() => {
                                        report.statements -= 1;
                                    }
                                    Ok(stmts) => {
                                        report.parsed_statements += 1;
                                        for statement in &stmts {
                                            self.use_chunk(&sub);
                                            self.handle_statement(statement, &sub);
                                        }
                                    }
                                    Err(sub_err) => {
                                        if is_session_control(&sub.text)
                                            && dynamic_reason(&sub.text).is_none()
                                        {
                                            report.statements -= 1;
                                            continue;
                                        }
                                        report.failed_statements += 1;
                                        self.report_unparsed(&sub, &sub_err);
                                    }
                                }
                            }
                            continue;
                        }
                    }
                    report.failed_statements += 1;
                    self.report_unparsed(&chunk, &message);
                    continue;
                }
            };
            if statements.is_empty() {
                report.statements -= 1;
                continue;
            }
            report.parsed_statements += 1;
            for statement in &statements {
                self.use_chunk(&chunk);
                self.handle_statement(statement, &chunk);
            }
        }
        report
    }

    fn use_chunk(&mut self, chunk: &StatementChunk) {
        self.evidence = EvidenceRef {
            file_id: self.file.file_id.clone(),
            file_version: self.file.sha256.clone(),
            start_line: chunk.start_line,
            end_line: chunk.end_line,
            quote: chunk.text.clone(),
        };
    }

    fn report_unparsed(&mut self, chunk: &StatementChunk, message: &str) {
        match dynamic_reason(&chunk.text) {
            Some(reason) => self.builder.push_issue(
                IssueSeverity::Warning,
                "dynamic_sql",
                format!("动态 SQL（{reason}）无法静态解析：{message}"),
                Some(&self.file.file_id),
                Some(chunk.start_line),
                None,
            ),
            None => self.builder.push_issue(
                IssueSeverity::Warning,
                "unparsed_statement",
                format!("语句无法解析：{message}"),
                Some(&self.file.file_id),
                Some(chunk.start_line),
                None,
            ),
        }
    }

    fn job_node(&mut self) -> String {
        if let Some(id) = &self.job_node {
            return id.clone();
        }
        let evidence = self.evidence.clone();
        let id = self.builder.ensure_job_node(&self.file, Some(evidence));
        self.job_node = Some(id.clone());
        id
    }

    fn set_task_description_if_empty(&mut self, node_id: &str) {
        if let Some(node) = self.builder.graph_mut().node_mut(node_id) {
            if node.description.is_none() {
                node.description = Some(format!("加工脚本：{}", self.file.name));
            }
        }
    }

    fn container_target_node(&mut self, task_name: &str) -> String {
        let evidence = self.evidence.clone();
        let target = self
            .builder
            .ensure_node(task_name, NodeKind::Table, Some(evidence));
        if let Some(node) = self.builder.graph_mut().node_mut(&target) {
            if node.schema.as_deref().is_some_and(|s| {
                s.ends_with(|c: char| c.is_ascii_digit())
                    && node.name.starts_with(|c: char| c.is_ascii_digit())
            }) {
                node.schema = None;
                node.name = task_name.to_string();
            }
            if node.description.is_none() {
                node.description = Some(format!("加工脚本：{}", self.file.name));
            }
        }
        target
    }

    fn handle_statement(&mut self, statement: &Statement, chunk: &StatementChunk) {
        match statement {
            Statement::Query(query) => {
                if let SetExpr::Insert(inner) = query.body.as_ref() {
                    let mut pushed = false;
                    if let Some(with) = &query.with {
                        let _ = self.push_ctes(with);
                        pushed = true;
                    }
                    self.handle_statement(inner, chunk);
                    if pushed {
                        self.ctes.pop();
                    }
                    return;
                }
                let resolved = self.resolve_query(query);
                if resolved.reads.is_empty() {
                    return;
                }
                let target = if let Some(task_name) = self.container_task.clone() {
                    self.container_target_node(&task_name)
                } else {
                    self.job_node()
                };
                self.emit_reads_excluding(&resolved.reads, &target);
                self.emit_outputs(&resolved, &target, &[], chunk);
            }
            Statement::Insert(insert) => {
                let Some(target_raw) = insert_target(&insert.table) else {
                    self.report_unparsed(chunk, "INSERT 目标不是表名");
                    return;
                };
                let evidence = self.evidence.clone();
                let target = self
                    .builder
                    .ensure_node(&target_raw, NodeKind::Table, Some(evidence));
                for column in &insert.columns {
                    self.builder
                        .add_field(&target, &column.value, None, FieldOrigin::Parsed);
                }
                if self.container_task.is_some() {
                    self.set_task_description_if_empty(&target);
                } else {
                    let job = self.job_node();
                    self.emit_write(&job, &target);
                }
                let Some(source) = &insert.source else {
                    return;
                };
                let resolved = self.resolve_query(source);
                let names: Vec<String> = insert
                    .columns
                    .iter()
                    .map(|column| column.value.clone())
                    .collect();
                self.emit_reads_excluding(&resolved.reads, &target);
                self.emit_outputs(&resolved, &target, &names, chunk);
            }
            Statement::CreateTable(create) => {
                let raw = object_name_string(&create.name);
                let evidence = self.evidence.clone();
                let target = self
                    .builder
                    .ensure_node(&raw, NodeKind::Table, Some(evidence));
                if create.temporary {
                    if let Some(node) = self.builder.graph_mut().node_mut(&target) {
                        if node.description.is_none() {
                            node.description = Some("临时表".to_string());
                        }
                    }
                }
                for column in &create.columns {
                    self.builder.add_field(
                        &target,
                        &column.name.value,
                        Some(column.data_type.to_string()),
                        FieldOrigin::Declared,
                    );
                }
                let Some(query) = &create.query else {
                    return;
                };
                let resolved = self.resolve_query(query);
                if self.container_task.is_some() {
                    self.set_task_description_if_empty(&target);
                } else {
                    let job = self.job_node();
                    self.emit_write(&job, &target);
                }
                self.emit_reads_excluding(&resolved.reads, &target);
                self.emit_outputs(&resolved, &target, &[], chunk);
            }
            Statement::CreateView { name, query, .. } => {
                let raw = object_name_string(name);
                let evidence = self.evidence.clone();
                let target = self
                    .builder
                    .ensure_node(&raw, NodeKind::View, Some(evidence));
                let resolved = self.resolve_query(query);
                if self.container_task.is_some() {
                    self.set_task_description_if_empty(&target);
                } else {
                    let job = self.job_node();
                    self.emit_write(&job, &target);
                }
                self.emit_reads_excluding(&resolved.reads, &target);
                self.emit_outputs(&resolved, &target, &[], chunk);
            }
            _ => {
                if let Some(reason) = dynamic_reason(&chunk.text) {
                    self.builder.push_issue(
                        IssueSeverity::Warning,
                        "dynamic_sql",
                        format!("动态 SQL（{reason}）不产生字段级血缘"),
                        Some(&self.file.file_id),
                        Some(chunk.start_line),
                        None,
                    );
                    return;
                }
                if is_session_control(&chunk.text) {
                    return;
                }
                self.builder.push_issue(
                    IssueSeverity::Info,
                    "unparsed_statement",
                    format!("语句类型不产生血缘：{}", first_keyword(&chunk.text)),
                    Some(&self.file.file_id),
                    Some(chunk.start_line),
                    None,
                );
            }
        }
    }

    fn emit_write(&mut self, job: &str, target: &str) {
        if job == target {
            return;
        }
        let edge = self.skeleton(job, target, None, None, RelationType::Write, None);
        self.builder.push_edge(edge);
    }

    fn emit_reads_excluding(&mut self, reads: &[ReadRef], target: &str) {
        for read in reads.iter().filter(|read| read.node_id != target) {
            self.emit_read(read, target);
        }
    }

    fn emit_read(&mut self, read: &ReadRef, target: &str) {
        if read.node_id == target {
            return;
        }
        let relation = if read.join_kind == "from" {
            RelationType::Read
        } else {
            RelationType::Join
        };
        let mut edge = self.skeleton(&read.node_id, target, None, None, relation, None);
        edge.inference_reason = Some(format!("join={}", read.join_kind));
        self.builder.push_edge(edge);
    }

    fn skeleton(
        &self,
        source: &str,
        target: &str,
        source_field: Option<&str>,
        target_field: Option<&str>,
        relation: RelationType,
        transform: Option<TransformType>,
    ) -> LineageEdge {
        LineageEdge {
            id: edge_id(source, target, source_field, target_field, relation),
            source_node_id: source.to_string(),
            target_node_id: target.to_string(),
            source_field_id: source_field.map(|value| value.to_string()),
            target_field_id: target_field.map(|value| value.to_string()),
            relation_type: relation,
            transform_type: transform,
            expression: None,
            evidence_type: EvidenceType::ParserAst,
            evidence_refs: vec![self.evidence.clone()],
            source_expression: Some(first_line(&self.evidence.quote)),
            parser_name: Some(PARSER_NAME.to_string()),
            parser_version: Some(PARSER_VERSION.to_string()),
            ai_model: None,
            analysis_run_id: self.builder.run_id.clone(),
            verification_status: VerificationStatus::Parsed,
            inference_reason: None,
            confidence_level: ConfidenceLevel::High,
            created_at: self.builder.now.clone(),
            reviewed_by: None,
            reviewed_at: None,
            review_note: None,
        }
    }

    fn emit_outputs(
        &mut self,
        resolved: &ResolvedSelect,
        target: &str,
        names: &[String],
        chunk: &StatementChunk,
    ) {
        if resolved.wildcard {
            let file_id = self.file.file_id.clone();
            let file_name = self.file.name.clone();
            self.builder.push_issue(
                IssueSeverity::Warning,
                "wildcard_select",
                format!(
                    "SELECT * 无法确定字段级映射，仅保留表级关系（{file_name} 第 {} 行）",
                    chunk.start_line
                ),
                Some(&file_id),
                Some(chunk.start_line),
                None,
            );
        }
        for (index, output) in resolved.outputs.iter().enumerate() {
            let target_field = names
                .get(index)
                .filter(|name| !name.is_empty())
                .cloned()
                .or_else(|| output.name.clone())
                .filter(|name| !name.is_empty());
            let file_id = self.file.file_id.clone();
            let file_name = self.file.name.clone();
            let Some(target_field) = target_field else {
                if !output.origins.is_empty() {
                    self.builder.push_issue(
                        IssueSeverity::Info,
                        "unmapped_column",
                        format!(
                            "输出列没有名字，无法建立字段级关系（{file_name} 第 {} 行）",
                            chunk.start_line
                        ),
                        Some(&file_id),
                        Some(chunk.start_line),
                        None,
                    );
                }
                continue;
            };
            self.builder
                .add_field(target, &target_field, None, FieldOrigin::Parsed);
            for origin in &output.origins {
                let edge = self.field_edge(origin, target, &target_field, output);
                let edge_id = edge.id.clone();
                self.builder.push_edge(edge);
                if output.ambiguous {
                    self.builder.push_issue(
                        IssueSeverity::Warning,
                        "ambiguous_column",
                        format!(
                            "字段 {target_field} 在多个来源表出现且未带表限定（{file_name} 第 {} 行）",
                            chunk.start_line
                        ),
                        Some(&file_id),
                        Some(chunk.start_line),
                        Some(&edge_id),
                    );
                }
            }
        }
    }

    fn field_edge(
        &self,
        origin: &Origin,
        target: &str,
        target_field: &str,
        output: &OutputColumn,
    ) -> LineageEdge {
        let transform = match output.transform {
            TransformType::Passthrough if !origin.field.eq_ignore_ascii_case(target_field) => {
                TransformType::Rename
            }
            other => other,
        };
        let relation_type = match transform {
            TransformType::Passthrough | TransformType::Unknown => RelationType::FieldMapping,
            TransformType::Rename => RelationType::Rename,
            TransformType::Transform => RelationType::Transform,
            TransformType::Aggregate => RelationType::Aggregate,
        };
        let mut edge = self.skeleton(
            &origin.node_id,
            target,
            Some(&origin.field),
            Some(target_field),
            relation_type,
            Some(transform),
        );
        edge.expression = output.expression.clone();
        if output.ambiguous {
            edge.verification_status = VerificationStatus::ReviewRequired;
        }
        edge
    }

    fn push_ctes(&mut self, with: &sqlparser::ast::With) -> Vec<ReadRef> {
        let mut reads: Vec<ReadRef> = Vec::new();
        self.ctes.push(HashMap::new());
        for cte in &with.cte_tables {
            let name = normalize_name(&cte.alias.name.value);
            if let Some(scope) = self.ctes.last_mut() {
                scope.insert(name.clone(), Vec::new());
            }
            let inner = self.resolve_query(&cte.query);
            reads.extend(inner.reads);
            if let Some(scope) = self.ctes.last_mut() {
                scope.insert(name, inner.outputs);
            }
        }
        reads
    }

    fn resolve_query(&mut self, query: &Query) -> ResolvedSelect {
        let mut reads: Vec<ReadRef> = Vec::new();
        let mut pushed = false;
        if let Some(with) = &query.with {
            reads.extend(self.push_ctes(with));
            pushed = true;
        }
        let mut resolved = self.resolve_set_expr(&query.body);
        if pushed {
            self.ctes.pop();
        }
        reads.extend(resolved.reads);
        resolved.reads = reads;
        resolved
    }

    fn resolve_set_expr(&mut self, body: &SetExpr) -> ResolvedSelect {
        match body {
            SetExpr::Select(select) => self.resolve_select(select),
            SetExpr::Query(query) => self.resolve_query(query),
            SetExpr::SetOperation { left, right, .. } => {
                let mut left = self.resolve_set_expr(left);
                let mut right = self.resolve_set_expr(right);
                left.reads.append(&mut right.reads);
                left.wildcard = left.wildcard || right.wildcard;
                for (index, other) in right.outputs.into_iter().enumerate() {
                    match left.outputs.get_mut(index) {
                        Some(existing) => {
                            for origin in other.origins {
                                if !existing.origins.contains(&origin) {
                                    existing.origins.push(origin);
                                }
                            }
                            existing.ambiguous = existing.ambiguous || other.ambiguous;
                            if existing.expression.is_none() {
                                existing.expression = other.expression;
                                existing.transform = other.transform;
                            }
                        }
                        None => left.outputs.push(other),
                    }
                }
                left
            }
            _ => ResolvedSelect::default(),
        }
    }

    fn resolve_select(&mut self, select: &Select) -> ResolvedSelect {
        let mut scope: Vec<ScopeEntry> = Vec::new();
        let mut reads: Vec<ReadRef> = Vec::new();
        for table in &select.from {
            self.add_table_factor(&table.relation, &mut scope, &mut reads, "from");
            for join in &table.joins {
                let kind = join_kind(&join.join_operator);
                self.add_table_factor(&join.relation, &mut scope, &mut reads, kind);
            }
        }
        let mut outputs = Vec::new();
        let mut wildcard = false;
        for item in &select.projection {
            match item {
                SelectItem::Wildcard(_) => wildcard = true,
                SelectItem::QualifiedWildcard(_, _) => wildcard = true,
                SelectItem::UnnamedExpr(expr) => {
                    let name = expr_output_name(expr);
                    outputs.push(self.resolve_expr(expr, &scope, name));
                }
                SelectItem::ExprWithAlias { expr, alias } => {
                    outputs.push(self.resolve_expr(expr, &scope, Some(alias.value.clone())));
                }
            }
        }
        ResolvedSelect {
            outputs,
            reads,
            wildcard,
        }
    }

    fn add_table_factor(
        &mut self,
        factor: &TableFactor,
        scope: &mut Vec<ScopeEntry>,
        reads: &mut Vec<ReadRef>,
        kind: &str,
    ) {
        match factor {
            TableFactor::Table { name, alias, .. } => {
                let raw = object_name_string(name);
                let normalized = normalize_name(&raw);
                if let Some(outputs) = self.cte_outputs(&normalized) {
                    let qualifier = alias
                        .as_ref()
                        .map(|alias| alias.name.value.to_ascii_lowercase())
                        .unwrap_or_else(|| normalized.clone());
                    scope.push(ScopeEntry {
                        node_id: String::new(),
                        qualifier,
                        kind: SourceKind::Projected(outputs),
                    });
                    return;
                }
                let evidence = self.evidence.clone();
                let node_id = self
                    .builder
                    .ensure_node(&raw, NodeKind::Table, Some(evidence));
                let qualifier = alias
                    .as_ref()
                    .map(|alias| alias.name.value.to_ascii_lowercase())
                    .unwrap_or_else(|| {
                        normalized
                            .rsplit('.')
                            .next()
                            .unwrap_or(&normalized)
                            .to_string()
                    });
                scope.push(ScopeEntry {
                    node_id: node_id.clone(),
                    qualifier,
                    kind: SourceKind::Table,
                });
                if !reads.iter().any(|read| read.node_id == node_id) {
                    reads.push(ReadRef {
                        node_id,
                        join_kind: kind.to_string(),
                    });
                }
            }
            TableFactor::Derived {
                subquery, alias, ..
            } => {
                let resolved = self.resolve_query(subquery);
                reads.extend(resolved.reads);
                let qualifier = alias
                    .as_ref()
                    .map(|alias| alias.name.value.to_ascii_lowercase())
                    .unwrap_or_default();
                scope.push(ScopeEntry {
                    node_id: String::new(),
                    qualifier,
                    kind: SourceKind::Projected(resolved.outputs),
                });
            }
            TableFactor::NestedJoin {
                table_with_joins, ..
            } => {
                self.add_table_factor(&table_with_joins.relation, scope, reads, kind);
                for join in &table_with_joins.joins {
                    let inner = join_kind(&join.join_operator);
                    self.add_table_factor(&join.relation, scope, reads, inner);
                }
            }
            _ => {}
        }
    }

    fn cte_outputs(&self, normalized: &str) -> Option<Vec<OutputColumn>> {
        for scope in self.ctes.iter().rev() {
            if let Some(outputs) = scope.get(normalized) {
                return Some(outputs.clone());
            }
        }
        None
    }

    fn resolve_expr(
        &mut self,
        expr: &Expr,
        scope: &[ScopeEntry],
        name: Option<String>,
    ) -> OutputColumn {
        match expr {
            Expr::Identifier(identifier) => {
                let lookup = self.resolve_unqualified(&identifier.value, scope);
                finalize_lookup(name, lookup)
            }
            Expr::CompoundIdentifier(parts) => {
                let lookup = self.resolve_qualified(parts, scope);
                finalize_lookup(name, lookup)
            }
            Expr::Function(function) => {
                let function_name = function.name.to_string().to_ascii_uppercase();
                let aggregate = function.over.is_none()
                    && AGGREGATE_FUNCTIONS.contains(&function_name.as_str());
                let mut lookup = Lookup::default();
                collect_function_origins(self, &function.args, scope, &mut lookup);
                let transform = if aggregate {
                    TransformType::Aggregate
                } else {
                    TransformType::Transform
                };
                OutputColumn {
                    name,
                    origins: lookup.origins,
                    transform,
                    expression: Some(function.to_string()),
                    ambiguous: lookup.ambiguous,
                }
            }
            other => {
                let mut lookup = Lookup::default();
                collect_expr_origins(self, other, scope, &mut lookup);
                OutputColumn {
                    name,
                    origins: lookup.origins,
                    transform: TransformType::Transform,
                    expression: Some(other.to_string()),
                    ambiguous: lookup.ambiguous,
                }
            }
        }
    }

    fn resolve_unqualified(&mut self, name: &str, scope: &[ScopeEntry]) -> Lookup {
        if scope.is_empty() {
            return Lookup::default();
        }
        if scope.len() == 1 {
            let entry = scope[0].clone();
            return self.lookup_in_entry(&entry, name);
        }
        let mut definite = Lookup::default();
        let mut definite_count = 0usize;
        let mut maybe: Vec<ScopeEntry> = Vec::new();
        for entry in scope {
            match self.entry_match(entry, name) {
                FieldMatch::Yes => {
                    let found = self.lookup_in_entry(entry, name);
                    definite.merge(found);
                    definite_count += 1;
                }
                FieldMatch::Unknown => maybe.push(entry.clone()),
                FieldMatch::No => {}
            }
        }
        if definite_count == 1 {
            return definite;
        }
        if definite_count == 0 && maybe.len() == 1 {
            let entry = maybe[0].clone();
            return self.lookup_in_entry(&entry, name);
        }
        if definite_count == 0 && maybe.is_empty() {
            return Lookup::default();
        }
        let mut combined = definite;
        for entry in &maybe {
            let entry = entry.clone();
            let found = self.lookup_in_entry(&entry, name);
            combined.merge(found);
        }
        combined.ambiguous = true;
        combined
    }

    fn resolve_qualified(&mut self, parts: &[Ident], scope: &[ScopeEntry]) -> Lookup {
        if parts.len() < 2 {
            return Lookup::default();
        }
        let field = parts[parts.len() - 1].value.clone();
        let qualifier = parts[parts.len() - 2].value.to_ascii_lowercase();
        let found = scope
            .iter()
            .find(|entry| entry.qualifier == qualifier)
            .cloned();
        match found {
            Some(entry) => self.lookup_in_entry(&entry, &field),
            None => Lookup::default(),
        }
    }

    fn entry_match(&self, entry: &ScopeEntry, name: &str) -> FieldMatch {
        match &entry.kind {
            SourceKind::Table => match self.builder.graph().node(&entry.node_id) {
                Some(node) if !node.fields.is_empty() => {
                    if find_field(node, name).is_some() {
                        FieldMatch::Yes
                    } else {
                        FieldMatch::No
                    }
                }
                _ => FieldMatch::Unknown,
            },
            SourceKind::Projected(outputs) => {
                if outputs.iter().any(|output| output_matches(output, name)) {
                    FieldMatch::Yes
                } else {
                    FieldMatch::No
                }
            }
        }
    }

    fn lookup_in_entry(&mut self, entry: &ScopeEntry, name: &str) -> Lookup {
        match &entry.kind {
            SourceKind::Table => {
                let stored = self
                    .builder
                    .graph()
                    .node(&entry.node_id)
                    .and_then(|node| find_field(node, name))
                    .map(|field| field.id.clone())
                    .unwrap_or_else(|| name.to_string());
                self.builder
                    .add_field(&entry.node_id, &stored, None, FieldOrigin::Parsed);
                Lookup::from_origin(Origin {
                    node_id: entry.node_id.clone(),
                    field: stored,
                })
            }
            SourceKind::Projected(outputs) => {
                match outputs.iter().find(|output| output_matches(output, name)) {
                    Some(output) => Lookup {
                        origins: output.origins.clone(),
                        ambiguous: output.ambiguous,
                        expression: output.expression.clone(),
                        transform: output.transform,
                    },
                    None => Lookup::default(),
                }
            }
        }
    }
}

fn output_matches(output: &OutputColumn, name: &str) -> bool {
    output
        .name
        .as_deref()
        .map(|value| value.eq_ignore_ascii_case(name))
        .unwrap_or(false)
}

fn collect_function_origins(
    extractor: &mut Extractor<'_>,
    args: &FunctionArguments,
    scope: &[ScopeEntry],
    lookup: &mut Lookup,
) {
    match args {
        FunctionArguments::None => {}
        FunctionArguments::Subquery(query) => {
            let resolved = extractor.resolve_query(query);
            for output in resolved.outputs {
                lookup.merge(Lookup {
                    origins: output.origins,
                    ambiguous: output.ambiguous,
                    expression: output.expression,
                    transform: output.transform,
                });
            }
        }
        FunctionArguments::List(list) => {
            for arg in &list.args {
                match arg {
                    FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) => {
                        collect_expr_origins(extractor, expr, scope, lookup)
                    }
                    FunctionArg::Named { arg, .. } | FunctionArg::ExprNamed { arg, .. } => {
                        if let FunctionArgExpr::Expr(expr) = arg {
                            collect_expr_origins(extractor, expr, scope, lookup)
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn collect_expr_origins(
    extractor: &mut Extractor<'_>,
    expr: &Expr,
    scope: &[ScopeEntry],
    lookup: &mut Lookup,
) {
    match expr {
        Expr::Identifier(identifier) => {
            let found = extractor.resolve_unqualified(&identifier.value, scope);
            lookup.merge(found);
        }
        Expr::CompoundIdentifier(parts) => {
            let found = extractor.resolve_qualified(parts, scope);
            lookup.merge(found);
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_expr_origins(extractor, left, scope, lookup);
            collect_expr_origins(extractor, right, scope, lookup);
        }
        Expr::UnaryOp { expr, .. }
        | Expr::Nested(expr)
        | Expr::Cast { expr, .. }
        | Expr::IsNull(expr)
        | Expr::IsNotNull(expr)
        | Expr::IsTrue(expr)
        | Expr::IsFalse(expr)
        | Expr::IsNotTrue(expr)
        | Expr::IsNotFalse(expr)
        | Expr::IsUnknown(expr)
        | Expr::IsNotUnknown(expr) => {
            collect_expr_origins(extractor, expr, scope, lookup);
        }
        Expr::IsDistinctFrom(left, right) | Expr::IsNotDistinctFrom(left, right) => {
            collect_expr_origins(extractor, left, scope, lookup);
            collect_expr_origins(extractor, right, scope, lookup);
        }
        Expr::Between {
            expr, low, high, ..
        } => {
            collect_expr_origins(extractor, expr, scope, lookup);
            collect_expr_origins(extractor, low, scope, lookup);
            collect_expr_origins(extractor, high, scope, lookup);
        }
        Expr::InList { expr, list, .. } => {
            collect_expr_origins(extractor, expr, scope, lookup);
            for item in list {
                collect_expr_origins(extractor, item, scope, lookup);
            }
        }
        Expr::InSubquery { expr, subquery, .. } => {
            collect_expr_origins(extractor, expr, scope, lookup);
            let resolved = extractor.resolve_query(subquery);
            for output in resolved.outputs {
                lookup.merge(Lookup {
                    origins: output.origins,
                    ambiguous: output.ambiguous,
                    expression: output.expression,
                    transform: output.transform,
                });
            }
        }
        Expr::Like { expr, pattern, .. } | Expr::ILike { expr, pattern, .. } => {
            collect_expr_origins(extractor, expr, scope, lookup);
            collect_expr_origins(extractor, pattern, scope, lookup);
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            if let Some(operand) = operand {
                collect_expr_origins(extractor, operand, scope, lookup);
            }
            for when in conditions {
                collect_expr_origins(extractor, &when.condition, scope, lookup);
                collect_expr_origins(extractor, &when.result, scope, lookup);
            }
            if let Some(result) = else_result {
                collect_expr_origins(extractor, result, scope, lookup);
            }
        }
        Expr::Function(function) => {
            collect_function_origins(extractor, &function.args, scope, lookup);
        }
        Expr::Subquery(query) => {
            let resolved = extractor.resolve_query(query);
            for output in resolved.outputs {
                lookup.merge(Lookup {
                    origins: output.origins,
                    ambiguous: output.ambiguous,
                    expression: output.expression,
                    transform: output.transform,
                });
            }
        }
        Expr::Tuple(items) => {
            for item in items {
                collect_expr_origins(extractor, item, scope, lookup);
            }
        }
        _ => {}
    }
}

fn finalize_lookup(name: Option<String>, lookup: Lookup) -> OutputColumn {
    if lookup.expression.is_some() {
        return OutputColumn {
            name,
            origins: lookup.origins,
            transform: lookup.transform,
            expression: lookup.expression,
            ambiguous: lookup.ambiguous,
        };
    }
    let transform = match (lookup.origins.len(), &name) {
        (1, Some(output)) if lookup.origins[0].field.eq_ignore_ascii_case(output) => {
            TransformType::Passthrough
        }
        (1, Some(_)) => TransformType::Rename,
        (1, None) => TransformType::Passthrough,
        _ => TransformType::Unknown,
    };
    OutputColumn {
        name,
        origins: lookup.origins,
        transform,
        expression: None,
        ambiguous: lookup.ambiguous,
    }
}

fn expr_output_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Identifier(identifier) => Some(identifier.value.clone()),
        Expr::CompoundIdentifier(parts) => parts.last().map(|part| part.value.clone()),
        _ => None,
    }
}

fn insert_target(table: &TableObject) -> Option<String> {
    match table {
        TableObject::TableName(name) => Some(object_name_string(name)),
        TableObject::TableFunction(_) => None,
    }
}

/// Renders a (possibly schema-qualified) object name back to its source spelling.
pub fn object_name_string(name: &ObjectName) -> String {
    name.0
        .iter()
        .map(|part| match part {
            ObjectNamePart::Identifier(identifier) => identifier.value.clone(),
            ObjectNamePart::Function(function) => function.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn join_kind(operator: &JoinOperator) -> &'static str {
    match operator {
        JoinOperator::Join(_) | JoinOperator::Inner(_) | JoinOperator::StraightJoin(_) => "inner",
        JoinOperator::Left(_) | JoinOperator::LeftOuter(_) => "left",
        JoinOperator::Right(_) | JoinOperator::RightOuter(_) => "right",
        JoinOperator::FullOuter(_) => "full",
        JoinOperator::CrossJoin(_) => "cross",
        JoinOperator::Semi(_) | JoinOperator::LeftSemi(_) => "semi",
        JoinOperator::RightSemi(_) => "right_semi",
        JoinOperator::Anti(_) | JoinOperator::LeftAnti(_) => "anti",
        JoinOperator::RightAnti(_) => "right_anti",
        JoinOperator::CrossApply => "cross_apply",
        JoinOperator::OuterApply => "outer_apply",
        JoinOperator::AsOf { .. } => "as_of",
    }
}

fn is_simple_var_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(ch, '_' | '.' | '-' | ':' | '+')
        || ch.is_ascii_whitespace()
}

fn match_placeholder(chars: &[char], start: usize) -> Option<usize> {
    let ch = *chars.get(start)?;
    let next = *chars.get(start + 1)?;
    if (ch == '$' || ch == '#') && next == '{' {
        let mut idx = start + 2;
        while idx < chars.len() && chars[idx] != '}' {
            if !is_simple_var_char(chars[idx]) {
                return None;
            }
            idx += 1;
        }
        if idx > start + 2 && idx < chars.len() && chars[idx] == '}' {
            return Some(idx + 1);
        }
        return None;
    }
    if ch == '{' && next == '{' {
        let mut idx = start + 2;
        while idx + 1 < chars.len() {
            if chars[idx] == '}' && chars[idx + 1] == '}' {
                if idx > start + 2 {
                    return Some(idx + 2);
                }
                return None;
            }
            if chars[idx] == '}' {
                return None;
            }
            idx += 1;
        }
        return None;
    }
    None
}

pub(crate) fn preprocess_placeholders(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == '\\' && q != '`' {
                out.push(ch);
                if let Some(escaped) = chars.get(i + 1) {
                    out.push(*escaped);
                    i += 2;
                    continue;
                }
            }
            if q == '\'' {
                if let Some(end) = match_placeholder(&chars, i) {
                    out.push_str("__DC_VAR__");
                    i = end;
                    continue;
                }
            }
            out.push(ch);
            if ch == q {
                if chars.get(i + 1) == Some(&q) {
                    out.push(q);
                    i += 2;
                    continue;
                }
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '-' && chars.get(i + 1) == Some(&'-') {
            while i < chars.len() && chars[i] != '\n' {
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if ch == '/' && chars.get(i + 1) == Some(&'*') {
            out.push('/');
            out.push('*');
            i += 2;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    out.push('/');
                    i += 2;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch == '\'' || ch == '"' || ch == '`' {
            quote = Some(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if let Some(end) = match_placeholder(&chars, i) {
            out.push_str("'__DC_VAR__'");
            i = end;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn split_missing_semicolons(chunk: &StatementChunk) -> Vec<StatementChunk> {
    let lines: Vec<&str> = chunk.text.lines().collect();
    if lines.len() < 2 {
        return vec![chunk.clone()];
    }
    let mut result = Vec::new();
    let mut start_line_idx = 0usize;
    let mut depth = 0i64;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_backtick = false;
    let mut in_block_comment = false;
    let mut has_code = false;
    let mut prev_tail_word = String::new();
    let mut prev_ends_paren = false;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let in_state = in_single || in_double || in_backtick || in_block_comment;
        if has_code
            && depth == 0
            && !in_state
            && is_new_statement_line(trimmed, &prev_tail_word, prev_ends_paren)
        {
            if let Some(sub) = build_sub_chunk(
                &lines[start_line_idx..idx],
                chunk.start_line + start_line_idx,
            ) {
                result.push(sub);
            }
            start_line_idx = idx;
            has_code = false;
            prev_tail_word.clear();
            prev_ends_paren = false;
        }
        let line_code = scan_line_state(
            line,
            &mut depth,
            &mut in_single,
            &mut in_double,
            &mut in_backtick,
            &mut in_block_comment,
        );
        let code_trimmed = line_code.trim();
        if !code_trimmed.is_empty() {
            has_code = true;
            prev_ends_paren = code_trimmed.ends_with(')');
            if let Some(word) = last_sql_token(code_trimmed) {
                prev_tail_word = word;
            }
        }
    }
    if start_line_idx > 0 {
        if let Some(sub) =
            build_sub_chunk(&lines[start_line_idx..], chunk.start_line + start_line_idx)
        {
            result.push(sub);
        }
        result
    } else {
        vec![chunk.clone()]
    }
}

fn build_sub_chunk(lines: &[&str], base_line: usize) -> Option<StatementChunk> {
    let first = lines.iter().position(|line| !line.trim().is_empty())?;
    let last = lines.iter().rposition(|line| !line.trim().is_empty())?;
    let text = lines[first..=last].join("\n");
    Some(StatementChunk {
        text,
        start_line: base_line + first,
        end_line: base_line + last,
    })
}

fn is_new_statement_line(trimmed: &str, prev_tail_word: &str, prev_ends_paren: bool) -> bool {
    if trimmed.is_empty() || trimmed.starts_with("--") || trimmed.starts_with("/*") {
        return false;
    }
    let words: Vec<&str> = trimmed.split_whitespace().take(3).collect();
    let Some(first) = words.first() else {
        return false;
    };
    let upper = first.to_ascii_uppercase();
    if upper == "SET" {
        return words.len() >= 2 && trimmed.contains('=');
    }
    if upper == "WITH" {
        return true;
    }
    if matches!(upper.as_str(), "INSERT" | "CREATE" | "DROP" | "TRUNCATE") {
        return true;
    }
    if upper == "SELECT" {
        if prev_ends_paren {
            return false;
        }
        return !matches!(
            prev_tail_word,
            "" | "UNION"
                | "ALL"
                | "INTERSECT"
                | "EXCEPT"
                | "DISTINCT"
                | "AS"
                | "INSERT"
                | "INTO"
                | "VALUES"
                | "OVERWRITE"
                | "TABLE"
                | "VIEW"
                | "("
                | ","
        );
    }
    false
}

fn scan_line_state(
    line: &str,
    depth: &mut i64,
    in_single: &mut bool,
    in_double: &mut bool,
    in_backtick: &mut bool,
    in_block_comment: &mut bool,
) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut code = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if *in_block_comment {
            if ch == '*' && chars.get(i + 1) == Some(&'/') {
                *in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if *in_single {
            if ch == '\\' {
                i += 2;
                continue;
            }
            if ch == '\'' {
                if chars.get(i + 1) == Some(&'\'') {
                    i += 2;
                    continue;
                }
                *in_single = false;
                code.push('0');
            }
            i += 1;
            continue;
        }
        if *in_double {
            if ch == '\\' {
                i += 2;
                continue;
            }
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    i += 2;
                    continue;
                }
                *in_double = false;
                code.push('x');
            }
            i += 1;
            continue;
        }
        if *in_backtick {
            if ch == '`' {
                if chars.get(i + 1) == Some(&'`') {
                    i += 2;
                    continue;
                }
                *in_backtick = false;
                code.push('x');
            }
            i += 1;
            continue;
        }
        if ch == '-' && chars.get(i + 1) == Some(&'-') {
            break;
        }
        if ch == '/' && chars.get(i + 1) == Some(&'*') {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        if ch == '\'' {
            *in_single = true;
            i += 1;
            continue;
        }
        if ch == '"' {
            *in_double = true;
            i += 1;
            continue;
        }
        if ch == '`' {
            *in_backtick = true;
            i += 1;
            continue;
        }
        if ch == '(' {
            *depth += 1;
        } else if ch == ')' {
            *depth = (*depth - 1).max(0);
        }
        code.push(ch);
        i += 1;
    }
    code
}

fn last_sql_token(code_trimmed: &str) -> Option<String> {
    let last_char = code_trimmed.chars().last()?;
    if matches!(last_char, '(' | ',' | ')') {
        return Some(last_char.to_string());
    }
    let token = code_trimmed
        .split_whitespace()
        .last()?
        .trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_');
    if token.is_empty() {
        None
    } else {
        Some(token.to_ascii_uppercase())
    }
}

fn parse_with_fallback(text: &str) -> Result<Vec<Statement>, String> {
    let cleaned = preprocess_placeholders(text);
    let mut last_error = String::new();
    for dialect in [
        Box::new(GenericDialect {}) as Box<dyn sqlparser::dialect::Dialect>,
        Box::new(MySqlDialect {}),
        Box::new(PostgreSqlDialect {}),
    ] {
        match Parser::parse_sql(dialect.as_ref(), &cleaned) {
            Ok(statements) => return Ok(statements),
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(last_error)
}

/// Explains why a statement looks like dynamic SQL, if it does.
pub fn dynamic_reason(text: &str) -> Option<String> {
    let upper = text.to_ascii_uppercase();
    for marker in DYNAMIC_MARKERS {
        if upper.contains(marker) {
            return Some(marker.trim().to_string());
        }
    }
    for marker in QUOTED_STATEMENT_MARKERS {
        if upper.contains(marker) {
            return Some("字符串拼接动态 SQL".to_string());
        }
    }
    None
}

fn is_session_control(text: &str) -> bool {
    let kw = first_keyword(text);
    kw.is_empty()
        || SESSION_CONTROL.contains(&kw.as_str())
        || matches!(kw.as_str(), "DELETE" | "DROP" | "TRUNCATE")
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn first_keyword(text: &str) -> String {
    let mut rest = text.trim_start();
    loop {
        if rest.starts_with("--") {
            match rest.find('\n') {
                Some(idx) => rest = rest[idx + 1..].trim_start(),
                None => return String::new(),
            }
        } else if rest.starts_with("/*") {
            match rest.find("*/") {
                Some(idx) => rest = rest[idx + 2..].trim_start(),
                None => return String::new(),
            }
        } else {
            break;
        }
    }
    rest.split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches(';')
        .to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::FileKind;

    fn file() -> LineageFileRef {
        LineageFileRef {
            file_id: "f1".to_string(),
            name: "etl.sql".to_string(),
            sha256: "a".repeat(64),
            chars: 0,
            kind: FileKind::Sql,
            parser: PARSER_LABEL.to_string(),
        }
    }

    fn run(sql: &str) -> LineageGraph {
        let mut graph = LineageGraph::default();
        graph.files.push(file());
        parse_sql_file(&mut graph, &file(), sql, "run", "2026-01-01T00:00:00Z");
        graph
    }

    fn edge_ids(graph: &LineageGraph) -> Vec<String> {
        let mut ids: Vec<String> = graph.edges.iter().map(|edge| edge.id.clone()).collect();
        ids.sort();
        ids
    }

    fn issue_codes(graph: &LineageGraph) -> Vec<String> {
        let mut codes: Vec<String> = graph
            .issues
            .iter()
            .map(|issue| issue.code.clone())
            .collect();
        codes.sort();
        codes
    }

    #[test]
    fn statements_are_sliced_with_their_line_numbers() {
        let sql = "SELECT 1;\n\n-- note\nSELECT a\nFROM t;\n";
        let chunks = split_statements(sql);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].text, "SELECT 1");
        assert_eq!((chunks[0].start_line, chunks[0].end_line), (1, 1));
        assert_eq!((chunks[1].start_line, chunks[1].end_line), (3, 5));
        assert!(chunks[1].text.starts_with("-- note"));
        let semicolons = split_statements("SELECT ';' FROM t;");
        assert_eq!(semicolons.len(), 1);
        assert_eq!(semicolons[0].text, "SELECT ';' FROM t");
    }

    #[test]
    fn simple_select_maps_fields_onto_the_job_node() {
        let graph = run("SELECT o.id, o.amount AS total_amount FROM ods_order o;");
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_order|t:etl|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_order|t:etl|amount|total_amount|rename".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_order|t:etl|||read".to_string()),
            "{ids:?}"
        );
        let job = graph.node("t:etl").unwrap();
        assert_eq!(job.kind, NodeKind::Job);
        assert!(find_field(job, "total_amount").is_some());
        let rename = graph
            .edges
            .iter()
            .find(|edge| edge.id == "t:ods_order|t:etl|amount|total_amount|rename")
            .unwrap();
        assert_eq!(rename.transform_type, Some(TransformType::Rename));
        assert_eq!(
            rename.evidence_refs[0].quote,
            "SELECT o.id, o.amount AS total_amount FROM ods_order o"
        );
        assert_eq!(rename.evidence_refs[0].start_line, 1);
        assert_eq!(rename.evidence_refs[0].end_line, 1);
        assert_eq!(rename.parser_name.as_deref(), Some("sqlparser"));
        assert_eq!(rename.parser_version.as_deref(), Some("0.59"));
    }

    #[test]
    fn insert_select_writes_the_target_and_maps_fields() {
        let graph = run("INSERT INTO dw.dwd_order (order_id, total)\nSELECT o.id, SUM(o.amount)\nFROM ods.order o\nGROUP BY o.id;");
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:etl|t:dw.dwd_order|||write".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods.order|t:dw.dwd_order|||read".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods.order|t:dw.dwd_order|id|order_id|rename".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods.order|t:dw.dwd_order|amount|total|aggregate".to_string()),
            "{ids:?}"
        );
        let target = graph.node("t:dw.dwd_order").unwrap();
        assert_eq!(target.schema.as_deref(), Some("dw"));
        assert_eq!(target.kind, NodeKind::Table);
        assert_eq!(target.fields.len(), 2);
        let aggregate = graph
            .edges
            .iter()
            .find(|edge| edge.id == "t:ods.order|t:dw.dwd_order|amount|total|aggregate")
            .unwrap();
        assert_eq!(aggregate.expression.as_deref(), Some("SUM(o.amount)"));
        assert_eq!(aggregate.transform_type, Some(TransformType::Aggregate));
        assert_eq!(aggregate.evidence_refs[0].start_line, 1);
        assert_eq!(aggregate.evidence_refs[0].end_line, 4);
    }

    #[test]
    fn join_reads_both_tables_and_marks_the_join_kind() {
        let graph = run("INSERT INTO dw.dwd_x (id, name)\nSELECT o.id, c.name\nFROM ods_order o\nJOIN dim_customer c ON c.id = o.customer_id;");
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_order|t:dw.dwd_x|||read".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:dim_customer|t:dw.dwd_x|||join".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:dim_customer|t:dw.dwd_x|name|name|field_mapping".to_string()),
            "{ids:?}"
        );
        let join = graph
            .edges
            .iter()
            .find(|edge| edge.id == "t:dim_customer|t:dw.dwd_x|||join")
            .unwrap();
        assert_eq!(join.inference_reason.as_deref(), Some("join=inner"));
    }

    #[test]
    fn multi_level_ctes_are_expanded_and_never_become_nodes() {
        let sql = "INSERT INTO dw.dwd_order (order_id, total)\nWITH base AS (\n  SELECT o.id, o.amount FROM ods_order o\n),\nagg AS (\n  SELECT b.id, SUM(b.amount) AS total FROM base b GROUP BY b.id\n)\nSELECT a.id, a.total FROM agg a;";
        let graph = run(sql);
        assert!(
            graph.node("t:base").is_none(),
            "a CTE must not become a node"
        );
        assert!(
            graph.node("t:agg").is_none(),
            "a CTE must not become a node"
        );
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_order|t:dw.dwd_order|id|order_id|rename".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_order|t:dw.dwd_order|amount|total|aggregate".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_order|t:dw.dwd_order|||read".to_string()),
            "{ids:?}"
        );
        assert!(
            !ids.iter()
                .any(|id| id.starts_with("t:base") || id.starts_with("t:agg")),
            "{ids:?}"
        );
    }

    #[test]
    fn nested_subqueries_resolve_through_their_alias() {
        let sql = "INSERT INTO dw.t (id, total)\nSELECT x.id, x.total\nFROM (SELECT o.id AS id, o.amount * 2 AS total FROM ods_order o) x;";
        let graph = run(sql);
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_order|t:dw.t|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_order|t:dw.t|amount|total|transform".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_order|t:dw.t|||read".to_string()),
            "{ids:?}"
        );
        let transform = graph
            .edges
            .iter()
            .find(|edge| edge.id == "t:ods_order|t:dw.t|amount|total|transform")
            .unwrap();
        assert_eq!(transform.expression.as_deref(), Some("o.amount * 2"));
    }

    #[test]
    fn union_merges_origins_of_both_branches() {
        let sql =
            "INSERT INTO dw.t (id)\nSELECT a.id FROM ods_a a\nUNION ALL\nSELECT b.id FROM ods_b b;";
        let graph = run(sql);
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_a|t:dw.t|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:ods_b|t:dw.t|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
    }

    #[test]
    fn window_functions_are_transforms_with_an_expression() {
        let sql = "INSERT INTO dw.t (id, running)\nSELECT o.id, SUM(o.amount) OVER (PARTITION BY o.id ORDER BY o.day) AS running\nFROM ods_order o;";
        let graph = run(sql);
        let edge = graph
            .edges
            .iter()
            .find(|edge| edge.id == "t:ods_order|t:dw.t|amount|running|transform")
            .unwrap_or_else(|| panic!("{:?}", edge_ids(&graph)));
        assert_eq!(edge.transform_type, Some(TransformType::Transform));
        assert!(edge.expression.as_deref().unwrap().contains("OVER"));
    }

    #[test]
    fn create_table_declares_fields_and_create_as_select_writes() {
        let graph = run("CREATE TABLE dw.ods_order (id INT, amount DECIMAL(10,2));\nCREATE TEMPORARY TABLE tmp_order AS SELECT id, amount FROM dw.ods_order;");
        let declared = graph.node("t:dw.ods_order").unwrap();
        assert_eq!(declared.fields.len(), 2);
        assert_eq!(declared.fields[0].data_type.as_deref(), Some("INT"));
        let temporary = graph.node("t:tmp_order").unwrap();
        assert_eq!(temporary.description.as_deref(), Some("临时表"));
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:dw.ods_order|t:tmp_order|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&"t:etl|t:tmp_order|||write".to_string()),
            "{ids:?}"
        );
    }

    #[test]
    fn create_view_marks_the_node_as_a_view() {
        let graph = run("CREATE VIEW dw.v_order AS SELECT o.id FROM ods_order o;");
        let view = graph.node("t:dw.v_order").unwrap();
        assert_eq!(view.kind, NodeKind::View);
        assert!(
            edge_ids(&graph).contains(&"t:ods_order|t:dw.v_order|id|id|field_mapping".to_string())
        );
    }

    #[test]
    fn wildcard_select_keeps_table_level_edges_and_reports_an_issue() {
        let graph = run("INSERT INTO dw.t SELECT * FROM ods_order;");
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_order|t:dw.t|||read".to_string()),
            "{ids:?}"
        );
        assert!(ids.contains(&"t:etl|t:dw.t|||write".to_string()), "{ids:?}");
        assert!(issue_codes(&graph).contains(&"wildcard_select".to_string()));
        assert!(graph.node("t:dw.t").unwrap().fields.is_empty());
    }

    #[test]
    fn dynamic_sql_is_reported_and_produces_no_field_edges() {
        let graph = run("SET @sql = CONCAT('INSERT INTO dw.t SELECT id FROM ods_order');\nPREPARE stmt FROM @sql;\nEXECUTE stmt;");
        let codes = issue_codes(&graph);
        assert!(codes.iter().any(|code| code == "dynamic_sql"), "{codes:?}");
        assert!(graph.edges.is_empty(), "{:?}", edge_ids(&graph));
    }

    #[test]
    fn unparsable_statements_are_reported_not_dropped() {
        let graph = run(
            "SELECT * FROM ods_order WHERE id = ;\nINSERT INTO dw.t (id) SELECT o.id FROM ods_order o;",
        );
        let codes = issue_codes(&graph);
        assert!(
            codes.contains(&"unparsed_statement".to_string()),
            "{codes:?}"
        );
        assert!(edge_ids(&graph).contains(&"t:ods_order|t:dw.t|id|id|field_mapping".to_string()));
        let issue = graph
            .issues
            .iter()
            .find(|issue| issue.code == "unparsed_statement")
            .unwrap();
        assert_eq!(issue.line, Some(1));
    }

    #[test]
    fn unqualified_columns_across_tables_are_ambiguous() {
        let sql = "CREATE TABLE a (id INT, name TEXT);\nCREATE TABLE b (id INT, amount INT);\nINSERT INTO dw.t (id) SELECT id FROM a JOIN b ON a.id = b.id;";
        let graph = run(sql);
        let codes = issue_codes(&graph);
        assert!(codes.contains(&"ambiguous_column".to_string()), "{codes:?}");
        let ambiguous: Vec<&LineageEdge> = graph
            .edges
            .iter()
            .filter(|edge| edge.target_field_id.as_deref() == Some("id"))
            .filter(|edge| edge.relation_type.is_field_level())
            .collect();
        assert!(ambiguous.len() >= 2, "{:?}", edge_ids(&graph));
        assert!(ambiguous
            .iter()
            .all(|edge| edge.verification_status == VerificationStatus::ReviewRequired));
        assert!(ambiguous.iter().all(|edge| edge.evidence_refs[0]
            .quote
            .contains("SELECT id FROM a JOIN b")));
    }

    #[test]
    fn qualified_columns_are_not_ambiguous() {
        let sql = "CREATE TABLE a (id INT, name TEXT);\nCREATE TABLE b (id INT, amount INT);\nINSERT INTO dw.t (id) SELECT a.id FROM a JOIN b ON a.id = b.id;";
        let graph = run(sql);
        assert!(!issue_codes(&graph).contains(&"ambiguous_column".to_string()));
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:a|t:dw.t|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            !ids.iter().any(|id| id.starts_with("t:b|t:dw.t|id")),
            "{ids:?}"
        );
    }

    #[test]
    fn same_table_twice_merges_fields_without_duplicates() {
        let sql = "CREATE TABLE ods_order (id INT, amount INT);\nINSERT INTO dw.t (id) SELECT o.id FROM ods_order o;\nINSERT INTO dw.t (id) SELECT o.id FROM ods_order o;";
        let graph = run(sql);
        let node = graph.node("t:ods_order").unwrap();
        assert_eq!(node.fields.len(), 2);
        assert_eq!(
            graph
                .edges
                .iter()
                .filter(|edge| edge.id == "t:ods_order|t:dw.t|id|id|field_mapping")
                .count(),
            1
        );
    }

    #[test]
    fn insert_values_only_writes_and_declares_columns() {
        let graph = run("INSERT INTO dw.t (id, amount) VALUES (1, 2);");
        let ids = edge_ids(&graph);
        assert!(ids.contains(&"t:etl|t:dw.t|||write".to_string()), "{ids:?}");
        assert_eq!(graph.node("t:dw.t").unwrap().fields.len(), 2);
    }

    #[test]
    fn an_empty_sql_file_is_reported_instead_of_being_skipped() {
        let graph = run("  \n\n");
        assert!(graph.edges.is_empty());
        assert!(graph.nodes.is_empty());
        assert_eq!(graph.issues.len(), 1);
        assert_eq!(graph.issues[0].code, "unparsed_file");
        assert_eq!(graph.issues[0].file_id.as_deref(), Some("f1"));
    }

    #[test]
    fn select_without_tables_creates_no_edges() {
        let graph = run("SELECT 1;");
        assert!(graph.edges.is_empty());
        assert!(graph.nodes.is_empty());
        assert!(graph.issues.is_empty(), "{:?}", issue_codes(&graph));
    }

    #[test]
    fn expressions_record_their_source_text() {
        let sql =
            "INSERT INTO dw.t (total)\nSELECT o.amount * 1.1 + o.fee AS total FROM ods_order o;";
        let graph = run(sql);
        let total: Vec<&LineageEdge> = graph
            .edges
            .iter()
            .filter(|edge| edge.relation_type == RelationType::Transform)
            .collect();
        assert_eq!(total.len(), 2, "{:?}", edge_ids(&graph));
        for edge in total {
            assert_eq!(edge.transform_type, Some(TransformType::Transform));
            assert!(edge.expression.as_deref().unwrap().contains("o.amount"));
        }
    }

    #[test]
    fn quoted_identifiers_keep_their_spelling_in_edges() {
        let graph = run("INSERT INTO `dw`.`t` (`ID`) SELECT `o`.`ID` FROM `ods_order` `o`;");
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods_order|t:dw.t|ID|ID|field_mapping".to_string()),
            "{ids:?}"
        );
    }

    #[test]
    fn dynamic_reason_detects_the_usual_markers() {
        assert!(dynamic_reason("PREPARE stmt FROM @sql").is_some());
        assert!(dynamic_reason("CREATE PROCEDURE p() BEGIN END").is_some());
        assert!(dynamic_reason("SET @s = CONCAT('SELECT a FROM b')").is_some());
        assert!(dynamic_reason("SELECT SUM(a) FROM b").is_none());
        assert!(dynamic_reason("SELECT CONCAT(a, b) FROM t").is_none());
    }

    #[test]
    fn parses_scheduler_vars_in_where() {
        let sql = "INSERT INTO dw.dwd_order (id, amount) \
                   SELECT o.id, o.amount FROM ods.order o \
                   WHERE o.dt = ${biz_date} AND o.region = '#{region_code}' AND o.ds = {{ds}};";
        let graph = run(sql);
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods.order|t:dw.dwd_order|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            !issue_codes(&graph).contains(&"unparsed_statement".to_string()),
            "{:?}",
            graph.issues
        );
        let quote = &graph
            .edges
            .iter()
            .find(|e| e.source_field_id.as_deref() == Some("id"))
            .unwrap()
            .evidence_refs[0]
            .quote;
        assert!(quote.contains("${biz_date}"), "{quote}");
        assert!(!quote.contains("__DC_VAR__"), "{quote}");
    }

    #[test]
    fn skips_set_before_with_insert() {
        let sql = "SET hive.exec.dynamic.partition = true;\n\
                   OPTIMIZE TABLE dw.dwd_order;\n\
                   MSCK REPAIR TABLE ods.order;\n\
                   REFRESH TABLE ods.order;\n\
                   WITH src AS (SELECT id, amount FROM ods.order WHERE dt = '${dt}') \
                   INSERT INTO dw.dwd_order (id, amount) SELECT id, amount FROM src;";
        let graph = run(sql);
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods.order|t:dw.dwd_order|id|id|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            !issue_codes(&graph).contains(&"unparsed_statement".to_string()),
            "{:?}",
            graph.issues
        );
    }

    #[test]
    fn unique_known_source_resolves_without_ambiguity_against_unknown_join() {
        let sql = "INSERT INTO dw.out (pt, val) SELECT pt, val FROM (SELECT pt, val FROM ods.base) b LEFT JOIN ods.extra e ON b.val = e.k;";
        let graph = run(sql);
        assert!(
            !issue_codes(&graph).contains(&"ambiguous_column".to_string()),
            "{:?}",
            graph.issues
        );
        let ids = edge_ids(&graph);
        assert!(
            ids.contains(&"t:ods.base|t:dw.out|pt|pt|field_mapping".to_string()),
            "{ids:?}"
        );
        assert!(
            !ids.iter()
                .any(|id| id.starts_with("t:ods.extra|t:dw.out|pt")),
            "{ids:?}"
        );
    }

    #[test]
    fn missing_semicolons_between_top_level_statements_still_parse() {
        let sql = "SELECT id FROM ods.a ORDER BY id\nSET enable_decimal256 = true;\nWITH c AS (SELECT id, code FROM ods.b) SELECT id AS `id`, code AS `code` FROM c GROUP BY `id`\n,`code`\nSELECT id FROM ods.c;\n";
        let graph = run(sql);
        let codes = issue_codes(&graph);
        assert!(
            !codes.contains(&"unparsed_statement".to_string()),
            "{:?}",
            graph.issues
        );
        let reads: Vec<String> = graph
            .edges
            .iter()
            .filter(|e| e.relation_type == RelationType::Read)
            .map(|e| e.source_node_id.clone())
            .collect();
        assert!(reads.contains(&"t:ods.a".to_string()), "{reads:?}");
        assert!(reads.contains(&"t:ods.b".to_string()), "{reads:?}");
        assert!(reads.contains(&"t:ods.c".to_string()), "{reads:?}");
    }

    #[test]
    fn csv_container_bare_select_targets_table_without_csv_job_node() {
        let file = LineageFileRef {
            file_id: "f1".to_string(),
            name: "ym_runsql.csv::dwd_trd_member_consume_i_2h.sql".to_string(),
            sha256: "a".repeat(64),
            chars: 64,
            kind: crate::lineage::model::FileKind::Sql,
            parser: PARSER_LABEL.to_string(),
        };
        let mut graph = LineageGraph::default();
        parse_sql_file(
            &mut graph,
            &file,
            "SELECT member_id, amount FROM ods_member_consume;",
            "run",
            "now",
        );
        assert!(
            !graph.nodes.iter().any(|n| n.name.contains("csv::")
                || n.id.contains("csv::")
                || n.kind == NodeKind::Job),
            "{:?}",
            graph.nodes
        );
        let target = graph
            .node("t:dwd_trd_member_consume_i_2h")
            .expect("target table node");
        assert_eq!(target.kind, NodeKind::Table);
        assert_eq!(target.name, "dwd_trd_member_consume_i_2h");
        assert!(target
            .description
            .as_deref()
            .unwrap_or("")
            .contains("ym_runsql.csv::dwd_trd_member_consume_i_2h.sql"));
        assert!(graph.edges.iter().any(|e| {
            e.source_node_id == "t:ods_member_consume"
                && e.target_node_id == "t:dwd_trd_member_consume_i_2h"
                && e.relation_type == RelationType::Read
        }));
    }

    #[test]
    fn csv_container_decimal_suffix_keeps_full_task_name() {
        let file = LineageFileRef {
            file_id: "f1".to_string(),
            name: "ym_runsql.csv::dwd_stf_base_info_0.5h.sql".to_string(),
            sha256: "a".repeat(64),
            chars: 64,
            kind: crate::lineage::model::FileKind::Sql,
            parser: PARSER_LABEL.to_string(),
        };
        let mut graph = LineageGraph::default();
        parse_sql_file(
            &mut graph,
            &file,
            "SELECT staff_id FROM ods_staff;",
            "run",
            "now",
        );
        let target = graph
            .node("t:dwd_stf_base_info_0.5h")
            .expect("target table node");
        assert_eq!(target.schema, None);
        assert_eq!(target.name, "dwd_stf_base_info_0.5h");
        assert_eq!(target.kind, NodeKind::Table);
    }

    #[test]
    fn csv_container_insert_omits_redundant_job_node() {
        let file = LineageFileRef {
            file_id: "f1".to_string(),
            name: "ym_runsql.csv::dwd_order_i_d.sql".to_string(),
            sha256: "a".repeat(64),
            chars: 64,
            kind: crate::lineage::model::FileKind::Sql,
            parser: PARSER_LABEL.to_string(),
        };
        let mut graph = LineageGraph::default();
        parse_sql_file(
            &mut graph,
            &file,
            "INSERT OVERWRITE TABLE dwd_order SELECT id FROM ods_order;",
            "run",
            "now",
        );
        assert!(
            !graph
                .nodes
                .iter()
                .any(|n| n.kind == NodeKind::Job || n.name.contains("csv::")),
            "{:?}",
            graph.nodes
        );
        assert!(graph.edges.iter().any(|e| {
            e.source_node_id == "t:ods_order"
                && e.target_node_id == "t:dwd_order"
                && e.relation_type == RelationType::Read
        }));
        assert!(!graph
            .edges
            .iter()
            .any(|e| e.relation_type == RelationType::Write));
    }
}

use std::collections::BTreeMap;

use dbcanon_types::SqlDocument;
use serde::{Deserialize, Serialize};
use sqlparser::ast::{
    Expr, FunctionArg, FunctionArgExpr, FunctionArguments, Query, Select, SelectItem, SetExpr,
    Statement, TableFactor, TableWithJoins,
};

use crate::dialect::SqlDialect;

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractionReport {
    pub source_name: String,
    pub relative_path: Option<String>,
    pub dialect: String,
    pub metrics: Vec<MetricCandidate>,
    pub tables: Vec<TableReference>,
    pub relations: Vec<TableRelation>,
    pub uncovered: Vec<UncoveredStatement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricCandidate {
    pub name: String,
    pub expression: String,
    pub aggregate_function: Option<String>,
    pub source_table: Option<String>,
    pub source_name: String,
    pub relative_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableReference {
    pub name: String,
    pub alias: Option<String>,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRelation {
    pub left_table: String,
    pub right_table: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UncoveredStatement {
    pub statement_text: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricConflict {
    pub metric_name: String,
    pub candidates: Vec<MetricCandidate>,
}

pub fn extract_document(
    document: &SqlDocument,
) -> Result<ExtractionReport, dbcanon_types::DbCanonError> {
    let dialect = SqlDialect::from_name(&document.dialect).map_err(|reason| {
        dbcanon_types::DbCanonError::InvalidInput(format!(
            "source {}: {reason}",
            document.source_name
        ))
    })?;
    let statements = crate::dialect::parse_statements(&document.text, dialect)
        .map_err(dbcanon_types::DbCanonError::Parse)?;
    let mut metrics = Vec::new();
    let mut tables = Vec::new();
    let mut relations = Vec::new();
    let mut uncovered = Vec::new();
    for statement in &statements {
        match statement {
            Statement::Query(query) => collect_query(
                query,
                &document.source_name,
                &document.relative_path,
                &mut metrics,
                &mut tables,
                &mut relations,
            ),
            other => uncovered.push(UncoveredStatement {
                statement_text: other.to_string(),
                reason: "only SELECT and WITH queries are covered".to_string(),
            }),
        }
    }
    Ok(ExtractionReport {
        source_name: document.source_name.clone(),
        relative_path: document.relative_path.clone(),
        dialect: document.dialect.clone(),
        metrics,
        tables,
        relations,
        uncovered,
    })
}

pub fn find_metric_conflicts(reports: &[ExtractionReport]) -> Vec<MetricConflict> {
    let mut grouped: BTreeMap<String, Vec<MetricCandidate>> = BTreeMap::new();
    for report in reports {
        for metric in report
            .metrics
            .iter()
            .filter(|metric| metric.aggregate_function.is_some())
        {
            grouped
                .entry(metric.name.to_ascii_lowercase())
                .or_default()
                .push(metric.clone());
        }
    }
    grouped
        .into_iter()
        .filter_map(|(key, candidates)| {
            let sources: std::collections::BTreeSet<&str> = candidates
                .iter()
                .map(|candidate| candidate.source_name.as_str())
                .collect();
            if sources.len() < 2 {
                return None;
            }
            let signatures: Vec<String> = candidates.iter().map(candidate_signature).collect();
            if signatures.iter().all(|sig| *sig == signatures[0]) {
                return None;
            }
            let metric_name = candidates
                .first()
                .map(|candidate| candidate.name.clone())
                .unwrap_or(key);
            Some(MetricConflict {
                metric_name,
                candidates,
            })
        })
        .collect()
}

fn candidate_signature(candidate: &MetricCandidate) -> String {
    format!(
        "{}@{}",
        normalized_text(&candidate.expression),
        candidate
            .source_table
            .as_deref()
            .map(|table| table.to_ascii_lowercase())
            .unwrap_or_default()
    )
}

fn normalized_text(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn collect_query(
    query: &Query,
    source_name: &str,
    relative_path: &Option<String>,
    metrics: &mut Vec<MetricCandidate>,
    tables: &mut Vec<TableReference>,
    relations: &mut Vec<TableRelation>,
) {
    if let Some(with) = &query.with {
        for cte in &with.cte_tables {
            tables.push(TableReference {
                name: cte.alias.name.value.clone(),
                alias: None,
                kind: "cte".to_string(),
            });
            collect_query(
                &cte.query,
                source_name,
                relative_path,
                metrics,
                tables,
                relations,
            );
        }
    }
    match query.body.as_ref() {
        SetExpr::Select(select) => collect_select(
            select,
            source_name,
            relative_path,
            metrics,
            tables,
            relations,
        ),
        SetExpr::Query(nested) => collect_query(
            nested,
            source_name,
            relative_path,
            metrics,
            tables,
            relations,
        ),
        SetExpr::SetOperation { left, right, .. } => {
            collect_set_expr(left, source_name, relative_path, metrics, tables, relations);
            collect_set_expr(
                right,
                source_name,
                relative_path,
                metrics,
                tables,
                relations,
            );
        }
        _ => {}
    }
}

fn collect_set_expr(
    body: &SetExpr,
    source_name: &str,
    relative_path: &Option<String>,
    metrics: &mut Vec<MetricCandidate>,
    tables: &mut Vec<TableReference>,
    relations: &mut Vec<TableRelation>,
) {
    match body {
        SetExpr::Select(select) => collect_select(
            select,
            source_name,
            relative_path,
            metrics,
            tables,
            relations,
        ),
        SetExpr::Query(query) => collect_query(
            query,
            source_name,
            relative_path,
            metrics,
            tables,
            relations,
        ),
        SetExpr::SetOperation { left, right, .. } => {
            collect_set_expr(left, source_name, relative_path, metrics, tables, relations);
            collect_set_expr(
                right,
                source_name,
                relative_path,
                metrics,
                tables,
                relations,
            );
        }
        _ => {}
    }
}

fn collect_select(
    select: &Select,
    source_name: &str,
    relative_path: &Option<String>,
    metrics: &mut Vec<MetricCandidate>,
    tables: &mut Vec<TableReference>,
    relations: &mut Vec<TableRelation>,
) {
    let mut local_tables = Vec::new();
    let mut local_relations = Vec::new();
    collect_from(&select.from, &mut local_tables, &mut local_relations);
    tables.append(&mut local_tables);
    relations.append(&mut local_relations);
    for item in &select.projection {
        let (expr, name) = match item {
            SelectItem::ExprWithAlias { expr, alias } => (expr, alias.value.clone()),
            SelectItem::UnnamedExpr(expr) => (expr, expr.to_string()),
            _ => continue,
        };
        let mut aggregate_function = None;
        walk_aggregates(expr, &mut aggregate_function);
        let source_table = resolve_source_table(expr, tables);
        metrics.push(MetricCandidate {
            name,
            expression: expr.to_string(),
            aggregate_function,
            source_table,
            source_name: source_name.to_string(),
            relative_path: relative_path.clone(),
        });
    }
    if let Some(selection) = &select.selection {
        collect_subquery_tables(selection, tables, relations);
    }
}

fn collect_from(
    from: &[TableWithJoins],
    tables: &mut Vec<TableReference>,
    relations: &mut Vec<TableRelation>,
) {
    let mut previous: Option<String> = None;
    for item in from {
        let (name, _) = collect_table_factor(&item.relation, tables, relations);
        if let (Some(left), Some(right)) = (&previous, &name) {
            relations.push(TableRelation {
                left_table: left.clone(),
                right_table: right.clone(),
                kind: "comma".to_string(),
            });
        }
        if let Some(right) = &name {
            previous = Some(right.clone());
        }
        for join in &item.joins {
            let (join_name, _) = collect_table_factor(&join.relation, tables, relations);
            let kind = join_kind(&join.join_operator);
            if let (Some(left), Some(right)) = (&previous, &join_name) {
                relations.push(TableRelation {
                    left_table: left.clone(),
                    right_table: right.clone(),
                    kind,
                });
            }
            if let Some(right) = &join_name {
                previous = Some(right.clone());
            }
        }
    }
}

fn join_kind(operator: &sqlparser::ast::JoinOperator) -> String {
    match operator {
        sqlparser::ast::JoinOperator::Join(_)
        | sqlparser::ast::JoinOperator::Inner(_)
        | sqlparser::ast::JoinOperator::StraightJoin(_) => "inner",
        sqlparser::ast::JoinOperator::Left(_) | sqlparser::ast::JoinOperator::LeftOuter(_) => {
            "left"
        }
        sqlparser::ast::JoinOperator::Right(_) | sqlparser::ast::JoinOperator::RightOuter(_) => {
            "right"
        }
        sqlparser::ast::JoinOperator::FullOuter(_) => "full",
        sqlparser::ast::JoinOperator::CrossJoin(_) => "cross",
        sqlparser::ast::JoinOperator::Semi(_) | sqlparser::ast::JoinOperator::LeftSemi(_) => {
            "left_semi"
        }
        sqlparser::ast::JoinOperator::RightSemi(_) => "right_semi",
        sqlparser::ast::JoinOperator::Anti(_) | sqlparser::ast::JoinOperator::LeftAnti(_) => {
            "left_anti"
        }
        sqlparser::ast::JoinOperator::RightAnti(_) => "right_anti",
        sqlparser::ast::JoinOperator::CrossApply => "cross_apply",
        sqlparser::ast::JoinOperator::OuterApply => "outer_apply",
        sqlparser::ast::JoinOperator::AsOf { .. } => "as_of",
    }
    .to_string()
}

fn collect_table_factor(
    factor: &TableFactor,
    tables: &mut Vec<TableReference>,
    relations: &mut Vec<TableRelation>,
) -> (Option<String>, Option<String>) {
    match factor {
        TableFactor::Table { name, alias, .. } => {
            let table_name = object_name_string(name);
            let alias = alias.as_ref().map(|alias| alias.name.value.clone());
            tables.push(TableReference {
                name: table_name.clone(),
                alias: alias.clone(),
                kind: "base".to_string(),
            });
            (Some(table_name), alias)
        }
        TableFactor::Derived { subquery, .. } => {
            collect_query(subquery, "", &None, &mut Vec::new(), tables, relations);
            (None, None)
        }
        TableFactor::NestedJoin {
            table_with_joins, ..
        } => {
            collect_from(
                std::slice::from_ref(table_with_joins.as_ref()),
                tables,
                relations,
            );
            (None, None)
        }
        _ => (None, None),
    }
}

fn collect_subquery_tables(
    expr: &Expr,
    tables: &mut Vec<TableReference>,
    relations: &mut Vec<TableRelation>,
) {
    match expr {
        Expr::Subquery(query)
        | Expr::Exists {
            subquery: query, ..
        } => collect_query(query, "", &None, &mut Vec::new(), tables, relations),
        Expr::InSubquery { subquery, .. } => {
            collect_query(subquery, "", &None, &mut Vec::new(), tables, relations)
        }
        Expr::AnyOp { right, .. } => collect_subquery_tables(right, tables, relations),
        Expr::BinaryOp { left, right, .. } => {
            collect_subquery_tables(left, tables, relations);
            collect_subquery_tables(right, tables, relations);
        }
        Expr::UnaryOp { expr, .. } | Expr::Nested(expr) | Expr::IsNotNull(expr) => {
            collect_subquery_tables(expr, tables, relations)
        }
        Expr::Cast { expr, .. } => collect_subquery_tables(expr, tables, relations),
        Expr::Function(function) => {
            for arg in function_arguments(&function.args)
                .iter()
                .chain(function_arguments(&function.parameters))
            {
                if let Some(FunctionArgExpr::Expr(inner)) = function_arg_expr(arg) {
                    collect_subquery_tables(inner, tables, relations);
                }
            }
        }
        _ => {}
    }
}

fn function_arg_expr(arg: &FunctionArg) -> Option<&FunctionArgExpr> {
    match arg {
        FunctionArg::Named { arg, .. } | FunctionArg::Unnamed(arg) => Some(arg),
        FunctionArg::ExprNamed { .. } => None,
    }
}

fn function_arguments(arguments: &FunctionArguments) -> &[FunctionArg] {
    match arguments {
        FunctionArguments::List(list) => &list.args,
        _ => &[],
    }
}

fn walk_aggregates(expr: &Expr, aggregate: &mut Option<String>) {
    match expr {
        Expr::Function(function) => {
            let lowered = object_name_string(&function.name).to_ascii_lowercase();
            let last = lowered.rsplit('.').next().unwrap_or(&lowered);
            if aggregate.is_none()
                && AGGREGATE_FUNCTIONS
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(last))
            {
                *aggregate = Some(last.to_ascii_uppercase());
            }
            for arg in function_arguments(&function.args) {
                if let Some(FunctionArgExpr::Expr(inner)) = function_arg_expr(arg) {
                    walk_aggregates(inner, aggregate);
                }
            }
            for arg in function_arguments(&function.parameters) {
                if let Some(FunctionArgExpr::Expr(inner)) = function_arg_expr(arg) {
                    walk_aggregates(inner, aggregate);
                }
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            walk_aggregates(left, aggregate);
            walk_aggregates(right, aggregate);
        }
        Expr::UnaryOp { expr, .. } | Expr::Nested(expr) | Expr::IsNull(expr) => {
            walk_aggregates(expr, aggregate)
        }
        Expr::Cast { expr, .. } => walk_aggregates(expr, aggregate),
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            if let Some(inner) = operand {
                walk_aggregates(inner, aggregate);
            }
            for condition in conditions {
                walk_aggregates(&condition.condition, aggregate);
                walk_aggregates(&condition.result, aggregate);
            }
            if let Some(inner) = else_result {
                walk_aggregates(inner, aggregate);
            }
        }
        _ => {}
    }
}

fn resolve_source_table(expr: &Expr, tables: &[TableReference]) -> Option<String> {
    let mut columns = Vec::new();
    collect_column_refs(expr, &mut columns);
    for (parts, _) in &columns {
        if parts.len() >= 2 {
            if let Some(first) = parts.first() {
                if let Some(found) = resolve_qualifier(first, tables) {
                    return Some(found);
                }
            }
        }
    }
    if tables.len() == 1 {
        return Some(tables[0].name.clone());
    }
    None
}

fn resolve_qualifier(qualifier: &str, tables: &[TableReference]) -> Option<String> {
    for table in tables {
        if let Some(alias) = &table.alias {
            if alias.eq_ignore_ascii_case(qualifier) {
                return Some(table.name.clone());
            }
        }
        if table.name.eq_ignore_ascii_case(qualifier) {
            return Some(table.name.clone());
        }
    }
    None
}

fn collect_column_refs(expr: &Expr, columns: &mut Vec<(Vec<String>, String)>) {
    match expr {
        Expr::Identifier(ident) => columns.push((Vec::new(), ident.value.clone())),
        Expr::CompoundIdentifier(idents) => columns.push((
            idents.iter().map(|ident| ident.value.clone()).collect(),
            idents
                .last()
                .map(|ident| ident.value.clone())
                .unwrap_or_default(),
        )),
        Expr::Function(function) => {
            for arg in function_arguments(&function.args) {
                if let Some(FunctionArgExpr::Expr(inner)) = function_arg_expr(arg) {
                    collect_column_refs(inner, columns);
                }
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_column_refs(left, columns);
            collect_column_refs(right, columns);
        }
        Expr::UnaryOp { expr, .. }
        | Expr::Nested(expr)
        | Expr::Cast { expr, .. }
        | Expr::IsNull(expr)
        | Expr::IsNotNull(expr) => collect_column_refs(expr, columns),
        _ => {}
    }
}

fn object_name_string(name: &sqlparser::ast::ObjectName) -> String {
    name.0
        .iter()
        .map(|part| match part {
            sqlparser::ast::ObjectNamePart::Identifier(ident) => ident.value.clone(),
            sqlparser::ast::ObjectNamePart::Function(function) => function.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::SourceKind;

    fn document(dialect: &str, text: &str) -> SqlDocument {
        named_document("test", dialect, text)
    }

    fn named_document(name: &str, dialect: &str, text: &str) -> SqlDocument {
        SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name: name.to_string(),
            relative_path: Some(format!("queries/{name}.sql")),
            dialect: dialect.to_string(),
            text: text.to_string(),
        }
    }

    fn fixture(file: &str) -> SqlDocument {
        let name = file.trim_end_matches(".sql").to_string();
        let text = match file {
            "monthly_report.sql" => include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/messy-demo/queries/monthly_report.sql"
            )),
            "refund_report.sql" => include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/messy-demo/queries/refund_report.sql"
            )),
            other => panic!("unknown fixture {other}"),
        };
        SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name: name,
            relative_path: Some(format!("queries/{file}")),
            dialect: "sqlite".to_string(),
            text: text.to_string(),
        }
    }

    #[test]
    fn extracts_simple_select_metrics() {
        let report = extract_document(&document(
            "sqlite",
            "SELECT SUM(amount) AS sales_amount, COUNT(*) AS order_count FROM orders",
        ))
        .unwrap();
        assert_eq!(report.metrics.len(), 2);
        let sales = &report.metrics[0];
        assert_eq!(sales.name, "sales_amount");
        assert_eq!(sales.expression, "SUM(amount)");
        assert_eq!(sales.aggregate_function.as_deref(), Some("SUM"));
        assert_eq!(sales.source_table.as_deref(), Some("orders"));
        assert_eq!(sales.source_name, "test");
        assert_eq!(sales.relative_path.as_deref(), Some("queries/test.sql"));
        assert_eq!(report.tables[0].name, "orders");
        assert_eq!(report.tables[0].kind, "base");
        assert!(report.relations.is_empty());
        assert!(report.uncovered.is_empty());
    }

    #[test]
    fn extracts_all_common_aggregates() {
        let report = extract_document(&document(
            "mysql",
            "SELECT MIN(amount) AS a, MAX(amount) AS b, AVG(amount) AS c, COUNT(id) AS d FROM orders",
        ))
        .unwrap();
        let aggregates: Vec<&str> = report
            .metrics
            .iter()
            .filter_map(|metric| metric.aggregate_function.as_deref())
            .collect();
        assert_eq!(aggregates, vec!["MIN", "MAX", "AVG", "COUNT"]);
    }

    #[test]
    fn extracts_nested_aggregate_inside_expression() {
        let report = extract_document(&document(
            "sqlite",
            "SELECT ROUND(SUM(amount) / 100.0, 2) AS scaled FROM orders",
        ))
        .unwrap();
        assert_eq!(report.metrics[0].aggregate_function.as_deref(), Some("SUM"));
    }

    #[test]
    fn resolves_source_table_by_alias() {
        let report = extract_document(&document(
            "sqlite",
            "SELECT SUM(o.amount) AS paid FROM orders AS o WHERE o.status = 'paid'",
        ))
        .unwrap();
        assert_eq!(report.metrics[0].source_table.as_deref(), Some("orders"));
        assert_eq!(report.tables[0].alias.as_deref(), Some("o"));
    }

    #[test]
    fn extracts_with_cte_tables_and_inner_metrics() {
        let report = extract_document(&document(
            "sqlite",
            "WITH recent AS (SELECT cust_id, amount FROM orders WHERE amount > 10) \
             SELECT cust_id, SUM(amount) AS total FROM recent GROUP BY cust_id",
        ))
        .unwrap();
        assert!(report
            .tables
            .iter()
            .any(|table| table.name == "recent" && table.kind == "cte"));
        let total = report
            .metrics
            .iter()
            .find(|metric| metric.name == "total")
            .unwrap();
        assert_eq!(total.aggregate_function.as_deref(), Some("SUM"));
        assert!(report.metrics.iter().any(|metric| metric.name == "cust_id"));
    }

    #[test]
    fn extracts_join_relations() {
        let report = extract_document(&document(
            "mysql",
            "SELECT c.name, SUM(o.amount) AS total FROM customers c \
             LEFT JOIN orders o ON c.id = o.customer_id \
             JOIN refunds r ON r.order_id = o.id \
             GROUP BY c.name",
        ))
        .unwrap();
        assert_eq!(report.tables.len(), 3);
        assert_eq!(report.relations.len(), 2);
        assert_eq!(report.relations[0].left_table, "customers");
        assert_eq!(report.relations[0].right_table, "orders");
        assert_eq!(report.relations[0].kind, "left");
        assert_eq!(report.relations[1].left_table, "orders");
        assert_eq!(report.relations[1].right_table, "refunds");
        assert_eq!(report.relations[1].kind, "inner");
        let total = report
            .metrics
            .iter()
            .find(|metric| metric.name == "total")
            .unwrap();
        assert_eq!(total.source_table.as_deref(), Some("orders"));
    }

    #[test]
    fn records_uncovered_non_query_statement() {
        let report = extract_document(&document(
            "sqlite",
            "INSERT INTO orders VALUES (1); SELECT COUNT(*) AS n FROM orders",
        ))
        .unwrap();
        assert_eq!(report.uncovered.len(), 1);
        assert!(report.uncovered[0]
            .reason
            .contains("only SELECT and WITH queries are covered"));
        assert!(report.uncovered[0].statement_text.contains("INSERT"));
        assert_eq!(report.metrics.len(), 1);
    }

    #[test]
    fn returns_parse_error_without_repeating_the_source() {
        let error = extract_document(&document("sqlite", "SELECT FROM WHERE")).unwrap_err();
        match &error {
            dbcanon_types::DbCanonError::Parse(message) => {
                assert!(!message.contains("source test"), "{message}");
                assert!(message.contains("Expected") || message.contains("found"));
            }
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_dialect_with_source() {
        let error = extract_document(&document("oracle", "SELECT 1")).unwrap_err();
        match &error {
            dbcanon_types::DbCanonError::InvalidInput(message) => {
                assert!(message.contains("source test"));
                assert!(message.contains("unsupported SQL dialect"));
            }
            other => panic!("expected invalid input, got {other:?}"),
        }
    }

    #[test]
    fn finds_sales_amount_conflict_across_fixtures() {
        let monthly = extract_document(&fixture("monthly_report.sql")).unwrap();
        let refund = extract_document(&fixture("refund_report.sql")).unwrap();
        let conflicts = find_metric_conflicts(&[monthly, refund]);
        assert_eq!(conflicts.len(), 1);
        let conflict = &conflicts[0];
        assert_eq!(conflict.metric_name, "sales_amount");
        assert_eq!(conflict.candidates.len(), 2);
        assert_eq!(conflict.candidates[0].expression, "SUM(amount)");
        assert_eq!(
            conflict.candidates[0].source_table.as_deref(),
            Some("orders")
        );
        assert_eq!(conflict.candidates[0].source_name, "monthly_report");
        assert_eq!(conflict.candidates[1].expression, "SUM(amount)");
        assert_eq!(
            conflict.candidates[1].source_table.as_deref(),
            Some("order_refunds")
        );
        assert_eq!(conflict.candidates[1].source_name, "refund_report");
    }

    #[test]
    fn no_conflict_when_signature_matches() {
        let a = extract_document(&document(
            "sqlite",
            "SELECT SUM(amount) AS sales_amount FROM orders",
        ))
        .unwrap();
        let b = extract_document(&document(
            "sqlite",
            "SELECT SUM(amount) AS sales_amount FROM orders",
        ))
        .unwrap();
        assert!(find_metric_conflicts(&[a, b]).is_empty());
    }

    #[test]
    fn conflict_when_expression_differs_with_same_table() {
        let a = extract_document(&named_document(
            "monthly_report",
            "sqlite",
            "SELECT SUM(amount) AS sales_amount FROM orders",
        ))
        .unwrap();
        let b = extract_document(&named_document(
            "adhoc_report",
            "sqlite",
            "SELECT SUM(amount + fee) AS sales_amount FROM orders",
        ))
        .unwrap();
        let conflicts = find_metric_conflicts(&[a, b]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].metric_name, "sales_amount");
        assert_eq!(conflicts[0].candidates.len(), 2);
    }

    #[test]
    fn fixture_metrics_carry_source_paths() {
        let monthly = extract_document(&fixture("monthly_report.sql")).unwrap();
        assert_eq!(
            monthly.relative_path.as_deref(),
            Some("queries/monthly_report.sql")
        );
        assert_eq!(monthly.dialect, "sqlite");
        let customer_no = &monthly.metrics[0];
        assert_eq!(customer_no.name, "customer_no");
        assert_eq!(customer_no.aggregate_function, None);
        let sales = &monthly.metrics[1];
        assert_eq!(sales.name, "sales_amount");
        assert_eq!(sales.source_table.as_deref(), Some("orders"));
        assert!(monthly.uncovered.is_empty());
    }

    #[test]
    fn doris_view_with_tight_line_comments_extracts_tables() {
        let report = extract_document(&document(
            "doris",
            "SELECT pt, sum(sale_amt) AS sale_amt FROM ads_shop group by pt\n--部门口径说明\nUNION ALL SELECT pt, sum(sale_amt) AS sale_amt FROM dwd_trade group by pt",
        ))
        .unwrap();
        assert!(report.tables.iter().any(|table| table.name == "ads_shop"));
        assert!(report.tables.iter().any(|table| table.name == "dwd_trade"));
    }

    #[test]
    fn doris_view_with_ordering_before_union_extracts_both_branches() {
        let sql = "WITH t AS (SELECT a FROM ads_shop ORDER BY a\nUNION SELECT a FROM dwd_trade) SELECT a, COUNT(*) AS n FROM t GROUP BY a";
        let report = extract_document(&document("doris", &sql)).unwrap();
        assert!(report.tables.iter().any(|table| table.name == "ads_shop"));
        assert!(report.tables.iter().any(|table| table.name == "dwd_trade"));
        assert!(report.metrics.iter().any(|metric| metric.name == "n"));
    }

    #[test]
    fn single_source_aliases_are_not_metric_conflicts() {
        let report = extract_document(&document(
            "doris",
            "SELECT pt, sum(sale_amt) AS sale_amt FROM ads_shop group by pt\nUNION ALL SELECT pt, sum(other_amt) AS sale_amt FROM dwd_trade group by pt",
        ))
        .unwrap();
        assert!(find_metric_conflicts(&[report]).is_empty());
    }
}

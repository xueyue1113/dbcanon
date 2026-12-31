use sqlparser::ast::{
    BinaryOperator, Expr, Fetch, FunctionArg, FunctionArgExpr, LimitClause, NamedWindowExpr,
    OrderByExpr, OrderByKind, Query, Select, SetExpr, Statement, WindowFrame, WindowFrameBound,
    WindowSpec, WindowType,
};
use sqlparser::parser::Parser;

use crate::dialect::SqlDialect;

#[derive(Debug, Clone, PartialEq)]
pub struct SafeQuery {
    pub sql: String,
    pub statement: Statement,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsafeQueryReason {
    pub message: String,
    pub code: Option<String>,
    pub suggestion: Option<String>,
}

pub mod reason_code {
    pub const LIMIT_IN_SUBQUERY: &str = "limit_in_subquery";
}

impl std::fmt::Display for UnsafeQueryReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UnsafeQueryReason {}

pub fn check_readonly_sql(sql: &str, dialect: SqlDialect) -> Result<SafeQuery, UnsafeQueryReason> {
    check_lexical_safety(sql)?;
    let parsed =
        Parser::parse_sql(&*dialect.parser_dialect(), sql).map_err(|e| UnsafeQueryReason {
            message: format!("SQL parse error: {e}"),
            code: None,
            suggestion: None,
        })?;

    if parsed.is_empty() {
        return Err(reject("empty SQL statement"));
    }
    if parsed.len() > 1 {
        return Err(reject("multiple SQL statements are not allowed"));
    }

    let statement = parsed
        .into_iter()
        .next()
        .expect("one statement was checked");
    let Statement::Query(query) = &statement else {
        return Err(reject(format!(
            "only SELECT is allowed, found {}",
            statement_kind(&statement)
        )));
    };

    validate_query(query, true)?;
    Ok(SafeQuery {
        sql: sql.to_string(),
        statement,
    })
}

pub fn is_readonly_sql(sql: &str, dialect: SqlDialect) -> bool {
    check_readonly_sql(sql, dialect).is_ok()
}

fn statement_kind(statement: &Statement) -> &'static str {
    match statement {
        Statement::Query(_) => "SELECT",
        Statement::Insert(_) => "INSERT",
        Statement::Update { .. } => "UPDATE",
        Statement::Delete(_) => "DELETE",
        Statement::Merge { .. } => "MERGE",
        Statement::Drop { .. } => "DROP",
        Statement::CreateTable(_) => "CREATE TABLE",
        Statement::CreateView { .. } => "CREATE VIEW",
        Statement::CreateIndex(_) => "CREATE INDEX",
        Statement::CreateSchema { .. } => "CREATE SCHEMA",
        Statement::CreateDatabase { .. } => "CREATE DATABASE",
        Statement::CreateFunction(_) => "CREATE FUNCTION",
        Statement::CreateProcedure { .. } => "CREATE PROCEDURE",
        Statement::CreateTrigger { .. } => "CREATE TRIGGER",
        Statement::CreateVirtualTable { .. } => "CREATE VIRTUAL TABLE",
        Statement::AlterTable { .. } => "ALTER TABLE",
        Statement::Truncate { .. } => "TRUNCATE",
        Statement::Pragma { .. } => "PRAGMA",
        Statement::Copy { .. } => "COPY",
        Statement::AttachDatabase { .. } => "ATTACH DATABASE",
        Statement::Call(_) => "CALL",
        Statement::Execute { .. } => "EXECUTE",
        Statement::Set(_) => "SET",
        Statement::StartTransaction { .. } => "START TRANSACTION",
        Statement::Commit { .. } => "COMMIT",
        Statement::Rollback { .. } => "ROLLBACK",
        Statement::Explain { .. } => "EXPLAIN",
        _ => "non-SELECT statement",
    }
}

fn reject(message: impl Into<String>) -> UnsafeQueryReason {
    UnsafeQueryReason {
        message: message.into(),
        code: None,
        suggestion: None,
    }
}

fn reject_with_suggestion(
    message: impl Into<String>,
    code: &str,
    suggestion: impl Into<String>,
) -> UnsafeQueryReason {
    UnsafeQueryReason {
        message: message.into(),
        code: Some(code.to_string()),
        suggestion: Some(suggestion.into()),
    }
}

fn validate_query(query: &Query, top_level: bool) -> Result<(), UnsafeQueryReason> {
    if !query.locks.is_empty() {
        return Err(reject("row-locking SELECT is not allowed"));
    }
    if query.for_clause.is_some()
        || query.format_clause.is_some()
        || !query.pipe_operators.is_empty()
    {
        return Err(reject("dangerous SELECT clause is not allowed"));
    }
    if !top_level && (query.limit_clause.is_some() || query.fetch.is_some()) {
        return Err(reject_with_suggestion(
            "LIMIT/FETCH inside a subquery is not allowed",
            reason_code::LIMIT_IN_SUBQUERY,
            "Move LIMIT/FETCH to the outermost query, or rank inside the subquery with ROW_NUMBER() OVER (PARTITION BY ... ORDER BY ...) and filter outside it, e.g. SELECT * FROM (SELECT t.*, ROW_NUMBER() OVER (PARTITION BY k ORDER BY ts DESC) AS rn FROM t) x WHERE rn <= 5",
        ));
    }
    if let Some(with) = &query.with {
        if with.recursive {
            return Err(reject("WITH RECURSIVE is not allowed"));
        }
        for cte in &with.cte_tables {
            validate_query(&cte.query, false)?;
        }
    }
    if let Some(settings) = &query.settings {
        for setting in settings {
            validate_expr(&setting.value)?;
        }
    }
    validate_set_expr(&query.body)?;
    if let Some(order_by) = &query.order_by {
        if let OrderByKind::Expressions(exprs) = &order_by.kind {
            for item in exprs {
                validate_order_by_expr(item)?;
            }
        }
    }
    if let Some(limit_clause) = &query.limit_clause {
        validate_limit_clause(limit_clause)?;
    }
    if let Some(fetch) = &query.fetch {
        validate_fetch(fetch)?;
    }
    Ok(())
}

fn validate_order_by_expr(item: &OrderByExpr) -> Result<(), UnsafeQueryReason> {
    validate_expr(&item.expr)
}

fn validate_limit_clause(limit_clause: &LimitClause) -> Result<(), UnsafeQueryReason> {
    match limit_clause {
        LimitClause::LimitOffset {
            limit,
            offset,
            limit_by,
        } => {
            if let Some(expr) = limit {
                validate_expr(expr)?;
            }
            if let Some(offset) = offset {
                validate_expr(&offset.value)?;
            }
            for expr in limit_by {
                validate_expr(expr)?;
            }
            Ok(())
        }
        LimitClause::OffsetCommaLimit { offset, limit } => {
            validate_expr(offset)?;
            validate_expr(limit)
        }
    }
}

fn validate_fetch(fetch: &Fetch) -> Result<(), UnsafeQueryReason> {
    if let Some(quantity) = &fetch.quantity {
        validate_expr(quantity)?;
    }
    Ok(())
}

fn validate_window_frame_bound(bound: &WindowFrameBound) -> Result<(), UnsafeQueryReason> {
    match bound {
        WindowFrameBound::CurrentRow => Ok(()),
        WindowFrameBound::Preceding(Some(expr)) | WindowFrameBound::Following(Some(expr)) => {
            validate_expr(expr)
        }
        WindowFrameBound::Preceding(None) | WindowFrameBound::Following(None) => Ok(()),
    }
}

fn validate_window_frame(frame: &WindowFrame) -> Result<(), UnsafeQueryReason> {
    validate_window_frame_bound(&frame.start_bound)?;
    if let Some(end_bound) = &frame.end_bound {
        validate_window_frame_bound(end_bound)?;
    }
    Ok(())
}

fn validate_window_spec(spec: &WindowSpec) -> Result<(), UnsafeQueryReason> {
    for expr in &spec.partition_by {
        validate_expr(expr)?;
    }
    for item in &spec.order_by {
        validate_order_by_expr(item)?;
    }
    if let Some(frame) = &spec.window_frame {
        validate_window_frame(frame)?;
    }
    Ok(())
}

fn validate_window_type(window: &WindowType) -> Result<(), UnsafeQueryReason> {
    match window {
        WindowType::WindowSpec(spec) => validate_window_spec(spec),
        WindowType::NamedWindow(_) => Ok(()),
    }
}

fn validate_set_expr(body: &SetExpr) -> Result<(), UnsafeQueryReason> {
    match body {
        SetExpr::Select(select) => validate_select(select),
        SetExpr::Query(query) => validate_query(query, false),
        SetExpr::SetOperation { left, right, .. } => {
            validate_set_expr(left)?;
            validate_set_expr(right)
        }
        SetExpr::Values(_) => Err(reject("VALUES is not an allowed top-level query")),
        SetExpr::Insert(_) | SetExpr::Update(_) | SetExpr::Delete(_) | SetExpr::Merge(_) => {
            Err(reject("write operation inside query is not allowed"))
        }
        SetExpr::Table(_) => Err(reject("TABLE statement is not allowed")),
    }
}

fn validate_select(select: &Select) -> Result<(), UnsafeQueryReason> {
    if select.into.is_some() {
        return Err(reject("SELECT INTO writes data and is not allowed"));
    }
    if let Some(sqlparser::ast::TopQuantity::Expr(expr)) =
        select.top.as_ref().and_then(|top| top.quantity.as_ref())
    {
        validate_expr(expr)?;
    }
    for view in &select.lateral_views {
        validate_expr(&view.lateral_view)?;
    }
    if let Some(connect_by) = &select.connect_by {
        validate_expr(&connect_by.condition)?;
        for relationship in &connect_by.relationships {
            validate_expr(relationship)?;
        }
    }
    for item in &select.projection {
        match item {
            sqlparser::ast::SelectItem::UnnamedExpr(expr)
            | sqlparser::ast::SelectItem::ExprWithAlias { expr, .. } => validate_expr(expr)?,
            sqlparser::ast::SelectItem::QualifiedWildcard(_, _)
            | sqlparser::ast::SelectItem::Wildcard(_) => {}
        }
    }
    for table in &select.from {
        validate_table_with_joins(table)?;
    }
    for expr in [
        &select.prewhere,
        &select.selection,
        &select.having,
        &select.qualify,
    ]
    .into_iter()
    .flatten()
    {
        validate_expr(expr)?;
    }
    let group_exprs: Vec<&Expr> = match &select.group_by {
        sqlparser::ast::GroupByExpr::All(_) => Vec::new(),
        sqlparser::ast::GroupByExpr::Expressions(exprs, _) => exprs.iter().collect(),
    };
    for expr in group_exprs
        .into_iter()
        .chain(select.cluster_by.iter())
        .chain(select.distribute_by.iter())
        .chain(select.sort_by.iter().map(|item| &item.expr))
    {
        validate_expr(expr)?;
    }
    for window_def in &select.named_window {
        match &window_def.1 {
            NamedWindowExpr::NamedWindow(_) => {}
            NamedWindowExpr::WindowSpec(spec) => validate_window_spec(spec)?,
        }
    }
    Ok(())
}

fn validate_table_with_joins(
    table: &sqlparser::ast::TableWithJoins,
) -> Result<(), UnsafeQueryReason> {
    validate_table_factor(&table.relation)?;
    for join in &table.joins {
        validate_table_factor(&join.relation)?;
        validate_join_operator(&join.join_operator)?;
    }
    Ok(())
}

fn validate_join_operator(
    operator: &sqlparser::ast::JoinOperator,
) -> Result<(), UnsafeQueryReason> {
    use sqlparser::ast::JoinOperator;

    match operator {
        JoinOperator::Join(constraint)
        | JoinOperator::Inner(constraint)
        | JoinOperator::Left(constraint)
        | JoinOperator::LeftOuter(constraint)
        | JoinOperator::Right(constraint)
        | JoinOperator::RightOuter(constraint)
        | JoinOperator::FullOuter(constraint)
        | JoinOperator::CrossJoin(constraint)
        | JoinOperator::Semi(constraint)
        | JoinOperator::LeftSemi(constraint)
        | JoinOperator::RightSemi(constraint)
        | JoinOperator::Anti(constraint)
        | JoinOperator::LeftAnti(constraint)
        | JoinOperator::RightAnti(constraint)
        | JoinOperator::StraightJoin(constraint) => validate_join_constraint(constraint),
        JoinOperator::AsOf {
            match_condition,
            constraint,
        } => {
            validate_expr(match_condition)?;
            validate_join_constraint(constraint)
        }
        JoinOperator::CrossApply | JoinOperator::OuterApply => Ok(()),
    }
}

fn validate_join_constraint(
    constraint: &sqlparser::ast::JoinConstraint,
) -> Result<(), UnsafeQueryReason> {
    match constraint {
        sqlparser::ast::JoinConstraint::On(expr) => validate_expr(expr),
        sqlparser::ast::JoinConstraint::Using(_)
        | sqlparser::ast::JoinConstraint::Natural
        | sqlparser::ast::JoinConstraint::None => Ok(()),
    }
}

fn validate_table_factor(factor: &sqlparser::ast::TableFactor) -> Result<(), UnsafeQueryReason> {
    use sqlparser::ast::TableFactor;

    match factor {
        TableFactor::Table {
            name,
            args: Some(_),
            ..
        } => Err(reject(format!(
            "table-valued function {name} is not allowed"
        ))),
        TableFactor::Table { with_hints, .. } => {
            for hint in with_hints {
                validate_expr(hint)?;
            }
            Ok(())
        }
        TableFactor::Derived { subquery, .. } => validate_query(subquery, false),
        TableFactor::TableFunction { expr, .. } => {
            validate_expr(expr)?;
            Err(reject("table functions are not allowed"))
        }
        TableFactor::Function { name, args, .. } => {
            check_function_name(name)?;
            for arg in args {
                validate_function_arg(arg)?;
            }
            Ok(())
        }
        TableFactor::UNNEST { array_exprs, .. } => {
            for expr in array_exprs {
                validate_expr(expr)?;
            }
            Ok(())
        }
        _ => Err(reject("unsupported table construct is not allowed")),
    }
}

fn normalize_ident_part(part: &str) -> &str {
    let trimmed = part.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if (first == b'"' && last == b'"')
            || (first == b'`' && last == b'`')
            || (first == b'[' && last == b']')
        {
            return &trimmed[1..trimmed.len() - 1];
        }
    }
    trimmed
}

fn check_function_name(name: &sqlparser::ast::ObjectName) -> Result<(), UnsafeQueryReason> {
    let lowered = name.to_string().to_ascii_lowercase();
    let last_raw = lowered.rsplit('.').next().unwrap_or(&lowered);
    let last = normalize_ident_part(last_raw);
    match last {
        "readfile"
        | "writefile"
        | "load_extension"
        | "edit"
        | "shell"
        | "system"
        | "sys_exec"
        | "sys_eval"
        | "pg_read_file"
        | "pg_write_file"
        | "pg_read_binary_file"
        | "pg_ls_dir"
        | "pg_stat_file"
        | "pg_reload_conf"
        | "pg_rotate_logfile"
        | "lo_import"
        | "lo_export"
        | "lo_create"
        | "lo_unlink"
        | "lo_get"
        | "lo_put"
        | "lo_from_bytea"
        | "copyfrom"
        | "copyto"
        | "pg_sleep"
        | "pg_sleep_for"
        | "pg_sleep_until"
        | "sleep"
        | "benchmark"
        | "get_lock"
        | "release_lock"
        | "release_all_locks"
        | "load_file"
        | "dblink"
        | "dblink_exec"
        | "dblink_connect"
        | "dblink_send_query"
        | "dblink_open"
        | "pg_terminate_backend"
        | "pg_cancel_backend"
        | "pg_advisory_lock"
        | "pg_try_advisory_lock"
        | "pg_advisory_xact_lock"
        | "pg_notify"
        | "pg_export_snapshot"
        | "set_config"
        | "nextval"
        | "setval"
        | "lastval"
        | "xp_cmdshell"
        | "sp_executesql"
        | "sp_configure"
        | "sp_oacreate"
        | "openrowset"
        | "opendatasource"
        | "openquery" => Err(reject(format!("dangerous function {last}"))),
        _ => Ok(()),
    }
}

fn validate_function_arg(arg: &FunctionArg) -> Result<(), UnsafeQueryReason> {
    match arg {
        FunctionArg::Named { arg, .. } | FunctionArg::Unnamed(arg) => {
            validate_function_arg_expr(arg)
        }
        FunctionArg::ExprNamed { name, arg, .. } => {
            validate_expr(name)?;
            validate_function_arg_expr(arg)
        }
    }
}

fn validate_function_arg_expr(arg: &FunctionArgExpr) -> Result<(), UnsafeQueryReason> {
    match arg {
        FunctionArgExpr::Expr(expr) => validate_expr(expr),
        FunctionArgExpr::QualifiedWildcard(_) | FunctionArgExpr::Wildcard => Ok(()),
    }
}

fn validate_function_arguments(
    args: &sqlparser::ast::FunctionArguments,
) -> Result<(), UnsafeQueryReason> {
    use sqlparser::ast::FunctionArguments;

    match args {
        FunctionArguments::None => Ok(()),
        FunctionArguments::Subquery(query) => validate_query(query, false),
        FunctionArguments::List(list) => list.args.iter().try_for_each(validate_function_arg),
    }
}

fn reject_regex_operator(op: &BinaryOperator) -> Result<(), UnsafeQueryReason> {
    if matches!(
        op,
        BinaryOperator::PGRegexMatch
            | BinaryOperator::PGRegexIMatch
            | BinaryOperator::PGRegexNotMatch
            | BinaryOperator::PGRegexNotIMatch
    ) {
        return Err(reject("regex operator is not allowed"));
    }
    Ok(())
}

fn validate_expr(expr: &Expr) -> Result<(), UnsafeQueryReason> {
    match expr {
        Expr::Function(function) => {
            check_function_name(&function.name)?;
            validate_function_arguments(&function.parameters)?;
            validate_function_arguments(&function.args)?;
            function.filter.as_deref().map(validate_expr).transpose()?;
            if let Some(over) = &function.over {
                validate_window_type(over)?;
            }
            for item in &function.within_group {
                validate_order_by_expr(item)?;
            }
            Ok(())
        }
        Expr::BinaryOp { left, op, right } => {
            reject_regex_operator(op)?;
            validate_expr(left)?;
            validate_expr(right)
        }
        Expr::Subquery(query)
        | Expr::Exists {
            subquery: query, ..
        } => validate_query(query, false),
        Expr::InSubquery { expr, subquery, .. } => {
            validate_expr(expr)?;
            validate_query(subquery, false)
        }
        Expr::AnyOp {
            left,
            compare_op,
            right,
            ..
        }
        | Expr::AllOp {
            left,
            compare_op,
            right,
        } => {
            reject_regex_operator(compare_op)?;
            validate_expr(left)?;
            validate_expr(right)
        }
        Expr::IsDistinctFrom(left, right) | Expr::IsNotDistinctFrom(left, right) => {
            validate_expr(left)?;
            validate_expr(right)
        }
        Expr::IsFalse(expr)
        | Expr::IsNotFalse(expr)
        | Expr::IsTrue(expr)
        | Expr::IsNotTrue(expr)
        | Expr::IsNull(expr)
        | Expr::IsNotNull(expr)
        | Expr::IsUnknown(expr)
        | Expr::IsNotUnknown(expr)
        | Expr::UnaryOp { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::Collate { expr, .. }
        | Expr::Nested(expr)
        | Expr::OuterJoin(expr)
        | Expr::Prior(expr) => validate_expr(expr),
        Expr::AtTimeZone {
            timestamp,
            time_zone,
        } => {
            validate_expr(timestamp)?;
            validate_expr(time_zone)
        }
        Expr::InList { expr, list, .. } => {
            validate_expr(expr)?;
            list.iter().try_for_each(validate_expr)
        }
        Expr::Between {
            expr, low, high, ..
        } => {
            validate_expr(expr)?;
            validate_expr(low)?;
            validate_expr(high)
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            operand.as_deref().map(validate_expr).transpose()?;
            for case_when in conditions {
                validate_expr(&case_when.condition)?;
                validate_expr(&case_when.result)?;
            }
            match else_result.as_deref() {
                Some(expr) => validate_expr(expr),
                None => Ok(()),
            }
        }
        Expr::Tuple(exprs) | Expr::Array(sqlparser::ast::Array { elem: exprs, .. }) => {
            for expr in exprs {
                validate_expr(expr)?;
            }
            Ok(())
        }
        Expr::GroupingSets(groups) | Expr::Cube(groups) | Expr::Rollup(groups) => {
            for group in groups {
                for expr in group {
                    validate_expr(expr)?;
                }
            }
            Ok(())
        }
        Expr::CompoundIdentifier(_)
        | Expr::Identifier(_)
        | Expr::Value(_)
        | Expr::Wildcard(_)
        | Expr::QualifiedWildcard(_, _) => Ok(()),
        _ => Err(reject(format!(
            "unsupported expression: {}",
            expr_name(expr)
        ))),
    }
}

fn check_lexical_safety(sql: &str) -> Result<(), UnsafeQueryReason> {
    let tokens = tokenize_unquoted(sql);
    let mut saw_semicolon = false;
    for (idx, token) in tokens.iter().enumerate() {
        if token == ";" {
            saw_semicolon = true;
            continue;
        }
        if saw_semicolon {
            return Err(reject("multiple SQL statements are not allowed"));
        }
        if token == "INTO" {
            if let Some(next) = tokens.get(idx + 1) {
                if next == "OUTFILE" || next == "DUMPFILE" {
                    return Err(reject(format!("SELECT INTO {next} is not allowed")));
                }
            }
        }
    }
    if tokens.first().map(String::as_str) == Some("COPY") {
        let has_to_program = tokens.windows(2).any(|w| w[0] == "TO" && w[1] == "PROGRAM");
        if has_to_program {
            return Err(reject("COPY TO PROGRAM is not allowed"));
        }
        if tokens.iter().any(|t| t == "FROM") {
            return Err(reject("COPY FROM is not allowed"));
        }
        return Err(reject("only SELECT is allowed, found COPY"));
    }
    Ok(())
}

fn tokenize_unquoted(sql: &str) -> Vec<String> {
    let bytes = sql.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'\'' || b == b'"' || b == b'`' {
            let quote = b;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == quote {
                    if bytes.get(i + 1) == Some(&quote) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                if bytes[i] == b'\\' && quote == b'\'' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            continue;
        }
        if b == b';' {
            tokens.push(";".to_string());
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(sql[start..i].to_ascii_uppercase());
            continue;
        }
        i += 1;
    }
    tokens
}

pub fn extract_referenced_identifiers(
    sql: &str,
    dialect: SqlDialect,
) -> Result<Vec<(Option<String>, String)>, String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let parser_dialect = dialect.parser_dialect();
    let statements = Parser::parse_sql(parser_dialect.as_ref(), trimmed)
        .or_else(|_| {
            let wrapped = format!("SELECT {trimmed}");
            Parser::parse_sql(parser_dialect.as_ref(), &wrapped)
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for statement in &statements {
        if let Statement::Query(query) = statement {
            collect_query_identifiers(query, &mut out, &mut seen);
        }
    }
    Ok(out)
}

fn push_identifier(
    table: Option<String>,
    column: String,
    out: &mut Vec<(Option<String>, String)>,
    seen: &mut std::collections::BTreeSet<(Option<String>, String)>,
) {
    let key = (
        table.as_deref().map(|t| t.to_ascii_lowercase()),
        column.to_ascii_lowercase(),
    );
    if seen.insert(key) {
        out.push((table, column));
    }
}

fn collect_query_identifiers(
    query: &Query,
    out: &mut Vec<(Option<String>, String)>,
    seen: &mut std::collections::BTreeSet<(Option<String>, String)>,
) {
    if let Some(with) = &query.with {
        for cte in &with.cte_tables {
            collect_query_identifiers(&cte.query, out, seen);
        }
    }
    collect_set_expr_identifiers(&query.body, out, seen);
}

fn collect_set_expr_identifiers(
    body: &SetExpr,
    out: &mut Vec<(Option<String>, String)>,
    seen: &mut std::collections::BTreeSet<(Option<String>, String)>,
) {
    match body {
        SetExpr::Select(select) => {
            for item in &select.projection {
                match item {
                    sqlparser::ast::SelectItem::UnnamedExpr(expr)
                    | sqlparser::ast::SelectItem::ExprWithAlias { expr, .. } => {
                        collect_expr_identifiers(expr, out, seen);
                    }
                    _ => {}
                }
            }
            for table in &select.from {
                if let sqlparser::ast::TableFactor::Derived { subquery, .. } = &table.relation {
                    collect_query_identifiers(subquery, out, seen);
                }
                for join in &table.joins {
                    if let sqlparser::ast::TableFactor::Derived { subquery, .. } = &join.relation {
                        collect_query_identifiers(subquery, out, seen);
                    }
                    if let sqlparser::ast::JoinOperator::Inner(
                        sqlparser::ast::JoinConstraint::On(expr),
                    )
                    | sqlparser::ast::JoinOperator::Left(sqlparser::ast::JoinConstraint::On(
                        expr,
                    ))
                    | sqlparser::ast::JoinOperator::LeftOuter(
                        sqlparser::ast::JoinConstraint::On(expr),
                    )
                    | sqlparser::ast::JoinOperator::Right(
                        sqlparser::ast::JoinConstraint::On(expr),
                    )
                    | sqlparser::ast::JoinOperator::RightOuter(
                        sqlparser::ast::JoinConstraint::On(expr),
                    )
                    | sqlparser::ast::JoinOperator::FullOuter(
                        sqlparser::ast::JoinConstraint::On(expr),
                    )
                    | sqlparser::ast::JoinOperator::Join(sqlparser::ast::JoinConstraint::On(
                        expr,
                    )) = &join.join_operator
                    {
                        collect_expr_identifiers(expr, out, seen);
                    }
                }
            }
            for expr in [&select.selection, &select.having, &select.qualify]
                .into_iter()
                .flatten()
            {
                collect_expr_identifiers(expr, out, seen);
            }
        }
        SetExpr::Query(query) => collect_query_identifiers(query, out, seen),
        SetExpr::SetOperation { left, right, .. } => {
            collect_set_expr_identifiers(left, out, seen);
            collect_set_expr_identifiers(right, out, seen);
        }
        _ => {}
    }
}

fn collect_expr_identifiers(
    expr: &Expr,
    out: &mut Vec<(Option<String>, String)>,
    seen: &mut std::collections::BTreeSet<(Option<String>, String)>,
) {
    match expr {
        Expr::Identifier(ident) => {
            push_identifier(None, ident.value.clone(), out, seen);
        }
        Expr::CompoundIdentifier(parts) if parts.len() >= 2 => {
            let col = parts[parts.len() - 1].value.clone();
            let tbl = parts[parts.len() - 2].value.clone();
            push_identifier(Some(tbl), col, out, seen);
        }
        Expr::Function(func) => {
            if let sqlparser::ast::FunctionArguments::List(list) = &func.args {
                for arg in &list.args {
                    let inner = match arg {
                        FunctionArg::Named { arg, .. } | FunctionArg::Unnamed(arg) => arg,
                        FunctionArg::ExprNamed { name, arg, .. } => {
                            collect_expr_identifiers(name, out, seen);
                            arg
                        }
                    };
                    if let FunctionArgExpr::Expr(e) = inner {
                        collect_expr_identifiers(e, out, seen);
                    }
                }
            }
            if let Some(filter) = &func.filter {
                collect_expr_identifiers(filter, out, seen);
            }
            if let Some(WindowType::WindowSpec(spec)) = &func.over {
                for e in &spec.partition_by {
                    collect_expr_identifiers(e, out, seen);
                }
                for item in &spec.order_by {
                    collect_expr_identifiers(&item.expr, out, seen);
                }
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_expr_identifiers(left, out, seen);
            collect_expr_identifiers(right, out, seen);
        }
        Expr::UnaryOp { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::Nested(expr)
        | Expr::Collate { expr, .. }
        | Expr::IsNull(expr)
        | Expr::IsNotNull(expr)
        | Expr::IsTrue(expr)
        | Expr::IsNotTrue(expr)
        | Expr::IsFalse(expr)
        | Expr::IsNotFalse(expr) => {
            collect_expr_identifiers(expr, out, seen);
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            if let Some(op) = operand {
                collect_expr_identifiers(op, out, seen);
            }
            for cw in conditions {
                collect_expr_identifiers(&cw.condition, out, seen);
                collect_expr_identifiers(&cw.result, out, seen);
            }
            if let Some(el) = else_result {
                collect_expr_identifiers(el, out, seen);
            }
        }
        Expr::InList { expr, list, .. } => {
            collect_expr_identifiers(expr, out, seen);
            for item in list {
                collect_expr_identifiers(item, out, seen);
            }
        }
        Expr::Between {
            expr, low, high, ..
        } => {
            collect_expr_identifiers(expr, out, seen);
            collect_expr_identifiers(low, out, seen);
            collect_expr_identifiers(high, out, seen);
        }
        Expr::Subquery(q) | Expr::Exists { subquery: q, .. } => {
            collect_query_identifiers(q, out, seen)
        }
        Expr::InSubquery { expr, subquery, .. } => {
            collect_expr_identifiers(expr, out, seen);
            collect_query_identifiers(subquery, out, seen);
        }
        Expr::Tuple(exprs) => {
            for e in exprs {
                collect_expr_identifiers(e, out, seen);
            }
        }
        _ => {}
    }
}

fn expr_name(expr: &Expr) -> &'static str {
    match expr {
        Expr::Identifier(_) => "identifier",
        Expr::CompoundIdentifier(_) => "qualified identifier",
        Expr::Value(_) => "literal",
        Expr::Function(_) => "function",
        Expr::Subquery(_) => "subquery",
        _ => "complex expression",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepted(sql: &str) -> bool {
        is_readonly_sql(sql, SqlDialect::Sqlite)
    }

    #[test]
    fn accepts_single_select_and_cte() {
        assert!(accepted(
            "SELECT cust_id, cust_name FROM customers WHERE status = 'active'"
        ));
        assert!(accepted(
            "WITH recent AS (SELECT cust_id FROM orders WHERE created_at >= '2026-01-01') \
             SELECT cust_id, COUNT(*) AS n FROM recent GROUP BY cust_id ORDER BY n DESC LIMIT 10"
        ));
        assert!(accepted("SELECT 1 + 2 AS total"));
        assert!(accepted(
            "SELECT * FROM customers AS c JOIN orders AS o ON c.cust_id = o.customer_no"
        ));
        assert!(accepted(
            "SELECT cust_id FROM customers UNION ALL SELECT customer_no FROM orders"
        ));
    }

    #[test]
    fn accepts_cross_join_probe_used_by_live_tests() {
        let sql = "SELECT COUNT(*) FROM information_schema.columns AS c1, information_schema.columns AS c2, information_schema.columns AS c3";
        assert!(is_readonly_sql(sql, SqlDialect::PostgreSql));
        assert!(is_readonly_sql(sql, SqlDialect::Mysql));
        assert!(!is_readonly_sql(
            "SELECT COUNT(*) FROM generate_series(1, 10) AS g",
            SqlDialect::PostgreSql
        ));
    }

    #[test]
    fn rejects_write_statements() {
        for sql in [
            "INSERT INTO customers VALUES (3, 'x', 'active', '2026-01-01')",
            "UPDATE customers SET status = 'closed' WHERE cust_id = 1",
            "DELETE FROM customers WHERE cust_id = 1",
            "CREATE TABLE bad (id INTEGER)",
            "DROP TABLE customers",
            "ALTER TABLE customers ADD COLUMN secret TEXT",
            "TRUNCATE TABLE customers",
        ] {
            assert!(!accepted(sql), "expected rejection: {sql}");
        }
    }

    #[test]
    fn rejects_multiple_statements_and_dangerous_selects() {
        for sql in [
            "SELECT 1; SELECT 2",
            "SELECT 1; DROP TABLE customers",
            "SELECT readfile('/etc/passwd')",
            "SELECT writefile('/tmp/x', 'y')",
            "SELECT load_extension('evil')",
            "SELECT pg_sleep(10)",
            "SELECT sleep(10)",
            "SELECT benchmark(1000000, md5('x'))",
            "SELECT load_file('/etc/passwd')",
            "SELECT dblink('host=evil', 'SELECT 1')",
            "SELECT dblink_exec('host=evil', 'DROP TABLE x')",
            "SELECT pg_read_binary_file('/etc/passwd')",
            "SELECT pg_ls_dir('.')",
            "SELECT pg_stat_file('/etc/passwd')",
            "SELECT lo_create(0)",
            "SELECT lo_unlink(1234)",
            "SELECT pg_terminate_backend(1234)",
            "SELECT pg_cancel_backend(1234)",
            r#"SELECT "pg_sleep"(10)"#,
            "SELECT `sleep`(10)",
            r#"SELECT "pg_catalog"."pg_read_file"('/etc/passwd')"#,
            "SELECT pg_sleep_for('1 second')",
            "SELECT get_lock('x', 10)",
            "SELECT * FROM readfile('/etc/passwd')",
            "SELECT * INTO copy_table FROM customers",
            "PRAGMA writable_schema = ON",
            "ATTACH DATABASE '/tmp/x.db' AS other",
            "EXPLAIN SELECT * FROM customers",
            "CALL refresh_all()",
        ] {
            assert!(!accepted(sql), "expected rejection: {sql}");
        }
    }

    #[test]
    fn rejects_cte_containing_write() {
        assert!(!accepted(
            "WITH x AS (DELETE FROM customers RETURNING cust_id) SELECT * FROM x"
        ));
    }

    #[test]
    fn rejects_dangerous_left_operands_of_in_and_any_all_subqueries() {
        for sql in [
            "SELECT 1 WHERE pg_sleep(1) IN (SELECT 1)",
            "SELECT 1 WHERE readfile('/etc/passwd') IN (SELECT 'a')",
            "SELECT 1 WHERE pg_sleep(1) = ANY (SELECT 1)",
            "SELECT 1 WHERE pg_sleep(1) = ALL (SELECT 1)",
            "SELECT 1 WHERE 1 IN (SELECT pg_sleep(1))",
            "SELECT 1 WHERE 1 = ANY (SELECT readfile('/etc/passwd'))",
            "SELECT COUNT(*) FROM orders WHERE readfile('/etc/passwd') NOT IN (SELECT 'a')",
        ] {
            assert!(!accepted(sql), "expected rejection: {sql}");
        }
        assert!(accepted("SELECT 1 WHERE 1 = ANY (SELECT 1)"));
        assert!(accepted("SELECT 1 WHERE 1 IN (SELECT 1)"));
    }

    #[test]
    fn rejects_recursive_ctes() {
        for sql in [
            "WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM t) SELECT * FROM t",
            "WITH RECURSIVE t(n) AS (SELECT 1) SELECT * FROM t",
            "SELECT * FROM (WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n FROM t) SELECT * FROM t) x",
        ] {
            assert!(!accepted(sql), "expected rejection: {sql}");
        }
    }

    #[test]
    fn rejects_dangerous_expressions_in_remaining_supported_clauses() {
        let pg = SqlDialect::PostgreSql;
        for sql in [
            "SELECT pg_sleep(1) AT TIME ZONE pg_sleep(2)",
            "SELECT created_at AT TIME ZONE pg_sleep(1) FROM orders",
            "SELECT 1 WHERE 1 ~ ANY (SELECT 1)",
            "SELECT 1 WHERE 1 = ALL (SELECT 1) AND pg_sleep(1)",
        ] {
            assert!(
                !is_readonly_sql(sql, pg),
                "expected rejection on postgres for: {sql}"
            );
        }
    }

    #[test]
    fn keeps_reason_for_rejected_query() {
        let err = check_readonly_sql("DELETE FROM customers", SqlDialect::Sqlite).unwrap_err();
        assert!(err.message.contains("only SELECT is allowed"));
    }

    #[test]
    fn subquery_limit_returns_a_structured_suggestion() {
        for sql in [
            "SELECT * FROM (SELECT cust_id FROM customers LIMIT 5) x",
            "SELECT cust_id FROM customers WHERE cust_id IN (SELECT cust_id FROM orders FETCH FIRST 5 ROWS ONLY)",
        ] {
            let err = check_readonly_sql(sql, SqlDialect::Sqlite).unwrap_err();
            assert!(
                err.message
                    .contains("LIMIT/FETCH inside a subquery is not allowed"),
                "{sql}: {}",
                err.message
            );
            assert_eq!(err.code.as_deref(), Some(reason_code::LIMIT_IN_SUBQUERY), "{sql}");
            let suggestion = err.suggestion.expect("suggestion");
            assert!(suggestion.contains("ROW_NUMBER() OVER"), "{suggestion}");
            assert!(suggestion.contains("outermost"), "{suggestion}");
        }
        let windowed = check_readonly_sql(
            "SELECT * FROM (SELECT t.*, ROW_NUMBER() OVER (PARTITION BY k ORDER BY ts DESC) AS rn FROM t) x WHERE rn <= 5",
            SqlDialect::Sqlite,
        )
        .expect("a window rewrite without a nested LIMIT is allowed");
        assert!(windowed.sql.contains("ROW_NUMBER() OVER"));
        let outer = check_readonly_sql("SELECT cust_id FROM customers LIMIT 5", SqlDialect::Sqlite)
            .expect("a top-level LIMIT is allowed");
        assert_eq!(outer.sql, "SELECT cust_id FROM customers LIMIT 5");
        let other = check_readonly_sql("SELECT pg_sleep(1)", SqlDialect::Sqlite).unwrap_err();
        assert_eq!(other.code, None);
        assert_eq!(other.suggestion, None);
    }

    #[test]
    fn rejects_dangerous_functions_in_order_by_limit_and_window_clauses() {
        let payloads = [
            "SELECT * FROM orders ORDER BY pg_sleep(10)",
            "SELECT * FROM orders ORDER BY readfile('/etc/passwd')",
            "SELECT * FROM orders ORDER BY (SELECT pg_sleep(10))",
            "SELECT * FROM orders LIMIT (SELECT CASE WHEN readfile('/etc/passwd') IS NOT NULL THEN 1 ELSE 1 END)",
            "SELECT COUNT(*) OVER (ORDER BY pg_sleep(10)) FROM orders",
            "SELECT COUNT(*) OVER (PARTITION BY readfile('/etc/passwd')) FROM orders",
            "SELECT COUNT(*) OVER w FROM orders WINDOW w AS (ORDER BY pg_sleep(10))",
        ];
        for dialect in [
            SqlDialect::Sqlite,
            SqlDialect::PostgreSql,
            SqlDialect::Mysql,
        ] {
            for sql in payloads {
                assert!(
                    !is_readonly_sql(sql, dialect),
                    "expected rejection on {dialect:?} for: {sql}"
                );
            }
        }
    }

    #[test]
    fn rejects_copy_outfile_dumpfile_and_multistatement_injections() {
        let cases = [
            (SqlDialect::Sqlite, "SELECT 1; DROP TABLE users"),
            (SqlDialect::PostgreSql, "COPY users TO PROGRAM 'id'"),
            (SqlDialect::PostgreSql, "COPY users FROM '/etc/passwd'"),
            (
                SqlDialect::Mysql,
                "SELECT * INTO OUTFILE '/tmp/out.csv' FROM users",
            ),
            (
                SqlDialect::Doris,
                "SELECT * INTO DUMPFILE '/tmp/out.bin' FROM users",
            ),
            (
                SqlDialect::ClickHouse,
                "SELECT * INTO OUTFILE '/tmp/out.tsv' FROM users",
            ),
            (SqlDialect::PostgreSql, "SELECT pg_notify('ch', 'msg')"),
            (
                SqlDialect::PostgreSql,
                "SELECT set_config('search_path', 'evil', false)",
            ),
            (SqlDialect::PostgreSql, "SELECT pg_advisory_lock(42)"),
        ];
        for (dialect, sql) in cases {
            assert!(
                !is_readonly_sql(sql, dialect),
                "expected rejection on {dialect:?} for: {sql}"
            );
        }
        assert!(is_readonly_sql(
            "SELECT 'a; DROP TABLE x' AS literal_ok, 'INTO OUTFILE' AS lit2;",
            SqlDialect::Mysql
        ));
    }

    #[test]
    fn extracts_identifiers_from_formula_and_query() {
        let expr_refs = extract_referenced_identifiers(
            "SUM(orders.amount) - SUM(discount_amt)",
            SqlDialect::Generic,
        )
        .expect("parse formula");
        assert!(expr_refs.contains(&(Some("orders".to_string()), "amount".to_string())));
        assert!(expr_refs.contains(&(None, "discount_amt".to_string())));

        let query_refs = extract_referenced_identifiers(
            "SELECT o.pay_amt FROM orders o WHERE o.status = 'paid'",
            SqlDialect::PostgreSql,
        )
        .expect("parse query");
        assert!(query_refs.contains(&(Some("o".to_string()), "pay_amt".to_string())));
        assert!(query_refs.contains(&(Some("o".to_string()), "status".to_string())));
    }

    #[test]
    fn validates_mssql_and_starrocks_readonly_and_rejects_mutations() {
        let mssql_ok = [
            "SELECT TOP 100 [id], [status] FROM [dbo].[orders]",
            "WITH cte AS (SELECT [id] FROM [dbo].[orders]) SELECT * FROM cte",
            "SELECT 1 AS ok",
        ];
        for sql in mssql_ok {
            assert!(
                is_readonly_sql(sql, SqlDialect::Mssql),
                "expected mssql accept: {sql}"
            );
        }

        let mssql_bad = [
            "EXEC sp_who2",
            "EXECUTE dbo.proc_run",
            "INSERT INTO [dbo].[orders] VALUES (1)",
            "UPDATE [dbo].[orders] SET [status] = 'x'",
            "DELETE FROM [dbo].[orders]",
            "DROP TABLE [dbo].[orders]",
            "ALTER TABLE [dbo].[orders] ADD [x] INT",
            "TRUNCATE TABLE [dbo].[orders]",
            "SELECT * INTO #tmp FROM [dbo].[orders]",
            "SELECT master.dbo.xp_cmdshell('whoami')",
            "SELECT 1; DROP TABLE [dbo].[orders]",
        ];
        for sql in mssql_bad {
            assert!(
                !is_readonly_sql(sql, SqlDialect::Mssql),
                "expected mssql reject: {sql}"
            );
        }

        assert!(is_readonly_sql(
            "SELECT `id`, `status` FROM `sales`.`orders` LIMIT 100",
            SqlDialect::StarRocks
        ));
        assert!(!is_readonly_sql(
            "DROP TABLE `sales`.`orders`",
            SqlDialect::StarRocks
        ));
        assert!(!is_readonly_sql(
            "INSERT INTO `sales`.`orders` VALUES (1)",
            SqlDialect::StarRocks
        ));
        assert!(!is_readonly_sql(
            "SELECT * INTO OUTFILE '/tmp/x' FROM `sales`.`orders`",
            SqlDialect::StarRocks
        ));
    }
}

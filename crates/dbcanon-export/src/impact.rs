use dbcanon_types::ExportLang;

use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, BTreeSet};

use dbcanon_sql::dialect::SqlDialect;
use dbcanon_sql::extract::{extract_document, TableReference};
use dbcanon_sql::locate::{document_uses, statement_spans, IdentifierUse};
use dbcanon_types::{Catalog, DbCanonError, Routine, SourceKind, SqlDocument};

pub const CONSUMER_VIEW: &str = "view";
pub const CONSUMER_ROUTINE: &str = "routine";
pub const CONSUMER_SQL_FILE: &str = "sql_file";

pub const FAILURE_VIEW_DEFINITION_MISSING: &str = "view_definition_missing";
pub const FAILURE_ROUTINE_DEFINITION_MISSING: &str = "routine_definition_missing";
pub const FAILURE_PARSE: &str = "parse_failure";

const TABLE_POSITION_WORDS: [&str; 2] = ["from", "join"];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DownstreamReference {
    pub consumer: String,
    pub kind: String,
    pub file: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnDownstream {
    pub column: String,
    pub uses: Vec<DownstreamReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableDownstream {
    pub table: String,
    pub uses: Vec<DownstreamReference>,
    pub columns: Vec<ColumnDownstream>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownstreamFailure {
    pub source: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DownstreamReport {
    pub tables: Vec<TableDownstream>,
    pub failures: Vec<DownstreamFailure>,
    pub partial_statements: usize,
}

struct KnownCatalog {
    tables: BTreeMap<String, String>,
    columns: BTreeMap<String, BTreeMap<String, String>>,
}

struct ConsumerScan {
    tables: Vec<(String, usize)>,
    columns: Vec<(String, String, usize)>,
    partial_statements: usize,
}

pub fn analyze_downstream(
    catalog: &Catalog,
    routines: &[Routine],
    dialect: &str,
    documents: &[SqlDocument],
) -> Result<DownstreamReport, DbCanonError> {
    let dialect = SqlDialect::from_name(dialect).map_err(DbCanonError::InvalidInput)?;
    let known = KnownCatalog::build(catalog);
    let mut report = DownstreamReport::default();
    let mut table_uses: BTreeMap<String, BTreeSet<DownstreamReference>> = BTreeMap::new();
    let mut column_uses: BTreeMap<(String, String), BTreeSet<DownstreamReference>> =
        BTreeMap::new();
    let mut consumers: Vec<(String, String, Option<String>, String)> = Vec::new();
    for routine in routines {
        let Some(sql) = routine.sql.as_deref() else {
            report.failures.push(DownstreamFailure {
                source: routine.name.clone(),
                kind: if routine.kind.eq_ignore_ascii_case("view") {
                    FAILURE_VIEW_DEFINITION_MISSING.to_string()
                } else {
                    FAILURE_ROUTINE_DEFINITION_MISSING.to_string()
                },
                reason: "definition unavailable".to_string(),
            });
            continue;
        };
        let kind = if routine.kind.eq_ignore_ascii_case("view") {
            CONSUMER_VIEW
        } else {
            CONSUMER_ROUTINE
        };
        consumers.push((
            routine.name.clone(),
            kind.to_string(),
            None,
            sql.to_string(),
        ));
    }
    for document in documents {
        let kind = if document.source_kind == SourceKind::SqlFile {
            CONSUMER_SQL_FILE
        } else {
            CONSUMER_ROUTINE
        };
        consumers.push((
            document.source_name.clone(),
            kind.to_string(),
            document.relative_path.clone(),
            document.text.clone(),
        ));
    }
    for (consumer, kind, file, sql) in consumers {
        let reference = |line: usize| DownstreamReference {
            consumer: consumer.clone(),
            kind: kind.clone(),
            file: file.clone(),
            line,
        };
        match scan_text(&sql, dialect, &known) {
            Ok(scan) => {
                report.partial_statements += scan.partial_statements;
                for (table, line) in scan.tables {
                    table_uses.entry(table).or_default().insert(reference(line));
                }
                for (table, column, line) in scan.columns {
                    column_uses
                        .entry((table, column))
                        .or_default()
                        .insert(reference(line));
                }
            }
            Err(reason) => report.failures.push(DownstreamFailure {
                source: consumer.clone(),
                kind: FAILURE_PARSE.to_string(),
                reason,
            }),
        }
    }
    let mut tables: BTreeMap<String, TableDownstream> = BTreeMap::new();
    for (table, uses) in table_uses {
        tables.insert(
            table.clone(),
            TableDownstream {
                table,
                uses: uses.into_iter().collect(),
                columns: Vec::new(),
            },
        );
    }
    for ((table, column), uses) in column_uses {
        if let Some(entry) = tables.get_mut(&table) {
            entry.columns.push(ColumnDownstream {
                column,
                uses: uses.into_iter().collect(),
            });
        }
    }
    report.tables = tables.into_values().collect();
    Ok(report)
}

pub fn table_downstream<'a>(
    report: &'a DownstreamReport,
    table: &str,
) -> Option<&'a TableDownstream> {
    report
        .tables
        .iter()
        .find(|entry| entry.table.eq_ignore_ascii_case(table))
}

impl KnownCatalog {
    fn build(catalog: &Catalog) -> Self {
        let mut tables = BTreeMap::new();
        let mut columns: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for table in &catalog.tables {
            tables
                .entry(table.name.to_ascii_lowercase())
                .or_insert_with(|| table.name.clone());
            let entry = columns.entry(table.name.to_ascii_lowercase()).or_default();
            for column in &table.columns {
                entry
                    .entry(column.name.to_ascii_lowercase())
                    .or_insert_with(|| column.name.clone());
            }
        }
        Self { tables, columns }
    }
}

fn scan_text(sql: &str, dialect: SqlDialect, known: &KnownCatalog) -> Result<ConsumerScan, String> {
    let mut scan = ConsumerScan {
        tables: Vec::new(),
        columns: Vec::new(),
        partial_statements: 0,
    };
    let document = SqlDocument {
        source_kind: SourceKind::SqlFile,
        source_name: String::new(),
        relative_path: None,
        dialect: dialect.as_str().to_string(),
        text: sql.to_string(),
    };
    let grouped = document_uses(&document).map_err(|error| error.to_string())?;
    for (span, statement_uses) in statement_spans(sql).iter().zip(grouped.iter()) {
        let statement = sql[span.start..span.end].trim();
        if statement.is_empty() {
            continue;
        }
        let statement_document = SqlDocument {
            text: statement.to_string(),
            ..document.clone()
        };
        let extraction = match extract_document(&statement_document) {
            Ok(extraction) => extraction,
            Err(error) => {
                let statement = &sql[span.start..span.end];
                let leading = statement.len() - statement.trim_start().len();
                return Err(format!(
                    "line {}: {error}",
                    1 + sql[..span.start + leading].matches('\n').count()
                ));
            }
        };
        let partial = !extraction.uncovered.is_empty();
        if partial {
            scan.partial_statements += extraction.uncovered.len();
        }
        let aliases = if partial {
            BTreeMap::new()
        } else {
            alias_scope(&extraction.tables)
        };
        collect_statement(
            statement_uses,
            &aliases,
            known,
            &mut scan.tables,
            &mut scan.columns,
            !partial,
        );
    }
    Ok(scan)
}

fn alias_scope(tables: &[TableReference]) -> BTreeMap<String, String> {
    let mut scope = BTreeMap::new();
    for table in tables {
        let last = table
            .name
            .rsplit('.')
            .next()
            .unwrap_or(&table.name)
            .to_ascii_lowercase();
        if let Some(alias) = &table.alias {
            scope.insert(alias.to_ascii_lowercase(), last.clone());
        }
        scope.insert(last.clone(), last);
    }
    scope
}

fn collect_statement(
    uses: &[IdentifierUse],
    aliases: &BTreeMap<String, String>,
    known: &KnownCatalog,
    tables: &mut Vec<(String, usize)>,
    columns: &mut Vec<(String, String, usize)>,
    attribute_columns: bool,
) {
    for identifier in uses {
        let chain: Vec<String> = identifier
            .chain
            .iter()
            .map(|part| part.to_ascii_lowercase())
            .collect();
        let Some(last) = chain.last() else {
            continue;
        };
        if identifier.trailing_period {
            continue;
        }
        let qualified = chain.len() > 1;
        let shadowed =
            qualified && aliases.contains_key(&chain[0]) && !known.tables.contains_key(&chain[0]);
        let in_table_position = if qualified {
            !shadowed
        } else {
            identifier
                .previous_word
                .as_deref()
                .is_some_and(|word| TABLE_POSITION_WORDS.contains(&word))
        };
        if in_table_position {
            if let Some(name) = known.tables.get(last) {
                tables.push((name.clone(), identifier.line));
            }
        }
        if !attribute_columns || chain.len() < 2 {
            continue;
        }
        let Some(position) = (0..chain.len() - 1)
            .rev()
            .find(|index| aliases.contains_key(&chain[*index]))
        else {
            continue;
        };
        if position + 2 != chain.len() {
            continue;
        }
        let table = aliases.get(&chain[position]).unwrap_or(&chain[position]);
        if let Some(column) = known
            .columns
            .get(table)
            .and_then(|entry| entry.get(&chain[chain.len() - 1]))
        {
            columns.push((table.clone(), column.clone(), identifier.line));
        }
    }
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

pub fn consumer_label(kind: &str, lang: ExportLang) -> &'static str {
    match (lang, kind) {
        (ExportLang::Zh, CONSUMER_VIEW) => "视图",
        (ExportLang::En, CONSUMER_VIEW) => "view",
        (ExportLang::Zh, CONSUMER_SQL_FILE) => "SQL 文件",
        (ExportLang::En, CONSUMER_SQL_FILE) => "SQL file",
        (ExportLang::Zh, _) => "例程",
        (ExportLang::En, _) => "routine",
    }
}

pub fn describe_use(reference: &DownstreamReference, lang: ExportLang) -> String {
    let file = reference
        .file
        .as_deref()
        .map(|file| format!("{file}，"))
        .unwrap_or_default();
    match lang {
        ExportLang::Zh => format!(
            "{} {}（{}第 {} 行）",
            consumer_label(&reference.kind, lang),
            reference.consumer,
            file,
            reference.line
        ),
        ExportLang::En => format!(
            "{} {} ({}line {})",
            consumer_label(&reference.kind, lang),
            reference.consumer,
            file,
            reference.line
        ),
    }
}

pub fn render_downstream_markdown(report: &DownstreamReport, lang: ExportLang) -> String {
    let zh = lang == ExportLang::Zh;
    let mut out = String::new();
    out.push_str(if zh {
        "# 下游引用清单\n\n每张表、每个字段被哪些视图或 SQL 文件引用，行号指向对应的视图定义或文件。\n\n"
    } else {
        "# Downstream References\n\nWhich views or SQL files reference each table and column. Line numbers point into the view definition or file.\n\n"
    });
    let table_uses: usize = report.tables.iter().map(|entry| entry.uses.len()).sum();
    let column_uses: usize = report.tables.iter().map(|entry| entry.columns.len()).sum();
    out.push_str(&if zh {
        format!("共 {table_uses} 处表级引用，{column_uses} 个字段有带前缀的列引用。\n\n")
    } else {
        format!("{table_uses} table-level references; {column_uses} columns are referenced with a prefix.\n\n")
    });
    let (table, consumer, kind, file, line) = if zh {
        ("表", "引用方", "类型", "文件", "行")
    } else {
        ("Table", "Consumer", "Kind", "File", "Line")
    };
    out.push_str(&format!(
        "## {}\n\n| {table} | {consumer} | {kind} | {file} | {line} |\n|---|---|---|---|---|\n",
        if zh {
            "表级引用"
        } else {
            "Table references"
        }
    ));
    for entry in &report.tables {
        for reference in &entry.uses {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                cell(&entry.table),
                cell(&reference.consumer),
                consumer_label(&reference.kind, lang),
                cell(reference.file.as_deref().unwrap_or("—")),
                reference.line
            ));
        }
    }
    out.push_str(if zh {
        "\n## 字段级引用\n\n"
    } else {
        "\n## Column references\n\n"
    });
    let subject = if zh { "表.字段" } else { "Table.column" };
    out.push_str(&format!(
        "| {subject} | {consumer} | {kind} | {file} | {line} |\n|---|---|---|---|---|\n"
    ));
    for entry in &report.tables {
        for column in &entry.columns {
            for reference in &column.uses {
                out.push_str(&format!(
                    "| {}.{} | {} | {} | {} | {} |\n",
                    cell(&entry.table),
                    cell(&column.column),
                    cell(&reference.consumer),
                    consumer_label(&reference.kind, lang),
                    cell(reference.file.as_deref().unwrap_or("—")),
                    reference.line
                ));
            }
        }
    }
    if !report.failures.is_empty() {
        out.push_str(if zh {
            "\n## 未能计入的来源\n\n| 来源 | 原因 |\n|---|---|\n"
        } else {
            "\n## Sources not counted\n\n| Source | Reason |\n|---|---|\n"
        });
        for failure in &report.failures {
            out.push_str(&format!(
                "| {} | {} |\n",
                cell(&failure.source),
                cell(&failure.reason)
            ));
        }
    }
    out.push_str(if zh {
        "\n## 边界\n\n"
    } else {
        "\n## Boundaries\n\n"
    });
    let notes: Vec<String> = if zh {
        vec![
            "只统计解析成功的查询；视图定义缺失或解析失败的来源单列在上方，未计入。".to_string(),
            format!(
                "有 {} 条非查询语句（如 INSERT … SELECT）只按 FROM 和 JOIN 定位了表，未归到字段。",
                report.partial_statements
            ),
            "只有带表名或别名前缀的列才归到具体字段；不带前缀的列和 SELECT * 只计入表级引用。"
                .to_string(),
            "表按名称匹配，未区分库名；存在同名表时会被视为同一张。".to_string(),
        ]
    } else {
        vec![
            "Only parsed queries are counted; sources with a missing view definition or a parse failure are listed above and excluded.".to_string(),
            format!(
                "{} non-query statements (such as INSERT … SELECT) only located tables through FROM and JOIN; no column was attributed.",
                report.partial_statements
            ),
            "A column is attributed only when written with a table name or alias prefix; unqualified columns and SELECT * count at table level.".to_string(),
            "Tables are matched by name without a database qualifier; same-named tables are treated as one.".to_string(),
        ]
    };
    for note in notes {
        out.push_str(&format!("- {note}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn column(name: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: "varchar".to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn table(name: &str, kind: &str, columns: &[&str]) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: None,
            columns: columns.iter().map(|name| column(name)).collect(),
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table("orders", "table", &["order_id", "shop_id", "amount"]),
                table("dim_shop", "table", &["shop_id", "shop_name"]),
                table("v_sales", "view", &["shop_name", "amount"]),
                table("sales_copy", "table", &["order_id"]),
                table("dim_orders", "table", &["region"]),
            ],
        }
    }

    fn view(name: &str, sql: &str) -> Routine {
        Routine {
            name: name.to_string(),
            kind: "view".to_string(),
            sql: Some(sql.to_string()),
            unavailable_reason: None,
        }
    }

    fn document(name: &str, sql: &str) -> SqlDocument {
        SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name: name.to_string(),
            relative_path: Some(format!("etl/{name}.sql")),
            dialect: "mysql".to_string(),
            text: sql.to_string(),
        }
    }

    #[test]
    fn views_and_files_report_table_and_qualified_column_uses_with_lines() {
        let report = analyze_downstream(
            &catalog(),
            &[
                view(
                    "v_shop_sales",
                    "SELECT s.shop_name, sum(o.amount)\nFROM orders o\nJOIN dim_shop s ON s.shop_id = o.shop_id",
                ),
                view("v_orders", "SELECT order_id FROM sales_copy"),
            ],
            "mysql",
            &[document(
                "load",
                "INSERT INTO sales_copy\nSELECT o.order_id FROM orders o;\nSELECT 1 FROM dim_shop d WHERE d.shop_name = 'x';",
            )],
        )
        .unwrap();
        let orders = table_downstream(&report, "orders").unwrap();
        assert_eq!(orders.uses.len(), 2);
        assert_eq!(orders.uses[0].consumer, "load");
        assert_eq!(orders.uses[0].kind, CONSUMER_SQL_FILE);
        assert_eq!(orders.uses[0].file.as_deref(), Some("etl/load.sql"));
        assert_eq!(orders.uses[0].line, 2);
        assert_eq!(orders.uses[1].consumer, "v_shop_sales");
        assert_eq!(orders.uses[1].line, 2);
        let amount = orders
            .columns
            .iter()
            .find(|entry| entry.column == "amount")
            .unwrap();
        assert_eq!(amount.uses[0].line, 1);
        assert_eq!(amount.uses[0].consumer, "v_shop_sales");
        assert_eq!(
            orders
                .columns
                .iter()
                .find(|entry| entry.column == "shop_id")
                .unwrap()
                .uses[0]
                .line,
            3
        );
        assert!(
            orders.columns.iter().all(|entry| entry
                .uses
                .iter()
                .all(|reference| reference.consumer == "v_shop_sales")),
            "columns of a write statement are not attributed"
        );
        assert!(
            orders
                .columns
                .iter()
                .all(|entry| entry.column != "order_id"),
            "unqualified columns are not attributed"
        );
        let copy = table_downstream(&report, "sales_copy").unwrap();
        assert_eq!(copy.uses.len(), 1);
        assert_eq!(copy.uses[0].consumer, "v_orders");
        assert_eq!(report.partial_statements, 1);
        assert!(table_downstream(&report, "v_sales").is_none());
        assert!(table_downstream(&report, "dim_orders").is_none());
    }

    #[test]
    fn aliases_and_cte_names_do_not_become_tables_or_columns() {
        let report = analyze_downstream(
            &catalog(),
            &[view(
                "v_sales",
                "WITH amount AS (SELECT 1 AS shop_id)\nSELECT amount.shop_id, o.order_id FROM orders o",
            )],
            "mysql",
            &[],
        )
        .unwrap();
        let orders = table_downstream(&report, "orders").unwrap();
        assert_eq!(orders.uses[0].line, 2);
        assert_eq!(orders.columns.len(), 1);
        assert_eq!(orders.columns[0].column, "order_id");
        assert!(table_downstream(&report, "dim_shop").is_none());
    }

    #[test]
    fn qualified_three_part_names_match_catalog_tables() {
        let report = analyze_downstream(
            &catalog(),
            &[view(
                "v_sales",
                "SELECT internal.dw.orders.amount\nFROM `internal`.`dw`.`orders`",
            )],
            "doris",
            &[],
        )
        .unwrap();
        let orders = table_downstream(&report, "orders");
        assert!(orders.is_some());
        let orders = orders.unwrap();
        assert_eq!(orders.uses[0].line, 2);
        assert_eq!(orders.columns[0].column, "amount");
        assert_eq!(orders.columns[0].uses[0].line, 1);
    }

    #[test]
    fn missing_view_definitions_and_unparseable_statements_are_reported() {
        let report = analyze_downstream(
            &catalog(),
            &[
                Routine {
                    name: "v_none".to_string(),
                    kind: "view".to_string(),
                    sql: None,
                    unavailable_reason: Some("denied".to_string()),
                },
                view("v_broken", "SELECT 1;\nSELECT FROM WHERE"),
            ],
            "mysql",
            &[],
        )
        .unwrap();
        assert!(report
            .failures
            .iter()
            .any(|failure| failure.kind == FAILURE_VIEW_DEFINITION_MISSING));
        assert!(report
            .failures
            .iter()
            .any(|failure| failure.source == "v_broken" && failure.reason.starts_with("line 2")));
        assert!(table_downstream(&report, "orders").is_none());
    }

    #[test]
    fn unknown_dialect_is_rejected() {
        assert!(analyze_downstream(&catalog(), &[], "nope", &[]).is_err());
    }

    #[test]
    fn repeated_references_are_merged_per_consumer() {
        let report = analyze_downstream(
            &catalog(),
            &[view(
                "v_sales",
                "SELECT o.amount FROM orders o JOIN orders o2 ON o2.order_id = o.order_id",
            )],
            "mysql",
            &[],
        )
        .unwrap();
        let orders = table_downstream(&report, "orders").unwrap();
        assert_eq!(orders.uses.len(), 1);
    }

    #[test]
    fn blank_lines_between_statements_do_not_shift_line_numbers() {
        let report = analyze_downstream(
            &catalog(),
            &[],
            "mysql",
            &[document(
                "load",
                "SELECT 1;\n\n\nSELECT o.amount\nFROM orders o",
            )],
        )
        .unwrap();
        let orders = table_downstream(&report, "orders").unwrap();
        assert_eq!(orders.uses[0].line, 5);
        assert_eq!(orders.columns[0].uses[0].line, 4);
    }
}

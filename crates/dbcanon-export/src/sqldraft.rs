pub const SQL_DRAFT_BANNER: &str = "未执行 · 需人工审核";
pub const SQL_DRAFT_DIR: &str = "05-口径确认/SQL草稿";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedDraftItem {
    pub table: String,
    pub column: String,
    pub data_type: Option<String>,
    pub meaning: String,
    pub definition: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlDraft {
    pub dialect: String,
    pub file_name: String,
    pub content: String,
    pub executed: bool,
    pub requires_review: bool,
}

pub const AI_PROMPT_FILE: &str = "AI生成SQL提示词.md";

fn sql_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn qualified_postgres(table: &str) -> String {
    table
        .split('.')
        .map(|part| format!("\"{}\"", part.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(".")
}

fn qualified_mysql(table: &str) -> String {
    table
        .split('.')
        .map(|part| format!("`{}`", part.replace('`', "``")))
        .collect::<Vec<_>>()
        .join(".")
}

fn draft_header(dialect: &str, generated_at: &str) -> String {
    let mut out = String::new();
    out.push_str("-- =====================================================================\n");
    out.push_str(&format!("-- {SQL_DRAFT_BANNER}\n"));
    out.push_str("-- dbcanon 依据「已确认口径」生成的注释 SQL 草稿。\n");
    out.push_str("-- 请人工审核后在目标库手动执行。本应用永不执行本文件、不连库写入。\n");
    out.push_str(&format!("-- 目标方言：{dialect}\n"));
    out.push_str(&format!("-- 生成时间：{generated_at}\n"));
    out.push_str("-- =====================================================================\n\n");
    out
}

pub fn render_confirmed_sql_draft(
    dialect: &str,
    generated_at: &str,
    items: &[ConfirmedDraftItem],
) -> String {
    let mut out = draft_header(dialect, generated_at);
    let normalized = dialect.to_ascii_lowercase();
    for item in items {
        out.push_str(&format!(
            "-- {}.{}：{}\n",
            item.table, item.column, item.meaning
        ));
        if let Some(definition) = item.definition.as_deref() {
            if !definition.trim().is_empty() {
                out.push_str(&format!("-- 口径：{}\n", definition.trim()));
            }
        }
        let meaning = sql_quote(item.meaning.trim());
        if normalized.contains("postgres") || normalized.contains("pg") {
            let column_literal = format!("\"{}\"", item.column.replace('"', "\"\""));
            out.push_str(&format!(
                "COMMENT ON COLUMN {}.{} IS '{}';\n",
                qualified_postgres(&item.table),
                column_literal,
                meaning
            ));
        } else if normalized.contains("mysql") || normalized.contains("doris") {
            match item.data_type.as_deref() {
                Some(data_type) if !data_type.trim().is_empty() => {
                    out.push_str(&format!(
                        "ALTER TABLE {} MODIFY COLUMN `{}` {} COMMENT '{}';\n",
                        qualified_mysql(&item.table),
                        item.column.replace('`', "``"),
                        data_type.trim(),
                        meaning
                    ));
                }
                _ => {
                    out.push_str(&format!(
                        "-- TODO 需要补列类型后再执行：ALTER TABLE {} MODIFY COLUMN `{}` <类型> COMMENT '{}';\n",
                        qualified_mysql(&item.table),
                        item.column.replace('`', "``"),
                        meaning
                    ));
                }
            }
        } else {
            out.push_str(&format!(
                "-- [手工处理] 该方言可能不支持列注释，请人工处理：{}.{} = {}\n",
                item.table, item.column, meaning
            ));
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "-- 结束：本文件为草稿（{SQL_DRAFT_BANNER}），应用不会执行。\n"
    ));
    out
}

pub fn render_ai_prompt(contract_path: &str, dialect: &str, out_hint: &str) -> String {
    let mut out = String::new();
    out.push_str("# 让 AI 生成口径注释 SQL（草稿）\n\n");
    out.push_str(
        "把下面整段复制给任意外部 AI（Alma / Claude 等）即可，不需要在本应用里配模型。\n\n",
    );
    out.push_str("---- 提示词开始 ----\n");
    out.push_str(&format!(
        "你是数据治理助手。下面这个 Markdown 文件是「已确认口径」清单，字段列格式为 表名.字段名：\n\n文件路径：{contract_path}\n\n"
    ));
    out.push_str(&format!(
        "请读取该文件，为每个字段生成 {dialect} 方言的列注释 SQL（COMMENT 或 ALTER 语句）。要求：\n"
    ));
    out.push_str("1. 只生成 SQL 草稿，绝对不要执行；\n");
    out.push_str(&format!("2. 文件顶部必须标注「{SQL_DRAFT_BANNER}」；\n"));
    out.push_str("3. 每行一条语句，表名/字段名按目标库规范加引号，字符串做转义；\n");
    out.push_str(&format!("4. 输出保存到：{out_hint}；\n"));
    out.push_str("5. 不要修改原始 Markdown 文件；\n");
    out.push_str("6. 若某字段缺少列类型等必要信息，用注释标出 TODO，不要凭空假设。\n");
    out.push_str("---- 提示词结束 ----\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<ConfirmedDraftItem> {
        vec![ConfirmedDraftItem {
            table: "orders".to_string(),
            column: "amount".to_string(),
            data_type: Some("DECIMAL(18,2)".to_string()),
            meaning: "订单'金额".to_string(),
            definition: Some("含税".to_string()),
        }]
    }

    #[test]
    fn draft_is_clearly_marked_not_executed() {
        let draft = render_confirmed_sql_draft("mysql", "2026-12-10T03:00:00Z", &items());
        assert!(draft.contains(SQL_DRAFT_BANNER));
        assert!(draft.contains("永不执行"));
        assert!(draft.contains("DECIMAL(18,2)"));
        assert!(draft.contains("订单''金额"), "single quote must be escaped");
    }

    #[test]
    fn postgres_draft_uses_comment_on() {
        let draft = render_confirmed_sql_draft("postgres", "t", &items());
        assert!(draft.contains("COMMENT ON COLUMN \"orders\".\"amount\""));
    }

    #[test]
    fn draft_struct_flags_review_state() {
        let draft = SqlDraft {
            dialect: "mysql".to_string(),
            file_name: "confirmed.sql".to_string(),
            content: render_confirmed_sql_draft("mysql", "t", &items()),
            executed: false,
            requires_review: true,
        };
        assert!(!draft.executed);
        assert!(draft.requires_review);
    }

    #[test]
    fn ai_prompt_carries_path_and_requirements() {
        let prompt = render_ai_prompt(
            "报告/05-口径确认/05-1-已确认口径.md",
            "doris",
            "报告/05-口径确认/SQL草稿/confirmed.sql",
        );
        assert!(prompt.contains("报告/05-口径确认/05-1-已确认口径.md"));
        assert!(prompt.contains(SQL_DRAFT_BANNER));
        assert!(prompt.contains("绝对不要执行"));
    }
}

//! Mermaid ER, DBML, and offline standards handbook (Markdown/HTML) exporters.

use dbcanon_types::standards::{
    RelationStatus, RelationsDocument, StandardLintReport, StandardsBundle,
};
use dbcanon_types::{Catalog, TableMeta};

fn table_matches_filters(
    table_name: &str,
    layer_filter: Option<&str>,
    domain_filter: Option<&str>,
) -> bool {
    let bare = table_name
        .trim()
        .to_ascii_lowercase()
        .rsplit('.')
        .next()
        .unwrap_or(table_name)
        .to_string();
    if let Some(layer) = layer_filter {
        let l = layer.trim().to_ascii_lowercase();
        if !l.is_empty() && !bare.starts_with(&format!("{l}_")) && !bare.starts_with(&l) {
            return false;
        }
    }
    if let Some(domain) = domain_filter {
        let d = domain.trim().to_ascii_lowercase();
        if !d.is_empty() && !bare.contains(&format!("_{d}_")) && !bare.starts_with(&format!("{d}_"))
        {
            return false;
        }
    }
    true
}

fn sanitize_mermaid_id(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn sanitize_mermaid_type(raw: &str) -> String {
    let trimmed = raw.trim().replace([' ', ','], "_");
    if trimmed.is_empty() {
        "UNKNOWN".to_string()
    } else {
        trimmed
    }
}

fn mermaid_cardinality(card: &str) -> &'static str {
    match card.trim().to_ascii_lowercase().as_str() {
        "1:1" => "||--||",
        "1:n" | "1:*" => "||--o{",
        "n:m" | "m:n" | "*:*" => "}o--o{",
        _ => "}o--||",
    }
}

/// Renders a Mermaid `erDiagram` for the filtered catalog and logical relations.
pub fn render_mermaid_er_diagram(
    catalog: &Catalog,
    relations: &RelationsDocument,
    layer_filter: Option<&str>,
    domain_filter: Option<&str>,
) -> String {
    let included: Vec<&TableMeta> = catalog
        .tables
        .iter()
        .filter(|t| table_matches_filters(&t.name, layer_filter, domain_filter))
        .collect();
    let included_names: std::collections::BTreeSet<String> = included
        .iter()
        .map(|t| t.name.to_ascii_lowercase())
        .collect();

    let mut lines = vec!["erDiagram".to_string()];
    for table in &included {
        let tid = sanitize_mermaid_id(&table.name);
        lines.push(format!("    {tid} {{"));
        for col in &table.columns {
            let marker = if col.primary_key {
                " PK"
            } else if col.unique {
                " UK"
            } else {
                ""
            };
            let comment = col
                .comment
                .as_deref()
                .map(|c| c.replace('"', "'").replace('\n', " "))
                .filter(|c| !c.trim().is_empty())
                .map(|c| format!(" \"{c}\""))
                .unwrap_or_default();
            lines.push(format!(
                "        {} {}{marker}{comment}",
                sanitize_mermaid_type(&col.data_type),
                sanitize_mermaid_id(&col.name)
            ));
        }
        lines.push("    }".to_string());
    }

    let mut emitted_edges = std::collections::BTreeSet::new();
    for fk in &catalog.foreign_keys.constraints {
        if included_names.contains(&fk.from_table.to_ascii_lowercase())
            && included_names.contains(&fk.to_table.to_ascii_lowercase())
        {
            let label = fk.from_columns.join(",");
            let edge = format!(
                "    {} }}o--|| {} : \"{}\"",
                sanitize_mermaid_id(&fk.from_table),
                sanitize_mermaid_id(&fk.to_table),
                label
            );
            if emitted_edges.insert(edge.clone()) {
                lines.push(edge);
            }
        }
    }
    for rel in &relations.relations {
        if rel.status != RelationStatus::Confirmed {
            continue;
        }
        if included_names.contains(&rel.from_table.to_ascii_lowercase())
            && included_names.contains(&rel.to_table.to_ascii_lowercase())
        {
            let arrow = mermaid_cardinality(&rel.cardinality);
            let edge = format!(
                "    {} {arrow} {} : \"{}\"",
                sanitize_mermaid_id(&rel.from_table),
                sanitize_mermaid_id(&rel.to_table),
                rel.from_column
            );
            if emitted_edges.insert(edge.clone()) {
                lines.push(edge);
            }
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

/// Renders a DBML schema definition for the filtered catalog and logical relations.
pub fn render_dbml(
    catalog: &Catalog,
    relations: &RelationsDocument,
    layer_filter: Option<&str>,
    domain_filter: Option<&str>,
) -> String {
    let included: Vec<&TableMeta> = catalog
        .tables
        .iter()
        .filter(|t| table_matches_filters(&t.name, layer_filter, domain_filter))
        .collect();
    let included_names: std::collections::BTreeSet<String> = included
        .iter()
        .map(|t| t.name.to_ascii_lowercase())
        .collect();

    let mut lines = Vec::new();
    for table in &included {
        lines.push(format!("Table {} {{", table.name));
        for col in &table.columns {
            let mut attrs = Vec::new();
            if col.primary_key {
                attrs.push("pk".to_string());
            }
            if col.unique && !col.primary_key {
                attrs.push("unique".to_string());
            }
            if !col.nullable && !col.primary_key {
                attrs.push("not null".to_string());
            }
            if let Some(comment) = col.comment.as_deref().filter(|c| !c.trim().is_empty()) {
                let escaped = comment.replace('\'', "\\'").replace('\n', " ");
                attrs.push(format!("note: '{escaped}'"));
            }
            let suffix = if attrs.is_empty() {
                String::new()
            } else {
                format!(" [{}]", attrs.join(", "))
            };
            lines.push(format!("  {} {}{suffix}", col.name, col.data_type));
        }
        if let Some(comment) = table.comment.as_deref().filter(|c| !c.trim().is_empty()) {
            let escaped = comment.replace('\'', "\\'").replace('\n', " ");
            lines.push(format!("  Note: '{escaped}'"));
        }
        lines.push("}".to_string());
        lines.push(String::new());
    }

    let mut emitted = std::collections::BTreeSet::new();
    for fk in &catalog.foreign_keys.constraints {
        if included_names.contains(&fk.from_table.to_ascii_lowercase())
            && included_names.contains(&fk.to_table.to_ascii_lowercase())
        {
            let width = fk.from_columns.len().min(fk.to_columns.len());
            for i in 0..width {
                let line = format!(
                    "Ref: {}.{} > {}.{}",
                    fk.from_table, fk.from_columns[i], fk.to_table, fk.to_columns[i]
                );
                if emitted.insert(line.clone()) {
                    lines.push(line);
                }
            }
        }
    }
    for rel in &relations.relations {
        if rel.status != RelationStatus::Confirmed {
            continue;
        }
        if included_names.contains(&rel.from_table.to_ascii_lowercase())
            && included_names.contains(&rel.to_table.to_ascii_lowercase())
        {
            let op = match rel.cardinality.trim() {
                "1:1" => "-",
                "1:n" | "1:*" => "<",
                _ => ">",
            };
            let line = format!(
                "Ref: {}.{} {op} {}.{}",
                rel.from_table, rel.from_column, rel.to_table, rel.to_column
            );
            if emitted.insert(line.clone()) {
                lines.push(line);
            }
        }
    }
    if !lines.last().is_some_and(String::is_empty) {
        lines.push(String::new());
    }
    lines.join("\n")
}

/// Renders an offline Markdown data standards handbook covering glossary, codesets, metrics, layers, and lint results.
pub fn render_standards_handbook_markdown(
    catalog: &Catalog,
    bundle: &StandardsBundle,
    lint_report: &StandardLintReport,
) -> String {
    let mut out = vec![
        "# 数据标准手册".to_string(),
        String::new(),
        format!(
            "- 表数量：{} | 词根合规率：{:.1}% | 码表匹配率：{:.1}% | 指标有效率：{:.1}% | 字段规范分：{:.1}%",
            catalog.tables.len(),
            lint_report.root_compliance_pct,
            lint_report.codeset_match_pct,
            lint_report.metric_valid_pct,
            lint_report.field_score_pct
        ),
        String::new(),
    ];

    out.push("## 1. 词根表".to_string());
    if bundle.glossary.roots.is_empty() {
        out.push("暂无词根定义。".to_string());
    } else {
        out.push("| 词根 | 中文名 | 英文名 | 禁用缩写 |".to_string());
        out.push("| --- | --- | --- | --- |".to_string());
        for r in &bundle.glossary.roots {
            out.push(format!(
                "| {} | {} | {} | {} |",
                r.root,
                r.cn_name,
                r.en_name,
                if r.forbidden_abbrs.is_empty() {
                    "-".to_string()
                } else {
                    r.forbidden_abbrs.join(", ")
                }
            ));
        }
    }
    out.push(String::new());

    out.push("## 2. 业务术语".to_string());
    if bundle.glossary.terms.is_empty() {
        out.push("暂无术语定义。".to_string());
    } else {
        out.push("| ID | 中文名 | 英文名 | 域 | 密级 | 状态 | 定义 |".to_string());
        out.push("| --- | --- | --- | --- | --- | --- | --- |".to_string());
        for t in &bundle.glossary.terms {
            out.push(format!(
                "| {} | {} | {} | {} | {} | {} | {} |",
                t.id,
                t.cn_name,
                t.en_name,
                t.domain.as_deref().unwrap_or("-"),
                t.security_level.map(|s| s.as_str()).unwrap_or("-"),
                t.status,
                t.definition.replace('|', "\\|")
            ));
        }
    }
    out.push(String::new());

    out.push("## 3. 码表字典".to_string());
    if bundle.codesets.codesets.is_empty() {
        out.push("暂无码表定义。".to_string());
    } else {
        for cs in &bundle.codesets.codesets {
            out.push(format!("### {} (`{}`)", cs.name, cs.id));
            if !cs.description.is_empty() {
                out.push(cs.description.clone());
            }
            out.push("| 编码 | 释义 | 状态 | 替代值 |".to_string());
            out.push("| --- | --- | --- | --- |".to_string());
            for v in &cs.values {
                out.push(format!(
                    "| {} | {} | {} | {} |",
                    v.code,
                    v.label,
                    if v.active { "active" } else { "deprecated" },
                    v.deprecated_to.as_deref().unwrap_or("-")
                ));
            }
            out.push(String::new());
        }
    }

    out.push("## 4. 指标目录".to_string());
    if bundle.metrics.metrics.is_empty() {
        out.push("暂无指标定义。".to_string());
    } else {
        out.push("| ID | 名称 | 类型 | 域 | 计算公式 | 基表 |".to_string());
        out.push("| --- | --- | --- | --- | --- | --- |".to_string());
        for m in &bundle.metrics.metrics {
            out.push(format!(
                "| {} | {} | {:?} | {} | `{}` | {} |",
                m.id,
                m.name,
                m.kind,
                m.domain.as_deref().unwrap_or("-"),
                m.formula_sql.replace('|', "\\|"),
                m.base_tables.join(", ")
            ));
        }
    }
    out.push(String::new());

    out.push("## 5. 数仓分层".to_string());
    if bundle.layers.layers.is_empty() {
        out.push("暂无分层定义。".to_string());
    } else {
        out.push("| 顺序 | 层级 | 名称 | 前缀 | 允许上游 | TTL(天) |".to_string());
        out.push("| --- | --- | --- | --- | --- | --- |".to_string());
        for l in &bundle.layers.layers {
            out.push(format!(
                "| {} | {} | {} | {} | {} | {} |",
                l.order,
                l.code,
                l.name,
                l.prefixes.join(", "),
                if l.allowed_upstream.is_empty() {
                    "-".to_string()
                } else {
                    l.allowed_upstream.join(", ")
                },
                l.ttl_days
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| "-".to_string())
            ));
        }
    }
    out.push(String::new());

    out.push("## 6. 校验发现".to_string());
    if lint_report.findings.is_empty() {
        out.push("无违规项。".to_string());
    } else {
        out.push("| 级别 | 规则 | 表 | 字段 | 说明 |".to_string());
        out.push("| --- | --- | --- | --- | --- |".to_string());
        for f in &lint_report.findings {
            out.push(format!(
                "| {} | {} | {} | {} | {} |",
                f.severity,
                f.rule_code,
                f.table,
                f.column,
                f.message.replace('|', "\\|")
            ));
        }
    }
    out.push(String::new());
    out.join("\n")
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders a standalone, zero-CDN dual-theme HTML data standards handbook.
pub fn render_standards_handbook_html(
    catalog: &Catalog,
    bundle: &StandardsBundle,
    lint_report: &StandardLintReport,
) -> String {
    let mut sections = String::new();
    sections.push_str(&format!(
        "<section class=\"kpis\">
<div class=\"card\"><div class=\"label\">数据表</div><div class=\"value\">{}</div></div>
<div class=\"card\"><div class=\"label\">词根合规率</div><div class=\"value\">{:.1}%</div></div>
<div class=\"card\"><div class=\"label\">码表匹配率</div><div class=\"value\">{:.1}%</div></div>
<div class=\"card\"><div class=\"label\">指标有效率</div><div class=\"value\">{:.1}%</div></div>
<div class=\"card\"><div class=\"label\">字段规范分</div><div class=\"value\">{:.1}%</div></div>
</section>",
        catalog.tables.len(),
        lint_report.root_compliance_pct,
        lint_report.codeset_match_pct,
        lint_report.metric_valid_pct,
        lint_report.field_score_pct
    ));

    sections.push_str("<section><h2>词根与术语</h2>");
    if bundle.glossary.terms.is_empty() && bundle.glossary.roots.is_empty() {
        sections.push_str("<p class=\"muted\">暂无术语或词根定义。</p>");
    } else {
        sections.push_str("<table><thead><tr><th>ID</th><th>中文名</th><th>英文名</th><th>域</th><th>密级</th><th>定义</th></tr></thead><tbody>");
        for t in &bundle.glossary.terms {
            sections.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape_html(&t.id),
                escape_html(&t.cn_name),
                escape_html(&t.en_name),
                escape_html(t.domain.as_deref().unwrap_or("-")),
                escape_html(t.security_level.map(|s| s.as_str()).unwrap_or("-")),
                escape_html(&t.definition)
            ));
        }
        sections.push_str("</tbody></table>");
    }
    sections.push_str("</section>");

    sections.push_str("<section><h2>码表字典</h2>");
    if bundle.codesets.codesets.is_empty() {
        sections.push_str("<p class=\"muted\">暂无码表定义。</p>");
    } else {
        for cs in &bundle.codesets.codesets {
            sections.push_str(&format!(
                "<h3>{} <code>{}</code></h3><table><thead><tr><th>编码</th><th>释义</th><th>状态</th></tr></thead><tbody>",
                escape_html(&cs.name),
                escape_html(&cs.id)
            ));
            for v in &cs.values {
                sections.push_str(&format!(
                    "<tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
                    escape_html(&v.code),
                    escape_html(&v.label),
                    if v.active { "active" } else { "deprecated" }
                ));
            }
            sections.push_str("</tbody></table>");
        }
    }
    sections.push_str("</section>");

    sections.push_str("<section><h2>指标目录</h2>");
    if bundle.metrics.metrics.is_empty() {
        sections.push_str("<p class=\"muted\">暂无指标定义。</p>");
    } else {
        sections.push_str("<table><thead><tr><th>ID</th><th>名称</th><th>公式</th><th>基表</th></tr></thead><tbody>");
        for m in &bundle.metrics.metrics {
            sections.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td><td><code>{}</code></td><td>{}</td></tr>",
                escape_html(&m.id),
                escape_html(&m.name),
                escape_html(&m.formula_sql),
                escape_html(&m.base_tables.join(", "))
            ));
        }
        sections.push_str("</tbody></table>");
    }
    sections.push_str("</section>");

    sections.push_str("<section><h2>校验发现</h2>");
    if lint_report.findings.is_empty() {
        sections.push_str("<p class=\"muted\">无违规项。</p>");
    } else {
        sections.push_str("<table><thead><tr><th>级别</th><th>规则</th><th>表</th><th>字段</th><th>说明</th></tr></thead><tbody>");
        for f in &lint_report.findings {
            sections.push_str(&format!(
                "<tr><td class=\"sev-{}\">{}</td><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape_html(&f.severity),
                escape_html(&f.severity),
                escape_html(&f.rule_code),
                escape_html(&f.table),
                escape_html(&f.column),
                escape_html(&f.message)
            ));
        }
        sections.push_str("</tbody></table>");
    }
    sections.push_str("</section>");

    format!(
        "<!doctype html>
<html lang=\"zh-CN\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">
<title>数据标准手册</title>
<style>
:root{{--bg:#ffffff;--fg:#18181b;--muted:#71717a;--card:#f4f4f5;--border:#e4e4e7;--accent:#2563eb;--err:#dc2626;--warn:#d97706}}
@media(prefers-color-scheme:dark){{:root{{--bg:#09090b;--fg:#f4f4f5;--muted:#a1a1aa;--card:#18181b;--border:#27272a;--accent:#60a5fa;--err:#f87171;--warn:#fbbf24}}}}
*{{box-sizing:border-box}}
body{{margin:0;padding:32px;background:var(--bg);color:var(--fg);font-family:system-ui,-apple-system,sans-serif;line-height:1.5}}
main{{max-width:1120px;margin:0 auto}}
h1{{margin:0 0 20px;font-size:28px}}
h2{{margin:28px 0 12px;font-size:20px;border-bottom:1px solid var(--border);padding-bottom:6px}}
h3{{margin:18px 0 8px;font-size:15px}}
.kpis{{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px}}
.card{{background:var(--card);border:1px solid var(--border);border-radius:10px;padding:14px}}
.label{{color:var(--muted);font-size:12px}}
.value{{font-size:24px;font-weight:700;margin-top:4px;color:var(--accent)}}
table{{width:100%;border-collapse:collapse;font-size:13px;margin-top:8px}}
th,td{{text-align:left;padding:8px 10px;border-bottom:1px solid var(--border);vertical-align:top}}
th{{background:var(--card);font-weight:600}}
code{{font-family:ui-monospace,SFMono-Regular,monospace;font-size:12px}}
.muted{{color:var(--muted)}}
.sev-error{{color:var(--err);font-weight:600}}
.sev-warning{{color:var(--warn);font-weight:600}}
</style>
</head>
<body>
<main>
<h1>数据标准手册</h1>
{sections}
</main>
</body>
</html>
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::standards::{GlossaryTerm, LogicalRelation};
    use dbcanon_types::{ColumnMeta, ForeignKeys};

    fn sample_catalog() -> Catalog {
        Catalog {
            tables: vec![
                TableMeta {
                    name: "dim_usr_account".to_string(),
                    kind: "table".to_string(),
                    comment: Some("用户维度表".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("用户ID".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "name".to_string(),
                            data_type: "varchar(64)".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
                TableMeta {
                    name: "dwd_trd_order_di".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单明细表".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("订单ID".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("下单用户ID".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
            ],
            foreign_keys: ForeignKeys::default(),
        }
    }

    #[test]
    fn renders_mermaid_dbml_and_handbook_outputs() {
        let catalog = sample_catalog();
        let mut bundle = StandardsBundle::default();
        bundle.relations.relations.push(LogicalRelation {
            from_table: "dwd_trd_order_di".to_string(),
            from_column: "user_id".to_string(),
            to_table: "dim_usr_account".to_string(),
            to_column: "user_id".to_string(),
            cardinality: "n:1".to_string(),
            status: RelationStatus::Confirmed,
            note: None,
        });
        bundle.glossary.terms.push(GlossaryTerm {
            id: "user".to_string(),
            cn_name: "用户".to_string(),
            en_name: "user".to_string(),
            abbr: "usr".to_string(),
            roots: vec!["user".to_string()],
            definition: "系统用户".to_string(),
            synonyms: vec![],
            forbidden_words: vec![],
            domain: Some("usr".to_string()),
            security_level: None,
            status: "active".to_string(),
        });

        let mermaid = render_mermaid_er_diagram(&catalog, &bundle.relations, None, None);
        assert!(mermaid.starts_with("erDiagram"));
        assert!(mermaid.contains("dwd_trd_order_di }o--|| dim_usr_account"));

        let dbml = render_dbml(&catalog, &bundle.relations, None, None);
        assert!(dbml.contains("Table dim_usr_account"));
        assert!(dbml.contains("Ref: dwd_trd_order_di.user_id > dim_usr_account.user_id"));

        let filtered = render_dbml(&catalog, &bundle.relations, Some("dwd"), None);
        assert!(filtered.contains("dwd_trd_order_di"));
        assert!(!filtered.contains("dim_usr_account"));

        let lint = StandardLintReport {
            root_compliance_pct: 95.0,
            codeset_match_pct: 100.0,
            metric_valid_pct: 100.0,
            field_score_pct: 92.5,
            ..Default::default()
        };
        let md = render_standards_handbook_markdown(&catalog, &bundle, &lint);
        assert!(md.contains("# 数据标准手册"));
        assert!(md.contains("系统用户"));

        let html = render_standards_handbook_html(&catalog, &bundle, &lint);
        assert!(html.contains("<!doctype html>"));
        assert!(html.contains("prefers-color-scheme:dark"));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
    }
}

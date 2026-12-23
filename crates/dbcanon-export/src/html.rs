use std::fmt::Write as FmtWrite;

use dbcanon_types::{AssetStatus, Concept, Evidence, FieldMapping, Issue, Metric};

use crate::registry::{
    CoverageDocument, CoverageEntry, CoverageInfo, IssueDocument, RegistryDocument,
};

const STYLE: &str = r#"
:root,:root[data-theme="light"]{color-scheme:light;--ink:#0f1115;--muted:#4e5563;--line:#dce3ea;--line-sub:#e8edf2;--bg:#f4f6f8;--card:#ffffff;--glass:rgba(255,255,255,.86);--head-bg:#ffffff;--th-bg:#f8fafc;--accent:#0b8f63;--warn:#b26200;--bad:#ce2a48}
:root[data-theme="dark"]{color-scheme:dark;--ink:#f3f4f6;--muted:#9ca3af;--line:rgba(255,255,255,.10);--line-sub:rgba(255,255,255,.06);--bg:#0c0d10;--card:#14161b;--glass:rgba(18,20,25,.88);--head-bg:#14161b;--th-bg:#1b1e25;--accent:#10b981;--warn:#fbbf24;--bad:#fb7185}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:14px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI","Microsoft YaHei",sans-serif}
header{background:var(--head-bg);color:var(--ink);border-bottom:1px solid var(--line)}.hero{display:flex;align-items:flex-start;justify-content:space-between;gap:16px;max-width:1160px;margin:0 auto;padding:22px 32px}.hero h1{margin:0 0 4px;font-size:22px;letter-spacing:-.02em}.hero p{margin:0;color:var(--muted);font-size:13px}.theme-btn{padding:6px 12px;border:1px solid var(--line);border-radius:8px;background:var(--card);color:var(--ink);font-size:12px;cursor:pointer}.theme-btn:hover{border-color:var(--accent)}
main{max-width:1160px;margin:0 auto;padding:24px 32px 56px}section{background:var(--card);border:1px solid var(--line);border-radius:10px;margin-bottom:20px;overflow:hidden}
h2{margin:0;padding:12px 18px;font-size:15px;border-bottom:1px solid var(--line);background:var(--th-bg)}h3{margin:18px 0 6px;font-size:15px}
table{width:100%;border-collapse:collapse}th,td{text-align:left;vertical-align:top;padding:9px 12px;border-bottom:1px solid var(--line-sub)}th{color:var(--muted);font-weight:600;background:var(--th-bg);white-space:nowrap}
tr:last-child td{border-bottom:none}td.mono,code,.mono{font-family:"SFMono-Regular",Consolas,"Liberation Mono",monospace;font-size:12px}
.badge{display:inline-block;padding:1px 7px;border-radius:10px;border:1px solid var(--line);font-size:12px;white-space:nowrap}
.badge.confirmed{color:#0b8f63;border-color:rgba(11,143,99,.35);background:rgba(11,143,99,.10)}.badge.inferred{color:#2563eb;border-color:rgba(37,99,235,.35);background:rgba(37,99,235,.10)}
.badge.conflict,.badge.high{color:var(--bad);border-color:rgba(206,42,72,.35);background:rgba(206,42,72,.10)}.badge.pending{color:var(--warn);border-color:rgba(178,98,0,.35);background:rgba(178,98,0,.10)}
.meta{color:var(--muted);font-size:12px}.list{margin:4px 0 0;padding-left:20px}.empty{padding:18px;color:var(--muted)}
.evidence{padding:8px 0;border-bottom:1px dashed var(--line)}.evidence:last-child{border-bottom:none}.evidence .summary{white-space:pre-wrap;word-break:break-word}
.details{padding:12px 18px}.scroll{max-height:420px;overflow:auto}.wrap{white-space:pre-wrap;word-break:break-word}
footer{padding:16px 32px;color:var(--muted);font-size:12px;border-top:1px solid var(--line)}
@media(max-width:760px){header,main{padding-left:16px;padding-right:16px}table,tbody,tr,td{display:block;width:100%}thead{display:none}td{border-bottom:none;padding:4px 12px}td:before{content:attr(data-label);display:block;color:var(--muted);font-size:11px}}
"#;

pub fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub fn render_registry_html(registry: &RegistryDocument) -> String {
    let mut out = String::new();
    push_head(&mut out, "dbcanon 离线语义字典");
    push_summary(&mut out, registry);
    push_concepts(&mut out, &registry.concepts);
    push_features(&mut out, &registry.field_mappings);
    push_metrics(&mut out, &registry.metrics);
    push_issues(&mut out, &registry.issues);
    push_sources_and_coverage(&mut out, &registry.coverage, &registry.sources);
    push_foot(&mut out);
    out
}

pub fn render_issues_html(document: &IssueDocument) -> String {
    let mut out = String::new();
    push_head(&mut out, "dbcanon 问题台账");
    push_issues(&mut out, &document.issues);
    push_foot(&mut out);
    out
}

pub fn render_coverage_html(document: &CoverageDocument) -> String {
    let mut out = String::new();
    push_head(&mut out, "dbcanon 覆盖范围说明");
    push_sources_and_coverage(&mut out, &document.coverage, &document.sources);
    push_foot(&mut out);
    out
}

fn push_head(out: &mut String, title: &str) {
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"zh-CN\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light dark\">\
         <title>{title}</title><style>{brand_style}{style}</style></head><body>\
         <header>{brand}<div class=\"hero\"><div><h1>{title}</h1><p>本地离线报告 · 无需网络或外部脚本</p></div><button type=\"button\" class=\"theme-btn\" id=\"theme-toggle\">深色 / 浅色</button></div></header><main>",
        title = escape_html(title),
        style = STYLE,
        brand_style = crate::brand::BRAND_STYLE,
        brand = crate::brand::brand_bar("本地离线报告 · 无需网络")
    );
}

fn push_foot(out: &mut String) {
    out.push_str(&format!(
        "</main><footer>由 {} v{} 生成 · 纯本地渲染；内容均来自本地输入，未执行数据库访问。</footer><script>(function(){{var t=(window.matchMedia&&window.matchMedia('(prefers-color-scheme:dark)').matches)?'dark':'light';try{{var s=localStorage.getItem('dbcanon-report-theme');if(s==='dark'||s==='light')t=s}}catch(e){{}}document.documentElement.setAttribute('data-theme',t);var b=document.getElementById('theme-toggle');if(b)b.addEventListener('click',function(){{t=t==='dark'?'light':'dark';document.documentElement.setAttribute('data-theme',t);try{{localStorage.setItem('dbcanon-report-theme',t)}}catch(e){{}}}})}})();</script></body></html>\n",
        crate::brand::PRODUCT_NAME,
        crate::brand::PRODUCT_VERSION
    ));
}

fn push_summary(out: &mut String, registry: &RegistryDocument) {
    let _ = write!(
        out,
        "<section><h2>概览</h2><div class=\"details\"><p class=\"meta\">schema_version: {version}</p>\
         <p>概念 {concepts} · 字段映射 {fields} · 指标 {metrics} · 问题 {issues} · 来源 {sources}</p></div></section>",
        version = escape_html(&registry.schema_version),
        concepts = registry.concepts.len(),
        fields = registry.field_mappings.len(),
        metrics = registry.metrics.len(),
        issues = registry.issues.len(),
        sources = registry.sources.len()
    );
}

fn status_badge(status: AssetStatus) -> String {
    let text = match status {
        AssetStatus::Confirmed => "已确认",
        AssetStatus::Inferred => "推断",
        AssetStatus::Conflict => "冲突",
        AssetStatus::Pending => "待确认",
    };
    let class = match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    };
    format!("<span class=\"badge {class}\">{text}</span>")
}

fn optional_cell(value: Option<&str>) -> String {
    match value {
        Some(text) if !text.is_empty() => escape_html(text),
        _ => "<span class=\"meta\">无</span>".to_string(),
    }
}

fn push_concepts(out: &mut String, concepts: &[Concept]) {
    out.push_str("<section><h2>概念</h2>");
    if concepts.is_empty() {
        out.push_str("<div class=\"empty\">暂无概念。</div></section>");
        return;
    }
    out.push_str("<div class=\"scroll\"><table><thead><tr><th>标准名</th><th>ID</th><th>类型</th><th>实体</th><th>定义</th><th>别名</th><th>状态</th><th>置信度</th></tr></thead><tbody>");
    for concept in concepts {
        let aliases = if concept.aliases.is_empty() {
            "<span class=\"meta\">无</span>".to_string()
        } else {
            format!(
                "<ul class=\"list\">{}</ul>",
                concept
                    .aliases
                    .iter()
                    .map(|value| format!("<li>{}</li>", escape_html(value)))
                    .collect::<Vec<_>>()
                    .join("")
            )
        };
        let confidence = concept
            .confidence
            .map(|value| format!("{value:.2}"))
            .unwrap_or_else(|| "无".to_string());
        let _ = write!(
            out,
            "<tr><td data-label=\"标准名\">{}</td><td data-label=\"ID\" class=\"mono\">{}</td>\
             <td data-label=\"类型\">{}</td><td data-label=\"实体\">{}</td>\
             <td data-label=\"定义\" class=\"wrap\">{}</td><td data-label=\"别名\">{}</td>\
             <td data-label=\"状态\">{}</td><td data-label=\"置信度\">{}</td></tr>",
            escape_html(&concept.name),
            escape_html(&concept.id),
            escape_html(&concept.kind),
            optional_cell(concept.entity.as_deref()),
            optional_cell(concept.definition.as_deref()),
            aliases,
            status_badge(concept.status),
            escape_html(&confidence)
        );
    }
    out.push_str("</tbody></table></div></section>");
}

fn push_features(out: &mut String, mappings: &[FieldMapping]) {
    out.push_str("<section><h2>字段映射与证据</h2>");
    if mappings.is_empty() {
        out.push_str("<div class=\"empty\">暂无字段映射。</div></section>");
        return;
    }
    out.push_str("<div class=\"details\">");
    for mapping in mappings {
        let confidence = mapping
            .confidence
            .map(|value| format!("{value:.2}"))
            .unwrap_or_else(|| "无".to_string());
        let _ = write!(
            out,
            "<h3><span class=\"mono\">{}.{}</span> → {} · {} · 置信度 {}</h3>",
            escape_html(&mapping.field.table),
            escape_html(&mapping.field.column),
            optional_cell(mapping.concept_id.as_deref()),
            status_badge(mapping.status),
            escape_html(&confidence)
        );
        push_evidence(out, &mapping.evidence);
    }
    out.push_str("</div></section>");
}

fn push_metrics(out: &mut String, metrics: &[Metric]) {
    out.push_str("<section><h2>指标</h2>");
    if metrics.is_empty() {
        out.push_str("<div class=\"empty\">暂无指标。</div></section>");
        return;
    }
    out.push_str("<div class=\"scroll\"><table><thead><tr><th>名称</th><th>ID</th><th>定义</th><th>表达式</th><th>来源</th><th>状态</th><th>置信度</th></tr></thead><tbody>");
    for metric in metrics {
        let sources = if metric.sources.is_empty() {
            "<span class=\"meta\">无</span>".to_string()
        } else {
            format!(
                "<ul class=\"list\">{}</ul>",
                metric
                    .sources
                    .iter()
                    .map(|value| format!("<li class=\"mono\">{}</li>", escape_html(value)))
                    .collect::<Vec<_>>()
                    .join("")
            )
        };
        let confidence = metric
            .confidence
            .map(|value| format!("{value:.2}"))
            .unwrap_or_else(|| "无".to_string());
        let _ = write!(
            out,
            "<tr><td data-label=\"名称\">{}</td><td data-label=\"ID\" class=\"mono\">{}</td>\
             <td data-label=\"定义\" class=\"wrap\">{}</td>\
             <td data-label=\"表达式\" class=\"mono wrap\">{}</td>\
             <td data-label=\"来源\">{}</td><td data-label=\"状态\">{}</td>\
             <td data-label=\"置信度\">{}</td></tr>",
            escape_html(&metric.name),
            escape_html(&metric.id),
            optional_cell(metric.definition.as_deref()),
            escape_html(&metric.expression),
            sources,
            status_badge(metric.status),
            escape_html(&confidence)
        );
    }
    out.push_str("</tbody></table></div></section>");
}

fn push_issues(out: &mut String, issues: &[Issue]) {
    out.push_str("<section><h2>问题</h2>");
    if issues.is_empty() {
        out.push_str("<div class=\"empty\">暂无问题。</div></section>");
        return;
    }
    out.push_str("<div class=\"details\">");
    for issue in issues {
        let _ = write!(
            out,
            "<h3><span class=\"mono\">{}</span> · {} · <span class=\"badge {}\">{}</span> · {} · 来源 {}</h3>",
            escape_html(&issue.id),
            escape_html(&issue.kind),
            severity_class(&issue.severity),
            escape_html(&issue.severity),
            status_badge(issue.status),
            optional_cell(issue.source.as_deref())
        );
        push_evidence(out, &issue.evidence);
    }
    out.push_str("</div></section>");
}

fn severity_class(severity: &str) -> &'static str {
    let lowered = severity.to_ascii_lowercase();
    match lowered.as_str() {
        "high" | "critical" | "error" => "high",
        "medium" | "warn" | "warning" => "pending",
        _ => "inferred",
    }
}

fn push_evidence(out: &mut String, evidence: &[Evidence]) {
    if evidence.is_empty() {
        out.push_str("<p class=\"meta\">暂无证据。</p>");
        return;
    }
    for item in evidence {
        let score = item
            .score
            .map(|value| format!("{value:.2}"))
            .unwrap_or_else(|| "无".to_string());
        let verified = if item.data_verified { "是" } else { "否" };
        let _ = write!(
            out,
            "<div class=\"evidence\"><div class=\"meta\">{} · 来源 {} · 评分 {} · 数据验证 {}</div>\
             <div class=\"summary\">{}</div></div>",
            escape_html(&item.kind),
            optional_cell(item.source.as_deref()),
            escape_html(&score),
            verified,
            escape_html(&item.summary)
        );
    }
}

fn push_sources_and_coverage(
    out: &mut String,
    coverage: &CoverageInfo,
    sources: &[crate::registry::RegistrySource],
) {
    out.push_str("<section><h2>来源与覆盖范围</h2><div class=\"details\">");
    if sources.is_empty() {
        out.push_str("<h3>来源</h3><p class=\"meta\">无来源。</p>");
    } else {
        out.push_str("<h3>来源</h3><div class=\"scroll\"><table><thead><tr><th>名称</th><th>类型</th><th>路径</th><th>方言</th><th>状态</th><th>说明</th></tr></thead><tbody>");
        for source in sources {
            let kind = match source.kind {
                dbcanon_types::SourceKind::DatabaseRoutine => "数据库例程",
                dbcanon_types::SourceKind::SqlFile => "SQL 文件",
                dbcanon_types::SourceKind::FutureAdapter => "未来适配器",
            };
            let _ = write!(
                out,
                "<tr><td data-label=\"名称\">{}</td><td data-label=\"类型\">{}</td>\
                 <td data-label=\"路径\" class=\"mono\">{}</td><td data-label=\"方言\">{}</td>\
                 <td data-label=\"状态\">{}</td><td data-label=\"说明\" class=\"wrap\">{}</td></tr>",
                escape_html(&source.name),
                kind,
                optional_cell(source.relative_path.as_deref()),
                optional_cell(source.dialect.as_deref()),
                escape_html(&source.status),
                optional_cell(source.note.as_deref())
            );
        }
        out.push_str("</tbody></table></div>");
    }
    push_string_entries(out, "已覆盖对象", &coverage.covered_tables);
    push_coverage_entries(out, "未覆盖项", &coverage.uncovered);
    push_coverage_entries(out, "失败项", &coverage.failures);
    out.push_str("</div></section>");
}

fn push_coverage_entries(out: &mut String, title: &str, entries: &[CoverageEntry]) {
    let _ = write!(out, "<h3>{}</h3>", escape_html(title));
    if entries.is_empty() {
        out.push_str("<p class=\"meta\">无。</p>");
        return;
    }
    out.push_str("<ul class=\"list\">");
    for entry in entries {
        let _ = write!(
            out,
            "<li><span class=\"mono\">{}</span> · {} · 来源 {}</li>",
            escape_html(&entry.subject),
            escape_html(&entry.reason),
            optional_cell(entry.source.as_deref())
        );
    }
    out.push_str("</ul>");
}

fn push_string_entries(out: &mut String, title: &str, entries: &[String]) {
    let _ = write!(out, "<h3>{}</h3>", escape_html(title));
    if entries.is_empty() {
        out.push_str("<p class=\"meta\">无。</p>");
        return;
    }
    out.push_str("<ul class=\"list\">");
    for entry in entries {
        let _ = write!(out, "<li class=\"mono\">{}</li>", escape_html(entry));
    }
    out.push_str("</ul>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::RegistrySource;
    use dbcanon_types::{AssetStatus, ColumnRef, SourceKind, SqlDocument};

    fn minimal_registry() -> RegistryDocument {
        RegistryDocument::new()
    }

    #[test]
    fn escapes_all_html_sensitive_characters() {
        let escaped = escape_html("<script>alert('x')</script> & \"中文\"");
        assert_eq!(
            escaped,
            "&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;中文&quot;"
        );
    }

    #[test]
    fn html_is_offline_and_contains_chinese_content() {
        let mut registry = minimal_registry();
        registry.concepts.push(Concept {
            id: "c1".to_string(),
            name: "成交金额".to_string(),
            kind: "度量".to_string(),
            entity: None,
            definition: Some("<b>不信任</b>".to_string()),
            aliases: vec![],
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        let html = render_registry_html(&registry);
        assert!(html.contains("lang=\"zh-CN\""));
        assert!(html.contains("成交金额"));
        assert!(html.contains("&lt;b&gt;不信任&lt;/b&gt;"));
        assert!(html.contains("<script>(function()"));
        assert!(!html.contains("<script src="));
        assert!(!html.contains(concat!("http", ":", "/", "/")));
        assert!(!html.contains(concat!("https", ":", "/", "/")));
        assert!(!html.contains("<link"));
        assert!(!html.contains("src="));
    }

    #[test]
    fn every_generated_page_carries_the_product_brand() {
        let registry = minimal_registry();
        let issues = render_issues_html(&IssueDocument::new(Vec::new()));
        let coverage =
            render_coverage_html(&CoverageDocument::new(CoverageInfo::default(), Vec::new()));
        for html in [render_registry_html(&registry), issues, coverage] {
            assert!(html.contains("class=\"brandbar\""));
            assert!(html.contains(">dbcanon<"));
            assert!(html.contains(crate::brand::PRODUCT_VERSION));
            assert!(html.contains("brand-svg"));
        }
    }

    #[test]
    fn html_handles_empty_evidence_and_long_lists() {
        let mut registry = minimal_registry();
        for index in 0..3 {
            registry.concepts.push(Concept {
                id: format!("c{index}"),
                name: format!("概念{index}"),
                kind: "维度".to_string(),
                entity: None,
                definition: None,
                aliases: Vec::new(),
                status: AssetStatus::Pending,
                confidence: None,
            });
        }
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "t".to_string(),
                column: "c".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Pending,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        registry
            .coverage
            .uncovered
            .push(CoverageEntry::new("项目1", "无元数据", None));
        registry
            .coverage
            .uncovered
            .push(CoverageEntry::new("项目2", "解析失败", None));
        let html = render_registry_html(&registry);
        assert!(html.contains("暂无证据"));
        assert!(html.contains("项目1"));
        assert!(html.contains("项目2"));
        assert!(html.contains("class=\"scroll\""));
    }

    #[test]
    fn coverage_and_issue_rendering_includes_source_details() {
        let registry = RegistryDocument {
            schema_version: crate::registry::SCHEMA_VERSION.to_string(),
            concepts: Vec::new(),
            field_mappings: Vec::new(),
            metrics: Vec::new(),
            issues: vec![Issue {
                id: "i1".to_string(),
                kind: "冲突".to_string(),
                severity: "high".to_string(),
                evidence: vec![Evidence {
                    kind: "sql".to_string(),
                    summary: "<unsafe>".to_string(),
                    source: None,
                    score: None,
                    data_verified: false,
                }],
                status: AssetStatus::Conflict,
                source: Some("report".to_string()),
            }],
            sources: vec![RegistrySource::from_document(
                &SqlDocument {
                    source_kind: SourceKind::SqlFile,
                    source_name: "报表".to_string(),
                    relative_path: None,
                    dialect: "sqlite".to_string(),
                    text: String::new(),
                },
                crate::registry::SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo {
                covered_tables: vec!["订单".to_string()],
                uncovered: Vec::new(),
                failures: Vec::new(),
            },
        };
        let html = render_registry_html(&registry);
        assert!(html.contains("&lt;unsafe&gt;"));
        assert!(html.contains("报表"));
        assert!(html.contains("订单"));
        assert!(html.contains("已覆盖对象"));
    }
}

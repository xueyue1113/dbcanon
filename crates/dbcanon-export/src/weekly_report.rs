use std::fmt::Write as FmtWrite;

use dbcanon_types::ExportLang;
use serde::{Deserialize, Serialize};

use crate::brand::{brand_bar, BRAND_STYLE};
use crate::html::escape_html;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeeklyTrendPoint {
    pub date: String,
    pub coverage_pct: f64,
    pub open_issues: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeeklyHealthInput {
    pub project_name: String,
    pub generated_at_utc: String,
    pub total_tables: usize,
    pub total_columns: usize,
    pub documented_columns: usize,
    pub coverage_pct: f64,
    pub open_issues: usize,
    pub l1_tables: usize,
    pub l2_tables: usize,
    pub l3_tables: usize,
    pub l4_tables: usize,
    pub confirmed_pii: usize,
    pub suspected_pii: usize,
    pub open_ai_requests: usize,
    pub field_standards_score_pct: f64,
    pub custom_rule_errors: usize,
    pub custom_rule_warnings: usize,
    pub trend: Vec<WeeklyTrendPoint>,
    pub top_hub_tables: Vec<String>,
    pub orphan_tables_count: usize,
}

const REPORT_STYLE: &str = r#"
:root{color-scheme:light;--bg:#f5f7fb;--ink:#0f172a;--muted:#516072;--line:rgba(15,23,42,.10);--line-soft:rgba(15,23,42,.06);--glass:rgba(255,255,255,.82);--card:rgba(255,255,255,.90);--emerald:#059669;--emerald-soft:rgba(5,150,105,.12);--amber:#b45309;--amber-soft:rgba(180,83,9,.12);--rose:#be123c;--rose-soft:rgba(190,18,60,.11);--sky:#0369a1;--sky-soft:rgba(3,105,161,.11);--slate:#475569;--shadow:0 10px 30px rgba(15,23,42,.06),0 1px 2px rgba(15,23,42,.04)}
*{box-sizing:border-box}
body{margin:0;color:var(--ink);background:radial-gradient(circle at 12% 0%,rgba(16,185,129,.09),transparent 36%),radial-gradient(circle at 92% 4%,rgba(14,165,233,.08),transparent 34%),var(--bg);font:14px/1.6 -apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI","Microsoft YaHei",sans-serif;-webkit-font-smoothing:antialiased}
.page{max-width:1040px;margin:0 auto;padding:28px 24px 52px}
.hero{padding:24px 26px;border:1px solid var(--line);border-radius:18px;background:var(--glass);backdrop-filter:blur(16px);box-shadow:var(--shadow);display:flex;justify-content:space-between;align-items:flex-end;gap:16px;flex-wrap:wrap}
.eyebrow{font-size:11px;font-weight:700;letter-spacing:.08em;text-transform:uppercase;color:var(--emerald);margin:0 0 6px}
.hero h1{margin:0;font-size:26px;line-height:1.2;letter-spacing:-.025em;font-weight:750}
.hero-meta{margin:6px 0 0;color:var(--muted);font-size:13px}
.pill{display:inline-flex;align-items:center;gap:6px;padding:6px 12px;border-radius:999px;border:1px solid var(--line);background:rgba(255,255,255,.78);font-size:12px;font-weight:600;color:var(--ink);font-variant-numeric:tabular-nums}
.pill.ok{color:var(--emerald);border-color:rgba(5,150,105,.28);background:var(--emerald-soft)}
.pill.warn{color:var(--amber);border-color:rgba(180,83,9,.28);background:var(--amber-soft)}
.pill.bad{color:var(--rose);border-color:rgba(190,18,60,.28);background:var(--rose-soft)}
.kpi-grid{margin-top:18px;display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:14px}
.card{padding:18px 20px;border:1px solid var(--line);border-radius:16px;background:var(--card);backdrop-filter:blur(12px);box-shadow:var(--shadow)}
.kpi-label{font-size:12px;color:var(--muted);font-weight:600}
.kpi-value{margin-top:8px;font-size:28px;line-height:1.1;font-weight:750;letter-spacing:-.03em;font-variant-numeric:tabular-nums}
.kpi-sub{margin-top:6px;font-size:12px;color:var(--muted);font-variant-numeric:tabular-nums}
.grid-2{margin-top:16px;display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:14px}
.section{margin-top:16px;padding:20px 22px;border:1px solid var(--line);border-radius:16px;background:var(--card);backdrop-filter:blur(12px);box-shadow:var(--shadow)}
.section-head{display:flex;justify-content:space-between;align-items:baseline;gap:12px;margin-bottom:14px;flex-wrap:wrap}
.section h2{margin:0;font-size:16px;letter-spacing:-.015em;font-weight:700}
.section-note{font-size:12px;color:var(--muted);font-variant-numeric:tabular-nums}
.chart-wrap{width:100%;overflow:hidden}
.chart-svg{display:block;width:100%;height:auto}
.legend{display:flex;gap:14px;align-items:center;font-size:12px;color:var(--muted)}
.dot{display:inline-block;width:9px;height:9px;border-radius:999px;margin-right:5px;vertical-align:-1px}
.dot.cov{background:var(--emerald)}.dot.iss{background:var(--amber)}
.bar-track{height:12px;border-radius:999px;background:var(--line-soft);overflow:hidden;display:flex;margin:12px 0 14px}
.seg{height:100%}.seg.l1{background:#10b981}.seg.l2{background:#0ea5e9}.seg.l3{background:#f59e0b}.seg.l4{background:#e11d48}.seg.lu{background:#cbd5e1}
.tier-grid{display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:8px}
.tier-item{padding:10px 12px;border-radius:12px;border:1px solid var(--line-soft);background:rgba(248,250,252,.86)}
.tier-tag{font-size:11px;font-weight:700;color:var(--muted);letter-spacing:.04em}
.tier-num{margin-top:3px;font-size:20px;font-weight:750;font-variant-numeric:tabular-nums}
.stat-list{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}
.stat-box{padding:12px 14px;border-radius:12px;border:1px solid var(--line-soft);background:rgba(248,250,252,.86)}
.stat-box .label{font-size:12px;color:var(--muted)}
.stat-box .val{margin-top:4px;font-size:22px;font-weight:750;font-variant-numeric:tabular-nums}
.val.emerald{color:var(--emerald)}.val.amber{color:var(--amber)}.val.rose{color:var(--rose)}
.chips{display:flex;flex-wrap:wrap;gap:8px;margin-top:10px}
.chip{display:inline-flex;padding:5px 10px;border-radius:999px;border:1px solid var(--line);background:rgba(248,250,252,.92);font-family:"SFMono-Regular",Consolas,"Liberation Mono",monospace;font-size:12px;color:var(--ink)}
.empty{padding:24px 16px;text-align:center;color:var(--muted);border:1px dashed var(--line);border-radius:12px;background:rgba(248,250,252,.65)}
table{width:100%;border-collapse:collapse;margin-top:14px;font-variant-numeric:tabular-nums}
th,td{padding:8px 10px;text-align:left;border-bottom:1px solid var(--line-soft);font-size:13px}
th{color:var(--muted);font-weight:600;background:rgba(248,250,252,.78)}
tr:last-child td{border-bottom:none}
footer{margin-top:22px;text-align:center;font-size:12px;color:var(--muted)}
@media(max-width:780px){.kpi-grid,.grid-2{grid-template-columns:repeat(2,minmax(0,1fr))}.tier-grid{grid-template-columns:repeat(2,minmax(0,1fr))}}
@media(max-width:520px){.page{padding:16px 14px 36px}.kpi-grid,.grid-2,.stat-list{grid-template-columns:1fr}.hero{padding:18px}}
@media print{
  body{background:#fff}
  .brandbar{background:#fff;border-bottom:1px solid #d1d5db}
  .page{max-width:none;padding:12px 0}
  .hero,.card,.section{background:#fff;backdrop-filter:none;box-shadow:none;border-color:#d1d5db;break-inside:avoid}
}
"#;

fn clamp_pct(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

fn fmt_pct(value: f64) -> String {
    format!("{:.1}%", clamp_pct(value))
}

fn unclassified_tables(input: &WeeklyHealthInput) -> usize {
    let classified = input
        .l1_tables
        .saturating_add(input.l2_tables)
        .saturating_add(input.l3_tables)
        .saturating_add(input.l4_tables);
    input.total_tables.saturating_sub(classified)
}

fn escape_md_inline(value: &str) -> String {
    value
        .replace('\r', "")
        .replace('\n', " ")
        .replace('|', "\\|")
}

/// Renders a deterministic offline Markdown governance health weekly report.
pub fn render_weekly_report_markdown(input: &WeeklyHealthInput, lang: ExportLang) -> String {
    let is_zh = lang == ExportLang::Zh;
    let unclassified = unclassified_tables(input);
    let mut out = String::new();

    if is_zh {
        let _ = writeln!(out, "# {} 数据治理健康度周报", input.project_name);
        let _ = writeln!(out);
        let _ = writeln!(out, "> 生成时间（UTC）：{}", input.generated_at_utc);
        let _ = writeln!(out);
        let _ = writeln!(out, "## 核心指标");
        let _ = writeln!(out);
        let _ = writeln!(out, "| 指标 | 当前值 |");
        let _ = writeln!(out, "| --- | ---: |");
        let _ = writeln!(out, "| 表数量 | {} |", input.total_tables);
        let _ = writeln!(
            out,
            "| 字段注释覆盖率 | {} ({}/{}) |",
            fmt_pct(input.coverage_pct),
            input.documented_columns,
            input.total_columns
        );
        let _ = writeln!(out, "| 待处理问题 | {} |", input.open_issues);
        let _ = writeln!(
            out,
            "| 字段规范得分 | {} |",
            fmt_pct(input.field_standards_score_pct)
        );
        let _ = writeln!(out, "| 待审核 AI 请求 | {} |", input.open_ai_requests);
        let _ = writeln!(
            out,
            "| 自定义规则违规 | {} 错误 / {} 警告 |",
            input.custom_rule_errors, input.custom_rule_warnings
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "## 安全分级分布");
        let _ = writeln!(out);
        let _ = writeln!(out, "| 等级 | 表数量 |");
        let _ = writeln!(out, "| --- | ---: |");
        let _ = writeln!(out, "| L1 | {} |", input.l1_tables);
        let _ = writeln!(out, "| L2 | {} |", input.l2_tables);
        let _ = writeln!(out, "| L3 | {} |", input.l3_tables);
        let _ = writeln!(out, "| L4 | {} |", input.l4_tables);
        let _ = writeln!(out, "| 未分级 | {} |", unclassified);
        let _ = writeln!(out);
        let _ = writeln!(out, "## 敏感数据与规范治理");
        let _ = writeln!(out);
        let _ = writeln!(out, "- 已确认 PII 字段：{}", input.confirmed_pii);
        let _ = writeln!(out, "- 疑似 PII 字段：{}", input.suspected_pii);
        let _ = writeln!(
            out,
            "- 字段规范评分：{}",
            fmt_pct(input.field_standards_score_pct)
        );
        let _ = writeln!(out, "- 待人工评审 AI 请求：{}", input.open_ai_requests);
        let _ = writeln!(
            out,
            "- 自定义规则检查：{} 错误，{} 警告",
            input.custom_rule_errors, input.custom_rule_warnings
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "## 血缘结构摘要");
        let _ = writeln!(out);
        let _ = writeln!(out, "- 孤立表数量：{}", input.orphan_tables_count);
        if input.top_hub_tables.is_empty() {
            let _ = writeln!(out, "- 核心枢纽表：暂无");
        } else {
            let hubs = input
                .top_hub_tables
                .iter()
                .map(|t| format!("`{}`", escape_md_inline(t)))
                .collect::<Vec<_>>()
                .join("、");
            let _ = writeln!(out, "- 核心枢纽表：{}", hubs);
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "## 历史趋势");
        let _ = writeln!(out);
        if input.trend.is_empty() {
            let _ = writeln!(out, "暂无历史巡检归档趋势数据。");
        } else {
            let _ = writeln!(out, "| 日期 | 注释覆盖率 | 待处理问题 |");
            let _ = writeln!(out, "| --- | ---: | ---: |");
            for point in &input.trend {
                let _ = writeln!(
                    out,
                    "| {} | {} | {} |",
                    escape_md_inline(&point.date),
                    fmt_pct(point.coverage_pct),
                    point.open_issues
                );
            }
        }
    } else {
        let _ = writeln!(
            out,
            "# {} Governance Health Weekly Report",
            input.project_name
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "> Generated at (UTC): {}", input.generated_at_utc);
        let _ = writeln!(out);
        let _ = writeln!(out, "## Key Metrics");
        let _ = writeln!(out);
        let _ = writeln!(out, "| Metric | Value |");
        let _ = writeln!(out, "| --- | ---: |");
        let _ = writeln!(out, "| Tables | {} |", input.total_tables);
        let _ = writeln!(
            out,
            "| Comment Coverage | {} ({}/{}) |",
            fmt_pct(input.coverage_pct),
            input.documented_columns,
            input.total_columns
        );
        let _ = writeln!(out, "| Open Issues | {} |", input.open_issues);
        let _ = writeln!(
            out,
            "| Field Standards Score | {} |",
            fmt_pct(input.field_standards_score_pct)
        );
        let _ = writeln!(out, "| Open AI Requests | {} |", input.open_ai_requests);
        let _ = writeln!(
            out,
            "| Custom Rule Violations | {} errors / {} warnings |",
            input.custom_rule_errors, input.custom_rule_warnings
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "## Security Classification");
        let _ = writeln!(out);
        let _ = writeln!(out, "| Level | Tables |");
        let _ = writeln!(out, "| --- | ---: |");
        let _ = writeln!(out, "| L1 | {} |", input.l1_tables);
        let _ = writeln!(out, "| L2 | {} |", input.l2_tables);
        let _ = writeln!(out, "| L3 | {} |", input.l3_tables);
        let _ = writeln!(out, "| L4 | {} |", input.l4_tables);
        let _ = writeln!(out, "| Unclassified | {} |", unclassified);
        let _ = writeln!(out);
        let _ = writeln!(out, "## PII & Standards Governance");
        let _ = writeln!(out);
        let _ = writeln!(out, "- Confirmed PII columns: {}", input.confirmed_pii);
        let _ = writeln!(out, "- Suspected PII columns: {}", input.suspected_pii);
        let _ = writeln!(
            out,
            "- Field standards score: {}",
            fmt_pct(input.field_standards_score_pct)
        );
        let _ = writeln!(out, "- Open AI review requests: {}", input.open_ai_requests);
        let _ = writeln!(
            out,
            "- Custom rule check: {} errors, {} warnings",
            input.custom_rule_errors, input.custom_rule_warnings
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "## Lineage Summary");
        let _ = writeln!(out);
        let _ = writeln!(out, "- Orphan tables: {}", input.orphan_tables_count);
        if input.top_hub_tables.is_empty() {
            let _ = writeln!(out, "- Top hub tables: None");
        } else {
            let hubs = input
                .top_hub_tables
                .iter()
                .map(|t| format!("`{}`", escape_md_inline(t)))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "- Top hub tables: {}", hubs);
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "## Historical Trend");
        let _ = writeln!(out);
        if input.trend.is_empty() {
            let _ = writeln!(out, "No historical patrol archive points recorded yet.");
        } else {
            let _ = writeln!(out, "| Date | Coverage | Open Issues |");
            let _ = writeln!(out, "| --- | ---: | ---: |");
            for point in &input.trend {
                let _ = writeln!(
                    out,
                    "| {} | {} | {} |",
                    escape_md_inline(&point.date),
                    fmt_pct(point.coverage_pct),
                    point.open_issues
                );
            }
        }
    }

    out
}

fn render_trend_svg(trend: &[WeeklyTrendPoint], is_zh: bool) -> String {
    if trend.is_empty() {
        let msg = if is_zh {
            "暂无历史巡检归档数据，执行 patrol run 后将自动生成趋势曲线。"
        } else {
            "No historical patrol archive points yet. Run patrol run to populate the trend chart."
        };
        return format!("<div class=\"empty\">{msg}</div>");
    }

    let w = 880.0_f64;
    let h = 220.0_f64;
    let pad_l = 48.0_f64;
    let pad_r = 44.0_f64;
    let pad_t = 22.0_f64;
    let pad_b = 34.0_f64;
    let plot_w = w - pad_l - pad_r;
    let plot_h = h - pad_t - pad_b;
    let max_issues = trend
        .iter()
        .map(|p| p.open_issues)
        .max()
        .unwrap_or(0)
        .max(1) as f64;

    let x_for = |idx: usize| -> f64 {
        if trend.len() == 1 {
            pad_l + plot_w * 0.5
        } else {
            pad_l + plot_w * (idx as f64 / (trend.len() - 1) as f64)
        }
    };
    let y_cov = |pct: f64| -> f64 { pad_t + plot_h * (1.0 - clamp_pct(pct) / 100.0) };
    let y_iss = |count: usize| -> f64 { pad_t + plot_h * (1.0 - (count as f64 / max_issues)) };

    let mut svg = String::new();
    let aria = if is_zh {
        "覆盖率与待处理问题趋势图"
    } else {
        "Coverage and open issues trend chart"
    };
    let _ = write!(
        svg,
        "<div class=\"chart-wrap\"><svg class=\"chart-svg\" viewBox=\"0 0 {w:.0} {h:.0}\" role=\"img\" aria-label=\"{aria}\">"
    );
    let _ = write!(
        svg,
        "<defs><linearGradient id=\"covFill\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0%\" stop-color=\"#059669\" stop-opacity=\"0.22\"/><stop offset=\"100%\" stop-color=\"#059669\" stop-opacity=\"0.01\"/></linearGradient></defs>"
    );

    for step in [0, 25, 50, 75, 100] {
        let y = y_cov(step as f64);
        let _ = write!(
            svg,
            "<line x1=\"{pad_l:.1}\" y1=\"{y:.1}\" x2=\"{x2:.1}\" y2=\"{y:.1}\" stroke=\"#e2e8f0\" stroke-width=\"1\"/>",
            x2 = w - pad_r
        );
        let _ = write!(
            svg,
            "<text x=\"{lx:.1}\" y=\"{ly:.1}\" text-anchor=\"end\" fill=\"#64748b\" font-size=\"11\">{step}%</text>",
            lx = pad_l - 8.0,
            ly = y + 4.0
        );
    }

    let right_top_label = max_issues as usize;
    let _ = write!(
        svg,
        "<text x=\"{rx:.1}\" y=\"{ry:.1}\" text-anchor=\"start\" fill=\"#b45309\" font-size=\"11\">{right_top_label}</text>",
        rx = w - pad_r + 8.0,
        ry = pad_t + 4.0
    );
    let _ = write!(
        svg,
        "<text x=\"{rx:.1}\" y=\"{ry:.1}\" text-anchor=\"start\" fill=\"#b45309\" font-size=\"11\">0</text>",
        rx = w - pad_r + 8.0,
        ry = pad_t + plot_h + 4.0
    );

    let cov_points: Vec<(f64, f64)> = trend
        .iter()
        .enumerate()
        .map(|(i, p)| (x_for(i), y_cov(p.coverage_pct)))
        .collect();
    let iss_points: Vec<(f64, f64)> = trend
        .iter()
        .enumerate()
        .map(|(i, p)| (x_for(i), y_iss(p.open_issues)))
        .collect();

    if cov_points.len() >= 2 {
        let mut area = format!("M {:.1} {:.1}", cov_points[0].0, pad_t + plot_h);
        for (x, y) in &cov_points {
            let _ = write!(area, " L {x:.1} {y:.1}");
        }
        let last_x = cov_points[cov_points.len() - 1].0;
        let _ = write!(area, " L {last_x:.1} {:.1} Z", pad_t + plot_h);
        let _ = write!(svg, "<path d=\"{area}\" fill=\"url(#covFill)\"/>");

        let cov_poly = cov_points
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            svg,
            "<polyline fill=\"none\" stroke=\"#059669\" stroke-width=\"2.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"{cov_poly}\"/>"
        );

        let iss_poly = iss_points
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            svg,
            "<polyline fill=\"none\" stroke=\"#d97706\" stroke-width=\"2\" stroke-dasharray=\"5 4\" stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"{iss_poly}\"/>"
        );
    }

    for (idx, point) in trend.iter().enumerate() {
        let (cx, cy) = cov_points[idx];
        let (ix, iy) = iss_points[idx];
        let tip_cov = escape_html(&format!("{}: {}", point.date, fmt_pct(point.coverage_pct)));
        let tip_iss = escape_html(&format!("{}: {}", point.date, point.open_issues));
        let _ = write!(
            svg,
            "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"4\" fill=\"#ffffff\" stroke=\"#059669\" stroke-width=\"2.2\"><title>{tip_cov}</title></circle>"
        );
        let _ = write!(
            svg,
            "<circle cx=\"{ix:.1}\" cy=\"{iy:.1}\" r=\"3.2\" fill=\"#ffffff\" stroke=\"#d97706\" stroke-width=\"1.8\"><title>{tip_iss}</title></circle>"
        );
    }

    let mut label_indices = vec![0];
    if trend.len() >= 3 {
        label_indices.push(trend.len() / 2);
    }
    if trend.len() >= 2 {
        label_indices.push(trend.len() - 1);
    }
    for idx in label_indices {
        let x = x_for(idx);
        let date = escape_html(&trend[idx].date);
        let _ = write!(
            svg,
            "<text x=\"{x:.1}\" y=\"{ly:.1}\" text-anchor=\"middle\" fill=\"#64748b\" font-size=\"11\">{date}</text>",
            ly = h - 10.0
        );
    }

    svg.push_str("</svg></div>");
    svg
}

fn segment_pct(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        (count as f64 / total as f64) * 100.0
    }
}

/// Renders a single-file offline HTML governance health weekly report with inline CSS and SVG.
pub fn render_weekly_report_html(input: &WeeklyHealthInput, lang: ExportLang) -> String {
    let is_zh = lang == ExportLang::Zh;
    let html_lang = if is_zh { "zh-CN" } else { "en" };
    let project_esc = escape_html(&input.project_name);
    let generated_esc = escape_html(&input.generated_at_utc);
    let unclassified = unclassified_tables(input);
    let tier_total = input
        .l1_tables
        .saturating_add(input.l2_tables)
        .saturating_add(input.l3_tables)
        .saturating_add(input.l4_tables)
        .saturating_add(unclassified);

    let (title, hint, eyebrow, status_class, status_label) = if is_zh {
        let (cls, lbl) = if input.custom_rule_errors > 0 {
            ("bad", "存在阻断性规则错误")
        } else if input.open_issues > 0 || input.custom_rule_warnings > 0 {
            ("warn", "存在待治理事项")
        } else {
            ("ok", "健康状态良好")
        };
        (
            format!("{project_esc} 治理健康度周报"),
            "离线治理周报",
            "dbcanon 治理周报",
            cls,
            lbl,
        )
    } else {
        let (cls, lbl) = if input.custom_rule_errors > 0 {
            ("bad", "Blocking Rule Errors")
        } else if input.open_issues > 0 || input.custom_rule_warnings > 0 {
            ("warn", "Action Items Open")
        } else {
            ("ok", "Healthy")
        };
        (
            format!("{project_esc} Governance Health Weekly Report"),
            "Offline Weekly Report",
            "dbcanon Governance Report",
            cls,
            lbl,
        )
    };

    let cov_text = fmt_pct(input.coverage_pct);
    let std_text = fmt_pct(input.field_standards_score_pct);
    let trend_svg = render_trend_svg(&input.trend, is_zh);

    let (
        lbl_tables,
        lbl_cov,
        lbl_issues,
        lbl_std,
        lbl_trend,
        lbl_cov_leg,
        lbl_iss_leg,
        lbl_tiers,
        lbl_unclass,
        lbl_pii,
        lbl_pii_conf,
        lbl_pii_susp,
        lbl_ai_req,
        lbl_rules,
        lbl_lineage,
        lbl_orphan,
        lbl_hubs,
        lbl_hub_empty,
        lbl_date,
        lbl_footer,
    ) = if is_zh {
        (
            "纳入治理表数",
            "字段注释覆盖率",
            "待处理问题",
            "字段规范评分",
            "历史健康度趋势",
            "注释覆盖率",
            "待处理问题",
            "安全分级分布",
            "未分级",
            "敏感数据与规则审计",
            "已确认 PII 字段",
            "疑似 PII 字段",
            "待人工评审 AI 请求",
            "自定义规则违规",
            "血缘结构健康度",
            "孤立表数量",
            "核心枢纽表",
            "暂未检测到枢纽表或血缘快照。",
            "日期",
            "由 dbcanon 离线生成，无外部网络依赖，可直接打印或归档。",
        )
    } else {
        (
            "Tables",
            "Comment Coverage",
            "Open Issues",
            "Field Standards",
            "Historical Health Trend",
            "Coverage",
            "Open Issues",
            "Security Classification",
            "Unclassified",
            "Sensitive Data & Policy Audit",
            "Confirmed PII Columns",
            "Suspected PII Columns",
            "Open AI Review Requests",
            "Custom Rule Violations",
            "Lineage Structure Summary",
            "Orphan Tables",
            "Top Hub Tables",
            "No hub tables or stored lineage snapshots detected yet.",
            "Date",
            "Generated offline by dbcanon with zero external dependencies.",
        )
    };

    let meta_line = if is_zh {
        format!("项目：{project_esc} · 生成时间（UTC）：{generated_esc}")
    } else {
        format!("Project: {project_esc} · Generated (UTC): {generated_esc}")
    };
    let cov_sub = if is_zh {
        format!(
            "已注释 {} / {} 列",
            input.documented_columns, input.total_columns
        )
    } else {
        format!(
            "{} / {} columns documented",
            input.documented_columns, input.total_columns
        )
    };
    let rule_sub = if is_zh {
        format!(
            "{} 错误 / {} 警告",
            input.custom_rule_errors, input.custom_rule_warnings
        )
    } else {
        format!(
            "{} errors / {} warnings",
            input.custom_rule_errors, input.custom_rule_warnings
        )
    };
    let rule_total = input
        .custom_rule_errors
        .saturating_add(input.custom_rule_warnings);
    let rule_val_cls = if input.custom_rule_errors > 0 {
        "rose"
    } else if input.custom_rule_warnings > 0 {
        "amber"
    } else {
        "emerald"
    };

    let mut out = String::new();
    let _ = write!(
        out,
        "<!DOCTYPE html><html lang=\"{html_lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title}</title><style>{BRAND_STYLE}{REPORT_STYLE}</style></head><body>"
    );
    out.push_str(&brand_bar(hint));
    let _ = write!(out, "<main class=\"page\">");
    let _ = write!(
        out,
        "<header class=\"hero\"><div><p class=\"eyebrow\">{eyebrow}</p><h1>{title}</h1><p class=\"hero-meta\">{meta_line}</p></div><span class=\"pill {status_class}\">{status_label}</span></header>"
    );

    let _ = write!(
        out,
        "<section class=\"kpi-grid\" aria-label=\"KPIs\">\
        <div class=\"card\"><div class=\"kpi-label\">{lbl_tables}</div><div class=\"kpi-value\">{}</div><div class=\"kpi-sub\">{} cols</div></div>\
        <div class=\"card\"><div class=\"kpi-label\">{lbl_cov}</div><div class=\"kpi-value\">{cov_text}</div><div class=\"kpi-sub\">{cov_sub}</div></div>\
        <div class=\"card\"><div class=\"kpi-label\">{lbl_issues}</div><div class=\"kpi-value\">{}</div><div class=\"kpi-sub\">{lbl_ai_req}: {}</div></div>\
        <div class=\"card\"><div class=\"kpi-label\">{lbl_std}</div><div class=\"kpi-value\">{std_text}</div><div class=\"kpi-sub\">{rule_sub}</div></div>\
        </section>",
        input.total_tables, input.total_columns, input.open_issues, input.open_ai_requests
    );

    let _ = write!(
        out,
        "<section class=\"section\"><div class=\"section-head\"><h2>{lbl_tiers}</h2><span class=\"section-note\">{}</span></div>\
        <div class=\"bar-track\">\
        <div class=\"seg l1\" style=\"width:{:.2}%\"></div>\
        <div class=\"seg l2\" style=\"width:{:.2}%\"></div>\
        <div class=\"seg l3\" style=\"width:{:.2}%\"></div>\
        <div class=\"seg l4\" style=\"width:{:.2}%\"></div>\
        <div class=\"seg lu\" style=\"width:{:.2}%\"></div>\
        </div>\
        <div class=\"tier-grid\">\
        <div class=\"tier-item\"><div class=\"tier-tag\">L1</div><div class=\"tier-num\">{}</div></div>\
        <div class=\"tier-item\"><div class=\"tier-tag\">L2</div><div class=\"tier-num\">{}</div></div>\
        <div class=\"tier-item\"><div class=\"tier-tag\">L3</div><div class=\"tier-num\">{}</div></div>\
        <div class=\"tier-item\"><div class=\"tier-tag\">L4</div><div class=\"tier-num\">{}</div></div>\
        <div class=\"tier-item\"><div class=\"tier-tag\">{lbl_unclass}</div><div class=\"tier-num\">{unclassified}</div></div>\
        </div></section>",
        input.total_tables,
        segment_pct(input.l1_tables, tier_total),
        segment_pct(input.l2_tables, tier_total),
        segment_pct(input.l3_tables, tier_total),
        segment_pct(input.l4_tables, tier_total),
        segment_pct(unclassified, tier_total),
        input.l1_tables,
        input.l2_tables,
        input.l3_tables,
        input.l4_tables,
    );

    let _ = write!(
        out,
        "<div class=\"grid-2\">\
        <section class=\"section\" style=\"margin-top:0\"><div class=\"section-head\"><h2>{lbl_pii}</h2></div>\
        <div class=\"stat-list\">\
        <div class=\"stat-box\"><div class=\"label\">{lbl_pii_conf}</div><div class=\"val rose\">{}</div></div>\
        <div class=\"stat-box\"><div class=\"label\">{lbl_pii_susp}</div><div class=\"val amber\">{}</div></div>\
        <div class=\"stat-box\"><div class=\"label\">{lbl_ai_req}</div><div class=\"val\">{}</div></div>\
        <div class=\"stat-box\"><div class=\"label\">{lbl_rules}</div><div class=\"val {rule_val_cls}\">{rule_total}</div></div>\
        </div></section>",
        input.confirmed_pii, input.suspected_pii, input.open_ai_requests
    );

    let _ = write!(
        out,
        "<section class=\"section\" style=\"margin-top:0\"><div class=\"section-head\"><h2>{lbl_lineage}</h2><span class=\"section-note\">{lbl_orphan}: {}</span></div>",
        input.orphan_tables_count
    );
    let _ = write!(out, "<div class=\"kpi-label\">{lbl_hubs}</div>");
    if input.top_hub_tables.is_empty() {
        let _ = write!(
            out,
            "<div class=\"empty\" style=\"margin-top:10px\">{lbl_hub_empty}</div>"
        );
    } else {
        let _ = write!(out, "<div class=\"chips\">");
        for hub in &input.top_hub_tables {
            let _ = write!(out, "<span class=\"chip\">{}</span>", escape_html(hub));
        }
        let _ = write!(out, "</div>");
    }
    let _ = write!(out, "</section></div>");

    let _ = write!(
        out,
        "<section class=\"section\"><div class=\"section-head\"><h2>{lbl_trend}</h2>\
        <div class=\"legend\"><span><i class=\"dot cov\"></i>{lbl_cov_leg}</span><span><i class=\"dot iss\"></i>{lbl_iss_leg}</span></div></div>{trend_svg}"
    );
    if !input.trend.is_empty() {
        let _ = write!(
            out,
            "<table><thead><tr><th>{lbl_date}</th><th>{lbl_cov_leg}</th><th>{lbl_iss_leg}</th></tr></thead><tbody>"
        );
        for point in &input.trend {
            let _ = write!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape_html(&point.date),
                fmt_pct(point.coverage_pct),
                point.open_issues
            );
        }
        let _ = write!(out, "</tbody></table>");
    }
    let _ = write!(out, "</section>");

    let _ = write!(out, "<footer>{lbl_footer}</footer></main></body></html>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> WeeklyHealthInput {
        WeeklyHealthInput {
            project_name: "acme-dw".to_string(),
            generated_at_utc: "2026-12-24T08:00:00Z".to_string(),
            total_tables: 12,
            total_columns: 80,
            documented_columns: 64,
            coverage_pct: 80.0,
            open_issues: 3,
            l1_tables: 2,
            l2_tables: 5,
            l3_tables: 3,
            l4_tables: 1,
            confirmed_pii: 4,
            suspected_pii: 2,
            open_ai_requests: 1,
            field_standards_score_pct: 91.5,
            custom_rule_errors: 1,
            custom_rule_warnings: 4,
            trend: vec![
                WeeklyTrendPoint {
                    date: "2026-12-10".to_string(),
                    coverage_pct: 62.5,
                    open_issues: 7,
                },
                WeeklyTrendPoint {
                    date: "2026-12-17".to_string(),
                    coverage_pct: 71.0,
                    open_issues: 5,
                },
                WeeklyTrendPoint {
                    date: "2026-12-24".to_string(),
                    coverage_pct: 80.0,
                    open_issues: 3,
                },
            ],
            top_hub_tables: vec!["dwd_orders".to_string(), "dim_users".to_string()],
            orphan_tables_count: 2,
        }
    }

    #[test]
    fn markdown_is_deterministic_for_zh_and_en() {
        let input = sample_input();
        let zh_a = render_weekly_report_markdown(&input, ExportLang::Zh);
        let zh_b = render_weekly_report_markdown(&input, ExportLang::Zh);
        assert_eq!(zh_a, zh_b);
        assert!(zh_a.contains("数据治理健康度周报"));
        assert!(zh_a.contains("80.0%"));
        assert!(zh_a.contains("`dwd_orders`"));
        assert!(zh_a.contains("2026-12-24"));

        let en_a = render_weekly_report_markdown(&input, ExportLang::En);
        let en_b = render_weekly_report_markdown(&input, ExportLang::En);
        assert_eq!(en_a, en_b);
        assert!(en_a.contains("Governance Health Weekly Report"));
        assert!(en_a.contains("Field Standards Score"));
        assert!(en_a.contains("1 errors / 4 warnings"));
    }

    #[test]
    fn html_is_offline_zero_comment_and_deterministic() {
        let input = sample_input();
        for lang in [ExportLang::Zh, ExportLang::En] {
            let html_a = render_weekly_report_html(&input, lang);
            let html_b = render_weekly_report_html(&input, lang);
            assert_eq!(html_a, html_b);
            assert!(!html_a.contains("http://"));
            assert!(!html_a.contains("https://"));
            assert!(!html_a.contains("//"));
            assert!(html_a.contains("@media print"));
            assert!(html_a.contains("<svg"));
            assert!(html_a.contains("<polyline"));
            assert!(html_a.contains("tabular-nums"));
        }
    }

    #[test]
    fn html_handles_empty_and_single_point_trend() {
        let mut empty = sample_input();
        empty.trend.clear();
        let empty_html = render_weekly_report_html(&empty, ExportLang::Zh);
        assert!(empty_html.contains("暂无历史巡检归档数据"));
        assert!(!empty_html.contains("<polyline"));

        let mut single = sample_input();
        single.trend = vec![WeeklyTrendPoint {
            date: "2026-12-24".to_string(),
            coverage_pct: 50.0,
            open_issues: 0,
        }];
        let single_html = render_weekly_report_html(&single, ExportLang::En);
        assert!(single_html.contains("<circle"));
        assert!(!single_html.contains("NaN"));
        assert!(!single_html.contains("http"));
        assert!(!single_html.contains("//"));
    }

    #[test]
    fn html_escapes_dynamic_text_against_xss() {
        let mut input = sample_input();
        input.project_name = "<script>alert(1)</script>".to_string();
        input.generated_at_utc = "2026-12-24\" onload=\"bad()".to_string();
        input.top_hub_tables = vec!["<img src=x onerror=alert(2)>".to_string()];
        input.trend = vec![WeeklyTrendPoint {
            date: "<b>bad</b>".to_string(),
            coverage_pct: 75.0,
            open_issues: 2,
        }];
        let html = render_weekly_report_html(&input, ExportLang::En);
        assert!(!html.contains("<script>"));
        assert!(!html.contains("<img "));
        assert!(!html.contains("<b>bad</b>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("&lt;img src=x onerror=alert(2)&gt;"));
        assert!(html.contains("&lt;b&gt;bad&lt;/b&gt;"));
        assert!(html.contains("&quot; onload=&quot;bad()"));
    }
}

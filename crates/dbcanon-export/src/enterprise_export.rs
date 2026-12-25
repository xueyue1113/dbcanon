use dbcanon_types::governance::{GovernanceDocument, SecurityLevel};
use dbcanon_types::{Catalog, ForeignKey, TableMeta};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogPortalColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub security_level: String,
    pub pii_category: Option<String>,
    pub comment: Option<String>,
    pub is_primary_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogPortalTable {
    pub name: String,
    pub domain: Option<String>,
    pub layer: Option<String>,
    pub owner: Option<String>,
    pub security_level: String,
    pub comment: Option<String>,
    pub row_count_hint: Option<u64>,
    pub columns: Vec<CatalogPortalColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalComplianceRow {
    pub id: String,
    pub clause: String,
    pub title: String,
    pub status: String,
    pub evidence: String,
    pub remediation: String,
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_json_for_script(json_str: &str) -> String {
    json_str
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

fn level_rank(level: &str) -> u8 {
    match SecurityLevel::parse(level) {
        Some(SecurityLevel::L1) => 1,
        Some(SecurityLevel::L2) => 2,
        Some(SecurityLevel::L3) => 3,
        Some(SecurityLevel::L4) => 4,
        None => 1,
    }
}

pub fn build_static_catalog_portal_html(
    title: &str,
    tables: &[CatalogPortalTable],
    max_level: &str,
    generated_at: &str,
) -> String {
    let cap = level_rank(max_level);
    let normalized_max = match cap {
        1 => "L1",
        2 => "L2",
        3 => "L3",
        _ => "L4",
    };

    let filtered: Vec<CatalogPortalTable> = tables
        .iter()
        .filter(|t| level_rank(&t.security_level) <= cap)
        .map(|t| {
            let mut copy = t.clone();
            copy.columns = t
                .columns
                .iter()
                .filter(|c| level_rank(&c.security_level) <= cap)
                .cloned()
                .collect();
            copy
        })
        .collect();

    let total_tables = filtered.len();
    let total_columns: usize = filtered.iter().map(|t| t.columns.len()).sum();
    let data_json =
        escape_json_for_script(&serde_json::to_string(&filtered).unwrap_or_else(|_| "[]".into()));
    let safe_title = escape_html(title);
    let safe_gen = escape_html(generated_at);

    let css = r#":root{color-scheme:light dark;--bg:#f8fafc;--card:#ffffff;--ink:#0f172a;--muted:#475569;--line:#e2e8f0;--accent:#2563eb;--accent-soft:#dbeafe;--l1:#15803d;--l2:#0369a1;--l3:#b45309;--l4:#b91c1c;--pass-bg:#dcfce7;--warn-bg:#fef3c7;--fail-bg:#fee2e2}
@media (prefers-color-scheme:dark){:root{--bg:#0b1120;--card:#111827;--ink:#f1f5f9;--muted:#94a3b8;--line:#1f2937;--accent:#60a5fa;--accent-soft:#1e3a5f;--l1:#4ade80;--l2:#38bdf8;--l3:#fbbf24;--l4:#f87171;--pass-bg:#14532d;--warn-bg:#78350f;--fail-bg:#7f1d1d}}
*{box-sizing:border-box}
body{margin:0;font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;background:var(--bg);color:var(--ink);line-height:1.5}
header{padding:16px 24px;border-bottom:1px solid var(--line);background:var(--card);display:flex;flex-wrap:wrap;gap:12px;align-items:center;justify-content:space-between}
header h1{margin:0;font-size:18px;font-weight:700}
.meta{font-size:12px;color:var(--muted)}
.layout{display:grid;grid-template-columns:300px 1fr;min-height:calc(100vh - 65px)}
@media (max-width:860px){.layout{grid-template-columns:1fr}}
aside{border-right:1px solid var(--line);background:var(--card);padding:14px;display:flex;flex-direction:column;gap:10px}
input[type=search]{width:100%;padding:8px 10px;border:1px solid var(--line);border-radius:8px;background:var(--bg);color:var(--ink);font-size:13px}
.filters{display:flex;flex-wrap:wrap;gap:6px}
.chip{border:1px solid var(--line);background:transparent;color:var(--muted);padding:4px 9px;border-radius:999px;font-size:12px;cursor:pointer}
.chip.active{background:var(--accent-soft);color:var(--accent);border-color:var(--accent);font-weight:600}
.table-list{display:flex;flex-direction:column;gap:4px;overflow:auto;max-height:calc(100vh - 190px)}
.table-item{padding:8px 10px;border-radius:8px;border:1px solid transparent;cursor:pointer;display:flex;justify-content:space-between;align-items:center;gap:8px;text-align:left;background:transparent;color:var(--ink);width:100%}
.table-item:hover,.table-item.active{background:var(--accent-soft);border-color:var(--accent)}
.table-item .name{font-size:13px;font-weight:600;word-break:break-word}
main{padding:20px 24px;overflow:auto}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:18px;margin-bottom:16px}
.badge{display:inline-block;padding:2px 8px;border-radius:999px;font-size:11px;font-weight:700;border:1px solid var(--line)}
.lvl-L1{color:var(--l1)}.lvl-L2{color:var(--l2)}.lvl-L3{color:var(--l3)}.lvl-L4{color:var(--l4)}
.owner-badge{background:var(--accent-soft);color:var(--accent);border-color:transparent}
.head-row{display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin-bottom:8px}
.head-row h2{margin:0;font-size:20px}
table{width:100%;border-collapse:collapse;font-size:13px}
th,td{padding:8px 10px;border-bottom:1px solid var(--line);text-align:left;vertical-align:top}
th{font-size:12px;color:var(--muted);font-weight:600}
.empty{color:var(--muted);padding:24px;text-align:center}
code{font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:12px}"#;

    let js = r#"const TABLES = JSON.parse(document.getElementById('portal-data').textContent);
let activeLevel = 'ALL';
let activeQuery = '';
let selectedName = TABLES.length ? TABLES[0].name : null;
const listEl = document.getElementById('table-list');
const detailEl = document.getElementById('detail');
const searchEl = document.getElementById('search');
function esc(v){return String(v ?? '').replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;');}
function filteredTables(){
  const q = activeQuery.trim().toLowerCase();
  return TABLES.filter(t => {
    if (activeLevel !== 'ALL' && t.security_level !== activeLevel) return false;
    if (!q) return true;
    if ((t.name || '').toLowerCase().includes(q)) return true;
    if ((t.comment || '').toLowerCase().includes(q)) return true;
    if ((t.owner || '').toLowerCase().includes(q)) return true;
    return (t.columns || []).some(c => (c.name || '').toLowerCase().includes(q) || (c.comment || '').toLowerCase().includes(q));
  });
}
function renderDetail(t){
  if (!t){detailEl.innerHTML = '<div class="card empty">No matching table selected.</div>'; return;}
  const tags = [
    `<span class="badge lvl-${esc(t.security_level)}">${esc(t.security_level)}</span>`,
    t.owner ? `<span class="badge owner-badge">Owner: ${esc(t.owner)}</span>` : '',
    t.domain ? `<span class="badge">${esc(t.domain)}</span>` : '',
    t.layer ? `<span class="badge">${esc(t.layer)}</span>` : ''
  ].filter(Boolean).join(' ');
  const rows = (t.columns || []).map(c => {
    const pk = c.is_primary_key ? ' <span class="badge">PK</span>' : '';
    const pii = c.pii_category ? ` <span class="badge lvl-L3">${esc(c.pii_category)}</span>` : '';
    return `<tr><td><code>${esc(c.name)}</code>${pk}</td><td><code>${esc(c.data_type)}</code></td><td>${c.nullable ? 'yes' : 'no'}</td><td><span class="badge lvl-${esc(c.security_level)}">${esc(c.security_level)}</span>${pii}</td><td>${esc(c.comment || '')}</td></tr>`;
  }).join('');
  const rowHint = t.row_count_hint != null ? `Rows: ${esc(t.row_count_hint)}` : '';
  detailEl.innerHTML = `<div class="card"><div class="head-row"><h2>${esc(t.name)}</h2>${tags}</div><p class="meta">${esc(t.comment || 'No description')} ${rowHint ? ' | ' + rowHint : ''}</p></div><div class="card"><table><thead><tr><th>Column</th><th>Type</th><th>Nullable</th><th>Security</th><th>Description</th></tr></thead><tbody>${rows || '<tr><td colspan="5" class="empty">No visible columns.</td></tr>'}</tbody></table></div>`;
}
function render(){
  const items = filteredTables();
  if (items.length && !items.some(t => t.name === selectedName)) selectedName = items[0].name;
  listEl.innerHTML = items.map(t => `<button type="button" class="table-item${t.name === selectedName ? ' active' : ''}" data-name="${esc(t.name)}"><span class="name">${esc(t.name)}</span><span class="badge lvl-${esc(t.security_level)}">${esc(t.security_level)}</span></button>`).join('') || '<div class="empty">No tables match filters.</div>';
  listEl.querySelectorAll('.table-item').forEach(btn => {
    btn.addEventListener('click', () => { selectedName = btn.getAttribute('data-name'); render(); });
  });
  renderDetail(items.find(t => t.name === selectedName) || null);
}
searchEl.addEventListener('input', e => { activeQuery = e.target.value; render(); });
document.querySelectorAll('.chip').forEach(btn => {
  btn.addEventListener('click', () => {
    document.querySelectorAll('.chip').forEach(c => c.classList.remove('active'));
    btn.classList.add('active');
    activeLevel = btn.getAttribute('data-level');
    render();
  });
});
render();"#;

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{safe_title}</title>
<style>{css}</style>
</head>
<body>
<header>
<h1>{safe_title}</h1>
<div class="meta">Max level: {normalized_max} | Tables: {total_tables} | Columns: {total_columns} | Generated: {safe_gen}</div>
</header>
<div class="layout">
<aside>
<input id="search" type="search" placeholder="Search tables, columns, owners...">
<div class="filters">
<button type="button" class="chip active" data-level="ALL">All</button>
<button type="button" class="chip" data-level="L1">L1</button>
<button type="button" class="chip" data-level="L2">L2</button>
<button type="button" class="chip" data-level="L3">L3</button>
<button type="button" class="chip" data-level="L4">L4</button>
</div>
<div id="table-list" class="table-list"></div>
</aside>
<main id="detail"></main>
</div>
<script id="portal-data" type="application/json">{data_json}</script>
<script>{js}</script>
</body>
</html>
"#
    )
}

pub fn export_compliance_report_html(
    pack_name: &str,
    coverage_pct: u32,
    controls: &[PortalComplianceRow],
    sha256_manifest: &str,
) -> String {
    let safe_pack = escape_html(pack_name);
    let safe_manifest = escape_html(sha256_manifest);
    let pass_count = controls
        .iter()
        .filter(|c| c.status.eq_ignore_ascii_case("pass"))
        .count();
    let partial_count = controls
        .iter()
        .filter(|c| c.status.eq_ignore_ascii_case("partial"))
        .count();
    let fail_count = controls
        .iter()
        .filter(|c| c.status.eq_ignore_ascii_case("fail"))
        .count();

    let rows_html: String = controls
        .iter()
        .map(|c| {
            let status_class = match c.status.to_ascii_lowercase().as_str() {
                "pass" => "status-pass",
                "partial" => "status-partial",
                _ => "status-fail",
            };
            format!(
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td><span class=\"pill {}\">{}</span></td><td>{}</td><td>{}</td></tr>",
                escape_html(&c.id),
                escape_html(&c.clause),
                escape_html(&c.title),
                status_class,
                escape_html(&c.status),
                escape_html(&c.evidence),
                escape_html(&c.remediation),
            )
        })
        .collect();

    let css = r#":root{color-scheme:light dark;--bg:#f8fafc;--card:#ffffff;--ink:#0f172a;--muted:#475569;--line:#e2e8f0;--pass:#166534;--pass-bg:#dcfce7;--partial:#92400e;--partial-bg:#fef3c7;--fail:#991b1b;--fail-bg:#fee2e2}
@media (prefers-color-scheme:dark){:root{--bg:#0b1120;--card:#111827;--ink:#f1f5f9;--muted:#94a3b8;--line:#1f2937;--pass:#86efac;--pass-bg:#14532d;--partial:#fde68a;--partial-bg:#78350f;--fail:#fca5a5;--fail-bg:#7f1d1d}}
*{box-sizing:border-box}
body{margin:0;padding:24px;font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;background:var(--bg);color:var(--ink);line-height:1.5}
.container{max-width:1180px;margin:0 auto}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:18px;margin-bottom:16px}
h1{margin:0 0 6px 0;font-size:22px}
h2{margin:0 0 10px 0;font-size:16px}
.stats{display:flex;flex-wrap:wrap;gap:12px;margin-top:10px}
.stat{padding:8px 12px;border:1px solid var(--line);border-radius:8px;font-size:13px}
table{width:100%;border-collapse:collapse;font-size:13px}
th,td{padding:8px 10px;border-bottom:1px solid var(--line);text-align:left;vertical-align:top}
th{color:var(--muted);font-size:12px}
.pill{display:inline-block;padding:2px 8px;border-radius:999px;font-size:11px;font-weight:700;text-transform:uppercase}
.status-pass{color:var(--pass);background:var(--pass-bg)}
.status-partial{color:var(--partial);background:var(--partial-bg)}
.status-fail{color:var(--fail);background:var(--fail-bg)}
pre{margin:0;padding:12px;border-radius:8px;border:1px solid var(--line);background:var(--bg);overflow:auto;font-size:12px}"#;

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{safe_pack} Compliance Report</title>
<style>{css}</style>
</head>
<body>
<div class="container">
<div class="card">
<h1>{safe_pack} Compliance Report</h1>
<div class="stats">
<div class="stat"><strong>Coverage:</strong> {coverage_pct}%</div>
<div class="stat"><strong>Pass:</strong> {pass_count}</div>
<div class="stat"><strong>Partial:</strong> {partial_count}</div>
<div class="stat"><strong>Fail:</strong> {fail_count}</div>
</div>
</div>
<div class="card">
<h2>Controls</h2>
<table>
<thead><tr><th>ID</th><th>Clause</th><th>Title</th><th>Status</th><th>Evidence</th><th>Remediation</th></tr></thead>
<tbody>{rows_html}</tbody>
</table>
</div>
<div class="card">
<h2>SHA-256 Manifest</h2>
<pre>{safe_manifest}</pre>
</div>
</div>
</body>
</html>
"#
    )
}

pub fn export_openmetadata_json(catalog: &Catalog, gov: &GovernanceDocument) -> String {
    let mut tables_json = Vec::with_capacity(catalog.tables.len());
    for table in &catalog.tables {
        let tbl_gov = gov
            .tables
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&table.name))
            .map(|(_, v)| v);

        let mut tags = Vec::new();
        if let Some(tg) = tbl_gov {
            if let Some(level) = tg.security_level {
                tags.push(json!({
                    "tagFQN": format!("Security.{}", level.as_str()),
                    "source": "Classification"
                }));
            }
            for tag in &tg.tags {
                tags.push(json!({
                    "tagFQN": tag,
                    "source": "Classification"
                }));
            }
        }

        let columns_json: Vec<Value> = table
            .columns
            .iter()
            .map(|col| {
                let col_gov = tbl_gov.and_then(|tg| {
                    tg.columns
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&col.name))
                        .map(|(_, v)| v)
                });
                let mut col_tags = Vec::new();
                if let Some(cg) = col_gov {
                    if let Some(level) = cg.security_level {
                        col_tags.push(json!({
                            "tagFQN": format!("Security.{}", level.as_str()),
                            "source": "Classification"
                        }));
                    }
                    if let Some(pii) = &cg.pii_category {
                        col_tags.push(json!({
                            "tagFQN": format!("PII.{}", pii.as_str()),
                            "source": "Classification"
                        }));
                    }
                }
                let constraint = if col.primary_key {
                    "PRIMARY_KEY"
                } else if !col.nullable {
                    "NOT_NULL"
                } else {
                    "NULL"
                };
                json!({
                    "name": col.name,
                    "dataType": col.data_type,
                    "constraint": constraint,
                    "description": col.comment.clone().unwrap_or_default(),
                    "tags": col_tags
                })
            })
            .collect();

        let owner = tbl_gov.and_then(|tg| tg.owner.clone()).map(|o| {
            json!({
                "name": o,
                "type": "user"
            })
        });

        tables_json.push(json!({
            "name": table.name,
            "fullyQualifiedName": table.name,
            "description": table.comment.clone().unwrap_or_default(),
            "owner": owner,
            "tags": tags,
            "columns": columns_json
        }));
    }

    let doc = json!({
        "metadataSchema": "openmetadata-table-entity-v1",
        "source": "dbcanon",
        "tables": tables_json
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".into())
}

pub fn export_dw_blueprint_md(
    title: &str,
    summary: &str,
    layers: &[(&str, usize)],
    finops_rows: &[(&str, usize, usize)],
    violations: &[String],
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("# {title}"));
    lines.push(String::new());
    lines.push(summary.to_string());
    lines.push(String::new());
    lines.push("## Layer Distribution".to_string());
    lines.push(String::new());
    lines.push("| Layer | Tables |".to_string());
    lines.push("| --- | ---: |".to_string());
    if layers.is_empty() {
        lines.push("| none | 0 |".to_string());
    } else {
        for (layer, count) in layers {
            lines.push(format!("| {layer} | {count} |"));
        }
    }
    lines.push(String::new());
    lines.push("## FinOps Attribution".to_string());
    lines.push(String::new());
    lines.push("| Bucket | Tables | Columns |".to_string());
    lines.push("| --- | ---: | ---: |".to_string());
    if finops_rows.is_empty() {
        lines.push("| none | 0 | 0 |".to_string());
    } else {
        for (bucket, table_count, col_count) in finops_rows {
            lines.push(format!("| {bucket} | {table_count} | {col_count} |"));
        }
    }
    lines.push(String::new());
    lines.push("## Violations".to_string());
    lines.push(String::new());
    if violations.is_empty() {
        lines.push("- None".to_string());
    } else {
        for v in violations {
            lines.push(format!("- {v}"));
        }
    }
    lines.join("\n") + "\n"
}

fn plantuml_ident(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        "entity".to_string()
    } else {
        out
    }
}

pub fn export_plantuml_er(tables: &[TableMeta], foreign_keys: &[ForeignKey]) -> String {
    let mut lines = vec![
        "@startuml".to_string(),
        "hide circle".to_string(),
        "skinparam linetype ortho".to_string(),
        String::new(),
    ];

    for table in tables {
        let entity_id = plantuml_ident(&table.name);
        lines.push(format!("entity \"{}\" as {entity_id} {{", table.name));
        let mut pks = Vec::new();
        let mut others = Vec::new();
        for col in &table.columns {
            if col.primary_key {
                pks.push(col);
            } else {
                others.push(col);
            }
        }
        for col in &pks {
            lines.push(format!("  * {} : {} <<PK>>", col.name, col.data_type));
        }
        if !pks.is_empty() && !others.is_empty() {
            lines.push("  --".to_string());
        }
        for col in others {
            let marker = if col.nullable { " " } else { "*" };
            lines.push(format!("  {marker} {} : {}", col.name, col.data_type));
        }
        lines.push("}".to_string());
        lines.push(String::new());
    }

    for fk in foreign_keys {
        let from_id = plantuml_ident(&fk.from_table);
        let to_id = plantuml_ident(&fk.to_table);
        let label = format!(
            "{} -> {}",
            fk.from_columns.join(","),
            fk.to_columns.join(",")
        );
        lines.push(format!("{from_id} }}o--|| {to_id} : {label}"));
    }

    lines.push("@enduml".to_string());
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::governance::{ColumnGovernance, PiiCategory, TableGovernance};
    use dbcanon_types::ColumnMeta;

    #[test]
    fn static_portal_filters_levels_and_has_no_comments() {
        let tables = vec![
            CatalogPortalTable {
                name: "dim_user".into(),
                domain: Some("core".into()),
                layer: Some("dim".into()),
                owner: Some("alice".into()),
                security_level: "L2".into(),
                comment: Some("User master".into()),
                row_count_hint: Some(100),
                columns: vec![
                    CatalogPortalColumn {
                        name: "id".into(),
                        data_type: "bigint".into(),
                        nullable: false,
                        security_level: "L1".into(),
                        pii_category: None,
                        comment: Some("PK".into()),
                        is_primary_key: true,
                    },
                    CatalogPortalColumn {
                        name: "phone".into(),
                        data_type: "varchar".into(),
                        nullable: true,
                        security_level: "L3".into(),
                        pii_category: Some("phone".into()),
                        comment: Some("Phone".into()),
                        is_primary_key: false,
                    },
                ],
            },
            CatalogPortalTable {
                name: "sec_secrets".into(),
                domain: Some("sec".into()),
                layer: Some("ods".into()),
                owner: Some("secops".into()),
                security_level: "L4".into(),
                comment: Some("Restricted".into()),
                row_count_hint: None,
                columns: vec![],
            },
        ];

        let html = build_static_catalog_portal_html("Demo Portal", &tables, "L2", "2026-01-01");
        assert!(html.contains("dim_user"));
        assert!(!html.contains("sec_secrets"));
        assert!(!html.contains("phone"));
        assert!(!html.contains("<!--"));
        assert!(!html.contains("/*"));
        assert!(!html.contains("//"));
    }

    #[test]
    fn compliance_report_html_renders_counts_and_escapes() {
        let controls = vec![
            PortalComplianceRow {
                id: "C1".into(),
                clause: "Art.1".into(),
                title: "Encryption <TLS>".into(),
                status: "pass".into(),
                evidence: "ok".into(),
                remediation: "".into(),
            },
            PortalComplianceRow {
                id: "C2".into(),
                clause: "Art.2".into(),
                title: "Masking".into(),
                status: "fail".into(),
                evidence: "missing".into(),
                remediation: "add mask".into(),
            },
        ];
        let html = export_compliance_report_html("PIPL", 50, &controls, "abc  file.json");
        assert!(html.contains("50%"));
        assert!(html.contains("Encryption &lt;TLS&gt;"));
        assert!(html.contains("abc  file.json"));
        assert!(!html.contains("<!--"));
        assert!(!html.contains("/*"));
    }

    #[test]
    fn openmetadata_blueprint_and_plantuml_exports_work() {
        let tbl = TableMeta {
            name: "orders".into(),
            kind: "table".into(),
            comment: Some("Orders fact".into()),
            columns: vec![
                ColumnMeta {
                    name: "id".into(),
                    data_type: "bigint".into(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "phone".into(),
                    data_type: "varchar(32)".into(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        };

        let mut catalog = Catalog::default();
        catalog.tables.push(tbl.clone());

        let mut gov = GovernanceDocument::default();
        let mut tg = TableGovernance {
            owner: Some("data_team".into()),
            security_level: Some(SecurityLevel::L3),
            ..TableGovernance::default()
        };
        tg.columns.insert(
            "phone".into(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L3),
                pii_category: Some(PiiCategory::Phone),
                ..ColumnGovernance::default()
            },
        );
        gov.tables.insert("orders".into(), tg);

        let om = export_openmetadata_json(&catalog, &gov);
        assert!(om.contains("openmetadata-table-entity-v1"));
        assert!(om.contains("PII.phone"));

        let bp = export_dw_blueprint_md(
            "DW Blueprint",
            "Overview",
            &[("ods", 2), ("dwd", 1)],
            &[("core", 3, 25)],
            &["cycle detected".into()],
        );
        assert!(bp.contains("# DW Blueprint"));
        assert!(bp.contains("| ods | 2 |"));
        assert!(bp.contains("cycle detected"));

        let fk = ForeignKey {
            name: Some("fk_user".into()),
            from_table: "orders".into(),
            from_columns: vec!["user_id".into()],
            to_table: "users".into(),
            to_columns: vec!["id".into()],
        };
        let puml = export_plantuml_er(&[tbl], &[fk]);
        assert!(puml.contains("@startuml"));
        assert!(puml.contains("orders }o--|| users"));
        assert!(puml.contains("@enduml"));
    }
}

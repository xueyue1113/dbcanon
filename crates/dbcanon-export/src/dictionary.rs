use std::collections::BTreeMap;

use dbcanon_types::assets::is_temporary_object;
use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument, MaskPolicy, PiiState,
};
use dbcanon_types::{AssetStatus, ExportLang, ScanSnapshot};
use serde::Serialize;

use crate::analyst::{analyze_table, classify_join_cardinality};
use crate::impact::{DownstreamReport, CONSUMER_SQL_FILE, CONSUMER_VIEW};
use crate::presets::{
    infer_layer, redact_sql_literals, sanitize_business_text, sanitize_sample_value, ExportAudience,
};
use crate::registry::RegistryDocument;
use crate::relations::{
    build_relations, relations_for_table, ForeignKey, RELATION_FOREIGN_KEY, RELATION_SAME_NAME,
    RELATION_VIEW_DEPENDENCY,
};

pub const DICTIONARY_FILE: &str = "dictionary.html";
pub const ENUM_DISTINCT_LIMIT: u64 = 20;
const ISSUE_RESOLUTION: &str = "issue_resolution";

pub struct DictionaryOptions<'a> {
    pub lang: ExportLang,
    pub generated_at: &'a str,
    pub source_label: &'a str,
}

#[derive(Serialize)]
struct EnumCountNode {
    v: String,
    c: u64,
}

#[derive(Serialize)]
struct ProfileNode {
    nr: Option<f64>,
    dc: Option<u64>,
    ev: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mv: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ec: Vec<EnumCountNode>,
}

#[derive(Serialize)]
struct AlertNode {
    c: String,
    s: String,
    d: String,
}

#[derive(Serialize)]
struct FilterHintNode {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sd: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    st: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tn: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tm: Vec<String>,
}

#[derive(Serialize)]
struct SqlSnippetNode {
    pv: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jn: Option<String>,
}

#[derive(Serialize)]
struct ColumnNode {
    n: String,
    t: String,
    nu: bool,
    pk: bool,
    uq: bool,
    c: Option<String>,
    src: Option<String>,
    st: &'static str,
    cp: Option<String>,
    p: Option<ProfileNode>,
    iss: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sec: Option<&'static str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pii: Option<&'static str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mask: Option<&'static str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    al: Vec<AlertNode>,
}

#[derive(Serialize)]
struct RelNode {
    to: usize,
    column: String,
    kind: &'static str,
    shared: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card: Option<&'static str>,
    #[serde(default)]
    fo: bool,
}

#[derive(Serialize)]
struct UseNode {
    c: String,
    k: &'static str,
    f: Option<String>,
    l: usize,
}

#[derive(Serialize)]
struct DcolNode {
    column: String,
    uses: Vec<usize>,
}

#[derive(Serialize)]
struct TableNode {
    n: String,
    k: &'static str,
    c: Option<String>,
    tmp: bool,
    cs: Vec<ColumnNode>,
    iss: Vec<usize>,
    rel: Vec<RelNode>,
    omitted: usize,
    down: Vec<UseNode>,
    dcols: Vec<DcolNode>,
    pp: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sec: Option<&'static str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dom: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ly: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    up: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dn: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fh: Option<FilterHintNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    al: Vec<AlertNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sq: Option<SqlSnippetNode>,
}

#[derive(Serialize)]
struct IssueNode {
    id: String,
    k: String,
    sev: String,
    sub: String,
    res: Option<String>,
}

#[derive(Serialize)]
struct Flags {
    fk: bool,
    ds: bool,
    part: usize,
    fail: usize,
    reg: bool,
}

#[derive(Serialize)]
struct Counts {
    t: usize,
    v: usize,
    f: usize,
    m: usize,
    mc: usize,
    mcv: usize,
    i: usize,
    #[serde(default)]
    al: usize,
}

#[derive(Serialize)]
struct Data {
    lang: &'static str,
    aud: &'static str,
    bn: &'static str,
    bv: &'static str,
    bm: &'static str,
    generated_at: String,
    source_label: String,
    counts: Counts,
    flags: Flags,
    tables: Vec<TableNode>,
    issues: Vec<IssueNode>,
}

pub fn render_dictionary_html(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    options: DictionaryOptions,
) -> String {
    render_dictionary_html_with_options(
        snapshot,
        registry,
        downstream,
        foreign_keys,
        None,
        options,
        ExportAudience::Full,
    )
}

pub fn render_dictionary_html_with_governance(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: DictionaryOptions,
) -> String {
    render_dictionary_html_with_options(
        snapshot,
        registry,
        downstream,
        foreign_keys,
        governance,
        options,
        ExportAudience::Full,
    )
}

pub fn render_dictionary_html_with_options(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: DictionaryOptions,
    audience: ExportAudience,
) -> String {
    let data = build_data(
        snapshot,
        registry,
        downstream,
        foreign_keys,
        governance,
        &options,
        audience,
    );
    let json = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_string());
    let json = json.replace('<', "\\u003c");
    let zh = options.lang == ExportLang::Zh;
    let html_lang = if zh { "zh-CN" } else { "en" };
    let title = if zh {
        "离线数据字典"
    } else {
        "Offline Data Dictionary"
    };
    let noscript = if zh {
        "这份字典的搜索、关联图和复制功能需要浏览器启用脚本；字段与注释均在本文件内，不会联网。"
    } else {
        "Search, relation graphs and copy need scripts enabled in the browser. Everything is inside this file and nothing is loaded from the network."
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"{html_lang}\" data-accent=\"emerald\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<meta name=\"color-scheme\" content=\"light dark\"><title>{title}</title>\
<style>{brand_style}{style}</style></head><body>\
<div id=\"app\"></div>\
<script type=\"application/json\" id=\"dbcanon-data\">{json}</script>\
<script>{script}</script>\
<noscript><p class=\"noscript\">{noscript}</p></noscript>\
</body></html>\n",
        style = super::dictionary_style::STYLE,
        brand_style = crate::brand::BRAND_STYLE,
        script = super::dictionary_script::SCRIPT,
    )
}

fn build_data(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: &DictionaryOptions,
    audience: ExportAudience,
) -> Data {
    let relations = build_relations(&snapshot.catalog, downstream, foreign_keys);
    let biz_safe = audience.is_business_safe();
    let positions: BTreeMap<String, usize> = snapshot
        .catalog
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.name.to_ascii_lowercase(), index))
        .collect();
    let mut concept_names: BTreeMap<String, String> = BTreeMap::new();
    let mut mappings: BTreeMap<(String, String), &dbcanon_types::FieldMapping> = BTreeMap::new();
    if let Some(registry) = registry {
        for concept in &registry.concepts {
            concept_names
                .entry(concept.id.clone())
                .or_insert_with(|| concept.name.clone());
        }
        for mapping in &registry.field_mappings {
            mappings.insert(
                (
                    mapping.field.table.to_ascii_lowercase(),
                    mapping.field.column.to_ascii_lowercase(),
                ),
                mapping,
            );
        }
    }
    let mut column_issues: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    let mut issues = Vec::new();
    if let Some(registry) = registry {
        for (index, issue) in registry.issues.iter().enumerate() {
            let resolution = issue
                .evidence
                .iter()
                .find(|entry| entry.kind == ISSUE_RESOLUTION)
                .map(|entry| entry.summary.clone());
            let subject = issue
                .evidence
                .first()
                .map(|entry| entry.summary.clone())
                .unwrap_or_default();
            issues.push(IssueNode {
                id: issue.id.clone(),
                k: issue.kind.clone(),
                sev: issue.severity.clone(),
                sub: subject,
                res: resolution,
            });
            for token in crate::remediation::issue_field_refs(issue) {
                let key = (token.0.to_ascii_lowercase(), token.1.to_ascii_lowercase());
                if positions.contains_key(&key.0) && column_exists(snapshot, &key) {
                    column_issues.entry(key).or_default().push(index);
                }
            }
        }
    }
    let mut counts = Counts {
        t: 0,
        v: 0,
        f: 0,
        m: 0,
        mc: 0,
        mcv: 0,
        i: issues.len(),
        al: 0,
    };
    let mut tables = Vec::with_capacity(snapshot.catalog.tables.len());
    for table in &snapshot.catalog.tables {
        let view = table.kind.eq_ignore_ascii_case("view");
        if view {
            counts.v += 1;
        } else {
            counts.t += 1;
        }
        let profile = snapshot
            .profiles
            .iter()
            .find(|entry| entry.table == table.name);
        let profile_pending = profile.is_none_or(|profile| {
            profile.columns.is_empty() || profile.unavailable_reason.is_some()
        });
        let insights = analyze_table(
            table,
            profile,
            &snapshot.catalog.foreign_keys.constraints,
            governance,
        );
        if !insights.alerts.is_empty() {
            counts.al += 1;
        }
        let mut columns = Vec::with_capacity(table.columns.len());
        for column in &table.columns {
            counts.f += 1;
            let missing = column
                .comment
                .as_deref()
                .is_none_or(|value| value.trim().is_empty());
            if missing {
                counts.m += 1;
            }
            let key = (
                table.name.to_ascii_lowercase(),
                column.name.to_ascii_lowercase(),
            );
            let mapping = mappings.get(&key);
            let mut issue_list = column_issues.get(&key).cloned().unwrap_or_default();
            issue_list.sort_unstable();
            issue_list.dedup();
            let col_gov = governance
                .map(|doc| resolve_column_governance(&table.name, &column.name, Some(doc)));
            let col_sec = col_gov
                .as_ref()
                .and_then(|eff| eff.security_level.map(|lvl| lvl.as_str()));
            let col_pii = col_gov.as_ref().and_then(|eff| match eff.pii_state {
                Some(PiiState::Confirmed) => Some("confirmed"),
                Some(PiiState::Suspected) => Some("suspected"),
                _ => None,
            });
            let col_mask = col_gov.as_ref().and_then(|eff| {
                (eff.mask_policy != MaskPolicy::None).then_some(eff.mask_policy.as_str())
            });
            columns.push(ColumnNode {
                n: column.name.clone(),
                t: column.data_type.clone(),
                nu: column.nullable,
                pk: column.primary_key,
                uq: column.unique,
                c: column.comment.as_deref().map(|val| {
                    if biz_safe {
                        sanitize_business_text(val)
                    } else {
                        val.to_string()
                    }
                }),
                src: column.comment_source.clone(),
                st: mapping
                    .map(|mapping| status_code(mapping.status))
                    .unwrap_or(""),
                cp: mapping
                    .and_then(|mapping| mapping.concept_id.as_deref())
                    .and_then(|id| concept_names.get(id))
                    .cloned(),
                p: profile
                    .and_then(|profile| {
                        profile
                            .columns
                            .iter()
                            .find(|entry| entry.column == column.name)
                    })
                    .map(|entry| {
                        let ev: Vec<String> = if entry
                            .distinct_count
                            .is_some_and(|count| count <= ENUM_DISTINCT_LIMIT)
                        {
                            entry
                                .masked_common_values
                                .iter()
                                .filter_map(|val| {
                                    sanitize_sample_value(
                                        &column.name,
                                        val,
                                        col_gov.as_ref(),
                                        audience,
                                    )
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let mv: Vec<String> = if ev.is_empty() {
                            entry
                                .masked_common_values
                                .iter()
                                .take(6)
                                .filter_map(|val| {
                                    sanitize_sample_value(
                                        &column.name,
                                        val,
                                        col_gov.as_ref(),
                                        audience,
                                    )
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let mut sorted_enums = entry.enum_values.clone();
                        sorted_enums.sort_by(|a, b| {
                            b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value))
                        });
                        let ec = sorted_enums
                            .into_iter()
                            .take(12)
                            .filter_map(|item| {
                                sanitize_sample_value(
                                    &column.name,
                                    &item.value,
                                    col_gov.as_ref(),
                                    audience,
                                )
                                .map(|v| EnumCountNode { v, c: item.count })
                            })
                            .collect();
                        ProfileNode {
                            nr: entry.null_ratio,
                            dc: entry.distinct_count,
                            ev,
                            min: entry
                                .min_value
                                .as_deref()
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .and_then(|val| {
                                    sanitize_sample_value(
                                        &column.name,
                                        val,
                                        col_gov.as_ref(),
                                        audience,
                                    )
                                }),
                            max: entry
                                .max_value
                                .as_deref()
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .and_then(|val| {
                                    sanitize_sample_value(
                                        &column.name,
                                        val,
                                        col_gov.as_ref(),
                                        audience,
                                    )
                                }),
                            mv,
                            ec,
                        }
                    }),
                iss: issue_list,
                sec: col_sec,
                pii: col_pii,
                mask: col_mask,
                al: insights
                    .alerts
                    .iter()
                    .filter(|a| a.column.as_deref() == Some(column.name.as_str()))
                    .map(|a| AlertNode {
                        c: a.code.clone(),
                        s: a.severity.clone(),
                        d: a.detail.clone(),
                    })
                    .collect(),
            });
        }
        if table
            .comment
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            if view {
                counts.mcv += 1;
            } else {
                counts.mc += 1;
            }
        }
        let mut table_issues: Vec<usize> = columns
            .iter()
            .flat_map(|column| column.iss.iter().copied())
            .collect();
        table_issues.sort_unstable();
        table_issues.dedup();
        let relation_list = relations_for_table(&relations, &table.name);
        let mut rel = Vec::new();
        for relation in &relation_list {
            let other = if relation.left.eq_ignore_ascii_case(&table.name) {
                &relation.right
            } else {
                &relation.left
            };
            let Some(target) = positions.get(&other.to_ascii_lowercase()) else {
                continue;
            };
            let other_table = &snapshot.catalog.tables[*target];
            let (card, fo) =
                classify_join_cardinality(table, &relation.column, other_table, &relation.column);
            rel.push(RelNode {
                to: *target,
                column: relation.column.clone(),
                kind: relation_kind(&relation.kind),
                shared: relation.shared_columns,
                card: Some(card),
                fo,
            });
        }
        let mut down = Vec::new();
        let mut dcols = Vec::new();
        if let Some(entry) =
            downstream.and_then(|report| crate::impact::table_downstream(report, &table.name))
        {
            for reference in &entry.uses {
                down.push(UseNode {
                    c: reference.consumer.clone(),
                    k: consumer_kind(&reference.kind),
                    f: reference.file.clone(),
                    l: reference.line,
                });
            }
            for column in &entry.columns {
                let uses = column
                    .uses
                    .iter()
                    .filter_map(|reference| {
                        entry
                            .uses
                            .iter()
                            .position(|candidate| candidate == reference)
                    })
                    .collect::<Vec<_>>();
                if !uses.is_empty() {
                    dcols.push(DcolNode {
                        column: column.column.clone(),
                        uses,
                    });
                }
            }
        }
        let mut up_nodes: Vec<usize> = Vec::new();
        let mut dn_nodes: Vec<usize> = Vec::new();
        for fk in foreign_keys {
            if fk.table.eq_ignore_ascii_case(&table.name) {
                if let Some(&idx) = positions.get(&fk.ref_table.to_ascii_lowercase()) {
                    if idx != positions[&table.name.to_ascii_lowercase()]
                        && !up_nodes.contains(&idx)
                    {
                        up_nodes.push(idx);
                    }
                }
            }
            if fk.ref_table.eq_ignore_ascii_case(&table.name) {
                if let Some(&idx) = positions.get(&fk.table.to_ascii_lowercase()) {
                    if idx != positions[&table.name.to_ascii_lowercase()]
                        && !dn_nodes.contains(&idx)
                    {
                        dn_nodes.push(idx);
                    }
                }
            }
        }
        if let Some(ds_report) = downstream {
            for item in &ds_report.tables {
                if item
                    .uses
                    .iter()
                    .any(|u| u.consumer.eq_ignore_ascii_case(&table.name))
                {
                    if let Some(&idx) = positions.get(&item.table.to_ascii_lowercase()) {
                        if idx != positions[&table.name.to_ascii_lowercase()]
                            && !up_nodes.contains(&idx)
                        {
                            up_nodes.push(idx);
                        }
                    }
                }
            }
        }
        for u in &down {
            if let Some(&idx) = positions.get(&u.c.to_ascii_lowercase()) {
                if idx != positions[&table.name.to_ascii_lowercase()] && !dn_nodes.contains(&idx) {
                    dn_nodes.push(idx);
                }
            }
        }
        up_nodes.sort_unstable();
        dn_nodes.sort_unstable();
        tables.push(TableNode {
            n: table.name.clone(),
            k: if view { "view" } else { "table" },
            c: table.comment.as_deref().map(|val| {
                if biz_safe {
                    sanitize_business_text(val)
                } else {
                    val.to_string()
                }
            }),
            tmp: !view && is_temporary_object(&table.name),
            cs: columns,
            iss: table_issues,
            rel,
            omitted: relations.omitted.get(&table.name).copied().unwrap_or(0),
            down,
            dcols,
            pp: profile_pending,
            sec: governance
                .and_then(|doc| {
                    let col_names: Vec<&str> =
                        table.columns.iter().map(|c| c.name.as_str()).collect();
                    effective_table_security_level(&table.name, &col_names, Some(doc))
                })
                .map(|lvl| lvl.as_str()),
            owner: governance
                .and_then(|doc| lookup_table_governance(doc, &table.name))
                .and_then(|entry| entry.owner.clone())
                .filter(|v| !v.trim().is_empty()),
            dom: governance
                .and_then(|doc| lookup_table_governance(doc, &table.name))
                .and_then(|entry| entry.domain.clone())
                .filter(|v| !v.trim().is_empty()),
            ly: infer_layer(&table.name),
            up: up_nodes,
            dn: dn_nodes,
            role: Some(insights.role),
            grain: Some(insights.grain),
            fh: (!insights.filter_hints.is_empty()).then_some(FilterHintNode {
                sd: insights.filter_hints.soft_delete,
                st: insights.filter_hints.status_cols,
                tn: insights.filter_hints.tenant_cols,
                tm: insights.filter_hints.time_cols,
            }),
            al: insights
                .alerts
                .into_iter()
                .map(|a| AlertNode {
                    c: a.code,
                    s: a.severity,
                    d: if biz_safe {
                        sanitize_business_text(&a.detail)
                    } else {
                        a.detail
                    },
                })
                .collect(),
            sq: Some(SqlSnippetNode {
                pv: if biz_safe {
                    redact_sql_literals(&sanitize_business_text(&insights.snippets.preview))
                } else {
                    insights.snippets.preview
                },
                kp: insights.snippets.kpi_agg.map(|s| {
                    if biz_safe {
                        redact_sql_literals(&sanitize_business_text(&s))
                    } else {
                        s
                    }
                }),
                jn: insights.snippets.join_starter.map(|s| {
                    if biz_safe {
                        redact_sql_literals(&sanitize_business_text(&s))
                    } else {
                        s
                    }
                }),
            }),
        });
    }
    Data {
        lang: options.lang.as_str(),
        aud: audience.as_str(),
        bn: crate::brand::PRODUCT_NAME,
        bv: crate::brand::PRODUCT_VERSION,
        bm: crate::brand::MARK,
        generated_at: options.generated_at.to_string(),
        source_label: if biz_safe {
            sanitize_business_text(options.source_label)
        } else {
            options.source_label.to_string()
        },
        counts,
        flags: Flags {
            fk: foreign_keys.iter().any(|key| {
                positions.contains_key(&key.table.to_ascii_lowercase())
                    && positions.contains_key(&key.ref_table.to_ascii_lowercase())
            }),
            ds: downstream.is_some(),
            part: downstream
                .map(|report| report.partial_statements)
                .unwrap_or(0),
            fail: downstream.map(|report| report.failures.len()).unwrap_or(0),
            reg: registry.is_some(),
        },
        tables,
        issues,
    }
}

fn relation_kind(kind: &str) -> &'static str {
    match kind {
        RELATION_FOREIGN_KEY => RELATION_FOREIGN_KEY,
        RELATION_VIEW_DEPENDENCY => RELATION_VIEW_DEPENDENCY,
        _ => RELATION_SAME_NAME,
    }
}

fn consumer_kind(kind: &str) -> &'static str {
    match kind {
        CONSUMER_VIEW => CONSUMER_VIEW,
        CONSUMER_SQL_FILE => CONSUMER_SQL_FILE,
        _ => "routine",
    }
}

fn status_code(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Pending => "pending",
        AssetStatus::Conflict => "conflict",
    }
}

fn column_exists(snapshot: &ScanSnapshot, key: &(String, String)) -> bool {
    snapshot.catalog.tables.iter().any(|table| {
        table.name.to_ascii_lowercase() == key.0
            && table
                .columns
                .iter()
                .any(|column| column.name.to_ascii_lowercase() == key.1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnProfile, Evidence, FieldMapping, TableProfile};

    fn column(name: &str, comment: Option<&str>) -> dbcanon_types::ColumnMeta {
        dbcanon_types::ColumnMeta {
            name: name.to_string(),
            data_type: "varchar".to_string(),
            nullable: true,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn table(
        name: &str,
        kind: &str,
        comment: Option<&str>,
        columns: &[dbcanon_types::ColumnMeta],
    ) -> dbcanon_types::TableMeta {
        dbcanon_types::TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: comment.map(str::to_string),
            columns: columns.to_vec(),
        }
    }

    fn snapshot(with_profile: bool) -> ScanSnapshot {
        ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    table(
                        "orders",
                        "table",
                        Some("订单"),
                        &[
                            column("order_id", Some("订单号")),
                            column("shop_id", None),
                            column("amount", None),
                        ],
                    ),
                    table(
                        "dim_shop",
                        "table",
                        None,
                        &[column("shop_id", Some("门店"))],
                    ),
                    table("v_sales", "view", None, &[column("amount", None)]),
                    table(
                        "tmp_orders_copy",
                        "table",
                        None,
                        &[column("order_id", None)],
                    ),
                ],
            },
            routines: Vec::new(),
            profiles: if with_profile {
                vec![TableProfile {
                    table: "orders".to_string(),
                    unavailable_reason: None,
                    columns: vec![
                        ColumnProfile {
                            enum_values: Vec::new(),
                            column: "amount".into(),
                            null_ratio: Some(0.25),
                            distinct_count: Some(1200),
                            min_value: None,
                            max_value: None,
                            masked_common_values: vec![],
                        },
                        ColumnProfile {
                            enum_values: Vec::new(),
                            column: "shop_id".into(),
                            null_ratio: Some(0.0),
                            distinct_count: Some(3),
                            min_value: None,
                            max_value: None,
                            masked_common_values: vec!["A1".into(), "B2".into()],
                        },
                    ],
                }]
            } else {
                Vec::new()
            },
        }
    }

    fn registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: crate::registry::SCHEMA_VERSION.to_string(),
            concepts: vec![dbcanon_types::Concept {
                id: "c_order".to_string(),
                name: "订单号".to_string(),
                kind: "code".to_string(),
                entity: None,
                definition: None,
                aliases: Vec::new(),
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            field_mappings: vec![FieldMapping {
                field: dbcanon_types::ColumnRef {
                    table: "orders".to_string(),
                    column: "order_id".to_string(),
                },
                concept_id: Some("c_order".to_string()),
                status: AssetStatus::Confirmed,
                confidence: None,
                evidence: Vec::new(),
                draft: None,
                updated_at: None,
                updated_by: None,
            }],
            metrics: Vec::new(),
            issues: vec![dbcanon_types::Issue {
                id: "issue_1".to_string(),
                kind: "same_name_different_meaning".to_string(),
                severity: "medium".to_string(),
                evidence: vec![Evidence {
                    kind: "field_pair".to_string(),
                    summary: "orders.shop_id（门店） ↔ dim_shop.shop_id（编号）".to_string(),
                    source: Some("orders.shop_id".to_string()),
                    score: None,
                    data_verified: false,
                }],
                status: AssetStatus::Conflict,
                source: None,
            }],
            sources: Vec::new(),
            coverage: Default::default(),
        }
    }

    fn options(lang: ExportLang) -> DictionaryOptions<'static> {
        DictionaryOptions {
            lang,
            generated_at: "2026-12-11T00:00:00Z",
            source_label: "snapshot.json",
        }
    }

    #[test]
    fn counts_separate_missing_table_comments_from_views() {
        let html = render_dictionary_html(
            &snapshot(false),
            Some(&registry()),
            None,
            &[],
            options(ExportLang::Zh),
        );
        let json = html
            .split("id=\"dbcanon-data\">")
            .nth(1)
            .unwrap()
            .split("</script>")
            .next()
            .unwrap();
        let data: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(data["counts"]["t"], 3);
        assert_eq!(data["counts"]["v"], 1);
        assert_eq!(data["counts"]["f"], 6);
        assert_eq!(data["counts"]["mc"], 2);
        assert_eq!(data["counts"]["mcv"], 1);
        assert_eq!(data["counts"]["m"], 4);
        assert!(html.contains("class=\"kpis\""));
        assert!(html.contains("class=\"brandbar\""));
        assert!(html.contains("chipLabel"));
        assert!(html.contains("exportGaps"));
        assert!(html.contains("gapCsv"));
        assert!(html.contains("\"bn\":\"dbcanon\""));
        assert!(html.contains(crate::brand::PRODUCT_VERSION));
        assert!(html.contains("缺表注释"));
        assert!(html.contains("缺字段注释"));
    }

    #[test]
    fn dictionary_is_one_offline_file_in_both_languages() {
        for (lang, shell, foreign) in [
            (ExportLang::Zh, "离线数据字典", "Offline Data Dictionary"),
            (ExportLang::En, "Offline Data Dictionary", "离线数据字典"),
        ] {
            let html = render_dictionary_html(
                &snapshot(false),
                Some(&registry()),
                None,
                &[],
                options(lang),
            );
            assert!(html.starts_with("<!DOCTYPE html>"));
            let head = html.split("<script type=").next().unwrap();
            assert!(head.contains(shell), "shell title missing for {lang:?}");
            assert!(
                !head.contains(foreign),
                "shell mixes languages for {lang:?}"
            );
            assert!(html.contains("id=\"dbcanon-data\""));
            assert!(!html.contains("http"), "no external resource");
            assert!(!html.contains("<link"));
            assert!(!html.contains(" src="));
            assert!(
                !html.contains("//"),
                "no comment markers or protocol strings"
            );
        }
    }

    #[test]
    fn hostile_comments_cannot_break_out_of_the_data_block() {
        let mut snapshot = snapshot(false);
        snapshot.catalog.tables[0].columns[0].comment =
            Some("</script><script>alert(1)</script>".to_string());
        let html = render_dictionary_html(&snapshot, None, None, &[], options(ExportLang::Zh));
        assert!(!html.contains("</script><script>alert"));
        assert!(html.contains("\\u003c/script>"));
        assert_eq!(html.matches("<script").count(), 2);
    }

    #[test]
    fn issues_and_status_land_on_the_exact_columns() {
        let data = build_data(
            &snapshot(false),
            Some(&registry()),
            None,
            &[],
            None,
            &options(ExportLang::Zh),
            ExportAudience::Full,
        );
        let orders = &data.tables[0];
        assert_eq!(orders.cs[0].st, "confirmed");
        assert_eq!(orders.cs[0].cp.as_deref(), Some("订单号"));
        assert_eq!(orders.cs[1].iss, vec![0]);
        assert!(
            orders.cs[2].iss.is_empty(),
            "columns the issue never mentions stay clean"
        );
        assert_eq!(data.tables[1].cs[0].iss, vec![0]);
        assert!(data.tables[3].cs[0].iss.is_empty());
        assert_eq!(orders.iss, vec![0]);
        assert_eq!(data.counts.m, 4);
        assert_eq!(data.counts.v, 1);
        assert!(data.tables[3].tmp);
    }

    #[test]
    fn relations_carry_their_evidence_kind() {
        let downstream = crate::impact::analyze_downstream(
            &snapshot(false).catalog,
            &[dbcanon_types::Routine {
                name: "v_sales".into(),
                kind: "view".into(),
                sql: Some("SELECT amount FROM orders".into()),
                unavailable_reason: None,
            }],
            "mysql",
            &[],
        )
        .unwrap();
        let data = build_data(
            &snapshot(false),
            None,
            Some(&downstream),
            &[ForeignKey {
                table: "orders".into(),
                column: "shop_id".into(),
                ref_table: "dim_shop".into(),
                ref_column: "shop_id".into(),
            }],
            None,
            &options(ExportLang::Zh),
            ExportAudience::Full,
        );
        let orders = &data.tables[0];
        let pair = orders
            .rel
            .iter()
            .find(|relation| relation.to == 1)
            .expect("orders links to dim_shop");
        assert_eq!(
            pair.kind, RELATION_FOREIGN_KEY,
            "a confirmed relation is not downgraded to inference"
        );
        assert!(orders
            .rel
            .iter()
            .any(|relation| relation.to == 2 && relation.kind == RELATION_VIEW_DEPENDENCY));
        let inferred = &data.tables[3].rel;
        assert!(inferred
            .iter()
            .all(|relation| relation.kind == RELATION_SAME_NAME));
    }

    #[test]
    fn profile_shows_only_when_it_was_collected() {
        let pending = build_data(
            &snapshot(false),
            None,
            None,
            &[],
            None,
            &options(ExportLang::Zh),
            ExportAudience::Full,
        );
        assert!(pending.tables[0].pp);
        assert!(pending.tables[0].cs.iter().all(|column| column.p.is_none()));
        let collected = build_data(
            &snapshot(true),
            None,
            None,
            &[],
            None,
            &options(ExportLang::Zh),
            ExportAudience::Full,
        );
        assert!(!collected.tables[0].pp);
        assert_eq!(collected.tables[0].cs[2].p.as_ref().unwrap().dc, Some(1200));
        assert!(
            collected.tables[0].cs[2].p.as_ref().unwrap().ev.is_empty(),
            "high-cardinality values are never exported"
        );
        assert_eq!(
            collected.tables[0].cs[1].p.as_ref().unwrap().ev,
            vec!["A1", "B2"]
        );
        assert!(collected.tables[1].pp);
    }

    #[test]
    fn flags_report_what_was_and_was_not_provided() {
        let bare = build_data(
            &snapshot(false),
            None,
            None,
            &[],
            None,
            &options(ExportLang::Zh),
            ExportAudience::Full,
        );
        assert!(!bare.flags.fk && !bare.flags.ds && !bare.flags.reg);
        let with = build_data(
            &snapshot(false),
            Some(&registry()),
            Some(&DownstreamReport::default()),
            &[],
            None,
            &options(ExportLang::Zh),
            ExportAudience::Full,
        );
        assert!(with.flags.ds && with.flags.reg && !with.flags.fk);
    }

    #[test]
    fn html_portal_embeds_lineage_and_dual_theme() {
        let html = render_dictionary_html_with_options(
            &snapshot(true),
            Some(&registry()),
            None,
            &[ForeignKey {
                table: "orders".into(),
                column: "shop_id".into(),
                ref_table: "dim_shop".into(),
                ref_column: "shop_id".into(),
            }],
            None,
            options(ExportLang::Zh),
            ExportAudience::Full,
        );
        assert!(html.contains("#0B0E14"));
        assert!(html.contains("#161C26"));
        assert!(html.contains("#1E2533"));
        assert!(html.contains("#5E6778"));
        assert!(html.contains("#95A2B8"));
        for accent in ["emerald", "sapphire", "graphite", "amber"] {
            assert!(
                html.contains(&format!("data-accent=\"{accent}\"")),
                "missing accent {accent}"
            );
        }
        assert!(html.contains("window.__DBCANON_DICT__"));
        assert!(html.contains("lineagePanel"));
        assert!(html.contains("cmdk-mask"));
        assert!(html.contains("@media print"));
        assert!(!html.contains("http"));
        assert!(!html.contains("//"));
        let json = html
            .split("id=\"dbcanon-data\">")
            .nth(1)
            .unwrap()
            .split("</script>")
            .next()
            .unwrap();
        let data: serde_json::Value = serde_json::from_str(json).unwrap();
        let orders = data["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["n"] == "orders")
            .unwrap();
        assert!(!orders["up"].as_array().unwrap().is_empty());
        assert_eq!(orders["ly"], "CORE");
    }
}

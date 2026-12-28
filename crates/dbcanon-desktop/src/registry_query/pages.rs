use std::collections::{HashMap, HashSet};

use dbcanon_types::{AssetStatus, Concept, FieldMapping, Issue, Metric};
use serde_json::Value;

const LOW_THRESHOLD: f32 = 0.6;
const BATCH_THRESHOLD: f32 = 0.8;

use super::helpers::*;
use super::types::*;

impl RegistryIndex {
    pub fn page(
        &self,
        view: &str,
        q: &str,
        facet: &str,
        offset: usize,
        limit: usize,
        context: ViewContext<'_>,
    ) -> RegistryPage {
        let zh = context.lang == "zh";
        let deferred = deferred_set(context.deferred);
        match view {
            "groups" => self.page_groups(q, facet, offset, limit),
            "group_members" => self.page_group_members(q, offset, limit),
            "concepts" => self.page_concepts(q, offset, limit),
            "mappings" => self.page_mappings(q, offset, limit),
            "metrics" => self.page_metrics(q, offset, limit),
            "issues" => self.page_issues(q, offset, limit, zh),
            "today" => self.page_today(q, offset, limit, &deferred, zh),
            "gov_decision" | "gov_batch" | "gov_all" | "gov_concepts" => {
                self.page_governance(view, q, offset, limit, &deferred, zh)
            }
            _ => RegistryPage {
                view: view.to_string(),
                offset,
                limit,
                matched: 0,
                total: 0,
                rows: Vec::new(),
            },
        }
    }

    fn page_concepts(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let total = self.registry.concepts.len();
        let filtered: Vec<&Concept> = self
            .registry
            .concepts
            .iter()
            .filter(|concept| {
                matches_term(
                    q,
                    &[
                        concept.name.as_str(),
                        concept.id.as_str(),
                        concept.kind.as_str(),
                        option_str(concept.entity.as_ref()),
                        option_str(concept.definition.as_ref()),
                        status_str(concept.status),
                    ],
                )
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|concept| RowView {
                key: Some(concept.id.clone()),
                kind: Some("concept".to_string()),
                id: Some(concept.id.clone()),
                name: Some(concept.name.clone()),
                entity: concept.entity.clone(),
                kind_text: Some(concept.kind.clone()),
                status: Some(status_str(concept.status).to_string()),
                confidence: concept.confidence,
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "concepts".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_groups(&self, q: &str, facet: &str, offset: usize, limit: usize) -> RegistryPage {
        let needle = q.trim().to_lowercase();
        let wanted = facet.trim();
        let filtered: Vec<&GroupRow> = self
            .groups
            .iter()
            .filter(|group| {
                wanted.is_empty()
                    || wanted == "all"
                    || group.status == wanted
                    || (wanted == "prefill" && group.status == "conflict")
            })
            .filter(|group| {
                if needle.is_empty() {
                    return true;
                }
                group.name.contains(&needle) || group.search.contains(&needle)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|group| RowView {
                key: Some(group.name.clone()),
                kind: Some("group".to_string()),
                name: Some(group.name.clone()),
                status: Some(group.status.clone()),
                table_count: Some(group.table_count),
                field_count: Some(group.field_count),
                caliber: Some(group.caliber.clone()),
                translation_pending: Some(group.translation_pending),
                suggestion: Some(group.suggestion.clone()),
                meanings: Some(group.meanings),
                meaning_forms: Some(group.meaning_forms.clone()),
                comment_forms: Some(group.comment_forms),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "groups".to_string(),
            offset,
            limit,
            matched,
            total: self.groups.len(),
            rows,
        }
    }

    fn page_group_members(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let name = q.trim();
        let empty: Vec<usize> = Vec::new();
        let hits = self.columns.get(name).unwrap_or(&empty);
        let matched = hits.len();
        let rows: Vec<RowView> = hits
            .iter()
            .skip(offset)
            .take(limit)
            .filter_map(|position| self.registry.field_mappings.get(*position))
            .map(|mapping| RowView {
                key: Some(mapping_key(mapping)),
                kind: Some("member".to_string()),
                table: Some(mapping.field.table.clone()),
                column: Some(mapping.field.column.clone()),
                concept_id: mapping.concept_id.clone(),
                draft: mapping.draft.clone(),
                status: Some(status_str(mapping.status).to_string()),
                confidence: mapping.confidence,
                evidence_count: Some(mapping.evidence.len()),
                evidence: Some(mapping.evidence.clone()),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "group_members".to_string(),
            offset,
            limit,
            matched,
            total: matched,
            rows,
        }
    }

    fn page_mappings(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let total = self.registry.field_mappings.len();
        let filtered: Vec<&FieldMapping> = self
            .registry
            .field_mappings
            .iter()
            .filter(|mapping| {
                let mut values: Vec<&str> = vec![
                    mapping.field.table.as_str(),
                    mapping.field.column.as_str(),
                    option_str(mapping.concept_id.as_ref()),
                    status_str(mapping.status),
                ];
                for entry in &mapping.evidence {
                    values.push(entry.summary.as_str());
                }
                matches_term(q, &values)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|mapping| RowView {
                key: Some(mapping_key(mapping)),
                kind: Some("mapping".to_string()),
                table: Some(mapping.field.table.clone()),
                column: Some(mapping.field.column.clone()),
                concept_id: mapping.concept_id.clone(),
                draft: mapping.draft.clone(),
                status: Some(status_str(mapping.status).to_string()),
                confidence: mapping.confidence,
                evidence_count: Some(mapping.evidence.len()),
                evidence: Some(mapping.evidence.clone()),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "mappings".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_metrics(&self, q: &str, offset: usize, limit: usize) -> RegistryPage {
        let total = self.registry.metrics.len();
        let filtered: Vec<&Metric> = self
            .registry
            .metrics
            .iter()
            .filter(|metric| {
                let mut values: Vec<&str> = vec![
                    metric.id.as_str(),
                    metric.name.as_str(),
                    metric.expression.as_str(),
                    option_str(metric.definition.as_ref()),
                    status_str(metric.status),
                ];
                for source in &metric.sources {
                    values.push(source.as_str());
                }
                matches_term(q, &values)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|metric| RowView {
                key: Some(metric.id.clone()),
                kind: Some("metric".to_string()),
                id: Some(metric.id.clone()),
                name: Some(metric.name.clone()),
                expression: Some(metric.expression.clone()),
                sources: Some(metric.sources.clone()),
                status: Some(status_str(metric.status).to_string()),
                confidence: metric.confidence,
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "metrics".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_issues(&self, q: &str, offset: usize, limit: usize, zh: bool) -> RegistryPage {
        let total = self.registry.issues.len();
        let filtered: Vec<&Issue> = self
            .registry
            .issues
            .iter()
            .filter(|issue| {
                let mut values: Vec<&str> = vec![
                    issue.id.as_str(),
                    issue.kind.as_str(),
                    issue.severity.as_str(),
                    status_str(issue.status),
                    option_str(issue.source.as_ref()),
                ];
                for entry in &issue.evidence {
                    values.push(entry.summary.as_str());
                }
                matches_term(q, &values)
            })
            .collect();
        let matched = filtered.len();
        let rows: Vec<RowView> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|issue| RowView {
                key: Some(issue.id.clone()),
                kind: Some("issue".to_string()),
                id: Some(issue.id.clone()),
                kind_text: Some(kind_text(&issue.kind, zh)),
                severity: Some(issue.severity.clone()),
                status: Some(status_str(issue.status).to_string()),
                table: issue.source.clone(),
                evidence_count: Some(issue.evidence.len()),
                evidence: Some(issue.evidence.clone()),
                ..Default::default()
            })
            .collect();
        RegistryPage {
            view: "issues".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn today_row(&self, index: usize, zh: bool) -> Option<RowView> {
        let issue = self.registry.issues.get(index)?;
        let fact = self.issues.get(index)?;
        Some(RowView {
            key: Some(issue.id.clone()),
            kind: Some("actionable".to_string()),
            id: Some(issue.id.clone()),
            title: Some(fact.title_actionable.clone()),
            description: Some(if zh {
                fact.description_zh.clone()
            } else {
                fact.description_en.clone()
            }),
            subject: Some(fact.subject.clone()),
            table: Some(fact.table.clone()),
            sev: Some(if zh {
                fact.sev_zh.clone()
            } else {
                fact.sev_en.clone()
            }),
            sev_mute: Some(fact.sev_mute),
            severity: Some(issue.severity.clone()),
            evidence_summary: Some(fact.evidence_summary.clone()),
            evidence_count: Some(fact.evidence_count),
            source_count: Some(fact.source_count),
            sql: fact.sql.clone(),
            sql_unavailable_reason: fact.sql_unavailable_reason.clone(),
            metric_id: fact.metric_id.clone(),
            recommendation: Some(if zh {
                fact.suggestion_zh.clone()
            } else {
                fact.suggestion_en.clone()
            }),
            evidence: Some(issue.evidence.clone()),
            ..Default::default()
        })
    }

    fn page_today(
        &self,
        q: &str,
        offset: usize,
        limit: usize,
        deferred: &HashSet<String>,
        zh: bool,
    ) -> RegistryPage {
        let mut entries: Vec<(usize, &IssueFacts, &Issue)> = Vec::new();
        for (index, issue) in self.registry.issues.iter().enumerate() {
            let fact = &self.issues[index];
            if !fact.actionable {
                continue;
            }
            if is_deferred(deferred, "issue", &issue.id) {
                continue;
            }
            if !q.trim().is_empty() {
                let needle = q.trim().to_lowercase();
                let haystack = format!(
                    "{} {} {}",
                    if zh {
                        &fact.heading_zh
                    } else {
                        &fact.heading_en
                    },
                    fact.evidence_summary,
                    if zh {
                        &fact.suggestion_zh
                    } else {
                        &fact.suggestion_en
                    }
                )
                .to_lowercase();
                if !haystack.contains(&needle) {
                    continue;
                }
            }
            entries.push((index, fact, issue));
        }
        entries.sort_by(|left, right| {
            right
                .1
                .severity_rank
                .cmp(&left.1.severity_rank)
                .then(right.1.evidence_count.cmp(&left.1.evidence_count))
                .then_with(|| {
                    let left_title = if zh {
                        &left.1.heading_zh
                    } else {
                        &left.1.heading_en
                    };
                    let right_title = if zh {
                        &right.1.heading_zh
                    } else {
                        &right.1.heading_en
                    };
                    left_title.cmp(right_title)
                })
        });
        let total = entries.len();
        let matched = entries.len();
        let rows: Vec<RowView> = entries
            .iter()
            .skip(offset)
            .take(limit)
            .filter_map(|(index, _, _)| self.today_row(*index, zh))
            .collect();
        RegistryPage {
            view: "today".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn issue_governance_row(
        &self,
        index: usize,
        deferred: &HashSet<String>,
        zh: bool,
    ) -> Option<RowView> {
        let issue = self.registry.issues.get(index)?;
        let fact = self.issues.get(index)?;
        let title = if zh {
            fact.heading_zh.clone()
        } else {
            fact.heading_en.clone()
        };
        let table = if !fact.table.is_empty() && !title.contains(&fact.table) {
            Some(fact.table.clone())
        } else {
            None
        };
        let summary = format!(
            "{} · {} {}",
            scope_label(fact.scope, zh),
            fact.evidence_count,
            if zh { "条证据" } else { "evidence" }
        );
        let row = RowView {
            key: Some(issue.id.clone()),
            kind: Some("issue".to_string()),
            group: Some(fact.group.to_string()),
            id: Some(issue.id.clone()),
            title: Some(title),
            chip: Some(kind_text(&issue.kind, zh)),
            chip_mute: Some(false),
            table,
            summary: Some(summary),
            sev: Some(if zh {
                fact.sev_zh.clone()
            } else {
                fact.sev_en.clone()
            }),
            sev_mute: Some(fact.sev_mute),
            severity: Some(issue.severity.clone()),
            recommendation: Some(if zh {
                fact.suggestion_zh.clone()
            } else {
                fact.suggestion_en.clone()
            }),
            rec_concept_id: None,
            confidence: None,
            evidence_count: Some(fact.evidence_count),
            evidence: Some(issue.evidence.clone()),
            status: Some(status_str(issue.status).to_string()),
            ..Default::default()
        };
        if is_deferred(deferred, "issue", &issue.id) {
            None
        } else {
            Some(row)
        }
    }

    fn mapping_governance_row(
        &self,
        mapping: &FieldMapping,
        group: &str,
        zh: bool,
        concept_name: &dyn Fn(&str) -> String,
    ) -> RowView {
        let key = mapping_key(mapping);
        let concept_label = mapping
            .concept_id
            .as_ref()
            .map(|id| concept_name(id))
            .unwrap_or_else(|| {
                if zh {
                    "未归类".to_string()
                } else {
                    "Unmapped".to_string()
                }
            });
        let confidence = mapping.confidence.unwrap_or(0.0);
        let chip_label = if group == "batch" {
            if zh { "可批量" } else { "Batch-able" }.to_string()
        } else if zh {
            "低置信度".to_string()
        } else {
            "Low confidence".to_string()
        };
        RowView {
            key: Some(format!("mapping:{key}")),
            kind: Some("mapping".to_string()),
            group: Some(group.to_string()),
            table: Some(mapping.field.table.clone()),
            column: Some(mapping.field.column.clone()),
            title: Some(key),
            chip: Some(chip_label),
            chip_mute: Some(true),
            summary: Some(format!("{concept_label} · {confidence:.2}")),
            recommendation: Some(concept_label),
            rec_concept_id: mapping.concept_id.clone(),
            concept_id: mapping.concept_id.clone(),
            confidence: mapping.confidence,
            sev: Some(String::new()),
            sev_mute: Some(false),
            evidence: Some(mapping.evidence.clone()),
            evidence_count: Some(mapping.evidence.len()),
            status: Some(status_str(mapping.status).to_string()),
            ..Default::default()
        }
    }

    fn is_low(mapping: &FieldMapping) -> bool {
        if mapping.status == AssetStatus::Confirmed {
            return false;
        }
        let Some(concept_id) = &mapping.concept_id else {
            return false;
        };
        if concept_id.is_empty() {
            return false;
        }
        match mapping.confidence {
            Some(confidence) => confidence < LOW_THRESHOLD,
            None => false,
        }
    }

    fn is_batch(mapping: &FieldMapping) -> bool {
        if mapping.status == AssetStatus::Confirmed {
            return false;
        }
        let Some(concept_id) = &mapping.concept_id else {
            return false;
        };
        if concept_id.is_empty() {
            return false;
        }
        matches!(mapping.confidence, Some(confidence) if confidence >= BATCH_THRESHOLD)
    }

    fn page_governance(
        &self,
        view: &str,
        q: &str,
        offset: usize,
        limit: usize,
        deferred: &HashSet<String>,
        zh: bool,
    ) -> RegistryPage {
        let concept_name = |id: &str| -> String {
            self.registry
                .concepts
                .iter()
                .find(|concept| concept.id == id)
                .map(|concept| concept.name.clone())
                .unwrap_or_else(|| id.to_string())
        };
        if view == "gov_concepts" {
            return self.page_concept_groups(q, offset, limit, deferred, zh);
        }
        let mut rows: Vec<RowView> = Vec::new();
        let include_issues = view != "gov_batch";
        let include_batch = view == "gov_batch" || view == "gov_all";
        let include_low = view == "gov_decision" || view == "gov_all";
        if include_issues {
            let mut family: Vec<RowView> = Vec::new();
            let mut metric: Vec<RowView> = Vec::new();
            for (index, fact) in self.issues.iter().enumerate() {
                if !fact.gov {
                    continue;
                }
                if let Some(row) = self.issue_governance_row(index, deferred, zh) {
                    if row.group.as_deref() == Some("metric") {
                        metric.push(row);
                    } else {
                        family.push(row);
                    }
                }
            }
            rows.extend(family);
            rows.extend(metric);
        }
        if include_low {
            let mut count = 0usize;
            for mapping in &self.registry.field_mappings {
                if count >= 300 {
                    break;
                }
                if !Self::is_low(mapping) {
                    continue;
                }
                if is_deferred(deferred, "mapping", &mapping_key(mapping)) {
                    continue;
                }
                rows.push(self.mapping_governance_row(mapping, "low", zh, &concept_name));
                count += 1;
            }
        }
        if include_batch {
            let mut count = 0usize;
            for mapping in &self.registry.field_mappings {
                if count >= 300 {
                    break;
                }
                if !Self::is_batch(mapping) {
                    continue;
                }
                if is_deferred(deferred, "mapping", &mapping_key(mapping)) {
                    continue;
                }
                rows.push(self.mapping_governance_row(mapping, "batch", zh, &concept_name));
                count += 1;
            }
        }
        if !q.trim().is_empty() {
            let needle = q.trim().to_lowercase();
            rows.retain(|row| {
                let haystack = format!(
                    "{} {} {} {}",
                    row.title.clone().unwrap_or_default(),
                    row.summary.clone().unwrap_or_default(),
                    row.recommendation.clone().unwrap_or_default(),
                    row.chip.clone().unwrap_or_default()
                )
                .to_lowercase();
                haystack.contains(&needle)
            });
        }
        let total = rows.len();
        let matched = rows.len();
        let rows: Vec<RowView> = rows.into_iter().skip(offset).take(limit).collect();
        RegistryPage {
            view: view.to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    fn page_concept_groups(
        &self,
        q: &str,
        offset: usize,
        limit: usize,
        _deferred: &HashSet<String>,
        zh: bool,
    ) -> RegistryPage {
        let mut order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<&FieldMapping>> = HashMap::new();
        for mapping in &self.registry.field_mappings {
            if mapping.status == AssetStatus::Confirmed {
                continue;
            }
            let Some(concept_id) = &mapping.concept_id else {
                continue;
            };
            if concept_id.is_empty() {
                continue;
            }
            if !groups.contains_key(concept_id) {
                order.push(concept_id.clone());
            }
            groups.entry(concept_id.clone()).or_default().push(mapping);
        }
        let mut entries: Vec<(String, Vec<&FieldMapping>)> = order
            .into_iter()
            .map(|concept_id| {
                let items = groups.remove(&concept_id).unwrap_or_default();
                (concept_id, items)
            })
            .collect();
        entries.sort_by_key(|left| std::cmp::Reverse(left.1.len()));
        if !q.trim().is_empty() {
            let needle = q.trim().to_lowercase();
            entries.retain(|(concept_id, _)| {
                concept_id.to_lowercase().contains(&needle)
                    || self
                        .registry
                        .concepts
                        .iter()
                        .find(|concept| concept.id == *concept_id)
                        .map(|concept| concept.name.to_lowercase().contains(&needle))
                        .unwrap_or(false)
            });
        }
        let total = entries.len();
        let matched = entries.len();
        let rows: Vec<RowView> = entries
            .iter()
            .skip(offset)
            .take(limit)
            .map(|(concept_id, items)| {
                let name = self
                    .registry
                    .concepts
                    .iter()
                    .find(|concept| concept.id == *concept_id)
                    .map(|concept| concept.name.clone())
                    .unwrap_or_else(|| concept_id.clone());
                let members: Vec<RowMember> = items
                    .iter()
                    .map(|mapping| RowMember {
                        table: mapping.field.table.clone(),
                        column: mapping.field.column.clone(),
                        concept_id: mapping.concept_id.clone(),
                        status: status_str(mapping.status).to_string(),
                        confidence: mapping.confidence,
                    })
                    .collect();
                RowView {
                    key: Some(format!("concept:{concept_id}")),
                    kind: Some("concept_group".to_string()),
                    group: Some("concept".to_string()),
                    id: Some(concept_id.clone()),
                    concept_id: Some(concept_id.clone()),
                    title: Some(name),
                    subtitle: Some(format!(
                        "{} {}",
                        items.len(),
                        if zh { "个字段" } else { "fields" }
                    )),
                    summary: Some(format!(
                        "{} {}",
                        items.len(),
                        if zh { "个字段" } else { "fields" }
                    )),
                    evidence_count: Some(items.len()),
                    members: Some(members),
                    ..Default::default()
                }
            })
            .collect();
        RegistryPage {
            view: "gov_concepts".to_string(),
            offset,
            limit,
            matched,
            total,
            rows,
        }
    }

    pub fn detail(
        &self,
        kind: &str,
        table: Option<&str>,
        column: Option<&str>,
        id: Option<&str>,
    ) -> Value {
        match kind {
            "concept" => {
                let target = id.unwrap_or_default();
                self.registry
                    .concepts
                    .iter()
                    .find(|concept| concept.id == target)
                    .map(|concept| serde_json::to_value(concept).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            "mapping" => {
                let wanted_table = table.unwrap_or_default();
                let wanted_column = column.unwrap_or_default();
                self.registry
                    .field_mappings
                    .iter()
                    .find(|mapping| {
                        mapping.field.table == wanted_table && mapping.field.column == wanted_column
                    })
                    .map(|mapping| serde_json::to_value(mapping).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            "metric" => {
                let target = id.unwrap_or_default();
                self.registry
                    .metrics
                    .iter()
                    .find(|metric| metric.id == target)
                    .map(|metric| serde_json::to_value(metric).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            "issue" => {
                let target = id.unwrap_or_default();
                self.registry
                    .issues
                    .iter()
                    .find(|issue| issue.id == target)
                    .map(|issue| serde_json::to_value(issue).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null)
            }
            _ => Value::Null,
        }
    }
}

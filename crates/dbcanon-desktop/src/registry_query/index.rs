use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, FieldMapping};

const LOW_THRESHOLD: f32 = 0.6;
const BATCH_THRESHOLD: f32 = 0.8;

use super::helpers::*;
use super::types::*;

impl RegistryIndex {
    pub fn build(registry: Arc<RegistryDocument>) -> Self {
        Self::build_with_ignored(registry, &BTreeSet::new())
    }

    pub fn build_with_ignored(registry: Arc<RegistryDocument>, ignored: &BTreeSet<String>) -> Self {
        let ml: Vec<MappingProj> = registry
            .field_mappings
            .iter()
            .map(|mapping| MappingProj {
                table: mapping.field.table.trim().to_lowercase(),
                column: mapping.field.column.trim().to_lowercase(),
                concept_id: mapping.concept_id.clone(),
            })
            .collect();
        let concepts_lower: Vec<(String, String)> = registry
            .concepts
            .iter()
            .map(|concept| {
                (
                    concept.name.trim().to_lowercase(),
                    concept.id.trim().to_lowercase(),
                )
            })
            .collect();
        let metrics_lower: Vec<(String, String)> = registry
            .metrics
            .iter()
            .map(|metric| {
                (
                    metric.name.trim().to_lowercase(),
                    metric.id.trim().to_lowercase(),
                )
            })
            .collect();
        let concept_parts: HashMap<String, Vec<String>> = registry
            .concepts
            .iter()
            .map(|concept| {
                (
                    concept.id.clone(),
                    name_parts(&format!("{} {}", concept.id, concept.name)),
                )
            })
            .collect();
        let issues: Vec<IssueFacts> = registry
            .issues
            .iter()
            .map(|issue| {
                build_issue_facts(
                    issue,
                    &registry,
                    &ml,
                    &concepts_lower,
                    &metrics_lower,
                    &concept_parts,
                )
            })
            .collect();
        let total_fields = registry.field_mappings.len();
        let confirmed = registry
            .field_mappings
            .iter()
            .filter(|mapping| mapping.status == AssetStatus::Confirmed)
            .count();
        let mut batchable = 0usize;
        let mut low_count = 0usize;
        for mapping in &registry.field_mappings {
            if mapping.status == AssetStatus::Confirmed {
                continue;
            }
            let Some(concept_id) = &mapping.concept_id else {
                continue;
            };
            if concept_id.is_empty() {
                continue;
            }
            let Some(confidence) = mapping.confidence else {
                continue;
            };
            if confidence >= BATCH_THRESHOLD {
                batchable += 1;
            } else if confidence < LOW_THRESHOLD {
                low_count += 1;
            }
        }
        let issue_items = issues.iter().filter(|fact| fact.gov).count();
        let decision_count = issue_items + low_count;
        let actionable_total = issues.iter().filter(|fact| fact.actionable).count();
        let ambiguous_name = registry
            .issues
            .iter()
            .filter(|issue| issue.kind == "same_name_different_meaning")
            .count();
        let parse_uncovered = registry
            .issues
            .iter()
            .filter(|issue| issue.kind == "sql_parse_failure")
            .count();
        let resolved = registry
            .issues
            .iter()
            .filter(|issue| is_resolved(issue.status))
            .count();
        let concept_groups = count_concept_groups(&registry.field_mappings);
        let mut conflict_names: HashSet<String> = HashSet::new();
        for issue in &registry.issues {
            if dbcanon_core::issue::is_resolved(issue) {
                continue;
            }
            if let Some(entry) = issue.evidence.first() {
                if let Some(captured) = capture_field_name(&entry.summary) {
                    conflict_names.insert(captured);
                }
            }
        }
        let mut concept_text: HashMap<String, String> = HashMap::new();
        for concept in &registry.concepts {
            let mut parts = vec![concept.name.clone()];
            parts.extend(concept.aliases.iter().cloned());
            concept_text.insert(concept.id.clone(), parts.join(" ").to_lowercase());
        }
        let mut group_map: HashMap<String, (String, Vec<&FieldMapping>)> = HashMap::new();
        for mapping in &registry.field_mappings {
            let name = mapping.field.column.trim().to_string();
            let entry = group_map
                .entry(name.clone())
                .or_insert_with(|| (name, Vec::new()));
            entry.1.push(mapping);
        }
        let mut ignored_field_count = 0usize;
        let mut groups: Vec<GroupRow> = group_map
            .into_iter()
            .map(|(name, (display, members))| {
                let facts = members
                    .iter()
                    .filter(|m| {
                        !group_comment(m).is_empty()
                            && m.draft
                                .as_ref()
                                .map(|d| d.state == "prefill")
                                .unwrap_or(false)
                    })
                    .count();
                let mut wording_set: HashSet<String> = HashSet::new();
                let mut translation_pending = false;
                let mut suggestion = String::new();
                for mapping in &members {
                    let wording = source_comment_wording(mapping);
                    if !wording.is_empty() {
                        wording_set.insert(wording);
                    }
                    if let Some(draft) = &mapping.draft {
                        if draft.state == "translation_pending" {
                            translation_pending = true;
                        }
                        if draft.state == "suggestion" {
                            if let Some(text) = draft.comment.as_deref().map(str::trim) {
                                if !text.is_empty() && suggestion.is_empty() {
                                    suggestion = text.to_string();
                                }
                            }
                        }
                    }
                }
                let comment_forms = wording_set.len();
                let comments: Vec<String> = members
                    .iter()
                    .map(|m| {
                        let wording = source_comment_wording(m);
                        if wording.is_empty() {
                            source_comment(m)
                        } else {
                            wording
                        }
                    })
                    .collect();
                let merged_meanings =
                    dbcanon_core::concept::merged_meaning_groups(&name, &comments);
                let meaning_forms: Vec<RowMeaning> = merged_meanings
                    .iter()
                    .map(|group| RowMeaning {
                        forms: group.forms.clone(),
                        fields: group.indices.len(),
                    })
                    .collect();
                let tables: HashSet<&str> =
                    members.iter().map(|m| m.field.table.as_str()).collect();
                let judged_tables: HashSet<&str> = merged_meanings
                    .iter()
                    .flat_map(|group| group.indices.iter())
                    .filter_map(|index| members.get(*index))
                    .map(|m| m.field.table.as_str())
                    .collect();
                let status = group_status(
                    &members,
                    facts,
                    translation_pending,
                    !suggestion.is_empty(),
                    conflict_names.contains(&name),
                    ignored.contains(&name.trim().to_lowercase()),
                )
                .to_string();
                if status == "ignored" {
                    ignored_field_count += members
                        .iter()
                        .filter(|m| m.status != AssetStatus::Confirmed)
                        .count();
                }
                let caliber = members
                    .iter()
                    .filter(|m| {
                        m.draft
                            .as_ref()
                            .map(|d| d.state == "prefill")
                            .unwrap_or(false)
                    })
                    .find_map(|m| {
                        let text = group_comment(m);
                        (!text.is_empty()).then_some(text)
                    })
                    .unwrap_or_default();
                let caliber_empty = caliber.is_empty();
                let mut search_parts: Vec<String> = vec![
                    display.to_lowercase(),
                    caliber.to_lowercase(),
                    suggestion.to_lowercase(),
                ];
                for member in &members {
                    search_parts.push(group_comment(member).to_lowercase());
                    if let Some(concept_id) = &member.concept_id {
                        if let Some(text) = concept_text.get(concept_id) {
                            search_parts.push(text.clone());
                        }
                    }
                }
                GroupRow {
                    name: display,
                    search: search_parts.join(" "),
                    field_count: members.len(),
                    table_count: if status == "conflict" {
                        judged_tables.len()
                    } else {
                        tables.len()
                    },
                    status,
                    caliber,
                    translation_pending: translation_pending && caliber_empty,
                    suggestion,
                    meanings: meaning_forms.len(),
                    meaning_forms,
                    comment_forms,
                }
            })
            .collect();
        groups.sort_by(|left, right| {
            right
                .field_count
                .cmp(&left.field_count)
                .then(left.name.cmp(&right.name))
        });
        let columns = column_index(&registry);
        Self {
            registry,
            issues,
            total_fields,
            confirmed,
            batchable,
            low_count,
            decision_count,
            actionable_total,
            hidden: HiddenCounts {
                ambiguous_name,
                parse_uncovered,
                resolved,
            },
            concept_groups,
            ignored_field_count,
            groups,
            columns,
        }
    }

    pub fn facet_groups(&self, facet: &str, limit: usize) -> Vec<(String, String)> {
        self.groups
            .iter()
            .filter(|group| group.status == facet)
            .take(limit)
            .map(|group| {
                let meaning = if facet == "suggest" {
                    if !group.suggestion.trim().is_empty() {
                        group.suggestion.clone()
                    } else {
                        group.caliber.clone()
                    }
                } else if !group.caliber.trim().is_empty() {
                    group.caliber.clone()
                } else {
                    group.suggestion.clone()
                };
                (group.name.clone(), meaning)
            })
            .collect()
    }

    pub fn count_facet(&self, facet: &str) -> usize {
        self.groups
            .iter()
            .filter(|group| group.status == facet)
            .count()
    }

    pub fn summary(
        &self,
        status: &str,
        message: &str,
        project_root: &str,
        db_type: Option<String>,
        has_snapshot: bool,
        snapshot: Option<SnapshotCount>,
    ) -> RegistrySummary {
        let unconfirmed = self.total_fields - self.confirmed;
        let open_issues = self
            .registry
            .issues
            .iter()
            .filter(|issue| !is_resolved(issue.status))
            .count();
        let pending = (unconfirmed.saturating_sub(self.ignored_field_count)) + open_issues;
        let must_decide = pending.saturating_sub(self.batchable);
        let ignored_groups = self
            .groups
            .iter()
            .filter(|group| group.status == "ignored")
            .count();
        let ignored_fields: usize = self
            .groups
            .iter()
            .filter(|group| group.status == "ignored")
            .map(|group| group.field_count)
            .sum();
        let coverage = &self.registry.coverage;
        let sources = self
            .registry
            .sources
            .iter()
            .map(|source| SourceSummary {
                name: source.name.clone(),
                status: source.status.clone(),
                note: source.note.clone(),
            })
            .collect();
        RegistrySummary {
            status: status.to_string(),
            message: message.to_string(),
            project_root: project_root.to_string(),
            db_type,
            has_snapshot,
            total_fields: self.total_fields,
            confirmed: self.confirmed,
            pending,
            batchable: self.batchable,
            must_decide,
            low_count: self.low_count,
            decision_count: self.decision_count,
            concepts_total: self.registry.concepts.len(),
            mappings_total: self.total_fields,
            metrics_total: self.registry.metrics.len(),
            issues_total: self.registry.issues.len(),
            actionable_total: self.actionable_total,
            concept_groups: self.concept_groups,
            hidden: self.hidden.clone(),
            coverage: CoverageSummary {
                covered_tables: coverage.covered_tables.clone(),
                uncovered: coverage.uncovered.clone(),
                failures: coverage.failures.clone(),
            },
            sources,
            ignored_groups,
            ignored_fields,
            snapshot,
            group_facets: Some(self.group_facets()),
        }
    }

    pub fn group_facets(&self) -> GroupFacets {
        let mut facets = GroupFacets::default();
        for group in &self.groups {
            facets.all_groups += 1;
            facets.all_fields += group.field_count;
            match group.status.as_str() {
                "conflict" => {
                    facets.conflict_groups += 1;
                    facets.conflict_fields += group.field_count;
                }
                "confirmed" => {
                    facets.confirmed_groups += 1;
                    facets.confirmed_fields += group.field_count;
                }
                "prefill" => {
                    facets.prefill_groups += 1;
                    facets.prefill_fields += group.field_count;
                }
                "suggest" => {
                    facets.suggest_groups += 1;
                    facets.suggest_fields += group.field_count;
                }
                "none" => {
                    facets.none_groups += 1;
                    facets.none_fields += group.field_count;
                }
                "ignored" => {
                    facets.ignored_groups += 1;
                    facets.ignored_fields += group.field_count;
                }
                _ => {}
            }
        }
        facets
    }

    fn facet_matches(status: &str, facet: &str) -> bool {
        if facet.is_empty() || facet == "all" {
            return true;
        }
        status == facet || (facet == "prefill" && status == "conflict")
    }

    pub fn facet_group_names(&self, facet: &str) -> Vec<String> {
        self.groups
            .iter()
            .filter(|group| Self::facet_matches(&group.status, facet))
            .map(|group| group.name.clone())
            .collect()
    }

    pub fn similar_clusters(&self, facet: &str) -> Vec<SimilarCluster> {
        let mut buckets: HashMap<String, Vec<&GroupRow>> = HashMap::new();
        for group in &self.groups {
            if !Self::facet_matches(&group.status, facet) {
                continue;
            }
            if group.status == "confirmed" || group.status == "ignored" {
                continue;
            }
            let key = name_skeleton(&group.name);
            if key.chars().count() < 3 {
                continue;
            }
            buckets.entry(key).or_default().push(group);
        }
        let mut clusters: Vec<SimilarCluster> = buckets
            .into_iter()
            .filter(|(_, groups)| groups.len() > 1)
            .map(|(key, mut groups)| {
                groups.sort_by(|left, right| {
                    right
                        .field_count
                        .cmp(&left.field_count)
                        .then(left.name.cmp(&right.name))
                });
                let fields = groups.iter().map(|group| group.field_count).sum();
                SimilarCluster {
                    key,
                    fields,
                    groups: groups
                        .into_iter()
                        .map(|group| ClusterGroup {
                            name: group.name.clone(),
                            field_count: group.field_count,
                            table_count: group.table_count,
                            status: group.status.clone(),
                        })
                        .collect(),
                }
            })
            .collect();
        clusters.sort_by(|left, right| {
            right
                .groups
                .len()
                .cmp(&left.groups.len())
                .then(right.fields.cmp(&left.fields))
                .then(left.key.cmp(&right.key))
        });
        clusters
    }

    pub fn similar_references(&self, column: &str) -> Vec<SimilarReference> {
        let skeleton = name_skeleton(column);
        if skeleton.chars().count() < 3 {
            return Vec::new();
        }
        let own = column.trim().to_lowercase();
        let mut refs: Vec<SimilarReference> = Vec::new();
        for group in &self.groups {
            if group.name.trim().to_lowercase() == own {
                continue;
            }
            if !matches!(group.status.as_str(), "confirmed" | "prefill" | "suggest") {
                continue;
            }
            if name_skeleton(&group.name) != skeleton {
                continue;
            }
            let Some(indexes) = self.columns.get(group.name.trim()) else {
                continue;
            };
            let members: Vec<&FieldMapping> = indexes
                .iter()
                .filter_map(|index| self.registry.field_mappings.get(*index))
                .collect();
            let meaning = meaning_for_members(&members);
            if meaning.is_empty() {
                continue;
            }
            refs.push(SimilarReference {
                name: group.name.clone(),
                status: group.status.clone(),
                meaning,
                field_count: group.field_count,
                table_count: group.table_count,
            });
        }
        refs.sort_by(|left, right| {
            reference_rank(&left.status)
                .cmp(&reference_rank(&right.status))
                .then(right.field_count.cmp(&left.field_count))
                .then(left.name.cmp(&right.name))
        });
        refs.truncate(8);
        refs
    }
}

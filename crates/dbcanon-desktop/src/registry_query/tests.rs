use super::*;
use dbcanon_types::{Concept, FieldDraftState, Metric};
use std::collections::HashSet;

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{AssetStatus, ColumnRef};

    fn ev(summary: &str) -> Evidence {
        Evidence {
            kind: "sql".to_string(),
            summary: summary.to_string(),
            source: Some("core".to_string()),
            score: None,
            data_verified: false,
        }
    }

    fn sample() -> RegistryDocument {
        let mut doc = RegistryDocument::new();
        doc.concepts.push(Concept {
            id: "c_amount".to_string(),
            name: "订单金额".to_string(),
            kind: "measure".to_string(),
            entity: None,
            definition: Some("含税金额".to_string()),
            aliases: Vec::new(),
            status: AssetStatus::Inferred,
            confidence: Some(0.9),
        });
        for index in 0..10 {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: format!("t{index}"),
                    column: "amount".to_string(),
                },
                concept_id: if index < 6 {
                    Some("c_amount".to_string())
                } else {
                    None
                },
                status: if index < 3 {
                    AssetStatus::Confirmed
                } else {
                    AssetStatus::Inferred
                },
                confidence: Some(if index % 2 == 0 { 0.9 } else { 0.5 }),
                evidence: Vec::new(),
                draft: None,
                updated_at: None,
                updated_by: None,
            });
        }
        doc.metrics.push(Metric {
            id: "m_gmv".to_string(),
            name: "成交总额".to_string(),
            definition: None,
            expression: "SUM(amount)".to_string(),
            sources: vec!["t0".to_string()],
            status: AssetStatus::Inferred,
            confidence: None,
        });
        doc.issues.push(Issue {
            id: "issue_a".to_string(),
            kind: "same_name_different_meaning".to_string(),
            severity: "high".to_string(),
            evidence: vec![ev("t0 and t1 disagree in meaning")],
            status: AssetStatus::Pending,
            source: Some("core".to_string()),
        });
        doc.issues.push(Issue {
            id: "issue_b".to_string(),
            kind: "metric_conflict".to_string(),
            severity: "high".to_string(),
            evidence: vec![ev("成交总额 has two definitions")],
            status: AssetStatus::Pending,
            source: Some("core".to_string()),
        });
        doc
    }

    fn view_context() -> ViewContext<'static> {
        ViewContext {
            deferred: &[],
            lang: "zh",
        }
    }

    #[test]
    fn summary_counts_full_registry() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let summary = index.summary("ready", "", "/tmp", None, false, None);
        assert_eq!(summary.total_fields, 10);
        assert_eq!(summary.confirmed, 3);
        assert_eq!(summary.mappings_total, 10);
        assert_eq!(summary.concepts_total, 1);
        assert_eq!(summary.metrics_total, 1);
        assert_eq!(summary.issues_total, 2);
        assert_eq!(summary.actionable_total, 1);
        assert_eq!(summary.pending, 9);
    }

    #[test]
    fn mapping_page_filters_over_full_data() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let page = index.page("mappings", "t3", "", 0, 50, view_context());
        assert_eq!(page.total, 10);
        assert_eq!(page.matched, 1);
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].table.as_deref(), Some("t3"));
    }

    #[test]
    fn mapping_page_offset_slices_window() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let first = index.page("mappings", "", "", 0, 4, view_context());
        assert_eq!(first.matched, 10);
        assert_eq!(first.rows.len(), 4);
        let second = index.page("mappings", "", "", 4, 4, view_context());
        assert_eq!(second.rows.len(), 4);
        assert_ne!(first.rows[0].key, second.rows[0].key);
    }

    #[test]
    fn governance_page_contains_issues() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let page = index.page("gov_decision", "", "", 0, 50, view_context());
        assert!(page.matched >= 2);
        assert!(page
            .rows
            .iter()
            .any(|row| row.kind.as_deref() == Some("issue")));
    }

    #[test]
    fn detail_returns_full_issue() {
        let index = RegistryIndex::build(Arc::new(sample()));
        let value = index.detail("issue", None, None, Some("issue_a"));
        assert_eq!(
            value.get("id").and_then(|item| item.as_str()),
            Some("issue_a")
        );
        assert!(value.get("evidence").is_some());
    }

    #[test]
    fn groups_view_paginates_by_field_name_and_computes_status() {
        let mut doc = RegistryDocument::new();
        for (table, comment) in [("ods_member", "会员编号"), ("dwd_order", "会员编号")] {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: table.to_string(),
                    column: "member_code".to_string(),
                },
                concept_id: Some("c1".to_string()),
                status: AssetStatus::Inferred,
                confidence: None,
                evidence: Vec::new(),
                draft: Some(FieldDraftState {
                    state: "prefill".to_string(),
                    rule: "source_comment".to_string(),
                    comment: Some(comment.to_string()),
                    prefill: true,
                    needs_translation: false,
                }),
                updated_at: None,
                updated_by: None,
            });
        }
        for (table, comment) in [("ads_x", "所属部门"), ("dwd_y", "付款方式")] {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: table.to_string(),
                    column: "create_time".to_string(),
                },
                concept_id: None,
                status: AssetStatus::Inferred,
                confidence: None,
                evidence: Vec::new(),
                draft: Some(FieldDraftState {
                    state: "prefill".to_string(),
                    rule: "source_comment".to_string(),
                    comment: Some(comment.to_string()),
                    prefill: true,
                    needs_translation: false,
                }),
                updated_at: None,
                updated_by: None,
            });
        }
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "dwd_z".to_string(),
                column: "note".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        doc.issues.push(Issue {
            id: "issue_sndm".to_string(),
            kind: "same_name_different_meaning".to_string(),
            severity: "medium".to_string(),
            evidence: vec![ev(
                "字段名 create_time 在 ads_x 注释为 所属部门 在 dwd_y 注释为 付款方式",
            )],
            status: AssetStatus::Pending,
            source: Some("core".to_string()),
        });
        let index = RegistryIndex::build(Arc::new(doc));
        let page = index.page("groups", "", "", 0, 50, view_context());
        assert_eq!(page.total, 3);
        assert_eq!(page.matched, 3);
        let by_name = |name: &str| {
            page.rows
                .iter()
                .find(|row| row.name.as_deref() == Some(name))
                .cloned()
                .unwrap_or_else(|| panic!("group {name} missing"))
        };
        let member = by_name("member_code");
        assert_eq!(member.status.as_deref(), Some("prefill"));
        assert_eq!(member.field_count, Some(2));
        assert_eq!(member.table_count, Some(2));
        assert_eq!(member.caliber.as_deref(), Some("会员编号"));
        let conflict = by_name("create_time");
        assert_eq!(conflict.status.as_deref(), Some("conflict"));
        assert_eq!(conflict.meanings, Some(2));
        let forms = conflict.meaning_forms.expect("meaning forms");
        assert_eq!(forms.len(), 2);
        assert!(forms
            .iter()
            .all(|form| form.fields == 1 && !form.forms.is_empty()));
        let none = by_name("note");
        assert_eq!(none.status.as_deref(), Some("none"));
        let summary = index.summary("ready", "", "root", Some("doris".to_string()), false, None);
        let facets = summary.group_facets.expect("group facets");
        assert_eq!(facets.all_groups, 3);
        assert_eq!(facets.all_fields, 5);
        assert_eq!(facets.conflict_groups, 1);
        assert_eq!(facets.conflict_fields, 2);
        assert_eq!(facets.prefill_groups, 1);
        assert_eq!(facets.prefill_fields, 2);
        assert_eq!(facets.confirmed_groups, 0);
        assert_eq!(facets.suggest_groups, 0);
        assert_eq!(facets.none_groups, 1);
        let search = index.page("groups", "会员编号", "", 0, 50, view_context());
        assert_eq!(search.matched, 1);
        let by_comment = index.page("groups", "note", "", 0, 50, view_context());
        assert_eq!(by_comment.matched, 1);
        assert_eq!(by_comment.rows[0].name.as_deref(), Some("note"));
        let second = index.page("groups", "", "", 2, 1, view_context());
        assert_eq!(second.rows.len(), 1);
        assert_eq!(second.rows.len(), 1);
    }

    #[test]
    fn ignored_groups_leave_pending_facets_and_can_be_clustered() {
        let mut doc = RegistryDocument::new();
        let mut push = |table: &str, column: &str, comment: Option<&str>| {
            doc.field_mappings.push(FieldMapping {
                field: ColumnRef {
                    table: table.to_string(),
                    column: column.to_string(),
                },
                concept_id: None,
                status: AssetStatus::Inferred,
                confidence: None,
                evidence: Vec::new(),
                draft: comment.map(|text| FieldDraftState {
                    state: "prefill".to_string(),
                    rule: "source_comment".to_string(),
                    comment: Some(text.to_string()),
                    prefill: true,
                    needs_translation: false,
                }),
                updated_at: None,
                updated_by: None,
            });
        };
        push("ods_member", "member_code", Some("会员编号"));
        push("dwd_order", "member_code", Some("会员编号"));
        push("ads_x", "pay_amount_30d", None);
        push("ads_y", "pay_amount_60d", None);
        push("dwd_z", "note", None);
        let mut ignored = BTreeSet::new();
        ignored.insert("member_code".to_string());
        ignored.insert("note".to_string());
        let index = RegistryIndex::build_with_ignored(Arc::new(doc), &ignored);
        let ignored_page = index.page("groups", "", "ignored", 0, 50, view_context());
        assert_eq!(ignored_page.matched, 2);
        let names: HashSet<&str> = ignored_page
            .rows
            .iter()
            .filter_map(|row| row.name.as_deref())
            .collect();
        assert!(names.contains("member_code"));
        assert!(names.contains("note"));
        let none_page = index.page("groups", "", "none", 0, 50, view_context());
        assert_eq!(none_page.matched, 2);
        let summary = index.summary("ready", "", "root", None, false, None);
        let facets = summary.group_facets.expect("facets");
        assert_eq!(facets.ignored_groups, 2);
        assert_eq!(facets.ignored_fields, 3);
        assert_eq!(facets.prefill_groups, 0);
        assert_eq!(facets.none_groups, 2);
        assert_eq!(summary.ignored_groups, 2);
        assert_eq!(summary.ignored_fields, 3);
        assert_eq!(summary.pending, 2);
        assert_eq!(
            index.facet_group_names("ignored"),
            vec!["member_code".to_string(), "note".to_string()]
        );
        let clusters = index.similar_clusters("none");
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].key, "payamountd");
        assert_eq!(clusters[0].groups.len(), 2);
        assert!(index.similar_clusters("ignored").is_empty());
    }

    #[test]
    fn similar_references_collect_meaning_from_sibling_groups() {
        let mut doc = RegistryDocument::new();
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ads_a".to_string(),
                column: "pay_amount_30d".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: None,
            evidence: Vec::new(),
            draft: Some(FieldDraftState {
                state: "prefill".to_string(),
                rule: "source_comment".to_string(),
                comment: Some("近30天支付金额".to_string()),
                prefill: true,
                needs_translation: false,
            }),
            updated_at: None,
            updated_by: None,
        });
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ads_b".to_string(),
                column: "pay_amount_60d".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Inferred,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        doc.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ads_c".to_string(),
                column: "pay_amount_365d".to_string(),
            },
            concept_id: Some("c_pay".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "近一年支付金额".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        let index = RegistryIndex::build(Arc::new(doc));
        let refs = index.similar_references("pay_amount_60d");
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].name, "pay_amount_365d");
        assert_eq!(refs[0].status, "confirmed");
        assert_eq!(refs[0].meaning, "近一年支付金额");
        assert_eq!(refs[1].name, "pay_amount_30d");
        assert_eq!(refs[1].meaning, "近30天支付金额");
        assert!(index.similar_references("note").is_empty());
        assert!(index.similar_references("id").is_empty());
    }
}

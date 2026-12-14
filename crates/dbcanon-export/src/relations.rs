use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::Catalog;
use serde::{Deserialize, Serialize};

use crate::impact::{DownstreamReport, CONSUMER_VIEW};

pub const RELATION_FOREIGN_KEY: &str = "foreign_key";
pub const RELATION_VIEW_DEPENDENCY: &str = "view_dependency";
pub const RELATION_SAME_NAME: &str = "same_name";

pub const MAX_SHARED_NAME_TABLES: usize = 20;
pub const MAX_RELATIONS_PER_TABLE: usize = 12;

const KEY_NAME_SUFFIXES: [&str; 7] = ["_id", "_no", "_code", "_key", "_num", "_bh", "_sn"];
const KEY_NAME_EXACT: [&str; 3] = ["id", "guid", "uuid"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKey {
    pub table: String,
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRelation {
    pub left: String,
    pub right: String,
    pub column: String,
    pub kind: String,
    pub shared_columns: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RelationIndex {
    pub relations: Vec<TableRelation>,
    pub neighbours: BTreeMap<String, Vec<usize>>,
    pub omitted: BTreeMap<String, usize>,
}

pub fn foreign_keys_from_catalog(catalog: &dbcanon_types::Catalog) -> Vec<ForeignKey> {
    catalog
        .foreign_keys
        .constraints
        .iter()
        .flat_map(|constraint| {
            let width = constraint
                .from_columns
                .len()
                .min(constraint.to_columns.len());
            (0..width).map(move |index| ForeignKey {
                table: constraint.from_table.clone(),
                column: constraint.from_columns[index].clone(),
                ref_table: constraint.to_table.clone(),
                ref_column: constraint.to_columns[index].clone(),
            })
        })
        .collect()
}

pub fn is_key_like(column: &str) -> bool {
    let name = column.trim().to_ascii_lowercase();
    KEY_NAME_EXACT.contains(&name.as_str())
        || KEY_NAME_SUFFIXES
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

pub fn build_relations(
    catalog: &Catalog,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
) -> RelationIndex {
    let known: BTreeMap<String, String> = catalog
        .tables
        .iter()
        .map(|table| (table.name.to_ascii_lowercase(), table.name.clone()))
        .collect();
    let real = |name: &str| known.get(name).cloned().unwrap_or_else(|| name.to_string());
    let mut by_pair: BTreeMap<(String, String), TableRelation> = BTreeMap::new();
    for key in foreign_keys {
        let pair = ordered_pair(&key.table, &key.ref_table);
        if !known.contains_key(&pair.0) || !known.contains_key(&pair.1) {
            continue;
        }
        by_pair.insert(
            pair.clone(),
            TableRelation {
                left: real(&pair.0),
                right: real(&pair.1),
                column: key.column.clone(),
                kind: RELATION_FOREIGN_KEY.to_string(),
                shared_columns: 1,
            },
        );
    }
    if let Some(report) = downstream {
        for entry in &report.tables {
            if entry
                .uses
                .iter()
                .any(|reference| reference.kind == CONSUMER_VIEW)
            {
                for reference in entry.uses.iter().filter(|item| item.kind == CONSUMER_VIEW) {
                    let pair = ordered_pair(&reference.consumer, &entry.table);
                    if pair.0 == pair.1 || !known.contains_key(&pair.0) {
                        continue;
                    }
                    by_pair
                        .entry(pair.clone())
                        .or_insert_with(|| TableRelation {
                            left: real(&pair.0),
                            right: real(&pair.1),
                            column: String::new(),
                            kind: RELATION_VIEW_DEPENDENCY.to_string(),
                            shared_columns: 0,
                        });
                }
            }
        }
    }
    for (name, tables) in shared_key_columns(catalog) {
        for left in &tables {
            for right in &tables {
                if left >= right {
                    continue;
                }
                let pair = ordered_pair(left, right);
                let entry = by_pair
                    .entry(pair.clone())
                    .or_insert_with(|| TableRelation {
                        left: real(&pair.0),
                        right: real(&pair.1),
                        column: name.clone(),
                        kind: RELATION_SAME_NAME.to_string(),
                        shared_columns: 0,
                    });
                if entry.kind == RELATION_SAME_NAME {
                    entry.shared_columns += 1;
                }
            }
        }
    }
    let mut relations: Vec<TableRelation> = by_pair.into_values().collect();
    relations.sort_by(|left, right| {
        strength(&right.kind)
            .cmp(&strength(&left.kind))
            .then_with(|| right.shared_columns.cmp(&left.shared_columns))
            .then_with(|| left.left.cmp(&right.left))
            .then_with(|| left.right.cmp(&right.right))
    });
    let mut index = RelationIndex::default();
    let mut per_table: BTreeMap<String, usize> = BTreeMap::new();
    for relation in relations {
        let keep = [&relation.left, &relation.right]
            .iter()
            .all(|table| per_table.get(*table).copied().unwrap_or(0) < MAX_RELATIONS_PER_TABLE);
        if !keep {
            for table in [&relation.left, &relation.right] {
                *index.omitted.entry(table.clone()).or_default() += 1;
            }
            continue;
        }
        let position = index.relations.len();
        for table in [&relation.left, &relation.right] {
            *per_table.entry(table.clone()).or_default() += 1;
            index
                .neighbours
                .entry(table.to_ascii_lowercase())
                .or_default()
                .push(position);
        }
        index.relations.push(relation);
    }
    index
}

fn ordered_pair(left: &str, right: &str) -> (String, String) {
    let left = left.to_ascii_lowercase();
    let right = right.to_ascii_lowercase();
    if left <= right {
        (left, right)
    } else {
        (right, left)
    }
}

fn strength(kind: &str) -> u8 {
    match kind {
        RELATION_FOREIGN_KEY => 3,
        RELATION_VIEW_DEPENDENCY => 2,
        _ => 1,
    }
}

fn shared_key_columns(catalog: &Catalog) -> Vec<(String, Vec<String>)> {
    let mut index: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if is_key_like(&column.name) {
                index
                    .entry(column.name.to_ascii_lowercase())
                    .or_default()
                    .insert(table.name.clone());
            }
        }
    }
    index
        .into_iter()
        .filter(|(_, tables)| tables.len() > 1 && tables.len() <= MAX_SHARED_NAME_TABLES)
        .map(|(name, tables)| (name, tables.into_iter().collect()))
        .collect()
}

pub fn relations_for_table<'a>(index: &'a RelationIndex, table: &str) -> Vec<&'a TableRelation> {
    index
        .neighbours
        .get(&table.to_ascii_lowercase())
        .map(|positions| {
            positions
                .iter()
                .filter_map(|position| index.relations.get(*position))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn table(name: &str, columns: &[(&str, bool)]) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: columns
                .iter()
                .map(|(name, primary_key)| ColumnMeta {
                    name: name.to_string(),
                    data_type: "varchar".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: *primary_key,
                    unique: false,
                    comment_source: None,
                })
                .collect(),
        }
    }

    #[test]
    fn key_like_names_are_the_only_inferred_columns() {
        assert!(is_key_like("shop_id"));
        assert!(is_key_like("ORDER_NO"));
        assert!(is_key_like("id"));
        assert!(!is_key_like("amount"));
        assert!(!is_key_like("shop_name"));
    }

    #[test]
    fn same_name_key_columns_link_tables_both_ways() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table("orders", &[("shop_id", false), ("amount", false)]),
                table("dim_shop", &[("shop_id", true), ("shop_name", false)]),
                table("sales_copy", &[("amount", false)]),
            ],
        };
        let index = build_relations(&catalog, None, &[]);
        let relations: Vec<_> = relations_for_table(&index, "ORDERS")
            .into_iter()
            .map(|relation| {
                let other = if relation.left.eq_ignore_ascii_case("orders") {
                    &relation.right
                } else {
                    &relation.left
                };
                (other.clone(), relation.kind.clone())
            })
            .collect();
        assert_eq!(
            relations,
            vec![("dim_shop".to_string(), RELATION_SAME_NAME.to_string())]
        );
        assert_eq!(relations_for_table(&index, "dim_shop").len(), 1);
        assert!(relations_for_table(&index, "sales_copy").is_empty());
    }

    #[test]
    fn foreign_keys_and_view_dependencies_outrank_inference() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table("orders", &[("shop_id", false)]),
                table("dim_shop", &[("shop_id", true)]),
                table("v_sales", &[("amount", false)]),
            ],
        };
        let report = analyze_view("v_sales", "orders");
        let index = build_relations(
            &catalog,
            Some(&report),
            &[ForeignKey {
                table: "orders".to_string(),
                column: "shop_id".to_string(),
                ref_table: "dim_shop".to_string(),
                ref_column: "shop_id".to_string(),
            }],
        );
        let orders = relations_for_table(&index, "orders");
        let kinds: Vec<&str> = orders
            .iter()
            .map(|relation| relation.kind.as_str())
            .collect();
        assert!(kinds.contains(&RELATION_FOREIGN_KEY));
        assert!(kinds.contains(&RELATION_VIEW_DEPENDENCY));
        assert!(!kinds.contains(&RELATION_SAME_NAME));
    }

    #[test]
    fn widely_shared_names_and_unknown_foreign_keys_are_skipped() {
        let mut tables: Vec<TableMeta> = vec![table("t0", &[("shop_id", false)])];
        for number in 1..=MAX_SHARED_NAME_TABLES {
            tables.push(table(&format!("t{number}"), &[("shop_id", false)]));
        }
        let catalog = Catalog {
            tables,
            foreign_keys: Default::default(),
        };
        let index = build_relations(
            &catalog,
            None,
            &[ForeignKey {
                table: "missing".to_string(),
                column: "shop_id".to_string(),
                ref_table: "t0".to_string(),
                ref_column: "shop_id".to_string(),
            }],
        );
        assert!(index.relations.is_empty());
        assert!(relations_for_table(&index, "t0").is_empty());
    }

    #[test]
    fn per_table_cap_records_how_many_relations_were_omitted() {
        let mut tables = vec![table("hub", &[])];
        for number in 0..20 {
            let key = format!("spoke{number:02}_code");
            tables.push(table(&format!("spoke{number:02}"), &[("shop_id", false)]));
            tables[0]
                .columns
                .push(table("x", &[(key.as_str(), false)]).columns.remove(0));
            tables
                .last_mut()
                .unwrap()
                .columns
                .push(table("x", &[(key.as_str(), false)]).columns.remove(0));
        }
        let index = build_relations(
            &Catalog {
                tables,
                foreign_keys: Default::default(),
            },
            None,
            &[],
        );
        assert_eq!(
            relations_for_table(&index, "hub").len(),
            MAX_RELATIONS_PER_TABLE
        );
        assert_eq!(index.omitted.get("hub"), Some(&8));
    }

    fn analyze_view(name: &str, sql_table: &str) -> DownstreamReport {
        crate::impact::analyze_downstream(
            &Catalog {
                foreign_keys: Default::default(),
                tables: vec![table(sql_table, &[("amount", false)])],
            },
            &[dbcanon_types::Routine {
                name: name.to_string(),
                kind: "view".to_string(),
                sql: Some(format!("SELECT amount FROM {sql_table}")),
                unavailable_reason: None,
            }],
            "mysql",
            &[],
        )
        .unwrap()
    }
}

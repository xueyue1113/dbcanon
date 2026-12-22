//! Quality evaluation against the `fixtures/lineage-eval/` scenarios.
//!
//! Each scenario states the node ids and edge ids a correct analysis must produce, the issues it
//! must raise, and the edges it must never invent. Precision, recall and the refusal rate are
//! printed and asserted here; no model ever grades itself.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

use crate::lineage::{analyze_files, LineageInputFile};

const PRECISION_BAR: f64 = 0.95;
const RECALL_BAR: f64 = 0.95;
const REFUSAL_BAR: f64 = 1.0;

#[derive(Debug, Deserialize)]
struct Expected {
    scenario: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    node_ids: Vec<String>,
    #[serde(default)]
    edges: Vec<String>,
    #[serde(default)]
    issues: Vec<String>,
    #[serde(default)]
    forbidden_edges: Vec<String>,
}

struct Scenario {
    expected: Expected,
    inputs: Vec<LineageInputFile>,
}

struct Tally {
    edge_true_positive: usize,
    edge_actual: usize,
    edge_expected: usize,
    node_true_positive: usize,
    node_actual: usize,
    node_expected: usize,
    refusals_ok: usize,
    refusals_total: usize,
}

impl Tally {
    fn new() -> Self {
        Self {
            edge_true_positive: 0,
            edge_actual: 0,
            edge_expected: 0,
            node_true_positive: 0,
            node_actual: 0,
            node_expected: 0,
            refusals_ok: 0,
            refusals_total: 0,
        }
    }

    fn edge_precision(&self) -> f64 {
        ratio(self.edge_true_positive, self.edge_actual)
    }

    fn edge_recall(&self) -> f64 {
        ratio(self.edge_true_positive, self.edge_expected)
    }

    fn node_precision(&self) -> f64 {
        ratio(self.node_true_positive, self.node_actual)
    }

    fn node_recall(&self) -> f64 {
        ratio(self.node_true_positive, self.node_expected)
    }

    fn refusal_rate(&self) -> f64 {
        ratio(self.refusals_ok, self.refusals_total)
    }
}

fn ratio(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        1.0
    } else {
        part as f64 / whole as f64
    }
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/lineage-eval")
}

fn load_scenarios() -> Vec<Scenario> {
    let root = fixture_root();
    let mut directories: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", root.display()))
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    directories.sort();
    assert!(
        directories.len() >= 3,
        "expected at least three eval scenarios in {}",
        root.display()
    );
    let mut scenarios = Vec::new();
    for directory in directories {
        let expected_path = directory.join("expected.json");
        let expected: Expected =
            serde_json::from_str(&fs::read_to_string(&expected_path).unwrap_or_else(|error| {
                panic!("cannot read {}: {error}", expected_path.display())
            }))
            .unwrap_or_else(|error| panic!("cannot parse {}: {error}", expected_path.display()));
        let mut names: Vec<String> = fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()))
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name != "expected.json")
            .collect();
        names.sort();
        let mut inputs = Vec::new();
        for name in names {
            let path = directory.join(&name);
            if path.is_dir() {
                continue;
            }
            let content = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
            inputs.push(LineageInputFile::new(name, content));
        }
        scenarios.push(Scenario { expected, inputs });
    }
    scenarios
}

fn check_scenario(scenario: &Scenario, tally: &mut Tally) {
    let graph = analyze_files(&scenario.inputs);
    let actual_nodes: BTreeSet<String> = graph.nodes.iter().map(|node| node.id.clone()).collect();
    let actual_edges: BTreeSet<String> = graph.edges.iter().map(|edge| edge.id.clone()).collect();
    let expected_nodes: BTreeSet<String> = scenario.expected.node_ids.iter().cloned().collect();
    let expected_edges: BTreeSet<String> = scenario.expected.edges.iter().cloned().collect();
    let actual_issues: BTreeSet<String> = graph
        .issues
        .iter()
        .map(|issue| issue.code.clone())
        .collect();

    let node_hits = actual_nodes.intersection(&expected_nodes).count();
    let edge_hits = actual_edges.intersection(&expected_edges).count();
    tally.node_true_positive += node_hits;
    tally.node_actual += actual_nodes.len();
    tally.node_expected += expected_nodes.len();
    tally.edge_true_positive += edge_hits;
    tally.edge_actual += actual_edges.len();
    tally.edge_expected += expected_edges.len();

    let missing_edges: Vec<&String> = expected_edges.difference(&actual_edges).collect();
    let extra_edges: Vec<&String> = actual_edges.difference(&expected_edges).collect();
    let missing_nodes: Vec<&String> = expected_nodes.difference(&actual_nodes).collect();
    let extra_nodes: Vec<&String> = actual_nodes.difference(&expected_nodes).collect();

    let mut scenario_refusals = 0usize;
    let mut scenario_refusals_ok = 0usize;
    for code in &scenario.expected.issues {
        scenario_refusals += 1;
        if actual_issues.contains(code) {
            scenario_refusals_ok += 1;
        } else {
            panic!(
                "{}: expected issue {code} was not raised, got {:?}",
                scenario.expected.scenario, actual_issues
            );
        }
    }
    for fragment in &scenario.expected.forbidden_edges {
        scenario_refusals += 1;
        let invented: Vec<&String> = actual_edges
            .iter()
            .filter(|edge| edge.contains(fragment.as_str()))
            .collect();
        if invented.is_empty() {
            scenario_refusals_ok += 1;
        } else {
            panic!(
                "{}: refused relation was invented: {invented:?}",
                scenario.expected.scenario
            );
        }
    }
    tally.refusals_total += scenario_refusals;
    tally.refusals_ok += scenario_refusals_ok;

    println!(
        "scenario {} ({}): edges {}/{} matched (precision {:.4} recall {:.4}), nodes {}/{} matched (precision {:.4} recall {:.4}), refusals {}/{}",
        scenario.expected.scenario,
        scenario.expected.description,
        edge_hits,
        expected_edges.len(),
        ratio(edge_hits, actual_edges.len()),
        ratio(edge_hits, expected_edges.len()),
        node_hits,
        expected_nodes.len(),
        ratio(node_hits, actual_nodes.len()),
        ratio(node_hits, expected_nodes.len()),
        scenario_refusals_ok,
        scenario_refusals
    );
    if !missing_edges.is_empty() {
        println!("  missing edges: {missing_edges:?}");
    }
    if !extra_edges.is_empty() {
        println!("  unexpected edges: {extra_edges:?}");
    }
    if !missing_nodes.is_empty() {
        println!("  missing nodes: {missing_nodes:?}");
    }
    if !extra_nodes.is_empty() {
        println!("  unexpected nodes: {extra_nodes:?}");
    }
}

#[test]
fn eval_fixtures_meet_the_quality_bar() {
    let scenarios = load_scenarios();
    let mut tally = Tally::new();
    for scenario in &scenarios {
        check_scenario(scenario, &mut tally);
    }
    println!(
        "lineage eval overall: edge precision {:.4} ({} / {}), edge recall {:.4} ({} / {}), node precision {:.4} ({} / {}), node recall {:.4} ({} / {}), refusal rate {:.4} ({} / {})",
        tally.edge_precision(),
        tally.edge_true_positive,
        tally.edge_actual,
        tally.edge_recall(),
        tally.edge_true_positive,
        tally.edge_expected,
        tally.node_precision(),
        tally.node_true_positive,
        tally.node_actual,
        tally.node_recall(),
        tally.node_true_positive,
        tally.node_expected,
        tally.refusal_rate(),
        tally.refusals_ok,
        tally.refusals_total
    );
    assert!(
        tally.edge_precision() >= PRECISION_BAR,
        "edge precision {:.4} is below {PRECISION_BAR}",
        tally.edge_precision()
    );
    assert!(
        tally.edge_recall() >= RECALL_BAR,
        "edge recall {:.4} is below {RECALL_BAR}",
        tally.edge_recall()
    );
    assert!(
        tally.node_precision() >= PRECISION_BAR,
        "node precision {:.4} is below {PRECISION_BAR}",
        tally.node_precision()
    );
    assert!(
        tally.node_recall() >= RECALL_BAR,
        "node recall {:.4} is below {RECALL_BAR}",
        tally.node_recall()
    );
    assert!(
        tally.refusal_rate() >= REFUSAL_BAR,
        "refusal rate {:.4} is below {REFUSAL_BAR}",
        tally.refusal_rate()
    );
}

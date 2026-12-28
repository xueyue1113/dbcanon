mod helpers;
mod index;
mod pages;
mod types;

pub use types::{
    ClusterGroup, CoverageSummary, GroupFacets, GroupRow, HiddenCounts, RegistryIndex,
    RegistryPage, RegistrySummary, RowMeaning, RowMember, RowView, SimilarCluster,
    SimilarReference, SnapshotCount, SourceSummary, ViewContext,
};

#[cfg(test)]
use dbcanon_export::registry::RegistryDocument;
#[cfg(test)]
use dbcanon_types::{Evidence, FieldMapping, Issue};
#[cfg(test)]
use std::collections::BTreeSet;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
mod tests;

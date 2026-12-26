// Copyright 2026 naadir jeewa
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

use crate::core::algorithm::hit_leiden::{
    canonicalize_community_ids_in_place, compute_modularity,
};
use crate::core::config::RunConfig;
use crate::core::error::HitLeidenError;
use crate::core::partition::state::PartitionState;
use crate::core::types::{GraphInput, PartitionResult};
use ahash::{HashMap, HashMapExt, HashSet, HashSetExt};

/// Persistent community detection state that can be serialized, stored,
/// and later restored to apply incremental updates.
///
/// # Usage
///
/// ```no_run
/// use hit_leiden::{CommunityState, GraphInput, RunConfig};
///
/// // Initial run
/// let edges = GraphInput::from_unweighted_edges(vec![(0, 1), (1, 2), (2, 0)]);
/// let (state, partition) = CommunityState::initial(&edges, &RunConfig::default())?;
///
/// // Persist state (requires `serde` feature)
/// // let bytes = serde_json::to_vec(&state)?;
///
/// // Later: restore and apply delta
/// // let state: CommunityState = serde_json::from_slice(&bytes)?;
/// let delta = GraphInput::from_edges(vec![(2, 3, Some(1.0)), (3, 4, Some(1.0))]);
/// let (updated_state, updated_partition) = state.update(&delta, &RunConfig::default())?;
/// # Ok::<(), hit_leiden::HitLeidenError>(())
/// ```
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug)]
pub struct CommunityState {
    /// Internal partition state (community mappings, supergraphs, hierarchy).
    partition_state: PartitionState,
    /// The current full graph as an edge list, needed to compute modularity
    /// and to reconstruct `GraphInput` for the algorithm.
    current_edges: Vec<(usize, usize, Option<f64>)>,
    /// Current node count.
    node_count: usize,
    /// Hierarchy levels from community detection. Level 0 = finest (most
    /// communities), last = coarsest (fewest). Each entry maps node index
    /// to community ID at that level. Stored so incremental updates can
    /// return meaningful hierarchy data without full recompute.
    hierarchy_levels: Vec<Vec<usize>>,
}

/// A parent-child relationship between communities at successive hierarchy levels.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityRelation {
    /// Community ID at the finer (child) level.
    pub child_community: usize,
    /// The finer level index.
    pub child_level: usize,
    /// Community ID at the coarser (parent) level.
    pub parent_community: usize,
    /// The coarser level index.
    pub parent_level: usize,
}

impl CommunityState {
    /// Run initial community detection on a graph and return the persistent
    /// state alongside the partition result.
    pub fn initial(
        graph: &GraphInput,
        config: &RunConfig,
    ) -> Result<(Self, PartitionResult), HitLeidenError> {
        config
            .validate()
            .map_err(|e| HitLeidenError::InvalidInput(e.to_string()))?;
        graph.validate()?;

        let mut partition_state = PartitionState::identity(graph.node_count);

        let (iteration_count, hierarchy_levels) =
            crate::core::algorithm::hit_leiden::multilevel_leiden(
                &mut partition_state,
                graph,
                config.resolution,
                config.mode,
                config.max_iterations,
                &|| false,
            )?;

        canonicalize_community_ids_in_place(&mut partition_state.node_to_comm);

        let community_count = count_communities(&partition_state.node_to_comm);
        let quality_score = compute_modularity(graph, &partition_state.node_to_comm);

        let partition = PartitionResult {
            run_id: String::new(),
            node_to_community: partition_state.node_to_comm.clone(),
            hierarchy_levels,
            community_count,
            quality_score,
            iteration_count,
        };

        let state = Self {
            partition_state,
            current_edges: graph.edges.clone(),
            node_count: graph.node_count,
            hierarchy_levels: partition.hierarchy_levels.clone(),
        };

        Ok((state, partition))
    }

    /// Apply a delta graph to update the community structure incrementally.
    ///
    /// Delta edges use weight to encode changes:
    /// - Positive weight (or `None` = 1.0): add or strengthen an edge
    /// - Negative weight: remove or weaken an edge
    ///
    /// Consumes `self` and returns the updated state + new partition.
    pub fn update(
        mut self,
        delta: &GraphInput,
        config: &RunConfig,
    ) -> Result<(Self, PartitionResult), HitLeidenError> {
        config
            .validate()
            .map_err(|e| HitLeidenError::InvalidInput(e.to_string()))?;

        // Expand node count if delta introduces new nodes
        let new_node_count = self.node_count.max(delta.node_count);
        if new_node_count > self.node_count {
            self.expand_to(new_node_count);
        }

        // Run incremental HIT-Leiden
        let iteration_count = crate::core::algorithm::hit_leiden::hit_leiden(
            &mut self.partition_state,
            delta,
            config.resolution,
            config.mode,
        );

        canonicalize_community_ids_in_place(&mut self.partition_state.node_to_comm);

        // Update stored edges by applying the delta
        self.apply_edge_delta(delta);

        // Update the finest hierarchy level (level 0) with the new partition.
        // Coarser levels are approximately stable for small incremental changes.
        if !self.hierarchy_levels.is_empty() {
            self.hierarchy_levels[0] = self.partition_state.node_to_comm.clone();
            // Extend hierarchy levels if node count grew
            for level in &mut self.hierarchy_levels {
                if level.len() < self.node_count {
                    let old_len = level.len();
                    level.resize(self.node_count, 0);
                    for i in old_len..self.node_count {
                        level[i] = i;
                    }
                }
            }
        } else {
            self.hierarchy_levels = vec![self.partition_state.node_to_comm.clone()];
        }

        let full_graph = GraphInput {
            dataset_id: None,
            node_count: self.node_count,
            edges: self.current_edges.clone(),
        };

        let community_count = count_communities(&self.partition_state.node_to_comm);
        let quality_score =
            compute_modularity(&full_graph, &self.partition_state.node_to_comm);

        let partition = PartitionResult {
            run_id: String::new(),
            node_to_community: self.partition_state.node_to_comm.clone(),
            hierarchy_levels: self.hierarchy_levels.clone(),
            community_count,
            quality_score,
            iteration_count,
        };

        Ok((self, partition))
    }

    /// Get the current node count.
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    /// Get the current edge count.
    pub fn edge_count(&self) -> usize {
        self.current_edges.len()
    }

    /// Decompose the state into its constituent parts for storage.
    ///
    /// Returns `(partition_state, edges, node_count, hierarchy_levels)`.
    /// The caller is responsible for storing the `PartitionState` (the only
    /// unique data); edges and node count can typically be derived from an
    /// external source (e.g. a database edge table).
    pub fn into_parts(
        self,
    ) -> (
        PartitionState,
        Vec<(usize, usize, Option<f64>)>,
        usize,
        Vec<Vec<usize>>,
    ) {
        (
            self.partition_state,
            self.current_edges,
            self.node_count,
            self.hierarchy_levels,
        )
    }

    /// Reconstruct a `CommunityState` from previously decomposed parts.
    ///
    /// Use this when restoring from persisted storage where the
    /// `PartitionState` was stored separately from the graph edges.
    pub fn from_parts(
        partition_state: PartitionState,
        edges: Vec<(usize, usize, Option<f64>)>,
        node_count: usize,
        hierarchy_levels: Vec<Vec<usize>>,
    ) -> Self {
        Self {
            partition_state,
            current_edges: edges,
            node_count,
            hierarchy_levels,
        }
    }

    /// Borrow the internal partition state (for serialization without consuming).
    pub fn partition_state(&self) -> &PartitionState {
        &self.partition_state
    }

    /// Get the stored hierarchy levels.
    ///
    /// Level 0 = finest (most communities), last = coarsest (fewest).
    /// Each entry maps node index → community ID at that level.
    pub fn hierarchy_levels(&self) -> &[Vec<usize>] {
        &self.hierarchy_levels
    }

    /// Derive parent-child relationships between communities at successive
    /// hierarchy levels.
    ///
    /// For each community at level L, determines its parent at level L+1 by
    /// majority vote: the parent is whichever community at L+1 contains the
    /// most nodes from the child community at L.
    pub fn community_tree(&self) -> Vec<CommunityRelation> {
        let mut relations = Vec::new();
        for level in 0..self.hierarchy_levels.len().saturating_sub(1) {
            let child_assignments = &self.hierarchy_levels[level];
            let parent_assignments = &self.hierarchy_levels[level + 1];

            // Group nodes by their child community, count parent community votes
            let mut child_to_parent_votes: HashMap<usize, HashMap<usize, usize>> =
                HashMap::new();
            let len = child_assignments.len().min(parent_assignments.len());
            for i in 0..len {
                let child_comm = child_assignments[i];
                let parent_comm = parent_assignments[i];
                *child_to_parent_votes
                    .entry(child_comm)
                    .or_insert_with(HashMap::new)
                    .entry(parent_comm)
                    .or_insert(0) += 1;
            }

            // For each child community, pick the parent with the most votes
            for (child_comm, votes) in &child_to_parent_votes {
                if let Some((&parent_comm, _)) = votes.iter().max_by_key(|(_, &count)| count) {
                    relations.push(CommunityRelation {
                        child_community: *child_comm,
                        child_level: level,
                        parent_community: parent_comm,
                        parent_level: level + 1,
                    });
                }
            }
        }
        relations
    }

    /// Expand state vectors to accommodate new nodes.
    fn expand_to(&mut self, new_count: usize) {
        let old = self.node_count;
        self.node_count = new_count;

        // Extend partition state vectors
        self.partition_state.node_to_comm.resize(new_count, 0);
        for i in old..new_count {
            self.partition_state.node_to_comm[i] = i;
        }
        self.partition_state.comm_weights.resize(new_count, 0.0);
        self.partition_state.node_weights.resize(new_count, 0.0);

        for mapping in &mut self.partition_state.community_mapping_per_level {
            let prev_len = mapping.len();
            mapping.resize(new_count, 0);
            for i in prev_len..new_count {
                mapping[i] = i;
            }
        }
        for mapping in &mut self.partition_state.refined_community_mapping_per_level {
            let prev_len = mapping.len();
            mapping.resize(new_count, 0);
            for i in prev_len..new_count {
                mapping[i] = i;
            }
        }
        for mapping in &mut self.partition_state.previous_subcommunity_mapping_per_level {
            let prev_len = mapping.len();
            mapping.resize(new_count, 0);
            for i in prev_len..new_count {
                mapping[i] = i;
            }
        }
        for mapping in &mut self.partition_state.current_subcommunity_mapping_per_level {
            let prev_len = mapping.len();
            mapping.resize(new_count, 0);
            for i in prev_len..new_count {
                mapping[i] = i;
            }
        }
    }

    /// Apply delta edges to the stored edge list.
    fn apply_edge_delta(&mut self, delta: &GraphInput) {
        // Build a map of canonical edges -> weight
        let mut edge_map: HashMap<(usize, usize), f64> =
            HashMap::with_capacity(self.current_edges.len());
        for &(u, v, w) in &self.current_edges {
            let key = if u <= v { (u, v) } else { (v, u) };
            *edge_map.entry(key).or_insert(0.0) += w.unwrap_or(1.0);
        }

        // Apply delta
        for &(u, v, w) in &delta.edges {
            let key = if u <= v { (u, v) } else { (v, u) };
            *edge_map.entry(key).or_insert(0.0) += w.unwrap_or(1.0);
        }

        // Rebuild edge list, filtering out zero/negative weight edges
        self.current_edges = edge_map
            .into_iter()
            .filter(|(_, w)| *w > 1e-12)
            .map(|((u, v), w)| (u, v, Some(w)))
            .collect();
    }
}

/// Count unique community IDs.
fn count_communities(node_to_comm: &[usize]) -> usize {
    let mut seen = HashSet::new();
    for &c in node_to_comm {
        seen.insert(c);
    }
    seen.len()
}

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

use hit_leiden::{CommunityState, GraphInput, RunConfig};

#[test]
fn initial_then_incremental_update() {
    // Two triangles connected by a weak link
    let graph = GraphInput::from_edges(vec![
        (0, 1, Some(1.0)),
        (1, 2, Some(1.0)),
        (2, 0, Some(1.0)),
        (3, 4, Some(1.0)),
        (4, 5, Some(1.0)),
        (5, 3, Some(1.0)),
    ]);

    let config = RunConfig::default();
    let (state, partition) = CommunityState::initial(&graph, &config).expect("initial run");

    assert_eq!(partition.node_to_community.len(), 6);
    assert!(partition.community_count >= 1);
    assert_eq!(state.node_count(), 6);
    assert_eq!(state.edge_count(), 6);

    // Add a bridge between the two triangles and a new node
    let delta = GraphInput::from_edges(vec![
        (2, 3, Some(1.0)),
        (5, 6, Some(1.0)),
        (6, 7, Some(1.0)),
        (7, 5, Some(1.0)),
    ]);

    let (updated_state, updated_partition) =
        state.update(&delta, &config).expect("incremental update");

    // Should now have 8 nodes
    assert_eq!(updated_partition.node_to_community.len(), 8);
    assert_eq!(updated_state.node_count(), 8);
    // Original 6 edges + 4 new = 10 edges (canonical, deduplicated)
    assert!(updated_state.edge_count() >= 9);
}

#[test]
fn edge_removal_via_negative_weight() {
    let graph = GraphInput::from_edges(vec![
        (0, 1, Some(1.0)),
        (1, 2, Some(1.0)),
        (2, 0, Some(1.0)),
    ]);

    let config = RunConfig::default();
    let (state, _) = CommunityState::initial(&graph, &config).expect("initial run");
    assert_eq!(state.edge_count(), 3);

    // Remove edge (0,1) by adding negative weight
    let delta = GraphInput {
        dataset_id: None,
        node_count: 3,
        edges: vec![(0, 1, Some(-1.0))],
    };

    let (updated_state, updated_partition) =
        state.update(&delta, &config).expect("update with removal");

    assert_eq!(updated_partition.node_to_community.len(), 3);
    // One edge removed
    assert_eq!(updated_state.edge_count(), 2);
}

#[test]
fn hierarchy_levels_populated_after_initial() {
    let graph = GraphInput::from_unweighted_edges(vec![
        (0, 1),
        (1, 2),
        (2, 0),
        (3, 4),
        (4, 5),
        (5, 3),
    ]);

    let (state, partition) =
        CommunityState::initial(&graph, &RunConfig::default()).expect("initial run");

    let levels = state.hierarchy_levels();
    assert!(!levels.is_empty(), "hierarchy_levels should be non-empty after initial()");

    // Level 0 (finest) should have one entry per node
    assert_eq!(levels[0].len(), 6);

    // PartitionResult should also carry the same hierarchy
    assert_eq!(partition.hierarchy_levels.len(), levels.len());
    assert_eq!(partition.hierarchy_levels[0], levels[0]);
}

#[test]
fn hierarchy_levels_preserved_after_update() {
    let graph = GraphInput::from_unweighted_edges(vec![
        (0, 1),
        (1, 2),
        (2, 0),
        (3, 4),
        (4, 5),
        (5, 3),
    ]);

    let config = RunConfig::default();
    let (state, _) = CommunityState::initial(&graph, &config).expect("initial run");
    let initial_level_count = state.hierarchy_levels().len();

    // Add a bridge and new nodes
    let delta = GraphInput::from_edges(vec![
        (2, 3, Some(1.0)),
        (5, 6, Some(1.0)),
        (6, 7, Some(1.0)),
    ]);

    let (updated_state, updated_partition) =
        state.update(&delta, &config).expect("incremental update");

    let levels = updated_state.hierarchy_levels();
    assert!(!levels.is_empty(), "hierarchy_levels should be non-empty after update()");
    // Level count should be at least what we had initially
    assert!(
        levels.len() >= initial_level_count,
        "should not lose hierarchy levels after update"
    );

    // Level 0 should cover all 8 nodes
    assert_eq!(levels[0].len(), 8);
    // All levels should cover all 8 nodes
    for (i, level) in levels.iter().enumerate() {
        assert_eq!(
            level.len(),
            8,
            "level {} should have entries for all 8 nodes",
            i
        );
    }

    // PartitionResult should match
    assert_eq!(updated_partition.hierarchy_levels.len(), levels.len());
}

#[test]
fn community_tree_returns_valid_relations() {
    // Use a larger graph to get multiple hierarchy levels
    let graph = GraphInput::from_unweighted_edges(vec![
        (0, 1),
        (1, 2),
        (2, 0),
        (3, 4),
        (4, 5),
        (5, 3),
        (6, 7),
        (7, 8),
        (8, 6),
    ]);

    let (state, _) =
        CommunityState::initial(&graph, &RunConfig::default()).expect("initial run");

    let tree = state.community_tree();
    let levels = state.hierarchy_levels();

    if levels.len() > 1 {
        // If we have multiple levels, we should have some relations
        assert!(
            !tree.is_empty(),
            "community_tree() should return relations when multiple levels exist"
        );

        for rel in &tree {
            // Parent level should be exactly one above child level
            assert_eq!(
                rel.parent_level,
                rel.child_level + 1,
                "parent_level should be child_level + 1"
            );
            // Levels should be within bounds
            assert!(
                rel.child_level < levels.len(),
                "child_level out of bounds"
            );
            assert!(
                rel.parent_level < levels.len(),
                "parent_level out of bounds"
            );
        }
    }
    // If only 1 level, tree should be empty (no parent-child to derive)
    if levels.len() <= 1 {
        assert!(
            tree.is_empty(),
            "community_tree() should be empty with only one level"
        );
    }
}

#[test]
fn into_parts_from_parts_roundtrip_preserves_hierarchy() {
    let graph = GraphInput::from_unweighted_edges(vec![
        (0, 1),
        (1, 2),
        (2, 0),
        (3, 4),
        (4, 5),
        (5, 3),
    ]);

    let config = RunConfig::default();
    let (state, _) = CommunityState::initial(&graph, &config).expect("initial run");

    let original_levels = state.hierarchy_levels().to_vec();
    let original_node_count = state.node_count();
    let original_edge_count = state.edge_count();

    // Decompose
    let (partition_state, edges, node_count, hierarchy_levels) = state.into_parts();

    assert_eq!(node_count, original_node_count);
    assert_eq!(hierarchy_levels, original_levels);

    // Reconstruct
    let restored = CommunityState::from_parts(partition_state, edges, node_count, hierarchy_levels);

    assert_eq!(restored.node_count(), original_node_count);
    assert_eq!(restored.edge_count(), original_edge_count);
    assert_eq!(restored.hierarchy_levels(), &original_levels[..]);

    // Restored state should still support incremental updates
    let delta = GraphInput::from_edges(vec![(2, 3, Some(1.0))]);
    let (updated, partition) = restored.update(&delta, &config).expect("update after restore");
    assert_eq!(partition.node_to_community.len(), 6);
    assert!(!updated.hierarchy_levels().is_empty());
}

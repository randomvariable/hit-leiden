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

pub mod benchmark;
#[cfg(feature = "cli")]
pub mod cli;
pub mod core;

pub use core::backend::{AccelerationTarget, GraphSource};
pub use core::config::{RunConfig, RunMode};
pub use core::error::HitLeidenError;
pub use core::report::{BenchmarkOutcome, ValidationOutcome};
pub use core::community_state::{CommunityRelation, CommunityState};
pub use core::partition::state::PartitionState;
pub use core::types::{GraphInput, PartitionResult, RunOutcome};

/// Run community detection on the given graph with the specified configuration.
///
/// # Examples
///
/// ```no_run
/// use hit_leiden::{GraphInput, RunConfig, RunMode};
///
/// let graph = GraphInput::from_unweighted_edges(vec![(0, 1), (1, 2), (2, 0)]);
/// let config = RunConfig::default().with_mode(RunMode::Deterministic);
/// let outcome = hit_leiden::run(&graph, &config).unwrap();
/// let partition = outcome.into_partition().unwrap();
/// println!("communities: {:?}", partition.node_to_community);
/// ```
pub fn run(graph: &GraphInput, config: &RunConfig) -> Result<RunOutcome, HitLeidenError> {
    core::algorithm::hit_leiden::run(graph, config)
}

/// Like [`run`], but give up with [`HitLeidenError::Stopped`] soon after `stop`
/// returns `true`.
///
/// `stop` is called often, from the thread that runs the detection, so it must
/// be cheap: reading an atomic flag, for example.
pub fn run_until(
    graph: &GraphInput,
    config: &RunConfig,
    stop: &dyn Fn() -> bool,
) -> Result<RunOutcome, HitLeidenError> {
    core::algorithm::hit_leiden::run_until(graph, config, stop)
}

/// Simplified entry point: edges in, partition out. Uses default configuration.
///
/// # Examples
///
/// ```no_run
/// use hit_leiden::PartitionResult;
///
/// let edges = vec![(0, 1, None), (1, 2, None), (2, 0, None)];
/// let partition: PartitionResult = hit_leiden::run_simple(edges).unwrap();
/// println!("communities: {:?}", partition.node_to_community);
/// ```
pub fn run_simple(
    edges: Vec<(usize, usize, Option<f64>)>,
) -> Result<core::types::PartitionResult, HitLeidenError> {
    let graph = GraphInput::from_edges(edges);
    let config = RunConfig::default();
    let outcome = run(&graph, &config)?;
    outcome.into_partition()
}

pub fn project_from_neo4j(
    source_config: &core::graph::neo4j_snapshot::Neo4jSourceConfig,
    projection_config: &core::graph::neo4j_mapping::ProjectionConfig,
) -> Result<GraphInput, HitLeidenError> {
    core::graph::neo4j_snapshot::project_from_neo4j(source_config, projection_config)
}

pub fn validate(
    reference: &RunOutcome,
    candidate: &RunOutcome,
    mode: core::config::RunMode,
) -> ValidationOutcome {
    core::validation::equivalence::validate(reference, candidate, mode)
}

pub fn compare_baseline(
    baseline_commit: &str,
    candidate_commit: &str,
    benchmark_suite: &str,
    profile: &benchmark::hardware_profile::HardwareProfile,
) -> BenchmarkOutcome {
    benchmark::compare::compare_baseline(
        baseline_commit,
        candidate_commit,
        benchmark_suite,
        profile,
    )
}

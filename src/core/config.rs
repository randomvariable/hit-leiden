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

use crate::core::backend::{AccelerationTarget, GraphSource};

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Deterministic,
    Throughput,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct RunConfig {
    pub mode: RunMode,
    /// Graph source hint. Only meaningful for CLI / orchestrator usage.
    /// Library consumers using `run()` or `run_simple()` with in-memory data
    /// can leave this as `None`.
    pub graph_source: Option<GraphSource>,
    pub acceleration: AccelerationTarget,
    pub quality_tolerance: f64,
    pub max_iterations: usize,
    pub pinned_profile: Option<String>,
    /// Leiden resolution parameter (gamma). Controls community granularity.
    /// Default 1.0 matches the HIT-Leiden paper (standard modularity).
    /// Used for both movement and refinement quality functions.
    pub resolution: f64,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            mode: RunMode::Deterministic,
            graph_source: None,
            acceleration: AccelerationTarget::PureRust,
            quality_tolerance: 0.001,
            max_iterations: 10,
            pinned_profile: None,
            resolution: 1.0,
        }
    }
}

impl RunConfig {
    /// Validate the configuration.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_iterations == 0 {
            return Err("max_iterations must be > 0".to_string());
        }
        if self.quality_tolerance < 0.0 {
            return Err("quality_tolerance must be >= 0".to_string());
        }
        Ok(())
    }

    /// Set the run mode.
    pub fn with_mode(mut self, mode: RunMode) -> Self {
        self.mode = mode;
        self
    }

    /// Set the resolution parameter (gamma).
    pub fn with_resolution(mut self, r: f64) -> Self {
        self.resolution = r;
        self
    }

    /// Set the maximum number of iterations.
    pub fn with_max_iterations(mut self, n: usize) -> Self {
        self.max_iterations = n;
        self
    }

    /// Set the quality tolerance for convergence.
    pub fn with_quality_tolerance(mut self, t: f64) -> Self {
        self.quality_tolerance = t;
        self
    }

}

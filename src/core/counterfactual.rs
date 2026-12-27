//! What the causal graph says would lose its recorded causes if an event had
//! not happened.
//!
//! This follows recorded links only. It does not re-run the mission, so it
//! never predicts whether the failure would have been avoided.

use crate::core::causality::CausalGraph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

/// Effect on the causal graph of removing one event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfactualScenario {
    /// Event taken out of the graph
    pub removed_event: usize,
    /// Events downstream of the removed event
    pub affected_events: Vec<usize>,
    /// Root causes of the failure that the graph still connects to it
    pub remaining_root_causes: Vec<usize>,
}

impl CounterfactualScenario {
    /// Whether every recorded cause of the failure ran through the removed
    /// event. An unrecorded cause may still exist.
    pub fn is_only_recorded_cause(&self) -> bool {
        self.remaining_root_causes.is_empty()
    }
}

/// A link on a path to the failure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriticalCausalLink {
    /// Source event index
    pub source_event_idx: usize,
    /// Target event index
    pub target_event_idx: usize,
    /// Confidence of the link in the causal graph
    pub confidence: f32,
    /// Events downstream of the link, its target included
    pub cascade_size: usize,
    /// Whether every recorded cause of the failure runs through this link
    pub is_only_path: bool,
}

/// Counterfactual analysis result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfactualAnalysis {
    /// Original failure event
    pub failure_event_idx: usize,
    /// Links on paths to the failure: only paths first, then by confidence
    pub critical_links: Vec<CriticalCausalLink>,
    /// One scenario for each event upstream of the failure
    pub scenarios: Vec<CounterfactualScenario>,
}

/// Counterfactual analyzer
pub struct CounterfactualAnalyzer<'a> {
    graph: &'a CausalGraph,
}

impl<'a> CounterfactualAnalyzer<'a> {
    pub fn new(graph: &'a CausalGraph) -> Self {
        CounterfactualAnalyzer { graph }
    }

    /// Take `event_idx` out of the graph and see what still leads to the failure.
    ///
    /// Returns `None` when the event is not a recorded cause of the failure.
    pub fn scenario_remove_event(
        &self,
        event_idx: usize,
        failure_idx: usize,
    ) -> Option<CounterfactualScenario> {
        let affected_events = self.downstream(event_idx);
        if event_idx == failure_idx || !affected_events.contains(&failure_idx) {
            return None;
        }
        Some(CounterfactualScenario {
            removed_event: event_idx,
            affected_events,
            remaining_root_causes: self.root_causes(failure_idx, |source, _| source != event_idx),
        })
    }

    /// Links on the paths that lead to the failure
    pub fn identify_critical_links(&self, failure_idx: usize) -> Vec<CriticalCausalLink> {
        let mut upstream = self.upstream(failure_idx, |_, _| true);
        upstream.insert(failure_idx);

        let mut links: Vec<CriticalCausalLink> = self
            .graph
            .links()
            .iter()
            .filter(|link| upstream.contains(&link.target_event_idx))
            .map(|link| {
                let ends = (link.source_event_idx, link.target_event_idx);
                CriticalCausalLink {
                    source_event_idx: ends.0,
                    target_event_idx: ends.1,
                    confidence: link.confidence,
                    cascade_size: self.downstream(ends.1).len() + 1,
                    is_only_path: self
                        .root_causes(failure_idx, |source, target| (source, target) != ends)
                        .is_empty(),
                }
            })
            .collect();
        links.sort_by(|a, b| {
            b.is_only_path
                .cmp(&a.is_only_path)
                .then_with(|| b.confidence.total_cmp(&a.confidence))
        });
        links
    }

    /// Full analysis, or `None` when the graph holds no cause for the failure
    pub fn analyze(&self, failure_idx: usize) -> Option<CounterfactualAnalysis> {
        let critical_links = self.identify_critical_links(failure_idx);
        if critical_links.is_empty() {
            return None;
        }
        Some(CounterfactualAnalysis {
            failure_event_idx: failure_idx,
            critical_links,
            scenarios: self
                .upstream(failure_idx, |_, _| true)
                .into_iter()
                .filter_map(|event| self.scenario_remove_event(event, failure_idx))
                .collect(),
        })
    }

    fn downstream(&self, event_idx: usize) -> Vec<usize> {
        let mut seen = HashSet::from([event_idx]);
        let mut queue = vec![event_idx];
        while let Some(current) = queue.pop() {
            for link in self.graph.get_direct_effects(current) {
                if seen.insert(link.target_event_idx) {
                    queue.push(link.target_event_idx);
                }
            }
        }
        seen.remove(&event_idx);
        let mut events: Vec<usize> = seen.into_iter().collect();
        events.sort_unstable();
        events
    }

    /// Events that lead to `event_idx` through the links `keep` accepts
    fn upstream(&self, event_idx: usize, keep: impl Fn(usize, usize) -> bool) -> BTreeSet<usize> {
        let mut seen = BTreeSet::new();
        let mut queue = vec![event_idx];
        while let Some(current) = queue.pop() {
            for link in self.graph.get_direct_causes(current) {
                let source = link.source_event_idx;
                if keep(source, current) && source != event_idx && seen.insert(source) {
                    queue.push(source);
                }
            }
        }
        seen
    }

    /// Upstream events that have no recorded cause of their own. An event that
    /// only lost its causes to `keep` does not become a root cause.
    fn root_causes(&self, event_idx: usize, keep: impl Fn(usize, usize) -> bool) -> Vec<usize> {
        self.upstream(event_idx, keep)
            .into_iter()
            .filter(|&event| self.graph.get_direct_causes(event).is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::causality::CausalLink;

    /// 0 and 1 both cause 2; 2 causes 3; 3 causes 4 (the failure). 5 is unrelated.
    fn graph() -> CausalGraph {
        let mut graph = CausalGraph::new();
        for (source, target, confidence) in [(0, 2, 0.9), (1, 2, 0.7), (2, 3, 0.8), (3, 4, 0.95)] {
            graph.add_link(CausalLink::new(
                source,
                target,
                "test".to_string(),
                confidence,
                10,
            ));
        }
        graph
    }

    #[test]
    fn one_of_two_causes_leaves_the_other() {
        let graph = graph();
        let analyzer = CounterfactualAnalyzer::new(&graph);
        let scenario = analyzer.scenario_remove_event(0, 4).unwrap();
        assert_eq!(scenario.affected_events, vec![2, 3, 4]);
        assert_eq!(scenario.remaining_root_causes, vec![1]);
        assert!(!scenario.is_only_recorded_cause());
    }

    #[test]
    fn a_shared_step_is_the_only_recorded_cause() {
        let graph = graph();
        let analyzer = CounterfactualAnalyzer::new(&graph);
        for event in [2, 3] {
            let scenario = analyzer.scenario_remove_event(event, 4).unwrap();
            assert!(scenario.is_only_recorded_cause(), "event {event}");
        }
    }

    #[test]
    fn an_unrelated_event_has_no_scenario() {
        let graph = graph();
        let analyzer = CounterfactualAnalyzer::new(&graph);
        assert!(analyzer.scenario_remove_event(5, 4).is_none());
        assert!(analyzer.scenario_remove_event(4, 4).is_none());
        assert!(analyzer.analyze(5).is_none());
    }

    #[test]
    fn links_are_ranked_from_the_graph() {
        let graph = graph();
        let analysis = CounterfactualAnalyzer::new(&graph).analyze(4).unwrap();
        let ends: Vec<_> = analysis
            .critical_links
            .iter()
            .map(|l| (l.source_event_idx, l.target_event_idx, l.is_only_path))
            .collect();
        assert_eq!(
            ends,
            vec![(3, 4, true), (2, 3, true), (0, 2, false), (1, 2, false)]
        );
        assert_eq!(analysis.critical_links[0].cascade_size, 1);
        assert_eq!(analysis.scenarios.len(), 4);
    }

    #[test]
    fn a_cycle_terminates() {
        let mut graph = graph();
        graph.add_link(CausalLink::new(3, 2, "loop".to_string(), 0.5, 10));
        assert!(CounterfactualAnalyzer::new(&graph).analyze(4).is_some());
    }
}

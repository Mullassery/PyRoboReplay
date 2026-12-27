use crate::core::event::MissionEvent;
/// Counterfactual Analysis Engine - Generate "what if?" alternative histories
use crate::phase16::causal_builder::CausalGraphV2;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum QueryType {
    RemoveNode,        // "What if this decision didn't happen?"
    ReplaceNode,       // "What if this decision was different?"
    ModifyEdgeWeight,  // "What if factor A was stronger?"
    RemoveEdge,        // "What if this causal link didn't exist?"
    ParallelDecisions, // "What if we chose alternative B instead of A?"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfactualQuery {
    pub query_type: String,
    pub target_node_id: String,
    pub parameter: Option<String>, // e.g., new confidence, alternative action
    pub timestamp: i64,
}

impl CounterfactualQuery {
    pub fn remove_node(node_id: String) -> Self {
        CounterfactualQuery {
            query_type: "remove_node".to_string(),
            target_node_id: node_id,
            parameter: None,
            timestamp: chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        }
    }

    pub fn replace_node(node_id: String, new_value: String) -> Self {
        CounterfactualQuery {
            query_type: "replace_node".to_string(),
            target_node_id: node_id,
            parameter: Some(new_value),
            timestamp: chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        }
    }

    pub fn modify_edge_weight(source_id: String, target_id: String, new_confidence: f32) -> Self {
        CounterfactualQuery {
            query_type: "modify_edge_weight".to_string(),
            target_node_id: format!("{}→{}", source_id, target_id),
            parameter: Some(new_confidence.to_string()),
            timestamp: chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        }
    }
}

/// What a counterfactual query can establish from the recording.
///
/// The analyzer follows the causal graph; it does not re-run the mission. The
/// alternative outcome, its size and its confidence are therefore `None` until
/// a simulation supplies them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfactualResult {
    pub query: CounterfactualQuery,
    pub original_outcome: String,
    pub alternative_outcome: Option<String>,
    /// First event downstream of the target, if there is one
    pub divergence_point: Option<usize>,
    pub outcome_change_magnitude: Option<f32>,
    pub confidence: Option<f32>,
    /// Events reachable from the target through causal edges
    pub affected_events: Vec<usize>,
    pub summary: String,
}

pub struct CounterfactualAnalyzer {
    graph: CausalGraphV2,
    baseline_outcome: String,
    #[allow(dead_code)]
    events: Vec<MissionEvent>,
}

impl CounterfactualAnalyzer {
    pub fn new(graph: CausalGraphV2, baseline_outcome: String, events: Vec<MissionEvent>) -> Self {
        CounterfactualAnalyzer {
            graph,
            baseline_outcome,
            events,
        }
    }

    /// Find which recorded events depend on the target of the query
    pub fn analyze_counterfactual(&self, query: CounterfactualQuery) -> CounterfactualResult {
        let affected = self.downstream_events(&query.target_node_id);
        let summary = format!(
            "{} recorded event(s) are downstream of {} in the causal graph. \
             The alternative outcome was not simulated.",
            affected.len(),
            query.target_node_id
        );

        CounterfactualResult {
            query,
            original_outcome: self.baseline_outcome.clone(),
            alternative_outcome: None,
            divergence_point: affected.first().copied(),
            outcome_change_magnitude: None,
            confidence: None,
            affected_events: affected,
            summary,
        }
    }

    /// `target` is a node id, or `source→target` for an edge query.
    fn downstream_events(&self, target: &str) -> Vec<usize> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: Vec<&str> = Vec::new();
        match target.split_once('→') {
            Some((_, edge_target)) => {
                seen.insert(edge_target);
                queue.push(edge_target);
            }
            None => queue.push(target),
        }
        while let Some(current) = queue.pop() {
            for edge in &self.graph.edges {
                if edge.source_id == current
                    && edge.target_id != target
                    && seen.insert(&edge.target_id)
                {
                    queue.push(&edge.target_id);
                }
            }
        }

        let mut affected: Vec<usize> = seen
            .into_iter()
            .filter_map(|id| id.strip_prefix("event_")?.parse().ok())
            .collect();
        affected.sort_unstable();
        affected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_counterfactual_query_creation() {
        let query = CounterfactualQuery::remove_node("decision_1".to_string());
        assert_eq!(query.query_type, "remove_node");
        assert_eq!(query.target_node_id, "decision_1");
    }

    #[test]
    fn test_replace_node_query() {
        let query = CounterfactualQuery::replace_node(
            "decision_1".to_string(),
            "alternative_B".to_string(),
        );
        assert_eq!(query.query_type, "replace_node");
        assert_eq!(query.parameter, Some("alternative_B".to_string()));
    }

    #[test]
    fn reports_dependents_without_predicting_an_outcome() {
        let graph: CausalGraphV2 = serde_json::from_value(serde_json::json!({
            "vertices": [],
            "edges": [
                {"source_id": "event_0", "target_id": "event_1", "edge_type": "causal",
                 "confidence": 0.8, "time_gap_ms": 10, "evidence": []},
                {"source_id": "event_1", "target_id": "event_2", "edge_type": "causal",
                 "confidence": 0.8, "time_gap_ms": 10, "evidence": []}
            ],
            "timestamp_ns": 0
        }))
        .unwrap();
        let analyzer = CounterfactualAnalyzer::new(graph, "Mission failed".to_string(), vec![]);

        let result =
            analyzer.analyze_counterfactual(CounterfactualQuery::remove_node("event_0".into()));
        assert_eq!(result.affected_events, vec![1, 2]);
        assert_eq!(result.divergence_point, Some(1));
        assert_eq!(result.alternative_outcome, None);
        assert_eq!(result.confidence, None);

        let edge = CounterfactualQuery::modify_edge_weight("event_1".into(), "event_2".into(), 0.1);
        assert_eq!(
            analyzer.analyze_counterfactual(edge).affected_events,
            vec![2]
        );
    }
}

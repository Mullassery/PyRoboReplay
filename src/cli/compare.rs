//! Side-by-side comparison of two recorded missions.

use crate::core::anomaly_detector::AnomalyDetector;
use crate::core::event::MissionRecord;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// What one recording contains.
#[derive(Debug, Serialize)]
pub struct MissionSummary {
    pub source: String,
    pub events: usize,
    pub duration_seconds: f64,
    pub event_counts: BTreeMap<String, usize>,
    /// Recorded messages that did not become events, by topic
    pub undecoded_counts: BTreeMap<String, usize>,
    pub failure_counts: BTreeMap<String, usize>,
}

impl MissionSummary {
    pub fn new(source: &str, mission: &MissionRecord) -> Self {
        let mut event_counts = BTreeMap::new();
        for event in &mission.events {
            *event_counts
                .entry(event.event_type().to_string())
                .or_insert(0) += 1;
        }
        let mut failure_counts = BTreeMap::new();
        for failure in AnomalyDetector::new(mission.events.clone()).detect_all() {
            *failure_counts.entry(failure.failure_type).or_insert(0) += 1;
        }
        let first = mission.events.iter().map(|e| e.timestamp()).min();
        let last = mission.events.iter().map(|e| e.timestamp()).max();
        MissionSummary {
            source: source.to_string(),
            events: mission.events.len(),
            duration_seconds: match (first, last) {
                (Some(first), Some(last)) => (last - first).as_seconds_f64(),
                _ => 0.0,
            },
            event_counts,
            undecoded_counts: mission
                .topics
                .iter()
                .filter(|t| t.undecoded > 0)
                .map(|t| (t.name.clone(), t.undecoded))
                .collect(),
            failure_counts,
        }
    }
}

/// Two recordings compared by content.
///
/// This compares totals. It does not align the missions in time or look for
/// the point where they diverge.
#[derive(Debug, Serialize)]
pub struct MissionComparison {
    pub first: MissionSummary,
    pub second: MissionSummary,
}

impl MissionComparison {
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "First:  {}\nSecond: {}\n\n{:<28}{:>12}{:>12}{:>12}\n",
            self.first.source, self.second.source, "", "first", "second", "change"
        );
        text.push_str(&format!(
            "{:<28}{:>12.2}{:>12.2}{:>+12.2}\n",
            "duration (s)",
            self.first.duration_seconds,
            self.second.duration_seconds,
            self.second.duration_seconds - self.first.duration_seconds
        ));
        text.push_str(&row("events", self.first.events, self.second.events));
        text.push_str("\nEvents by type\n");
        text.push_str(&rows(&self.first.event_counts, &self.second.event_counts));
        text.push_str("\nMessages not decoded, by topic\n");
        text.push_str(&rows(
            &self.first.undecoded_counts,
            &self.second.undecoded_counts,
        ));
        text.push_str("\nDetected failures by type\n");
        text.push_str(&rows(
            &self.first.failure_counts,
            &self.second.failure_counts,
        ));
        text.push_str("\nTotals only: the missions are not aligned in time.\n");
        text
    }
}

fn row(name: &str, first: usize, second: usize) -> String {
    format!(
        "{name:<28}{first:>12}{second:>12}{:>+12}\n",
        second as i64 - first as i64
    )
}

fn rows(first: &BTreeMap<String, usize>, second: &BTreeMap<String, usize>) -> String {
    let names: BTreeSet<&String> = first.keys().chain(second.keys()).collect();
    if names.is_empty() {
        return "none\n".to_string();
    }
    let count = |counts: &BTreeMap<String, usize>, name| counts.get(name).copied().unwrap_or(0);
    names
        .into_iter()
        .map(|name| row(name, count(first, name), count(second, name)))
        .collect()
}

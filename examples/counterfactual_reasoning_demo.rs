use pyroboreplay::core::{CausalGraph, CausalLink, CounterfactualAnalyzer};

/// Example graph, not a recording: which events stand between the causes and
/// the failure? The analyzer reads the graph and does not predict an outcome.
fn main() {
    let names = [
        "greedy path chosen",
        "obstacle detected",
        "long detour",
        "extended driving",
        "battery critical",
    ];
    let mut graph = CausalGraph::new();
    for (source, target, confidence) in [(0, 2, 0.9), (1, 2, 0.7), (2, 3, 0.85), (3, 4, 0.95)] {
        graph.add_link(CausalLink::new(
            source,
            target,
            "example".to_string(),
            confidence,
            1000,
        ));
    }

    let Some(analysis) = CounterfactualAnalyzer::new(&graph).analyze(4) else {
        println!("No recorded cause");
        return;
    };
    for link in &analysis.critical_links {
        println!(
            "{} -> {} (confidence {:.2}, only path: {})",
            names[link.source_event_idx],
            names[link.target_event_idx],
            link.confidence,
            link.is_only_path
        );
    }
    for scenario in &analysis.scenarios {
        let remaining: Vec<&str> = scenario
            .remaining_root_causes
            .iter()
            .map(|&event| names[event])
            .collect();
        println!(
            "Without \"{}\": remaining recorded causes: {remaining:?}",
            names[scenario.removed_event]
        );
    }
}

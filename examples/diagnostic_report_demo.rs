use pyroboreplay::core::{DiagnosticReportGenerator, ReportFormat};

/// The report prints what the caller supplies and marks everything else as not
/// analysed. The root-cause text below is example input, not a finding.
fn main() {
    let generator =
        DiagnosticReportGenerator::new("warehouse_exploration_001", "navigation_deadlock")
            .with_root_cause("Example input: an obstacle blocked every path to the goal.");

    for (name, format) in [
        ("MARKDOWN", ReportFormat::Markdown),
        ("PLAIN TEXT", ReportFormat::PlainText),
        ("JSON", ReportFormat::Json),
        ("HTML", ReportFormat::Html),
    ] {
        println!("--- {name} ---\n{}\n", generator.generate_formatted(format));
    }
}

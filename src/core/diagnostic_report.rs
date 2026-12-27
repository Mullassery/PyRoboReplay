use crate::core::root_cause::RootCauseAnalysis;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Executive summary of diagnostic analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutiveSummary {
    /// Mission ID
    pub mission_id: String,
    /// Timestamp when report was generated
    pub generated_at: DateTime<Utc>,
    /// Failure type
    pub failure_type: String,
    /// One-line summary
    pub summary: String,
    /// Severity (critical, high, medium, low)
    pub severity: String,
    /// Diagnostic confidence (0.0-1.0), or `None` when no analysis supplied one
    pub diagnostic_confidence: Option<f32>,
}

/// Text used for a section nobody supplied an analysis for.
const NOT_ANALYSED: &str = "Not analysed.";

/// Detailed diagnostic report section
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticSection {
    /// Section title
    pub title: String,
    /// Section content (markdown format)
    pub content: String,
    /// Confidence in this analysis (0.0-1.0), or `None` when it was not measured
    pub confidence: Option<f32>,
    /// Data points supporting this section
    pub evidence: Vec<String>,
}

/// Complete diagnostic report
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticReport {
    /// Report metadata
    pub executive_summary: ExecutiveSummary,
    /// Root cause analysis section
    pub root_cause_section: DiagnosticSection,
    /// Impact analysis section
    pub impact_section: DiagnosticSection,
    /// Counterfactual analysis section
    pub counterfactual_section: DiagnosticSection,
    /// Recommendations section
    pub recommendations_section: DiagnosticSection,
    /// Report format version
    pub version: String,
}

/// Report format specifier
#[derive(Debug, Clone, Copy)]
pub enum ReportFormat {
    /// Human-readable markdown
    Markdown,
    /// Machine-readable JSON
    Json,
    /// Plain text format
    PlainText,
    /// HTML for web viewing
    Html,
}

/// Diagnostic report generator.
///
/// The report contains only what the caller supplies. A section without an
/// analysis says so, and a confidence nobody measured is reported as absent.
pub struct DiagnosticReportGenerator {
    mission_id: String,
    failure_type: String,
    root_cause: String,
    root_cause_confidence: Option<f32>,
    root_cause_evidence: Vec<String>,
    impact: String,
    counterfactual: String,
    recommendations: String,
}

impl DiagnosticReportGenerator {
    /// Create new report generator
    pub fn new(mission_id: &str, failure_type: &str) -> Self {
        DiagnosticReportGenerator {
            mission_id: mission_id.to_string(),
            failure_type: failure_type.to_string(),
            root_cause: String::new(),
            root_cause_confidence: None,
            root_cause_evidence: Vec::new(),
            impact: String::new(),
            counterfactual: String::new(),
            recommendations: String::new(),
        }
    }

    /// Set root cause analysis section from text
    pub fn with_root_cause(mut self, analysis: &str) -> Self {
        self.root_cause = analysis.to_string();
        self
    }

    /// Set the root cause section, its confidence and its evidence from an analysis
    pub fn with_root_cause_analysis(mut self, analysis: &RootCauseAnalysis) -> Self {
        if let Some(cause) = &analysis.most_likely_cause {
            self.root_cause = cause.explanation.clone();
            self.root_cause_confidence = Some(analysis.diagnostic_confidence);
            self.root_cause_evidence = cause
                .causal_chain
                .iter()
                .map(|idx| format!("event_{idx}"))
                .collect();
        }
        self
    }

    /// Set impact analysis section
    pub fn with_impact(mut self, analysis: &str) -> Self {
        self.impact = analysis.to_string();
        self
    }

    /// Set counterfactual analysis section
    pub fn with_counterfactual(mut self, analysis: &str) -> Self {
        self.counterfactual = analysis.to_string();
        self
    }

    /// Set recommendations section
    pub fn with_recommendations(mut self, recs: &str) -> Self {
        self.recommendations = recs.to_string();
        self
    }

    /// Generate full diagnostic report
    pub fn generate(&self) -> DiagnosticReport {
        let mut root_cause_section = section("Root Cause Analysis", &self.root_cause);
        root_cause_section.confidence = self.root_cause_confidence;
        root_cause_section.evidence = self.root_cause_evidence.clone();

        DiagnosticReport {
            executive_summary: ExecutiveSummary {
                mission_id: self.mission_id.clone(),
                generated_at: Utc::now(),
                failure_type: self.failure_type.clone(),
                summary: format!("Failure type: {}", self.failure_type),
                severity: assess_severity(&self.failure_type).to_string(),
                diagnostic_confidence: self.root_cause_confidence,
            },
            root_cause_section,
            impact_section: section("Impact Analysis", &self.impact),
            counterfactual_section: section("Counterfactual Analysis", &self.counterfactual),
            recommendations_section: section("Recommendations", &self.recommendations),
            version: "2.0".to_string(),
        }
    }

    /// Generate report in specified format
    pub fn generate_formatted(&self, format: ReportFormat) -> String {
        let report = self.generate();

        match format {
            ReportFormat::Markdown => format_markdown(&report),
            ReportFormat::Json => {
                serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
            }
            ReportFormat::PlainText => format_plain_text(&report),
            ReportFormat::Html => format_html(&report),
        }
    }
}

impl DiagnosticReport {
    fn sections(&self) -> [&DiagnosticSection; 4] {
        [
            &self.root_cause_section,
            &self.impact_section,
            &self.counterfactual_section,
            &self.recommendations_section,
        ]
    }
}

fn section(title: &str, content: &str) -> DiagnosticSection {
    DiagnosticSection {
        title: title.to_string(),
        content: if content.is_empty() {
            NOT_ANALYSED.to_string()
        } else {
            content.to_string()
        },
        confidence: None,
        evidence: Vec::new(),
    }
}

/// Severity by failure type; a type without a rule is "unrated".
fn assess_severity(failure_type: &str) -> &'static str {
    match failure_type {
        "collision" => "critical",
        "navigation_deadlock" | "battery_drain" | "communication_failure" => "high",
        "coverage_gap" => "medium",
        _ => "unrated",
    }
}

fn confidence_text(confidence: Option<f32>) -> String {
    match confidence {
        Some(value) => format!("{:.0}%", value * 100.0),
        None => "not measured".to_string(),
    }
}

fn format_markdown(report: &DiagnosticReport) -> String {
    let summary = &report.executive_summary;
    let mut text = format!(
        "# Diagnostic Report: {}\n\n## Executive Summary\n\
        - **Mission ID**: {}\n\
        - **Generated**: {}\n\
        - **Severity**: {}\n\
        - **Diagnostic Confidence**: {}\n",
        summary.summary,
        summary.mission_id,
        summary.generated_at,
        summary.severity,
        confidence_text(summary.diagnostic_confidence),
    );
    for section in report.sections() {
        text.push_str(&format!("\n## {}\n{}\n", section.title, section.content));
        if let Some(confidence) = section.confidence {
            text.push_str(&format!(
                "**Confidence**: {}\n",
                confidence_text(Some(confidence))
            ));
        }
        if !section.evidence.is_empty() {
            text.push_str(&format!("**Evidence**: {}\n", section.evidence.join(", ")));
        }
    }
    text
}

fn format_plain_text(report: &DiagnosticReport) -> String {
    let summary = &report.executive_summary;
    let rule = "=".repeat(80);
    let mut text = format!(
        "DIAGNOSTIC REPORT: {}\n\n{rule}\nEXECUTIVE SUMMARY\n{rule}\n\
        Mission ID: {}\nSeverity: {}\nDiagnostic Confidence: {}\n",
        summary.summary,
        summary.mission_id,
        summary.severity,
        confidence_text(summary.diagnostic_confidence),
    );
    for section in report.sections() {
        text.push_str(&format!(
            "\n{rule}\n{}\n{rule}\n{}\n",
            section.title.to_uppercase(),
            section.content
        ));
        if let Some(confidence) = section.confidence {
            text.push_str(&format!(
                "Confidence: {}\n",
                confidence_text(Some(confidence))
            ));
        }
        if !section.evidence.is_empty() {
            text.push_str(&format!("Evidence: {}\n", section.evidence.join(", ")));
        }
    }
    text
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn format_html(report: &DiagnosticReport) -> String {
    let summary = &report.executive_summary;
    let mut html = format!(
        "<!DOCTYPE html>\n<html>\n<head><title>Diagnostic Report</title>\n\
        <style>body {{ font-family: Arial; margin: 20px; }}</style>\n</head>\n<body>\n\
        <h1>Diagnostic Report: {}</h1>\n<h2>Executive Summary</h2>\n\
        <p><strong>Mission ID:</strong> {}</p>\n\
        <p><strong>Severity:</strong> {}</p>\n\
        <p><strong>Diagnostic Confidence:</strong> {}</p>\n",
        escape_html(&summary.summary),
        escape_html(&summary.mission_id),
        summary.severity,
        confidence_text(summary.diagnostic_confidence),
    );
    for section in report.sections() {
        html.push_str(&format!(
            "<h2>{}</h2>\n<p>{}</p>\n",
            section.title,
            escape_html(&section.content)
        ));
        if let Some(confidence) = section.confidence {
            html.push_str(&format!(
                "<p><em>Confidence: {}</em></p>\n",
                confidence_text(Some(confidence))
            ));
        }
        if !section.evidence.is_empty() {
            html.push_str(&format!(
                "<p>Evidence: {}</p>\n",
                escape_html(&section.evidence.join(", "))
            ));
        }
    }
    html.push_str("</body>\n</html>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_report_generator_creation() {
        let gen = DiagnosticReportGenerator::new("mission_001", "navigation_deadlock");
        assert_eq!(gen.mission_id, "mission_001");
        assert_eq!(gen.failure_type, "navigation_deadlock");
    }

    #[test]
    fn test_with_root_cause() {
        let gen = DiagnosticReportGenerator::new("mission_001", "deadlock")
            .with_root_cause("Obstacle detected");
        assert_eq!(gen.root_cause, "Obstacle detected");
    }

    #[test]
    fn test_with_counterfactual() {
        let gen = DiagnosticReportGenerator::new("mission_001", "deadlock")
            .with_counterfactual("Alternative paths exhausted");
        assert_eq!(gen.counterfactual, "Alternative paths exhausted");
    }

    #[test]
    fn test_with_recommendations() {
        let gen = DiagnosticReportGenerator::new("mission_001", "deadlock")
            .with_recommendations("Implement timeout");
        assert_eq!(gen.recommendations, "Implement timeout");
    }

    #[test]
    fn test_generate_report() {
        let gen = DiagnosticReportGenerator::new("mission_001", "battery_drain")
            .with_root_cause("Suboptimal path planning")
            .with_counterfactual("Optimal planning would prevent")
            .with_recommendations("Switch to A* algorithm");

        let report = gen.generate();
        assert_eq!(report.executive_summary.mission_id, "mission_001");
        assert_eq!(report.executive_summary.failure_type, "battery_drain");
        assert!(!report.root_cause_section.content.is_empty());
    }

    #[test]
    fn test_severity_assessment() {
        let gen = DiagnosticReportGenerator::new("m1", "collision");
        let report = gen.generate();
        assert_eq!(report.executive_summary.severity, "critical");

        let gen2 = DiagnosticReportGenerator::new("m2", "coverage_gap");
        let report2 = gen2.generate();
        assert_eq!(report2.executive_summary.severity, "medium");
    }

    #[test]
    fn test_format_markdown() {
        let gen = DiagnosticReportGenerator::new("mission_001", "deadlock");
        let md = gen.generate_formatted(ReportFormat::Markdown);
        assert!(md.contains("# Diagnostic Report"));
        assert!(md.contains("mission_001"));
    }

    #[test]
    fn test_format_plain_text() {
        let gen = DiagnosticReportGenerator::new("mission_001", "deadlock");
        let txt = gen.generate_formatted(ReportFormat::PlainText);
        assert!(txt.contains("DIAGNOSTIC REPORT"));
        assert!(txt.contains("mission_001"));
    }

    #[test]
    fn report_states_only_what_it_was_given() {
        let gen = DiagnosticReportGenerator::new("m1", "something_new");
        let report = gen.generate();
        assert_eq!(report.executive_summary.severity, "unrated");
        assert_eq!(report.executive_summary.diagnostic_confidence, None);
        for section in report.sections() {
            assert_eq!(section.content, NOT_ANALYSED);
            assert_eq!(section.confidence, None);
            assert!(section.evidence.is_empty());
        }
        for format in [
            ReportFormat::Markdown,
            ReportFormat::PlainText,
            ReportFormat::Html,
        ] {
            let text = gen.generate_formatted(format);
            assert!(!text.contains('%'), "no percentage was supplied: {text}");
        }
    }

    #[test]
    fn html_escapes_supplied_text() {
        let html = DiagnosticReportGenerator::new("m1", "collision")
            .with_root_cause("<script>x</script>")
            .generate_formatted(ReportFormat::Html);
        assert!(!html.contains("<script>"));
    }
}

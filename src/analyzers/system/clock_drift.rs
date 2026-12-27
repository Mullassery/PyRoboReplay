//! Clock Drift Detector
//!
//! Detects sensor clock synchronization issues and timing problems.

use crate::analyzers::{
    Evidence, GapDetector, MissionAnalysisData, RealityDomain, RealityGapFinding, Severity,
};
use std::collections::HashMap;

pub struct ClockDriftDetector;

impl Default for ClockDriftDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockDriftDetector {
    pub fn new() -> Self {
        ClockDriftDetector
    }

    /// Look for a sensor whose message interval changes steadily over the recording.
    ///
    /// One timestamp per message cannot separate a drifting clock from a sensor
    /// that is slowing down, so the finding reports the trend and names both.
    pub fn analyze_sensor_timing(
        &self,
        message_timestamps: &[crate::analyzers::MessageTimestamp],
    ) -> Option<RealityGapFinding> {
        if message_timestamps.len() < 20 {
            return None;
        }

        // Group by sensor
        let mut sensor_messages: HashMap<String, Vec<f32>> = HashMap::new();
        for msg in message_timestamps {
            sensor_messages
                .entry(msg.sensor_id.clone())
                .or_default()
                .push(msg.timestamp);
        }

        // Analyze each sensor's timing
        let mut findings = None;
        let mut highest_drift = 0.0_f32;

        for (sensor_id, timestamps) in sensor_messages {
            if timestamps.len() < 20 {
                continue;
            }

            // Compute inter-message intervals
            let mut intervals = Vec::new();
            for i in 1..timestamps.len() {
                let interval = timestamps[i] - timestamps[i - 1];
                if interval > 0.0 && interval < 1.0 {
                    intervals.push(interval);
                }
            }

            if intervals.len() < 10 {
                continue;
            }

            // Compute drift: slope of interval vs message index
            let (slope, r_squared) = self.linear_regression(&intervals);

            // Expected interval: mean interval
            let expected_interval = intervals.iter().sum::<f32>() / intervals.len() as f32;

            // Fitted change of the interval from start to end, relative to its mean
            let drift_ppm = if expected_interval > 0.0 {
                slope * (intervals.len() - 1) as f32 / expected_interval * 1_000_000.0
            } else {
                0.0
            };

            // Threshold: 500+ ppm (0.05%) is significant
            // and the trend has to explain most of the variation, or it is jitter.
            if drift_ppm.abs() > 500.0 && r_squared >= 0.5 && drift_ppm.abs() > highest_drift {
                highest_drift = drift_ppm.abs();

                let mut metrics = HashMap::new();
                metrics.insert(format!("{}_drift_ppm", sensor_id), drift_ppm);
                metrics.insert(
                    format!("{}_expected_interval_ms", sensor_id),
                    expected_interval * 1000.0,
                );
                metrics.insert(format!("{}_trend_r_squared", sensor_id), r_squared);

                findings = Some(RealityGapFinding {
                        domain: RealityDomain::System,
                        category: "Temporal Synchronization".to_string(),
                        finding_type: format!("{} Clock Drift", sensor_id),
                        severity: Severity::Medium,
                        confidence: r_squared,
                        reality_gap_score: 0.5,
                        description: format!(
                            "The message interval of {} {} by {:.0} ppm over the recording. \
                             Either its clock drifts or its publishing rate changes.",
                            sensor_id,
                            if drift_ppm > 0.0 { "grew" } else { "shrank" },
                            drift_ppm.abs(),
                        ),
                        evidence: vec![Evidence {
                            signal: "message_interval_drift".to_string(),
                            value: drift_ppm,
                            timestamp: timestamps.last().copied().unwrap_or(0.0),
                            confidence: r_squared,
                        }],
                        metrics,
                        sim_recreation_suggestion: format!(
                            "Vary the message interval of {} linearly by a factor of {:.6} over the run",
                            sensor_id,
                            drift_ppm / 1_000_000.0
                        ),
                        remediation:
                            "1. Verify NTP (Network Time Protocol) is synchronized and working. \
                             2. Check sensor hardware real-time clock (RTC) accuracy. \
                             3. Increase time synchronization frequency (e.g., NTP update rate). \
                             4. Consider using GPS-disciplined clock if available."
                                .to_string(),
                        detection_time_sec: timestamps.last().copied(),
                    });
            }
        }

        findings
    }

    /// Detect timestamp reversals (time going backwards)
    pub fn analyze_timestamp_reversals(
        &self,
        message_timestamps: &[crate::analyzers::MessageTimestamp],
    ) -> Option<RealityGapFinding> {
        if message_timestamps.len() < 2 {
            return None;
        }

        // Compare each sensor with itself: header stamps of different sensors
        // interleave out of order in any healthy recording.
        let mut last_seen: HashMap<&str, f32> = HashMap::new();
        let mut reversals: Vec<usize> = Vec::new();
        for (i, message) in message_timestamps.iter().enumerate() {
            if let Some(previous) = last_seen.insert(&message.sensor_id, message.timestamp) {
                if message.timestamp < previous {
                    reversals.push(i);
                }
            }
        }

        if !reversals.is_empty() {
            let mut metrics = HashMap::new();
            metrics.insert("reversal_count".to_string(), reversals.len() as f32);

            return Some(RealityGapFinding {
                domain: RealityDomain::System,
                category: "Temporal Synchronization".to_string(),
                finding_type: "Timestamp Reversal".to_string(),
                severity: Severity::Critical,
                confidence: 0.99,
                reality_gap_score: 0.85,
                description: format!(
                    "Timestamp reversals detected ({} occurrences). \
                     Indicates ROS bag corruption, clock reset, or time jump event.",
                    reversals.len()
                ),
                evidence: vec![Evidence {
                    signal: "timestamp_reversals".to_string(),
                    value: reversals.len() as f32,
                    timestamp: message_timestamps.last().map(|m| m.timestamp).unwrap_or(0.0),
                    confidence: 0.99,
                }],
                metrics,
                sim_recreation_suggestion:
                    "Inject timestamp reversals in replay: randomly skip backward in time at specific indices."
                        .to_string(),
                remediation:
                    "1. Regenerate ROS bag from source (may be corrupted). \
                     2. Check for clock resets during bag recording. \
                     3. Use bag filter/repair tools to fix timestamps. \
                     4. Review system logs during mission for NTP issues."
                        .to_string(),
                detection_time_sec: message_timestamps.get(reversals[0]).map(|m| m.timestamp),
            });
        }

        None
    }

    fn linear_regression(&self, data: &[f32]) -> (f32, f32) {
        if data.is_empty() {
            return (0.0, 0.0);
        }

        let n = data.len() as f32;
        let x_mean = (data.len() as f32 - 1.0) / 2.0; // Index: 0, 1, 2, ..., n-1
        let y_mean = data.iter().sum::<f32>() / n;

        let mut numerator = 0.0;
        let mut denominator = 0.0;

        for (i, y) in data.iter().enumerate() {
            let x = i as f32;
            numerator += (x - x_mean) * (y - y_mean);
            denominator += (x - x_mean).powi(2);
        }

        let slope = if denominator > 0.0 {
            numerator / denominator
        } else {
            0.0
        };

        // R-squared: measure of fit quality
        let mut ss_res = 0.0;
        let mut ss_tot = 0.0;
        for (i, y) in data.iter().enumerate() {
            let x = i as f32;
            let y_pred = slope * (x - x_mean) + y_mean;
            ss_res += (y - y_pred).powi(2);
            ss_tot += (y - y_mean).powi(2);
        }

        let r_squared = if ss_tot > 0.0 {
            1.0 - (ss_res / ss_tot)
        } else {
            0.0
        };

        (slope, r_squared)
    }
}

impl GapDetector for ClockDriftDetector {
    fn analyze(&self, mission_data: &MissionAnalysisData) -> Vec<RealityGapFinding> {
        let mut findings = Vec::new();

        if let Some(finding) = self.analyze_sensor_timing(&mission_data.message_timestamps) {
            findings.push(finding);
        }

        if let Some(finding) = self.analyze_timestamp_reversals(&mission_data.message_timestamps) {
            findings.push(finding);
        }

        findings
    }

    fn domain(&self) -> RealityDomain {
        RealityDomain::System
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::MessageTimestamp;

    #[test]
    fn test_detector_creation() {
        let _detector = ClockDriftDetector::new();
    }

    #[test]
    fn test_linear_regression() {
        let detector = ClockDriftDetector::new();
        let data = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let (slope, r_squared) = detector.linear_regression(&data);
        assert!(slope > 0.0); // Should be positive
        assert!(r_squared > 0.7); // Reasonable fit for linear data
    }

    fn stream(sensor: &str, intervals: impl Iterator<Item = f32>) -> Vec<MessageTimestamp> {
        let mut t = 0.0;
        intervals
            .map(|dt| {
                t += dt;
                MessageTimestamp {
                    timestamp: t,
                    message_type: "test".to_string(),
                    sensor_id: sensor.to_string(),
                }
            })
            .collect()
    }

    #[test]
    fn steady_and_jittery_sensors_do_not_drift() {
        let detector = ClockDriftDetector::new();
        let steady = stream("imu", (0..400).map(|_| 0.01));
        assert!(detector.analyze_sensor_timing(&steady).is_none());
        let jitter = stream("imu", (0..400).map(|i| 0.1 + 0.01 * ((i * 7 % 5) as f32)));
        assert!(detector.analyze_sensor_timing(&jitter).is_none());
    }

    #[test]
    fn a_steadily_growing_interval_is_reported() {
        let detector = ClockDriftDetector::new();
        let slowing = stream("lidar", (0..200).map(|i| 0.1 + 0.0002 * i as f32));
        let finding = detector.analyze_sensor_timing(&slowing).expect("trend");
        assert!(finding.metrics["lidar_drift_ppm"] > 0.0);
    }

    #[test]
    fn interleaved_sensors_are_not_a_reversal() {
        let detector = ClockDriftDetector::new();
        let message = |sensor: &str, timestamp: f32| MessageTimestamp {
            timestamp,
            message_type: "test".to_string(),
            sensor_id: sensor.to_string(),
        };
        let healthy = [message("a", 1.0), message("b", 0.9), message("a", 1.1)];
        assert!(detector.analyze_timestamp_reversals(&healthy).is_none());
        let reversed = [message("a", 1.0), message("b", 1.0), message("a", 0.9)];
        assert!(detector.analyze_timestamp_reversals(&reversed).is_some());
    }
}

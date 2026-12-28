pub mod adapters;
pub mod analyzers;
pub mod cli;
pub mod core;
pub mod forensics;
pub mod fusion;
pub mod intelligence;
pub mod knowledge;
pub mod ops;
pub mod perception;
pub mod phase14;
pub mod phase15;
pub mod phase16;
pub mod phase17;
pub mod phase18;
pub mod phase19;
pub mod phase20;
pub mod reasoning;
pub mod storage;
pub mod streaming;

use adapters::ros2::Ros2Adapter;
use adapters::MissionAdapter;
use core::anomaly_detector::{AnomalyDetector, Failure as RustFailure};
use core::event::{MissionEvent, MissionRecord};
use core::explanation::ExplanationGenerator;
use core::failure_actions::{Action as RustAction, ActionRecommender};
use core::geospatial_export::GeospatialExporter;
use core::message_source::{undecoded_messages, undecoded_text, TopicSummary};
use core::root_cause::RootCauseAnalysis as RustRootCauseAnalysis;
use core::Timeline;
use pyo3::prelude::*;
use std::sync::Arc;

/// Python wrapper for a Mission
#[pyclass]
pub struct Mission {
    inner: Arc<MissionRecord>,
    timeline: Timeline,
}

#[pymethods]
impl Mission {
    /// Load a mission from a ROS 2 bag file
    ///
    /// Emits a `UserWarning` naming the topics whose messages were not decoded.
    /// `get_topics()` returns the same information.
    #[staticmethod]
    pub fn from_ros_bag(py: Python<'_>, path: &str) -> PyResult<Mission> {
        let adapter = Ros2Adapter::new();
        let inner = adapter
            .read(path)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyIOError, _>(e.to_string()))?;

        if let Some(text) = undecoded_text(&inner.topics) {
            // A C string cannot hold a NUL byte, which a damaged bag might contain
            let text = std::ffi::CString::new(text.replace('\0', ""))?;
            let category = py.get_type::<pyo3::exceptions::PyUserWarning>();
            PyErr::warn(py, &category, &text, 1)?;
        }

        let mut timeline = Timeline::new();
        timeline.add_mission(inner.clone());

        Ok(Mission {
            inner: Arc::new(inner),
            timeline,
        })
    }

    /// Get the mission ID
    pub fn mission_id(&self) -> String {
        self.inner.id.to_string()
    }

    /// Get the mission name
    pub fn name(&self) -> String {
        self.inner.name.clone()
    }

    /// Get total event count
    pub fn event_count(&self) -> usize {
        self.inner.event_count()
    }

    /// Get mission duration in seconds
    pub fn duration_seconds(&self) -> Option<i64> {
        self.inner.duration().map(|d| d.num_seconds())
    }

    /// Get all available sensor types
    pub fn get_available_sensors(&self) -> PyResult<Vec<String>> {
        self.timeline
            .get_available_sensors(&self.inner.id.to_string())
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))
    }

    /// Get sensor frames of a specific type
    ///
    /// Args:
    ///     sensor_type (str): Type of sensor ("lidar", "camera", "imu", "odometry",
    ///         "costmap", "point_cloud")
    ///
    /// Returns:
    ///     List of Event objects for that sensor type
    pub fn get_sensor_frames(&self, sensor_type: &str) -> PyResult<Vec<Event>> {
        Ok(self.events_where(|e| e.sensor_type() == Some(sensor_type)))
    }

    /// Get multiple sensor types at once
    pub fn get_multi_sensor_frames(&self, sensor_types: Vec<String>) -> PyResult<Vec<Event>> {
        Ok(self.events_where(|e| {
            e.sensor_type()
                .is_some_and(|sensor| sensor_types.iter().any(|wanted| wanted == sensor))
        }))
    }

    /// Get all events at a specific timestamp
    pub fn get_events_at_timestamp(&self, timestamp_iso8601: &str) -> PyResult<Vec<Event>> {
        let ts = chrono::DateTime::parse_from_rfc3339(timestamp_iso8601)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?
            .with_timezone(&chrono::Utc);

        Ok(self.events_where(|e| e.timestamp() == ts))
    }

    /// Get every topic of the recording, including those that were not decoded
    ///
    /// Empty when the mission did not come from a bag.
    pub fn get_topics(&self) -> Vec<Topic> {
        self.inner.topics.iter().cloned().map(Topic).collect()
    }

    /// Get the number of recorded messages that did not become events
    pub fn get_undecoded_message_count(&self) -> usize {
        undecoded_messages(&self.inner.topics)
    }

    /// Get event counts by type
    pub fn get_event_counts(&self) -> PyResult<Vec<(String, usize)>> {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

        for event in &self.inner.events {
            let key = event.event_type().to_string();
            *counts.entry(key).or_insert(0) += 1;
        }

        let mut result: Vec<_> = counts.into_iter().collect();
        result.sort_by_key(|k| std::cmp::Reverse(k.1));
        Ok(result)
    }

    /// Get all events
    pub fn get_all_events(&self) -> Vec<Event> {
        self.events_where(|_| true)
    }

    /// Export mission to JSON
    pub fn to_json(&self) -> PyResult<String> {
        serde_json::to_string(&*self.inner)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyIOError, _>(e.to_string()))
    }

    /// Detect all failures and anomalies in the mission
    ///
    /// Returns a list of failures detected across 8 categories:
    /// - near_collision: LiDAR obstacle too close
    /// - localization_loss: Odometry covariance spike
    /// - navigation_deadlock: Oscillating path with no progress
    /// - perception_failure: Low detection confidence (needs recorded detections)
    /// - communication_loss: Message dropout
    /// - sensor_dropout: Sensor stopped reporting
    /// - oscillation: Back-and-forth movement pattern
    /// - costmap_anomaly: Sudden changes in obstacle map
    pub fn detect_failures(&self) -> PyResult<Vec<Failure>> {
        let detector = AnomalyDetector::new(self.inner.events.clone());
        let rust_failures = detector.detect_all();

        Ok(rust_failures
            .into_iter()
            .map(Failure::from_rust_failure)
            .collect())
    }

    /// Analyze root causes for a specific failure timestamp
    ///
    /// Args:
    ///     timestamp (float): Unix timestamp in seconds
    ///
    /// Returns:
    ///     RootCauseAnalysis with primary hypothesis and ranked alternatives
    ///
    /// Example:
    ///     failures = mission.detect_failures()
    ///     first_failure = failures[0]
    ///     analysis = mission.analyze_failure(first_failure.get_timestamp())
    ///     print(analysis.get_primary_hypothesis())
    pub fn analyze_failure(&self, timestamp: f64) -> PyResult<RootCauseAnalysis> {
        use core::causality::CausalGraphBuilder;
        use core::root_cause::RootCauseAnalyzer;

        // Find failure event at or near this timestamp
        let secs = timestamp.floor() as i64;
        let nanos = ((timestamp - secs as f64) * 1_000_000_000.0) as u32;
        let target_timestamp = chrono::DateTime::<chrono::Utc>::from_timestamp(secs, nanos)
            .ok_or_else(|| PyErr::new::<pyo3::exceptions::PyValueError, _>("Invalid timestamp"))?;

        // Find the closest event to this timestamp
        let failure_idx = self
            .inner
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.is_context())
            .min_by_key(|(_, e)| (e.timestamp() - target_timestamp).abs())
            .map(|(idx, _)| idx);

        let failure_idx = match failure_idx {
            Some(idx) => idx,
            None => {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "No events found near timestamp",
                ))
            }
        };

        // Build causal graph
        let builder = CausalGraphBuilder::new(self.inner.events.clone());
        let graph = builder.build();

        // Analyze failure
        let mut analyzer = RootCauseAnalyzer::new(self.inner.events.clone());
        analyzer = analyzer.with_causal_graph(graph);

        let analysis_opt = analyzer.analyze_failure(failure_idx);
        let rust_analysis = match analysis_opt {
            Some(a) => a,
            None => {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "No root cause found: no recorded event in the 2 s before this time matches a known cause",
                ))
            }
        };

        Ok(RootCauseAnalysis::from_rust_analysis(rust_analysis))
    }

    /// Get a human-readable explanation of a failure
    ///
    /// Args:
    ///     timestamp (float): Unix timestamp in seconds
    ///
    /// Returns:
    ///     str: Natural language explanation of what happened and why
    ///
    /// Example:
    ///     failures = mission.detect_failures()
    ///     explanation = mission.explain_failure(failures[0].get_timestamp())
    ///     print(explanation)
    pub fn explain_failure(&self, timestamp: f64) -> PyResult<String> {
        // Find failure event at or near this timestamp
        let secs = timestamp.floor() as i64;
        let nanos = ((timestamp - secs as f64) * 1_000_000_000.0) as u32;
        let target_timestamp = chrono::DateTime::<chrono::Utc>::from_timestamp(secs, nanos)
            .ok_or_else(|| PyErr::new::<pyo3::exceptions::PyValueError, _>("Invalid timestamp"))?;

        // Find all failures near this timestamp
        let detector = AnomalyDetector::new(self.inner.events.clone());
        let failures = detector.detect_all();

        // Find the closest failure to this timestamp
        let failure_opt = failures
            .iter()
            .min_by_key(|f| (f.timestamp - target_timestamp).abs());

        match failure_opt {
            Some(failure) => Ok(ExplanationGenerator::explain(failure)),
            None => Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "No failure found near the specified timestamp",
            )),
        }
    }

    /// Get recommended actions to mitigate or prevent a failure
    ///
    /// Args:
    ///     timestamp (float): Unix timestamp in seconds
    ///
    /// Returns:
    ///     List[Action]: Prioritized actions (P0 highest priority)
    ///
    /// Example:
    ///     failures = mission.detect_failures()
    ///     actions = mission.recommend_actions(failures[0].get_timestamp())
    ///     for action in actions:
    ///         print(f"{action.get_priority()}: {action.get_description()}")
    pub fn recommend_actions(&self, timestamp: f64) -> PyResult<Vec<Action>> {
        // Find failure event at or near this timestamp
        let secs = timestamp.floor() as i64;
        let nanos = ((timestamp - secs as f64) * 1_000_000_000.0) as u32;
        let target_timestamp = chrono::DateTime::<chrono::Utc>::from_timestamp(secs, nanos)
            .ok_or_else(|| PyErr::new::<pyo3::exceptions::PyValueError, _>("Invalid timestamp"))?;

        // Find all failures near this timestamp
        let detector = AnomalyDetector::new(self.inner.events.clone());
        let failures = detector.detect_all();

        // Find the closest failure to this timestamp
        let failure_opt = failures
            .iter()
            .min_by_key(|f| (f.timestamp - target_timestamp).abs());

        match failure_opt {
            Some(failure) => {
                let rust_actions = ActionRecommender::recommend(failure);
                Ok(rust_actions
                    .into_iter()
                    .map(Action::from_rust_action)
                    .collect())
            }
            None => Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "No failure found near the specified timestamp",
            )),
        }
    }

    /// Export failures as GeoJSON
    ///
    /// Returns a JSON string with one feature per failure. A mission records no
    /// longitude or latitude, so `geometry` is null; the robot's position in its
    /// own frame is in the `local_x_m` and `local_y_m` properties when known.
    pub fn export_geojson(&self) -> PyResult<String> {
        let detector = AnomalyDetector::new(self.inner.events.clone());
        let failures = detector.detect_all();

        let geojson = GeospatialExporter::failures_to_geojson(&failures, &self.inner.events);
        serde_json::to_string(&geojson)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyIOError, _>(e.to_string()))
    }

    /// Export as KML format for Google Earth
    ///
    /// Returns KML string
    pub fn export_kml(&self) -> PyResult<String> {
        let detector = AnomalyDetector::new(self.inner.events.clone());
        let failures = detector.detect_all();

        Ok(GeospatialExporter::to_kml(&failures, &self.inner.events))
    }

    /// Not implemented: no coverage raster is computed from a mission.
    pub fn export_geotiff_metadata(&self) -> PyResult<String> {
        Err(PyErr::new::<pyo3::exceptions::PyNotImplementedError, _>(
            "GeoTIFF export is not implemented: no coverage raster is computed from a mission",
        ))
    }

    /// Not implemented: no GeoPackage is written.
    pub fn export_geopackage_metadata(&self) -> PyResult<String> {
        Err(PyErr::new::<pyo3::exceptions::PyNotImplementedError, _>(
            "GeoPackage export is not implemented; use export_geojson()",
        ))
    }
}

impl Mission {
    fn events_where(&self, wanted: impl Fn(&MissionEvent) -> bool) -> Vec<Event> {
        self.inner
            .events
            .iter()
            .enumerate()
            .filter(|(_, event)| wanted(event))
            .map(|(index, event)| Event::new(&self.inner, index, event))
            .collect()
    }
}

/// One topic of a recording
#[pyclass]
pub struct Topic(TopicSummary);

#[pymethods]
impl Topic {
    /// Get the topic name (e.g., "/scan")
    pub fn get_name(&self) -> String {
        self.0.name.clone()
    }

    /// Get the message type (e.g., "sensor_msgs/msg/LaserScan")
    pub fn get_message_type(&self) -> String {
        self.0.message_type.clone()
    }

    /// Get the number of recorded messages
    pub fn get_message_count(&self) -> usize {
        self.0.messages
    }

    /// Get the number of messages that became events
    pub fn get_decoded_count(&self) -> usize {
        self.0.decoded
    }

    /// Get the number of messages that could not be decoded
    pub fn get_undecoded_count(&self) -> usize {
        self.0.undecoded
    }

    /// Get why messages were not decoded, or None when all were
    pub fn get_undecoded_reason(&self) -> Option<String> {
        self.0.undecoded_reason.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "Topic(name='{}', type='{}', decoded={}/{})",
            self.0.name, self.0.message_type, self.0.decoded, self.0.messages
        )
    }
}

/// Python wrapper for an Event
#[pyclass]
pub struct Event {
    event_type: String,
    timestamp: String,
    robot_id: Option<String>,
    sensor_type: Option<String>,
    topic: Option<String>,
    message_type: Option<String>,
    log_time: Option<String>,
    publish_time: Option<String>,
    mission: Arc<MissionRecord>,
    index: usize,
}

impl Event {
    fn new(mission: &Arc<MissionRecord>, index: usize, event: &MissionEvent) -> Self {
        let timestamp = event.timestamp().to_rfc3339();
        let robot_id = event.robot_id().map(|s| s.to_string());
        let sensor_type = event.sensor_type().map(|s| s.to_string());
        let event_type = event.event_type().to_string();
        let topic = mission.source_topic(index);
        let source = mission.source(index);

        Event {
            event_type,
            timestamp,
            robot_id,
            sensor_type,
            topic: topic.map(|t| t.name.clone()),
            message_type: topic.map(|t| t.message_type.clone()),
            mission: Arc::clone(mission),
            index,
            log_time: source.map(|s| s.log_time.to_rfc3339()),
            publish_time: source.and_then(|s| s.publish_time).map(|t| t.to_rfc3339()),
        }
    }
}

#[pymethods]
impl Event {
    /// Get event type (e.g., "lidar_scan", "camera_frame", "imu_data")
    pub fn get_event_type(&self) -> String {
        self.event_type.clone()
    }

    /// Get timestamp in ISO 8601 format
    pub fn get_timestamp(&self) -> String {
        self.timestamp.clone()
    }

    /// Get robot ID (if applicable)
    pub fn get_robot_id(&self) -> Option<String> {
        self.robot_id.clone()
    }

    /// Get sensor type (if applicable)
    pub fn get_sensor_type(&self) -> Option<String> {
        self.sensor_type.clone()
    }

    /// Get the topic the event was recorded on, or None when it is not from a bag
    pub fn get_topic(&self) -> Option<String> {
        self.topic.clone()
    }

    /// Get the recorded message type (e.g., "sensor_msgs/msg/Imu")
    pub fn get_message_type(&self) -> Option<String> {
        self.message_type.clone()
    }

    /// Get the recorded values as a dict
    ///
    /// Infinite and NaN numbers become None. Images and point clouds are lists
    /// of byte values, so prefer `get_summary()` for those.
    pub fn get_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let to_error =
            |e: serde_json::Error| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string());
        let value = serde_json::to_value(&self.mission.events[self.index]).map_err(to_error)?;
        // An event serializes as {"Variant": {fields}}
        let fields = match value {
            serde_json::Value::Object(map) => map.into_iter().next().map(|(_, fields)| fields),
            other => Some(other),
        };
        let text = serde_json::to_string(&fields).map_err(to_error)?;
        py.import("json")?.call_method1("loads", (text,))
    }

    /// Get the recorded content in one line, for velocities, transforms, logs,
    /// diagnostics, point clouds and compressed images. None for other events.
    pub fn get_summary(&self) -> Option<String> {
        self.mission.events[self.index].summary()
    }

    /// Get when the recorder received the message, in ISO 8601 format
    ///
    /// `get_timestamp()` is the message header's stamp when it has one.
    pub fn get_log_time(&self) -> Option<String> {
        self.log_time.clone()
    }

    /// Get when the message was published, or None when the bag does not store
    /// it. ROS 2 `.db3` bags never do.
    pub fn get_publish_time(&self) -> Option<String> {
        self.publish_time.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "Event(type='{}', timestamp='{}', robot={:?}, sensor={:?})",
            self.event_type, self.timestamp, self.robot_id, self.sensor_type
        )
    }
}

/// Python wrapper for a detected failure/anomaly
#[pyclass]
pub struct Failure {
    id: String,
    failure_type: String,
    timestamp: f64,
    confidence: f32,
    severity: String,
    description: String,
    affected_systems: Vec<String>,
    evidence: std::collections::HashMap<String, String>,
}

impl Failure {
    fn from_rust_failure(rust_failure: RustFailure) -> Self {
        Failure {
            id: rust_failure.id,
            failure_type: rust_failure.failure_type,
            timestamp: rust_failure.timestamp_seconds,
            confidence: rust_failure.confidence,
            severity: rust_failure.severity,
            description: rust_failure.description,
            affected_systems: rust_failure.affected_systems,
            evidence: rust_failure.evidence,
        }
    }
}

#[pymethods]
impl Failure {
    /// Get failure ID
    pub fn get_id(&self) -> String {
        self.id.clone()
    }

    /// Get failure type (e.g., "near_collision", "localization_loss")
    pub fn get_failure_type(&self) -> String {
        self.failure_type.clone()
    }

    /// Get timestamp when failure was detected
    pub fn get_timestamp(&self) -> f64 {
        self.timestamp
    }

    /// Get how far the measurement is past the detector's threshold
    ///
    /// 0.0 is at the threshold and 1.0 is far beyond it. Not a probability.
    pub fn get_confidence(&self) -> f32 {
        self.confidence
    }

    /// Get severity level (critical, high, medium, low)
    pub fn get_severity(&self) -> String {
        self.severity.clone()
    }

    /// Get human-readable description
    pub fn get_description(&self) -> String {
        self.description.clone()
    }

    /// Get list of affected systems
    pub fn get_affected_systems(&self) -> Vec<String> {
        self.affected_systems.clone()
    }

    /// Get evidence that triggered this failure detection
    pub fn get_evidence(&self) -> std::collections::HashMap<String, String> {
        self.evidence.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "Failure(type='{}', timestamp={:.2}, confidence={:.2}, severity='{}')",
            self.failure_type, self.timestamp, self.confidence, self.severity
        )
    }
}

/// Python wrapper for a root cause hypothesis
#[pyclass(from_py_object)]
#[derive(Clone)]
pub struct Hypothesis {
    description: String,
    confidence: f32,
    causal_chain: Vec<String>,
}

#[pymethods]
impl Hypothesis {
    /// Get hypothesis description
    pub fn get_description(&self) -> String {
        self.description.clone()
    }

    /// Get confidence score (0.0-1.0)
    pub fn get_confidence(&self) -> f32 {
        self.confidence
    }

    /// Get causal chain (event sequence)
    pub fn get_causal_chain(&self) -> Vec<String> {
        self.causal_chain.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "Hypothesis(confidence={:.2}, chain_length={})",
            self.confidence,
            self.causal_chain.len()
        )
    }
}

/// Python wrapper for root cause analysis result
#[pyclass]
pub struct RootCauseAnalysis {
    primary_hypothesis: String,
    hypotheses: Vec<Hypothesis>,
    diagnostic_confidence: f32,
}

impl RootCauseAnalysis {
    fn from_rust_analysis(rust_analysis: RustRootCauseAnalysis) -> Self {
        let primary_hypothesis = rust_analysis
            .most_likely_cause
            .as_ref()
            .map(|h| h.explanation.clone())
            .unwrap_or_else(|| "Unknown cause".to_string());

        let hypotheses = rust_analysis
            .hypotheses
            .iter()
            .map(|h| Hypothesis {
                description: h.explanation.clone(),
                confidence: h.confidence,
                causal_chain: h
                    .causal_chain
                    .iter()
                    .map(|idx| format!("event_{}", idx))
                    .collect(),
            })
            .collect();

        RootCauseAnalysis {
            primary_hypothesis,
            hypotheses,
            diagnostic_confidence: rust_analysis.diagnostic_confidence,
        }
    }
}

#[pymethods]
impl RootCauseAnalysis {
    /// Get primary (most likely) hypothesis
    pub fn get_primary_hypothesis(&self) -> String {
        self.primary_hypothesis.clone()
    }

    /// Get all ranked hypotheses
    pub fn get_hypotheses(&self) -> Vec<Hypothesis> {
        self.hypotheses.clone()
    }

    /// Get diagnostic confidence (0.0-1.0)
    pub fn get_diagnostic_confidence(&self) -> f32 {
        self.diagnostic_confidence
    }

    pub fn __repr__(&self) -> String {
        format!(
            "RootCauseAnalysis(confidence={:.2}, hypotheses={})",
            self.diagnostic_confidence,
            self.hypotheses.len()
        )
    }
}

/// Python wrapper for a recommended action to mitigate a failure
#[pyclass]
pub struct Action {
    priority: String,
    description: String,
    impact: String,
    complexity: String,
    implementation: String,
}

impl Action {
    fn from_rust_action(rust_action: RustAction) -> Self {
        Action {
            priority: rust_action.priority,
            description: rust_action.description,
            impact: rust_action.impact,
            complexity: rust_action.complexity,
            implementation: rust_action.implementation,
        }
    }
}

#[pymethods]
impl Action {
    /// Get priority level (P0, P1, or P2)
    pub fn get_priority(&self) -> String {
        self.priority.clone()
    }

    /// Get action description
    pub fn get_description(&self) -> String {
        self.description.clone()
    }

    /// Get expected impact (high, medium, or low)
    pub fn get_impact(&self) -> String {
        self.impact.clone()
    }

    /// Get implementation complexity (easy, medium, or hard)
    pub fn get_complexity(&self) -> String {
        self.complexity.clone()
    }

    /// Get detailed implementation steps
    pub fn get_implementation(&self) -> String {
        self.implementation.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "Action({}, priority={}, impact={})",
            self.description, self.priority, self.impact
        )
    }
}

/// Python wrapper for fleet-wide statistics
#[pyclass]
pub struct FleetStatistics {
    mission_count: usize,
    total_failures: usize,
    failure_rate: f32,
    most_common_failure: String,
}

#[pymethods]
impl FleetStatistics {
    /// Get number of missions analyzed
    pub fn get_mission_count(&self) -> usize {
        self.mission_count
    }

    /// Get total failures across all missions
    pub fn get_total_failures(&self) -> usize {
        self.total_failures
    }

    /// Get failure rate (failures per mission)
    pub fn get_failure_rate(&self) -> f32 {
        self.failure_rate
    }

    /// Get most common failure type
    pub fn get_most_common_failure(&self) -> String {
        self.most_common_failure.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "FleetStatistics(missions={}, failures={}, rate={:.2})",
            self.mission_count, self.total_failures, self.failure_rate
        )
    }
}

/// Python wrapper for geospatial hotspot
#[pyclass]
pub struct GeoHotspot {
    zone_id: String,
    center_x: f64,
    center_y: f64,
    radius: f64,
    failure_count: usize,
    dominant_failure_type: String,
}

#[pymethods]
impl GeoHotspot {
    /// Get zone identifier
    pub fn get_zone_id(&self) -> String {
        self.zone_id.clone()
    }

    /// Get center X coordinate (meters)
    pub fn get_center_x(&self) -> f64 {
        self.center_x
    }

    /// Get center Y coordinate (meters)
    pub fn get_center_y(&self) -> f64 {
        self.center_y
    }

    /// Get hotspot radius (meters)
    pub fn get_radius(&self) -> f64 {
        self.radius
    }

    /// Get failure count in this zone
    pub fn get_failure_count(&self) -> usize {
        self.failure_count
    }

    /// Get dominant failure type in zone
    pub fn get_dominant_failure_type(&self) -> String {
        self.dominant_failure_type.clone()
    }

    pub fn __repr__(&self) -> String {
        format!(
            "GeoHotspot(zone='{}', failures={}, dominant='{}')",
            self.zone_id, self.failure_count, self.dominant_failure_type
        )
    }
}

/// Load a real PyTerrainMap grid-map JSON export and return its parsed
/// document plus derived summary statistics.
#[pyfunction]
fn load_pyterrainmap_grid(path: &str) -> PyResult<String> {
    use crate::core::pyterrainmap::GridMapDocument;

    let document = GridMapDocument::from_path(path)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    let summary = document.summary();
    serde_json::to_string(&serde_json::json!({
        "document": document,
        "summary": summary,
    }))
    .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))
}

/// Compare external DINO detections against the robot's YOLO detections.
#[pyfunction]
fn analyze_detection_gaps(
    yolo_detections_json: &str,
    dino_detections_json: &str,
) -> PyResult<String> {
    use crate::forensics;
    use crate::perception::object_detection::DetectedObject;
    use crate::perception::retrospective_detection::DINODetection;

    let yolo: Vec<DetectedObject> = serde_json::from_str(yolo_detections_json)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    let dino: Vec<DINODetection> = serde_json::from_str(dino_detections_json)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    let analysis = forensics::analyze_detection_gaps(yolo, dino);
    serde_json::to_string(&analysis)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))
}

/// Fuse external RGB detections with an external thermal frame.
#[pyfunction]
fn fuse_rgb_thermal(rgb_detections_json: &str, thermal_frame_json: &str) -> PyResult<String> {
    use crate::forensics;
    use crate::fusion::thermal_model::ThermalFrame;
    use crate::perception::object_detection::DetectedObject;

    let rgb: Vec<DetectedObject> = serde_json::from_str(rgb_detections_json)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    let thermal: ThermalFrame = serde_json::from_str(thermal_frame_json)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    let analysis = forensics::fuse_rgb_thermal(rgb, thermal);
    serde_json::to_string(&analysis)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))
}

/// Run Phase 15's Nav2 root-cause heuristics on a measurements document.
#[pyfunction]
fn analyze_nav2_diagnostics(input_json: &str) -> PyResult<String> {
    let input: crate::phase15::Nav2Diagnostics = serde_json::from_str(input_json)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    let report = crate::phase15::analyze_nav2_diagnostics(&input);
    serde_json::to_string(&report)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))
}

/// Run the PyRoboReplay CLI with the given argv (excluding the program name).
///
/// Returns the process exit code. Used by the `pyroboreplay` console script so
/// that `pip install pyroboreplay` provides the same command as the Rust
/// binary. `--help` and clap parse errors exit the process, matching normal
/// CLI behavior.
#[pyfunction]
fn run_cli(args: Vec<String>) -> PyResult<i32> {
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("pyroboreplay".to_string());
    argv.extend(args);
    match crate::cli::run_with_args(argv) {
        Ok(()) => Ok(0),
        Err(e) => {
            eprintln!("Error: {e}");
            Ok(1)
        }
    }
}

/// Build a `Mission` (MissionRecord) from ecosystem roboreco-v1 events.
///
/// `events_json` is a JSON array of externally-tagged `MissionEvent`
/// variants (`{"RobotPose": {...}}`, etc.), produced by the Python
/// `pyroboreplay.ecosystem` module when reading roboreco-v1 MCAPs
/// (ECOSYSTEM Phase 4, Task 4.4). Events are sorted by timestamp before
/// the record is built, mirroring `Mission.from_ros_bag`'s guarantee.
#[pyfunction(name = "mission_from_ecosystem")]
fn mission_from_ecosystem_py(name: &str, events_json: &str) -> PyResult<Mission> {
    let events: Vec<MissionEvent> = serde_json::from_str(events_json).map_err(|e| {
        PyErr::new::<pyo3::exceptions::PyValueError, _>(format!(
            "invalid ecosystem events JSON: {e}"
        ))
    })?;
    let mut record = MissionRecord::new(name);
    record.events = events;
    record.sort_by_timestamp();

    let mut timeline = Timeline::new();
    timeline.add_mission(record.clone());

    Ok(Mission {
        inner: Arc::new(record),
        timeline,
    })
}

/// Build a Phase 14 navigation session from recorded on-disk sources.
#[pyfunction(name = "build_navigation_session")]
#[pyo3(signature = (bag_path, logs_path=None, log_type="syslog", nav2_export=None))]
fn build_navigation_session_py(
    bag_path: Option<&str>,
    logs_path: Option<&str>,
    log_type: &str,
    nav2_export: Option<&str>,
) -> PyResult<String> {
    use crate::phase14::modality_adapters::LogType;
    use crate::phase14::session_report::{build_navigation_session, SessionSources};
    use std::path::Path;

    let log_type = match log_type.to_ascii_lowercase().as_str() {
        "syslog" => LogType::Syslog,
        "dmesg" => LogType::Dmesg,
        "journalctl" => LogType::Journalctl,
        other => {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(format!(
                "unknown log_type {other:?}; expected syslog, dmesg, or journalctl"
            )))
        }
    };
    let sources = SessionSources {
        bag: bag_path.map(Path::new),
        log_file: logs_path.map(Path::new),
        log_type: Some(log_type),
        nav2_export_dir: nav2_export.map(Path::new),
    };
    let session = build_navigation_session("python-session", &sources)
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
    serde_json::to_string(&session.public_summary())
        .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string()))
}

/// Run one allowlisted Phase 16-20 operation with a JSON payload.
///
/// Args:
///     op (str): Operation name from :func:`ops`, e.g. ``"phase16.causal_graph"``.
///     payload_json (str): A JSON object matching that operation's schema.
///
/// Returns:
///     str: The operation result encoded as a JSON object.
///
/// Raises:
///     ValueError: If ``op`` is unknown or ``payload_json`` is malformed/invalid.
///     RuntimeError: If the Rust operation fails to produce a result.
///
/// Example:
///     result = pyroboreplay.run_op("phase18.fleet_learning", '{"robots": {}}')
#[pyfunction]
fn run_op(op: &str, payload_json: &str) -> PyResult<String> {
    crate::ops::run_op_json(op, payload_json).map_err(|e| match e {
        crate::ops::OpError::UnknownOp(_) | crate::ops::OpError::InvalidPayload(_) => {
            PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string())
        }
        crate::ops::OpError::Execution(_) => {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string())
        }
    })
}

/// List the Phase 16-20 operations exposed by :func:`run_op`.
///
/// Returns:
///     list[tuple[str, str, str]]: ``(name, description, schema_json)`` for
///     each allowlisted operation. ``schema_json`` is a JSON Schema-style
///     document describing the payload object.
#[pyfunction(name = "ops")]
fn ops_py() -> Vec<(String, String, String)> {
    crate::ops::ops()
}

// Named `_core` (not `pyroboreplay`) because this compiles to the compiled
// submodule `pyroboreplay._core` that `src/pyroboreplay/__init__.py`
// re-exports from (`from ._core import *`) — see `[tool.maturin]` in
// `pyproject.toml` (`module-name = "pyroboreplay._core"`,
// `python-source = "src"`). PyO3 requires this Rust function name to match
// the compiled extension's module name (it becomes the `PyInit_<name>`
// symbol Python's import machinery looks up), so it must stay in sync with
// `module-name`'s last path segment if either changes.
#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Mission>()?;
    m.add_class::<Event>()?;
    m.add_class::<Topic>()?;
    m.add_class::<Failure>()?;
    m.add_class::<Hypothesis>()?;
    m.add_class::<RootCauseAnalysis>()?;
    m.add_class::<Action>()?;
    m.add_class::<FleetStatistics>()?;
    m.add_class::<GeoHotspot>()?;
    m.add_function(wrap_pyfunction!(run_cli, m)?)?;
    m.add_function(wrap_pyfunction!(load_pyterrainmap_grid, m)?)?;
    m.add_function(wrap_pyfunction!(analyze_detection_gaps, m)?)?;
    m.add_function(wrap_pyfunction!(fuse_rgb_thermal, m)?)?;
    m.add_function(wrap_pyfunction!(analyze_nav2_diagnostics, m)?)?;
    m.add_function(wrap_pyfunction!(build_navigation_session_py, m)?)?;
    m.add_function(wrap_pyfunction!(mission_from_ecosystem_py, m)?)?;
    m.add_function(wrap_pyfunction!(run_op, m)?)?;
    m.add_function(wrap_pyfunction!(ops_py, m)?)?;

    // Module docstring
    m.setattr(
        "__doc__",
        "PyRoboReplay: Time-travel debugger for robot fleets\n\n\
         Load and replay missions from ROS 2 bag files with sensor filtering.",
    )?;

    Ok(())
}

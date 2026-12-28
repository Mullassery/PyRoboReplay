use crate::core::message_source::{MessageSource, TopicSummary};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
    pub qw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Location {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LidarData {
    pub ranges: Vec<f32>,
    pub intensities: Option<Vec<f32>>,
    pub frame_id: String,
    pub min_angle: f32,
    pub max_angle: f32,
    pub angle_increment: f32,
    pub range_min: f32,
    pub range_max: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraFrame {
    pub sensor_id: String,
    pub frame_id: String,
    pub width: u32,
    pub height: u32,
    pub encoding: String, // rgb8, mono8, bgr8, etc.
    pub image_data: Vec<u8>,
    pub camera_info: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IMUData {
    pub frame_id: String,
    pub linear_acceleration: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub magnetometer: Option<[f64; 3]>,
    pub orientation: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Odometry {
    pub frame_id: String,
    pub child_frame_id: String,
    pub pose: Pose,
    pub twist_linear: [f64; 3],
    pub twist_angular: [f64; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Costmap {
    pub frame_id: String,
    pub resolution: f32,
    pub width: u32,
    pub height: u32,
    pub origin: Pose,
    /// Occupancy from 0 (free) to 100 (occupied); 255 is unknown. This is ROS's
    /// `OccupancyGrid.data`, where unknown is -1.
    pub data: Vec<u8>,
}

/// A `geometry_msgs` twist: on a robot's command topic, the commanded velocity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Velocity {
    /// `None` for an unstamped `Twist`
    pub frame_id: Option<String>,
    /// m/s
    pub linear: [f64; 3],
    /// rad/s
    pub angular: [f64; 3],
}

/// The pose of `child_frame` in `parent_frame`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transform {
    pub stamp: Option<DateTime<Utc>>,
    pub parent_frame: String,
    pub child_frame: String,
    pub translation: [f64; 3],
    /// x, y, z, w
    pub rotation: [f64; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RosLog {
    pub stamp: Option<DateTime<Utc>>,
    /// 10 debug, 20 info, 30 warning, 40 error, 50 fatal
    pub level: u8,
    pub node: String,
    pub message: String,
    pub file: String,
    pub function: String,
    pub line: u32,
}

impl RosLog {
    pub const ERROR: u8 = 40;

    pub fn level_name(&self) -> &'static str {
        match self.level {
            50.. => "FATAL",
            40.. => "ERROR",
            30.. => "WARN",
            20.. => "INFO",
            _ => "DEBUG",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticStatus {
    /// 0 ok, 1 warning, 2 error, 3 stale
    pub level: u8,
    pub name: String,
    pub message: String,
    pub hardware_id: String,
    pub values: Vec<(String, String)>,
}

impl DiagnosticStatus {
    pub const ERROR: u8 = 2;

    pub fn level_name(&self) -> &'static str {
        match self.level {
            0 => "OK",
            1 => "WARN",
            2 => "ERROR",
            3 => "STALE",
            _ => "UNKNOWN",
        }
    }
}

/// One channel of a point, as in `sensor_msgs/msg/PointField`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointField {
    pub name: String,
    pub offset: u32,
    pub datatype: u8,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointCloud {
    pub frame_id: String,
    pub height: u32,
    pub width: u32,
    pub fields: Vec<PointField>,
    pub is_bigendian: bool,
    pub point_step: u32,
    pub row_step: u32,
    /// The points as recorded, laid out as `fields` says. Shared, because
    /// analysis copies the event list and clouds are large.
    pub data: Bytes,
    pub is_dense: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompressedImage {
    pub frame_id: String,
    pub format: String,
    /// The encoded image as recorded
    pub data: Bytes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegionOfInterest {
    pub x_offset: u32,
    pub y_offset: u32,
    pub height: u32,
    pub width: u32,
    pub do_rectify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraInfo {
    pub frame_id: String,
    pub width: u32,
    pub height: u32,
    pub distortion_model: String,
    /// ROS's `d`
    pub distortion: Vec<f64>,
    /// ROS's `k`, row-major 3x3
    pub intrinsics: [f64; 9],
    /// ROS's `r`, row-major 3x3
    pub rectification: [f64; 9],
    /// ROS's `p`, row-major 3x4
    pub projection: [f64; 12],
    pub binning: [u32; 2],
    pub roi: RegionOfInterest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MissionEvent {
    // Sensor streams (individually replayable)
    LidarScan {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: LidarData,
    },
    CameraFrame {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: CameraFrame,
    },
    IMUData {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: IMUData,
    },
    OdometryUpdate {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: Odometry,
    },
    CostmapUpdate {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: Costmap,
    },

    PointCloud {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: PointCloud,
    },
    CompressedImage {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: CompressedImage,
    },
    CameraInfo {
        robot_id: String,
        timestamp: DateTime<Utc>,
        // Boxed: it is several times larger than the other events
        data: Box<CameraInfo>,
    },

    // Commands, transforms and what the robot reported about itself
    Velocity {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: Velocity,
    },
    Transforms {
        robot_id: String,
        timestamp: DateTime<Utc>,
        transforms: Vec<Transform>,
    },
    RosLog {
        robot_id: String,
        timestamp: DateTime<Utc>,
        data: RosLog,
    },
    Diagnostics {
        robot_id: String,
        timestamp: DateTime<Utc>,
        statuses: Vec<DiagnosticStatus>,
    },

    // Processed/fused state
    RobotPose {
        robot_id: String,
        timestamp: DateTime<Utc>,
        pose: Pose,
        confidence: Option<f32>,
    },

    // Navigation & coordination
    NavigationDecision {
        robot_id: String,
        timestamp: DateTime<Utc>,
        decision_type: String,
        rationale: Option<String>,
    },
    ObstacleDetected {
        robot_id: String,
        timestamp: DateTime<Utc>,
        location: Location,
        obstacle_type: String,
        confidence: Option<f32>,
    },

    // Communication & fleet
    CommunicationEvent {
        timestamp: DateTime<Utc>,
        from: String,
        to: String,
        event_type: String,
        data: Option<serde_json::Value>,
    },
    CoordinationEvent {
        timestamp: DateTime<Utc>,
        robots_involved: Vec<String>,
        event_type: String,
        data: Option<serde_json::Value>,
    },

    // Environmental context
    EnvironmentalChange {
        timestamp: DateTime<Utc>,
        location: Location,
        change_type: String,
        description: Option<String>,
    },
    MissionLifecycle {
        timestamp: DateTime<Utc>,
        event_type: String, // start, pause, resume, end
        mission_id: String,
    },

    // Layer 2: Linux/Kernel Events
    KernelEvent {
        timestamp: DateTime<Utc>,
        event_type: String, // oom_kill, kernel_panic, usb_disconnect, etc.
        severity: String,   // critical, high, medium, low
        description: String,
        source_file: Option<String>, // dmesg, journalctl, etc.
        process_id: Option<u32>,
        process_name: Option<String>,
    },
    LinuxLogEvent {
        timestamp: DateTime<Utc>,
        log_source: String,   // journalctl, syslog, kern.log
        log_level: String,    // INFO, WARNING, ERROR, CRITICAL
        unit: Option<String>, // systemd unit name
        message: String,
        metadata: Option<serde_json::Value>,
    },
    HardwareEvent {
        timestamp: DateTime<Utc>,
        event_type: String,  // usb_connect, usb_disconnect, thermal_throttle
        hardware_id: String, // USB device ID, sensor name
        severity: String,    // critical, high, medium, low
        description: String,
    },

    // Layer 3: Resource Metrics
    ResourceMetric {
        timestamp: DateTime<Utc>,
        robot_id: Option<String>,
        metric_type: String, // cpu_percent, memory_mb, disk_percent, temp_celsius
        value: f32,
        unit: String,
        threshold: Option<f32>,
        metadata: Option<serde_json::Value>,
    },
    DDSMetric {
        timestamp: DateTime<Utc>,
        event_type: String, // discovery_timeout, qos_mismatch, latency_spike, buffer_overflow
        participant_id: Option<String>,
        severity: String,
        details: Option<serde_json::Value>,
    },
    NetworkEvent {
        timestamp: DateTime<Utc>,
        event_type: String, // link_up, link_down, packet_loss, latency_spike
        interface: String,
        severity: String,
        rx_packets: Option<u64>,
        tx_packets: Option<u64>,
        rx_bytes: Option<u64>,
        tx_bytes: Option<u64>,
        details: Option<serde_json::Value>,
    },

    // Layer 4: Configuration Events
    ConfigurationEvent {
        timestamp: DateTime<Utc>,
        config_type: String, // nav2_param, slam_param, launch_file, hardware_config
        parameter_name: Option<String>,
        old_value: Option<String>,
        new_value: Option<String>,
        config_file: String,
        description: Option<String>,
    },
    ParameterValidationEvent {
        timestamp: DateTime<Utc>,
        parameter_name: String,
        current_value: String,
        expected_range: Option<String>,
        severity: String, // warning, error
        message: String,
    },
}

impl MissionEvent {
    pub fn timestamp(&self) -> DateTime<Utc> {
        match self {
            MissionEvent::LidarScan { timestamp, .. }
            | MissionEvent::CameraFrame { timestamp, .. }
            | MissionEvent::IMUData { timestamp, .. }
            | MissionEvent::OdometryUpdate { timestamp, .. }
            | MissionEvent::CostmapUpdate { timestamp, .. }
            | MissionEvent::RobotPose { timestamp, .. }
            | MissionEvent::Velocity { timestamp, .. }
            | MissionEvent::Transforms { timestamp, .. }
            | MissionEvent::RosLog { timestamp, .. }
            | MissionEvent::Diagnostics { timestamp, .. }
            | MissionEvent::PointCloud { timestamp, .. }
            | MissionEvent::CompressedImage { timestamp, .. }
            | MissionEvent::CameraInfo { timestamp, .. }
            | MissionEvent::NavigationDecision { timestamp, .. }
            | MissionEvent::ObstacleDetected { timestamp, .. }
            | MissionEvent::CommunicationEvent { timestamp, .. }
            | MissionEvent::CoordinationEvent { timestamp, .. }
            | MissionEvent::EnvironmentalChange { timestamp, .. }
            | MissionEvent::MissionLifecycle { timestamp, .. }
            | MissionEvent::KernelEvent { timestamp, .. }
            | MissionEvent::LinuxLogEvent { timestamp, .. }
            | MissionEvent::HardwareEvent { timestamp, .. }
            | MissionEvent::ResourceMetric { timestamp, .. }
            | MissionEvent::DDSMetric { timestamp, .. }
            | MissionEvent::NetworkEvent { timestamp, .. }
            | MissionEvent::ConfigurationEvent { timestamp, .. }
            | MissionEvent::ParameterValidationEvent { timestamp, .. } => *timestamp,
        }
    }

    pub fn event_type(&self) -> &str {
        match self {
            // Layer 1: ROS Events
            MissionEvent::LidarScan { .. } => "lidar_scan",
            MissionEvent::CameraFrame { .. } => "camera_frame",
            MissionEvent::IMUData { .. } => "imu_data",
            MissionEvent::OdometryUpdate { .. } => "odometry_update",
            MissionEvent::CostmapUpdate { .. } => "costmap_update",
            MissionEvent::RobotPose { .. } => "robot_pose",
            MissionEvent::Velocity { .. } => "velocity",
            MissionEvent::Transforms { .. } => "transforms",
            MissionEvent::RosLog { .. } => "ros_log",
            MissionEvent::Diagnostics { .. } => "diagnostics",
            MissionEvent::PointCloud { .. } => "point_cloud",
            MissionEvent::CompressedImage { .. } => "compressed_image",
            MissionEvent::CameraInfo { .. } => "camera_info",
            MissionEvent::NavigationDecision { .. } => "navigation_decision",
            MissionEvent::ObstacleDetected { .. } => "obstacle_detected",
            MissionEvent::CommunicationEvent { .. } => "communication_event",
            MissionEvent::CoordinationEvent { .. } => "coordination_event",
            MissionEvent::EnvironmentalChange { .. } => "environmental_change",
            MissionEvent::MissionLifecycle { .. } => "mission_lifecycle",
            // Layer 2: Linux/Kernel Events
            MissionEvent::KernelEvent { .. } => "kernel_event",
            MissionEvent::LinuxLogEvent { .. } => "linux_log_event",
            MissionEvent::HardwareEvent { .. } => "hardware_event",
            // Layer 3: Resource Metrics
            MissionEvent::ResourceMetric { .. } => "resource_metric",
            MissionEvent::DDSMetric { .. } => "dds_metric",
            MissionEvent::NetworkEvent { .. } => "network_event",
            // Layer 4: Configuration Events
            MissionEvent::ConfigurationEvent { .. } => "configuration_event",
            MissionEvent::ParameterValidationEvent { .. } => "parameter_validation_event",
        }
    }

    pub fn robot_id(&self) -> Option<&str> {
        match self {
            MissionEvent::LidarScan { robot_id, .. }
            | MissionEvent::CameraFrame { robot_id, .. }
            | MissionEvent::IMUData { robot_id, .. }
            | MissionEvent::OdometryUpdate { robot_id, .. }
            | MissionEvent::CostmapUpdate { robot_id, .. }
            | MissionEvent::RobotPose { robot_id, .. }
            | MissionEvent::Velocity { robot_id, .. }
            | MissionEvent::Transforms { robot_id, .. }
            | MissionEvent::RosLog { robot_id, .. }
            | MissionEvent::Diagnostics { robot_id, .. }
            | MissionEvent::PointCloud { robot_id, .. }
            | MissionEvent::CompressedImage { robot_id, .. }
            | MissionEvent::CameraInfo { robot_id, .. }
            | MissionEvent::NavigationDecision { robot_id, .. }
            | MissionEvent::ObstacleDetected { robot_id, .. } => Some(robot_id),
            MissionEvent::ResourceMetric { robot_id, .. } => robot_id.as_deref(),
            _ => None,
        }
    }

    /// The problem this event reports: an error log or a failing diagnostic.
    pub fn reported_error(&self) -> Option<String> {
        match self {
            MissionEvent::RosLog { data, .. } if data.level >= RosLog::ERROR => self.summary(),
            MissionEvent::Diagnostics { statuses, .. }
                if statuses.iter().any(|s| s.level >= DiagnosticStatus::ERROR) =>
            {
                self.summary()
            }
            _ => None,
        }
    }

    /// Whether this event is context for a failure rather than one itself:
    /// commands, transforms, logs, diagnostics and camera calibration.
    pub fn is_context(&self) -> bool {
        matches!(
            self,
            MissionEvent::Velocity { .. }
                | MissionEvent::Transforms { .. }
                | MissionEvent::RosLog { .. }
                | MissionEvent::Diagnostics { .. }
                | MissionEvent::CameraInfo { .. }
        )
    }

    /// The recorded content in one line, for events whose type says too little.
    pub fn summary(&self) -> Option<String> {
        match self {
            MissionEvent::Velocity { data, .. } => Some(format!(
                "linear {:.2?} m/s, angular {:.2?} rad/s",
                data.linear, data.angular
            )),
            MissionEvent::Transforms { transforms, .. } => Some(
                transforms
                    .iter()
                    .map(|t| {
                        format!(
                            "{} → {} at {:.2?} m",
                            t.parent_frame, t.child_frame, t.translation
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            MissionEvent::RosLog { data, .. } => Some(format!(
                "{} from {}: {}",
                data.level_name(),
                data.node,
                data.message
            )),
            MissionEvent::Diagnostics { statuses, .. } => {
                let problems: Vec<_> = statuses
                    .iter()
                    .filter(|s| s.level > 0)
                    .map(|s| format!("{} {}: {}", s.level_name(), s.name, s.message))
                    .collect();
                Some(if problems.is_empty() {
                    format!("{} OK", statuses.len())
                } else {
                    problems.join("; ")
                })
            }
            MissionEvent::PointCloud { data, .. } => {
                Some(format!("{} points", data.width as u64 * data.height as u64))
            }
            MissionEvent::CompressedImage { data, .. } => {
                Some(format!("{}, {} bytes", data.format, data.data.len()))
            }
            _ => None,
        }
    }

    pub fn sensor_type(&self) -> Option<&str> {
        match self {
            MissionEvent::LidarScan { .. } => Some("lidar"),
            MissionEvent::CameraFrame { .. } | MissionEvent::CompressedImage { .. } => {
                Some("camera")
            }
            MissionEvent::PointCloud { .. } => Some("point_cloud"),
            MissionEvent::IMUData { .. } => Some("imu"),
            MissionEvent::OdometryUpdate { .. } => Some("odometry"),
            MissionEvent::CostmapUpdate { .. } => Some("costmap"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissionRecord {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub events: Vec<MissionEvent>,
    /// Every topic of the source recording, including those not decoded.
    /// Empty when the mission did not come from a recording with topics.
    #[serde(default)]
    pub topics: Vec<TopicSummary>,
    /// The source of each event, in the same order as `events`
    #[serde(default)]
    sources: Vec<Option<MessageSource>>,
}

impl MissionRecord {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            created_at: Utc::now(),
            events: Vec::new(),
            topics: Vec::new(),
            sources: Vec::new(),
        }
    }

    pub fn add_event(&mut self, event: MissionEvent) {
        self.events.push(event);
        if !self.sources.is_empty() {
            self.sources.push(None);
        }
    }

    /// Add an event together with the recorded message it was decoded from.
    pub fn add_recorded_event(&mut self, event: MissionEvent, source: MessageSource) {
        self.sources.resize(self.events.len(), None);
        self.events.push(event);
        self.sources.push(Some(source));
    }

    /// The recorded message behind the event at `index`, when it is known.
    ///
    /// Reorder or filter events with [`sort_by_timestamp`](Self::sort_by_timestamp)
    /// and [`retain_events`](Self::retain_events), which keep sources aligned.
    pub fn source(&self, index: usize) -> Option<&MessageSource> {
        // `events` is public: after a direct edit the two may no longer match
        if self.sources.len() != self.events.len() {
            return None;
        }
        self.sources.get(index)?.as_ref()
    }

    /// The topic the event at `index` was recorded on, when it is known.
    pub fn source_topic(&self, index: usize) -> Option<&TopicSummary> {
        self.topics.get(self.source(index)?.topic)
    }

    pub fn sort_by_timestamp(&mut self) {
        self.edit_events(|events| events.sort_by_key(|(e, _)| e.timestamp()));
    }

    /// Keep only the events that match.
    pub fn retain_events(&mut self, mut keep: impl FnMut(&MissionEvent) -> bool) {
        self.edit_events(|events| events.retain(|(e, _)| keep(e)));
    }

    /// Change the event list while keeping each event with its source.
    fn edit_events(&mut self, edit: impl FnOnce(&mut Vec<(MissionEvent, Option<MessageSource>)>)) {
        let aligned = self.sources.len() == self.events.len();
        if !aligned {
            self.sources.clear();
            self.sources.resize(self.events.len(), None);
        }
        let mut pairs: Vec<_> = std::mem::take(&mut self.events)
            .into_iter()
            .zip(std::mem::take(&mut self.sources))
            .collect();
        edit(&mut pairs);
        (self.events, self.sources) = pairs.into_iter().unzip();
        if !aligned {
            self.sources.clear();
        }
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    pub fn duration(&self) -> Option<chrono::Duration> {
        if self.events.is_empty() {
            return None;
        }
        let first = self.events.first()?.timestamp();
        let last = self.events.last()?.timestamp();
        Some(last - first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mission_record_creation() {
        let mission = MissionRecord::new("test_mission");
        assert_eq!(mission.name, "test_mission");
        assert_eq!(mission.event_count(), 0);
    }

    /// Every event takes the space of the largest kind, and a mission holds many
    #[test]
    fn events_stay_small() {
        let size = std::mem::size_of::<MissionEvent>();
        assert!(size <= 256, "{size} bytes");
    }

    fn change_at(second: i64) -> MissionEvent {
        MissionEvent::MissionLifecycle {
            timestamp: DateTime::from_timestamp(second, 0).unwrap(),
            event_type: "start".to_string(),
            mission_id: second.to_string(),
        }
    }

    fn source_at(second: i64) -> MessageSource {
        MessageSource {
            topic: 0,
            log_time: DateTime::from_timestamp(second, 0).unwrap(),
            publish_time: None,
        }
    }

    #[test]
    fn sources_follow_their_events() {
        let mut mission = MissionRecord::new("m");
        for second in [3, 1, 2] {
            mission.add_recorded_event(change_at(second), source_at(second));
        }
        mission.add_event(change_at(0));
        mission.sort_by_timestamp();
        assert!(mission.source(0).is_none());
        for i in 1..4 {
            assert_eq!(
                mission.source(i).unwrap().log_time,
                mission.events[i].timestamp()
            );
        }

        mission.retain_events(|e| e.timestamp().timestamp() >= 2);
        assert_eq!(mission.event_count(), 2);
        assert_eq!(mission.source(0), Some(&source_at(2)));
        assert_eq!(mission.source(1), Some(&source_at(3)));

        let json = serde_json::to_string(&mission).unwrap();
        let loaded: MissionRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.source(1), Some(&source_at(3)));

        // A direct edit makes the pairing unknown, not wrong
        mission.events.remove(0);
        assert!(mission.source(0).is_none());
        mission.sort_by_timestamp();
        assert!(mission.source(0).is_none());
    }

    #[test]
    fn missions_saved_before_topics_were_kept_still_load() {
        let mut value = serde_json::to_value(MissionRecord::new("old")).unwrap();
        let fields = value.as_object_mut().unwrap();
        fields.remove("topics");
        fields.remove("sources");
        let mission: MissionRecord = serde_json::from_value(value).unwrap();
        assert!(mission.topics.is_empty());
    }

    #[test]
    fn test_add_event() {
        let mut mission = MissionRecord::new("test_mission");
        let event = MissionEvent::RobotPose {
            robot_id: "robot_1".to_string(),
            timestamp: Utc::now(),
            pose: Pose {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                qx: 0.0,
                qy: 0.0,
                qz: 0.0,
                qw: 1.0,
            },
            confidence: Some(0.95),
        };
        mission.add_event(event);
        assert_eq!(mission.event_count(), 1);
    }

    #[test]
    fn test_lidar_event() {
        let event = MissionEvent::LidarScan {
            robot_id: "robot_1".to_string(),
            timestamp: Utc::now(),
            data: LidarData {
                ranges: vec![1.0, 1.5, 2.0],
                intensities: Some(vec![100.0, 150.0, 200.0]),
                frame_id: "laser_frame".to_string(),
                min_angle: -std::f32::consts::PI,
                max_angle: std::f32::consts::PI,
                angle_increment: 0.01,
                range_min: 0.0,
                range_max: 30.0,
            },
        };
        assert_eq!(event.event_type(), "lidar_scan");
        assert_eq!(event.sensor_type(), Some("lidar"));
        assert_eq!(event.robot_id(), Some("robot_1"));
    }

    #[test]
    fn test_camera_event() {
        let event = MissionEvent::CameraFrame {
            robot_id: "robot_1".to_string(),
            timestamp: Utc::now(),
            data: CameraFrame {
                sensor_id: "camera_1".to_string(),
                frame_id: "camera_frame".to_string(),
                width: 640,
                height: 480,
                encoding: "rgb8".to_string(),
                image_data: vec![0u8; 640 * 480 * 3],
                camera_info: None,
            },
        };
        assert_eq!(event.event_type(), "camera_frame");
        assert_eq!(event.sensor_type(), Some("camera"));
    }

    #[test]
    fn test_event_timestamp() {
        let now = Utc::now();
        let event = MissionEvent::RobotPose {
            robot_id: "robot_1".to_string(),
            timestamp: now,
            pose: Pose {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                qx: 0.0,
                qy: 0.0,
                qz: 0.0,
                qw: 1.0,
            },
            confidence: Some(0.95),
        };
        assert_eq!(event.timestamp(), now);
    }
}

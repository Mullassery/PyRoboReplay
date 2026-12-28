use super::cdr::CdrReader;
use super::event_clock::EventClock;
use super::{ros2_messages, AdapterError, MissionAdapter};
use crate::core::event::*;
use crate::core::message_source::{MessageSource, TopicSummary};
use anyhow::Result as AnyResult;
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use std::path::Path;

pub struct Ros2Adapter;

/// Documented fallback robot id: topics with no namespace prefix
/// (`/scan`, `pose`) cannot carry an implicit robot name, so events keep
/// the original constant (Task 4.6).
pub const DEFAULT_ROBOT_ID: &str = "robot_1";

/// Derive the robot id from the topic namespace prefix (Task 4.6):
/// `/robot2/scan` -> "robot2". A leading `/` introduces the namespace, so
/// topics whose first path segment is the subject itself (`/scan`,
/// `pose`) fall back to `DEFAULT_ROBOT_ID`.
pub fn derive_robot_id(topic_name: &str) -> String {
    let name = topic_name.strip_prefix('/').unwrap_or(topic_name);
    match name.split_once('/') {
        Some((namespace, _sub)) if !namespace.is_empty() => namespace.to_string(),
        _ => DEFAULT_ROBOT_ID.to_string(),
    }
}

/// Header-stamp honoring (Task 4.6): use `std_msgs/Header.stamp` when the
/// message carries a non-zero one; zero/uninitialized stamps (and topics
/// whose payload has no header at all) fall back to the rosbag timestamp.
pub fn header_stamp_or_bag(
    header: Option<(i32, u32)>,
    bag_timestamp: DateTime<Utc>,
) -> DateTime<Utc> {
    match header {
        // Simulated time starts at zero, so its first second has `sec == 0`
        Some((sec, nsec)) if sec > 0 || (sec == 0 && nsec > 0) => {
            DateTime::<Utc>::from_timestamp(sec as i64, nsec).unwrap_or(bag_timestamp)
        }
        _ => bag_timestamp,
    }
}

#[derive(Debug, Clone)]
struct RosTopic {
    id: i64,
    name: String,
    msg_type: String,
    serialization_format: String,
}

impl RosTopic {
    fn summary(&self) -> TopicSummary {
        TopicSummary {
            name: self.name.clone(),
            message_type: self.msg_type.clone(),
            messages: 0,
            decoded: 0,
            undecoded: 0,
            undecoded_reason: None,
        }
    }

    /// The decoder for this topic, or why there is none
    fn decoder(&self) -> Result<(Decoder, EventTime), String> {
        if self.serialization_format != "cdr" {
            return Err(format!(
                "serialization format {:?} is not supported",
                self.serialization_format
            ));
        }
        decoder_for(&self.msg_type).ok_or_else(|| "no decoder for this message type".to_string())
    }
}

/// Takes the topic name, the message and the event time to use when the message
/// has no stamp of its own.
type Decoder = fn(&str, &[u8], DateTime<Utc>) -> AnyResult<MissionEvent>;

enum EventTime {
    /// The header stamp, when it is set
    Header,
    /// The receive time, on the clock of the header stamps
    Received,
}

/// The decoder for a message type. The topic name plays no part: a robot may
/// publish any type on any name.
fn decoder_for(msg_type: &str) -> Option<(Decoder, EventTime)> {
    use EventTime::{Header, Received};
    // Early rosbag2 versions wrote `sensor_msgs/Imu` for `sensor_msgs/msg/Imu`
    let decoder: (Decoder, EventTime) = match msg_type.replacen("/msg/", "/", 1).as_str() {
        "sensor_msgs/LaserScan" => (Ros2Adapter::parse_laser_scan, Header),
        "sensor_msgs/Image" => (Ros2Adapter::parse_image, Header),
        "sensor_msgs/Imu" => (Ros2Adapter::parse_imu, Header),
        "nav_msgs/Odometry" => (Ros2Adapter::parse_odometry, Header),
        "geometry_msgs/PoseWithCovarianceStamped" => (Ros2Adapter::parse_pose, Header),
        "geometry_msgs/TwistStamped" => (ros2_messages::twist_stamped, Header),
        "diagnostic_msgs/DiagnosticArray" => (ros2_messages::diagnostics, Header),
        "sensor_msgs/PointCloud2" => (ros2_messages::point_cloud, Header),
        "sensor_msgs/CompressedImage" => (ros2_messages::compressed_image, Header),
        "sensor_msgs/CameraInfo" => (ros2_messages::camera_info, Header),
        "geometry_msgs/Twist" => (ros2_messages::twist, Received),
        "tf2_msgs/TFMessage" => (ros2_messages::transforms, Received),
        "rcl_interfaces/Log" => (ros2_messages::log, Received),
        "nav_msgs/OccupancyGrid" => (ros2_messages::occupancy_grid, Received),
        _ => return None,
    };
    Some(decoder)
}

impl Ros2Adapter {
    pub fn new() -> Self {
        Self
    }

    /// Parse ROS 2 bag file (.db3 SQLite format)
    ///
    /// Decoders are chosen by message type. `MissionRecord::topics` lists every
    /// topic in the bag, with the messages that were not decoded and why.
    pub fn parse_bag_file(&self, path: &str) -> Result<MissionRecord, AdapterError> {
        if !Path::new(path).exists() {
            return Err(AdapterError::FileReadError(format!(
                "Bag file not found: {}",
                path
            )));
        }

        if !path.ends_with(".bag") && !path.ends_with(".db3") {
            return Err(AdapterError::InvalidFormat(
                "Expected .bag or .db3 file".to_string(),
            ));
        }

        self.parse_db3_file(path)
            .map_err(|e| AdapterError::ParseError(e.to_string()))
    }

    fn parse_db3_file(&self, path: &str) -> AnyResult<MissionRecord> {
        let conn = Connection::open(path)?;

        // Get mission name from file
        let filename = Path::new(path)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("ros2_mission");

        let mut mission = MissionRecord::new(format!("{} ({})", filename, Utc::now().timestamp()));

        let topics = self.get_topics(&conn)?;
        tracing::info!("Found {} topics in bag", topics.len());

        mission.topics = topics.iter().map(RosTopic::summary).collect();

        // Stamped messages first: they show how the robot's clock relates to
        // the receive times, which is all the other messages have.
        let mut samples = Vec::new();
        let mut unstamped = Vec::new();
        for (index, topic) in topics.iter().enumerate() {
            match topic.decoder() {
                Ok((decode, EventTime::Header)) => {
                    let first = mission.event_count();
                    self.read_topic(
                        &conn,
                        topic,
                        index,
                        decode,
                        |log_time| log_time,
                        &mut mission,
                    )?;
                    samples.extend((first..mission.event_count()).filter_map(|i| {
                        let log_time = mission.source(i)?.log_time;
                        let stamp = mission.events[i].timestamp();
                        // Equal times mean the header had no stamp
                        (stamp != log_time).then_some((log_time, stamp))
                    }));
                }
                Ok((decode, EventTime::Received)) => unstamped.push((index, topic, decode)),
                Err(reason) => self.count_undecoded(&conn, topic, index, reason, &mut mission)?,
            }
        }
        let clock = EventClock::new(samples);
        for (index, topic, decode) in unstamped {
            let event_time = |log_time| clock.event_time(log_time);
            self.read_topic(&conn, topic, index, decode, event_time, &mut mission)?;
        }
        self.count_messages_without_topic(&conn, &mut mission)?;

        // Sort events by timestamp
        mission.sort_by_timestamp();

        tracing::info!("Parsed {} events from bag file", mission.event_count());
        Ok(mission)
    }

    fn get_topics(&self, conn: &Connection) -> AnyResult<Vec<RosTopic>> {
        let has_format = conn
            .prepare(
                "SELECT 1 FROM pragma_table_info('topics') WHERE name = 'serialization_format'",
            )?
            .exists([])?;
        let format = if has_format {
            "serialization_format"
        } else {
            "'cdr'"
        };
        let mut stmt = conn.prepare(&format!(
            "SELECT id, name, type, {format} FROM topics ORDER BY id"
        ))?;

        let topics = stmt
            .query_map([], |row| {
                Ok(RosTopic {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    msg_type: row.get(2)?,
                    serialization_format: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(topics)
    }

    /// Decode every message of one topic, and record how many could not be.
    fn read_topic(
        &self,
        conn: &Connection,
        topic: &RosTopic,
        index: usize,
        decode: Decoder,
        event_time: impl Fn(DateTime<Utc>) -> DateTime<Utc>,
        mission: &mut MissionRecord,
    ) -> AnyResult<()> {
        let mut summary = topic.summary();
        let mut stmt = conn.prepare(
            "SELECT timestamp, data FROM messages WHERE topic_id = ? ORDER BY timestamp",
        )?;
        let mut rows = stmt.query([topic.id])?;
        while let Some(row) = rows.next()? {
            summary.messages += 1;
            let log_time = DateTime::<Utc>::from_timestamp_nanos(row.get(0)?);
            match decode(
                &topic.name,
                row.get_ref(1)?.as_blob()?,
                event_time(log_time),
            ) {
                Ok(event) => {
                    summary.decoded += 1;
                    mission.add_recorded_event(
                        event,
                        MessageSource {
                            topic: index,
                            log_time,
                            // rosbag2 SQLite bags store only the receive time
                            publish_time: None,
                        },
                    );
                }
                Err(error) => {
                    summary.undecoded += 1;
                    summary
                        .undecoded_reason
                        .get_or_insert_with(|| format!("decoding failed: {error}"));
                }
            }
        }
        mission.topics[index] = summary;
        Ok(())
    }

    /// Record the messages of a topic that has no decoder.
    fn count_undecoded(
        &self,
        conn: &Connection,
        topic: &RosTopic,
        index: usize,
        reason: String,
        mission: &mut MissionRecord,
    ) -> AnyResult<()> {
        let messages = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE topic_id = ?",
            [topic.id],
            |row| row.get::<_, i64>(0),
        )? as usize;
        let summary = &mut mission.topics[index];
        summary.messages = messages;
        summary.undecoded = messages;
        summary.undecoded_reason = (messages > 0).then_some(reason);
        Ok(())
    }

    /// Messages whose topic row is missing cannot be decoded, but they count.
    fn count_messages_without_topic(
        &self,
        conn: &Connection,
        mission: &mut MissionRecord,
    ) -> AnyResult<()> {
        let mut stmt = conn.prepare(
            "SELECT topic_id, COUNT(*) FROM messages \
             WHERE topic_id IS NULL OR topic_id NOT IN (SELECT id FROM topics) \
             GROUP BY topic_id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = row
                .get::<_, Option<i64>>(0)?
                .map_or("none".to_string(), |id| id.to_string());
            let messages = row.get::<_, i64>(1)? as usize;
            mission.topics.push(TopicSummary {
                name: format!("<topic id {id}>"),
                message_type: "unknown".to_string(),
                messages,
                decoded: 0,
                undecoded: messages,
                undecoded_reason: Some("the bag has no entry for this topic".to_string()),
            });
        }
        Ok(())
    }

    /// Real `sensor_msgs/msg/LaserScan` CDR decoding:
    /// `{Header header; float32 angle_min, angle_max, angle_increment,
    /// time_increment, scan_time, range_min, range_max; float32[] ranges,
    /// intensities;}`.
    fn parse_laser_scan(
        topic: &str,
        data: &[u8],
        timestamp: DateTime<Utc>,
    ) -> AnyResult<MissionEvent> {
        let mut r = CdrReader::new(data)?;
        let (hdr, frame_id) = r.read_header()?;
        let timestamp = header_stamp_or_bag(Some(hdr), timestamp);
        let angle_min = r.read_f32()?;
        let angle_max = r.read_f32()?;
        let angle_increment = r.read_f32()?;
        let _time_increment = r.read_f32()?;
        let _scan_time = r.read_f32()?;
        let range_min = r.read_f32()?;
        let range_max = r.read_f32()?;
        let ranges = r.read_f32_seq()?;
        let intensities = r.read_f32_seq()?;

        Ok(MissionEvent::LidarScan {
            robot_id: derive_robot_id(topic),
            timestamp,
            data: LidarData {
                ranges,
                intensities: if intensities.is_empty() {
                    None
                } else {
                    Some(intensities)
                },
                frame_id,
                min_angle: angle_min,
                max_angle: angle_max,
                angle_increment,
                range_min,
                range_max,
            },
        })
    }

    /// Real `sensor_msgs/msg/Image` CDR decoding:
    /// `{Header header; uint32 height, width; string encoding; uint8
    /// is_bigendian; uint32 step; uint8[] data;}`.
    fn parse_image(topic: &str, data: &[u8], timestamp: DateTime<Utc>) -> AnyResult<MissionEvent> {
        let mut r = CdrReader::new(data)?;
        let (hdr, frame_id) = r.read_header()?;
        let timestamp = header_stamp_or_bag(Some(hdr), timestamp);
        let height = r.read_u32()?;
        let width = r.read_u32()?;
        let encoding = r.read_string()?;
        let _is_bigendian = r.read_u8()?;
        let _step = r.read_u32()?;
        let image_data = r.read_u8_seq()?;

        Ok(MissionEvent::CameraFrame {
            robot_id: derive_robot_id(topic),
            timestamp,
            data: CameraFrame {
                sensor_id: "camera_1".to_string(),
                frame_id,
                width,
                height,
                encoding,
                image_data,
                camera_info: None,
            },
        })
    }

    /// Real `sensor_msgs/msg/Imu` CDR decoding:
    /// `{Header header; Quaternion orientation; float64[9]
    /// orientation_covariance; Vector3 angular_velocity; float64[9]
    /// angular_velocity_covariance; Vector3 linear_acceleration; float64[9]
    /// linear_acceleration_covariance;}`.
    fn parse_imu(topic: &str, data: &[u8], timestamp: DateTime<Utc>) -> AnyResult<MissionEvent> {
        let mut r = CdrReader::new(data)?;
        let (hdr, frame_id) = r.read_header()?;
        let timestamp = header_stamp_or_bag(Some(hdr), timestamp);
        let orientation = r.read_quaternion()?;
        let _orientation_covariance = r.read_f64_array::<9>()?;
        let angular_velocity = r.read_vec3()?;
        let _angular_velocity_covariance = r.read_f64_array::<9>()?;
        let linear_acceleration = r.read_vec3()?;
        let _linear_acceleration_covariance = r.read_f64_array::<9>()?;

        Ok(MissionEvent::IMUData {
            robot_id: derive_robot_id(topic),
            timestamp,
            data: IMUData {
                frame_id,
                linear_acceleration,
                angular_velocity,
                magnetometer: None,
                orientation: Some(orientation),
            },
        })
    }

    /// Real `nav_msgs/msg/Odometry` CDR decoding:
    /// `{Header header; string child_frame_id; PoseWithCovariance pose;
    /// TwistWithCovariance twist;}`, where `PoseWithCovariance = {Pose
    /// pose; float64[36] covariance;}` and `Pose = {Point position;
    /// Quaternion orientation;}`.
    fn parse_odometry(
        topic: &str,
        data: &[u8],
        timestamp: DateTime<Utc>,
    ) -> AnyResult<MissionEvent> {
        let mut r = CdrReader::new(data)?;
        let (hdr, frame_id) = r.read_header()?;
        let timestamp = header_stamp_or_bag(Some(hdr), timestamp);
        let child_frame_id = r.read_string()?;

        let position = r.read_vec3()?;
        let orientation = r.read_quaternion()?;
        let _pose_covariance = r.read_f64_array::<36>()?;

        let twist_linear = r.read_vec3()?;
        let twist_angular = r.read_vec3()?;
        let _twist_covariance = r.read_f64_array::<36>()?;

        Ok(MissionEvent::OdometryUpdate {
            robot_id: derive_robot_id(topic),
            timestamp,
            data: Odometry {
                frame_id,
                child_frame_id,
                pose: Pose {
                    x: position[0],
                    y: position[1],
                    z: position[2],
                    qx: orientation[0],
                    qy: orientation[1],
                    qz: orientation[2],
                    qw: orientation[3],
                },
                twist_linear,
                twist_angular,
            },
        })
    }

    /// Real `geometry_msgs/msg/PoseWithCovarianceStamped` CDR decoding:
    /// `{Header header; PoseWithCovariance pose;}`. `confidence` is derived
    /// from the real positional covariance (the diagonal x/y/z variance
    /// terms, `covariance[0]`, `covariance[7]`, `covariance[14]` in the
    /// standard row-major 6x6 layout) rather than the previous hardcoded
    /// `0.95` -- higher real positional uncertainty means lower confidence.
    fn parse_pose(topic: &str, data: &[u8], timestamp: DateTime<Utc>) -> AnyResult<MissionEvent> {
        let mut r = CdrReader::new(data)?;
        let (hdr, _frame_id) = r.read_header()?;
        let timestamp = header_stamp_or_bag(Some(hdr), timestamp);
        let position = r.read_vec3()?;
        let orientation = r.read_quaternion()?;
        let covariance = r.read_f64_array::<36>()?;

        let position_variance_trace = covariance[0] + covariance[7] + covariance[14];
        let confidence = (1.0 / (1.0 + position_variance_trace)).clamp(0.0, 1.0) as f32;

        Ok(MissionEvent::RobotPose {
            robot_id: derive_robot_id(topic),
            timestamp,
            pose: Pose {
                x: position[0],
                y: position[1],
                z: position[2],
                qx: orientation[0],
                qy: orientation[1],
                qz: orientation[2],
                qw: orientation[3],
            },
            confidence: Some(confidence),
        })
    }
}

impl Default for Ros2Adapter {
    fn default() -> Self {
        Self::new()
    }
}

impl MissionAdapter for Ros2Adapter {
    fn read(&self, path: &str) -> Result<MissionRecord, AdapterError> {
        self.parse_bag_file(path)
    }

    fn adapter_name(&self) -> &str {
        "ros2_adapter"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ros2_adapter_creation() {
        let adapter = Ros2Adapter::new();
        assert_eq!(adapter.adapter_name(), "ros2_adapter");
    }

    #[test]
    fn test_ros2_adapter_missing_file() {
        let adapter = Ros2Adapter::new();
        let result = adapter.read("/nonexistent/path.bag");
        assert!(result.is_err());
    }

    #[test]
    fn test_ros2_adapter_invalid_format() {
        let adapter = Ros2Adapter::new();
        let result = adapter.read("/tmp/invalid.txt");
        assert!(result.is_err());
    }
}

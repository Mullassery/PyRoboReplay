//! Bags are decoded by message type, and no message goes missing unreported.
//!
//! Decodable payloads are copied from the two `ros2_*_fixture.db3` bags, which
//! the third-party `rosbags` library encoded.

use pyroboreplay::adapters::{ros2::Ros2Adapter, MissionAdapter};
use pyroboreplay::core::event::MissionRecord;
use rusqlite::{params, Connection};
use std::path::PathBuf;
use std::process::Command;

const START_NS: i64 = 1_760_000_000_000_000_000;

struct TestBag {
    path: PathBuf,
    conn: Connection,
}

impl TestBag {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("prr_{}_{name}.db3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT, type TEXT,
                 serialization_format TEXT, offered_qos_profiles TEXT);
             CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER,
                 timestamp INTEGER, data BLOB);",
        )
        .unwrap();
        TestBag { path, conn }
    }

    fn topic_as(&self, name: &str, msg_type: &str, format: &str, count: i64, data: &[u8]) {
        self.conn
            .execute(
                "INSERT INTO topics(name, type, serialization_format) VALUES (?, ?, ?)",
                params![name, msg_type, format],
            )
            .unwrap();
        self.messages(self.conn.last_insert_rowid(), count, data);
    }

    fn topic(&self, name: &str, msg_type: &str, count: i64, data: &[u8]) {
        self.topic_as(name, msg_type, "cdr", count, data);
    }

    fn messages(&self, topic_id: i64, count: i64, data: &[u8]) {
        for i in 0..count {
            self.conn
                .execute(
                    "INSERT INTO messages(topic_id, timestamp, data) VALUES (?, ?, ?)",
                    params![topic_id, START_NS + i * 1_000_000, data],
                )
                .unwrap();
        }
    }

    fn read(&self) -> MissionRecord {
        Ros2Adapter::new()
            .read(self.path.to_str().unwrap())
            .unwrap()
    }
}

impl Drop for TestBag {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// An independently encoded message of the given type
fn payload(msg_type: &str) -> Vec<u8> {
    ["ros2_cdr_fixture", "ros2_messages_fixture"]
        .iter()
        .find_map(|name| {
            Connection::open(format!("tests/fixtures/{name}.db3"))
                .unwrap()
                .query_row(
                    "SELECT data FROM messages JOIN topics ON topics.id = topic_id
                     WHERE type = ? ORDER BY messages.id",
                    [msg_type],
                    |row| row.get(0),
                )
                .ok()
        })
        .unwrap()
}

const SCAN: &str = "sensor_msgs/msg/LaserScan";
const IMAGE: &str = "sensor_msgs/msg/Image";
const IMU: &str = "sensor_msgs/msg/Imu";
const ODOM: &str = "nav_msgs/msg/Odometry";
const POSE: &str = "geometry_msgs/msg/PoseWithCovarianceStamped";

#[test]
fn decoders_ignore_the_topic_name() {
    let bag = TestBag::new("names");
    // Every name suggests a different type than the one published
    bag.topic("/camera/scan", IMU, 1, &payload(IMU));
    bag.topic("/imu", SCAN, 1, &payload(SCAN));
    bag.topic("/pose", ODOM, 1, &payload(ODOM));
    bag.topic("/odom/lidar", IMAGE, 1, &payload(IMAGE));
    bag.topic("/where_am_i", POSE, 1, &payload(POSE));
    bag.topic("/old_style", "sensor_msgs/Imu", 1, &payload(IMU));

    let mission = bag.read();
    let mut decoded: Vec<_> = (0..mission.event_count())
        .map(|i| {
            (
                mission.source_topic(i).unwrap().name.as_str(),
                mission.events[i].event_type(),
            )
        })
        .collect();
    decoded.sort();
    assert_eq!(
        decoded,
        [
            ("/camera/scan", "imu_data"),
            ("/imu", "lidar_scan"),
            ("/odom/lidar", "camera_frame"),
            ("/old_style", "imu_data"),
            ("/pose", "odometry_update"),
            ("/where_am_i", "robot_pose"),
        ]
    );
}

/// The topics of the ROS gap audit's 13-topic bag, where 253 of 1,273 messages
/// used to disappear and point clouds were read as laser scans.
const ROBOT: [(&str, &str, i64); 13] = [
    ("/scan", SCAN, 100),
    ("/imu/data", IMU, 500),
    ("/odom", ODOM, 200),
    ("/amcl_pose", POSE, 20),
    ("/cmd_vel", "geometry_msgs/msg/Twist", 100),
    ("/tf", "tf2_msgs/msg/TFMessage", 100),
    ("/map", "nav_msgs/msg/OccupancyGrid", 1),
    ("/rosout", "rcl_interfaces/msg/Log", 1),
    ("/diagnostics", "diagnostic_msgs/msg/DiagnosticArray", 1),
    ("/lidar/points", "sensor_msgs/msg/PointCloud2", 100),
    ("/camera/image_raw", IMAGE, 50),
    ("/camera/compressed", "sensor_msgs/msg/CompressedImage", 50),
    ("/camera/camera_info", "sensor_msgs/msg/CameraInfo", 50),
];

/// That bag plus a topic of a custom type, which has no decoder.
fn robot_bag(name: &str) -> TestBag {
    let bag = TestBag::new(name);
    for (topic, msg_type, count) in ROBOT {
        bag.topic(topic, msg_type, count, &payload(msg_type));
    }
    bag.topic(
        "/arm/state",
        "my_robot_msgs/msg/ArmState",
        40,
        &[0, 1, 0, 0],
    );
    bag
}

#[test]
fn every_message_is_an_event_or_reported() {
    let mission = robot_bag("robot").read();
    assert_eq!(mission.topics.len(), 14);
    assert_eq!(mission.event_count(), 1_273);
    let expected = ROBOT.map(|(name, _, count)| (name, count as usize));
    for (topic, (name, count)) in mission.topics.iter().zip(expected) {
        assert_eq!((topic.name.as_str(), topic.decoded), (name, count));
    }

    let decoded: usize = mission.topics.iter().map(|t| t.decoded).sum();
    let undecoded: usize = mission.topics.iter().map(|t| t.undecoded).sum();
    assert_eq!(decoded, mission.event_count());
    assert_eq!(undecoded, 40);

    for topic in &mission.topics {
        assert_eq!(topic.decoded + topic.undecoded, topic.messages);
        assert_eq!(topic.undecoded > 0, topic.undecoded_reason.is_some());
        let from_topic = (0..mission.event_count())
            .filter(|&i| mission.source_topic(i).unwrap().name == topic.name)
            .count();
        assert_eq!(from_topic, topic.decoded, "{}", topic.name);
    }
}

#[test]
fn events_keep_the_receive_time_and_claim_no_publish_time() {
    let bag = TestBag::new("times");
    bag.topic("/imu", IMU, 3, &payload(IMU));
    let mission = bag.read();
    for i in 0..3 {
        let source = mission.source(i).unwrap();
        assert_eq!(
            source.log_time.timestamp_nanos_opt().unwrap(),
            START_NS + i as i64 * 1_000_000
        );
        assert_eq!(source.publish_time, None);
    }
}

#[test]
fn damaged_messages_are_counted_with_the_reason() {
    let bag = TestBag::new("damaged");
    let imu = payload(IMU);
    bag.topic("/imu", IMU, 2, &imu);
    // Every possible truncation, so a cut inside padding is covered too
    for length in 0..imu.len() {
        bag.messages(1, 1, &imu[..length]);
    }
    let mission = bag.read();
    let topic = &mission.topics[0];
    assert_eq!((topic.decoded, topic.undecoded), (2, imu.len()));
    let reason = topic.undecoded_reason.as_deref().unwrap();
    assert!(reason.starts_with("decoding failed"), "{reason}");
}

#[test]
fn other_encodings_and_orphaned_messages_are_reported() {
    let bag = TestBag::new("odd");
    bag.topic_as("/imu", IMU, "protobuf", 4, &payload(IMU));
    bag.messages(99, 3, &payload(IMU));
    let mission = bag.read();
    assert_eq!(mission.event_count(), 0);
    let undecoded: Vec<_> = mission.topics.iter().map(|t| t.undecoded).collect();
    assert_eq!(undecoded, [4, 3]);
    assert!(mission.topics[0]
        .undecoded_reason
        .as_deref()
        .unwrap()
        .contains("protobuf"));
    assert_eq!(mission.topics[1].name, "<topic id 99>");
}

fn cli(args: &[&str]) -> (String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_pyroboreplay"))
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn the_cli_reports_undecoded_messages() {
    let bag = robot_bag("cli");
    let path = bag.path.to_str().unwrap();
    let lost = "/arm/state (my_robot_msgs/msg/ArmState): 40 of 40";

    for args in [
        vec!["analyze", path],
        vec!["analyze", path, "--detect-gaps"],
        vec!["analyze", path, "--detect-gaps", "--format", "html"],
    ] {
        let (stdout, stderr) = cli(&args);
        assert!(stdout.contains(lost), "{args:?}: {stdout}");
        assert!(stderr.contains("40 of 1313 messages were not decoded"));
    }

    let (stdout, _) = cli(&["list", path]);
    assert!(stdout.contains("/arm/state [my_robot_msgs/msg/ArmState] 0/40"));

    for args in [
        vec!["list", path, "--json"],
        vec!["analyze", path, "--json"],
        vec!["replay", path, "--sensor", "imu", "--json"],
    ] {
        let value: serde_json::Value = serde_json::from_str(&cli(&args).0).unwrap();
        let topics = value["data"]["topics"].as_array().unwrap();
        assert_eq!(topics.len(), 14, "{args:?}");
        assert_eq!(topics[13]["undecoded"], 40);
    }

    let (stdout, _) = cli(&["compare", path, path, "--json"]);
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value["data"]["first"]["undecoded_counts"]["/arm/state"], 40);
}

#[test]
fn a_fully_decoded_bag_gives_no_warning() {
    let (stdout, stderr) = cli(&["analyze", "tests/fixtures/ros2_cdr_fixture.db3"]);
    assert!(!stdout.contains("not decoded"));
    assert!(!stderr.contains("not decoded"));
}

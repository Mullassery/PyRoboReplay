//! Commands, transforms, logs, diagnostics, maps, point clouds and camera data.
//!
//! `ros2_messages_fixture.db3` was encoded by the third-party `rosbags`
//! library: see `fixtures/make_ros2_messages_fixture.py`.

use chrono::{DateTime, Utc};
use pyroboreplay::adapters::{ros2::Ros2Adapter, MissionAdapter};
use pyroboreplay::core::event::{MissionEvent, MissionRecord};
use pyroboreplay::core::root_cause::RootCauseAnalyzer;
use pyroboreplay::core::{AnomalyDetector, CausalGraphBuilder};
use rusqlite::{params, Connection};

const FIXTURE: &str = "tests/fixtures/ros2_messages_fixture.db3";
const START: i64 = 1_760_000_000;

fn read(path: &str) -> MissionRecord {
    Ros2Adapter::new().read(path).unwrap()
}

fn event<'a>(mission: &'a MissionRecord, topic: &str) -> &'a MissionEvent {
    let index = (0..mission.event_count())
        .find(|&i| mission.source_topic(i).unwrap().name == topic)
        .unwrap_or_else(|| panic!("no event from {topic}"));
    &mission.events[index]
}

fn at(seconds: i64, nanoseconds: u32) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, nanoseconds).unwrap()
}

#[test]
fn every_message_of_the_fixture_is_decoded() {
    let mission = read(FIXTURE);
    assert_eq!(mission.event_count(), 10);
    assert!(mission.topics.iter().all(|t| t.undecoded == 0));
}

#[test]
fn velocities() {
    let mission = read(FIXTURE);
    for (topic, frame) in [("/cmd_vel", None), ("/cmd_vel_stamped", Some("base_link"))] {
        let MissionEvent::Velocity { data, .. } = event(&mission, topic) else {
            panic!("{topic}")
        };
        assert_eq!(data.linear, [0.5, -0.25, 0.125]);
        assert_eq!(data.angular, [0.0, 0.0, -1.5]);
        assert_eq!(data.frame_id.as_deref(), frame);
    }
    // The unstamped one takes its receive time, the other its header stamp
    assert_eq!(
        event(&mission, "/cmd_vel").timestamp(),
        at(START, 1_000_000)
    );
    assert_eq!(
        event(&mission, "/cmd_vel_stamped").timestamp(),
        at(START, 500)
    );
}

#[test]
fn transforms_keep_their_own_stamps() {
    let mission = read(FIXTURE);
    let MissionEvent::Transforms { transforms, .. } = event(&mission, "/tf") else {
        panic!()
    };
    assert_eq!(transforms.len(), 2);
    assert_eq!(transforms[0].parent_frame, "odom");
    assert_eq!(transforms[0].child_frame, "base");
    assert_eq!(transforms[1].child_frame, "arm_link_7");
    assert_eq!(transforms[1].translation, [-4.5, 2.0, 3.0]);
    assert_eq!(transforms[1].rotation, [0.0, 0.0, 0.6, 0.8]);

    let fixed = event(&mission, "/tf_static");
    assert_eq!(fixed.timestamp(), at(START, 4_000_000));
    let MissionEvent::Transforms { transforms, .. } = fixed else {
        panic!()
    };
    assert_eq!(transforms[0].stamp, Some(at(START - 3600, 500)));
}

#[test]
fn logs_and_diagnostics() {
    let mission = read(FIXTURE);
    let log = event(&mission, "/rosout");
    let MissionEvent::RosLog { data, .. } = log else {
        panic!()
    };
    assert_eq!((data.level, data.line), (40, 512));
    assert_eq!(data.stamp, Some(at(START, 7)));
    assert_eq!(data.file, "controller.cpp");
    assert_eq!(data.function, "computeControl");
    assert_eq!(
        log.reported_error().unwrap(),
        "ERROR from controller_server: Failed to make progress"
    );

    let diagnostics = event(&mission, "/diagnostics");
    let MissionEvent::Diagnostics { statuses, .. } = diagnostics else {
        panic!()
    };
    assert_eq!(statuses.len(), 2);
    assert_eq!(statuses[1].hardware_id, "hw1");
    let values = [("temp", "99"), ("rpm", "")].map(|(k, v)| (k.to_string(), v.to_string()));
    assert_eq!(statuses[1].values, values);
    assert_eq!(
        diagnostics.reported_error().unwrap(),
        "ERROR motor: overheat"
    );
}

#[test]
fn maps_keep_unknown_cells_and_use_the_receive_time() {
    let mission = read(FIXTURE);
    let map = event(&mission, "/map");
    assert_eq!(map.timestamp(), at(START, 7_000_000));
    let MissionEvent::CostmapUpdate { data, .. } = map else {
        panic!()
    };
    assert_eq!((data.width, data.height, data.resolution), (3, 2, 0.05));
    assert_eq!((data.origin.x, data.origin.y), (-1.0, -2.0));
    assert_eq!(data.data, [0, 100, 255, 50, 51, 255]);
}

#[test]
fn point_clouds_and_camera_data() {
    let mission = read(FIXTURE);
    let MissionEvent::PointCloud { data, .. } = event(&mission, "/points") else {
        panic!()
    };
    assert_eq!((data.height, data.width), (1, 2));
    assert_eq!((data.point_step, data.row_step), (8, 16));
    assert_eq!(data.fields[1].name, "intensity");
    assert_eq!((data.fields[1].offset, data.fields[1].datatype), (4, 2));
    assert_eq!(data.data.to_vec(), (0..16).collect::<Vec<u8>>());
    assert!(data.is_dense && !data.is_bigendian);

    let MissionEvent::CompressedImage { data, .. } = event(&mission, "/image/compressed") else {
        panic!()
    };
    assert_eq!(data.format, "png");
    assert!(data.data.starts_with(b"\x89PNG"));

    let MissionEvent::CameraInfo { data, .. } = event(&mission, "/camera_info") else {
        panic!()
    };
    assert_eq!((data.width, data.height), (640, 480));
    assert_eq!(data.distortion, [0.1, 0.2, 0.3, 0.4, 0.5]);
    assert_eq!((data.intrinsics[8], data.rectification[0]), (8.0, 10.0));
    assert_eq!((data.projection[0], data.projection[11]), (20.0, 31.0));
    assert_eq!(data.binning, [2, 4]);
    assert_eq!((data.roi.x_offset, data.roi.width), (1, 4));
    assert!(data.roi.do_rectify);
}

#[test]
fn saved_missions_keep_the_payloads() {
    let mission = read(FIXTURE);
    let json = serde_json::to_string(&mission).unwrap();
    let loaded: MissionRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(serde_json::to_string(&loaded).unwrap(), json);
}

/// A copy of the fixture whose messages the closure may change
fn altered(name: &str, change: impl Fn(&Connection)) -> MissionRecord {
    let path = std::env::temp_dir().join(format!("prr_{}_{name}.db3", std::process::id()));
    std::fs::copy(FIXTURE, &path).unwrap();
    let conn = Connection::open(&path).unwrap();
    change(&conn);
    drop(conn);
    let mission = read(path.to_str().unwrap());
    std::fs::remove_file(path).unwrap();
    mission
}

#[test]
fn commands_share_the_simulated_clock_of_the_stamped_messages() {
    // The recorder's wall clock is a year ahead of the header stamps
    const YEAR: i64 = 365 * 24 * 3600;
    let mission = altered("sim", |conn| {
        conn.execute(
            "UPDATE messages SET timestamp = timestamp + ?",
            [YEAR * 1_000_000_000],
        )
        .unwrap();
    });
    for topic in ["/cmd_vel", "/tf", "/tf_static", "/rosout", "/map"] {
        let shift = (event(&mission, topic).timestamp() - at(START, 0)).abs();
        assert!(shift < chrono::Duration::seconds(1), "{topic}: {shift}");
    }
    assert!(mission.duration().unwrap() < chrono::Duration::seconds(1));
    // The receive time itself is kept as recorded
    assert!(mission.source(0).unwrap().log_time > at(START + YEAR, 0));
}

#[test]
fn damaged_messages_of_every_type_are_reported() {
    let mission = altered("cut", |conn| {
        conn.execute("UPDATE messages SET data = substr(data, 1, 20)", [])
            .unwrap();
    });
    assert_eq!(mission.event_count(), 0);
    assert!(mission.topics.iter().all(|t| t.undecoded == 1));
}

fn explanations(mission: &MissionRecord, target: usize) -> Vec<String> {
    let graph = CausalGraphBuilder::new(mission.events.clone()).build();
    RootCauseAnalyzer::new(mission.events.clone())
        .with_causal_graph(graph)
        .analyze_failure(target)
        .map(|a| a.hypotheses.into_iter().map(|h| h.explanation).collect())
        .unwrap_or_default()
}

#[test]
fn reported_errors_are_candidate_causes_with_their_text() {
    let mission = altered("cause", |conn| {
        // The map arrives a second after the errors
        let map = conn
            .query_row("SELECT id FROM topics WHERE name = '/map'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        conn.execute(
            "UPDATE messages SET timestamp = timestamp + 1000000000 WHERE topic_id = ?",
            params![map],
        )
        .unwrap();
    });
    let target = mission
        .events
        .iter()
        .position(|e| matches!(e, MissionEvent::CostmapUpdate { .. }))
        .unwrap();
    let text = explanations(&mission, target).join("\n");
    assert!(
        text.contains("ERROR from controller_server: Failed to make progress"),
        "{text}"
    );
    assert!(text.contains("ERROR motor: overheat"), "{text}");
}

#[test]
fn quiet_logs_are_not_causes() {
    let mut mission = read(FIXTURE);
    for event in &mut mission.events {
        match event {
            MissionEvent::RosLog { data, .. } => data.level = 20,
            MissionEvent::Diagnostics { statuses, .. } => statuses[1].level = 1,
            _ => {}
        }
    }
    for target in 0..mission.event_count() {
        assert!(explanations(&mission, target).is_empty());
    }
}

#[test]
fn unknown_cells_and_other_maps_are_not_obstacle_changes() {
    let mut mission = read(FIXTURE);
    let map = event(&mission, "/map").clone();
    mission.retain_events(|_| false);
    let with = |cells: [u8; 6], frame: &str| {
        let mut event = map.clone();
        if let MissionEvent::CostmapUpdate { data, .. } = &mut event {
            data.data = cells.to_vec();
            data.frame_id = frame.to_string();
        }
        event
    };
    let anomalies =
        |events: Vec<MissionEvent>| AnomalyDetector::new(events).detect_costmap_anomaly().len();
    let one = [100, 0, 0, 0, 0, 0];
    let unknown = [100, 255, 255, 255, 255, 255];
    let full = [100; 6];
    assert_eq!(anomalies(vec![with(one, "map"), with(unknown, "map")]), 0);
    assert_eq!(anomalies(vec![with(one, "map"), with(full, "odom")]), 0);
    assert_eq!(anomalies(vec![with(one, "map"), with(full, "map")]), 1);
}

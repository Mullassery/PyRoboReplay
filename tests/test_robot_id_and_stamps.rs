//! Task 4.6: robot_id from topic namespace + Header.stamp honored.
//!
//! `/robot2/scan` events must carry robot_id "robot2" (first topic namespace
//! segment), and a non-zero `std_msgs/Header.stamp` must be used as the
//! event timestamp instead of the rosbag storage timestamp.

use pyroboreplay::adapters::ros2::{derive_robot_id, Ros2Adapter};
use pyroboreplay::adapters::ros2::{header_stamp_or_bag, DEFAULT_ROBOT_ID};
use pyroboreplay::adapters::MissionAdapter;
use pyroboreplay::core::event::MissionEvent;

#[test]
fn robot_id_from_topic_namespace() {
    assert_eq!(derive_robot_id("/robot2/scan"), "robot2");
    assert_eq!(derive_robot_id("/alphabot_1/camera/image_raw"), "alphabot_1");
    assert_eq!(derive_robot_id("robot3/odom"), "robot3");
    // Topics without a leading namespace segment keep the documented default.
    assert_eq!(derive_robot_id("/scan"), DEFAULT_ROBOT_ID);
    assert_eq!(derive_robot_id("pose"), DEFAULT_ROBOT_ID);
}

#[test]
fn header_stamp_preferred_when_nonzero() {
    let bag = chrono::DateTime::from_timestamp_millis(1_000_000).unwrap();
    let header = chrono::DateTime::from_timestamp(900, 42).unwrap();
    assert_eq!(header_stamp_or_bag(Some((900, 42)), bag), header);
    // zero header stamps (uninitialized) fall back to the bag timestamp
    assert_eq!(header_stamp_or_bag(Some((0, 0)), bag), bag);
    assert_eq!(header_stamp_or_bag(None, bag), bag);
}

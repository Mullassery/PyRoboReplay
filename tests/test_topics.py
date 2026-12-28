"""Topics, source details and undecoded messages in the Python API."""

import json
import shutil
import sqlite3
import warnings
from pathlib import Path

import pytest

from pyroboreplay import Mission, export_mcap

FIXTURE = Path(__file__).parent / "fixtures" / "ros2_cdr_fixture.db3"


@pytest.fixture
def bag(tmp_path):
    """The real fixture plus a custom message type, which has no decoder."""
    path = tmp_path / "robot.db3"
    shutil.copy(FIXTURE, path)
    with sqlite3.connect(path) as conn:
        conn.execute(
            "INSERT INTO topics VALUES (50, '/arm', 'my_msgs/msg/Arm', 'cdr', '', '')"
        )
        conn.executemany(
            "INSERT INTO messages(topic_id, timestamp, data) VALUES (50, ?, ?)",
            [(i, b"\0\1\0\0" + bytes(48)) for i in range(3)],
        )
    conn.close()
    return str(path)


def test_loading_warns_about_undecoded_messages(bag):
    with pytest.warns(UserWarning, match=r"3 of 9 messages were not decoded") as caught:
        mission = Mission.from_ros_bag(bag)
    assert "/arm (my_msgs/msg/Arm)" in str(caught[0].message)
    assert caught[0].filename == __file__
    assert mission.get_undecoded_message_count() == 3

    topics = {t.get_name(): t for t in mission.get_topics()}
    lost = topics["/arm"]
    assert lost.get_message_type() == "my_msgs/msg/Arm"
    assert (lost.get_message_count(), lost.get_decoded_count()) == (3, 0)
    assert lost.get_undecoded_count() == 3
    assert "no decoder" in lost.get_undecoded_reason()
    assert topics["/scan"].get_undecoded_reason() is None


def test_events_name_their_source():
    with warnings.catch_warnings():
        warnings.simplefilter("error")  # a fully decoded bag must not warn
        mission = Mission.from_ros_bag(str(FIXTURE))
    for event in mission.get_all_events():
        assert event.get_topic().startswith("/")
        assert "/msg/" in event.get_message_type()
        assert event.get_log_time()
        assert event.get_publish_time() is None  # not stored in .db3 bags
    (scan,) = mission.get_sensor_frames("lidar")
    assert scan.get_topic() == "/scan"
    assert mission.get_events_at_timestamp(scan.get_timestamp())


def test_exports_name_the_source_topic(tmp_path):
    reader = pytest.importorskip("mcap.reader")
    path = export_mcap(Mission.from_ros_bag(str(FIXTURE)), tmp_path / "out.mcap")
    with open(path, "rb") as stream:
        topics = {
            json.loads(message.data).get("topic")
            for _, channel, message in reader.make_reader(stream).iter_messages()
            if channel.topic.startswith("/events/")
        }
    assert topics == {"/scan", "/camera/image_raw", "/imu/data", "/odom", "/pose"}


def test_recorded_values_are_readable():
    messages = FIXTURE.with_name("ros2_messages_fixture.db3")
    events = {e.get_topic(): e for e in Mission.from_ros_bag(str(messages)).get_all_events()}
    assert events["/cmd_vel"].get_data()["data"]["linear"] == [0.5, -0.25, 0.125]
    transforms = events["/tf"].get_data()["transforms"]
    assert [t["child_frame"] for t in transforms] == ["base", "arm_link_7"]
    assert events["/diagnostics"].get_data()["statuses"][1]["values"][0] == ["temp", "99"]
    assert events["/rosout"].get_summary() == (
        "ERROR from controller_server: Failed to make progress"
    )
    assert events["/points"].get_sensor_type() == "point_cloud"
    assert events["/camera_info"].get_summary() is None


def test_root_cause_quotes_the_error_reported_just_before(tmp_path):
    path = tmp_path / "failure.db3"
    shutil.copy(FIXTURE.with_name("ros2_messages_fixture.db3"), path)
    second = 1_000_000_000
    with sqlite3.connect(path) as conn:
        # Maps at 1.2 s before and 0.5 s after the reported errors
        ((topic, start, data),) = conn.execute(
            "SELECT topic_id, timestamp, data FROM messages WHERE topic_id ="
            " (SELECT id FROM topics WHERE name = '/map')"
        ).fetchall()
        conn.execute("DELETE FROM messages WHERE topic_id = ?", (topic,))
        conn.executemany(
            "INSERT INTO messages(topic_id, timestamp, data) VALUES (?, ?, ?)",
            [(topic, start - 6 * second // 5, data), (topic, start + second // 2, data)],
        )
    conn.close()
    mission = Mission.from_ros_bag(str(path))
    analysis = mission.analyze_failure(start / second + 0.5)
    text = analysis.get_primary_hypothesis()
    assert "Failed to make progress" in text or "overheat" in text

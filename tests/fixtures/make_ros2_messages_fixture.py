"""Regenerate ros2_messages_fixture.db3.

The messages are encoded by the third-party `rosbags` library, not by this
crate, so the tests compare two independent CDR implementations.

    pip install rosbags && python make_ros2_messages_fixture.py
"""

import shutil
import tempfile
from pathlib import Path

import numpy as np
from rosbags.rosbag2 import StoragePlugin, Writer
from rosbags.typesys import Stores, get_typestore

store = get_typestore(Stores.ROS2_JAZZY)
T = store.types
START = 1_760_000_000
NS = 10**9


def header(frame, seconds=START):
    return T["std_msgs/msg/Header"](T["builtin_interfaces/msg/Time"](seconds, 500), frame)


def vec(x, y, z):
    return T["geometry_msgs/msg/Vector3"](x, y, z)


def quat(x, y, z, w):
    return T["geometry_msgs/msg/Quaternion"](x, y, z, w)


twist = T["geometry_msgs/msg/Twist"](vec(0.5, -0.25, 0.125), vec(0.0, 0.0, -1.5))
status = T["diagnostic_msgs/msg/DiagnosticStatus"]
pair = T["diagnostic_msgs/msg/KeyValue"]
field = T["sensor_msgs/msg/PointField"]


def transform(parent, child, x, seconds=START):
    return T["geometry_msgs/msg/TransformStamped"](
        header(parent, seconds),
        child,
        T["geometry_msgs/msg/Transform"](vec(x, 2.0, 3.0), quat(0.0, 0.0, 0.6, 0.8)),
    )


# A 1x1 PNG
PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
    "0000000d49444154789c6360606060000000050001a5f645400000000049454e44ae426082"
)

messages = [
    ("/cmd_vel", twist),
    ("/cmd_vel_stamped", T["geometry_msgs/msg/TwistStamped"](header("base_link"), twist)),
    (
        "/tf",
        T["tf2_msgs/msg/TFMessage"](
            [transform("odom", "base", 1.0), transform("base", "arm_link_7", -4.5)]
        ),
    ),
    ("/tf_static", T["tf2_msgs/msg/TFMessage"]([transform("base", "laser", 0.1, START - 3600)])),
    (
        "/rosout",
        T["rcl_interfaces/msg/Log"](
            T["builtin_interfaces/msg/Time"](START, 7),
            40,
            "controller_server",
            "Failed to make progress",
            "controller.cpp",
            "computeControl",
            512,
        ),
    ),
    (
        "/diagnostics",
        T["diagnostic_msgs/msg/DiagnosticArray"](
            header(""),
            [
                status(0, "imu", "fine", "hw0", []),
                status(2, "motor", "overheat", "hw1", [pair("temp", "99"), pair("rpm", "")]),
            ],
        ),
    ),
    (
        "/map",
        T["nav_msgs/msg/OccupancyGrid"](
            header("map", START - 3600),
            T["nav_msgs/msg/MapMetaData"](
                T["builtin_interfaces/msg/Time"](1, 2),
                0.05,
                3,
                2,
                T["geometry_msgs/msg/Pose"](
                    T["geometry_msgs/msg/Point"](-1.0, -2.0, 0.0), quat(0.0, 0.0, 0.0, 1.0)
                ),
            ),
            np.array([0, 100, -1, 50, 51, -1], dtype=np.int8),
        ),
    ),
    (
        "/points",
        T["sensor_msgs/msg/PointCloud2"](
            header("lidar"),
            1,
            2,
            [field("x", 0, 7, 1), field("intensity", 4, 2, 1)],
            False,
            8,
            16,
            np.arange(16, dtype=np.uint8),
            True,
        ),
    ),
    (
        "/image/compressed",
        T["sensor_msgs/msg/CompressedImage"](
            header("cam"), "png", np.frombuffer(PNG, dtype=np.uint8)
        ),
    ),
    (
        "/camera_info",
        T["sensor_msgs/msg/CameraInfo"](
            header("cam"),
            480,
            640,
            "plumb_bob",
            np.array([0.1, 0.2, 0.3, 0.4, 0.5]),
            np.arange(9, dtype=np.float64),
            np.arange(10, 19, dtype=np.float64),
            np.arange(20, 32, dtype=np.float64),
            2,
            4,
            T["sensor_msgs/msg/RegionOfInterest"](1, 2, 3, 4, True),
        ),
    ),
]

with tempfile.TemporaryDirectory() as folder:
    bag = Path(folder) / "bag"
    with Writer(bag, version=9, storage_plugin=StoragePlugin.SQLITE3) as writer:
        for i, (topic, message) in enumerate(messages):
            kind = message.__msgtype__
            connection = writer.add_connection(topic, kind, typestore=store)
            data = store.serialize_cdr(message, kind)
            writer.write(connection, START * NS + (i + 1) * 1_000_000, data)
    (database,) = bag.glob("*.db3")
    shutil.copy(database, Path(__file__).with_name("ros2_messages_fixture.db3"))

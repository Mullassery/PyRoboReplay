# PyRoboReplay Python API Reference

Complete reference for the PyRoboReplay Python API.

## Mission Class

The main entry point for working with robot missions.

### Creating a Mission

```python
from pyroboreplay import Mission

# Load from ROS 2 bag file
mission = Mission.from_ros_bag("path/to/mission.db3")
```

**Parameters:**
- `path` (str): Path to ROS 2 bag file (.db3 or .bag format)

**Returns:**
- `Mission`: Mission object with all events loaded

**Raises:**
- `IOError`: If file not found or cannot be read
- `ValueError`: If file is not a valid ROS 2 bag

**Warns:**
- `UserWarning`: If some messages could not be decoded. The warning names each topic.

### Properties & Methods

#### Basic Info

```python
mission.mission_id()           # → str: Unique mission identifier (UUID)
mission.name()                 # → str: Mission name (from filename or metadata)
mission.event_count()          # → int: Total number of events
mission.duration_seconds()     # → Optional[int]: Mission duration in seconds
```

#### Topics and Undecoded Messages

These message types become events, whatever the topic name:

| Message type | Event type |
|---|---|
| `sensor_msgs/msg/LaserScan` | `lidar_scan` |
| `sensor_msgs/msg/Image` | `camera_frame` |
| `sensor_msgs/msg/CompressedImage` | `compressed_image` |
| `sensor_msgs/msg/CameraInfo` | `camera_info` |
| `sensor_msgs/msg/PointCloud2` | `point_cloud` |
| `sensor_msgs/msg/Imu` | `imu_data` |
| `nav_msgs/msg/Odometry` | `odometry_update` |
| `nav_msgs/msg/OccupancyGrid` | `costmap_update` |
| `geometry_msgs/msg/PoseWithCovarianceStamped` | `robot_pose` |
| `geometry_msgs/msg/Twist`, `TwistStamped` | `velocity` |
| `tf2_msgs/msg/TFMessage` | `transforms` |
| `rcl_interfaces/msg/Log` | `ros_log` |
| `diagnostic_msgs/msg/DiagnosticArray` | `diagnostics` |

Every other message is counted here.

```python
mission.get_undecoded_message_count()   # → int
for topic in mission.get_topics():      # every topic in the bag
    topic.get_name()                    # → str: "/arm/state"
    topic.get_message_type()            # → str: "my_robot_msgs/msg/ArmState"
    topic.get_message_count()           # → int: recorded messages
    topic.get_decoded_count()           # → int: messages that became events
    topic.get_undecoded_count()         # → int
    topic.get_undecoded_reason()        # → Optional[str]
```

Each event names its source:

```python
event.get_topic()          # → Optional[str]: "/scan"
event.get_message_type()   # → Optional[str]: "sensor_msgs/msg/LaserScan"
event.get_log_time()       # → Optional[str]: when the recorder received it
event.get_publish_time()   # → Optional[str]: None for .db3 bags, which do not store it
```

These are `None` for missions that did not come from a bag.

An event's timestamp is its header stamp. `Twist`, `TFMessage`, `Log` and `OccupancyGrid`
events use the receive time instead. When header stamps and receive times differ by more
than 10 s, as in many simulated bags, that receive time is moved onto the header clock;
`get_log_time()` stays as recorded.

```python
event.get_data()      # → dict: the recorded values
event.get_summary()   # → Optional[str]: "ERROR from controller_server: Failed to make progress"
```

#### Sensor Discovery

```python
sensors = mission.get_available_sensors()
# → List[str]: ["lidar", "camera", "imu", "odometry"]
```

Returns all unique sensor types in the mission, sorted alphabetically.

#### Sensor Queries (Individual Replay)

```python
# Get all frames from one sensor type
lidar_frames = mission.get_sensor_frames("lidar")
# → List[Event]: All lidar scan events

camera_frames = mission.get_sensor_frames("camera")
# → List[Event]: All camera frame events

imu_data = mission.get_sensor_frames("imu")
# → List[Event]: All IMU data events

odom_updates = mission.get_sensor_frames("odometry")
# → List[Event]: All odometry updates
```

**Sensor Types:**
- `"lidar"` - LidarScan events (laser scanner)
- `"camera"` - CameraFrame and CompressedImage events (image data)
- `"point_cloud"` - PointCloud events
- `"imu"` - IMUData events (accelerometer, gyroscope, magnetometer)
- `"odometry"` - Odometry events (pose, velocity)
- `"costmap"` - Costmap events (occupancy grid)

#### Multi-Sensor Queries

```python
# Get frames from multiple sensors
frames = mission.get_multi_sensor_frames(["lidar", "camera"])
# → List[Event]: All lidar + camera events (24k total in warehouse mission)

# Useful for synchronized multi-sensor analysis
for frame in frames:
    if frame.get_sensor_type() == "lidar":
        print(f"Lidar at {frame.get_timestamp()}")
    elif frame.get_sensor_type() == "camera":
        print(f"Camera at {frame.get_timestamp()}")
```

#### Holistic Queries (All Sensors)

```python
# Get all events at a specific timestamp
timestamp = "2026-07-21T13:37:47Z"  # ISO 8601 format
events_at_t = mission.get_events_at_timestamp(timestamp)
# → List[Event]: All sensor observations at this moment

print(f"At {timestamp}, sensors recorded:")
for event in events_at_t:
    print(f"  - {event.get_sensor_type()}")
```

#### Event Statistics

```python
# Get breakdown of events by type
counts = mission.get_event_counts()
# → List[Tuple[str, int]]: [("imu_data", 60000), ("camera_frame", 18000), ...]

for event_type, count in counts:
    percentage = (count / mission.event_count()) * 100
    print(f"{event_type}: {count} ({percentage:.1f}%)")
```

#### Get All Events

```python
all_events = mission.get_all_events()
# → List[Event]: Every event in the mission (chronologically sorted)

for event in all_events[:10]:
    print(f"{event.get_timestamp()}: {event.get_event_type()}")
```

#### Export

```python
json_str = mission.to_json()
# → str: Mission serialized as JSON (for data export/sharing)

with open("mission_export.json", "w") as f:
    f.write(json_str)
```

---

## Event Class

Represents a single sensor or navigation event.

### Properties

```python
event = mission.get_sensor_frames("lidar")[0]

event.get_event_type()      # → str: "lidar_scan", "camera_frame", etc.
event.get_timestamp()        # → str: ISO 8601 timestamp "2026-07-21T13:37:47Z"
event.get_robot_id()         # → Optional[str]: Robot identifier, e.g. "warehouse_robot_1"
event.get_sensor_type()      # → Optional[str]: "lidar", "camera", "imu", "odometry", or None
```

### Examples

```python
# Print event details
event = mission.get_all_events()[0]
print(f"Event: {event}")
# Output: Event(type='lidar_scan', timestamp='2026-07-21T13:37:47.123456Z', 
#         robot='warehouse_robot_1', sensor='lidar')

# Filter events by type
lidar_events = [e for e in mission.get_all_events() 
                if e.get_sensor_type() == "lidar"]

# Get robot-specific events
robot_1_events = [e for e in mission.get_all_events() 
                  if e.get_robot_id() == "robot_1"]

# Time-range filtering
from datetime import datetime, timedelta
start = datetime.fromisoformat("2026-07-21T13:37:47Z")
end = start + timedelta(minutes=5)
events_in_range = [e for e in mission.get_all_events()
                   if start.isoformat() <= e.get_timestamp() <= end.isoformat()]
```

---

## Common Patterns

### Replay Specific Sensor Over Time

```python
mission = Mission.from_ros_bag("mission.bag")
lidar_frames = mission.get_sensor_frames("lidar")

print(f"Replaying {len(lidar_frames)} lidar scans...")
for i, frame in enumerate(lidar_frames):
    print(f"[{i+1}/{len(lidar_frames)}] {frame.get_timestamp()}")
    # Process lidar data...
```

### Analyze Coverage Efficiency

```python
mission = Mission.from_ros_bag("mission.bag")

# Count sensor observations per second
duration = mission.duration_seconds()
lidar_hz = len(mission.get_sensor_frames("lidar")) / duration
camera_hz = len(mission.get_sensor_frames("camera")) / duration

print(f"Lidar frequency: {lidar_hz:.1f} Hz")
print(f"Camera frequency: {camera_hz:.1f} Hz")
```

### Compare Two Missions

```python
mission_a = Mission.from_ros_bag("strategy_a.bag")
mission_b = Mission.from_ros_bag("strategy_b.bag")

# Compare mission lengths
print(f"Strategy A: {mission_a.duration_seconds()}s")
print(f"Strategy B: {mission_b.duration_seconds()}s")

# Compare sensor coverage
print(f"Strategy A lidar: {len(mission_a.get_sensor_frames('lidar'))} scans")
print(f"Strategy B lidar: {len(mission_b.get_sensor_frames('lidar'))} scans")
```

### Jupyter Notebook Analysis

```python
import pandas as pd
from pyroboreplay import Mission

# Load mission
mission = Mission.from_ros_bag("mission.bag")

# Create analysis dataframe
events_data = []
for event in mission.get_all_events():
    events_data.append({
        'timestamp': event.get_timestamp(),
        'type': event.get_event_type(),
        'sensor': event.get_sensor_type(),
        'robot': event.get_robot_id(),
    })

df = pd.DataFrame(events_data)

# Analyze
print(df.groupby('sensor')['type'].count())
print(df.groupby('robot')['type'].count())
```

---

## Error Handling

```python
from pyroboreplay import Mission

try:
    mission = Mission.from_ros_bag("nonexistent.bag")
except IOError as e:
    print(f"Failed to load bag: {e}")

# Graceful handling of empty queries
mission = Mission.from_ros_bag("mission.bag")
events = mission.get_sensor_frames("nonexistent_sensor")
if not events:
    print("No events found for that sensor type")
```

---

## Performance Notes

All operations are optimized for interactive use:

- **Query latency**: <10ms (even for 1M+ events)
- **Memory efficient**: References to events, not copies
- **Batch processing**: Linear iteration over all events

For very large missions (>10M events), consider:
- Filtering by sensor type first (`get_sensor_frames`)
- Using time ranges in your own Python code
- Exporting to pandas DataFrame for vectorized operations

---

## Phase 12-15 / interop functions

These functions take and return JSON strings so they can be used without any
extra Python classes. All of them are backed by Rust core modules.

### `load_pyterrainmap_grid(path) -> str`

Read a `pyterrain_map.gridmap.write_grid_map()` export. Returns a JSON object
`{"document": ..., "summary": ...}`. Only `format == "pyterrainmap-gridmap"`
and `version == 1` are accepted.

### `analyze_detection_gaps(yolo_detections_json, dino_detections_json) -> str`

Compare externally generated DINO detections with the robot's YOLO detections.
Inputs are JSON arrays of `DetectedObject` and `DINODetection` respectively.
Returns `{stats, gaps}`.

### `fuse_rgb_thermal(rgb_detections_json, thermal_frame_json) -> str`

Fuse a JSON array of `DetectedObject` with a JSON `ThermalFrame`. Returns
`{stats, fused_detections, thermal_only, disagreements}`.

### `analyze_nav2_diagnostics(input_json) -> str`

Run Phase 15's heuristics on a measurements document:

```json
{
  "localization": {
    "particle_spread_before": 0.3,
    "particle_spread_after": 1.8,
    "odometry_error_rate": 0.02,
    "distance_traveled": 20.0,
    "detected_features": 3,
    "features_threshold": 50,
    "lighting_conditions": "low_light",
    "confidence": 0.3,
    "estimated_error": 0.9,
    "map_matches_per_scan": 4
  },
  "planner": {
    "replanning_frequency": 1.0,
    "time_since_goal_update": 10.0,
    "plan_divergence": 0.4,
    "oscillation_magnitude": 0.8,
    "plan_attempts": 10,
    "failed_attempts": 8,
    "distance_to_goal": 4.0
  },
  "costmap": {
    "inflation_radius": 0.5,
    "robot_footprint": 0.2,
    "static_layer_size": 100,
    "dynamic_layer_size": 0
  },
  "dynamic_obstacle": {"human_detected": true, "distance_to_human": 1.2},
  "semantic": {"failure_near_door": true, "door_detected": true},
  "classification": {
    "failure_type": "door_crossing",
    "environment_type": "office",
    "scale_meters": 50.0
  },
  "hypothesis": {
    "localization_confidence": 0.3,
    "planner_quality": 0.9,
    "costmap_validity": 0.9
  }
}
```

Every section is optional; an analyzer runs only when its required fields are
present. Returns localization/planner/costmap/dynamic/semantic findings,
optional classification and root cause, and text summaries.

### `build_navigation_session(bag_path, logs_path=None, log_type="syslog", nav2_export=None) -> str`

Build a Phase 14 session from recorded sources and return its summary
(event counts, modalities, completeness, first error timestamp). `log_type` is
one of `syslog`, `dmesg`, or `journalctl`.

## Phase 16-20 JSON operation bridge

Phases 16-20 are not exposed as typed Python APIs. Six real Rust operations
are available through a JSON allowlist instead. See
[Advanced operations](ADVANCED_OPS.md) for payload and response examples.

### `ops() -> list[tuple[str, str, str]]`

Returns `(name, description, schema_json)` for each allowlisted operation.
`schema_json` is a JSON-Schema-style payload description.

### `run_op(op, payload_json) -> str`

Runs one operation and returns a JSON object as a string. Raises `ValueError`
for an unknown operation or malformed/invalid payload, and `RuntimeError` if
the Rust operation fails. Registered operations:

- `phase16.causal_graph`
- `phase17.counterfactual`
- `phase18.fleet_learning`
- `phase19.temporal_patterns`
- `phase19.trend_detection`
- `phase20.decision_tree`

```python
import json
import pyroboreplay

schema = dict((name, schema) for name, _, schema in pyroboreplay.ops())
result = json.loads(pyroboreplay.run_op(
    "phase18.fleet_learning",
    json.dumps({"robots": {"r1": [{"succeeded": True, "time_ms": 1000}]}}),
))
```

## CLI additions

```
pyroboreplay terrain GRID_MAP [--format json] [--output FILE]
pyroboreplay forensics [--yolo F] [--dino F] [--rgb F] [--thermal F] [--format json]
pyroboreplay nav2 INPUT [--format json]
pyroboreplay session [BAG_FILE] [--logs F] [--log-type syslog] [--nav2-export DIR]
pyroboreplay export BAG_FILE OUTPUT [--format mcap]
```

Rerun export is available as `pyroboreplay-export BAG OUTPUT --format rerun`
(requires `pip install "pyroboreplay[rerun]"`) or the `export_mission` Python
function.

## Version Info

- **PyRoboReplay**: v2.13.0
- **Python**: 3.10+ required
- **Supported bag formats**: ROS 2 .db3 (SQLite) and .mcap

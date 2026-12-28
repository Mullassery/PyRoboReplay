//! CDR layouts of the ROS 2 message types that describe commands, transforms,
//! logs, diagnostics, maps, point clouds and cameras.
//!
//! `event_time` is the time to give an event whose message carries no stamp
//! that can be used as one.

use super::cdr::CdrReader;
use super::ros2::{derive_robot_id, header_stamp_or_bag};
use crate::core::event::*;
use anyhow::Result;
use bytes::Bytes;
use chrono::{DateTime, Utc};

fn stamp((sec, nanosec): (i32, u32)) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(sec as i64, nanosec)
}

fn velocity(
    r: &mut CdrReader,
    topic: &str,
    timestamp: DateTime<Utc>,
    frame_id: Option<String>,
) -> Result<MissionEvent> {
    Ok(MissionEvent::Velocity {
        robot_id: derive_robot_id(topic),
        timestamp,
        data: Velocity {
            frame_id,
            linear: r.read_vec3()?,
            angular: r.read_vec3()?,
        },
    })
}

/// `geometry_msgs/msg/Twist`
pub fn twist(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    velocity(&mut CdrReader::new(data)?, topic, event_time, None)
}

/// `geometry_msgs/msg/TwistStamped`
pub fn twist_stamped(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let (header, frame_id) = r.read_header()?;
    let timestamp = header_stamp_or_bag(Some(header), event_time);
    velocity(&mut r, topic, timestamp, Some(frame_id))
}

/// `tf2_msgs/msg/TFMessage`. Each transform has its own stamp, and static ones
/// may be far older than the recording, so the event takes `event_time`.
pub fn transforms(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let mut transforms = Vec::new();
    for _ in 0..r.read_u32()? {
        let (header, parent_frame) = r.read_header()?;
        transforms.push(Transform {
            stamp: stamp(header),
            parent_frame,
            child_frame: r.read_string()?,
            translation: r.read_vec3()?,
            rotation: r.read_quaternion()?,
        });
    }
    Ok(MissionEvent::Transforms {
        robot_id: derive_robot_id(topic),
        timestamp: event_time,
        transforms,
    })
}

/// `rcl_interfaces/msg/Log`. Its stamp is wall time even when the rest of the
/// robot runs on simulated time, so the event takes `event_time`.
pub fn log(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    Ok(MissionEvent::RosLog {
        robot_id: derive_robot_id(topic),
        timestamp: event_time,
        data: RosLog {
            stamp: stamp(r.read_time()?),
            level: r.read_u8()?,
            node: r.read_string()?,
            message: r.read_string()?,
            file: r.read_string()?,
            function: r.read_string()?,
            line: r.read_u32()?,
        },
    })
}

/// `diagnostic_msgs/msg/DiagnosticArray`
pub fn diagnostics(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let (header, _frame_id) = r.read_header()?;
    let mut statuses = Vec::new();
    for _ in 0..r.read_u32()? {
        statuses.push(DiagnosticStatus {
            level: r.read_u8()?,
            name: r.read_string()?,
            message: r.read_string()?,
            hardware_id: r.read_string()?,
            values: {
                let mut values = Vec::new();
                for _ in 0..r.read_u32()? {
                    values.push((r.read_string()?, r.read_string()?));
                }
                values
            },
        });
    }
    Ok(MissionEvent::Diagnostics {
        robot_id: derive_robot_id(topic),
        timestamp: header_stamp_or_bag(Some(header), event_time),
        statuses,
    })
}

/// `nav_msgs/msg/OccupancyGrid`. A latched map keeps the stamp of when it was
/// loaded, often before the recording, so the event takes `event_time`.
pub fn occupancy_grid(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let (_header, frame_id) = r.read_header()?;
    let _map_load_time = r.read_time()?;
    let resolution = r.read_f32()?;
    let width = r.read_u32()?;
    let height = r.read_u32()?;
    let position = r.read_vec3()?;
    let orientation = r.read_quaternion()?;
    Ok(MissionEvent::CostmapUpdate {
        robot_id: derive_robot_id(topic),
        timestamp: event_time,
        data: Costmap {
            frame_id,
            resolution,
            width,
            height,
            origin: Pose {
                x: position[0],
                y: position[1],
                z: position[2],
                qx: orientation[0],
                qy: orientation[1],
                qz: orientation[2],
                qw: orientation[3],
            },
            data: r.read_u8_seq()?,
        },
    })
}

/// `sensor_msgs/msg/PointCloud2`
pub fn point_cloud(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let (header, frame_id) = r.read_header()?;
    let height = r.read_u32()?;
    let width = r.read_u32()?;
    let mut fields = Vec::new();
    for _ in 0..r.read_u32()? {
        fields.push(PointField {
            name: r.read_string()?,
            offset: r.read_u32()?,
            datatype: r.read_u8()?,
            count: r.read_u32()?,
        });
    }
    Ok(MissionEvent::PointCloud {
        robot_id: derive_robot_id(topic),
        timestamp: header_stamp_or_bag(Some(header), event_time),
        data: PointCloud {
            frame_id,
            height,
            width,
            fields,
            is_bigendian: r.read_u8()? != 0,
            point_step: r.read_u32()?,
            row_step: r.read_u32()?,
            data: Bytes::from(r.read_u8_seq()?),
            is_dense: r.read_u8()? != 0,
        },
    })
}

/// `sensor_msgs/msg/CompressedImage`
pub fn compressed_image(
    topic: &str,
    data: &[u8],
    event_time: DateTime<Utc>,
) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let (header, frame_id) = r.read_header()?;
    Ok(MissionEvent::CompressedImage {
        robot_id: derive_robot_id(topic),
        timestamp: header_stamp_or_bag(Some(header), event_time),
        data: CompressedImage {
            frame_id,
            format: r.read_string()?,
            data: Bytes::from(r.read_u8_seq()?),
        },
    })
}

/// `sensor_msgs/msg/CameraInfo`
pub fn camera_info(topic: &str, data: &[u8], event_time: DateTime<Utc>) -> Result<MissionEvent> {
    let mut r = CdrReader::new(data)?;
    let (header, frame_id) = r.read_header()?;
    let height = r.read_u32()?;
    let width = r.read_u32()?;
    Ok(MissionEvent::CameraInfo {
        robot_id: derive_robot_id(topic),
        timestamp: header_stamp_or_bag(Some(header), event_time),
        data: Box::new(CameraInfo {
            frame_id,
            width,
            height,
            distortion_model: r.read_string()?,
            distortion: r.read_f64_seq()?,
            intrinsics: r.read_f64_array::<9>()?,
            rectification: r.read_f64_array::<9>()?,
            projection: r.read_f64_array::<12>()?,
            binning: [r.read_u32()?, r.read_u32()?],
            roi: RegionOfInterest {
                x_offset: r.read_u32()?,
                y_offset: r.read_u32()?,
                height: r.read_u32()?,
                width: r.read_u32()?,
                do_rectify: r.read_u8()? != 0,
            },
        }),
    })
}

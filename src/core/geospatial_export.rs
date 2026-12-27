use crate::core::anomaly_detector::Failure;
use crate::core::event::MissionEvent;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Geospatial hotspot (zone with high failure density)
#[derive(Debug, Clone)]
pub struct GeoHotspot {
    /// Zone identifier
    pub zone_id: String,
    /// Center X coordinate
    pub center_x: f64,
    /// Center Y coordinate
    pub center_y: f64,
    /// Radius (meters)
    pub radius: f64,
    /// Failure count
    pub failure_count: usize,
    /// Dominant failure type
    pub dominant_failure_type: String,
}

/// GeoJSON Feature for mission events
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoJsonFeature {
    pub r#type: String,
    /// `None` (JSON `null`) when the feature has no geographic position
    pub geometry: Option<GeoJsonGeometry>,
    pub properties: HashMap<String, String>,
}

/// GeoJSON Geometry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoJsonGeometry {
    pub r#type: String,
    pub coordinates: Vec<f64>,
}

/// GeoJSON FeatureCollection for mission analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoJsonExport {
    pub r#type: String,
    pub features: Vec<GeoJsonFeature>,
}

/// Coverage raster data (grid-based)
#[derive(Debug, Clone)]
pub struct CoverageRaster {
    /// Grid width (number of cells in X)
    pub width: usize,
    /// Grid height (number of cells in Y)
    pub height: usize,
    /// Cell resolution in meters
    pub resolution: f32,
    /// Origin X coordinate
    pub origin_x: f64,
    /// Origin Y coordinate
    pub origin_y: f64,
    /// Coordinate Reference System (e.g., "EPSG:4326")
    pub crs: String,
    /// Raster data (0-255 scale)
    pub data: Vec<Vec<u8>>,
}

/// Farthest a pose may be from a failure in time and still locate it.
const MAX_POSE_AGE_SECONDS: f64 = 1.0;

/// Where the robot was, in its own map or odometry frame (metres).
struct LocalPosition {
    x: f64,
    y: f64,
    frame: String,
    offset_seconds: f64,
}

/// Recorded pose nearest to `time`, if one is close enough.
///
/// A failure does not name its robot, so a recording with poses from several
/// robots cannot locate it.
fn local_position(events: &[MissionEvent], time: DateTime<Utc>) -> Option<LocalPosition> {
    let mut robot: Option<&str> = None;
    let mut nearest: Option<LocalPosition> = None;
    for event in events {
        let (pose, frame) = match event {
            MissionEvent::OdometryUpdate { data, .. } => (&data.pose, data.frame_id.as_str()),
            MissionEvent::RobotPose { pose, .. } => (pose, "unknown"),
            _ => continue,
        };
        let id = event.robot_id();
        if robot.is_some() && robot != id {
            return None;
        }
        robot = id;
        let offset_seconds = (event.timestamp() - time).as_seconds_f64();
        if offset_seconds.abs() <= MAX_POSE_AGE_SECONDS
            && nearest
                .as_ref()
                .is_none_or(|n| offset_seconds.abs() < n.offset_seconds.abs())
        {
            nearest = Some(LocalPosition {
                x: pose.x,
                y: pose.y,
                frame: frame.to_string(),
                offset_seconds,
            });
        }
    }
    nearest
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Exports mission data to GIS-compatible formats
pub struct GeospatialExporter;

impl GeospatialExporter {
    /// Export failures as GeoJSON FeatureCollection
    ///
    /// GeoJSON coordinates are longitude and latitude, which a mission does not
    /// record, so `geometry` is null. When a pose from `events` is close enough
    /// in time, its position is given in metres in the `local_*` properties.
    pub fn failures_to_geojson(failures: &[Failure], events: &[MissionEvent]) -> GeoJsonExport {
        let mut features = Vec::new();

        for (idx, failure) in failures.iter().enumerate() {
            let mut properties = HashMap::new();
            properties.insert("id".to_string(), idx.to_string());
            properties.insert("failure_type".to_string(), failure.failure_type.clone());
            properties.insert("severity".to_string(), failure.severity.clone());
            properties.insert(
                "timestamp".to_string(),
                failure.timestamp_seconds.to_string(),
            );
            properties.insert(
                "confidence".to_string(),
                format!("{:.2}", failure.confidence),
            );
            properties.insert("description".to_string(), failure.description.clone());

            // Add evidence as properties
            for (key, value) in &failure.evidence {
                properties.insert(format!("evidence_{}", key), value.clone());
            }

            if let Some(position) = local_position(events, failure.timestamp) {
                properties.insert("local_x_m".to_string(), position.x.to_string());
                properties.insert("local_y_m".to_string(), position.y.to_string());
                properties.insert("local_frame".to_string(), position.frame);
                properties.insert(
                    "local_pose_offset_s".to_string(),
                    format!("{:.3}", position.offset_seconds),
                );
            }

            let feature = GeoJsonFeature {
                r#type: "Feature".to_string(),
                geometry: None,
                properties,
            };

            features.push(feature);
        }

        GeoJsonExport {
            r#type: "FeatureCollection".to_string(),
            features,
        }
    }

    /// Export hotspots as GeoJSON polygons
    pub fn hotspots_to_geojson(hotspots: &[GeoHotspot]) -> GeoJsonExport {
        let mut features = Vec::new();

        for hotspot in hotspots.iter() {
            let mut properties = HashMap::new();
            properties.insert("zone_id".to_string(), hotspot.zone_id.clone());
            properties.insert(
                "failure_count".to_string(),
                hotspot.failure_count.to_string(),
            );
            properties.insert(
                "dominant_failure".to_string(),
                hotspot.dominant_failure_type.clone(),
            );
            properties.insert("radius_m".to_string(), format!("{:.1}", hotspot.radius));

            // Create circular polygon (simplified: 8 points)
            let mut coords = Vec::new();
            for i in 0..8 {
                let angle = (i as f64) * std::f64::consts::PI / 4.0;
                let x = hotspot.center_x + hotspot.radius * angle.cos();
                let y = hotspot.center_y + hotspot.radius * angle.sin();
                coords.push(vec![x, y]);
            }
            // Close polygon
            if let Some(first) = coords.first() {
                coords.push(first.clone());
            }

            let feature = GeoJsonFeature {
                r#type: "Feature".to_string(),
                geometry: Some(GeoJsonGeometry {
                    r#type: "Polygon".to_string(),
                    coordinates: coords.into_iter().flatten().collect(),
                }),
                properties,
            };

            features.push(feature);
        }

        GeoJsonExport {
            r#type: "FeatureCollection".to_string(),
            features,
        }
    }

    /// Create coverage raster (grid-based heatmap)
    pub fn create_coverage_raster(
        width: usize,
        height: usize,
        resolution: f32,
        origin_x: f64,
        origin_y: f64,
    ) -> CoverageRaster {
        let data = vec![vec![128u8; width]; height];

        CoverageRaster {
            width,
            height,
            resolution,
            origin_x,
            origin_y,
            crs: "EPSG:4326".to_string(),
            data,
        }
    }

    /// Export as GeoTIFF format (returns metadata and raster data)
    pub fn to_geotiff_metadata(raster: &CoverageRaster) -> String {
        format!(
            r#"TIFF Metadata:
Width: {}
Height: {}
Resolution: {} m
Origin: ({}, {})
CRS: {}
Data type: UInt8 (0-255)
Bands: 1 (Coverage)
"#,
            raster.width,
            raster.height,
            raster.resolution,
            raster.origin_x,
            raster.origin_y,
            raster.crs
        )
    }

    /// Export as GeoPackage metadata (SQLite-based)
    pub fn to_geopackage_metadata(features: usize) -> String {
        format!(
            r#"GeoPackage Metadata:
Features: {}
Format: OGC GeoPackage
Tables: gpkg_contents, gpkg_geometry_columns
Layers: failure_events, coverage_raster, hotspots
CRS: EPSG:4326
"#,
            features
        )
    }

    /// Export as KML format (Google Earth)
    ///
    /// Placemarks have no point, because a mission records no longitude or
    /// latitude. The local position is in the description when it is known.
    pub fn to_kml(failures: &[Failure], events: &[MissionEvent]) -> String {
        let mut kml = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
  <Document>
    <name>Mission Analysis</name>
    <description>Robot Mission Failure Analysis</description>
"#
        .to_string();

        for (idx, failure) in failures.iter().enumerate() {
            let position = match local_position(events, failure.timestamp) {
                Some(p) => format!(
                    " Local position: x={:.2} m, y={:.2} m (frame: {}).",
                    p.x, p.y, p.frame
                ),
                None => " Position not known.".to_string(),
            };
            kml.push_str(&format!(
                r#"
    <Placemark>
      <name>Failure {}: {}</name>
      <description>{}</description>
    </Placemark>
"#,
                idx + 1,
                escape_xml(&failure.failure_type),
                escape_xml(&format!("{}.{}", failure.description, position))
            ));
        }

        kml.push_str(
            r#"
  </Document>
</kml>"#,
        );

        kml
    }

    /// Export as Shapefile metadata
    pub fn to_shapefile_metadata() -> String {
        r#"Shapefile Metadata:
Geometry Type: Point
Attributes:
  - failure_id: Integer
  - failure_type: String
  - timestamp: Real
  - confidence: Real
  - severity: String
Projection: WGS84 (EPSG:4326)
"#
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn test_failures_to_geojson() {
        let failure = Failure::new(
            "near_collision".to_string(),
            Utc::now(),
            0.95,
            "high".to_string(),
            "Test failure".to_string(),
        );

        let geojson = GeospatialExporter::failures_to_geojson(&[failure], &[]);
        assert_eq!(geojson.r#type, "FeatureCollection");
        assert_eq!(geojson.features.len(), 1);
    }

    #[test]
    fn test_coverage_raster_creation() {
        let raster = GeospatialExporter::create_coverage_raster(100, 100, 0.1, 0.0, 0.0);
        assert_eq!(raster.width, 100);
        assert_eq!(raster.height, 100);
        assert_eq!(raster.resolution, 0.1);
        assert_eq!(raster.data.len(), 100);
    }

    #[test]
    fn test_kml_export() {
        let failure = Failure::new(
            "near_collision".to_string(),
            Utc::now(),
            0.95,
            "high".to_string(),
            "Test failure".to_string(),
        );

        let kml = GeospatialExporter::to_kml(&[failure], &[]);
        assert!(kml.contains("<?xml version"));
        assert!(kml.contains("<kml"));
        assert!(kml.contains("Placemark"));
    }

    fn pose(robot: &str, time: DateTime<Utc>, x: f64) -> MissionEvent {
        MissionEvent::RobotPose {
            robot_id: robot.to_string(),
            timestamp: time,
            pose: crate::core::event::Pose {
                x,
                y: 2.0,
                z: 0.0,
                qx: 0.0,
                qy: 0.0,
                qz: 0.0,
                qw: 1.0,
            },
            confidence: None,
        }
    }

    #[test]
    fn failures_carry_the_nearest_recorded_position() {
        let now = Utc::now();
        let ms = chrono::Duration::milliseconds;
        let failure = [Failure::new(
            "near_collision".to_string(),
            now,
            0.9,
            "high".to_string(),
            "a < b".to_string(),
        )];
        let events = [
            pose("r1", now - ms(500), 1.0),
            pose("r1", now + ms(100), 7.5),
        ];

        let feature = &GeospatialExporter::failures_to_geojson(&failure, &events).features[0];
        assert!(feature.geometry.is_none());
        assert_eq!(feature.properties["local_x_m"], "7.5");
        let kml = GeospatialExporter::to_kml(&failure, &events);
        assert!(kml.contains("x=7.50") && kml.contains("a &lt; b"));
        assert!(!kml.contains("<coordinates>"));

        for unusable in [
            vec![pose("r1", now + ms(5000), 1.0)],
            vec![pose("r1", now, 1.0), pose("r2", now, 9.0)],
        ] {
            let feature = &GeospatialExporter::failures_to_geojson(&failure, &unusable).features[0];
            assert!(!feature.properties.contains_key("local_x_m"));
        }
    }
}

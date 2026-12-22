use std::collections::{BTreeSet, HashMap};

use geo_clustering::{ClusterIndex, ClusterOptions, ClusterPoint, VisibleCell};
use geo_core::{Coordinate, Result};
use rstar::{PointDistance, RTree, RTreeObject, AABB};
use serde::{Deserialize, Serialize};

use crate::metrics::{accumulate_metrics, geo_weight, maximum_weight, sum_metrics};
use crate::viewport::validate_viewport_query;
use crate::{invalid_argument, GeoVizBounds, GeoVizMetricRecord, GeoVizViewportQuery};

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Input point for map visualization indexes.
pub struct GeoVizPoint {
    /// Caller-owned optional identifier.
    pub id: Option<String>,
    /// Optional human-readable label.
    pub label: Option<String>,
    /// Longitude in degrees.
    pub longitude: f64,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Finite numeric metrics.
    #[serde(default)]
    pub metrics: GeoVizMetricRecord,
    /// Caller-owned JSON properties.
    #[serde(default)]
    pub properties: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Indexed, normalized map point.
pub struct GeoVizIndexedPoint {
    /// Stable point id.
    pub id: String,
    /// Source index from the input array.
    pub source_index: usize,
    /// Label, defaulting to an empty string.
    pub label: String,
    /// Longitude in degrees.
    pub longitude: f64,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Finite numeric metrics.
    pub metrics: GeoVizMetricRecord,
    /// Caller-owned JSON properties.
    pub properties: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Point aggregation configuration.
pub struct GeoVizAggregationOptions {
    /// Compatibility field. Fixed-grid clustering ignores the radius.
    pub radius: Option<f64>,
    /// Compatibility field. Fixed-grid clustering ignores the extent.
    pub extent: Option<f64>,
    /// Minimum clustering zoom.
    pub min_zoom: Option<u8>,
    /// Maximum clustering zoom.
    pub max_zoom: Option<u8>,
}

impl Default for GeoVizAggregationOptions {
    fn default() -> Self {
        Self {
            radius: Some(72.0),
            extent: Some(512.0),
            min_zoom: Some(0),
            max_zoom: Some(16),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
/// Aggregated viewport feature.
pub enum GeoVizAggregationFeature {
    /// Individual visible point.
    Point {
        /// `[longitude, latitude]`.
        coordinates: [f64; 2],
        /// Aggregated metrics.
        metrics: GeoVizMetricRecord,
        /// Original point.
        point: GeoVizIndexedPoint,
    },
    /// Visible cluster.
    Cluster {
        /// Stable cluster id for this query.
        cluster_id: String,
        /// `[longitude, latitude]`.
        coordinates: [f64; 2],
        /// Zoom where this cluster expands.
        expansion_zoom: usize,
        /// Aggregated metrics.
        metrics: GeoVizMetricRecord,
        /// Number of source points represented.
        point_count: usize,
        /// Compact count label.
        point_count_abbreviated: String,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Summary for visible aggregated features.
pub struct GeoVizAggregationSummary {
    /// Queried bounds.
    pub bounds: GeoVizBounds,
    /// Queried zoom.
    pub zoom: f64,
    /// Aggregated visible metrics.
    pub metrics: GeoVizMetricRecord,
    /// Source point count represented by visible features.
    pub visible_point_count: usize,
    /// Visible cluster count.
    pub visible_cluster_count: usize,
    /// Visible unclustered point count.
    pub visible_unclustered_count: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Aggregation result for one viewport.
pub struct GeoVizAggregation {
    /// Visible features.
    pub features: Vec<GeoVizAggregationFeature>,
    /// Visible summary.
    pub summary: GeoVizAggregationSummary,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Query for the nearest indexed point.
pub struct GeoVizNearestPointQuery {
    /// Longitude in degrees.
    pub longitude: f64,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Optional maximum distance in coordinate degrees.
    #[serde(default)]
    pub max_distance: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Point heat feature options.
pub struct GeoVizHeatOptions {
    /// Optional radius hint for renderers.
    #[serde(default)]
    pub radius_meters: Option<f64>,
    /// Metric key used as heat weight. Defaults to `weight`, then `1`.
    #[serde(default)]
    pub weight_metric: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Weighted point feature for geographic heat layers.
pub struct GeoVizHeatFeature {
    /// `[longitude, latitude]`.
    pub coordinates: [f64; 2],
    /// Stable point id.
    pub id: String,
    /// Point label.
    pub label: String,
    /// Point metrics.
    pub metrics: GeoVizMetricRecord,
    /// Source point.
    pub point: GeoVizIndexedPoint,
    /// Number of represented points.
    pub point_count: usize,
    /// Unnormalized feature weight.
    pub raw_weight: f64,
    /// Weight normalized to `[0, 1]`.
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Summary for geographic heat features.
pub struct GeoVizHeatSummary {
    /// Queried bounds.
    pub bounds: GeoVizBounds,
    /// Queried zoom.
    pub zoom: f64,
    /// Aggregated visible metrics.
    pub metrics: GeoVizMetricRecord,
    /// Maximum raw feature weight.
    pub max_weight: f64,
    /// Visible weighted point count.
    pub visible_point_count: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
/// Heat features for one viewport.
pub struct GeoVizHeatAggregation {
    /// Visible heat features.
    pub features: Vec<GeoVizHeatFeature>,
    /// Visible summary.
    pub summary: GeoVizHeatSummary,
}

/// Geographic point aggregation index.
#[derive(Debug, Clone)]
pub struct GeoPointIndex {
    points: Vec<GeoVizIndexedPoint>,
    point_lookup: HashMap<String, usize>,
    metric_keys: Vec<String>,
    spatial_index: RTree<SpatialPoint>,
    clusters: ClusterIndex<usize>,
}

impl GeoPointIndex {
    /// Builds a new point index.
    pub fn new(
        points: impl IntoIterator<Item = GeoVizPoint>,
        options: GeoVizAggregationOptions,
    ) -> Result<Self> {
        let normalized = points
            .into_iter()
            .enumerate()
            .map(|(index, point)| normalize_point(point, index))
            .collect::<Result<Vec<_>>>()?;
        let metric_keys = collect_metric_keys(&normalized);
        let point_lookup = normalized
            .iter()
            .enumerate()
            .map(|(point_index, point)| (point.id.clone(), point_index))
            .collect::<HashMap<_, _>>();
        let spatial_index = RTree::bulk_load(
            normalized
                .iter()
                .enumerate()
                .map(|(point_index, point)| SpatialPoint {
                    point: [point.longitude, point.latitude],
                    point_index,
                })
                .collect(),
        );
        let clusters = ClusterIndex::new(
            normalized.iter().map(|point| ClusterPoint {
                id: point.id.clone(),
                longitude: point.longitude,
                latitude: point.latitude,
                properties: point.source_index,
            }),
            ClusterOptions {
                min_zoom: options.min_zoom.unwrap_or(0),
                max_zoom: options.max_zoom.unwrap_or(16),
                base_cell_count: 1,
            },
        )?;

        Ok(Self {
            points: normalized,
            point_lookup,
            metric_keys,
            spatial_index,
            clusters,
        })
    }

    /// Returns bounds for all indexed points.
    pub fn get_bounds(&self) -> Option<GeoVizBounds> {
        bounds_for_points(&self.points)
    }

    /// Returns one point by id.
    pub fn get_point_by_id(&self, point_id: &str) -> Option<GeoVizIndexedPoint> {
        self.indexed_point(point_id).cloned()
    }

    fn indexed_point(&self, point_id: &str) -> Option<&GeoVizIndexedPoint> {
        self.point_lookup
            .get(point_id)
            .map(|&point_index| &self.points[point_index])
    }

    /// Returns visible features for a viewport.
    pub fn get_viewport_aggregation(
        &self,
        query: GeoVizViewportQuery,
    ) -> Result<GeoVizAggregation> {
        validate_viewport_query(query)?;
        let zoom = query.zoom.round().clamp(0.0, u8::MAX as f64) as u8;
        let raw_features = self.clusters.visible_cells(query.bounds, zoom)?;
        let features = raw_features
            .into_iter()
            .map(|feature| self.to_aggregation_feature(feature))
            .collect::<Result<Vec<_>>>()?;

        Ok(GeoVizAggregation {
            summary: summarize_features(query, &features, &self.metric_keys)?,
            features,
        })
    }

    /// Returns weighted heat features for a viewport.
    pub fn get_heat_features(
        &self,
        query: GeoVizViewportQuery,
        options: GeoVizHeatOptions,
    ) -> Result<GeoVizHeatAggregation> {
        validate_viewport_query(query)?;
        let weighted = self
            .points_in_bounds(query.bounds)
            .into_iter()
            .filter_map(|point| {
                let raw_weight = geo_weight(&point.metrics, options.weight_metric.as_deref());
                (raw_weight > 0.0).then_some((point.clone(), raw_weight))
            })
            .collect::<Vec<_>>();
        let max_weight = maximum_weight(&weighted);
        let features = weighted
            .into_iter()
            .map(|(point, raw_weight)| GeoVizHeatFeature {
                coordinates: [point.longitude, point.latitude],
                id: point.id.clone(),
                label: point.label.clone(),
                metrics: point.metrics.clone(),
                point,
                point_count: 1,
                raw_weight,
                value: raw_weight / max_weight,
            })
            .collect::<Vec<_>>();

        let metrics = sum_metrics(
            features.iter().map(|feature| &feature.metrics),
            &self.metric_keys,
        )?;

        Ok(GeoVizHeatAggregation {
            summary: GeoVizHeatSummary {
                bounds: query.bounds,
                zoom: query.zoom,
                metrics,
                max_weight,
                visible_point_count: features.len(),
            },
            features,
        })
    }

    fn points_in_bounds(&self, bounds: GeoVizBounds) -> Vec<&GeoVizIndexedPoint> {
        let mut points = Vec::new();
        let mut collect_envelope = |west: f64, east: f64| {
            let envelope = AABB::from_corners([west, bounds[1]], [east, bounds[3]]);
            points.extend(
                self.spatial_index
                    .locate_in_envelope(envelope)
                    .map(|spatial| &self.points[spatial.point_index]),
            );
        };

        if bounds[0] <= bounds[2] {
            collect_envelope(bounds[0], bounds[2]);
        } else {
            collect_envelope(bounds[0], 180.0);
            collect_envelope(-180.0, bounds[2]);
        }

        points.sort_unstable_by_key(|point| point.source_index);
        points
    }

    /// Returns the nearest point to a coordinate.
    pub fn nearest_point(
        &self,
        query: GeoVizNearestPointQuery,
    ) -> Result<Option<GeoVizIndexedPoint>> {
        Coordinate::new(query.longitude, query.latitude)?.validate_geographic()?;
        if let Some(max_distance) = query.max_distance {
            if !max_distance.is_finite() || max_distance < 0.0 {
                return Err(invalid_argument(
                    "maxDistance must be finite and non-negative",
                ));
            }
        }
        // Longitudes are cyclic: also look from the same place seen across the antimeridian.
        let wrapped = query.longitude - 360.0_f64.copysign(query.longitude);
        let nearest = [query.longitude, wrapped]
            .into_iter()
            .filter_map(|longitude| {
                let from = [longitude, query.latitude];
                let point = self.spatial_index.nearest_neighbor(from)?;
                Some((point, point.distance_2(&from)))
            })
            .min_by(|(_, left), (_, right)| left.total_cmp(right));
        let Some((nearest, distance_2)) = nearest else {
            return Ok(None);
        };
        if let Some(max_distance) = query.max_distance {
            if distance_2 > max_distance * max_distance {
                return Ok(None);
            }
        }

        Ok(Some(self.points[nearest.point_index].clone()))
    }

    /// Returns the zoom where a cluster expands.
    pub fn get_cluster_expansion_zoom(&self, cluster_id: &str) -> usize {
        self.clusters.get_cluster_expansion_zoom(cluster_id)
    }

    /// Pages the entire grid cell, including members outside the last viewport.
    pub fn get_cluster_leaves(
        &self,
        cluster_id: &str,
        limit: usize,
        offset: usize,
    ) -> Vec<GeoVizIndexedPoint> {
        self.clusters
            .get_leaves(cluster_id, limit, offset)
            .into_iter()
            .map(|point| self.points[point.properties].clone())
            .collect()
    }

    fn to_aggregation_feature(
        &self,
        item: VisibleCell<'_, usize>,
    ) -> Result<GeoVizAggregationFeature> {
        match item {
            VisibleCell::Cluster { cluster, leaves } => {
                let cluster_id = cluster.id;
                let point_count = cluster.point_count;
                let point_count_abbreviated = abbreviate_count(point_count);
                let metrics = sum_metrics(
                    leaves
                        .iter()
                        .map(|leaf| &self.points[leaf.properties].metrics),
                    &self.metric_keys,
                )?;

                Ok(GeoVizAggregationFeature::Cluster {
                    expansion_zoom: self.get_cluster_expansion_zoom(&cluster_id),
                    cluster_id,
                    coordinates: [cluster.longitude, cluster.latitude],
                    metrics,
                    point_count,
                    point_count_abbreviated,
                })
            }
            VisibleCell::Point(cluster_point) => {
                let point = self.points[cluster_point.properties].clone();
                Ok(GeoVizAggregationFeature::Point {
                    coordinates: [point.longitude, point.latitude],
                    metrics: point.metrics.clone(),
                    point,
                })
            }
        }
    }
}

#[derive(Debug, Clone)]
struct SpatialPoint {
    point: [f64; 2],
    point_index: usize,
}

impl RTreeObject for SpatialPoint {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_point(self.point)
    }
}

impl PointDistance for SpatialPoint {
    fn distance_2(&self, point: &[f64; 2]) -> f64 {
        let dx = self.point[0] - point[0];
        let dy = self.point[1] - point[1];
        dx * dx + dy * dy
    }
}

fn normalize_point(point: GeoVizPoint, source_index: usize) -> Result<GeoVizIndexedPoint> {
    Coordinate::new(point.longitude, point.latitude)?.validate_geographic()?;
    Ok(GeoVizIndexedPoint {
        id: point.id.unwrap_or_else(|| source_index.to_string()),
        source_index,
        label: point.label.unwrap_or_default(),
        longitude: point.longitude,
        latitude: point.latitude,
        metrics: point
            .metrics
            .into_iter()
            .filter(|(_, value)| value.is_finite())
            .collect(),
        properties: point.properties,
    })
}

fn collect_metric_keys(points: &[GeoVizIndexedPoint]) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for point in points {
        for key in point.metrics.keys() {
            keys.insert(key.clone());
        }
    }
    keys.into_iter().collect()
}

fn bounds_for_points(points: &[GeoVizIndexedPoint]) -> Option<GeoVizBounds> {
    let first = points.first()?;
    let mut west = first.longitude;
    let mut south = first.latitude;
    let mut east = first.longitude;
    let mut north = first.latitude;

    for point in points.iter().skip(1) {
        west = west.min(point.longitude);
        south = south.min(point.latitude);
        east = east.max(point.longitude);
        north = north.max(point.latitude);
    }

    Some([west, south, east, north])
}

fn summarize_features(
    query: GeoVizViewportQuery,
    features: &[GeoVizAggregationFeature],
    metric_keys: &[String],
) -> Result<GeoVizAggregationSummary> {
    let mut metrics = metric_keys
        .iter()
        .map(|key| (key.clone(), 0.0))
        .collect::<GeoVizMetricRecord>();
    let mut visible_point_count = 0;
    let mut visible_cluster_count = 0;
    let mut visible_unclustered_count = 0;

    for feature in features {
        let (point_count, feature_metrics) = match feature {
            GeoVizAggregationFeature::Point { metrics, .. } => {
                visible_unclustered_count += 1;
                (1, metrics)
            }
            GeoVizAggregationFeature::Cluster {
                metrics,
                point_count,
                ..
            } => {
                visible_cluster_count += 1;
                (*point_count, metrics)
            }
        };
        visible_point_count += point_count;
        accumulate_metrics(&mut metrics, feature_metrics, metric_keys)?;
    }

    Ok(GeoVizAggregationSummary {
        bounds: query.bounds,
        zoom: query.zoom,
        metrics,
        visible_point_count,
        visible_cluster_count,
        visible_unclustered_count,
    })
}

fn abbreviate_count(count: usize) -> String {
    if count >= 10_000 {
        format!("{}k", count / 1_000)
    } else if count >= 1_000 {
        format!("{:.1}k", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo_clustering::ClusterItem;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn point(id: &str, longitude: f64, latitude: f64, value: f64) -> GeoVizPoint {
        GeoVizPoint {
            id: Some(id.to_string()),
            label: Some(id.to_string()),
            longitude,
            latitude,
            metrics: BTreeMap::from([("value".to_string(), value)]),
            properties: json!({"id": id}),
        }
    }

    #[test]
    fn normalize_point_rejects_invalid_coordinates_and_preserves_finite_metrics() {
        let normalized = normalize_point(
            GeoVizPoint {
                id: Some("a".to_string()),
                label: Some("Alpha".to_string()),
                longitude: 13.0,
                latitude: 52.0,
                metrics: BTreeMap::from([
                    ("value".to_string(), 2.0),
                    ("bad".to_string(), f64::NAN),
                ]),
                properties: json!({"source": "test"}),
            },
            7,
        )
        .expect("normalized point");

        assert_eq!(normalized.id, "a");
        assert_eq!(normalized.source_index, 7);
        assert_eq!(
            normalized.metrics,
            BTreeMap::from([("value".to_string(), 2.0)])
        );
        assert_eq!(normalized.properties["source"], "test");
        assert!(normalize_point(point("bad", 181.0, 52.0, 1.0), 0).is_err());
    }

    #[test]
    fn viewport_keeps_singletons_and_clusters_with_the_same_id_distinct() {
        let points = [
            point("hidden", 160., 1., 100.),
            point("a", 171., 1., 1.),
            point("z1:1:0", -175., 1., 4.),
            point("b", 179., 1., 2.),
        ];
        let query = GeoVizViewportQuery {
            bounds: [170., 0., -170., 2.],
            zoom: 1.,
        };
        let aggregate = |options| {
            GeoPointIndex::new(points.clone(), options)
                .unwrap()
                .get_viewport_aggregation(query)
                .unwrap()
        };
        let result = aggregate(Default::default());
        assert_eq!(result.summary.visible_point_count, 3);
        assert_eq!(result.summary.visible_cluster_count, 1);
        assert_eq!(result.summary.visible_unclustered_count, 1);
        assert_eq!(result.summary.metrics["value"], 7.);
        let [GeoVizAggregationFeature::Point { point, .. }, GeoVizAggregationFeature::Cluster { cluster_id, .. }] =
            result.features.as_slice()
        else {
            panic!("expected singleton then cluster in cell order");
        };
        assert_eq!(&point.id, cluster_id);
        assert_eq!(
            result,
            aggregate(GeoVizAggregationOptions {
                radius: Some(0.),
                extent: Some(1.),
                ..Default::default()
            })
        );
    }

    #[test]
    fn reports_bounds_and_lookup() {
        let index = GeoPointIndex::new(
            [point("a", 13.0, 52.0, 2.0), point("b", 14.0, 53.0, 3.0)],
            GeoVizAggregationOptions::default(),
        )
        .expect("index");

        assert_eq!(index.get_bounds(), Some([13.0, 52.0, 14.0, 53.0]));
        assert_eq!(index.get_point_by_id("a").unwrap().metrics["value"], 2.0);
    }

    #[test]
    fn rejects_invalid_coordinates() {
        let error = GeoPointIndex::new(
            [point("bad", 181.0, 52.0, 1.0)],
            GeoVizAggregationOptions::default(),
        )
        .expect_err("invalid longitude");
        assert!(error.to_string().contains("longitude"));
    }

    #[test]
    fn viewport_metrics_include_only_visible_leaves_on_inclusive_edges() {
        for (bounds, west, east, hidden) in [
            ([10., 50., 12., 52.], 10., 12., 9.),
            ([170., 50., -170., 52.], 170., 179., 169.),
        ] {
            let index = GeoPointIndex::new(
                [
                    point("hidden", hidden, 51., 100.),
                    point("sw", west, 50., 1.),
                    point("ne", east, 52., 2.),
                    point("north", west, 52.01, 200.),
                ],
                Default::default(),
            )
            .unwrap();
            let result = index
                .get_viewport_aggregation(GeoVizViewportQuery { bounds, zoom: 1. })
                .unwrap();
            let [GeoVizAggregationFeature::Cluster {
                metrics,
                point_count,
                cluster_id,
                ..
            }] = result.features.as_slice()
            else {
                panic!("expected one visible cluster");
            };
            assert_eq!(*point_count, 2);
            assert_eq!(metrics["value"], 3.);
            assert_eq!(result.summary.metrics, *metrics);
            assert_eq!(result.summary.visible_point_count, 2);
            assert_eq!(result.summary.visible_cluster_count, 1);
            // The public paging query still addresses the entire cell.
            assert_eq!(index.get_cluster_leaves(cluster_id, 10, 0).len(), 4);
        }
    }

    #[test]
    fn aggregates_cluster_metrics_and_leaves() {
        let index = GeoPointIndex::new(
            [
                point("a", 13.0, 52.0, 2.0),
                point("b", 13.0001, 52.0001, 3.0),
                point("c", 13.0002, 52.0002, 5.0),
            ],
            GeoVizAggregationOptions {
                radius: Some(80.0),
                ..GeoVizAggregationOptions::default()
            },
        )
        .expect("index");
        let aggregation = index
            .get_viewport_aggregation(GeoVizViewportQuery {
                bounds: [12.9, 51.9, 13.1, 52.1],
                zoom: 1.0,
            })
            .expect("aggregation");
        let cluster = aggregation
            .features
            .iter()
            .find_map(|feature| match feature {
                GeoVizAggregationFeature::Cluster {
                    cluster_id,
                    metrics,
                    point_count,
                    ..
                } => Some((cluster_id.clone(), metrics.clone(), *point_count)),
                _ => None,
            })
            .expect("cluster");

        assert_eq!(cluster.1["value"], 10.0);
        assert_eq!(cluster.2, 3);
        assert_eq!(index.get_cluster_leaves(&cluster.0, 2, 1).len(), 2);
        assert!(index.get_cluster_expansion_zoom(&cluster.0) >= 1);
    }

    #[test]
    fn supports_antimeridian_bounds() {
        let index = GeoPointIndex::new(
            [
                point("west", -179.8, 10.0, 2.0),
                point("east", 179.8, 10.0, 3.0),
            ],
            GeoVizAggregationOptions::default(),
        )
        .expect("index");
        let aggregation = index
            .get_viewport_aggregation(GeoVizViewportQuery {
                bounds: [179.0, 0.0, -179.0, 20.0],
                zoom: 8.0,
            })
            .expect("aggregation");

        assert_eq!(aggregation.summary.visible_point_count, 2);
    }

    #[test]
    fn returns_heat_features_and_nearest_points() {
        let index = GeoPointIndex::new(
            [point("a", 13.0, 52.0, 2.0), point("b", 14.0, 53.0, 4.0)],
            GeoVizAggregationOptions::default(),
        )
        .expect("index");
        let heat = index
            .get_heat_features(
                GeoVizViewportQuery {
                    bounds: [12.0, 51.0, 14.5, 53.5],
                    zoom: 7.0,
                },
                GeoVizHeatOptions {
                    radius_meters: Some(1000.0),
                    weight_metric: Some("value".to_string()),
                },
            )
            .expect("heat");

        assert_eq!(heat.features.len(), 2);
        assert_eq!(heat.summary.max_weight, 4.0);
        assert_eq!(
            index
                .nearest_point(GeoVizNearestPointQuery {
                    longitude: 13.1,
                    latitude: 52.1,
                    max_distance: Some(1.0),
                })
                .expect("nearest")
                .map(|point| point.id),
            Some("a".to_string())
        );
    }

    #[test]
    fn nearest_point_looks_across_the_antimeridian() {
        let index = GeoPointIndex::new(
            [
                point("west", -179.5, 0.0, 1.0),
                point("east", 178.0, 0.0, 1.0),
            ],
            Default::default(),
        )
        .unwrap();
        let nearest = |longitude, max_distance| {
            index
                .nearest_point(GeoVizNearestPointQuery {
                    longitude,
                    latitude: 0.0,
                    max_distance,
                })
                .unwrap()
                .map(|point| point.id)
        };

        assert_eq!(nearest(179.9, Some(1.0)).as_deref(), Some("west"));
        assert_eq!(nearest(-179.9, None).as_deref(), Some("west"));
        assert_eq!(nearest(178.5, None).as_deref(), Some("east"));
        assert_eq!(nearest(179.9, Some(0.5)), None);
    }

    #[test]
    fn clustering_output_can_feed_geo_viz_aggregation() {
        let cluster_index = ClusterIndex::new(
            [
                ClusterPoint {
                    id: "a".to_string(),
                    longitude: 13.0,
                    latitude: 52.0,
                    properties: BTreeMap::from([("value".to_string(), 2.0)]),
                },
                ClusterPoint {
                    id: "b".to_string(),
                    longitude: 13.0001,
                    latitude: 52.0001,
                    properties: BTreeMap::from([("value".to_string(), 3.0)]),
                },
            ],
            ClusterOptions::default(),
        )
        .expect("cluster index");
        let points = cluster_index
            .get_clusters([12.0, 51.0, 14.0, 53.0], 16)
            .unwrap()
            .into_iter()
            .filter_map(|item| match item {
                ClusterItem::Point(point) => Some(GeoVizPoint {
                    id: Some(point.id),
                    label: None,
                    longitude: point.longitude,
                    latitude: point.latitude,
                    metrics: point.properties,
                    properties: json!({}),
                }),
                ClusterItem::Cluster(_) => None,
            });
        let viz =
            GeoPointIndex::new(points, GeoVizAggregationOptions::default()).expect("viz index");
        let aggregation = viz
            .get_viewport_aggregation(GeoVizViewportQuery {
                bounds: [12.0, 51.0, 14.0, 53.0],
                zoom: 16.0,
            })
            .expect("aggregation");

        assert_eq!(aggregation.summary.visible_point_count, 2);
        assert_eq!(aggregation.summary.metrics["value"], 5.0);
    }
}

#![doc = include_str!("../README.md")]

mod bbox_intersection;
mod coordinate;
mod error;
mod feature;
mod geometry;
mod ring;
mod simplify;
pub mod surface;
mod transform;

pub use bbox_intersection::geometry_intersects_bbox;
pub use coordinate::{BBox, Coordinate, Position};
pub use error::{GeoError, Result};
pub use feature::{GeoFeature, GeoFeatureCollection, Properties};
pub use geometry::{line_string, point, polygon_or_multipolygon, Geometry};
pub use ring::{
    assemble_multipolygon, is_valid_closed_ring, normalize_ring_orientation, point_in_ring,
    ring_area, stitch_rings,
};
pub use simplify::{simplify_geometry, simplify_line, simplify_ring};
pub use transform::{map_feature_coordinates, map_geometry_coordinates, translate_geometry};

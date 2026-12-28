#![doc = include_str!("../README.md")]

mod compiled_filter;
pub mod elements;
pub mod filter;
#[cfg(feature = "geo-types")]
pub mod geo_types;
pub mod index;
pub mod model;
pub mod spec;
pub mod surface;

use geo_core::GeoError;

pub use elements::{
    read_osm_elements, OsmElements, OsmMember, OsmNode, OsmRelation, OsmWay, ReadOsmOptions,
};
pub use filter::{
    collect_osm_pbf, collect_osm_pbf_bytes, CollectOsmBytesOptions, CollectOsmOptions,
    CollectOsmReport, OsmFeatureCollection,
};
pub use index::{
    AutoNodeIndex, IndexBackend, IndexMode, IndexOptions, MemoryNodeIndex, NodeIndex,
    StoredCoordinate,
};
pub use model::{OsmElementKind, OsmFeature, OsmTags};
pub use spec::{
    OsmElementType, OsmFilterRules, OsmFilterSpec, OsmGeometryMode, OsmIncludeRules,
    OsmTagCondition,
};

fn invalid_argument(message: impl Into<String>) -> GeoError {
    GeoError::invalid_argument(message)
}

fn source_error(message: impl Into<String>) -> GeoError {
    GeoError::source(message)
}

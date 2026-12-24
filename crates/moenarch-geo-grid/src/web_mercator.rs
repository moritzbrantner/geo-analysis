//! Conversion between degrees and Web-Mercator XYZ tile coordinates.

pub(crate) const WEB_MERCATOR_MAX_LATITUDE: f64 = 85.051_128_779_806_6;

/// Distance, in tile units, within which a coordinate counts as lying on a
/// square-grid tile edge. Absorbs Mercator forward/inverse round-off, which
/// grows with zoom (about 1e-8 tiles at zoom 24). Erring wide only adds a
/// neighbouring candidate; the exact intersection test still decides.
const SQUARE_EDGE_TOLERANCE: f64 = 1e-6;

pub(crate) fn square_dimension(zoom: u8) -> u32 {
    1_u32 << zoom
}

pub(crate) fn longitude_tile_coordinate(longitude: f64, zoom: u8) -> f64 {
    ((longitude + 180.0) / 360.0) * f64::from(square_dimension(zoom))
}

pub(crate) fn latitude_tile_coordinate(latitude: f64, zoom: u8) -> f64 {
    let latitude = latitude.clamp(-WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_MAX_LATITUDE);
    let radians = latitude.to_radians();
    let normalized = (1.0 - radians.tan().asinh() / std::f64::consts::PI) / 2.0;
    normalized * f64::from(square_dimension(zoom))
}

fn tile_index(coordinate: f64, zoom: u8) -> u32 {
    let dimension = f64::from(square_dimension(zoom));
    coordinate.floor().clamp(0.0, dimension - 1.0) as u32
}

/// Nearest tile edge when `coordinate` lies on one within tolerance.
fn tile_edge(coordinate: f64) -> Option<f64> {
    let edge = coordinate.round();
    ((coordinate - edge).abs() <= SQUARE_EDGE_TOLERANCE).then_some(edge)
}

/// Lowest tile index whose closed extent touches `coordinate`.
pub(crate) fn closed_min_tile(coordinate: f64, zoom: u8) -> u32 {
    match tile_edge(coordinate) {
        Some(edge) => tile_index(edge - 1.0, zoom),
        None => tile_index(coordinate, zoom),
    }
}

/// Highest tile index whose closed extent touches `coordinate`.
pub(crate) fn closed_max_tile(coordinate: f64, zoom: u8) -> u32 {
    tile_index(tile_edge(coordinate).unwrap_or(coordinate), zoom)
}

pub(crate) fn longitude_to_tile_x(longitude: f64, zoom: u8) -> u32 {
    tile_index(longitude_tile_coordinate(longitude, zoom), zoom)
}

pub(crate) fn latitude_to_tile_y(latitude: f64, zoom: u8) -> u32 {
    tile_index(latitude_tile_coordinate(latitude, zoom), zoom)
}

pub(crate) fn tile_x_to_longitude(x: u32, zoom: u8) -> f64 {
    f64::from(x) / f64::from(square_dimension(zoom)) * 360.0 - 180.0
}

pub(crate) fn tile_y_to_latitude(y: u32, zoom: u8) -> f64 {
    let n = std::f64::consts::PI * (1.0 - 2.0 * f64::from(y) / f64::from(square_dimension(zoom)));
    n.sinh().atan().to_degrees()
}

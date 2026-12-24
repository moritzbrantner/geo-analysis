//! Web-Mercator square-cell coverage.

use std::collections::{BTreeMap, BTreeSet};

use geo::{Coord, Intersects, Line, Rect};
use geo_core::{Coordinate, Geometry, Position, Result};
use serde::{Deserialize, Serialize};

use crate::web_mercator::{
    closed_max_tile, closed_min_tile, latitude_tile_coordinate, latitude_to_tile_y,
    longitude_tile_coordinate, longitude_to_tile_x, square_dimension, tile_x_to_longitude,
    tile_y_to_latitude, WEB_MERCATOR_MAX_LATITUDE,
};
use crate::{default_max_cells, invalid_argument, validate_max_cells, visit_positions};

const MAX_SQUARE_ZOOM: u8 = 24;

/// Request-wide square coverage work limit, in O(1) steps: segment/cell
/// intersection tests plus row/edge crossing evaluations.
const MAX_SQUARE_SCAN_WORK: u64 = 8_000_000;

/// Hierarchical Web-Mercator square cell.
///
/// Coordinates follow XYZ tile semantics at the parent set's zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquareCell {
    /// X tile coordinate.
    pub x: u32,
    /// Y tile coordinate.
    pub y: u32,
}

impl SquareCell {
    /// Stable `z/x/y` identifier.
    pub fn id(self, zoom: u8) -> String {
        format!("{zoom}/{}/{}", self.x, self.y)
    }
}

/// Web-Mercator square-cell coverage.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquareCellSet {
    /// XYZ zoom level.
    pub zoom: u8,
    /// Source-order-independent canonical cell order.
    pub cells: Vec<SquareCell>,
}

/// Square-grid coverage configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquareCoverageOptions {
    /// Web-Mercator XYZ zoom level in the inclusive range 0..=24.
    pub zoom: u8,
    /// Maximum number of selected cells.
    #[serde(default = "default_max_cells")]
    pub max_cells: usize,
}

/// Converts a `geo-core` geometry into intersecting Web-Mercator square cells.
///
/// Point geometry maps to exactly one cell. Lines and areal geometry use a
/// supercover: every square whose geographic cell rectangle intersects the
/// geometry is selected.
pub fn geometry_to_square_cells(
    geometry: &Geometry,
    options: SquareCoverageOptions,
) -> Result<SquareCellSet> {
    geometry.validate()?;
    validate_square_geometry(geometry)?;
    validate_square_zoom(options.zoom)?;
    validate_max_cells(options.max_cells)?;

    let mut cells = BTreeSet::new();
    let mut scan_budget = MAX_SQUARE_SCAN_WORK;
    collect_square_geometry(geometry, options, &mut scan_budget, &mut cells)?;

    Ok(SquareCellSet {
        zoom: options.zoom,
        cells: cells.into_iter().collect(),
    })
}

/// Reconstructs the exact selected square-cell area as an approximate
/// MultiPolygon.
///
/// Adjacent cells are coalesced into maximal row-aligned rectangles before
/// conversion, avoiding one polygon per cell while preserving the selected
/// square coverage exactly.
pub fn square_cells_to_geometry(cell_set: &SquareCellSet) -> Result<Geometry> {
    validate_square_zoom(cell_set.zoom)?;
    if cell_set.cells.is_empty() {
        return Ok(Geometry::GeometryCollection {
            geometries: Vec::new(),
        });
    }

    let dimension = square_dimension(cell_set.zoom);
    let mut rows = BTreeMap::<u32, Vec<u32>>::new();
    let mut unique = BTreeSet::new();
    for cell in &cell_set.cells {
        if cell.x >= dimension || cell.y >= dimension {
            return Err(invalid_argument(format!(
                "square cell {}/{}/{} is outside zoom {}",
                cell_set.zoom, cell.x, cell.y, cell_set.zoom
            )));
        }
        if unique.insert(*cell) {
            rows.entry(cell.y).or_default().push(cell.x);
        }
    }

    let rectangles = merge_square_runs(rows);
    let coordinates = rectangles
        .into_iter()
        .map(|rectangle| vec![square_rectangle_ring(cell_set.zoom, rectangle)])
        .collect::<Vec<_>>();

    let geometry = Geometry::MultiPolygon { coordinates };
    geometry.validate()?;
    Ok(geometry)
}

fn collect_square_geometry(
    geometry: &Geometry,
    options: SquareCoverageOptions,
    scan_budget: &mut u64,
    output: &mut BTreeSet<SquareCell>,
) -> Result<()> {
    match geometry {
        Geometry::Point { coordinates } => insert_square_cell(
            output,
            square_cell_for_position(*coordinates, options.zoom)?,
            options.max_cells,
        ),
        Geometry::MultiPoint { coordinates } => {
            for position in coordinates {
                insert_square_cell(
                    output,
                    square_cell_for_position(*position, options.zoom)?,
                    options.max_cells,
                )?;
            }
            Ok(())
        }
        Geometry::GeometryCollection { geometries } => {
            for geometry in geometries {
                collect_square_geometry(geometry, options, scan_budget, output)?;
            }
            Ok(())
        }
        Geometry::LineString { coordinates } => scan_square_paths(
            std::slice::from_ref(coordinates),
            false,
            options,
            scan_budget,
            output,
        ),
        Geometry::MultiLineString { coordinates } => {
            scan_square_paths(coordinates, false, options, scan_budget, output)
        }
        Geometry::Polygon { coordinates } => {
            scan_square_polygon(coordinates, options, scan_budget, output)
        }
        // Polygons are scanned one by one so distant parts never share one
        // aggregate row range.
        Geometry::MultiPolygon { coordinates } => {
            for polygon in coordinates {
                scan_square_polygon(polygon, options, scan_budget, output)?;
            }
            Ok(())
        }
    }
}

/// Charges `work` unit steps against the request-wide square scan budget.
fn charge_square_scan(scan_budget: &mut u64, work: u64) -> Result<()> {
    if work > *scan_budget {
        return Err(invalid_argument(format!(
            "square-grid coverage would exceed the request scan limit of {MAX_SQUARE_SCAN_WORK} steps"
        )));
    }
    *scan_budget -= work;
    Ok(())
}

/// Iterates a ring or line's segments; a single position is a degenerate
/// segment and rings are implicitly closed.
fn path_segments(
    path: &[Position],
    close: bool,
) -> impl Iterator<Item = (Position, Position)> + '_ {
    let single = (path.len() == 1).then(|| (path[0], path[0]));
    let closing = match (close, path.first(), path.last()) {
        (true, Some(first), Some(last)) if path.len() > 1 && first != last => Some((*last, *first)),
        _ => None,
    };
    path.windows(2)
        .map(|pair| (pair[0], pair[1]))
        .chain(single)
        .chain(closing)
}

/// Selects every cell whose closed rectangle touches one of the segments.
///
/// Candidates are limited to each segment's own tile range, so the work is
/// proportional to the cells near the boundary rather than to
/// `bbox cells x vertex count`. `scan_budget` is shared across a whole request
/// (including every member of a `GeometryCollection`).
fn scan_square_paths(
    paths: &[Vec<Position>],
    close: bool,
    options: SquareCoverageOptions,
    scan_budget: &mut u64,
    output: &mut BTreeSet<SquareCell>,
) -> Result<()> {
    let zoom = options.zoom;
    for path in paths {
        for (start, end) in path_segments(path, close) {
            // Cells are closed rectangles, so a bound lying on a tile edge
            // touches the cells on both sides of that edge.
            let min_x =
                closed_min_tile(longitude_tile_coordinate(start[0].min(end[0]), zoom), zoom);
            let max_x =
                closed_max_tile(longitude_tile_coordinate(start[0].max(end[0]), zoom), zoom);
            let min_y = closed_min_tile(latitude_tile_coordinate(start[1].max(end[1]), zoom), zoom);
            let max_y = closed_max_tile(latitude_tile_coordinate(start[1].min(end[1]), zoom), zoom);
            let candidates = u64::from(max_x - min_x + 1) * u64::from(max_y - min_y + 1);
            charge_square_scan(scan_budget, candidates)?;

            let segment = Line::new(
                Coord {
                    x: start[0],
                    y: start[1],
                },
                Coord {
                    x: end[0],
                    y: end[1],
                },
            );
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let cell = SquareCell { x, y };
                    let [west, south, east, north] = square_cell_bounds(zoom, cell)?;
                    let rectangle =
                        Rect::new(Coord { x: west, y: south }, Coord { x: east, y: north });
                    if rectangle.intersects(&segment) {
                        insert_square_cell(output, cell, options.max_cells)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Selects a polygon's boundary cells plus the cells strictly inside it.
///
/// A cell not touched by any ring is either fully inside or fully outside the
/// polygon, so its centre decides. Each row is filled from the even-odd
/// crossings of the row's centre latitude with all rings, costing
/// `rows x edges` scan steps.
fn scan_square_polygon(
    rings: &[Vec<Position>],
    options: SquareCoverageOptions,
    scan_budget: &mut u64,
    output: &mut BTreeSet<SquareCell>,
) -> Result<()> {
    scan_square_paths(rings, true, options, scan_budget, output)?;

    let Some(exterior) = rings.first().filter(|ring| !ring.is_empty()) else {
        return Ok(());
    };
    let zoom = options.zoom;
    let (south, north) = exterior.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(south, north), position| (south.min(position[1]), north.max(position[1])),
    );
    let min_y = closed_min_tile(latitude_tile_coordinate(north, zoom), zoom);
    let max_y = closed_max_tile(latitude_tile_coordinate(south, zoom), zoom);
    let edges = rings
        .iter()
        .map(|ring| path_segments(ring, true).count() as u64)
        .sum::<u64>()
        .max(1);
    charge_square_scan(
        scan_budget,
        u64::from(max_y - min_y + 1).saturating_mul(edges),
    )?;

    let last_column = square_dimension(zoom) - 1;
    let mut crossings = Vec::new();
    for y in min_y..=max_y {
        let center = (tile_y_to_latitude(y, zoom) + tile_y_to_latitude(y + 1, zoom)) / 2.0;
        crossings.clear();
        for ring in rings {
            for (start, end) in path_segments(ring, true) {
                if (start[1] > center) != (end[1] > center) {
                    crossings.push(
                        start[0] + (center - start[1]) * (end[0] - start[0]) / (end[1] - start[1]),
                    );
                }
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            // Cells whose centre longitude lies inside this crossing interval.
            let first = (longitude_tile_coordinate(pair[0], zoom) - 0.5)
                .ceil()
                .max(0.0);
            let last = (longitude_tile_coordinate(pair[1], zoom) - 0.5)
                .floor()
                .min(f64::from(last_column));
            if first > last {
                continue;
            }
            for x in first as u32..=last as u32 {
                insert_square_cell(output, SquareCell { x, y }, options.max_cells)?;
            }
        }
    }
    Ok(())
}

fn insert_square_cell(
    cells: &mut BTreeSet<SquareCell>,
    cell: SquareCell,
    max_cells: usize,
) -> Result<()> {
    cells.insert(cell);
    if cells.len() > max_cells {
        return Err(invalid_argument(format!(
            "square coverage exceeds maxCells ({max_cells})"
        )));
    }
    Ok(())
}

fn validate_square_zoom(zoom: u8) -> Result<()> {
    if zoom > MAX_SQUARE_ZOOM {
        return Err(invalid_argument(format!(
            "square zoom must not exceed {MAX_SQUARE_ZOOM}"
        )));
    }
    Ok(())
}

fn square_cell_for_position(position: Position, zoom: u8) -> Result<SquareCell> {
    let coordinate = Coordinate::from_position(position)?;
    validate_square_coordinate(coordinate)?;
    Ok(SquareCell {
        x: longitude_to_tile_x(coordinate.lon, zoom),
        y: latitude_to_tile_y(coordinate.lat, zoom),
    })
}

fn square_cell_bounds(zoom: u8, cell: SquareCell) -> Result<[f64; 4]> {
    validate_square_zoom(zoom)?;
    let dimension = square_dimension(zoom);
    if cell.x >= dimension || cell.y >= dimension {
        return Err(invalid_argument(format!(
            "square cell {}/{}/{} is outside zoom {zoom}",
            zoom, cell.x, cell.y
        )));
    }
    Ok([
        tile_x_to_longitude(cell.x, zoom),
        tile_y_to_latitude(cell.y + 1, zoom),
        tile_x_to_longitude(cell.x + 1, zoom),
        tile_y_to_latitude(cell.y, zoom),
    ])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SquareRectangle {
    start_x: u32,
    end_x: u32,
    start_y: u32,
    end_y: u32,
}

fn merge_square_runs(mut rows: BTreeMap<u32, Vec<u32>>) -> Vec<SquareRectangle> {
    let mut active = BTreeMap::<(u32, u32), SquareRectangle>::new();
    let mut rectangles = Vec::new();
    let mut previous_y = None;

    for (y, xs) in &mut rows {
        xs.sort_unstable();
        xs.dedup();
        if previous_y.is_some_and(|previous| *y != previous + 1) {
            rectangles.extend(active.into_values());
            active = BTreeMap::new();
        }

        let mut next = BTreeMap::new();
        for (start_x, end_x) in contiguous_runs(xs) {
            let key = (start_x, end_x);
            let rectangle = active.remove(&key).map_or(
                SquareRectangle {
                    start_x,
                    end_x,
                    start_y: *y,
                    end_y: *y,
                },
                |mut rectangle| {
                    rectangle.end_y = *y;
                    rectangle
                },
            );
            next.insert(key, rectangle);
        }
        rectangles.extend(active.into_values());
        active = next;
        previous_y = Some(*y);
    }

    rectangles.extend(active.into_values());
    rectangles
}

fn contiguous_runs(xs: &[u32]) -> Vec<(u32, u32)> {
    let Some(&first) = xs.first() else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    let mut start = first;
    let mut end = first;
    for &x in xs.iter().skip(1) {
        if x == end + 1 {
            end = x;
        } else {
            runs.push((start, end));
            start = x;
            end = x;
        }
    }
    runs.push((start, end));
    runs
}

fn square_rectangle_ring(zoom: u8, rectangle: SquareRectangle) -> Vec<Position> {
    let west = tile_x_to_longitude(rectangle.start_x, zoom);
    let east = tile_x_to_longitude(rectangle.end_x + 1, zoom);
    let north = tile_y_to_latitude(rectangle.start_y, zoom);
    let south = tile_y_to_latitude(rectangle.end_y + 1, zoom);
    vec![
        [west, north],
        [east, north],
        [east, south],
        [west, south],
        [west, north],
    ]
}

fn validate_square_geometry(geometry: &Geometry) -> Result<()> {
    visit_positions(geometry, &mut |position| {
        let coordinate = Coordinate::from_position(position)?;
        coordinate.validate_geographic()?;
        validate_square_coordinate(coordinate)
    })
}

fn validate_square_coordinate(coordinate: Coordinate) -> Result<()> {
    if !(-WEB_MERCATOR_MAX_LATITUDE..=WEB_MERCATOR_MAX_LATITUDE).contains(&coordinate.lat) {
        return Err(invalid_argument(format!(
            "square Web-Mercator latitude must stay between -{WEB_MERCATOR_MAX_LATITUDE} and {WEB_MERCATOR_MAX_LATITUDE}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::square_polygon;

    #[test]
    fn square_point_maps_to_exactly_one_xyz_cell() {
        let source = Geometry::Point {
            coordinates: [8.68, 48.89],
        };
        let cells = geometry_to_square_cells(
            &source,
            SquareCoverageOptions {
                zoom: 12,
                max_cells: 100,
            },
        )
        .expect("square point");

        assert_eq!(cells.cells.len(), 1);
        assert_eq!(cells.cells[0].id(12).split('/').count(), 3);
    }

    #[test]
    fn square_polygon_supercover_round_trips_to_selected_area() {
        let cells = geometry_to_square_cells(
            &square_polygon(),
            SquareCoverageOptions {
                zoom: 12,
                max_cells: 10_000,
            },
        )
        .expect("square coverage");

        assert!(!cells.cells.is_empty());
        let reconstructed = square_cells_to_geometry(&cells).expect("square geometry");
        assert!(matches!(
            reconstructed,
            Geometry::MultiPolygon { ref coordinates } if !coordinates.is_empty()
        ));
    }

    #[test]
    fn square_reconstruction_merges_full_two_by_two_block() {
        let geometry = square_cells_to_geometry(&SquareCellSet {
            zoom: 4,
            cells: vec![
                SquareCell { x: 3, y: 5 },
                SquareCell { x: 4, y: 5 },
                SquareCell { x: 3, y: 6 },
                SquareCell { x: 4, y: 6 },
            ],
        })
        .expect("square reconstruction");

        let Geometry::MultiPolygon { coordinates } = geometry else {
            panic!("expected multipolygon");
        };
        assert_eq!(coordinates.len(), 1);
        assert_eq!(coordinates[0][0].len(), 5);
    }

    #[test]
    fn square_supercover_includes_cells_on_both_sides_of_grid_edges() {
        let options = SquareCoverageOptions {
            zoom: 1,
            max_cells: 100,
        };
        let vertical = geometry_to_square_cells(
            &Geometry::LineString {
                coordinates: vec![[0.0, 10.0], [0.0, 20.0]],
            },
            options,
        )
        .expect("vertical line on the prime-meridian tile edge");
        assert_eq!(
            vertical.cells,
            vec![SquareCell { x: 0, y: 0 }, SquareCell { x: 1, y: 0 }]
        );

        let horizontal = geometry_to_square_cells(
            &Geometry::LineString {
                coordinates: vec![[10.0, 0.0], [20.0, 0.0]],
            },
            options,
        )
        .expect("horizontal line on the equator tile edge");
        assert_eq!(
            horizontal.cells,
            vec![SquareCell { x: 1, y: 0 }, SquareCell { x: 1, y: 1 }]
        );
    }

    #[test]
    fn square_scan_budget_is_shared_across_collection_members() {
        let line = Geometry::LineString {
            coordinates: vec![[8.60, 48.75], [8.80, 48.95]],
        };
        let options = SquareCoverageOptions {
            zoom: 12,
            max_cells: 10_000,
        };

        let mut single_budget = u64::MAX;
        let mut cells = BTreeSet::new();
        collect_square_geometry(&line, options, &mut single_budget, &mut cells)
            .expect("single line scan");
        let per_line_cost = u64::MAX - single_budget;
        assert!(per_line_cost > 0);

        let collection = Geometry::GeometryCollection {
            geometries: vec![line.clone(), line.clone(), line],
        };
        let mut budget = per_line_cost * 2;
        let mut cells = BTreeSet::new();
        assert!(collect_square_geometry(&collection, options, &mut budget, &mut cells).is_err());
    }

    #[test]
    fn square_supercover_tolerates_mercator_round_off_on_tile_edges() {
        // Standard zoom-2 row boundary; maps to ~0.9999999999999998 rows.
        let edge_latitude = tile_y_to_latitude(1, 2);
        let cells = geometry_to_square_cells(
            &Geometry::LineString {
                coordinates: vec![[10.0, edge_latitude], [20.0, edge_latitude]],
            },
            SquareCoverageOptions {
                zoom: 2,
                max_cells: 100,
            },
        )
        .expect("horizontal line on a Mercator row edge");
        assert_eq!(
            cells.cells,
            vec![SquareCell { x: 2, y: 0 }, SquareCell { x: 2, y: 1 }]
        );
    }

    #[test]
    fn square_multipart_geometry_scans_components_separately() {
        let tiny = |lon: f64, lat: f64| {
            vec![vec![
                [lon, lat],
                [lon + 0.001, lat],
                [lon + 0.001, lat + 0.001],
                [lon, lat + 0.001],
                [lon, lat],
            ]]
        };
        let cells = geometry_to_square_cells(
            &Geometry::MultiPolygon {
                coordinates: vec![tiny(-179.99, -80.0), tiny(179.98, 80.0)],
            },
            SquareCoverageOptions {
                zoom: 12,
                max_cells: 100,
            },
        )
        .expect("distant multipolygon parts");
        assert!(!cells.cells.is_empty() && cells.cells.len() <= 8);
    }

    /// Reference supercover: tests every cell of the bounding tile range.
    fn brute_force_square_cells(geometry: &Geometry, zoom: u8) -> Vec<SquareCell> {
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        visit_positions(geometry, &mut |position| {
            bounds = [
                bounds[0].min(position[0]),
                bounds[1].min(position[1]),
                bounds[2].max(position[0]),
                bounds[3].max(position[1]),
            ];
            Ok(())
        })
        .unwrap();
        let min_x = closed_min_tile(longitude_tile_coordinate(bounds[0], zoom), zoom);
        let max_x = closed_max_tile(longitude_tile_coordinate(bounds[2], zoom), zoom);
        let min_y = closed_min_tile(latitude_tile_coordinate(bounds[3], zoom), zoom);
        let max_y = closed_max_tile(latitude_tile_coordinate(bounds[1], zoom), zoom);
        let mut cells = Vec::new();
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let cell = SquareCell { x, y };
                let bbox = geo_core::BBox::new(square_cell_bounds(zoom, cell).unwrap()).unwrap();
                if bbox.intersects_geometry(geometry) {
                    cells.push(cell);
                }
            }
        }
        cells.sort();
        cells
    }

    #[test]
    fn square_coverage_matches_brute_force_supercover() {
        let polygon_with_hole = Geometry::Polygon {
            coordinates: vec![
                vec![
                    [8.60, 48.75],
                    [8.95, 48.70],
                    [8.80, 49.05],
                    [8.62, 48.95],
                    [8.60, 48.75],
                ],
                vec![
                    [8.70, 48.82],
                    [8.78, 48.82],
                    [8.78, 48.90],
                    [8.70, 48.90],
                    [8.70, 48.82],
                ],
            ],
        };
        let zigzag = Geometry::LineString {
            coordinates: (0..40)
                .map(|step| {
                    let step = f64::from(step);
                    [8.5 + step * 0.01, 48.8 + (step * 0.7).sin() * 0.05]
                })
                .collect(),
        };
        for geometry in [square_polygon(), polygon_with_hole, zigzag] {
            for zoom in [10, 13] {
                let cells = geometry_to_square_cells(
                    &geometry,
                    SquareCoverageOptions {
                        zoom,
                        max_cells: 100_000,
                    },
                )
                .expect("square coverage");
                assert_eq!(cells.cells, brute_force_square_cells(&geometry, zoom));
            }
        }
    }

    #[test]
    fn square_scan_cost_does_not_scale_with_bbox_times_vertices() {
        // 1,000-segment diagonal across a ~1,000 x 1,000 tile box at zoom 12.
        let line = Geometry::LineString {
            coordinates: (0..=1_000)
                .map(|step| {
                    let step = f64::from(step);
                    [step * 0.0879, step * 0.0679]
                })
                .collect(),
        };
        let cells = geometry_to_square_cells(
            &line,
            SquareCoverageOptions {
                zoom: 12,
                max_cells: 100_000,
            },
        )
        .expect("long diagonal stays within the scan budget");
        assert!(cells.cells.len() >= 1_000 && cells.cells.len() < 5_000);
    }

    #[test]
    fn square_supercover_tolerates_round_off_at_maximum_zoom() {
        let row = 16_545_366;
        let edge_latitude = tile_y_to_latitude(row, MAX_SQUARE_ZOOM);
        let cells = geometry_to_square_cells(
            &Geometry::LineString {
                coordinates: vec![[10.0, edge_latitude], [10.000_001, edge_latitude]],
            },
            SquareCoverageOptions {
                zoom: MAX_SQUARE_ZOOM,
                max_cells: 100,
            },
        )
        .expect("horizontal line on a zoom-24 row edge");
        let rows = cells
            .cells
            .iter()
            .map(|cell| cell.y)
            .collect::<BTreeSet<_>>();
        assert_eq!(rows, BTreeSet::from([row - 1, row]));
    }
}

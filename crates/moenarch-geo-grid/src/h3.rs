//! H3 cell coverage.

use std::collections::HashSet;
use std::str::FromStr;

use geo::{
    Coord, Geometry as GeoGeometry, GeometryCollection, LineString, MultiLineString, MultiPoint,
    MultiPolygon, Point, Polygon,
};
use geo_core::{Coordinate, Geometry, Position, Result};
use h3o::{
    geom::{ContainmentMode, PlotterBuilder, SolventBuilder, TilerBuilder},
    CellIndex, LatLng, Resolution,
};
use serde::{Deserialize, Serialize};

use crate::{default_max_cells, invalid_argument, validate_max_cells, visit_positions};

/// Maximum number of generated H3 cells (duplicates included) per allowed
/// output cell. Bounds the work of collections that repeat the same geometry.
const H3_WORK_FACTOR: usize = 4;

/// H3 polygon containment mode.
///
/// Points and lines use H3's native point/line indexing and ignore this option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum H3Containment {
    /// Include cells whose centroid is contained by the polygon.
    ContainsCentroid,
    /// Include cells whose complete boundary is contained by the polygon.
    ContainsBoundary,
    /// Include cells whose boundary intersects the polygon boundary.
    IntersectsBoundary,
    /// Include every cell needed to cover the polygon, including polygons fully
    /// contained by a single cell.
    #[default]
    Covers,
}

/// H3 coverage configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct H3CoverageOptions {
    /// H3 resolution in the inclusive range 0..=15.
    pub resolution: u8,
    /// Polygon containment semantics.
    #[serde(default)]
    pub containment: H3Containment,
    /// Maximum number of cells returned.
    #[serde(default = "default_max_cells")]
    pub max_cells: usize,
}

/// Canonical H3 cell coverage.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct H3CellSet {
    /// H3 resolution requested for the coverage.
    pub resolution: u8,
    /// Canonical lower-case H3 cell identifiers.
    pub cells: Vec<String>,
}

/// Converts a `geo-core` geometry into canonical H3 cells.
///
/// Polygon coverage is controlled by `containment`. Points and lines use H3's
/// point and line algorithms. Geometry collections are covered recursively.
pub fn geometry_to_h3_cells(geometry: &Geometry, options: H3CoverageOptions) -> Result<H3CellSet> {
    geometry.validate()?;
    validate_geographic_geometry(geometry)?;
    validate_max_cells(options.max_cells)?;
    let resolution = Resolution::try_from(options.resolution)
        .map_err(|error| invalid_argument(format!("invalid H3 resolution: {error}")))?;
    let geo_geometry = to_geo_geometry(geometry);
    let mut cells = HashSet::new();
    let mut budget = H3Budget::new(options.max_cells);
    collect_h3_geometry(
        geo_geometry,
        resolution,
        options.containment,
        &mut budget,
        &mut cells,
    )?;

    let mut cells = cells
        .into_iter()
        .map(|cell| cell.to_string())
        .collect::<Vec<_>>();
    cells.sort_unstable();

    Ok(H3CellSet {
        resolution: options.resolution,
        cells,
    })
}

/// Reconstructs the approximate polygonal geometry represented by H3 cells.
///
/// The result describes the selected cells' dissolved outline, not the original
/// geometry that was quantized into those cells.
pub fn h3_cells_to_geometry(cell_set: &H3CellSet) -> Result<Geometry> {
    Resolution::try_from(cell_set.resolution)
        .map_err(|error| invalid_argument(format!("invalid H3 resolution: {error}")))?;

    if cell_set.cells.is_empty() {
        return Ok(Geometry::GeometryCollection {
            geometries: Vec::new(),
        });
    }

    let mut seen = HashSet::with_capacity(cell_set.cells.len());
    let mut cells = Vec::with_capacity(cell_set.cells.len());
    for value in &cell_set.cells {
        let cell = CellIndex::from_str(value)
            .map_err(|error| invalid_argument(format!("invalid H3 cell `{value}`: {error}")))?;
        if cell.resolution()
            != Resolution::try_from(cell_set.resolution)
                .map_err(|error| invalid_argument(format!("invalid H3 resolution: {error}")))?
        {
            return Err(invalid_argument(format!(
                "H3 cell `{value}` does not match resolution {}",
                cell_set.resolution
            )));
        }
        if seen.insert(cell) {
            cells.push(cell);
        }
    }

    let multi_polygon = SolventBuilder::new()
        .build()
        .dissolve(cells)
        .map_err(|error| invalid_argument(format!("could not dissolve H3 cells: {error}")))?;
    Ok(from_geo_multi_polygon(&multi_polygon))
}

fn collect_h3_geometry(
    geometry: GeoGeometry<f64>,
    resolution: Resolution,
    containment: H3Containment,
    budget: &mut H3Budget,
    output: &mut HashSet<CellIndex>,
) -> Result<()> {
    match geometry {
        GeoGeometry::Point(point) => {
            let cell = LatLng::try_from(point.0)
                .map_err(|error| invalid_argument(format!("invalid H3 point: {error}")))?
                .to_cell(resolution);
            insert_h3_cell(output, cell, budget)
        }
        GeoGeometry::MultiPoint(points) => {
            for point in points.0 {
                let cell = LatLng::try_from(point.0)
                    .map_err(|error| invalid_argument(format!("invalid H3 point: {error}")))?
                    .to_cell(resolution);
                insert_h3_cell(output, cell, budget)?;
            }
            Ok(())
        }
        GeoGeometry::Line(line) => {
            let mut plotter = PlotterBuilder::new(resolution).build();
            plotter
                .add(line)
                .map_err(|error| invalid_argument(format!("invalid H3 line: {error}")))?;
            for cell in plotter.plot() {
                insert_h3_cell(
                    output,
                    cell.map_err(|error| {
                        invalid_argument(format!("could not plot H3 line: {error}"))
                    })?,
                    budget,
                )?;
            }
            Ok(())
        }
        GeoGeometry::LineString(line_string) => {
            let mut plotter = PlotterBuilder::new(resolution).build();
            plotter
                .add_batch(line_string.lines())
                .map_err(|error| invalid_argument(format!("invalid H3 line string: {error}")))?;
            for cell in plotter.plot() {
                insert_h3_cell(
                    output,
                    cell.map_err(|error| {
                        invalid_argument(format!("could not plot H3 line string: {error}"))
                    })?,
                    budget,
                )?;
            }
            Ok(())
        }
        GeoGeometry::MultiLineString(lines) => {
            let mut plotter = PlotterBuilder::new(resolution).build();
            for line in lines.0 {
                plotter.add_batch(line.lines()).map_err(|error| {
                    invalid_argument(format!("invalid H3 line string: {error}"))
                })?;
            }
            for cell in plotter.plot() {
                insert_h3_cell(
                    output,
                    cell.map_err(|error| {
                        invalid_argument(format!("could not plot H3 line strings: {error}"))
                    })?,
                    budget,
                )?;
            }
            Ok(())
        }
        GeoGeometry::Polygon(polygon) => {
            let mut tiler = TilerBuilder::new(resolution)
                .containment_mode(h3_containment(containment))
                .build();
            tiler
                .add(polygon)
                .map_err(|error| invalid_argument(format!("invalid H3 polygon: {error}")))?;
            for cell in tiler.into_coverage() {
                insert_h3_cell(output, cell, budget)?;
            }
            Ok(())
        }
        GeoGeometry::MultiPolygon(polygons) => {
            let mut tiler = TilerBuilder::new(resolution)
                .containment_mode(h3_containment(containment))
                .build();
            tiler
                .add_batch(polygons.0)
                .map_err(|error| invalid_argument(format!("invalid H3 multipolygon: {error}")))?;
            for cell in tiler.into_coverage() {
                insert_h3_cell(output, cell, budget)?;
            }
            Ok(())
        }
        GeoGeometry::GeometryCollection(collection) => {
            for geometry in collection.0 {
                collect_h3_geometry(geometry, resolution, containment, budget, output)?;
            }
            Ok(())
        }
        GeoGeometry::Rect(rectangle) => collect_h3_geometry(
            GeoGeometry::Polygon(rectangle.to_polygon()),
            resolution,
            containment,
            budget,
            output,
        ),
        GeoGeometry::Triangle(triangle) => collect_h3_geometry(
            GeoGeometry::Polygon(triangle.to_polygon()),
            resolution,
            containment,
            budget,
            output,
        ),
    }
}

/// Request-wide H3 limits: unique output cells plus total generated cells,
/// shared by every member of a geometry collection.
struct H3Budget {
    max_cells: usize,
    remaining_work: usize,
}

impl H3Budget {
    fn new(max_cells: usize) -> Self {
        Self {
            max_cells,
            remaining_work: max_cells.saturating_mul(H3_WORK_FACTOR),
        }
    }
}

fn insert_h3_cell(
    cells: &mut HashSet<CellIndex>,
    cell: CellIndex,
    budget: &mut H3Budget,
) -> Result<()> {
    let Some(remaining_work) = budget.remaining_work.checked_sub(1) else {
        return Err(invalid_argument(format!(
            "H3 coverage generates more than {H3_WORK_FACTOR}x maxCells ({}) cells",
            budget.max_cells
        )));
    };
    budget.remaining_work = remaining_work;
    cells.insert(cell);
    if cells.len() > budget.max_cells {
        return Err(invalid_argument(format!(
            "H3 coverage exceeds maxCells ({})",
            budget.max_cells
        )));
    }
    Ok(())
}

fn h3_containment(value: H3Containment) -> ContainmentMode {
    match value {
        H3Containment::ContainsCentroid => ContainmentMode::ContainsCentroid,
        H3Containment::ContainsBoundary => ContainmentMode::ContainsBoundary,
        H3Containment::IntersectsBoundary => ContainmentMode::IntersectsBoundary,
        H3Containment::Covers => ContainmentMode::Covers,
    }
}

fn validate_geographic_geometry(geometry: &Geometry) -> Result<()> {
    visit_positions(geometry, &mut |position| {
        Coordinate::from_position(position)?.validate_geographic()
    })
}

fn to_geo_geometry(geometry: &Geometry) -> GeoGeometry<f64> {
    match geometry {
        Geometry::Point { coordinates } => {
            GeoGeometry::Point(Point::new(coordinates[0], coordinates[1]))
        }
        Geometry::MultiPoint { coordinates } => GeoGeometry::MultiPoint(MultiPoint(
            coordinates
                .iter()
                .map(|position| Point::new(position[0], position[1]))
                .collect(),
        )),
        Geometry::LineString { coordinates } => {
            GeoGeometry::LineString(to_geo_line_string(coordinates))
        }
        Geometry::MultiLineString { coordinates } => GeoGeometry::MultiLineString(MultiLineString(
            coordinates
                .iter()
                .map(|line| to_geo_line_string(line))
                .collect(),
        )),
        Geometry::Polygon { coordinates } => GeoGeometry::Polygon(to_geo_polygon(coordinates)),
        Geometry::MultiPolygon { coordinates } => GeoGeometry::MultiPolygon(MultiPolygon(
            coordinates
                .iter()
                .map(|polygon| to_geo_polygon(polygon))
                .collect(),
        )),
        Geometry::GeometryCollection { geometries } => GeoGeometry::GeometryCollection(
            GeometryCollection(geometries.iter().map(to_geo_geometry).collect()),
        ),
    }
}

fn to_geo_line_string(coordinates: &[Position]) -> LineString<f64> {
    LineString(
        coordinates
            .iter()
            .map(|position| Coord {
                x: position[0],
                y: position[1],
            })
            .collect(),
    )
}

fn to_geo_polygon(rings: &[Vec<Position>]) -> Polygon<f64> {
    let exterior = rings
        .first()
        .map(|ring| to_geo_line_string(ring))
        .unwrap_or_else(|| LineString(Vec::new()));
    let interiors = rings
        .iter()
        .skip(1)
        .map(|ring| to_geo_line_string(ring))
        .collect();
    Polygon::new(exterior, interiors)
}

fn from_geo_multi_polygon(multi_polygon: &MultiPolygon<f64>) -> Geometry {
    Geometry::MultiPolygon {
        coordinates: multi_polygon
            .0
            .iter()
            .map(|polygon| {
                let mut rings = Vec::with_capacity(1 + polygon.interiors().len());
                rings.push(from_geo_line_string(polygon.exterior()));
                rings.extend(polygon.interiors().iter().map(from_geo_line_string));
                rings
            })
            .collect(),
    }
}

fn from_geo_line_string(line: &LineString<f64>) -> Vec<Position> {
    line.0.iter().map(|coord| [coord.x, coord.y]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::square_polygon;

    #[test]
    fn h3_point_round_trip_produces_one_cell_and_polygon() {
        let source = Geometry::Point {
            coordinates: [8.68, 48.89],
        };
        let cells = geometry_to_h3_cells(
            &source,
            H3CoverageOptions {
                resolution: 8,
                containment: H3Containment::Covers,
                max_cells: 100,
            },
        )
        .expect("H3 point");

        assert_eq!(cells.cells.len(), 1);
        let reconstructed = h3_cells_to_geometry(&cells).expect("H3 geometry");
        assert!(matches!(
            reconstructed,
            Geometry::MultiPolygon { ref coordinates } if !coordinates.is_empty()
        ));
    }

    #[test]
    fn h3_polygon_coverage_is_deterministic_and_round_trips() {
        let options = H3CoverageOptions {
            resolution: 8,
            containment: H3Containment::Covers,
            max_cells: 10_000,
        };
        let first = geometry_to_h3_cells(&square_polygon(), options).expect("first coverage");
        let second = geometry_to_h3_cells(&square_polygon(), options).expect("second coverage");

        assert!(!first.cells.is_empty());
        assert_eq!(first, second);
        assert!(matches!(
            h3_cells_to_geometry(&first).expect("round trip"),
            Geometry::MultiPolygon { .. }
        ));
    }

    #[test]
    fn h3_work_budget_is_shared_across_collection_members() {
        let options = H3CoverageOptions {
            resolution: 8,
            containment: H3Containment::Covers,
            max_cells: 10_000,
        };
        let single = geometry_to_h3_cells(&square_polygon(), options).expect("single coverage");
        let options = H3CoverageOptions {
            max_cells: single.cells.len(),
            ..options
        };
        let repeated = |copies: usize| Geometry::GeometryCollection {
            geometries: vec![square_polygon(); copies],
        };

        assert_eq!(
            geometry_to_h3_cells(&repeated(2), options).expect("two copies"),
            single
        );
        assert!(geometry_to_h3_cells(&repeated(H3_WORK_FACTOR + 1), options).is_err());
    }
}

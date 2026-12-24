#![doc = include_str!("../README.md")]

mod h3;
mod square;
mod web_mercator;

use geo_core::{GeoError, Geometry, Position, Result};

pub use h3::{
    geometry_to_h3_cells, h3_cells_to_geometry, H3CellSet, H3Containment, H3CoverageOptions,
};
pub use square::{
    geometry_to_square_cells, square_cells_to_geometry, SquareCell, SquareCellSet,
    SquareCoverageOptions,
};

/// Default output budget for discrete-grid conversions.
pub const DEFAULT_CELL_BUDGET: usize = 250_000;

/// Hard ceiling for caller-supplied `maxCells`; protects public surfaces from
/// budgets large enough to disable the work limits.
pub const MAX_CELL_BUDGET: usize = 1_000_000;

fn invalid_argument(message: impl Into<String>) -> GeoError {
    GeoError::invalid_argument(message)
}

fn default_max_cells() -> usize {
    DEFAULT_CELL_BUDGET
}

fn validate_max_cells(max_cells: usize) -> Result<()> {
    if max_cells == 0 {
        return Err(invalid_argument("maxCells must be greater than zero"));
    }
    if max_cells > MAX_CELL_BUDGET {
        return Err(invalid_argument(format!(
            "maxCells must not exceed {MAX_CELL_BUDGET}"
        )));
    }
    Ok(())
}

fn visit_positions(
    geometry: &Geometry,
    visit: &mut dyn FnMut(Position) -> Result<()>,
) -> Result<()> {
    match geometry {
        Geometry::Point { coordinates } => visit(*coordinates)?,
        Geometry::MultiPoint { coordinates } | Geometry::LineString { coordinates } => {
            for position in coordinates {
                visit(*position)?;
            }
        }
        Geometry::MultiLineString { coordinates } | Geometry::Polygon { coordinates } => {
            for line in coordinates {
                for position in line {
                    visit(*position)?;
                }
            }
        }
        Geometry::MultiPolygon { coordinates } => {
            for polygon in coordinates {
                for ring in polygon {
                    for position in ring {
                        visit(*position)?;
                    }
                }
            }
        }
        Geometry::GeometryCollection { geometries } => {
            for geometry in geometries {
                visit_positions(geometry, visit)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn square_polygon() -> Geometry {
        Geometry::Polygon {
            coordinates: vec![vec![
                [8.60, 48.75],
                [8.80, 48.75],
                [8.80, 48.95],
                [8.60, 48.95],
                [8.60, 48.75],
            ]],
        }
    }

    #[test]
    fn empty_cell_sets_round_trip_to_empty_geometry_collection() {
        assert_eq!(
            h3_cells_to_geometry(&H3CellSet {
                resolution: 8,
                cells: Vec::new(),
            })
            .unwrap(),
            Geometry::GeometryCollection {
                geometries: Vec::new()
            }
        );
        assert_eq!(
            square_cells_to_geometry(&SquareCellSet {
                zoom: 8,
                cells: Vec::new(),
            })
            .unwrap(),
            Geometry::GeometryCollection {
                geometries: Vec::new()
            }
        );
    }

    #[test]
    fn rejects_invalid_limits_and_square_latitudes() {
        let point = Geometry::Point {
            coordinates: [0.0, 89.0],
        };
        assert!(geometry_to_square_cells(
            &point,
            SquareCoverageOptions {
                zoom: 12,
                max_cells: 10,
            },
        )
        .is_err());
        assert!(geometry_to_h3_cells(
            &Geometry::Point {
                coordinates: [0.0, 0.0],
            },
            H3CoverageOptions {
                resolution: 8,
                containment: H3Containment::Covers,
                max_cells: MAX_CELL_BUDGET + 1,
            },
        )
        .is_err());
        assert!(geometry_to_square_cells(
            &Geometry::Point {
                coordinates: [0.0, 0.0],
            },
            SquareCoverageOptions {
                zoom: 12,
                max_cells: usize::MAX,
            },
        )
        .is_err());
        assert!(geometry_to_h3_cells(
            &Geometry::Point {
                coordinates: [0.0, 0.0],
            },
            H3CoverageOptions {
                resolution: 16,
                containment: H3Containment::Covers,
                max_cells: 10,
            },
        )
        .is_err());
    }
}

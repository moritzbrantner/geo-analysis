//! Closed rings: stitching, orientation, containment and multipolygon assembly.

use std::collections::VecDeque;

use crate::error::invalid_argument;
use crate::{polygon_or_multipolygon, Coordinate, Geometry, Result};

/// Assembles polygon or multipolygon geometry from outer and inner ring segments.
pub fn assemble_multipolygon(
    outer_segments: Vec<Vec<Coordinate>>,
    inner_segments: Vec<Vec<Coordinate>>,
) -> Result<Geometry> {
    let mut outer_rings = stitch_rings(outer_segments)
        .ok_or_else(|| invalid_argument("outer ring segments could not be stitched"))?;
    let mut inner_rings = stitch_rings(inner_segments)
        .ok_or_else(|| invalid_argument("inner ring segments could not be stitched"))?;

    if outer_rings.is_empty() {
        return Err(invalid_argument(
            "multipolygon requires at least one outer ring",
        ));
    }

    for ring in &mut outer_rings {
        normalize_ring_orientation(ring, true);
    }
    for ring in &mut inner_rings {
        normalize_ring_orientation(ring, false);
    }

    let mut polygons: Vec<Vec<Vec<Coordinate>>> =
        outer_rings.into_iter().map(|outer| vec![outer]).collect();

    for inner in inner_rings {
        let Some((target_index, _)) = polygons
            .iter()
            .enumerate()
            .filter_map(|(index, polygon)| {
                let outer = &polygon[0];
                if ring_contains_ring(outer, &inner) {
                    Some((index, ring_area(outer).abs()))
                } else {
                    None
                }
            })
            .min_by(|(_, left), (_, right)| left.total_cmp(right))
        else {
            return Err(invalid_argument(
                "inner ring is not contained by an outer ring",
            ));
        };
        polygons[target_index].push(inner);
    }

    polygon_or_multipolygon(polygons)
        .ok_or_else(|| invalid_argument("multipolygon requires at least one polygon"))
}

/// Stitches line segments into closed rings.
pub fn stitch_rings(segments: Vec<Vec<Coordinate>>) -> Option<Vec<Vec<Coordinate>>> {
    let mut rings = Vec::new();

    // Keep input order for ambiguous joins without shifting the remaining
    // descriptors after each closed ring or consecutive segment.
    let mut segments = VecDeque::from(segments);
    while let Some(mut ring) = segments.pop_front() {
        if ring.len() < 2 {
            return None;
        }

        loop {
            if is_valid_closed_ring(&ring) {
                rings.push(ring);
                break;
            }

            let (index, action) = find_connecting_segment(&ring, &segments)?;
            let segment = segments.remove(index)?;
            apply_segment(&mut ring, segment, action);
        }
    }

    Some(rings)
}

/// Returns true when a ring has at least four positions and matching first/last points.
pub fn is_valid_closed_ring(ring: &[Coordinate]) -> bool {
    ring.len() >= 4 && ring.first() == ring.last()
}

/// Returns signed planar area for a closed ring.
pub fn ring_area(ring: &[Coordinate]) -> f64 {
    if ring.len() < 4 {
        return 0.0;
    }
    ring.windows(2)
        .map(|window| {
            let a = window[0];
            let b = window[1];
            (a.lon * b.lat) - (b.lon * a.lat)
        })
        .sum::<f64>()
        / 2.0
}

/// Reverses a ring when needed to match the requested orientation.
pub fn normalize_ring_orientation(ring: &mut [Coordinate], counter_clockwise: bool) {
    let is_counter_clockwise = ring_area(ring) > 0.0;
    if is_counter_clockwise != counter_clockwise {
        ring.reverse();
    }
}

/// Returns true when a point lies inside a closed ring.
pub fn point_in_ring(point: Coordinate, ring: &[Coordinate]) -> bool {
    if ring.len() < 4 {
        return false;
    }

    let mut inside = false;
    let mut previous = ring[ring.len() - 1];
    for current in ring.iter().copied() {
        let intersects = ((current.lat > point.lat) != (previous.lat > point.lat))
            && (point.lon
                < (previous.lon - current.lon) * (point.lat - current.lat)
                    / (previous.lat - current.lat)
                    + current.lon);
        if intersects {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

/// Returns true when `inner` lies inside `outer`. Rings of one multipolygon do not cross but may
/// touch, so the first position off the outer boundary decides; edge midpoints stand in when
/// every vertex of `inner` lies on it.
fn ring_contains_ring(outer: &[Coordinate], inner: &[Coordinate]) -> bool {
    let midpoints = inner.windows(2).map(|edge| Coordinate {
        lon: (edge[0].lon + edge[1].lon) / 2.0,
        lat: (edge[0].lat + edge[1].lat) / 2.0,
    });
    inner
        .iter()
        .copied()
        .chain(midpoints)
        .find(|point| !on_ring_boundary(*point, outer))
        .is_some_and(|point| point_in_ring(point, outer))
}

fn on_ring_boundary(point: Coordinate, ring: &[Coordinate]) -> bool {
    ring.windows(2).any(|edge| {
        let [a, b] = [edge[0], edge[1]];
        point.lon >= a.lon.min(b.lon)
            && point.lon <= a.lon.max(b.lon)
            && point.lat >= a.lat.min(b.lat)
            && point.lat <= a.lat.max(b.lat)
            && (b.lon - a.lon) * (point.lat - a.lat) == (b.lat - a.lat) * (point.lon - a.lon)
    })
}

#[derive(Debug, Clone, Copy)]
enum StitchAction {
    AppendForward,
    AppendReverse,
    PrependForward,
    PrependReverse,
}

fn find_connecting_segment(
    ring: &[Coordinate],
    segments: &VecDeque<Vec<Coordinate>>,
) -> Option<(usize, StitchAction)> {
    let first = *ring.first()?;
    let last = *ring.last()?;
    segments.iter().enumerate().find_map(|(index, segment)| {
        let segment_first = *segment.first()?;
        let segment_last = *segment.last()?;
        if last == segment_first {
            Some((index, StitchAction::AppendForward))
        } else if last == segment_last {
            Some((index, StitchAction::AppendReverse))
        } else if first == segment_last {
            Some((index, StitchAction::PrependForward))
        } else if first == segment_first {
            Some((index, StitchAction::PrependReverse))
        } else {
            None
        }
    })
}

fn apply_segment(ring: &mut Vec<Coordinate>, mut segment: Vec<Coordinate>, action: StitchAction) {
    match action {
        StitchAction::AppendForward => ring.extend(segment.into_iter().skip(1)),
        StitchAction::AppendReverse => {
            segment.reverse();
            ring.extend(segment.into_iter().skip(1));
        }
        StitchAction::PrependForward => {
            segment.pop();
            segment.extend(ring.iter().copied());
            *ring = segment;
        }
        StitchAction::PrependReverse => {
            segment.reverse();
            segment.pop();
            segment.extend(ring.iter().copied());
            *ring = segment;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coord(lon: f64, lat: f64) -> Coordinate {
        Coordinate::new(lon, lat).unwrap()
    }

    #[test]
    fn normalizes_ring_orientation() {
        let mut ring = vec![
            coord(0.0, 0.0),
            coord(0.0, 1.0),
            coord(1.0, 1.0),
            coord(1.0, 0.0),
            coord(0.0, 0.0),
        ];

        normalize_ring_orientation(&mut ring, true);
        assert!(ring_area(&ring) > 0.0);
        normalize_ring_orientation(&mut ring, false);
        assert!(ring_area(&ring) < 0.0);
    }

    #[test]
    fn point_in_ring_detects_inside_and_outside() {
        let ring = vec![
            coord(0.0, 0.0),
            coord(1.0, 0.0),
            coord(1.0, 1.0),
            coord(0.0, 1.0),
            coord(0.0, 0.0),
        ];

        assert!(point_in_ring(coord(0.5, 0.5), &ring));
        assert!(!point_in_ring(coord(2.0, 0.5), &ring));
    }

    #[test]
    fn stitching_preserves_order_across_closed_and_interleaved_segments() {
        let a = coord(0.0, 0.0);
        let b = coord(1.0, 0.0);
        let c = coord(0.0, 1.0);
        let second = vec![
            coord(2.0, 2.0),
            coord(3.0, 2.0),
            coord(3.0, 3.0),
            coord(2.0, 2.0),
        ];
        let segments = vec![vec![a, b], second.clone(), vec![c, b], vec![c, a]];
        assert_eq!(stitch_rings(segments), Some(vec![vec![a, b, c, a], second]));
        assert_eq!(stitch_rings(vec![vec![a, b], vec![c, b]]), None);
    }

    #[test]
    fn stitches_reversed_segments_into_ring() {
        let segments = vec![
            vec![coord(0.0, 0.0), coord(1.0, 0.0), coord(1.0, 1.0)],
            vec![coord(0.0, 0.0), coord(0.0, 1.0), coord(1.0, 1.0)],
        ];

        let rings = stitch_rings(segments).unwrap();

        assert_eq!(rings.len(), 1);
        assert!(is_valid_closed_ring(&rings[0]));
    }

    #[test]
    fn assemble_multipolygon_assigns_inner_ring() {
        let outer = vec![
            coord(0.0, 0.0),
            coord(4.0, 0.0),
            coord(4.0, 4.0),
            coord(0.0, 4.0),
            coord(0.0, 0.0),
        ];
        let inner = vec![
            coord(1.0, 1.0),
            coord(2.0, 1.0),
            coord(2.0, 2.0),
            coord(1.0, 2.0),
            coord(1.0, 1.0),
        ];

        let geometry = assemble_multipolygon(vec![outer], vec![inner]).unwrap();

        let Geometry::Polygon { coordinates } = geometry else {
            panic!("expected polygon");
        };
        assert_eq!(coordinates.len(), 2);
    }

    #[test]
    fn assemble_multipolygon_accepts_inner_rings_touching_the_outer_ring() {
        let square = |west: f64, south: f64, size: f64| {
            vec![
                coord(west, south),
                coord(west + size, south),
                coord(west + size, south + size),
                coord(west, south + size),
                coord(west, south),
            ]
        };
        // The hole shares only its first node, (4, 2), with the eastern edge of its outer ring
        // and with the neighbouring, smaller outer ring east of it.
        let outer = vec![
            coord(0.0, 0.0),
            coord(4.0, 0.0),
            coord(4.0, 2.0),
            coord(4.0, 4.0),
            coord(0.0, 4.0),
            coord(0.0, 0.0),
        ];
        let neighbour = square(4.0, 2.0, 1.0);
        let hole = vec![
            coord(4.0, 2.0),
            coord(3.0, 3.0),
            coord(2.0, 2.0),
            coord(3.0, 1.0),
            coord(4.0, 2.0),
        ];

        let geometry = assemble_multipolygon(vec![neighbour, outer], vec![hole]).unwrap();

        let Geometry::MultiPolygon { coordinates } = geometry else {
            panic!("expected multipolygon");
        };
        assert_eq!(
            coordinates.iter().map(Vec::len).collect::<Vec<_>>(),
            [1, 2],
            "the hole belongs to the outer ring that contains it"
        );

        // Every vertex of the hole lies on the outer ring; its edges do not.
        let outer = square(0.0, 0.0, 4.0);
        let hole = vec![
            coord(2.0, 0.0),
            coord(4.0, 2.0),
            coord(2.0, 4.0),
            coord(0.0, 2.0),
            coord(2.0, 0.0),
        ];
        let Geometry::Polygon { coordinates } =
            assemble_multipolygon(vec![outer], vec![hole]).unwrap()
        else {
            panic!("expected polygon");
        };
        assert_eq!(coordinates.len(), 2);
    }
}

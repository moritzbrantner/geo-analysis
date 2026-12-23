//! Report-only viewport profile. Run this example in release mode.
use geo_clustering::{ClusterIndex, ClusterItem, ClusterPoint};
use geo_viz::{
    create_scalar_field_grid, GeoJsonIndex, GeoPointIndex, GeoVizPoint, GeoVizScalarFieldOptions,
    GeoVizViewportQuery,
};
use serde_json::json;
use std::{hint::black_box, time::Instant};

fn measure<T, U>(name: &str, setup: impl Fn() -> T, run: impl Fn(T) -> U) {
    let mut samples = Vec::new();
    for _ in 0..11 {
        let input = setup();
        let start = Instant::now();
        let result = black_box(run(input));
        samples.push(start.elapsed());
        drop(result);
    }
    samples.sort();
    println!("{name}: {:?}", samples[5]);
}

fn main() {
    let points: Vec<_> = (0..20_000)
        .map(|i| GeoVizPoint {
            id: Some(i.to_string()),
            label: None,
            longitude: -20.0 + f64::from(i % 200) * 0.2,
            latitude: 30.0 + f64::from(i / 200) * 0.2,
            metrics: [("v".into(), 1.)].into(),
            properties: json!(null),
        })
        .collect();
    let index = GeoPointIndex::new(points.clone(), Default::default()).unwrap();
    let clusters = ClusterIndex::new(
        points.iter().map(|p| ClusterPoint {
            id: p.id.clone().unwrap(),
            longitude: p.longitude,
            latitude: p.latitude,
            properties: (),
        }),
        Default::default(),
    )
    .unwrap();
    let bounds = [-20., 30., 20., 50.];
    for zoom in [3, 7] {
        let query = GeoVizViewportQuery {
            bounds,
            zoom: f64::from(zoom),
        };
        let items = clusters.get_clusters(bounds, zoom).unwrap();
        println!("z{zoom} {} cells", items.len());
        let result = index.get_viewport_aggregation(query).unwrap();
        assert_eq!(result.summary.metrics["v"], 20_000.);
        measure(
            "aggregate",
            || query,
            |q| index.get_viewport_aggregation(q).unwrap(),
        );
        measure(
            "group",
            || (),
            |()| clusters.get_clusters(bounds, zoom).unwrap(),
        );
        measure(
            "legacy leaf lookups",
            || (),
            |()| {
                items
                    .iter()
                    .map(|item| match item {
                        ClusterItem::Cluster(c) => {
                            black_box(clusters.get_leaves(&c.id, c.point_count, 0)).len()
                        }
                        ClusterItem::Point(_) => 1,
                    })
                    .sum::<usize>()
            },
        );
    }
    let features: Vec<_> = points
        .iter()
        .take(5000)
        .map(|p| {
            json!({
                "type":"Feature","id":p.id,"properties":p.metrics,
                "geometry":{"type":"Point","coordinates":[p.longitude,p.latitude]}
            })
        })
        .collect();
    let obj = json!({"type":"FeatureCollection","features":features});
    let text = obj.to_string();
    measure(
        "object index",
        || obj.clone(),
        |v| GeoJsonIndex::new(v).unwrap(),
    );
    measure(
        "text index",
        || json!(text),
        |v| GeoJsonIndex::new(v).unwrap(),
    );
    measure("serialize", || (), |()| obj.to_string());

    // 20,000 polygons of 64 edges, 55 of them in view.
    let polygons: Vec<_> = (0..20_000)
        .map(|i| {
            let (x, y) = (f64::from(i % 200) * 0.5 - 50., f64::from(i / 200) * 0.5);
            let ring: Vec<_> = (0..=64)
                .map(|k| f64::from(k % 64) / 64. * std::f64::consts::TAU)
                .map(|angle| json!([x + 0.2 * angle.cos(), y + 0.2 * angle.sin()]))
                .collect();
            json!({
                "type":"Feature","properties":{},
                "geometry":{"type":"Polygon","coordinates":[ring]}
            })
        })
        .collect();
    let polygons =
        GeoJsonIndex::new(json!({"type":"FeatureCollection","features":polygons})).unwrap();
    let query = GeoVizViewportQuery {
        bounds: [0., 10., 5., 12.],
        zoom: 5.,
    };
    measure(
        "polygon viewport",
        || query,
        |q| {
            polygons
                .get_viewport_features(q, Default::default())
                .unwrap()
        },
    );

    // A search radius far below the point spacing: most cells interpolate from distant points.
    let options = GeoVizScalarFieldOptions {
        domain_bounds: Some([-20., 30., 20., 50.]),
        field_columns: Some(64),
        field_rows: Some(64),
        interpolation_max_distance_meters: Some(5_000.),
        value_metric: Some("v".into()),
        ..Default::default()
    };
    let sparse: Vec<_> = points.iter().step_by(100).cloned().collect();
    measure(
        "sparse scalar field",
        || sparse.clone(),
        |p| create_scalar_field_grid(p, options.clone()).unwrap(),
    );
}

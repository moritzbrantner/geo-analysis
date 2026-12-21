//! Report-only viewport profile. Run this example in release mode.
use geo_clustering::{ClusterIndex, ClusterItem, ClusterPoint};
use geo_viz::{GeoJsonIndex, GeoPointIndex, GeoVizPoint, GeoVizViewportQuery};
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
}

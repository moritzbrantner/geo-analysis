#[test]
fn package_endpoint_reports_wrapped_library() {
    let response = geo_viz_server::response_for("GET", "/api/package", "");
    assert_eq!(response.status_code, 200);
    assert!(response.body.contains("geo-viz"));
}

#[test]
fn operations_endpoint_reports_package_operation() {
    let response = geo_viz_server::response_for("GET", "/api/operations", "");
    assert_eq!(response.status_code, 200);
    assert!(response.body.contains("geoViz.aggregateViewport"));
}

#[test]
fn run_endpoint_calls_library_surface() {
    let response = geo_viz_server::response_for(
        "POST",
        "/api/run",
        r#"{"operation":"geoViz.bounds","input":{"points":[{"id":"a","longitude":8,"latitude":49}]}}"#,
    );
    assert_eq!(response.status_code, 200);
    assert!(response.body.contains(r#""bounds""#));
    let body: serde_json::Value = serde_json::from_str(&response.body).expect("response JSON");
    assert_eq!(body["operation"], "geoViz.bounds");
}

#[test]
fn health_endpoint_reports_package() {
    let response = geo_viz_server::response_for("GET", "/health", "");
    assert_eq!(response.status_code, 200);
    assert!(response.body.contains(geo_viz_server::LIBRARY_CRATE));
}

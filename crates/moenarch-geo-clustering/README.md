# geo-clustering

Format-agnostic point clustering for `geo-core` coordinates.

The public API uses internal Rust domain types and does not expose GeoJSON or
any external wire-format crate.

## Install

```toml
[dependencies]
geo-core = { package = "moenarch-geo-core", version = "0.1.0" }
geo-clustering = { package = "moenarch-geo-clustering", version = "0.1.0" }
```

```rust,ignore
use geo_clustering::{ClusterIndex, ClusterPoint};
```

## Viewport membership

Use `ClusterIndex::visible_cells(bounds, zoom)` to compute custom metrics without
a second spatial query. Match `VisibleCell::Point` for singletons and
`VisibleCell::Cluster { cluster, leaves }` for groups. The leaves borrow the
index in input order and include only points within the inclusive viewport.
Use `get_leaves` for paging through a whole cell independently of the viewport.

## Package surface

Primary workflow: `geoCluster.viewport`.

Workflow operations:

- `geoCluster.viewport`: Returns clusters or points for a bounding box and zoom level.
- `geoCluster.bounds`: Computes bounds for finite cluster input points.

Debug operations:

- `describe`: inspect package metadata and runtime support.

Runtime support: library, CLI, server, and WASM wrappers expose these operations.

Run the primary workflow through the CLI:

```bash
cargo run -p moenarch-geo-clustering-cli -- run \
  --operation geoCluster.viewport \
  --json '{"bounds":[7.0,48.0,9.0,50.0],"points":[{"id":"a","latitude":49.0,"longitude":8.0,"properties":{}}],"zoom":8}'
```

Successful responses use the shared `SurfaceResponse` envelope with an
operation id, JSON value, diagnostics, and artifacts. Default surface calls are
deterministic, local-first, and do not download models, write persistent files,
or execute external tools.

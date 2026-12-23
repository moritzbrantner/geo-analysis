# geo-analysis

Rust geospatial libraries with CLI, HTTP, WebAssembly, npm and Vite adapters.

## Boundaries

- `crates/moenarch-*` own the behaviour: `geo-core`, `geo-io-geojson`, `geo-io-osm`, `geo-grid`, `geo-clustering`, `geo-viz` and `maps-kernels-core`.
- `crates/geo-*-cli`, `-server` and `-wasm`, `packages/*-wasm` and `packages/*-app` are adapters. They parse input, call the library and format the result. A rule found in an adapter belongs in the library.
- `geo-core`, `geo-io-geojson`, `geo-io-osm`, `geo-clustering` and `geo-viz` have adapters, which expose the same operations. Change them together. `geo-grid` and `maps-kernels-core` are libraries only.
- `moenarch-geo-io-osm` depends on `moenarch-geo-io-geojson`, which matters for release order. See `docs/release.md`.

## Checks

- `coding-tooling run --tier fast --strict --json`, or directly `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- For adapters: `bun install --frozen-lockfile`, `bun run typecheck`, `bun run build`, `bun run test`.
- `tests/` checks the public surface of the crates. A failure there is a breaking change for consumers.

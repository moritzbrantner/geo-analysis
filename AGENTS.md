# geo-analysis

Rust geospatial libraries with CLI, HTTP, WebAssembly, npm and Vite adapters.

## Boundaries

- `crates/moenarch-*` own the behaviour: `geo-core`, `geo-io-geojson`, `geo-io-osm`, `geo-grid`, `geo-clustering`, `geo-viz` and `maps-kernels-core`.
- `crates/geo-*-cli`, `-server` and `-wasm`, `packages/*-wasm` and `packages/*-app` are adapters. They parse input, call the library and format the result. A rule found in an adapter belongs in the library.
- `crates/geo-adapter` owns the command line and the HTTP server of all `-cli` and `-server` crates. Those crates only name their library, so a change to a command or endpoint goes into `geo-adapter`. Request parsing and response formats come from `runtime-core`, a crates.io dependency.
- `packages/geo-surface-workbench` owns the page and the build configuration of all `packages/*-app`. An app only sets its title, its WASM package and its example inputs.
- The adapter crates are not published and carry `publish = false`.
- `geo-core`, `geo-io-geojson`, `geo-io-osm`, `geo-clustering` and `geo-viz` have adapters, which expose the same operations. Change them together. `geo-grid` and `maps-kernels-core` are libraries only.
- Library modules are private and exported from the crate root, except `surface` and the modules of `geo-io-osm`. The crate root is the public interface.
- The `geo.distance` operation and its earth radius belong to `geo-core`; `geo-io-geojson` calls it. The scalar field in `geo-viz` uses a different, more precise radius. Both values are part of the results.
- `moenarch-geo-io-osm` depends on `moenarch-geo-io-geojson`, which matters for release order. See `docs/release.md`.

## Checks

- `coding-tooling run --tier fast --strict --json`, or directly `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- For adapters: `bun install --frozen-lockfile`, `bun run typecheck`, `bun run build`, `bun run test`.
- `tests/` checks the public surface of the crates. A failure there is a breaking change for consumers.

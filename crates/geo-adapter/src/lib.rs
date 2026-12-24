//! Command line and HTTP server shared by the geo library adapters.
//!
//! Every adapter offers the same commands and endpoints over the `surface` module of one
//! library. `cli_adapter!` and `server_adapter!` generate the crate of one library; the
//! behaviour lives in [`cli`] and [`server`], and the JSON and HTTP formats in `runtime-core`.

pub mod cli;
pub mod server;

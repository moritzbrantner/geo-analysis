//! The HTTP server behind every `geo-*-server` binary.

use std::io;

use clap::{CommandFactory, FromArgMatches, Parser};
use runtime_core::{server, SurfaceRequest, SurfaceResponse};
pub use runtime_core::{
    server::{HttpResponse, ServerAdapterMetadata},
    PackageSurface,
};

/// One library as seen by the HTTP server.
pub struct ServerAdapter {
    /// Binary name.
    pub name: &'static str,
    /// Adapter version.
    pub version: &'static str,
    /// One-line help text.
    pub about: &'static str,
    /// Names of the library and its companion packages.
    pub metadata: ServerAdapterMetadata,
    /// The library's `surface::package_surface`.
    pub package_surface: fn() -> PackageSurface,
    /// The library's `surface::run_surface_operation`.
    pub run_operation: fn(SurfaceRequest) -> Result<SurfaceResponse, String>,
}

#[derive(Debug, Parser)]
struct Args {
    /// Address to bind, for example 127.0.0.1:3000.
    #[arg(long, default_value = "127.0.0.1:3000")]
    addr: String,
}

impl ServerAdapter {
    /// Parses the process arguments and serves until the process ends.
    pub fn run(&self) -> io::Result<()> {
        let matches = Args::command()
            .name(self.name)
            .version(self.version)
            .about(self.about)
            .get_matches();
        let args = Args::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
        eprintln!("{} listening on http://{}", self.name, args.addr);
        self.serve(&args.addr)
    }

    /// Serves the library on `addr`.
    pub fn serve(&self, addr: &str) -> io::Result<()> {
        server::serve(
            addr,
            self.metadata,
            self.package_surface,
            self.run_operation,
        )
    }

    /// Returns the response to one HTTP request.
    pub fn response_for(&self, method: &str, path: &str, body: &str) -> HttpResponse {
        server::response_for(
            method,
            path,
            body,
            self.metadata,
            self.package_surface,
            self.run_operation,
        )
    }

    /// Returns the payload of `GET /api/package`.
    pub fn package_metadata_json(&self) -> String {
        server::package_metadata_json(self.metadata, (self.package_surface)())
    }
}

/// Generates the `geo-*-server` crate of one library from its name and crate identifier.
#[macro_export]
macro_rules! server_adapter {
    ($name:literal, $library:ident) => {
        /// Wrapped library crate name.
        pub const LIBRARY_CRATE: &str = $name;
        /// Adapter surface kind.
        pub const SURFACE_KIND: &str = "api";
        /// Rust import path for the wrapped crate.
        pub const LIBRARY_IMPORT: &str = concat!("use ", stringify!($library));
        /// Companion CLI package name.
        pub const CLI_PACKAGE: &str = concat!($name, "-cli");
        /// Companion React app package name.
        pub const APP_PACKAGE: &str = concat!($name, "-app");
        /// Companion WASM package name.
        pub const WASM_PACKAGE: &str = concat!($name, "-wasm");

        pub type HttpResponse = $crate::server::HttpResponse;

        const ADAPTER: $crate::server::ServerAdapter = $crate::server::ServerAdapter {
            name: concat!($name, "-server"),
            version: env!("CARGO_PKG_VERSION"),
            about: concat!("Thin HTTP API adapter for ", $name),
            metadata: $crate::server::ServerAdapterMetadata {
                library_crate: LIBRARY_CRATE,
                surface_kind: SURFACE_KIND,
                library_import: LIBRARY_IMPORT,
                cli_package: CLI_PACKAGE,
                app_package: APP_PACKAGE,
                wasm_package: WASM_PACKAGE,
            },
            package_surface,
            run_operation: $library::surface::run_surface_operation,
        };

        /// Runs the server with the process arguments.
        pub fn run() -> std::io::Result<()> {
            ADAPTER.run()
        }

        /// Returns the library's operations and capabilities.
        pub fn package_surface() -> $crate::server::PackageSurface {
            $library::surface::package_surface()
        }

        /// Serves the library on `addr`.
        pub fn serve(addr: &str) -> std::io::Result<()> {
            ADAPTER.serve(addr)
        }

        /// Returns the response to one HTTP request.
        pub fn response_for(method: &str, path: &str, body: &str) -> HttpResponse {
            ADAPTER.response_for(method, path, body)
        }

        /// Returns the payload of `GET /api/package`.
        pub fn package_metadata_json() -> String {
            ADAPTER.package_metadata_json()
        }
    };
}

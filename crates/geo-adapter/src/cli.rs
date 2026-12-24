//! The command line behind every `geo-*-cli` binary.

use std::error::Error;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use runtime_core::cli::read_json_input;
pub use runtime_core::{
    cli::{command_schema_json, package_metadata_json, run_wrapped_operation, CliAdapterMetadata},
    PackageSurface, SurfaceResponse,
};
pub use serde_json::Value;

/// One library as seen by the command line.
pub struct CliAdapter {
    /// Binary name.
    pub name: &'static str,
    /// Adapter version.
    pub version: &'static str,
    /// One-line help text.
    pub about: &'static str,
    /// Names of the library and its companion packages.
    pub metadata: CliAdapterMetadata,
    /// The library's `surface::package_surface`.
    pub package_surface: fn() -> PackageSurface,
    /// Runs one library operation.
    pub run_operation: fn(&str, Value) -> Result<SurfaceResponse, String>,
}

#[derive(Debug, Parser)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print package and adapter metadata.
    Info {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print the command schema.
    Schema {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print library operations.
    Operations {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Run one library-owned operation.
    Run {
        /// Operation id.
        #[arg(long, default_value = "describe")]
        operation: String,
        /// JSON request payload.
        #[arg(long)]
        json: Option<String>,
        /// Read JSON request payload from a file.
        #[arg(long)]
        file: Option<String>,
    },
}

impl CliAdapter {
    /// Parses the process arguments and runs the selected command.
    pub fn run(&self) -> Result<(), Box<dyn Error>> {
        let matches = Cli::command()
            .name(self.name)
            .version(self.version)
            .about(self.about)
            .get_matches();
        let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
        let library = self.metadata.library_crate;

        match cli.command.unwrap_or(Command::Info { json: false }) {
            Command::Info { json } => print_payload(
                json,
                library,
                &package_metadata_json(self.metadata, (self.package_surface)()),
            ),
            Command::Schema { json } => print_payload(
                json,
                &format!("{library} command schema"),
                &command_schema_json(),
            ),
            Command::Operations { json } => print_payload(
                json,
                &format!("{library} operations"),
                &serde_json::to_string(&(self.package_surface)().operations)?,
            ),
            Command::Run {
                operation,
                json,
                file,
            } => {
                let input = read_json_input(json, file)?;
                let response =
                    (self.run_operation)(&operation, input).map_err(std::io::Error::other)?;
                println!("{}", serde_json::to_string(&response)?);
            }
        }
        Ok(())
    }
}

fn print_payload(json: bool, title: &str, payload: &str) {
    if !json {
        println!("{title}");
    }
    println!("{payload}");
}

/// Generates the `geo-*-cli` crate of one library from its name and crate identifier.
#[macro_export]
macro_rules! cli_adapter {
    ($name:literal, $library:ident) => {
        /// Wrapped library crate name.
        pub const LIBRARY_CRATE: &str = $name;
        /// Adapter surface kind.
        pub const SURFACE_KIND: &str = "cli";
        /// Rust import path for the wrapped crate.
        pub const LIBRARY_IMPORT: &str = concat!("use ", stringify!($library));
        /// Companion server package name.
        pub const SERVER_PACKAGE: &str = concat!($name, "-server");
        /// Companion React app package name.
        pub const APP_PACKAGE: &str = concat!($name, "-app");
        /// Companion WASM package name.
        pub const WASM_PACKAGE: &str = concat!($name, "-wasm");

        const ADAPTER: $crate::cli::CliAdapter = $crate::cli::CliAdapter {
            name: concat!($name, "-cli"),
            version: env!("CARGO_PKG_VERSION"),
            about: concat!("Thin CLI adapter for ", $name),
            metadata: $crate::cli::CliAdapterMetadata {
                library_crate: LIBRARY_CRATE,
                surface_kind: SURFACE_KIND,
                library_import: LIBRARY_IMPORT,
                server_package: SERVER_PACKAGE,
                app_package: APP_PACKAGE,
                wasm_package: WASM_PACKAGE,
            },
            package_surface,
            run_operation,
        };

        /// Runs the command line with the process arguments.
        pub fn run() -> Result<(), Box<dyn std::error::Error>> {
            ADAPTER.run()
        }

        /// Returns the library's operations and capabilities.
        pub fn package_surface() -> $crate::cli::PackageSurface {
            $library::surface::package_surface()
        }

        /// Returns the payload of the `info` command.
        pub fn package_metadata_json() -> String {
            $crate::cli::package_metadata_json(ADAPTER.metadata, package_surface())
        }

        /// Returns the payload of the `schema` command.
        pub fn command_schema_json() -> String {
            $crate::cli::command_schema_json()
        }

        /// Runs one library operation.
        pub fn run_operation(
            operation: &str,
            input: $crate::cli::Value,
        ) -> Result<$crate::cli::SurfaceResponse, String> {
            $crate::cli::run_wrapped_operation(
                operation,
                input,
                $library::surface::run_surface_operation,
            )
        }
    };
}

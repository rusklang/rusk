use crate::compiler::TranspileTarget;
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum, error::ErrorKind};
use std::{ffi::OsString, path::PathBuf};

#[derive(Parser)]
#[command(
    bin_name = "rusk",
    version,
    args_override_self = true,
    after_help = "Use rusk --compat=0.1 <command> to run the bundled 0.1 compiler."
)]
pub(crate) struct CommandLine {
    #[command(subcommand)]
    pub(crate) command: Operation,
}

#[derive(Subcommand)]
pub(crate) enum Operation {
    /// Search API names, signatures, and documentation.
    Search(SearchArgs),
    /// Generate an API reference from Rusk declarations.
    Doc(DocArgs),
    /// Format source files without loading includes or checking types.
    Fmt(FormatArgs),
    /// Build an executable using LLVM IR and Clang.
    Compile {
        file: PathBuf,
        /// Write the executable to this path.
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
        /// Set the Clang optimization level.
        #[arg(short = 'O', value_enum, default_value = "2", value_name = "LEVEL")]
        optimization: OptimizationLevel,
    },
    /// Generate LLVM IR or standalone C++20. Defaults to standard output.
    Transpile {
        file: PathBuf,
        #[arg(long, value_enum, default_value = "llvm-ir")]
        target: TranspileTarget,
        /// Write the generated code to this path.
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
        /// Compact the generated C++20.
        #[arg(long)]
        compact: bool,
    },
    /// List the entry file and its included files.
    Dependencies { file: PathBuf },
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum OptimizationLevel {
    #[value(name = "0")]
    O0,
    #[value(name = "2")]
    O2,
}

impl OptimizationLevel {
    pub(crate) fn clang_flag(self) -> &'static str {
        match self {
            Self::O0 => "-O0",
            Self::O2 => "-O2",
        }
    }
}

impl CommandLine {
    pub(crate) fn parse_args(
        args: impl IntoIterator<Item = OsString>,
    ) -> Result<Self, clap::Error> {
        let cli = Self::try_parse_from(args)?;
        if let Operation::Fmt(args) = &cli.command
            && args.files.len() > 1
            && !args.check
            && !args.write
        {
            return Err(Self::command().error(
                ErrorKind::ArgumentConflict,
                "multiple files require --check or --write",
            ));
        }
        if matches!(
            cli.command,
            Operation::Transpile {
                compact: true,
                target: TranspileTarget::LlvmIr,
                ..
            }
        ) {
            return Err(Self::command().error(
                ErrorKind::ArgumentConflict,
                "--compact requires --target cpp",
            ));
        }
        Ok(cli)
    }
}

#[derive(clap::Args)]
pub(crate) struct FormatArgs {
    /// Fail if any file needs formatting.
    #[arg(long, conflicts_with = "write")]
    pub(crate) check: bool,
    /// Update changed files after parsing all inputs.
    #[arg(long)]
    pub(crate) write: bool,
    #[arg(required = true, value_name = "FILE")]
    pub(crate) files: Vec<PathBuf>,
}

#[derive(Args)]
pub(crate) struct LibraryArgs {
    /// Start with this file and its includes instead of the standard library
    #[arg(long, value_name = "FILE")]
    pub file: Option<PathBuf>,
    /// Include the standard library alongside the specified file
    #[arg(long, requires = "file")]
    pub stdlib: bool,
    /// Include the standard library's internal declarations
    #[arg(long)]
    pub all: bool,
    /// Write the catalog as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Args)]
pub(crate) struct SearchArgs {
    /// Text to match, ignoring case
    pub query: String,
    #[command(flatten)]
    pub library: LibraryArgs,
}

#[derive(Args)]
pub(crate) struct DocArgs {
    #[command(flatten)]
    pub library: LibraryArgs,
    /// Base URL for links to embedded library sources
    #[arg(long, conflicts_with = "json", value_name = "URL")]
    pub source_url: Option<String>,
}

#![forbid(unsafe_code)]

use std::{path::PathBuf, process::ExitCode};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use gossypium_cli::{Format, Overrides, Settings, init};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(
    name = "gossypium",
    version,
    about = "Publish an Obsidian vault as a website or a native bundle"
)]
struct Cli {
    #[command(flatten)]
    options: Overrides,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a config and sample vault. Existing content is preserved.
    Init {
        /// Project directory, defaulting to the current directory.
        #[arg(conflicts_with = "config")]
        directory: Option<PathBuf>,
    },
    /// Compile and check a profile without writing files.
    Validate,
    /// Write a complete HTML site, native bundle or both.
    Build,
    /// Write a native bundle, equivalent to build --format bundle.
    Compile,
    /// Serve HTML from memory and reload on changes.
    #[command(visible_alias = "dev")]
    Serve {
        /// Serve one snapshot without watching the vault or injecting reload code.
        #[arg(long, visible_alias = "no-watch")]
        no_reload: bool,
        /// Optional vault path. --content takes precedence.
        #[arg(value_name = "VAULT")]
        vault: Option<PathBuf>,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(
    Cli {
        mut options,
        command,
    }: Cli,
) -> Result<()> {
    if let Command::Init { directory } = command {
        let path = options
            .config
            .unwrap_or_else(|| directory.unwrap_or_default().join("gossypium.toml"));
        init(&path)?;
        println!("Created {}", path.display());
        return Ok(());
    }
    if let Command::Serve { no_reload, vault } = command {
        options.content = options.content.or(vault);
        let settings = Settings::load(options)?;
        let server = settings.server(!no_reload)?;
        let listener = TcpListener::bind(&settings.addr)
            .await
            .with_context(|| format!("cannot listen on {}", settings.addr))?;
        eprintln!("Serving http://{}", listener.local_addr()?);
        tokio::select! {
            result = server.serve(listener) => result?,
            result = tokio::signal::ctrl_c() => result?,
        }
        return Ok(());
    }
    if matches!(command, Command::Compile) {
        ensure!(
            matches!(options.format, None | Some(Format::Bundle)),
            "compile writes a bundle, use build to choose --format"
        );
        options.format = Some(Format::Bundle);
    }
    let settings = Settings::load(options)?;
    let validate = matches!(command, Command::Validate);
    let publication = if validate {
        settings.compile()?
    } else {
        settings.build()?
    };
    for finding in publication.diagnostics {
        eprintln!("{finding}");
    }
    let count = publication.bundle.documents.len();
    if validate {
        println!("Validated {count} documents");
    } else {
        println!(
            "Published {count} documents to {}",
            settings.output.display()
        );
    }
    Ok(())
}

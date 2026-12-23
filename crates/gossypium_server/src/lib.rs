//! Serve a complete, filtered publication from memory with optional live reload.
//!
//! Construct a [`Server`] with the same compiler and renderer used for static
//! publication. Embed its [router](Server::router) in an Axum application or
//! give [`Server::serve`] a bound Tokio listener to run the development loop.
#![forbid(unsafe_code)]

mod http;

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use axum::{Router, body::Bytes};
use gossypium::{Compilation, Compiler, Diagnostic, Section};
use gossypium_html::Renderer;
use tokio::{net::TcpListener, sync::watch};

/// Local startup, compilation and transport failures. These are never HTTP bodies.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Compile(#[from] gossypium::Error),
    #[error("publication blocked by diagnostics\n{0}")]
    Rejected(String),
    #[error("cannot render website: {0}")]
    Render(String),
    #[error("content worker failed: {0}")]
    Worker(#[from] tokio::task::JoinError),
    #[error("HTTP server: {0}")]
    Http(#[from] std::io::Error),
}

/// Reject all compilation errors and, in strict mode, warnings. The error
/// includes the compiler's paths, positions, diagnostic codes and messages.
pub fn check(compilation: &Compilation, strict: bool) -> Result<(), Error> {
    if compilation.has_errors() || (strict && !compilation.diagnostics.is_empty()) {
        let messages = compilation
            .diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        return Err(Error::Rejected(messages));
    }
    Ok(())
}

/// Publication policy for initial compilation and every refresh.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Block a publication even if it has warnings only.
    pub strict: bool,
    /// Poll the vault at this interval. Use `None` for a standalone site
    /// without polling, injected browser reload code or an event endpoint.
    pub reload: Option<Duration>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            strict: false,
            reload: Some(Duration::from_secs(2)),
        }
    }
}

struct Snapshot {
    version: u64,
    home: &'static str,
    files: BTreeMap<String, Bytes>,
}

impl Snapshot {
    fn render(
        compilation: Compilation,
        renderer: &Renderer,
        options: Options,
        version: u64,
    ) -> Result<(Self, Vec<Diagnostic>), Error> {
        check(&compilation, options.strict)?;
        let home = match renderer
            .home_section(&compilation.bundle.manifest)
            .map_err(Error::Render)?
        {
            Section::Chapter => "/chapters",
            Section::Wiki => "/wiki",
        };
        let mut files = renderer
            .render_site(&compilation.bundle, options.reload.is_some())
            .map_err(Error::Render)?;
        files.extend(compilation.assets);
        let files = files
            .into_iter()
            .map(|(key, data)| (key, Bytes::from(data)))
            .collect();
        Ok((
            Self {
                version,
                home,
                files,
            },
            compilation.diagnostics,
        ))
    }
}

/// A compiler cache and its last successful site. HTTP handlers only receive
/// the snapshot channel, so they cannot read source files or diagnostics.
pub struct Server {
    root: PathBuf,
    compiler: Compiler,
    renderer: Renderer,
    options: Options,
    snapshots: watch::Sender<Snapshot>,
    diagnostics: Vec<Diagnostic>,
}

impl Server {
    /// Compile synchronously and fail before serving any requests if invalid.
    /// The caller can register custom syntax or HTML renderers before startup.
    pub fn new(
        root: impl Into<PathBuf>,
        mut compiler: Compiler,
        renderer: Renderer,
        options: Options,
    ) -> Result<Self, Error> {
        let root = root.into();
        let initial = compiler.compile(&root)?;
        let (snapshot, diagnostics) = Snapshot::render(initial, &renderer, options, 0)?;
        let (snapshots, _) = watch::channel(snapshot);
        Ok(Self {
            root,
            compiler,
            renderer,
            options,
            snapshots,
            diagnostics,
        })
    }

    /// Build a router watching the last successful publication. An embedding
    /// host can drive [`Self::refresh`] itself on a blocking worker.
    pub fn router(&self) -> Router {
        http::router(self.snapshots.subscribe(), self.options.reload.is_some())
    }

    /// Diagnostics from the last successful publication, for local reporting.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Check for changes once, returning true only after successful replacement.
    /// Failures leave the site and its SSE version untouched.
    pub fn refresh(&mut self) -> Result<bool, Error> {
        let Some(next) = self.compiler.compile_if_changed(&self.root)? else {
            return Ok(false);
        };
        let version = self.snapshots.borrow().version.wrapping_add(1);
        let (snapshot, diagnostics) =
            Snapshot::render(next, &self.renderer, self.options, version)?;
        self.diagnostics = diagnostics;
        // A private edit can invalidate the compiler cache without changing
        // any published bytes. Avoid disclosing that edit through a reload.
        if self.snapshots.borrow().files == snapshot.files {
            return Ok(false);
        }
        // The channel is both the entire site and its reload signal. Slow
        // readers can skip versions but never observe a partially updated map.
        self.snapshots.send_replace(snapshot);
        Ok(true)
    }

    fn report_warnings(&self) {
        for diagnostic in self.diagnostics() {
            eprintln!("{diagnostic}");
        }
    }

    /// Serve until the listener fails or the caller cancels this future.
    /// Development builds run sequentially outside request handlers. A rejected
    /// rebuild is reported locally and the next poll can repair the site.
    pub async fn serve(self, listener: TcpListener) -> Result<(), Error> {
        self.report_warnings();
        let http = axum::serve(listener, self.router());
        if let Some(interval) = self.options.reload {
            tokio::select! {
                result = http => result.map_err(Error::Http),
                result = self.watch(interval) => result,
            }
        } else {
            // A standalone router can retain the rendered map without keeping
            // the source cache or renderer alive for the lifetime of the server.
            drop(self);
            http.await?;
            Ok(())
        }
    }

    async fn watch(mut self, interval: Duration) -> Result<(), Error> {
        loop {
            tokio::time::sleep(interval).await;
            let (server, result) = tokio::task::spawn_blocking(move || {
                let result = self.refresh();
                (self, result)
            })
            .await?;
            self = server;
            match result {
                Ok(true) => {
                    self.report_warnings();
                    eprintln!("Reloaded {}", self.root.display());
                }
                Ok(false) => {}
                Err(error) => eprintln!("Keeping the previous website: {error}"),
            }
        }
    }
}

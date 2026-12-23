//! Configuration, validation and complete publication for Gossypium.
//!
//! Use [`Settings::load`] with [`Overrides`] to apply the CLI's configuration
//! rules in a host application. [`Settings::compile`] is read-only and
//! [`Settings::build`] installs a new site, bundle or both.
#![forbid(unsafe_code)]

mod config;
mod publish;

use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, Result, ensure};
pub use config::{Format, Overrides, Settings};
use gossypium::{Compilation, Compiler, Files};
use gossypium_html::Renderer;
use gossypium_server::{Options, Server, check};

impl Settings {
    /// Compile without writing files. Errors and strict-mode warnings produce
    /// a failure with source positions. Other warnings stay in the result.
    pub fn compile(&self) -> Result<Compilation> {
        let compilation = Compiler::new(self.profile.clone()).compile(&self.content)?;
        check(&compilation, self.strict)?;
        Ok(compilation)
    }

    /// Build and replace an entire, dedicated output directory. A failed
    /// compilation or render leaves the previous publication intact.
    pub fn build(&self) -> Result<Compilation> {
        let compilation = self.compile()?;
        let mut files = match self.format {
            Format::Html => compilation.assets.clone(),
            Format::Bundle | Format::Both => compilation.bundle_files()?,
        };
        if self.format != Format::Bundle {
            let renderer = Renderer::new(self.theme.clone());
            let site: Files = renderer
                .render_site(&compilation.bundle, false)
                .map_err(anyhow::Error::msg)
                .context("cannot render website")?;
            files.extend(site);
        }
        publish::publish(self, &files)
            .with_context(|| format!("cannot publish to {}", self.output.display()))?;
        Ok(compilation)
    }

    /// Compile the initial website for an in-memory server, without publishing
    /// to disk. A live site polls for changes every two seconds.
    pub fn server(&self, live_reload: bool) -> Result<Server> {
        let options = Options {
            strict: self.strict,
            reload: live_reload.then_some(std::time::Duration::from_secs(2)),
        };
        Ok(Server::new(
            &self.content,
            Compiler::new(self.profile.clone()),
            Renderer::new(self.theme.clone()),
            options,
        )?)
    }
}

fn create(path: &Path, text: &str) -> Result<()> {
    let mut file =
        fs::File::create_new(path).with_context(|| format!("cannot create {}", path.display()))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

/// Create a project at the given TOML path. Never overwrite a config or add
/// examples to a pre-existing vault.
pub fn init(config: impl AsRef<Path>) -> Result<()> {
    let path = std::path::absolute(config)?;
    let parent = path
        .parent()
        .context("configuration needs a parent directory")?;
    fs::create_dir_all(parent)?;
    let content = parent.join("content");
    ensure!(
        path != content && (!content.try_exists()? || content.is_dir()),
        "{} needs to be a directory",
        content.display()
    );
    create(&path, include_str!("../starter/gossypium.toml"))?;
    match fs::create_dir(&content) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && content.is_dir() => {
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    }
    fs::create_dir(content.join("Story"))?;
    fs::create_dir(content.join("Wiki"))?;
    create(
        &content.join("Story/Welcome.md"),
        include_str!("../starter/Welcome.md"),
    )?;
    create(
        &content.join("Wiki/Lighthouse.md"),
        include_str!("../starter/Lighthouse.md"),
    )
}

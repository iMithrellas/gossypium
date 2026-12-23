use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, ValueEnum};
use gossypium::Profile;
use gossypium_html::Theme;
use serde::{Deserialize, Deserializer, de};

/// Files to generate from one successful compilation.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Static website with directory indexes and media.
    #[default]
    Html,
    /// Versioned catalog, document bodies and media.
    Bundle,
    /// Both representations, sharing one set of media.
    Both,
}

/// Explicit command-line options, also usable by applications.
#[derive(Args, Debug, Default)]
pub struct Overrides {
    /// Read this TOML file instead of looking for gossypium.toml.
    #[arg(long, global = true, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Select a named publication policy from `[profiles]`.
    #[arg(long, global = true, value_name = "NAME")]
    pub profile: Option<String>,
    /// Markdown vault directory (also GOSSYPIUM_CONTENT_DIR).
    #[arg(long, global = true, value_name = "DIR")]
    pub content: Option<PathBuf>,
    /// Dedicated publication directory. Replaced as a unit.
    #[arg(long, global = true, value_name = "DIR")]
    pub output: Option<PathBuf>,
    /// Listen address for serve, e.g. 127.0.0.1:8080.
    #[arg(long, global = true, value_name = "HOST:PORT")]
    pub addr: Option<String>,
    /// Block warnings as well as errors. Use --strict=false to allow warnings.
    #[arg(long, global = true, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    pub strict: Option<bool>,
    /// Choose the artifacts written by build.
    #[arg(long, global = true, value_enum)]
    pub format: Option<Format>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    content: Option<PathBuf>,
    output: Option<PathBuf>,
    profile: Option<String>,
    format: Option<Format>,
    addr: Option<String>,
    strict: Option<bool>,
    site: Site,
    profiles: BTreeMap<String, Named>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Named {
    content: Option<PathBuf>,
    output: Option<PathBuf>,
    format: Option<Format>,
    addr: Option<String>,
    strict: Option<bool>,
    site: Site,
    #[serde(flatten, deserialize_with = "policy")]
    policy: Profile,
}

// Feed every remaining key to the core's strict deserializer. Flattening
// Profile directly can silently drop misspelled filters before it sees them.
fn policy<'de, D: Deserializer<'de>>(input: D) -> Result<Profile, D::Error> {
    toml::Table::deserialize(input)?
        .try_into()
        .map_err(de::Error::custom)
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Site {
    title: Option<String>,
    layout: Option<String>,
    css: Option<String>,
    lore: Option<bool>,
}

impl Site {
    fn apply(self, theme: Theme) -> Theme {
        Theme {
            title: self.title.unwrap_or(theme.title),
            layout: self.layout.unwrap_or(theme.layout),
            css: self.css.unwrap_or(theme.css),
            lore: self.lore.unwrap_or(theme.lore),
        }
    }
}

/// Resolved configuration for exactly one profile. Paths are absolute.
///
/// Use [`Settings::load`] with [`Overrides`] to apply the CLI's configuration
/// rules in a host application. [`Settings::compile`] is read-only and
/// [`Settings::build`] installs a new site, bundle or both.
pub struct Settings {
    /// Source vault. Compilation never edits it.
    pub content: PathBuf,
    /// Dedicated, replaceable directory for static output.
    pub output: PathBuf,
    /// Website, bundle, or both.
    pub format: Format,
    /// Address accepted by the HTTP listener.
    pub addr: String,
    /// Treat compiler warnings as publication failures.
    pub strict: bool,
    /// Selection rules supplied to the compiler.
    pub profile: Profile,
    /// Presentation settings for the HTML renderer.
    pub theme: Theme,
    config_path: PathBuf,
}

impl Settings {
    /// Load the optional working-directory config or a required explicit file.
    /// Precedence is explicit overrides, environment, named profile, top-level
    /// TOML, then built-in defaults. TOML paths start at the config directory.
    pub fn load(options: Overrides) -> Result<Self> {
        let cwd = env::current_dir()?;
        let config_path = cwd.join(
            options
                .config
                .as_deref()
                .unwrap_or(Path::new("gossypium.toml")),
        );
        let mut config: Config = match fs::read_to_string(&config_path) {
            Ok(raw) => toml::from_str(&raw)
                .with_context(|| format!("invalid configuration in {}", config_path.display()))?,
            Err(err)
                if err.kind() == io::ErrorKind::NotFound
                    && options.config.is_none()
                    && !config_path.is_symlink() =>
            {
                Config::default()
            }
            Err(err) => {
                return Err(err).with_context(|| format!("cannot read {}", config_path.display()));
            }
        };
        let base = config_path
            .parent()
            .context("configuration needs a parent directory")?;
        let name = options
            .profile
            .or(config.profile)
            .unwrap_or_else(|| "public".into());
        let selected = match config.profiles.remove(&name) {
            Some(profile) => profile,
            None if name == "public" => Named::default(),
            None => bail!("unknown profile {name:?} in {}", config_path.display()),
        };
        let theme = selected.site.apply(config.site.apply(Theme::default()));
        ensure!(
            matches!(theme.layout.as_str(), "reader" | "wiki"),
            "unknown site layout {:?}, expected reader or wiki",
            theme.layout
        );
        let env_content = env::var_os("GOSSYPIUM_CONTENT_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let content = match options.content.or(env_content) {
            Some(dir) => cwd.join(dir),
            None => base.join(
                selected
                    .content
                    .or(config.content)
                    .unwrap_or_else(|| "content".into()),
            ),
        };
        let output = match options.output {
            Some(dir) => cwd.join(dir),
            None => base.join(
                selected
                    .output
                    .or(config.output)
                    .unwrap_or_else(|| "dist".into()),
            ),
        };
        let strict = options
            .strict
            .or_else(|| {
                env::var("GOSSYPIUM_STRICT_LINKS")
                    .ok()
                    .and_then(|value| match value.as_str() {
                        "1" | "true" => Some(true),
                        "0" | "false" => Some(false),
                        _ => None,
                    })
            })
            .or(selected.strict)
            .or(config.strict)
            .unwrap_or(false);
        let addr = options
            .addr
            .or(selected.addr)
            .or(config.addr)
            .unwrap_or_else(|| "127.0.0.1:8080".into());
        let addr = if addr.starts_with(':') {
            format!("0.0.0.0{addr}")
        } else {
            addr
        };
        Ok(Self {
            content,
            output,
            format: options
                .format
                .or(selected.format)
                .or(config.format)
                .unwrap_or_default(),
            addr,
            strict,
            profile: selected.policy,
            theme,
            config_path,
        })
    }

    pub(crate) fn config_path(&self) -> &Path {
        &self.config_path
    }
}

//! Native Bevy UI for Gossypium bundles.
//!
//! Add [`GossypiumPlugin`] after Bevy's asset plugins, and spawn a UI camera in
//! the host. The plugin owns one reader per app. [`ReaderAction`] messages are
//! shared by the default controls and hosts. [`ReaderAppExt`] binds custom
//! semantic nodes to ordinary Bevy entities, resources and observers.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use bevy_gossypium::GossypiumPlugin;
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     .add_plugins(GossypiumPlugin::new("manual/index.gossypium"))
//!     .add_systems(Startup, |mut commands: Commands| { commands.spawn(Camera2d); })
//!     .run();
//! ```
#![forbid(unsafe_code)]

#[cfg(feature = "animated-images")]
mod animation;
mod assets;
#[cfg(feature = "audio")]
mod audio;
mod controls;
mod extensions;
#[cfg(all(
    feature = "hot-reload",
    not(any(target_arch = "wasm32", target_os = "android"))
))]
mod hot_reload;
#[cfg(feature = "markdown")]
mod markdown;
mod media;
mod reader;
mod render;
mod theme;
mod ui;

use bevy::{asset::AssetPath, input::keyboard::KeyboardInput, prelude::*, ui::UiSystems};

pub use assets::{CatalogAsset, CatalogLoader, DocumentAsset, DocumentLoader, LoadError};
#[cfg(feature = "audio")]
pub use audio::ReaderAudioPlugin;
pub use controls::{ReaderButton, ReaderControls, ReaderTooltip};
pub use extensions::{Binding, BindingActivated, ReaderAppExt};
pub use gossypium;
pub use media::{LinkRequested, MediaActivated, MediaSource, ReaderMedia};
pub use reader::{Group, Reader, ReaderAction};
pub use render::{Anchor, RenderedDocument};
pub use theme::ReaderTheme;
pub use ui::{ReaderRoot, ReaderViewport};

/// Ordered `Update` sets for connecting host systems to the reader.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReaderSet {
    /// Apply a completed development build, if enabled.
    Source,
    /// Reconcile the catalog and collect input.
    Input,
    /// Resolve navigation and request the active document.
    Navigate,
    /// Update the changed parts of the UI.
    Render,
    /// Write dynamic values to the resulting entities.
    Bind,
}

/// A reusable reader. The host retains control of windows, cameras and rendering.
pub struct GossypiumPlugin {
    index: Option<AssetPath<'static>>,
    start: Option<String>,
    open: bool,
    lore: bool,
    #[cfg(feature = "markdown")]
    vault: Option<markdown::Vault>,
}

impl Default for GossypiumPlugin {
    fn default() -> Self {
        Self::new(gossypium::MANIFEST_PATH)
    }
}

impl GossypiumPlugin {
    /// An asset path, relative to the host's Bevy asset root. Named sources work too.
    pub fn new(index: impl Into<AssetPath<'static>>) -> Self {
        Self {
            index: Some(index.into()),
            start: None,
            open: true,
            lore: false,
            #[cfg(feature = "markdown")]
            vault: None,
        }
    }

    /// Compile and watch a filesystem vault without writing to it.
    #[cfg(feature = "markdown")]
    pub fn from_markdown(root: impl Into<std::path::PathBuf>, profile: gossypium::Profile) -> Self {
        Self::from_markdown_with(root, move || gossypium::Compiler::new(profile.clone()))
    }

    /// Use the same compiler configuration and syntax extensions as the host's
    /// publication pipeline. The factory runs once per app. Its compiler and
    /// incremental cache are reused across edits by the development worker.
    #[cfg(feature = "markdown")]
    pub fn from_markdown_with(
        root: impl Into<std::path::PathBuf>,
        make_compiler: impl Fn() -> gossypium::Compiler + Send + Sync + 'static,
    ) -> Self {
        Self {
            index: None,
            vault: Some(markdown::Vault {
                root: root.into(),
                make_compiler: Box::new(make_compiler),
            }),
            ..Self::default()
        }
    }

    /// Prefer this ID when opening the catalog. Falls back to the first visible entry.
    pub fn start_at(mut self, id: impl Into<String>) -> Self {
        self.start = Some(id.into());
        self
    }

    /// A closed reader loads just the manifest until first opened.
    pub fn initially_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Make lore links interactive on the first frame.
    pub fn lore(mut self, enabled: bool) -> Self {
        self.lore = enabled;
        self
    }
}

impl Plugin for GossypiumPlugin {
    fn build(&self, app: &mut App) {
        // PointerTraversal reads both ChildOf and Window, even for an
        // offscreen UI. A headless host may never have spawned a window.
        app.world_mut().register_component::<Window>();
        // A MinimalPlugins + AssetPlugin host has no renderer to install an
        // image loader. Never replace a game's existing assets or loader.
        if !app.world().contains_resource::<Assets<Image>>() {
            use bevy::image::{CompressedImageFormats, ImageLoader};
            app.init_asset::<Image>()
                .register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE));
        }
        app.init_asset::<CatalogAsset>()
            .init_asset::<DocumentAsset>()
            .init_asset_loader::<CatalogLoader>()
            .init_asset_loader::<DocumentLoader>()
            .init_resource::<ReaderTheme>()
            .init_resource::<ReaderControls>()
            .init_resource::<controls::Dragging>()
            .init_resource::<extensions::Renderers>()
            .init_resource::<media::MediaLibrary>()
            .insert_resource(Reader::new(
                self.index.clone(),
                self.start.clone(),
                self.open,
                self.lore,
            ))
            .add_message::<KeyboardInput>()
            .add_message::<ReaderAction>()
            .add_message::<LinkRequested>()
            .configure_sets(
                Update,
                (
                    ReaderSet::Source,
                    ReaderSet::Input,
                    ReaderSet::Navigate,
                    ReaderSet::Render,
                    ReaderSet::Bind,
                )
                    .chain(),
            )
            .add_systems(Startup, (assets::load_catalog, ui::mount))
            .add_systems(
                Update,
                (assets::sync_catalog, controls::keyboard)
                    .chain()
                    .in_set(ReaderSet::Input),
            )
            .add_systems(
                Update,
                (controls::apply_actions, assets::sync_document)
                    .chain()
                    .in_set(ReaderSet::Navigate),
            )
            .add_systems(
                Update,
                (ui::refresh, ui::reveal_anchor, media::image_failures)
                    .chain()
                    .in_set(ReaderSet::Render),
            )
            .add_systems(PostUpdate, ui::position.after(UiSystems::Layout))
            .add_observer(controls::click)
            .add_observer(controls::over)
            .add_observer(controls::out)
            .add_observer(controls::wheel)
            .add_observer(controls::drag)
            .add_observer(controls::end_drag)
            .add_observer(controls::cancel_drag);

        #[cfg(feature = "markdown")]
        if let Some(vault) = &self.vault {
            markdown::install(app, vault);
        }
        #[cfg(feature = "animated-images")]
        animation::install(app);
        #[cfg(all(
            feature = "hot-reload",
            not(any(target_arch = "wasm32", target_os = "android"))
        ))]
        if let Some(index) = &self.index {
            hot_reload::install(app, index);
        }
    }
}

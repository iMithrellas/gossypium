use std::{collections::BTreeMap, sync::Arc};

use bevy::{
    asset::{AssetLoadFailedEvent, AssetPath},
    ecs::system::EntityCommands,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    text::{ComputedTextBlock, InlineBox, TextLayoutInfo},
};
use gossypium::{LinkTarget, Manifest, MediaKind};

use crate::{ReaderTheme, assets::sibling};

/// An asset-server path, a development compiler output, or an external URL.
/// Remote objects are never fetched automatically.
#[derive(Clone, Debug)]
pub enum MediaSource {
    Asset(AssetPath<'static>),
    Bytes { path: String, data: Arc<[u8]> },
    Remote(String),
}

impl MediaSource {
    pub fn path(&self) -> &str {
        match self {
            Self::Asset(path) => path.path().to_str().unwrap_or_default(),
            Self::Bytes { path, .. } => path,
            Self::Remote(url) => url,
        }
    }
}

/// Attached to rendered media, including playable controls and remote objects.
/// Systems can attach a video texture or their own player on `Added<ReaderMedia>`.
#[derive(Component, Clone, Debug)]
pub struct ReaderMedia {
    pub document: String,
    pub source: MediaSource,
    pub kind: MediaKind,
    pub alt: String,
    pub title: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// True when this element shares a line with surrounding text.
    pub inline: bool,
}

impl ReaderMedia {
    /// Replace the media control with a host texture, for example a video
    /// player's output. Update the image in place for subsequent frames.
    /// The original button, tooltip, dimensions and entity are preserved.
    ///
    /// ```
    /// use bevy::prelude::*;
    /// use bevy_gossypium::{MediaActivated, gossypium::MediaKind};
    ///
    /// #[derive(Resource)]
    /// struct VideoOutput(Handle<Image>);
    ///
    /// fn play(event: On<MediaActivated>, output: Res<VideoOutput>, mut commands: Commands) {
    ///     if event.media.kind == MediaKind::Video {
    ///         event.media.show_texture(&mut commands.entity(event.entity), output.0.clone());
    ///     }
    /// }
    /// ```
    pub fn show_texture(&self, node: &mut EntityCommands<'_>, image: Handle<Image>) {
        #[cfg(feature = "animated-images")]
        node.remove::<crate::animation::Playback>();
        self.install_image(node, image);
    }

    pub(crate) fn install_image(&self, node: &mut EntityCommands<'_>, image: Handle<Image>) {
        let width = self.width.map(|value| value as f32);
        let height = self.height.map(|value| value as f32);
        if self.inline {
            node.remove::<(TextSpan, Underline)>().insert(InlineImage {
                image,
                width,
                height,
                ..default()
            });
        } else {
            node.remove::<(
                Text,
                Underline,
                TextLayout,
                ComputedTextBlock,
                TextLayoutInfo,
            )>()
            .insert((
                Node {
                    width: width.map_or(Val::Auto, Val::Px),
                    height: height.map_or(Val::Auto, Val::Px),
                    max_width: percent(100),
                    align_self: AlignSelf::FlexStart,
                    flex_shrink: 0.,
                    ..default()
                },
                ImageNode::new(image),
            ));
        }
    }

    /// Restore the clickable media label, for example when a player stops.
    pub fn show_label(&self, node: &mut EntityCommands<'_>, theme: &ReaderTheme) {
        #[cfg(feature = "animated-images")]
        node.remove::<crate::animation::Playback>();
        if self.inline {
            node.remove::<(InlineImage, InlineBox)>()
                .insert(TextSpan::new(self.label()));
        } else {
            node.remove::<ImageNode>().insert((
                Text::new(self.label()),
                Node {
                    flex_shrink: 0.,
                    ..default()
                },
            ));
        }
        node.insert((theme.body(), TextColor(theme.link), Underline));
    }

    pub(crate) fn label(&self) -> String {
        let kind = match self.kind {
            MediaKind::Image => "Image",
            MediaKind::AnimatedImage => "Animation",
            MediaKind::Audio => "Audio",
            MediaKind::Video => "Video",
        };
        let label = if self.alt.is_empty() {
            &self.title
        } else {
            &self.alt
        };
        if label.is_empty() {
            format!("[{kind}]")
        } else {
            format!("[{kind} · {label}]")
        }
    }

    pub(crate) fn image(
        &self,
        server: &AssetServer,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        if !matches!(self.kind, MediaKind::Image | MediaKind::AnimatedImage)
            || matches!(self.source, MediaSource::Remote(_))
        {
            return None;
        }
        let ext = self.source.path().rsplit_once('.')?.1;
        ImageType::Extension(ext).to_image_format().ok()?;
        match &self.source {
            MediaSource::Asset(path) => Some(server.load(path.clone())),
            MediaSource::Bytes { data, .. } => Image::from_buffer(
                data,
                ImageType::Extension(ext),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::default(),
                default(),
            )
            .ok()
            .map(|image| images.add(image)),
            MediaSource::Remote(_) => None,
        }
    }
}

/// A host can start, pause or replace its player in this observer.
#[derive(EntityEvent, Debug, Clone)]
pub struct MediaActivated {
    pub entity: Entity,
    pub media: ReaderMedia,
}

/// An external hyperlink or attachment was followed. The host decides whether
/// to open it. For an attachment, `asset` is resolved relative to the catalog.
#[derive(Message, Clone, Debug)]
pub struct LinkRequested {
    pub target: LinkTarget,
    pub asset: Option<MediaSource>,
}

#[derive(Resource, Default)]
pub(crate) struct MediaLibrary {
    pub raw: BTreeMap<String, Arc<[u8]>>,
}

impl MediaLibrary {
    pub fn resolve(
        &self,
        index: Option<&AssetPath<'static>>,
        catalog: &Manifest,
        source: &str,
    ) -> Option<MediaSource> {
        if !catalog.assets.contains_key(source) {
            let (scheme, _) = source.split_once("://")?;
            return (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
                .then(|| MediaSource::Remote(source.into()));
        }
        if let Some(index) = index {
            return Some(MediaSource::Asset(sibling(index, source)));
        }
        self.raw.get(source).map(|data| MediaSource::Bytes {
            path: source.into(),
            data: data.clone(),
        })
    }
}

pub(crate) fn image_failures(
    mut commands: Commands,
    mut failures: MessageReader<AssetLoadFailedEvent<Image>>,
    media: Query<(
        Entity,
        &ReaderMedia,
        Option<&InlineImage>,
        Option<&ImageNode>,
    )>,
    theme: Res<ReaderTheme>,
) {
    for failure in failures.read() {
        for (entity, source, inline, block) in &media {
            if inline.is_some_and(|image| image.image.id() == failure.id)
                || block.is_some_and(|image| image.image.id() == failure.id)
            {
                source.show_label(&mut commands.entity(entity), &theme);
            }
        }
    }
}

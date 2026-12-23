//! Per-instance clocks for shared, lazily decoded GIF and APNG assets.
//! Only the image handle changes on a frame transition.
use std::{io::Cursor, time::Duration};

use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader as AssetReader},
    image::TRANSPARENT_IMAGE_HANDLE,
    prelude::*,
    reflect::TypePath,
};
use gossypium::MediaKind;
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, Limits,
    codecs::{gif::GifDecoder, png::PngDecoder},
    metadata::LoopCount,
};

use crate::{MediaActivated, MediaSource, Reader, ReaderMedia, ReaderSet, ReaderTheme};

// Keep a malformed file from turning a single panel into an unbounded allocation.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FRAMES: usize = 1024;

#[derive(Debug, thiserror::Error)]
enum DecodeError {
    #[error(transparent)]
    Read(#[from] std::io::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error("expected a GIF or animated PNG with at least one frame")]
    Format,
    #[error("animation exceeds 1024 frames or 64 MiB of decoded pixels")]
    Size,
}

#[derive(Asset, TypePath)]
struct Sequence {
    frames: Vec<(Duration, Handle<Image>)>,
    duration: Duration,
    loops: LoopCount,
}

impl Sequence {
    fn at(&self, elapsed: Duration) -> &Handle<Image> {
        let duration = self.duration.as_nanos();
        if let LoopCount::Finite(count) = self.loops
            && elapsed.as_nanos() / duration >= u128::from(count.get())
        {
            return &self.frames[self.frames.len() - 1].1;
        }
        let offset = elapsed.as_nanos() % duration;
        let index = self
            .frames
            .partition_point(|(end, _)| end.as_nanos() <= offset);
        &self.frames[index].1
    }
}

fn decode(
    bytes: &[u8],
    mut store: impl FnMut(usize, Image) -> Handle<Image>,
) -> Result<Sequence, DecodeError> {
    let source = Cursor::new(bytes);
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_BYTES);
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    let (loops, frames) = match image::guess_format(bytes)? {
        ImageFormat::Gif => {
            let mut gif = GifDecoder::new(source)?;
            gif.set_limits(limits)?;
            (gif.loop_count(), gif.into_frames())
        }
        ImageFormat::Png => {
            let mut png = PngDecoder::new(source)?;
            png.set_limits(limits)?;
            let apng = png.apng()?;
            (apng.loop_count(), apng.into_frames())
        }
        _ => return Err(DecodeError::Format),
    };
    let mut sequence = Sequence {
        frames: vec![],
        duration: Duration::ZERO,
        loops,
    };
    let mut size = 0;
    for (index, frame) in frames.enumerate() {
        let frame = frame?;
        size += frame.buffer().len() as u64;
        if index >= MAX_FRAMES || size > MAX_BYTES {
            return Err(DecodeError::Size);
        }
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = f64::from(num) / f64::from(den.max(1));
        sequence.duration += Duration::from_secs_f64(ms.max(10.) / 1000.);
        let image = Image::from_dynamic(
            DynamicImage::ImageRgba8(frame.into_buffer()),
            true,
            default(),
        );
        sequence
            .frames
            .push((sequence.duration, store(index, image)));
    }
    if sequence.frames.is_empty() {
        return Err(DecodeError::Format);
    }
    Ok(sequence)
}

// This loader is selected by asset type only. It never takes over a host's
// untyped image loads or the normal Image loader for a file extension.
#[derive(Default, TypePath)]
struct SequenceLoader;

impl AssetLoader for SequenceLoader {
    type Asset = Sequence;
    type Settings = ();
    type Error = DecodeError;

    async fn load(
        &self,
        reader: &mut dyn AssetReader,
        _: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<Sequence, DecodeError> {
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes).await?;
        decode(&bytes, |n, image| {
            context.add_labeled_asset(format!("frame-{n}"), image)
        })
    }
}

#[derive(Component)]
pub(crate) struct Playback {
    asset: Handle<Sequence>,
    elapsed: Duration,
    paused: bool,
}

pub(crate) fn install(app: &mut App) {
    app.init_asset::<Sequence>()
        .init_asset_loader::<SequenceLoader>()
        .add_systems(
            Update,
            tick.in_set(ReaderSet::Bind)
                .run_if(|reader: Res<Reader>| reader.is_open()),
        )
        .add_observer(toggle);
}

pub(crate) fn start(
    commands: &mut Commands,
    entity: Entity,
    server: &AssetServer,
    media: &ReaderMedia,
) -> Option<Handle<Image>> {
    if media.kind != MediaKind::AnimatedImage {
        return None;
    }
    let asset = match &media.source {
        MediaSource::Asset(path) => server.load(path.clone()),
        MediaSource::Bytes { data, .. } => {
            let data = data.clone();
            let assets = server.clone();
            server.add_async(async move { decode(&data, |_, frame| assets.add(frame)) })
        }
        MediaSource::Remote(_) => return None,
    };
    commands.entity(entity).insert(Playback {
        asset,
        elapsed: Duration::ZERO,
        paused: false,
    });
    Some(TRANSPARENT_IMAGE_HANDLE)
}

fn toggle(event: On<MediaActivated>, mut players: Query<&mut Playback>) {
    if let Ok(mut player) = players.get_mut(event.entity) {
        player.paused = !player.paused;
    }
}

fn tick(
    mut commands: Commands,
    time: Res<Time<Real>>,
    server: Res<AssetServer>,
    frames: Res<Assets<Sequence>>,
    theme: Res<ReaderTheme>,
    mut players: Query<(Entity, &mut Playback)>,
    mut nodes: Query<(
        &ReaderMedia,
        Option<&mut InlineImage>,
        Option<&mut ImageNode>,
    )>,
) {
    for (entity, mut player) in &mut players {
        let Ok((media, inline, block)) = nodes.get_mut(entity) else {
            continue;
        };
        let Some(sequence) = frames.get(&player.asset) else {
            if server.load_state(&player.asset).is_failed() {
                media.show_label(&mut commands.entity(entity), &theme);
            }
            continue;
        };
        let image = sequence.at(player.elapsed);
        if let Some(mut span) = inline
            && span.image != *image
        {
            span.image = image.clone();
        }
        if let Some(mut block) = block
            && block.image != *image
        {
            block.image = image.clone();
        }
        if !player.paused {
            player.elapsed += time.delta();
        }
    }
}

//! Opt-in support for game-local audio. A player lives on the media entity
//! and is dropped along with the page. A second activation stops playback.
use std::io::Cursor;

use bevy::{audio::Decodable, prelude::*};
use gossypium::MediaKind;

use crate::{MediaActivated, MediaSource, Reader, ReaderSet, ReaderTooltip};

/// Add after Bevy's audio plugin and [`GossypiumPlugin`](crate::GossypiumPlugin)
/// to play local WAV, Vorbis, MP3 and FLAC attachments on activation.
/// Remote media and other codecs remain under the control of the host.
pub struct ReaderAudioPlugin;

impl Plugin for ReaderAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(activate)
            .add_systems(Update, (start, stop_when_closed).in_set(ReaderSet::Bind));
    }
}

#[derive(Component)]
struct Pending(Handle<AudioSource>);

// Do not stop a game's own player on unrelated or remote media.
#[derive(Component)]
struct ReaderClip;

type ActiveAudio = Or<(With<Pending>, (With<ReaderClip>, With<AudioPlayer>))>;
type Playback = (
    Pending,
    ReaderClip,
    AudioPlayer,
    AudioSink,
    PlaybackSettings,
);

fn stop_when_closed(
    reader: Res<Reader>,
    mut commands: Commands,
    players: Query<Entity, ActiveAudio>,
) {
    if !reader.is_open() {
        for entity in &players {
            commands.entity(entity).remove::<Playback>();
        }
    }
}

fn activate(
    event: On<MediaActivated>,
    mut commands: Commands,
    server: Res<AssetServer>,
    active: Query<(), ActiveAudio>,
) {
    if event.media.kind != MediaKind::Audio {
        return;
    }
    let Ok(mut entity) = commands.get_entity(event.entity) else {
        return;
    };
    if active.contains(event.entity) {
        entity.remove::<Playback>();
        return;
    }
    let Some((_, ext)) = event.media.source.path().rsplit_once('.') else {
        return;
    };
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "wav" | "flac" | "mp3" | "ogg" | "oga"
    ) {
        return;
    }
    let source = match &event.media.source {
        MediaSource::Asset(path) => server.load(path.clone()),
        MediaSource::Bytes { data, .. } => server.add(AudioSource {
            bytes: data.clone(),
        }),
        MediaSource::Remote(_) => return,
    };
    entity.insert(Pending(source));
}

fn start(
    reader: Res<Reader>,
    mut commands: Commands,
    server: Res<AssetServer>,
    sources: Res<Assets<AudioSource>>,
    pending: Query<(Entity, &Pending)>,
) {
    if !reader.is_open() {
        return;
    }
    for (entity, pending) in &pending {
        let playable = match sources.get(&pending.0) {
            // Bevy's AudioSource::decoder assumes valid input. Probe the
            // format first so an unsupported or damaged clip stays a control.
            Some(source) => <AudioSource as Decodable>::Decoder::builder()
                .with_byte_len(source.bytes.len() as u64)
                .with_data(Cursor::new(source.clone()))
                .build()
                .is_ok(),
            None if server.load_state(&pending.0).is_failed() => false,
            None => continue,
        };
        let mut entity = commands.entity(entity);
        entity.remove::<Pending>();
        if playable {
            entity.insert((
                ReaderClip,
                AudioPlayer::new(pending.0.clone()),
                PlaybackSettings::REMOVE,
            ));
        } else {
            entity.insert(ReaderTooltip("Audio unavailable or unsupported".into()));
        }
    }
}

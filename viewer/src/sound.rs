//! Sound effects, noises of the level and music.

use crate::library::{find_file, open_archive};
use crate::render::{Camera, Point, dot, subtract};
use crate::scene::Places;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::script::Script;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::fs::File;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

/// Sounds at this distance have half their volume.
const HALF_DISTANCE: f32 = 450.0;
const SILENCE: f32 = 0.02;
const NOISE_VOLUME: f32 = 0.5;
const MUSIC_VOLUME: f32 = 0.35;
/// The track the original plays for the first type of region.
const MUSIC: &str = "Track05.ogg";

pub struct Speaker {
    stream: OutputStream,
    archive: Archive,
    /// By their numbers in the script.
    effects: Vec<Option<Arc<[u8]>>>,
    noises: Vec<(Sink, Point)>,
    music: Option<Sink>,
}

impl Speaker {
    pub fn open(game: &Path, script: &Script) -> Result<Self> {
        let mut stream = OutputStreamBuilder::open_default_stream().context("no sound output")?;
        stream.log_on_drop(false);
        let archive = open_archive(game, "WSOUND.LIB")?;
        let read =
            |name: &Option<String>| name.as_ref().map(|name| wave(&archive, name)).transpose();
        let effects = script.sounds.iter().map(read).collect::<Result<_>>()?;
        let mut speaker = Self { stream, archive, effects, noises: Vec::new(), music: None };
        speaker.start_music(game)?;
        Ok(speaker)
    }

    /// The disc version of the game has no files for music.
    fn start_music(&mut self, game: &Path) -> Result<()> {
        let Some(folder) = find_file(game, "MUSIC")? else { return Ok(()) };
        let Some(path) = find_file(&folder, MUSIC)? else { return Ok(()) };
        let name = || path.display().to_string();
        let file = File::open(&path).with_context(name)?;
        let sink = Sink::connect_new(self.stream.mixer());
        sink.set_volume(MUSIC_VOLUME);
        sink.append(Decoder::new_looped(std::io::BufReader::new(file)).with_context(name)?);
        self.music = Some(sink);
        Ok(())
    }

    pub fn toggle_music(&self) {
        if let Some(music) = &self.music {
            if music.is_paused() { music.play() } else { music.pause() }
        }
    }

    pub fn play(&self, sound: usize, place: Option<Point>, camera: &Camera) -> Result<()> {
        let volume = place.map_or(1.0, |place| volume(place, camera));
        let Some(Some(data)) = self.effects.get(sound) else { return Ok(()) };
        if volume > SILENCE {
            let sound = Decoder::new(Cursor::new(Arc::clone(data)))
                .with_context(|| format!("sound {sound}"))?;
            self.stream.mixer().add(sound.amplify(volume));
        }
        Ok(())
    }

    /// Starts the noises of a level, which never end.
    pub fn enter(&mut self, places: &Places) -> Result<()> {
        self.noises.clear();
        for &(number, place) in &places.noises {
            let name = format!("BS{number}.WAV");
            let data = wave(&self.archive, &name)?;
            let sink = Sink::connect_new(self.stream.mixer());
            sink.set_volume(0.0);
            sink.append(Decoder::new_looped(Cursor::new(data)).with_context(|| name)?);
            self.noises.push((sink, place));
        }
        Ok(())
    }

    pub fn listen(&self, camera: &Camera) {
        for (sink, place) in &self.noises {
            let volume = volume(*place, camera);
            sink.set_volume(if volume > SILENCE { volume * NOISE_VOLUME } else { 0.0 });
        }
    }
}

fn wave(archive: &Archive, name: &str) -> Result<Arc<[u8]>> {
    let entry = archive.find(name).with_context(|| format!("no sound {name}"))?;
    Ok(archive.read(entry)?.into())
}

fn volume(place: Point, camera: &Camera) -> f32 {
    let away = subtract(place, camera.position);
    1.0 / (1.0 + dot(away, away) / (HALF_DISTANCE * HALF_DISTANCE))
}

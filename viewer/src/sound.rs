//! Sound effects, noises of the level and music.

use crate::film;
use crate::game::Tone;
use crate::library::{find_file, open_archive};
use crate::render::{Camera, Point, dot, subtract};
use crate::scene::Places;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::script::Script;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Sounds at this distance have half their volume.
const HALF_DISTANCE: f32 = 450.0;
const SILENCE: f32 = 0.02;
const NOISE_VOLUME: f32 = 0.5;
const MUSIC_VOLUME: f32 = 0.35;
/// How long one track takes to fade into another.
const FADE_TIME: f32 = 1.5;

/// By sector, as in the original.
const SPACE: [&str; 6] =
    ["Track05.ogg", "Track03.ogg", "Track02.ogg", "Track07.ogg", "Track06.ogg", "Track04.ogg"];

/// The file of a track; `docs/music.md` says why these.
fn track(tone: Tone) -> Option<&'static str> {
    Some(match tone {
        Tone::Film => return None,
        Tone::Calm => "Track05.ogg",
        Tone::Fight => "Track06.ogg",
        Tone::Cleared => "Track03.ogg",
        Tone::Dead => "Track07.ogg",
        Tone::Space(sector) => SPACE[usize::from(sector) % SPACE.len()],
    })
}

pub struct Speaker {
    stream: OutputStream,
    archive: Archive,
    /// By their numbers in the script.
    effects: Vec<Option<Arc<[u8]>>>,
    noises: Vec<(Sink, Point)>,
    /// The sound of a film.
    film: Option<Sink>,
    space: Archive,
    /// What the computer of the ship says; only some editions have it.
    voices: Option<Archive>,
    /// Sounds of the space game that were played so far.
    known: HashMap<&'static str, Arc<[u8]>>,
    /// Nothing if the game has no files for music, as the version on a disc.
    music: Option<Music>,
    /// Set by the player, from 0 to 1.
    pub music_level: f32,
    pub sound_level: f32,
}

struct Music {
    folder: PathBuf,
    /// Those played so far, by their files, and how loud they are, from 0 to 1.
    tracks: Vec<(&'static str, Sink, f32)>,
}

impl Music {
    /// Fades towards the track for a tone. The others keep their place.
    fn follow(
        &mut self,
        stream: &OutputStream,
        tone: Tone,
        level: f32,
        seconds: f32,
    ) -> Result<()> {
        let wanted = track(tone).filter(|_| level > 0.0);
        if let Some(wanted) = wanted
            && self.tracks.iter().all(|(name, ..)| *name != wanted)
        {
            let sink = Sink::connect_new(stream.mixer());
            sink.set_volume(0.0);
            // Without the file there is silence, and no second try.
            if let Some(path) = find_file(&self.folder, wanted)? {
                let name = || path.display().to_string();
                let file = File::open(&path).with_context(name)?;
                sink.append(Decoder::new_looped(BufReader::new(file)).with_context(name)?);
            }
            self.tracks.push((wanted, sink, 0.0));
        }
        for (name, sink, volume) in &mut self.tracks {
            *volume = fade(*volume, wanted == Some(*name), seconds);
            sink.set_volume(*volume * MUSIC_VOLUME * level);
            if *volume > 0.0 { sink.play() } else { sink.pause() }
        }
        Ok(())
    }
}

/// The volume of a track that was wanted, or not, for some more seconds.
fn fade(volume: f32, wanted: bool, seconds: f32) -> f32 {
    let change = seconds / FADE_TIME;
    (if wanted { volume + change } else { volume - change }).clamp(0.0, 1.0)
}

impl Speaker {
    pub fn open(game: &Path, script: &Script) -> Result<Self> {
        let mut stream = OutputStreamBuilder::open_default_stream().context("no sound output")?;
        stream.log_on_drop(false);
        let archive = open_archive(game, "WSOUND.LIB")?;
        let read =
            |name: &Option<String>| name.as_ref().map(|name| wave(&archive, name)).transpose();
        let effects = script.sounds.iter().map(read).collect::<Result<_>>()?;
        let folder = find_file(game, "MUSIC")?;
        let music = folder.map(|folder| Music { folder, tracks: Vec::new() });
        let space = open_archive(game, "SPWAV.LIB")?;
        let voices = "SPVOICE.LIB";
        let voices = find_file(game, voices)?.map(|_| open_archive(game, voices)).transpose()?;
        let (noises, known) = (Vec::new(), HashMap::new());
        Ok(Self {
            stream,
            archive,
            effects,
            noises,
            film: None,
            space,
            voices,
            known,
            music,
            music_level: 1.0,
            sound_level: 1.0,
        })
    }

    pub fn play_music(&mut self, tone: Tone, seconds: f32) -> Result<()> {
        let Some(music) = &mut self.music else { return Ok(()) };
        music.follow(&self.stream, tone, self.music_level, seconds)
    }

    pub fn play(&self, sound: usize, place: Option<Point>, camera: &Camera) -> Result<()> {
        let volume = place.map_or(1.0, |place| volume(place, camera));
        let Some(Some(data)) = self.effects.get(sound) else { return Ok(()) };
        if volume > SILENCE {
            let sound = Decoder::new(Cursor::new(Arc::clone(data)))
                .with_context(|| format!("sound {sound}"))?;
            self.stream.mixer().add(sound.amplify(volume * self.sound_level));
        }
        Ok(())
    }

    pub fn play_in_space(&mut self, name: &'static str, volume: f32) -> Result<()> {
        if !self.known.contains_key(name) {
            let archive =
                if name.starts_with("VOICE") { self.voices.as_ref() } else { Some(&self.space) };
            let Some(archive) = archive else { return Ok(()) };
            self.known.insert(name, wave(archive, name)?);
        }
        let data = Arc::clone(&self.known[name]);
        let sound = Decoder::new(Cursor::new(data)).with_context(|| name)?;
        self.stream.mixer().add(sound.amplify(volume * self.sound_level));
        Ok(())
    }

    pub fn start_film(&mut self, sound: film::Sound) {
        let sink = Sink::connect_new(self.stream.mixer());
        sink.append(SamplesBuffer::new(sound.channels, sound.rate, sound.samples));
        self.film = Some(sink);
    }

    pub fn pause_film(&self, paused: bool) {
        if let Some(sink) = &self.film {
            sink.set_volume(self.sound_level);
            if paused { sink.pause() } else { sink.play() }
        }
    }

    pub fn stop_film(&mut self) {
        self.film = None;
    }

    /// Stops the noises of a level.
    pub fn leave(&mut self) {
        self.noises.clear();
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
            sink.set_volume(if volume > SILENCE {
                volume * NOISE_VOLUME * self.sound_level
            } else {
                0.0
            });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_fade_over() {
        let mut volumes = [1.0, 0.0];
        for _ in 0..15 {
            volumes = [fade(volumes[0], false, 0.05), fade(volumes[1], true, 0.05)];
        }
        assert!(volumes.iter().all(|volume| (volume - 0.5).abs() < 0.01), "{volumes:?}");
        assert!(fade(0.1, false, 1.0).abs() < 1e-6 && (fade(0.9, true, 1.0) - 1.0).abs() < 1e-6);
    }
}

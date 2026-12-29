//! Films being shown, on the whole screen or in the window of the cockpit.

use crate::hud::{SCREEN, scaled};
use crate::library::find_file;
use crate::render::Frame;
use anyhow::{Context, Result, ensure};
use parkan_formats::film::Film;
use parkan_formats::indeo3::Decoder;
use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

/// The only codec there is a decoder for; two of the films with subtitles and
/// two of the introduction have another.
const CODEC: &[u8; 4] = b"iv32";
/// Where the window of the cockpit begins. Films for it are lower than others.
const WINDOW: usize = 62;

pub struct Sound {
    pub channels: u16,
    pub rate: u32,
    pub samples: Vec<f32>,
}

struct Reel {
    film: Film<BufReader<File>>,
    decoder: Decoder,
    /// How many pictures were decoded; each needs the one before.
    decoded: usize,
    colors: Vec<u32>,
    seconds: f32,
}

impl Reel {
    /// Nothing if this kind of film cannot be shown.
    fn open(path: &Path) -> Result<Option<Self>> {
        let film = Film::open(BufReader::new(File::open(path)?))?;
        if film.codec != *CODEC {
            return Ok(None);
        }
        ensure!(film.width == SCREEN[0] && film.height <= SCREEN[1], "a film of unknown size");
        let decoder = Decoder::new(film.width, film.height)?;
        let mut reel = Self { film, decoder, decoded: 0, colors: Vec::new(), seconds: 0.0 };
        reel.advance(0.0)?;
        Ok(Some(reel))
    }

    /// Returns whether it goes on.
    fn advance(&mut self, seconds: f32) -> Result<bool> {
        self.seconds += seconds;
        let number = (self.seconds * 1000.0 / self.film.pause as f32) as usize;
        let end = self.film.len().min(number + 1);
        if self.decoded < end {
            for i in self.decoded..end {
                self.decoder
                    .decode(&self.film.picture(i)?)
                    .with_context(|| format!("picture {i}"))?;
            }
            self.decoded = end;
            let color = |[r, g, b]: [u8; 3]| u32::from_be_bytes([0, r, g, b]);
            self.colors = self.decoder.colors().into_iter().map(color).collect();
        }
        Ok(number < self.film.len())
    }
}

/// Films that follow one another.
pub struct Projector {
    folder: PathBuf,
    waiting: VecDeque<String>,
    reel: Option<Reel>,
    sound: Option<Sound>,
}

impl Projector {
    pub fn new(game: &Path) -> Self {
        let folder = game.to_owned();
        Self { folder, waiting: VecDeque::new(), reel: None, sound: None }
    }

    pub fn is_showing(&self) -> bool {
        self.reel.is_some()
    }

    /// Whether the cockpit is around the film.
    pub fn is_in_cockpit(&self) -> bool {
        self.reel.as_ref().is_some_and(|reel| reel.film.height < SCREEN[1])
    }

    pub fn show(&mut self, names: impl IntoIterator<Item = String>) {
        self.waiting.extend(names);
        if self.reel.is_none() {
            self.next();
        }
    }

    /// Leaves out the rest of the films, too.
    pub fn stop(&mut self) {
        self.waiting.clear();
        (self.reel, self.sound) = (None, None);
    }

    /// The sound of a film that has just begun.
    pub fn take_sound(&mut self) -> Option<Sound> {
        self.sound.take()
    }

    pub fn advance(&mut self, seconds: f32) {
        let Some(reel) = &mut self.reel else { return };
        let goes_on = reel.advance(seconds).unwrap_or_else(|error| {
            eprintln!("film: {error:#}");
            false
        });
        if !goes_on {
            self.next();
        }
    }

    /// A film that is missing or damaged is no reason to stop playing.
    fn next(&mut self) {
        (self.reel, self.sound) = (None, None);
        while self.reel.is_none()
            && let Some(name) = self.waiting.pop_front()
        {
            if let Err(error) = self.open(&name) {
                eprintln!("{name}: {error:#}");
            }
        }
    }

    fn open(&mut self, name: &str) -> Result<()> {
        let folder = find_file(&self.folder, "MUSIC")?.context("no folder MUSIC")?;
        let path = find_file(&folder, name)?.context("not there")?;
        let Some(mut reel) = Reel::open(&path)? else { return Ok(()) };
        let samples = reel.film.sound()?.into_iter();
        self.sound = Some(Sound {
            channels: reel.film.channels,
            rate: reel.film.rate,
            samples: samples.map(|sample| f32::from(sample) / 32768.0).collect(),
        });
        self.reel = Some(reel);
        Ok(())
    }

    pub fn draw(&self, frame: &mut Frame) {
        let Some(reel) = &self.reel else { return };
        let top = if self.is_in_cockpit() { WINDOW } else { 0 };
        let width = frame.width;
        let columns: Vec<_> = (0..SCREEN[0]).map(|x| scaled(x, width, 0)).collect();
        frame.pixels.fill(0);
        for (y, colors) in reel.colors.as_chunks::<{ SCREEN[0] }>().0.iter().enumerate() {
            let rows = scaled(top + y, frame.height, 1);
            for (&color, column) in colors.iter().zip(&columns) {
                for y in rows.clone() {
                    frame.pixels[y * width..][column.clone()].fill(color);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_films_are_left_out() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut projector = Projector::new(folder.path());
        projector.show(["LAND01.NAV".to_owned()]);
        assert!(!projector.is_showing());
        let music = folder.path().join("music");
        std::fs::create_dir(&music)?;
        std::fs::write(music.join("land01.nav"), b"Navi")?;
        projector.show(["LAND01.NAV".to_owned(), "LAND02.NAV".to_owned()]);
        assert!(!projector.is_showing() && projector.take_sound().is_none());
        Ok(())
    }
}

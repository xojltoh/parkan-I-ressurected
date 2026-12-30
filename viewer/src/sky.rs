//! What is seen through the windows of a ship.

use crate::library::{frames, open_archive};
use crate::render::{Frame, Point, Space, Window, cross, dot, subtract};
use crate::scene::{Surface, Texture, Vertex, texel_density};
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::image::{self, Palette};
use parkan_formats::model::Model;
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::StarMap;
use parkan_space::class::{CLASSES, MISSILES};
use parkan_space::flight::{Body, BodyKind, Event, Flight};
use parkan_space::random::Random;
use parkan_space::vector::{self, Frame as Axes, Vector, across, scale, unit};
use std::collections::HashMap;
use std::f64::consts::FRAC_1_SQRT_2;
use std::path::Path;

/// Pictures of planets, each from six sides; moons come after.
const PLANETS: usize = 32;
const MOONS: usize = 20;
const SIDES: usize = 6;
/// How models are numbered: a mine, missiles, a capsule, ships.
const MINE: usize = 0;
const MISSILE: usize = 1;
const CAPSULE: usize = 3;
const SHIP: usize = 4;
const MODELS: usize = SHIP + CLASSES.len();
/// Models are this large from the middle on.
const MODEL_SIZE: f64 = 128.0;
const STAR_FRAMES: usize = 4;
const STAR_KINDS: usize = 5;
const EXPLOSION: usize = 15;
const SPARK: usize = 13;
const GUNS: usize = 4;
const SHOT_SIZE: f64 = 7.0;
/// Light on the side of ships that is turned away from the star.
const SHADE: f32 = 0.35;
/// Part of the names of pictures of flames behind engines.
const FLAME: &str = "_FLM";
/// Ticks for each picture of what moves on ships.
const FLICKER: u64 = 2;
const FAINT_DOTS: usize = 1500;
/// The middle of the window, of the height of the screen.
const MIDDLE: f32 = crate::bearings::MIDDLE[1] as f32 / 480.0;

pub struct Sky {
    textures: Vec<Texture>,
    models: Vec<Shape>,
    /// Numbers of first pictures.
    stars: usize,
    guns: usize,
    explosion: usize,
    spark: usize,
    /// The first of the sides of a planet; loaded when they are needed.
    bodies: HashMap<usize, usize>,
    archive: Archive,
    palette: Palette,
    flashes: Vec<Flash>,
    dots: Vec<(Point, u32)>,
    /// The system the dots are seen from.
    system: Option<usize>,
}

/// An explosion, which is over when all its pictures were shown.
struct Flash {
    place: Vector,
    size: f64,
    start: u64,
    first: usize,
    length: usize,
}

/// The first axis is ahead, the second to the right, the third up.
struct Shape {
    faces: Vec<ShapeFace>,
}

struct ShapeFace {
    corners: [Vertex; 3],
    /// The first of its pictures.
    texture: usize,
    frames: usize,
    texel_density: f32,
    is_flame: bool,
}

impl Sky {
    pub fn open(game: &Path) -> Result<Self> {
        let archive = open_archive(game, "SPACE.LIB")?;
        let entry = archive.find("P.COL").context("no P.COL in SPACE.LIB")?;
        let palette = Palette::parse(&archive.read(entry)?)?;
        let mut sky = Self {
            textures: Vec::new(),
            models: Vec::new(),
            stars: 0,
            guns: 0,
            explosion: 0,
            spark: 0,
            bodies: HashMap::new(),
            archive,
            palette,
            flashes: Vec::new(),
            dots: Vec::new(),
            system: None,
        };
        sky.stars = sky.sprites("STAR", STAR_FRAMES * STAR_KINDS)?;
        sky.guns = sky.sprites("GUN", GUNS)?;
        sky.explosion = sky.sprites("EXPNEW", EXPLOSION)?;
        sky.spark = sky.sprites("SPLASH", SPARK)?;
        sky.load_models(game)?;
        Ok(sky)
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Returns the number of the first one.
    fn sprites(&mut self, name: &str, count: usize) -> Result<usize> {
        let first = self.textures.len();
        for i in 1..=count {
            let name = format!("{name}{i:02}.NGB");
            let sprite = crate::hud::sprite(&self.archive, &name)?;
            self.textures.push(picture(&sprite, &self.palette));
        }
        Ok(first)
    }

    fn load_models(&mut self, game: &Path) -> Result<()> {
        let models = open_archive(game, "SP3DOB.LIB")?;
        let pictures = open_archive(game, "SP3DTEXT.LIB")?;
        let mut known: HashMap<String, usize> = HashMap::new();
        for number in 0..MODELS {
            let name = format!("SP3DOB{number:02}.3D");
            let entry = models.find(&name).with_context(|| format!("no model {name}"))?;
            let model = Model::parse(&models.read(entry)?).with_context(|| name.clone())?;
            for face in &model.faces {
                if !known.contains_key(&face.texture) {
                    let first = self.textures.len();
                    let black = face.texture.contains(FLAME).then_some(0);
                    for name in frames(&face.texture) {
                        let entry =
                            pictures.find(&name).with_context(|| format!("no picture {name}"))?;
                        let texture = Texture::parse(&pictures.read(entry)?, &self.palette, black);
                        self.textures.push(texture.with_context(|| name.clone())?);
                    }
                    self.textures[first].frames = self.textures.len() - first;
                    known.insert(face.texture.clone(), first);
                }
            }
            self.models.push(Shape::new(&model, &known, &self.textures));
        }
        Ok(())
    }

    /// Gets ready for a system, unless it is already.
    pub fn enter(&mut self, map: &StarMap, flight: &Flight) -> Result<()> {
        for body in &flight.bodies {
            if body.kind != BodyKind::Star {
                self.load_body(body.picture.into())?;
            }
        }
        if self.system != Some(flight.system) {
            self.system = Some(flight.system);
            self.flashes.clear();
            self.dots = dots(map, flight.system);
        }
        Ok(())
    }

    fn load_body(&mut self, number: usize) -> Result<()> {
        if self.bodies.contains_key(&number) {
            return Ok(());
        }
        let first = self.textures.len();
        for side in 1..=SIDES {
            let name = if number < PLANETS {
                file_name("PLANE", number * SIDES + side)
            } else if number < PLANETS + MOONS {
                file_name("SATEL", (number - PLANETS) * SIDES + side)
            } else {
                // Stations.
                format!("BASE{:02}.DIB", (number - PLANETS - MOONS) * SIDES + side)
            };
            let entry = self.archive.find(&name).with_context(|| format!("no picture {name}"))?;
            let image =
                image::parse_bitmap(&self.archive.read(entry)?).with_context(|| name.clone())?;
            let inside = inside(image.width, &image.pixels);
            let color = |(&index, inside): (&u8, bool)| inside.then(|| self.palette.color(index));
            let pixels = image.pixels.iter().zip(inside).map(color).collect();
            self.textures.push(Texture::new(image.width, image.height, pixels));
        }
        self.bodies.insert(number, first);
        Ok(())
    }

    /// Shows what happened.
    pub fn follow(&mut self, flight: &Flight) {
        let now = flight.tick;
        self.flashes.retain(|flash| now < flash.start + flash.length as u64);
        for event in &flight.events {
            let (place, size, first, length) = match *event {
                Event::Explosion(place, size, _) | Event::Flash(place, size) => {
                    (place, size, self.explosion, EXPLOSION)
                }
                Event::Spark(place) => (place, 12.0, self.spark, SPARK),
                _ => continue,
            };
            self.flashes.push(Flash { place, size, start: now, first, length });
        }
    }

    /// `back` looks out of the rear window.
    pub fn draw(&self, frame: &mut Frame, flight: &Flight, back: bool) {
        let axes = flight.player.frame;
        let sides = if back { [-1.0, 1.0, -1.0] } else { [1.0; 3] };
        let axes = [axes.right, axes.down, axes.ahead];
        let window = Window {
            axes: std::array::from_fn(|i| near(scale(axes[i], sides[i]))),
            middle: MIDDLE,
        };
        frame.draw_space(&self.space(flight), &self.textures, &window);
    }

    fn space(&self, flight: &Flight) -> Space {
        let eye = flight.player.position;
        let away = |place: Vector| vector::subtract(place, eye);
        let mut space = Space { dots: self.dots.clone(), ..Space::default() };
        for body in &flight.bodies {
            space.solid.extend(self.body(body, away(body.position), flight.tick));
        }
        // The star is where all directions begin.
        let mut place = |model: usize, position: Vector, axes: Axes, size: f64| {
            let sun = near(unit(scale(position, -1.0)));
            self.models[model].place(
                &mut space,
                near(away(position)),
                axes,
                size,
                sun,
                flight.tick,
            );
        };
        for ship in flight.ships.values() {
            place(SHIP + ship.class, ship.position, ship.frame, CLASSES[ship.class].size);
        }
        for missile in &flight.missiles {
            let axes = Axes::default().facing(missile.ahead);
            place(MISSILE + missile.kind.min(MISSILES.len() - 1), missile.position, axes, 8.0);
        }
        for &mine in &flight.mines {
            place(MINE, mine, Axes::default(), 8.0);
        }
        for capsule in &flight.capsules {
            let turn = flight.tick as f64 * 0.05;
            place(CAPSULE, capsule.position, Axes::default().turned([turn, turn, 0.0]), 8.0);
        }
        let glowing = flight.shots.iter().map(|shot| {
            let texture = self.guns + shot.kind.min(GUNS - 1);
            self.facing(away(shot.position), SHOT_SIZE, texture, None)
        });
        space.glowing.extend(glowing);
        for flash in &self.flashes {
            let frame = (flight.tick.saturating_sub(flash.start) as usize).min(flash.length - 1);
            space.solid.push(self.facing(away(flash.place), flash.size, flash.first + frame, None));
        }
        space
    }

    fn body(&self, body: &Body, away: Vector, tick: u64) -> Option<Surface> {
        if body.kind == BodyKind::Star {
            let kind = usize::from(body.picture) % STAR_KINDS;
            let frame = (tick / 4) as usize % STAR_FRAMES;
            let texture = self.stars + kind * STAR_FRAMES + frame;
            return Some(self.facing(away, body.radius, texture, None));
        }
        let first = *self.bodies.get(&usize::from(body.picture))?;
        let sun = unit(scale(body.position, -1.0));
        let (side, down) = side(sun, unit(scale(away, -1.0)));
        Some(self.facing(away, body.radius, first + side, down))
    }

    /// A picture turned to the viewer, with something at its lower edge.
    fn facing(&self, away: Vector, size: f64, texture: usize, down: Option<Vector>) -> Surface {
        let axes = Axes::default().facing(unit(away));
        let axes = down.map_or(axes, |down| Axes { down, ..axes }.facing(axes.ahead));
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let from_middle = vector::add(scale(axes.right, x * size), scale(axes.down, y * size));
            let uv = [x, y].map(|side| 0.5 + side as f32 * 0.499);
            Vertex { position: near(vector::add(away, from_middle)), uv, light: 1.0 }
        });
        let texel_density = self.textures[texture].width() / (2.0 * size as f32);
        surface(corners.to_vec(), texture, texel_density)
    }
}

/// Which picture of a planet is seen, and what is down in it. The first is
/// seen from the star, the last from behind, and the others have the light
/// from below.
fn side(sun: Vector, viewer: Vector) -> (usize, Option<Vector>) {
    let light = vector::dot(sun, viewer);
    if light > FRAC_1_SQRT_2 {
        return (0, None);
    }
    if light < -FRAC_1_SQRT_2 {
        return (SIDES - 1, None);
    }
    let [right, down, _] = Axes::default().facing(sun).see(viewer);
    let quarter = match (right.abs() > down.abs(), right > 0.0, down > 0.0) {
        (true, true, _) => 0,
        (false, _, true) => 1,
        (true, false, _) => 2,
        (false, _, false) => 3,
    };
    (1 + quarter, Some(across(sun, viewer)))
}

/// `PLANET01.DIB` to `PLANE100.DIB` and on.
fn file_name(name: &str, number: usize) -> String {
    let last = name.as_bytes()[name.len() - 1] as char;
    // The names have eight letters at most.
    let fill = if last == 'E' { "T" } else { "L" };
    if number < 100 {
        format!("{name}{fill}{number:02}.DIB")
    } else {
        format!("{name}{number}.DIB")
    }
}

/// What is not connected to the edge by black pixels.
fn inside(width: usize, pixels: &[u8]) -> Vec<bool> {
    let mut inside = vec![true; pixels.len()];
    let height = pixels.len() / width.max(1);
    let edge = (0..pixels.len()).filter(|i| {
        i % width == 0 || i % width == width - 1 || i / width == 0 || i / width == height - 1
    });
    let mut open: Vec<_> = edge.collect();
    while let Some(i) = open.pop() {
        if pixels[i] != 0 || !std::mem::replace(&mut inside[i], false) {
            continue;
        }
        let x = i % width;
        open.extend((x > 0).then(|| i - 1));
        open.extend((x + 1 < width).then_some(i + 1));
        open.extend(i.checked_sub(width));
        open.extend(Some(i + width).filter(|&i| i < pixels.len()));
    }
    inside
}

fn picture(sprite: &Sprite, palette: &Palette) -> Texture {
    let pixels = sprite.pixels.iter().map(|pixel| pixel.map(|index| palette.color(index)));
    Texture::new(sprite.width, sprite.height, pixels.collect())
}

/// The other stars of the map, and more that are the same in all systems.
fn dots(map: &StarMap, system: usize) -> Vec<(Point, u32)> {
    const COLORS: [u32; 6] =
        [0x00a0_a0ff, 0x00ff_ffff, 0x00ff_e0a0, 0x00ff_b080, 0x00ff_8060, 0x00c0_c0c0];
    let here = map.systems[system].position;
    let known = map.systems.iter().map(|system| (system.class, system.position));
    let known = known.chain(map.background.iter().copied()).filter(|&(_, place)| place != here);
    let mut dots: Vec<_> = known
        .map(|(class, place)| {
            let away = std::array::from_fn(|i| f64::from(place[i]) - f64::from(here[i]));
            (near(unit(away)), COLORS[usize::from(class) % COLORS.len()])
        })
        .collect();
    // The map lies to one side of many systems, and an empty sky would not show
    // that the ship turns.
    let all = dots.len() + FAINT_DOTS;
    let mut random = Random::new(1);
    while dots.len() < all {
        let away: Vector = [(); 3].map(|()| f64::from(random.below_i32(2001) - 1000));
        let gray = u32::from(random.below_u8(130)) + 50;
        if vector::length(away) <= 1000.0 {
            dots.push((near(unit(away)), gray << 16 | gray << 8 | gray));
        }
    }
    dots
}

fn near(place: Vector) -> Point {
    place.map(|value| value as f32)
}

fn surface(corners: Vec<Vertex>, texture: usize, texel_density: f32) -> Surface {
    Surface {
        corners,
        texture,
        texel_density,
        slide: None,
        lamplight: Vec::new(),
        rooms: [None; 2],
    }
}

impl Shape {
    fn new(model: &Model, known: &HashMap<String, usize>, textures: &[Texture]) -> Self {
        let faces = model.faces.iter().map(|face| {
            let texture = known[&face.texture];
            let corners = std::array::from_fn(|i| Vertex {
                position: model.vertices[face.vertices[i]],
                uv: face.uv[i],
                light: 1.0,
            });
            ShapeFace {
                corners,
                texture,
                frames: textures[texture].frames,
                texel_density: texel_density(&corners, &textures[texture]),
                is_flame: face.texture.contains(FLAME),
            }
        });
        Self { faces: faces.collect() }
    }

    /// `away` is from the viewer; `sun` is the direction to the light. Flames
    /// are light themselves.
    fn place(&self, space: &mut Space, away: Point, axes: Axes, size: f64, sun: Point, tick: u64) {
        let scale = (size / MODEL_SIZE) as f32;
        let axes = [axes.ahead, axes.right, vector::scale(axes.down, -1.0)].map(near);
        for face in &self.faces {
            let mut corners = face.corners.map(|corner| {
                let place = |i: usize| {
                    (0..3).map(|axis| corner.position[axis] * axes[axis][i]).sum::<f32>() * scale
                };
                Vertex { position: std::array::from_fn(|i| away[i] + place(i)), ..corner }
            });
            if !face.is_flame {
                let light = light(&corners, sun);
                for corner in &mut corners {
                    corner.light = light;
                }
            }
            let texture = face.texture + (tick / FLICKER) as usize % face.frames;
            let surface = surface(corners.to_vec(), texture, face.texel_density / scale);
            if face.is_flame { &mut space.glowing } else { &mut space.solid }.push(surface);
        }
    }
}

/// Models are not consistent about which side of a face is its front, but
/// what is seen always is.
fn light(corners: &[Vertex; 3], sun: Point) -> f32 {
    let [a, b, c] = corners.map(|corner| corner.position);
    let normal = cross(subtract(b, a), subtract(c, a));
    let length = dot(normal, normal).sqrt().max(f32::MIN_POSITIVE);
    let facing = if dot(normal, a) > 0.0 { -1.0 } else { 1.0 };
    SHADE + (1.0 - SHADE) * (dot(normal, sun) * facing / length).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_pictures() {
        let names = [file_name("PLANE", 1), file_name("PLANE", 192), file_name("SATEL", 7)];
        assert_eq!(names, ["PLANET01.DIB", "PLANE192.DIB", "SATELL07.DIB"]);
    }

    #[test]
    fn planets_are_lit_by_their_star() {
        let sun = [1.0, 0.0, 0.0];
        assert_eq!(side(sun, sun), (0, None));
        assert_eq!(side(sun, [-1.0, 0.0, 0.0]), (5, None));
        let mut sides: Vec<_> =
            [[0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]]
                .map(|viewer| side(sun, viewer))
                .to_vec();
        assert!(sides.iter().all(|(_, down)| *down == Some(sun)));
        sides.sort_by_key(|(side, _)| *side);
        assert!(sides.iter().map(|(side, _)| *side).eq(1..5));
    }

    #[test]
    fn only_black_around_planets_is_transparent() {
        let pixels = [0, 0, 0, 0, 0, 0, 5, 5, 5, 0, 0, 5, 0, 5, 0, 0, 5, 5, 5, 0, 0, 0, 0, 0, 0];
        let inside = inside(5, &pixels);
        assert_eq!(inside.iter().filter(|inside| **inside).count(), 9);
        assert!(inside[12]);
    }
}

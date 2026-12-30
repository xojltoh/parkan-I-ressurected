//! The whole game: flying through space, and going aboard what is there.
//! Knows nothing of windows, like the indoor game.

mod computer;
mod mouse;

use crate::cockpit::{Cockpit, clock, near_in_window};
use crate::controls::Signs;
use crate::face::Speaker;
use crate::film::Projector;
use crate::game::Tone;
use crate::hud::{GREEN, WHITE, YELLOW, centered, font, text};
use crate::keys::{self, Keys};
use crate::library::{find_file, is_russian, open_archive};
use crate::pages::{self, Displays};
use crate::render::Frame;
use crate::russian::shown;
use crate::session::{Session, seed};
use crate::sky::Sky;
use crate::speech::Speech;
use crate::starchart::{Chart, MapOrder, Stars};
use crate::terminal::Terminal;
use anyhow::{Context, Result};
use computer::Use;
use parkan_formats::font::Font;
use parkan_formats::scenario;
use parkan_formats::starmap::StarMap;
use parkan_space::campaign::Campaign;
use parkan_space::flight::{EMBRYO, Event, FUEL, ITEMS, Ship, ShipId, Target, damage};
use parkan_space::names;
use parkan_space::player::{Choice, Controls, FAILING, Player, Shares, system};
use parkan_space::vector::{Vector, distance};
use parkan_space::visit::{Place, Stay};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use winit::keyboard::KeyCode;

const TICK: f32 = 1.0 / 25.0;
/// After a pause no more than this many are made up for.
const MOST_TICKS: u32 = 4;
const SCENES: usize = 5;
const MESSAGE_TIME: f32 = 7.0;
const NOTE_TIME: f32 = 12.0;
/// How messages about things from space begin.
const FOUND: &str = "PICKED UP";
const MOST_MESSAGES: usize = 4;
/// How many characters fit in a line of a page.
const LINE_LENGTH: usize = 76;
const NOTES: usize = 6;
/// Sounds at this distance have half their volume.
const HALF_DISTANCE: f64 = 4000.0;
/// Turns for each unit of mouse movement.
const MOUSE: f64 = 0.02;

/// The numbers of the films for each picture of a planet or moon.
const SCENERY: [usize; 54] = [
    6, 5, 5, 6, 8, 8, 7, 7, 4, 4, 1, 1, 13, 1, 2, 4, 14, 16, 14, 14, 17, 16, 15, 9, 15, 12, 13, 2,
    2, 11, 11, 12, 10, 16, 10, 9, 17, 16, 2, 2, 1, 2, 2, 2, 13, 11, 4, 17, 13, 12, 2, 13, 18, 19,
];
/// By the class of the other ship.
const DOCKING: [&str; 11] = [
    "OFDOCK", "DFDOCK", "AFDOCK", "HFDOCK", "MFDOCK", "XFDOCK", "XFDOCK", "CRUISER", "CARGO",
    "RSTATION", "WANDERER",
];
pub const INTRODUCTION: [&str; 5] =
    ["INTRO0.NAV", "TEXT_1.NAV", "INTRO1.NAV", "TEXT_2.NAV", "INTRO2.NAV"];

const THE_END: &str = "THE SHIELD OF ARGUS IS DOWN. THE FLEET OF THE EMPIRE ENTERS THE LENTIS SYSTEM, \
    AND COLONEL HIDER IS ARRESTED. THE ROBOTS ARE FREE OF HEGEMOUNT. WELL DONE, PILOT OF PARKAN!";

/// What follows the key in the message about a ship to dock at.
const DOCK: &str = ": DOCK";

/// The computer warns of systems in this state.
const POOR: i32 = 4;

/// The part of the game that is saved.
#[derive(Clone, Deserialize, Serialize)]
pub struct State {
    pub campaign: Campaign,
    /// Where the player is aboard; nothing in space.
    pub stay: Option<Stay>,
}

impl State {
    pub fn title(&self) -> String {
        let flight = &self.campaign.flight;
        let place = names::system(&self.campaign.map, flight.system);
        let aboard = if self.stay.is_some() { ", ABOARD" } else { "" };
        format!("{place}{aboard}, {}", clock(flight.time))
    }

    pub fn is_valid(&self) -> bool {
        let map = &self.campaign.map;
        self.campaign.is_valid()
            && self.stay.as_ref().is_none_or(|stay| {
                stay.finds.iter().all(|&(item, _)| item < ITEMS)
                    && match stay.place {
                        Place::Planet(_, planet) => planet < map.planets.len(),
                        Place::Moon(_, moon) => moon < map.satellites.len(),
                        Place::Ship(_) | Place::Parkan => true,
                    }
            })
    }
}

/// Something shown over the game, which waits as long.
enum Page {
    Notes,
    Text(String),
    Computer(Use),
}

/// A sound of the space game: its file, and how loud.
pub type Sound = (&'static str, f32);

/// How the pilots of each clan sound.
const DIALOGS: [&str; 8] = [
    "DIALOG0.WAV",
    "DIALOG1.WAV",
    "DIALOG2.WAV",
    "DIALOG3.WAV",
    "DIALOG4.WAV",
    "DIALOG5.WAV",
    "DIALOG6.WAV",
    "DIALOG7.WAV",
];

/// What the computer of the ship says.
mod voice {
    use super::Sound;

    pub const AUTOPILOT_ON: Sound = ("VOICE02.WAV", 0.8);
    pub const AUTOPILOT_OFF: Sound = ("VOICE03.WAV", 0.8);
    pub const DRONE_BACK: Sound = ("VOICE04.WAV", 0.8);
    pub const LOOKS_BACK: Sound = ("VOICE05.WAV", 0.8);
    pub const LOOKS_AHEAD: Sound = ("VOICE06.WAV", 0.8);
    pub const DRONE_OUT: Sound = ("VOICE07.WAV", 0.8);
    pub const DRONES_CALLED: Sound = ("VOICE08.WAV", 0.8);
    pub const MISSION_DONE: Sound = ("VOICE09.WAV", 0.8);
    pub const MISSION_FAILED: Sound = ("VOICE10.WAV", 0.8);
    pub const ARRIVED: Sound = ("VOICE11.WAV", 0.8);
    pub const CALLED: Sound = ("VOICE12.WAV", 0.8);
    pub const JUMP: Sound = ("VOICE14.WAV", 0.8);
    pub const TIME_MACHINE: Sound = ("VOICE15.WAV", 0.8);
    pub const SHIELDED: Sound = ("VOICE16.WAV", 0.8);
    pub const WON: Sound = ("VOICE17.WAV", 0.8);
    pub const DAMAGED: Sound = ("VOICE18.WAV", 0.8);
}

pub struct Voyage {
    pub state: State,
    folder: PathBuf,
    scenes: Vec<Vec<scenario::Event>>,
    sky: Sky,
    cockpit: Cockpit,
    speaker: Option<Speaker>,
    /// The note that is shown in the window, and for how many seconds.
    note: Option<(usize, f32)>,
    stars: Stars,
    chart: Chart,
    /// Seconds since the last jump, as long as its flash is seen.
    flash: Option<f32>,
    pointer: Option<[usize; 2]>,
    /// The mouse points at things in the cockpit instead of turning the ship.
    is_pointing: bool,
    /// Whether the button of the mouse is held to shoot.
    pub is_firing: bool,
    /// What the last pilot said.
    heard: Option<(ShipId, String)>,
    small: Font,
    large: Font,
    page: Option<Page>,
    terminal: Terminal,
    pub displays: Displays,
    messages: VecDeque<(String, f32)>,
    /// What was pressed since the last tick.
    pressed: Controls,
    mouse: [f64; 2],
    clock: f32,
    pub sounds: Vec<Sound>,
    pub films: Projector,
    /// Whether the film of the player's death was shown.
    is_mourned: bool,
    /// Which keys the player uses, to name them.
    pub keys: Keys,
}

pub fn read_scenes(game: &Path) -> Result<Vec<Vec<scenario::Event>>> {
    let archive = open_archive(game, "SPSCENAR.LIB")?;
    let language = if is_russian(game)? { 'R' } else { 'E' };
    let read = |number: usize| {
        let name = format!("SCENA{language}{number:02}.EVE");
        let entry = archive.find(&name).with_context(|| format!("no {name}"))?;
        scenario::parse(&archive.read(entry)?).with_context(|| name)
    };
    (1..=SCENES).map(read).collect()
}

impl Voyage {
    pub fn open(folder: &Path, session: &Session) -> Result<Self> {
        let scenes = read_scenes(folder)?;
        let sky = Sky::open(folder)?;
        let stars = Stars::open(folder, sky.palette())?;
        let campaign = Campaign::new(seed(), scenes.clone());
        let mut voyage = Self {
            chart: Chart::new(&campaign),
            state: State { campaign, stay: None },
            folder: folder.to_owned(),
            scenes,
            cockpit: Cockpit::open(folder, &session.library, sky.palette())?,
            sky,
            small: font(&open_archive(folder, "TOOLS.LIB")?, "SMALL.NFT")?,
            large: font(&session.library.system, "MEDIUM.NFT")?,
            page: None,
            speaker: None,
            note: None,
            stars,
            flash: None,
            pointer: None,
            is_pointing: false,
            is_firing: false,
            heard: None,
            terminal: Terminal::open(folder, &session.library)?,
            displays: Displays::default(),
            messages: VecDeque::new(),
            pressed: Controls::default(),
            mouse: [0.0; 2],
            clock: 0.0,
            sounds: Vec::new(),
            films: Projector::new(folder),
            is_mourned: false,
            keys: Keys::default(),
        };
        voyage.enter_system()?;
        Ok(voyage)
    }

    pub fn introduce(&mut self) {
        self.films.show(INTRODUCTION.map(str::to_owned));
    }

    pub fn restart(&mut self, session: &mut Session) -> Result<()> {
        session.forget_visits();
        let campaign = Campaign::new(seed(), self.scenes.clone());
        self.load(State { campaign, stay: None })
    }

    /// Goes on with a saved game.
    pub fn load(&mut self, mut state: State) -> Result<()> {
        state.campaign.set_scenes(self.scenes.clone());
        // Games were saved in which a planet took the place of the target.
        let player = &mut state.campaign.flight.player;
        if let Some(Target::Body(body)) = player.target {
            (player.target, player.planet) = (None, Some(body));
        }
        self.state = state;
        (self.page, self.displays) = (None, Displays::default());
        self.messages.clear();
        (self.note, self.heard, self.speaker) = (None, None, None);
        self.films.stop();
        self.is_mourned = false;
        self.enter_system()
    }

    fn enter_system(&mut self) -> Result<()> {
        self.chart = Chart::new(&self.state.campaign);
        self.sky.enter(&self.state.campaign.map, &self.state.campaign.flight)
    }

    pub fn is_in_space(&self) -> bool {
        self.state.stay.is_none()
    }

    pub fn has_page(&self) -> bool {
        self.page.is_some()
    }

    pub fn is_over(&self) -> bool {
        self.state.campaign.flight.player.is_dead()
    }

    pub fn tone(&self) -> Tone {
        let campaign = &self.state.campaign;
        if self.is_over() {
            Tone::Dead
        } else if campaign.is_threatened() {
            Tone::Fight
        } else {
            Tone::Space(campaign.map.systems[campaign.flight.system].sector)
        }
    }

    /// Whether the player was told that there is a ship to dock at.
    fn may_dock(&self) -> bool {
        self.messages.iter().any(|(text, _)| text.ends_with(DOCK))
    }

    /// Tells why the gun is silent.
    fn explain_gun(&mut self) {
        let player = &self.state.campaign.flight.player;
        let reason = if player.systems[system::GUN] <= FAILING {
            "THE GUN IS BROKEN"
        } else if player.energy()[1] == 0 {
            "NO ENERGY FOR THE GUN"
        } else {
            return;
        };
        if self.messages.iter().all(|(text, _)| text != reason) {
            self.say(reason);
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.messages.push_back((text.into(), MESSAGE_TIME));
        while self.messages.len() > MOST_MESSAGES {
            self.messages.pop_front();
        }
    }

    fn controls(&mut self, held: &HashSet<KeyCode>) -> Controls {
        let is_held = |keys: &[KeyCode]| keys.iter().any(|key| held.contains(key));
        let axis = |more: &[KeyCode], less: &[KeyCode]| {
            f64::from(i8::from(is_held(more)) - i8::from(is_held(less)))
        };
        let mouse = self.mouse.map(|value| value.clamp(-1.0, 1.0));
        // What is left of a quick movement works on.
        self.mouse = [self.mouse[0] - mouse[0], self.mouse[1] - mouse[1]].map(|left| left * 0.5);
        let turn = [
            axis(&[KeyCode::Numpad6], &[KeyCode::Numpad4]) + mouse[0],
            axis(&[KeyCode::ArrowDown, KeyCode::Numpad2], &[KeyCode::ArrowUp, KeyCode::Numpad8])
                + mouse[1],
            axis(&[KeyCode::PageUp, KeyCode::Numpad9], &[KeyCode::Home, KeyCode::Numpad7]),
        ];
        let pressed = std::mem::take(&mut self.pressed);
        let faster =
            axis(&[KeyCode::Equal, KeyCode::NumpadAdd], &[KeyCode::Minus, KeyCode::NumpadSubtract])
                as i32;
        // Held keys work with every other tick, as speeds are small numbers.
        let ticks = self.state.campaign.flight.tick;
        let faster = if ticks.is_multiple_of(3) { faster } else { 0 };
        Controls {
            turn,
            faster: if pressed.faster == 0 { faster } else { pressed.faster },
            // Small keyboards have the star on the 8.
            boost: is_held(&[KeyCode::KeyX, KeyCode::NumpadMultiply, KeyCode::Digit8]),
            fire: self.is_firing || is_held(&[KeyCode::Space]),
            ..pressed
        }
    }

    /// Lets time pass in space. Goes aboard if the ship docks or lands.
    pub fn advance(
        &mut self,
        session: &mut Session,
        held: &HashSet<KeyCode>,
        seconds: f32,
    ) -> Result<()> {
        if self.films.is_showing() {
            self.films.advance(seconds);
            return Ok(());
        }
        if !self.is_in_space() && !self.has_page() && session.is_in_cockpit() {
            return self.leave(session);
        }
        let is_dead = if self.is_in_space() { self.is_over() } else { session.game.is_over() };
        if is_dead && !self.is_mourned {
            self.is_mourned = true;
            let name = if self.is_in_space() { "DEATH.NAV" } else { "DEATHW.NAV" };
            self.films.show([name.to_owned()]);
        }
        self.displays.rest += seconds;
        for (_, left) in &mut self.messages {
            *left -= seconds;
        }
        self.messages.retain(|(_, left)| *left > 0.0);
        self.note =
            self.note.map(|(note, left)| (note, left - seconds)).filter(|note| note.1 > 0.0);
        self.flash = self.flash.map(|age| age + seconds).filter(|age| *age < 1.0);
        if let Some(speaker) = &mut self.speaker {
            speaker.advance(seconds);
        }
        if self.has_page() || !self.is_in_space() {
            return Ok(());
        }
        self.clock = (self.clock + seconds).min(TICK * MOST_TICKS as f32);
        while self.clock >= TICK && self.is_in_space() {
            self.clock -= TICK;
            let controls = self.controls(held);
            if controls.fire {
                self.explain_gun();
            }
            let before = self.state.campaign.flight.player.clone();
            self.state.campaign.advance(&controls);
            let said = remark(&before, &self.state.campaign.flight.player);
            self.sounds.extend(said);
            self.sky.follow(&self.state.campaign.flight);
            self.cockpit.follow(&self.state.campaign.flight);
            self.follow_events(session)?;
            if self.is_in_space() && !self.is_over() && self.state.campaign.look_around() {
                self.watch_contact(true);
            }
            self.advance_displays();
        }
        Ok(())
    }

    fn advance_displays(&mut self) {
        self.displays.pointer = self.pointer.filter(|_| self.is_pointing());
        self.chart.advance();
        let flight = &self.state.campaign.flight;
        let has_pilot = self.heard.is_some();
        let has_ship = matches!(flight.player.target, Some(Target::Ship(id)) if flight.ships.contains_key(&id));
        self.displays.advance(|page| match page {
            pages::Page::Menu | pages::Page::Damage | pages::Page::Map | pages::Page::Star => true,
            pages::Page::Connection => has_pilot,
            pages::Page::Hold => flight.player.items.iter().any(|&count| count > 0),
            pages::Page::Planet => flight.player.planet.is_some(),
            pages::Page::Tracking => has_ship,
        });
    }

    /// Shows a page on the active display. Asked for again, the things aboard
    /// and planets follow each other.
    fn show(&mut self, page: pages::Page) {
        let campaign = &mut self.state.campaign;
        if self.displays.page(self.displays.active) == page {
            if matches!(page, pages::Page::Hold | pages::Page::Planet) {
                self.turn_page(true);
            }
            return;
        }
        let is_near = self.chart.is_near();
        match page {
            pages::Page::Hold => {
                self.displays.show_hold(&campaign.flight.player);
            }
            pages::Page::Map => {
                self.displays.show_map(is_near);
                // Nothing can be chosen there without it.
                self.is_pointing = true;
            }
            _ => {
                self.displays.show(self.displays.active, page);
            }
        }
        let has_planets = page == pages::Page::Planet || page == pages::Page::Map && is_near;
        if has_planets && campaign.flight.player.planet.is_none() {
            campaign.choose_planet(true);
        }
        let sound = if page == pages::Page::Menu { "F7.WAV" } else { "BUTTON.WAV" };
        self.sounds.push((sound, 0.5));
    }

    fn turn_page(&mut self, is_forward: bool) {
        let campaign = &mut self.state.campaign;
        if self.displays.page(self.displays.active) == pages::Page::Planet {
            campaign.choose_planet(is_forward);
        } else {
            self.displays.turn(&campaign.flight.player, is_forward);
        }
        self.sounds.push(("SWITCH.WAV", 0.6));
    }

    /// Shows the last note, or from the one that is shown on another
    /// (`402897`).
    fn turn_note(&mut self, is_forward: bool) {
        let count = self.state.campaign.notes.len();
        if count == 0 {
            self.say("NO MESSAGES AVAILABLE");
            return;
        }
        let note = match self.note {
            Some((note, _)) if is_forward => (note + 1) % count,
            Some((note, _)) => (note + count - 1) % count,
            None => count - 1,
        };
        self.note = Some((note, NOTE_TIME));
        self.sounds.push(("SWITCH.WAV", 0.6));
    }

    /// Whether another ship asks for fuel, which is aboard.
    fn may_send(&self) -> bool {
        let campaign = &self.state.campaign;
        let offer = campaign.contact.as_ref().and_then(|contact| contact.offer);
        let fuel = i64::from(campaign.flight.player.items[FUEL]);
        self.heard.is_some() && offer.is_some_and(|(_, price)| fuel >= i64::from(price))
    }

    /// Ships in reach follow each other, and planets if there are none.
    fn choose_target(&mut self, choice: Choice) {
        let campaign = &mut self.state.campaign;
        let before = campaign.flight.player.target;
        if campaign.choose_target(choice) {
            let is_same = before == campaign.flight.player.target;
            self.look_at_target();
            if is_same {
                self.say("NO OTHER SHIP NEARBY");
                return;
            }
        } else if campaign.flight.player.autopilot || choice == Choice::Ahead {
            self.say("NO SHIPS NEARBY");
            return;
        } else {
            campaign.choose_planet(choice == Choice::Next);
            self.displays.offer(pages::Page::Planet);
        }
        self.sounds.push(("MARK.WAV", 0.6));
    }

    /// Makes a ship the target that the mouse points at.
    fn choose_ship(&mut self, ship: Option<ShipId>) {
        if let Some(ship) = ship {
            self.state.campaign.choose_ship(ship);
            self.look_at_target();
            self.sounds.push(("MARK.WAV", 0.6));
        }
    }

    /// Whom the player looks at does not call: only the ship is shown, and
    /// the pilot if that display is open.
    fn look_at_target(&mut self) {
        self.watch_contact(false);
        self.displays.offer(pages::Page::Tracking);
    }

    /// Shows the pilot who calls, and the ship on the other display.
    fn watch_contact(&mut self, is_call: bool) {
        let campaign = &self.state.campaign;
        let target = campaign.flight.player.target;
        let caller = campaign.contact.as_ref().filter(|contact| {
            let is_alive = |ship: &Ship| ship.damage & damage::CREW == 0 && ship.cargo[EMBRYO] > 0;
            target == Some(Target::Ship(contact.ship))
                && campaign.flight.ships.get(&contact.ship).is_some_and(is_alive)
        });
        let Some(contact) = caller else {
            // The last picture stays until the display closes.
            if let Some((_, text)) = self.heard.take() {
                self.messages.retain(|(message, _)| *message != text);
            }
            return;
        };
        let heard = Some((contact.ship, contact.text.clone()));
        if heard != self.heard {
            let is_new = self.heard.as_ref().is_none_or(|(ship, _)| *ship != contact.ship);
            let is_call = is_call && is_new;
            // They do not talk at the same time.
            if let Some((_, text)) = std::mem::replace(&mut self.heard, heard) {
                self.messages.retain(|(message, _)| *message != text);
            }
            let clan = campaign.flight.ships[&contact.ship].clan;
            self.speaker = Some(Speaker::new(clan, contact.mood, self.speaker.as_ref()));
            if is_call {
                self.displays.connect();
            }
            // What is asked for is fuel.
            if contact.offer.is_some() {
                self.displays.item = FUEL;
                self.displays.offer(pages::Page::Hold);
            }
            if is_call {
                self.displays.offer(pages::Page::Tracking);
            }
            let sound = DIALOGS[usize::from(clan).min(DIALOGS.len() - 1)];
            self.sounds.push((sound, 0.4));
        }
    }

    fn follow_events(&mut self, session: &mut Session) -> Result<()> {
        let events = std::mem::take(&mut self.state.campaign.flight.events);
        let messages = std::mem::take(&mut self.state.campaign.messages);
        for message in messages {
            self.say(message);
        }
        self.watch_contact(true);
        let ear = self.state.campaign.flight.player.position;
        for event in events {
            if let Some(sound) = sound(&event, ear) {
                self.sounds.push(sound);
            }
            let stay = match event {
                Event::Landed(body) => self.state.campaign.land(body),
                Event::Docked(ship) => self.state.campaign.board(ship),
                Event::MayDock(_) => {
                    if !self.may_dock() {
                        self.say(format!(
                            "{}{DOCK}",
                            self.keys.title(keys::Place::Space, KeyCode::KeyD)
                        ));
                    }
                    None
                }
                Event::Shielded => {
                    self.say(
                        "A SHIELD PROTECTS THE PLANET. IT TAKES THE SHIELD PENETRATOR TO LAND.",
                    );
                    None
                }
                Event::DroneBack => {
                    self.say("THE DRONE IS BACK");
                    None
                }
                _ => None,
            };
            if let Some(stay) = stay {
                return self.go_aboard(session, stay);
            }
        }
        Ok(())
    }

    pub fn go_aboard(&mut self, session: &mut Session, stay: Stay) -> Result<()> {
        let relation = self.state.campaign.flight.relations[usize::from(stay.clan)];
        session.visit(&stay, relation)?;
        let topics = self.state.campaign.topics(&stay);
        session.game.speech = Speech::open(&self.folder, stay.clan, topics.as_deref())?;
        let name = self.name(&stay);
        let is_near = stay.place == Place::Parkan;
        let way = if is_near { "NEAR" } else { "FURTHER INSIDE" };
        // What happened on arrival is news here, and no longer back in space.
        self.messages.clear();
        let news = std::mem::take(&mut self.state.campaign.messages).pop();
        session.game.say(news.unwrap_or_else(|| format!("{name}. THE COMPUTER IS {way}")));
        let film = self.arrival_film(&stay);
        self.films.show(film.into_iter().chain(["OUTDOOR.NAV".to_owned()]));
        self.state.stay = Some(stay);
        Ok(())
    }

    fn arrival_film(&self, stay: &Stay) -> Option<String> {
        match stay.place {
            Place::Planet(body, _) | Place::Moon(body, _) => {
                Some(format!("LAND{:02}.NAV", self.scenery(body)?))
            }
            Place::Parkan => None,
            // Its class is part of the name of the level.
            Place::Ship(_) => {
                let class: usize = stay.world.strip_prefix("SHIP")?.parse().ok()?;
                DOCKING.get(class).map(|name| format!("{name}.NAV"))
            }
        }
    }

    /// The films of landing on a planet or moon and of leaving it.
    fn scenery(&self, body: usize) -> Option<usize> {
        let picture = self.state.campaign.flight.bodies.get(body)?.picture;
        SCENERY.get(usize::from(picture)).copied()
    }

    fn name(&self, stay: &Stay) -> String {
        let campaign = &self.state.campaign;
        match stay.place {
            Place::Planet(body, _) | Place::Moon(body, _) => {
                let body = campaign.flight.bodies.get(body);
                body.map_or_else(String::new, |body| names::body(&campaign.map, body))
            }
            Place::Parkan => "PARKAN".to_owned(),
            Place::Ship(_) => {
                format!("SHIP OF CLAN {}", names::CLAN_NAMES[usize::from(stay.clan)])
            }
        }
    }

    /// Back into space. What happened aboard has its consequences.
    fn leave(&mut self, session: &Session) -> Result<()> {
        let Some(stay) = self.state.stay.take() else { return Ok(()) };
        self.page = None;
        let scenery = match stay.place {
            Place::Planet(body, _) | Place::Moon(body, _) => self.scenery(body),
            Place::Ship(_) | Place::Parkan => None,
        };
        // The last two places have no film of a take-off.
        let film = scenery.filter(|&number| number < 18);
        let film = film.map(|number| format!("TOFF{number:02}.NAV"));
        self.films.show(["INDOOR.NAV".to_owned()].into_iter().chain(film));
        self.state.campaign.leave(&stay, &session.game.deeds());
        self.sounds.push(("FLYGHT.WAV", 0.7));
        for message in std::mem::take(&mut self.state.campaign.messages) {
            self.say(message);
        }
        self.enter_system()
    }

    /// Other keys do nothing, as those that switch between windows would
    /// otherwise end the films.
    fn press_in_film(&mut self, key: KeyCode) {
        match key {
            KeyCode::Escape => self.films.stop(),
            KeyCode::Enter | KeyCode::Space => self.films.skip(),
            _ => {}
        }
    }

    /// Returns whether the key had a meaning here.
    pub fn press(&mut self, session: &mut Session, key: KeyCode) -> Result<bool> {
        if self.films.is_showing() {
            self.press_in_film(key);
            return Ok(true);
        }
        if self.has_page() {
            self.press_in_page(session, key)?;
            return Ok(true);
        }
        if !self.is_in_space() {
            if key == KeyCode::KeyE && !session.game.is_over() {
                self.use_computer(session);
                return Ok(true);
            }
            return Ok(false);
        }
        if self.is_over() {
            return Ok(false);
        }
        Ok(self.press_in_space(key))
    }

    fn press_in_space(&mut self, key: KeyCode) -> bool {
        let campaign = &mut self.state.campaign;
        let player = &mut campaign.flight.player;
        let shares = |shield, gun, radar, engine| Some(Shares([shield, gun, radar, engine]));
        let share = match key {
            KeyCode::Digit0 => shares(1, 1, 1, 1),
            KeyCode::KeyS => shares(1, 0, 0, 0),
            KeyCode::KeyB => shares(1, 1, 0, 0),
            KeyCode::KeyG => shares(0, 1, 0, 0),
            KeyCode::KeyF => shares(1, 0, 0, 1),
            KeyCode::KeyH => shares(0, 1, 1, 0),
            KeyCode::KeyE => shares(0, 0, 0, 1),
            KeyCode::KeyP => shares(0, 0, 1, 1),
            KeyCode::KeyR => shares(0, 0, 1, 0),
            _ => None,
        };
        if let Some(share) = share {
            player.shares = share;
            self.sounds.push(("SWITCH.WAV", 0.6));
            return true;
        }
        match key {
            KeyCode::Equal | KeyCode::NumpadAdd => self.pressed.faster = 1,
            KeyCode::Minus | KeyCode::NumpadSubtract => self.pressed.faster = -1,
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if player.target.is_none() {
                    self.say("NO TARGET");
                } else {
                    self.pressed.missile = true;
                }
            }
            KeyCode::KeyW => {
                player.missile = 1 - player.missile.min(1);
                self.displays.item = player.missile;
                self.displays.offer(pages::Page::Hold);
            }
            KeyCode::ShiftLeft | KeyCode::ShiftRight => self.pressed.mine = true,
            KeyCode::KeyD | KeyCode::Slash | KeyCode::NumpadDivide => self.pressed.dock = true,
            KeyCode::KeyI | KeyCode::Insert => {
                let count = campaign.flight.ships.len();
                campaign.flight.launch_drone();
                if campaign.flight.ships.len() > count {
                    self.sounds.push(voice::DRONE_OUT);
                }
            }
            KeyCode::KeyO | KeyCode::Delete => {
                campaign.flight.recall_drones();
                self.sounds.push(voice::DRONES_CALLED);
            }
            KeyCode::KeyA => self.toggle_autopilot(),
            KeyCode::Backspace => {
                self.displays.signs.looks_back = !self.displays.signs.looks_back;
                let is_back = self.displays.signs.looks_back;
                self.sounds.push(if is_back { voice::LOOKS_BACK } else { voice::LOOKS_AHEAD });
            }
            KeyCode::F10 => self.displays.is_open = !self.displays.is_open,
            KeyCode::Tab => self.displays.active = self.displays.active.other(),
            KeyCode::F1 => self.show(pages::Page::Connection),
            KeyCode::F2 => self.show(pages::Page::Hold),
            KeyCode::F4 => self.show(pages::Page::Planet),
            KeyCode::F5 => self.show(pages::Page::Damage),
            KeyCode::F6 => self.show(pages::Page::Tracking),
            KeyCode::F7 => self.show(pages::Page::Menu),
            KeyCode::ControlLeft => {
                let mouse = self.pointer.filter(|_| self.is_pointing());
                let ship = mouse.and_then(|at| near_in_window(&self.state.campaign.flight, at));
                if ship.is_some() {
                    self.choose_ship(ship);
                } else {
                    self.choose_target(Choice::Ahead);
                }
            }
            KeyCode::KeyZ | KeyCode::ArrowRight => self.choose_target(Choice::Next),
            KeyCode::ArrowLeft => self.choose_target(Choice::Previous),
            KeyCode::KeyV => {
                campaign.choose_planet(true);
                self.displays.offer(pages::Page::Planet);
            }
            KeyCode::KeyC => {
                let paid = campaign.accept();
                if !paid {
                    self.say("NOTHING TO PAY, OR NOT ENOUGH FUEL");
                }
            }
            KeyCode::KeyM | KeyCode::F3 => self.show(pages::Page::Map),
            KeyCode::KeyN => self.page = Some(Page::Notes),
            _ => return false,
        }
        true
    }

    fn toggle_autopilot(&mut self) {
        let campaign = &mut self.state.campaign;
        let player = &mut campaign.flight.player;
        if player.autopilot {
            player.stop_autopilot();
            self.sounds.push(voice::AUTOPILOT_OFF);
            self.say("AUTOPILOT OFF");
        } else if campaign.flight.start_autopilot() {
            self.sounds.push(voice::AUTOPILOT_ON);
            self.say("AUTOPILOT ON");
        } else {
            self.say("AUTOPILOT NEEDS A TARGET");
        }
    }

    fn press_in_page(&mut self, session: &mut Session, key: KeyCode) -> Result<()> {
        if let Some(Page::Computer(_)) = self.page {
            return self.press_in_computer(session, key);
        }
        if matches!(key, KeyCode::Escape | KeyCode::KeyE | KeyCode::KeyN | KeyCode::Enter) {
            self.page = None;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    #[cfg(test)]
    pub fn chart_star(&self) -> usize {
        self.chart.star
    }

    fn use_map(&mut self, order: MapOrder) -> Result<()> {
        let campaign = &mut self.state.campaign;
        let is_done = match order {
            MapOrder::Turn(way) => {
                self.chart.start(way);
                return Ok(());
            }
            MapOrder::Pick => match self.pointer {
                Some(at) => self.chart.pick(campaign, self.displays.active, at),
                None => false,
            },
            MapOrder::Widen => {
                let is_wider = self.chart.widen(campaign);
                if !is_wider && self.chart.is_near() {
                    self.say("YOU NEED A JUMPER TO SEE THE STARS");
                }
                is_wider
            }
            MapOrder::Narrow => self.chart.narrow(campaign),
            MapOrder::Jump => return self.jump(),
        };
        if !is_done {
            return Ok(());
        }
        if matches!(order, MapOrder::Widen | MapOrder::Narrow) {
            self.displays.show_map(self.chart.is_near());
        }
        self.sounds.push(("SWITCH.WAV", 0.6));
        Ok(())
    }

    /// To the star that is chosen on the map.
    fn jump(&mut self) -> Result<()> {
        let system = self.chart.star;
        if !self.chart.may_jump(&self.state.campaign) || self.state.campaign.jump(system).is_err() {
            self.sounds.push(("ERROR.WAV", 0.6));
            return Ok(());
        }
        self.sounds.extend([("JUMP1.WAV", 0.8), voice::JUMP]);
        self.enter_system()?;
        self.flash = Some(0.0);
        let name = names::system(&self.state.campaign.map, system);
        self.say(format!("SYSTEM {name}"));
        Ok(())
    }

    /// Goes to the map behind the teleport.
    pub fn teleport(&mut self) -> Result<()> {
        let name = "STARSEC1.DBN";
        let path = find_file(&self.folder, name)?.with_context(|| format!("no {name}"))?;
        let data = fs::read(&path).with_context(|| path.display().to_string())?;
        let map = StarMap::parse(&data).with_context(|| path.display().to_string())?;
        self.state.campaign.teleport(map);
        self.enter_system()
    }

    pub fn draw_film(&self, frame: &mut Frame) {
        self.films.draw(frame);
        if self.films.is_in_cockpit() {
            let campaign = &self.state.campaign;
            let mut displays = self.displays;
            displays.signs = Signs { looks_back: true, ..Signs::default() };
            displays.is_open = false;
            self.cockpit.draw(frame, campaign, &displays, None, (&self.chart, &self.stars));
        }
    }

    /// Everything seen in space.
    pub fn draw_space(&self, frame: &mut Frame) {
        let flight = &self.state.campaign.flight;
        self.sky.draw(frame, flight, self.displays.signs.looks_back);
        if let Some(age) = self.flash {
            self.stars.flash(frame, age, self.cockpit.palette());
        }
        let (campaign, displays) = (&self.state.campaign, self.displays());
        let map = (&self.chart, &self.stars);
        self.cockpit.draw(frame, campaign, &displays, self.speaker.as_ref(), map);
        let note = self.note.and_then(|(note, _)| campaign.notes.get(note));
        let mut messages: Vec<_> = self
            .messages
            .iter()
            .map(|(text, _)| (text.as_str(), if text.starts_with(FOUND) { YELLOW } else { GREEN }))
            .collect();
        if let Some(note) = note {
            messages = vec![(note, GREEN)];
        }
        self.cockpit.say(frame, &messages);
        self.cockpit.hint(frame, &self.state.campaign.flight, &displays);
        if self.is_over() {
            self.cockpit.dead(frame);
        }
    }

    pub fn draw_page(&self, frame: &mut Frame, session: &Session) {
        let (title, body) = match &self.page {
            None => {
                if !self.is_in_space() && session.screen().is_some() {
                    let key = self.keys.title(keys::Place::Foot, KeyCode::KeyE);
                    let line = format!("{key}: COMPUTER");
                    centered(frame, &self.small, 66, GREEN, &line);
                }
                return;
            }
            Some(Page::Computer(computer)) => {
                let content = self.content(computer, session);
                self.terminal.draw(frame, &computer.place, &content);
                return;
            }
            Some(Page::Notes) => ("NOTES", self.notes()),
            Some(Page::Text(text)) => ("PARKAN", vec![text.clone()]),
        };
        for pixel in &mut frame.pixels {
            *pixel = *pixel >> 3 & 0x001f_1f1f;
        }
        centered(frame, &self.large, 30, GREEN, title);
        let mut y = 80;
        for paragraph in body {
            for line in wrap(&paragraph) {
                text(frame, &self.small, [40, y], WHITE, &line);
                y += 14;
            }
            y += 8;
        }
        for (i, (message, _)) in self.messages.iter().enumerate() {
            centered(frame, &self.small, 415 + i * 14, GREEN, message);
        }
    }

    fn notes(&self) -> Vec<String> {
        let campaign = &self.state.campaign;
        let mission = campaign.mission.iter().map(|mission| &mission.text);
        let notes = campaign.notes.iter().rev().take(NOTES).chain(mission).cloned();
        let mut notes: Vec<_> = notes.collect();
        if notes.is_empty() {
            notes.push("NOTHING YET. ASK SHIPS IN ORBIT FOR INFORMATION.".to_owned());
        }
        notes
    }
}

/// What the ship's computer has to say about its state.
fn remark(before: &Player, now: &Player) -> Option<Sound> {
    let poor = |player: &Player| player.systems.iter().filter(|&&value| value <= POOR).count();
    if poor(now) > poor(before) {
        Some(voice::DAMAGED)
    } else {
        (before.autopilot && !now.autopilot).then_some(voice::ARRIVED)
    }
}

fn sound(event: &Event, ear: Vector) -> Option<Sound> {
    let volume = |place: Vector| {
        let away = distance(place, ear) / HALF_DISTANCE;
        (1.0 / (1.0 + away * away)) as f32
    };
    let (name, volume) = match *event {
        Event::Explosion(place, ..) => ("EXPLOSE.WAV", volume(place)),
        Event::Flash(place, _) => ("JUMP2.WAV", volume(place)),
        // The player's own gun is right here.
        Event::Gun(place) if distance(place, ear) < 200.0 => ("LASER.WAV", 0.5),
        Event::Gun(place) => ("ENEMGUN.WAV", volume(place) * 0.6),
        Event::Missile(place) => ("ROCKET.WAV", volume(place)),
        Event::Spark(place) => ("SPLASH.WAV", volume(place)),
        Event::MineLaid => ("MINE.WAV", 0.7),
        Event::Hit => ("STRIKE.WAV", 0.8),
        Event::Crash => ("WDAM.WAV", 0.8),
        Event::PickedUp(..) => ("CLICK.WAV", 0.8),
        Event::NoRoom(_) => ("ERROR.WAV", 0.6),
        Event::Landed(_) => ("LAND.WAV", 0.8),
        Event::Docked(_) => ("CONT.WAV", 0.7),
        Event::Died => ("EXPLOSE.WAV", 1.0),
        Event::DroneBack => return Some(voice::DRONE_BACK),
        Event::MissionOver(true) => return Some(voice::MISSION_DONE),
        Event::MissionOver(false) => return Some(voice::MISSION_FAILED),
        Event::Won => return Some(voice::WON),
        Event::Shielded => return Some(voice::SHIELDED),
        Event::Called(_) => return Some(voice::CALLED),
        Event::Protest(_) | Event::Visit(..) | Event::MayDock(_) => return None,
    };
    (volume > 0.02).then_some((name, volume))
}

/// Lines short enough for the screen.
fn wrap(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let length = |text: &str| text.chars().count();
    for word in shown(text).split_whitespace() {
        let last = lines.len() - 1;
        if !lines[last].is_empty() && length(&lines[last]) + length(word) >= LINE_LENGTH {
            lines.push(word.to_owned());
        } else {
            if !lines[last].is_empty() {
                lines[last].push(' ');
            }
            lines[last].push_str(word);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_wrapped() {
        let lines = wrap(THE_END);
        assert!(lines.len() > 1 && lines.iter().all(|line| line.chars().count() <= LINE_LENGTH));
        assert_eq!(
            lines.join(" "),
            shown(THE_END).split_whitespace().collect::<Vec<_>>().join(" ")
        );
    }

    #[test]
    fn the_computer_speaks_once() {
        let arrived = Player::default();
        let mut whole = arrived.clone();
        whole.autopilot = true;
        let mut broken = whole.clone();
        broken.systems[0] = POOR;
        assert_eq!(remark(&whole, &whole), None);
        assert_eq!(remark(&whole, &broken), Some(voice::DAMAGED));
        assert_eq!(remark(&broken, &broken), None);
        assert_eq!(remark(&whole, &arrived), Some(voice::ARRIVED));
        assert_eq!(remark(&arrived, &whole), None);
    }

    #[test]
    fn far_sounds_are_not_heard() {
        let at = |x: f64| sound(&Event::Spark([x, 0.0, 0.0]), [0.0; 3]);
        assert_eq!(at(0.0), Some(("SPLASH.WAV", 1.0)));
        assert_eq!(at(1e6), None);
    }
}

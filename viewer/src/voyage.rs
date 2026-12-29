//! The whole game: flying through space, and going aboard what is there.
//! Knows nothing of windows, like the indoor game.

use crate::cockpit::{Cockpit, Displays, clock};
use crate::film::Projector;
use crate::game::Tone;
use crate::hud::{GREEN, WHITE, centered, font, text};
use crate::library::{find_file, open_archive};
use crate::render::Frame;
use crate::session::{Session, seed};
use crate::sky::Sky;
use crate::starchart::Chart;
use anyhow::{Context, Result};
use parkan_formats::font::Font;
use parkan_formats::scenario;
use parkan_formats::starmap::StarMap;
use parkan_space::campaign::{Campaign, NoJump};
use parkan_space::flight::{Event, HATE, ITEMS};
use parkan_space::names::{self, ITEM_LIST};
use parkan_space::player::{Controls, Shares};
use parkan_space::vector::{Vector, distance};
use parkan_space::visit::{Place, Secret, Stay};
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

pub const HELP: [&str; 17] = [
    "ARROWS, MOUSE: TURN     PAGE UP, HOME: ROLL",
    "+ -: SPEED     X, *: BOOST     SPACE: FIRE",
    "ENTER: MISSILE     W: OTHER MISSILE     SHIFT: MINE",
    "I, O: DRONE OUT, BACK",
    "TAB, Z: TARGET SHIP     V: PLANET     A: AUTOPILOT",
    "D, /: DOCK     TO LAND, FLY INTO A PLANET SLOWLY",
    "C: PAY WHAT THE SHIP ASKS",
    "N: NOTES     M: STAR MAP     BACKSPACE: LOOK BACK",
    "F1: DAMAGE     F5, F9: SAVE, LOAD     K: MUSIC",
    "ENERGY: 0 ALL  S SHIELD  G GUN  B BOTH  E ENGINE",
    "F SHIELD+ENGINE  H GUN+RADAR  P RADAR+ENGINE  R RADAR",
    "",
    "ON FOOT: W A S D, MOUSE, SPACE, SHIFT, 1 2 3 4",
    "E: COMPUTER, TRADE, BACK TO THE SHIP",
    "",
    "ESC: CONTINUE     ENTER: START AGAIN     Q: QUIT",
    "LEFT, RIGHT: CHOOSE ONE OF TEN SAVED GAMES",
];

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
                        Place::Ship(_) => true,
                    }
            })
    }
}

/// Something shown over the game, which waits as long.
enum Page {
    Chart(Chart),
    Notes,
    Text(String),
    Computer,
    Trade,
}

/// What a line of a page does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Choice {
    Trade,
    Repair,
    Renew,
    Mission,
    TimeMachine,
    Teleport,
    Shield,
    Leave,
    Goods(usize),
}

/// A sound of the space game: its file, and how loud.
pub type Sound = (&'static str, f32);

pub struct Voyage {
    pub state: State,
    folder: PathBuf,
    scenes: Vec<Vec<scenario::Event>>,
    sky: Sky,
    cockpit: Cockpit,
    small: Font,
    large: Font,
    page: Option<Page>,
    cursor: usize,
    displays: Displays,
    messages: VecDeque<(String, f32)>,
    /// What was pressed since the last tick.
    pressed: Controls,
    mouse: [f64; 2],
    clock: f32,
    pub sounds: Vec<Sound>,
    pub films: Projector,
    /// Whether the film of the player's death was shown.
    is_mourned: bool,
}

fn read_scenes(game: &Path) -> Result<Vec<Vec<scenario::Event>>> {
    let archive = open_archive(game, "SPSCENAR.LIB")?;
    let read = |number: usize| {
        let name = format!("SCENAE{number:02}.EVE");
        let entry = archive.find(&name).with_context(|| format!("no {name}"))?;
        scenario::parse(&archive.read(entry)?).with_context(|| name)
    };
    (1..=SCENES).map(read).collect()
}

impl Voyage {
    pub fn open(folder: &Path, session: &Session) -> Result<Self> {
        let scenes = read_scenes(folder)?;
        let sky = Sky::open(folder)?;
        let mut voyage = Self {
            state: State { campaign: Campaign::new(seed(), scenes.clone()), stay: None },
            folder: folder.to_owned(),
            scenes,
            cockpit: Cockpit::open(folder, &session.library, sky.palette())?,
            sky,
            small: font(&open_archive(folder, "TOOLS.LIB")?, "SMALL.NFT")?,
            large: font(&session.library.system, "MEDIUM.NFT")?,
            page: None,
            cursor: 0,
            displays: Displays::default(),
            messages: VecDeque::new(),
            pressed: Controls::default(),
            mouse: [0.0; 2],
            clock: 0.0,
            sounds: Vec::new(),
            films: Projector::new(folder),
            is_mourned: false,
        };
        voyage.enter_system()?;
        Ok(voyage)
    }

    pub fn restart(&mut self, session: &mut Session) -> Result<()> {
        session.forget_visits();
        let campaign = Campaign::new(seed(), self.scenes.clone());
        self.load(State { campaign, stay: None })
    }

    /// Goes on with a saved game.
    pub fn load(&mut self, mut state: State) -> Result<()> {
        state.campaign.set_scenes(self.scenes.clone());
        self.state = state;
        (self.page, self.displays) = (None, Displays::default());
        self.messages.clear();
        self.films.stop();
        self.is_mourned = false;
        self.enter_system()
    }

    fn enter_system(&mut self) -> Result<()> {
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

    pub fn say(&mut self, text: impl Into<String>) {
        self.messages.push_back((text.into(), MESSAGE_TIME));
        while self.messages.len() > MOST_MESSAGES {
            self.messages.pop_front();
        }
    }

    /// Turns the ship to the right and down.
    pub fn turn(&mut self, right: f64, down: f64) {
        self.mouse = [self.mouse[0] + right * MOUSE, self.mouse[1] + down * MOUSE];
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
            axis(&[KeyCode::ArrowRight], &[KeyCode::ArrowLeft]) + mouse[0],
            axis(&[KeyCode::ArrowDown], &[KeyCode::ArrowUp]) + mouse[1],
            axis(&[KeyCode::PageUp], &[KeyCode::Home]),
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
            boost: is_held(&[KeyCode::KeyX, KeyCode::NumpadMultiply]),
            fire: is_held(&[KeyCode::Space]),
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
        let is_dead = if self.is_in_space() { self.is_over() } else { session.game.is_over() };
        if is_dead && !self.is_mourned {
            self.is_mourned = true;
            let name = if self.is_in_space() { "DEATH.NAV" } else { "DEATHW.NAV" };
            self.films.show([name.to_owned()]);
        }
        for (_, left) in &mut self.messages {
            *left -= seconds;
        }
        self.messages.retain(|(_, left)| *left > 0.0);
        if self.has_page() || !self.is_in_space() {
            return Ok(());
        }
        self.clock = (self.clock + seconds).min(TICK * MOST_TICKS as f32);
        while self.clock >= TICK && self.is_in_space() {
            self.clock -= TICK;
            let controls = self.controls(held);
            self.state.campaign.advance(&controls);
            self.sky.follow(&self.state.campaign.flight);
            self.follow_events(session)?;
        }
        Ok(())
    }

    fn follow_events(&mut self, session: &mut Session) -> Result<()> {
        let events = std::mem::take(&mut self.state.campaign.flight.events);
        let messages = std::mem::take(&mut self.state.campaign.messages);
        for message in messages {
            self.sounds.push(("DIALOG0.WAV", 0.4));
            self.say(message);
        }
        let ear = self.state.campaign.flight.player.position;
        for event in events {
            if let Some(sound) = sound(&event, ear) {
                self.sounds.push(sound);
            }
            let stay = match event {
                Event::Landed(body) => self.state.campaign.land(body),
                Event::Docked(ship) => self.state.campaign.board(ship),
                Event::MayDock(_) => {
                    if self.messages.iter().all(|(text, _)| text != "D: DOCK") {
                        self.say("D: DOCK");
                    }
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
        let name = self.name(&stay);
        session.game.say(format!("{name}. E: COMPUTER"));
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
            Place::Ship(_) => None,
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

    /// Returns whether the key had a meaning here.
    pub fn press(&mut self, session: &mut Session, key: KeyCode) -> Result<bool> {
        if self.films.is_showing() {
            self.films.stop();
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
            KeyCode::KeyW => player.missile = 1 - player.missile.min(1),
            KeyCode::ShiftLeft | KeyCode::ShiftRight => self.pressed.mine = true,
            KeyCode::KeyD | KeyCode::Slash | KeyCode::NumpadDivide => self.pressed.dock = true,
            KeyCode::KeyI | KeyCode::Insert => campaign.flight.launch_drone(),
            KeyCode::KeyO | KeyCode::Delete => campaign.flight.recall_drones(),
            KeyCode::KeyA => self.toggle_autopilot(),
            KeyCode::Backspace => self.displays.back = !self.displays.back,
            KeyCode::F1 => self.displays.damage = !self.displays.damage,
            KeyCode::Tab | KeyCode::ControlLeft | KeyCode::KeyZ => {
                campaign.choose_target(key == KeyCode::KeyZ);
                self.sounds.push(("MARK.WAV", 0.6));
            }
            KeyCode::KeyV => campaign.choose_planet(),
            KeyCode::KeyC => {
                let paid = campaign.accept();
                if !paid {
                    self.say("NOTHING TO PAY, OR NOT ENOUGH FUEL");
                }
            }
            KeyCode::KeyM => self.page = Some(Page::Chart(Chart::new(campaign))),
            KeyCode::KeyN => self.page = Some(Page::Notes),
            _ => return false,
        }
        true
    }

    fn toggle_autopilot(&mut self) {
        let campaign = &mut self.state.campaign;
        let player = &mut campaign.flight.player;
        if player.autopilot {
            player.autopilot = false;
            self.say("AUTOPILOT OFF");
        } else if player.target.is_none() {
            self.say("AUTOPILOT NEEDS A TARGET");
        } else {
            player.autopilot = true;
            self.say("AUTOPILOT ON");
        }
    }

    fn use_computer(&mut self, session: &mut Session) {
        if session.game.is_guarded() {
            session.game.say("ROBOTS GUARD THE COMPUTER");
        } else {
            self.sounds.push(("CONT.WAV", 0.5));
            (self.page, self.cursor) = (Some(Page::Computer), 0);
        }
    }

    fn press_in_page(&mut self, session: &mut Session, key: KeyCode) -> Result<()> {
        if let Some(Page::Chart(chart)) = &mut self.page {
            match key {
                KeyCode::Escape | KeyCode::KeyM => self.page = None,
                KeyCode::Enter => {
                    let system = chart.cursor;
                    return self.jump(system);
                }
                _ => chart.press(key),
            }
            return Ok(());
        }
        let choices = self.choices(session);
        match key {
            KeyCode::Escape | KeyCode::KeyE | KeyCode::KeyN => {
                let back = matches!(self.page, Some(Page::Trade)) && key == KeyCode::Escape;
                (self.page, self.cursor) = (back.then_some(Page::Computer), 0);
            }
            KeyCode::ArrowDown if !choices.is_empty() => {
                self.cursor = (self.cursor + 1) % choices.len();
            }
            KeyCode::ArrowUp if !choices.is_empty() => {
                self.cursor = (self.cursor + choices.len() - 1) % choices.len();
            }
            KeyCode::Enter | KeyCode::ArrowRight | KeyCode::ArrowLeft => {
                if let Some(&(choice, _)) = choices.get(self.cursor) {
                    return self.choose(session, choice, key == KeyCode::ArrowLeft);
                }
                if key == KeyCode::Enter {
                    self.page = None;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn jump(&mut self, system: usize) -> Result<()> {
        match self.state.campaign.jump(system) {
            Ok(()) => {
                self.page = None;
                self.sounds.push(("JUMP1.WAV", 0.8));
                self.enter_system()?;
                let name = names::system(&self.state.campaign.map, system);
                self.say(format!("SYSTEM {name}"));
            }
            Err(NoJump::Here) => self.page = None,
            // The map says why.
            Err(_) => self.sounds.push(("ERROR.WAV", 0.6)),
        }
        Ok(())
    }

    fn choose(&mut self, session: &mut Session, choice: Choice, back: bool) -> Result<()> {
        let Some(mut stay) = self.state.stay.take() else { return Ok(()) };
        let campaign = &mut self.state.campaign;
        let mut deal = Ok(());
        match choice {
            Choice::Trade => (self.page, self.cursor) = (Some(Page::Trade), 0),
            Choice::Repair => deal = campaign.repair(&stay),
            Choice::Renew => deal = campaign.renew_robots(&stay),
            Choice::Mission => campaign.accept_mission(&mut stay),
            Choice::Goods(item) if back => deal = campaign.sell(&stay, item),
            Choice::Goods(item) => deal = campaign.buy(&stay, item),
            Choice::TimeMachine => {
                campaign.go_back_in_time();
                stay.secret = None;
            }
            Choice::Shield => {
                campaign.story.finished = true;
                stay.secret = None;
                self.page = Some(Page::Text(THE_END.to_owned()));
                self.films.show(["FINAL.NAV".to_owned()]);
            }
            Choice::Leave | Choice::Teleport => {
                self.state.stay = Some(stay);
                self.leave(session)?;
                if choice == Choice::Teleport {
                    self.teleport()?;
                }
                return Ok(());
            }
        }
        self.state.stay = Some(stay);
        if let Err(error) = deal {
            self.sounds.push(("ERROR.WAV", 0.6));
            self.say(error.text());
        } else {
            self.sounds.push(("CLICK.WAV", 0.6));
        }
        for message in std::mem::take(&mut self.state.campaign.messages) {
            self.say(message);
        }
        self.cursor = self.cursor.min(self.choices(session).len().saturating_sub(1));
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

    fn choices(&self, session: &Session) -> Vec<(Choice, String)> {
        let campaign = &self.state.campaign;
        let Some(stay) = &self.state.stay else { return Vec::new() };
        match self.page {
            Some(Page::Trade) => {
                let price = |price: Option<u32>| match price {
                    None => "-".to_owned(),
                    Some(0) => "FREE".to_owned(),
                    Some(price) => price.to_string(),
                };
                let line = |(item, there, cost, pay): (usize, u32, _, _)| {
                    let own = campaign.flight.player.items[item];
                    let (name, cost, pay) = (ITEM_LIST[item].name, price(cost), price(pay));
                    let line =
                        format!("{name}: {there} HERE, COST {cost}; YOU HAVE {own}, GET {pay}");
                    (Choice::Goods(item), line)
                };
                campaign.goods(stay).into_iter().map(line).collect()
            }
            Some(Page::Computer) => {
                let mut choices = Vec::new();
                let is_colony = matches!(stay.place, Place::Planet(..)) && stay.secret.is_none();
                if is_colony {
                    choices.push((Choice::Trade, "TRADE".to_owned()));
                }
                if let Some(price) = campaign.repair_price(stay).filter(|_| is_colony) {
                    choices.push((Choice::Repair, format!("REPAIR THE SHIP FOR {price}")));
                }
                if is_colony && campaign.flight.player.items[parkan_space::economy::CORPSE] >= 2 {
                    choices.push((Choice::Renew, "MAKE A ROBOT OF TWO BROKEN ONES".to_owned()));
                }
                if stay.mission.is_some() {
                    choices.push((Choice::Mission, "ACCEPT THE MISSION".to_owned()));
                }
                let secret = match stay.secret {
                    Some(Secret::TimeMachine) => {
                        Some((Choice::TimeMachine, "START THE TIME MACHINE"))
                    }
                    Some(Secret::Teleport) => Some((Choice::Teleport, "USE THE TELEPORT")),
                    Some(Secret::Shield) => Some((Choice::Shield, "TURN OFF THE SHIELD")),
                    Some(Secret::Hegemount) | None => None,
                };
                if let Some((choice, text)) = secret.filter(|_| session.game.deeds().cleared) {
                    choices.push((choice, text.to_owned()));
                }
                if session.is_at_ship() {
                    choices.push((Choice::Leave, "BACK TO THE SHIP".to_owned()));
                }
                choices
            }
            _ => Vec::new(),
        }
    }

    pub fn draw_film(&self, frame: &mut Frame) {
        self.films.draw(frame);
        if self.films.is_in_cockpit() {
            let campaign = &self.state.campaign;
            let displays = Displays { back: true, ..self.displays };
            self.cockpit.draw(frame, &campaign.map, &campaign.flight, displays);
        }
    }

    /// Everything seen in space.
    pub fn draw_space(&self, frame: &mut Frame) {
        let flight = &self.state.campaign.flight;
        self.sky.draw(frame, flight, self.displays.back);
        self.cockpit.draw(frame, &self.state.campaign.map, flight, self.displays);
        let lines = self.messages.iter().flat_map(|(message, _)| wrap(message)).collect::<Vec<_>>();
        self.cockpit.say(frame, &lines.iter().map(String::as_str).collect::<Vec<_>>());
        if self.is_over() {
            self.cockpit.dead(frame);
        }
    }

    pub fn draw_page(&self, frame: &mut Frame, session: &Session) {
        let campaign = &self.state.campaign;
        let (title, body) = match &self.page {
            None => return,
            Some(Page::Chart(chart)) => {
                chart.draw(frame, [&self.small, &self.large], campaign);
                return;
            }
            Some(Page::Notes) => {
                let mission = campaign.mission.iter().map(|mission| &mission.text);
                let notes = campaign.notes.iter().rev().take(NOTES).chain(mission).cloned();
                let mut notes: Vec<_> = notes.collect();
                if notes.is_empty() {
                    notes.push("NOTHING YET. ASK SHIPS IN ORBIT FOR INFORMATION.".to_owned());
                }
                ("NOTES".to_owned(), notes)
            }
            Some(Page::Text(text)) => ("PARKAN".to_owned(), vec![text.clone()]),
            Some(Page::Trade) => {
                let help = "RIGHT, ENTER: BUY     LEFT: SELL     ESC: BACK";
                (format!("TRADE. YOU HAVE {} FUEL", campaign.fuel()), vec![help.to_owned()])
            }
            Some(Page::Computer) => {
                let Some(stay) = &self.state.stay else { return };
                (self.name(stay), self.computer_text(stay, session))
            }
        };
        for pixel in &mut frame.pixels {
            *pixel = *pixel >> 3 & 0x001f_1f1f;
        }
        centered(frame, &self.large, 30, GREEN, &title);
        let mut y = 80;
        for paragraph in body {
            for line in wrap(&paragraph) {
                text(frame, &self.small, [40, y], WHITE, &line);
                y += 14;
            }
            y += 8;
        }
        for (i, (_, line)) in self.choices(session).iter().enumerate() {
            let (mark, color) = if i == self.cursor { ("> ", GREEN) } else { ("  ", WHITE) };
            text(frame, &self.small, [40, y], color, &format!("{mark}{line}"));
            y += 15;
        }
        for (i, (message, _)) in self.messages.iter().enumerate() {
            centered(frame, &self.small, 415 + i * 14, GREEN, message);
        }
    }

    fn computer_text(&self, stay: &Stay, session: &Session) -> Vec<String> {
        let campaign = &self.state.campaign;
        let mut lines = vec![stay.news.clone()];
        if let Place::Planet(_, number) = stay.place {
            let (planet, store) = (&campaign.map.planets[number], &campaign.stores[number]);
            let relation = campaign.flight.relations[usize::from(stay.clan)];
            let attitude = match relation {
                _ if stay.own => "YOURS",
                ..HATE => "ENEMIES",
                HATE..=5 => "NEUTRAL",
                _ => "FRIENDS",
            };
            let clan = names::CLAN_NAMES[usize::from(planet.clan)];
            lines.push(format!("CLAN {clan}: {attitude}. FUEL: {}.", store.count(8)));
            lines.push(format!(
                "MINE: {} OF 5, {} ROBOTS. PLANT: {} OF 8, {} ROBOTS. MINERALS {}, ORGANIC {}.",
                planet.mine,
                planet.mine_robots,
                planet.plant,
                planet.plant_robots,
                planet.minerals,
                planet.organic
            ));
            if stay.secret.is_none() {
                lines.push(campaign.wishes(number));
            }
        }
        lines.extend(stay.mission.iter().map(|mission| mission.text.clone()));
        if !session.is_at_ship() {
            lines.push("YOUR SHIP IS WHERE YOU CAME IN.".to_owned());
        }
        lines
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
        Event::Protest(_) | Event::Visit(..) | Event::DroneBack | Event::MayDock(_) => return None,
    };
    (volume > 0.02).then_some((name, volume))
}

/// Lines short enough for the screen.
fn wrap(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.len() - 1;
        if !lines[last].is_empty() && lines[last].len() + word.len() >= LINE_LENGTH {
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
        assert!(lines.len() > 2 && lines.iter().all(|line| line.len() <= LINE_LENGTH));
        assert_eq!(lines.join(" "), THE_END.split_whitespace().collect::<Vec<_>>().join(" "));
    }

    #[test]
    fn far_sounds_are_not_heard() {
        let at = |x: f64| sound(&Event::Spark([x, 0.0, 0.0]), [0.0; 3]);
        assert_eq!(at(0.0), Some(("SPLASH.WAV", 1.0)));
        assert_eq!(at(1e6), None);
    }
}

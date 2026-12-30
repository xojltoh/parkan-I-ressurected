//! Which key does what. The games know each action by the key it has at first;
//! what the player chose instead is translated before they see it. Keys are
//! places on the keyboard, whatever letters the system has for them now.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use winit::event::KeyEvent;
use winit::keyboard::{Key, KeyCode, PhysicalKey};

/// Where keys have their own meanings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    Space,
    Foot,
}

pub struct Action {
    pub place: Place,
    /// For the file of options.
    name: &'static str,
    pub title: &'static str,
    /// The usual key, and others that do the same as long as it is that one.
    keys: &'static [KeyCode],
}

/// These always do the same, so that nobody gets lost.
const FIXED: [KeyCode; 3] = [KeyCode::Escape, KeyCode::F8, KeyCode::F9];

const fn space(name: &'static str, title: &'static str, keys: &'static [KeyCode]) -> Action {
    Action { place: Place::Space, name, title, keys }
}

const fn foot(name: &'static str, title: &'static str, keys: &'static [KeyCode]) -> Action {
    Action { place: Place::Foot, name, title, keys }
}

pub const ACTIONS: [Action; 60] = [
    space("fire", "FIRE", &[KeyCode::Space]),
    space("missile", "LAUNCH A MISSILE", &[KeyCode::Enter, KeyCode::NumpadEnter]),
    space("missile-kind", "OTHER MISSILE", &[KeyCode::KeyW]),
    space("mine", "DROP A MINE", &[KeyCode::ShiftLeft, KeyCode::ShiftRight]),
    space("faster", "FASTER", &[KeyCode::Equal, KeyCode::NumpadAdd]),
    space("slower", "SLOWER", &[KeyCode::Minus, KeyCode::NumpadSubtract]),
    space("boost", "BOOST", &[KeyCode::KeyX, KeyCode::NumpadMultiply, KeyCode::Digit8]),
    space("left", "TURN LEFT", &[KeyCode::Numpad4]),
    space("right", "TURN RIGHT", &[KeyCode::Numpad6]),
    space("up", "NOSE UP", &[KeyCode::Numpad8, KeyCode::ArrowUp]),
    space("down", "NOSE DOWN", &[KeyCode::Numpad2, KeyCode::ArrowDown]),
    space("roll-left", "ROLL LEFT", &[KeyCode::Home, KeyCode::Numpad7]),
    space("roll-right", "ROLL RIGHT", &[KeyCode::PageUp, KeyCode::Numpad9]),
    space("ship-next", "NEXT SHIP", &[KeyCode::ArrowRight, KeyCode::KeyZ]),
    space("ship-previous", "SHIP BEFORE", &[KeyCode::ArrowLeft]),
    space("ship-ahead", "SHIP AHEAD", &[KeyCode::ControlLeft]),
    space("planet", "NEXT PLANET", &[KeyCode::KeyV]),
    space("autopilot", "AUTOPILOT", &[KeyCode::KeyA]),
    space("dock", "DOCK AT A SHIP", &[KeyCode::KeyD, KeyCode::Slash, KeyCode::NumpadDivide]),
    space("pay", "PAY WHAT A SHIP ASKS", &[KeyCode::KeyC]),
    space("drone", "DRONE OUT", &[KeyCode::KeyI, KeyCode::Insert]),
    space("drone-back", "DRONE BACK", &[KeyCode::KeyO, KeyCode::Delete]),
    space("energy-all", "ENERGY FOR ALL", &[KeyCode::Digit0]),
    space("energy-shield", "ENERGY: SHIELD", &[KeyCode::KeyS]),
    space("energy-gun", "ENERGY: GUN", &[KeyCode::KeyG]),
    space("energy-engine", "ENERGY: ENGINE", &[KeyCode::KeyE]),
    space("energy-radar", "ENERGY: RADAR", &[KeyCode::KeyR]),
    space("energy-shield-gun", "ENERGY: SHIELD, GUN", &[KeyCode::KeyB]),
    space("energy-shield-engine", "ENERGY: SHIELD, ENGINE", &[KeyCode::KeyF]),
    space("energy-gun-radar", "ENERGY: GUN, RADAR", &[KeyCode::KeyH]),
    space("energy-engine-radar", "ENERGY: ENGINE, RADAR", &[KeyCode::KeyP]),
    space("look-back", "LOOK BACK", &[KeyCode::Backspace]),
    space("other-display", "OTHER DISPLAY", &[KeyCode::Tab]),
    space("connection", "DISPLAY: CONNECTION", &[KeyCode::F1]),
    space("hold", "DISPLAY: HOLD", &[KeyCode::F2]),
    space("map", "DISPLAY: STAR MAP", &[KeyCode::KeyM, KeyCode::F3]),
    space("planets", "DISPLAY: PLANETS", &[KeyCode::F4]),
    space("damage", "DISPLAY: DAMAGE", &[KeyCode::F5]),
    space("tracking", "DISPLAY: TARGET", &[KeyCode::F6]),
    space("menu", "DISPLAY: MENU", &[KeyCode::F7]),
    space("notes", "NOTES", &[KeyCode::KeyN]),
    space("cockpit", "HIDE THE COCKPIT", &[KeyCode::F10]),
    foot("ahead", "AHEAD", &[KeyCode::KeyW]),
    foot("back", "BACKWARDS", &[KeyCode::KeyS]),
    foot("left", "TO THE LEFT", &[KeyCode::KeyA]),
    foot("right", "TO THE RIGHT", &[KeyCode::KeyD]),
    foot("jump", "JUMP UP", &[KeyCode::Space]),
    foot("run", "RUN; SPYGLASS", &[KeyCode::ShiftLeft, KeyCode::ShiftRight]),
    foot("lie", "LIE DOWN, STAND UP", &[KeyCode::ControlLeft, KeyCode::ControlRight]),
    foot("climb", "CLIMB A WALL", &[KeyCode::KeyQ, KeyCode::Insert]),
    foot("computer", "COMPUTER", &[KeyCode::KeyE]),
    foot("machine-gun", "MACHINE GUN", &[KeyCode::Digit1]),
    foot("cannon", "CANNON", &[KeyCode::Digit2]),
    foot("rockets", "ROCKETS", &[KeyCode::Digit3]),
    foot("follow", "VIEW ALONG WITH ROCKETS", &[KeyCode::KeyX]),
    foot("aim-mark", "AIM MARK", &[KeyCode::Digit4]),
    foot("helmet", "HELMET", &[KeyCode::KeyH]),
    foot("light", "FULL BRIGHTNESS", &[KeyCode::KeyL]),
    foot("music", "MUSIC", &[KeyCode::KeyM, KeyCode::KeyK]),
    foot("entrance", "STUCK: TO THE ENTRANCE", &[KeyCode::Home]),
];

/// Letters on the keys of a Russian keyboard.
const LETTERS: [(KeyCode, char, char); 33] = [
    (KeyCode::KeyQ, 'q', 'й'),
    (KeyCode::KeyW, 'w', 'ц'),
    (KeyCode::KeyE, 'e', 'у'),
    (KeyCode::KeyR, 'r', 'к'),
    (KeyCode::KeyT, 't', 'е'),
    (KeyCode::KeyY, 'y', 'н'),
    (KeyCode::KeyU, 'u', 'г'),
    (KeyCode::KeyI, 'i', 'ш'),
    (KeyCode::KeyO, 'o', 'щ'),
    (KeyCode::KeyP, 'p', 'з'),
    (KeyCode::BracketLeft, '[', 'х'),
    (KeyCode::BracketRight, ']', 'ъ'),
    (KeyCode::KeyA, 'a', 'ф'),
    (KeyCode::KeyS, 's', 'ы'),
    (KeyCode::KeyD, 'd', 'в'),
    (KeyCode::KeyF, 'f', 'а'),
    (KeyCode::KeyG, 'g', 'п'),
    (KeyCode::KeyH, 'h', 'р'),
    (KeyCode::KeyJ, 'j', 'о'),
    (KeyCode::KeyK, 'k', 'л'),
    (KeyCode::KeyL, 'l', 'д'),
    (KeyCode::Semicolon, ';', 'ж'),
    (KeyCode::Quote, '\'', 'э'),
    (KeyCode::KeyZ, 'z', 'я'),
    (KeyCode::KeyX, 'x', 'ч'),
    (KeyCode::KeyC, 'c', 'с'),
    (KeyCode::KeyV, 'v', 'м'),
    (KeyCode::KeyB, 'b', 'и'),
    (KeyCode::KeyN, 'n', 'т'),
    (KeyCode::KeyM, 'm', 'ь'),
    (KeyCode::Comma, ',', 'б'),
    (KeyCode::Period, '.', 'ю'),
    (KeyCode::Backquote, '`', 'ё'),
];

/// The keys of actions that do not have their usual one.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Keys(BTreeMap<String, KeyCode>);

impl Action {
    fn id(&self) -> String {
        let place = match self.place {
            Place::Space => "space",
            Place::Foot => "foot",
        };
        format!("{place}.{}", self.name)
    }
}

impl Keys {
    pub fn of(&self, action: &Action) -> KeyCode {
        let chosen = self.0.get(&action.id()).copied();
        chosen.filter(|key| !FIXED.contains(key)).unwrap_or(action.keys[0])
    }

    /// Gives an action another key. What had that one gets the old one, so
    /// that each action can still be reached. Returns false for keys that
    /// nothing else may have.
    pub fn bind(&mut self, action: &Action, key: KeyCode) -> bool {
        if FIXED.contains(&key) {
            return false;
        }
        let old = self.of(action);
        let holder = ACTIONS.iter().find(|a| a.place == action.place && self.of(a) == key);
        if let Some(holder) = holder {
            self.set(holder, old);
        }
        self.set(action, key);
        true
    }

    fn set(&mut self, action: &Action, key: KeyCode) {
        if key == action.keys[0] {
            self.0.remove(&action.id());
        } else {
            self.0.insert(action.id(), key);
        }
    }

    /// The usual key for what a key does now; nothing if it does nothing.
    pub fn meaning(&self, place: Place, key: KeyCode) -> Option<KeyCode> {
        if self.0.is_empty() || FIXED.contains(&key) {
            return Some(key);
        }
        let mut here = ACTIONS.iter().filter(|action| action.place == place);
        if let Some(action) = here.clone().find(|action| self.of(action) == key) {
            return Some(action.keys[0]);
        }
        let is_free =
            here.any(|action| action.keys.contains(&key) && self.of(action) != action.keys[0]);
        (!is_free).then_some(key)
    }

    pub fn meanings(&self, place: Place, held: &HashSet<KeyCode>) -> HashSet<KeyCode> {
        held.iter().filter_map(|&key| self.meaning(place, key)).collect()
    }

    /// What is on the key that now does what the usual one did.
    pub fn title(&self, place: Place, usual: KeyCode) -> String {
        let action = ACTIONS.iter().find(|a| a.place == place && a.keys[0] == usual);
        title(action.map_or(usual, |action| self.of(action)))
    }
}

/// Whether an action can have this key.
pub fn may_be_chosen(key: KeyCode) -> bool {
    !FIXED.contains(&key)
}

/// What is on a key.
pub fn title(key: KeyCode) -> String {
    if let Some((_, latin, russian)) = LETTERS.iter().find(|(code, ..)| *code == key) {
        let latin = latin.to_ascii_uppercase();
        return if crate::russian::is_chosen() {
            format!("{latin}/{}", russian.to_uppercase())
        } else {
            latin.to_string()
        };
    }
    let name = match key {
        KeyCode::ShiftLeft => "SHIFT",
        KeyCode::ShiftRight => "RIGHT SHIFT",
        KeyCode::ControlLeft => "CTRL",
        KeyCode::ControlRight => "RIGHT CTRL",
        KeyCode::AltLeft => "ALT",
        KeyCode::AltRight => "RIGHT ALT",
        KeyCode::ArrowLeft => "ARROW LEFT",
        KeyCode::ArrowRight => "ARROW RIGHT",
        KeyCode::ArrowUp => "ARROW UP",
        KeyCode::ArrowDown => "ARROW DOWN",
        KeyCode::PageUp => "PAGE UP",
        KeyCode::PageDown => "PAGE DOWN",
        KeyCode::Equal => "+",
        KeyCode::Minus => "-",
        KeyCode::Slash => "/",
        KeyCode::Backslash => "\\",
        KeyCode::NumpadAdd => "NUM +",
        KeyCode::NumpadSubtract => "NUM -",
        KeyCode::NumpadMultiply => "NUM *",
        KeyCode::NumpadDivide => "NUM /",
        _ => {
            let name = format!("{key:?}");
            return match (name.strip_prefix("Digit"), name.strip_prefix("Numpad")) {
                (Some(digit), _) => digit.to_owned(),
                (_, Some(rest)) => format!("NUM {}", rest.to_uppercase()),
                _ => name.to_uppercase(),
            };
        }
    };
    name.to_owned()
}

/// The place on the keyboard; if the system does not tell it, that of the
/// letter, in Latin or Russian.
pub fn place_of(event: &KeyEvent) -> Option<KeyCode> {
    match (event.physical_key, &event.logical_key) {
        (PhysicalKey::Code(key), _) => Some(key),
        (_, Key::Character(text)) => of_letter(text),
        _ => None,
    }
}

fn of_letter(text: &str) -> Option<KeyCode> {
    let letter = text.chars().next()?.to_lowercase().next()?;
    let found = LETTERS.iter().find(|(_, latin, russian)| [*latin, *russian].contains(&letter));
    found.map(|&(key, ..)| key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(place: Place, name: &str) -> &'static Action {
        static ALL: [Action; ACTIONS.len()] = ACTIONS;
        ALL.iter().find(|action| action.place == place && action.name == name).unwrap()
    }

    #[test]
    fn no_key_has_two_meanings() {
        for place in [Place::Space, Place::Foot] {
            let mut seen = HashSet::new();
            for action in ACTIONS.iter().filter(|action| action.place == place) {
                for key in action.keys {
                    assert!(seen.insert(*key) && !FIXED.contains(key), "{key:?}");
                }
                assert!(crate::russian::has(action.title), "{}", action.title);
            }
        }
    }

    #[test]
    fn keys_change_places() {
        let mut keys = Keys::default();
        let (fire, dock) = (action(Place::Space, "fire"), action(Place::Space, "dock"));
        assert!(keys.bind(fire, KeyCode::KeyD));
        let meaning = |keys: &Keys, key| keys.meaning(Place::Space, key);
        assert_eq!(meaning(&keys, KeyCode::KeyD), Some(KeyCode::Space));
        assert_eq!(meaning(&keys, KeyCode::Space), Some(KeyCode::KeyD));
        assert_eq!(keys.of(dock), KeyCode::Space);
        assert_eq!(meaning(&keys, KeyCode::Slash), None, "it went with the other");
        assert_eq!(meaning(&keys, KeyCode::KeyA), Some(KeyCode::KeyA));
        assert_eq!(keys.meaning(Place::Foot, KeyCode::KeyD), Some(KeyCode::KeyD));
        // A key nobody had, or that is one of several.
        assert!(keys.bind(fire, KeyCode::KeyJ) && keys.bind(dock, KeyCode::Digit8));
        assert_eq!(meaning(&keys, KeyCode::KeyJ), Some(KeyCode::Space));
        assert_eq!(meaning(&keys, KeyCode::Digit8), Some(KeyCode::KeyD));
        assert_eq!(meaning(&keys, KeyCode::KeyX), Some(KeyCode::KeyX));
        assert_eq!([KeyCode::Space, KeyCode::KeyD].map(|key| meaning(&keys, key)), [None; 2]);
        assert!(!keys.bind(fire, KeyCode::Escape));
        // Back to what is usual, nothing is left.
        assert!(keys.bind(fire, KeyCode::Space) && keys.bind(dock, KeyCode::KeyD));
        assert_eq!(keys, Keys::default());
    }

    #[test]
    fn letters_of_any_layout_are_the_same_keys() {
        for text in ["w", "W", "ц", "Ц"] {
            assert_eq!(of_letter(text), Some(KeyCode::KeyW), "{text}");
        }
        assert_eq!(of_letter("ß"), None);
    }

    #[test]
    fn keys_have_titles() {
        let names = [KeyCode::KeyW, KeyCode::Digit4, KeyCode::Numpad6, KeyCode::F5, KeyCode::Space];
        assert_eq!(names.map(title), ["W", "4", "NUM 6", "F5", "SPACE"]);
        let mut keys = Keys::default();
        keys.bind(action(Place::Space, "dock"), KeyCode::KeyJ);
        assert_eq!(keys.title(Place::Space, KeyCode::KeyD), "J");
    }
}

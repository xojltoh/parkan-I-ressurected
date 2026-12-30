//! The screen where the player gives actions other keys.

use crate::hud::{GREEN, SCREEN, WHITE, centered, text, width};
use crate::keys::{self, ACTIONS, Action, Keys, Place};
use crate::menu::Choice;
use crate::render::Frame;
use parkan_formats::font::Font;
use winit::keyboard::KeyCode;

/// The left ends of the columns, and where the keys end in them.
const COLUMNS: [usize; 2] = [24, 332];
const WIDTH: usize = 284;
const TOP: usize = 70;
const PITCH: usize = 15;
const ROWS: usize = 21;
const TABS: [(Place, &str); 2] = [(Place::Space, "IN SPACE"), (Place::Foot, "ON FOOT")];
const TAB_ROW: usize = 40;
const TIPS_TOP: usize = 394;
const SPACE_TIPS: [&str; 4] = [
    "MOUSE: TURN     LEFT BUTTON: FIRE     RIGHT BUTTON: FREE THE MOUSE",
    "FREE MOUSE: CLICK A SHIP TO MARK IT, AGAIN TO SHOOT",
    "TO LAND, FLY INTO A PLANET SLOWLY",
    "F8, F9: SAVE, LOAD     ESC: MENU",
];
const FOOT_TIPS: [&str; 4] = [
    "MOUSE: LOOK     WHEEL: OTHER GUN",
    "LEFT BUTTON: LASER     RIGHT BUTTON: OTHER GUN",
    "TO TAKE OFF, WALK INTO THE COCKPIT",
    "F8, F9: SAVE, LOAD     ESC: MENU",
];
/// What the bottom row says, on the left and on the right.
const BOTTOM: [&str; 2] = ["DEL: THE USUAL KEYS", "ESC: BACK"];
const BOTTOM_ROW: usize = 462;
const ASKING: &str = "PRESS THE NEW KEY     ESC: LEAVE IT";
const EMPHASIS: u32 = 0x00ff_e040;

pub struct KeyPage {
    place: Place,
    cursor: usize,
    /// Whether the next key is for the action at the cursor.
    is_asking: bool,
}

impl Default for KeyPage {
    fn default() -> Self {
        Self::new(Place::Space)
    }
}

impl KeyPage {
    pub fn new(place: Place) -> Self {
        Self { place, cursor: 0, is_asking: false }
    }

    pub fn is_asking(&self) -> bool {
        self.is_asking
    }

    /// The actions here, by their numbers.
    fn actions(&self) -> Vec<(usize, &'static Action)> {
        static ALL: [Action; ACTIONS.len()] = ACTIONS;
        ALL.iter().enumerate().filter(|(_, action)| action.place == self.place).collect()
    }

    /// The row at a place of the screen.
    fn row(&self, [x, y]: [usize; 2]) -> Option<usize> {
        let line = y.checked_sub(TOP)? / PITCH;
        let column = COLUMNS.iter().position(|left| (*left..left + WIDTH).contains(&x))?;
        let row = column * ROWS + line;
        (line < ROWS && row < self.actions().len()).then_some(row)
    }

    pub fn point(&mut self, at: [usize; 2]) {
        if let Some(row) = self.row(at).filter(|_| !self.is_asking) {
            self.cursor = row;
        }
    }

    fn turn(&mut self) {
        let other = if self.place == Place::Space { Place::Foot } else { Place::Space };
        *self = Self::new(other);
    }

    pub fn click(&mut self, at: [usize; 2]) -> Option<Choice> {
        let is_left = at[0] < SCREEN[0] / 2;
        if std::mem::take(&mut self.is_asking) {
            return None;
        }
        if let Some(row) = self.row(at) {
            (self.cursor, self.is_asking) = (row, true);
        } else if (TAB_ROW..TAB_ROW + PITCH).contains(&at[1]) {
            if is_left != (self.place == Place::Space) {
                self.turn();
            }
        } else if at[1] >= BOTTOM_ROW {
            return Some(if is_left { Choice::ResetKeys } else { Choice::ShowOptions });
        }
        None
    }

    pub fn press(&mut self, key: KeyCode) -> Option<Choice> {
        let actions = self.actions();
        if self.is_asking {
            // Keys that cannot be given away are not heard.
            if key == KeyCode::Escape {
                self.is_asking = false;
            } else if keys::may_be_chosen(key) {
                self.is_asking = false;
                return Some(Choice::Bind(actions[self.cursor].0, key));
            }
            return None;
        }
        let count = actions.len();
        match key {
            KeyCode::Escape => return Some(Choice::ShowOptions),
            KeyCode::Delete | KeyCode::Backspace => return Some(Choice::ResetKeys),
            KeyCode::Tab => self.turn(),
            KeyCode::ArrowDown => self.cursor = (self.cursor + 1) % count,
            KeyCode::ArrowUp => self.cursor = (self.cursor + count - 1) % count,
            KeyCode::ArrowRight if self.cursor + ROWS < count => self.cursor += ROWS,
            KeyCode::ArrowLeft if self.cursor >= ROWS => self.cursor -= ROWS,
            KeyCode::Enter | KeyCode::Space => self.is_asking = true,
            _ => {}
        }
        None
    }

    pub fn draw(&self, frame: &mut Frame, font: &Font, keys: &Keys) {
        for pixel in &mut frame.pixels {
            *pixel = *pixel >> 3 & 0x001f_1f1f;
        }
        centered(frame, font, 18, WHITE, "KEYS");
        for (i, (place, title)) in TABS.into_iter().enumerate() {
            let middle = SCREEN[0] / 4 * (1 + 2 * i);
            let color = if place == self.place { EMPHASIS } else { GREEN };
            text(frame, font, [middle - width(font, title) / 2, TAB_ROW], color, title);
        }
        for (row, (_, action)) in self.actions().into_iter().enumerate() {
            let is_chosen = row == self.cursor;
            let (left, y) = (COLUMNS[row / ROWS], TOP + row % ROWS * PITCH);
            let key = keys.of(action);
            let color = if is_chosen { WHITE } else { GREEN };
            text(frame, font, [left, y], color, action.title);
            let title = if is_chosen && self.is_asking { "?".to_owned() } else { keys::title(key) };
            let color = if is_chosen { WHITE } else { EMPHASIS };
            text(frame, font, [left + WIDTH - width(font, &title), y], color, &title);
        }
        let tips = if self.place == Place::Space { SPACE_TIPS } else { FOOT_TIPS };
        for (i, tip) in tips.into_iter().enumerate() {
            centered(frame, font, TIPS_TOP + i * PITCH, GREEN, tip);
        }
        if self.is_asking {
            centered(frame, font, BOTTOM_ROW, WHITE, ASKING);
        } else {
            let [reset, back] = BOTTOM;
            text(frame, font, [COLUMNS[0], BOTTOM_ROW], WHITE, reset);
            let left = COLUMNS[1] + WIDTH - width(font, back);
            text(frame, font, [left, BOTTOM_ROW], WHITE, back);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_chosen_by_mouse_or_keyboard() {
        let mut page = KeyPage::new(Place::Space);
        assert_eq!(page.click([COLUMNS[0] + 5, TOP + PITCH + 2]), None);
        assert!(page.is_asking());
        assert_eq!(page.press(KeyCode::F9), None);
        assert_eq!(page.press(KeyCode::KeyJ), Some(Choice::Bind(1, KeyCode::KeyJ)));
        assert!(!page.is_asking());
        // The other games have their own rows.
        assert_eq!(page.press(KeyCode::Tab), None);
        page.press(KeyCode::Enter);
        let choice = page.press(KeyCode::ArrowUp);
        let Some(Choice::Bind(action, KeyCode::ArrowUp)) = choice else { panic!("{choice:?}") };
        assert_eq!((ACTIONS[action].place, ACTIONS[action].title), (Place::Foot, "AHEAD"));
        page.press(KeyCode::Space);
        assert_eq!(page.press(KeyCode::Escape), None, "it stays as it is");
        assert_eq!(page.press(KeyCode::Escape), Some(Choice::ShowOptions));
        assert_eq!(page.click([600, BOTTOM_ROW + 2]), Some(Choice::ShowOptions));
        assert_eq!(page.click([60, BOTTOM_ROW + 2]), Some(Choice::ResetKeys));
    }

    #[test]
    fn everything_fits_and_is_translated() {
        for place in [Place::Space, Place::Foot] {
            assert!(KeyPage::new(place).actions().len() <= 2 * ROWS);
        }
        let tips = SPACE_TIPS.into_iter().chain(FOOT_TIPS).chain(BOTTOM);
        for line in tips.chain(TABS.map(|(_, title)| title)).chain([ASKING, "KEYS"]) {
            assert!(crate::russian::has(line), "{line}");
        }
    }
}

//! What the two displays of the cockpit show, and how pages open. From
//! `414350` and `4098a0` in `PARKAN.EXE`.

use crate::controls::Signs;
use crate::display::Side;
use parkan_space::flight::FUEL;
use parkan_space::player::Player;

/// Pages without content go back to the menu after so many ticks.
const PATIENCE: u32 = 25;
/// A page opens to each side by so many pixels in a tick.
const GROWTH: [i32; 2] = [10, 8];

/// What a display can show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    /// What can be chosen with the mouse.
    Menu,
    /// The pilot of another ship.
    Connection,
    /// One of the things aboard.
    Hold,
    Planet,
    /// The player's ship.
    Damage,
    /// The ship that is the target.
    Tracking,
    /// Stars, or the planets here.
    Map,
    /// What is known about the star chosen on the map.
    Star,
}

/// A page that is still opening, over the one before.
#[derive(Clone, Copy)]
pub struct Opening {
    pub before: Page,
    /// Where it began.
    from: [usize; 2],
    ticks: i32,
}

impl Opening {
    /// The edges of what is open: left, top, right and bottom.
    pub fn window(&self) -> [i32; 4] {
        let [x, y] = self.from.map(|at| i32::try_from(at).unwrap_or(0));
        let [wide, high] = GROWTH.map(|side| side * self.ticks);
        [x - wide, y - high, x + wide, y + high]
    }

    fn is_over(&self, side: Side) -> bool {
        let [left, top, right, bottom] = self.window();
        let area = side.area().map(|edge| i32::try_from(edge).unwrap_or(0));
        left < area[0] && top < area[1] && right > area[2] && bottom > area[3]
    }
}

#[derive(Clone, Copy)]
struct Shown {
    page: Page,
    opening: Option<Opening>,
    /// For how many ticks there was nothing to show.
    idle: u32,
}

#[derive(Clone, Copy)]
pub struct Displays {
    shown: [Shown; 2],
    /// The one that keys are about.
    pub active: Side,
    /// Which of the things aboard is shown.
    pub item: usize,
    pub signs: Signs,
    /// Nothing but space is seen.
    pub is_open: bool,
    /// What another ship asks for can be sent.
    pub may_send: bool,
    /// Nobody answers in the ship that is seen.
    pub is_silent: bool,
    /// Where the mouse is, while it does not turn the ship.
    pub pointer: Option<[usize; 2]>,
    /// For how many seconds it has been at the same thing.
    pub rest: f32,
}

impl Default for Displays {
    fn default() -> Self {
        let shown = |side: Side| Shown {
            page: Page::Menu,
            opening: Some(Opening { before: Page::Menu, from: side.middle(), ticks: 0 }),
            idle: 0,
        };
        Self {
            shown: Side::BOTH.map(shown),
            active: Side::Left,
            item: FUEL,
            signs: Signs::default(),
            is_open: false,
            may_send: false,
            is_silent: false,
            pointer: None,
            rest: 0.0,
        }
    }
}

impl Displays {
    pub fn page(&self, side: Side) -> Page {
        self.shown[side as usize].page
    }

    pub fn pages(&self) -> [Page; 2] {
        self.shown.map(|shown| shown.page)
    }

    pub fn opening(&self, side: Side) -> Option<Opening> {
        self.shown[side as usize].opening
    }

    pub fn find(&self, page: Page) -> Option<Side> {
        Side::BOTH.into_iter().find(|&side| self.page(side) == page)
    }

    /// Shows a page, from the mouse on if that is on the display. Returns
    /// whether it was not there before.
    pub fn show(&mut self, side: Side, page: Page) -> bool {
        let from = self.pointer.filter(|&at| side.holds(at)).unwrap_or(side.middle());
        let shown = &mut self.shown[side as usize];
        shown.idle = 0;
        let is_new = shown.page != page;
        if is_new {
            shown.opening = Some(Opening { before: shown.page, from, ticks: 0 });
            shown.page = page;
        }
        is_new
    }

    /// Shows a page that the player did not ask for in the place of the map,
    /// beside a pilot or where nothing is, unless it is already there.
    pub fn offer(&mut self, page: Page) -> bool {
        let is_dealing = self.find(Page::Connection).is_some() && self.find(Page::Hold).is_some();
        if self.find(page).is_some() || page == Page::Tracking && is_dealing {
            return false;
        }
        let side = self
            .find(Page::Map)
            .or_else(|| self.find(Page::Connection).map(Side::other))
            .or_else(|| self.find(Page::Menu))
            .unwrap_or(Side::Left);
        self.show(side, page)
    }

    /// Shows the map on the display that has the keys, and what belongs to it
    /// on the other one.
    pub fn show_map(&mut self, is_near: bool) {
        self.show(self.active, Page::Map);
        self.show(self.active.other(), if is_near { Page::Planet } else { Page::Star });
    }

    /// Another ship is on the line, on the display that has the keys.
    pub fn connect(&mut self) -> bool {
        if let Some(side) = self.find(Page::Connection) {
            self.active = side;
        }
        self.show(self.active, Page::Connection)
    }

    /// Lets a tick pass.
    pub fn advance(&mut self, has_content: impl Fn(Page) -> bool) {
        // Without the map nobody knows which star it is about.
        if let Some(side) = self.find(Page::Star)
            && self.page(side.other()) != Page::Map
        {
            self.show(side, Page::Menu);
        }
        for side in Side::BOTH {
            let shown = &mut self.shown[side as usize];
            if let Some(opening) = &mut shown.opening {
                opening.ticks += 1;
                if opening.is_over(side) {
                    shown.opening = None;
                }
            }
            if has_content(shown.page) {
                shown.idle = 0;
            } else {
                shown.idle += 1;
                if shown.idle > PATIENCE {
                    self.show(side, Page::Menu);
                }
            }
        }
    }

    /// The next thing that is aboard, or the one before.
    pub fn turn(&mut self, player: &Player, is_forward: bool) {
        let count = player.items.len();
        let step = if is_forward { 1 } else { count - 1 };
        let others = (1..=count).map(|i| (self.item + i * step) % count);
        if let Some(item) = others.into_iter().find(|&item| player.items[item] > 0) {
            self.item = item;
        }
    }

    /// Shows the things aboard, beginning with one that is there.
    pub fn show_hold(&mut self, player: &Player) -> bool {
        if player.items[self.item] == 0 {
            self.turn(player, true);
        }
        self.show(self.active, Page::Hold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled() -> Displays {
        let mut displays = Displays::default();
        (0..20).for_each(|_| displays.advance(|_| true));
        displays
    }

    #[test]
    fn pages_open_from_the_middle_or_the_mouse() {
        let mut displays = settled();
        assert!(Side::BOTH.iter().all(|&side| displays.opening(side).is_none()));
        assert!(displays.show(Side::Left, Page::Damage));
        displays.advance(|_| true);
        let opening = displays.opening(Side::Left).unwrap();
        assert_eq!(opening.before, Page::Menu);
        assert_eq!(opening.window(), [89, 379, 109, 395]);
        assert!(!displays.show(Side::Left, Page::Damage), "it is already there");
        displays.pointer = Some([500, 400]);
        displays.show(Side::Right, Page::Planet);
        assert_eq!(displays.opening(Side::Right).unwrap().window(), [500, 400, 500, 400]);
        (0..40).for_each(|_| displays.advance(|_| true));
        assert!(displays.opening(Side::Right).is_none());
    }

    #[test]
    fn a_call_takes_both_displays() {
        let mut displays = settled();
        displays.active = Side::Right;
        displays.connect();
        displays.offer(Page::Tracking);
        assert_eq!(displays.pages(), [Page::Tracking, Page::Connection]);
        // Another ship calls while the keys are about the target.
        displays.active = Side::Left;
        displays.connect();
        assert_eq!(displays.active, Side::Right);
        displays.offer(Page::Hold);
        assert_eq!(displays.pages(), [Page::Hold, Page::Connection]);
        assert!(!displays.offer(Page::Tracking), "it would hide what is paid");
        displays.show(Side::Right, Page::Map);
        displays.offer(Page::Tracking);
        assert_eq!(displays.pages(), [Page::Hold, Page::Tracking], "it takes the map's place");
    }

    #[test]
    fn empty_pages_close() {
        let mut displays = settled();
        displays.show(Side::Left, Page::Tracking);
        displays.show(Side::Right, Page::Damage);
        (0..=PATIENCE).for_each(|_| displays.advance(|page| page != Page::Tracking));
        assert_eq!(displays.pages(), [Page::Menu, Page::Damage]);
    }

    #[test]
    fn the_map_takes_both_displays() {
        let mut displays = settled();
        displays.active = Side::Right;
        displays.show_map(false);
        assert_eq!(displays.pages(), [Page::Star, Page::Map]);
        displays.show_map(true);
        assert_eq!(displays.pages(), [Page::Planet, Page::Map]);
        displays.show_map(false);
        displays.advance(|_| true);
        assert_eq!(displays.pages(), [Page::Star, Page::Map]);
        displays.show(Side::Right, Page::Hold);
        displays.advance(|_| true);
        assert_eq!(displays.pages(), [Page::Menu, Page::Hold]);
    }

    #[test]
    fn only_things_aboard_are_shown() {
        let mut player = Player::default();
        player.items.fill(0);
        (player.items[2], player.items[FUEL]) = (1, 250);
        let mut displays = settled();
        displays.item = 0;
        displays.show_hold(&player);
        assert_eq!(displays.item, 2);
        displays.turn(&player, true);
        assert_eq!(displays.item, FUEL);
        displays.turn(&player, true);
        assert_eq!(displays.item, 2);
        displays.turn(&player, false);
        assert_eq!(displays.item, FUEL);
        player.items.fill(0);
        displays.turn(&player, true);
        assert_eq!(displays.item, FUEL);
    }
}

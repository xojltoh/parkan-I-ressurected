//! What the mouse does: it turns the ship, or points at things.

use super::{MOUSE, Page, Voyage};
use crate::controls::{self, Order, Signs};
use crate::display::Side;
use crate::pages::{self, Displays};
use crate::session::Session;
use anyhow::Result;
use parkan_space::flight::Flight;
use winit::keyboard::KeyCode;

impl Voyage {
    /// Whether the mouse is needed to point at something.
    pub fn is_pointing(&self) -> bool {
        self.has_page() || self.is_pointing && self.is_in_space() && !self.films.is_showing()
    }

    /// Turns the ship to the right and down.
    pub fn turn(&mut self, right: f64, down: f64) {
        self.mouse = [self.mouse[0] + right * MOUSE, self.mouse[1] + down * MOUSE];
    }

    /// The mouse was moved to a place on the screen of the original.
    pub fn point(&mut self, mouse: [usize; 2]) {
        if let Some(Page::Computer(computer)) = &mut self.page {
            computer.place.mouse = Some(mouse);
        }
        self.pointer = Some(mouse);
    }

    /// The cockpit with what the mouse and the messages add to it.
    pub(super) fn displays(&self) -> Displays {
        let mut displays = self.displays;
        displays.pointer = self.pointer.filter(|_| self.is_pointing());
        displays.may_send = self.may_send();
        displays.signs = Signs {
            may_dock: self.messages.iter().any(|(text, _)| text == "D: DOCK"),
            has_messages: !self.messages.is_empty(),
            ..self.displays.signs
        };
        displays
    }

    /// The right button, as in the original: it frees the mouse, and leads to
    /// the menu of the display.
    pub fn click_right(&mut self) {
        if self.has_page() || !self.is_in_space() || self.films.is_showing() || self.is_over() {
            return;
        }
        let display =
            Side::BOTH.into_iter().find(|side| self.pointer.is_some_and(|at| side.holds(at)));
        if !self.is_pointing {
            self.is_pointing = true;
            self.displays.is_open = false;
            self.mouse = [0.0; 2];
        } else if let Some(side) = display {
            self.displays.active = side;
        } else {
            self.is_pointing = false;
            return;
        }
        self.show(pages::Page::Menu);
    }

    pub fn click(&mut self, session: &mut Session) -> Result<()> {
        if let (Some(Page::Chart(chart)), Some(mouse)) = (&mut self.page, self.pointer) {
            // The first click chooses a star, the second one jumps.
            return match chart.at(mouse) {
                Some(star) if star == chart.cursor => self.jump(star),
                Some(star) => {
                    chart.cursor = star;
                    Ok(())
                }
                None => Ok(()),
            };
        }
        if let Some(Page::Computer(computer)) = &self.page {
            let content = self.content(computer, session);
            return match self.terminal.action(&computer.place, &content) {
                Some(action) => self.act(session, action),
                None => Ok(()),
            };
        }
        if self.has_page() || self.is_over() {
            return Ok(());
        }
        let Some(at) = self.pointer else { return Ok(()) };
        if let Some(side) = Side::BOTH.into_iter().find(|side| side.holds(at)) {
            self.displays.active = side;
        }
        match controls::order(at, self.displays.pages()) {
            Some(order) => self.follow_order(session, order),
            None => Ok(()),
        }
    }

    fn follow_order(&mut self, session: &mut Session, order: Order) -> Result<()> {
        let Flight { player, .. } = &mut self.state.campaign.flight;
        match order {
            Order::Press(key) => {
                self.press_in_space(key);
            }
            Order::Missile(kind) => {
                player.missile = kind;
                self.sounds.push(("SWITCH.WAV", 0.6));
            }
            Order::Speed(bar) => player.throttle = controls::throttle(bar, player),
            Order::Show(page) => self.show(page),
            Order::Turn(is_forward) => self.turn_page(is_forward),
            Order::Send => {
                if self.may_send() {
                    self.press_in_space(KeyCode::KeyC);
                }
            }
            Order::GoInside => {
                let stay = self.state.campaign.go_inside();
                return self.go_aboard(session, stay);
            }
            Order::Steer => self.is_pointing = false,
        }
        Ok(())
    }
}

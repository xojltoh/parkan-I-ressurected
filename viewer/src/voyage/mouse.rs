//! What the mouse does: it turns the ship, or points at things.

use super::{MOUSE, Page, Voyage};
use crate::cockpit::{near_in_window, on_radar};
use crate::controls::{self, Order, Shape, Signs};
use crate::display::Side;
use crate::pages::{self, Displays};
use crate::session::Session;
use anyhow::Result;
use parkan_space::flight::{Flight, Target};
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
        let pages = self.displays.pages();
        if self.pointer.map(|at| controls::order(at, pages)) != Some(controls::order(mouse, pages))
        {
            self.displays.rest = 0.0;
        }
        self.pointer = Some(mouse);
    }

    /// The cockpit with what the mouse and the messages add to it.
    pub(super) fn displays(&self) -> Displays {
        let mut displays = self.displays;
        displays.pointer = self.pointer.filter(|_| self.is_pointing());
        displays.may_send = self.may_send();
        displays.is_silent = self.heard.is_none();
        displays.signs = Signs {
            may_dock: self.may_dock(),
            shows_note: self.note.is_some(),
            ..self.displays.signs
        };
        displays
    }

    /// The right button (`402d04`): it frees the mouse, leads to the menu of a
    /// display, and lets the mouse steer again elsewhere.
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
            self.show(pages::Page::Menu);
        } else {
            self.is_pointing = false;
        }
    }

    /// The left button is not held any more.
    pub fn release(&mut self) {
        self.chart.stop();
    }

    /// Returns whether the ship shoots from now on.
    pub fn click(&mut self, session: &mut Session) -> Result<bool> {
        if let Some(Page::Computer(computer)) = &self.page {
            let content = self.content(computer, session);
            return match self.terminal.action(&computer.place, &content) {
                Some(action) => self.act(session, action).map(|()| false),
                None => Ok(false),
            };
        }
        if self.has_page() || self.is_over() {
            return Ok(false);
        }
        let Some(at) = self.pointer else { return Ok(false) };
        if let Some(side) = Side::BOTH.into_iter().find(|side| side.holds(at)) {
            self.displays.active = side;
        }
        match controls::order(at, self.displays.pages()) {
            Some(Order::Mark) => Ok(self.mark_or_shoot(at)),
            Some(order) => self.follow_order(session, order).map(|()| false),
            None => Ok(false),
        }
    }

    /// Marks the ship near the mouse. If it is marked, or there is none, the
    /// mouse goes back to the ship, and the gun is fired; the original does
    /// nothing more then.
    fn mark_or_shoot(&mut self, at: [usize; 2]) -> bool {
        let ship = near_in_window(self.flight(), at);
        if ship.is_some() && self.flight().player.target != ship.map(Target::Ship) {
            self.choose_ship(ship);
            return false;
        }
        self.steer();
        true
    }

    /// Whoever takes over ends the autopilot (`402b60`).
    fn steer(&mut self) {
        self.is_pointing = false;
        if self.flight().player.autopilot {
            self.toggle_autopilot();
        }
    }

    fn flight(&self) -> &Flight {
        &self.state.campaign.flight
    }

    /// How the mouse looks where it is.
    pub fn shape(&self) -> Shape {
        match self.pointer {
            Some(at) if !self.has_page() && self.is_pointing() => {
                controls::shape(at, self.displays.pages())
            }
            _ => Shape::Arrow,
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
            Order::Map(order) => return self.use_map(order),
            Order::Send => {
                if self.may_send() {
                    self.press_in_space(KeyCode::KeyC);
                }
            }
            Order::GoInside => {
                let stay = self.state.campaign.go_inside();
                return self.go_aboard(session, stay);
            }
            Order::Note(is_forward) => self.turn_note(is_forward),
            Order::Pick => {
                let ship = self.pointer.and_then(|at| on_radar(self.flight(), at));
                self.choose_ship(ship);
            }
            // A click, which shoots where it can.
            Order::Mark => {}
            Order::Steer => self.steer(),
        }
        Ok(())
    }
}

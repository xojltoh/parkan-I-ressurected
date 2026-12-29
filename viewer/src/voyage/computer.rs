//! What the computers in stations and ships say and do.

use super::{Page, THE_END, Voyage, voice};
use crate::session::Session;
use crate::terminal::{Action, Content, Goods, Place, Trade, View};
use anyhow::Result;
use parkan_space::campaign::Campaign;
use parkan_space::economy::CORPSE;
use parkan_space::flight::{EMBRYO, HATE};
use parkan_space::names;
use parkan_space::visit::{self, Secret, Stay};
use winit::keyboard::KeyCode;

/// A computer that is in use.
pub struct Use {
    /// It is the one of the player's ship.
    is_ours: bool,
    pub place: Place,
    /// How everything was before the trade, for those who cancel it.
    before: Option<Box<Campaign>>,
    /// How many robots were made in this trade.
    transformed: u32,
}

impl Voyage {
    pub(super) fn use_computer(&mut self, session: &mut Session) {
        let is_ours = match session.screen() {
            Some(is_ours) => is_ours,
            None if session.is_at_ship() => true,
            None => {
                session.game.say("NO COMPUTER HERE. STATIONS HAVE ONE FURTHER INSIDE.");
                return;
            }
        };
        if !is_ours && session.game.is_guarded() {
            session.game.say("ROBOTS GUARD THE COMPUTER");
            return;
        }
        self.sounds.push(("CONT.WAV", 0.5));
        let place = Place::default();
        self.page = Some(Page::Computer(Use { is_ours, place, before: None, transformed: 0 }));
    }

    /// The mouse was moved to a place on the screen of the original.
    pub fn point(&mut self, mouse: [usize; 2]) {
        if let Some(Page::Computer(computer)) = &mut self.page {
            computer.place.mouse = Some(mouse);
        }
        self.pointer = Some(mouse);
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
        let Some(Page::Computer(computer)) = &self.page else { return Ok(()) };
        let content = self.content(computer, session);
        match self.terminal.action(&computer.place, &content) {
            Some(action) => self.act(session, action),
            None => Ok(()),
        }
    }

    pub(super) fn press_in_computer(&mut self, session: &mut Session, key: KeyCode) -> Result<()> {
        let Some(Page::Computer(computer)) = &self.page else { return Ok(()) };
        let content = self.content(computer, session);
        let first = |actions: &[Action]| {
            let can = |&action: &Action| self.terminal.can(action, &computer.place, &content);
            actions.iter().copied().find(can)
        };
        let action = match (computer.place.view, key) {
            (_, KeyCode::Escape | KeyCode::KeyE) => Some(Action::Exit),
            (View::Trade, KeyCode::ArrowDown) => first(&[Action::NextGoods]),
            (View::Trade, KeyCode::ArrowUp) => first(&[Action::PreviousGoods]),
            (View::Trade, KeyCode::ArrowRight) => first(&[Action::Buy]),
            (View::Trade, KeyCode::ArrowLeft) => first(&[Action::Sell]),
            (View::Trade, KeyCode::KeyR) => first(&[Action::Repair]),
            (View::Trade, KeyCode::KeyT) => first(&[Action::Transform]),
            (View::Trade, KeyCode::Enter) => Some(Action::Accomplish),
            (_, KeyCode::ArrowDown | KeyCode::ArrowRight | KeyCode::PageDown) => {
                first(&[Action::Next])
            }
            (_, KeyCode::ArrowUp | KeyCode::ArrowLeft | KeyCode::PageUp) => {
                first(&[Action::Previous])
            }
            (_, KeyCode::Tab | KeyCode::KeyM) => first(&[Action::Switch]),
            (_, KeyCode::Enter) => first(&[Action::AcceptMission, Action::Special, Action::Bar]),
            _ => None,
        };
        action.map_or(Ok(()), |action| self.act(session, action))
    }

    fn act(&mut self, session: &mut Session, action: Action) -> Result<()> {
        let Some(Page::Computer(mut computer)) = self.page.take() else { return Ok(()) };
        let Some(mut stay) = self.state.stay.take() else { return Ok(()) };
        let count = self.state.campaign.goods(&stay).len();
        let place = &mut computer.place;
        let campaign = &mut self.state.campaign;
        let item = campaign.goods(&stay).get(place.goods).map(|goods| goods.0);
        let mut deal = Ok(());
        let mut stays = true;
        match (action, item) {
            (Action::Exit, _) if place.view == View::Trade => {
                if let Some(before) = computer.before.take() {
                    *campaign = *before;
                }
                (place.view, place.sheet) = (View::News, 0);
            }
            (Action::Exit, _) => stays = false,
            (Action::Accomplish, _) => {
                computer.before = None;
                (place.view, place.sheet) = (View::News, 0);
            }
            (Action::Switch, _) => {
                let is_news = place.view == View::News;
                (place.view, place.sheet) = (if is_news { View::Mission } else { View::News }, 0);
            }
            (Action::Next, _) => place.sheet += 1,
            (Action::Previous, _) => place.sheet = place.sheet.saturating_sub(1),
            (Action::AcceptMission, _) => {
                campaign.accept_mission(&mut stay);
                (place.view, place.sheet) = (View::News, 0);
            }
            (Action::Bar, _) if computer.is_ours => {
                self.state.stay = Some(stay);
                return self.leave(session);
            }
            (Action::Bar, _) => {
                computer.before = Some(Box::new(campaign.clone()));
                computer.transformed = 0;
                (place.view, place.goods) = (View::Trade, 0);
            }
            (Action::NextGoods, _) => place.goods = (place.goods + 1) % count.max(1),
            (Action::PreviousGoods, _) => {
                place.goods = (place.goods + count.max(1) - 1) % count.max(1);
            }
            (Action::Buy, Some(item)) => deal = campaign.buy(&stay, item),
            (Action::Sell, Some(item)) => deal = campaign.sell(&stay, item),
            (Action::Buy | Action::Sell, None) => {}
            (Action::Repair, _) => deal = campaign.repair(&stay),
            (Action::Transform, _) => {
                deal = campaign.renew_robots(&stay);
                computer.transformed += u32::from(deal.is_ok());
            }
            (Action::Restore, _) => {
                computer.transformed -= u32::from(campaign.undo_renewal());
            }
            (Action::Special, _) => {
                let secret = stay.secret;
                // The teleport stays when the player leaves through it.
                stay.secret = secret.filter(|secret| *secret == Secret::Teleport);
                self.state.stay = Some(stay);
                return self.use_secret(session, secret);
            }
        }
        self.state.stay = Some(stay);
        self.page = stays.then_some(Page::Computer(computer));
        let sound = if deal.is_err() { ("ERROR.WAV", 0.6) } else { ("CLICK.WAV", 0.6) };
        self.sounds.push(sound);
        if let Err(error) = deal {
            self.say(error.text());
        }
        for message in std::mem::take(&mut self.state.campaign.messages) {
            self.say(message);
        }
        Ok(())
    }

    fn use_secret(&mut self, session: &mut Session, secret: Option<Secret>) -> Result<()> {
        match secret {
            Some(Secret::TimeMachine) => {
                self.state.campaign.go_back_in_time();
                self.sounds.push(voice::TIME_MACHINE);
            }
            Some(Secret::Teleport) => {
                self.leave(session)?;
                self.teleport()?;
            }
            Some(Secret::Shield) => {
                self.state.campaign.story.finished = true;
                self.page = Some(Page::Text(THE_END.to_owned()));
                self.films.show(["FINAL.NAV".to_owned()]);
            }
            Some(Secret::Hegemount) | None => {}
        }
        Ok(())
    }

    pub(super) fn content(&self, computer: &Use, session: &Session) -> Content {
        let Some(stay) = &self.state.stay else { return Content::default() };
        let words = self.terminal.words;
        let message = self.messages.back().map(|(message, _)| message.clone());
        if computer.is_ours {
            // Some moons have no other computer.
            let mut news = vec![format!("{}. {}", self.name(stay), stay.news)];
            news.extend(self.notes());
            if !session.is_at_ship() {
                news.push("THE COCKPIT IS WHERE YOU CAME IN.".to_owned());
            }
            let bar = session.is_at_ship().then_some(words.cockpit);
            return Content { news, bar, message, ..Content::default() };
        }
        let special = match stay.secret {
            Some(Secret::TimeMachine) => Some("START THE TIME MACHINE"),
            Some(Secret::Teleport) => Some("USE THE TELEPORT"),
            Some(Secret::Shield) => Some("TURN OFF THE SHIELD"),
            Some(Secret::Hegemount) | None => None,
        };
        let is_colony = matches!(stay.place, visit::Place::Planet(..)) && stay.secret.is_none();
        let trade = computer.before.as_ref().map(|before| self.trade(computer, before, stay));
        Content {
            news: self.news(stay),
            mission: stay.mission.as_ref().map(|mission| mission.text.clone()),
            special: special.filter(|_| session.game.deeds().cleared),
            bar: is_colony.then_some(words.trade),
            trade,
            message,
        }
    }

    fn trade(&self, computer: &Use, before: &Campaign, stay: &Stay) -> Trade {
        let campaign = &self.state.campaign;
        let items = &campaign.flight.player.items;
        let goods = campaign.goods(stay).into_iter();
        let goods = goods.map(|(item, there, cost, pay)| Goods {
            item,
            there,
            here: items[item],
            cost,
            pay,
        });
        Trade {
            free: stay.own,
            goods: goods.collect(),
            cash: campaign.fuel(),
            balance: i64::from(campaign.fuel()) - i64::from(before.fuel()),
            parts: items[EMBRYO],
            corpses: items[CORPSE],
            can_transform: items[CORPSE] >= 2 && campaign.can_renew(stay),
            can_restore: computer.transformed > 0,
            repair: campaign.repair_price(stay),
        }
    }

    fn news(&self, stay: &Stay) -> Vec<String> {
        let campaign = &self.state.campaign;
        let mut news = vec![format!("{}. {}", self.name(stay), stay.news)];
        if let visit::Place::Planet(_, number) = stay.place {
            let (planet, store) = (&campaign.map.planets[number], &campaign.stores[number]);
            let relation = campaign.flight.relations[usize::from(stay.clan)];
            let attitude = match relation {
                _ if stay.own => "YOURS",
                ..HATE => "ENEMIES",
                HATE..=5 => "NEUTRAL",
                _ => "FRIENDS",
            };
            let clan = names::CLAN_NAMES[usize::from(planet.clan)];
            news.push(format!("CLAN {clan}: {attitude}. FUEL: {}.", store.count(8)));
            news.push(format!(
                "MINE: {} OF 5, {} ROBOTS. PLANT: {} OF 8, {} ROBOTS. MINERALS {}, ORGANIC {}.",
                planet.mine,
                planet.mine_robots,
                planet.plant,
                planet.plant_robots,
                planet.minerals,
                planet.organic
            ));
            if stay.secret.is_none() {
                news.push(campaign.wishes(number));
            }
        }
        news
    }
}

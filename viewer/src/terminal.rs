//! The computers in stations and ships, with the screens of the original.
//! What they say and do is up to the space game.

use crate::hud::{self, GREEN, RED, WHITE, fill, font, paint, paint_at, sprite, text};
use crate::library::{Library, find_file, is_russian, open_archive};
use crate::render::Frame;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::manual;
use parkan_formats::sprite::Sprite;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Left, top, right and bottom on the screen of the original.
type Area = [usize; 4];

const TITLE: Area = [75, 89, 345, 101];
const EXIT: Area = [470, 89, 563, 101];
const SPECIAL: Area = [211, 277, 428, 288];
const BAR: Area = [94, 320, 385, 332];
const NEXT: Area = [440, 313, 485, 333];
const PREVIOUS: Area = [527, 313, 572, 333];
const REPAIR: Area = [80, 296, 393, 308];
const ACCEPT: Area = [80, 321, 393, 333];
/// Where text is written, above the bar for what is special.
const PAPER: Area = [76, 120, 562, 300];
const LINE: usize = 11;
/// So many lines are above the bar for what is special.
const SHORT: usize = 13;
const LONG: usize = 17;
const TERM: u32 = 0x00f0_d060;
/// Middle of the picture of what is traded.
const GOODS: [usize; 2] = [320, 180];

/// Pictures of goods in `INVENT.LIB`, in the order of the space game.
const GOODS_PICTURES: [&str; 26] = [
    "ROCKET1", "ROCKET2", "DRON1", "DRON2", "DRON3", "DRON4", "SPARE", "CORPSE", "FUEL", "GEOLOG",
    "TECHNOL", "ENGENER", "SCIENTIS", "S_JUMPER", "REPAIR", "A_FACT1", "GENERAT", "NUCL_GUN",
    "A_FACT2", "PRTN_GUN", "A_FACT4", "L_JUMPER", "LASR_GUN", "RADAR", "TIME_KEY", "PENETRAT",
];
const PICTURES: [&str; 25] = [
    "FON1_1", "FON2_1", "FON3_1", "NACCG_1", "NACCY_1", "NSPECG_1", "NSPECY_1", "NNEXTY_1",
    "NNEXTR_1", "NPREVY_1", "NPREVR_1", "SREPY_1", "SACCY_1", "EREPY_1", "EACCY_1", "SHREP1",
    "SHREP2", "SLY_1", "SRY_1", "SUY_1", "SDY_1", "SCRPLY_1", "SCRPRY_1", "RREP", "SEL",
];

/// What is written on the screens, as in the original.
pub struct Words {
    pub news: &'static str,
    pub guide: &'static str,
    pub mission: &'static str,
    pub no_mission: &'static str,
    accept_mission: &'static str,
    exit: &'static str,
    pub trade: &'static str,
    transfer_title: &'static str,
    trade_title: &'static str,
    pub cockpit: &'static str,
    cancel: &'static str,
    goods: &'static str,
    storage: &'static str,
    ship: &'static str,
    cash: &'static str,
    price: &'static str,
    quantity: &'static str,
    parts: &'static str,
    corpses: &'static str,
    transform: &'static str,
    repair: &'static str,
    accomplish: &'static str,
    balance: &'static str,
    /// Of goods, in the order of the space game.
    names: [&'static str; 26],
}

const ENGLISH: Words = Words {
    news: "Information:",
    guide: "Pilot's guide:",
    mission: "And what about this mission ?",
    no_mission: "No mission available now",
    accept_mission: "Yes, I accept this mission !",
    exit: "Exit",
    trade: "Exchange & repair operations",
    transfer_title: "Transfer mode",
    trade_title: "Trading & repair operations",
    cockpit: "Back to the cockpit",
    cancel: "Cancel",
    goods: "Goods name:",
    storage: "At the storage:",
    ship: "At the Parkan:",
    cash: "Our cash",
    price: "Price",
    quantity: "Quantity",
    parts: "Spare parts",
    corpses: "Corpses",
    transform: "Transform",
    repair: "Repair the Parkan",
    accomplish: "Accomplish",
    balance: "Balance",
    names: [
        "Missile RM1004",
        "Missile RM1606",
        "Drone: Skat",
        "Drone: Flea",
        "Drone: Leaf",
        "Drone: Cake",
        "Mechanical embryo",
        "Robot's corpse",
        "Fuel",
        "GEOLOG transmog",
        "TECHNOLOG transmog",
        "ENGINEER transmog",
        "SCIENTIST transmog",
        "Small JUMPER",
        "Recovery Unit",
        "WANDERER's part",
        "POWER generator",
        "Nuclear GUN",
        "WANDERER's part",
        "Proton GUN",
        "WANDERER's part",
        "Large JUMPER",
        "Laser GUN",
        "Super RADAR",
        "Time Machine KEY",
        "Shield PENETRATOR",
    ],
};

const RUSSIAN: Words = Words {
    news: "Информация:",
    guide: "Памятка пилота:",
    mission: "Предлагаемая миссия:",
    no_mission: "Миссий нет",
    accept_mission: "Миссию принимаю",
    exit: "Выход",
    trade: "Торговые и ремонтные операции",
    transfer_title: "Режим передачи",
    trade_title: "Режим торговли, обмена и ремонта",
    cockpit: "Вернуться в кабину",
    cancel: "Отмена",
    goods: "Тип товара",
    storage: "На складе:",
    ship: "На Паркане:",
    cash: "Топливо",
    price: "Цена",
    quantity: "Количество",
    parts: "Механозародыши",
    corpses: "Обломки",
    transform: "Восстановить",
    repair: "Восстановить Паркан",
    accomplish: "Завершить",
    balance: "Итого",
    names: [
        "Ракета RM1004",
        "Ракета RM1606",
        "Дрон: Скат",
        "Дрон: Моль",
        "Дрон: Лист",
        "Дрон: Кекс",
        "Механозародыш",
        "Обломки робота",
        "Топливо",
        "Картридж ГЕОЛОГА",
        "Картридж ТЕХНОЛОГА",
        "Картридж ИНЖЕНЕРА",
        "Картридж УЧЕНОГО",
        "Джампер",
        "Ремонтный робот",
        "Часть от WANDERER",
        "Генератор МОЩНОСТИ",
        "Ядерная ПУШКА",
        "Часть от WANDERER",
        "Протонная ПУШКА",
        "Часть от WANDERER",
        "Суперджампер",
        "Лазерная ПУШКА",
        "Суперрадар",
        "Временной активатор",
        "Силовой ПРОБОЙНИК",
    ],
};

/// What can be pressed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// Leaves the computer, or the trade without a deal.
    Exit,
    /// From news to the mission and back.
    Switch,
    Next,
    Previous,
    AcceptMission,
    Special,
    /// The long bar: to the trade, or to the cockpit.
    Bar,
    NextGoods,
    PreviousGoods,
    Buy,
    Sell,
    Repair,
    Transform,
    Restore,
    Accomplish,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum View {
    #[default]
    News,
    Mission,
    Trade,
}

/// What one is looking at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    pub view: View,
    pub sheet: usize,
    pub goods: usize,
    /// Where the mouse is on the screen of the original.
    pub mouse: Option<[usize; 2]>,
}

/// What there is to say.
#[derive(Default)]
pub struct Content {
    pub news: Vec<String>,
    pub mission: Option<String>,
    pub special: Option<&'static str>,
    pub bar: Option<&'static str>,
    pub trade: Option<Trade>,
    pub message: Option<String>,
}

pub struct Trade {
    /// Nothing costs anything.
    pub free: bool,
    pub goods: Vec<Goods>,
    pub cash: u32,
    /// Since the trade began.
    pub balance: i64,
    pub parts: u32,
    pub corpses: u32,
    pub can_transform: bool,
    pub can_restore: bool,
    pub repair: Option<u32>,
}

pub struct Goods {
    pub item: usize,
    pub there: u32,
    pub here: u32,
    pub cost: Option<u32>,
    pub pay: Option<u32>,
}

struct Button {
    action: Action,
    area: Area,
    /// Shown while the mouse is there.
    picture: &'static str,
}

pub struct Terminal {
    pictures: HashMap<&'static str, Sprite>,
    goods: Vec<Sprite>,
    guide: Vec<(manual::Page, Option<Sprite>)>,
    font: Font,
    palette: Palette,
    pub words: &'static Words,
}

type Line = Vec<(u32, String)>;

impl Terminal {
    pub fn open(game: &Path, library: &Library) -> Result<Self> {
        let archive = open_archive(game, "COMP.LIB")?;
        let picture = |name| Ok((name, sprite(&archive, &format!("{name}.NGB"))?));
        let goods = open_archive(game, "INVENT.LIB")?;
        let (guide, words) =
            if is_russian(game)? { ("PARKANR.HLP", &RUSSIAN) } else { ("PARKANE.HLP", &ENGLISH) };
        let guide = find_file(game, guide)?.with_context(|| format!("no {guide}"))?;
        Ok(Self {
            pictures: PICTURES.into_iter().map(picture).collect::<Result<_>>()?,
            goods: GOODS_PICTURES
                .iter()
                .map(|name| sprite(&goods, &format!("{name}.INV")))
                .collect::<Result<_>>()?,
            guide: read_guide(&guide, &open_archive(game, "HELP.LIB")?)?,
            font: font(&open_archive(game, "TOOLS.LIB")?, "SMALL.NFT")?,
            palette: library.palette.clone(),
            words,
        })
    }

    pub fn sheets(&self, place: &Place, content: &Content) -> usize {
        match place.view {
            View::News => self.news(content).len() + self.guide.len(),
            View::Mission => self.mission(content).len(),
            View::Trade => 1,
        }
    }

    /// What the player presses, if there is anything.
    pub fn action(&self, place: &Place, content: &Content) -> Option<Action> {
        let [x, y] = place.mouse?;
        let inside = |button: &Button| {
            let [left, top, right, bottom] = button.area;
            // A little more than is drawn, as the letters are small.
            (left.saturating_sub(6)..=right + 6).contains(&x)
                && (top.saturating_sub(3)..=bottom + 3).contains(&y)
        };
        self.buttons(place, content).into_iter().find(inside).map(|button| button.action)
    }

    pub fn can(&self, action: Action, place: &Place, content: &Content) -> bool {
        self.buttons(place, content).iter().any(|button| button.action == action)
    }

    fn buttons(&self, place: &Place, content: &Content) -> Vec<Button> {
        let mut buttons = vec![(Action::Exit, EXIT, "")];
        if let (View::Trade, Some(trade)) = (place.view, &content.trade) {
            let wide =
                |area: Area| if trade.free { [area[0], area[1], 560, area[3]] } else { area };
            let kind = |free, paid| if trade.free { free } else { paid };
            buttons.push((Action::Accomplish, wide(ACCEPT), kind("EACCY_1", "SACCY_1")));
            if trade.repair.is_some() {
                buttons.push((Action::Repair, wide(REPAIR), kind("EREPY_1", "SREPY_1")));
            }
            if trade.can_transform {
                buttons.push((Action::Transform, [359, 275, 393, 289], "SCRPRY_1"));
            }
            if trade.can_restore {
                buttons.push((Action::Restore, [246, 275, 280, 289], "SCRPLY_1"));
            }
            if !trade.goods.is_empty() {
                buttons.extend([
                    (Action::Sell, [252, 232, 274, 264], "SLY_1"),
                    (Action::NextGoods, [282, 244, 312, 264], "SDY_1"),
                    (Action::PreviousGoods, [326, 232, 358, 252], "SUY_1"),
                    (Action::Buy, [368, 232, 390, 264], "SRY_1"),
                ]);
            }
        } else {
            if content.mission.is_some() {
                buttons.push((Action::Switch, TITLE, ""));
            }
            if place.sheet + 1 < self.sheets(place, content) {
                buttons.push((Action::Next, NEXT, "NNEXTY_1"));
            }
            if place.sheet > 0 {
                buttons.push((Action::Previous, PREVIOUS, "NPREVY_1"));
            }
            if place.view == View::Mission && content.mission.is_some() {
                buttons.push((Action::AcceptMission, SPECIAL, "NACCY_1"));
            }
            if self.has_special(place, content) {
                buttons.push((Action::Special, SPECIAL, "NACCY_1"));
            }
            if content.bar.is_some() {
                buttons.push((Action::Bar, BAR, "NSPECY_1"));
            }
        }
        let button = |(action, area, picture)| Button { action, area, picture };
        buttons.into_iter().map(button).collect()
    }

    /// The first sheets of news have what is special, not the guide.
    fn has_special(&self, place: &Place, content: &Content) -> bool {
        place.view == View::News
            && content.special.is_some()
            && place.sheet < self.news(content).len()
    }

    fn news(&self, content: &Content) -> Vec<Vec<Line>> {
        self.fold(&content.news, content.special.is_some())
    }

    fn mission(&self, content: &Content) -> Vec<Vec<Line>> {
        let text = content.mission.as_deref().unwrap_or(self.words.no_mission);
        self.fold(&[text.to_owned()], content.mission.is_some())
    }

    /// Paragraphs on as many sheets as they need, but one at least.
    fn fold(&self, paragraphs: &[String], is_short: bool) -> Vec<Vec<Line>> {
        let mut lines: Vec<Line> = Vec::new();
        for paragraph in paragraphs {
            if !lines.is_empty() {
                lines.push(Vec::new());
            }
            let wrapped = hud::wrap(&self.font, paragraph, PAPER[2] - PAPER[0]);
            lines.extend(wrapped.into_iter().map(|line| vec![(WHITE, line)]));
        }
        let size = if is_short { SHORT } else { LONG };
        let sheets: Vec<_> = lines.chunks(size).map(<[Line]>::to_vec).collect();
        if sheets.is_empty() { vec![Vec::new()] } else { sheets }
    }

    pub fn draw(&self, frame: &mut Frame, place: &Place, content: &Content) {
        let pointed = self.action(place, content);
        let buttons = self.buttons(place, content);
        let lit = buttons.iter().find(|button| Some(button.action) == pointed);
        if let (View::Trade, Some(trade)) = (place.view, &content.trade) {
            self.show(frame, if trade.free { "FON3_1" } else { "FON2_1" });
            self.trade_pictures(frame, place, trade);
            self.light(frame, lit);
            self.trade_text(frame, place, trade);
        } else {
            self.show(frame, "FON1_1");
            self.sheet(frame, place, content);
            self.light(frame, lit);
            self.bars(frame, place, content);
        }
        for button in &buttons {
            if Some(button.action) == pointed && button.picture.is_empty() {
                let [left, _, right, bottom] = button.area;
                (left..=right).for_each(|x| fill(frame, [x, bottom + 1], GREEN));
            }
        }
        if let Some(message) = &content.message {
            hud::centered(frame, &self.font, 358, GREEN, message);
        }
    }

    fn show(&self, frame: &mut Frame, name: &str) {
        if let Some(picture) = self.pictures.get(name) {
            paint(frame, picture, &self.palette);
        }
    }

    fn light(&self, frame: &mut Frame, button: Option<&Button>) {
        if let Some(button) = button {
            self.show(frame, button.picture);
        }
    }

    /// The page of news or of the guide, and the pictures below it.
    fn sheet(&self, frame: &mut Frame, place: &Place, content: &Content) {
        let words = self.words;
        let (title, sheets) = match place.view {
            View::Mission => (words.mission, self.mission(content)),
            _ => (words.news, self.news(content)),
        };
        let mut title = title;
        if let Some(lines) = sheets.get(place.sheet) {
            self.lines(frame, lines);
        } else if let Some((page, picture)) = self.guide.get(place.sheet - sheets.len()) {
            title = words.guide;
            if let Some(picture) = picture {
                paint(frame, picture, &self.palette);
            }
            let color = |color| [WHITE, TERM, RED][usize::from(color).min(2)];
            let line = |line: &Vec<manual::Run>| {
                line.iter().map(|run| (color(run.color), run.text.clone())).collect()
            };
            self.lines(frame, &page.lines.iter().map(line).collect::<Vec<_>>());
        }
        self.label(frame, TITLE, GREEN, title);
        self.label(frame, EXIT, GREEN, words.exit);
        if place.sheet + 1 >= self.sheets(place, content) {
            self.show(frame, "NNEXTR_1");
        }
        if place.sheet == 0 {
            self.show(frame, "NPREVR_1");
        }
        let accepts = place.view == View::Mission && content.mission.is_some();
        if accepts || self.has_special(place, content) {
            self.show(frame, "NACCG_1");
        }
        if content.bar.is_some() {
            self.show(frame, "NSPECG_1");
        }
    }

    fn bars(&self, frame: &mut Frame, place: &Place, content: &Content) {
        if place.view == View::Mission && content.mission.is_some() {
            self.label(frame, SPECIAL, GREEN, self.words.accept_mission);
        } else if let Some(special) = content.special.filter(|_| self.has_special(place, content)) {
            self.label(frame, SPECIAL, GREEN, special);
        }
        if let Some(bar) = content.bar {
            self.label(frame, BAR, GREEN, bar);
        }
    }

    fn lines(&self, frame: &mut Frame, lines: &[Line]) {
        for (i, line) in lines.iter().enumerate() {
            let mut x = PAPER[0];
            for (color, run) in line {
                text(frame, &self.font, [x, PAPER[1] + i * LINE], *color, run);
                x += hud::width(&self.font, run);
            }
        }
    }

    fn trade_pictures(&self, frame: &mut Frame, place: &Place, trade: &Trade) {
        if let Some(picture) =
            trade.goods.get(place.goods).and_then(|goods| self.goods.get(goods.item))
        {
            let [x, y] = GOODS;
            let place = [x - picture.width / 2, y - picture.height / 2];
            paint_at(frame, picture, place, &self.palette);
        } else {
            self.show(frame, "SEL");
        }
        if !trade.can_transform && !trade.can_restore {
            self.show(frame, "RREP");
        }
        if trade.repair.is_none() {
            self.show(frame, if trade.free { "SHREP2" } else { "SHREP1" });
        }
    }

    fn trade_text(&self, frame: &mut Frame, place: &Place, trade: &Trade) {
        let words = self.words;
        let mut label = |area: Area, color, line: &str| self.label(frame, area, color, line);
        let title = if trade.free { words.transfer_title } else { words.trade_title };
        label(TITLE, GREEN, title);
        label(EXIT, GREEN, words.cancel);
        label([72, 114, 190, 126], GREEN, words.goods);
        label([72, 133, 240, 145], GREEN, words.storage);
        label([399, 133, 569, 145], GREEN, words.ship);
        label([399, 155, 498, 167], GREEN, words.cash);
        label([506, 155, 569, 167], WHITE, &trade.cash.to_string());
        for (x, i) in [(70, 0), (399, 1)] {
            label([x, 188, x + 99, 200], GREEN, words.price);
            label([x, 213, x + 99, 225], GREEN, words.quantity);
            if let Some(goods) = trade.goods.get(place.goods) {
                let price = [goods.cost, goods.pay][i].map_or("-".to_owned(), |p| p.to_string());
                let count = [goods.there, goods.here][i].to_string();
                let x = [177, 506][i];
                label([x, 188, x + 63, 200], WHITE, &price);
                label([x, 213, x + 63, 225], WHITE, &count);
            }
        }
        if let Some(goods) = trade.goods.get(place.goods) {
            label([196, 114, 569, 126], WHITE, words.names[goods.item]);
        }
        label([59, 276, 192, 288], GREEN, words.parts);
        label([200, 276, 239, 288], WHITE, &trade.parts.to_string());
        label([281, 276, 358, 288], GREEN, words.transform);
        label([400, 276, 440, 288], WHITE, &trade.corpses.to_string());
        label([447, 276, 580, 288], GREEN, words.corpses);
        let right = if trade.free { 560 } else { 393 };
        if let Some(price) = trade.repair {
            label([80, 296, right, 308], GREEN, words.repair);
            if !trade.free {
                label([430, 296, 509, 308], GREEN, words.price);
                label([517, 296, 580, 308], WHITE, &price.to_string());
            }
        }
        label([80, 321, right, 333], GREEN, words.accomplish);
        if !trade.free {
            label([430, 321, 509, 333], GREEN, words.balance);
            let color = if trade.balance < 0 { RED } else { WHITE };
            label([517, 321, 580, 333], color, &trade.balance.to_string());
        }
    }

    /// Text in the middle of an area.
    fn label(&self, frame: &mut Frame, area: Area, color: u32, line: &str) {
        let [left, top, right, bottom] = area;
        let x = ((left + right).saturating_sub(hud::width(&self.font, line)) / 2).max(left);
        let y = (top + bottom).saturating_sub(self.font.height) / 2;
        text(frame, &self.font, [x, y], color, line);
    }
}

fn read_guide(path: &Path, pictures: &Archive) -> Result<Vec<(manual::Page, Option<Sprite>)>> {
    let data = fs::read(path).with_context(|| path.display().to_string())?;
    let pages = manual::parse(&data).with_context(|| path.display().to_string())?;
    let page = |page: manual::Page| {
        let picture = page.picture.as_ref().map(|name| sprite(pictures, name)).transpose()?;
        Ok((page, picture))
    };
    pages.into_iter().map(page).collect()
}

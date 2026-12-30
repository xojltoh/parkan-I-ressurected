//! The window: what is new, which game to play, and the button for it.

use crate::notes::{self, Line};
use crate::play;
use crate::release::{PAGE, Version};
use crate::settings::{Settings, title};
use crate::update::{Status, Update};
use eframe::egui::{
    self, Align, Button, CentralPanel, Color32, ComboBox, Layout, Panel, ProgressBar, RichText,
    ScrollArea, Ui, ViewportCommand, Visuals, vec2,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

pub const TITLE: &str = "Parkan: The Imperial Chronicles";
const GREEN: Color32 = Color32::from_rgb(112, 214, 120);
const AMBER: Color32 = Color32::from_rgb(230, 180, 80);
const MIB: u64 = 1 << 20;

struct Words {
    title: &'static str,
    news: &'static str,
    no_news: &'static str,
    all: &'static str,
    game: &'static str,
    no_game: &'static str,
    add: &'static str,
    wrong: &'static str,
    play: &'static str,
    starting: &'static str,
    looking: &'static str,
    latest: &'static str,
    loading: &'static str,
    ready: &'static str,
    offline: &'static str,
    yours: &'static str,
}

const ENGLISH: Words = Words {
    title: TITLE,
    news: "What is new",
    no_news: "No news yet.",
    all: "All versions",
    game: "Game",
    no_game: "Choose the folder of your original game",
    add: "Choose a folder…",
    wrong: "The original game is not in this folder: there is no WLD.LIB, COMP.LIB or STARSEC1.DBN.",
    play: "PLAY",
    starting: "Starting…",
    looking: "Looking for a new version…",
    latest: "This is the latest version",
    loading: "Loading version",
    ready: "The new version is starting…",
    offline: "No update, but you can play",
    yours: "installed",
};

const RUSSIAN: Words = Words {
    title: "Паркан: Хроника Империи",
    news: "Что нового",
    no_news: "Новостей пока нет.",
    all: "Все версии",
    game: "Игра",
    no_game: "Выберите папку с оригинальной игрой",
    add: "Выбрать папку…",
    wrong: "В этой папке нет оригинальной игры: не найден WLD.LIB, COMP.LIB или STARSEC1.DBN.",
    play: "ИГРАТЬ",
    starting: "Запускаю…",
    looking: "Ищу новую версию…",
    latest: "Установлена последняя версия",
    loading: "Загружаю версию",
    ready: "Новая версия запускается…",
    offline: "Обновить не удалось, но играть можно",
    yours: "установлена",
};

pub fn run(user: PathBuf) -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([720.0, 520.0])
        .with_min_inner_size([560.0, 360.0]);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|creation| {
            let context = creation.egui_ctx.clone();
            let update = Update::start(user.clone(), move || context.request_repaint());
            Ok(Box::new(Window::new(user, update, &creation.egui_ctx)))
        }),
    )
}

struct Window {
    user: PathBuf,
    settings: Settings,
    update: Update,
    /// The answer of the game that is starting.
    starting: Option<Receiver<Result<(), String>>>,
    error: Option<String>,
}

impl Window {
    fn new(user: PathBuf, update: Update, context: &egui::Context) -> Self {
        context.set_visuals(visuals());
        let (settings, error) = match Settings::open(&user) {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(format!("{error:#}"))),
        };
        Self { user, settings, update, starting: None, error }
    }

    fn is_russian(&self) -> bool {
        self.settings.is_russian.unwrap_or_else(|| {
            sys_locale::get_locale().is_some_and(|locale| locale.starts_with("ru"))
        })
    }

    fn words(&self) -> &'static Words {
        if self.is_russian() { &RUSSIAN } else { &ENGLISH }
    }

    fn save(&mut self) {
        if let Err(error) = self.settings.save(&self.user) {
            self.error = Some(format!("{error:#}"));
        }
    }

    fn choose(&mut self, folder: PathBuf) {
        if self.settings.choose(folder) {
            self.error = None;
            self.save();
        } else {
            self.error = Some(self.words().wrong.to_owned());
        }
    }

    fn play(&mut self, context: &egui::Context) {
        let Some(game) = self.settings.game.clone() else { return };
        let (answer, starting) = mpsc::channel();
        let (user, context) = (self.user.clone(), context.clone());
        thread::spawn(move || {
            let result = play::game(&user, &game).map_err(|error| format!("{error:#}"));
            // Nobody listens when the window was closed meanwhile.
            let _ = answer.send(result);
            context.request_repaint();
        });
        self.starting = Some(starting);
        self.error = None;
    }

    /// Closes the window once something else has taken over.
    fn follow(&mut self, context: &egui::Context) {
        let mut is_done = self.update.state().status == Status::Replaced;
        match self.starting.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok(()))) => is_done = true,
            Some(Ok(Err(error))) => {
                self.error = Some(error);
                self.starting = None;
            }
            Some(Err(TryRecvError::Disconnected)) => self.starting = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if is_done {
            context.send_viewport_cmd(ViewportCommand::Close);
        }
        let dropped = context.input(|input| input.raw.dropped_files.first().cloned());
        if let Some(folder) = dropped.map(|file| file.path().to_owned()) {
            self.choose(folder);
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        Panel::top("title").show(ui, |ui| self.head(ui));
        Panel::bottom("play").show(ui, |ui| self.foot(ui));
        CentralPanel::default().show(ui, |ui| self.news(ui));
    }

    fn head(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.words().title).size(22.0).color(GREEN));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let is_russian = self.is_russian();
                for (name, value) in [("English", false), ("Русский", true)] {
                    if ui.selectable_label(is_russian == value, name).clicked() {
                        self.settings.is_russian = Some(value);
                        self.save();
                    }
                }
            });
        });
        ui.add_space(6.0);
    }

    fn news(&self, ui: &mut Ui) {
        let words = self.words();
        ui.horizontal(|ui| {
            ui.heading(words.news);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.hyperlink_to(words.all, PAGE);
            });
        });
        ui.add_space(4.0);
        let state = self.update.state();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if state.releases.is_empty() {
                ui.label(words.no_news);
            }
            for release in &state.releases {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&release.tag_name).size(17.0).strong().color(GREEN));
                    // Only the day.
                    let date = release.published_at.as_deref().and_then(|date| date.get(..10));
                    ui.weak(date.unwrap_or_default());
                    if release.version() == Some(Version::own()) {
                        ui.weak(format!("({})", words.yours));
                    }
                });
                for line in notes::lines(release.body.as_deref().unwrap_or(""), self.is_russian()) {
                    show_line(ui, &line);
                }
                ui.separator();
            }
        });
    }

    fn foot(&mut self, ui: &mut Ui) {
        let words = self.words();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(words.game);
            let chosen = self.settings.game.as_deref().map(title);
            let mut choice = None;
            ComboBox::from_id_salt("game")
                .width(ui.available_width() - 170.0)
                .truncate()
                .selected_text(chosen.unwrap_or_else(|| words.no_game.to_owned()))
                .show_ui(ui, |ui| {
                    for game in &self.settings.games {
                        let is_chosen = self.settings.game.as_ref() == Some(game);
                        let label = ui.selectable_label(is_chosen, title(game));
                        if label.on_hover_text(game.display().to_string()).clicked() {
                            choice = Some(game.clone());
                        }
                    }
                });
            if ui.button(words.add).clicked() {
                choice = rfd::FileDialog::new().set_title(words.no_game).pick_folder();
            }
            if let Some(folder) = choice {
                self.choose(folder);
            }
        });
        if let Some(error) = &self.error {
            // The last lines tell most.
            let lines: Vec<_> = error.lines().collect();
            let last = lines[lines.len().saturating_sub(4)..].join("\n");
            ui.label(RichText::new(last).color(AMBER));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can_play = self.settings.game.is_some() && self.starting.is_none();
            let text = if self.starting.is_some() { words.starting } else { words.play };
            let text = RichText::new(text).size(20.0).strong().color(Color32::BLACK);
            let button = Button::new(text).fill(GREEN).min_size(vec2(170.0, 44.0));
            if ui.add_enabled(can_play, button).clicked() {
                self.play(ui.ctx());
            }
            ui.vertical(|ui| {
                ui.weak(format!("{} {}", words.yours, Version::own()));
                show_status(ui, words, &self.update.state().status);
            });
        });
        ui.add_space(8.0);
    }
}

impl eframe::App for Window {
    fn logic(&mut self, context: &egui::Context, _: &mut eframe::Frame) {
        self.follow(context);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

fn show_line(ui: &mut Ui, line: &Line) {
    match line {
        Line::Heading(text) => {
            ui.add_space(4.0);
            ui.label(RichText::new(text).strong());
        }
        Line::Item(text) => {
            ui.horizontal_top(|ui| {
                ui.label("  •");
                ui.add(egui::Label::new(text).wrap());
            });
        }
        Line::Text(text) => {
            ui.add(egui::Label::new(text).wrap());
        }
    }
}

fn show_status(ui: &mut Ui, words: &Words, status: &Status) {
    match status {
        Status::Looking => ui.weak(words.looking),
        Status::Latest => ui.weak(words.latest),
        Status::Loading { version, done, size } => {
            #[expect(clippy::cast_precision_loss, reason = "a bar is not that long")]
            let part = *done as f32 / (*size).max(1) as f32;
            let text = format!("{} {version}: {} / {} MB", words.loading, done / MIB, size / MIB);
            ui.add(ProgressBar::new(part).text(text))
        }
        Status::Ready(_) | Status::Replaced => ui.label(words.ready),
        Status::Failed(reason) => ui.label(words.offline).on_hover_text(reason),
    };
}

fn visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(14, 18, 20);
    visuals.hyperlink_color = GREEN;
    visuals.selection.bg_fill = Color32::from_rgb(36, 84, 44);
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::{Textures, change, save};
    use anyhow::{Context, Result};
    use eframe::egui::{RawInput, Rect, Shape, pos2};
    use std::{env, fs};

    const SIZE: [usize; 2] = [720, 520];

    /// Everything that is written in the window, and its picture if wanted.
    fn look(window: &mut Window, context: &egui::Context, name: &str) -> Result<String> {
        #[expect(clippy::cast_precision_loss, reason = "a window is small")]
        let size = vec2(SIZE[0] as f32, SIZE[1] as f32);
        let mut textures = Textures::new();
        let mut shapes = Vec::new();
        // The first pass only measures.
        for _ in 0..3 {
            let screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), size));
            let input = RawInput { screen_rect, ..RawInput::default() };
            let mut output = context.run_ui(input, |ui| window.show(ui));
            change(&mut textures, std::mem::take(&mut output.textures_delta));
            shapes = std::mem::take(&mut output.shapes);
        }
        let mut text = String::new();
        for shape in &shapes {
            if let Shape::Text(shape) = &shape.shape {
                text.push_str(shape.galley.text());
                text.push('\n');
            }
        }
        if let Some(folder) = env::var_os("PICTURES") {
            let path = PathBuf::from(folder).join(format!("{name}.png"));
            save(&path, SIZE, &context.tessellate(shapes, 1.0), &textures)?;
        }
        Ok(text)
    }

    #[test]
    fn the_window_tells_what_is_new() -> Result<()> {
        let user = tempfile::tempdir()?;
        let notes = "# Русский\n\n## Оружие\n\n- Пушка стреляет и при включенном автопилоте. \
                     Если для нее нет энергии, игра говорит об этом, и сразу видно, что делать\n\
                     - Клавиши можно назначить\n\n# English\n\n- The gun shoots\n";
        let own = format!("v{}", Version::own());
        let release = |tag: &str| {
            serde_json::json!({
                "tag_name": tag, "body": notes, "published_at": "2026-12-30T10:00:00Z",
            })
        };
        let releases = serde_json::json!([release("v9.0.0"), release(&own)]);
        fs::write(user.path().join("releases.json"), releases.to_string())?;
        let context = egui::Context::default();
        let update = Update::new(user.path());
        let mut window = Window::new(user.path().to_owned(), update, &context);

        window.settings = Settings { is_russian: Some(true), ..Settings::default() };
        let text = look(&mut window, &context, "launcher-first")?;
        for part in ["v9.0.0", "2026-12-30", "Оружие", RUSSIAN.play, RUSSIAN.no_game] {
            assert!(text.contains(part), "no {part:?} in {text}");
        }
        assert!(!text.contains("The gun"), "{text}");

        window.settings = Settings {
            is_russian: Some(false),
            game: Some("/games/Parkan - The Imperial Chronicles".into()),
            ..Settings::default()
        };
        window.error = Some("one\ntwo\nthree\nfour\nfive".to_owned());
        let version = Version::parse("9.0.0").context("no version")?;
        window.update.state().status = Status::Loading { version, done: 5 * MIB, size: 12 * MIB };
        let text = look(&mut window, &context, "launcher-loading")?;
        for part in ["The gun shoots", "9.0.0: 5 / 12 MB", "five", "EN: Parkan"] {
            assert!(text.contains(part), "no {part:?} in {text}");
        }
        assert!(!text.contains("one"), "{text}");
        Ok(())
    }
}

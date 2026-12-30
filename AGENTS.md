# Parkan resurrected

*Parkan: The Imperial Chronicles* (GOG 2.0.0.6) as native programs in Rust.
Wine is not an option. Five crates:

- `formats`: readers for the game's data files, for the native engine,
  and the inspection tool `parkan-data`. See `docs/formats.md`, `docs/roadmap.md`.
- `space`: the rules of the space game, without files, pictures or a window.
  See `docs/space.md`.
- `viewer`: the game, with a software renderer; `--shot` saves a
  picture of a level, for checking changes without a window.
- `starter`: the program players start, `parkan`: a window with news, the game to
  play, and updates by itself. See `docs/releasing.md`.
- `launcher`: keeps several locales in one game folder; starts the original
  game on Windows only.

## Commands

    cargo build
    cargo test
    cargo clippy --all-targets -- -D warnings
    cargo fmt --check

All must pass before a change is done. After changes to parsers or the game
also run the tests that need an original installation:

    PARKAN="path/to/Parkan" cargo test -- --ignored

## Code map (`viewer/src`)

- `window.rs` window, keys, sound; `session.rs` the game being played, without
  a window; `save.rs` the file
- `voyage.rs` the space game: keys, computers, going aboard and back;
  `starchart.rs` the star map on a display; `sky.rs`, `cockpit.rs`,
  `display.rs` what is seen in space;
  `controls.rs` what can be clicked in the cockpit, `voyage/mouse.rs` clicks
- `pages.rs` what the two displays of the cockpit show, and how pages open
- `bearings.rs` the ring in the middle of the cockpit and the strips that show
  where the target, the star and the planet are
- `menu.rs` load, save, start again, quit; `options.rs` what can be set there
- `keys.rs` which key does what, `keypage.rs` the screen to change that; everything
  else knows only the usual keys
- `terminal.rs` how computers look, `voyage/computer.rs` what they do
- `face.rs` pilots who speak, on the display of the cockpit
- `film.rs` films on the screen or in the window of the cockpit
- `library.rs` archives and loading levels; `scene.rs` a level ready to draw;
  `light.rs` light on walls and floors; `render.rs` drawing
- `passage.rs` the level behind an open gate, seen and shot into from here
- `spyglass.rs` how near things seem on foot
- `walk.rs` collision, lying, climbing; `movers.rs` doors and lifts
- `rooms.rs` rooms of a level that are in the same place; `works.rs` the shafts
  and shops of a planet, and closing what it lacks
- `game.rs` weapons, items, health; `robot.rs` behavior of robots;
  `speech.rs` what they say
- `russian.rs` texts for the Russian edition; a new text needs a line there
- `assets.rs` pictures and models of what moves; `hud.rs`, `sound.rs`

`original.rs` plays all levels of a real installation without a window;
`explore.rs` walks everywhere in the levels of the story, or of `WORLDS="LAB2"`,
and finds what cannot be reached;
`playthrough.rs` plays whole campaigns, from many seeds (`SEEDS=500`, and
`LOGS=folder` for what happened in each).

## Code map (`space/src`)

- `campaign.rs` the whole game: time in colonies, jumps, saves
- `flight.rs` ships, shots, bodies of one system; `pilot.rs` what other ships
  do; `player.rs` the player's ship; `class.rs` kinds of ships
- `galaxy.rs` makes up the map of a new game; `economy.rs` colonies
- `contact.rs` talking to ships; `mission.rs`; `story.rs`; `script.rs` meetings
- `visit.rs` what is aboard, trade, and consequences
- `tests.rs` flights, `journey.rs` whole games

## Code map (`starter/src`)

- `main.rs` hands over to the newest installed version; `ui.rs` the window
- `release.rs` GitHub's releases and checksums; `update.rs` looks for them in the
  background; `install.rs` puts a version beside the others
- `notes.rs` notes of releases as text; `settings.rs` games and language
- `play.rs` starts the game or a newer launcher; `picture.rs` the window as a
  picture for tests (`PICTURES=folder`)

## Code map (`launcher/src`)

- `main.rs` command line; takes the installation lock for anything that writes
- `import.rs` builds a managed folder from installed games, adds locales
- `locale.rs` switching (journaled renames), verify, remove
- `state.rs` `parkan-launcher/state.json`
- `layout.rs` paths inside a managed folder, lock
- `fsx.rs` hashing, walking, atomic writes
- `platform.rs` starts the original game (Windows)
- `testing.rs` miniature game folders for tests

## Rules

- Never modify a source installation. Never delete or overwrite a file the
  launcher does not track (saves and mods live in the game folder).
- Every multi-step change must survive being killed at any point: copy first,
  then save the state atomically, or write a journal before moving files.
- File names are compared case-insensitively (`MANUAL.pdf` / `manual.PDF`).
- Tests use `testing::Fixture`; never commit game files. Screenshots for the README
  are in `docs/pictures`.
- `unsafe` is forbidden.
- Parsers treat files as untrusted: errors, never panics. Check a new parser
  against every matching file of a real installation, and look at the result.

Reverse-engineering notes on the game's music: `docs/music.md`.

# parkan-I-ressurected
Parkan: The Imperial Chronicles as native programs. You need an original copy.

The indoor part, fighting through stations on foot, is playable natively on
macOS, Linux and Windows. The space game is not there yet: see
[the roadmap](docs/roadmap.md).

## Launcher

Combines installed GOG versions in different languages into one folder and
switches between them instantly. It starts the original game on Windows.

    cargo build --release

    # The first folder is the base; your installations are not modified.
    parkan-launcher import ~/Games/Parkan "path/to/Parkan EN" "path/to/Parkan RU"

    parkan-launcher --game ~/Games/Parkan play ru
    parkan-launcher --game ~/Games/Parkan status

`--game` is unnecessary when the launcher is in the game folder. Saves are
shared between languages and are not imported. Run `parkan-launcher --help`
for all commands.

## Playing

    cargo run --release -p parkan-viewer -- "path/to/Parkan" LAB1

Destroy the robots in all levels of a station. Outer doors lead from level to
level; doors and lifts work by themselves.

| | | | |
|---|---|---|---|
| Mouse, W A S D | look, move | Left button | shoot |
| Space, Shift | jump, run | 1 2 3 4, wheel | weapons |
| F5, F9 | save, load | Escape | pause, help, quit |
| H, L, M | helmet, brightness, music | F, Page Up, Down | fly, other levels |

There are 48 stations and ships: `parkan-data list WLD.LIB` shows their names. The one
saved game is in your own data folder, not in the game folder.

Building on Linux needs the headers of ALSA (`libasound2-dev` on Debian).

## Looking into the game files

    parkan-data list SYS.LIB
    parkan-data extract SYS.LIB out/sys
    parkan-data png TEXTURES.LIB out/sys/PAL1.PAL out/textures

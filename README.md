# parkan-I-ressurected
Parkan: The Imperial Chronicles as native programs. You need an original copy.

A native engine for macOS, Linux and Windows is in its early stages and **not
playable yet**: see [the roadmap](docs/roadmap.md).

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

## Level viewer

    cargo run --release -p parkan-viewer -- "path/to/Parkan" 01

Mouse and W A S D to fly, Page Up and Page Down for other levels, L for full
brightness. Robots and items are not shown yet.

## Looking into the game files

    parkan-data list SYS.LIB
    parkan-data extract SYS.LIB out/sys
    parkan-data png TEXTURES.LIB out/sys/PAL1.PAL out/textures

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

## Walking through the levels

    cargo run --release -p parkan-viewer -- "path/to/Parkan" LAB1

Mouse, W A S D and Space to walk and jump; doors and lifts work by themselves,
and outer doors lead on to the next level. F flies through walls, Page Up and
Page Down show other levels, L gives full brightness. There are no robots,
items or sound yet.

## Looking into the game files

    parkan-data list SYS.LIB
    parkan-data extract SYS.LIB out/sys
    parkan-data png TEXTURES.LIB out/sys/PAL1.PAL out/textures

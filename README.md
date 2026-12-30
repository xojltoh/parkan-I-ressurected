# Parkan: The Imperial Chronicles, resurrected

[По-русски](README.ru.md)

![The cockpit, with two transports near a planet](docs/pictures/cockpit.jpg)

*Parkan: The Imperial Chronicles* is a Russian game of 1997 by Nikita: a space
simulator with trade and a story, and a shooter inside of ships and planets.
You are the pilot of the cruiser Parkan and look for the lost ship Wanderer,
among clans that each remember what you did to them.

This project is a new engine for it, written in Rust from the ground up. It
reads the files of the original and runs natively on Windows, macOS and Linux,
without Wine or an emulator. **You need an original copy**, such as the one from
GOG, in English or Russian; no file of the game is part of this project.
All pictures here are from the new engine.

| | |
|---|---|
| ![A robot, seen through the helmet](docs/pictures/robot.jpg) | ![A robot in the hall of a station](docs/pictures/station.jpg) |
| ![The map of a system and a planet on the displays](docs/pictures/planets.jpg) | ![A corridor of a station](docs/pictures/corridor.jpg) |
| ![A computer in a colony](docs/pictures/computer.jpg) | ![The screen to change the keys](docs/pictures/keys.jpg) |

## What works

- The whole game from start to end: flight and fights in space, trade, missions,
  colonies, the story, and every station, ship and moon on foot
- Films, music, voices and both languages of the original
- The behavior of the original wherever it is known, from how robots aim to what
  a colony pays; what differs is written down in [the roadmap](docs/roadmap.md)
  and in [the notes on the space game](docs/space.md)
- Keys that can be changed, the whole screen, and ten saved games
- A launcher that finds the game, tells what is new, and updates itself

This is a project of fans, with no ties to the makers of the game. The names and
the pictures of the game belong to their owners.

## Download

![The launcher, with what is new](docs/pictures/launcher.png)

Take the package for your system from the
[releases](https://github.com/xojltoh/parkan-I-ressurected/releases), unpack
it, and start `Parkan`:

| System | Package |
|---|---|
| Windows 10, 11 | `parkan-windows-x86_64.zip` |
| macOS, Apple silicon | `parkan-macos-aarch64.zip` |
| macOS, Intel | `parkan-macos-x86_64.zip` |
| Linux | `parkan-linux-x86_64.zip` |

It finds the original game in the usual folders, or asks for its folder. New
versions come by themselves, and the window tells what is new in them. They go
to your own data folder, beside your saves; what you unpacked stays as it is.
Without a network you play the version you have.

The programs are not signed by a known company. The first time, macOS wants to
be asked in System Settings, Privacy & Security ("Open Anyway"), and Windows
with "More info", "Run anyway".

## Languages of the original

`parkan-launcher` works on the command line. It combines installed GOG versions
in different languages into one folder and switches between them instantly. It
starts the original game on Windows.

    cargo build --release

    # The first folder is the base; your installations are not modified.
    parkan-launcher import ~/Games/Parkan "path/to/Parkan EN" "path/to/Parkan RU"

    parkan-launcher --game ~/Games/Parkan play ru
    parkan-launcher --game ~/Games/Parkan status

`--game` is unnecessary when the launcher is in the game folder. Saves are
shared between languages and are not imported. Run `parkan-launcher --help`
for all commands.

## Playing

    cargo run --release -p parkan-viewer -- "path/to/Parkan"

You begin near a planet. To land, choose it with V, let the autopilot (A)
bring you near, and fly into it. Ships in orbit sell information (Tab, C),
which leads to the jumper, and that to other stars (M). Fuel is money. In a
fight, shoot at the amber mark: that is where the target will be.
Everything in the cockpit can also be clicked: the right button frees the mouse,
a click in the window or on the radar marks a ship. Another click on it shoots,
and the mouse steers again, as with a click on the hatches beside the radar. The
gun needs energy: with all of it on the engine (E) it is silent. The menu of the
left display leads inside your own ship, too. The map is on a display as well:
its edges turn it, its two buttons show more or less of it, and the other
display tells about the chosen star and has the button for the jump.

| In space | | | |
|---|---|---|---|
| Mouse, number pad | turn | Page Up, Home | roll |
| + -, X held | speed, boost | Space, left button | fire |
| Enter, W | missile, other kind | Shift | mine |
| Left, Right, Ctrl, V | other target, ship ahead, planet | A | autopilot |
| D | dock at a ship | C | pay what a ship asks |
| I, O | drone out, back | M, N | star map, notes |
| Right button | free the mouse, menu | F10 | hide the cockpit |
| Tab | use the other display | F8, F9 | save, load |
| F1 F2 F3 | connection, hold, star map | F4 F5 F6 F7 | planet, damage, tracking, menu |
| 0 S B G F E H P R | share out energy | Backspace | look back |

| On foot | | | |
|---|---|---|---|
| Mouse, W A S D | look, move | Left button | laser |
| Space, Shift | jump, run (standing: spyglass) | Right button | other gun |
| Ctrl | lie down, stand up | F5, F9 | save, load |
| Q, Ins | climb a wall | M | music |
| E | computer | 1 2 3, wheel | machine gun, cannon, rockets |
| H, L | helmet, brightness | 4 | aim mark |
| X | view goes along with rockets | Home | when stuck: back to the entrance |

The keys are places on the keyboard: they stay the same whatever layout, such as
the Russian one, is on.

To take off again, walk through the small door into the cockpit of your ship, or
use its computer. The panel with the red
figure in the last room of your ship heals you.

During films, Space shows the next one and Escape ends them all.

On foot F5 saves and F9 loads. Escape opens the menu, with ten saved games,
which are in your own data folder, not in the game folder. F1 shows the keys
there, where each can be changed, and F2 the options: view, volume, mouse, whole
screen and others. K turns the music off.

With the name of a station or level, such as `LAB1`, only that is played, and
Page Up and Down lead to others. `parkan-data list WLD.LIB` shows the names.

Building on Linux needs the headers of ALSA (`libasound2-dev` on Debian).

Every push builds and tests all three systems (`.github/workflows/build.yml`);
the programs can be downloaded from the run.

## Looking into the game files

    parkan-data list SYS.LIB
    parkan-data extract SYS.LIB out/sys
    parkan-data png TEXTURES.LIB out/sys/PAL1.PAL out/textures

## Building

With [Rust](https://rustup.rs) and, on Linux, `libasound2-dev`:

    cargo build --release

How the code is laid out is in [AGENTS.md](AGENTS.md), what is known of the
files of the game in [docs/formats.md](docs/formats.md), and how releases are
made in [docs/releasing.md](docs/releasing.md).

## License

Copyright (C) 2026 the authors of Parkan resurrected

This program is free software: you can redistribute it and/or modify it under
the terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version. It comes without any warranty. See [LICENSE](LICENSE).

The license covers the code of this project only. *Parkan: The Imperial
Chronicles*, its files, texts, pictures, sounds and name belong to their
owners; none of the game's files are included. The screenshots in
`docs/pictures` show the game and belong to them as well.

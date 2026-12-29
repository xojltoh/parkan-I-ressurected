# Native engine roadmap

Goal: play Parkan on macOS, Linux and Windows without Wine, with the data
files of an original installation.

1. **Archives and images** (done): `formats`, inspected with `parkan-data`.
2. **Level viewer** (done, without objects): `viewer`, fly through any level.
3. **Remaining formats**: sprites, fonts, models, lighting; show objects.
4. **Video and sound**: `NAV` (Indeo 3 and 4), effects, music as in `music.md`.
5. **Menus and saves**.
6. **Game logic**: indoor (`WALK3D.DLL`), then space (`PARKAN.EXE`). By far the
   largest part; it has to be understood from the executables.

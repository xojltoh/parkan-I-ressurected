# Native engine roadmap

Goal: play Parkan on macOS, Linux and Windows without Wine, with the data
files of an original installation.

1. **Archives and images** (done): `formats`, inspected with `parkan-data`.
2. **Walkable levels** (done): `viewer`; walls, doors, lifts, and gates that
   join levels into stations.
3. **Remaining formats**: fonts, models, lighting; robots and items in levels.
4. **Video and sound**: `NAV` (Indeo 3 and 4), effects, music as in `music.md`.
5. **Menus and saves**.
6. **Game logic**: indoor (`WALK3D.DLL`), then space (`PARKAN.EXE`). By far the
   largest part; it has to be understood from the executables.

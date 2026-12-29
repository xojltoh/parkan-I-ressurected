# Native engine roadmap

Goal: play Parkan on macOS, Linux and Windows without Wine, with the data
files of an original installation.

1. **Archives and images** (done): `formats`, inspected with `parkan-data`.
2. **Walkable levels** (done): `viewer`; walls, doors, lifts, and gates that
   join levels into stations.
3. **Indoor action** (done): robots, weapons, items, helmet, sound and music,
   saves. Who is on board, what is found, the robots' weapons and behavior
   and the goal, to clear a station, are inventions; the original gets them
   from the space game and from code that is not understood yet.
4. **Indoor game as in the original** (`WALK3D.DLL`): computers and buttons,
   inventory, cargo, robots and dialogue, lighting (`LGT`), water.
5. **Video**: `NAV` (Indeo 3 and 4).
6. **Space game** (`PARKAN.EXE`): star map, flight, trade, missions, and the
   original menus and saves. By far the largest part.

## Known from the executables

- Object kinds in levels: 0 start, 30-33 trees, 101-110 robots, 300-304 and
  350 lamps, 400-444 noises (`BS1`-`BS45`), 1001 and 1003 places for items,
  1002 places for robots. 500-504 are unknown.
- Robots 101-110 have a strength of 60, 60, 60, 60, 100, 60, 550, 60, 60 and
  120, and break below 10. One in five leaves an item.
- Weapons: laser, automatic gun, small and big rockets hold 2000, 20, 10 and
  5, do a damage of 5, 10, 20 and 50, have a speed of 3.5, 2.5, 2 and 1.5
  (times 6790 of the game's units, 70 to one of the level files) and pause
  for 2, 5, 15 and 30 of its steps. How long a step takes is unknown.

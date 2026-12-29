# Native engine roadmap

Goal: play Parkan on macOS, Linux and Windows without Wine, with the data
files of an original installation.

1. **Archives and images** (done): `formats`, inspected with `parkan-data`.
2. **Walkable levels** (done): `viewer`; walls, doors, lifts, and gates that
   join levels into stations. The next level is seen through an open gate.
3. **Indoor action** (done): robots, weapons, items, helmet, sound and music,
   saves. Robots behave as in the original, except that they keep away from
   walls, and that all of a place fight back once one is shot.
4. **Space game** (done, see `space.md`): star map, flight, fights, colonies,
   trade, missions, contacts, meetings and the story to its end.
5. **Closer to the original**: computers in the levels, menu, and faces and
   voices in space (done); its pictures for the star map and the other
   displays, dialogue with robots, Russian texts in space, water.
6. **Video**: films of landing, docking, taking off, death and the end (done);
   the English introduction with `iv41` (Indeo 4) is left out, the Russian
   one is shown.

## Known from the executables

- Object kinds in levels: 0 start, 30-33 trees, 101-110 robots, 300-304 and
  350 lamps, 400-444 noises (`BS1`-`BS45`), 1001 and 1003 places for items,
  1002 places for robots. 500-504 are unknown.
- Robots 101-110 have a strength of 60, 60, 60, 60, 100, 60, 550, 60, 60 and
  120, and break below 10. One in five leaves an item.
- Robots act every 90 ms, times their delay in `PARKAN.SCT` plus one, and
  walk 30 units times their scale straight on each time. They turn at
  obstacles. The space game gives them a mood; each broken robot lowers it by
  2. Below -5 minus a random number up to 14 they attack whoever they see
  ahead (107 only within 900 units); below minus such a number, 7 in 100
  times, they turn to the player wherever they are; above 0, 5 in 100 times.
- An attack shoots on its third picture, from all guns in parallel. Guns, by
  the function at `1002baa0`: how far to the side and below the top, times
  scale and 70, and the chances of the four weapons.
- Weapons: laser, automatic gun, small and big rockets hold 2000, 20, 10 and
  5, do a damage of 5, 10, 20 and 50, have a speed of 3.5, 2.5, 2 and 1.5
  (times 6790 of the game's units, 70 to one of the level files) and pause
  for 2, 5, 15 and 30 of its steps. How long a step takes is unknown.

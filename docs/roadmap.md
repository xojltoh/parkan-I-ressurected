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
5. **Closer to the original**: computers in the levels, menu, faces and
   voices of pilots, displays of the cockpit, music, water (done).
6. **Video**: all films of both editions, with decoders of our own (done).

## Differences on foot

- Shift is the spyglass of the original (`1002d3f6`, `1001ae20`), but whoever
  walks runs with it, which the original does not know.
- The view goes along with rockets (X) as the Russian manual says. In
  `WALK3D.DLL` that is only left behind a switch for testing (`1000b375`).
- Some levels have holes nobody can climb out of, and places for things nobody
  can get to. Home leads back to the entrance, and nothing is put there.
- The speed of climbing and lying down is a guess, as the original counts
  pictures. The heights are the original's.

## Known from the executables

- Object kinds in levels: 0 start, 30-33 trees, 101-110 robots, 300-304 and
  350 lamps, 400-444 noises (`BS1`-`BS45`), 1001 and 1003 places for items,
  1002 places for robots. 500-504 are unknown.
- Robots 101-110 have a strength of 60, 60, 60, 60, 100, 60, 550, 60, 60 and
  120, and break below 10. After the last
  picture (`10013490`) the sprite goes, and item 7, a broken robot, always lies
  there instead (`1000d600`); the flying 103 and the big 104 leave nothing. The one
  in five at `1000c285` is a robot that speaks when hit.
- A level gets at most one box of each ammunition when it is first entered, with
  chances of 49 in 60, 29 in 40 and 9 in 20 (`10028650`). They hold 10, 8 and 4,
  and nobody carries more than the weapon holds. There are no repair kits.
- Of what a planet has, items 6 to 12 lie around, with a fortieth of the fuel in 16
  cans (8 on moons, 2 in ships). Items from 13 on are in secret places (1003)
  if the station has any (`417538`, `100283d3`).
- Each thing taken from a clan makes it dislike the player by 2 (`1000ce91`).
- The eye is 160 above the floor, and 48 for those who lie (`10019b00` in
  `WALK3D.DLL`). Whoever climbs goes ahead and gets 5 higher with each picture
  while a wall is in the way, up to the ceiling (`1001f96a`). The time machine
  can only be reached lying, and its crater only be left by climbing.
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

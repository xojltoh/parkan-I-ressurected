# Data formats

Little-endian throughout. Worked out from `NGI32.DLL` and the files themselves.

## `NL` archives: `*.LIB`, `*.MV`

| Header offset | Type | Meaning |
|---|---|---|
| 0 | 4 bytes | `NL` 00 01 |
| 4, 6 | u16 | number of entries, twice |
| 14 | u16 | `0xabba` if the entries carry a sorted index |
| 16 | u32 | total unpacked size |
| 20 | u32 | total packed size; the low 16 bits are the directory key |

The directory follows at 32, one 32-byte record per entry, scrambled:
with `a`, `b` the low and high byte of the key, for each byte
`a = a<<1 ^ b; b = b>>1 ^ a; byte ^= a`.

| Record offset | Type | Meaning |
|---|---|---|
| 0 | 12 bytes | name, zero-padded |
| 12 | u32 | probably a DOS date and time |
| 16 | u16 | storage method |
| 18 | u16 | in `0xabba` archives, entry number at this place of the name order |
| 20, 24, 28 | u32 | unpacked size, offset, packed size |

Methods: `0` stored, `0x40` LZSS, `0x80` LZHUF, `0x100` raw Deflate.
`0x20`, `0x60`, `0xa0` add scrambling of the data; no file uses them.
The last Deflate entry of an archive claims one byte more than the file has.

## Images

Eight-bit indices into `PAL1.PAL` (`SYS.LIB`) indoors, `P.COL` (`SPACE.LIB`)
in space. Palettes are 256 entries of blue, green, red, unused.

- `Texm` texture: magic, then u32 width, height, mip levels, three unknown
  fields and a kind; pixels of each level follow at 32. The extensions
  `.A`, `.A1` to `.A9`, `.V`... look like animation frames.
- `*.DIB`: pixels, then 32 bytes with u32 width and height at 8 and 12.

## Levels: `*.BIN` in `BIN.LIB`

From the parser at `10021a40` in `WALK3D.DLL`. The third axis points up. Five
lists, each a u16 count followed by its records, packed:

- Vertices: 3 f32.
- Walls, 114 bytes, and floors with ceilings, 128 bytes. Front sides are
  counterclockwise; a triangle repeats its third corner.

  | Offset | Type | Meaning |
  |---|---|---|
  | 0 | 4 times u16, 2 f32 | corner: vertex, texture coordinates |
  | 40 | 16 bytes | entry of `TEXTURES.LIB`, zero-padded |
  | 56 | u16 | kind: 0 plain, others doors, screens, lifts... |
  | 58, 59 | i8 | rooms on both sides, or -1 |
  | 60 | 6 or 20 bytes | behavior, see below |
  | 66 or 80 | 4 times 3 f32 | corner light, only the first number; `LGT` is better |

  Walls have the number of their door at 60, or -1. Kind 1 is a single door, 2
  half of a double one, 5 their other sides, 50 to 59 a gate to another
  level: a door that rises and has no number at 60. If such a wall is only 16
  high, the door is two walls of kind 5 that stand 16 before it. Floors of kind 10 to 29 are lifts: at 64 are f32 lowest and highest
  position, current position and speed, times 70. Walls of kind 7, 9 and 70
  are computers, kind 8 the one of the player's ship. Kind 100, or the
  texture `GDEV_A.A4` with any kind, heals who comes
  near, and kind 110 is a way out that only `G_STAN05` has. Walls of kind 4 are a lift's
  sides, floors of kind 35 its bottom and the pit.

- Objects: 3 f32 position, u16 kind, u16 room. Kind 0 is the start, 30 to 33
  are trees, 101 to 110 robots, 300 to 304 and 350 floating lights
  ("lustre"), 1000 to 1003 waypoints, 400 to 444 appear at random. The rest
  is unknown.
- The rooms of `01A` (0 and 5), `ZAL4` (6 and 8) and `ZONE_3` (7 and 8) are in
  the same place. The original only looks at the walls of the room somebody is
  in; `rooms.rs` takes away the one that is further.
- Rooms: 20 bytes. The first u16 is the kind: 41 to 50 chemicals, 51 to 60
  radiation, 61 to 70 heat, 71 to 80 a virus, all of which hurt slowly. 1 to 9
  are shops of a plant and 10 the way there, 21 to 29 shafts of a mine and 30 the
  way there, 31 to 40 stores of fuel. 100 is unknown; the rest looks like
  leftovers of memory. Room 0 of `PARKAN_X` and `PARKAN_Z` is the cockpit.

## Level trees: `*.TRE` in `BIN.LIB`

u32 words, from `LoadBspTree` in `BSP32.DLL`: `BspS`, number of nodes, number
of polygon references, then the root's own number of references and the root.
A node is a plane (4 f32: normal, distance), its references, and for each of
two children the child's number of references (0: no child) and the child.
References beyond the number of walls are not understood. Not needed by the
viewer, which uses a depth buffer.

## Galaxy: `STARSEC0.DBN`, `STARSEC1.DBN`

An image of the game's memory from `4690d0`, 212908 bytes. The first one is
where a game starts; the game makes it up if it is missing, so new
installations have none. The second is what lies behind the teleport. Each table is preceded by its number of
records. Those whose place matters (`formats/src/starmap.rs` has the fields):

| Offset | Size | Table |
|---|---|---|
| 0 | 16 | stars seen from afar; the systems come first |
| 8114 | 64 | systems; at 8118 how many of them, the last, are hidden |
| 10630 | 68 | planets |
| 18b04 | 36 | satellites |
| 1d158 | 4 | groups: the number of the name of each |

Ships, their places and the player's items follow; the game replaces most of
them when a system is entered.

## Films: `MUSIC/*.NAV`

Header of 100 bytes, integers little-endian:

| Offset | Type | |
|---|---|---|
| 0 | 4 bytes | `Navi` |
| 4 | u32 | number of pictures, one less than in the table |
| 20 | 4 bytes | codec: `iv32`; in `INTRO1`, `INTRO2`, `TEXT_1`, `TEXT_2` `iv41` (English) or `iv32` and `mrle` (Russian) |
| 28 | 40 bytes | `BITMAPINFOHEADER`; width at 32, height at 36 |
| 68 | u32 | milliseconds for each picture |
| 60 | u32 | colors in the palette, only for `mrle` |
| 72 | u32 | entries of the table |
| 80 | 16 bytes | `WAVEFORMAT`: 1 (PCM), channels, rate at 84, bits at 94 |

Then the palette, 4 bytes for each color: blue, green, red, 0. Then 20 bytes
for each picture: where its sound is, where the picture is, flags
(4: needs no other), size of the picture, size of the sound. Four seconds of
sound come first, then pictures and sound by turns. `INTRO*`, `INDOOR`,
`OUTDOOR`, `DEATH*` and `FINAL` have 480 lines, the others 248, for the window
of the cockpit.

`formats/src/runs.rs` decodes `mrle`, `formats/src/indeo3.rs` `iv32` and
`formats/src/indeo4.rs` `iv41`; all films were compared with FFmpeg pixel by
pixel and are the same. The code books and tables were measured with made-up
films in FFmpeg.

### Indeo 4 (`iv41`)

The game's four films use a part of what the codec can do. Bits are read from
the lowest of each byte. A code is k ones and a zero, then as many bits as row
k of its book says, highest first; the last row has no zero.

- **Picture**: 18 bits `3fff8`; kind (3 bits: 0 and 1 still, 2 moving, 4 moving
  and not used by later ones); 2 bits 0; optional length (24); locked;
  size (3: 0 is 640 by 480, 7 is followed by height and width of 16 bits);
  tiles; 2 bits 0; twice 2 bits for the number of bands (3 is one); optional
  number (20) and time (8); book for macroblocks and for blocks (optional, 3
  bits, 7: its rows follow, a count and numbers of 4 bits); optional table of
  runs (3); an unknown flag; whether all macroblocks name a strength;
  strength (5); optional 3 bits; optional checksum (16); optional bytes, each
  after a 1; an ignored bit.
- **Plane**, of brightness, red and blue: number (2); band (4); empty;
  optional length of the header (16); motion (2, 1 is by half pixels);
  optional checksum (16); size of blocks (2: 0 is 8 in macroblocks of 16, 2 is
  4 in macroblocks of 4); whether motion and strength are those of the
  brightness; strength (5); whether transform (5), order (4) and matrix (5)
  are as before; book for blocks; optional table of runs (3); optional swaps
  of its entries, a count and pairs of 8 bits. Then empty; length (8, or 255
  and 24) from this byte on; headers of all macroblocks; all coefficients.
- **Macroblock**: empty; whether it stays (moving pictures); a bit for each
  block with coefficients; change of the strength; motion down and right,
  relative to the last macroblock with one. Colors have the first and the
  third only. Vectors for colors are a quarter, rounded.
- **Block**: symbols that mean a run of zeros and a value, the end, or an escape
  (run, value of 6 low bits, the rest). A value v is `v * step`, and a half
  step further from 0; the step is `matrix * strength / 512`. The first
  coefficient of a still block is relative to the still block before. The
  slant transform is for columns first.

## Meetings: `*.EVE` in `SPSCENAR.LIB`

Text, `SCENAE` in English and `SCENAR` in Russian. The number of events, then
for each, one number a line: what triggers it, whether it is active from the
start, the delay in seconds, ships to create and a table of them, whether
ships leave or vanish, which, and lines to say.

## Manual: `PARKANE.HLP`, `PARKANR.HLP`

Text in Windows-1251. A line with `~` ends a page, `%NAME.NGB` shows a picture
of `HELP.LIB`, `$0` is plain text, `$1` a term, `$2` a warning.

## Computers: `COMP.LIB`

Pictures know their place. `FON1` is the screen for texts, `FON2` for trade,
`FON3` for a colony of the player. Buttons end with G or are part of the screen,
Y under the mouse, R if there is nothing to do; `_1` to `_3` are for other
brightness. Texts and what can be pressed are in `viewer/src/terminal.rs`,
from `10002290` and `10003480` in `WALK3D.DLL`.

An entry of `TEXTURES.LIB` that ends with `.A2` to `.A8` is the last picture of
an animation.

## Pilots: `CONNECT.LIB`, voices: `SPVOICE.LIB`

Each of eight clans has 14 pictures: 0 the head, 1 and 2 the two parts of the
quiet mouth, 3 and 4 of the open one, 5 the eyes at rest, 6 and 7 friendly,
8-10 alarmed, 11-13 angry. A picture of one point is a part the head does not
have. Their places are not in the files; `face.rs` has them from `4119e0` in
`PARKAN.EXE`. Eyes change every 3 ticks, back from the old mood and on to the
new one; the mouth moves for 36. `CONDISP1` is the display behind the head.

The ship's computer says `VOICE01`-`VOICE18`, one number more than in the
program (`448d48`): 2 and 3 the autopilot is on and off, 4 a drone is back, 5
and 6 the view back and ahead, 7 a drone leaves, 8 it is called, 9 and 10 a
mission ends well or badly, 11 the autopilot arrives, 12 a ship of a meeting
speaks, 14 a jump, 15 the time machine, 17 a planet is won, 18 a system of the
ship is nearly broken. 1, 13 and 16 are not understood. The Russian edition has
no such file.

## Star map: `STARMAP.LIB`

`STARMA0`-`STARMA87` are 15 pixels wide: six sectors (`g449140` in the
program: yellow to red) in four sizes, the largest first, for stars (0-23),
groups of stars (24-47) and sectors (56-79). 48-51 is the ring around the place
of the player, 52-55 the one around the chosen star, for all sizes.
`JBOOM01`-`JBOOM10` is the flash of a jump. Colors are those of `SPACE.LIB`.
80-83 are planets in two sizes and the rings around the chosen one, 84-86 the
player's ship. `NAVD010` and `NAVD011` are the plane between what is near and
far, `NAVD020` and `NAVD021` the map without anything, one for each display, and
`NAVD060`-`NAVD063` its two buttons.

## Dialogue: `*.ROB` in `SPDIALOG.LIB`

Text, a file for each clan and language. 21 sections of a number of lines, a
name and the lines: under fire, on a ship (enemy, neutral, friend each), on a
planet (enemy), and seven topics on a planet (neutral and friend each).

From `41b5d0` in `PARKAN.EXE`: on a planet, neutrals and friends choose from
the lines of all topics that apply, and those of the last topic. When the
original shows them is not known; here a robot in sight says one now and then,
and some complain when hit (`speech.rs`).

## Models of ships: `*.3D` in `SP3DOB.LIB`

As the other models, with textures from `SP3DTEXT.LIB`. The number is the
class of the ship.

## Worlds: `*.WLD` in `WLD.LIB`

Text. The number of levels, then a line for each: its number, name, number of
gates, and for each gate the number of the level and gate it leads to. What
follows is a comment. A level alone may be part of several worlds.

## Sprites: `NGB`, `INV`

| Offset | Type | Meaning |
|---|---|---|
| 0 | 4 times i16 | left, top, right, bottom on the screen, inclusive |
| 8 | u32 | the low byte is transparent in plain sprites |
| 12 | 4 bytes | `ab cd ef 01` runs, `ab cd f0 01` plain pixels |

With runs, a u32 offset for each row follows. A row is a series of u16 pixels
to skip, u16 pixels to draw and their colors, ended by a u16 `0xffff`.
Some `NGB` files are `Texm` textures (0 is transparent) or bitmaps instead.

## Lighting: `LGT` in `BIN.LIB`

One per level. Numbers are u32 unless noted; offsets count from the start of
the file, vertices are 70 times those of the level.

| Where | What |
| --- | --- |
| 0 | `LITE`, 2 |
| last 24 bytes | offsets of light indices, polygons, colors, vertices; numbers of floors and of walls |
| colors | blue, green, red, 0 as bytes; always gray |
| light indices | u16, colors |
| vertices | 4 f32, the last is 0 |
| polygons | an offset for each wall, then each floor; that of the vertices if there is no record |

Record of a polygon: number of triangles, number of light groups, plane (4
f32), a bit for each group. The polygon itself (16 bytes) follows if there is
more than one triangle, then the triangles: three u16 vertices, a u16 that
tells which edges are inside, three u16 positions in the light indices, u16.
From such a position on, each group of the polygon has one index.

Light is the sum of all groups that are on. Group number *i* is the *i*-th
lamp among the objects of the level (300 to 304); further groups are always on.
`LIGHT32.DLL` adds shots, (0.1 + weapon / 2) * 68000 / distance squared in
units of the level, and turns light *x* above 1 into 2 - e^(1 - x).

## Script: `PARKAN.SCT` in `TOOLS.LIB`

Text with `//` comments: three tables, each a number of rows and the rows.

- Animations: number, length (0: not used), library, first picture; the
  number in its name counts up.
- Prototypes of objects: number, frames, loop, width, height, scale (negative:
  mirrored), delay, permanent, order, direction, animation (-1: none), ...
  The size in units of the level is width times scale. Robots have eleven in
  a row: running in eight directions (0 comes towards the viewer, 2 goes to
  the left), breaking, attacking, and standing, whose eight pictures are the
  directions.
- Sounds: number, library, file in `WSOUND.LIB` (`-`: none), copies.

## Models: `3D` in `OBJ3D.LIB`

Text: number of vertices, scale, the vertices (second axis down), number of
triangles, and a line for each: 3, its vertices, texture coordinates of each,
a color that is always white and once lacks a value, and the texture in
`TEXTUR3D.LIB`. Shots fly along their first axis.

Items have numbers: 0-24 are `BOX01`-`BOX25`, 25 `BOX29`, 26-28 `WEAP1`-`WEAP3`,
29 `BOX30`. In order: two rockets, four drones, spare parts, corpse, fuel,
four professions, time key, repair kit, `a_fact1`, generator, nuclear gun,
`a_fact2`, proton gun, `a_fact4`, long jumper, laser, radar, short jumper,
penetrator, ammunition for the three other weapons.

## Fonts: `NFT`

| Offset | Type | Meaning |
|---|---|---|
| 8 | u32 | height |
| 16 | `Nft\0` | magic |
| 32 | 256 times 2 u32 | offset in the file and width of each character |

Glyphs are compressed like 8-bit BMP files (RLE8), the bottom row first.
Color 0 is the shadow.

## Not decoded yet

- `EVE`, `ROB`: commented text, space events and dialogue.
- `*.DBN`: star map.
- `*.FAD`: 64 rows of 256 colors, a table for ever more light or haze. That of
  `WATER.FAD` goes to a light grey: what is far away under water.
- `*.ALF`: 33 rows of 256 colors, from the color itself to white (or red...).
  Pixels of water and glass (floors of kind 200, `WATER_01.A8` and `GLASS.A`)
  are no colors but rows of `WATER.ALF`. These floors stop nobody: in
  `I_STAN04` two pools are joined by a tunnel below.

## Cursors: `*.CUR`

The usual format of Windows. The game has `CURSOR.CUR` for the cockpit. Pixels
that would invert what is below are left out.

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
  | 60 | 6 or 20 bytes | behavior, not understood |
  | 66 or 80 | 4 times 3 f32 | corner light; only the first number is used |

- Objects: 3 f32 position, u16 kind, u16 room. Kinds are not identified yet.
- Rooms: 20 bytes without useful content.

## Level trees: `*.TRE` in `BIN.LIB`

u32 words, from `LoadBspTree` in `BSP32.DLL`: `BspS`, number of nodes, number
of polygon references, then the root's own number of references and the root.
A node is a plane (4 f32: normal, distance), its references, and for each of
two children the child's number of references (0: no child) and the child.
References beyond the number of walls are not understood. Not needed by the
viewer, which uses a depth buffer.

## Not decoded yet

- `NGB`: sprites, probably. `NFT`: fonts. `INV`: inventory pictures.
- `LGT` (`LITE`): lighting, one per level in `BIN.LIB`.
- `3D`: models as text. `WLD`, `EVE`, `ROB`: commented text, worlds, space
  events and dialogue.
- `*.NAV`: video with Indeo 3 and 4 (`IV32`, `IV41`).
- `*.DBN`: star map. `*.FAD`, `*.ALF`: probably shading and blending tables.

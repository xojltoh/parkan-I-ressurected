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

## Not decoded yet

- `NGB`: sprites, probably. `NFT`: fonts. `INV`: inventory pictures.
- `BIN` (level geometry?), `TRE` (`BspS`, BSP tree), `LGT` (`LITE`, lighting):
  one of each per level, in `BIN.LIB`.
- `3D`: models as text. `WLD`, `EVE`, `ROB`: commented text, worlds, space
  events and dialogue.
- `*.NAV`: video with Indeo 3 and 4 (`IV32`, `IV41`).
- `*.DBN`: star map. `*.FAD`, `*.ALF`: probably shading and blending tables.

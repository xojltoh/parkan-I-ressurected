# How the game plays music

Addresses are from the English GOG `PARKAN.EXE` and its `winmm.dll`.

The game plays CD audio through `mciSendCommandA` in TMSF format, tracks 2-7.
GOG's `winmm.dll` implements that with `MUSIC/Track02.ogg` to `Track07.ogg`.

## Game side

- `41ef10(hwnd, track)` plays a track. 2-6: `NOTIFY|FROM|TO`, up to the next
  track. 7: `NOTIFY|FROM`. 0 means resume: `NOTIFY|TO` without `FROM`
  (for track 7 the game passes `FROM` even here).
- `41f010(stop)` sends `MCI_STOP`, or `MCI_PAUSE` when `stop` is 0.
- `41f070` returns the current track while playing, otherwise -1.
- The track depends on a type byte stored for the current map entry
  (`4711ec`), through the table at `448d30` plus 2: types 0-5 play tracks
  5, 3, 2, 7, 6, 4. It changes only when an entry of another type is entered.
- On a successful `MM_MCINOTIFY` the same track is started again (`422567`),
  so looping one track within a region is the game's own design.
- `410a79` pauses the CD, plays one of four sound clips instead, and resumes
  the CD with `41ef10(hwnd, 0)` shortly after the condition ends.

The indoor game never changes the music: `WALK3D.DLL` does not touch it.

## In the native engine

The tracks change with what happens indoors, which the original does not do:
6 in a fight and for some seconds after it, 3 in a level without robots, 7
after death, 5 otherwise. 6 has by far the strongest beat of all, 3 and 5 have
almost none, 7 is a low drone. Tracks fade over and go on where they stopped.

## Bug in GOG's wrapper

The player thread (`6ad41280`) leaves its loop on pause, and on resume calls
`6ad459e0`, which closes and reopens the file at the offset in `6ad52028`.
That offset is written only by a play command with `FROM`, never on pause.
So every resume restarts the track from the beginning, where a CD would
continue from where it stopped.

A replacement has to keep the position across pause and resume, and send
`MM_MCINOTIFY` when a track ends.

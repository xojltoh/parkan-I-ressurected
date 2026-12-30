# The space game

What `PARKAN.EXE` (English GOG version) does, and what `space` does like it.
Addresses are of functions there. What differs is said below each part.

## Colonies (`419600`)

- A mine grows to 5 shafts. The next one needs 2 robots for each shaft and 2
  more, and the second one a geologist. With 5 shafts, 12 robots and organic
  matter, 2 robots found a plant.
- A plant grows to 8 shops in the same way. It needs a technologist after the
  first, an engineer after the third, and a scientist after the seventh.
- Two robots work in each shaft. Each gives minerals times 0.065 of fuel in a
  minute, and burns 0.2, or more below 18 degrees. Without fuel they break.
- A minute gives organic times 0.0025 small missiles (from 2 shops), 0.001 big
  ones (3), 0.00025 of each kind of drone (4 to 7), 0.0001 guards (8).
- Transports trade what is needed, pirates rob 650 fuel or break robots
  (`41a480`). For systems the player was away from, this is made up for: one
  visit of each ship for every 520000/270 seconds times planets.
- A planet without anybody belongs to whoever brings robots or breaks the last.
  Nothing costs anything there, nor on planets and ships of clans 6 and 7
  (`455934`).

## Jumps (`4156a0`)

A unit of the map costs 1000/640 fuel, and as many seconds. The small jumper
does not lead into the hidden sector. With each jump clans forget a tenth of
what they think of the player.

## Relations

Below -5 a clan is an enemy: it attacks, does not buy, and wants many times
the price. A hit costs 3, a payment brings 2, a mission 10 or costs 5.

## Contacts (`4121e0`, texts `412a50`)

Orbiting ships sell the next part of the story for (100 - relation) times its
number, at least 5, and then nothing new in this system for 36000 seconds.
A ship is of the clan that has its planet (`4285f0`).
Transports sell the most precious thing on board, pirates want fuel for peace.

## Missions (`41c9b0`, `41e0e0`)

Seven kinds, offered by colonies of clans that are not enemies, if there are
pirates in the system and 500 fuel to pay with. They start near or away from
the place and bring ships from elsewhere in the system. Jumping away fails them.

## Story (`41f140`)

Each piece of information puts something in the galaxy: the small jumper in
this system, then recovery unit, nuclear gun, three parts of the ship
Wanderer, generator and proton gun. The last part makes the Wanderer appear at
a star without planets, with the large jumper aboard. In the hidden sector
follow super radar, laser gun, and the planet that Astron besieges. Then
Hegemount is found, but the time is over: with the key from the meeting at
that star, the time machine leads back. Behind him is the teleport to the
second map (`STARSEC1.DBN`) with the base Argus.

- The besieged planet is free when its guards are beaten and the player lands
  (`416652`).
- Planets of Hegemount and Argus have a shield: without the shield penetrator
  the ship is thrown back (`42c668`).
- Things are used up: two of the three parts when the Wanderer is found, the
  weaker guns by a better one (`421060`), the key by the jump to the teleport.

Different from the original: the news of the teleport comes after the fight
with Hegemount, not on landing, and news aboard ships counts when the player
comes aboard, not when the computer is read.

## Meetings (`421220`)

`SCENAE01` to `05` run in systems whose event has the number. The first, with
robbers, may happen in any system with three pirates, once in 12 times or more
often with more fuel. A new game starts with the second (`422830`): a transport
chased by pirates calls, and tells the first news of the story to those who
come aboard; then the event of the system is over. A ship says its line of the
last event when it comes, when it leaves, and when it is called.

Whoever says a line within reach of the radar becomes the target: the ship is
seen on the left display and the pilot on the right one. The autopilot keeps
its course. The second number in the list of clans of a system is not a clan,
but the class of its large ships (7 to 9), which transports of a meeting have
(`4016b8`); they belong to the clan of some planet there (`421220`).
If the pirates are faster than the player, any other ship there tells the first
news (`4186a5`).

## Landing (`416320`)

The level is `LAB` with the picture of the planet modulo 23 plus 1, or
`JUMPER`, `PRICH` (besieged), `TIME`, `STATION` (Hegemount), `TELE`, `ARGUS`;
`SAT` for moons and `SATP` for the base of pirates; `SHIP` with the class. Two
guards protect every robot of a colony.

## Films (`415870`, `415ea0`, `425cc0`)

`LAND` with a number for the picture of the planet or moon, or one for the class
of the other ship, then `OUTDOOR`. On the way back `INDOOR`, then `TOFF` with the
number if it is below 18. `DEATH` in space, `DEATHW` on foot, `FINAL` in Argus.
A key ends all that follow each other.

How robots and things are spread over the levels of a station is made up, and
that a computer can be used only once a level is safe.

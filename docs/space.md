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
- A planet may have an embryo, a corpse (1 in 2 each), a geologist (1 in 3), a
  technologist (4), an engineer (5) and a scientist (8) from the start (`4492d0`).
  They lie around. Embryos go to work at take-off if nobody takes them.
- Nothing costs anything there, nor on planets and ships of clans 6 and 7
  (`455934`).

## Jumps (`4156a0`)

A unit of the map costs 1000/640 fuel, and as many seconds. The small jumper
does not lead into the hidden sector. With each jump clans forget a tenth of
what they think of the player.

## Relations

Below -5 a clan is an enemy: it attacks, does not buy, and wants many times
the price. A hit costs 3, a payment brings 2, a mission 10 or costs 5.

## Who a planet belongs to (`417eae`)

Decided at take-off, after the robots brought have gone to work. An empty planet
needs a mine or plant with robots, so two of them. Another one changes hands when
no worker and no guard is left there, nor a guard ship in orbit (role 0). The
T-Orbiter has role 3 and does not count, though players say so. Robots brought
too early work for the old clan.

## Guns (`42a530`)

Mass, nuclear, proton and laser guns take away 1, 2, 3 and 1, but the laser
shoots five in a row. Each shot costs 5 of the energy, also with the laser;
players of other versions report 10.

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

Whoever lands at Hegemount reads there where the teleport is (`416aff`).
News aboard ships and in stations counts when a computer there is read
(`418ad3`), and is as good as unheard until then.

## Targets and displays (`431923`, `414350`)

The marked ship and the marked planet do not depend on each other; the
autopilot flies to the planet. Without a marked ship, any that comes within
reach of the radar is marked as if it had called. Fighters of class 2 are only seen
by the super radar. When nobody is left, both displays go back to their menus.
A page comes in the place of the map, else beside the pilot, else instead of a
menu, else on the left.

With a free mouse (right button), a click in the window marks the nearest ship,
a click on the radar the ship there, and one on the hatches beside it gives the
mouse back to the ship. The arrows at the right of the window turn the pages of
the notebook, each shown for 300 ticks. The button R calls the marked drone back
(`403867`); one is only sent to a marked ship that is 500 or more away.
Different from the original: all come back if none is marked.

A second click on the marked ship shoots and steers again, which the original
does not know. There, as here, no gun works without energy (`4113f0`), and the
autopilot does not keep anybody from shooting.

## Boost (`403470`)

The speed grows from cruise towards the fastest by the part of a reserve that
is left. It sinks by 0.001 for each tick with the boost, and grows by 0.005
without. After it, the ship keeps its full cruising speed.

## Meetings (`421220`)

`SCENAE01` to `05` run in systems whose event has the number. The first, with
robbers, may happen in any system with three pirates, once in 12 times or more
often with more fuel. A new game starts with the second (`422830`): a transport
chased by pirates calls, and tells the first news of the story to those who
come aboard; then the event of the system is over. A ship says its line of the
last event when it comes, when it leaves, and when it is called.

Whoever says a line within reach of the radar becomes the target: the ship is
seen on one display and the pilot on the other, the active one. The autopilot keeps
its course. The second number in the list of clans of a system is not a clan,
but the class of its large ships (7 to 9), which transports of a meeting have
(`4016b8`); they belong to the clan of some planet there (`421220`).
If the pirates are faster than the player, any other ship there tells the first
news (`4186a5`).

## Landing (`416320`)

The level is `LAB` with the picture of the planet modulo 23 plus 1, or
`JUMPER`, `PRICH` (besieged), `TIME`, `STATION` (Hegemount), `TELE`, `ARGUS`;
`SAT` for moons and `SATP` for the base of pirates; `SHIP` with the class.

## Robots of a planet (`4165b0`, `WALK3D.DLL` `10027e30`, `1002aa30`)

All stations have room for 5 or more shafts and 8 shops. Those that the planet
does not have are closed, with a picture on their doors. What is left are the
four to eight levels every planet has, and one for each shaft and shop.

- Miners are only in open shafts and workers only in open shops, as many in each
  as there are places. There are two of them for a shaft or shop.
- Guards can be anywhere: two for each miner and worker, or 25 at places of the
  story, and 10 to 24 on planets that belong to nobody. They fill the first
  level, and the others get a share of the rest.
- A share is what is left divided by the levels nobody has seen, at least one.
  Levels behind closed doors count as well, so some robots and things stay
  unseen; they are there the next time. A planet changes hands only when none is
  left, seen or not (`417eae`).
- All robots of a clan look the same: guards those of the garrison, the others
  those of the clan of the planet.
- Without a mine and plant the relation to the clan of the guards counts, which
  are pirates (clan 2) on planets of nobody.

A robot attacks if the relation is below -5 minus a random number up to 14, each
time it decides anew. Each thing taken from another clan costs 2, so robots of a
clan that is neutral may attack from the third thing on. The jumper is a thing
like any other. Friends do not mind, nor does anybody on planets of nobody
(`416a10`). Each hit costs 1 and a tenth of its damage (`1000c25f`).

Nobody comes to help who is hit, nor does it turn around.

## Things in a place (`10027e30`)

From the last kind to the first, each level gets a share of what is left, one
of a kind in a place, and fuel in cans of a sixteenth of all (an eighth on moons, half
in ships). Friends (clans 6, 7 and 9) have everything in the first level with
stores (rooms of kinds 31 to 40).

Kinds from 13 on are only in secret places. A level with some has them with a
chance of one in as many levels with secret places as are left; shafts and shops
do not count. In two stations one such level is out of reach for small colonies.
Ammunition comes last, where there is still a place.

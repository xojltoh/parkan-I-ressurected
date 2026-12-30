//! Tests of the whole space game: from the first jumper to the end.

use crate::campaign::{Campaign, KEY, LARGE_JUMPER, NoJump, SMALL_JUMPER};
use crate::contact::Offer;
use crate::economy::CORPSE;
use crate::flight::{Body, BodyKind, EMBRYO, Event, FUEL, PENETRATOR, Role, Target};
use crate::galaxy::{EMPTY, PARKAN};
use crate::mission::Task;
use crate::player::{Choice, Controls, WHOLE};
use crate::visit::{Deeds, NoDeal, Place, Robots, Secret, Stay, Works};

fn start(seed: u64) -> Campaign {
    Campaign::new(seed, Vec::new())
}

/// The body of a planet of this system.
fn body(campaign: &Campaign, planet: usize) -> usize {
    let bodies = &campaign.flight.bodies;
    bodies.iter().position(|body| body.kind == BodyKind::Planet(planet)).unwrap()
}

fn land(campaign: &mut Campaign, planet: usize) -> Stay {
    let body = body(campaign, planet);
    campaign.land(body).unwrap()
}

/// What the player did, without a change of what the clan thinks.
fn deeds(campaign: &Campaign, stay: &Stay) -> Deeds {
    let relation = campaign.flight.relations[usize::from(stay.clan)];
    Deeds { relation, ..Deeds::default() }
}

fn first_planet(campaign: &Campaign) -> usize {
    campaign.map.systems[campaign.flight.system].planets.start
}

#[test]
fn the_first_news_leads_to_a_jumper_that_opens_the_way() {
    let mut campaign = start(5);
    let other = usize::from(campaign.flight.system == 0);
    assert_eq!(campaign.can_jump(other), Err(NoJump::NoJumper));
    let text = campaign.tell();
    assert!(text.contains("LOOKING FOR JUMPER"), "{text}");
    let planet = campaign.map.planets.iter().position(|planet| planet.item == Some(13)).unwrap();
    assert_eq!(campaign.map.planets[planet].system, campaign.flight.system);
    let stay = land(&mut campaign, planet);
    assert_eq!(stay.world, "JUMPER");
    assert!(stay.finds.contains(&(SMALL_JUMPER, 1)));
    let deeds = Deeds { taken: vec![(SMALL_JUMPER, 1)], ..deeds(&campaign, &stay) };
    campaign.leave(&stay, &deeds);
    assert_eq!(campaign.stores[planet].count(SMALL_JUMPER), 0);

    campaign.flight.player.items[FUEL] = 100_000;
    let hidden = campaign.map.systems.len() - 1;
    assert_eq!(campaign.can_jump(hidden), Err(NoJump::NoLargeJumper));
    let (time, cost) = (campaign.flight.time, campaign.can_jump(other).unwrap());
    campaign.jump(other).unwrap();
    assert_eq!(campaign.flight.system, other);
    assert_eq!(campaign.fuel(), 100_000 - cost);
    assert!(campaign.flight.time > time && campaign.is_valid());
    campaign.flight.player.items[FUEL] = 0;
    assert!(matches!(campaign.can_jump(0), Err(NoJump::Fuel(_))) || other == 0);
}

#[test]
fn colonies_trade_and_repair() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.plant, there.plant_robots, there.organic) = (3, 2, 4, 5);
    campaign.stores[planet].stock[0] = 2.0;
    campaign.stores[planet].stock[FUEL] = 5000.0;
    campaign.flight.player.items[FUEL] = 1000;
    let stay = land(&mut campaign, planet);
    let missiles = campaign.flight.player.items[0];
    campaign.buy(&stay, 0).unwrap();
    assert_eq!(campaign.flight.player.items[0], missiles + 1);
    assert!(campaign.fuel() < 1000);
    let fuel = campaign.fuel();
    campaign.sell(&stay, 0).unwrap();
    assert!(campaign.fuel() > fuel && campaign.fuel() <= 1000);
    assert_eq!(campaign.buy(&stay, SMALL_JUMPER), Err(NoDeal::NotSold));
    campaign.flight.player.items[FUEL] = 0;
    assert_eq!(campaign.buy(&stay, 0), Err(NoDeal::NoFuel));

    assert_eq!(campaign.repair_price(&stay), None);
    campaign.flight.player.systems[2] = 5;
    assert_eq!(campaign.repair_price(&stay), Some(100));
    assert_eq!(campaign.repair(&stay), Err(NoDeal::NoFuel));
    campaign.flight.player.items[FUEL] = 100;
    campaign.repair(&stay).unwrap();
    assert_eq!((campaign.fuel(), campaign.flight.player.systems[2]), (0, WHOLE));
}

#[test]
fn two_robots_found_a_colony() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.mine, there.mine_robots) = (EMPTY, 0, 0);
    (there.plant, there.plant_robots, there.defenders) = (0, 0, 0);
    campaign.stores[planet].stock[EMBRYO] = 0.0;
    campaign.flight.player.items[EMBRYO] = 2;
    let stay = land(&mut campaign, planet);
    campaign.sell(&stay, EMBRYO).unwrap();
    campaign.sell(&stay, EMBRYO).unwrap();
    let deeds = deeds(&campaign, &stay);
    campaign.leave(&stay, &deeds);
    let there = &campaign.map.planets[planet];
    assert_eq!((there.clan, there.mine, there.mine_robots), (PARKAN, 1, 2));
}

#[test]
fn one_robot_founds_nothing() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.mine, there.mine_robots) = (EMPTY, 0, 0);
    (there.plant, there.plant_robots, there.defenders) = (0, 0, 0);
    campaign.stores[planet].stock[EMBRYO] = 0.0;
    campaign.flight.player.items[EMBRYO] = 1;
    let stay = land(&mut campaign, planet);
    campaign.sell(&stay, EMBRYO).unwrap();
    let deeds = deeds(&campaign, &stay);
    campaign.leave(&stay, &deeds);
    assert_eq!(campaign.map.planets[planet].clan, EMPTY);
}

#[test]
fn a_beaten_colony_changes_hands() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.mine, there.mine_robots, there.plant_robots) = (3, 2, 4, 0);
    let stay = land(&mut campaign, planet);
    assert!(stay.robots.all() >= 4 && !stay.own);
    let deeds = Deeds { broken: stay.robots, cleared: true, relation: -50, ..Deeds::default() };
    campaign.leave(&stay, &deeds);
    assert_eq!(campaign.map.planets[planet].clan, PARKAN);
    assert_eq!(campaign.map.planets[planet].mine_robots, 0);
    assert_eq!(campaign.flight.relations[usize::from(stay.clan)], -50);
}

#[test]
fn guards_that_had_no_room_keep_a_colony_until_the_next_visit() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.mine, there.mine_robots, there.plant_robots) = (3, 2, 4, 0);
    campaign.stores[planet].stock[EMBRYO] = 0.0;
    let stay = land(&mut campaign, planet);
    // All that could be seen are broken.
    let broken = Robots { guards: stay.robots.guards - 3, ..stay.robots };
    campaign.leave(&stay, &Deeds { broken, cleared: true, ..Deeds::default() });
    assert_eq!(campaign.map.planets[planet].clan, 3);
    let stay = land(&mut campaign, planet);
    assert_eq!(stay.robots, Robots::default(), "nobody is left to be guarded");
    campaign.leave(&stay, &Deeds { cleared: true, ..Deeds::default() });
    assert_eq!(campaign.map.planets[planet].clan, PARKAN);
}

#[test]
fn all_fuel_of_the_own_clan_lies_around() {
    for (clan, fuel) in [(3, 25), (PARKAN, 1000)] {
        let mut campaign = start(8);
        let planet = first_planet(&campaign);
        let there = &mut campaign.map.planets[planet];
        (there.clan, there.mine, there.mine_robots) = (clan, 0, 0);
        (there.plant, there.plant_robots) = (0, 0);
        campaign.stores[planet].stock[FUEL] = 1000.0;
        let stay = land(&mut campaign, planet);
        assert!(stay.finds.contains(&(FUEL, fuel)), "{clan}: {:?}", stay.finds);
    }
}

#[test]
fn each_worker_has_two_guards_and_those_who_break_are_missed() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.mine, there.mine_robots) = (3, 2, 4);
    (there.plant, there.plant_robots) = (1, 2);
    let stay = land(&mut campaign, planet);
    assert_eq!(stay.robots, Robots { guards: 12, miners: 4, workers: 2 });
    assert_eq!(stay.works, Some(Works { shafts: 2, shops: 1 }));
    let broken = Robots { guards: 1, miners: 3, workers: 0 };
    campaign.leave(&stay, &Deeds { broken, ..deeds(&campaign, &stay) });
    let there = &campaign.map.planets[planet];
    assert_eq!((there.mine_robots, there.plant_robots, there.defenders), (1, 2, 11));
}

#[test]
fn robots_are_made_of_the_remains_of_others() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let stay = land(&mut campaign, planet);
    let corpses = campaign.stores[planet].count(CORPSE);
    let before = campaign.flight.player.items[CORPSE];
    // Three can be used, and two of them are taken.
    let deeds = Deeds {
        broken: Robots::guards(4),
        remains: 3,
        taken: vec![(CORPSE, 2)],
        ..deeds(&campaign, &stay)
    };
    campaign.leave(&stay, &deeds);
    assert_eq!(campaign.stores[planet].count(CORPSE), corpses + 1);
    assert_eq!(campaign.flight.player.items[CORPSE], before + 2);
}

#[test]
fn a_beaten_colony_is_kept_by_its_guard_ships_and_new_robots() {
    for (has_guard, embryos) in [(true, 0.0), (false, 2.0)] {
        let mut campaign = start(8);
        let planet = first_planet(&campaign);
        let there = &mut campaign.map.planets[planet];
        (there.clan, there.mine, there.mine_robots, there.plant_robots) = (3, 2, 4, 0);
        campaign.stores[planet].stock[EMBRYO] = embryos;
        let body = body(&campaign, planet);
        campaign.flight.ships.retain(|_, ship| ship.role != Role::Guard);
        let id = *campaign.flight.ships.keys().next().unwrap();
        let ship = campaign.flight.ships.get_mut(&id).unwrap();
        (ship.role, ship.home) = (if has_guard { Role::Guard } else { Role::Orbiter }, body);
        let stay = land(&mut campaign, planet);
        let deeds = Deeds { broken: stay.robots, cleared: true, ..Deeds::default() };
        campaign.leave(&stay, &deeds);
        assert_eq!(campaign.map.planets[planet].clan, 3, "guard: {has_guard}");

        // The orbiter alone keeps nothing.
        campaign.flight.ships.get_mut(&id).unwrap().role = Role::Orbiter;
        campaign.stores[planet].stock[EMBRYO] = 0.0;
        let stay = land(&mut campaign, planet);
        let deeds = Deeds { broken: stay.robots, cleared: true, ..Deeds::default() };
        campaign.leave(&stay, &deeds);
        assert_eq!(campaign.map.planets[planet].clan, PARKAN);
    }
}

#[test]
fn ships_sell_what_they_have() {
    let mut campaign = start(8);
    let ship = campaign.flight.ships.iter().find(|(_, ship)| ship.role == Role::Transport);
    let id = *ship.unwrap().0;
    let ship = campaign.flight.ships.get_mut(&id).unwrap();
    ship.cargo = [0; crate::flight::ITEMS];
    (ship.cargo[EMBRYO], ship.cargo[0]) = (1, 3);
    let clan = usize::from(ship.clan);
    campaign.flight.relations[clan] = 0;
    campaign.flight.player.items[FUEL] = 1000;
    campaign.flight.player.target = Some(Target::Ship(id));
    campaign.meet_target();
    let (offer, price) = campaign.contact.as_ref().unwrap().offer.unwrap();
    assert_eq!(offer, Offer::Item(0));
    assert!(campaign.accept());
    assert_eq!(campaign.fuel(), 1000 - price);
    assert_eq!(campaign.flight.ships[&id].cargo[0], 2);
    assert_eq!(campaign.flight.capsules.len(), 1);
    assert!(!campaign.accept(), "only once");
}

#[test]
fn hunters_are_fought_for_pay() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    campaign.map.planets[planet].clan = 3;
    campaign.map.planets[planet].mine_robots = 4;
    campaign.stores[planet].stock[FUEL] = 50_000.0;
    let body = body(&campaign, planet);
    let mission = (0..200).filter_map(|_| campaign.offer_mission(body, planet));
    let mission = mission.into_iter().find(|mission| mission.task == Task::Hunt).unwrap();
    let (pay, goal) = (mission.pay, mission.body);
    campaign.mission = Some(mission);
    campaign.flight.player.position = campaign.flight.bodies[goal].position;
    campaign.flight.player.position[0] += 30_000.0;
    let fuel = campaign.fuel();
    campaign.follow_mission();
    assert!(campaign.mission.as_ref().unwrap().started);
    campaign.follow_mission();
    assert!(campaign.mission.is_some(), "they are still there");
    let relation = campaign.flight.relations[3];
    campaign.flight.ships.retain(|_, ship| ship.role != Role::Pirate);
    campaign.follow_mission();
    assert!(campaign.mission.is_none());
    assert_eq!(campaign.fuel(), fuel + pay);
    assert_eq!(campaign.flight.relations[3], relation + 10);
}

#[test]
fn the_story_can_be_played_to_its_end() {
    for seed in 1..20 {
        let mut campaign = start(seed);
        campaign.flight.player.items[SMALL_JUMPER] = 1;
        campaign.flight.player.items[FUEL] = 1_000_000;
        for step in 0..8 {
            assert_eq!(campaign.story.step, step);
            campaign.tell();
        }
        let wanderer = campaign.story.wanderer.unwrap();
        campaign.tell();
        assert_eq!(campaign.story.step, 8, "not without the large jumper");

        campaign.jump(wanderer).unwrap();
        let ship = campaign.flight.ships.iter().find(|(_, ship)| ship.cargo[LARGE_JUMPER] > 0);
        let id = *ship.unwrap().0;
        let mut stay = campaign.board(id).unwrap();
        campaign.read_news(&mut stay);
        assert!(stay.world == "SHIP10" && stay.robots.all() == 0);
        let taken = Deeds { taken: vec![(LARGE_JUMPER, 1)], ..deeds(&campaign, &stay) };
        campaign.leave(&stay, &taken);
        while campaign.story.step < 12 {
            let step = campaign.story.step;
            campaign.tell();
            assert_eq!(campaign.story.step, step + 1, "seed {seed}");
        }

        let hegemount = campaign.story.vanished.unwrap();
        campaign.jump(hegemount).unwrap();
        let is_planet = |body: &Body| matches!(body.kind, BodyKind::Planet(_));
        assert!(!campaign.flight.bodies.iter().any(is_planet), "he is gone");
        campaign.flight.player.items[KEY] = 1;
        let machine = campaign.story.time_machine.unwrap();
        campaign.jump(campaign.map.planets[machine].system).unwrap();
        assert_eq!(land(&mut campaign, machine).secret, Some(Secret::TimeMachine));
        campaign.go_back_in_time();
        campaign.jump(hegemount).unwrap();
        let planet = first_planet(&campaign);
        let there = campaign.flight.bodies[body(&campaign, planet)].clone();
        let mut approach = |items: u32| {
            let player = &mut campaign.flight.player;
            player.items[PENETRATOR] = items;
            player.position = there.position;
            player.position[2] -= there.radius * 1.5;
            player.frame = crate::vector::Frame::default();
            campaign.advance(&Controls::default());
            campaign.flight.events.clone()
        };
        let events = approach(0);
        assert!(events.contains(&Event::Shielded), "seed {seed}: {events:?}");
        assert!(approach(1).iter().any(|event| matches!(event, Event::Landed(_))));
        let stay = land(&mut campaign, planet);
        assert_eq!((stay.world.as_str(), stay.clan), ("STATION", 2));
        let teleport = campaign.story.teleport.expect("his orders tell about the teleport");
        assert!(stay.news.contains("SECRET TELEPORT"), "{}", stay.news);
        assert_eq!(campaign.messages.last(), Some(&stay.news));
        assert_eq!(land(&mut campaign, planet).news, stay.news, "they stay the same");
        let deeds = Deeds { cleared: true, relation: -1000, ..Deeds::default() };
        campaign.leave(&stay, &deeds);
        assert!(campaign.is_valid());

        campaign.jump(campaign.story.teleport_system(&campaign.map).unwrap()).unwrap();
        assert_eq!(land(&mut campaign, teleport).secret, Some(Secret::Teleport));
        let mut beyond = start(seed + 100).map;
        let base = beyond.systems.iter().position(|system| !system.planets.is_empty()).unwrap();
        beyond.systems[base].event = 5;
        campaign.teleport(beyond);
        assert!(campaign.is_valid() && campaign.flight.system == base);
        let planet = first_planet(&campaign);
        assert_eq!(land(&mut campaign, planet).secret, Some(Secret::Shield));
    }
}

#[test]
fn long_games_stay_valid() {
    for seed in 1..6 {
        let mut campaign = start(seed);
        campaign.flight.player.items[SMALL_JUMPER] = 1;
        for step in 0..40 {
            for tick in 0..300 {
                let controls = Controls { faster: 1, fire: tick % 7 == 0, ..Controls::default() };
                campaign.advance(&controls);
                if tick % 50 == 0 {
                    campaign.choose_target(Choice::Next);
                    campaign.accept();
                }
            }
            campaign.flight.player.items[FUEL] = 50_000;
            campaign.flight.player.systems = [WHOLE; 8];
            let system = (campaign.flight.system * 7 + step + 1) % campaign.map.systems.len();
            let _ = campaign.jump(system);
            for body in 1..campaign.flight.bodies.len() {
                // Nobody lands on a star, and some have a companion.
                let Some(stay) = campaign.land(body) else {
                    assert_eq!(campaign.flight.bodies[body].kind, BodyKind::Star);
                    continue;
                };
                assert!(matches!(stay.place, Place::Planet(..) | Place::Moon(..)));
                let deeds = deeds(&campaign, &stay);
                campaign.leave(&stay, &deeds);
            }
            let ships: Vec<_> = campaign.flight.ships.keys().copied().collect();
            for id in ships {
                let mut stay = campaign.board(id).unwrap();
                campaign.read_news(&mut stay);
                let deeds = deeds(&campaign, &stay);
                campaign.leave(&stay, &deeds);
            }
            assert!(campaign.is_valid(), "seed {seed}, step {step}");
        }
    }
}

/// Each kind of meeting has its own file; this is the one a game starts with.
const RESCUE: &str = "4
0
1
8
1
columns
2 1 3 100 200 2500 -2 1 300 1
0
0
1
Help!
0
1
30
0
columns
1
1
0
1
Dock to my ship!
0
1
40
0
columns
0
0
1
Welcome!
6
0
5
0
columns
0
1
0
0
";

#[test]
fn the_first_transport_calls_and_begins_the_story() {
    let scenes = vec![Vec::new(), parkan_formats::scenario::parse(RESCUE.as_bytes()).unwrap()];
    let mut campaign = Campaign::new(5, scenes);
    let wait = |campaign: &mut Campaign, seconds: u64| {
        let end = campaign.flight.time + seconds;
        let mut said = Vec::new();
        while campaign.flight.time < end {
            campaign.advance(&Controls::default());
            said.append(&mut campaign.messages);
        }
        said
    };
    assert_eq!(wait(&mut campaign, 10), ["Help!"]);
    let transport = campaign.contact.clone().unwrap().ship;
    assert_eq!(campaign.flight.player.target, Some(Target::Ship(transport)));
    assert_eq!(wait(&mut campaign, 25), ["Dock to my ship!"]);
    assert_eq!(campaign.contact.clone().unwrap().text, "Dock to my ship!");
    // The later line is only heard by those who call.
    assert_eq!(wait(&mut campaign, 10), Vec::<String>::new());
    campaign.contact = None;
    campaign.flight.player.target = Some(Target::Ship(transport));
    campaign.meet_target();
    assert_eq!(campaign.contact.clone().unwrap().text, "Welcome!");

    let mut stay = campaign.board(transport).unwrap();
    assert!(stay.news.contains("LOOKING FOR JUMPER"), "{}", stay.news);
    assert_ne!(campaign.map.systems[0].event, 0, "nobody has read it");
    campaign.read_news(&mut stay);
    assert_eq!(campaign.map.systems[0].event, 0, "it is told once");
}

#[test]
fn a_ship_and_a_planet_are_chosen_apart() {
    let mut campaign = start(3);
    campaign.choose_planet(true);
    let first = campaign.flight.player.planet;
    let id = *campaign.flight.ships.keys().next().unwrap();
    campaign.choose_ship(id);
    assert_eq!(campaign.flight.player.planet, first);
    campaign.choose_planet(true);
    assert_eq!(campaign.flight.player.target, Some(Target::Ship(id)));
    let second = campaign.flight.player.planet;
    assert!(second.is_some() && second != first);
    assert!(campaign.flight.start_autopilot());
    assert_eq!(campaign.flight.player.course, second.map(Target::Body));
}

#[test]
fn who_comes_near_is_looked_at() {
    let mut campaign = start(3);
    let ship = campaign.flight.ships.values().next().unwrap().clone();
    campaign.flight.ships.clear();
    let place = campaign.flight.player.position;
    let add = |campaign: &mut Campaign, id, class, away| {
        let mut ship = ship.clone();
        (ship.class, ship.position) = (class, crate::vector::add(place, [away, 0.0, 0.0]));
        campaign.flight.ships.insert(id, ship);
    };
    add(&mut campaign, 1, 0, 1e6);
    add(&mut campaign, 2, crate::class::STEALTHY, 2000.0);
    assert!(!campaign.look_around());
    assert_eq!(campaign.flight.player.target, None);
    add(&mut campaign, 3, 0, 2000.0);
    assert!(campaign.look_around());
    assert_eq!(campaign.flight.player.target, Some(Target::Ship(3)));
    assert!(!campaign.look_around(), "only once");
    campaign.flight.ships.remove(&3);
    campaign.flight.player.items[23] = 1;
    assert!(!campaign.look_around(), "the other one is still there");
    campaign.flight.player.items[23] = 0;
    assert!(!campaign.look_around());
    assert_eq!(campaign.flight.player.target, None);
}

#[test]
fn ships_belong_to_whoever_has_their_planet() {
    let mut campaign = start(5);
    campaign.flight.relations[3] = -50;
    for planet in &mut campaign.map.planets[..4] {
        planet.clan = 3;
    }
    campaign.flight.enter(&mut campaign.map, 0);
    let ships = campaign.flight.ships.values().filter(|ship| ship.role == Role::Transport);
    assert!(ships.clone().count() > 0 && ships.clone().all(|ship| ship.clan == 3));
}

#[test]
fn nobody_pays_for_robots_on_an_empty_planet() {
    let mut campaign = start(8);
    let planet = first_planet(&campaign);
    let there = &mut campaign.map.planets[planet];
    (there.clan, there.mine, there.mine_robots) = (EMPTY, 0, 0);
    (there.plant, there.plant_robots) = (0, 0);
    campaign.stores[planet].stock[FUEL] = 0.0;
    campaign.flight.player.items[EMBRYO] = 2;
    let stay = land(&mut campaign, planet);
    assert_eq!((stay.free, stay.own), (true, false));
    campaign.sell(&stay, EMBRYO).unwrap();
    campaign.sell(&stay, EMBRYO).unwrap();
    let deeds = deeds(&campaign, &stay);
    campaign.leave(&stay, &deeds);
    assert_eq!(campaign.map.planets[planet].clan, PARKAN);
}

#[test]
fn a_siege_ends_with_the_guards() {
    let mut campaign = start(5);
    campaign.flight.player.items[LARGE_JUMPER] = 1;
    campaign.story.step = 10;
    campaign.tell();
    let planet = campaign.story.besieged.unwrap();
    campaign.flight.player.items[FUEL] = 100_000;
    campaign.jump(campaign.map.planets[planet].system).unwrap();
    let stay = land(&mut campaign, planet);
    assert_eq!((stay.world.as_str(), stay.clan, stay.own), ("PRICH", 2, false));
    campaign.map.planets[planet].guards = 0.0;
    let stay = land(&mut campaign, planet);
    assert_eq!((stay.world.as_str(), stay.own), ("PRICH", true));
    assert!(stay.finds.contains(&(PENETRATOR, 1)));
}

#[test]
fn the_story_begins_without_the_caller_too() {
    let mut campaign = start(5);
    campaign.map.systems[campaign.flight.system].event = crate::script::RESCUE;
    let ships = campaign.flight.ships.iter();
    let mut ships = ships.filter(|(_, ship)| ship.role == Role::Transport);
    let id = *ships.next().unwrap().0;
    let stay = campaign.board(id).unwrap();
    assert!(stay.news.contains("LOOKING FOR JUMPER"), "{}", stay.news);
    let nothing = deeds(&campaign, &stay);
    campaign.leave(&stay, &nothing);
    assert_eq!((campaign.story.step, campaign.notes.len()), (0, 0), "it was not read");
    let mut again = campaign.board(id).unwrap();
    assert_eq!(again.news, stay.news);
    campaign.read_news(&mut again);
    campaign.read_news(&mut again);
    assert_eq!((campaign.story.step, campaign.notes.len()), (1, 1), "it counts once");
}

#[test]
fn hegemount_does_not_move_when_nobody_reads_his_call() {
    let mut campaign = start(5);
    campaign.flight.player.items[LARGE_JUMPER] = 1;
    campaign.story.step = 11;
    let call = campaign.next_news();
    let story = campaign.story.clone();
    assert_eq!(campaign.next_news(), call);
    assert_eq!(campaign.story.time_machine, story.time_machine);
    assert_eq!((story.step, campaign.notes.len()), (11, 0));
    assert_eq!(campaign.tell(), call);
    assert_eq!((campaign.story.step, campaign.notes.len()), (12, 2));
}

#[test]
fn the_time_machine_does_not_vanish_with_hegemount() {
    for seed in (1..400).step_by(2) {
        let mut campaign = start(seed);
        campaign.flight.player.items[LARGE_JUMPER] = 1;
        campaign.story.step = 11;
        campaign.tell();
        let machine = campaign.story.time_machine.unwrap();
        let system = campaign.map.planets[machine].system;
        assert_ne!(Some(system), campaign.story.vanished, "seed {seed}");
        assert!(campaign.map.systems[system].planets.contains(&machine), "seed {seed}");
    }
}

#[test]
fn the_wanderer_is_somewhere_even_if_all_empty_stars_are_known() {
    let mut campaign = start(5);
    campaign.left.fill(1);
    campaign.story.step = 7;
    campaign.tell();
    assert!(campaign.story.wanderer.is_some());
}

#[test]
fn finds_are_used_up() {
    let mut campaign = start(5);
    campaign.story.step = 7;
    let items = &mut campaign.flight.player.items;
    for item in [15, 17, 18, 19, 20, 22] {
        items[item] = 1;
    }
    let planet = first_planet(&campaign);
    let stay = land(&mut campaign, planet);
    let deeds = deeds(&campaign, &stay);
    campaign.leave(&stay, &deeds);
    let items = &campaign.flight.player.items;
    assert_eq!([15, 17, 18, 19, 20, 22].map(|item| items[item]), [0, 0, 0, 0, 1, 1]);
}

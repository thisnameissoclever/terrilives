//! Illness slice 2 identity pins: the arithmetic a well housemate runs on,
//! recorded from the tree before any illness effect existed. Every value
//! here must hold before and after the slice. A later task may change a
//! call's arguments (a scale passed as `WELL`, a pace of 4) but never a
//! constant. See `docs/superpowers/plans/2026-11-30-illness-slice-2.md`,
//! Task 1.
use crate::illness::effects::{DrainScale, WELL};
use crate::systems::critical_choices::{after_decay, predict_phases, travel_ticks, Phase};
use crate::test_content;
use crate::Sim;
use bevy_ecs::prelude::*;
use terri_core::{
    AtWork, Eating, FnvHasher, NeedId, Needs, Path, Personality, Position, SimRng, SmartObject,
    Target,
};
use terri_data::ObjectDefId;

/// A personality whose drain differs for every need, so a scale applied to
/// the wrong need shows.
fn uneven() -> Personality {
    let mut personality = Personality::neutral();
    personality.drain = [0.8, 1.1, 0.9, 1.3, 0.7, 1.2, 1.05];
    personality.satisfaction = [1.1, 0.9, 1.2, 1.0, 0.8, 1.15, 0.95];
    personality
}

fn needs_bits(needs: &Needs) -> Vec<u32> {
    NeedId::ALL.map(|id| needs.get(id).to_bits()).to_vec()
}

/// The 30 tiles of an L: 15 east along row 1, then 15 south down column 16.
pub(crate) fn l_path() -> Vec<(i32, i32)> {
    (2..=16)
        .map(|x| (x, 1))
        .chain((2..=16).map(|y| (16, y)))
        .collect()
}

/// One housemate at (1, 1) with full needs, sent along [`l_path`] with no
/// target. Returns the world and the walker.
pub(crate) fn walker() -> (Sim, Entity) {
    let mut sim = test_content::sim_with(20, 20, test_content::pack(Vec::new()));
    let person = sim.spawn_agent(Position { x: 1.0, y: 1.0 }, 100.0);
    sim.world_mut().entity_mut(person).insert((
        Needs::all_at(100.0),
        Path {
            steps: l_path(),
            cursor: 0,
        },
    ));
    (sim, person)
}

/// Every tick's position bits until the walk ends, folded into one hash,
/// with the number of ticks it took and the final position.
pub(crate) fn walk_trace(sim: &mut Sim, person: Entity) -> (u32, u64, (u32, u32)) {
    let mut hash = FnvHasher::default();
    let mut ticks = 0;
    while sim.world().get::<Path>(person).is_some() {
        assert!(ticks < 400, "the walk never ended");
        sim.tick();
        ticks += 1;
        let at = *sim.world().get::<Position>(person).unwrap();
        hash.write_u64(u64::from(at.x.to_bits()));
        hash.write_u64(u64::from(at.y.to_bits()));
    }
    let at = *sim.world().get::<Position>(person).unwrap();
    (ticks, hash.finish(), (at.x.to_bits(), at.y.to_bits()))
}

#[test]
fn a_well_housemate_walks_a_long_path_on_the_same_positions() {
    let (mut sim, person) = walker();
    assert_eq!(
        walk_trace(&mut sim, person),
        (121, 14595397748768922053, (1098907648, 1098907648)),
        "ticks, position hash, final position bits"
    );
}

/// A bed: one interaction carrying the pack's sleep tag.
fn bed_pack(duration: u32) -> &'static terri_data::ContentPack {
    let sleep_tag = terri_data::pack().sleep_tag.clone();
    let mut sleep = test_content::interaction("sleep", &[(NeedId::Energy, 60.0)], duration);
    sleep.tags = vec![sleep_tag];
    test_content::pack(vec![test_content::object_offering("bed", vec![sleep])])
}

/// Runs `decay_needs` alone, so nothing but drain moves a need.
fn decay_once(sim: &mut Sim) {
    let mut schedule = Schedule::default();
    schedule.add_systems(crate::systems::needs::decay_needs);
    schedule.run(sim.world_mut());
}

#[test]
fn a_well_housemate_decays_by_the_same_bits() {
    let pack = bed_pack(400);
    let mut sim = test_content::sim_with(12, 4, pack);
    sim.spawn_object(Position { x: 8.0, y: 1.0 }, ObjectDefId(0));
    let mut people = Vec::new();
    for at in 0..3 {
        let person = sim.spawn_agent(
            Position {
                x: 1.0 + at as f32 * 2.0,
                y: 2.0,
            },
            100.0,
        );
        sim.world_mut()
            .entity_mut(person)
            .insert((Needs::all_at(100.0), uneven()));
        people.push(person);
    }
    // Awake, asleep in the bed, and at work.
    sim.world_mut().entity_mut(people[1]).insert(Eating {
        object: ObjectDefId(0),
        interaction: 0,
        remaining_ticks: 5_000,
    });
    sim.world_mut().entity_mut(people[2]).insert(AtWork {
        remaining_ticks: 5_000,
    });
    let mut seen = Vec::new();
    for tick in 1..=1_000 {
        decay_once(&mut sim);
        if [1, 10, 100, 1_000].contains(&tick) {
            for person in &people {
                seen.push(needs_bits(sim.world().get::<Needs>(*person).unwrap()));
            }
        }
    }
    let expected: Vec<Vec<u32>> = vec![
        vec![
            1120400205, 1120399779, 1120399209, 1120394766, 1120402263, 1120399681, 1120401254,
        ],
        vec![
            1120402156, 1120401985, 1120401757, 1120399980, 1120402979, 1120401946, 1120402575,
        ],
        vec![
            1120401831, 1120401618, 1120401333, 1120399111, 1120402860, 1120401569, 1120402355,
        ],
        vec![
            1120370946, 1120366686, 1120360986, 1120316556, 1120391526, 1120365706, 1120381436,
        ],
        vec![
            1120390456, 1120388746, 1120386466, 1120368696, 1120398686, 1120388356, 1120394646,
        ],
        vec![
            1120387206, 1120385076, 1120382226, 1120360006, 1120397496, 1120384586, 1120392446,
        ],
        vec![
            1120078356, 1120035756, 1119978756, 1119534456, 1120284156, 1120025956, 1120183256,
        ],
        vec![
            1120273456, 1120256356, 1120233556, 1120055856, 1120355756, 1120252456, 1120315356,
        ],
        vec![
            1120240956, 1120219656, 1120191156, 1119968956, 1120343856, 1120214756, 1120293356,
        ],
        vec![
            1117152456, 1116726456, 1116156456, 1107742048, 1119210456, 1116628456, 1118201456,
        ],
        vec![
            1119103456, 1118932456, 1118704456, 1116927456, 1119926456, 1118893456, 1119522456,
        ],
        vec![
            1118778456, 1118565456, 1118280456, 1116058456, 1119807456, 1118516456, 1119302456,
        ],
    ];
    assert_eq!(
        seen, expected,
        "need bits: awake, asleep, at work at ticks 1, 10, 100, 1000"
    );
}

#[test]
fn forecasts_of_a_well_housemate_return_the_same_bits() {
    let pack = terri_data::pack();
    let personality = uneven();
    let needs = Needs::all_at(60.0);
    let mut bits = Vec::new();
    bits.extend(needs_bits(&after_decay(
        pack,
        &needs,
        &personality,
        &WELL,
        37,
    )));
    let shower = pack.object(pack.find("shower").expect("shipped shower"));
    let action = &shower.interactions[0];
    let mut effects = [0.0; terri_core::NEED_COUNT];
    effects[NeedId::Hygiene.index()] = 0.9;
    effects[NeedId::Comfort.index()] = 0.05;
    for asleep in [false, true] {
        let outcome = predict_phases(
            pack,
            &needs,
            &personality,
            &WELL,
            &[
                Phase::Decay(23),
                Phase::Active {
                    ticks: 41,
                    effects,
                    action: Some(action),
                    asleep,
                },
                Phase::Payment(effects),
            ],
        );
        bits.extend(outcome.net_change.map(f32::to_bits));
        bits.push(outcome.completion_ticks);
    }
    let mut low = Needs::all_at(60.0);
    low.set(NeedId::Hunger, 6.0);
    low.set(NeedId::Energy, 4.0);
    for (asleep, terminal) in [(false, false), (true, true)] {
        let penalty = crate::systems::autonomy::survival_penalty(
            pack,
            &low,
            &personality,
            &WELL,
            128,
            &[(NeedId::Hunger.index() as u8, 30.0)],
            25,
            7.5,
            asleep,
            30,
            true,
            terminal,
            4,
        );
        bits.push(penalty.to_bits());
    }
    let mut dirty = Needs::all_at(80.0);
    dirty.set(NeedId::Hygiene, 20.0);
    let fill = crate::need_interactions::fill::fill_ticks(
        pack,
        action,
        &dirty,
        Some(&personality),
        1.0,
        &DrainScale::Fixed(WELL),
        0,
    );
    bits.push(fill.expect("the shower fills"));
    for distance in [0.0, 1.0, 7.3, 30.0] {
        bits.push(travel_ticks(distance, 4));
    }
    let expected: Vec<u32> = vec![
        1114395745, 1114364222, 1114322030, 1113993223, 1114548024, 1114356947, 1114473339,
        3217762656, 3219507488, 1108273110, 3230124104, 3205830720, 3219910144, 1065561248, 64,
        3212452992, 3213719072, 1108482048, 3223793296, 3199701632, 3213966976, 1069028096, 64,
        1038449377, 1037630088, 25, 0, 4, 30, 120,
    ];
    assert_eq!(bits, expected, "forecast bits");
}

#[test]
fn well_sleep_lengths_and_draw_counts_are_unchanged() {
    let pack = bed_pack(437);
    let mut sim = test_content::sim_with(12, 4, pack);
    let bed = sim.spawn_object(Position { x: 6.0, y: 1.0 }, ObjectDefId(0));
    let person = sim.spawn_agent(Position { x: 6.0, y: 1.0 }, 100.0);
    sim.world_mut()
        .entity_mut(person)
        .insert((Needs::all_at(50.0), uneven()));
    let mut lengths = Vec::new();
    for _ in 0..20 {
        sim.world_mut()
            .entity_mut(person)
            .remove::<Eating>()
            .insert((
                Path {
                    steps: vec![],
                    cursor: 0,
                },
                Target {
                    object: bed,
                    interaction: 0,
                },
            ));
        let mut schedule = Schedule::default();
        schedule.add_systems(
            (
                crate::systems::interpersonal::prepare,
                crate::systems::movement::follow_path,
                crate::systems::interpersonal::apply,
            )
                .chain(),
        );
        schedule.run(sim.world_mut());
        let eating = sim.world().get::<Eating>(person).expect("lay down");
        assert_eq!(
            sim.world().get::<SmartObject>(bed).unwrap().0,
            eating.object
        );
        lengths.push(eating.remaining_ticks);
    }
    let rng = format!("{:?}", sim.world().resource::<SimRng>());
    assert_eq!(
        (lengths, rng.as_str()),
        (
            vec![
                364, 476, 390, 265, 428, 275, 299, 337, 301, 263, 318, 325, 356, 551, 267, 265,
                485, 309, 547, 266
            ],
            "SimRng { state: 2910515346140319840, inc: 40521457 }"
        ),
        "drawn lengths, and the generator's state after them"
    );
}

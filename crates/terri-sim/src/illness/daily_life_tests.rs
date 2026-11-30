//! Illness slice 2 Task 6: an ill housemate sleeps longer and is put off
//! exercise and swimming ([IL-effects] items 3 and 5).
use super::effects::effects;
use super::effects_tests::ill_flu;
use super::tests::DAY;
use super::*;
use crate::test_content::{self, interaction, object_offering};
use crate::Sim;
use bevy_ecs::prelude::{Entity, Schedule};
use terri_core::{
    CommandQueue, Eating, NeedId, Needs, Path, Position, SimClock, SimCommand, SimRng, Target,
};
use terri_data::pack::{IllnessKind, IllnessTable};
use terri_data::{ContentPack, ObjectDefId};

/// The fixture pack with these objects and one illness kind.
fn pack_of(objects: Vec<terri_data::CompiledObject>, kind: IllnessKind) -> &'static ContentPack {
    let mut pack = test_content::pack(objects).clone();
    pack.illness = IllnessTable {
        roll_minute: 1380,
        kinds: vec![kind],
        sick_day_score_share: 0.5,
    };
    Box::leak(Box::new(pack))
}

/// Gives `person` the kind's illness from tick 0 for ten days, so on day 5,
/// the middle of the course, severity is 1.
fn ill_at_peak(sim: &mut Sim, person: Entity, code: u16) {
    let id = *sim.world().get::<SimId>(person).unwrap();
    super::start(sim.world_mut(), id, code, 0, 10);
}

/// One lie-down on a 437-minute bed through `follow_path`, at day 5, by a
/// housemate with the shipped flu's effects at their worst or well. Returns
/// the use's length, the generator's state after it, and the sleep factor.
fn lie_down(ill: bool) -> (u32, String, f32) {
    let mut sleep = interaction("sleep", &[(NeedId::Energy, 60.0)], 437);
    sleep.tags = vec![terri_data::pack().sleep_tag.clone()];
    let flu = ill_flu();
    let pack = pack_of(vec![object_offering("bed", vec![sleep])], flu.clone());
    let mut sim = test_content::sim_with(12, 4, pack);
    let bed = sim.spawn_object(Position { x: 6.0, y: 1.0 }, ObjectDefId(0));
    let person = sim.spawn_agent(Position { x: 6.0, y: 1.0 }, 100.0);
    sim.world_mut().entity_mut(person).insert((
        Needs::all_at(50.0),
        Path {
            steps: vec![],
            cursor: 0,
        },
        Target {
            object: bed,
            interaction: 0,
        },
    ));
    if ill {
        ill_at_peak(&mut sim, person, flu.code);
    }
    sim.world_mut().resource_mut::<SimClock>().tick = 5 * DAY;
    let id = *sim.world().get::<SimId>(person).unwrap();
    let factor = effects(pack, sim.world().resource::<Illnesses>(), id, 5 * DAY).sleep;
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
    let rng = format!("{:?}", sim.world().resource::<SimRng>());
    (eating.remaining_ticks, rng, factor)
}

#[test]
fn an_ill_sleeper_sleeps_longer_and_draws_the_same() {
    let (well, well_rng, well_factor) = lie_down(false);
    let (ill, ill_rng, factor) = lie_down(true);
    assert_eq!(well_factor, 1.0);
    assert_eq!(factor, 1.0 + (ill_flu().sleep_length - 1.0));
    assert_eq!(ill, super::effects::sleep_ticks(well, factor));
    assert!(ill > well, "{ill} against {well}");
    assert_eq!(ill_rng, well_rng, "the draw is the same");
}

/// The flu's activity multipliers with no other effect, so an ill and a
/// well housemate have the same needs on every tick and only the appeal of
/// tagged actions differs.
fn appeal_only() -> IllnessKind {
    let mut flu = ill_flu();
    flu.need_decay = [1.0; terri_core::NEED_COUNT];
    flu.sleep_length = 1.0;
    flu.extra_walk_ticks = 0;
    flu
}

/// The pack of the leisure room: an exercise bike (0), a two-by-two pool
/// (1) and a television (2), each offering the same fun for the same time,
/// and `kind`. The pool is two tiles square so its ladder tile, west of its
/// second row, is beside it. Build it once per test: each call leaks a pack.
fn room_pack(kind: IllnessKind) -> &'static ContentPack {
    let offer = |id: &str, tag: Option<&str>| {
        let mut act = interaction(id, &[(NeedId::Fun, 40.0)], 30);
        act.tags = tag.map(|tag| vec![tag.to_string()]).unwrap_or_default();
        act
    };
    pack_of(
        vec![
            object_offering("bike", vec![offer("bike", Some("exercise"))]),
            test_content::object_sized(
                "pool",
                vec![offer("pool", Some("pool_swimming"))],
                terri_core::Footprint { width: 2, depth: 2 },
            ),
            object_offering("tv", vec![offer("tv", None)]),
        ],
        kind,
    )
}

/// The leisure room on `pack` with the objects named in `placed`, and one
/// housemate who wants fun, ill at the peak of the pack's kind or well.
/// `seed` reseeds the world's generator. Returns the objects placed, in the
/// order of `placed`.
fn leisure(
    pack: &'static ContentPack,
    ill: bool,
    seed: u64,
    placed: &[usize],
) -> (Sim, Entity, Vec<Entity>) {
    let code = pack.illness.kinds[0].code;
    let mut sim = test_content::sim_with(12, 6, pack);
    sim.world_mut().insert_resource(SimRng::from_seed(seed));
    let at = [(5.0, 1.0), (5.0, 3.0), (9.0, 5.0)];
    let objects = placed
        .iter()
        .map(|&def| {
            let (x, y) = at[def];
            sim.spawn_object(Position { x, y }, ObjectDefId(def as u32))
        })
        .collect();
    let person = sim.spawn_agent(Position { x: 2.0, y: 3.0 }, 100.0);
    let mut needs = Needs::all_at(100.0);
    needs.set(NeedId::Fun, 30.0);
    sim.world_mut().entity_mut(person).insert(needs);
    if ill {
        ill_at_peak(&mut sim, person, code);
    }
    sim.world_mut().resource_mut::<SimClock>().tick = 5 * DAY + 10 * 60;
    (sim, person, objects)
}

/// The utility `select_action` recorded for each object on the tick just
/// run, and the position in `objects` of the one it chose (or `None` for
/// anything else).
fn decision(sim: &Sim, person: Entity, objects: &[Entity]) -> (Vec<f32>, Option<usize>) {
    let decisions = &sim
        .world()
        .resource::<crate::systems::autonomy::DecisionTelemetry>()
        .0;
    let decision = decisions
        .iter()
        .find(|d| d.agent == person.index_u32())
        .expect("the housemate chose on the tick just run");
    let utility = objects
        .iter()
        .map(|object| {
            decision
                .choices
                .iter()
                .find(|choice| choice.0 == object.index_u32())
                .map(|choice| choice.2)
                .unwrap_or_else(|| panic!("every object is a candidate: {:?}", decision.choices))
        })
        .collect();
    let chosen = decision.choices[decision.chosen].0;
    let index = objects.iter().position(|o| o.index_u32() == chosen);
    (utility, index)
}

#[test]
fn the_activity_multiplier_scales_the_score_at_the_scoring_site() {
    let pack = room_pack(appeal_only());
    let (mut well, person, objects) = leisure(pack, false, 7, &[0, 1, 2]);
    well.tick();
    let (well_utility, _) = decision(&well, person, &objects);
    let (mut ill, person, objects) = leisure(pack, true, 7, &[0, 1, 2]);
    ill.tick();
    let (ill_utility, _) = decision(&ill, person, &objects);
    let kind = appeal_only();
    let peak = |tag: &str| {
        kind.activity_multipliers
            .iter()
            .find(|(t, _)| t == tag)
            .unwrap()
            .1
    };
    for (at, m) in [(0, peak("exercise")), (1, peak("pool_swimming")), (2, 1.0)] {
        let expected = well_utility[at] * m;
        assert!(
            (ill_utility[at] - expected).abs() <= 1e-6 * expected.abs().max(1.0),
            "object {at}: {} against {expected}",
            ill_utility[at]
        );
    }
    assert!(well_utility[0] > 0.0 && well_utility[1] > 0.0);
    assert_eq!(ill_utility[2].to_bits(), well_utility[2].to_bits());
}

/// Each activity is offered beside the television alone, so the share it
/// loses goes to the television and not to the other tagged activity, which
/// a room with both could hand it back to.
#[test]
fn an_ill_housemate_exercises_and_swims_less() {
    const RUNS: u64 = 2_000;
    let n = RUNS as f64;
    let pack = room_pack(appeal_only());
    for (activity, name) in [(0, "exercise"), (1, "swimming")] {
        let mut counts = [0u32; 2];
        for (world, ill) in [false, true].into_iter().enumerate() {
            for seed in 0..RUNS {
                let (mut sim, person, objects) = leisure(pack, ill, 1_000 + seed, &[activity, 2]);
                sim.tick();
                if decision(&sim, person, &objects).1 == Some(0) {
                    counts[world] += 1;
                }
            }
        }
        let well = f64::from(counts[0]) / n;
        let ill = f64::from(counts[1]) / n;
        let error = (well * (1.0 - well) / n + ill * (1.0 - ill) / n).sqrt();
        assert!(
            well - ill > 4.0 * error,
            "{name}: well {well}, ill {ill}, standard error {error}"
        );
    }
}

#[test]
fn an_order_to_exercise_still_runs_while_ill() {
    let (mut sim, person, objects) = leisure(room_pack(appeal_only()), true, 7, &[0, 1, 2]);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: person.index_u32(),
            object: objects[0].index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    let mut served = false;
    for _ in 0..60 {
        sim.tick();
        if sim
            .world()
            .get::<Eating>(person)
            .is_some_and(|eating| eating.object == ObjectDefId(0))
        {
            served = true;
            break;
        }
    }
    assert!(served, "the ordered bike ride started");
}

/// Task 5's wiring at the scoring site: an illness that only slows walking
/// lowers the utility `select_action` records for a television four tiles
/// away, because the travel term reads the ill housemate's pace. Passing the
/// well pace there would leave the two equal.
#[test]
fn select_action_scores_travel_at_the_ill_pace() {
    let mut slow = ill_flu();
    slow.need_decay = [1.0; terri_core::NEED_COUNT];
    slow.sleep_length = 1.0;
    slow.activity_multipliers.clear();
    assert!(slow.extra_walk_ticks > 0);
    let pack = room_pack(slow);
    let (mut well, person, objects) = leisure(pack, false, 7, &[2]);
    well.tick();
    let (well_utility, _) = decision(&well, person, &objects);
    let (mut ill, person, objects) = leisure(pack, true, 7, &[2]);
    ill.tick();
    let (ill_utility, _) = decision(&ill, person, &objects);
    assert!(
        ill_utility[0] < well_utility[0],
        "ill {} against well {}",
        ill_utility[0],
        well_utility[0]
    );
}

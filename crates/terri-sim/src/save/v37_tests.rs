//! Schema 37: illness rows, the common illness setting and its waiting
//! commands ([IL-save] and [IL-tests] in `docs/specs/2026-11-28-illness.md`).
use crate::illness::{Illness, Illnesses};
use crate::{Content, SaveError, Sim};
use bevy_ecs::prelude::*;
use terri_core::{Agent, CommandQueue, SaveSnapshotV37, SavedIllness, SimClock, SimCommand, SimId};

const DAY: u64 = 1440;
/// The shipped tuning's codes: a cold, then the flu.
const COLD: u16 = 1;
const FLU: u16 = 2;

/// Every living housemate with their id, in id order.
fn household(sim: &mut Sim) -> Vec<(SimId, Entity)> {
    let mut people: Vec<(SimId, Entity)> = sim
        .world_mut()
        .query_filtered::<(&SimId, Entity), With<Agent>>()
        .iter(sim.world())
        .map(|(id, entity)| (*id, entity))
        .collect();
    people.sort_unstable();
    people
}

fn fall_ill(sim: &mut Sim, who: SimId, kind: u16, start: u64, length_days: u16) {
    crate::illness::start(sim.world_mut(), who, kind, start, length_days);
}

fn illness(sim: &Sim, who: SimId) -> Option<Illness> {
    sim.world().resource::<Illnesses>().get(who).copied()
}

fn now(sim: &Sim) -> u64 {
    sim.world().resource::<SimClock>().tick
}

fn queue(sim: &Sim) -> Vec<SimCommand> {
    sim.world().resource::<CommandQueue>().as_slice().to_vec()
}

fn run(sim: &mut Sim, ticks: u64) {
    for _ in 0..ticks {
        sim.tick();
    }
}

/// [IL-save]: a save taken mid-course loads into a world that continues
/// exactly like the one that never stopped, through recovery and after it.
/// The course is two days so the comparison stays within the two-day
/// continuation the other save tests use.
#[test]
fn a_save_mid_illness_continues_identically_until_after_recovery() {
    let mut live = Sim::new_from_shipped_lot();
    let who = household(&mut live)[0].0;
    fall_ill(&mut live, who, COLD, 0, 2);
    run(&mut live, DAY + 60);
    let saved = live.try_save_snapshot_v37().expect("saves");
    assert_eq!(saved.illnesses.len(), 1, "the illness is in the save");
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_snapshot_v37(saved).expect("loads");
    assert_eq!(illness(&loaded, who), illness(&live, who));
    assert_eq!(loaded.world_hash(), live.world_hash());
    let recovery = 2 * DAY;
    while now(&live) < recovery + 2 * DAY {
        live.tick();
        loaded.tick();
        assert_eq!(
            loaded.world_hash(),
            live.world_hash(),
            "tick {}",
            now(&live)
        );
    }
    assert_eq!(illness(&live, who), None, "recovered");
    assert_eq!(illness(&loaded, who), None, "recovered after the load too");
}

/// Review focus 1: a save on the last minute of a course still holds the
/// illness, and the loaded world recovers on the same tick as the live one.
#[test]
fn a_save_on_the_last_illness_minute_recovers_on_the_same_tick() {
    let mut live = Sim::new_from_shipped_lot();
    let who = household(&mut live)[0].0;
    fall_ill(&mut live, who, COLD, 0, 1);
    run(&mut live, DAY - 1);
    assert!(
        illness(&live, who).is_some(),
        "still ill on the last minute"
    );
    let mut loaded = Sim::new_from_shipped_lot();
    loaded
        .load_snapshot_v37(live.try_save_snapshot_v37().expect("saves"))
        .expect("loads");
    assert!(illness(&loaded, who).is_some());
    live.tick();
    loaded.tick();
    assert_eq!(illness(&live, who), None);
    assert_eq!(illness(&loaded, who), None);
    assert_eq!(loaded.world_hash(), live.world_hash());
}

/// An object with more than one interaction, by entity index, for a real
/// order in the queue.
fn an_object(sim: &Sim) -> u32 {
    let pack = terri_data::pack();
    sim.save_snapshot_v6()
        .legacy
        .world
        .entities
        .iter()
        .find(|entity| {
            entity
                .smart_object
                .as_deref()
                .and_then(|id| pack.find(id))
                .is_some_and(|id| pack.object(id).interactions.len() > 1)
        })
        .expect("the shipped lot has furniture")
        .index
}

/// Review focus 2: waiting illness settings ride the side list beside
/// their whole-queue positions and come back in place, so the loaded world
/// applies them in the same order as the live one.
#[test]
fn a_queued_common_illness_setting_returns_to_its_place_after_a_load() {
    let mut live = Sim::new_from_shipped_lot();
    let agent = household(&mut live)[0].1.index_u32();
    let object = an_object(&live);
    for command in [
        SimCommand::UseObject {
            agent,
            object,
            interaction: 0,
        },
        SimCommand::SetCommonIllness { enabled: false },
        SimCommand::GoToWork { agent },
        SimCommand::SetCommonIllness { enabled: true },
    ] {
        live.world_mut()
            .resource_mut::<CommandQueue>()
            .push(command);
    }
    let staged = queue(&live);
    let saved = live.try_save_snapshot_v37().expect("saves");
    assert_eq!(saved.queued_common_illness, vec![(1, false), (3, true)]);
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_snapshot_v37(saved).expect("loads");
    assert_eq!(queue(&loaded), staged, "the queue keeps its order");
    assert_eq!(loaded.world_hash(), live.world_hash());
    for tick in 0..10 {
        live.tick();
        loaded.tick();
        assert_eq!(loaded.world_hash(), live.world_hash(), "tick {tick}");
    }
    assert!(loaded.common_illness_enabled());
}

/// A shipped world whose content allows at most `limit` waiting commands.
fn limited(limit: u32) -> Sim {
    let mut content = terri_data::pack().clone();
    content.tuning.max_queued_commands = limit;
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(content))));
    sim
}

fn saved_with(commands: &[SimCommand]) -> SaveSnapshotV37 {
    let mut source = Sim::new_from_shipped_lot();
    for command in commands {
        source
            .world_mut()
            .resource_mut::<CommandQueue>()
            .push(command.clone());
    }
    source.try_save_snapshot_v37().expect("saves")
}

/// [IL-save]: the whole stream, ordinary commands and illness settings
/// together, must fit the queue limit. A refused load leaves the live world
/// exactly as it was.
#[test]
fn the_complete_command_stream_is_bounded() {
    let setting = |enabled| SimCommand::SetCommonIllness { enabled };
    let at_limit = saved_with(&[setting(false), setting(true), setting(false), setting(true)]);
    let mut live = limited(4);
    live.load_snapshot_v37(at_limit)
        .expect("exactly the limit loads");
    assert_eq!(queue(&live).len(), 4);
    for over in [
        saved_with(&[
            setting(false),
            setting(true),
            setting(false),
            setting(true),
            setting(false),
        ]),
        saved_with(&[
            SimCommand::SetSpeed(2),
            setting(false),
            SimCommand::SetSpeed(1),
            setting(true),
            SimCommand::SetSpeed(2),
        ]),
    ] {
        let mut live = limited(4);
        let before = live.save_snapshot_v37();
        let hash = live.world_hash();
        assert_eq!(
            live.load_snapshot_v37(over),
            Err(SaveError::TooManyCommands)
        );
        assert_eq!(live.save_snapshot_v37(), before);
        assert_eq!(live.world_hash(), hash);
    }
}

fn row(sim: SimId, kind: u16, start_tick: u64, length_days: u16) -> SavedIllness {
    SavedIllness {
        sim,
        kind,
        start_tick,
        length_days,
    }
}

/// [IL-save]: each broken rule is refused with its own error, the live
/// world is untouched by every refusal, and the unbroken save still loads.
#[test]
fn malformed_illness_rows_are_refused_without_touching_the_live_world() {
    let mut source = Sim::new_from_shipped_lot();
    let people = household(&mut source);
    let (first, second) = (people[0].0, people[1].0);
    fall_ill(&mut source, first, FLU, 0, 7);
    fall_ill(&mut source, second, COLD, 0, 3);
    run(&mut source, DAY + 60);
    let tick = now(&source);
    let good = source.try_save_snapshot_v37().expect("saves");
    assert_eq!(
        good.illnesses,
        vec![row(first, FLU, 0, 7), row(second, COLD, 0, 3)]
    );
    type Edit = fn(&mut SaveSnapshotV37, u64);
    let cases: [(&str, Edit, SaveError); 9] = [
        (
            "unsorted",
            |save, _| save.illnesses.reverse(),
            SaveError::InvalidValue,
        ),
        (
            "repeated",
            |save, _| save.illnesses[1] = save.illnesses[0],
            SaveError::InvalidValue,
        ),
        (
            "not a living housemate",
            |save, _| save.illnesses[1].sim = SimId(99_999),
            SaveError::InvalidEntityReference,
        ),
        (
            "length 0",
            |save, _| save.illnesses[0].length_days = 0,
            SaveError::InvalidValue,
        ),
        (
            "length above 255",
            |save, _| save.illnesses[0].length_days = 256,
            SaveError::InvalidValue,
        ),
        (
            "starts after the saved tick",
            |save, tick| save.illnesses[0].start_tick = tick + 1,
            SaveError::InvalidValue,
        ),
        (
            "already over",
            |save, _| save.illnesses[0].length_days = 1,
            SaveError::InvalidValue,
        ),
        (
            "common while common illnesses are off",
            |save, _| save.common_illness_off = true,
            SaveError::InvalidValue,
        ),
        (
            "a waiting setting past the end of the queue",
            |save, _| save.queued_common_illness = vec![(5, true)],
            SaveError::InvalidValue,
        ),
    ];
    let mut live = Sim::new_from_shipped_lot();
    let before = live.save_snapshot_v37();
    let hash = live.world_hash();
    for (name, edit, error) in cases {
        let mut bad = good.clone();
        edit(&mut bad, tick);
        assert_eq!(live.load_snapshot_v37(bad), Err(error), "{name}");
        assert_eq!(live.save_snapshot_v37(), before, "{name}");
        assert_eq!(live.world_hash(), hash, "{name}");
    }
    live.load_snapshot_v37(good)
        .expect("the unbroken save loads");
    assert_eq!(illness(&live, first).map(|row| row.kind), Some(FLU));
}

/// Review focus 4: a row whose kind the current tuning no longer has is
/// dropped, and a row whose length is outside its kind's narrowed range
/// keeps its stored length and runs its course.
#[test]
fn a_row_for_a_removed_kind_is_dropped_and_a_narrowed_range_keeps_its_length() {
    let mut source = Sim::new_from_shipped_lot();
    let people = household(&mut source);
    let (first, second) = (people[0].0, people[1].0);
    fall_ill(&mut source, first, COLD, 0, 3);
    fall_ill(&mut source, second, FLU, 0, 14);
    let saved = source.try_save_snapshot_v37().expect("saves");
    let mut content = terri_data::pack().clone();
    content.illness.kinds.retain(|kind| kind.code != COLD);
    let flu = content
        .illness
        .kinds
        .iter_mut()
        .find(|kind| kind.code == FLU)
        .expect("the shipped tuning has the flu");
    flu.max_days = flu.min_days;
    assert!(flu.max_days < 14, "the range really narrowed");
    let mut live = Sim::new_from_shipped_lot();
    live.world_mut()
        .insert_resource(Content(Box::leak(Box::new(content))));
    live.load_snapshot_v37(saved).expect("loads");
    assert_eq!(illness(&live, first), None, "the removed kind is dropped");
    assert_eq!(illness(&live, second).map(|row| row.length_days), Some(14));
}

/// Testing protocol rule 3: the illness block moves the world hash with
/// the setting and with each field of a row, and putting the field back
/// puts the hash back.
#[test]
fn the_illness_hash_block_sees_each_field() {
    let mut sim = Sim::new_from_shipped_lot();
    let people = household(&mut sim);
    let (first, second) = (people[0].0, people[1].0);
    let base = Illness {
        kind: FLU,
        start: 0,
        length_days: 7,
    };
    let set = |sim: &mut Sim, off: bool, rows: Vec<(SimId, Illness)>| {
        Illnesses::install(sim.world_mut(), off, rows);
        sim.world_hash()
    };
    let hash = set(&mut sim, false, vec![(first, base)]);
    let changed = [
        set(&mut sim, true, vec![(first, base)]),
        set(&mut sim, false, vec![(second, base)]),
        set(
            &mut sim,
            false,
            vec![(first, Illness { kind: COLD, ..base })],
        ),
        set(&mut sim, false, vec![(first, Illness { start: 1, ..base })]),
        set(
            &mut sim,
            false,
            vec![(
                first,
                Illness {
                    length_days: 8,
                    ..base
                },
            )],
        ),
    ];
    for (field, moved) in ["setting", "sim", "kind", "start", "length"]
        .iter()
        .zip(changed)
    {
        assert_ne!(moved, hash, "{field}");
    }
    assert_eq!(set(&mut sim, false, vec![(first, base)]), hash, "restored");
}

/// [IL-save]: a world with common illnesses on and nobody ill hashes
/// exactly as it did before illness existed, so every older golden value
/// stays put; the setting alone moves the hash.
#[test]
fn a_world_without_illness_hashes_as_before() {
    let mut sim = Sim::new_from_shipped_lot();
    let hash = sim.world_hash();
    sim.world_mut().remove_resource::<Illnesses>();
    assert_eq!(sim.world_hash(), hash);
    Illnesses::install(sim.world_mut(), true, Vec::new());
    assert_ne!(sim.world_hash(), hash);
}

/// [IL-save]: a schema 36 or 35 save has no illness state, so it loads
/// with common illnesses on and nobody ill, even into a world that had both.
#[test]
fn an_older_load_clears_illness_and_turns_the_setting_on() {
    let source = Sim::new_from_shipped_lot();
    let v36 = source.try_save_snapshot_v36().expect("saves");
    let v35 = source.try_save_snapshot_v35().expect("saves");
    type Load = Box<dyn Fn(&mut Sim) -> Result<(), SaveError>>;
    let loads: [(&str, Load); 2] = [
        (
            "schema 36",
            Box::new(move |sim| sim.load_snapshot_v36(v36.clone())),
        ),
        (
            "schema 35",
            Box::new(move |sim| sim.load_snapshot_v35(v35.clone())),
        ),
    ];
    for (name, load) in loads {
        let mut live = Sim::new_from_shipped_lot();
        let who = household(&mut live)[0].0;
        fall_ill(&mut live, who, FLU, 0, 7);
        live.world_mut().resource_mut::<Illnesses>().common_off = true;
        load(&mut live).expect(name);
        assert!(live.common_illness_enabled(), "{name}");
        assert_eq!(illness(&live, who), None, "{name}");
    }
}

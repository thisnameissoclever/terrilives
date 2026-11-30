//! Sick days, the decision when a shift starts (illness slice 2, Task 7a:
//! [IL-work] items 1 and 2 in `docs/specs/2026-11-28-illness.md` and the
//! decided rules 1, 2, 3, 5, 6 and 9 of
//! `docs/superpowers/plans/2026-11-30-illness-slice-2.md`).
//!
//! Every test runs on the Go to work fixture: a worker whose shift starts at
//! `START` every day, with no decay and no random career events, and with
//! `test_content::sick_day_kind` as the only illness. A one-day course of
//! that kind is at the stay-home threshold, 0.5, exactly 180 minutes in.
//! The tests of a reader and of a floor book are in `reading/tests/floor.rs`,
//! beside the reading fixture.
use super::sick_days::{SickDayDiagnostics, SickDays};
use crate::activity_log::LogKind;
use crate::careers::go_to_work_tests::{
    at, commuting, fixture, issue, now, order, send, shift, status, HOLD, SHIFT, START,
};
use crate::careers::{ShiftTimes, WorkStatus};
use crate::illness::EndReason;
use crate::test_content::{self, SICK_DAY_KIND};
use crate::{Content, Sim};
use bevy_ecs::prelude::*;
use terri_core::{
    Agent, Career, Commuting, Eating, IntentQueue, NeedId, Needs, Personality, Position,
    Relationships, Reserved, Satisfaction, SimCommand, SimId, SimIdAllocator, SmartObject, Target,
};

/// The age in minutes at which a one-day course of the test kind is
/// exactly at its stay-home threshold.
const AT_THRESHOLD: u64 = 180;
const DAY: u64 = 1440;

/// The Go to work fixture with the test kind as the only illness.
fn sick_fixture() -> (Sim, Entity, Vec<Entity>) {
    fixture(test_content::with_sick_day_kind)
}

fn sim_id(sim: &Sim, person: Entity) -> SimId {
    *sim.world().get::<SimId>(person).unwrap()
}

/// Gives `person` a one-day course of the test kind that is `minutes` old
/// when the shift at `start` begins.
fn ill_at(sim: &mut Sim, person: Entity, start: u64, minutes: u64) {
    let id = sim_id(sim, person);
    crate::illness::start(sim.world_mut(), id, SICK_DAY_KIND, start - minutes, 1);
}

/// Runs the minute before the start, then the start minute itself.
fn to_the_start(sim: &mut Sim) {
    at(sim, START - 1);
    sim.tick();
    assert_eq!(now(sim), START);
}

fn kept_home(sim: &Sim, person: Entity) -> bool {
    let id = sim_id(sim, person);
    sim.world()
        .resource::<SickDays>()
        .kept_home_rows()
        .any(|(sim, _)| sim == id)
}

fn decisions(sim: &Sim) -> u64 {
    sim.world().resource::<SickDayDiagnostics>().decisions
}

/// Each sick-day Log record as its actor and tick, in Log order.
fn sick_day_records(sim: &Sim) -> Vec<(u32, u32)> {
    sim.activity_log()
        .records()
        .filter(|record| record.kind() == Some(LogKind::SickDay))
        .map(|record| (record.actor(), record.tick()))
        .collect()
}

fn away(sim: &Sim, person: Entity) -> bool {
    super::physically_away(sim.world(), person)
}

/// A second person with full needs at `position`, with no job.
fn housemate(sim: &mut Sim, position: Position) -> Entity {
    let id = sim.world_mut().resource_mut::<SimIdAllocator>().issue();
    sim.world_mut()
        .spawn((
            Agent,
            id,
            position,
            Needs::all_at(100.0),
            IntentQueue::default(),
            Personality::default(),
            Relationships::default(),
            Satisfaction::from_value(0.0),
        ))
        .id()
}

/// Keeps `person` busy at a fridge placed under them for `ticks` ticks, so a
/// fight against them waits without starting.
fn busy_at_the_fridge(sim: &mut Sim, person: Entity, ticks: u32) {
    let definition = sim.world().resource::<Content>().0.find("fridge").unwrap();
    let at = *sim.world().get::<Position>(person).unwrap();
    let placed = sim
        .world_mut()
        .spawn((at, SmartObject(definition), Reserved))
        .id();
    sim.world_mut().entity_mut(person).insert((
        Target {
            object: placed,
            interaction: 0,
        },
        Eating {
            object: definition,
            interaction: 0,
            remaining_ticks: ticks,
        },
    ));
}

/// A game-made fight from `initiator` against `recipient`, provoked by a
/// grievance as the chore-fight trigger does. Returns its order id.
fn game_fight(sim: &mut Sim, initiator: Entity, recipient: Entity) -> u64 {
    let affected = sim_id(sim, initiator);
    let responsible = sim_id(sim, recipient);
    crate::social_conflicts::remember(
        sim.world_mut(),
        affected,
        responsible,
        terri_core::save_v20::GrievanceKind::PrivacyStart,
        terri_core::save_v20::GrievanceSubject::None,
        0.25,
    );
    let mut pack = sim.world().resource::<Content>().0.clone();
    pack.tuning.fight_chance_per_tick = 1.;
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
    crate::fights::provoke(sim.world_mut());
    let fight = crate::fights::fight_index(sim.world().resource::<Content>().0).unwrap();
    let id = sim
        .world()
        .get::<IntentQueue>(initiator)
        .unwrap()
        .entries()
        .iter()
        .find(|entry| entry.intent.object == recipient && entry.intent.interaction == fight)
        .expect("the fight is queued")
        .id;
    assert!(sim
        .world()
        .resource::<crate::fights::Fights>()
        .owns_order(initiator, id));
    id
}

/// Whether `person` has nothing under way, as a fight needs of its
/// initiator (`fights::idle`).
fn idle(sim: &Sim, person: Entity) -> bool {
    let entity = sim.world().entity(person);
    !entity.contains::<Target>()
        && !entity.contains::<terri_core::Path>()
        && !entity.contains::<terri_core::Socialising>()
        && !entity.contains::<terri_core::ChainState>()
        && !entity.contains::<Eating>()
        && !entity.contains::<Reserved>()
        && !entity.contains::<crate::reading::ReadingJourney>()
        && entity
            .get::<IntentQueue>()
            .is_none_or(IntentQueue::is_empty)
}

/// Whether the game still owns `person`'s fight order `id`, still queued.
fn fight_waits(sim: &Sim, person: Entity, id: u64) -> bool {
    sim.world()
        .resource::<crate::fights::Fights>()
        .owns_order(person, id)
        && sim
            .world()
            .get::<IntentQueue>(person)
            .is_some_and(|queue| queue.entries().iter().any(|entry| entry.id == id))
}

/// [IL-work] items 1 and 2: at the threshold in the start minute, the worker
/// stays home, keeps the game-made fight waiting for a busy partner, and the
/// Log has one sick-day record naming the kind.
#[test]
fn a_worker_at_the_threshold_stays_home_and_keeps_a_waiting_fight() {
    let (mut sim, bill, _) = sick_fixture();
    let tim = housemate(&mut sim, Position { x: 6.0, y: 4.0 });
    ill_at(&mut sim, bill, START, AT_THRESHOLD);
    at(&mut sim, START - 3);
    busy_at_the_fridge(&mut sim, tim, 300);
    let id = game_fight(&mut sim, bill, tim);
    sim.tick();
    assert!(fight_waits(&sim, bill, id), "the case under test: it waits");
    while now(&sim) < START {
        sim.tick();
    }
    assert!(kept_home(&sim, bill), "kept home");
    assert!(!away(&sim, bill), "at home");
    assert!(fight_waits(&sim, bill, id), "the fight still waits");
    assert_eq!(decisions(&sim), 1);
    let bill_id = sim_id(&sim, bill);
    assert_eq!(sick_day_records(&sim), vec![(bill_id.0, START as u32)]);
    let pack = sim.world().resource::<Content>().0;
    let record = sim
        .activity_log()
        .records()
        .find(|record| record.kind() == Some(LogKind::SickDay))
        .unwrap();
    assert_eq!(
        record.label(),
        crate::activity_log::labels(pack).index(&test_content::sick_day_kind().label)
    );
    assert_eq!(record.value(0), i32::from(SICK_DAY_KIND));
    for _ in 0..60 {
        sim.tick();
        assert!(!away(&sim, bill), "stays home at {}", now(&sim));
    }
}

/// Decided rule 2: the skip runs on every minute of the shift, so a fight
/// the game starts two hours into a sick day is not withdrawn. The
/// fixture's objects go, so the worker has idle minutes to start it in.
#[test]
fn a_fight_started_mid_sick_day_is_not_withdrawn() {
    let (mut sim, bill, objects) = sick_fixture();
    for object in objects {
        sim.world_mut().despawn(object);
    }
    let tim = housemate(&mut sim, Position { x: 6.0, y: 4.0 });
    ill_at(&mut sim, bill, START, AT_THRESHOLD);
    to_the_start(&mut sim);
    assert!(kept_home(&sim, bill));
    while now(&sim) < START + 120 || !idle(&sim, bill) {
        assert!(now(&sim) < START + 300, "the worker is never idle");
        sim.tick();
    }
    busy_at_the_fridge(&mut sim, tim, 300);
    let id = game_fight(&mut sim, bill, tim);
    for _ in 0..60 {
        sim.tick();
        assert!(
            fight_waits(&sim, bill, id),
            "withdrawn at {} by the shift",
            now(&sim)
        );
        assert!(!away(&sim, bill));
    }
}

/// [IL-work] item 1: the decision is made once, in the start minute. A
/// kept-home worker counts one decision over the whole shift, and an illness
/// that reaches the threshold one minute after the start sends nobody home,
/// even for a worker who is still at home then.
#[test]
fn the_decision_is_made_once_at_the_start() {
    let (mut sim, worker, _) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD);
    to_the_start(&mut sim);
    while now(&sim) < START + u64::from(SHIFT) {
        assert_eq!(decisions(&sim), 1, "at {}", now(&sim));
        assert_eq!(sick_day_records(&sim).len(), 1);
        assert!(!away(&sim, worker));
        sim.tick();
    }

    let (mut sim, worker, _) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD - 1);
    at(&mut sim, START - 1);
    sim.world_mut()
        .get_mut::<Needs>(worker)
        .unwrap()
        .set(NeedId::Hunger, 5.0);
    sim.tick();
    assert!(!away(&sim, worker), "the case under test: held home");
    for _ in 0..5 {
        sim.tick();
        assert!(!kept_home(&sim, worker), "decided at {}", now(&sim));
        assert_eq!(decisions(&sim), 0);
    }
}

/// Just below the threshold in the start minute, the worker leaves.
#[test]
fn a_worker_below_the_threshold_goes() {
    let (mut sim, worker, _) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD - 1);
    to_the_start(&mut sim);
    assert_eq!(commuting(&sim, worker), Some(Commuting::Outbound));
    assert!(!kept_home(&sim, worker));
    assert_eq!(decisions(&sim), 0);
    assert!(sick_day_records(&sim).is_empty());
}

/// Decided rule 1 ([P-R9]): a worker sent before the start and recalled,
/// still walking home in the start minute, has no order to work standing,
/// so they are kept home and stay home once back. The fixture's door is
/// two tiles away, so the recall comes in the minute before the start.
/// Without the mark, a worker home again leaves for a registered shift
/// on their own.
#[test]
fn a_worker_walking_home_at_the_start_is_kept_home() {
    let (mut sim, worker, objects) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD);
    at(&mut sim, START - 30);
    assert_eq!(send(&mut sim, worker), None);
    while now(&sim) < START - 1 {
        sim.tick();
    }
    assert!(away(&sim, worker), "the case under test: on the way");
    order(&mut sim, worker, objects[HOLD]);
    issue(
        &mut sim,
        SimCommand::CancelIntents {
            agent: worker.index_u32(),
        },
    );
    assert_eq!(
        commuting(&sim, worker),
        Some(Commuting::Inbound),
        "the case under test: walking home in the start minute"
    );
    sim.tick();
    assert!(kept_home(&sim, worker), "kept home");
    assert_eq!(decisions(&sim), 1);
    for _ in 0..120 {
        sim.tick();
    }
    assert_eq!(commuting(&sim, worker), None, "home");
    assert!(!away(&sim, worker), "and stays home");
}

/// Decided rule 3: a worker sent by Go to work before the start is on the
/// way at the start, and the player's order stands.
#[test]
fn a_worker_already_on_the_way_is_not_kept_home() {
    let (mut sim, worker, _) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD);
    at(&mut sim, START - 20);
    assert_eq!(send(&mut sim, worker), None);
    while now(&sim) < START {
        sim.tick();
    }
    assert!(away(&sim, worker), "still away");
    assert!(!kept_home(&sim, worker));
    assert_eq!(decisions(&sim), 0);
    assert!(!matches!(status(&sim, worker), WorkStatus::SickDay(_)));
}

/// Decided rule 5 (Review focus 1): recovery, the common setting switched
/// off and an admin end in the middle of the shift each leave the worker
/// home for the rest of it.
#[test]
fn an_illness_ending_mid_shift_keeps_the_worker_home() {
    let start = DAY + START;
    for ending in [
        EndReason::Recovered,
        EndReason::SettingOff,
        EndReason::Admin,
    ] {
        let (mut sim, worker, _) = sick_fixture();
        let id = sim_id(&sim, worker);
        // A course that is at its worst at the start and, for recovery,
        // ends 100 minutes into the shift.
        let days = if ending == EndReason::Recovered { 1 } else { 2 };
        crate::illness::start(sim.world_mut(), id, SICK_DAY_KIND, start + 100 - DAY, days);
        at(&mut sim, start - 1);
        sim.tick();
        assert!(kept_home(&sim, worker), "{ending:?}: kept home");
        while now(&sim) < start + 100 {
            sim.tick();
        }
        match ending {
            EndReason::Recovered => {}
            EndReason::SettingOff => crate::illness::set_common(sim.world_mut(), false),
            EndReason::Admin => crate::illness::end(sim.world_mut(), id, EndReason::Admin),
        }
        sim.tick();
        assert!(
            sim.illness_of(worker.index_u32()).is_none(),
            "{ending:?}: ended"
        );
        while now(&sim) < start + u64::from(SHIFT) - 1 {
            assert!(!away(&sim, worker), "{ending:?}: left at {}", now(&sim));
            assert!(kept_home(&sim, worker), "{ending:?}: the mark stays");
            sim.tick();
        }
    }
}

/// Decided rule 6 (Review focus 4): an order for a worker home sick raises
/// no work conflict, and the lateness ramp `select_action` reads is off
/// even with Hunger critical. Without the mark both apply.
#[test]
fn orders_for_a_worker_home_sick_raise_no_work_conflict_and_no_lateness() {
    let (mut sim, worker, _) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD);
    to_the_start(&mut sim);
    for _ in 0..10 {
        sim.tick();
    }
    sim.world_mut()
        .get_mut::<Needs>(worker)
        .unwrap()
        .set(NeedId::Hunger, 0.0);
    let read = |sim: &mut Sim| {
        let conflicts = super::work_conflicts(sim.world(), &[worker.index_u32()])
            .conflicts
            .len();
        let tick = now(sim);
        let needs = sim.world().get::<Needs>(worker).unwrap().clone();
        let mut state =
            bevy_ecs::system::SystemState::<crate::shifts::ShiftRhythm>::new(sim.world_mut());
        let late = state
            .get(sim.world())
            .lateness(worker, &needs, tick)
            .is_some();
        (conflicts, late)
    };
    assert_eq!(read(&mut sim), (0, false), "home sick");
    let id = sim_id(&sim, worker);
    sim.world_mut().resource_mut::<SickDays>().clear_home(id);
    assert_eq!(read(&mut sim), (1, true), "the same worker unmarked");
}

/// Decided rule 6: the Go to work box reads a sick day, and the command
/// is accepted as for a late worker.
#[test]
fn go_to_work_status_reports_a_sick_day_and_accepts_the_command() {
    let (mut sim, worker, _) = sick_fixture();
    ill_at(&mut sim, worker, START, AT_THRESHOLD);
    to_the_start(&mut sim);
    for _ in 0..30 {
        sim.tick();
    }
    let times = ShiftTimes {
        start_tick: START,
        end_tick: START + u64::from(SHIFT),
    };
    assert_eq!(status(&sim, worker), WorkStatus::SickDay(times));
    assert!(status(&sim, worker).can_go());
    assert_eq!(send(&mut sim, worker), None);
    assert_eq!(commuting(&sim, worker), Some(Commuting::Outbound));
    assert_eq!(status(&sim, worker), WorkStatus::Outbound);
    assert!(shift(&sim, worker).is_some_and(|s| !s.settled));
}

/// Decided rule 9: the Log is presentation. With it off, a world makes the
/// same decision, marks and hash on every minute through a sick day.
#[test]
fn the_log_changes_no_decision() {
    let (mut on, on_worker, _) = sick_fixture();
    let (mut off, off_worker, _) = sick_fixture();
    off.set_activity_log_enabled(false);
    for (sim, worker) in [(&mut on, on_worker), (&mut off, off_worker)] {
        ill_at(sim, worker, START, AT_THRESHOLD);
        at(sim, START - 1);
    }
    while now(&on) < START + u64::from(SHIFT) + 5 {
        on.tick();
        off.tick();
        assert_eq!(on.world_hash(), off.world_hash(), "at {}", now(&on));
        assert_eq!(
            on.world().resource::<SickDays>(),
            off.world().resource::<SickDays>()
        );
    }
    assert_eq!(decisions(&on), 1);
    assert_eq!(decisions(&off), 1);
    assert_eq!(sick_day_records(&on).len(), 1);
    assert!(sick_day_records(&off).is_empty());
}

/// [L5]: two workers kept home in one minute are decided and logged in
/// `SimId` order, even after an insert and remove of `Eating` moves the
/// lower one to the end of its archetype.
#[test]
fn sick_day_records_and_marks_follow_sim_id_order_after_archetype_churn() {
    let (mut sim, first, _) = sick_fixture();
    let second = housemate(&mut sim, Position { x: 4.0, y: 4.0 });
    sim.world_mut().entity_mut(second).insert(Career(0));
    let (lower, higher) = if sim_id(&sim, first) < sim_id(&sim, second) {
        (first, second)
    } else {
        (second, first)
    };
    for person in [first, second] {
        ill_at(&mut sim, person, START, AT_THRESHOLD);
    }
    sim.world_mut().entity_mut(lower).insert(Eating {
        object: terri_core::ObjectDefId(0),
        interaction: 0,
        remaining_ticks: 1,
    });
    sim.world_mut().entity_mut(lower).remove::<Eating>();
    to_the_start(&mut sim);
    let (low, high) = (sim_id(&sim, lower), sim_id(&sim, higher));
    assert_eq!(
        sick_day_records(&sim),
        vec![(low.0, START as u32), (high.0, START as u32)]
    );
    let marks: Vec<SimId> = sim
        .world()
        .resource::<SickDays>()
        .kept_home_rows()
        .map(|(sim, _)| sim)
        .collect();
    assert_eq!(marks, vec![low, high]);
    assert_eq!(decisions(&sim), 2);
}

//! Schema 38: sick days (illness slice 2, Task 8; the save changes of
//! `docs/superpowers/plans/2026-11-30-illness-slice-2.md`).
//!
//! The worlds are the Go to work fixture with `test_content::sick_day_kind`
//! as the only illness. A three-day course that began at tick 0 is above
//! the stay-home threshold at the starts of day 0 and day 1, so by day 1 the
//! worker has one settled sick day and is kept home for the open shift.
use crate::attendance::SickDays;
use crate::careers::go_to_work_tests::{at, fixture, now, START};
use crate::current_test_snapshot::CurrentV17View;
use crate::test_content::{self, SICK_DAY_KIND};
use crate::{Content, Sim};
use bevy_ecs::prelude::*;
use terri_core::{FnvHasher, SaveSnapshotV38, SavedKeptHome, SavedSickDay, SimId};

const DAY: u64 = 1440;

fn run_to(sim: &mut Sim, tick: u64) {
    while now(sim) < tick {
        sim.tick();
    }
}

/// The fixture at day 1's start plus 30 minutes: one settled sick day from
/// day 0 and kept home for day 1's shift. The fixture is passed through one
/// save and load first, because the fixture builder leaves state a load
/// derives again (a sleeping-place assignment), so the unloaded fixture
/// and a load of it part ways on the next minute even with no illness.
fn sick_world() -> (Sim, Entity, SimId) {
    let (built, worker, _) = fixture(test_content::with_sick_day_kind);
    let id = *built.world().get::<SimId>(worker).unwrap();
    let mut sim = empty_like(&built);
    sim.load_snapshot_v38(built.save_snapshot_v38())
        .expect("the fixture loads");
    let worker = {
        let world = sim.world_mut();
        world
            .query::<(Entity, &SimId)>()
            .iter(world)
            .find(|(_, sim)| **sim == id)
            .map(|(entity, _)| entity)
            .expect("the worker loads")
    };
    crate::illness::start(sim.world_mut(), id, SICK_DAY_KIND, 0, 3);
    at(&mut sim, START - 1);
    run_to(&mut sim, DAY + START + 30);
    let days = sim.world().resource::<SickDays>();
    assert!(
        days.settled(id, START).is_some(),
        "day 0 settled as a sick day"
    );
    assert!(days.kept_home(id, DAY + START), "kept home on day 1");
    (sim, worker, id)
}

/// A fresh world on the same content, to load a snapshot into.
fn empty_like(sim: &Sim) -> Sim {
    Sim::new_with_lot_and_content(20, 20, Content(sim.world().resource::<Content>().0))
}

fn sick_days(sim: &Sim) -> SickDays {
    sim.world().resource::<SickDays>().clone()
}

/// Review focus 1 and [IL-tests]: saved mid-shift after the illness ended,
/// a load continues identically, minute by minute, through the settlement
/// and a day past it, with the same marks.
#[test]
fn a_save_on_a_sick_day_continues_identically_through_settlement() {
    let (mut sim, worker, id) = sick_world();
    let start = DAY + START;
    crate::illness::end(sim.world_mut(), id, crate::illness::EndReason::Admin);
    run_to(&mut sim, start + 60);
    assert!(
        sim.illness_of(worker.index_u32()).is_none(),
        "the illness ended"
    );
    let snapshot = sim.save_snapshot_v38();
    assert_eq!(
        snapshot.kept_home,
        vec![SavedKeptHome {
            sim: id,
            start_tick: start,
            kind: SICK_DAY_KIND,
        }]
    );
    assert_eq!(snapshot.sick_days.len(), 1);
    let mut loaded = empty_like(&sim);
    loaded.load_snapshot_v38(snapshot.clone()).expect("loads");
    assert_eq!(loaded.world_hash(), sim.world_hash());
    assert_eq!(sick_days(&loaded), sick_days(&sim));
    assert_eq!(loaded.save_snapshot_v38(), snapshot);
    while now(&sim) < start + 480 + DAY {
        sim.tick();
        loaded.tick();
        assert_eq!(loaded.world_hash(), sim.world_hash(), "at {}", now(&sim));
    }
    assert_eq!(sick_days(&loaded), sick_days(&sim));
    assert!(
        sick_days(&sim).settled(id, start).is_some(),
        "day 1 settled"
    );
}

/// One change to the sick-day lists, named for its failure message.
type Edit = Box<dyn Fn(&mut SickDays)>;

/// Save change 6: each field of each list reaches the world hash, and
/// putting the value back puts the hash back.
#[test]
fn the_sick_day_hash_block_sees_each_field() {
    let (mut sim, _, id) = sick_world();
    let start = DAY + START;
    let base = sim.world_hash();
    let settled = sick_days(&sim).settled(id, START).unwrap();
    let edits: Vec<(&str, Edit)> = vec![
        (
            "kept-home sim",
            Box::new(move |days| {
                days.clear_home(id);
                days.mark_home(SimId(id.0 + 50), start, SICK_DAY_KIND);
            }),
        ),
        (
            "kept-home start",
            Box::new(move |days| days.mark_home(id, start + 1, SICK_DAY_KIND)),
        ),
        (
            "kept-home kind",
            Box::new(move |days| days.mark_home(id, start, SICK_DAY_KIND + 1)),
        ),
        (
            "sick-day sim",
            Box::new(move |days| {
                days.forget(id);
                days.mark_home(id, start, SICK_DAY_KIND);
                days.record_settled(SimId(id.0 + 50), START, settled, SICK_DAY_KIND);
            }),
        ),
        (
            "sick-day start",
            Box::new(move |days| {
                days.forget(id);
                days.mark_home(id, start, SICK_DAY_KIND);
                days.record_settled(id, START + 1, settled, SICK_DAY_KIND);
            }),
        ),
        (
            "sick-day score",
            Box::new(move |days| days.record_settled(id, START, settled + 1.0, SICK_DAY_KIND)),
        ),
        (
            "sick-day kind",
            Box::new(move |days| days.record_settled(id, START, settled, SICK_DAY_KIND + 1)),
        ),
    ];
    for (field, edit) in edits {
        let before = sick_days(&sim);
        edit(&mut sim.world_mut().resource_mut::<SickDays>());
        assert_ne!(sim.world_hash(), base, "{field} moves the hash");
        sim.world_mut().insert_resource(before);
        assert_eq!(sim.world_hash(), base, "{field} restored");
    }
}

/// Save change 6: with both lists empty the block writes nothing, so every
/// world without a sick day hashes as before. The pinned goldens in
/// `determinism_tests` and the browser bridge pin the same from outside.
#[test]
fn a_world_without_sick_days_hashes_as_before() {
    let (sim, _, _) = fixture(test_content::with_sick_day_kind);
    let mut written = FnvHasher::default();
    crate::attendance::sick_days::hash(sim.world(), &mut written);
    assert_eq!(written.finish(), FnvHasher::default().finish());
}

/// Save change 3: one malformed case per rule. Each is refused, and the
/// live world's save and hash are unchanged.
#[test]
fn malformed_sick_day_rows_are_refused_without_touching_the_live_world() {
    let (sim, _, id) = sick_world();
    let start = DAY + START;
    let valid = sim.save_snapshot_v38();
    let settled = valid.sick_days[0];
    let kept = valid.kept_home[0];
    let ghost = SimId(id.0 + 50);
    let with_view = |edit: &dyn Fn(&mut CurrentV17View)| {
        let mut view = CurrentV17View(sim.save_snapshot_v42());
        edit(&mut view);
        view.0.previous.previous.previous.previous
    };
    let base = sim
        .world()
        .resource::<crate::attendance::Attendance>()
        .outcomes
        .iter()
        .find(|outcome| outcome.sim == id.0 && outcome.start_tick == START)
        .expect("the settled outcome")
        .base_score;
    let cases: Vec<(&str, SaveSnapshotV38)> = vec![
        ("kept-home rows repeat a person", {
            let mut s = valid.clone();
            s.kept_home.push(kept);
            s
        }),
        ("kept-home rows out of order", {
            let mut s = valid.clone();
            s.kept_home.insert(
                0,
                SavedKeptHome {
                    sim: ghost,
                    start_tick: start,
                    kind: SICK_DAY_KIND,
                },
            );
            s
        }),
        ("sick-day rows repeat a key", {
            let mut s = valid.clone();
            s.sick_days.push(settled);
            s
        }),
        ("sick-day rows out of order", {
            let mut s = valid.clone();
            s.sick_days.insert(
                0,
                SavedSickDay {
                    sim: ghost,
                    ..settled
                },
            );
            s
        }),
        ("too many kept-home rows", {
            let mut s = valid.clone();
            s.kept_home = (0..=super::MAX_LIST_ENTRIES as u32)
                .map(|n| SavedKeptHome {
                    sim: SimId(n),
                    start_tick: start,
                    kind: SICK_DAY_KIND,
                })
                .collect();
            s
        }),
        ("too many sick-day rows", {
            let mut s = valid.clone();
            s.sick_days = (0..=super::MAX_LIST_ENTRIES as u64)
                .map(|n| SavedSickDay {
                    start_tick: n,
                    ..settled
                })
                .collect();
            s
        }),
        ("a kept-home row names nobody living", {
            let mut s = valid.clone();
            s.kept_home = vec![SavedKeptHome {
                sim: ghost,
                start_tick: start,
                kind: SICK_DAY_KIND,
            }];
            s
        }),
        ("a sick-day row names nobody living", {
            let mut s = valid.clone();
            s.sick_days = vec![SavedSickDay {
                sim: ghost,
                ..settled
            }];
            s
        }),
        ("a kept-home row has another start", {
            let mut s = valid.clone();
            s.kept_home[0].start_tick = start + 1;
            s
        }),
        (
            "a kept-home row for a settled shift",
            with_view(&|view| {
                for shift in &mut view.attendance.shifts {
                    if shift.sim == id.0 {
                        shift.settled = true;
                    }
                }
            }),
        ),
        (
            "a kept-home row for another career",
            with_view(&|view| {
                for shift in &mut view.attendance.shifts {
                    if shift.sim == id.0 {
                        shift.career += 1;
                    }
                }
            }),
        ),
        (
            "a kept-home row for a shift not yet started",
            with_view(&|view| {
                for shift in &mut view.attendance.shifts {
                    if shift.sim == id.0 {
                        shift.start_tick += 1_000;
                        shift.accounted_tick += 1_000;
                        shift.end_tick += 1_000;
                    }
                }
            }),
        ),
        (
            "a kept-home row for a shift with a worked minute",
            with_view(&|view| {
                for shift in &mut view.attendance.shifts {
                    if shift.sim == id.0 {
                        shift.worked_ticks = 1;
                    }
                }
            }),
        ),
        ("a sick-day row with no outcome", {
            let mut s = valid.clone();
            s.sick_days[0].start_tick += 1;
            s
        }),
        (
            "a sick-day row for an outcome with a worked minute",
            with_view(&|view| {
                for outcome in &mut view.attendance.outcomes {
                    if outcome.sim == id.0 && outcome.start_tick == START {
                        outcome.worked_minutes = 1.0;
                    }
                }
            }),
        ),
        (
            "a sick-day row for an outcome with pay",
            with_view(&|view| {
                for outcome in &mut view.attendance.outcomes {
                    if outcome.sim == id.0 && outcome.start_tick == START {
                        outcome.pay_cents = 1;
                    }
                }
            }),
        ),
        ("a sick-day score that is not finite", {
            let mut s = valid.clone();
            s.sick_days[0].score = f32::NAN;
            s
        }),
        ("a sick-day score below 0", {
            let mut s = valid.clone();
            s.sick_days[0].score = -0.5;
            s
        }),
        ("a sick-day score above the base", {
            let mut s = valid.clone();
            s.sick_days[0].score = base + 0.5;
            s
        }),
    ];
    let live = sim.save_snapshot_v38();
    let hash = sim.world_hash();
    for (rule, snapshot) in cases {
        let mut target = empty_like(&sim);
        target
            .load_snapshot_v38(valid.clone())
            .expect("the valid snapshot loads");
        let before = (target.save_snapshot_v38(), target.world_hash());
        assert!(
            target.load_snapshot_v38(snapshot).is_err(),
            "{rule}: refused"
        );
        assert_eq!(
            (target.save_snapshot_v38(), target.world_hash()),
            before,
            "{rule}: the live world is unchanged"
        );
    }
    assert_eq!((sim.save_snapshot_v38(), sim.world_hash()), (live, hash));
}

/// Save change 3: no tuning value is checked, so a settled sick day loads
/// into content with another share and keeps its score.
#[test]
fn a_changed_share_still_loads_a_settled_mark() {
    let (sim, _, id) = sick_world();
    let snapshot = sim.save_snapshot_v38();
    let mut pack = sim.world().resource::<Content>().0.clone();
    pack.illness.sick_day_score_share = 0.25;
    let mut loaded = Sim::new_with_lot_and_content(20, 20, Content(Box::leak(Box::new(pack))));
    loaded.load_snapshot_v38(snapshot).expect("loads");
    assert_eq!(
        sick_days(&loaded).settled(id, START),
        sick_days(&sim).settled(id, START)
    );
}

/// Save change 5: the V37 and V17 projections of a world with a sick day
/// drop the lists and pass the frozen validators.
#[test]
fn older_projections_of_a_sick_day_pass_the_frozen_validators() {
    let (sim, _, _) = sick_world();
    let mut v37 = empty_like(&sim);
    v37.load_snapshot_v37(sim.save_snapshot_v37())
        .expect("the V37 projection loads");
    assert_eq!(v37.save_snapshot_v38().kept_home, Vec::new());
    assert_eq!(v37.save_snapshot_v38().sick_days, Vec::new());
    let mut v17 = empty_like(&sim);
    v17.load_snapshot_v17(sim.save_snapshot_v17())
        .expect("the V17 projection loads");
}

/// Task 7b's closing paths, the admin edits: the job, leave and shift edits
/// during a sick day leave no kept-home mark, and the world passes the
/// schema 38 checks afterwards.
#[test]
fn admin_job_leave_and_shift_edits_clear_the_kept_home_mark() {
    use terri_core::admin::{AdminChange, AdminEdit};
    let pack_with_late_shift = |pack: &mut terri_data::ContentPack| {
        test_content::with_sick_day_kind(pack);
        let job = &mut pack.careers[0];
        job.standard_weight = 1;
        job.shifts = vec![terri_data::CompiledShift {
            id: "late".into(),
            kind: terri_data::SHIFT_LATE,
            shift_start: crate::careers::go_to_work_tests::LATE_START,
            shift_ticks: crate::careers::go_to_work_tests::SHIFT,
            working_days: 0b111_1111,
            weight: 1,
        }];
    };
    for (name, edit) in [
        (
            "job",
            AdminEdit::SetJob {
                sim: 0,
                job: Some(0),
                shift: 0,
            },
        ),
        (
            "leave",
            AdminEdit::SetJob {
                sim: 0,
                job: None,
                shift: 0,
            },
        ),
        ("shift", AdminEdit::SetShift { sim: 0, shift: 1 }),
    ] {
        let (mut sim, worker, _) = fixture(pack_with_late_shift);
        let id = *sim.world().get::<SimId>(worker).unwrap();
        let job = sim.world().resource::<Content>().0.careers[0].clone();
        sim.world_mut()
            .resource_mut::<crate::careers::Careers>()
            .records
            .insert(id, crate::careers::Record::new(&job));
        crate::illness::start(sim.world_mut(), id, SICK_DAY_KIND, 0, 3);
        at(&mut sim, START - 1);
        run_to(&mut sim, START + 30);
        sim.begin_admin().expect("opens");
        assert!(
            sick_days(&sim).kept_home(id, START),
            "{name}: the mark survives opening the panel"
        );
        let edit = match edit {
            AdminEdit::SetJob { job, shift, .. } => AdminEdit::SetJob {
                sim: id.0,
                job,
                shift,
            },
            AdminEdit::SetShift { shift, .. } => AdminEdit::SetShift { sim: id.0, shift },
            other => other,
        };
        sim.admin_apply(AdminChange { edits: vec![edit] })
            .unwrap_or_else(|refusal| panic!("{name}: {refusal:?}"));
        assert!(
            sick_days(&sim).kept_home_rows().next().is_none(),
            "{name}: a mark remains"
        );
        super::v38::validate_live(sim.world()).expect("the world passes");
        sim.end_admin();
    }
}

/// Review finding R4, as decided: a sick-day row, kept home or settled,
/// whose illness kind the content does not have loads with its code. The
/// kind only names the illness on screen, so the load does not fail for it,
/// the kept-home shift still settles as a sick day with that code, the read
/// finds no label for it, and a save taken after the load writes it back.
#[test]
fn a_sick_day_row_with_an_unknown_illness_kind_loads_with_its_code() {
    use crate::attendance::SickDayView;
    let (sim, _, id) = sick_world();
    let start = DAY + START;
    let unknown = SICK_DAY_KIND + 1;
    assert_eq!(sim.illness_kind_label(unknown), None);
    let mut snapshot = sim.save_snapshot_v38();
    snapshot.kept_home[0].kind = unknown;
    snapshot.sick_days[0].kind = unknown;
    let mut loaded = empty_like(&sim);
    loaded
        .load_snapshot_v38(snapshot.clone())
        .expect("the snapshot loads");
    assert_eq!(loaded.save_snapshot_v38(), snapshot, "both codes are kept");
    super::v38::validate_live(loaded.world()).expect("the world passes");
    let worker = {
        let world = loaded.world_mut();
        world
            .query::<(Entity, &SimId)>()
            .iter(world)
            .find(|(_, sim)| **sim == id)
            .map(|(entity, _)| entity.index_u32())
            .expect("the worker loads")
    };
    assert_eq!(
        loaded.sick_day_of(worker),
        Some(SickDayView::Home {
            start_tick: start,
            end_tick: start + 480,
            kind: unknown,
        }),
        "kept home"
    );
    run_to(&mut loaded, start + 480 + 1);
    let days = sick_days(&loaded);
    assert!(
        days.settled(id, START).is_some(),
        "day 0 is still a sick day"
    );
    assert!(
        days.settled(id, start).is_some(),
        "day 1 settled as a sick day"
    );
    assert!(
        days.settled_rows().all(|(_, _, _, kind)| kind == unknown),
        "both sick days keep the code"
    );
    assert!(
        matches!(
            loaded.sick_day_of(worker),
            Some(SickDayView::Settled { kind, .. }) if kind == unknown
        ),
        "settled"
    );
}

/// Review finding R1: the check of the sick-day rows against the outcomes
/// is linear. The largest lists a save may hold, 100,000 outcomes and
/// 100,000 sick days, must pass in 2 seconds. Measured in a debug build on
/// 2026-11-30: 0.15 seconds with the index, 18.9 seconds with the search
/// of the whole list for each row that it replaced.
#[test]
fn the_largest_sick_day_list_validates_quickly() {
    let (mut sim, _, id) = sick_world();
    let n = super::MAX_LIST_ENTRIES as u64;
    let (outcome, score) = {
        let attendance = sim.world().resource::<crate::attendance::Attendance>();
        let outcome = attendance
            .outcomes
            .iter()
            .find(|outcome| outcome.sim == id.0 && outcome.start_tick == START)
            .cloned()
            .expect("the settled outcome");
        let score = sick_days(&sim).settled(id, START).unwrap();
        (outcome, score)
    };
    // Far from every real start, so no row repeats one.
    let first = 1_000_000_000;
    {
        let world = sim.world_mut();
        let mut attendance = world.resource_mut::<crate::attendance::Attendance>();
        attendance.outcomes.clear();
        attendance.outcomes.extend((0..n).map(|k| {
            let mut copy = outcome.clone();
            copy.start_tick = first + k;
            copy.end_tick = first + k + (outcome.end_tick - outcome.start_tick);
            copy
        }));
        let mut days = world.resource_mut::<SickDays>();
        *days = SickDays::default();
        for k in 0..n {
            days.record_settled(id, first + k, score, SICK_DAY_KIND);
        }
    }
    let started = std::time::Instant::now();
    super::v38::validate_live(sim.world()).expect("every row matches an outcome");
    let took = started.elapsed();
    assert!(
        took < std::time::Duration::from_secs(2),
        "validating took {took:?}"
    );
}

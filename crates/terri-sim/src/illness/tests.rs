//! Course, recovery and origin rolls for illness slice 1, on hand-made
//! content so no shipped tuning value decides a result.
use super::*;
use crate::activity_log::LogKind;
use crate::test_content;
use crate::Sim;
use terri_core::{Position, SimRng};
use terri_data::pack::{IllnessClass, IllnessKind};

pub(crate) const ROLL: u64 = 1380;
pub(crate) const DAY: u64 = 1440;

/// A common kind with distinct shares: rise 0.25 and fall 0.4.
pub(crate) fn kind(code: u16, min_days: u16, max_days: u16, chance: f32) -> IllnessKind {
    IllnessKind {
        code,
        label: format!("Kind {code}"),
        mood_label: format!("Has kind {code}"),
        class: IllnessClass::Common,
        min_days,
        max_days,
        rise_permille: 250,
        fall_permille: 400,
        daily_chance: chance,
        shift_multiplier: 2.0,
        mood_penalty: 30.0,
        concern_strength: 6.0,
        concern_build_days: 2,
        satisfaction_loss_per_day: 0.35,
        // Illness slice 2: no effect on needs, sleep, walking or activity.
        // The threshold cannot be switched off, so it is the highest.
        need_decay: [1.0; terri_core::NEED_COUNT],
        sleep_length: 1.0,
        extra_walk_ticks: 0,
        activity_multipliers: Vec::new(),
        stay_home_severity: 1.0,
        admin_give: false,
    }
}

/// A blank lot with `people` housemates at full needs on `kinds`.
pub(crate) fn world_with(kinds: Vec<IllnessKind>, people: usize) -> (Sim, Vec<SimId>) {
    let pack = test_content::pack_with_illness(kinds);
    let mut sim = test_content::sim_with(12, 4, pack);
    let ids = (0..people)
        .map(|at| {
            let person = sim.spawn_agent(
                Position {
                    x: 1.0 + at as f32 * 2.0,
                    y: 1.0,
                },
                100.0,
            );
            sim.world_mut()
                .entity_mut(person)
                .insert(terri_core::Needs::all_at(100.0));
            *sim.world().get::<SimId>(person).unwrap()
        })
        .collect();
    (sim, ids)
}

pub(crate) fn set_clock(sim: &mut Sim, tick: u64) {
    sim.world_mut().resource_mut::<SimClock>().tick = tick;
}

fn records(sim: &Sim, kind: LogKind) -> Vec<crate::activity_log::LogRecord> {
    sim.activity_log()
        .records()
        .filter(|record| record.kind() == Some(kind))
        .copied()
        .collect()
}

fn digest(sim: &Sim) -> u64 {
    crate::relationship_dynamics::stream_digest(sim.world())
}

fn row(sim: &Sim, person: SimId) -> Option<Illness> {
    sim.world().resource::<Illnesses>().get(person).copied()
}

/// [IL-model] item 4 and [IL-tests] item 1: severity rises in a line,
/// holds at 1, and falls in a line. Seven samples rule out a frozen value
/// and a single step.
#[test]
fn severity_rises_holds_and_falls_at_seven_points() {
    let flu = kind(2, 7, 14, 0.0);
    let (mut sim, people) = world_with(vec![flu.clone()], 1);
    super::start(sim.world_mut(), people[0], 2, 100, 10);
    let illness = row(&sim, people[0]).unwrap();
    let t = 10 * DAY;
    let r = t * 250 / 1000;
    let f = t * 400 / 1000;
    let cases = [
        (0, 0.0, IllnessStage::Worsening),
        (r / 2, 0.5, IllnessStage::Worsening),
        (r, 1.0, IllnessStage::Peak),
        (t / 2, 1.0, IllnessStage::Peak),
        (t - f, 1.0, IllnessStage::Easing),
        (t - f / 2, 0.5, IllnessStage::Easing),
        (t - 1, 1.0 / f as f32, IllnessStage::Easing),
    ];
    for (elapsed, expected, stage) in cases {
        let now = 100 + elapsed;
        let value = severity(&flu, &illness, now, DAY as u32);
        assert!(
            (value - expected).abs() < 1e-6,
            "severity {value} at elapsed {elapsed}, expected {expected}"
        );
        assert_eq!(
            super::stage(&flu, &illness, now, DAY as u32),
            stage,
            "{elapsed}"
        );
    }
}

/// [IL-model] item 6: the illness is still there in its last minute and
/// gone in the next, with one recovery line.
#[test]
fn an_illness_ends_on_its_last_minute_and_logs_recovery() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 0.0)], 1);
    super::start(sim.world_mut(), people[0], 1, 200, 3);
    let t = 3 * DAY;
    set_clock(&mut sim, 200 + t - 2);
    sim.tick();
    assert!(row(&sim, people[0]).is_some(), "present at T - 1");
    assert!(records(&sim, LogKind::IllnessEnded).is_empty());
    sim.tick();
    assert!(row(&sim, people[0]).is_none(), "absent at T");
    let ended = records(&sim, LogKind::IllnessEnded);
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].actor(), people[0].0);
    assert_eq!(ended[0].value(0), 1);
    assert_eq!(ended[0].value(1), EndReason::Recovered as i32);
}

/// [IL-tests] item 2: every course is a whole number of days in range, and
/// every whole value occurs.
#[test]
fn course_lengths_cover_every_whole_day_in_range() {
    for kind in [kind(1, 3, 6, 0.0), kind(2, 7, 14, 0.0)] {
        let mut seen = std::collections::BTreeSet::new();
        for onset in 0..2000u64 {
            let length = roll::length_days(onset * 7919, &kind, ROLL + onset * DAY, SimId(3));
            assert!(
                (kind.min_days..=kind.max_days).contains(&length),
                "{length}"
            );
            seen.insert(length);
        }
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            (kind.min_days..=kind.max_days).collect::<Vec<_>>()
        );
    }
}

fn within_four_standard_errors(hits: u32, trials: u32, chance: f64) {
    let rate = f64::from(hits) / f64::from(trials);
    let error = (chance * (1.0 - chance) / f64::from(trials)).sqrt();
    assert!(
        (rate - chance).abs() < 4.0 * error,
        "rate {rate} against chance {chance}"
    );
}

/// [IL-tests] item 3: the measured rate follows the chance, and a shift day
/// multiplies it.
#[test]
fn the_origin_rate_follows_the_chance_and_the_shift_multiplier() {
    let kind = kind(1, 3, 6, 0.2);
    let trials = 5000;
    let (mut plain, mut shifted) = (0, 0);
    for day in 0..trials {
        let draw = roll::origin_draw(
            u64::from(day) * 31,
            1,
            ROLL + u64::from(day) * DAY,
            SimId(day % 3),
        );
        plain += u32::from(draw < kind.daily_chance);
        shifted += u32::from(draw < kind.daily_chance * kind.shift_multiplier);
    }
    within_four_standard_errors(plain, trials, 0.2);
    within_four_standard_errors(shifted, trials, 0.4);
}

/// [IL-origin] item 1: each kind's roll has its own input, so a later kind
/// with a lower chance still occurs at its own rate among the days the
/// earlier kind did not.
#[test]
fn a_later_kind_still_occurs_when_its_chance_is_lower() {
    let (mut failed_first, mut second) = (0, 0);
    for day in 0..5000u64 {
        let (stream, tick, sim) = (day * 17, ROLL + day * DAY, SimId((day % 5) as u32));
        if roll::origin_draw(stream, 1, tick, sim) < 0.3 {
            continue;
        }
        failed_first += 1;
        second += u32::from(roll::origin_draw(stream, 2, tick, sim) < 0.1);
    }
    within_four_standard_errors(second, failed_first, 0.1);
}

/// [IL-save] item 9: a roll minute in which everyone falls ill leaves the
/// shared stream exactly where a world without illness kinds leaves it.
///
/// The roll itself is checked first, called on its own, because a whole
/// tick can hide a draw: later systems draw a varying number of times
/// depending on earlier values, so one extra draw early in the minute can
/// end the minute where a control world ends it.
#[test]
fn the_origin_roll_draws_nothing_from_the_shared_stream() {
    let (mut alone, _) = world_with(vec![kind(1, 3, 6, 1.0)], 3);
    set_clock(&mut alone, ROLL);
    let before = alone.world().resource::<SimRng>().clone();
    super::tick(alone.world_mut());
    assert_eq!(alone.illness_diagnostics().onsets, 3, "everyone fell ill");
    assert_eq!(alone.world().resource::<SimRng>(), &before);

    let (mut ill, people) = world_with(vec![kind(1, 3, 6, 1.0)], 3);
    let (mut control, _) = world_with(Vec::new(), 3);
    for sim in [&mut ill, &mut control] {
        set_clock(sim, ROLL - 1);
        sim.tick();
    }
    assert_eq!(ill.illness_diagnostics().onsets, 3, "everyone fell ill");
    assert!(people.iter().all(|person| row(&ill, *person).is_some()));
    assert_eq!(
        ill.world().resource::<SimRng>(),
        control.world().resource::<SimRng>()
    );
}

/// [IL-save] item 9: the roll reads the stream as it stands right after the
/// clock moves, before any later system in the minute draws from it.
#[test]
fn the_origin_roll_reads_the_stream_where_the_minute_begins() {
    let (mut sim, people) = world_with(vec![kind(1, 1, 255, 1.0)], 3);
    set_clock(&mut sim, ROLL - 1);
    let before = digest(&sim);
    sim.tick();
    assert_ne!(
        digest(&sim),
        before,
        "a later system in the minute must draw, or this test proves nothing"
    );
    for person in people {
        let illness = row(&sim, person).expect("chance 1 always succeeds");
        assert_eq!(
            illness.length_days,
            roll::length_days(before, &kind(1, 1, 255, 1.0), ROLL, person),
            "{person:?}"
        );
    }
}

/// [IL-tests] item 3: one roll per well housemate and kind on each roll
/// minute, none on any other minute, and none for an ill housemate.
#[test]
fn each_well_housemate_rolls_once_per_kind_per_day() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 0.0), kind(2, 7, 14, 0.0)], 4);
    super::start(sim.world_mut(), people[3], 2, 0, 14);
    let mut last = 0;
    for now in 1..3 * DAY + 1 {
        set_clock(&mut sim, now);
        super::tick(sim.world_mut());
        let rolls = sim.illness_diagnostics().origin_rolls;
        let expected = if now % DAY == ROLL { 6 } else { 0 };
        assert_eq!(rolls - last, expected, "minute {now}");
        last = rolls;
    }
    assert_eq!(last, 18);
}

fn shift(sim: &mut Sim, person: SimId, end_tick: u64, worked: f32) {
    sim.world_mut()
        .init_resource::<crate::attendance::Attendance>();
    sim.world_mut()
        .resource_mut::<crate::attendance::Attendance>()
        .outcomes
        .push(terri_core::save_v17::SavedShiftOutcome {
            sim: person.0,
            career: 0,
            start_tick: end_tick - 480,
            end_tick,
            scheduled_minutes: 480.0,
            worked_minutes: worked,
            missed_minutes: 480.0 - worked,
            base_score: 0.0,
            deduction: 0.0,
            score: 0.0,
            pay_cents: 0,
        });
}

/// [P3]: a settled shift with time worked counts on the day whose roll
/// first follows its scheduled end, so every shift counts on exactly one
/// day. A shift with no time worked counts on none.
#[test]
fn a_shift_counts_on_the_day_it_ends() {
    let cold = kind(1, 3, 6, 0.1);
    let (mut sim, people) = world_with(vec![cold.clone()], 3);
    shift(&mut sim, people[0], ROLL - 1, 400.0);
    shift(&mut sim, people[1], ROLL, 400.0);
    shift(&mut sim, people[2], ROLL - 1, 0.0);
    let chance = |sim: &Sim, person, now| super::chance_today(sim.world(), &cold, person, now);
    assert_eq!(chance(&sim, people[0], ROLL), 0.2);
    assert_eq!(chance(&sim, people[0], ROLL + DAY), 0.1);
    assert_eq!(chance(&sim, people[1], ROLL), 0.1);
    assert_eq!(chance(&sim, people[1], ROLL + DAY), 0.2);
    assert_eq!(chance(&sim, people[2], ROLL), 0.1);
}

/// [IL-origin] and [P3]: a shift the worker really works reaches the daily
/// roll. The chance is so small that a day off never rolls, and the shift
/// multiplier makes a worked day certain, so the worker stays well after
/// the day off and falls ill at the roll after the day worked. A roll that
/// ignored the shift, or applied the multiplier every day, fails here.
#[test]
fn a_worked_shift_raises_the_real_daily_roll() {
    use crate::careers::go_to_work_tests::fixture;
    let mut sure = kind(1, 3, 3, 1e-9);
    sure.shift_multiplier = 2e9;
    let (mut sim, actor, _) = fixture(|pack| {
        // The only working day is day 1, so day 0 is a day off.
        let day_one =
            terri_core::clock::weekday(DAY, pack.tuning.day_ticks, pack.tuning.first_weekday);
        pack.careers[0].working_days = 1 << day_one;
        pack.illness = terri_data::pack::IllnessTable {
            roll_minute: ROLL as u32,
            kinds: vec![sure.clone()],
            sick_day_score_share: 0.5,
        };
    });
    assert_eq!(
        sim.world().resource::<Content>().0.tuning.day_ticks,
        DAY as u32
    );
    let worker = *sim.world().get::<SimId>(actor).unwrap();
    let now = |sim: &Sim| sim.world().resource::<SimClock>().tick;
    let worked = |sim: &Sim| {
        sim.world()
            .get_resource::<crate::attendance::Attendance>()
            .map_or(0, |attendance| {
                attendance
                    .outcomes
                    .iter()
                    .filter(|outcome| outcome.sim == worker.0 && outcome.worked_minutes > 0.0)
                    .count()
            })
    };
    while now(&sim) <= ROLL + 1 {
        sim.tick();
    }
    assert_eq!(worked(&sim), 0, "day 0 is a day off");
    assert!(row(&sim, worker).is_none(), "a day off never rolls");
    while now(&sim) <= DAY + ROLL + 1 {
        sim.tick();
    }
    assert_eq!(worked(&sim), 1, "the worker worked the day 1 shift");
    let illness = row(&sim, worker).expect("the roll after a worked shift is certain");
    assert_eq!(illness.start, DAY + ROLL);
}

/// [L5]: the onsets of one minute are visited in `SimId` order even when
/// archetype churn has moved the lower id behind the higher one.
#[test]
fn onsets_are_logged_in_sim_id_order_after_archetype_churn() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 1.0)], 2);
    let lower = sim
        .world_mut()
        .query::<(Entity, &SimId)>()
        .iter(sim.world())
        .find(|(_, id)| **id == people[0])
        .unwrap()
        .0;
    sim.world_mut()
        .entity_mut(lower)
        .insert(terri_core::Eating {
            object: terri_core::ObjectDefId(0),
            interaction: 0,
            remaining_ticks: 1,
        });
    sim.world_mut()
        .entity_mut(lower)
        .remove::<terri_core::Eating>();
    let raw: Vec<SimId> = sim
        .world_mut()
        .query_filtered::<&SimId, With<terri_core::Agent>>()
        .iter(sim.world())
        .copied()
        .collect();
    assert_eq!(
        raw,
        vec![people[1], people[0]],
        "churn must reorder the query"
    );
    set_clock(&mut sim, ROLL - 1);
    sim.tick();
    let began: Vec<u32> = records(&sim, LogKind::IllnessBegan)
        .iter()
        .map(|record| record.actor())
        .collect();
    assert_eq!(began, vec![people[0].0, people[1].0]);
}

/// Review focus 3 and [IL-model] item 8: a housemate who falls ill and dies
/// of deprivation in the same minute leaves no illness row.
#[test]
fn a_housemate_who_dies_in_the_onset_minute_leaves_no_row() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 1.0)], 1);
    let person = sim
        .world_mut()
        .query::<(Entity, &SimId)>()
        .iter(sim.world())
        .find(|(_, id)| **id == people[0])
        .unwrap()
        .0;
    sim.world_mut().entity_mut(person).insert((
        terri_core::Needs::with(terri_core::NeedId::Hunger, 0.0),
        terri_core::SimName("Ada".into()),
    ));
    let threshold = sim
        .world()
        .resource::<crate::Content>()
        .0
        .tuning
        .death_after_ticks;
    {
        let mut mortality = sim
            .world_mut()
            .resource_mut::<terri_core::save::SavedMortality>();
        mortality.enabled = true;
        mortality.counts = vec![(person.index_u32(), threshold - 1)];
    }
    set_clock(&mut sim, ROLL - 1);
    sim.tick();
    assert_eq!(records(&sim, LogKind::IllnessBegan).len(), 1, "fell ill");
    assert_eq!(records(&sim, LogKind::Death).len(), 1, "and died");
    assert!(row(&sim, people[0]).is_none());
    assert!(sim.world().resource::<Illnesses>().rows().next().is_none());
}

/// [IL-save] item 10: a world built from a pack published before illness
/// has no kinds and never rolls.
#[test]
fn a_world_from_a_pre_illness_pack_never_rolls() {
    let mut sim =
        Sim::new_household_with_content(crate::Content(terri_data::latest_pre_books_pack()), 7);
    for _ in 0..3 * DAY {
        sim.tick();
    }
    assert_eq!(sim.illness_diagnostics().origin_rolls, 0);
}

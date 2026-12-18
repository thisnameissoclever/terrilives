//! Illness and concern rows, life satisfaction and Log causes ([IL-mood]
//! in `docs/specs/2026-11-28-illness.md`), on hand-made content.
use super::tests::{kind, set_clock, world_with, DAY};
use super::*;
use crate::activity_log::LogKind;
use crate::mood::MoodSource;
use crate::Sim;
use terri_core::{Relationships, Satisfaction, SimName};

fn entity_of(sim: &Sim, person: SimId) -> Entity {
    let mut query = sim.world().try_query::<(Entity, &SimId)>().unwrap();
    query
        .iter(sim.world())
        .find(|(_, id)| **id == person)
        .unwrap()
        .0
}

/// Names every housemate, gives each Satisfaction, and sets `feelings` as
/// `(from, to, feeling)`.
fn household(sim: &mut Sim, people: &[SimId], feelings: &[(usize, usize, f32)]) {
    for (at, person) in people.iter().enumerate() {
        let entity = entity_of(sim, *person);
        sim.world_mut().entity_mut(entity).insert((
            SimName(["Ada", "Bea", "Cy", "Di"][at].into()),
            Satisfaction::from_value(50.0),
            Relationships::default(),
        ));
    }
    for &(from, to, feeling) in feelings {
        let entity = entity_of(sim, people[from]);
        sim.world_mut()
            .get_mut::<Relationships>(entity)
            .unwrap()
            .set(people[to], feeling);
    }
}

/// The illness and concern rows of `person`: label, score and source.
fn rows_of(sim: &Sim, person: SimId) -> Vec<(String, f32, MoodSource)> {
    let mood = sim.mood_of(entity_of(sim, person).index_u32()).unwrap();
    mood.moodlets
        .iter()
        .zip(&mood.sources)
        .filter(|(_, source)| {
            matches!(
                source,
                MoodSource::Illness { .. } | MoodSource::Concern { .. }
            )
        })
        .map(|(moodlet, source)| (moodlet.label.clone(), moodlet.score, *source))
        .collect()
}

const START: u64 = 100;

/// [IL-mood] item 1: the row's score is the penalty times severity at each
/// of the Task 3 sample points.
#[test]
fn the_illness_row_follows_severity() {
    let flu = kind(2, 7, 14, 0.0);
    let (mut sim, people) = world_with(vec![flu.clone()], 1);
    household(&mut sim, &people, &[]);
    super::start(sim.world_mut(), people[0], 2, START, 10);
    let illness = *sim.world().resource::<Illnesses>().get(people[0]).unwrap();
    let t = 10 * DAY;
    let (r, f) = (t / 4, t * 2 / 5);
    for elapsed in [0, r / 2, r, t / 2, t - f, t - f / 2, t - 1] {
        set_clock(&mut sim, START + elapsed);
        let level = severity(&flu, &illness, START + elapsed, DAY as u32);
        let rows = rows_of(&sim, people[0]);
        assert_eq!(rows.len(), 1, "{elapsed}");
        assert_eq!(rows[0].0, "Has kind 2");
        assert_eq!(rows[0].2, MoodSource::Illness { kind: 2 });
        assert!(
            (rows[0].1 - -30.0 * level).abs() < 1e-5,
            "{elapsed}: {}",
            rows[0].1
        );
    }
}

/// [IL-mood] item 2 and [P5]: concern is strength times closeness times
/// severity times the build factor, and a housemate at the hatred cutoff
/// is not worried.
#[test]
fn concern_rows_build_and_follow_severity() {
    let flu = kind(2, 7, 14, 0.0);
    let (mut sim, people) = world_with(vec![flu.clone()], 4);
    let cutoff = sim
        .world()
        .resource::<crate::Content>()
        .0
        .tuning
        .grief_hated_affinity;
    household(
        &mut sim,
        &people,
        &[(1, 0, 0.6), (2, 0, cutoff + 0.01), (3, 0, cutoff)],
    );
    super::start(sim.world_mut(), people[0], 2, START, 10);
    let illness = *sim.world().resource::<Illnesses>().get(people[0]).unwrap();
    let build = 2 * DAY;
    let t = 10 * DAY;
    for elapsed in [0, build / 2, build, t - t / 5] {
        let now = START + elapsed;
        set_clock(&mut sim, now);
        let level = severity(&flu, &illness, now, DAY as u32);
        let factor = (elapsed as f32 / build as f32).min(1.0);
        for (at, feeling) in [(1, 0.6), (2, cutoff + 0.01)] {
            let closeness = (feeling - cutoff) / (1.0 - cutoff);
            let expected = -6.0 * closeness * level * factor;
            let rows = rows_of(&sim, people[at]);
            assert_eq!(rows.len(), 1, "{elapsed} {at}");
            assert_eq!(rows[0].0, "Worried about Ada's kind 2");
            assert_eq!(rows[0].2, MoodSource::Concern { sim: people[0].0 });
            assert!(
                (rows[0].1 - expected).abs() < 1e-5,
                "{elapsed} {at}: {} against {expected}",
                rows[0].1
            );
        }
        assert!(rows_of(&sim, people[3]).is_empty(), "at the cutoff");
    }
}

/// [IL-settings] item 3 and [IL-model] item 6: both rows end on the
/// recovery tick.
#[test]
fn concern_and_illness_rows_end_with_the_illness() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 0.0)], 2);
    household(&mut sim, &people, &[(1, 0, 0.8)]);
    super::start(sim.world_mut(), people[0], 1, START, 3);
    set_clock(&mut sim, START + 3 * DAY - 2);
    sim.tick();
    assert_eq!(rows_of(&sim, people[0]).len(), 1);
    assert_eq!(rows_of(&sim, people[1]).len(), 1);
    sim.tick();
    assert!(rows_of(&sim, people[0]).is_empty());
    assert!(rows_of(&sim, people[1]).is_empty());
}

fn satisfaction(sim: &Sim, person: SimId) -> f32 {
    sim.world()
        .get::<Satisfaction>(entity_of(sim, person))
        .unwrap()
        .value()
}

/// [IL-mood] item 5: a housemate at the ceiling with mood above 15 still
/// loses life satisfaction while ill. Mood's own gain this minute is larger
/// than the illness loss, so the loss shows only if it comes after the gain.
#[test]
fn illness_lowers_satisfaction_at_the_ceiling() {
    let run = |ill: bool, from: f32| {
        // No mood penalty, so mood stays high while ill.
        let mut flu = kind(2, 7, 14, 0.0);
        flu.mood_penalty = 0.0;
        flu.satisfaction_loss_per_day = 0.1;
        let (mut sim, people) = world_with(vec![flu], 1);
        household(&mut sim, &people, &[]);
        let entity = entity_of(&sim, people[0]);
        sim.world_mut().entity_mut(entity).insert((
            Satisfaction::from_value(from),
            crate::need_mood::NeedMood(crate::need_mood::MAX_UNITS * 9 / 10),
        ));
        if ill {
            // At the peak: a quarter of the way in is the end of the rise.
            super::start(sim.world_mut(), people[0], 2, START, 10);
        }
        set_clock(&mut sim, START + 5 * DAY);
        assert!(sim.mood_of(entity.index_u32()).unwrap().overall_score > 15.0);
        sim.tick();
        satisfaction(&sim, people[0])
    };
    let gain = run(false, 90.0) - 90.0;
    assert!(
        gain > 0.1 / DAY as f32,
        "mood's gain {gain} must exceed the loss"
    );
    assert_eq!(run(false, 100.0), 100.0, "the control stays at the ceiling");
    assert!(run(true, 100.0) < 100.0);
}

/// [IL-mood] item 5: over a whole course the loss is the integral of
/// severity, the area of a trapezoid.
#[test]
fn the_satisfaction_loss_over_a_course_matches_its_integral() {
    let flu = kind(2, 7, 14, 0.0);
    let (mut sim, people) = world_with(vec![flu.clone()], 1);
    household(&mut sim, &people, &[]);
    super::start(sim.world_mut(), people[0], 2, START, 10);
    // Small, so each minute's loss keeps its precision in an f32.
    const BASE: f32 = 0.01;
    let mut total = 0.0_f64;
    for elapsed in 0..10 * DAY {
        set_clock(&mut sim, START + elapsed);
        let entity = entity_of(&sim, people[0]);
        sim.world_mut()
            .entity_mut(entity)
            .insert(Satisfaction::from_value(BASE));
        super::mood::bleed_satisfaction(sim.world_mut());
        total += f64::from(BASE - satisfaction(&sim, people[0]));
    }
    let expected = 0.35 * (10.0 - (0.25 + 0.4) * 10.0 / 2.0);
    assert!(
        (total - expected).abs() < 1e-3,
        "{total} against {expected}"
    );
}

/// [IL-mood] item 3: the Log names illness and concern as the causes of the
/// mood changes they make.
#[test]
fn illness_and_concern_name_their_causes_in_the_log() {
    let mut fast = kind(1, 1, 6, 0.0);
    fast.concern_strength = 30.0;
    fast.concern_build_days = 0;
    let (mut sim, people) = world_with(vec![fast], 2);
    household(&mut sim, &people, &[(1, 0, 1.0)]);
    // Keep people[1] separated so faster walking does not bring comfortable
    // company into the same mood episode while Concern rises.
    for y in 0..4 {
        sim.world_mut()
            .resource_mut::<terri_core::TileGrid>()
            .set_edge_blocked((5, y), (6, y), true);
    }
    let watcher = entity_of(&sim, people[1]);
    sim.world_mut()
        .entity_mut(watcher)
        .insert(terri_core::Position { x: 11.0, y: 1.0 });
    set_clock(&mut sim, START);
    super::start(sim.world_mut(), people[0], 1, START, 1);
    for _ in 0..240 {
        sim.tick();
    }
    let changes: Vec<_> = sim
        .activity_log()
        .records()
        .filter(|record| record.kind() == Some(LogKind::MoodChange))
        .copied()
        .collect();
    assert!(
        changes
            .iter()
            .any(|record| record.actor() == people[0].0
                && record.label() == CauseKind::Illness as u32)
    );
    assert!(changes.iter().any(|record| record.actor() == people[1].0
        && record.label() == CauseKind::Concern as u32
        && record.other() == people[0].0));
    assert_eq!(CauseKind::Illness as u32, 23);
    assert_eq!(CauseKind::Concern as u32, 24);
}

/// One run of an illness from onset through recovery, with the Log on or
/// off: the world hash after every tick, the shared stream at the end and
/// every record staged.
fn illness_run(
    log: bool,
) -> (
    Vec<u64>,
    terri_core::SimRng,
    Vec<crate::activity_log::LogRecord>,
) {
    use crate::activity_log::{LogRecord, RECORD_WORDS};
    let mut fast = kind(1, 1, 1, 0.0);
    fast.concern_strength = 30.0;
    fast.concern_build_days = 0;
    let (mut sim, people) = world_with(vec![fast], 2);
    sim.set_activity_log_enabled(log);
    household(&mut sim, &people, &[(1, 0, 1.0)]);
    set_clock(&mut sim, START);
    super::start(sim.world_mut(), people[0], 1, START, 1);
    let (mut hashes, mut staged, mut out) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..DAY + 120 {
        sim.tick();
        sim.take_activity_log(&mut out);
        staged.extend(
            out.chunks_exact(RECORD_WORDS)
                .map(|words| LogRecord(words.try_into().unwrap())),
        );
        out.clear();
        hashes.push(sim.world_hash());
    }
    assert!(
        sim.world().resource::<Illnesses>().get(people[0]).is_none(),
        "the illness has ended"
    );
    (
        hashes,
        sim.world().resource::<terri_core::SimRng>().clone(),
        staged,
    )
}

/// [IL-mood] and [IL-tests]: the Log never changes the world while it
/// records an onset, a recovery, and the mood changes illness and concern
/// cause.
#[test]
fn the_log_never_changes_an_illness_from_onset_to_recovery() {
    let (on, on_rng, records) = illness_run(true);
    let (off, off_rng, none) = illness_run(false);
    assert!(none.is_empty(), "a disabled log stages nothing");
    let kinds = |kind| records.iter().any(|record| record.kind() == Some(kind));
    assert!(kinds(LogKind::IllnessBegan) && kinds(LogKind::IllnessEnded));
    for cause in [CauseKind::Illness as u32, CauseKind::Concern as u32] {
        assert!(
            records.iter().any(|record| record.kind() == Some(LogKind::MoodChange)
                && record.label() == cause),
            "mood cause {cause} is logged"
        );
    }
    if let Some(tick) = on.iter().zip(&off).position(|(a, b)| a != b) {
        panic!("the world diverged at tick {tick}");
    }
    assert_eq!(on.len(), off.len());
    assert_eq!(on_rng, off_rng);
}

/// [AP-c-sources]: the admin panel reads kind 50 with the illness code and
/// kind 51 with the ill housemate's `SimId`.
#[test]
fn admin_moodlets_report_illness_and_concern_sources() {
    let (mut sim, people) = world_with(vec![kind(2, 7, 14, 0.0)], 2);
    household(&mut sim, &people, &[(1, 0, 0.5)]);
    super::start(sim.world_mut(), people[0], 2, START, 10);
    set_clock(&mut sim, START + 3 * DAY);
    let kinds = |person: SimId| -> Vec<(f64, f64)> {
        crate::admin::reads::moodlets(sim.world(), person.0)
            .chunks(4)
            .map(|row| (row[0], row[1]))
            .filter(|(kind, _)| *kind == 50.0 || *kind == 51.0)
            .collect()
    };
    assert_eq!(kinds(people[0]), vec![(50.0, 2.0)]);
    assert_eq!(kinds(people[1]), vec![(51.0, f64::from(people[0].0))]);
}

use crate::activity_log::mood::CauseKind;

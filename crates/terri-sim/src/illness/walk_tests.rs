//! Illness slice 2 Task 5: an ill housemate walks more slowly, and every
//! travel estimate reads the same pace as movement ([IL-effects] item 4).
use super::effects_tests::ill_flu;
use super::tests::{kind, DAY};
use super::*;
use crate::systems::advertise::{score_advertisement, wait_tiles};
use crate::systems::autonomy::{need_score, survival_penalty};
use crate::systems::critical_choices::travel_ticks;
use crate::test_content;
use terri_core::{NeedId, Needs, Path, Personality, Position, SimClock};
use terri_data::pack::IllnessKind;

/// A cold with one extra minute a tile and the flu with two.
fn kinds() -> [(&'static str, IllnessKind); 2] {
    let mut cold = kind(1, 3, 6, 0.0);
    cold.extra_walk_ticks = 1;
    let mut flu = ill_flu();
    flu.code = 2;
    [("cold", cold), ("flu", flu)]
}

/// Minutes a housemate takes over a straight 12-tile walk, from the start to
/// the minute they stand on the last tile, divided by 12, with their illness
/// `elapsed` minutes into a 10-day course (or well). The path itself ends a
/// minute later, when the arrival is noticed.
fn minutes_per_tile(kind: IllnessKind, elapsed: Option<u64>) -> f32 {
    let code = kind.code;
    let pack = test_content::pack_with_illness(vec![kind]);
    let mut sim = test_content::sim_with(16, 4, pack);
    let person = sim.spawn_agent(Position { x: 1.0, y: 1.0 }, 100.0);
    let id = *sim.world().get::<SimId>(person).unwrap();
    let start = 20 * DAY;
    sim.world_mut().resource_mut::<SimClock>().tick = start;
    if let Some(elapsed) = elapsed {
        super::start(sim.world_mut(), id, code, start - elapsed, 10);
    }
    sim.world_mut().entity_mut(person).insert((
        Needs::all_at(100.0),
        Path {
            steps: (2..=13).map(|x| (x, 1)).collect(),
            cursor: 0,
        },
    ));
    let last = Position { x: 13.0, y: 1.0 };
    let mut ticks = 0u32;
    while *sim.world().get::<Position>(person).unwrap() != last {
        assert!(ticks < 400, "the walk never ended");
        sim.tick();
        ticks += 1;
    }
    ticks as f32 / 12.0
}

/// Elapsed minutes of a 10-day course where severity is about 0 (the first
/// minute of the rise), just above 0.5 on the way down, and 1.
fn elapsed_at() -> [(f32, u64); 3] {
    let total = 10 * DAY;
    let fall = total * 400 / 1000;
    // Severity is (total - elapsed) / fall in the fall; 0.52 at the start
    // of the walk keeps it above 0.5 for the whole walk.
    let above_half = total - (fall as f64 * 0.52) as u64;
    [(0.0, 0), (0.5, above_half), (1.0, total / 2)]
}

#[test]
fn an_ill_housemate_takes_longer_per_tile_and_a_well_one_does_not() {
    let mut measured = Vec::new();
    for (name, kind) in kinds() {
        assert_eq!(minutes_per_tile(kind.clone(), None), 4.0, "{name} well");
        for (level, elapsed) in elapsed_at() {
            measured.push((name, level, minutes_per_tile(kind.clone(), Some(elapsed))));
        }
    }
    // Recorded from this test's failure output ([L33]). A pace of 4 is a
    // quarter tile a minute, exact in binary, so each tile takes 4 minutes.
    // At 5 and 6 minutes a tile the steps of a fifth or a sixth of a tile
    // can leave the walker a hair short of the tile, and the snap onto it
    // takes one more minute ([IL-effects] item 4): 5.75 minutes a tile at a
    // pace of 5 (the cold at its worst, the flu at half) and 6.42 at 6 (the
    // flu at its worst).
    assert_eq!(
        measured,
        vec![
            ("cold", 0.0, 4.0),
            ("cold", 0.5, 5.75),
            ("cold", 1.0, 5.75),
            ("flu", 0.0, 4.0),
            ("flu", 0.5, 5.75),
            ("flu", 1.0, 6.4166665),
        ]
    );
}

#[test]
fn travel_estimates_read_the_same_pace_as_movement() {
    let tuning = &terri_data::pack().tuning;
    // `travel_ticks`.
    assert_eq!(travel_ticks(7.5, 4), 30);
    assert_eq!(travel_ticks(7.5, 6), 45);
    // `score_advertisement`: 5 tiles at 6 minutes a tile cost as much as 30
    // minutes of use.
    assert_eq!(
        score_advertisement(0.5, 35.0, 35, 0.0, 6),
        score_advertisement(0.5, 35.0, 5, 5.0, 6)
    );
    // The wait conversion: a wait of 12 minutes is 3 tiles at the well pace
    // and 2 at 6 minutes a tile.
    assert_eq!(wait_tiles(12, 4), 3.0);
    assert_eq!(wait_tiles(12, 6), 2.0);
    // `need_score`'s leisure term divides by `duration + travel + 1`; with
    // no deficit it is the whole score.
    let needs = Needs::all_at(100.0);
    let comfort = crate::systems::autonomy::comfort(&needs, tuning);
    for ticks in [4, 6] {
        let expected = comfort * tuning.leisure_appeal * 40.0 / (30.0 + 5.0 * ticks as f32 + 1.0);
        let got = need_score(&needs, NeedId::Fun, 40.0, 30, 5.0, 50, tuning, ticks);
        assert!(
            (got - expected).abs() < 1e-6,
            "{ticks}: {got} against {expected}"
        );
    }
    // `survival_penalty`: its time and its recovery delay both read the pace.
    let pack = terri_data::pack();
    let personality = Personality::neutral();
    let mut low = Needs::all_at(60.0);
    low.set(NeedId::Energy, 4.0);
    let penalty = |ticks: u32| {
        survival_penalty(
            pack,
            &low,
            &personality,
            &super::effects::WELL,
            128,
            &[],
            25,
            7.5,
            false,
            30,
            true,
            false,
            ticks,
        )
    };
    for ticks in [4u32, 6] {
        let decay = pack.decay_per_tick[1];
        let remaining = 4.0 / decay + tuning.death_after_ticks.saturating_sub(30).max(1) as f32;
        let instinct = crate::systems::autonomy::preservation_multiplier(tuning, 128);
        let time = 25.0 * (1.0 + tuning.duration_variance) + 7.5 * ticks as f32;
        let urgency = 1.0 - 4.0 / tuning.mood_critical_need_level;
        let expected =
            tuning.survival_risk_penalty * instinct * instinct * urgency * time / remaining;
        assert!((penalty(ticks) - expected).abs() < 1e-5, "{ticks}");
    }
    // The recovery delay: an effective recovery 7.5 tiles away is safe at
    // the well pace and not at a pace that makes the walk outlast the
    // remaining time.
    let mut hungry = Needs::all_at(60.0);
    hungry.set(NeedId::Hunger, 1.0);
    let food = [(NeedId::Hunger.index() as u8, 40.0)];
    let risk = |ticks: u32| {
        survival_penalty(
            pack,
            &hungry,
            &personality,
            &super::effects::WELL,
            128,
            &food,
            1,
            7.5,
            false,
            tuning.death_after_ticks - 28,
            true,
            false,
            ticks,
        )
    };
    assert_eq!(risk(1), 0.0);
    assert!(risk(16) > 0.0);
}

/// The risk `select_action` gives the wander candidate of a housemate with
/// the test flu at its peak and Energy critical, alone on an empty lot, on
/// a lot whose flu adds `extra_walk_ticks` a tile.
fn wander_risk(extra_walk_ticks: u32) -> f32 {
    let mut flu = ill_flu();
    flu.extra_walk_ticks = extra_walk_ticks;
    let code = flu.code;
    let pack = test_content::pack_with_illness(vec![flu]);
    let mut sim = test_content::sim_with(16, 4, pack);
    let person = sim.spawn_agent(Position { x: 1.0, y: 1.0 }, 100.0);
    let id = *sim.world().get::<SimId>(person).unwrap();
    let start = 20 * DAY;
    sim.world_mut().resource_mut::<SimClock>().tick = start;
    super::start(sim.world_mut(), id, code, start - 5 * DAY, 10);
    sim.world_mut()
        .resource_mut::<terri_core::save::SavedMortality>()
        .enabled = true;
    let mut needs = Needs::all_at(60.0);
    needs.set(NeedId::Energy, 4.0);
    sim.world_mut().entity_mut(person).insert(needs);
    sim.tick();
    let decisions = &sim
        .world()
        .resource::<crate::systems::autonomy::DecisionTelemetry>()
        .0;
    let decision = decisions
        .iter()
        .find(|decision| decision.agent == person.index_u32())
        .expect("the housemate chose this minute");
    let wander = decision.choices.last().expect("a wander candidate");
    assert_eq!((wander.0, wander.1), (person.index_u32(), u32::MAX));
    wander.3
}

/// Review finding R3: the wander candidate's risk times the wander at the
/// housemate's own pace. The two flus differ only in pace, so the risks are
/// in the ratio of the two wanders' lengths; a well housemate's length is
/// the tuned one, bit for bit.
#[test]
fn the_wander_risk_times_the_wander_at_the_ill_pace() {
    let tuning = &test_content::pack_with_illness(vec![ill_flu()]).tuning;
    let length = |ticks_per_tile: u32| {
        tuning.wander_pause_ticks + tuning.wander_radius_tiles * ticks_per_tile
    };
    assert_eq!(
        crate::systems::action::wander_ticks(tuning, tuning.walk_ticks_per_tile),
        length(tuning.walk_ticks_per_tile),
        "a well housemate's wander is the tuned one"
    );
    let ordinary = wander_risk(0);
    let slow = wander_risk(2);
    assert!(
        ordinary > 0.0,
        "Energy is critical, so the wander has a risk"
    );
    let pace = tuning.walk_ticks_per_tile;
    let variance = 1.0 + tuning.duration_variance;
    let expected = (length(pace + 2) as f32 * variance) / (length(pace) as f32 * variance);
    assert!(
        (slow / ordinary - expected).abs() < 1e-4,
        "risk {slow} against {ordinary}, expected the ratio {expected}"
    );
}

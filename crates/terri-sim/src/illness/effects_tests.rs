//! Illness slice 2 Task 3: the effects of an illness follow its severity,
//! and a well housemate gets exact ones, on hand-made content.
use super::effects::{drain_course, effects, sleep_ticks, WELL};
use super::tests::{kind, world_with, DAY};
use super::*;
use terri_core::NeedId;
use terri_data::pack::IllnessKind;

/// A flu with a distinct effect on every value, so one read from the wrong
/// field shows: energy 1.6, hygiene 1.25, comfort 1.4, fun 1.15; sleep 1.35;
/// 2 extra minutes a tile; exercise 0.15 and pool swimming 0.4.
pub(crate) fn ill_flu() -> IllnessKind {
    let mut flu = kind(2, 7, 14, 0.0);
    flu.need_decay[NeedId::Energy.index()] = 1.6;
    flu.need_decay[NeedId::Hygiene.index()] = 1.25;
    flu.need_decay[NeedId::Comfort.index()] = 1.4;
    flu.need_decay[NeedId::Fun.index()] = 1.15;
    flu.sleep_length = 1.35;
    flu.extra_walk_ticks = 2;
    flu.activity_multipliers = vec![("exercise".into(), 0.15), ("pool_swimming".into(), 0.4)];
    flu.stay_home_severity = 0.5;
    flu
}

fn tags(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

#[test]
fn effects_follow_severity_at_seven_points() {
    let flu = ill_flu();
    let (mut sim, people) = world_with(vec![flu.clone()], 1);
    super::start(sim.world_mut(), people[0], 2, 100, 10);
    let pack = sim.world().resource::<crate::Content>().0;
    let t = 10 * DAY;
    let r = t * 250 / 1000;
    let f = t * 400 / 1000;
    let samples = [
        (0, 0.0),
        (r / 2, 0.5),
        (r, 1.0),
        (t / 2, 1.0),
        (t - f, 1.0),
        (t - f / 2, 0.5),
        (t - 1, 1.0 / f as f32),
    ];
    let illnesses = sim.world().resource::<Illnesses>();
    for (elapsed, s) in samples {
        let now = 100 + elapsed;
        let got = effects(pack, illnesses, people[0], now);
        for need in NeedId::ALL {
            let expected = 1.0 + s * (flu.need_decay[need.index()] - 1.0);
            assert!(
                (got.need[need.index()] - expected).abs() < 1e-6,
                "{need:?} at {elapsed}: {} against {expected}",
                got.need[need.index()]
            );
        }
        assert!(
            (got.sleep - (1.0 + s * 0.35)).abs() < 1e-6,
            "sleep at {elapsed}"
        );
        let exercise = got.activity(&tags(&["exercise"]));
        assert!(
            (exercise - (1.0 - s * 0.85)).abs() < 1e-6,
            "exercise at {elapsed}"
        );
        let both = got.activity(&tags(&["pool_swimming", "exercise"]));
        let expected = (1.0 - s * 0.85) * (1.0 - s * 0.6);
        assert!((both - expected).abs() < 1e-6, "both at {elapsed}");
        assert_eq!(got.activity(&tags(&["cooking"])), 1.0);
        assert_eq!(
            got.walk_ticks_per_tile,
            4 + (s * 2.0).round() as u32,
            "walk at {elapsed}"
        );
        assert!(!got.is_well());
    }
}

#[test]
fn a_well_housemate_gets_exact_ones_and_todays_pace() {
    let (mut sim, people) = world_with(vec![ill_flu()], 2);
    // The second housemate's row names a kind the content no longer has.
    sim.world_mut().resource_mut::<Illnesses>().rows.insert(
        people[1],
        Illness {
            kind: 9,
            start: 0,
            length_days: 10,
        },
    );
    let pack = sim.world().resource::<crate::Content>().0;
    let illnesses = sim.world().resource::<Illnesses>();
    let shipped_tags: Vec<String> = terri_data::pack()
        .objects
        .iter()
        .flat_map(|object| &object.interactions)
        .flat_map(|act| act.tags.clone())
        .collect();
    for sim_id in people {
        let got = effects(pack, illnesses, sim_id, 3 * DAY);
        assert_eq!(got.need.map(f32::to_bits), WELL.map(f32::to_bits));
        assert_eq!(got.sleep.to_bits(), 1.0f32.to_bits());
        for tag in &shipped_tags {
            assert_eq!(
                got.activity(std::slice::from_ref(tag)).to_bits(),
                1.0f32.to_bits()
            );
        }
        assert_eq!(got.walk_ticks_per_tile, 4);
        assert!(got.is_well());
    }
}

#[test]
fn a_drain_course_reads_the_severity_of_each_tick() {
    let flu = ill_flu();
    let (mut sim, people) = world_with(vec![flu], 2);
    super::start(sim.world_mut(), people[0], 2, 0, 10);
    let pack = sim.world().resource::<crate::Content>().0;
    let illnesses = sim.world().resource::<Illnesses>();
    let course = drain_course(pack, illnesses, people[0]);
    let (early, later) = (DAY / 4, DAY);
    assert_ne!(
        course.at(NeedId::Energy, early),
        course.at(NeedId::Energy, later)
    );
    for tick in [early, later, 4 * DAY] {
        for need in NeedId::ALL {
            assert_eq!(
                course.at(need, tick).to_bits(),
                effects(pack, illnesses, people[0], tick).need[need.index()].to_bits(),
                "{need:?} at {tick}"
            );
        }
    }
    let well = drain_course(pack, illnesses, people[1]);
    for need in NeedId::ALL {
        assert_eq!(well.at(need, DAY).to_bits(), 1.0f32.to_bits());
    }
}

#[test]
fn sleep_ticks_keeps_a_well_length_and_rounds_an_ill_one() {
    assert_eq!(sleep_ticks(437, 1.0), 437);
    assert_eq!(sleep_ticks(400, 1.35), 540);
    assert_eq!(sleep_ticks(401, 1.15), 461);
}

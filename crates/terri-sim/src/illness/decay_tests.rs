//! Illness slice 2 Task 4: an ill housemate's needs fall faster, in play and
//! in every forecast of play ([IL-effects] items 1 and 2).
use super::effects::{effects, WELL};
use super::effects_tests::ill_flu;
use super::tests::{world_with, DAY};
use super::*;
use crate::systems::critical_choices::{after_decay, predict_phases, Phase};
use crate::{Content, Sim};
use terri_core::{
    Agent, Eating, NeedId, Needs, Path, Personality, Position, SimClock, Target, NEED_MAX,
};
use terri_data::pack::{IllnessKind, IllnessTable};
use terri_data::ContentPack;

/// Runs `decay_needs` alone.
fn decay_once(sim: &mut Sim) {
    let mut schedule = bevy_ecs::schedule::Schedule::default();
    schedule.add_systems(crate::systems::needs::decay_needs);
    schedule.run(sim.world_mut());
}

/// A housemate with `flu` begun at tick 0 and the clock moved to the middle
/// of its course, where severity is 1.
fn at_peak(flu: IllnessKind) -> (Sim, Entity, SimId) {
    let (mut sim, people) = world_with(vec![flu], 1);
    super::start(sim.world_mut(), people[0], 2, 0, 10);
    sim.world_mut().resource_mut::<SimClock>().tick = 5 * DAY;
    let person = crate::edit::living_entity(sim.world(), people[0].0).unwrap();
    (sim, person, people[0])
}

/// Each need falls by `rate * drain * scale`, with the scale multiplied in
/// last, the order every forecast uses. Each need starts at one and a half
/// times its expected fall, so the subtraction is exact and the result's
/// bits are the fall's bits: a scale multiplied in anywhere else, which
/// differs from the forecasts in the last bit, fails here.
#[test]
fn an_ill_housemate_decays_by_the_scaled_rate() {
    let flu = ill_flu();
    let (mut sim, person, id) = at_peak(flu.clone());
    let mut personality = Personality::neutral();
    personality.drain = [0.8, 1.1, 0.9, 1.3, 0.7, 1.2, 1.05];
    let pack = sim.world().resource::<Content>().0;
    let scale = effects(pack, sim.world().resource::<Illnesses>(), id, 5 * DAY).need;
    assert_eq!(scale[NeedId::Energy.index()], 1.6);
    let fall = |i: usize| pack.decay_per_tick[i] * personality.drain[i] * 1.0 * 1.0 * scale[i];
    let mut needs = Needs::all_at(50.0);
    for need in NeedId::ALL {
        needs.set(need, 1.5 * fall(need.index()));
    }
    sim.world_mut()
        .entity_mut(person)
        .insert((needs, personality.clone()));
    decay_once(&mut sim);
    let after = *sim.world().get::<Needs>(person).unwrap();
    for need in NeedId::ALL {
        let i = need.index();
        assert_eq!(
            scale[i],
            1.0 + (flu.need_decay[i] - 1.0),
            "{need:?} at peak"
        );
        assert_eq!(
            after.get(need).to_bits(),
            (needs.get(need) - fall(i)).to_bits(),
            "{need:?}"
        );
    }
    let hunger = pack.decay_per_tick[0] * personality.drain[0];
    assert_eq!(
        after.get(NeedId::Hunger),
        needs.get(NeedId::Hunger) - hunger
    );
}

/// The shipped pack with one illness kind: the cold's code, a one to two
/// day course whose severity rises over its first `rise_permille`
/// thousandths, and the given hygiene multiplier.
fn shipped_with(kind_hygiene: f32, rise_permille: u16) -> (&'static ContentPack, IllnessKind) {
    let mut pack = terri_data::pack().clone();
    let mut kind = super::tests::kind(2, 1, 2, 0.0);
    kind.rise_permille = rise_permille;
    kind.fall_permille = 100;
    kind.need_decay[NeedId::Hygiene.index()] = kind_hygiene;
    pack.illness = IllnessTable {
        roll_minute: pack.illness.roll_minute,
        kinds: vec![kind.clone()],
        sick_day_score_share: 0.5,
    };
    (Box::leak(Box::new(pack)), kind)
}

/// A person standing at the shipped shower with nowhere left to walk, so
/// the next tick starts the use, with hygiene at `hygiene` and every other
/// need at 50; and the shower's action.
fn about_to_shower(pack: &'static ContentPack, hygiene: f32) -> (Sim, Entity) {
    let mut sim = Sim::new_with_lot(8, 8);
    sim.world_mut().insert_resource(Content(pack));
    let object = sim.spawn_object(Position { x: 2.0, y: 2.0 }, pack.find("shower").unwrap());
    let id = sim
        .world_mut()
        .resource_mut::<terri_core::SimIdAllocator>()
        .issue();
    let mut needs = Needs::all_at(50.);
    needs.set(NeedId::Hygiene, hygiene);
    let person = sim
        .world_mut()
        .spawn((
            Agent,
            id,
            Position { x: 2.0, y: 3.0 },
            needs,
            Target {
                object,
                interaction: 0,
            },
            Path {
                steps: vec![],
                cursor: 0,
            },
        ))
        .id();
    (sim, person)
}

/// The shower's hygiene rate per tick for a person with no personality.
fn shower_rate(pack: &ContentPack) -> f32 {
    let act = &pack.object(pack.find("shower").unwrap()).interactions[0];
    let delta = act
        .advertises
        .iter()
        .find(|(need, _)| usize::from(*need) == NeedId::Hygiene.index())
        .unwrap()
        .1;
    crate::need_interactions::physical::ordinary_rate(delta, 1.0, 1.0, 1.0, act.duration_ticks)
}

/// Review focus 3: a shower started at the beginning of a rise, so severity
/// moves on every tick of it, ends on the tick hygiene reaches exactly 100,
/// and lasts exactly as long as it was planned to. The early end at full
/// would hide a wrong planned length, so the length and every tick's value
/// are asserted, not only the end.
///
/// The values are chosen so the plan is on a knife edge: from hygiene 20.57,
/// with a hygiene drain of 1.3 and a peak multiplier of 8, the shower fills
/// on its last tick by less than the extra drain of reading each minute's
/// severity a minute late, and by less than the illness's whole extra drain.
/// A plan that drops the scale, or reads it a minute late, gets a different
/// length (found by scanning starting levels; the window runs from about
/// 20.43 to 20.70).
#[test]
fn a_shower_during_the_rise_ends_at_exactly_full() {
    // A one-day course rising over 36 minutes: severity is elapsed / 36,
    // and the shower ends inside the rise.
    let (pack, _) = shipped_with(8.0, 25);
    let rise = 36u64;
    let start = 20.57f32;
    let (mut sim, person) = about_to_shower(pack, start);
    let mut personality = Personality::neutral();
    personality.drain[NeedId::Hygiene.index()] = 1.3;
    sim.world_mut().entity_mut(person).insert(personality);
    let arrival = sim.world().resource::<SimClock>().tick + 1;
    let id = *sim.world().get::<SimId>(person).unwrap();
    super::start(sim.world_mut(), id, 2, arrival, 1);
    let drain = pack.decay_per_tick[NeedId::Hygiene.index()] * 1.3;
    let rate = shower_rate(pack);
    // Hand-computed. The arrival minute's drain runs before the person
    // arrives, at severity 0; the arrival tick then delivers, and every later
    // tick drains at the scale of its own minute and then delivers.
    let mut expected = Vec::new();
    let mut level = start - drain;
    for k in 1u64.. {
        if k > 1 {
            let elapsed = k - 1;
            let s = (elapsed as f64 / rise as f64) as f32;
            level = (level - drain * (1.0 + s * (8.0 - 1.0))).max(0.0);
        }
        level = (level + rate).min(NEED_MAX);
        expected.push(level.to_bits());
        if level >= NEED_MAX {
            break;
        }
        assert!(k < rise, "the shower must end within the rise");
    }
    let mut seen = Vec::new();
    let mut planned = None;
    let mut present = 0u32;
    for _ in 0..400 {
        sim.tick();
        let Some(eating) = sim.world().get::<Eating>(person) else {
            if planned.is_some() {
                break;
            }
            continue;
        };
        planned.get_or_insert(eating.remaining_ticks);
        present += 1;
        seen.push(
            sim.world()
                .get::<Needs>(person)
                .unwrap()
                .get(NeedId::Hygiene)
                .to_bits(),
        );
    }
    // The last value seen while showering is the tick before the use ends;
    // the final tick's value is read after it.
    let hygiene = sim
        .world()
        .get::<Needs>(person)
        .unwrap()
        .get(NeedId::Hygiene);
    seen.push(hygiene.to_bits());
    // The use is present for its planned ticks and ends on the next one,
    // as for a well housemate.
    assert_eq!(planned, Some(present), "planned against actual length");
    assert_eq!(seen.len(), expected.len(), "hand-computed length");
    assert_eq!(seen, expected, "hygiene bits on every tick");
    assert_eq!(hygiene, NEED_MAX);
    assert!(f32::from_bits(expected[expected.len() - 2]) < NEED_MAX);
}

#[test]
fn a_shower_that_an_ill_drain_outpaces_keeps_its_drawn_length() {
    let base = terri_data::pack();
    let drain = base.decay_per_tick[NeedId::Hygiene.index()];
    let rate = shower_rate(base);
    assert!(rate > drain, "the shower outpaces a well drain");
    // At the peak the drain is twice the delivery.
    let (pack, _) = shipped_with(2.0 * rate / drain, 1);
    let (mut sim, person) = about_to_shower(pack, 20.0);
    let id = *sim.world().get::<SimId>(person).unwrap();
    super::start(sim.world_mut(), id, 2, 0, 2);
    sim.world_mut().resource_mut::<SimClock>().tick = DAY;
    let act = &pack.object(pack.find("shower").unwrap()).interactions[0];
    let needs = *sim.world().get::<Needs>(person).unwrap();
    let course = super::effects::drain_course(pack, sim.world().resource::<Illnesses>(), id);
    assert_eq!(
        crate::need_interactions::fill::fill_ticks(pack, act, &needs, None, 1.0, &course, DAY + 1),
        None
    );
    sim.tick();
    let length = sim
        .world()
        .get::<Eating>(person)
        .expect("showering")
        .remaining_ticks;
    let tuning = &pack.tuning;
    let d = act.duration_ticks as f32;
    let shortest =
        ((d * (1.0 - tuning.duration_variance)).round() as u32).max(tuning.min_interaction_ticks);
    let longest = (d * (1.0 + tuning.duration_variance)).round() as u32;
    assert!(
        (shortest..=longest).contains(&length),
        "{length} is not a drawn length from {shortest} to {longest}"
    );
    assert_ne!(length, tuning.need_fill_max_ticks);
}

#[test]
fn each_forecast_includes_the_scale_of_its_minute() {
    let (sim, _, id) = at_peak(ill_flu());
    let pack = sim.world().resource::<Content>().0;
    let scale = effects(pack, sim.world().resource::<Illnesses>(), id, 5 * DAY).need;
    assert_ne!(scale, WELL);
    let mut personality = Personality::neutral();
    personality.drain = [0.8, 1.1, 0.9, 1.3, 0.7, 1.2, 1.05];
    let needs = Needs::all_at(60.0);
    let decayed = after_decay(pack, &needs, &personality, &scale, 37);
    for need in NeedId::ALL {
        let i = need.index();
        let expected = 60.0 - pack.decay_per_tick[i] * personality.drain[i] * 37.0 * scale[i];
        assert_eq!(decayed.get(need), expected, "after_decay {need:?}");
    }
    for asleep in [false, true] {
        let outcome = predict_phases(
            pack,
            &needs,
            &personality,
            &scale,
            &[Phase::Active {
                ticks: 41,
                effects: [0.0; terri_core::NEED_COUNT],
                action: None,
                asleep,
            }],
        );
        let sleep = if asleep {
            pack.tuning.asleep_decay_scale
        } else {
            1.0
        };
        for need in NeedId::ALL {
            let i = need.index();
            let decay = pack.decay_per_tick[i] * personality.drain[i] * sleep * scale[i];
            let expected = (60.0 - decay * 41.0).max(0.0) - 60.0;
            assert!(
                (outcome.net_change[i] - expected).abs() < 1e-4,
                "predict_phases {need:?} asleep {asleep}: {} against {expected}",
                outcome.net_change[i]
            );
        }
    }
    let mut low = Needs::all_at(60.0);
    low.set(NeedId::Energy, 4.0);
    let penalty = |scale: &super::effects::NeedScale| {
        crate::systems::autonomy::survival_penalty(
            pack,
            &low,
            &personality,
            scale,
            128,
            &[],
            25,
            7.5,
            false,
            30,
            true,
            false,
            4,
        )
    };
    // Hand-computed for energy only, the one need below critical.
    let tuning = &pack.tuning;
    let decay = pack.decay_per_tick[1] * personality.drain[1] * scale[1];
    let remaining = 4.0 / decay + tuning.death_after_ticks.saturating_sub(30).max(1) as f32;
    let instinct = crate::systems::autonomy::preservation_multiplier(tuning, 128);
    let time = 25.0 * (1.0 + tuning.duration_variance) + 7.5 * 4.0;
    let urgency = 1.0 - 4.0 / tuning.mood_critical_need_level;
    let expected = tuning.survival_risk_penalty * instinct * instinct * urgency * time / remaining;
    assert!((penalty(&scale) - expected).abs() < 1e-5);
    assert!(penalty(&scale) > penalty(&WELL));
}

/// A pack with one bed whose sleep restores energy, a television that keeps
/// a rested housemate busy, and `kind`.
fn bed_world(kind: IllnessKind, ill: bool) -> (Sim, Entity) {
    let sleep_tag = terri_data::pack().sleep_tag.clone();
    let mut sleep = crate::test_content::interaction("sleep", &[(NeedId::Energy, 70.0)], 420);
    sleep.tags = vec![sleep_tag];
    let watch = crate::test_content::interaction("watch", &[(NeedId::Fun, 40.0)], 60);
    let mut pack = crate::test_content::pack(vec![
        crate::test_content::object_offering("bed", vec![sleep]),
        crate::test_content::object_offering("tv", vec![watch]),
    ])
    .clone();
    pack.illness = IllnessTable {
        roll_minute: 1380,
        kinds: vec![kind],
        sick_day_score_share: 0.5,
    };
    // No exploration and a cold choice, so the bed is chosen when it
    // outscores the television, not by a random draw both worlds share.
    pack.tuning.choice_exploration = 0.0;
    pack.tuning.choice_comfort_exploration = 0.0;
    pack.tuning.choice_temperature = 0.01;
    pack.tuning.choice_comfort_temperature = 0.01;
    let pack: &'static ContentPack = Box::leak(Box::new(pack));
    let mut sim = crate::test_content::sim_with(12, 6, pack);
    sim.spawn_object(Position { x: 9.0, y: 2.0 }, terri_data::ObjectDefId(0));
    sim.spawn_object(Position { x: 5.0, y: 4.0 }, terri_data::ObjectDefId(1));
    let person = sim.spawn_agent(Position { x: 2.0, y: 2.0 }, 100.0);
    let mut needs = Needs::all_at(100.0);
    needs.set(NeedId::Energy, 100.0);
    sim.world_mut().entity_mut(person).insert(needs);
    if ill {
        let id = *sim.world().get::<SimId>(person).unwrap();
        super::start(sim.world_mut(), id, 2, 0, 10);
    }
    // 08:00 on day 3, at the flu's peak, so the day's drain decides when
    // they go to bed, not the night.
    sim.world_mut().resource_mut::<SimClock>().tick = 3 * DAY + 8 * 60;
    (sim, person)
}

fn first_sleep(sim: &mut Sim, person: Entity) -> u64 {
    for _ in 0..3_000 {
        sim.tick();
        if sim
            .world()
            .get::<Eating>(person)
            .is_some_and(|eating| eating.object == terri_data::ObjectDefId(0))
        {
            return sim.world().resource::<SimClock>().tick;
        }
    }
    panic!("never slept");
}

#[test]
fn a_faster_energy_drain_brings_bedtime_forward() {
    let mut kind = super::tests::kind(2, 7, 14, 0.0);
    kind.need_decay[NeedId::Energy.index()] = 2.0;
    let (mut well, well_person) = bed_world(kind.clone(), false);
    let (mut ill, ill_person) = bed_world(kind, true);
    let well_at = first_sleep(&mut well, well_person);
    let ill_at = first_sleep(&mut ill, ill_person);
    assert!(ill_at < well_at, "ill {ill_at}, well {well_at}");
    // At equal energy the bed scores the same for both: illness changes how
    // fast energy falls, not how the bed is weighed.
    let pack = ill.world().resource::<Content>().0;
    let bed = &pack.objects[0].interactions[0];
    let ill_effects = effects(
        pack,
        ill.world().resource::<Illnesses>(),
        *ill.world().get::<SimId>(ill_person).unwrap(),
        ill.world().resource::<SimClock>().tick,
    );
    assert!(!ill_effects.is_well());
    assert_eq!(ill_effects.activity(&bed.tags), 1.0);
    let mut needs = Needs::all_at(100.0);
    needs.set(NeedId::Energy, 30.0);
    let score = |sim: &Sim| {
        crate::systems::autonomy::need_score(
            &needs,
            NeedId::Energy,
            70.0,
            420,
            7.0,
            128,
            &sim.world().resource::<Content>().0.tuning,
            4,
        )
    };
    assert_eq!(score(&ill), score(&well));
}

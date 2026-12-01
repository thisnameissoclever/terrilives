//! Physical need outcomes and bounded exploration while needs are critical.
use terri_core::{NeedId, Needs, Personality, NEED_COUNT};
#[cfg(test)]
use terri_data::CompiledInteraction;
use terri_data::{AutonomyTuning, ContentPack};
mod forecast;
pub(crate) use forecast::{after_decay, object_outcome, predict_phases, travel_ticks, Phase};

#[derive(Clone, Debug, Default)]
pub struct NeedOutcome {
    pub net_change: [f32; NEED_COUNT],
    pub first_relief_ticks: [Option<u32>; NEED_COUNT],
    pub completion_ticks: u32,
}

pub fn critical_relief_mask(needs: &Needs, outcome: &NeedOutcome, threshold: f32) -> u8 {
    NeedId::ALL.into_iter().fold(0, |mask, need| {
        if needs.get(need) <= threshold && outcome.net_change[need.index()] > 0. {
            mask | (1 << need.index())
        } else {
            mask
        }
    })
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn predict(
    pack: &ContentPack,
    needs: &Needs,
    personality: &Personality,
    effects: &[(u8, f32)],
    action: Option<&CompiledInteraction>,
    duration: u32,
    distance: f32,
    wait: u32,
    asleep: bool,
    terminal: bool,
) -> NeedOutcome {
    use crate::need_interactions::physical;
    let pace = pack.tuning.walk_ticks_per_tile;
    let mut phases = vec![Phase::Decay(
        travel_ticks(distance, pace).saturating_add(wait),
    )];
    if terminal {
        phases.push(Phase::Active {
            ticks: duration,
            effects: [0.; NEED_COUNT],
            action: None,
            asleep,
        });
        phases.push(Phase::Payment(physical::terminal_effects(
            effects,
            personality,
        )));
    } else {
        phases.push(Phase::Active {
            ticks: duration,
            effects: physical::ordinary_effects(effects, personality, 1., duration),
            action,
            asleep,
        });
    }
    predict_phases(
        pack,
        needs,
        personality,
        &crate::illness::effects::WELL,
        &phases,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn recipe_outcome(
    pack: &ContentPack,
    needs: &Needs,
    personality: &Personality,
    scale: &crate::illness::effects::NeedScale,
    effects: &[(u8, f32)],
    duration: u32,
    distance: f32,
    ticks_per_tile: u32,
) -> NeedOutcome {
    predict_phases(
        pack,
        needs,
        personality,
        scale,
        &[
            Phase::Decay(travel_ticks(distance, ticks_per_tile)),
            Phase::Decay(duration),
            Phase::Payment(crate::need_interactions::physical::terminal_effects(
                effects,
                personality,
            )),
        ],
    )
}

/// The most the unrelated choices may take: `autonomy`'s cap, or while a
/// housemate is late for work ([WL-ramp]) a cap that falls in a straight
/// line with the lateness from that cap to `1 - remedy_share`, and never
/// rises. Without lateness it is exactly the autonomy cap.
fn unrelated_cap(autonomy_cap: f32, lateness: Option<crate::lateness::Lateness>) -> f64 {
    let cap = f64::from(autonomy_cap);
    let Some(late) = lateness else {
        return cap;
    };
    let floor = (1. - f64::from(late.remedy_share)).min(cap);
    cap - (cap - floor) * f64::from(late.progress.clamp(0., 1.))
}

/// `lateness` is `Some` while a housemate is late for work because of a
/// critical Hunger or Energy; see `crate::lateness`.
#[allow(clippy::too_many_arguments)]
pub fn critical_choice_probabilities<K: Eq + Copy>(
    rows: &[(K, u32, f32)],
    risks: &[f32],
    outcomes: &[NeedOutcome],
    needs: &Needs,
    threshold: f32,
    policy: Option<AutonomyTuning>,
    temperature: f32,
    exploration: f32,
    floor: f32,
    lateness: Option<crate::lateness::Lateness>,
) -> Vec<f64> {
    let ordinary =
        || super::autonomy::grouped_probabilities(rows, risks, temperature, exploration, floor);
    let critical = NeedId::ALL
        .iter()
        .filter(|n| needs.get(**n) <= threshold)
        .count();
    let Some(policy) = policy.filter(|_| critical > 0) else {
        return ordinary();
    };
    assert_eq!(rows.len(), outcomes.len());
    // While a housemate is late for work only the relief of a counted need
    // is a remedy; relief of another critical need is an unrelated choice.
    let counted = lateness.map_or(u8::MAX, |late| late.counted);
    let (helpful, other): (Vec<usize>, Vec<usize>) = (0..rows.len())
        .partition(|i| critical_relief_mask(needs, &outcomes[*i], threshold) & counted != 0);
    if helpful.is_empty() || other.is_empty() {
        return ordinary();
    }
    let best = |indices: &[usize]| {
        indices
            .iter()
            .map(|i| rows[*i].2)
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let risk = |indices: &[usize]| {
        indices
            .iter()
            .map(|i| risks[*i])
            .fold(f32::INFINITY, f32::min)
    };
    let weights = super::autonomy::probabilities(
        &[best(&helpful), best(&other)],
        &[risk(&helpful), risk(&other)],
        temperature,
        exploration,
        floor,
    );
    let unrelated = weights[1].min(unrelated_cap(
        if critical > 1 {
            policy.unrelated_multiple
        } else {
            policy.unrelated_single
        },
        lateness,
    ));
    let mut result = vec![0.; rows.len()];
    for (indices, total) in [(&helpful, 1. - unrelated), (&other, unrelated)] {
        let subset: Vec<_> = indices.iter().map(|i| rows[*i]).collect();
        let subset_risks: Vec<_> = indices.iter().map(|i| risks[*i]).collect();
        let probabilities = super::autonomy::grouped_probabilities(
            &subset,
            &subset_risks,
            temperature,
            exploration,
            floor,
        );
        for (i, p) in indices.iter().zip(probabilities) {
            result[*i] = total * p;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `one_critical_need`'s distribution with no lateness, as main
    /// computed it before issue 309.
    const PINNED_TODAY: [f64; 3] = [
        0.9499999992549419,
        0.00012499999906867738,
        0.049875000745989384,
    ];
    #[test]
    fn review_physical_terminal_reward_arrives_after_work_has_clamped_hunger_at_zero() {
        let pack = terri_data::pack();
        let mut needs = Needs::all_at(60.);
        // Ten, not twenty: after issue 315 the 600 ticks of work drain
        // 18.6 hunger, so only a start below that is clamped at zero.
        needs.set(NeedId::Hunger, 10.);
        let predicted = predict(
            pack,
            &needs,
            &Personality::neutral(),
            &[(0, 21.)],
            None,
            600,
            0.,
            0,
            false,
            true,
        );
        let mut executed = needs;
        for _ in 0..600 {
            executed.drain(NeedId::Hunger, pack.decay_per_tick[0]);
        }
        assert_eq!(executed.get(NeedId::Hunger), 0.);
        executed.fill(NeedId::Hunger, 21.);
        assert!((predicted.net_change[0] - (executed.get(NeedId::Hunger) - 10.)).abs() < 0.0001);
        assert_eq!(predicted.first_relief_ticks[0], Some(600));
    }
    #[test]
    fn unrelated_mass_is_bounded_without_erasing_random_choices() {
        let rows = [(0, 0, 0.01), (1, 0, 10.), (2, 0, 20.)];
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Hunger, 10.);
        needs.set(NeedId::Social, 10.);
        let mut outcome = NeedOutcome::default();
        outcome.net_change[NeedId::Hunger.index()] = 20.;
        let outcomes = [outcome, NeedOutcome::default(), NeedOutcome::default()];
        let p = critical_choice_probabilities(
            &rows,
            &[0.; 3],
            &outcomes,
            &needs,
            20.,
            Some(AutonomyTuning::default()),
            0.06,
            0.005,
            1e-9,
            None,
        );
        assert!((p.iter().sum::<f64>() - 1.).abs() < 1e-12);
        assert!((p[0] - 0.99).abs() < 1e-8);
        assert!(p[1] > 0. && p[2] > 0. && p[1] + p[2] <= 0.010000001);
    }
    #[test]
    fn washing_at_the_cap_is_not_relief_and_food_waits_until_completion() {
        let pack = terri_data::pack();
        let a = &pack.object(pack.find("sink").unwrap()).interactions[0];
        let mut n = Needs::all_at(60.);
        n.set(NeedId::Hygiene, 40.);
        n.set(NeedId::Hunger, 10.);
        let hands = predict(
            pack,
            &n,
            &Personality::neutral(),
            &a.advertises,
            Some(a),
            a.duration_ticks,
            0.,
            0,
            false,
            false,
        );
        assert!(hands.net_change[NeedId::Hygiene.index()] <= 0.);
        assert_eq!(critical_relief_mask(&n, &hands, 20.), 0);
        let food = predict(
            pack,
            &n,
            &Personality::neutral(),
            &[(0, 40.)],
            None,
            85,
            1.,
            10,
            false,
            true,
        );
        assert_eq!(food.first_relief_ticks[0], Some(99));
        assert!(food.net_change[0] > 30. && food.net_change[0] < 40.);
        n.set(NeedId::Hygiene, 10.);
        let hands = predict(
            pack,
            &n,
            &Personality::neutral(),
            &a.advertises,
            Some(a),
            a.duration_ticks,
            0.,
            0,
            false,
            false,
        );
        assert!(hands.net_change[NeedId::Hygiene.index()] > 0.);
    }
    #[test]
    fn a_duplicate_action_does_not_multiply_a_targets_chance() {
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Fun, 10.);
        let mut out = NeedOutcome::default();
        out.net_change[NeedId::Fun.index()] = 20.;
        let run = |rows: &[(u8, u32, f32)], o: &[NeedOutcome]| {
            critical_choice_probabilities(
                rows,
                &vec![0.; rows.len()],
                o,
                &needs,
                20.,
                Some(AutonomyTuning::default()),
                0.06,
                0.005,
                1e-9,
                None,
            )
        };
        let a = run(
            &[(0, 0, 0.1), (1, 0, 0.2)],
            &[out.clone(), NeedOutcome::default()],
        );
        let b = run(
            &[(0, 0, 0.1), (0, 1, 0.1), (1, 0, 0.2)],
            &[out.clone(), out, NeedOutcome::default()],
        );
        assert!((a[0] - b[0] - b[1]).abs() < 1e-12);
    }
    #[test]
    fn critical_boundary_and_unavailable_relief_preserve_the_ordinary_distribution() {
        let rows = [(0, 0, 0.01), (1, 0, 100.)];
        let risks = [0.; 2];
        let mut helpful = NeedOutcome::default();
        helpful.net_change[NeedId::Hunger.index()] = 1.;
        let outcomes = [helpful, NeedOutcome::default()];
        let mut needs = Needs::all_at(60.);
        let policy = Some(AutonomyTuning::default());
        let ordinary =
            super::super::autonomy::grouped_probabilities(&rows, &risks, 0.06, 0.005, 1e-9);
        let evaluate = |needs: &Needs, outcomes: &[NeedOutcome]| {
            critical_choice_probabilities(
                &rows, &risks, outcomes, needs, 20., policy, 0.06, 0.005, 1e-9, None,
            )
        };
        needs.set(NeedId::Hunger, f32::from_bits(20f32.to_bits() + 1));
        assert_eq!(evaluate(&needs, &outcomes), ordinary);
        needs.set(NeedId::Hunger, 20.);
        let single = evaluate(&needs, &outcomes);
        assert!(single[1] <= 0.050000001);
        assert_eq!(
            evaluate(&needs, &[NeedOutcome::default(), NeedOutcome::default()]),
            ordinary
        );
        needs.set(NeedId::Social, 20.);
        let multiple = evaluate(&needs, &outcomes);
        assert!(multiple[0] >= single[0], "Another critical need with unchanged attainable effects and utilities cannot reduce the existing remedy's chance");
        assert!(multiple[1] > 0. && multiple[1] <= 0.010000001);
    }

    // Issue 309 ([WL-ramp] in `docs/specs/2026-11-16-work-lateness.md`).
    fn late(progress: f32) -> Option<crate::lateness::Lateness> {
        Some(crate::lateness::Lateness {
            progress,
            counted: crate::lateness::counted_mask(),
            remedy_share: 0.99,
        })
    }
    fn relieving(need: NeedId) -> NeedOutcome {
        let mut outcome = NeedOutcome::default();
        outcome.net_change[need.index()] = 20.;
        outcome
    }
    fn evaluate_late(
        rows: &[(u8, u32, f32)],
        outcomes: &[NeedOutcome],
        needs: &Needs,
        lateness: Option<crate::lateness::Lateness>,
    ) -> Vec<f64> {
        critical_choice_probabilities(
            rows,
            &vec![0.; rows.len()],
            outcomes,
            needs,
            20.,
            Some(AutonomyTuning::default()),
            0.06,
            0.005,
            1e-9,
            lateness,
        )
    }
    /// One critical need and a remedy that scores far below an unrelated
    /// choice, so the cap on unrelated choices is what binds.
    fn one_critical_need() -> (Needs, [(u8, u32, f32); 3], [NeedOutcome; 3]) {
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Hunger, 10.);
        (
            needs,
            [(0, 0, 0.01), (1, 0, 10.), (2, 0, 20.)],
            [
                relieving(NeedId::Hunger),
                NeedOutcome::default(),
                NeedOutcome::default(),
            ],
        )
    }
    #[test]
    fn the_remedy_share_ramps_from_the_autonomy_cap_to_the_lateness_share() {
        let (needs, rows, outcomes) = one_critical_need();
        let today = evaluate_late(&rows, &outcomes, &needs, None);
        assert!((today[0] - 0.95).abs() < 1e-7, "today's cap: {today:?}");
        for (progress, share) in [(0.0, 0.95), (0.5, 0.97), (1.0, 0.99)] {
            let p = evaluate_late(&rows, &outcomes, &needs, late(progress));
            assert!((p.iter().sum::<f64>() - 1.).abs() < 1e-12);
            assert!(
                (p[0] - share).abs() < 1e-6,
                "progress {progress}: remedy {} should be {share}",
                p[0]
            );
            assert!(
                p[1] > 0. && p[2] > 0.,
                "99 percent is a ceiling, not 100: {p:?}"
            );
        }
        // The ramp is clamped: progress past the end holds the maximum and
        // progress before the start holds today's cap.
        let beyond = evaluate_late(&rows, &outcomes, &needs, late(2.0));
        assert!((beyond[0] - 0.99).abs() < 1e-6, "{beyond:?}");
        let before = evaluate_late(&rows, &outcomes, &needs, late(-1.0));
        assert!((before[0] - 0.95).abs() < 1e-6, "{before:?}");
        // Ramping never lowers the share.
        let mut last = 0.;
        for step in 0..=10 {
            let p = evaluate_late(&rows, &outcomes, &needs, late(step as f32 / 10.));
            assert!(p[0] >= last, "step {step}");
            last = p[0];
        }
    }
    #[test]
    fn without_lateness_the_choice_probabilities_are_exactly_todays() {
        let (needs, rows, outcomes) = one_critical_need();
        let none = evaluate_late(&rows, &outcomes, &needs, None);
        // The vector the function returned before issue 309.
        assert_eq!(none, PINNED_TODAY.to_vec());
    }
    /// The ramp lowers the unrelated cap and never raises it: with two
    /// critical needs the cap is already 0.01, so even a remedy share below
    /// 0.99 (which the compiler refuses for shipped content) leaves it there.
    #[test]
    fn the_ramp_never_raises_the_unrelated_cap() {
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Hunger, 10.);
        needs.set(NeedId::Energy, 10.);
        let rows = [(0, 0, 0.01), (1, 0, 10.)];
        let outcomes = [relieving(NeedId::Hunger), NeedOutcome::default()];
        let mut lateness = late(1.0).unwrap();
        lateness.remedy_share = 0.9;
        let p = evaluate_late(&rows, &outcomes, &needs, Some(lateness));
        let today = evaluate_late(&rows, &outcomes, &needs, None);
        assert_eq!(p, today, "a share under today's cap changes nothing: {p:?}");
        assert!(p[0] >= 0.99 - 1e-6);
    }
    #[test]
    fn relief_of_an_uncounted_critical_need_is_unrelated_while_late() {
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Hunger, 10.);
        needs.set(NeedId::Fun, 10.);
        let rows = [(0, 0, 1.), (1, 0, 10.), (2, 0, 1.)];
        let outcomes = [
            relieving(NeedId::Fun),
            NeedOutcome::default(),
            relieving(NeedId::Hunger),
        ];
        // Not late: Fun's relief is a remedy like Hunger's.
        let usual = evaluate_late(&rows, &outcomes, &needs, None);
        assert!(usual[0] > 0.4 && usual[2] > 0.4, "{usual:?}");
        // Late: only Hunger's relief counts.
        let p = evaluate_late(&rows, &outcomes, &needs, late(1.0));
        assert!((p[2] - 0.99).abs() < 1e-6, "{p:?}");
        assert!(p[0] > 0. && p[0] < 0.01, "{p:?}");
    }
    /// Hunger and Bladder both critical (so the cap is the multiple one):
    /// while late only the relief of Hunger is a remedy and the relief of
    /// Bladder is an unrelated choice, as [WL-ramp] says. Not late, both are
    /// remedies.
    #[test]
    fn with_hunger_and_bladder_critical_only_hungers_relief_is_a_remedy_while_late() {
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Hunger, 10.);
        needs.set(NeedId::Bladder, 10.);
        let rows = [(0, 0, 1.), (1, 0, 10.), (2, 0, 1.)];
        let outcomes = [
            relieving(NeedId::Bladder),
            NeedOutcome::default(),
            relieving(NeedId::Hunger),
        ];
        let usual = evaluate_late(&rows, &outcomes, &needs, None);
        assert!(usual[0] > 0.4 && usual[2] > 0.4, "{usual:?}");
        let p = evaluate_late(&rows, &outcomes, &needs, late(0.0));
        assert!((p[2] - 0.99).abs() < 1e-6, "{p:?}");
        assert!(p[0] > 0. && p[0] < 0.01, "{p:?}");
        assert!(p[1] > 0., "wandering stays possible: {p:?}");
    }
    #[test]
    fn a_late_housemate_with_no_counted_remedy_gets_the_ordinary_distribution() {
        let mut needs = Needs::all_at(60.);
        needs.set(NeedId::Hunger, 10.);
        needs.set(NeedId::Fun, 10.);
        let rows = [(0, 0, 1.), (1, 0, 10.)];
        let outcomes = [relieving(NeedId::Fun), NeedOutcome::default()];
        let ordinary =
            super::super::autonomy::grouped_probabilities(&rows, &[0.; 2], 0.06, 0.005, 1e-9);
        assert_eq!(evaluate_late(&rows, &outcomes, &needs, late(1.0)), ordinary);
        assert_ne!(evaluate_late(&rows, &outcomes, &needs, None), ordinary);
    }
}

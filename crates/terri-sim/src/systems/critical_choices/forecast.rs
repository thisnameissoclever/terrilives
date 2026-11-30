use super::NeedOutcome;
use crate::illness::effects::NeedScale;
use crate::need_interactions::physical::Effects;
use terri_core::{NeedId, Needs, Personality};
use terri_data::{CompiledInteraction, ContentPack};

pub(crate) enum Phase<'a> {
    Decay(u32),
    Active {
        ticks: u32,
        effects: Effects,
        action: Option<&'a CompiledInteraction>,
        asleep: bool,
    },
    Payment(Effects),
}

/// The whole minutes a walk of `distance` tiles takes at `ticks_per_tile`
/// minutes a tile.
pub(crate) fn travel_ticks(distance: f32, ticks_per_tile: u32) -> u32 {
    (distance * ticks_per_tile as f32).ceil() as u32
}

/// The needs a person has after `ticks` of drain and no delivery: what they
/// arrive at a fixture with after traveling to it. `scale` is their illness
/// drain scale in the minute of the forecast, the last factor.
pub(crate) fn after_decay(
    pack: &ContentPack,
    needs: &Needs,
    personality: &Personality,
    scale: &NeedScale,
    ticks: u32,
) -> Needs {
    let mut values = *needs;
    for need in NeedId::ALL {
        values.drain(
            need,
            pack.decay_per_tick[need.index()]
                * personality.drain[need.index()]
                * ticks as f32
                * scale[need.index()],
        );
    }
    values
}

/// The forecast of using one object action after `travel` ticks of walking:
/// the walk, then the use. A toilet, shower or bath is planned at the length
/// that fills its need for this person, the length play will give it, so the
/// forecast and the delivery agree (issue 315); any other action is planned
/// at its authored duration.
#[allow(clippy::too_many_arguments)]
pub(crate) fn object_outcome(
    pack: &ContentPack,
    needs: &Needs,
    personality: &Personality,
    scale: &NeedScale,
    action: &CompiledInteraction,
    effects: Effects,
    travel: u32,
    asleep: bool,
) -> NeedOutcome {
    let ticks = crate::need_interactions::fill::planned_ticks_after(
        pack,
        action,
        needs,
        personality,
        scale,
        travel,
    );
    predict_phases(
        pack,
        needs,
        personality,
        scale,
        &[
            Phase::Decay(travel),
            Phase::Active {
                ticks,
                effects,
                action: Some(action),
                asleep,
            },
        ],
    )
}

/// Fold constant phases with the same drain-before-payment and meter bounds as play.
/// `scale` is the person's illness drain scale in the minute of the forecast.
pub(crate) fn predict_phases(
    pack: &ContentPack,
    needs: &Needs,
    personality: &Personality,
    scale: &NeedScale,
    phases: &[Phase<'_>],
) -> NeedOutcome {
    let mut values = *needs;
    let mut outcome = NeedOutcome::default();
    let mut elapsed = 0u32;
    for phase in phases {
        match phase {
            Phase::Decay(ticks) => {
                values = after_decay(pack, &values, personality, scale, *ticks);
                elapsed = elapsed.saturating_add(*ticks);
            }
            Phase::Payment(effects) => {
                for need in NeedId::ALL {
                    let index = need.index();
                    if effects[index] > 0. && outcome.first_relief_ticks[index].is_none() {
                        outcome.first_relief_ticks[index] = Some(elapsed);
                    }
                    values.fill(need, effects[index]);
                }
            }
            Phase::Active {
                ticks,
                effects,
                action,
                asleep,
            } => {
                for need in NeedId::ALL {
                    let index = need.index();
                    let decay = pack.decay_per_tick[index]
                        * personality.drain[index]
                        * if *asleep {
                            pack.tuning.asleep_decay_scale
                        } else {
                            1.
                        }
                        * scale[index];
                    let cap = action.and_then(|a| {
                        crate::need_interactions::restoration_ceiling(pack, a, index as u8)
                    });
                    values.set(
                        need,
                        continuous_end(values.get(need), decay, effects[index], *ticks, cap),
                    );
                    if *ticks > 0
                        && effects[index] > 0.
                        && outcome.first_relief_ticks[index].is_none()
                    {
                        outcome.first_relief_ticks[index] = Some(elapsed.saturating_add(1));
                    }
                }
                elapsed = elapsed.saturating_add(*ticks);
            }
        }
    }
    outcome.completion_ticks = elapsed;
    for need in NeedId::ALL {
        let index = need.index();
        outcome.net_change[index] = values.get(need) - needs.get(need);
        if outcome.net_change[index] <= 0. {
            outcome.first_relief_ticks[index] = None;
        }
    }
    outcome
}

/// Constant rates need no per-tick simulation or unbounded candidate work.
fn continuous_end(mut value: f32, decay: f32, rate: f32, mut ticks: u32, cap: Option<f32>) -> f32 {
    if ticks == 0 {
        return value;
    }
    if rate <= 0. {
        return (value + (rate - decay) * ticks as f32).clamp(0., 100.);
    }
    if let Some(ceiling) = cap.filter(|ceiling| value > *ceiling) {
        if decay == 0. {
            return value;
        }
        let no_payment = (((value - ceiling) / decay).floor() as u32).min(ticks);
        value = (value - decay * no_payment as f32).max(0.);
        ticks -= no_payment;
        if ticks == 0 {
            return value;
        }
        value = (value - decay).max(0.);
        value += rate.min((ceiling - value).max(0.));
        ticks -= 1;
        if ticks == 0 {
            return value;
        }
    }
    let net = rate - decay;
    let after_floor = rate + (ticks - 1) as f32 * net.max(0.);
    (value + net * ticks as f32)
        .max(after_floor)
        .min(cap.unwrap_or(100.))
        .clamp(0., 100.)
}

#[cfg(test)]
mod tests {
    use super::continuous_end;

    #[test]
    fn constant_phase_matches_tick_delivery_across_floor_and_restoration_ceiling() {
        for initial in [0., 10., 39., 40., 41., 80., 100.] {
            for decay in [0., 0.0625, 0.5, 2., 5.] {
                for rate in [-2.0f32, 0., 0.125, 1., 5.] {
                    for ticks in [0, 1, 2, 10, 100, 400] {
                        for cap in [None, Some(40.)] {
                            let mut actual: f32 = initial;
                            for _ in 0..ticks {
                                actual = (actual - decay).max(0.);
                                let payment = if rate > 0. {
                                    rate.min((cap.unwrap_or(100.) - actual).max(0.))
                                } else {
                                    rate
                                };
                                actual = (actual + payment).clamp(0., 100.);
                            }
                            let predicted = continuous_end(initial, decay, rate, ticks, cap);
                            assert!(
                                (predicted - actual).abs() < 0.001,
                                "initial={initial} decay={decay} rate={rate} ticks={ticks} cap={cap:?}: predicted={predicted}, actual={actual}"
                            );
                        }
                    }
                }
            }
        }
    }
}

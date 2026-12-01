//! What an illness does to mood and life satisfaction ([IL-mood] in
//! `docs/specs/2026-11-28-illness.md`).
//!
//! The ill housemate gets one row named for the illness, and every other
//! housemate who does not hate them gets one "Worried about {name}'s
//! {kind}" row, such as "Worried about Bill's cold".
//! Both are worked out when mood is read, like grief, with nothing stored.
use super::{severity, Illnesses};
use crate::activity_log::mood::CauseKind;
use crate::mood::{MoodSource, Moodlet};
use crate::Content;
use bevy_ecs::prelude::*;
use terri_core::{Agent, Relationships, SimClock, SimId, SimName};

/// One illness or concern row with what the Log and the admin panel say
/// about it.
pub(crate) struct Row {
    pub(crate) moodlet: Moodlet,
    pub(crate) source: MoodSource,
    pub(crate) cause: CauseKind,
    pub(crate) other: Option<SimId>,
}

/// How close `feeling` is, from just above the hatred cutoff (near 0) to the
/// warmest feeling (1), so every housemate who does not hate the ill one is
/// worried a little ([P5] in the slice 1 plan).
fn closeness(feeling: f32, cutoff: f32) -> f32 {
    ((feeling - cutoff) / (1.0 - cutoff)).clamp(0.0, 1.0)
}

/// The illness row for `subject`, then one concern row per other ill
/// housemate in `SimId` order.
pub(crate) fn rows(
    world: &World,
    subject: SimId,
    relationships: Option<&Relationships>,
) -> Vec<Row> {
    let Some(illnesses) = world.get_resource::<Illnesses>() else {
        return Vec::new();
    };
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let day_ticks = pack.tuning.day_ticks;
    let cutoff = pack.tuning.grief_hated_affinity;
    let mut out = Vec::new();
    for (sim, illness) in illnesses.rows() {
        let Some(kind) = pack.illness.kind(illness.kind) else {
            continue;
        };
        let level = severity(kind, illness, now, day_ticks);
        if sim == subject {
            out.push(Row {
                moodlet: Moodlet {
                    label: kind.mood_label.clone(),
                    score: -kind.mood_penalty * level,
                },
                source: MoodSource::Illness { kind: kind.code },
                cause: CauseKind::Illness,
                other: None,
            });
            continue;
        }
        let feeling = relationships.map_or(0.0, |known| known.feeling(sim));
        if feeling <= cutoff {
            continue;
        }
        let Some(name) = name_of(world, sim) else {
            continue;
        };
        let build_ticks = u64::from(kind.concern_build_days) * u64::from(day_ticks);
        let build = if build_ticks == 0 {
            1.0
        } else {
            (now.saturating_sub(illness.start) as f64 / build_ticks as f64).min(1.0) as f32
        };
        out.push(Row {
            moodlet: Moodlet {
                // No kind word is authored, so the kind label is lowercased:
                // "Worried about Bill's cold".
                label: format!("Worried about {name}'s {}", kind.label.to_lowercase()),
                score: -kind.concern_strength * closeness(feeling, cutoff) * level * build,
            },
            source: MoodSource::Concern { sim: sim.0 },
            cause: CauseKind::Concern,
            other: Some(sim),
        });
    }
    // The subject's own row first, whatever the ids.
    out.sort_by_key(|row| row.other.is_some());
    out
}

fn name_of(world: &World, sim: SimId) -> Option<String> {
    let mut query = world.try_query_filtered::<(&SimId, &SimName), With<Agent>>()?;
    query
        .iter(world)
        .find(|(id, _)| **id == sim)
        .map(|(_, name)| name.0.clone())
}

/// Each minute, an ill housemate loses `satisfaction_loss_per_day` times
/// severity, spread over the day ([IL-mood] item 5). Runs directly after
/// `mood::accrue_satisfaction`, so the limit of 100 cannot absorb the loss
/// within the minute.
pub(crate) fn bleed_satisfaction(world: &mut World) {
    let Some(illnesses) = world.get_resource::<Illnesses>() else {
        return;
    };
    if illnesses.rows().next().is_none() {
        return;
    }
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let day_ticks = pack.tuning.day_ticks;
    let losses: Vec<(SimId, f32)> = illnesses
        .rows()
        .filter_map(|(sim, illness)| {
            let kind = pack.illness.kind(illness.kind)?;
            let level = severity(kind, illness, now, day_ticks);
            Some((
                sim,
                kind.satisfaction_loss_per_day * level / day_ticks as f32,
            ))
        })
        .collect();
    let mut people: Vec<(SimId, Entity)> = world
        .query_filtered::<(&SimId, Entity), (With<Agent>, With<terri_core::Satisfaction>)>()
        .iter(world)
        .map(|(id, entity)| (*id, entity))
        .collect();
    people.sort_unstable();
    for (sim, loss) in losses {
        let Ok(at) = people.binary_search_by_key(&sim, |(id, _)| *id) else {
            continue;
        };
        if let Some(mut satisfaction) = world.get_mut::<terri_core::Satisfaction>(people[at].1) {
            satisfaction.add(-loss);
        }
    }
}

//! Schema 37: the common illness setting, the illness rows and a waiting
//! setting command (issue 380, [IL-save] in
//! `docs/specs/2026-11-28-illness.md`).
//!
//! A row naming a kind the current tuning no longer has is dropped; a row
//! whose length is outside its kind's current range keeps its stored length
//! and runs its course. A schema-36 or older save loads with common illnesses on and
//! nobody ill, because a fresh world starts that way and nothing fills it.
use bevy_ecs::prelude::World;
use std::collections::BTreeSet;
use terri_core::{Agent, CommandQueue, SaveSnapshotV37, SavedIllness, SimClock, SimCommand, SimId};
use terri_data::pack::{IllnessClass, MAX_ILLNESS_DAYS};

use super::{v18, v36, Carried, SaveError, MAX_LIST_ENTRIES};
use crate::illness::{Illness, Illnesses};
use crate::{Content, Sim};

fn rows(world: &World) -> (bool, Vec<SavedIllness>) {
    let illnesses = world.resource::<Illnesses>();
    let rows = illnesses
        .rows()
        .map(|(sim, illness)| SavedIllness {
            sim,
            kind: illness.kind,
            start_tick: illness.start,
            length_days: illness.length_days,
        })
        .collect();
    (illnesses.common_off, rows)
}

/// Each waiting illness setting beside its position in the whole queue.
fn queued(sim: &Sim) -> Vec<(u32, bool)> {
    sim.world()
        .resource::<CommandQueue>()
        .as_slice()
        .iter()
        .filter(|command| {
            !v18::is_card_game_command(command)
                && !v18::is_gathering_command(command)
                && !v18::is_career_minigame_command(command)
        })
        .enumerate()
        .filter_map(|(position, command)| match *command {
            SimCommand::SetCommonIllness { enabled } => Some((position as u32, enabled)),
            _ => None,
        })
        .collect()
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV37 {
    let (common_illness_off, illnesses) = rows(sim.world());
    SaveSnapshotV37 {
        previous: v36::capture(sim),
        common_illness_off,
        illnesses,
        queued_common_illness: queued(sim),
    }
}

/// Capture a transaction baseline while leaving the live input queue intact.
pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV37 {
    let (common_illness_off, illnesses) = rows(sim.world());
    SaveSnapshotV37 {
        previous: v36::capture_without_commands(sim),
        common_illness_off,
        illnesses,
        queued_common_illness: Vec::new(),
    }
}

/// The checks that need only the rows: order, uniqueness and lengths.
fn validate_shape(rows: &[SavedIllness]) -> Result<(), SaveError> {
    if rows.len() > MAX_LIST_ENTRIES
        || rows.windows(2).any(|pair| pair[0].sim >= pair[1].sim)
        || rows
            .iter()
            .any(|row| !(1..=MAX_ILLNESS_DAYS).contains(&row.length_days))
    {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

/// The rows the current world and content keep: every row must name a
/// living housemate and still be running at the saved tick, and none may
/// name a common kind while common illnesses are off. A row whose kind the
/// tuning no longer has is dropped.
fn compatible_rows(
    world: &World,
    common_off: bool,
    rows: &[SavedIllness],
) -> Result<Vec<(SimId, Illness)>, SaveError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let living: BTreeSet<SimId> = world
        .try_query_filtered::<&SimId, bevy_ecs::query::With<Agent>>()
        .ok_or(SaveError::InvalidEntityReference)?
        .iter(world)
        .copied()
        .collect();
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let day_ticks = u64::from(pack.tuning.day_ticks);
    let mut kept = Vec::with_capacity(rows.len());
    for row in rows {
        if !living.contains(&row.sim) {
            return Err(SaveError::InvalidEntityReference);
        }
        if row.start_tick > now || now - row.start_tick >= u64::from(row.length_days) * day_ticks {
            return Err(SaveError::InvalidValue);
        }
        let Some(kind) = pack.illness.kind(row.kind) else {
            continue;
        };
        if common_off && kind.class == IllnessClass::Common {
            return Err(SaveError::InvalidValue);
        }
        kept.push((
            row.sim,
            Illness {
                kind: row.kind,
                start: row.start_tick,
                length_days: row.length_days,
            },
        ));
    }
    Ok(kept)
}

/// The live world's illness state passes the load checks, so a save taken
/// now loads ([AP-e-post] for admin edits).
pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    let (common_off, rows) = rows(world);
    validate_shape(&rows)?;
    let kept = compatible_rows(world, common_off, &rows)?;
    if kept.len() != rows.len() {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV37,
    content: &'static terri_data::ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV37 {
        previous,
        common_illness_off,
        illnesses,
        queued_common_illness,
    } = snapshot;
    validate_shape(&illnesses)?;
    let mut candidate = v36::restore(previous, content, carried)?;
    let kept = compatible_rows(candidate.world(), common_illness_off, &illnesses)?;
    Illnesses::install(candidate.world_mut(), common_illness_off, kept);
    let settings = queued_common_illness
        .into_iter()
        .map(|(position, enabled)| (position, SimCommand::SetCommonIllness { enabled }))
        .collect();
    v18::place_by_position(&mut candidate, settings, content)?;
    Ok(candidate)
}

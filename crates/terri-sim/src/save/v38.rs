//! Schema 38: sick days (illness slice 2, [IL-save] in
//! `docs/specs/2026-11-28-illness.md` and the save changes of
//! `docs/superpowers/plans/2026-11-30-illness-slice-2.md`).
//!
//! Two lists ride on the V37 payload: the open shifts workers were kept home
//! for, and the settled shifts that were sick days with the score that joined
//! their week. The decision is made once, when a shift starts, so the
//! kept-home list is saved rather than worked out again from the illness,
//! which may have ended. A schema-37 or older save loads with both lists
//! empty: a worker in a shift at home then is late and leaves, as before.
//! No tuning value is checked, so a settled sick day loads under another
//! share.
//!
//! A row whose illness kind the current tuning does not have loads with its
//! code, so a save never fails for it and the sick day still counts. This
//! differs from schema 37, which drops an illness row with an unknown kind,
//! because an illness needs its kind to run, while a sick-day row uses the
//! kind only to name the illness on screen. Nothing that decides a shift or
//! its score reads the code, and the reads that name it find no label and
//! leave the name out.
use bevy_ecs::prelude::{Entity, World};
use bevy_ecs::query::With;
use std::collections::BTreeMap;
use terri_core::{Agent, Career, SaveSnapshotV38, SavedKeptHome, SavedSickDay, SimClock, SimId};

use super::{v37, Carried, SaveError, MAX_LIST_ENTRIES};
use crate::attendance::{Attendance, SickDays};
use crate::Sim;

fn rows(world: &World) -> (Vec<SavedKeptHome>, Vec<SavedSickDay>) {
    let Some(days) = world.get_resource::<SickDays>() else {
        return (Vec::new(), Vec::new());
    };
    (
        days.kept_home_rows()
            .map(|(sim, start_tick, kind)| SavedKeptHome {
                sim,
                start_tick,
                kind,
            })
            .collect(),
        days.settled_rows()
            .map(|(sim, start_tick, score, kind)| SavedSickDay {
                sim,
                start_tick,
                score,
                kind,
            })
            .collect(),
    )
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV38 {
    let (kept_home, sick_days) = rows(sim.world());
    SaveSnapshotV38 {
        previous: v37::capture(sim),
        kept_home,
        sick_days,
    }
}

/// Capture a transaction baseline while leaving the live input queue intact.
pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV38 {
    let (kept_home, sick_days) = rows(sim.world());
    SaveSnapshotV38 {
        previous: v37::capture_without_commands(sim),
        kept_home,
        sick_days,
    }
}

/// The checks that need only the rows: size, order and uniqueness.
fn validate_shape(kept: &[SavedKeptHome], sick: &[SavedSickDay]) -> Result<(), SaveError> {
    if kept.len() > MAX_LIST_ENTRIES
        || sick.len() > MAX_LIST_ENTRIES
        || kept.windows(2).any(|pair| pair[0].sim >= pair[1].sim)
        || sick
            .windows(2)
            .any(|pair| (pair[0].sim, pair[0].start_tick) >= (pair[1].sim, pair[1].start_tick))
    {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

/// The checks against the restored register, each refused as an invalid
/// value: every row names a living housemate. The illness kind is not
/// checked (see the module notes). A kept-home row matches that person's
/// open shift: the same start, not settled, their current career, started
/// and with no minute worked. A sick-day row matches an outcome with the same start that
/// worked no minute and paid nothing, and its score is finite and from 0 to
/// that outcome's base.
fn validate_rows(
    world: &World,
    kept: &[SavedKeptHome],
    sick: &[SavedSickDay],
) -> Result<(), SaveError> {
    if kept.is_empty() && sick.is_empty() {
        return Ok(());
    }
    let living: BTreeMap<SimId, Entity> = world
        .try_query_filtered::<(Entity, &SimId), With<Agent>>()
        .ok_or(SaveError::InvalidEntityReference)?
        .iter(world)
        .map(|(entity, sim)| (*sim, entity))
        .collect();
    let now = world.resource::<SimClock>().tick;
    let attendance = world.get_resource::<Attendance>();
    for row in kept {
        let person = *living.get(&row.sim).ok_or(SaveError::InvalidValue)?;
        let career = world.get::<Career>(person).map(|career| career.0);
        let open = attendance
            .and_then(|attendance| attendance.shifts.get(&row.sim))
            .is_some_and(|shift| {
                shift.start_tick == row.start_tick
                    && !shift.settled
                    && Some(shift.career) == career
                    && shift.start_tick <= now
                    && shift.worked_ticks == 0
            });
        if !open {
            return Err(SaveError::InvalidValue);
        }
    }
    // Indexed once, so each row is one lookup rather than a search of the
    // whole list. The attendance load has already refused two outcomes
    // with one key; the first is kept, as a search would find it.
    let mut outcomes = BTreeMap::new();
    for outcome in attendance
        .iter()
        .flat_map(|attendance| &attendance.outcomes)
    {
        outcomes
            .entry((outcome.sim, outcome.start_tick))
            .or_insert(outcome);
    }
    for row in sick {
        if !living.contains_key(&row.sim) {
            return Err(SaveError::InvalidValue);
        }
        let outcome = *outcomes
            .get(&(row.sim.0, row.start_tick))
            .ok_or(SaveError::InvalidValue)?;
        if outcome.worked_minutes != 0.0
            || outcome.pay_cents != 0
            || !row.score.is_finite()
            || !(0.0..=outcome.base_score).contains(&row.score)
        {
            return Err(SaveError::InvalidValue);
        }
    }
    Ok(())
}

/// The live world's sick days pass the load checks, so a save taken now
/// loads ([AP-e-post] for admin edits).
pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    let (kept, sick) = rows(world);
    validate_shape(&kept, &sick)?;
    validate_rows(world, &kept, &sick)
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV38,
    content: &'static terri_data::ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV38 {
        previous,
        kept_home,
        sick_days,
    } = snapshot;
    validate_shape(&kept_home, &sick_days)?;
    let mut candidate = v37::restore(previous, content, carried)?;
    validate_rows(candidate.world(), &kept_home, &sick_days)?;
    SickDays::install(candidate.world_mut(), &kept_home, &sick_days);
    Ok(candidate)
}

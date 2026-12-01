//! Sick days (illness slice 2, [IL-work] in `docs/specs/2026-11-28-illness.md`
//! and the decided rules of `docs/superpowers/plans/2026-11-30-illness-slice-2.md`).
//!
//! A worker at home whose illness is at least their kind's
//! `stay_home_severity` in the minute an open shift starts is kept home for
//! that shift. The decision is made once, in that minute, and holds for the
//! whole shift even if the illness ends. The shift settles as a sick day
//! unless a minute of it is worked.
//!
//! Two lists: the open shifts a worker was kept home for (`kept_home`), and
//! the settled shifts that became sick days with the score that joined
//! their week (`settled`). Each mark keeps the code of the illness kind
//! that kept the worker home, so the shift can be named for it after the
//! illness ends.
use super::{identity, Attendance};
use crate::Content;
use bevy_ecs::prelude::*;
use std::collections::BTreeMap;
use terri_core::{AtWork, Commuting, SimClock, SimId};

/// The kept-home and settled sick-day marks. Public because
/// `shifts::ShiftRhythm` holds it; its methods are the crate's.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct SickDays {
    /// Each worker kept home, with their open shift's `start_tick` and the
    /// illness kind's code.
    kept_home: BTreeMap<SimId, (u64, u16)>,
    /// Each settled sick day, by worker and `start_tick`, with the score
    /// that joined its week and the illness kind's code.
    settled: BTreeMap<(SimId, u64), (f32, u16)>,
}

impl SickDays {
    /// Whether `sim` was kept home for the shift starting at `start`.
    pub(crate) fn kept_home(&self, sim: SimId, start: u64) -> bool {
        self.kept_home_kind(sim, start).is_some()
    }

    /// The illness kind that kept `sim` home for the shift starting at
    /// `start`, if they were.
    pub(crate) fn kept_home_kind(&self, sim: SimId, start: u64) -> Option<u16> {
        self.kept_home
            .get(&sim)
            .filter(|(kept, _)| *kept == start)
            .map(|(_, kind)| *kind)
    }

    pub(crate) fn mark_home(&mut self, sim: SimId, start: u64, kind: u16) {
        self.kept_home.insert(sim, (start, kind));
    }

    /// Clears `sim`'s kept-home mark, if any.
    pub(crate) fn clear_home(&mut self, sim: SimId) {
        self.kept_home.remove(&sim);
    }

    pub(crate) fn record_settled(&mut self, sim: SimId, start: u64, score: f32, kind: u16) {
        self.settled.insert((sim, start), (score, kind));
    }

    /// The score a settled sick day of `sim`'s, starting at `start`, added
    /// to its week. The game reads it with the kind, through `view`.
    #[cfg(test)]
    pub(crate) fn settled(&self, sim: SimId, start: u64) -> Option<f32> {
        self.settled.get(&(sim, start)).map(|(score, _)| *score)
    }

    /// That sick day's score and the illness kind that kept them home.
    fn settled_with_kind(&self, sim: SimId, start: u64) -> Option<(f32, u16)> {
        self.settled.get(&(sim, start)).copied()
    }

    /// Removes every mark of `sim`'s, at death.
    pub(crate) fn forget(&mut self, sim: SimId) {
        self.kept_home.remove(&sim);
        self.settled.retain(|(person, _), _| *person != sim);
    }

    /// Replaces both lists with a loaded save's rows, which the load has
    /// already checked.
    pub(crate) fn install(
        world: &mut World,
        kept: &[terri_core::SavedKeptHome],
        sick: &[terri_core::SavedSickDay],
    ) {
        let days = SickDays {
            kept_home: kept
                .iter()
                .map(|row| (row.sim, (row.start_tick, row.kind)))
                .collect(),
            settled: sick
                .iter()
                .map(|row| ((row.sim, row.start_tick), (row.score, row.kind)))
                .collect(),
        };
        world.insert_resource(days);
    }

    /// Every kept-home mark as `(sim, start, kind)`, in `SimId` order.
    pub(crate) fn kept_home_rows(&self) -> impl Iterator<Item = (SimId, u64, u16)> + '_ {
        self.kept_home
            .iter()
            .map(|(sim, (start, kind))| (*sim, *start, *kind))
    }

    /// Every settled mark as `(sim, start, score, kind)`, in `(SimId, start)`
    /// order.
    pub(crate) fn settled_rows(&self) -> impl Iterator<Item = (SimId, u64, f32, u16)> + '_ {
        self.settled
            .iter()
            .map(|((sim, start), (score, kind))| (*sim, *start, *score, *kind))
    }
}

/// The sick-day block of the world hash. Writes nothing when both lists
/// are empty, so a world without sick days hashes as it did before schema 38.
pub(crate) fn hash(world: &World, hash: &mut terri_core::FnvHasher) {
    let Some(days) = world.get_resource::<SickDays>() else {
        return;
    };
    if days.kept_home.is_empty() && days.settled.is_empty() {
        return;
    }
    hash.write_bytes(b"sick-days-v1");
    hash.write_u64(days.kept_home.len() as u64);
    for (sim, (start, kind)) in &days.kept_home {
        hash.write_u64(u64::from(sim.0));
        hash.write_u64(*start);
        hash.write_u64(u64::from(*kind));
    }
    hash.write_u64(days.settled.len() as u64);
    for ((sim, start), (score, kind)) in &days.settled {
        hash.write_u64(u64::from(sim.0));
        hash.write_u64(*start);
        hash.write_u64(u64::from(score.to_bits()));
        hash.write_u64(u64::from(*kind));
    }
}

/// How many sick-day decisions the world has made. Diagnostics only: never
/// saved, hashed or read by a decision.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct SickDayDiagnostics {
    pub decisions: u64,
}

/// What the browser reads about a worker's sick day.
#[derive(Clone, Debug, PartialEq)]
pub enum SickDayView {
    /// Kept home for the open shift from `start_tick` to `end_tick` by an
    /// illness of `kind`.
    Home {
        start_tick: u64,
        end_tick: u64,
        kind: u16,
    },
    /// The last settled shift was a sick day, from an illness of `kind`:
    /// `score` joined the week, from a full shift's `base`.
    Settled { score: f32, base: f32, kind: u16 },
}

/// Whether `actor` is at home in the sense of the decision: not at work,
/// not on the way there, and not sent by Go to work. A worker walking home
/// counts as at home, because no order to work stands.
fn at_home(world: &World, actor: Entity) -> bool {
    world.get::<AtWork>(actor).is_none()
        && world.get::<Commuting>(actor) != Some(&Commuting::Outbound)
        && !super::manual_work_trip(world, actor)
}

/// The decision at a shift's start ([IL-work] item 1): in the minute `now`
/// that `actor`'s open shift starts, keeps them home when they are at home
/// and their illness is at least their kind's `stay_home_severity`. Marks
/// the shift, counts the decision and writes one Log record. Returns whether
/// the shift is kept home.
pub(crate) fn decide_at_start(world: &mut World, actor: Entity, sim: SimId, now: u64) -> bool {
    let Some(shift) = world
        .get_resource::<Attendance>()
        .and_then(|attendance| attendance.shifts.get(&sim))
        .filter(|shift| !shift.settled && shift.start_tick == now && shift.worked_ticks == 0)
        .cloned()
    else {
        return false;
    };
    if !at_home(world, actor) {
        return false;
    }
    let pack = world.resource::<Content>().0;
    let Some((kind, illness)) = world
        .get_resource::<crate::illness::Illnesses>()
        .and_then(|illnesses| illnesses.get(sim).copied())
        .and_then(|illness| Some((pack.illness.kind(illness.kind)?, illness)))
    else {
        return false;
    };
    let severity = crate::illness::severity(kind, &illness, now, pack.tuning.day_ticks);
    if severity < kind.stay_home_severity {
        return false;
    }
    world
        .resource_mut::<SickDays>()
        .mark_home(sim, shift.start_tick, kind.code);
    world.resource_mut::<SickDayDiagnostics>().decisions += 1;
    let label = crate::activity_log::labels(pack).index(&kind.label);
    if let Some(mut log) = world.get_resource_mut::<crate::activity_log::ActivityLog>() {
        log.sick_day(now, sim.0, label, kind.code);
    }
    true
}

/// Whether `actor`'s open shift is one they were kept home for and they
/// have not been sent to work since: the shift's start skips their
/// departure and every reader treats them as at home, not late.
pub(crate) fn home_sick(world: &World, actor: Entity) -> bool {
    let sim = identity(world, actor);
    let Some(shift) = super::open_shift(world, actor) else {
        return false;
    };
    world
        .get_resource::<Attendance>()
        .is_some_and(|attendance| {
            unsent_home(
                world.get_resource::<SickDays>(),
                attendance,
                sim,
                shift.start_tick,
            )
        })
}

/// The rule every reader of an open shift applies: `sim` was kept home
/// for the shift starting at `start` and has not been sent to work since.
/// A worker sent but not yet gone, such as one still climbing out of the
/// pool, is due at work again.
pub(crate) fn unsent_home(
    days: Option<&SickDays>,
    attendance: &Attendance,
    sim: SimId,
    start: u64,
) -> bool {
    days.is_some_and(|days| days.kept_home(sim, start))
        && !attendance.manual_trips.contains_key(&sim)
}

/// Clears `sim`'s kept-home mark, if any: every path that settles, removes
/// or replaces an open shift calls it ([Decided rules] item 8 of the plan).
pub(crate) fn clear(world: &mut World, sim: SimId) {
    if let Some(mut days) = world.get_resource_mut::<SickDays>() {
        days.clear_home(sim);
    }
}

/// The score a sick day adds to the week: `share` of the full shift's
/// `base`, within 0 to 100 ([Sick-day arithmetic] item 3 of the plan).
pub(crate) fn sick_score(base: f32, share: f32) -> f32 {
    (base * share).clamp(0.0, 100.0)
}

/// The browser's read of `actor`'s sick day, for the shift
/// `attendance::report` shows: kept home for the open shift, or the last
/// settled shift a sick day with the score that joined its week and the
/// full shift's base. `None` otherwise.
pub(crate) fn view(world: &World, actor: Entity) -> Option<SickDayView> {
    let now = world.resource::<SimClock>().tick;
    let sim = identity(world, actor);
    let days = world.get_resource::<SickDays>()?;
    if let Some(shift) = super::open_shift(world, actor) {
        let kind = days.kept_home_kind(sim, shift.start_tick)?;
        return (shift.end_tick > now).then_some(SickDayView::Home {
            start_tick: shift.start_tick,
            end_tick: shift.end_tick,
            kind,
        });
    }
    let career = world.get::<terri_core::Career>(actor)?.0;
    let outcome = world
        .get_resource::<Attendance>()?
        .outcomes
        .iter()
        .rev()
        .find(|outcome| outcome.sim == sim.0)
        .filter(|outcome| outcome.career == career)?;
    days.settled_with_kind(sim, outcome.start_tick)
        .map(|(score, kind)| SickDayView::Settled {
            score,
            base: outcome.base_score,
            kind,
        })
}

//! Colds and flu that run a course: slice 1 of
//! `docs/specs/2026-11-28-illness.md`.
//!
//! A housemate has at most one illness, stored as its kind, the minute it
//! began and its length in whole game days, keyed by the permanent `SimId`.
//! Severity is a pure function of those three facts and the current minute,
//! so nothing accumulates and a save and load reproduces it exactly.
//!
//! Once a day, at the tuning's roll minute, each well housemate gets one
//! hashed chance per kind ([IL-origin]); the rolls draw nothing from the
//! shared stream ([`roll`]). Housemates are visited in `SimId` order.
use crate::Content;
use bevy_ecs::prelude::*;
use std::collections::BTreeMap;
use terri_core::{Agent, SimClock, SimId};
use terri_data::pack::{IllnessClass, IllnessKind};

#[cfg(test)]
mod daily_life_tests;
#[cfg(test)]
mod decay_tests;
pub(crate) mod effects;
#[cfg(test)]
mod effects_tests;
#[cfg(test)]
pub(crate) mod identity_tests;
pub(crate) mod mood;
#[cfg(test)]
mod mood_tests;
pub(crate) mod roll;
#[cfg(test)]
mod setting_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;

/// One housemate's illness: everything stored about it in slice 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Illness {
    pub kind: u16,
    /// The game minute the illness began.
    pub start: u64,
    pub length_days: u16,
}

impl Illness {
    /// The whole course in game minutes.
    pub(crate) fn ticks(&self, day_ticks: u32) -> u64 {
        u64::from(self.length_days) * u64::from(day_ticks)
    }
}

/// The household's illnesses and the common illness setting.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct Illnesses {
    /// True when the player has switched common illnesses off. Off is the
    /// stored value so the default is on ([IL-settings] item 2).
    pub(crate) common_off: bool,
    rows: BTreeMap<SimId, Illness>,
}

impl Illnesses {
    pub(crate) fn get(&self, sim: SimId) -> Option<&Illness> {
        self.rows.get(&sim)
    }

    /// Every illness in ascending `SimId` order.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (SimId, &Illness)> + '_ {
        self.rows.iter().map(|(sim, illness)| (*sim, illness))
    }

    /// Drops a person's illness without a Log line: the person is gone.
    pub(crate) fn forget(&mut self, sim: SimId) {
        self.rows.remove(&sim);
    }

    /// Replaces the setting and every row with validated saved state.
    pub(crate) fn install(world: &mut World, common_off: bool, rows: Vec<(SimId, Illness)>) {
        world.insert_resource(Self {
            common_off,
            rows: rows.into_iter().collect(),
        });
    }

    pub(crate) fn class_enabled(&self, class: IllnessClass) -> bool {
        match class {
            IllnessClass::Common => !self.common_off,
        }
    }
}

/// The illness block of the world hash: nothing while common illnesses
/// are on and nobody is ill, so every older world hashes as it did.
pub(crate) fn hash(world: &World, hash: &mut terri_core::FnvHasher) {
    let Some(illnesses) = world.get_resource::<Illnesses>() else {
        return;
    };
    if !illnesses.common_off && illnesses.rows.is_empty() {
        return;
    }
    hash.write_bytes(b"illness-v1");
    hash.write_u64(u64::from(illnesses.common_off));
    hash.write_u64(illnesses.rows.len() as u64);
    for (sim, illness) in &illnesses.rows {
        hash.write_u64(u64::from(sim.0));
        hash.write_u64(u64::from(illness.kind));
        hash.write_u64(illness.start);
        hash.write_u64(u64::from(illness.length_days));
    }
}

/// Counters that tests read to tell one roll from a roll every minute
/// ([IL-tests]). Never saved or hashed.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IllnessDiagnostics {
    /// Each well housemate and kind tried at a roll minute.
    pub origin_rolls: u64,
    /// Illnesses that began by a roll.
    pub onsets: u64,
}

/// Where in its course an illness is, as Sim details names it ([IL-visible]
/// item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IllnessStage {
    Worsening = 0,
    Peak = 1,
    Easing = 2,
}

/// Why an illness ended: the `v1` of a Log end record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum EndReason {
    Recovered = 0,
    SettingOff = 1,
    Admin = 2,
}

/// The course's length, rise and fall in game minutes, and the minutes
/// elapsed. Compilation guarantees a rise and fall of at least one minute
/// for every course in the kind's range; the floor of one keeps a stored
/// length outside a narrowed range well defined.
fn course(kind: &IllnessKind, illness: &Illness, now: u64, day_ticks: u32) -> (u64, u64, u64, u64) {
    let total = illness.ticks(day_ticks);
    let rise = (total * u64::from(kind.rise_permille) / 1000).max(1);
    let fall = (total * u64::from(kind.fall_permille) / 1000).clamp(1, total.max(1));
    (total, rise, fall, now.saturating_sub(illness.start))
}

/// From 0 to 1: rising over the first part of the course, 1 in the middle,
/// falling over the last part, and 0 once the course is over ([IL-model]
/// item 4).
pub(crate) fn severity(kind: &IllnessKind, illness: &Illness, now: u64, day_ticks: u32) -> f32 {
    let (total, rise, fall, elapsed) = course(kind, illness, now, day_ticks);
    if elapsed >= total {
        0.0
    } else if elapsed < rise {
        (elapsed as f64 / rise as f64) as f32
    } else if elapsed >= total - fall {
        ((total - elapsed) as f64 / fall as f64) as f32
    } else {
        1.0
    }
}

pub(crate) fn stage(
    kind: &IllnessKind,
    illness: &Illness,
    now: u64,
    day_ticks: u32,
) -> IllnessStage {
    let (total, rise, fall, elapsed) = course(kind, illness, now, day_ticks);
    if elapsed < rise {
        IllnessStage::Worsening
    } else if elapsed >= total.saturating_sub(fall) {
        IllnessStage::Easing
    } else {
        IllnessStage::Peak
    }
}

/// Runs once a minute, directly after the clock moves and after the command
/// drain: recoveries first, then the day's origin rolls, so a housemate who
/// recovers this minute is well for the roll.
pub(crate) fn tick(world: &mut World) {
    recover(world);
    roll_origins(world);
}

fn recover(world: &mut World) {
    let now = world.resource::<SimClock>().tick;
    let day_ticks = world.resource::<Content>().0.tuning.day_ticks;
    let over: Vec<SimId> = world
        .resource::<Illnesses>()
        .rows()
        .filter(|(_, illness)| now.saturating_sub(illness.start) >= illness.ticks(day_ticks))
        .map(|(sim, _)| sim)
        .collect();
    for sim in over {
        end(world, sim, EndReason::Recovered);
    }
}

/// Whether `sim` worked a shift on the day ending at the roll minute `now`:
/// a settled shift with time worked whose scheduled end lies in the day
/// before the roll ([P3] in the slice 1 plan). Settlement happens at the
/// scheduled end, so every shift counts on exactly one day.
fn worked_shift(world: &World, sim: SimId, now: u64, day_ticks: u32) -> bool {
    let from = now.saturating_sub(u64::from(day_ticks));
    world
        .get_resource::<crate::attendance::Attendance>()
        .is_some_and(|attendance| {
            attendance.outcomes.iter().any(|outcome| {
                outcome.sim == sim.0
                    && outcome.worked_minutes > 0.0
                    && (from..now).contains(&outcome.end_tick)
            })
        })
}

/// The chance that `sim` falls ill with `kind` at the roll minute `now`.
pub(crate) fn chance_today(world: &World, kind: &IllnessKind, sim: SimId, now: u64) -> f32 {
    let day_ticks = world.resource::<Content>().0.tuning.day_ticks;
    if worked_shift(world, sim, now, day_ticks) {
        kind.daily_chance * kind.shift_multiplier
    } else {
        kind.daily_chance
    }
}

fn roll_origins(world: &mut World) {
    let pack = world.resource::<Content>().0;
    let table = &pack.illness;
    let now = world.resource::<SimClock>().tick;
    if table.kinds.is_empty()
        || now % u64::from(pack.tuning.day_ticks) != u64::from(table.roll_minute)
    {
        return;
    }
    let stream = crate::relationship_dynamics::stream_digest(world);
    let mut people: Vec<SimId> = world
        .query_filtered::<&SimId, (With<Agent>, Without<terri_core::Visitor>)>()
        .iter(world)
        .copied()
        .collect();
    people.sort_unstable();
    for sim in people {
        if world.resource::<Illnesses>().get(sim).is_some() {
            continue;
        }
        for kind in &table.kinds {
            if !world.resource::<Illnesses>().class_enabled(kind.class) {
                continue;
            }
            world.resource_mut::<IllnessDiagnostics>().origin_rolls += 1;
            if roll::origin_draw(stream, kind.code, now, sim) < chance_today(world, kind, sim, now)
            {
                let length = roll::length_days(stream, kind, now, sim);
                start(world, sim, kind.code, now, length);
                world.resource_mut::<IllnessDiagnostics>().onsets += 1;
                break;
            }
        }
    }
}

/// Applies the common illness setting ([IL-settings] items 3 and 4).
/// Switching off ends every common illness now, in `SimId` order; switching
/// on changes nothing until the next roll minute.
pub(crate) fn set_common(world: &mut World, enabled: bool) {
    world.resource_mut::<Illnesses>().common_off = !enabled;
    if enabled {
        return;
    }
    let pack = world.resource::<Content>().0;
    let common: Vec<SimId> = world
        .resource::<Illnesses>()
        .rows()
        .filter(|(_, illness)| {
            pack.illness
                .kind(illness.kind)
                .is_none_or(|kind| kind.class == IllnessClass::Common)
        })
        .map(|(sim, _)| sim)
        .collect();
    for sim in common {
        end(world, sim, EndReason::SettingOff);
    }
}

/// Begins an illness, replacing any current one, and logs it.
pub(crate) fn start(world: &mut World, sim: SimId, kind: u16, start: u64, length_days: u16) {
    let illness = Illness {
        kind,
        start,
        length_days,
    };
    world.resource_mut::<Illnesses>().rows.insert(sim, illness);
    log(world, sim, kind, None);
}

/// Ends a housemate's illness, if any, and logs why.
pub(crate) fn end(world: &mut World, sim: SimId, reason: EndReason) {
    let Some(illness) = world.resource_mut::<Illnesses>().rows.remove(&sim) else {
        return;
    };
    log(world, sim, illness.kind, Some(reason));
}

fn log(world: &mut World, sim: SimId, kind: u16, ended: Option<EndReason>) {
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let label = pack
        .illness
        .kind(kind)
        .map_or(crate::activity_log::NONE, |kind| {
            crate::activity_log::labels(pack).index(&kind.label)
        });
    if let Some(mut log) = world.get_resource_mut::<crate::activity_log::ActivityLog>() {
        match ended {
            None => log.illness_began(now, sim.0, label, kind),
            Some(reason) => log.illness_ended(now, sim.0, label, kind, reason as i32),
        }
    }
}

/// What the browser and the admin panel read about one housemate's illness.
#[derive(Debug, Clone, PartialEq)]
pub struct IllnessView {
    pub kind: u16,
    /// The kind's label in the current content.
    pub label: String,
    /// Whole game days since the illness began, 0 on its first day.
    pub days_so_far: u64,
    pub stage: IllnessStage,
    pub severity: f32,
    pub start: u64,
    pub length_days: u16,
}

impl crate::Sim {
    /// The household's common illness setting, on by default.
    pub fn common_illness_enabled(&self) -> bool {
        !self.world.resource::<Illnesses>().common_off
    }

    pub fn illness_diagnostics(&self) -> IllnessDiagnostics {
        *self.world.resource::<IllnessDiagnostics>()
    }

    /// The illness of the living housemate at entity `index`, or `None` for
    /// a well housemate and for anything that is not a living housemate.
    pub fn illness_of(&self, index: u32) -> Option<IllnessView> {
        let mut query = self
            .world
            .try_query_filtered::<(Entity, &SimId), With<Agent>>()?;
        let (_, sim) = query
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)?;
        view(&self.world, *sim)
    }

    /// The current content's label for the illness kind with code `kind`,
    /// such as "Flu", or `None` when no kind has that code. The sick-day
    /// lines read it to name an illness after it has ended, from the kind
    /// the sick-day mark keeps.
    pub fn illness_kind_label(&self, kind: u16) -> Option<&str> {
        let pack = self.world.get_resource::<Content>()?.0;
        pack.illness.kind(kind).map(|kind| kind.label.as_str())
    }

    /// What the admin panel's Give the flu button starts for the living
    /// housemate at entity `index` now (illness slice 2): the code of the one
    /// kind the content marks `admin_give`, and a length in whole days drawn
    /// by [`roll::length_days`]. Its inputs are the saved random stream's
    /// digest, the kind's code, the current minute and the housemate's
    /// `SimId`, so the read draws nothing, changes nothing, answers the same
    /// within a minute and in a replay, and gives the length a rolled onset
    /// of that kind would have in this minute. `None` for anything but a
    /// living housemate, for content with no such kind, and while the
    /// kind's class is switched off, when the panel would refuse the start.
    pub fn flu_start_of(&self, index: u32) -> Option<(u16, u16)> {
        let mut query = self
            .world
            .try_query_filtered::<(Entity, &SimId), With<Agent>>()?;
        let (_, sim) = query
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)?;
        let pack = self.world.resource::<Content>().0;
        let kind = pack.illness.kinds.iter().find(|kind| kind.admin_give)?;
        if !self.world.resource::<Illnesses>().class_enabled(kind.class) {
            return None;
        }
        let stream = crate::relationship_dynamics::stream_digest(&self.world);
        let now = self.world.resource::<SimClock>().tick;
        Some((kind.code, roll::length_days(stream, kind, now, *sim)))
    }
}

pub(crate) fn view(world: &World, sim: SimId) -> Option<IllnessView> {
    let illness = *world.get_resource::<Illnesses>()?.get(sim)?;
    let pack = world.resource::<Content>().0;
    let kind = pack.illness.kind(illness.kind)?;
    let now = world.resource::<SimClock>().tick;
    let day_ticks = pack.tuning.day_ticks;
    Some(IllnessView {
        kind: illness.kind,
        label: kind.label.clone(),
        days_so_far: now.saturating_sub(illness.start) / u64::from(day_ticks),
        stage: stage(kind, &illness, now, day_ticks),
        severity: severity(kind, &illness, now, day_ticks),
        start: illness.start,
        length_days: illness.length_days,
    })
}

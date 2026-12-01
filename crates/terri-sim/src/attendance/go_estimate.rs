//! What sending a worker kept home sick to work now would come to
//! (illness slice 2, the sick-day orders): when they would clock in, the
//! pay for the minutes they would work, and the points a late shift and a
//! sick day take off the shift's score. Each figure is worked out by the
//! rules that settle the shift, so the browser computes none of them.
//!
//! The walk is the movement system's own arithmetic replayed over the
//! route ([`crate::systems::movement::walk_minutes`]). What no route can
//! foresee is left out: a wait at a doorway another housemate holds, a
//! climb out of the pool before leaving, and a change in the score's
//! inputs, such as mood, between now and the end of the shift, which moves
//! the score the points come off.
use super::{identity, open_shift, settlement, sick_days, SickDays};
use crate::Content;
use bevy_ecs::prelude::*;
use terri_core::{AtWork, Commuting, Path, Position, SimClock};

/// The figures the Go to work line shows for a worker kept home sick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoToWorkEstimate {
    /// The tick the worker would clock in if sent now, or, while they are on
    /// the way, the tick they are expected to.
    pub arrival_tick: u64,
    /// The shift's pay for the minutes worked from that arrival to the end,
    /// in cents, truncated as the settlement truncates it.
    pub pay_cents: i64,
    /// Whole points off the shift's score for the minutes missed, rounded to
    /// the nearest point. A worker who would arrive after the end works no
    /// minute, so the shift is a sick day and these are the sick day's
    /// points.
    pub late_points: u32,
    /// Whole points a sick day takes off the shift's score: the part of the
    /// full score the week does not count, rounded to the nearest point.
    pub stay_home_points: u32,
}

/// The minutes until `actor` would be at work: walking the rest of their
/// route while on the way there, or the whole route to the street from
/// where they stand otherwise. `None` for a worker at work and for one
/// with no way out to the street.
///
/// Minute `k` of the walk is the movement system's minute at tick
/// `now + 1 + k`, the first minute a Go to work sent now moves in, so the
/// pace is read for that tick: an illness that eases or ends during the
/// walk speeds it up as it would in play. Arrival is the minute after the
/// last step, when the commute finds its route used up.
pub(crate) fn walk_ticks(world: &World, actor: Entity) -> Option<u64> {
    if world.get::<AtWork>(actor).is_some() {
        return None;
    }
    let from = *world.get::<Position>(actor)?;
    let steps = match (world.get::<Commuting>(actor), world.get::<Path>(actor)) {
        (Some(Commuting::Outbound), Some(path)) => {
            path.steps[path.cursor.min(path.steps.len())..].to_vec()
        }
        _ => super::departure_route(world, actor)?,
    };
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let sim = identity(world, actor);
    let illnesses = world.get_resource::<crate::illness::Illnesses>();
    let pace = |minute: u64| match illnesses {
        Some(illnesses) => {
            crate::illness::effects::effects(pack, illnesses, sim, now + 1 + minute)
                .walk_ticks_per_tile
        }
        None => pack.tuning.walk_ticks_per_tile,
    };
    Some(crate::systems::movement::walk_minutes(from, &steps, pace) + 1)
}

/// The estimate for `actor` while they are kept home sick for an open
/// shift that has not ended; `None` otherwise.
pub(crate) fn estimate(world: &World, actor: Entity) -> Option<GoToWorkEstimate> {
    let now = world.resource::<SimClock>().tick;
    let sim = identity(world, actor);
    let shift = open_shift(world, actor)?.clone();
    world
        .get_resource::<SickDays>()?
        .kept_home_kind(sim, shift.start_tick)?;
    if shift.end_tick <= now {
        return None;
    }
    let arrival_tick = if world.get::<AtWork>(actor).is_some() {
        now
    } else {
        now + walk_ticks(world, actor)?
    };
    let pack = world.resource::<Content>().0;
    let job = &pack.careers[shift.career as usize];
    let base = crate::careers::shift_score(
        crate::careers::fit(world, pack, job, actor),
        crate::careers::mastery(world, pack, job, actor),
        crate::careers::mood_term(world, actor),
    );
    let scheduled = shift.end_tick - shift.start_tick;
    let worked = shift.worked_ticks + shift.end_tick.saturating_sub(arrival_tick);
    let (pay_cents, _, score) = settlement(
        shift.pay_cents,
        scheduled,
        worked,
        base,
        pack.tuning.day_ticks,
    );
    let points = |lost: f32| lost.max(0.0).round() as u32;
    let stay_home_points =
        points(base - sick_days::sick_score(base, pack.illness.sick_day_score_share));
    Some(GoToWorkEstimate {
        arrival_tick,
        pay_cents,
        late_points: if worked == 0 {
            stay_home_points
        } else {
            points(base - score)
        },
        stay_home_points,
    })
}

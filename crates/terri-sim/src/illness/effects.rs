//! What an illness does to daily life ([IL-effects] in
//! `docs/specs/2026-11-28-illness.md`, illness slice 2): how much faster each
//! need falls, how much longer a sleep lasts, how many minutes a tile takes
//! to walk, and how much less appealing exercise and swimming are.
//!
//! Every value is the kind's effect at peak severity scaled by the current
//! severity `s`: a decay scale `1 + s * (m - 1)`, a sleep factor
//! `1 + s * (m - 1)`, an activity multiplier `1 - s * (1 - m)` and a walking
//! pace of `walk_ticks_per_tile + round(s * extra)`.
//!
//! A well housemate, and one whose kind the content no longer has, gets
//! exact ones and today's pace, so every site that multiplies one of these
//! in as its last factor computes the same bits as before illness existed.
use super::{severity, Illness, Illnesses};
use terri_core::{NeedId, SimId, NEED_COUNT};
use terri_data::pack::IllnessKind;
use terri_data::ContentPack;

/// One multiplier per need, by need index, on how fast it falls.
pub(crate) type NeedScale = [f32; NEED_COUNT];

/// A well housemate's decay: every need at its usual rate.
pub(crate) const WELL: NeedScale = [1.0; NEED_COUNT];

/// The decay scale of `kind` at severity `level`.
fn need_scale(kind: &IllnessKind, level: f32) -> NeedScale {
    kind.need_decay.map(|peak| 1.0 + level * (peak - 1.0))
}

/// The drain scale over a stretch of minutes: fixed for a forecast made at
/// one minute, or read from the course for each minute when a use is
/// planned tick by tick (`need_interactions::fill::fill_ticks`), so severity
/// can change on every tick of a long shower.
pub(crate) enum DrainScale<'a> {
    Fixed(NeedScale),
    Course {
        kind: &'a IllnessKind,
        illness: Illness,
        day_ticks: u32,
    },
}

impl DrainScale<'_> {
    /// The scale of `need` in minute `tick`. `Fixed` ignores the tick.
    pub(crate) fn at(&self, need: NeedId, tick: u64) -> f32 {
        match self {
            Self::Fixed(scale) => scale[need.index()],
            Self::Course {
                kind,
                illness,
                day_ticks,
            } => {
                let level = severity(kind, illness, tick, *day_ticks);
                1.0 + level * (kind.need_decay[need.index()] - 1.0)
            }
        }
    }
}

/// Everything an illness changes about one housemate in one minute.
pub(crate) struct IllnessEffects<'a> {
    /// Each need's decay multiplier.
    pub need: NeedScale,
    /// The factor on a sleep's drawn length.
    pub sleep: f32,
    /// The game minutes one tile takes to walk.
    pub walk_ticks_per_tile: u32,
    /// The kind and its severity now, or `None` when well.
    kind: Option<(&'a IllnessKind, f32)>,
}

impl IllnessEffects<'_> {
    /// The multiplier on the appeal of an action with `tags`: the product,
    /// over the kind's tags the action carries, of `1 - s * (1 - m)`.
    /// Exactly 1 when well and for an action with none of the tags.
    pub(crate) fn activity(&self, tags: &[String]) -> f32 {
        let Some((kind, level)) = self.kind else {
            return 1.0;
        };
        kind.activity_multipliers
            .iter()
            .filter(|(tag, _)| tags.contains(tag))
            .fold(1.0, |product, (_, peak)| {
                product * (1.0 - level * (1.0 - peak))
            })
    }

    /// Whether these are a well housemate's values; only tests ask.
    #[cfg(test)]
    pub(crate) fn is_well(&self) -> bool {
        self.kind.is_none()
    }
}

/// The illness and its kind for `sim`, if they are ill with a kind the
/// content still has.
fn ill_with<'a>(
    pack: &'a ContentPack,
    illnesses: &Illnesses,
    sim: SimId,
) -> Option<(&'a IllnessKind, Illness)> {
    let illness = *illnesses.get(sim)?;
    Some((pack.illness.kind(illness.kind)?, illness))
}

/// A well housemate's values: exact ones and the tuned pace.
pub(crate) fn well(pack: &ContentPack) -> IllnessEffects<'_> {
    IllnessEffects {
        need: WELL,
        sleep: 1.0,
        walk_ticks_per_tile: pack.tuning.walk_ticks_per_tile,
        kind: None,
    }
}

/// What `sim`'s illness, if any, changes in minute `now`.
pub(crate) fn effects<'a>(
    pack: &'a ContentPack,
    illnesses: &Illnesses,
    sim: SimId,
    now: u64,
) -> IllnessEffects<'a> {
    let walk = pack.tuning.walk_ticks_per_tile;
    let Some((kind, illness)) = ill_with(pack, illnesses, sim) else {
        return well(pack);
    };
    let level = severity(kind, &illness, now, pack.tuning.day_ticks);
    IllnessEffects {
        need: need_scale(kind, level),
        sleep: 1.0 + level * (kind.sleep_length - 1.0),
        // `f32::round` is exact, so the pace is the same on every target.
        walk_ticks_per_tile: walk + (level * kind.extra_walk_ticks as f32).round() as u32,
        kind: Some((kind, level)),
    }
}

/// [`effects`] for the person at `actor` in the world's current minute: a
/// well housemate's values when the world has no illnesses or the person
/// has no `SimId`.
pub(crate) fn of_entity(
    world: &bevy_ecs::world::World,
    actor: bevy_ecs::entity::Entity,
) -> IllnessEffects<'_> {
    let pack = world.resource::<crate::Content>().0;
    let now = world.resource::<terri_core::SimClock>().tick;
    match (world.get_resource::<Illnesses>(), world.get::<SimId>(actor)) {
        (Some(illnesses), Some(sim)) => effects(pack, illnesses, *sim, now),
        _ => well(pack),
    }
}

/// `sim`'s drain scale over the minutes ahead: read from the course when
/// they are ill, and [`WELL`] otherwise.
pub(crate) fn drain_course<'a>(
    pack: &'a ContentPack,
    illnesses: &Illnesses,
    sim: SimId,
) -> DrainScale<'a> {
    match ill_with(pack, illnesses, sim) {
        Some((kind, illness)) => DrainScale::Course {
            kind,
            illness,
            day_ticks: pack.tuning.day_ticks,
        },
        None => DrainScale::Fixed(WELL),
    }
}

/// A sleep's length after illness: the drawn length unchanged when the
/// factor is exactly 1, otherwise the drawn length times the factor,
/// rounded to the nearest minute.
pub(crate) fn sleep_ticks(drawn: u32, factor: f32) -> u32 {
    if factor == 1.0 {
        drawn
    } else {
        (drawn as f32 * factor).round() as u32
    }
}

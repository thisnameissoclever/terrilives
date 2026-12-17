//! The fading proximity contribution from liked company.

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;
use terri_core::{Agent, FnvHasher, Needs, Position, Relationships, SimId, SimName};
use terri_data::pack::CompanyMoodTuning;

use crate::{save::MAX_LIST_ENTRIES, Content};

pub(crate) const MAX_PROXIMITY: u16 = CompanyMoodTuning::MAX_PROXIMITY;

#[derive(Default, Resource)]
struct CompanyMood(BTreeMap<(SimId, SimId), u16>);

pub(crate) fn qualifying_feeling(feeling: f32, minimum_affinity: f32) -> bool {
    feeling.is_finite() && feeling > 0.0 && feeling >= minimum_affinity
}

pub(crate) fn raw_proximity(subject: &Position, other: &Position, radius: f32) -> Option<f32> {
    let dx = other.x - subject.x;
    let dy = other.y - subject.y;
    let distance = (dx * dx + dy * dy).sqrt();
    distance
        .is_finite()
        .then(|| (1.0 - distance / radius).max(0.0))
}

/// Pure projection. Current geometry keeps its precision even when the fade
/// ledger quantizes the part carried forward to the next minute.
pub(crate) fn effective_proximity(world: &World, subject: SimId, other: SimId, raw: f32) -> f32 {
    let held = world
        .get_resource::<CompanyMood>()
        .and_then(|mood| mood.0.get(&(subject, other)))
        .copied()
        .unwrap_or(0);
    raw.max(f32::from(held) / f32::from(MAX_PROXIMITY))
}

pub(crate) fn accrue(world: &mut World) {
    let rate = world
        .resource::<Content>()
        .0
        .company_mood
        .fade_units_per_minute;
    refresh(world, rate);
}

/// Old saves start with the current geometry as their first proximity sample.
pub(crate) fn bootstrap(world: &mut World) {
    world.remove_resource::<CompanyMood>();
    let rate = world
        .resource::<Content>()
        .0
        .company_mood
        .fade_units_per_minute;
    refresh(world, rate);
}

fn live_people(world: &World) -> BTreeMap<SimId, (Entity, Position)> {
    let Some(mut query) =
        world.try_query_filtered::<(Entity, &SimId, &Position), (With<Agent>, With<SimName>)>()
    else {
        return BTreeMap::new();
    };
    query
        .iter(world)
        .map(|(entity, &id, &position)| (id, (entity, position)))
        .collect()
}

fn refresh(world: &mut World, rate: u16) {
    let previous = world.remove_resource::<CompanyMood>().unwrap_or_default();
    if rate == 0 {
        return;
    }
    let tuning = &world.resource::<Content>().0.tuning;
    let people = live_people(world);
    let mut next = BTreeMap::new();
    'subjects: for (&subject, &(entity, position)) in &people {
        let Some(relationships) = world.get::<Relationships>(entity) else {
            continue;
        };
        if world.get::<Needs>(entity).is_none() {
            continue;
        }
        for &(other, feeling) in relationships.entries() {
            if subject == other
                || !qualifying_feeling(feeling, tuning.mood_relationship_min_affinity)
            {
                continue;
            }
            let Some((_, other_position)) = people.get(&other) else {
                continue;
            };
            let Some(raw) =
                raw_proximity(&position, other_position, tuning.mood_relationship_radius)
            else {
                continue;
            };
            let key = (subject, other);
            let held = previous
                .0
                .get(&key)
                .copied()
                .unwrap_or(0)
                .saturating_sub(rate);
            let raw_units = (f64::from(raw) * f64::from(MAX_PROXIMITY)) as u16;
            let effective = raw_units.max(held);
            if effective != 0 {
                next.insert(key, effective);
                if next.len() == MAX_LIST_ENTRIES {
                    break 'subjects;
                }
            }
        }
    }
    if !next.is_empty() {
        world.insert_resource(CompanyMood(next));
    }
}

pub(crate) fn rows(world: &World) -> Vec<(SimId, SimId, u16)> {
    let Some(mood) = world.get_resource::<CompanyMood>() else {
        return Vec::new();
    };
    if mood.0.is_empty() {
        return Vec::new();
    }
    let tuning = &world.resource::<Content>().0.tuning;
    let people = live_people(world);
    mood.0
        .iter()
        .filter_map(|(&(subject, other), &units)| {
            let &(entity, position) = people.get(&subject)?;
            let (_, other_position) = people.get(&other)?;
            world.get::<Needs>(entity)?;
            raw_proximity(&position, other_position, tuning.mood_relationship_radius)?;
            let feeling = world.get::<Relationships>(entity)?.feeling(other);
            qualifying_feeling(feeling, tuning.mood_relationship_min_affinity)
                .then_some((subject, other, units))
        })
        .collect()
}

pub(crate) fn forget(world: &mut World, subject: SimId, other: SimId) {
    if let Some(mut mood) = world.get_resource_mut::<CompanyMood>() {
        mood.0.remove(&(subject, other));
    }
}

pub(crate) fn forget_person(world: &mut World, person: SimId) {
    if let Some(mut mood) = world.get_resource_mut::<CompanyMood>() {
        mood.0
            .retain(|&(subject, companion), _| subject != person && companion != person);
    }
}

pub(crate) fn from_validated_rows(
    world: &mut World,
    rows: impl IntoIterator<Item = (SimId, SimId, u16)>,
) {
    let entries = rows
        .into_iter()
        .map(|(subject, other, units)| ((subject, other), units))
        .collect::<BTreeMap<_, _>>();
    world.remove_resource::<CompanyMood>();
    if !entries.is_empty() {
        world.insert_resource(CompanyMood(entries));
    }
}

pub(crate) fn hash(world: &World, hash: &mut FnvHasher) {
    let rows = rows(world);
    if rows.is_empty() {
        return;
    }
    hash.write_bytes(b"company-mood-v1");
    hash.write_u64(rows.len() as u64);
    for (subject, other, units) in rows {
        hash.write_u64(u64::from(subject.0));
        hash.write_u64(u64::from(other.0));
        hash.write_bytes(&units.to_le_bytes());
    }
}

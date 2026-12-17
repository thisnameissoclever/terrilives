//! Personal honesty lookups, sparse deviation capture/restore, and sparse world hashing.
use bevy_ecs::prelude::*;
use terri_core::{Agent, FnvHasher, Honesty, SimId};

pub(crate) fn of(world: &World, entity: Entity) -> Honesty {
    world.get::<Honesty>(entity).copied().unwrap_or_else(|| {
        world.get::<SimId>(entity).copied().map_or_else(
            || Honesty::new(50).expect("50 is valid honesty"),
            Honesty::initial,
        )
    })
}

pub(crate) fn deviations(world: &World) -> Vec<(u32, u8)> {
    let mut values = world
        .try_query_filtered::<(&SimId, &Honesty), With<Agent>>()
        .map(|mut q| {
            q.iter(world)
                .filter(|(id, value)| **value != Honesty::initial(**id))
                .map(|(id, value)| (id.0, value.value()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    values.sort_unstable();
    values
}

pub(crate) fn restore(world: &mut World, values: Vec<(u32, u8)>) -> Result<(), crate::SaveError> {
    if values.windows(2).any(|p| p[0].0 >= p[1].0) {
        return Err(crate::SaveError::InvalidValue);
    }
    let people: Vec<_> = world
        .query_filtered::<(Entity, &SimId), With<Agent>>()
        .iter(world)
        .map(|(e, id)| (e, id.0))
        .collect();
    if values.len() > people.len() {
        return Err(crate::SaveError::InvalidValue);
    }
    for (id, value) in values {
        let value = Honesty::new(value).ok_or(crate::SaveError::InvalidValue)?;
        let entity = people
            .iter()
            .find(|(_, known)| *known == id)
            .map(|(e, _)| *e)
            .ok_or(crate::SaveError::InvalidEntityReference)?;
        world.entity_mut(entity).insert(value);
    }
    Ok(())
}

pub(crate) fn hash(world: &World, hasher: &mut FnvHasher) {
    let values = deviations(world);
    if values.is_empty() {
        return;
    }
    hasher.write_bytes(b"honesty-v1");
    hasher.write_u64(values.len() as u64);
    for (id, value) in values {
        hasher.write_u64(u64::from(id));
        hasher.write_u64(u64::from(value));
    }
}

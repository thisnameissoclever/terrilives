use std::collections::BTreeMap;

use bevy_ecs::prelude::World;
use terri_core::{
    Agent, Needs, Position, Relationships, SaveSnapshotV35, SavedCompanyMood, SimId, SimName,
};

use super::{v33, Carried, SaveError, MAX_LIST_ENTRIES};
use crate::{company_mood, Content, Sim};

fn rows(world: &World) -> Vec<SavedCompanyMood> {
    company_mood::rows(world)
        .into_iter()
        .map(|(subject, companion, units)| SavedCompanyMood {
            subject,
            companion,
            units,
        })
        .collect()
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV35 {
    SaveSnapshotV35 {
        previous: v33::capture(sim),
        company_mood: rows(sim.world()),
    }
}

pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV35 {
    SaveSnapshotV35 {
        previous: v33::capture_without_commands(sim),
        company_mood: rows(sim.world()),
    }
}

fn validate_shape(rows: &[SavedCompanyMood]) -> Result<(), SaveError> {
    if rows.len() > MAX_LIST_ENTRIES
        || rows.windows(2).any(|pair| {
            (pair[0].subject, pair[0].companion) >= (pair[1].subject, pair[1].companion)
        })
        || rows.iter().any(|row| {
            row.subject == row.companion || !(1..=company_mood::MAX_PROXIMITY).contains(&row.units)
        })
    {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

fn compatible_rows(
    world: &World,
    rows: &[SavedCompanyMood],
) -> Result<Vec<(SimId, SimId, u16)>, SaveError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = world
        .try_query::<(
            &Agent,
            &SimId,
            &SimName,
            &Position,
            Option<&Needs>,
            Option<&Relationships>,
        )>()
        .ok_or(SaveError::InvalidEntityReference)?;
    let living: BTreeMap<_, _> = query
        .iter(world)
        .map(|(_, id, _, position, needs, relationships)| (*id, (position, needs, relationships)))
        .collect();
    let content = world.resource::<Content>().0;
    let tuning = &content.tuning;
    let mut retained = Vec::new();
    for row in rows {
        let (position, needs, relationships) = living
            .get(&row.subject)
            .ok_or(SaveError::InvalidEntityReference)?;
        let (companion, _, _) = living
            .get(&row.companion)
            .ok_or(SaveError::InvalidEntityReference)?;
        let feeling = relationships.map_or(0.0, |feelings| feelings.feeling(row.companion));
        if needs.is_none()
            || !company_mood::qualifying_feeling(feeling, 0.0)
            || company_mood::raw_proximity(position, companion, tuning.mood_relationship_radius)
                .is_none()
        {
            return Err(SaveError::InvalidValue);
        }

        // The saved relationship can be valid under an earlier threshold.
        if content.company_mood.fade_units_per_minute > 0
            && company_mood::qualifying_feeling(feeling, tuning.mood_relationship_min_affinity)
        {
            retained.push((row.subject, row.companion, row.units));
        }
    }
    Ok(retained)
}

pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    let rows = rows(world);
    validate_shape(&rows)?;
    compatible_rows(world, &rows).map(|_| ())
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV35,
    content: &'static terri_data::ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV35 {
        previous,
        company_mood,
    } = snapshot;
    validate_shape(&company_mood)?;
    let mut candidate = v33::restore(previous, content, carried)?;
    let rows = compatible_rows(candidate.world(), &company_mood)?;
    company_mood::from_validated_rows(candidate.world_mut(), rows);
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatible_company_tuning_preserves_the_save_and_discards_ineligible_holds() {
        let mut original_content = terri_data::pack().clone();
        original_content.tuning.mood_relationship_min_affinity = 0.10;
        original_content.company_mood.fade_units_per_minute = 1_000;
        let original_content: &'static _ = Box::leak(Box::new(original_content));
        let mut source = Sim::new_with_lot_and_content(16, 16, Content(original_content));
        let subject = source.spawn_agent(Position { x: 2., y: 2. }, 70.);
        let companion = source.spawn_agent(Position { x: 12., y: 2. }, 70.);
        let subject_id = *source.world().get::<SimId>(subject).unwrap();
        let companion_id = *source.world().get::<SimId>(companion).unwrap();
        let mut feelings = Relationships::default();
        feelings.set(companion_id, 0.15);
        source
            .world_mut()
            .entity_mut(subject)
            .insert((SimName("Alex".into()), feelings));
        source
            .world_mut()
            .entity_mut(companion)
            .insert(SimName("Sam".into()));
        company_mood::from_validated_rows(source.world_mut(), [(subject_id, companion_id, 17_000)]);
        let saved = source.save_snapshot_v35();
        assert_eq!(saved.company_mood.len(), 1);

        source
            .world_mut()
            .get_mut::<Relationships>(subject)
            .unwrap()
            .set(companion_id, -0.15);
        let mut malformed = source.save_snapshot_v35();
        assert!(malformed.company_mood.is_empty());
        malformed.company_mood.clone_from(&saved.company_mood);

        for (threshold, rate, holds) in
            [(0.10, 1_000, true), (0.20, 1_000, false), (0.10, 0, false)]
        {
            let mut content = (*original_content).clone();
            content.tuning.mood_relationship_min_affinity = threshold;
            content.company_mood.fade_units_per_minute = rate;
            let mut loaded =
                Sim::new_with_lot_and_content(1, 1, Content(Box::leak(Box::new(content))));
            loaded.load_snapshot_v35(saved.clone()).unwrap();

            let current = loaded.save_snapshot_v35();
            assert_eq!(current.previous, saved.previous);
            let expected_rows = if holds {
                saved.company_mood.as_slice()
            } else {
                &[]
            };
            assert_eq!(current.company_mood.as_slice(), expected_rows);
            let effective =
                company_mood::effective_proximity(loaded.world(), subject_id, companion_id, 0.);
            assert_eq!(effective, if holds { 0.425 } else { 0. });

            assert_eq!(
                loaded.load_snapshot_v35(malformed.clone()),
                Err(SaveError::InvalidValue)
            );
            assert_eq!(loaded.save_snapshot_v35(), current);
        }
    }
}

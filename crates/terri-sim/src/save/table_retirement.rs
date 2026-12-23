//! Retire one historical table command only after restoring its complete source.
use super::{action_refs, v6, SaveError};
use crate::Sim;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Mutex, OnceLock},
};
use terri_core::{SaveSnapshotV6, SavedCommand};
use terri_data::ContentPack;

const MODEL: &str = "dining_table";
const ACTION: &str = "sit_properly";

pub(super) fn compatibility_pack(
    destination: &'static ContentPack,
) -> Result<&'static ContentPack, SaveError> {
    static PACKS: OnceLock<Mutex<BTreeMap<usize, &'static ContentPack>>> = OnceLock::new();
    let mut packs = PACKS
        .get_or_init(Default::default)
        .lock()
        .expect("compatibility cache lock");
    let key = destination as *const ContentPack as usize;
    if let Some(pack) = packs.get(&key) {
        return Ok(pack);
    }
    let old = terri_data::published_pre_books_pack();
    let source = old.object(old.find(MODEL).ok_or(SaveError::InvalidContentReference)?);
    let id = destination
        .find(MODEL)
        .ok_or(SaveError::InvalidContentReference)?;
    let target = destination.object(id);
    let retained_table = target.interactions.len() == 2
        && [
            crate::dining::SIT_PROPERLY,
            crate::dining::TAKE_PREPARED_FOOD,
        ]
        .into_iter()
        .all(|id| target.interactions.iter().any(|action| action.id == id));
    if (!target.interactions.is_empty() && !retained_table)
        || action_refs::object_structure(source, false)
            != action_refs::object_structure(target, false)
        || source
            .roles
            .iter()
            .map(|&r| &old.roles[r as usize])
            .collect::<BTreeSet<_>>()
            != target
                .roles
                .iter()
                .map(|&r| &destination.roles[r as usize])
                .collect::<BTreeSet<_>>()
    {
        return Err(SaveError::IncompatibleContent);
    }
    let mut pack = destination.clone();
    pack.objects[id.0 as usize].interactions = source.interactions.clone();
    // Content holds immutable process-lifetime references. Retain one adapter
    // per destination pack, never per load or per value supplied by a save.
    let pack: &'static ContentPack = Box::leak(Box::new(pack));
    packs.insert(key, pack);
    Ok(pack)
}

pub(super) fn needed(snapshot: &SaveSnapshotV6, content: &ContentPack) -> bool {
    let _ = content;
    snapshot
        .actions
        .objects
        .iter()
        .any(|o| o.model == MODEL && o.interactions == [ACTION])
}

pub(super) fn needed_for_migration(snapshot: &SaveSnapshotV6, content: &ContentPack) -> bool {
    needed(snapshot, content)
        || (content.find(MODEL).is_some_and(|id| {
            content.object(id).interactions.is_empty()
                && crate::action_rows::aliases(content, id).next().is_none()
        }) && snapshot.actions.objects.iter().any(|o| {
            o.model == MODEL
                && o.interactions == [ACTION, crate::dining::TAKE_PREPARED_FOOD]
                && o.advertised_chains.is_empty()
        }))
}

pub(super) fn restore(
    snapshot: SaveSnapshotV6,
    content: &'static ContentPack,
    portals: super::Carried,
    migration: bool,
) -> Result<Sim, SaveError> {
    let source = snapshot
        .actions
        .objects
        .iter()
        .find(|o| o.model == MODEL)
        .ok_or(SaveError::InvalidContentReference)?;
    let empty_destination = content.find(MODEL).is_some_and(|id| {
        content.object(id).interactions.is_empty()
            && crate::action_rows::aliases(content, id).next().is_none()
    });
    // Pre-books migration manifests append the virtual meal row alongside
    // sit_properly; only allow that pair when retiring into an empty table.
    let valid_interactions = source.interactions == [ACTION]
        || (migration
            && empty_destination
            && source.interactions == [ACTION, crate::dining::TAKE_PREPARED_FOOD]);
    if !valid_interactions || !source.advertised_chains.is_empty() {
        return Err(SaveError::InvalidContentReference);
    }
    let compatibility = compatibility_pack(content)?;
    // Restore checks entity ownership, indices, queue identities, books and
    // seat claims before the retired records can erase evidence of corruption.
    let verified = v6::restore_inner(snapshot, compatibility, portals.clone(), migration)?;
    let mut retired = verified.save_snapshot_v6();
    retire(&mut retired);
    retired.actions =
        action_refs::capture_origins(&retired.legacy, content, &retired.chain_origins);
    v6::restore_inner(retired, content, portals, false)
}

fn stop_table_uses(snapshot: &mut terri_core::SaveSnapshotV5) -> (BTreeSet<u32>, BTreeSet<u32>) {
    let tables: BTreeSet<_> = snapshot
        .world
        .entities
        .iter()
        .filter(|e| e.smart_object.as_deref() == Some(MODEL))
        .map(|e| e.index)
        .collect();
    let retired = |object: u32, row: u32| tables.contains(&object) && row == 0;
    let mut stopped = BTreeSet::new();
    let mut released = BTreeSet::new();
    let mut removed_waiters = BTreeSet::new();
    for entity in &mut snapshot.world.entities {
        if entity
            .target
            .is_some_and(|t| retired(t.object, t.interaction))
            || entity
                .eating
                .as_ref()
                .is_some_and(|e| e.object == MODEL && e.interaction == 0)
        {
            stopped.insert(entity.index);
            if let Some(target) = entity.target {
                released.insert(target.object);
            }
            entity.target = None;
            entity.eating = None;
            entity.path = None;
            entity.fumbled_delta_scale = None;
            entity.restless = true;
        }
        if let Some(intents) = &mut entity.intents {
            if intents.iter().any(|i| retired(i.object, i.interaction)) {
                removed_waiters.insert(entity.index);
            }
            intents.retain(|i| !retired(i.object, i.interaction));
        }
        if let Some(memory) = &mut entity.habituation {
            memory.retain(|m| !(m.object == MODEL && m.interaction == 0));
        }
        if let Some(personality) = &mut entity.personality {
            personality
                .dispositions
                .retain(|m| !(m.object == MODEL && m.interaction == 0));
        }
    }
    let claimed: BTreeSet<_> = snapshot
        .world
        .entities
        .iter()
        .filter_map(|e| e.target.map(|t| t.object))
        .collect();
    for entity in &mut snapshot.world.entities {
        if released.contains(&entity.index) && !claimed.contains(&entity.index) {
            entity.reserved = false;
        }
    }
    snapshot.waiting_needs.retain(|(person, target, _)| {
        !(stopped.contains(person) || tables.contains(target) && removed_waiters.contains(person))
    });
    // Ending an action also ends its physical place and published lease.
    // Other diners and media users retain their exact ownership records.
    if let Some(dining) = &mut snapshot.dining {
        dining
            .diners
            .retain(|lease| !stopped.contains(&lease.person));
        dining
            .complaints
            .retain(|(person, _)| !stopped.contains(person));
    }
    snapshot
        .boundaries
        .retain(|b| !b.goal.is_some_and(|(object, row)| retired(object, row)));
    (tables, stopped)
}

pub(super) fn retire_pre_books(snapshot: &mut terri_core::SaveSnapshotV5) {
    let (tables, _) = stop_table_uses(snapshot);
    snapshot.world.queued_commands.retain(|command| !matches!(command,
        SavedCommand::UseObject { object, interaction, .. } | SavedCommand::UseObjectFirst { object, interaction, .. }
        if tables.contains(object) && *interaction == 0));
}

fn retire(snapshot: &mut SaveSnapshotV6) {
    let (tables, stopped) = stop_table_uses(&mut snapshot.legacy);
    snapshot
        .seats
        .retain(|seat| !stopped.contains(&seat.person));
    let retired = |object: u32, row: u32| tables.contains(&object) && row == 0;
    for queue in &mut snapshot.queues {
        queue
            .orders
            .retain(|o| !(tables.contains(&o.target) && o.action == "interaction:sit_properly"));
        // Removing a row-0 dining_table order shifts every later queued entry
        // down in queue.orders; keep chore and cleanup queue_position values
        // synchronized so v6::validate_queues accepts chore-era migrations.
        for (position, order) in queue.orders.iter().enumerate() {
            let Ok(pos) = u32::try_from(position) else {
                continue;
            };
            if let Some(id) = order
                .action
                .strip_prefix("chore:")
                .and_then(|s| s.parse::<u32>().ok())
            {
                if let Some(chores) = &mut snapshot.legacy.chores {
                    if let Some(entry) = chores
                        .orders
                        .iter_mut()
                        .find(|o| o.person == queue.owner && o.id == id)
                    {
                        entry.queue_position = pos;
                    }
                }
            } else if let Some(id) = order
                .action
                .strip_prefix("cleanup:")
                .and_then(|s| s.parse::<u32>().ok())
            {
                if let Some(cleanup) = &mut snapshot.legacy.targeted_cleanup {
                    if let Some(entry) = cleanup.orders.iter_mut().find(|o| {
                        o.person == queue.owner && o.id == id && o.queue_position.is_some()
                    }) {
                        entry.queue_position = Some(pos);
                    }
                }
            }
        }
    }
    let ordinary = std::mem::take(&mut snapshot.legacy.world.queued_commands);
    let mut commands = ordinary.into_iter();
    snapshot.command_order.retain(|row| {
        if row.is_some() { return true; }
        let command = commands.next().expect("validated command order");
        if matches!(&command, SavedCommand::UseObject { object, interaction, .. } | SavedCommand::UseObjectFirst { object, interaction, .. } if retired(*object, *interaction)) { return false; }
        snapshot.legacy.world.queued_commands.push(command);
        true
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn repeated_retirement_loads_reuse_one_pack_per_immutable_destination() {
        let destination = terri_data::pack();
        let first = super::compatibility_pack(destination).unwrap();
        for _ in 0..100 {
            assert!(std::ptr::eq(
                first,
                super::compatibility_pack(destination).unwrap()
            ));
        }
        let other = Box::leak(Box::new(destination.clone()));
        let other_first = super::compatibility_pack(other).unwrap();
        assert!(!std::ptr::eq(first, other_first));
        assert!(std::ptr::eq(
            other_first,
            super::compatibility_pack(other).unwrap()
        ));
    }

    #[test]
    fn compatibility_pack_accepts_reversed_table_actions_and_exposes_row_one_meal() {
        let mut reversed = terri_data::pack().clone();
        let table = reversed.find(super::MODEL).unwrap();
        reversed.objects[table.0 as usize].interactions.reverse();
        let reversed: &'static terri_data::ContentPack = Box::leak(Box::new(reversed));
        let compat = super::compatibility_pack(reversed).unwrap();
        assert!(crate::dining::has_historical_table_meal(
            compat.object(table)
        ));
        assert_eq!(
            super::super::validate_flyout_row(compat, super::MODEL, 1, false),
            Ok(())
        );
    }

    fn empty_table_pack() -> &'static terri_data::ContentPack {
        let mut pack = terri_data::pack().clone();
        let table = pack.find(super::MODEL).unwrap();
        pack.objects[table.0 as usize].interactions.clear();
        Box::leak(Box::new(pack))
    }

    fn published_pre_books_snapshot() -> terri_core::SaveSnapshotV5 {
        let sim = crate::Sim::new_household_with_content(
            crate::Content(terri_data::published_pre_books_pack()),
            1,
        );
        let snapshot = sim.save_snapshot_v5();
        assert!(
            snapshot.skills.is_some()
                && snapshot.affinities.is_none()
                && snapshot.targeted_cleanup.is_none()
                && snapshot.chores.is_none()
                && snapshot.grime.is_none(),
            "expected published_pre_books snapshot to hit the published_pre_books migration arm"
        );
        assert!(
            snapshot
                .world
                .entities
                .iter()
                .any(|e| e.smart_object.as_deref() == Some(super::MODEL)),
            "expected shipped lot to place a dining table"
        );
        snapshot
    }

    #[test]
    fn books_migration_retires_published_pre_books_table_into_empty_destination() {
        let destination = empty_table_pack();
        let snapshot = published_pre_books_snapshot();
        let restored = super::super::books_migration::restore(
            super::super::books_migration::LegacySnapshot::V5(Box::new(snapshot.clone())),
            destination,
            super::super::Carried::default(),
        );
        let restored_sim = restored.expect(
            "expected empty-interaction dining_table migration to succeed without row-1 meal refs",
        );
        let round_trip = restored_sim.save_snapshot_v6();
        let table_manifest = round_trip
            .actions
            .objects
            .iter()
            .find(|o| o.model == super::MODEL)
            .expect("table manifest present after round trip");
        assert!(table_manifest.interactions.is_empty());
        assert_eq!(
            super::v6::restore(round_trip, destination, super::super::Carried::default()).err(),
            None,
            "expected migrated empty-destination save to round-trip through v6::restore"
        );

        let frozen = terri_data::published_pre_books_pack();
        let mut legacy = snapshot;
        super::retire_pre_books(&mut legacy);
        let actions = super::action_refs::capture(&legacy, frozen);
        let two_row = terri_core::SaveSnapshotV6 {
            recipe_orders: Vec::new(),
            chain_origins: crate::recipe_actions::historical(&legacy).unwrap(),
            queues: super::v6::historical_queues(&legacy, &actions),
            command_order: vec![None; legacy.world.queued_commands.len()],
            legacy,
            actions,
            books: crate::books::BookLibrary::new(0).state().clone(),
            seats: vec![],
            reading: vec![],
            pending_shifts: vec![],
        };
        assert!(super::needed_for_migration(&two_row, destination));
        assert!(!super::needed(&two_row, destination));
        assert_eq!(
            super::restore(
                two_row.clone(),
                destination,
                super::super::Carried::default(),
                false
            )
            .err(),
            Some(super::SaveError::InvalidContentReference)
        );
        assert_eq!(
            super::restore(
                two_row,
                terri_data::pack(),
                super::super::Carried::default(),
                true
            )
            .err(),
            Some(super::SaveError::InvalidContentReference)
        );
    }

    #[test]
    fn books_migration_rejects_row_one_meal_ref_into_empty_destination() {
        let destination = empty_table_pack();
        let mut snapshot = published_pre_books_snapshot();
        let person = snapshot
            .world
            .entities
            .iter()
            .position(|entity| entity.agent)
            .expect("shipped lot has a person");
        snapshot.world.entities[person]
            .habituation
            .get_or_insert_with(Vec::new)
            .push(terri_core::SavedHabituation {
                object: super::MODEL.into(),
                interaction: 1,
                value: 0.25,
            });
        let result = super::super::books_migration::restore(
            super::super::books_migration::LegacySnapshot::V5(Box::new(snapshot)),
            destination,
            super::super::Carried::default(),
        );
        assert_eq!(
            result.err(),
            Some(super::SaveError::InvalidContentReference)
        );
    }

    #[test]
    fn books_migration_reindexes_chore_and_cleanup_orders_after_table_retirement() {
        let destination = empty_table_pack();
        let sim = crate::Sim::new_household_with_content(
            crate::Content(terri_data::latest_pre_books_pack()),
            1,
        );
        let mut snapshot = sim.save_snapshot_v5();
        assert!(
            terri_data::is_latest_pre_books_pack(terri_data::latest_pre_books_pack()),
            "expected latest_pre_books_pack to skip retire_pre_books"
        );
        let table = snapshot
            .world
            .entities
            .iter()
            .find(|e| e.smart_object.as_deref() == Some(super::MODEL))
            .map(|e| e.index)
            .expect("shipped lot has a dining table");
        let person_pos = snapshot
            .world
            .entities
            .iter()
            .position(|e| e.agent)
            .expect("shipped lot has a person");
        let person = snapshot.world.entities[person_pos].index;
        snapshot.world.entities[person_pos]
            .intents
            .get_or_insert_with(Vec::new)
            .insert(
                0,
                terri_core::SavedIntent {
                    object: table,
                    interaction: 0,
                },
            );
        let chores = snapshot
            .chores
            .get_or_insert_with(terri_core::chores::SavedChores::default);
        let chore_id = chores.next_order;
        chores.next_order += 1;
        chores.orders.push(terri_core::chores::ChoreOrder {
            id: chore_id,
            person,
            key: terri_core::chores::ChoreKey {
                kind: terri_core::chores::ChoreKind::Dishes,
                target: 0,
            },
            queue_position: 1,
        });
        let cleanup = snapshot
            .targeted_cleanup
            .get_or_insert_with(terri_core::save::SavedTargetedCleanup::default);
        let cleanup_id = cleanup.next_order;
        cleanup.next_order += 1;
        cleanup.orders.push(terri_core::save::SavedCleanupOrder {
            id: cleanup_id,
            person,
            surface: table,
            dishes: None,
            queue_position: Some(2),
        });

        let migrated = super::super::books_migration::restore(
            super::super::books_migration::LegacySnapshot::V5(Box::new(snapshot)),
            destination,
            super::super::Carried::default(),
        )
        .expect("expected latest_pre_books migration with queued chore and cleanup behind sit_properly to succeed");
        let round_trip = migrated.save_snapshot_v6();
        let queue = round_trip
            .queues
            .iter()
            .find(|q| q.owner == person)
            .expect("person queue preserved");
        assert!(
            !queue
                .orders
                .iter()
                .any(|o| o.target == table && o.action == "interaction:sit_properly"),
            "retired sit_properly intent should be removed"
        );
        let chore_pos = round_trip
            .legacy
            .chores
            .as_ref()
            .and_then(|c| c.orders.iter().find(|o| o.id == chore_id))
            .map(|o| o.queue_position);
        let cleanup_pos = round_trip
            .legacy
            .targeted_cleanup
            .as_ref()
            .and_then(|c| c.orders.iter().find(|o| o.id == cleanup_id))
            .and_then(|o| o.queue_position);
        assert_eq!(chore_pos, Some(0));
        assert_eq!(cleanup_pos, Some(1));
        assert_eq!(
            super::v6::restore(round_trip, destination, super::super::Carried::default()).err(),
            None
        );
    }
}

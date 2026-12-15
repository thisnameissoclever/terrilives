//! Schema 40: persistent neighborhood cast, on-lot visitors, met registry,
//! active gatherings, and queued gathering commands (issue #396).

use super::{v18, v39, Carried, SaveError, MAX_LIST_ENTRIES};
use crate::Sim;
use bevy_ecs::prelude::World;
use terri_core::neighborhood::SavedGatheringCommand;
use terri_core::{
    Agent, AtWork, Career, CommandQueue, Commuting, SaveSnapshotV40, SimCommand, SimId, Visitor,
};
use terri_data::ContentPack;

fn queued(sim: &Sim) -> Vec<(u32, SavedGatheringCommand)> {
    sim.world()
        .resource::<CommandQueue>()
        .as_slice()
        .iter()
        .filter(|command| !v18::is_career_minigame_command(command))
        .enumerate()
        .filter_map(|(position, command)| match command {
            SimCommand::ScheduleGathering {
                host,
                start_hour,
                guest_sim_ids,
                include_plus_ones,
            } => Some((
                position as u32,
                SavedGatheringCommand::Schedule {
                    host: *host,
                    start_hour: *start_hour,
                    guest_sim_ids: guest_sim_ids.clone(),
                    include_plus_ones: include_plus_ones.clone(),
                },
            )),
            SimCommand::IntroduceGatheringGuest {
                actor,
                guest_sim_id,
                target_sim_id,
            } => Some((
                position as u32,
                SavedGatheringCommand::Introduce {
                    actor: *actor,
                    guest_sim_id: *guest_sim_id,
                    target_sim_id: *target_sim_id,
                },
            )),
            SimCommand::CallGatheringDinner { actor } => Some((
                position as u32,
                SavedGatheringCommand::CallDinner { actor: *actor },
            )),
            SimCommand::EndGathering { cancel } => Some((
                position as u32,
                SavedGatheringCommand::End { cancel: *cancel },
            )),
            _ => None,
        })
        .collect()
}

fn visitors(sim: &Sim) -> Vec<u32> {
    let world = sim.world();
    let mut indices: Vec<u32> = world
        .try_query_filtered::<bevy_ecs::prelude::Entity, (bevy_ecs::query::With<Agent>, bevy_ecs::query::With<Visitor>)>()
        .map_or_else(Vec::new, |mut q| q.iter(world).map(|e| e.index_u32()).collect());
    indices.sort_unstable();
    indices
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV40 {
    SaveSnapshotV40 {
        previous: v39::capture(sim),
        visitors: visitors(sim),
        neighborhood: crate::neighborhood::snapshot(sim.world()),
        gatherings: crate::gatherings::snapshot(sim.world()),
        met_sims: crate::neighborhood::snapshot_met(sim.world()),
        queued_gathering_commands: queued(sim),
    }
}

/// Captures a transaction baseline without modifying the live input queue.
pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV40 {
    SaveSnapshotV40 {
        previous: v39::capture_without_commands(sim),
        visitors: visitors(sim),
        neighborhood: crate::neighborhood::snapshot(sim.world()),
        gatherings: crate::gatherings::snapshot(sim.world()),
        met_sims: crate::neighborhood::snapshot_met(sim.world()),
        queued_gathering_commands: Vec::new(),
    }
}

pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    if let Some(mut q) = world.try_query_filtered::<(
        bevy_ecs::prelude::Entity,
        &SimId,
    ), (bevy_ecs::query::With<Agent>, bevy_ecs::query::With<Visitor>)>()
    {
        let beds = world.get_resource::<crate::beds::BedAssignments>();
        for (entity, sim) in q.iter(world) {
            if world.get::<Career>(entity).is_some()
                || world.get::<AtWork>(entity).is_some()
                || world.get::<Commuting>(entity).is_some()
                || world.get::<terri_core::Selected>(entity).is_some()
                || beds.is_some_and(|b| b.assigned_to(*sim).is_some())
            {
                return Err(SaveError::InvalidValue);
            }
        }
    }
    Ok(())
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV40,
    content: &'static ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV40 {
        previous,
        visitors,
        neighborhood,
        gatherings,
        met_sims,
        queued_gathering_commands,
    } = snapshot;
    if visitors.windows(2).any(|p| p[0] >= p[1]) {
        return Err(SaveError::InvalidValue);
    }
    if queued_gathering_commands.len() > MAX_LIST_ENTRIES {
        return Err(SaveError::TooManyCommands);
    }
    for (_, cmd) in &queued_gathering_commands {
        if let SavedGatheringCommand::Schedule {
            guest_sim_ids,
            include_plus_ones,
            ..
        } = cmd
        {
            if guest_sim_ids.len() > MAX_LIST_ENTRIES || include_plus_ones.len() > MAX_LIST_ENTRIES
            {
                return Err(SaveError::InvalidValue);
            }
        }
    }

    let mut candidate = v39::restore(previous, content, carried)?;
    let world = candidate.world_mut();
    for raw_index in visitors {
        let Some(entity) = bevy_ecs::entity::EntityIndex::from_raw_u32(raw_index)
            .map(|idx| world.entities().resolve_from_index(idx))
            .filter(|e| world.get_entity(*e).is_ok())
        else {
            return Err(SaveError::InvalidEntityReference);
        };
        if world.get::<Agent>(entity).is_none() {
            return Err(SaveError::InvalidEntityReference);
        }
        world.entity_mut(entity).insert(Visitor);
    }

    validate_live(candidate.world())?;
    crate::neighborhood::validate_and_restore(candidate.world_mut(), neighborhood, met_sims)?;
    crate::gatherings::restore(candidate.world_mut(), gatherings)?;

    let commands = queued_gathering_commands
        .into_iter()
        .map(|(position, cmd)| {
            let live = match cmd {
                SavedGatheringCommand::Schedule {
                    host,
                    start_hour,
                    guest_sim_ids,
                    include_plus_ones,
                } => SimCommand::ScheduleGathering {
                    host,
                    start_hour,
                    guest_sim_ids,
                    include_plus_ones,
                },
                SavedGatheringCommand::Introduce {
                    actor,
                    guest_sim_id,
                    target_sim_id,
                } => SimCommand::IntroduceGatheringGuest {
                    actor,
                    guest_sim_id,
                    target_sim_id,
                },
                SavedGatheringCommand::CallDinner { actor } => {
                    SimCommand::CallGatheringDinner { actor }
                }
                SavedGatheringCommand::End { cancel } => SimCommand::EndGathering { cancel },
            };
            (position, live)
        })
        .collect();
    v18::place_by_position(&mut candidate, commands, content)?;
    candidate.sync_render_buffer_after_commands();
    Ok(candidate)
}

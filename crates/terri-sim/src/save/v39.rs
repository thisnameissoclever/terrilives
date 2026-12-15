//! Schema 39: personal honesty, household card games, and queued card commands (issue #394).

use super::{v18, v38, Carried, SaveError, MAX_LIST_ENTRIES};
use crate::Sim;
use bevy_ecs::prelude::World;
use terri_core::{card_games::SavedCardCommand, CommandQueue, SaveSnapshotV39, SimCommand};
use terri_data::ContentPack;

fn queued(sim: &Sim) -> Vec<(u32, SavedCardCommand)> {
    sim.world()
        .resource::<CommandQueue>()
        .as_slice()
        .iter()
        .filter(|command| {
            !v18::is_gathering_command(command) && !v18::is_career_minigame_command(command)
        })
        .enumerate()
        .filter_map(|(position, command)| match command {
            SimCommand::StartCardGame {
                host,
                table,
                guests,
                duration_ticks,
            } => Some((
                position as u32,
                SavedCardCommand::Start {
                    host: *host,
                    table: *table,
                    guests: guests.clone(),
                    duration_ticks: *duration_ticks,
                },
            )),
            SimCommand::EndCardGame { session_id } => Some((
                position as u32,
                SavedCardCommand::End {
                    session_id: *session_id,
                },
            )),
            _ => None,
        })
        .collect()
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV39 {
    SaveSnapshotV39 {
        previous: v38::capture(sim),
        honesty: crate::honesty::deviations(sim.world()),
        card_games: crate::card_games::snapshot(sim.world()),
        queued_card_commands: queued(sim),
    }
}

/// Captures a transaction baseline without modifying the live input queue.
pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV39 {
    SaveSnapshotV39 {
        previous: v38::capture_without_commands(sim),
        honesty: crate::honesty::deviations(sim.world()),
        card_games: crate::card_games::snapshot(sim.world()),
        queued_card_commands: Vec::new(),
    }
}

pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    crate::card_games::validate_live(world)
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV39,
    content: &'static ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV39 {
        previous,
        honesty,
        card_games,
        queued_card_commands,
    } = snapshot;
    if queued_card_commands.len() > MAX_LIST_ENTRIES {
        return Err(SaveError::TooManyCommands);
    }
    for (_, cmd) in &queued_card_commands {
        if let SavedCardCommand::Start { guests, .. } = cmd {
            if guests.len() > MAX_LIST_ENTRIES {
                return Err(SaveError::InvalidValue);
            }
        }
    }
    let mut candidate = v38::restore(previous, content, carried)?;
    crate::honesty::restore(candidate.world_mut(), honesty)?;
    crate::card_games::restore(candidate.world_mut(), card_games)?;
    let commands = queued_card_commands
        .into_iter()
        .map(|(position, cmd)| {
            let live = match cmd {
                SavedCardCommand::Start {
                    host,
                    table,
                    guests,
                    duration_ticks,
                } => SimCommand::StartCardGame {
                    host,
                    table,
                    guests,
                    duration_ticks,
                },
                SavedCardCommand::End { session_id } => SimCommand::EndCardGame { session_id },
            };
            (position, live)
        })
        .collect();
    v18::place_by_position(&mut candidate, commands, content)?;
    candidate.sync_render_buffer_after_commands();
    Ok(candidate)
}

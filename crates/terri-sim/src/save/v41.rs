//! Schema 41: optional career shift minigames and queued minigame commands (issue #397).

use super::{v18, v40, Carried, SaveError, MAX_LIST_ENTRIES};
use crate::Sim;
use bevy_ecs::prelude::World;
use terri_core::career_minigames::SavedCareerMinigameCommand;
use terri_core::{CommandQueue, SaveSnapshotV41, SimCommand};
use terri_data::ContentPack;

fn queued(sim: &Sim) -> Vec<(u32, SavedCareerMinigameCommand)> {
    sim.world()
        .resource::<CommandQueue>()
        .as_slice()
        .iter()
        .enumerate()
        .filter_map(|(position, command)| match command {
            SimCommand::SetCareerMinigamesEnabled { enabled } => Some((
                position as u32,
                SavedCareerMinigameCommand::SetEnabled { enabled: *enabled },
            )),
            SimCommand::DismissCareerMinigame { offer_id, expired } => Some((
                position as u32,
                SavedCareerMinigameCommand::Dismiss {
                    offer_id: *offer_id,
                    expired: *expired,
                },
            )),
            SimCommand::SettleCareerMinigame {
                offer_id,
                bonus_cents,
                score,
                max_score,
            } => Some((
                position as u32,
                SavedCareerMinigameCommand::Settle {
                    offer_id: *offer_id,
                    bonus_cents: *bonus_cents,
                    score: *score,
                    max_score: *max_score,
                },
            )),
            _ => None,
        })
        .collect()
}

pub(crate) fn capture(sim: &Sim) -> SaveSnapshotV41 {
    SaveSnapshotV41 {
        previous: v40::capture(sim),
        career_minigames: crate::career_minigames::snapshot(sim.world()),
        queued_career_minigame_commands: queued(sim),
    }
}

/// Captures a transaction baseline without modifying the live input queue.
pub(crate) fn capture_without_commands(sim: &Sim) -> SaveSnapshotV41 {
    SaveSnapshotV41 {
        previous: v40::capture_without_commands(sim),
        career_minigames: crate::career_minigames::snapshot(sim.world()),
        queued_career_minigame_commands: Vec::new(),
    }
}

pub(crate) fn validate_live(world: &World) -> Result<(), SaveError> {
    crate::career_minigames::validate_live(world)
}

pub(crate) fn restore(
    snapshot: SaveSnapshotV41,
    content: &'static ContentPack,
    carried: Carried,
) -> Result<Sim, SaveError> {
    let SaveSnapshotV41 {
        previous,
        career_minigames,
        queued_career_minigame_commands,
    } = snapshot;
    if queued_career_minigame_commands.len() > MAX_LIST_ENTRIES {
        return Err(SaveError::TooManyCommands);
    }

    let mut candidate = v40::restore(previous, content, carried)?;
    crate::career_minigames::restore(candidate.world_mut(), career_minigames)?;

    let commands = queued_career_minigame_commands
        .into_iter()
        .map(|(position, cmd)| {
            let live = match cmd {
                SavedCareerMinigameCommand::SetEnabled { enabled } => {
                    SimCommand::SetCareerMinigamesEnabled { enabled }
                }
                SavedCareerMinigameCommand::Dismiss { offer_id, expired } => {
                    SimCommand::DismissCareerMinigame { offer_id, expired }
                }
                SavedCareerMinigameCommand::Settle {
                    offer_id,
                    bonus_cents,
                    score,
                    max_score,
                } => SimCommand::SettleCareerMinigame {
                    offer_id,
                    bonus_cents,
                    score,
                    max_score,
                },
            };
            (position, live)
        })
        .collect();
    v18::place_by_position(&mut candidate, commands, content)?;
    candidate.sync_render_buffer_after_commands();
    Ok(candidate)
}

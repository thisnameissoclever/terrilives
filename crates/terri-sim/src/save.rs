//! Simulation snapshot capture, validation, and reconstruction.

use crate::systems::chain::CHAIN_STEP;
#[cfg(test)]
use crate::{default_action_sockets, ForegroundSprite, ResolvedActionSockets};
use crate::{portals::ActivePortals, Content, Sim};
use bevy_ecs::{
    entity::EntityIndex,
    prelude::{Entity, World},
};
#[cfg(test)]
use terri_core::SpriteVariant;
use terri_core::{
    Agent, AtWork, Blocked, Career, Carrying, ChainState, CommandQueue, Commuting,
    ConversationVoice, Eating, Fumbled, Funds, Habituation, Hobbies, Intent, IntentQueue, Needs,
    Path, Personality, Position, Relationships, Reserved, Restless, Satisfaction, SaveSnapshotV1,
    SavedChainState, SavedCommand, SavedConversationVoice, SavedEating, SavedEntity,
    SavedHabituation, SavedIntent, SavedPath, SavedPersonality, SavedPosition, SavedSocialising,
    SavedTarget, SavedTraitState, Selected, SimClock, SimCommand, SimId, SimIdAllocator, SimName,
    SimRng, SmartObject, Socialising, StepWork, Target, TileGrid, Traits, Wander, NEED_MAX,
    NEED_MIN,
};
use terri_data::{ContentPack, ObjectDefId};

const MAX_TILES: usize = 1_048_576;
pub(super) const MAX_ENTITIES: usize = 100_000;

/// What the running game hands a restore besides the payload: the portal
/// rows it keeps live, and the lot frame a schema-thirteen payload carries.
/// The frame goes into the candidate world before the grid, the walls, the
/// people and the front door are rebuilt, because every one of them reads
/// it (land expansion, issue 254).
/// Each save schema owns the actor identities it can represent. Household-only
/// relationships keep their separate stable-person checks in either mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ActorReferences {
    #[default]
    Household,
    SavedAgents,
}

impl ActorReferences {
    fn validate(self, snapshot: &SaveSnapshotV1, content: &ContentPack) -> Result<(), SaveError> {
        match self {
            Self::Household => validate_snapshot(snapshot, content),
            Self::SavedAgents => validate_snapshot_with_actor_refs(snapshot, content, self),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Carried {
    pub portals: Option<ActivePortals>,
    pub lot_frame: Option<crate::lot_frame::LotFrame>,
    pub rooms: Option<terri_core::rooms::SavedRooms>,
    pub room_mode: crate::rooms::RoomReferenceMode,
    /// The schema selects its actor references before any source validation.
    pub actor_references: ActorReferences,
    /// Selected only by the outer schema-twenty reader.
    pub current_fight_topics: bool,
    /// Only the Career envelope can represent a shift registered before its start.
    pub pre_registered_shifts: bool,
    pub manual_work_trips: Option<Vec<(u32, u64)>>,
    pub surfaces: Option<terri_core::WorldSurfaces>,
    pub commutes: Option<Vec<(u32, u8)>>,
    pub pools: Option<Vec<terri_core::save_editable_v22::SavedPoolEpisode>>,
    pub baths: Option<Vec<terri_core::save_editable_v23::SavedBathEpisode>>,
    /// Apply the historical pay increase when this producer predates bills.
    pub wage_migration: bool,
}

impl Carried {
    /// For loading a payload: the running game's portals and no frame,
    /// which is all any schema below thirteen carries.
    pub(crate) fn for_load(world: &World) -> Self {
        Self {
            portals: world.get_resource::<ActivePortals>().copied(),
            lot_frame: None,
            rooms: None,
            room_mode: crate::rooms::RoomReferenceMode::Legacy,
            actor_references: ActorReferences::Household,
            current_fight_topics: false,
            pre_registered_shifts: false,
            manual_work_trips: None,
            surfaces: None,
            commutes: None,
            pools: None,
            baths: None,
            wage_migration: false,
        }
    }

    /// For loading a save from schema fourteen to twenty-one, which holds
    /// pay from before issue 298's raise: [`Self::for_load`] with the pay
    /// migration selected ([WB-save] in
    /// `docs/specs/2026-10-18-wages-and-bills.md`).
    pub(crate) fn for_older_load(world: &World) -> Self {
        Self {
            wage_migration: true,
            ..Self::for_load(world)
        }
    }

    /// For rebuilding the live world from a capture of itself: its portals
    /// and its frame, so a grown lot comes back grown.
    pub(crate) fn for_rebuild(world: &World) -> Self {
        Self {
            portals: world.get_resource::<ActivePortals>().copied(),
            lot_frame: world.get_resource::<crate::lot_frame::LotFrame>().copied(),
            rooms: world
                .get_resource::<terri_core::rooms::SavedRooms>()
                .cloned(),
            room_mode: world
                .get_resource::<crate::rooms::RoomReferenceMode>()
                .copied()
                .unwrap_or_default(),
            actor_references: ActorReferences::Household,
            current_fight_topics: false,
            pre_registered_shifts: false,
            manual_work_trips: None,
            surfaces: world.get_resource::<terri_core::WorldSurfaces>().cloned(),
            commutes: crate::world_geometry::current(world)
                .then(|| ordinary_world::commutes(world)),
            pools: Some(crate::pool::capture(world)),
            baths: Some(crate::bath::capture(world)),
            wage_migration: false,
        }
    }
}
pub(crate) const MAX_LIST_ENTRIES: usize = 100_000;
/// The most bytes any saved name may hold; the loader refuses a save with
/// a longer one. Public so the wasm boundary can refuse a queued command
/// whose name would make the next save unloadable ([CS-command]).
pub const MAX_TEXT_BYTES: usize = 1_024;
const LEGACY_HOUSEHOLD_NAMES: [&str; 3] = ["Terri", "Doug", "Nadia"];
const AQUARIUM_BIKE_PERSISTENCE_KEYS: [&str; 2] = ["moving_box", "reference_shelf"];

mod action_refs;
pub(super) mod affinities;
pub(super) mod architecture;
mod bathtub;
#[cfg(test)]
mod bathtub_tests;
pub(crate) mod books_migration;
pub(super) mod chronotype;
pub(crate) mod editable_v21;
pub(crate) mod editable_v22;
pub(crate) mod editable_v23;
pub(crate) mod editable_v24;
mod meal_migration;
pub(crate) mod ordinary_world;
pub(super) mod self_preservation;
pub(super) mod skills;
pub(super) mod sleeping_places;
pub(crate) mod social;
mod table_retirement;
pub(crate) mod v10;
pub(crate) mod v11;
pub(crate) mod v12;
pub(crate) mod v13;
pub(crate) mod v14;
pub(crate) mod v15;
pub(crate) mod v16;
pub(crate) mod v17;
pub(crate) mod v18;
pub(crate) mod v19;
pub(crate) mod v20;
pub(crate) mod v21;
pub(crate) mod v22;
pub(crate) mod v23;
pub(crate) mod v24;
pub(crate) mod v25;
pub(crate) mod v26;
pub(crate) mod v27;
pub(crate) mod v28;
pub(crate) mod v31;
pub(crate) mod v33;
pub(crate) mod v35;
pub(crate) mod v36;
pub(crate) mod v37;
#[cfg(test)]
mod v37_tests;
pub(crate) mod v38;
#[cfg(test)]
mod v38_tests;
pub(crate) mod v39;
#[cfg(test)]
mod v39_tests;
#[cfg(test)]
mod v3_tests;
pub(crate) mod v40;
#[cfg(test)]
mod v40_tests;
pub(crate) mod v41;
#[cfg(test)]
mod v41_tests;
pub(crate) mod v42;
#[cfg(test)]
mod v42_tests;
#[cfg(test)]
pub(crate) use v3_tests::assert_materialized_rear_shell;
pub(crate) mod v6;
#[cfg(test)]
mod v6_tests;
pub(crate) mod wage_migration;
mod wall_migration;
#[cfg(test)]
mod wall_migration_tests;
pub(crate) mod yard;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    IncompatibleContent,
    InvalidGrid,
    TooManyEntities,
    InvalidEntityOrder,
    InvalidEntityReference,
    InvalidContentReference,
    InvalidValue,
    DuplicateSelection,
    InvalidSimIdAllocator,
    TooManyCommands,
    /// The queue holds an admin command, which no save can record
    /// ([AP-save-queue] in `docs/specs/2026-11-20-admin-panel.md`).
    AdminCommandQueued,
    /// An admin change failed its post-condition and the last good world
    /// could not be rebuilt, so the live world holds edits that would not
    /// load ([AP-cmd-drain]).
    AdminSessionBroken,
}

/// [AP-save-queue] item 3: refuse a save whose queue holds an admin command.
/// The command paths make this unreachable, since the only one that stages
/// an admin change drains it in the same call; this is the check that says
/// so loudly if one is ever found, rather than writing a save that leaves it
/// out or panicking inside a capture.
pub(crate) fn refuse_queued_admin(world: &bevy_ecs::world::World) -> Result<(), SaveError> {
    if world
        .resource::<CommandQueue>()
        .as_slice()
        .iter()
        .any(|command| matches!(command, SimCommand::Admin(_)))
    {
        Err(SaveError::AdminCommandQueued)
    } else {
        Ok(())
    }
}

pub(super) fn capture(sim: &Sim) -> SaveSnapshotV1 {
    capture_world(sim.world())
}

/// [`capture`] for anything holding a world, which a lot-edit validator does.
pub(crate) fn capture_world(world: &bevy_ecs::world::World) -> SaveSnapshotV1 {
    let pack = world.resource::<Content>().0;
    let grid = world.resource::<TileGrid>();

    let mut blocked_tiles = Vec::with_capacity(grid.width() * grid.height());
    for y in 0..grid.height() {
        for x in 0..grid.width() {
            blocked_tiles.push(!grid.is_walkable(x as i32, y as i32));
        }
    }

    let mut entities = Vec::with_capacity(world.entities().count_spawned() as usize);
    for raw_index in 0..world.entities().len() {
        let index = EntityIndex::from_raw_u32(raw_index)
            .expect("world entity indices never use the u32::MAX placeholder");
        if world.entities().is_index_spawned(index) {
            let entity = world.entities().resolve_from_index(index);
            entities.push(capture_entity(world.entity(entity), pack));
        }
    }

    // Sparse: only the sims actually carrying pressure. Absent means
    // zero, so a rested household writes nothing.
    let mut sleep_pressure = Vec::new();
    for raw_index in 0..world.entities().len() {
        let index = EntityIndex::from_raw_u32(raw_index)
            .expect("world entity indices never use the u32::MAX placeholder");
        if !world.entities().is_index_spawned(index) {
            continue;
        }
        let entity = world.entities().resolve_from_index(index);
        if let Some(pressure) = world.entity(entity).get::<terri_core::SleepPressure>() {
            if pressure.ticks > 0 {
                sleep_pressure.push((raw_index, pressure.ticks));
            }
        }
    }

    SaveSnapshotV1 {
        sleep_pressure,
        content_fingerprint: terri_data::content_fingerprint(pack),
        tick: world.resource::<SimClock>().tick,
        rng: world.resource::<SimRng>().clone(),
        // Whole dollars, rounded down: the schema-one field predates cents.
        funds: world.resource::<Funds>().dollars(),
        issued_sim_ids: world.resource::<SimIdAllocator>().issued(),
        grid_width: grid.width() as u32,
        grid_height: grid.height() as u32,
        blocked_tiles,
        entities,
        queued_commands: world
            .resource::<CommandQueue>()
            .as_slice()
            .iter()
            .filter(|command| {
                !matches!(
                    command,
                    SimCommand::Book(_)
                        | SimCommand::Character(_)
                        | SimCommand::ConfirmedOrder { .. }
                        // [AP-save-queue]: never saved; `refuse_queued_admin`
                        // is the check that one is never queued at a save.
                        | SimCommand::Admin(_)
                ) && !v18::left_out_of_records(command)
            })
            .map(|command| capture_command(command, pack))
            .collect(),
    }
}

fn capture_entity(entity: bevy_ecs::world::EntityRef<'_>, pack: &ContentPack) -> SavedEntity {
    let object_name = |id: ObjectDefId| {
        pack.objects
            .get(id.0 as usize)
            .expect("live SmartObject points inside its ContentPack")
            .id
            .clone()
    };

    SavedEntity {
        index: entity.id().index_u32(),
        position: entity
            .get::<Position>()
            .map(|p| SavedPosition { x: p.x, y: p.y }),
        agent: entity.get::<Agent>().is_some(),
        smart_object: entity.get::<SmartObject>().map(|o| object_name(o.0)),
        reserved: entity.get::<Reserved>().is_some(),
        path: entity.get::<Path>().map(|path| SavedPath {
            steps: path.steps.clone(),
            cursor: path.cursor as u32,
        }),
        target: entity.get::<Target>().map(|target| SavedTarget {
            object: target.object.index_u32(),
            interaction: target.interaction,
        }),
        eating: entity.get::<Eating>().map(|eating| SavedEating {
            object: object_name(eating.object),
            interaction: eating.interaction,
            remaining_ticks: eating.remaining_ticks,
        }),
        restless: entity.get::<Restless>().is_some(),
        blocked: entity.get::<Blocked>().is_some(),
        wander_pause_ticks: entity.get::<Wander>().map(|wander| wander.pause_ticks),
        selected: entity.get::<Selected>().is_some(),
        intents: entity.get::<IntentQueue>().map(|queue| {
            queue
                .intents()
                .filter(|intent| intent.cleanup.is_none() && intent.chore.is_none())
                .map(|intent| SavedIntent {
                    object: intent.object.index_u32(),
                    interaction: intent.interaction,
                })
                .collect()
        }),
        needs: entity.get::<Needs>().map(|needs| *needs.as_slice()),
        habituation: entity.get::<Habituation>().map(|habituation| {
            habituation
                .entries()
                .iter()
                .map(|(object, interaction, value)| SavedHabituation {
                    object: object_name(*object),
                    interaction: *interaction,
                    value: *value,
                })
                .collect()
        }),
        sim_id: entity.get::<SimId>().map(|id| id.0),
        sim_name: entity.get::<SimName>().map(|name| name.0.clone()),
        personality: entity
            .get::<Personality>()
            .map(|personality| SavedPersonality {
                drain: personality.drain,
                satisfaction: personality.satisfaction,
                dispositions: personality
                    .dispositions()
                    .iter()
                    .map(|(object, interaction, value)| SavedHabituation {
                        object: object_name(*object),
                        interaction: *interaction,
                        value: *value,
                    })
                    .collect(),
            }),
        relationships: entity.get::<Relationships>().map(|relationships| {
            relationships
                .entries()
                .iter()
                .map(|(id, feeling)| (id.0, *feeling))
                .collect()
        }),
        socialising: entity.get::<Socialising>().map(|social| SavedSocialising {
            interaction: social.interaction,
            partner: social.partner.index_u32(),
            remaining_ticks: social.remaining_ticks,
        }),
        conversation_voice: entity
            .get::<ConversationVoice>()
            .map(|voice| SavedConversationVoice {
                first: voice.first,
                second: voice.second,
            }),
        satisfaction: entity.get::<Satisfaction>().map(Satisfaction::value),
        hobbies: entity.get::<Hobbies>().map(|hobbies| hobbies.0.clone()),
        traits: entity.get::<Traits>().map(|traits| {
            traits
                .entries()
                .iter()
                .map(|(index, state)| SavedTraitState {
                    id: pack.traits[*index as usize].id.clone(),
                    state: *state,
                })
                .collect()
        }),
        fumbled_delta_scale: entity.get::<Fumbled>().map(|fumble| fumble.delta_scale),
        career: entity
            .get::<Career>()
            .map(|career| pack.careers[career.0 as usize].id.clone()),
        commuting: entity.get::<Commuting>().is_some(),
        at_work_ticks: entity.get::<AtWork>().map(|work| work.remaining_ticks),
        chain: entity.get::<ChainState>().map(|chain| SavedChainState {
            chain: pack.chains[chain.chain as usize].id.clone(),
            step: chain.step,
            fumble_scale: chain.fumble_scale,
        }),
        carrying: entity
            .get::<Carrying>()
            .map(|item| pack.item_kinds[item.0 as usize].clone()),
        step_work_ticks: entity.get::<StepWork>().map(|work| work.remaining_ticks),
    }
}

fn capture_command(command: &SimCommand, pack: &ContentPack) -> SavedCommand {
    match command {
        SimCommand::CleanChore { agent, key } => SavedCommand::CleanChore {
            agent: *agent,
            key: *key,
        },
        SimCommand::CleanChoreFirst { agent, key } => SavedCommand::CleanChoreFirst {
            agent: *agent,
            key: *key,
        },
        SimCommand::SetChoreProfile {
            agent,
            responsibility,
            preferences,
        } => SavedCommand::SetChoreProfile {
            agent: *agent,
            responsibility: *responsibility,
            preferences: *preferences,
        },
        SimCommand::SetChoreBoard { enabled } => SavedCommand::SetChoreBoard { enabled: *enabled },
        SimCommand::BuyLand { side } => SavedCommand::BuyLand { side: *side },
        SimCommand::AssignCareer { agent, path } => SavedCommand::AssignCareer {
            agent: *agent,
            path: *path,
        },
        SimCommand::QuitCareer { agent } => SavedCommand::QuitCareer { agent: *agent },
        SimCommand::SetCareerAutonomy { change, search } => SavedCommand::SetCareerAutonomy {
            change: *change,
            search: *search,
        },
        SimCommand::Book(_)
        | SimCommand::Character(_)
        | SimCommand::ConfirmedOrder { .. }
        | SimCommand::SetJobSearch { .. }
        | SimCommand::SetCareerChange { .. }
        | SimCommand::AssignCareerShift { .. }
        | SimCommand::ChangeShift { .. }
        | SimCommand::GoToWork { .. }
        | SimCommand::SetCommonIllness { .. }
        | SimCommand::StartCardGame { .. }
        | SimCommand::EndCardGame { .. }
        | SimCommand::ScheduleGathering { .. }
        | SimCommand::IntroduceGatheringGuest { .. }
        | SimCommand::CallGatheringDinner { .. }
        | SimCommand::EndGathering { .. }
        | SimCommand::SetCareerMinigamesEnabled { .. }
        | SimCommand::DismissCareerMinigame { .. }
        | SimCommand::SettleCareerMinigame { .. } => {
            unreachable!("Versioned commands are captured separately")
        }
        SimCommand::Admin(_) => unreachable!("admin commands are filtered out of every capture"),
        SimCommand::SellObject { object } => SavedCommand::SellObject { object: *object },
        SimCommand::BuyObjectInColourway {
            definition,
            x,
            y,
            facing,
            colourway,
        } => SavedCommand::BuyObjectInColourway {
            definition: pack
                .objects
                .get(*definition as usize)
                .map(|object| object.id.clone()),
            x: *x,
            y: *y,
            facing: *facing,
            colourway: pack
                .colourways
                .get(*colourway as usize)
                .map(|colourway| colourway.id.clone()),
        },
        SimCommand::AddHousemate {
            name,
            personality,
            traits,
        } => SavedCommand::AddHousemate {
            name: name.clone(),
            personality: pack
                .personalities
                .get(*personality as usize)
                .map(|personality| personality.id.clone()),
            traits: traits
                .iter()
                .map(|&index| pack.traits.get(index as usize).map(|worn| worn.id.clone()))
                .collect(),
        },
        SimCommand::AddHousemateWithInstinct {
            name,
            personality,
            traits,
            instinct,
        } => SavedCommand::AddHousemateWithInstinct {
            name: name.clone(),
            instinct: *instinct,
            personality: pack
                .personalities
                .get(*personality as usize)
                .map(|personality| personality.id.clone()),
            traits: traits
                .iter()
                .map(|&index| pack.traits.get(index as usize).map(|worn| worn.id.clone()))
                .collect(),
        },
        SimCommand::EditHousemate {
            sim,
            name,
            personality,
            traits,
            ties,
        } => SavedCommand::EditHousemate {
            sim: *sim,
            name: name.clone(),
            personality: personality.map(|index| {
                pack.personalities
                    .get(index as usize)
                    .map(|personality| personality.id.clone())
            }),
            traits: traits
                .iter()
                .map(|&index| pack.traits.get(index as usize).map(|worn| worn.id.clone()))
                .collect(),
            ties: ties.clone(),
        },
        SimCommand::SetColourway { object, colourway } => SavedCommand::SetColourway {
            object: *object,
            colourway: pack
                .colourways
                .get(*colourway as usize)
                .map(|colourway| colourway.id.clone()),
        },
        SimCommand::BuildRoom {
            x0,
            y0,
            x1,
            y1,
            doorway,
        } => SavedCommand::BuildRoom {
            x0: *x0,
            y0: *y0,
            x1: *x1,
            y1: *y1,
            doorway: *doorway,
        },
        SimCommand::BuyObject {
            definition,
            x,
            y,
            facing,
        } => SavedCommand::BuyObject {
            definition: pack
                .objects
                .get(*definition as usize)
                .map(|object| object.id.clone()),
            x: *x,
            y: *y,
            facing: *facing,
        },
        SimCommand::CleanDishes {
            agent,
            surface,
            dishes,
        } => SavedCommand::CleanDishes {
            agent: *agent,
            surface: *surface,
            dishes: dishes.clone(),
        },
        SimCommand::CleanDishesFirst {
            agent,
            surface,
            dishes,
        } => SavedCommand::CleanDishesFirst {
            agent: *agent,
            surface: *surface,
            dishes: dishes.clone(),
        },
        SimCommand::FitWindow { axis, x, y, model } => SavedCommand::FitWindow {
            axis: *axis,
            x: *x,
            y: *y,
            model: *model,
        },
        SimCommand::RemoveWindow { axis, x, y } => SavedCommand::RemoveWindow {
            axis: *axis,
            x: *x,
            y: *y,
        },
        SimCommand::SetWallEdge { axis, x, y, state } => SavedCommand::SetWallEdge {
            axis: *axis,
            x: *x,
            y: *y,
            state: *state,
        },
        SimCommand::SetFloor { x, y, covering } => SavedCommand::SetFloor {
            x: *x,
            y: *y,
            covering: *covering,
        },
        SimCommand::SetDeathEnabled(enabled) => SavedCommand::SetDeathEnabled(*enabled),
        SimCommand::SetBedAssignment { agent, place } => SavedCommand::SetBedAssignment {
            agent: *agent,
            place: *place,
        },
        SimCommand::SetFamilyTie { who, to, relation } => SavedCommand::SetFamilyTie {
            who: *who,
            to: *to,
            relation: *relation,
        },
        SimCommand::PlaceObject {
            object,
            x,
            y,
            facing,
        } => SavedCommand::PlaceObject {
            object: *object,
            x: *x,
            y: *y,
            facing: *facing,
        },
        SimCommand::Select(entity) => SavedCommand::Select(*entity),
        SimCommand::UseObject {
            agent,
            object,
            interaction,
        } => SavedCommand::UseObject {
            agent: *agent,
            object: *object,
            interaction: *interaction,
        },
        SimCommand::CancelIntents { agent } => SavedCommand::CancelIntents { agent: *agent },
        SimCommand::SetSpeed(speed) => SavedCommand::SetSpeed(*speed),
        SimCommand::TalkTo {
            agent,
            target,
            interaction,
        } => SavedCommand::TalkTo {
            agent: *agent,
            target: *target,
            interaction: *interaction,
        },
        SimCommand::UseObjectFirst {
            agent,
            object,
            interaction,
        } => SavedCommand::UseObjectFirst {
            agent: *agent,
            object: *object,
            interaction: *interaction,
        },
        SimCommand::TalkToFirst {
            agent,
            target,
            interaction,
        } => SavedCommand::TalkToFirst {
            agent: *agent,
            target: *target,
            interaction: *interaction,
        },
    }
}

pub(super) fn restore(
    snapshot: SaveSnapshotV1,
    content: &'static ContentPack,
    active_portals: Carried,
) -> Result<Sim, SaveError> {
    let candidate = restore_legacy(snapshot, content, active_portals)?;
    let candidate = wall_migration::upgrade(candidate, content);
    validate_portal_returns(
        &capture(&candidate),
        candidate.world.resource::<TileGrid>(),
        content,
        crate::lot_frame::origin(&candidate.world),
    )?;
    crate::media::validate_ownership(&candidate.world)?;
    Ok(candidate)
}

pub(super) fn restore_legacy(
    snapshot: SaveSnapshotV1,
    content: &'static ContentPack,
    active_portals: Carried,
) -> Result<Sim, SaveError> {
    restore_with_facings(
        snapshot,
        content,
        active_portals,
        &std::collections::BTreeMap::new(),
        &[],
    )
}

/// `retired` lists the indices sales retired ([SL-save]), ascending and
/// already checked against the saved entities. Every other gap in the saved
/// numbering is freed for reuse, as it always was; a retired one is kept out
/// of use, as the world that was saved kept it.
pub(crate) fn restore_with_facings(
    snapshot: SaveSnapshotV1,
    content: &'static ContentPack,
    active_portals: Carried,
    facings: &std::collections::BTreeMap<u32, terri_core::Facing>,
    retired: &[u32],
) -> Result<Sim, SaveError> {
    let (snapshot, migrate_legacy_household_names) = match active_portals.actor_references {
        ActorReferences::Household => meal_migration::prepare(snapshot, content)?,
        references => meal_migration::prepare_with_actor_refs(snapshot, content, references)?,
    };

    let mut sim = Sim::new();
    sim.world.insert_resource(Content(content));
    sim.world
        .remove_resource::<crate::world_geometry::WorldSurfaces>();
    if let Some(surfaces) = active_portals.surfaces {
        sim.world.insert_resource(surfaces);
    }
    sim.world.remove_resource::<terri_core::rooms::SavedRooms>();
    sim.world.remove_resource::<crate::rooms::RoomMap>();
    sim.world
        .insert_resource(crate::rooms::RoomReferenceMode::Legacy);
    if (active_portals.room_mode == crate::rooms::RoomReferenceMode::Stable)
        != active_portals.rooms.is_some()
    {
        return Err(SaveError::InvalidValue);
    }
    if let Some(rooms) = active_portals.rooms {
        sim.world.insert_resource(rooms);
    }
    if let Some(active_portals) = active_portals.portals {
        sim.world.insert_resource(active_portals);
    }
    if let Some(frame) = active_portals.lot_frame {
        sim.world.insert_resource(frame);
    }
    sim.world.insert_resource(SimClock {
        tick: snapshot.tick,
    });
    sim.world.insert_resource(snapshot.rng);
    // Dollars times a hundred until schema thirteen restores the cents.
    sim.world
        .insert_resource(Funds::from_dollars(snapshot.funds));

    // Resumed at the saved count rather than counted up to it: the loader's
    // bound on the count must not be the only thing keeping a Load quick.
    sim.world
        .insert_resource(SimIdAllocator::resumed(snapshot.issued_sim_ids));

    let mut grid = TileGrid::new(snapshot.grid_width as usize, snapshot.grid_height as usize);
    for (index, blocked) in snapshot.blocked_tiles.into_iter().enumerate() {
        if blocked {
            grid.set_blocked(
                index % snapshot.grid_width as usize,
                index / snapshot.grid_width as usize,
                true,
            );
        }
    }
    sim.world.insert_resource(grid);
    sim.world
        .insert_resource(terri_core::layout::SavedLayout::LegacyAuthoredV1);

    // One slot per index up to the last saved or retired one: the ECS hands
    // indices out in order, so the gaps must be spawned too. Sized by saved
    // numbers, so bounded only by validation's check that every entity index
    // and every retired index is under MAX_ENTITIES
    // ([L-restore-without-counting-up]).
    let max_index = snapshot
        .entities
        .last()
        .map(|entity| entity.index)
        .max(retired.last().copied());
    let mut slots = vec![None; max_index.map_or(0, |index| index as usize + 1)];
    let mut holes = Vec::new();
    let mut retiring = Vec::new();
    let mut saved_cursor = 0usize;
    if let Some(max_index) = max_index {
        for index in 0..=max_index {
            let spawned = sim.world.spawn_empty().id();
            if spawned.index_u32() != index {
                return Err(SaveError::InvalidEntityOrder);
            }
            if snapshot
                .entities
                .get(saved_cursor)
                .is_some_and(|saved| saved.index == index)
            {
                slots[index as usize] = Some(spawned);
                saved_cursor += 1;
            } else if retired.binary_search(&index).is_ok() {
                retiring.push(spawned);
            } else {
                holes.push(spawned);
            }
        }
    }

    for saved in &snapshot.entities {
        restore_entity(
            &mut sim.world,
            saved,
            &slots,
            content,
            migrate_legacy_household_names,
            facings.get(&saved.index).copied(),
        )?;
    }

    if let Some(commutes) = active_portals.commutes {
        ordinary_world::restore_commutes(&mut sim.world, commutes)?;
    }
    if let Some(pools) = active_portals.pools {
        crate::pool::restore_physical(&mut sim.world, pools)?;
    }
    if let Some(baths) = active_portals.baths {
        crate::bath::restore(&mut sim.world, baths)?;
    }

    // Sleep pressure, after every entity exists so an index can be
    // resolved. Restored rather than recomputed: it counts elapsed ticks,
    // and nothing in a loaded world remembers how long ago they were.
    for (index, ticks) in &snapshot.sleep_pressure {
        let Some(Some(entity)) = slots.get(*index as usize).copied() else {
            return Err(SaveError::InvalidContentReference);
        };
        sim.world
            .entity_mut(entity)
            .insert(terri_core::SleepPressure { ticks: *ticks });
    }

    for hole in holes {
        let removed = sim.world.despawn(hole);
        debug_assert!(removed, "placeholder entity was live before removal");
    }
    for index in retiring {
        let removed = sim.world.despawn_no_free(index);
        debug_assert!(
            removed.is_some(),
            "placeholder entity was live before removal"
        );
    }
    sim.world
        .insert_resource(crate::placement::sale::RetiredIndices::from_sorted(
            retired.to_vec(),
        ));

    let commands = snapshot
        .queued_commands
        .into_iter()
        .map(|command| restore_command(command, content))
        .collect();
    sim.world
        .insert_resource(CommandQueue::from_commands(commands));
    crate::player_actions::adopt_legacy_objects(&mut sim.world);
    sim.sync_render_buffer();
    Ok(sim)
}

fn restore_entity(
    world: &mut World,
    saved: &SavedEntity,
    slots: &[Option<Entity>],
    pack: &ContentPack,
    migrate_legacy_household_names: bool,
    saved_facing: Option<terri_core::Facing>,
) -> Result<(), SaveError> {
    let entity = slots[saved.index as usize].ok_or(SaveError::InvalidEntityReference)?;
    let origin = crate::lot_frame::origin(world);
    let mut target = world.entity_mut(entity);

    if let Some(position) = saved.position {
        target.insert(Position {
            x: position.x,
            y: position.y,
        });
    }
    if saved.agent {
        target.insert(Agent);
    }
    if let Some(id) = saved.smart_object.as_deref() {
        target.insert(SmartObject(resolve_object(pack, id)?));
    }
    if saved.reserved {
        target.insert(Reserved);
    }
    if let Some(path) = &saved.path {
        target.insert(Path {
            steps: path.steps.clone(),
            cursor: path.cursor as usize,
        });
    }
    if let Some(saved_target) = saved.target {
        target.insert(Target {
            object: resolve_entity(slots, saved_target.object)?,
            interaction: saved_target.interaction,
        });
    }
    if let Some(eating) = &saved.eating {
        target.insert(Eating {
            object: resolve_object(pack, &eating.object)?,
            interaction: eating.interaction,
            remaining_ticks: eating.remaining_ticks,
        });
    }
    if saved.restless {
        target.insert(Restless);
    }
    if saved.blocked {
        target.insert(Blocked);
    }
    if let Some(pause_ticks) = saved.wander_pause_ticks {
        target.insert(Wander { pause_ticks });
    }
    if saved.selected {
        target.insert(Selected);
    }
    if let Some(intents) = &saved.intents {
        let restored = intents
            .iter()
            .map(|intent| {
                Ok(Intent {
                    cleanup: None,
                    chore: None,
                    object: resolve_entity(slots, intent.object)?,
                    interaction: intent.interaction,
                })
            })
            .collect::<Result<Vec<_>, SaveError>>()?;
        target.insert(IntentQueue::from_intents(restored));
    }
    if let Some(levels) = saved.needs {
        let mut needs = Needs::all_at(NEED_MAX);
        for (id, level) in terri_core::NeedId::ALL.into_iter().zip(levels) {
            needs.set(id, level);
        }
        target.insert(needs);
    }
    if let Some(entries) = &saved.habituation {
        let mut habituation = Habituation::default();
        for entry in entries {
            // The validator has already held the value to
            // `0.0..=habituation_max`, so the cap here never changes it.
            habituation.bump(
                resolve_object(pack, &entry.object)?,
                entry.interaction,
                entry.value,
                pack.tuning.habituation_max,
            );
        }
        target.insert(habituation);
    }
    if let Some(id) = saved.sim_id {
        target.insert(SimId(id));
    }
    if let Some(name) = restored_sim_name(saved, pack, migrate_legacy_household_names) {
        target.insert(SimName(name));
    }
    if let Some(personality) = &saved.personality {
        let dispositions = personality
            .dispositions
            .iter()
            .map(|entry| {
                Ok((
                    resolve_object(pack, &entry.object)?,
                    entry.interaction,
                    entry.value,
                ))
            })
            .collect::<Result<Vec<_>, SaveError>>()?;
        target.insert(Personality::with_dispositions(
            personality.drain,
            personality.satisfaction,
            dispositions,
        ));
    }
    if let Some(entries) = &saved.relationships {
        let mut relationships = Relationships::default();
        for &(other, feeling) in entries {
            relationships.bump(SimId(other), feeling);
        }
        target.insert(relationships);
    }
    if let Some(social) = saved.socialising {
        target.insert(Socialising {
            interaction: social.interaction,
            partner: resolve_entity(slots, social.partner)?,
            remaining_ticks: social.remaining_ticks,
        });
    }
    // Restored independently of `socialising` rather than nested under it.
    // The two are written from separate components and a save from a pack
    // with no voice carries the conversation without the clips, so reading
    // one out of the other would invent a pair that was never drawn.
    if let Some(voice) = saved.conversation_voice {
        target.insert(ConversationVoice {
            first: voice.first,
            second: voice.second,
        });
    }
    if let Some(value) = saved.satisfaction {
        target.insert(Satisfaction::from_value(value));
    }
    if let Some(hobbies) = &saved.hobbies {
        target.insert(Hobbies(hobbies.clone()));
    }
    if let Some(entries) = &saved.traits {
        let states = entries
            .iter()
            .map(|entry| {
                let index = pack
                    .traits
                    .iter()
                    .position(|trait_def| trait_def.id == entry.id)
                    .ok_or(SaveError::InvalidContentReference)?;
                Ok((index as u32, entry.state))
            })
            .collect::<Result<Vec<_>, SaveError>>()?;
        target.insert(Traits::from_entries(states));
    }
    if let Some(delta_scale) = saved.fumbled_delta_scale {
        target.insert(Fumbled { delta_scale });
    }
    if let Some(career) = saved.career.as_deref() {
        let index = pack
            .careers
            .iter()
            .position(|definition| definition.id == career)
            .ok_or(SaveError::InvalidContentReference)?;
        target.insert(Career(index as u32));
    }
    if saved.commuting {
        // One saved bit, two directions: the walk's destination says which.
        let destination = saved
            .path
            .as_ref()
            .and_then(|path| path.steps.last().copied());
        target.insert(crate::systems::career::saved_commute(
            pack,
            origin,
            destination,
        ));
    }
    if let Some(remaining_ticks) = saved.at_work_ticks {
        target.insert(AtWork { remaining_ticks });
    }
    if let Some(chain) = &saved.chain {
        let index = pack
            .chains
            .iter()
            .position(|definition| definition.id == chain.chain)
            .ok_or(SaveError::InvalidContentReference)?;
        target.insert(ChainState {
            chain: index as u32,
            step: chain.step,
            fumble_scale: chain.fumble_scale,
        });
    }
    if let Some(item) = saved.carrying.as_deref() {
        let index = pack
            .item_kinds
            .iter()
            .position(|kind| kind == item)
            .ok_or(SaveError::InvalidContentReference)?;
        target.insert(Carrying(index as u32));
    }
    if let Some(remaining_ticks) = saved.step_work_ticks {
        target.insert((
            StepWork { remaining_ticks },
            terri_core::StepWorkTotal::resumed(remaining_ticks),
        ));
    }

    if let (Some(position), Some(object_name)) = (saved.position, saved.smart_object.as_deref()) {
        let object = resolve_object(pack, object_name)?;
        let definition = pack.object(object);
        let facing = saved_facing.unwrap_or_else(|| {
            pack.lot
                .placements
                .iter()
                .find(|placement| placement_matches(placement, object, position))
                .map_or(definition.base_facing, |placement| placement.facing)
        });
        if !definition.supports(facing) {
            return Err(SaveError::InvalidValue);
        }
        crate::apply_object_placement(
            world,
            entity,
            definition,
            Position {
                x: position.x,
                y: position.y,
            },
            facing,
        );
    } else if let Some(facing) = saved_facing {
        target.insert(terri_core::ObjectFacing(facing));
    }

    Ok(())
}

/// Applies the one household rename that predates player-authored names.
///
/// Save V1 owns a sim's displayed name because Create-a-Sim is future work.
/// The shipped alpha nevertheless renamed its three authored members after
/// saves existed. For a recognized legacy full-pack fingerprint, replace only
/// the exact old authored name at the matching stable `SimId`; an arbitrary
/// saved name is treated as player data and kept. A save already carrying the
/// current compatibility digest never enters this migration, so a future
/// player may deliberately choose an old cast name without Load undoing it.
fn restored_sim_name(
    saved: &SavedEntity,
    pack: &ContentPack,
    migrate_legacy_household_names: bool,
) -> Option<String> {
    let saved_name = saved.sim_name.as_deref()?;
    if !migrate_legacy_household_names {
        return Some(saved_name.to_string());
    }
    let Some(sim_id) = saved.sim_id.map(|id| id as usize) else {
        return Some(saved_name.to_string());
    };
    let Some(current_member) = pack.household.get(sim_id) else {
        return Some(saved_name.to_string());
    };
    let Some(legacy_name) = LEGACY_HOUSEHOLD_NAMES.get(sim_id) else {
        return Some(saved_name.to_string());
    };
    if saved_name == *legacy_name {
        Some(current_member.name.clone())
    } else {
        Some(saved_name.to_string())
    }
}

fn placement_matches(
    placement: &terri_data::CompiledPlacement,
    object: ObjectDefId,
    position: SavedPosition,
) -> bool {
    placement.object == object
        && placement.x.to_bits() == position.x.to_bits()
        && placement.y.to_bits() == position.y.to_bits()
}

fn restore_command(command: SavedCommand, pack: &ContentPack) -> SimCommand {
    match command {
        SavedCommand::CleanChore { agent, key } => SimCommand::CleanChore { agent, key },
        SavedCommand::CleanChoreFirst { agent, key } => SimCommand::CleanChoreFirst { agent, key },
        SavedCommand::SetChoreProfile {
            agent,
            responsibility,
            preferences,
        } => SimCommand::SetChoreProfile {
            agent,
            responsibility,
            preferences,
        },
        SavedCommand::SetChoreBoard { enabled } => SimCommand::SetChoreBoard { enabled },
        SavedCommand::BuyLand { side } => SimCommand::BuyLand { side },
        SavedCommand::AssignCareer { agent, path } => SimCommand::AssignCareer { agent, path },
        SavedCommand::QuitCareer { agent } => SimCommand::QuitCareer { agent },
        SavedCommand::SetCareerAutonomy { change, search } => {
            SimCommand::SetCareerAutonomy { change, search }
        }
        SavedCommand::BuildRoom {
            x0,
            y0,
            x1,
            y1,
            doorway,
        } => SimCommand::BuildRoom {
            x0,
            y0,
            x1,
            y1,
            doorway,
        },
        // An id this pack lacks can only come through a reviewed content
        // bridge that dropped an object. It restores as an index past every
        // object, which the drain refuses as it refuses any unknown object.
        SavedCommand::BuyObject {
            definition,
            x,
            y,
            facing,
        } => SimCommand::BuyObject {
            definition: definition
                .and_then(|id| pack.find(&id))
                .map_or(u32::MAX, |object| object.0),
            x,
            y,
            facing,
        },
        SavedCommand::FitWindow { axis, x, y, model } => {
            SimCommand::FitWindow { axis, x, y, model }
        }
        SavedCommand::RemoveWindow { axis, x, y } => SimCommand::RemoveWindow { axis, x, y },
        SavedCommand::CleanDishes {
            agent,
            surface,
            dishes,
        } => SimCommand::CleanDishes {
            agent,
            surface,
            dishes,
        },
        SavedCommand::CleanDishesFirst {
            agent,
            surface,
            dishes,
        } => SimCommand::CleanDishesFirst {
            agent,
            surface,
            dishes,
        },
        SavedCommand::SetWallEdge { axis, x, y, state } => {
            SimCommand::SetWallEdge { axis, x, y, state }
        }
        SavedCommand::SetFloor { x, y, covering } => SimCommand::SetFloor { x, y, covering },
        SavedCommand::SetDeathEnabled(enabled) => SimCommand::SetDeathEnabled(enabled),
        SavedCommand::SetBedAssignment { agent, place } => {
            SimCommand::SetBedAssignment { agent, place }
        }
        SavedCommand::SetFamilyTie { who, to, relation } => {
            SimCommand::SetFamilyTie { who, to, relation }
        }
        SavedCommand::SellObject { object } => SimCommand::SellObject { object },
        // Unknown ids restore as indices past every object and colourway,
        // which the drain refuses, as the two commands it joins do.
        SavedCommand::BuyObjectInColourway {
            definition,
            x,
            y,
            facing,
            colourway,
        } => SimCommand::BuyObjectInColourway {
            definition: definition
                .and_then(|id| pack.find(&id))
                .map_or(u32::MAX, |object| object.0),
            x,
            y,
            facing,
            colourway: colourway
                .and_then(|id| pack.colourways.iter().position(|known| known.id == id))
                .map_or(u32::MAX, |index| index as u32),
        },
        // [CS-save]: ids this pack lacks restore as indices past the
        // tables, which the drain refuses.
        SavedCommand::AddHousemate {
            name,
            personality,
            traits,
        } => SimCommand::AddHousemate {
            name,
            personality: personality
                .and_then(|id| pack.personalities.iter().position(|known| known.id == id))
                .map_or(u32::MAX, |index| index as u32),
            traits: traits
                .into_iter()
                .map(|id| {
                    id.and_then(|id| pack.traits.iter().position(|known| known.id == id))
                        .map_or(u32::MAX, |index| index as u32)
                })
                .collect(),
        },
        SavedCommand::AddHousemateWithInstinct {
            name,
            personality,
            traits,
            instinct,
        } => SimCommand::AddHousemateWithInstinct {
            name,
            instinct,
            personality: personality
                .and_then(|id| pack.personalities.iter().position(|known| known.id == id))
                .map_or(u32::MAX, |index| index as u32),
            traits: traits
                .into_iter()
                .map(|id| {
                    id.and_then(|id| pack.traits.iter().position(|known| known.id == id))
                        .map_or(u32::MAX, |index| index as u32)
                })
                .collect(),
        },
        SavedCommand::EditHousemate {
            sim,
            name,
            personality,
            traits,
            ties,
        } => SimCommand::EditHousemate {
            sim,
            name,
            personality: personality.map(|id| {
                id.and_then(|id| pack.personalities.iter().position(|known| known.id == id))
                    .map_or(u32::MAX, |index| index as u32)
            }),
            traits: traits
                .into_iter()
                .map(|id| {
                    id.and_then(|id| pack.traits.iter().position(|known| known.id == id))
                        .map_or(u32::MAX, |index| index as u32)
                })
                .collect(),
            ties,
        },
        // An id this pack lacks restores as an index past every colourway,
        // which the drain refuses, as a staged purchase of an unknown object.
        SavedCommand::SetColourway { object, colourway } => SimCommand::SetColourway {
            object,
            colourway: colourway
                .and_then(|id| pack.colourways.iter().position(|known| known.id == id))
                .map_or(u32::MAX, |index| index as u32),
        },
        SavedCommand::PlaceObject {
            object,
            x,
            y,
            facing,
        } => SimCommand::PlaceObject {
            object,
            x,
            y,
            facing,
        },
        SavedCommand::Select(entity) => SimCommand::Select(entity),
        SavedCommand::UseObject {
            agent,
            object,
            interaction,
        } => SimCommand::UseObject {
            agent,
            object,
            interaction,
        },
        SavedCommand::CancelIntents { agent } => SimCommand::CancelIntents { agent },
        SavedCommand::SetSpeed(speed) => SimCommand::SetSpeed(speed),
        SavedCommand::TalkTo {
            agent,
            target,
            interaction,
        } => SimCommand::TalkTo {
            agent,
            target,
            interaction,
        },
        SavedCommand::UseObjectFirst {
            agent,
            object,
            interaction,
        } => SimCommand::UseObjectFirst {
            agent,
            object,
            interaction,
        },
        SavedCommand::TalkToFirst {
            agent,
            target,
            interaction,
        } => SimCommand::TalkToFirst {
            agent,
            target,
            interaction,
        },
    }
}

fn validate_snapshot(snapshot: &SaveSnapshotV1, pack: &ContentPack) -> Result<(), SaveError> {
    validate_snapshot_with_actor_refs(snapshot, pack, ActorReferences::Household)
}

fn validate_snapshot_with_actor_refs(
    snapshot: &SaveSnapshotV1,
    pack: &ContentPack,
    references: ActorReferences,
) -> Result<(), SaveError> {
    if !terri_data::content_fingerprint_matches(pack, snapshot.content_fingerprint) {
        return Err(SaveError::IncompatibleContent);
    }
    let pre_aquarium_bike =
        terri_data::content_fingerprint_is_pre_aquarium_bike(pack, snapshot.content_fingerprint);
    // Dollars become cents on load; a sum that cannot is corrupt.
    if snapshot
        .funds
        .checked_mul(Funds::CENTS_PER_DOLLAR)
        .is_none()
    {
        return Err(SaveError::InvalidValue);
    }

    let width = snapshot.grid_width as usize;
    let height = snapshot.grid_height as usize;
    let Some(tile_count) = width.checked_mul(height) else {
        return Err(SaveError::InvalidGrid);
    };
    if width == 0 {
        return Err(SaveError::InvalidGrid);
    }
    if height == 0 {
        return Err(SaveError::InvalidGrid);
    }
    if exceeds_limit(tile_count, MAX_TILES) {
        return Err(SaveError::InvalidGrid);
    }
    if snapshot.blocked_tiles.len() != tile_count {
        return Err(SaveError::InvalidGrid);
    }

    if exceeds_limit(snapshot.entities.len(), MAX_ENTITIES) {
        return Err(SaveError::TooManyEntities);
    }
    if exceeds_limit(snapshot.issued_sim_ids as usize, MAX_ENTITIES) {
        return Err(SaveError::InvalidSimIdAllocator);
    }
    let mut previous_index = None;
    let mut selected_count = 0usize;
    let mut sim_ids = Vec::new();
    for entity in &snapshot.entities {
        if entity.index as usize >= MAX_ENTITIES {
            return Err(SaveError::InvalidEntityOrder);
        }
        if previous_index.is_some_and(|previous| entity.index <= previous) {
            return Err(SaveError::InvalidEntityOrder);
        }
        previous_index = Some(entity.index);
        selected_count += usize::from(entity.selected);
        if selected_count > 1 {
            return Err(SaveError::DuplicateSelection);
        }
        if let Some(id) = entity.sim_id {
            sim_ids.push(id);
        }
        validate_entity(
            entity,
            &snapshot.entities,
            pack,
            tile_count,
            pre_aquarium_bike,
            references,
        )?;
    }
    sim_ids.sort_unstable();
    if sim_ids.windows(2).any(|ids| ids[0] == ids[1]) {
        return Err(SaveError::InvalidSimIdAllocator);
    }
    if let Some(max_id) = sim_ids.into_iter().max() {
        if snapshot.issued_sim_ids <= max_id {
            return Err(SaveError::InvalidSimIdAllocator);
        }
    }
    if exceeds_limit(
        snapshot.queued_commands.len(),
        pack.tuning.max_queued_commands as usize,
    ) {
        return Err(SaveError::TooManyCommands);
    }
    for command in &snapshot.queued_commands {
        match references {
            ActorReferences::Household => {
                validate_command(command, &snapshot.entities, pack, pre_aquarium_bike)?
            }
            mode => validate_command_with_actor_refs(
                command,
                &snapshot.entities,
                pack,
                pre_aquarium_bike,
                mode,
            )?,
        }
    }
    Ok(())
}

/// Which of the loader's grid checks a candidate grid fails, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadProblem {
    /// `validate_portal_returns`: the door, its landing, or a worker's way
    /// back to it.
    PortalReturn,
    /// The edge-wall checks: a sim, its walk, or its contact with what it
    /// is using, against the walls.
    EdgeWorld,
}

/// Whether this world, with `grid` in place of its own, passes the grid checks
/// the V3 loader runs - [WT-rules]. A lot edit that passes every rule of its own
/// and fails this would save a game that refuses to load, so lot edits ask the
/// loader rather than keeping a second copy of its rules.
///
/// Under the same conditions as the loader, too: `finish_restore` runs the
/// edge-wall checks only for an edge-wall house, so a cell-wall house is not
/// held to rules its own Load never applies (review finding [F8] on PR 96).
pub(crate) fn candidate_grid_loads(
    world: &bevy_ecs::world::World,
    grid: &TileGrid,
) -> Result<(), LoadProblem> {
    let live = world.resource::<TileGrid>();
    let changed = grid.width() != live.width()
        || grid.height() != live.height()
        || !grid.blocked_edges().eq(live.blocked_edges())
        || (0..grid.height()).any(|y| {
            (0..grid.width()).any(|x| {
                grid.is_walkable(x as i32, y as i32) != live.is_walkable(x as i32, y as i32)
            })
        });
    if crate::world_geometry::current(world) && changed {
        // A pure preview still proves its source. A private draft began from a
        // validated baseline and may carry routes awaiting final reconciliation.
        if !crate::build_transaction::deferred(world) {
            candidate_grid_loads(world, live)?;
        }
        return Ok(());
    }
    let content = world.resource::<Content>().0;
    let snapshot = capture_world(world);
    v6::validate_live_books(world).map_err(|_| LoadProblem::EdgeWorld)?;
    crate::seating::validate(world, grid).map_err(|_| LoadProblem::EdgeWorld)?;
    crate::reading::persistence::validate(world, grid).map_err(|_| LoadProblem::EdgeWorld)?;
    if !crate::world_geometry::current(world) {
        validate_portal_returns(&snapshot, grid, content, crate::lot_frame::origin(world))
            .map_err(|_| LoadProblem::PortalReturn)?;
    }
    // Every edge layout, not one named version: a house with a window is
    // still an edge house, and naming the version here is what let review
    // finding [F1] on PR 126 skip this whole check for a glazed house.
    if !world
        .get_resource::<terri_core::layout::SavedLayout>()
        .is_some_and(|layout| layout.has_edges())
    {
        return Ok(());
    }
    architecture::validate_edge_world(&snapshot, grid, content, world)
        .map_err(|_| LoadProblem::EdgeWorld)
}

fn validate_portal_returns(
    snapshot: &SaveSnapshotV1,
    grid: &TileGrid,
    content: &ContentPack,
    origin: (u32, u32),
) -> Result<(), SaveError> {
    let Some(portal) = content
        .lot
        .front_door
        .and_then(|door| {
            content
                .portals
                .iter()
                .find(|portal| portal.position == door)
        })
        .map(|portal| crate::lot_frame::shift_portal(portal, origin))
    else {
        return Ok(());
    };
    if !snapshot
        .entities
        .iter()
        .any(|entity| entity.agent && entity.career.is_some())
    {
        return Ok(());
    }
    let door = (portal.position.0 as i32, portal.position.1 as i32);
    let landing = (portal.inward.0 as i32, portal.inward.1 as i32);
    if !grid.can_step(door, landing) {
        return Err(SaveError::InvalidGrid);
    }
    // [OS-street]: a worker at work on the street's exit walks home a long
    // way, so it needs a path, found from the exit tile as the walk home
    // finds it. Anywhere else, the door tile included, the straight line to
    // the landing must cross no wall, as it always had to.
    let exit = crate::portals::street_exit_at(content, origin, grid.width() as u32);
    for worker in snapshot
        .entities
        .iter()
        .filter(|entity| entity.agent && entity.career.is_some() && entity.at_work_ticks.is_some())
    {
        let position = worker.position.ok_or(SaveError::InvalidGrid)?;
        let home =
            match exit.filter(|&exit| crate::portals::on_tile((position.x, position.y), exit)) {
                Some(exit) => grid
                    .find_path((exit.0 as i32, exit.1 as i32), landing)
                    .is_some(),
                None => grid.segment_can_cross(
                    (position.x, position.y),
                    (landing.0 as f32, landing.1 as f32),
                ),
            };
        if !home {
            return Err(SaveError::InvalidGrid);
        }
    }
    Ok(())
}

fn validate_command(
    command: &SavedCommand,
    entities: &[SavedEntity],
    pack: &ContentPack,
    pre_aquarium_bike: bool,
) -> Result<(), SaveError> {
    validate_command_with_actor_refs(
        command,
        entities,
        pack,
        pre_aquarium_bike,
        ActorReferences::Household,
    )
}

fn validate_command_with_actor_refs(
    command: &SavedCommand,
    entities: &[SavedEntity],
    pack: &ContentPack,
    pre_aquarium_bike: bool,
    references: ActorReferences,
) -> Result<(), SaveError> {
    match command {
        SavedCommand::CleanChore { .. }
        | SavedCommand::CleanChoreFirst { .. }
        | SavedCommand::SetChoreBoard { .. } => Ok(()),
        // A side the drain would refuse restores as one it refuses; only
        // an unrepresentable number is a corrupt save.
        SavedCommand::BuyLand { side } => {
            if *side <= 2 {
                Ok(())
            } else {
                Err(SaveError::InvalidValue)
            }
        }
        // A person the drain cannot find restores as a refusal; a path
        // the pack does not have is a corrupt save.
        SavedCommand::AssignCareer { path, .. } => {
            if (*path as usize) < pack.career_paths.len() {
                Ok(())
            } else {
                Err(SaveError::InvalidContentReference)
            }
        }
        SavedCommand::QuitCareer { .. } | SavedCommand::SetCareerAutonomy { .. } => Ok(()),
        SavedCommand::SetChoreProfile {
            responsibility,
            preferences,
            ..
        } => {
            if *responsibility <= 100 && preferences.iter().all(|v| (-100..=100).contains(v)) {
                Ok(())
            } else {
                Err(SaveError::InvalidValue)
            }
        }
        SavedCommand::Select(None) | SavedCommand::SetSpeed(_) => Ok(()),
        SavedCommand::CleanDishes { dishes, .. }
        | SavedCommand::CleanDishesFirst { dishes, .. } => {
            if crate::targeted_cleanup::valid_selection(dishes) {
                Ok(())
            } else {
                Err(SaveError::InvalidValue)
            }
        }
        SavedCommand::FitWindow { axis, x, y, model } => terri_core::windows::WindowPlacement {
            line: terri_core::layout::WallLine {
                axis: *axis,
                x: *x,
                y: *y,
            },
            model: *model,
        }
        .checked_lines()
        .ok_or(SaveError::InvalidValue)
        .map(|_| ()),
        // Placement is revalidated when its position in the stream drains.
        // Impossible or stale edits must replay as refusals, not prevent Load.
        SavedCommand::PlaceObject { .. }
        | SavedCommand::SetWallEdge { .. }
        | SavedCommand::RemoveWindow { .. }
        | SavedCommand::BuyObject { .. }
        | SavedCommand::BuildRoom { .. }
        | SavedCommand::SellObject { .. }
        | SavedCommand::SetColourway { .. }
        | SavedCommand::BuyObjectInColourway { .. }
        | SavedCommand::SetFloor { .. }
        | SavedCommand::SetFamilyTie { .. }
        | SavedCommand::SetDeathEnabled(_)
        | SavedCommand::SetBedAssignment { .. } => Ok(()),
        // [CS-save]: held to the limits every saved name and list is held
        // to; the drain checks the rest.
        SavedCommand::AddHousemateWithInstinct { instinct, .. } if *instinct > 100 => {
            Err(SaveError::InvalidValue)
        }
        SavedCommand::AddHousemateWithInstinct { name, traits, .. }
        | SavedCommand::AddHousemate { name, traits, .. } => {
            if exceeds_limit(name.len(), MAX_TEXT_BYTES)
                || exceeds_limit(traits.len(), MAX_LIST_ENTRIES)
            {
                Err(SaveError::InvalidValue)
            } else {
                Ok(())
            }
        }
        // [ES-atomic]: an edit is held to the same name and list limits;
        // the drain checks the person, the content and the ties.
        SavedCommand::EditHousemate {
            name, traits, ties, ..
        } => {
            if exceeds_limit(name.len(), MAX_TEXT_BYTES)
                || exceeds_limit(traits.len(), MAX_LIST_ENTRIES)
                || exceeds_limit(ties.len(), MAX_LIST_ENTRIES)
            {
                Err(SaveError::InvalidValue)
            } else {
                Ok(())
            }
        }
        SavedCommand::Select(Some(index)) | SavedCommand::CancelIntents { agent: index } => {
            validate_actor_reference(entities, *index, references).map(|_| ())
        }
        // A front placement validates exactly as its append twin: the
        // placement changes where the order lands, never what it names.
        SavedCommand::UseObject {
            agent,
            object,
            interaction,
        }
        | SavedCommand::UseObjectFirst {
            agent,
            object,
            interaction,
        } => {
            validate_actor_reference(entities, *agent, references)?;
            // The same flyout rows `serve_intents` resolves, chains
            // included - a queued "Cook dinner" is a `UseObject` whose
            // row sits past the interactions ([K5]).
            //
            // Object-only, unlike the `Intent` it becomes: the drain
            // resolves this index against the objects query alone, so
            // a `UseObject` naming a person is dropped rather than
            // served, and `TalkTo` is how the wire says conversation.
            let entity = validate_entity_reference(entities, *object)?;
            let object = entity
                .smart_object
                .as_deref()
                .ok_or(SaveError::InvalidEntityReference)?;
            validate_flyout_row(pack, object, *interaction, pre_aquarium_bike)
        }
        SavedCommand::TalkTo {
            agent,
            target,
            interaction,
        }
        | SavedCommand::TalkToFirst {
            agent,
            target,
            interaction,
        } => {
            validate_actor_reference(entities, *agent, references)?;
            validate_actor_reference(entities, *target, references)?;
            if *interaction as usize >= pack.social.len() {
                return Err(SaveError::InvalidContentReference);
            }
            Ok(())
        }
    }
}

fn validate_entity(
    entity: &SavedEntity,
    entities: &[SavedEntity],
    pack: &ContentPack,
    tile_count: usize,
    pre_aquarium_bike: bool,
    references: ActorReferences,
) -> Result<(), SaveError> {
    if let Some(position) = entity.position {
        if !position.x.is_finite() {
            return Err(SaveError::InvalidValue);
        }
        if !position.y.is_finite() {
            return Err(SaveError::InvalidValue);
        }
    }
    if let Some(name) = &entity.sim_name {
        if exceeds_limit(name.len(), MAX_TEXT_BYTES) {
            return Err(SaveError::InvalidValue);
        }
    }
    if let Some(path) = &entity.path {
        if exceeds_limit(path.steps.len(), tile_count) {
            return Err(SaveError::InvalidValue);
        }
        if exceeds_limit(path.cursor as usize, path.steps.len()) {
            return Err(SaveError::InvalidValue);
        }
    }
    if let Some(levels) = entity.needs {
        validate_need_levels(&levels)?;
    }
    if let Some(value) = entity.satisfaction {
        validate_satisfaction(value)?;
    }
    if let Some(value) = entity.fumbled_delta_scale {
        if !value.is_finite() {
            return Err(SaveError::InvalidValue);
        }
        if !(0.0..=1.0).contains(&value) {
            return Err(SaveError::InvalidValue);
        }
    }
    // `career::work` decrements this countdown before checking for zero.
    // Restoring zero would underflow in release and keep the Sim at work for
    // u32::MAX ticks, or panic in a debug build.
    if entity.at_work_ticks == Some(0) {
        return Err(SaveError::InvalidValue);
    }
    if let Some(intents) = &entity.intents {
        if pack.tuning.max_queued_intents != 0
            && exceeds_limit(intents.len(), pack.tuning.max_queued_intents as usize)
        {
            return Err(SaveError::InvalidValue);
        }
        for intent in intents {
            validate_order_reference(
                entities,
                pack,
                intent.object,
                intent.interaction,
                pre_aquarium_bike,
                references,
            )?;
        }
    }
    if let Some(target) = entity.target {
        validate_target_reference(
            entities,
            pack,
            target.object,
            target.interaction,
            pre_aquarium_bike,
            references,
        )?;
    }
    if let Some(eating) = &entity.eating {
        validate_object_interaction(pack, &eating.object, eating.interaction, pre_aquarium_bike)?;
    }
    if let Some(entries) = &entity.habituation {
        validate_repetition(entries, pack, pre_aquarium_bike)?;
    }
    if let Some(personality) = &entity.personality {
        for value in personality
            .drain
            .iter()
            .chain(personality.satisfaction.iter())
        {
            if !value.is_finite() {
                return Err(SaveError::InvalidValue);
            }
            if *value < 0.0 {
                return Err(SaveError::InvalidValue);
            }
        }
        validate_habituation(
            &personality.dispositions,
            pack,
            0.0,
            f32::MAX,
            pre_aquarium_bike,
        )?;
    }
    if let Some(entries) = &entity.relationships {
        validate_relationships(entries)?;
    }
    if let Some(social) = entity.socialising {
        validate_actor_reference(entities, entity.index, references)?;
        validate_actor_reference(entities, social.partner, references)?;
        if social.interaction as usize >= pack.social.len() {
            return Err(SaveError::InvalidContentReference);
        }
    }
    // The clip pair is two numeric rows into the pack, so it gets the same
    // bounds check every other numeric row gets. Distinctness is checked too,
    // because a conversation plays two DIFFERENT clips by construction: a
    // file claiming otherwise describes a conversation the simulation cannot
    // produce, and [D9] says such a state must not be constructible.
    if let Some(voice) = entity.conversation_voice {
        // A clip pair belongs TO a conversation. The simulation writes both
        // together or neither, so a file carrying one without the other
        // describes a state it cannot produce - the same [D9] argument the
        // distinctness check below rests on, applied to the pairing itself.
        if entity.socialising.is_none() {
            return Err(SaveError::InvalidContentReference);
        }
        let clips = pack.voice_clips.len();
        if voice.first as usize >= clips || voice.second as usize >= clips {
            return Err(SaveError::InvalidContentReference);
        }
        if voice.first == voice.second {
            return Err(SaveError::InvalidContentReference);
        }
    }
    if let Some(hobbies) = &entity.hobbies {
        if exceeds_limit(hobbies.len(), MAX_LIST_ENTRIES) {
            return Err(SaveError::InvalidValue);
        }
        if hobbies
            .iter()
            .any(|hobby| exceeds_limit(hobby.len(), MAX_TEXT_BYTES))
        {
            return Err(SaveError::InvalidValue);
        }
    }
    if let Some(entries) = &entity.traits {
        validate_traits_worn(entries, pack)?;
    }
    if let Some(id) = entity.smart_object.as_deref() {
        resolve_object(pack, id)?;
    }
    if let Some(id) = entity.career.as_deref() {
        if !pack.careers.iter().any(|career| career.id == id) {
            return Err(SaveError::InvalidContentReference);
        }
    }
    if let Some(chain) = &entity.chain {
        let definition = pack
            .chains
            .iter()
            .find(|definition| definition.id == chain.chain)
            .ok_or(SaveError::InvalidContentReference)?;
        if chain.step as usize >= definition.steps.len() {
            return Err(SaveError::InvalidValue);
        }
        if !chain.fumble_scale.is_finite() {
            return Err(SaveError::InvalidValue);
        }
        if !(0.0..=1.0).contains(&chain.fumble_scale) {
            return Err(SaveError::InvalidValue);
        }
    }
    if let Some(item) = entity.carrying.as_deref() {
        if !pack.item_kinds.iter().any(|kind| kind == item) {
            return Err(SaveError::InvalidContentReference);
        }
    }
    Ok(())
}

/// The checks the loader makes on one person's needs, satisfaction,
/// repetition, feelings and worn traits, run on the live person
/// ([AP-cmd-post]): the person is captured as a save would hold them and
/// held to the same rules, in the loader's order.
pub(crate) fn validate_person_state(
    entity: bevy_ecs::world::EntityRef<'_>,
    pack: &ContentPack,
) -> Result<(), SaveError> {
    let saved = capture_entity(entity, pack);
    if let Some(levels) = saved.needs {
        validate_need_levels(&levels)?;
    }
    if let Some(value) = saved.satisfaction {
        validate_satisfaction(value)?;
    }
    if let Some(entries) = &saved.habituation {
        validate_repetition(entries, pack, false)?;
    }
    if let Some(entries) = &saved.relationships {
        validate_relationships(entries)?;
    }
    if let Some(entries) = &saved.traits {
        validate_traits_worn(entries, pack)?;
    }
    Ok(())
}

/// Every need finite and inside its range. Shared with the admin panel's
/// post-condition ([AP-cmd-post]), so an edited world is held to the rule a
/// loaded one is.
pub(crate) fn validate_need_levels(levels: &[f32]) -> Result<(), SaveError> {
    if levels
        .iter()
        .all(|level| level.is_finite() && (NEED_MIN..=NEED_MAX).contains(level))
    {
        Ok(())
    } else {
        Err(SaveError::InvalidValue)
    }
}

/// Life satisfaction finite and not negative.
pub(crate) fn validate_satisfaction(value: f32) -> Result<(), SaveError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(SaveError::InvalidValue)
    }
}

/// [OD-model]: habituation rises past 1 up to the tuned maximum, and the
/// part above 1 is overdoing, a valid saved state.
pub(crate) fn validate_repetition(
    entries: &[SavedHabituation],
    pack: &ContentPack,
    pre_aquarium_bike: bool,
) -> Result<(), SaveError> {
    validate_habituation(
        entries,
        pack,
        0.0,
        pack.tuning.habituation_max,
        pre_aquarium_bike,
    )
}

/// Feelings finite, in -1 to 1, one per person, ascending by person.
pub(crate) fn validate_relationships(entries: &[(u32, f32)]) -> Result<(), SaveError> {
    if exceeds_limit(entries.len(), MAX_LIST_ENTRIES) {
        return Err(SaveError::InvalidValue);
    }
    for (_, value) in entries {
        if !value.is_finite() {
            return Err(SaveError::InvalidValue);
        }
        if !(-1.0..=1.0).contains(value) {
            return Err(SaveError::InvalidValue);
        }
    }
    if !strictly_increasing(entries.iter().map(|(id, _)| *id)) {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

/// Worn traits: states finite and in 0 to 1, every id known, none twice.
pub(crate) fn validate_traits_worn(
    entries: &[SavedTraitState],
    pack: &ContentPack,
) -> Result<(), SaveError> {
    if exceeds_limit(entries.len(), MAX_LIST_ENTRIES) {
        return Err(SaveError::InvalidValue);
    }
    for entry in entries {
        if !entry.state.is_finite() {
            return Err(SaveError::InvalidValue);
        }
        if !(0.0..=1.0).contains(&entry.state) {
            return Err(SaveError::InvalidValue);
        }
    }
    let mut ids = Vec::with_capacity(entries.len());
    for entry in entries {
        pack.traits
            .iter()
            .find(|definition| definition.id == entry.id)
            .ok_or(SaveError::InvalidContentReference)?;
        ids.push(entry.id.as_str());
    }
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

fn validate_habituation(
    entries: &[SavedHabituation],
    pack: &ContentPack,
    minimum: f32,
    maximum: f32,
    pre_aquarium_bike: bool,
) -> Result<(), SaveError> {
    if exceeds_limit(entries.len(), MAX_LIST_ENTRIES) {
        return Err(SaveError::InvalidValue);
    }
    let mut keys = Vec::with_capacity(entries.len());
    for entry in entries {
        // **Rows, not interactions.** `learn_and_manage` keys
        // habituation on the same flyout row scoring uses, so a sim
        // who has cooked dinner carries an entry on the fridge at row
        // 1 - its chain. Validating these as interactions rejected the
        // snapshot of any household that had ever eaten a cooked meal,
        // which by tick 1 770 of the shipped lot is all of them.
        validate_flyout_row(pack, &entry.object, entry.interaction, pre_aquarium_bike)?;
        if !entry.value.is_finite() {
            return Err(SaveError::InvalidValue);
        }
        if !(minimum..=maximum).contains(&entry.value) {
            return Err(SaveError::InvalidValue);
        }
        keys.push((entry.object.as_str(), entry.interaction));
    }
    keys.sort_unstable();
    if keys.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(SaveError::InvalidValue);
    }
    Ok(())
}

/// **A `Target` names one of THREE things, not one.** `follow_path`
/// dispatches on what it finds at the far end: the `CHAIN_STEP`
/// sentinel means a station in a running chain, a smart object means
/// that object's interaction, and an AGENT means a conversation whose
/// index addresses `pack.social` instead of the object's interactions.
///
/// This validator modelled only the middle case, and the two it missed
/// are ordinary play rather than corner cases: **28.4% of ticks in a
/// 36 000-tick shipped-lot run produced a snapshot that would not
/// load** - `InvalidContentReference` for every save taken while
/// somebody walked to a chain station (`u32::MAX` is not a valid
/// interaction index), `InvalidEntityReference` for every save taken
/// while somebody walked over to talk (a sim carries no
/// `smart_object`). The 173-tick seam test passed because the first
/// walk-to-talk of the shipped lot begins at tick 188.
///
/// The bounds are a SAFETY boundary rather than a formality: on
/// arrival `follow_path` indexes `interactions[..]` and `social[..]`
/// directly, so an out-of-range index restored from a file would
/// panic in the middle of a tick. Every arm here bounds the index the
/// arm it authorises will use.
fn validate_target_reference(
    entities: &[SavedEntity],
    pack: &ContentPack,
    index: u32,
    interaction: u32,
    pre_aquarium_bike: bool,
    references: ActorReferences,
) -> Result<(), SaveError> {
    let entity = validate_entity_reference(entities, index)?;
    if let Some(object) = entity.smart_object.as_deref() {
        // A chain step: the step's own content is reached through
        // `ChainState`, which is validated on its own, so the target
        // carries no index to bound here.
        if interaction == CHAIN_STEP {
            return Ok(());
        }
        return validate_object_interaction(pack, object, interaction, pre_aquarium_bike);
    }
    validate_social_partner(entity, pack, interaction, references)
}

/// The same union for a QUEUED order - a front-of-queue `Intent` or a
/// `UseObject` in the saved command log. It differs from a live target
/// in one way: an order addresses an object by FLYOUT ROW, and the
/// rows past the interactions are that object's chains ([K5]), so a
/// legal row runs to `interactions.len() + chains advertised here`.
fn validate_order_reference(
    entities: &[SavedEntity],
    pack: &ContentPack,
    index: u32,
    interaction: u32,
    pre_aquarium_bike: bool,
    references: ActorReferences,
) -> Result<(), SaveError> {
    let entity = validate_entity_reference(entities, index)?;
    let Some(object) = entity.smart_object.as_deref() else {
        return validate_social_partner(entity, pack, interaction, references);
    };
    validate_flyout_row(pack, object, interaction, pre_aquarium_bike)
}

/// An object's addressable ROWS: its interactions, then one per chain
/// it advertises ([K5]). This is the index space of a flyout click, of
/// a queued order, and of a habituation key - three callers that must
/// agree with `select_action`, which mints the rows.
fn validate_flyout_row(
    pack: &ContentPack,
    object: &str,
    row: u32,
    pre_aquarium_bike: bool,
) -> Result<(), SaveError> {
    reject_impossible_pre_aquarium_bike_row(object, row, pre_aquarium_bike)?;
    let id = resolve_object(pack, object)?;
    if terri_data::is_latest_pre_books_pack(pack) && object == "dining_table" && row == 1 {
        return Ok(());
    }
    let rows = crate::action_rows::rows(pack, id).len();
    if row as usize >= rows {
        return Err(SaveError::InvalidContentReference);
    }
    Ok(())
}

/// A reference whose far end is a person: it must BE a person, and the
/// index addresses the social table.
fn validate_social_partner(
    entity: &SavedEntity,
    pack: &ContentPack,
    interaction: u32,
    references: ActorReferences,
) -> Result<(), SaveError> {
    if !entity.agent || (references == ActorReferences::Household && entity.sim_id.is_none()) {
        return Err(SaveError::InvalidEntityReference);
    }
    if interaction as usize >= pack.social.len() {
        return Err(SaveError::InvalidContentReference);
    }
    Ok(())
}

fn validate_entity_reference(
    entities: &[SavedEntity],
    index: u32,
) -> Result<&SavedEntity, SaveError> {
    entities
        .binary_search_by_key(&index, |entity| entity.index)
        .ok()
        .map(|position| &entities[position])
        .ok_or(SaveError::InvalidEntityReference)
}

fn validate_actor_reference(
    entities: &[SavedEntity],
    index: u32,
    references: ActorReferences,
) -> Result<&SavedEntity, SaveError> {
    if references == ActorReferences::Household {
        return validate_agent_reference(entities, index);
    }
    let entity = validate_entity_reference(entities, index)?;
    if !entity.agent {
        return Err(SaveError::InvalidEntityReference);
    }
    Ok(entity)
}

fn validate_agent_reference(
    entities: &[SavedEntity],
    index: u32,
) -> Result<&SavedEntity, SaveError> {
    let entity = validate_entity_reference(entities, index)?;
    if !entity.agent {
        return Err(SaveError::InvalidEntityReference);
    }
    if entity.sim_id.is_none() {
        return Err(SaveError::InvalidEntityReference);
    }
    Ok(entity)
}

fn validate_object_interaction(
    pack: &ContentPack,
    id: &str,
    interaction: u32,
    pre_aquarium_bike: bool,
) -> Result<(), SaveError> {
    reject_impossible_pre_aquarium_bike_row(id, interaction, pre_aquarium_bike)?;
    let object = resolve_object(pack, id)?;
    if interaction as usize >= pack.object(object).interactions.len() {
        return Err(SaveError::InvalidContentReference);
    }
    Ok(())
}

fn reject_impossible_pre_aquarium_bike_row(
    object: &str,
    row: u32,
    pre_aquarium_bike: bool,
) -> Result<(), SaveError> {
    if pre_aquarium_bike && row == 0 && AQUARIUM_BIKE_PERSISTENCE_KEYS.contains(&object) {
        return Err(SaveError::InvalidContentReference);
    }
    Ok(())
}

fn resolve_object(pack: &ContentPack, id: &str) -> Result<ObjectDefId, SaveError> {
    pack.find(id).ok_or(SaveError::InvalidContentReference)
}

fn resolve_entity(slots: &[Option<Entity>], index: u32) -> Result<Entity, SaveError> {
    slots
        .get(index as usize)
        .copied()
        .flatten()
        .ok_or(SaveError::InvalidEntityReference)
}

fn strictly_increasing(values: impl IntoIterator<Item = u32>) -> bool {
    let mut previous = None;
    for value in values {
        if previous.is_some_and(|previous| value <= previous) {
            return false;
        }
        previous = Some(value);
    }
    true
}

fn exceeds_limit(value: usize, inclusive_maximum: usize) -> bool {
    value > inclusive_maximum
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::prelude::With;
    use terri_core::NeedId;

    fn blank_entity(index: u32) -> SavedEntity {
        SavedEntity {
            index,
            position: None,
            agent: false,
            smart_object: None,
            reserved: false,
            path: None,
            target: None,
            conversation_voice: None,
            eating: None,
            restless: false,
            blocked: false,
            wander_pause_ticks: None,
            selected: false,
            intents: None,
            needs: None,
            habituation: None,
            sim_id: None,
            sim_name: None,
            personality: None,
            relationships: None,
            socialising: None,
            satisfaction: None,
            hobbies: None,
            traits: None,
            fumbled_delta_scale: None,
            career: None,
            commuting: false,
            at_work_ticks: None,
            chain: None,
            carrying: None,
            step_work_ticks: None,
        }
    }

    fn rich_snapshot() -> SaveSnapshotV1 {
        let sim = Sim::new_from_shipped_lot();
        let pack = sim.world().resource::<Content>().0;
        let mut snapshot = sim.save_snapshot();

        let object = snapshot
            .entities
            .iter()
            .find(|entity| {
                entity.smart_object.as_deref().is_some_and(|id| {
                    pack.find(id)
                        .is_some_and(|def| !pack.object(def).interactions.is_empty())
                })
            })
            .expect("shipped lot has an interactive object")
            .clone();
        let agents: Vec<u32> = snapshot
            .entities
            .iter()
            .filter(|entity| entity.agent)
            .map(|entity| entity.index)
            .collect();
        assert!(agents.len() >= 2, "shipped household has at least two sims");

        for entity in &mut snapshot.entities {
            entity.selected = false;
        }
        let agent = snapshot
            .entities
            .iter_mut()
            .find(|entity| entity.index == agents[0])
            .expect("first agent remains live");
        let object_name = object
            .smart_object
            .clone()
            .expect("chosen object has a definition");
        agent.path = Some(SavedPath {
            steps: vec![(2, 3), (3, 3)],
            cursor: 1,
        });
        agent.target = Some(SavedTarget {
            object: object.index,
            interaction: 0,
        });
        agent.eating = Some(SavedEating {
            object: object_name.clone(),
            interaction: 0,
            remaining_ticks: 17,
        });
        agent.restless = true;
        agent.blocked = true;
        agent.wander_pause_ticks = Some(8);
        agent.selected = true;
        agent.intents = Some(vec![SavedIntent {
            object: object.index,
            interaction: 0,
        }]);
        agent.habituation = Some(vec![SavedHabituation {
            object: object_name,
            interaction: 0,
            value: 0.375,
        }]);
        agent.relationships = Some(vec![(1_000, -0.25), (2_000, 0.75)]);
        agent.socialising = Some(SavedSocialising {
            interaction: 0,
            partner: agents[1],
            remaining_ticks: 11,
        });
        agent.satisfaction = Some(83.5);
        agent.fumbled_delta_scale = Some(0.5);
        agent.commuting = true;
        agent.at_work_ticks = Some(19);
        agent.step_work_ticks = Some(23);
        if let Some(chain) = pack.chains.first() {
            agent.chain = Some(SavedChainState {
                chain: chain.id.clone(),
                step: 0,
                fumble_scale: 0.625,
            });
        }
        if let Some(item) = pack.item_kinds.first() {
            agent.carrying = Some(item.clone());
        }

        snapshot.queued_commands = vec![
            SavedCommand::Select(Some(agents[0])),
            SavedCommand::UseObject {
                agent: agents[0],
                object: object.index,
                interaction: 0,
            },
            SavedCommand::TalkTo {
                agent: agents[0],
                target: agents[1],
                interaction: 0,
            },
            // The front placements too, so the capture and restore arms
            // for both are on the exact round trip rather than only
            // compiled: a swapped or lossy mapping would fail
            // `a_rich_snapshot_restores_every_saved_field_exactly`.
            SavedCommand::UseObjectFirst {
                agent: agents[0],
                object: object.index,
                interaction: 0,
            },
            SavedCommand::TalkToFirst {
                agent: agents[0],
                target: agents[1],
                interaction: 0,
            },
        ];
        snapshot
    }

    fn rich_agent_mut(snapshot: &mut SaveSnapshotV1) -> &mut SavedEntity {
        snapshot
            .entities
            .iter_mut()
            .find(|entity| entity.target.is_some())
            .expect("rich fixture has the exercised agent")
    }

    fn assert_validation(snapshot: &SaveSnapshotV1, expected: Result<(), SaveError>, label: &str) {
        assert_eq!(
            validate_snapshot(snapshot, terri_data::pack()),
            expected,
            "{label}"
        );
    }

    fn assert_invalid_entity(
        label: &str,
        mutate: impl FnOnce(&mut SavedEntity),
        expected: SaveError,
    ) {
        let mut snapshot = rich_snapshot();
        mutate(rich_agent_mut(&mut snapshot));
        assert_validation(&snapshot, Err(expected), label);
    }

    /// What a legacy load draws from the restored generator: one instinct
    /// per living person, then one value per affinity kind per living
    /// person ([OA-values]). Only the generator's state is in a V1 record.
    pub(super) fn after_legacy_load_draws(mut snapshot: SaveSnapshotV1) -> SaveSnapshotV1 {
        let agents = snapshot
            .entities
            .iter()
            .filter(|entity| entity.agent)
            .count();
        for _ in 0..agents {
            snapshot.rng.range(41);
        }
        for _ in 0..agents * terri_data::pack().affinities.len() {
            snapshot.rng.next_f32();
        }
        snapshot
    }

    #[test]
    fn a_rich_snapshot_restores_every_saved_field_exactly() {
        let snapshot = rich_snapshot();
        // Exercise the frozen codec before current-world adoption reconciles
        // deliberately contradictory activity fields in this exhaustive record.
        let restored = restore_legacy(snapshot.clone(), terri_data::pack(), Carried::default())
            .expect("valid rich snapshot restores");
        assert_eq!(restored.save_snapshot(), snapshot);
    }

    /// **Sparse means sparse**, and the capture side had no test at all.
    ///
    /// `sleep_pressure` is written as "only the sims actually carrying
    /// pressure", and absence is how a zero is stored. Nothing checked
    /// that, so the sweep rewrote the `> 0` filter three ways and all
    /// three lived: `< 0` never fires on a `u32` and silently saves
    /// nothing, `== 0` inverts it and saves exactly the sims with nothing
    /// to say, and `>= 0` saves everybody. The last is the sly one - it
    /// round-trips perfectly and only shows up as a save file carrying a
    /// row per sim forever.
    #[test]
    fn only_the_sims_actually_carrying_pressure_are_written_to_a_save() {
        let mut sim = Sim::new_from_shipped_lot();
        let mut agents: Vec<Entity> = sim
            .world_mut()
            .query_filtered::<Entity, bevy_ecs::prelude::With<terri_core::Agent>>()
            .iter(sim.world())
            .collect();
        agents.sort_by_key(|entity| entity.index());
        assert!(
            agents.len() >= 2,
            "this needs one tired sim and one rested one"
        );
        let (tired, rested) = (agents[0], agents[1]);

        sim.world_mut()
            .entity_mut(tired)
            .insert(terri_core::SleepPressure { ticks: 7 });
        // Explicitly zero rather than absent, which is the case that
        // separates "only non-zero" from "everyone who has the component".
        sim.world_mut()
            .entity_mut(rested)
            .insert(terri_core::SleepPressure { ticks: 0 });

        let snapshot = sim.save_snapshot();
        assert_eq!(
            snapshot.sleep_pressure.len(),
            1,
            "exactly the one sim on empty, and nobody else: {:?}",
            snapshot.sleep_pressure
        );
        assert_eq!(
            snapshot.sleep_pressure[0].1, 7,
            "and it is the tired sim's count, not the rested sim's zero"
        );

        // And it comes back, so the sparseness is a storage decision
        // rather than a loss.
        let mut restored = Sim::new_from_shipped_lot();
        restored
            .load_snapshot(snapshot)
            .expect("a snapshot carrying pressure restores");
        assert_eq!(
            restored
                .world()
                .get::<terri_core::SleepPressure>(tired)
                .map(|p| p.ticks),
            Some(7),
            "the counter has to survive the round trip - it counts elapsed \
             ticks and nothing in a loaded world can recompute it"
        );
    }

    #[test]
    fn satisfaction_restores_without_reapplying_baseline_or_trait_bias() {
        for (saved_value, expected) in [
            (0.0, 0.0),
            (46.0, 46.0),
            (50.0, 50.0),
            (100.0, 100.0),
            (12345.0, 100.0),
        ] {
            let mut sim = Sim::new_from_shipped_lot();
            let mut snapshot = sim.save_snapshot_v5();
            let person = snapshot
                .world
                .entities
                .iter_mut()
                .find(|person| person.satisfaction.is_some())
                .unwrap();
            let index = person.index;
            person.satisfaction = Some(saved_value);
            sim.load_snapshot_v5(snapshot.clone()).unwrap();
            assert_eq!(sim.satisfaction_of(index), Some(expected));
            snapshot
                .world
                .entities
                .iter_mut()
                .find(|person| person.index == index)
                .unwrap()
                .satisfaction = Some(expected);
            let captured = sim.save_snapshot_v5();
            assert_eq!(captured, snapshot, "only the historical score may saturate");
            sim.load_snapshot_v5(captured.clone()).unwrap();
            assert_eq!(sim.save_snapshot_v5(), captured, "load must be idempotent");
        }
    }

    #[test]
    fn a_running_sim_continues_identically_across_the_save_seam() {
        let mut uninterrupted = Sim::new_from_shipped_lot();
        for _ in 0..173 {
            uninterrupted.tick();
        }

        let state = uninterrupted.current_v19_view();
        let mut resumed = Sim::new_from_shipped_lot();
        resumed
            .load_current_v19_view(state.clone())
            .expect("own snapshot restores");
        assert_eq!(resumed.current_v19_view(), state);

        for tick_after_load in 1..=300 {
            uninterrupted.tick();
            resumed.tick();
            assert_eq!(
                resumed.world_hash(),
                uninterrupted.world_hash(),
                "world diverged {tick_after_load} ticks after load"
            );
        }
        assert_eq!(
            resumed.current_v19_view(),
            uninterrupted.current_v19_view(),
            "unhashed RNG, queues, and transient action state diverged"
        );
    }

    /// **Every tick of a played hour must produce a save that loads.**
    ///
    /// The seam test above saves once, at tick 173, and that single
    /// early sample is how three separate rejections shipped: the
    /// first walk-to-talk of the shipped lot begins at tick 188, the
    /// first chain-station walk later still, and the first habituation
    /// entry on a chain row at tick 1 770. Measured on the shipped lot
    /// before the fix, **28.4% of 36 000 ticks produced a snapshot
    /// that could not be loaded at all** - a player who saved at a
    /// random moment had better than a one-in-four chance of a file
    /// the game would refuse.
    ///
    /// So this walks ticks rather than sampling one, and it asserts
    /// COVERAGE first: a run where nobody ever walked to a chat would
    /// pass vacuously and leave the same hole open.
    #[test]
    fn every_tick_of_a_played_stretch_produces_a_loadable_save() {
        const TICKS: u64 = 2_000;
        // **A fixed seed, not the shipped one.** Whether a walk over to
        // talk falls inside 2 000 ticks depends on the generator: the four
        // affinity draws each person takes at spawn ([OA-values]) moved the
        // shipped seed's run to one without a walk to talk. Pinning a seed
        // keeps the run independent of the shipped one; the coverage
        // assertions at the end decide whether this seed still reaches
        // both arms.
        let mut sim = Sim::new_from_shipped_lot_with_seed(2);
        // **Start the household hungry rather than waiting for it to get
        // there.** The two arms below need a sim to use a chain station
        // enough times to habituate to one of its flyout rows, and a
        // household that starts full spends most of a short run merely
        // getting peckish. That made the tick budget a proxy for the decay
        // rates: this fixture went vacuous once when the circadian curve
        // was tuned and again when sleep slowed decay, both times because
        // a knob somewhere else moved how long "long enough" is.
        //
        // Hunger only, and set rather than nudged, so the state this
        // starts from is a fact about the fixture instead of a
        // consequence of every rate in `tuning.toml`. It also keeps the
        // run at 2 000 ticks, which matters: `ci.yml` bounds each mutant's
        // whole workspace test run at 60 s, and this test is one of the
        // slowest in it.
        // Request a real dinner through its flyout row. This save fixture
        // covers the resulting chain states without depending on which
        // recovery option the autonomy policy currently prefers.
        let (diner, fridge, dinner_row) = {
            let world = sim.world_mut();
            let pack = world.resource::<Content>().0;
            let chain = pack.chains.first().expect("a shipped chain");
            let fridge_def = chain.advertised_by;
            let dinner_row = pack
                .object(fridge_def)
                .interactions
                .iter()
                .position(|a| a.id == "cook_dinner")
                .expect("bound dinner") as u32;
            let diner = world
                .query_filtered::<Entity, bevy_ecs::query::With<Agent>>()
                .iter(world)
                .min_by_key(|entity| entity.index_u32())
                .unwrap();
            let fridge = world
                .query::<(Entity, &SmartObject)>()
                .iter(world)
                .find(|(_, object)| object.0 == fridge_def)
                .unwrap()
                .0;
            (diner, fridge, dinner_row)
        };
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObject {
                agent: diner.index_u32(),
                object: fridge.index_u32(),
                interaction: dinner_row,
            });
        let mut others: Vec<_> = sim
            .world_mut()
            .query_filtered::<Entity, bevy_ecs::query::With<Agent>>()
            .iter(sim.world())
            .filter(|p| *p != diner)
            .collect();
        others.sort_by_key(|p| p.index_u32());
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::TalkTo {
                agent: others[0].index_u32(),
                target: others[1].index_u32(),
                interaction: 0,
            });
        let mut saw_walk_to_talk = false;
        let mut saw_chain_row_habituation = false;

        for tick in 1..=TICKS {
            // **Keep the household under pressure, rather than waiting
            // for the decay rates to put it there.**
            //
            // Both arms below need a specific thing to HAPPEN - somebody
            // walking over to talk, and somebody habituating to a chain's
            // flyout row - and left alone this fixture reached them only
            // because 2 000 ticks of shipped decay happened to be long
            // enough. That made the tick budget a proxy for every rate in
            // `tuning.toml`: it went vacuous once when the circadian curve
            // was tuned, and again when sleep slowed decay, both times for
            // a reason that had nothing to do with saving or loading.
            //
            // **Hunger only, and only every 500 ticks.** The talk arm
            // below reaches itself perfectly well on organic play and
            // always did; it was the chain arm that needed help. Three
            // attempts at helping both broke the talk arm instead, by
            // keeping the house hungry enough that eating outscored
            // company every time a sim chose. A fixture that leans on the
            // simulation should lean exactly as hard as it has to.
            if tick % 500 == 1 {
                let world = sim.world_mut();
                let agents: Vec<bevy_ecs::entity::Entity> = world
                    .query_filtered::<bevy_ecs::entity::Entity, bevy_ecs::query::With<terri_core::Agent>>()
                    .iter(world)
                    .collect();
                for agent in agents {
                    if let Some(mut needs) = world.get_mut::<terri_core::Needs>(agent) {
                        needs.set(terri_core::NeedId::Hunger, 12.0);
                    }
                }
            }
            // And company, staggered half a cycle away, with energy
            // topped up so the sim is awake to want it. The circadian
            // rhythm made this necessary: with the clock steering sleep,
            // 2 000 ticks of organic play no longer contained a walk over
            // to chat, because the tired half of the day is now spent in
            // bed rather than milling about.
            if tick % 500 == 251 {
                let world = sim.world_mut();
                let agents: Vec<bevy_ecs::entity::Entity> = world
                    .query_filtered::<bevy_ecs::entity::Entity, bevy_ecs::query::With<terri_core::Agent>>()
                    .iter(world)
                    .collect();
                for agent in agents {
                    if let Some(mut needs) = world.get_mut::<terri_core::Needs>(agent) {
                        needs.set(terri_core::NeedId::Social, 6.0);
                        needs.set(terri_core::NeedId::Energy, 100.0);
                    }
                }
            }
            if tick == 1 {
                // Give the requested dinner enough time to finish before
                // urgent deprivation interrupts it; the other Sims retain
                // the staggered pressure that exercises walk-to-talk.
                let mut needs = sim.world_mut().get_mut::<Needs>(diner).unwrap();
                *needs = Needs::all_at(100.0);
                needs.set(NeedId::Hunger, 40.0);
            }
            sim.tick();
            let snapshot = sim.save_snapshot();

            // What this tick actually exercises, so the pass is not vacuous.
            for entity in &snapshot.entities {
                if let Some(target) = entity.target {
                    let far_end = snapshot
                        .entities
                        .iter()
                        .find(|other| other.index == target.object)
                        .expect("a target names a saved entity");
                    if far_end.agent {
                        saw_walk_to_talk = true;
                    }
                }
                if let Some(entries) = &entity.habituation {
                    let pack = sim.world().resource::<Content>().0;
                    for entry in entries {
                        let object = pack.find(&entry.object).expect("a saved object id");
                        if crate::action_rows::resolve(pack, object, entry.interaction)
                            .is_some_and(|row| row.recipe.is_some())
                        {
                            saw_chain_row_habituation = true;
                        }
                    }
                }
            }

            let mut fresh = Sim::new_from_shipped_lot();
            assert_eq!(
                fresh.load_current_v6_view(sim.current_v6_view()),
                Ok(()),
                "the snapshot taken at tick {tick} will not load"
            );
        }

        assert!(
            saw_walk_to_talk,
            "fixture is vacuous: nobody walked over to talk in {TICKS} ticks, \
             so the sim-target arm was never validated"
        );
        assert!(
            saw_chain_row_habituation,
            "fixture is vacuous: nobody habituated to a chain row in {TICKS} ticks, \
             so the flyout-row arm was never validated"
        );
    }

    /// A saved clip pair is two numeric rows into the pack, so it gets the
    /// same treatment every other numeric row gets.
    ///
    /// Without the bounds check a file could name clips the current pack does
    /// not have, and the conversation would restore holding a pair whose
    /// lengths have nothing to do with the `remaining_ticks` beside it: the
    /// audio-to-simulation desync the clip-driven duration exists to remove.
    /// Without the distinctness check it could describe a conversation that
    /// plays one recording twice, which the draw cannot produce and [D9] says
    /// must therefore have no representation.
    #[test]
    fn a_saved_voice_pair_is_bounded_by_the_clip_library_and_must_be_distinct() {
        let sim = Sim::new_from_shipped_lot();
        let clips = sim.world().resource::<Content>().0.voice_clips.len();
        assert!(
            clips >= 2,
            "the shipped pack needs a voice library for this to mean anything"
        );
        let base = sim.save_snapshot();
        let agent = base
            .entities
            .iter()
            .find(|entity| entity.agent)
            .map(|entity| entity.index)
            .expect("the shipped lot spawns agents");

        let partner = base
            .entities
            .iter()
            .find(|entity| entity.agent && entity.index != agent)
            .map(|entity| entity.index)
            .expect("the shipped lot spawns more than one agent");

        // A pair only exists as part of a conversation, so the fixture writes
        // one. Setting the pair alone is its own rejection case below.
        let with_voice = |first: u32, second: u32| {
            let mut snapshot = base.clone();
            let row = snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == agent)
                .expect("agent");
            row.socialising = Some(SavedSocialising {
                interaction: 0,
                partner,
                remaining_ticks: 20,
            });
            row.conversation_voice = Some(SavedConversationVoice { first, second });
            snapshot
        };

        assert_validation(&with_voice(0, 1), Ok(()), "a pair the library holds");

        // The pair without the conversation it belongs to.
        let mut orphaned = with_voice(0, 1);
        orphaned
            .entities
            .iter_mut()
            .find(|entity| entity.index == agent)
            .expect("agent")
            .socialising = None;
        assert_validation(
            &orphaned,
            Err(SaveError::InvalidContentReference),
            "a clip pair with no conversation to belong to",
        );
        assert_validation(
            &with_voice(0, clips as u32),
            Err(SaveError::InvalidContentReference),
            "a second clip one past the end of the library",
        );
        assert_validation(
            &with_voice(clips as u32, 0),
            Err(SaveError::InvalidContentReference),
            "a first clip one past the end of the library",
        );
        // Both halves separately, so the `||` between them cannot become `&&`
        // without a test noticing.
        assert_validation(
            &with_voice(1, 1),
            Err(SaveError::InvalidContentReference),
            "a conversation that plays one recording twice",
        );
    }

    /// A `Target` whose far end is a PERSON is a conversation being
    /// walked to, and its index addresses `pack.social` rather than
    /// any object's interactions. Held separately from the walked
    /// test above because that one proves the case occurs and this one
    /// pins what makes it legal - including the two ways it is not.
    #[test]
    fn a_target_on_another_sim_is_a_conversation_and_is_bounded_by_the_social_table() {
        let sim = Sim::new_from_shipped_lot();
        let social_count = sim.world().resource::<Content>().0.social.len();
        assert!(social_count > 0, "fixture needs a social table");
        let base = sim.save_snapshot();
        let agents: Vec<u32> = base
            .entities
            .iter()
            .filter(|entity| entity.agent)
            .map(|entity| entity.index)
            .collect();
        assert!(agents.len() >= 2, "fixture needs two sims");

        let with_target = |object: u32, interaction: u32| {
            let mut snapshot = base.clone();
            let agent = snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == agents[0])
                .expect("first sim");
            agent.target = Some(SavedTarget {
                object,
                interaction,
            });
            snapshot
        };

        assert_validation(
            &with_target(agents[1], 0),
            Ok(()),
            "walking over to talk to a housemate",
        );
        assert_validation(
            &with_target(agents[1], social_count as u32),
            Err(SaveError::InvalidContentReference),
            "a social index past the table would panic on arrival",
        );

        // **Both halves of "is a person", each failing alone.** A
        // conversation partner has to be an `Agent` AND carry a
        // `SimId`; a file where only one holds describes a thing the
        // runtime has no name for. Testing them only together leaves
        // the `||` between them free to become `&&` - which is exactly
        // what the mutation sweep found when this test asserted the
        // happy path and the bounds and nothing else.
        let half_a_person = |strip_agent: bool, strip_id: bool| {
            let mut snapshot = base.clone();
            let partner = snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == agents[1])
                .expect("second sim");
            if strip_agent {
                partner.agent = false;
            }
            if strip_id {
                partner.sim_id = None;
            }
            let agent = snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == agents[0])
                .expect("first sim");
            agent.target = Some(SavedTarget {
                object: agents[1],
                interaction: 0,
            });
            snapshot
        };
        assert_validation(
            &half_a_person(true, false),
            Err(SaveError::InvalidEntityReference),
            "a target on a non-agent that still carries a SimId",
        );
        assert_validation(
            &half_a_person(false, true),
            Err(SaveError::InvalidEntityReference),
            "a target on an agent with no SimId",
        );
    }

    /// The `CHAIN_STEP` sentinel is not an interaction index and must
    /// not be bounded as one: the step's content is reached through
    /// `ChainState`, which carries its own validation.
    #[test]
    fn a_target_on_a_chain_station_carries_the_sentinel_rather_than_an_index() {
        let sim = Sim::new_from_shipped_lot();
        let base = sim.save_snapshot();
        let station = base
            .entities
            .iter()
            .find(|entity| entity.smart_object.is_some())
            .expect("shipped lot has objects")
            .index;
        let agent = base
            .entities
            .iter()
            .find(|entity| entity.agent)
            .expect("shipped household")
            .index;

        let mut snapshot = base.clone();
        snapshot
            .entities
            .iter_mut()
            .find(|entity| entity.index == agent)
            .expect("the sim")
            .target = Some(SavedTarget {
            object: station,
            interaction: CHAIN_STEP,
        });
        assert_validation(&snapshot, Ok(()), "mid-chain, walking to a station");
    }

    /// Habituation, a queued intent and a saved `UseObject` all address
    /// an object by FLYOUT ROW, and the rows past its interactions are
    /// its chains ([K5]). One row past the last chain is out of range
    /// for all three.
    #[test]
    fn flyout_rows_run_through_the_chains_and_stop_after_them() {
        let sim = Sim::new_from_shipped_lot();
        let pack = sim.world().resource::<Content>().0;
        let base = sim.save_snapshot();

        let (advertiser, rows) = base
            .entities
            .iter()
            .find_map(|entity| {
                let id = entity.smart_object.as_deref()?;
                let object = pack.find(id)?;
                let rows = crate::action_rows::rows(pack, object);
                rows.iter()
                    .any(|row| row.recipe.is_some())
                    .then_some((entity.index, rows.len()))
            })
            .expect("shipped content advertises a chain from a placed object");
        let id = base
            .entities
            .iter()
            .find(|entity| entity.index == advertiser)
            .and_then(|entity| entity.smart_object.clone())
            .expect("the advertiser's id");
        let agent = base
            .entities
            .iter()
            .find(|entity| entity.agent)
            .expect("shipped household")
            .index;

        let last_chain_row = (rows - 1) as u32;
        let past_the_end = rows as u32;

        let habituated = |row: u32| {
            let mut snapshot = base.clone();
            snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == agent)
                .expect("the sim")
                .habituation = Some(vec![SavedHabituation {
                object: id.clone(),
                interaction: row,
                value: 0.5,
            }]);
            snapshot
        };
        assert_validation(
            &habituated(last_chain_row),
            Ok(()),
            "habituated to a cooked dinner",
        );
        assert_validation(
            &habituated(past_the_end),
            Err(SaveError::InvalidContentReference),
            "habituated to a row no flyout can show",
        );

        let intended = |row: u32| {
            let mut snapshot = base.clone();
            snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == agent)
                .expect("the sim")
                .intents = Some(vec![SavedIntent {
                object: advertiser,
                interaction: row,
            }]);
            snapshot
        };
        assert_validation(&intended(last_chain_row), Ok(()), "queued a cooked dinner");
        assert_validation(
            &intended(past_the_end),
            Err(SaveError::InvalidContentReference),
            "queued a row no flyout can show",
        );

        let commanded = |row: u32| {
            let mut snapshot = base.clone();
            snapshot.queued_commands = vec![SavedCommand::UseObject {
                agent,
                object: advertiser,
                interaction: row,
            }];
            snapshot
        };
        assert_validation(
            &commanded(last_chain_row),
            Ok(()),
            "a click on the chain row, still in the queue",
        );
        assert_validation(
            &commanded(past_the_end),
            Err(SaveError::InvalidContentReference),
            "a click on a row no flyout can show",
        );
    }

    #[test]
    fn live_entity_indices_on_both_sides_of_a_hole_are_preserved() {
        let mut source = Sim::new_from_shipped_lot();
        let trailing = source.world_mut().spawn_empty().id();
        let hole_index = source.save_snapshot().entities[2].index;
        let hole = source
            .world()
            .entities()
            .resolve_from_index(EntityIndex::from_raw_u32(hole_index).expect("ordinary index"));
        assert!(source.world_mut().despawn(hole));

        let snapshot = source.save_snapshot();
        assert!(
            snapshot
                .entities
                .iter()
                .any(|entity| entity.index == trailing.index_u32()),
            "fixture needs a live entity after the hole"
        );
        assert!(
            snapshot
                .entities
                .iter()
                .all(|entity| entity.index != hole_index),
            "fixture needs a real hole"
        );

        let restored = restore_legacy(snapshot.clone(), terri_data::pack(), Carried::default())
            .expect("a sparse live-entity index space restores");
        assert_eq!(restored.save_snapshot(), snapshot);
    }

    #[test]
    fn authored_facing_is_restored_only_for_an_exact_placement_match() {
        let pack = terri_data::pack();
        let placement = pack
            .lot
            .placements
            .iter()
            .find(|placement| placement.sprite != pack.object(placement.object).sprite)
            .expect("shipped lot has a faced object");
        let position = SavedPosition {
            x: placement.x,
            y: placement.y,
        };

        assert!(placement_matches(placement, placement.object, position));
        let other_object = pack
            .objects
            .iter()
            .enumerate()
            .map(|(index, _)| ObjectDefId(index as u32))
            .find(|object| *object != placement.object)
            .expect("shipped pack has another object");
        assert!(!placement_matches(placement, other_object, position));
        assert!(!placement_matches(
            placement,
            placement.object,
            SavedPosition {
                x: position.x + 0.25,
                y: position.y,
            }
        ));
        assert!(!placement_matches(
            placement,
            placement.object,
            SavedPosition {
                x: position.x,
                y: position.y + 0.25,
            }
        ));

        let snapshot = Sim::new_from_shipped_lot().save_snapshot();
        let saved = snapshot
            .entities
            .iter()
            .find(|entity| {
                entity.position == Some(position)
                    && entity
                        .smart_object
                        .as_deref()
                        .is_some_and(|id| pack.find(id) == Some(placement.object))
            })
            .expect("faced placement exists in the snapshot");
        let index = saved.index;
        let mut restored = Sim::new_from_shipped_lot();
        restored
            .load_snapshot(snapshot)
            .expect("shipped snapshot restores");
        let entity = restored
            .world()
            .entities()
            .resolve_from_index(EntityIndex::from_raw_u32(index).expect("ordinary saved index"));
        assert_eq!(
            restored.world().get::<SpriteVariant>(entity).copied(),
            Some(SpriteVariant(placement.sprite)),
            "the authored facing sprite must survive the save seam"
        );
    }

    #[test]
    fn authored_and_dynamic_action_sockets_reconstruct_without_entering_save_or_hash_state() {
        let pack = terri_data::pack();
        let chair = pack.find("reading_chair").expect("shipped reading chair");
        let placement = pack
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == chair)
            .expect("the shipped reading chair is placed");
        assert!(!placement.action_sockets.is_empty());

        let mut source = Sim::new_from_shipped_lot();
        let authored = {
            let world = source.world_mut();
            let mut query = world.query::<(Entity, &Position, &SmartObject)>();
            query
                .iter(world)
                .find(|(_, position, object)| {
                    object.0 == chair && position.x == placement.x && position.y == placement.y
                })
                .map(|(entity, _, _)| entity)
                .expect("authored chair entity")
        };
        assert_eq!(
            source
                .world()
                .get::<ResolvedActionSockets>(authored)
                .map(|sockets| sockets.0.as_slice()),
            Some(placement.action_sockets.as_slice())
        );

        let dynamic_position = [
            Position { x: 1.25, y: 1.5 },
            Position { x: 2.25, y: 2.5 },
            Position { x: 3.25, y: 3.5 },
        ]
        .into_iter()
        .find(|position| {
            !pack.lot.placements.iter().any(|candidate| {
                candidate.object == chair && candidate.x == position.x && candidate.y == position.y
            })
        })
        .expect("one candidate is not the authored chair placement");
        let dynamic = source.spawn_object(dynamic_position, chair);
        let fridge = pack.find("fridge").expect("shipped fridge");
        let ordinary = source.spawn_object(Position { x: 4.25, y: 2.5 }, fridge);
        let expected_dynamic = default_action_sockets(pack.object(chair), dynamic_position);
        let snapshot_with_sockets = source.save_snapshot();
        let hash_with_sockets = source.world_hash();

        source
            .world_mut()
            .entity_mut(dynamic)
            .remove::<ResolvedActionSockets>();
        assert_eq!(
            source.save_snapshot(),
            snapshot_with_sockets,
            "the presentation carrier must not widen Save V1"
        );
        assert_eq!(
            source.world_hash(),
            hash_with_sockets,
            "the presentation carrier must not enter the deterministic digest"
        );

        let authored_index = authored.index_u32();
        let dynamic_index = dynamic.index_u32();
        let ordinary_index = ordinary.index_u32();
        let mut restored = Sim::new_from_shipped_lot();
        restored
            .load_snapshot(snapshot_with_sockets)
            .expect("socket-free Save V1 restores");
        let resolve = |index| {
            restored.world().entities().resolve_from_index(
                EntityIndex::from_raw_u32(index).expect("ordinary saved entity index"),
            )
        };
        assert_eq!(
            restored
                .world()
                .get::<ResolvedActionSockets>(resolve(authored_index))
                .map(|sockets| sockets.0.as_slice()),
            Some(placement.action_sockets.as_slice()),
            "the exact authored placement restores its compile-resolved sockets"
        );
        assert_eq!(
            restored
                .world()
                .get::<ResolvedActionSockets>(resolve(dynamic_index))
                .map(|sockets| sockets.0.as_slice()),
            Some(expected_dynamic.as_slice()),
            "a non-colliding dynamic chair restores default-SE sockets"
        );
        assert!(
            restored
                .world()
                .get::<ResolvedActionSockets>(resolve(ordinary_index))
                .is_none(),
            "an ordinary object restores no sentinel socket carrier"
        );
    }

    #[test]
    fn fridge_art_replacement_restores_authored_and_dynamic_objects_without_save_changes() {
        let pack = terri_data::pack();
        let fridge = pack.find("fridge").expect("shipped fridge");
        let expected_sprite = pack.object(fridge).sprite;
        assert_ne!(expected_sprite, 4, "new fridge replaces the legacy sprite");
        let authored_sprite = pack
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == fridge)
            .expect("shipped kitchen fridge")
            .sprite;
        assert_ne!(
            authored_sprite, expected_sprite,
            "the kitchen uses SW while dynamically spawned fridges default to SE"
        );
        let mut source = crate::test_content::without_owned_books(Sim::new_from_shipped_lot());
        let dynamic = source.spawn_object(Position { x: 4.25, y: 2.5 }, fridge);
        let mut fridge_entities = Vec::new();
        {
            let world = source.world_mut();
            let mut query = world.query::<(Entity, &SmartObject)>();
            for (entity, object) in query.iter(world) {
                if object.0 == fridge {
                    fridge_entities.push(entity);
                }
            }
        }
        assert_eq!(fridge_entities.len(), 2);
        assert!(fridge_entities.contains(&dynamic));
        let before = source.save_snapshot();
        let world_hash = source.world_hash();
        // Recreate the pre-replacement presentation. Art is deliberately
        // absent from Save V1, so both layouts must produce identical saves.
        for entity in &fridge_entities {
            source
                .world_mut()
                .entity_mut(*entity)
                .insert(SpriteVariant(4));
        }
        assert_eq!(source.save_snapshot(), before);
        assert_eq!(source.world_hash(), world_hash);
        // An old save is a V1 record, and the V1 loader must still restore
        // both fridges' art from it. A V1 record carries no wall edges, so
        // the world hash, which sees walls since [WT-hash], is compared on the
        // V3 round trip the game now writes, beside the V1 record check.
        let mut historical = restore_legacy(source.save_snapshot(), pack, Carried::default())
            .expect("old fridge art saves load");
        assert_eq!(historical.save_snapshot(), before.clone());
        let mut restored = crate::test_content::without_owned_books(Sim::new_from_shipped_lot());
        restored
            .load_snapshot_v26(source.save_snapshot_v26())
            .expect("current fridge art saves load");
        assert_eq!(restored.save_snapshot(), before);
        assert_eq!(restored.world_hash(), world_hash);
        for (format, world) in [("V1", &mut historical), ("V26", &mut restored)] {
            world.sync_render_buffer();
            for original in &fridge_entities {
                let buffer = world.render_buffer();
                let row = buffer
                    .ids
                    .iter()
                    .position(|id| *id == original.index_u32())
                    .expect("fridge render row");
                assert_eq!(
                    buffer.sprites[row],
                    if *original == dynamic {
                        expected_sprite
                    } else {
                        authored_sprite
                    },
                    "{format}: restoring art must preserve the kitchen's room-facing placement"
                );
            }
        }
    }

    #[test]
    fn authored_foreground_sprite_reconstructs_without_entering_save_v1_or_hash_state() {
        let mut fixture = terri_data::pack().clone();
        let bed = fixture.find("armchair").expect("fixture armchair");
        let expected = fixture.object(fixture.find("floor_lamp").unwrap()).sprite;
        assert_ne!(expected, fixture.object(bed).sprite);
        fixture.objects[bed.0 as usize].foreground_sprite = Some(expected);
        fixture.objects[bed.0 as usize].facing_foreground_sprites.0 = [Some(expected); 4];
        for placement in &mut fixture.lot.placements {
            if placement.object == bed {
                placement.foreground_sprite = Some(expected);
            }
        }
        let pack: &'static ContentPack = Box::leak(Box::new(fixture));
        let placement = pack
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == bed)
            .expect("the fixture armchair is placed");
        let make_sim = || {
            let mut sim = Sim::new_from_lot(&pack.lot, &pack.objects);
            sim.world_mut().insert_resource(Content(pack));
            sim
        };

        let mut source = make_sim();
        let authored = {
            let world = source.world_mut();
            let mut query = world.query::<(Entity, &Position, &SmartObject)>();
            query
                .iter(world)
                .find(|(_, position, object)| {
                    object.0 == bed && position.x == placement.x && position.y == placement.y
                })
                .map(|(entity, _, _)| entity)
                .expect("the authored foreground fixture spawned")
        };
        assert_eq!(
            source.world().get::<ForegroundSprite>(authored),
            Some(&ForegroundSprite(expected))
        );
        let snapshot = source.save_snapshot();
        let hash = source.world_hash();

        source
            .world_mut()
            .entity_mut(authored)
            .remove::<ForegroundSprite>();
        assert_eq!(source.save_snapshot(), snapshot);
        assert_eq!(source.world_hash(), hash);

        let index = authored.index_u32();
        let mut restored = make_sim();
        restored
            .load_snapshot(snapshot)
            .expect("foreground-free Save V1 restores");
        let restored_entity = restored.world().entities().resolve_from_index(
            EntityIndex::from_raw_u32(index).expect("ordinary saved entity index"),
        );
        assert_eq!(
            restored.world().get::<ForegroundSprite>(restored_entity),
            Some(&ForegroundSprite(expected)),
            "Load reconstructs the authored foreground layer from the current placement"
        );
    }

    #[test]
    fn same_id_same_position_dynamic_save_keeps_its_explicit_direction() {
        let shipped = terri_data::pack();
        let shipped_chair = shipped
            .find("reading_chair")
            .expect("shipped reading chair");
        let mut chair = shipped.object(shipped_chair).clone();
        chair.action_sockets = vec![terri_data::CompiledActionSocket {
            id: "asymmetric_seat".to_string(),
            x: 0.25,
            y: -0.25,
            facing: terri_data::CompiledSocketFacing::PositiveX,
        }];
        let base = crate::test_content::pack(vec![chair]);
        let chair = base.find("reading_chair").expect("fixture reading chair");
        let position = Position { x: 6.5, y: 7.5 };
        let default_se = default_action_sockets(base.object(chair), position);
        assert_eq!(default_se.len(), 1);

        // The compiler's NW transform for the asymmetric local offset above:
        // (x, y) becomes (-x, -y), and +x facing becomes -x facing.
        let authored_nw = terri_data::CompiledPlacementSocket {
            x: 6.25,
            y: 7.75,
            facing: terri_data::CompiledSocketFacing::NegativeX,
        };
        assert_ne!(default_se[0].x, authored_nw.x, "rotation must change x");
        assert_ne!(default_se[0].y, authored_nw.y, "rotation must change y");
        assert_ne!(
            default_se[0].facing, authored_nw.facing,
            "rotation must change facing"
        );

        let fixture = Box::leak(Box::new(ContentPack {
            lot: terri_data::CompiledLot {
                width: 16,
                height: 16,
                house: (16, 16),
                yard_look: [0.0, 1.0, 0.0],
                street_look: [0.0, 1.0, 0.0],
                walls: Vec::new(),
                wall_edges: Vec::new(),
                placements: vec![terri_data::CompiledPlacement {
                    object: chair,
                    facing: terri_core::Facing::NorthWest,
                    x: position.x,
                    y: position.y,
                    sprite: base.object(chair).sprite,
                    action_sockets: vec![authored_nw.clone()],
                    foreground_sprite: None,
                }],
                front_door: None,
            },
            ..base.clone()
        }));

        // Deliberately spawn dynamically into the exact authored identity and
        // coordinates without constructing the lot's authored object.
        let mut source = crate::test_content::sim_with(16, 16, fixture);
        let dynamic = source.spawn_object(position, chair);
        assert_eq!(
            source
                .world()
                .get::<ResolvedActionSockets>(dynamic)
                .map(|sockets| sockets.0.as_slice()),
            Some(default_se.as_slice()),
            "before Save, the dynamic object must carry default-SE sockets"
        );
        let snapshot = source.save_snapshot_v3();
        let saved_position = snapshot
            .world
            .entities
            .iter()
            .find(|saved| saved.index == dynamic.index_u32())
            .expect("the dynamic object is present in Save V3")
            .position
            .expect("the dynamic object has a saved position");
        assert!(placement_matches(
            &fixture.lot.placements[0],
            chair,
            saved_position
        ));

        let mut restored = crate::test_content::sim_with(16, 16, fixture);
        restored
            .load_snapshot_v3(snapshot)
            .expect("same-position dynamic Save V3 restores");
        let restored_dynamic = restored.world().entities().resolve_from_index(
            EntityIndex::from_raw_u32(dynamic.index_u32()).expect("ordinary saved entity index"),
        );
        assert_eq!(
            restored
                .world()
                .get::<ResolvedActionSockets>(restored_dynamic)
                .map(|sockets| sockets.0.as_slice()),
            Some(default_se.as_slice()),
            "the saved direction distinguishes a dynamic object from the authored placement"
        );

        let mut historical = crate::test_content::sim_with(16, 16, fixture);
        historical.load_snapshot(source.save_snapshot()).unwrap();
        assert_eq!(
            historical
                .world()
                .get::<ResolvedActionSockets>(restored_dynamic)
                .map(|sockets| sockets.0.as_slice()),
            Some([authored_nw].as_slice()),
            "frozen V1 retains authored inference because it cannot store explicit directions"
        );
    }

    #[test]
    fn load_during_settle_in_reconstructs_the_socketed_render_endpoint_before_another_tick() {
        use crate::render_buffer::{activity, facing, visual_action};

        let pack = terri_data::pack();
        let chair = pack.find("reading_chair").expect("shipped reading chair");
        let settle = pack
            .object(chair)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "settle_in")
            .expect("shipped settle_in") as u32;
        let mut source = Sim::new_from_lot(&pack.lot, &pack.objects);
        source.world_mut().insert_resource(Content(pack));
        let target = {
            let world = source.world_mut();
            let mut query = world.query::<(Entity, &Position, &SmartObject)>();
            query
                .iter(world)
                .find(|(_, _, object)| object.0 == chair)
                .map(|(entity, _, _)| entity)
                .expect("shipped chair entity")
        };
        let socket = source
            .world()
            .get::<ResolvedActionSockets>(target)
            .expect("authored chair has a socket")
            .0[0]
            .clone();
        let path_position = Position { x: 2.5, y: 3.75 };
        let agent = source
            .world_mut()
            .spawn((
                Agent,
                path_position,
                Eating {
                    object: chair,
                    interaction: settle,
                    remaining_ticks: 10,
                },
                Target {
                    object: target,
                    interaction: settle,
                },
            ))
            .id();
        // This deliberately detached reader tests the frozen V1 presentation
        // codec. Public adoption separately reconciles activity and geometry.
        let snapshot = source.save_snapshot();

        let mut restored = restore_legacy(snapshot.clone(), pack, Carried::default())
            .expect("active reading save restores");
        restored.sync_render_buffer_after_commands();
        assert_eq!(restored.save_snapshot(), snapshot);
        let restored_agent = restored.world().entities().resolve_from_index(
            EntityIndex::from_raw_u32(agent.index_u32()).expect("ordinary saved agent index"),
        );
        let row = restored
            .render_buffer()
            .ids
            .iter()
            .position(|&id| id == restored_agent.index_u32())
            .expect("restored reader has a render row");
        let position = row * 2;
        assert_eq!(
            (
                restored.render_buffer().visual_actions[row],
                restored.render_buffer().activities[row],
                restored.render_buffer().facings[row],
            ),
            (visual_action::READ, activity::READING, facing::POSITIVE_X)
        );
        assert_eq!(
            (
                restored.render_buffer().positions[position],
                restored.render_buffer().positions[position + 1],
                restored.render_buffer().prev_positions[position],
                restored.render_buffer().prev_positions[position + 1],
            ),
            (socket.x, socket.y, socket.x, socket.y),
            "Load must seed both displayed samples at the saved tick endpoint"
        );
        assert_eq!(
            restored.world().get::<Position>(restored_agent).copied(),
            Some(path_position)
        );

        for _ in 0..3 {
            source.tick();
            restored.tick();
            assert_eq!(restored.save_snapshot(), source.save_snapshot());
        }
    }

    #[test]
    fn top_level_size_and_order_boundaries_are_enforced_independently() {
        assert!(!exceeds_limit(MAX_LIST_ENTRIES, MAX_LIST_ENTRIES));
        assert!(exceeds_limit(MAX_LIST_ENTRIES + 1, MAX_LIST_ENTRIES));

        let mut empty = rich_snapshot();
        empty.entities.clear();
        empty.issued_sim_ids = 0;
        empty.queued_commands.clear();
        assert_validation(&empty, Ok(()), "empty world is valid");

        let mut zero_width = empty.clone();
        zero_width.grid_width = 0;
        zero_width.blocked_tiles.clear();
        assert_validation(&zero_width, Err(SaveError::InvalidGrid), "zero width");

        let mut zero_height = empty.clone();
        zero_height.grid_height = 0;
        zero_height.blocked_tiles.clear();
        assert_validation(&zero_height, Err(SaveError::InvalidGrid), "zero height");

        let mut maximum_grid = empty.clone();
        maximum_grid.grid_width = 1_024;
        maximum_grid.grid_height = 1_024;
        maximum_grid.blocked_tiles = vec![false; MAX_TILES];
        assert_validation(&maximum_grid, Ok(()), "maximum grid is inclusive");

        maximum_grid.grid_height += 1;
        maximum_grid.blocked_tiles =
            vec![false; maximum_grid.grid_width as usize * maximum_grid.grid_height as usize];
        assert_validation(
            &maximum_grid,
            Err(SaveError::InvalidGrid),
            "one tile row above the cap",
        );

        let mut allocator = empty.clone();
        allocator.issued_sim_ids = MAX_ENTITIES as u32;
        assert_validation(&allocator, Ok(()), "allocator cap is inclusive");
        allocator.issued_sim_ids += 1;
        assert_validation(
            &allocator,
            Err(SaveError::InvalidSimIdAllocator),
            "allocator above cap",
        );

        let mut valid_last_index = empty.clone();
        valid_last_index.entities = vec![blank_entity((MAX_ENTITIES - 1) as u32)];
        assert_validation(
            &valid_last_index,
            Ok(()),
            "last representable entity index is valid",
        );
        valid_last_index.entities[0].index = MAX_ENTITIES as u32;
        assert_validation(
            &valid_last_index,
            Err(SaveError::InvalidEntityOrder),
            "entity index at the cap is invalid",
        );

        let mut duplicate = empty.clone();
        duplicate.entities = vec![blank_entity(7), blank_entity(7)];
        assert_validation(
            &duplicate,
            Err(SaveError::InvalidEntityOrder),
            "duplicate entity index",
        );
        duplicate.entities[1].index = 6;
        assert_validation(
            &duplicate,
            Err(SaveError::InvalidEntityOrder),
            "descending entity index",
        );

        let command = SavedCommand::Select(None);
        let mut commands = empty;
        commands.queued_commands =
            vec![command.clone(); terri_data::pack().tuning.max_queued_commands as usize];
        assert_validation(&commands, Ok(()), "command cap is inclusive");
        commands.queued_commands.push(command);
        assert_validation(
            &commands,
            Err(SaveError::TooManyCommands),
            "command count above cap",
        );
    }

    #[test]
    fn scalar_and_path_boundaries_reject_each_malformed_field() {
        assert_invalid_entity(
            "non-finite x",
            |entity| entity.position.as_mut().expect("position").x = f32::NAN,
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "non-finite y",
            |entity| entity.position.as_mut().expect("position").y = f32::INFINITY,
            SaveError::InvalidValue,
        );

        let mut maximum_name = rich_snapshot();
        rich_agent_mut(&mut maximum_name).sim_name = Some("n".repeat(MAX_TEXT_BYTES));
        assert_validation(&maximum_name, Ok(()), "name cap is inclusive");
        rich_agent_mut(&mut maximum_name).sim_name = Some("n".repeat(MAX_TEXT_BYTES + 1));
        assert_validation(
            &maximum_name,
            Err(SaveError::InvalidValue),
            "name above cap",
        );

        let mut path = rich_snapshot();
        let tile_count = path.blocked_tiles.len();
        rich_agent_mut(&mut path).path = Some(SavedPath {
            steps: vec![(0, 0); tile_count],
            cursor: tile_count as u32,
        });
        assert_validation(&path, Ok(()), "path and cursor caps are inclusive");
        rich_agent_mut(&mut path)
            .path
            .as_mut()
            .expect("path")
            .steps
            .push((0, 0));
        assert_validation(
            &path,
            Err(SaveError::InvalidValue),
            "path above grid tile count",
        );

        let mut cursor = rich_snapshot();
        let path = rich_agent_mut(&mut cursor).path.as_mut().expect("path");
        path.cursor = path.steps.len() as u32 + 1;
        assert_validation(
            &cursor,
            Err(SaveError::InvalidValue),
            "cursor beyond path end",
        );

        let mut need_limits = rich_snapshot();
        rich_agent_mut(&mut need_limits).needs = Some([NEED_MIN; terri_core::NEED_COUNT]);
        assert_validation(&need_limits, Ok(()), "need minimum is inclusive");
        rich_agent_mut(&mut need_limits).needs = Some([NEED_MAX; terri_core::NEED_COUNT]);
        assert_validation(&need_limits, Ok(()), "need maximum is inclusive");
        assert_invalid_entity(
            "need below minimum",
            |entity| entity.needs.as_mut().expect("needs")[0] = NEED_MIN - 0.25,
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "need above maximum",
            |entity| entity.needs.as_mut().expect("needs")[0] = NEED_MAX + 0.25,
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "non-finite need",
            |entity| entity.needs.as_mut().expect("needs")[0] = f32::NAN,
            SaveError::InvalidValue,
        );

        let mut satisfaction_zero = rich_snapshot();
        rich_agent_mut(&mut satisfaction_zero).satisfaction = Some(0.0);
        assert_validation(&satisfaction_zero, Ok(()), "zero satisfaction is valid");
        assert_invalid_entity(
            "negative satisfaction",
            |entity| entity.satisfaction = Some(-f32::EPSILON),
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "non-finite satisfaction",
            |entity| entity.satisfaction = Some(f32::INFINITY),
            SaveError::InvalidValue,
        );

        for (label, value, expected) in [
            ("fumble minimum", 0.0, Ok(())),
            ("fumble maximum", 1.0, Ok(())),
            (
                "fumble below minimum",
                -f32::EPSILON,
                Err(SaveError::InvalidValue),
            ),
            (
                "fumble above maximum",
                1.0 + f32::EPSILON,
                Err(SaveError::InvalidValue),
            ),
            ("non-finite fumble", f32::NAN, Err(SaveError::InvalidValue)),
        ] {
            let mut snapshot = rich_snapshot();
            rich_agent_mut(&mut snapshot).fumbled_delta_scale = Some(value);
            assert_validation(&snapshot, expected, label);
        }

        let mut positive_work = rich_snapshot();
        rich_agent_mut(&mut positive_work).at_work_ticks = Some(1);
        assert_validation(&positive_work, Ok(()), "one remaining work tick is valid");
        assert_invalid_entity(
            "zero remaining work ticks",
            |entity| entity.at_work_ticks = Some(0),
            SaveError::InvalidValue,
        );

        let mut valid_personality_zero = rich_snapshot();
        let personality = rich_agent_mut(&mut valid_personality_zero)
            .personality
            .as_mut()
            .expect("personality");
        personality.drain.fill(0.0);
        personality.satisfaction.fill(0.0);
        assert_validation(
            &valid_personality_zero,
            Ok(()),
            "zero personality weights are valid",
        );
        assert_invalid_entity(
            "negative personality drain",
            |entity| entity.personality.as_mut().expect("personality").drain[0] = -f32::EPSILON,
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "non-finite personality satisfaction",
            |entity| {
                entity
                    .personality
                    .as_mut()
                    .expect("personality")
                    .satisfaction[0] = f32::NAN
            },
            SaveError::InvalidValue,
        );
    }

    #[test]
    fn collection_caps_ranges_and_ordering_are_enforced() {
        let mut intents = rich_snapshot();
        let target = rich_agent_mut(&mut intents).target.expect("target");
        rich_agent_mut(&mut intents).intents = Some(vec![
            SavedIntent {
                object: target.object,
                interaction: target.interaction,
            };
            513
        ]);
        assert_validation(
            &intents,
            Ok(()),
            "unlimited waiting orders survive validation",
        );
        let mut finite = terri_data::pack().clone();
        finite.tuning.max_queued_intents = 513;
        assert_eq!(validate_snapshot(&intents, &finite), Ok(()));
        finite.tuning.max_queued_intents = 512;
        assert_eq!(
            validate_snapshot(&intents, &finite),
            Err(SaveError::InvalidValue)
        );

        let mut relationships = rich_snapshot();
        rich_agent_mut(&mut relationships).relationships =
            Some((0..MAX_LIST_ENTRIES as u32).map(|id| (id, 0.0)).collect());
        assert_validation(&relationships, Ok(()), "relationship cap is inclusive");
        rich_agent_mut(&mut relationships)
            .relationships
            .as_mut()
            .expect("relationships")
            .push((MAX_LIST_ENTRIES as u32, 0.0));
        assert_validation(
            &relationships,
            Err(SaveError::InvalidValue),
            "relationship count above cap",
        );
        assert_invalid_entity(
            "non-finite relationship",
            |entity| entity.relationships = Some(vec![(1, f32::NAN)]),
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "relationship below minimum",
            |entity| entity.relationships = Some(vec![(1, -1.0 - f32::EPSILON)]),
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "relationship above maximum",
            |entity| entity.relationships = Some(vec![(1, 1.0 + f32::EPSILON)]),
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "duplicate relationship id",
            |entity| entity.relationships = Some(vec![(1, 0.0), (1, 0.5)]),
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "descending relationship id",
            |entity| entity.relationships = Some(vec![(2, 0.0), (1, 0.5)]),
            SaveError::InvalidValue,
        );

        let mut hobbies = rich_snapshot();
        rich_agent_mut(&mut hobbies).hobbies = Some(vec![String::new(); MAX_LIST_ENTRIES]);
        assert_validation(&hobbies, Ok(()), "hobby cap is inclusive");
        rich_agent_mut(&mut hobbies)
            .hobbies
            .as_mut()
            .expect("hobbies")
            .push(String::new());
        assert_validation(
            &hobbies,
            Err(SaveError::InvalidValue),
            "hobby count above cap",
        );

        let mut hobby_name = rich_snapshot();
        rich_agent_mut(&mut hobby_name).hobbies = Some(vec!["h".repeat(MAX_TEXT_BYTES)]);
        assert_validation(&hobby_name, Ok(()), "hobby text cap is inclusive");
        rich_agent_mut(&mut hobby_name).hobbies = Some(vec!["h".repeat(MAX_TEXT_BYTES + 1)]);
        assert_validation(
            &hobby_name,
            Err(SaveError::InvalidValue),
            "hobby text above cap",
        );
    }

    #[test]
    fn entity_and_content_references_are_validated_before_reconstruction() {
        let pack = terri_data::pack();
        let baseline = rich_snapshot();
        let exercised = baseline
            .entities
            .iter()
            .find(|entity| entity.target.is_some())
            .expect("exercised agent");
        let target = exercised.target.expect("target");
        let partner = exercised.socialising.expect("socialising").partner;

        assert_invalid_entity(
            "target missing entity",
            |entity| entity.target.as_mut().expect("target").object = u32::MAX - 1,
            SaveError::InvalidEntityReference,
        );
        // **A target on a PERSON is a conversation, not a corruption.**
        // This case asserted rejection until the alpha acceptance pass
        // measured what that cost: a save taken while anybody walked
        // over to talk was unloadable, and the shipped lot's first such
        // walk is at tick 188. What stays invalid is the far end being
        // absent, which the case above this one still pins.
        {
            let mut snapshot = rich_snapshot();
            rich_agent_mut(&mut snapshot)
                .target
                .as_mut()
                .expect("target")
                .object = partner;
            assert_validation(&snapshot, Ok(()), "target points at a housemate to talk to");
        }

        let target_object = baseline
            .entities
            .iter()
            .find(|entity| entity.index == target.object)
            .and_then(|entity| entity.smart_object.as_deref())
            .and_then(|id| pack.find(id))
            .expect("target object definition");
        // A live TARGET on an object names one of its interactions
        // directly, so the first invalid index is the count itself -
        // a chain in progress is `CHAIN_STEP`, not a row.
        let invalid_interaction = pack.object(target_object).interactions.len() as u32;
        assert_invalid_entity(
            "target interaction outside its object",
            |entity| entity.target.as_mut().expect("target").interaction = invalid_interaction,
            SaveError::InvalidContentReference,
        );
        // A queued INTENT names a flyout row, and the rows past the
        // interactions are the object's chains ([K5]), so its boundary
        // sits further out than the target's above.
        let invalid_row = invalid_interaction
            + pack
                .chains
                .iter()
                .filter(|chain| chain.advertised_by == target_object)
                .count() as u32;
        assert_invalid_entity(
            "intent row outside its object's flyout",
            |entity| entity.intents.as_mut().expect("intents")[0].interaction = invalid_row,
            SaveError::InvalidContentReference,
        );
        assert_invalid_entity(
            "eating names an unknown object",
            |entity| entity.eating.as_mut().expect("eating").object = "missing-object".into(),
            SaveError::InvalidContentReference,
        );
        assert_invalid_entity(
            "eating interaction outside its object",
            |entity| entity.eating.as_mut().expect("eating").interaction = invalid_interaction,
            SaveError::InvalidContentReference,
        );
        assert_invalid_entity(
            "smart object id is unknown",
            |entity| entity.smart_object = Some("missing-object".into()),
            SaveError::InvalidContentReference,
        );
        assert_invalid_entity(
            "career id is unknown",
            |entity| entity.career = Some("missing-career".into()),
            SaveError::InvalidContentReference,
        );
        assert_invalid_entity(
            "chain id is unknown",
            |entity| entity.chain.as_mut().expect("chain").chain = "missing-chain".into(),
            SaveError::InvalidContentReference,
        );
        assert_invalid_entity(
            "carried item kind is unknown",
            |entity| entity.carrying = Some("missing-item".into()),
            SaveError::InvalidContentReference,
        );

        for (label, mutate) in [
            ("social owner must be an agent", 0u8),
            ("social owner needs a stable id", 1),
            ("social partner must be an agent", 2),
            ("social partner needs a stable id", 3),
        ] {
            let mut snapshot = rich_snapshot();
            let partner = rich_agent_mut(&mut snapshot)
                .socialising
                .expect("socialising")
                .partner;
            match mutate {
                0 => rich_agent_mut(&mut snapshot).agent = false,
                1 => rich_agent_mut(&mut snapshot).sim_id = None,
                2 => {
                    snapshot
                        .entities
                        .iter_mut()
                        .find(|entity| entity.index == partner)
                        .expect("partner")
                        .agent = false;
                }
                3 => {
                    snapshot
                        .entities
                        .iter_mut()
                        .find(|entity| entity.index == partner)
                        .expect("partner")
                        .sim_id = None;
                }
                _ => unreachable!(),
            }
            assert_validation(&snapshot, Err(SaveError::InvalidEntityReference), label);
        }

        assert_invalid_entity(
            "social interaction outside vocabulary",
            |entity| {
                entity
                    .socialising
                    .as_mut()
                    .expect("socialising")
                    .interaction = pack.social.len() as u32
            },
            SaveError::InvalidContentReference,
        );
    }

    #[test]
    fn queued_commands_validate_every_reference_and_content_index() {
        let pack = terri_data::pack();
        let baseline = rich_snapshot();
        let exercised = baseline
            .entities
            .iter()
            .find(|entity| entity.target.is_some())
            .expect("exercised agent");
        let agent = exercised.index;
        let object = exercised.target.expect("target").object;
        let partner = exercised.socialising.expect("socialising").partner;
        let object_id = baseline
            .entities
            .iter()
            .find(|entity| entity.index == object)
            .and_then(|entity| entity.smart_object.as_deref())
            .and_then(|id| pack.find(id))
            .expect("target object");
        // **Past the CHAINS, not merely past the interactions.** The
        // rows after an object's interactions are the chains it
        // advertises ([K5]), so the first index this fixture may call
        // invalid is the one after those - picking the old boundary
        // now names a legitimate "Cook dinner" row.
        let invalid_object_interaction = (pack.object(object_id).interactions.len()
            + pack
                .chains
                .iter()
                .filter(|chain| chain.advertised_by == object_id)
                .count()) as u32;

        let valid = vec![
            SavedCommand::Select(None),
            SavedCommand::Select(Some(agent)),
            SavedCommand::UseObject {
                agent,
                object,
                interaction: 0,
            },
            SavedCommand::CancelIntents { agent },
            SavedCommand::SetSpeed(u8::MAX),
            SavedCommand::TalkTo {
                agent,
                target: partner,
                interaction: 0,
            },
            SavedCommand::UseObjectFirst {
                agent,
                object,
                interaction: 0,
            },
            SavedCommand::TalkToFirst {
                agent,
                target: partner,
                interaction: 0,
            },
        ];
        for command in valid {
            let mut snapshot = baseline.clone();
            snapshot.queued_commands = vec![command];
            assert_validation(&snapshot, Ok(()), "valid queued command");
        }

        let invalid = vec![
            (
                SavedCommand::Select(Some(object)),
                SaveError::InvalidEntityReference,
                "Select must name an agent",
            ),
            (
                SavedCommand::CancelIntents { agent: object },
                SaveError::InvalidEntityReference,
                "CancelIntents must name an agent",
            ),
            (
                SavedCommand::UseObject {
                    agent: object,
                    object,
                    interaction: 0,
                },
                SaveError::InvalidEntityReference,
                "UseObject agent must be an agent",
            ),
            (
                SavedCommand::UseObject {
                    agent,
                    object: partner,
                    interaction: 0,
                },
                SaveError::InvalidEntityReference,
                "UseObject target must be an object",
            ),
            (
                SavedCommand::UseObject {
                    agent,
                    object,
                    interaction: invalid_object_interaction,
                },
                SaveError::InvalidContentReference,
                "UseObject interaction must belong to its object",
            ),
            (
                SavedCommand::TalkTo {
                    agent: object,
                    target: partner,
                    interaction: 0,
                },
                SaveError::InvalidEntityReference,
                "TalkTo owner must be an agent",
            ),
            (
                SavedCommand::TalkTo {
                    agent,
                    target: object,
                    interaction: 0,
                },
                SaveError::InvalidEntityReference,
                "TalkTo target must be an agent",
            ),
            (
                SavedCommand::TalkTo {
                    agent,
                    target: partner,
                    interaction: pack.social.len() as u32,
                },
                SaveError::InvalidContentReference,
                "TalkTo interaction must belong to social vocabulary",
            ),
            // The front placements share their twins' rules; one refusal
            // each is enough to show the arm is wired rather than a
            // fall-through that accepts anything.
            (
                SavedCommand::UseObjectFirst {
                    agent,
                    object: partner,
                    interaction: 0,
                },
                SaveError::InvalidEntityReference,
                "UseObjectFirst target must be an object",
            ),
            (
                SavedCommand::TalkToFirst {
                    agent,
                    target: object,
                    interaction: 0,
                },
                SaveError::InvalidEntityReference,
                "TalkToFirst target must be an agent",
            ),
        ];
        for (command, expected, label) in invalid {
            let mut snapshot = baseline.clone();
            snapshot.queued_commands = vec![command];
            assert_validation(&snapshot, Err(expected), label);
        }
    }

    /// [OD-model]: a saved habituation value may be anything up to
    /// `habituation_max`. Exactly the maximum loads, a value just above it
    /// refuses the load without touching the live world, and an overdone
    /// value of 2.0 round-trips exactly.
    #[test]
    fn habituation_above_the_tuned_maximum_refuses_the_load() {
        let pack = terri_data::pack();
        let max = pack.tuning.habituation_max;
        let good = Sim::new_from_shipped_lot().save_snapshot_v5();
        let person = good
            .world
            .entities
            .iter()
            .position(|entity| entity.sim_id.is_some())
            .expect("the shipped household");
        let row = pack
            .object(pack.find("fridge").expect("the shipped fridge"))
            .interactions
            .iter()
            .position(|action| action.id == "grab_snack")
            .expect("the fridge offers a snack") as u32;
        let with_value = |value: f32| {
            let mut snapshot = good.clone();
            snapshot.world.entities[person].habituation = Some(vec![SavedHabituation {
                object: "fridge".into(),
                interaction: row,
                value,
            }]);
            snapshot
        };

        let mut live = Sim::new_from_shipped_lot();
        let hash = live.world_hash();
        let saved = live.save_snapshot_v5();
        assert_eq!(
            live.load_snapshot_v5(with_value(max + 0.001)),
            Err(SaveError::InvalidValue)
        );
        assert_eq!(live.world_hash(), hash, "a refused load changes nothing");
        assert_eq!(
            live.save_snapshot_v5(),
            saved,
            "a refused load changes nothing"
        );

        let at_max = with_value(max);
        live.load_snapshot_v5(at_max.clone())
            .expect("exactly the maximum loads");
        assert_eq!(live.save_snapshot_v5(), at_max);

        let overdone = with_value(2.0);
        let mut loaded = Sim::new_from_shipped_lot();
        loaded
            .load_snapshot_v5(overdone.clone())
            .expect("an overdone value loads");
        assert_eq!(
            loaded.save_snapshot_v5(),
            overdone,
            "2.0 round-trips exactly"
        );
        // The same row at 1.0, so the only difference is the value.
        let mut saturated = Sim::new_from_shipped_lot();
        saturated
            .load_snapshot_v5(with_value(1.0))
            .expect("a saturated value loads");
        assert_ne!(
            loaded.world_hash(),
            saturated.world_hash(),
            "the hash follows the value above 1"
        );
    }

    #[test]
    fn habituation_and_disposition_entries_require_valid_unique_content_rows() {
        let pack = terri_data::pack();
        let rows: Vec<SavedHabituation> = pack
            .objects
            .iter()
            .enumerate()
            .flat_map(|(object_index, object)| {
                object
                    .interactions
                    .iter()
                    .enumerate()
                    .map(move |(interaction, _)| SavedHabituation {
                        object: pack.objects[object_index].id.clone(),
                        interaction: interaction as u32,
                        value: 0.5,
                    })
            })
            .take(2)
            .collect();
        assert_eq!(rows.len(), 2, "fixture needs two authored interactions");

        let mut ordered = rich_snapshot();
        rich_agent_mut(&mut ordered).habituation = Some(rows.clone());
        assert_validation(&ordered, Ok(()), "ordered habituation rows");

        let mut duplicate = rich_snapshot();
        rich_agent_mut(&mut duplicate).habituation = Some(vec![rows[0].clone(), rows[0].clone()]);
        assert_validation(
            &duplicate,
            Err(SaveError::InvalidValue),
            "duplicate habituation key",
        );

        let mut descending = rich_snapshot();
        rich_agent_mut(&mut descending).habituation = Some(vec![rows[1].clone(), rows[0].clone()]);
        assert_validation(&descending, Ok(()), "save order is not content order");

        // [OD-model]: overdoing is a valid saved state up to the tuned
        // maximum, and only above it is the save refused.
        let mut overdoing = rich_snapshot();
        rich_agent_mut(&mut overdoing)
            .habituation
            .as_mut()
            .expect("habituation")[0]
            .value = 1.0 + f32::EPSILON;
        assert_validation(&overdoing, Ok(()), "habituation above one");
        for (label, value) in [
            ("negative habituation", -f32::EPSILON),
            (
                "habituation above the tuned maximum",
                pack.tuning.habituation_max + 0.001,
            ),
            ("non-finite habituation", f32::NAN),
        ] {
            assert_invalid_entity(
                label,
                |entity| entity.habituation.as_mut().expect("habituation")[0].value = value,
                SaveError::InvalidValue,
            );
        }
        assert_invalid_entity(
            "habituation object is unknown",
            |entity| {
                entity.habituation.as_mut().expect("habituation")[0].object =
                    "missing-object".into()
            },
            SaveError::InvalidContentReference,
        );

        let too_many = vec![rows[0].clone(); MAX_LIST_ENTRIES + 1];
        assert_invalid_entity(
            "habituation count above cap",
            |entity| entity.habituation = Some(too_many),
            SaveError::InvalidValue,
        );

        let mut disposition_ordered = rich_snapshot();
        rich_agent_mut(&mut disposition_ordered)
            .personality
            .as_mut()
            .expect("personality")
            .dispositions = rows.clone();
        assert_validation(
            &disposition_ordered,
            Ok(()),
            "ordered non-negative dispositions",
        );
        assert_invalid_entity(
            "negative disposition",
            |entity| {
                entity
                    .personality
                    .as_mut()
                    .expect("personality")
                    .dispositions[0]
                    .value = -f32::EPSILON
            },
            SaveError::InvalidValue,
        );
        assert_invalid_entity(
            "non-finite disposition",
            |entity| {
                entity
                    .personality
                    .as_mut()
                    .expect("personality")
                    .dispositions[0]
                    .value = f32::INFINITY
            },
            SaveError::InvalidValue,
        );
        let too_many = vec![rows[0].clone(); MAX_LIST_ENTRIES + 1];
        assert_invalid_entity(
            "disposition count above cap",
            |entity| {
                entity
                    .personality
                    .as_mut()
                    .expect("personality")
                    .dispositions = too_many
            },
            SaveError::InvalidValue,
        );
    }

    #[test]
    fn trait_and_chain_state_enforce_unique_ids_and_numeric_ranges() {
        let pack = terri_data::pack();
        assert!(pack.traits.len() >= 2, "fixture needs two traits");
        let first = SavedTraitState {
            id: pack.traits[0].id.clone(),
            state: 0.0,
        };
        let second = SavedTraitState {
            id: pack.traits[1].id.clone(),
            state: 1.0,
        };

        let mut traits = rich_snapshot();
        rich_agent_mut(&mut traits).traits = Some(vec![first.clone(), second.clone()]);
        assert_validation(
            &traits,
            Ok(()),
            "trait order and range boundaries are valid",
        );
        rich_agent_mut(&mut traits).traits = Some(vec![second.clone(), first.clone()]);
        assert_validation(&traits, Ok(()), "trait save order is not content order");
        rich_agent_mut(&mut traits).traits = Some(vec![first.clone(), first.clone()]);
        assert_validation(
            &traits,
            Err(SaveError::InvalidValue),
            "duplicate trait definition",
        );
        assert_invalid_entity(
            "unknown trait definition",
            |entity| {
                entity.traits = Some(vec![SavedTraitState {
                    id: "missing-trait".into(),
                    state: 0.5,
                }])
            },
            SaveError::InvalidContentReference,
        );
        let too_many = vec![first.clone(); MAX_LIST_ENTRIES + 1];
        assert_invalid_entity(
            "trait count above cap",
            |entity| entity.traits = Some(too_many),
            SaveError::InvalidValue,
        );
        for (label, state) in [
            ("trait below zero", -f32::EPSILON),
            ("trait above one", 1.0 + f32::EPSILON),
            ("non-finite trait", f32::NAN),
        ] {
            assert_invalid_entity(
                label,
                |entity| {
                    entity.traits = Some(vec![SavedTraitState {
                        id: pack.traits[0].id.clone(),
                        state,
                    }])
                },
                SaveError::InvalidValue,
            );
        }

        let chain = pack.chains.first().expect("shipped dinner chain");
        assert!(!chain.steps.is_empty(), "chain has steps");
        let mut chain_boundary = rich_snapshot();
        rich_agent_mut(&mut chain_boundary).chain = Some(SavedChainState {
            chain: chain.id.clone(),
            step: chain.steps.len() as u32 - 1,
            fumble_scale: 0.0,
        });
        assert_validation(
            &chain_boundary,
            Ok(()),
            "last chain step and zero fumble are valid",
        );
        rich_agent_mut(&mut chain_boundary)
            .chain
            .as_mut()
            .expect("chain")
            .step = chain.steps.len() as u32;
        assert_validation(
            &chain_boundary,
            Err(SaveError::InvalidValue),
            "chain step at length is invalid",
        );

        for (label, scale, expected) in [
            ("chain fumble maximum", 1.0, Ok(())),
            (
                "chain fumble below zero",
                -f32::EPSILON,
                Err(SaveError::InvalidValue),
            ),
            (
                "chain fumble above one",
                1.0 + f32::EPSILON,
                Err(SaveError::InvalidValue),
            ),
            (
                "non-finite chain fumble",
                f32::NAN,
                Err(SaveError::InvalidValue),
            ),
        ] {
            let mut snapshot = rich_snapshot();
            rich_agent_mut(&mut snapshot).chain = Some(SavedChainState {
                chain: chain.id.clone(),
                step: 0,
                fumble_scale: scale,
            });
            assert_validation(&snapshot, expected, label);
        }
    }

    #[test]
    fn every_public_full_pack_save_loads_and_migrates_the_old_household_names() {
        let mut legacy = bathtub_tests::old_snapshot();
        for entity in legacy.entities.iter_mut().filter(|entity| entity.agent) {
            let id = entity.sim_id.expect("shipped agents have stable ids") as usize;
            entity.sim_name = Some(
                LEGACY_HOUSEHOLD_NAMES
                    .get(id)
                    .expect("the shipped alpha has three authored sims")
                    .to_string(),
            );
        }

        for fingerprint in [
            0x9d22_8822_6933_d3c7,
            0x263e_ed3b_bdcb_a7d0,
            0x08ec_6011_bc11_7ad8,
            0x2eb2_02fa_e70e_4939,
        ] {
            let mut snapshot = legacy.clone();
            snapshot.content_fingerprint = fingerprint;
            let mut restored = crate::test_content::pre_books_sim();
            assert_eq!(
                restored.load_snapshot(snapshot),
                Ok(()),
                "public Save V1 fingerprint {fingerprint:#018x} must migrate"
            );
            let mut names: Vec<_> = {
                let mut query = restored.world_mut().query::<(&SimId, &SimName)>();
                query
                    .iter(restored.world())
                    .map(|(id, name)| (id.0, name.0.clone()))
                    .collect()
            };
            names.sort_unstable_by_key(|(id, _)| *id);
            assert_eq!(
                names,
                vec![
                    (0, "Tim".to_string()),
                    (1, "Bill".to_string()),
                    (2, "Casey".to_string()),
                ],
                "legacy names must not survive the household rename"
            );
        }
    }

    #[test]
    fn the_prior_structural_save_keeps_names_and_entities_while_rotating_collision() {
        let mut prior = bathtub_tests::old_snapshot();
        prior.content_fingerprint = 0x26d5_982c_9af8_3de8;
        prior
            .entities
            .iter_mut()
            .find(|entity| entity.sim_id == Some(0))
            .expect("the shipped household has SimId 0")
            .sim_name = Some("Terri".to_string());

        for (id, x, y) in [("moving_box", 4.0, 11.0), ("reference_shelf", 6.0, 10.0)] {
            let entity = prior
                .entities
                .iter()
                .find(|entity| entity.smart_object.as_deref() == Some(id))
                .expect("the prior lot carries both persistence-key entities");
            assert_eq!(entity.position, Some(SavedPosition { x, y }));
        }

        let mut expected_blocked = prior.blocked_tiles.clone();
        let width = prior.grid_width as usize;
        expected_blocked[9 * width + 15] = false;
        expected_blocked[10 * width + 14] = true;
        for (x, y) in terri_core::layout::LEGACY_WALL_TILES {
            expected_blocked[y as usize * width + x as usize] = false;
        }
        let expected_entities = prior.entities.clone();
        let mut restored = crate::test_content::pre_books_sim();
        assert_eq!(restored.load_snapshot(prior), Ok(()));

        let current = restored.save_snapshot();
        assert_eq!(
            current.content_fingerprint,
            terri_data::content_fingerprint(terri_data::pre_books_pack())
        );
        // The house then grows into the yard, each tile kept where it was
        // saved ([OS-migrate]).
        let lot = &terri_data::pre_books_pack().lot;
        let grown_width = lot.width as usize;
        let mut grown = vec![false; grown_width * lot.height as usize];
        for (index, &blocked) in expected_blocked.iter().enumerate() {
            grown[(index / width) * grown_width + index % width] = blocked;
        }
        assert_eq!(current.blocked_tiles, grown);
        assert_eq!(current.entities, expected_entities);
        let name = current
            .entities
            .iter()
            .find(|entity| entity.sim_id == Some(0))
            .and_then(|entity| entity.sim_name.as_deref());
        assert_eq!(
            name,
            Some("Terri"),
            "a structural interaction migration is not a legacy household rename"
        );
        assert_eq!(
            restored.save_snapshot(),
            current,
            "a second capture must stay canonical rather than preserving the source digest"
        );
    }

    #[test]
    fn pre_feature_fingerprints_reject_every_impossible_aquarium_and_bike_row_transactionally() {
        let source = bathtub_tests::old_snapshot();
        let agent_index = source
            .entities
            .iter()
            .find(|entity| entity.agent)
            .expect("the shipped lot has an agent")
            .index;

        for fingerprint in [
            0x26d5_982c_9af8_3de8,
            0x9d22_8822_6933_d3c7,
            0x263e_ed3b_bdcb_a7d0,
            0x08ec_6011_bc11_7ad8,
            0x2eb2_02fa_e70e_4939,
        ] {
            for object in AQUARIUM_BIKE_PERSISTENCE_KEYS {
                let target_index = source
                    .entities
                    .iter()
                    .find(|entity| entity.smart_object.as_deref() == Some(object))
                    .expect("the shipped lot retains both persistence-key entities")
                    .index;

                let mut cases: Vec<(&str, SaveSnapshotV1)> = Vec::new();

                let mut target = source.clone();
                target.content_fingerprint = fingerprint;
                target
                    .entities
                    .iter_mut()
                    .find(|entity| entity.index == agent_index)
                    .expect("agent remains in target fixture")
                    .target = Some(SavedTarget {
                    object: target_index,
                    interaction: 0,
                });
                cases.push(("Target", target));

                let mut eating = source.clone();
                eating.content_fingerprint = fingerprint;
                eating
                    .entities
                    .iter_mut()
                    .find(|entity| entity.index == agent_index)
                    .expect("agent remains in eating fixture")
                    .eating = Some(SavedEating {
                    object: object.to_string(),
                    interaction: 0,
                    remaining_ticks: 1,
                });
                cases.push(("Eating", eating));

                let mut intent = source.clone();
                intent.content_fingerprint = fingerprint;
                intent
                    .entities
                    .iter_mut()
                    .find(|entity| entity.index == agent_index)
                    .expect("agent remains in intent fixture")
                    .intents = Some(vec![SavedIntent {
                    object: target_index,
                    interaction: 0,
                }]);
                cases.push(("Intent", intent));

                let mut command = source.clone();
                command.content_fingerprint = fingerprint;
                command.queued_commands = vec![SavedCommand::UseObject {
                    agent: agent_index,
                    object: target_index,
                    interaction: 0,
                }];
                cases.push(("queued UseObject", command));

                let mut habituation = source.clone();
                habituation.content_fingerprint = fingerprint;
                habituation
                    .entities
                    .iter_mut()
                    .find(|entity| entity.index == agent_index)
                    .expect("agent remains in habituation fixture")
                    .habituation = Some(vec![SavedHabituation {
                    object: object.to_string(),
                    interaction: 0,
                    value: 0.25,
                }]);
                cases.push(("Habituation", habituation));

                let mut personality = source.clone();
                personality.content_fingerprint = fingerprint;
                personality
                    .entities
                    .iter_mut()
                    .find(|entity| entity.index == agent_index)
                    .expect("agent remains in personality fixture")
                    .personality
                    .get_or_insert_with(|| SavedPersonality {
                        drain: [1.0; terri_core::NEED_COUNT],
                        satisfaction: [1.0; terri_core::NEED_COUNT],
                        dispositions: Vec::new(),
                    })
                    .dispositions = vec![SavedHabituation {
                    object: object.to_string(),
                    interaction: 0,
                    value: 1.25,
                }];
                cases.push(("Personality disposition", personality));

                for (space, impossible) in cases {
                    let mut live = crate::test_content::pre_books_sim();
                    for _ in 0..31 {
                        live.tick();
                    }
                    let before = live.save_snapshot();
                    assert_eq!(
                        live.load_snapshot(impossible),
                        Err(SaveError::InvalidContentReference),
                        "pre-feature {fingerprint:#018x} {object} {space} must not reinterpret the new row"
                    );
                    assert_eq!(
                        live.save_snapshot(),
                        before,
                        "rejected pre-feature {object} {space} mutated the running simulation"
                    );
                }
            }
        }
    }

    #[test]
    fn current_saves_round_trip_each_new_action_in_progress() {
        for (object, remaining_ticks) in [("moving_box", 47), ("reference_shelf", 31)] {
            let mut snapshot = Sim::new_from_shipped_lot().save_snapshot();
            let target = snapshot
                .entities
                .iter()
                .find(|entity| entity.smart_object.as_deref() == Some(object))
                .expect("the shipped lot places each new action owner")
                .index;
            snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.index == target)
                .expect("the target entity remains in the snapshot")
                .reserved = true;
            let agent = snapshot
                .entities
                .iter_mut()
                .find(|entity| entity.agent)
                .expect("the shipped lot has an agent");
            agent.target = Some(SavedTarget {
                object: target,
                interaction: 0,
            });
            agent.eating = Some(SavedEating {
                object: object.to_string(),
                interaction: 0,
                remaining_ticks,
            });

            let mut restored = Sim::new_from_shipped_lot();
            assert_eq!(
                restored.load_snapshot(snapshot.clone()),
                Ok(()),
                "current {object} action must restore"
            );
            assert_eq!(
                restored.save_snapshot(),
                after_legacy_load_draws(snapshot),
                "current {object} action must retain its row and remaining duration"
            );
        }
    }

    #[test]
    fn the_pre_portal_save_keeps_current_actions_names_and_the_active_lot() {
        let mut source = crate::test_content::pre_books_sim();
        let pack = source.world().resource::<Content>().0;
        let object_def = pack.find("moving_box").expect("shipped exercise bike row");
        let object = {
            let mut query = source.world_mut().query::<(Entity, &SmartObject)>();
            query
                .iter(source.world())
                .find_map(|(entity, object)| (object.0 == object_def).then_some(entity))
                .expect("the shipped lot places the exercise bike")
        };
        let worker = {
            let mut query = source.world_mut().query_filtered::<Entity, With<Agent>>();
            query
                .iter(source.world())
                .next()
                .expect("the shipped household has a Sim")
        };
        source.world_mut().entity_mut(object).insert(Reserved);
        source.world_mut().entity_mut(worker).insert((
            SimName("Terri".to_string()),
            Target {
                object,
                interaction: 0,
            },
            Eating {
                object: object_def,
                interaction: 0,
                remaining_ticks: 47,
            },
        ));

        let mut prior = source.save_snapshot();
        prior.content_fingerprint = 0xbcdd_476e_1e23_8ab0;
        let expected_entities = prior.entities.clone();

        let mut restored = crate::test_content::pre_books_sim();
        assert_eq!(restored.load_snapshot(prior), Ok(()));
        let current = restored.save_snapshot();
        assert_eq!(current.entities, expected_entities);
        assert_eq!(
            current.content_fingerprint,
            terri_data::content_fingerprint(terri_data::pre_books_pack())
        );
        assert!(
            restored.world().contains_resource::<ActivePortals>(),
            "load must retain the active lot independently of Save V1"
        );
        assert_eq!(restored.portal_buffer().states.len(), 1);
        assert_eq!(
            current
                .entities
                .iter()
                .find(|entity| entity.index == worker.index_u32())
                .and_then(|entity| entity.sim_name.as_deref()),
            Some("Terri"),
            "the portal-only migration must not invoke the old household rename"
        );
    }

    #[test]
    fn a_saved_custom_name_is_not_overwritten_by_the_household_migration() {
        let mut snapshot = bathtub_tests::old_snapshot();
        snapshot.content_fingerprint = 0x2eb2_02fa_e70e_4939;
        snapshot
            .entities
            .iter_mut()
            .find(|entity| entity.sim_id == Some(0))
            .expect("the shipped household has SimId 0")
            .sim_name = Some("Player Name".to_string());

        let mut restored = crate::test_content::pre_books_sim();
        assert_eq!(restored.load_snapshot(snapshot), Ok(()));
        let name = {
            let mut query = restored.world_mut().query::<(&SimId, &SimName)>();
            query
                .iter(restored.world())
                .find(|(id, _)| id.0 == 0)
                .map(|(_, name)| name.0.clone())
                .expect("SimId 0 was restored")
        };
        assert_eq!(name, "Player Name");
    }

    #[test]
    fn the_current_fingerprint_never_rewrites_a_deliberately_reused_legacy_name() {
        let mut snapshot = Sim::new_from_shipped_lot().save_snapshot();
        snapshot
            .entities
            .iter_mut()
            .find(|entity| entity.sim_id == Some(0))
            .expect("the shipped household has SimId 0")
            .sim_name = Some("Terri".to_string());

        let mut restored = Sim::new_from_shipped_lot();
        assert_eq!(restored.load_snapshot(snapshot), Ok(()));
        let name = {
            let mut query = restored.world_mut().query::<(&SimId, &SimName)>();
            query
                .iter(restored.world())
                .find(|(id, _)| id.0 == 0)
                .map(|(_, name)| name.0.clone())
                .expect("SimId 0 was restored")
        };
        assert_eq!(name, "Terri");
    }

    /// A save takes a snapshot against one pack and loads it against a
    /// second that differs in the ways an ordinary patch actually differs.
    /// Every numeric row the snapshot holds still means what it meant.
    #[test]
    fn a_save_loads_into_content_that_was_only_retuned_or_redrawn() {
        let objects = || {
            vec![
                crate::test_content::object("fridge", &[(terri_core::NeedId::Hunger, 40.0)], 15),
                crate::test_content::object("bed", &[(terri_core::NeedId::Energy, 60.0)], 30),
            ]
        };
        let before = crate::test_content::pack(objects());

        let mut sim = crate::test_content::sim_with(8, 8, before);
        sim.world_mut()
            .spawn((Agent, Position { x: 2.0, y: 2.0 }, Needs::all_at(50.0)));
        for _ in 0..30 {
            sim.tick();
        }
        let snapshot = sim.save_snapshot();
        assert!(
            snapshot.entities.iter().any(|e| e.agent),
            "the snapshot has to carry the agent it is about"
        );

        // A balance pass and a new sprite cannot move an index the snapshot
        // holds, so neither may cost a player the save.
        let patched = Box::leak(Box::new(terri_data::ContentPack {
            tuning: terri_data::Tuning {
                action_threshold: before.tuning.action_threshold + 0.02,
                asleep_decay_scale: 1.0,
                ..before.tuning
            },
            sim_sprite: before.sim_sprite + 1,
            ..before.clone()
        }));
        assert_ne!(
            patched.tuning.action_threshold, before.tuning.action_threshold,
            "the fixture must actually differ, or this asserts nothing"
        );

        let mut fresh = crate::test_content::sim_with(8, 8, patched);
        assert_eq!(
            fresh.load_snapshot(snapshot),
            Ok(()),
            "a save must survive a patch that moves no index it points at"
        );
    }

    /// And the other half: content that DOES move an index is still
    /// refused. A save naming interaction 0 of an object that no longer
    /// offers one is nonsense, and loading it would be worse than
    /// starting over.
    #[test]
    fn a_save_is_still_refused_when_the_vocabulary_it_names_has_moved() {
        let before = crate::test_content::pack(vec![crate::test_content::object(
            "fridge",
            &[(terri_core::NeedId::Hunger, 40.0)],
            15,
        )]);
        let mut sim = crate::test_content::sim_with(8, 8, before);
        sim.world_mut()
            .spawn((Agent, Position { x: 2.0, y: 2.0 }, Needs::all_at(50.0)));
        sim.tick();
        let snapshot = sim.save_snapshot();

        let renamed = Box::leak(Box::new(terri_data::ContentPack {
            objects: vec![crate::test_content::object(
                "fridge",
                &[(terri_core::NeedId::Hunger, 40.0)],
                15,
            )]
            .into_iter()
            .map(|mut object| {
                object.interactions[0].id = "moved".to_string();
                object
            })
            .collect(),
            ..before.clone()
        }));
        let mut fresh = crate::test_content::sim_with(8, 8, renamed);
        assert_eq!(
            fresh.load_snapshot(snapshot),
            Err(SaveError::IncompatibleContent),
            "an interaction id is what pins an index to a meaning"
        );
    }

    #[test]
    fn invalid_snapshots_are_rejected_without_touching_the_running_sim() {
        let mut cases: Vec<(SaveSnapshotV1, SaveError)> = Vec::new();
        let baseline = rich_snapshot();

        let mut wrong_content = baseline.clone();
        wrong_content.content_fingerprint ^= 1;
        cases.push((wrong_content, SaveError::IncompatibleContent));

        let mut bad_grid = baseline.clone();
        bad_grid.blocked_tiles.pop();
        cases.push((bad_grid, SaveError::InvalidGrid));

        let mut duplicate_selection = baseline.clone();
        duplicate_selection
            .entities
            .iter_mut()
            .find(|entity| entity.agent && !entity.selected)
            .expect("another agent exists")
            .selected = true;
        cases.push((duplicate_selection, SaveError::DuplicateSelection));

        let mut bad_allocator = baseline.clone();
        bad_allocator.issued_sim_ids = baseline
            .entities
            .iter()
            .filter_map(|entity| entity.sim_id)
            .max()
            .expect("household has ids");
        cases.push((bad_allocator, SaveError::InvalidSimIdAllocator));

        let mut absurd_allocator = baseline.clone();
        absurd_allocator.issued_sim_ids = u32::MAX;
        cases.push((absurd_allocator, SaveError::InvalidSimIdAllocator));

        let mut bad_reference = baseline.clone();
        bad_reference
            .entities
            .iter_mut()
            .find(|entity| entity.target.is_some())
            .expect("rich fixture has a target")
            .target
            .as_mut()
            .expect("target remains present")
            .object = u32::MAX - 1;
        cases.push((bad_reference, SaveError::InvalidEntityReference));

        for (invalid, expected) in cases {
            let mut live = Sim::new_from_shipped_lot();
            for _ in 0..31 {
                live.tick();
            }
            let before = live.save_snapshot();
            assert_eq!(live.load_snapshot(invalid), Err(expected));
            assert_eq!(
                live.save_snapshot(),
                before,
                "failed load mutated the running simulation"
            );
        }
    }

    /// [ES-atomic]: a staged edit saves its personality and traits by
    /// authored ID and restores to the same queued command. Pack trait
    /// index 3 is "bookworm" and personality index 1 is "the_settled".
    #[test]
    fn a_queued_edit_survives_save_and_load_by_authored_ids() {
        use terri_core::layout::Relation;
        let mut sim = crate::test_content::without_owned_books(Sim::new_from_shipped_lot());
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::EditHousemate {
                sim: 0,
                name: " Timothy ".to_string(),
                personality: Some(1),
                traits: vec![3],
                ties: vec![(1, Some(Relation::Sibling))],
            });
        let snapshot = sim.save_snapshot_v5();
        let saved = snapshot.world.queued_commands.last().unwrap().clone();
        assert_eq!(
            saved,
            SavedCommand::EditHousemate {
                sim: 0,
                name: " Timothy ".to_string(),
                personality: Some(Some("the_settled".to_string())),
                traits: vec![Some("bookworm".to_string())],
                ties: vec![(1, Some(Relation::Sibling))],
            }
        );
        let mut loaded = crate::test_content::without_owned_books(Sim::new_from_shipped_lot());
        loaded.load_snapshot_v5(snapshot).unwrap();
        assert_eq!(loaded.world().resource::<CommandQueue>().len(), 1);
        assert_eq!(loaded.world_hash(), sim.world_hash());
    }

    /// [ES-atomic]: an ID this pack lacks, or a personality unknown at
    /// capture, restores as `u32::MAX`, past every table, so the drain
    /// refuses the edit rather than adopting some other row.
    #[test]
    fn an_edit_naming_unknown_content_restores_past_every_table() {
        use terri_core::layout::Relation;
        let restored = restore_command(
            SavedCommand::EditHousemate {
                sim: 4,
                name: "Ann".to_string(),
                personality: Some(None),
                traits: vec![
                    Some("bookworm".to_string()),
                    Some("not_a_trait".to_string()),
                ],
                ties: vec![(2, Some(Relation::Child)), (5, None)],
            },
            terri_data::pack(),
        );
        assert_eq!(
            restored,
            SimCommand::EditHousemate {
                sim: 4,
                name: "Ann".to_string(),
                personality: Some(u32::MAX),
                traits: vec![3, u32::MAX],
                ties: vec![(2, Some(Relation::Child)), (5, None)],
            }
        );
        let unknown_id = restore_command(
            SavedCommand::EditHousemate {
                sim: 4,
                name: String::new(),
                personality: Some(Some("not_a_personality".to_string())),
                traits: Vec::new(),
                ties: Vec::new(),
            },
            terri_data::pack(),
        );
        assert!(matches!(
            unknown_id,
            SimCommand::EditHousemate {
                personality: Some(u32::MAX),
                ..
            }
        ));
        let kept = restore_command(
            SavedCommand::EditHousemate {
                sim: 4,
                name: String::new(),
                personality: None,
                traits: Vec::new(),
                ties: Vec::new(),
            },
            terri_data::pack(),
        );
        assert!(matches!(
            kept,
            SimCommand::EditHousemate {
                personality: None,
                ..
            }
        ));
    }

    /// [ES-atomic]: a saved edit is held to the name and list limits every
    /// saved name and list is held to, each limit inclusive.
    #[test]
    fn a_saved_edit_is_held_to_the_name_and_list_limits() {
        let edit = |name: String, traits: usize, ties: usize| SavedCommand::EditHousemate {
            sim: 0,
            name,
            personality: None,
            traits: vec![None; traits],
            ties: vec![(0, None); ties],
        };
        let validate =
            |command: SavedCommand| validate_command(&command, &[], terri_data::pack(), false);
        assert_eq!(
            validate(edit(
                "n".repeat(MAX_TEXT_BYTES),
                MAX_LIST_ENTRIES,
                MAX_LIST_ENTRIES
            )),
            Ok(()),
            "every limit is inclusive"
        );
        for (label, command) in [
            ("name", edit("n".repeat(MAX_TEXT_BYTES + 1), 0, 0)),
            ("traits", edit(String::new(), MAX_LIST_ENTRIES + 1, 0)),
            ("ties", edit(String::new(), 0, MAX_LIST_ENTRIES + 1)),
        ] {
            assert_eq!(validate(command), Err(SaveError::InvalidValue), "{label}");
        }
    }
}

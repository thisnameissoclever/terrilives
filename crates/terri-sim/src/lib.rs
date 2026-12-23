//! Simulation systems and scheduling. No web dependencies, ever.

mod action_queue;
pub mod action_rows;
pub mod activity_log;
#[cfg(test)]
mod activity_log_tests;
pub mod activity_status;
#[cfg(test)]
mod activity_tests;
pub mod admin;
#[cfg(test)]
mod admin_career_tests;
#[cfg(test)]
mod admin_household_tests;
#[cfg(test)]
mod admin_housemate_tests;
#[cfg(test)]
mod admin_illness_tests;
#[cfg(test)]
mod admin_need_mood_tests;
#[cfg(test)]
mod admin_relationship_tests;
#[cfg(test)]
mod admin_test_support;
#[cfg(test)]
mod admin_tests;
#[cfg(test)]
mod admin_wire_tests;
pub mod affinity;
mod bath;
pub mod beds;
pub mod bills;
pub mod books;
pub mod build_transaction;
pub mod burnt_meals;
mod pool;
#[cfg(test)]
mod pool_tests;
pub use burnt_meals::BurntMeals;
pub mod attendance;
pub mod card_games;
pub mod career_minigames;
pub mod careers;
pub mod lateness;
pub mod player_actions;
pub mod shifts;
pub use careers::Careers;
pub(crate) mod chore_repair;
pub mod fights;
pub use terri_data::FightRules;
/// The held or offered shift a boundary reads (issue 296).
pub use terri_data::ShiftView;
pub(crate) mod social_conflicts;
pub use fights::Fights;
pub mod land;
pub mod lot_frame;
pub mod world_geometry;
pub use lot_frame::LotFrame;
pub mod character_draft;
pub mod chores;
mod creation_instinct;
pub mod moodlet_timers;
mod reading;
mod recipe_actions;
pub use recipe_actions::{
    recipe_buying_requirements, usable_buying_role, usable_catalogue_needs, usable_recipe_role,
};
pub use save::books_migration::{LegacySnapshot, PreBookSource};
mod company_mood;
mod compatibility;
#[cfg(test)]
mod completion_sound_tests;
pub mod completion_sounds;
pub mod details;
mod dining;
pub mod domestic;
#[cfg(test)]
mod ecs_lifecycle_tests;
pub mod edit;
#[cfg(test)]
mod facing_tests;
pub mod family;
pub mod gatherings;
mod hobby_mood;
mod honesty;
pub mod household;
pub mod illness;
mod media;
mod mood;
pub mod mortality;
mod need_interactions;
pub mod need_mood;
pub(crate) mod neglect;
pub mod neighborhood;
pub mod placement;
pub mod portals;
pub mod presence_fade;
mod privacy;
mod relationship_dynamics;
pub mod relationship_effects;
pub mod render_buffer;
mod reservations;
#[cfg(test)]
mod reservations_tests;
mod room_regions;
pub mod rooms;
mod save;
mod seating;
mod shyness;
pub mod skills;
mod social_company;
pub mod social_episode;
mod subjects;
pub mod systems;
mod targeted_cleanup;
#[cfg(test)]
pub mod test_content;
pub mod topic_memory;
mod waiting;
mod walk_steps;

use bevy_ecs::prelude::*;
use bevy_ecs::schedule::ExecutorKind;
use terri_core::SimClock;

pub use mood::{MoodSnapshot, MoodSource, Moodlet};
pub use save::{SaveError, MAX_TEXT_BYTES};

/// The content pack, as a resource so systems can resolve object ids and
/// decay rates. Holds a `&'static` because the pack is embedded at build
/// time and deserialised once.
///
/// Systems read this rather than calling `terri_data::pack()` directly,
/// which is what lets a test point a world at a pack of its own.
#[derive(Resource, Debug, Clone, Copy)]
pub struct Content(pub &'static terri_data::ContentPack);

impl Content {
    /// Frozen source catalogue for the published V1-V5 positional formats.
    pub fn pre_books() -> Self {
        Self(terri_data::pre_books_pack())
    }
    /// Published positional source after skills, before owned books.
    pub fn published_pre_books() -> Self {
        Self(terri_data::published_pre_books_pack())
    }
    /// Published affinity, calendar and chore source before owned books.
    pub fn latest_pre_books() -> Self {
        Self(terri_data::latest_pre_books_pack())
    }
}

/// Rectangle occupied at the live direction, or the definition's authored base.
pub fn placed_footprint(
    content: &terri_data::ContentPack,
    id: terri_core::ObjectDefId,
    facing: Option<&terri_core::ObjectFacing>,
) -> terri_core::Footprint {
    let definition = content.object(id);
    definition.footprint_at(facing.map_or(definition.base_facing, |f| f.0))
}

/// Applies a previously validated placement and all derived presentation together.
pub fn apply_object_placement(
    world: &mut World,
    entity: Entity,
    definition: &terri_data::CompiledObject,
    origin: terri_core::Position,
    facing: terri_core::Facing,
) {
    assert!(
        definition.supports(facing),
        "object direction requires matching art"
    );
    let sprite = definition
        .facing_sprites
        .get(facing)
        .expect("validated direction");
    let sockets = definition.sockets_at(origin.x, origin.y, facing);
    let mut target = world.entity_mut(entity);
    target.insert((origin, terri_core::ObjectFacing(facing)));
    if sprite == definition.sprite {
        target.remove::<terri_core::SpriteVariant>();
    } else {
        target.insert(terri_core::SpriteVariant(sprite));
    }
    match definition.facing_foreground_sprites.get(facing) {
        Some(sprite) => {
            target.insert(ForegroundSprite(sprite));
        }
        None => {
            target.remove::<ForegroundSprite>();
        }
    }
    if sockets.is_empty() {
        target.remove::<ResolvedActionSockets>();
    } else {
        target.insert(ResolvedActionSockets(sockets));
    }
}

/// Presentation-only action positions resolved from compiled object content.
///
/// This component deliberately stays out of `terri-core`: gameplay systems,
/// Save V1, and the world hash have no reason to know that a body may be drawn
/// somewhere other than its pathing tile. Placement, dynamic spawn and restore
/// resolve sockets through [`apply_object_placement`].
#[derive(Component, Debug, Clone, PartialEq)]
struct ResolvedActionSockets(Vec<terri_data::CompiledPlacementSocket>);

/// Facing-resolved atlas layer drawn after bodies occupying this object.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct ForegroundSprite(u32);

/// Owns the ECS world and the tick schedule.
pub struct Sim {
    world: World,
    schedule: Schedule,
    command_schedule: Schedule,
    render: render_buffer::RenderBuffer,
    portals: portals::PortalBuffer,
    /// Full ECS identities that used a socket in the last render sample.
    ///
    /// Keeping `Entity` rather than its raw index means a despawn and index
    /// reuse cannot masquerade as an unchanged projection. This is render
    /// interpolation history only; it is intentionally absent from Save V1
    /// and the deterministic world digest.
    socket_projected_entities: std::collections::HashSet<Entity>,
    /// The entity in each render row at the last sync, in row order -
    /// [SL-render] in `docs/specs/2026-09-22-selling-furniture.md`. A sale and
    /// a purchase in one drain keep the row count while shifting rows, so the
    /// interpolation history is reseeded whenever this list changes, not only
    /// when its length does. Render history only, like the set above.
    render_rows: Vec<Entity>,
}

#[derive(Debug)]
struct RenderRow {
    entity: Entity,
    index: u32,
    x: f32,
    y: f32,
    kind: u32,
    sim_id: u32,
    footprint_width: u32,
    footprint_depth: u32,
    sprite: u32,
    foreground_sprite: u32,
    colourway: u32,
    activity: u32,
    visual_action: u32,
    chore_progress: u32,
    interaction_target: u32,
    meal_table: u32,
    sleeping_bed: u32,
    sleeping_place: u32,
    facing: u32,
    sound_action: u32,
    sound_source: u32,
    socket_projected: bool,
    carrying: u32,
    voice_first: u32,
    voice_second: u32,
    conversation_owner: u32,
    conversation_end_low: u32,
    conversation_end_high: u32,
}

#[derive(Debug, Clone, Copy)]
struct ConversationAudioProjection {
    first: u32,
    second: u32,
    owner: u32,
    end_low: u32,
    end_high: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SocketActionProjection {
    x: f32,
    y: f32,
    facing: u32,
    visual_action: u32,
    activity: u32,
    target_entity: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ObjectFacingProjection {
    facing: u32,
    visual_action: u32,
    activity: u32,
}

/// Chooses the dominant lot axis from `source` toward `anchor`.
///
/// A diagonal tie chooses x. Coincident participants cannot supply a
/// direction geometrically, so entity order supplies a stable one: the lower
/// index faces positive x and the higher index faces negative x. This keeps
/// the pair opposite without consulting row order or wall time.
fn facing_toward(
    source_entity: Entity,
    source: &terri_core::Position,
    anchor_entity: Entity,
    anchor: &terri_core::Position,
) -> u32 {
    use render_buffer::facing;

    let dx = anchor.x - source.x;
    let dy = anchor.y - source.y;
    if dx == 0.0 && dy == 0.0 {
        return if source_entity
            .index_u32()
            .cmp(&anchor_entity.index_u32())
            .is_lt()
        {
            facing::POSITIVE_X
        } else {
            facing::NEGATIVE_X
        };
    }
    if dx.abs() >= dy.abs() {
        if dx.is_sign_positive() {
            facing::POSITIVE_X
        } else {
            facing::NEGATIVE_X
        }
    } else if dy.is_sign_positive() {
        facing::POSITIVE_Y
    } else {
        facing::NEGATIVE_Y
    }
}

fn opposite_facing(value: u32) -> u32 {
    use render_buffer::facing;

    match value {
        facing::POSITIVE_X => facing::NEGATIVE_X,
        facing::NEGATIVE_X => facing::POSITIVE_X,
        facing::POSITIVE_Y => facing::NEGATIVE_Y,
        facing::NEGATIVE_Y => facing::POSITIVE_Y,
        _ => facing::NONE,
    }
}

/// Chooses the dominant lot axis from the current position toward a path step.
///
/// Paths are four-neighbour routes in ordinary play, but the dominant-axis
/// rule keeps this presentation projection deterministic for a malformed
/// diagonal step too. A coincident step has no direction and therefore cannot
/// select walking body art.
fn facing_toward_path_step(source: &terri_core::Position, path: &terri_core::Path) -> Option<u32> {
    let (target_x, target_y) = path.next_step()?;
    facing_between(source.x, source.y, target_x as f32, target_y as f32)
}

pub(crate) fn facing_between(
    source_x: f32,
    source_y: f32,
    target_x: f32,
    target_y: f32,
) -> Option<u32> {
    use render_buffer::facing;
    let dx = target_x - source_x;
    let dy = target_y - source_y;
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    Some(if dx.abs() >= dy.abs() {
        if dx.is_sign_positive() {
            facing::POSITIVE_X
        } else {
            facing::NEGATIVE_X
        }
    } else if dy.is_sign_positive() {
        facing::POSITIVE_Y
    } else {
        facing::NEGATIVE_Y
    })
}

fn is_authored_talk_visual(interaction: &terri_data::CompiledInteraction) -> bool {
    let Some(visual) = interaction.visual.as_ref() else {
        return false;
    };
    matches!(
        (&visual.action, &visual.anchor, &visual.facing,),
        (
            terri_data::CompiledVisualAction::Talk,
            terri_data::CompiledVisualAnchor::Partner,
            terri_data::CompiledVisualFacing::TowardAnchor,
        )
    )
}

fn is_authored_object_eat_visual(interaction: &terri_data::CompiledInteraction) -> bool {
    let Some(visual) = interaction.visual.as_ref() else {
        return false;
    };
    matches!(
        (&visual.action, &visual.anchor, &visual.facing,),
        (
            terri_data::CompiledVisualAction::Eat,
            terri_data::CompiledVisualAnchor::Object,
            terri_data::CompiledVisualFacing::TowardAnchor,
        )
    )
}

fn authored_object_facing_codes(
    interaction: &terri_data::CompiledInteraction,
) -> Option<(u32, u32)> {
    use render_buffer::{activity, visual_action};

    let visual = interaction.visual.as_ref()?;
    match (
        &visual.action,
        &visual.anchor,
        &visual.facing,
        visual.socket,
    ) {
        (
            terri_data::CompiledVisualAction::Read,
            terri_data::CompiledVisualAnchor::Object,
            terri_data::CompiledVisualFacing::TowardAnchor,
            None,
        ) => Some((visual_action::STANDING_READ, activity::READING)),
        (
            terri_data::CompiledVisualAction::Watch,
            terri_data::CompiledVisualAnchor::Object,
            terri_data::CompiledVisualFacing::TowardAnchor,
            None,
        ) => Some((visual_action::WATCH, activity::WATCHING_FISH)),
        (
            terri_data::CompiledVisualAction::Sleep,
            terri_data::CompiledVisualAnchor::Object,
            terri_data::CompiledVisualFacing::TowardAnchor,
            None,
        ) => Some((visual_action::SLEEP, activity::SLEEPING)),
        (
            terri_data::CompiledVisualAction::Wash,
            terri_data::CompiledVisualAnchor::Object,
            terri_data::CompiledVisualFacing::TowardAnchor,
            None,
        ) => Some((visual_action::WASH_HANDS, activity::WASHING_HANDS)),
        _ => None,
    }
}

fn is_authored_station_visual(step: &terri_data::CompiledChainStep) -> bool {
    let Some(visual) = step.visual.as_ref() else {
        return false;
    };
    matches!(
        (&visual.action, &visual.anchor, &visual.facing,),
        (
            terri_data::CompiledVisualAction::Eat
                | terri_data::CompiledVisualAction::Prepare
                | terri_data::CompiledVisualAction::Cook
                | terri_data::CompiledVisualAction::Wash,
            terri_data::CompiledVisualAnchor::Station,
            terri_data::CompiledVisualFacing::TowardAnchor,
        )
    )
}

fn socket_facing_code(facing: terri_data::CompiledSocketFacing) -> u32 {
    match facing {
        terri_data::CompiledSocketFacing::PositiveX => render_buffer::facing::POSITIVE_X,
        terri_data::CompiledSocketFacing::NegativeX => render_buffer::facing::NEGATIVE_X,
        terri_data::CompiledSocketFacing::PositiveY => render_buffer::facing::POSITIVE_Y,
        terri_data::CompiledSocketFacing::NegativeY => render_buffer::facing::NEGATIVE_Y,
    }
}

/// Expected sockets for tests of the default spawn boundary.
#[cfg(test)]
fn default_action_sockets(
    object: &terri_data::CompiledObject,
    position: terri_core::Position,
) -> Vec<terri_data::CompiledPlacementSocket> {
    object.sockets_at(position.x, position.y, object.base_facing)
}

fn authored_socket_action_visual(
    content: &terri_data::ContentPack,
    world: &World,
    eating: Option<&terri_core::Eating>,
    step_work: Option<&terri_core::StepWork>,
    target: Option<&terri_core::Target>,
) -> Option<SocketActionProjection> {
    use render_buffer::{activity, visual_action};

    // ChainState is resumable background progress and deliberately survives a
    // player's ordinary interaction. StepWork alone means a chain action is
    // actively running and therefore conflicts with this authored pose.
    if step_work.is_some() {
        return None;
    }

    let eating = eating?;
    let target = target?;
    if target.interaction == systems::chain::CHAIN_STEP || target.interaction != eating.interaction
    {
        return None;
    }

    let target_object = world.get::<terri_core::SmartObject>(target.object)?;
    // Position is a required part of the exact target contract even though
    // the compiled placement socket already carries its absolute coordinates.
    world.get::<terri_core::Position>(target.object)?;
    let sockets = world.get::<ResolvedActionSockets>(target.object)?;
    if target_object.0 != eating.object {
        return None;
    }

    let definition = content.objects.get(target_object.0 .0 as usize)?;
    let interaction = definition.interactions.get(target.interaction as usize)?;
    let visual = interaction.visual.as_ref()?;
    let (visual_action, activity) = match (&visual.action, &visual.anchor, &visual.facing) {
        (
            terri_data::CompiledVisualAction::Read,
            terri_data::CompiledVisualAnchor::ObjectSocket,
            terri_data::CompiledVisualFacing::Socket,
        ) => (visual_action::READ, activity::READING),
        (
            terri_data::CompiledVisualAction::Exercise,
            terri_data::CompiledVisualAnchor::ObjectSocket,
            terri_data::CompiledVisualFacing::Socket,
        ) => (visual_action::EXERCISE, activity::EXERCISING),
        (
            terri_data::CompiledVisualAction::Sit,
            terri_data::CompiledVisualAnchor::ObjectSocket,
            terri_data::CompiledVisualFacing::Socket,
        ) => (visual_action::SIT, activity::SITTING),
        (
            terri_data::CompiledVisualAction::Sleep,
            terri_data::CompiledVisualAnchor::ObjectSocket,
            terri_data::CompiledVisualFacing::Socket,
        ) => (visual_action::SLEEP, activity::SLEEPING),
        (
            terri_data::CompiledVisualAction::UseToilet,
            terri_data::CompiledVisualAnchor::ObjectSocket,
            terri_data::CompiledVisualFacing::Socket,
        ) => (visual_action::USE_TOILET, activity::USING_TOILET),
        (
            terri_data::CompiledVisualAction::Bathe,
            terri_data::CompiledVisualAnchor::ObjectSocket,
            terri_data::CompiledVisualFacing::Socket,
        ) => (visual_action::BATHE, activity::BATHING),
        _ => return None,
    };
    let socket = sockets.0.get(visual.socket? as usize)?;
    Some(SocketActionProjection {
        x: socket.x,
        y: socket.y,
        facing: socket_facing_code(socket.facing),
        visual_action,
        activity,
        target_entity: target.object.index_u32(),
    })
}

#[allow(clippy::too_many_arguments)]
fn authored_object_facing_visual(
    content: &terri_data::ContentPack,
    world: &World,
    entity: Entity,
    position: &terri_core::Position,
    eating: Option<&terri_core::Eating>,
    step_work: Option<&terri_core::StepWork>,
    target: Option<&terri_core::Target>,
) -> Option<ObjectFacingProjection> {
    // ChainState may coexist with an ordinary player interruption. StepWork
    // marks active chain work and remains the conflicting state. Social
    // ownership is resolved for both conversation sides in the row loop.
    if step_work.is_some() {
        return None;
    }

    let eating = eating?;
    let target = target?;
    if target.interaction == systems::chain::CHAIN_STEP || target.interaction != eating.interaction
    {
        return None;
    }

    let target_object = world.get::<terri_core::SmartObject>(target.object)?;
    let target_position = world.get::<terri_core::Position>(target.object)?;
    if target_object.0 != eating.object {
        return None;
    }

    let definition = content.objects.get(target_object.0 .0 as usize)?;
    let interaction = definition.interactions.get(target.interaction as usize)?;
    let (visual_action, activity) = authored_object_facing_codes(interaction)?;
    let anchor = object_footprint_centre(
        content,
        target_object,
        target_position,
        world.get::<terri_core::ObjectFacing>(target.object),
    )?;
    Some(ObjectFacingProjection {
        facing: facing_toward(entity, position, target.object, &anchor),
        visual_action,
        activity,
    })
}

fn eating_interaction_exists(
    content: &terri_data::ContentPack,
    eating: &terri_core::Eating,
) -> bool {
    content
        .objects
        .get(eating.object.0 as usize)
        .and_then(|object| object.interactions.get(eating.interaction as usize))
        .is_some()
}

fn activity_code(activity: terri_data::CompiledActivity) -> u32 {
    use render_buffer::activity as code;
    use terri_data::CompiledActivity as Activity;
    match activity {
        Activity::Eating => code::EATING,
        Activity::Sleeping => code::SLEEPING,
        Activity::Reading => code::READING,
        Activity::Exercising => code::EXERCISING,
        Activity::WatchingFish => code::WATCHING_FISH,
        Activity::Sitting => code::SITTING,
        Activity::Showering => code::SHOWERING,
        Activity::UsingToilet => code::USING_TOILET,
        Activity::WatchingTv => code::WATCHING_TV,
        Activity::Lounging => code::LOUNGING,
        Activity::WashingHands => code::WASHING_HANDS,
        Activity::WashingDishes => code::WASHING_DISHES,
        Activity::ListeningRadio => code::LISTENING_RADIO,
        Activity::Correspondence => code::CORRESPONDENCE,
        Activity::Bathing => code::BATHING,
        Activity::GettingIngredients => code::GETTING_INGREDIENTS,
        Activity::PreparingFood => code::PREPARING_FOOD,
        Activity::Cooking => code::COOKING,
    }
}

/// Resolves bubble identity from the exact active interaction or station step.
/// Authored indicators do not select body art and never infer identity from
/// menu labels, gameplay tags, or the sprite drawn for an object.
fn authored_activity(
    content: &terri_data::ContentPack,
    world: &World,
    person: Entity,
    eating: Option<&terri_core::Eating>,
    chain_state: Option<&terri_core::ChainState>,
    step_work: Option<&terri_core::StepWork>,
    target: Option<&terri_core::Target>,
) -> Option<u32> {
    if eating.is_some() && step_work.is_some() {
        return None;
    }
    let target = target?;
    let object = world.get::<terri_core::SmartObject>(target.object)?;
    world.get::<terri_core::Position>(target.object)?;
    let definition = content.objects.get(object.0 .0 as usize)?;
    if let Some(eating) = eating {
        if target.interaction == systems::chain::CHAIN_STEP
            || target.interaction != eating.interaction
            || object.0 != eating.object
        {
            return None;
        }
        let interaction = definition.interactions.get(target.interaction as usize)?;
        return interaction.activity.map(activity_code);
    }
    step_work?;
    let chain_state = chain_state?;
    if target.interaction != systems::chain::CHAIN_STEP {
        return None;
    }
    let chain = content.chains.get(chain_state.chain as usize)?;
    let step = chain.steps.get(chain_state.step as usize)?;
    if !chain_station_matches(
        world,
        person,
        chain,
        chain_state.step,
        definition,
        target.object,
    ) {
        return None;
    }
    step.activity.map(activity_code)
}

fn chain_station_matches(
    world: &World,
    person: Entity,
    chain: &terri_data::CompiledChain,
    step: u32,
    definition: &terri_data::CompiledObject,
    station: Entity,
) -> bool {
    if definition.roles.contains(&chain.steps[step as usize].role) {
        return true;
    }
    if domestic::communal(&chain.id, step, chain.steps.len())
        && dining::claim(world, person.index_u32())
            .is_some_and(|d| d.station == station.index_u32())
    {
        return true;
    }
    chain.id == domestic::CLEANUP
        && step == 0
        && world
            .get_resource::<terri_core::save::SavedDomestic>()
            .is_some_and(|state| {
                domestic::step_station(
                    state,
                    person.index_u32(),
                    world.get::<terri_core::SimId>(person).copied(),
                    &chain.id,
                    step,
                ) == Some(station.index_u32())
            })
}

fn object_footprint_centre(
    content: &terri_data::ContentPack,
    object: &terri_core::SmartObject,
    origin: &terri_core::Position,
    facing: Option<&terri_core::ObjectFacing>,
) -> Option<terri_core::Position> {
    content.objects.get(object.0 .0 as usize)?;
    let footprint = placed_footprint(content, object.0, facing);
    Some(terri_core::Position {
        x: origin.x + (footprint.width as f32 - 1.0) * 0.5,
        y: origin.y + (footprint.depth as f32 - 1.0) * 0.5,
    })
}

fn stove_front(
    pack: &terri_data::ContentPack,
    object: &terri_core::SmartObject,
    position: &terri_core::Position,
    facing: Option<&terri_core::ObjectFacing>,
) -> Option<terri_core::Position> {
    let definition = pack.object(object.0);
    let front = definition.cooking_front.or_else(|| {
        (terri_data::is_pre_books_pack(pack) && definition.id == "stove").then_some((1, 0))
    })?;
    let center = object_footprint_centre(pack, object, position, facing)?;
    let turn = facing.map_or(definition.base_facing, |f| f.0).code();
    let relative = terri_core::Facing::from_code((turn + 4 - definition.base_facing.code()) % 4)?;
    let (dx, dy) = relative.rotate_axis(front.0, front.1);
    Some(terri_core::Position {
        x: center.x + dx as f32,
        y: center.y + dy as f32,
    })
}

fn cooking_projection(world: &World, person: Entity) -> Option<SocketActionProjection> {
    use terri_core::{ChainState, Eating, Path, Position, SmartObject, StepWork, Target};
    let pack = world.resource::<Content>().0;
    if world.get::<Path>(person).is_some() || world.get::<Eating>(person).is_some() {
        return None;
    }
    world.get::<StepWork>(person)?;
    let chain = world.get::<ChainState>(person)?;
    let recipe = pack.chains.get(chain.chain as usize)?;
    let step = recipe.steps.get(chain.step as usize)?;
    if !is_authored_station_visual(step)
        || step.visual.as_ref()?.action != terri_data::CompiledVisualAction::Cook
        || step.activity != Some(terri_data::CompiledActivity::Cooking)
    {
        return None;
    }
    let target = world.get::<Target>(person)?;
    let object = world.get::<SmartObject>(target.object)?;
    if target.interaction != systems::chain::CHAIN_STEP
        || !pack.object(object.0).roles.contains(&step.role)
    {
        return None;
    }
    let center = object_footprint_centre(
        pack,
        object,
        world.get::<Position>(target.object)?,
        world.get::<terri_core::ObjectFacing>(target.object),
    )?;
    let front = cooking_contact(
        world.resource::<terri_core::TileGrid>(),
        pack,
        object,
        world.get::<Position>(target.object)?,
        world.get::<terri_core::ObjectFacing>(target.object),
    )?;
    let facing = facing_toward(person, &front, target.object, &center);
    Some(SocketActionProjection {
        x: front.x,
        y: front.y,
        facing,
        target_entity: target.object.index_u32(),
        visual_action: render_buffer::visual_action::COOK,
        activity: render_buffer::activity::COOKING,
    })
}

fn cooking_contact(
    grid: &terri_core::TileGrid,
    pack: &terri_data::ContentPack,
    object: &terri_core::SmartObject,
    position: &terri_core::Position,
    facing: Option<&terri_core::ObjectFacing>,
) -> Option<terri_core::Position> {
    let front = stove_front(pack, object, position, facing)?;
    let endpoint = (front.x.round() as i32, front.y.round() as i32);
    (grid.is_walkable(endpoint.0, endpoint.1)
        && grid.can_interact_with_rect(
            endpoint,
            (position.x.round() as i32, position.y.round() as i32),
            placed_footprint(pack, object.0, facing),
        ))
    .then_some(front)
}

fn is_authored_fetch_visual(step: &terri_data::CompiledChainStep) -> bool {
    step.visual.as_ref().is_some_and(|visual| {
        matches!(
            (
                &visual.action,
                &visual.anchor,
                &visual.facing,
                visual.socket
            ),
            (
                terri_data::CompiledVisualAction::Fetch,
                terri_data::CompiledVisualAnchor::Station,
                terri_data::CompiledVisualFacing::TowardAnchor,
                None,
            )
        )
    })
}

/// The tile in front of a one-tile storage station's door.
///
/// Storage appliances are authored facing the camera in their base facing,
/// like the stove, so their door opens toward lot +x before any turn. A
/// station larger than one tile has no single front tile and gets none.
fn reach_front(
    pack: &terri_data::ContentPack,
    object: &terri_core::SmartObject,
    position: &terri_core::Position,
    facing: Option<&terri_core::ObjectFacing>,
) -> Option<terri_core::Position> {
    let definition = pack.objects.get(object.0 .0 as usize)?;
    let footprint = placed_footprint(pack, object.0, facing);
    if (footprint.width, footprint.depth) != (1, 1) {
        return None;
    }
    let turn = facing.map_or(definition.base_facing, |f| f.0).code();
    let relative = terri_core::Facing::from_code((turn + 4 - definition.base_facing.code()) % 4)?;
    let (dx, dy) = relative.rotate_axis(1, 0);
    Some(terri_core::Position {
        x: position.x + dx as f32,
        y: position.y + dy as f32,
    })
}

/// The reach front when a body can stand on it and use the station from it.
pub(crate) fn reach_contact(
    grid: &terri_core::TileGrid,
    pack: &terri_data::ContentPack,
    object: &terri_core::SmartObject,
    position: &terri_core::Position,
    facing: Option<&terri_core::ObjectFacing>,
) -> Option<terri_core::Position> {
    let front = reach_front(pack, object, position, facing)?;
    let endpoint = (front.x.round() as i32, front.y.round() as i32);
    (grid.is_walkable(endpoint.0, endpoint.1)
        && grid.can_interact_with_rect(
            endpoint,
            (position.x.round() as i32, position.y.round() as i32),
            placed_footprint(pack, object.0, facing),
        ))
    .then_some(front)
}

/// Whether a chain step's station is approached from its door front.
pub(crate) fn is_reach_step(step: &terri_data::CompiledChainStep) -> bool {
    is_authored_fetch_visual(step)
}

/// The fridge reach: the body on the tile in front of the exact target
/// station's door, facing it, with the step's progress from 0 to 1000.
///
/// A body that is not standing on that tile (the planner fell back to another
/// adjacent tile because the front was unreachable) keeps the standing pose,
/// so the art never pulls a body onto a tile it did not walk to.
fn fetch_projection(world: &World, person: Entity) -> Option<(SocketActionProjection, u32)> {
    use terri_core::{ChainState, Eating, Path, Position, SmartObject, StepWork, Target};
    let pack = world.resource::<Content>().0;
    if world.get::<Path>(person).is_some() || world.get::<Eating>(person).is_some() {
        return None;
    }
    let work = world.get::<StepWork>(person)?;
    let chain = world.get::<ChainState>(person)?;
    let recipe = pack.chains.get(chain.chain as usize)?;
    let step = recipe.steps.get(chain.step as usize)?;
    if !is_authored_fetch_visual(step) {
        return None;
    }
    let target = world.get::<Target>(person)?;
    let object = world.get::<SmartObject>(target.object)?;
    if target.interaction != systems::chain::CHAIN_STEP
        || !pack.object(object.0).roles.contains(&step.role)
    {
        return None;
    }
    let station = world.get::<Position>(target.object)?;
    let facing = world.get::<terri_core::ObjectFacing>(target.object);
    let front = reach_contact(
        world.resource::<terri_core::TileGrid>(),
        pack,
        object,
        station,
        facing,
    )?;
    let here = world.get::<Position>(person)?;
    if (here.x.round(), here.y.round()) != (front.x.round(), front.y.round()) {
        return None;
    }
    let center = object_footprint_centre(pack, object, station, facing)?;
    let total = world
        .get::<terri_core::StepWorkTotal>(person)
        .copied()
        .filter(|total| total.ticks >= work.remaining_ticks && total.ticks > 0)
        .unwrap_or_else(|| terri_core::StepWorkTotal::resumed(work.remaining_ticks));
    let progress = fetch_progress(work.remaining_ticks, total.ticks);
    Some((
        SocketActionProjection {
            x: front.x,
            y: front.y,
            facing: facing_toward(person, &front, target.object, &center),
            target_entity: target.object.index_u32(),
            visual_action: render_buffer::visual_action::FETCH,
            activity: render_buffer::activity::GETTING_INGREDIENTS,
        },
        progress,
    ))
}

/// Elapsed share of a step in thousandths: 0 as it starts and below 1000 on
/// its last tick. Never decreases while `remaining` counts down.
fn fetch_progress(remaining: u32, total: u32) -> u32 {
    if total == 0 {
        return 0;
    }
    let elapsed = u64::from(total.saturating_sub(remaining.min(total)));
    (elapsed * 1000 / u64::from(total)) as u32
}

#[allow(clippy::too_many_arguments)]
fn authored_eating_visual(
    content: &terri_data::ContentPack,
    world: &World,
    entity: Entity,
    position: &terri_core::Position,
    eating: Option<&terri_core::Eating>,
    chain_state: Option<&terri_core::ChainState>,
    step_work: Option<&terri_core::StepWork>,
    target: Option<&terri_core::Target>,
) -> Option<(u32, u32)> {
    use render_buffer::visual_action;

    // These action-state components are mutually exclusive in a valid world.
    // If malformed state contains both, choosing either pose would turn an
    // ambiguity into presentation that gameplay never authored.
    if eating.is_some() && step_work.is_some() {
        return None;
    }

    if let Some(eating) = eating {
        let target = target?;
        if target.interaction == systems::chain::CHAIN_STEP
            || target.interaction != eating.interaction
        {
            return None;
        }
        let target_object = world.get::<terri_core::SmartObject>(target.object)?;
        if target_object.0 != eating.object {
            return None;
        }
        let target_position = world.get::<terri_core::Position>(target.object)?;
        let definition = content.objects.get(target_object.0 .0 as usize)?;
        let interaction = definition.interactions.get(target.interaction as usize)?;
        if !is_authored_object_eat_visual(interaction) {
            return None;
        }
        let anchor = object_footprint_centre(
            content,
            target_object,
            target_position,
            world.get::<terri_core::ObjectFacing>(target.object),
        )?;
        return Some((
            visual_action::EAT,
            facing_toward(entity, position, target.object, &anchor),
        ));
    }

    if step_work.is_some() {
        let chain_state = chain_state?;
        let target = target?;
        if target.interaction != systems::chain::CHAIN_STEP {
            return None;
        }
        let chain = content.chains.get(chain_state.chain as usize)?;
        let step = chain.steps.get(chain_state.step as usize)?;
        if !is_authored_station_visual(step) {
            return None;
        }
        let target_object = world.get::<terri_core::SmartObject>(target.object)?;
        let target_position = world.get::<terri_core::Position>(target.object)?;
        let definition = content.objects.get(target_object.0 .0 as usize)?;
        if !chain_station_matches(
            world,
            entity,
            chain,
            chain_state.step,
            definition,
            target.object,
        ) {
            return None;
        }
        let anchor = object_footprint_centre(
            content,
            target_object,
            target_position,
            world.get::<terri_core::ObjectFacing>(target.object),
        )?;
        return Some((
            match step.visual.as_ref()?.action {
                terri_data::CompiledVisualAction::Eat => visual_action::EAT,
                terri_data::CompiledVisualAction::Prepare => visual_action::PREPARE,
                terri_data::CompiledVisualAction::Cook => visual_action::COOK,
                terri_data::CompiledVisualAction::Wash => visual_action::WASH,
                _ => return None,
            },
            facing_toward(entity, position, target.object, &anchor),
        ));
    }

    None
}

fn sound_action_code(action: terri_data::CompiledSoundAction) -> u32 {
    match action {
        terri_data::CompiledSoundAction::ShowerWater => render_buffer::sound_action::SHOWER_WATER,
        terri_data::CompiledSoundAction::StoveCooking => render_buffer::sound_action::STOVE_COOKING,
        terri_data::CompiledSoundAction::SinkWater => render_buffer::sound_action::SINK_WATER,
    }
}

/// Projects the authored sound category and exact SmartObject source for an
/// actively running ordinary interaction or chain step.
///
/// This deliberately validates the same component identities that drive the
/// action. A broad activity, object name, or gameplay tag cannot invent sound.
fn authored_object_sound(
    content: &terri_data::ContentPack,
    world: &World,
    entity: Entity,
    eating: Option<&terri_core::Eating>,
    chain_state: Option<&terri_core::ChainState>,
    step_work: Option<&terri_core::StepWork>,
    target: Option<&terri_core::Target>,
) -> Option<(u32, u32)> {
    if eating.is_some() && step_work.is_some() {
        return None;
    }

    if let Some(eating) = eating {
        let target = target?;
        if target.interaction == systems::chain::CHAIN_STEP
            || target.interaction != eating.interaction
        {
            return None;
        }
        let target_object = world.get::<terri_core::SmartObject>(target.object)?;
        world.get::<terri_core::Position>(target.object)?;
        if target_object.0 != eating.object {
            return None;
        }
        let definition = content.objects.get(target_object.0 .0 as usize)?;
        let interaction = definition.interactions.get(target.interaction as usize)?;
        return Some((
            sound_action_code(interaction.sound_action?),
            target.object.index_u32(),
        ));
    }

    if step_work.is_some() {
        let chain_state = chain_state?;
        let target = target?;
        if target.interaction != systems::chain::CHAIN_STEP {
            return None;
        }
        let chain = content.chains.get(chain_state.chain as usize)?;
        let step = chain.steps.get(chain_state.step as usize)?;
        let target_object = world.get::<terri_core::SmartObject>(target.object)?;
        world.get::<terri_core::Position>(target.object)?;
        let definition = content.objects.get(target_object.0 .0 as usize)?;
        if !chain_station_matches(
            world,
            entity,
            chain,
            chain_state.step,
            definition,
            target.object,
        ) {
            return None;
        }
        return Some((
            sound_action_code(step.sound_action?),
            target.object.index_u32(),
        ));
    }

    None
}

/// Read-only snapshot source shared by public saves and atomic placement previews.
pub(crate) struct SnapshotSource<'a> {
    pub(crate) world: &'a World,
}
impl SnapshotSource<'_> {
    pub fn save_snapshot_v3(&self) -> terri_core::SaveSnapshotV3 {
        let world = save::capture_world(self.world);
        let content = self.world.resource::<Content>().0;
        let object_facings = world
            .entities
            .iter()
            .filter_map(|saved| {
                let id = content.find(saved.smart_object.as_deref()?)?;
                let entity = self.world.entities().resolve_from_index(
                    bevy_ecs::entity::EntityIndex::from_raw_u32(saved.index).unwrap(),
                );
                let facing = self
                    .world
                    .get::<terri_core::ObjectFacing>(entity)
                    .map_or(content.object(id).base_facing, |f| f.0);
                Some((saved.index, facing.code()))
            })
            .collect();
        terri_core::SaveSnapshotV3 {
            world,
            layout: self
                .world
                .resource::<terri_core::layout::SavedLayout>()
                .clone(),
            object_facings,
        }
    }
    pub fn save_snapshot_v4(&self) -> terri_core::SaveSnapshotV4 {
        let terri_core::SaveSnapshotV3 {
            world,
            layout,
            object_facings,
        } = self.save_snapshot_v3();
        terri_core::SaveSnapshotV4 {
            world,
            layout,
            object_facings,
            retired_indices: self
                .world
                .get_resource::<placement::sale::RetiredIndices>()
                .map_or_else(Vec::new, |retired| retired.as_slice().to_vec()),
        }
    }
    pub fn save_snapshot_v5(&self) -> terri_core::SaveSnapshotV5 {
        let terri_core::SaveSnapshotV4 {
            world,
            layout,
            object_facings,
            retired_indices,
        } = self.save_snapshot_v4();
        let content = self.world.resource::<Content>().0;
        let predates_chores = terri_data::is_pre_books_pack(content)
            && !terri_data::is_latest_pre_books_pack(content);
        let mut object_colourways = Vec::new();
        if let Some(mut query) = self.world.try_query::<(Entity, &terri_core::Colourway)>() {
            for (entity, colourway) in query.iter(self.world) {
                object_colourways.push((
                    entity.index_u32(),
                    content.colourways[colourway.0 as usize].id.clone(),
                ));
            }
        }
        object_colourways.sort_unstable_by_key(|(index, _)| *index);
        terri_core::SaveSnapshotV5 {
            world,
            layout,
            object_facings,
            retired_indices,
            object_colourways,
            floors: self
                .world
                .get_resource::<terri_core::layout::SavedFloors>()
                .cloned()
                .unwrap_or_default(),
            // [FM-identity]: written empty, read only from older saves.
            mortality: mortality::snapshot(self.world),
            death_default_applied: true,
            waiting_needs: waiting::snapshot(self.world),
            self_preservation: save::self_preservation::capture(self.world),
            chronotype_offsets: save::chronotype::capture(self.world),
            sleeping_places: Some(save::sleeping_places::capture(self.world)),
            shyness: shyness::deviations(self.world),
            boundaries: self
                .world
                .resource::<privacy::BoundaryDecisions>()
                .0
                .values()
                .cloned()
                .collect(),
            domestic: domestic::snapshot(self.world),
            dining: dining::snapshot(self.world),
            skills: save::skills::capture(self.world, content),
            affinities: save::affinities::capture(self.world, content),
            targeted_cleanup: (!predates_chores)
                .then(|| targeted_cleanup::snapshot(self.world))
                .flatten(),
            chores: (!predates_chores)
                .then(|| chores::snapshot(self.world))
                .flatten(),
            grime: (!predates_chores)
                .then(|| {
                    self.world
                        .get_resource::<terri_core::grime::SavedGrime>()
                        .cloned()
                })
                .flatten(),
            family_by_index: terri_core::layout::FamilyTies::default(),
            family: self
                .world
                .get_resource::<terri_core::layout::FamilyTies>()
                .cloned()
                .unwrap_or_default(),
        }
    }
}

impl Sim {
    /// Captures the frozen V1 world payload, without edge architecture.
    /// Use `save_snapshot_v16` for complete persistence of a current world.
    pub fn save_snapshot(&self) -> terri_core::SaveSnapshotV1 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot();
        }
        let mut snapshot = save::capture(self);
        rooms::migration::project_commands(self.world(), &mut snapshot.queued_commands)
            .expect("queued room command requires current schema seventeen");
        snapshot
    }

    /// Captures historical V2 architecture and world, without runtime directions.
    pub fn save_snapshot_v2(&self) -> terri_core::SaveSnapshotV2 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v2();
        }
        terri_core::SaveSnapshotV2 {
            world: self.save_snapshot(),
            layout: self
                .world
                .resource::<terri_core::layout::SavedLayout>()
                .clone(),
        }
    }

    pub fn load_snapshot_v2(
        &mut self,
        snapshot: terri_core::SaveSnapshotV2,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let active_portals = save::Carried::for_load(&self.world);
        let mut restored = save::architecture::restore(snapshot, content, active_portals)?;
        save::sleeping_places::migrate_legacy(&mut restored.world)?;
        // [SK-save]: no envelope before V5 carries practice, so every
        // person is seeded once from their worn capabilities' saved states.
        save::skills::restore(&mut restored.world, content, None)?;
        // [OA-values]: nor values, so every person draws them once.
        save::affinities::restore(&mut restored.world, content, None)?;
        restored.sync_render_buffer_after_commands();
        self.adopt(restored)?;
        Ok(())
    }

    /// Captures architecture and runtime directions without changing historical records.
    pub fn save_snapshot_v3(&self) -> terri_core::SaveSnapshotV3 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v3();
        }
        let mut snapshot = SnapshotSource { world: &self.world }.save_snapshot_v3();
        rooms::migration::project_commands(self.world(), &mut snapshot.world.queued_commands)
            .expect("queued room command requires current schema seventeen");
        snapshot
    }

    /// The previous envelope - [SL-save]: V3's, with the indices sales retired.
    pub fn save_snapshot_v4(&self) -> terri_core::SaveSnapshotV4 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v4();
        }
        let mut snapshot = SnapshotSource { world: &self.world }.save_snapshot_v4();
        rooms::migration::project_commands(self.world(), &mut snapshot.world.queued_commands)
            .expect("queued room command requires current schema seventeen");
        snapshot
    }

    /// Legacy V5 projection. It omits books, social episodes and appearance; use V17.
    /// Colourways remain ascending by entity index for objects not as drawn.
    pub fn save_snapshot_v5(&self) -> terri_core::SaveSnapshotV5 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v5();
        }
        let mut snapshot = SnapshotSource { world: &self.world }.save_snapshot_v5();
        rooms::migration::project(self.world(), &mut snapshot)
            .expect("current rooms cannot be represented by this historical save format; use V17");
        snapshot
    }

    /// Validates the complete candidate before replacing the running simulation.
    pub fn load_snapshot_v5(
        &mut self,
        snapshot: terri_core::SaveSnapshotV5,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let active_portals = save::Carried::for_load(&self.world);
        let restored = save::architecture::restore_v5(snapshot, content, active_portals)?;
        self.adopt(restored)?;
        Ok(())
    }

    /// Frozen V8 envelope; owned copies and reading memory, without social episodes or appearance.
    pub fn save_snapshot_v6(&self) -> terri_core::SaveSnapshotV6 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v6();
        }
        let mut snapshot = save::v6::capture(self);
        rooms::migration::project(self.world(), &mut snapshot.legacy)
            .expect("current rooms cannot be represented by this historical save format; use V17");
        snapshot
    }

    /// Historical schema-ten projection. Current persistence uses schema seventeen.
    pub fn save_snapshot_v10(&self) -> terri_core::SaveSnapshotV10 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v10();
        }
        let mut snapshot = save::v10::capture(self);
        rooms::migration::project(self.world(), &mut snapshot.legacy.legacy)
            .expect("current rooms cannot be represented by this historical save format; use V17");
        snapshot
    }

    pub fn appearance_hash(&self) -> u64 {
        save::v10::appearance_hash(self)
    }

    pub fn load_snapshot_v10(
        &mut self,
        snapshot: terri_core::SaveSnapshotV10,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v10::restore(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    /// Schema eleven: everything schema ten holds, then the burnt meals.
    pub fn save_snapshot_v11(&self) -> terri_core::SaveSnapshotV11 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v11();
        }
        let mut snapshot = save::v11::capture(self);
        rooms::migration::project(self.world(), &mut snapshot.legacy.legacy.legacy)
            .expect("current rooms cannot be represented by this historical save format; use V17");
        snapshot
    }

    /// Schema twelve: everything schema eleven holds, then the fights.
    pub fn save_snapshot_v12(&self) -> terri_core::SaveSnapshotV12 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v12();
        }
        let mut snapshot = save::v12::capture(self);
        rooms::migration::project(self.world(), &mut snapshot.legacy.legacy.legacy.legacy)
            .expect("current rooms cannot be represented by this historical save format; use V17");
        snapshot
    }

    pub fn load_snapshot_v12(
        &mut self,
        snapshot: terri_core::SaveSnapshotV12,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v12::restore(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    /// Schema thirteen: everything schema twelve holds, then the lot frame
    /// and the funds in cents (land expansion, issue 254).
    pub fn save_snapshot_v13(&self) -> terri_core::SaveSnapshotV13 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v13();
        }
        let mut snapshot = save::v13::capture(self);
        rooms::migration::project(
            self.world(),
            &mut snapshot.legacy.legacy.legacy.legacy.legacy,
        )
        .expect("current rooms cannot be represented by this historical save format; use V17");
        snapshot
    }

    pub fn load_snapshot_v13(
        &mut self,
        snapshot: terri_core::SaveSnapshotV13,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v13::restore(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    /// Historical schema-fourteen projection. Unrepresentable room state panics;
    /// use `try_save_snapshot_v14` for refusal or V17 for current persistence.
    pub fn save_snapshot_v14(&self) -> terri_core::SaveSnapshotV14 {
        self.try_save_snapshot_v14()
            .expect("current rooms cannot be represented by this historical save format; use V17")
    }

    /// Refuses stable history or outdoor duties that schema fourteen cannot express.
    pub fn try_save_snapshot_v14(&self) -> Result<terri_core::SaveSnapshotV14, SaveError> {
        if let Some(baseline) = self.committed_projection() {
            return baseline.try_save_snapshot_v14();
        }
        let mut snapshot = save::v14::capture(self);
        rooms::migration::project(
            self.world(),
            &mut snapshot.legacy.legacy.legacy.legacy.legacy.legacy,
        )?;
        Ok(snapshot)
    }

    pub fn save_snapshot_v16(&self) -> terri_core::SaveSnapshotV16 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_v16();
        }
        save::v16::capture(self)
    }

    pub fn load_snapshot_v16(
        &mut self,
        snapshot: terri_core::SaveSnapshotV16,
    ) -> Result<(), SaveError> {
        let candidate = save::v16::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(self.world()),
        )?;
        self.adopt_current(candidate)
    }

    /// Historical V15 projection retaining complete conversation ownership.
    /// Use the fallible form when current room references may be unrepresentable.
    pub fn save_snapshot_v15(&self) -> terri_core::SaveSnapshotV15 {
        self.try_save_snapshot_v15()
            .expect("current rooms cannot be represented by this historical save format; use V17")
    }

    pub fn try_save_snapshot_v15(&self) -> Result<terri_core::SaveSnapshotV15, SaveError> {
        if let Some(baseline) = self.committed_projection() {
            return baseline.try_save_snapshot_v15();
        }
        let mut snapshot = save::v15::capture(self);
        rooms::migration::project(
            self.world(),
            &mut snapshot.legacy.legacy.legacy.legacy.legacy.legacy.legacy,
        )?;
        Ok(snapshot)
    }

    pub fn load_snapshot_v15(
        &mut self,
        snapshot: terri_core::SaveSnapshotV15,
    ) -> Result<(), SaveError> {
        let candidate = save::v15::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(self.world()),
        )?;
        self.adopt_current(candidate)
    }

    /// The published schema-seventeen projection. It has no place for each
    /// person's job search, which schema eighteen adds.
    pub fn save_snapshot_v17(&self) -> terri_core::SaveSnapshotV17 {
        build_transaction::committed(&self.world)
            .map(|snapshot| save::v18::project_v17(&snapshot.gameplay_v20().legacy.legacy))
            .unwrap_or_else(|| save::v17::capture(self))
    }

    /// The published schema-eighteen projection.
    pub fn save_snapshot_v18(&self) -> terri_core::SaveSnapshotV18 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.gameplay_v20().legacy.legacy.clone())
            .unwrap_or_else(|| save::v18::capture(self))
    }

    /// Historical schema nineteen, before attributable conflict memory.
    pub fn save_snapshot_v19(&self) -> terri_core::SaveSnapshotV19 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.gameplay_v20().legacy.clone())
            .unwrap_or_else(|| save::v19::capture(self))
    }

    /// Historical schema twenty, before held shifts and explicit world state.
    pub fn save_snapshot_v20(&self) -> terri_core::SaveSnapshotV20 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.gameplay_v20().clone())
            .unwrap_or_else(|| save::v20::capture(self))
    }

    /// Published schema twenty-one retains shift and queued-command ownership.
    pub fn save_snapshot_v21(&self) -> terri_core::SaveSnapshotV21 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.editable.previous.legacy.legacy.legacy.clone())
            .unwrap_or_else(|| save::v21::capture(self))
    }

    /// Explicit private producer family; generic header21 always means published shifts.
    pub fn save_snapshot_editable_world_v21(&self) -> terri_core::LegacyEditableWorldSnapshotV21 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_editable_world_v21();
        }
        save::editable_v21::capture(self)
    }

    /// Frozen private pool format with historical coordinates.
    pub fn try_save_snapshot_editable_world_v22(
        &self,
    ) -> Result<terri_core::LegacyEditableWorldSnapshotV22, SaveError> {
        if let Some(baseline) = self.committed_projection() {
            return baseline.try_save_snapshot_editable_world_v22();
        }
        if pool::has_swimming_state(&self.world) {
            return Err(SaveError::InvalidValue);
        }
        Ok(save::editable_v22::capture_current_layer(self))
    }

    /// Frozen private continuation for fixtures without the published shifts.
    /// Exit progress rounds down to the earlier historical tick.
    pub fn save_snapshot_editable_world_v23(&self) -> terri_core::LegacyEditableWorldSnapshotV23 {
        if let Some(baseline) = self.committed_projection() {
            return baseline.save_snapshot_editable_world_v23();
        }
        save::editable_v23::capture(self)
    }

    /// The published household bills projection.
    pub fn save_snapshot_v22(&self) -> terri_core::SaveSnapshotV22 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.editable.previous.legacy.legacy.clone())
            .unwrap_or_else(|| save::v22::capture(self))
    }

    /// The published bills and lingering preference projection.
    pub fn save_snapshot_v23(&self) -> terri_core::SaveSnapshotV23 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.editable.previous.legacy.clone())
            .unwrap_or_else(|| save::v23::capture(self))
    }

    /// The private editable-world format before accumulated need mood.
    /// Exit progress rounds down to the earlier historical tick.
    pub fn save_snapshot_v26(&self) -> terri_core::SaveSnapshotV26 {
        let mut snapshot = build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.editable.clone())
            .unwrap_or_else(|| save::v26::capture(self));
        save::v26::project_legacy_clock(&mut snapshot, pool::SavedPoolClock::Legacy);
        snapshot
    }

    pub fn load_snapshot_v26(
        &mut self,
        snapshot: terri_core::SaveSnapshotV26,
    ) -> Result<(), SaveError> {
        let candidate = save::v26::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    /// Historical private projection with world state and without Career inputs.
    /// Exit progress rounds down to the earlier historical tick.
    pub fn save_snapshot_v25(&self) -> terri_core::SaveSnapshotV25 {
        let mut snapshot = build_transaction::committed(&self.world)
            .map(|snapshot| terri_core::SaveSnapshotV25 {
                previous: snapshot.editable.previous.legacy.clone(),
                surfaces: snapshot.surfaces.clone(),
                commutes: snapshot.commutes.clone(),
                pools: snapshot.pools.clone(),
                baths: snapshot.baths.clone(),
            })
            .unwrap_or_else(|| save::v25::capture(self));
        pool::project_legacy_clock(
            &mut snapshot.previous.legacy.legacy.legacy,
            &mut snapshot.pools,
            pool::SavedPoolClock::Legacy,
        );
        snapshot
    }

    pub fn load_snapshot_v25(
        &mut self,
        snapshot: terri_core::SaveSnapshotV25,
    ) -> Result<(), SaveError> {
        let candidate = save::v25::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    pub fn load_snapshot_editable_world_v24(
        &mut self,
        snapshot: terri_core::LegacyEditableWorldSnapshotV24,
    ) -> Result<(), SaveError> {
        let candidate = save::editable_v24::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    /// Historical typed projection for inspection and fixtures whose state fits V24.
    /// Use V37 for full continuation.
    pub fn save_snapshot_v24(&self) -> terri_core::SaveSnapshotV24 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.editable.previous.clone())
            .unwrap_or_else(|| save::v24::capture(self))
    }

    pub fn load_snapshot_v24(
        &mut self,
        snapshot: terri_core::SaveSnapshotV24,
    ) -> Result<(), SaveError> {
        let candidate = save::v24::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_v23(
        &mut self,
        snapshot: terri_core::SaveSnapshotV23,
    ) -> Result<(), SaveError> {
        let candidate = save::v23::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    /// Published V27 carries Career data and accumulated need mood.
    pub fn save_snapshot_v27(&self) -> terri_core::SaveSnapshotV27 {
        build_transaction::committed(&self.world)
            .map(|snapshot| terri_core::SaveSnapshotV27 {
                legacy: snapshot.editable.previous.clone(),
                need_mood: snapshot.need_mood.clone(),
            })
            .unwrap_or_else(|| save::v27::capture(self))
    }

    /// Unchecked V28 field view with airborne cancellation encoded as a
    /// retreat and exit progress rounded down. Use the checked projection
    /// before writing a historical header.
    pub fn save_snapshot_v28(&self) -> terri_core::SaveSnapshotV28 {
        let mut snapshot = self.save_snapshot_v30();
        save::v26::project_legacy_clock(&mut snapshot.editable, pool::SavedPoolClock::Legacy);
        snapshot
    }

    /// Unchecked V29 field view with exit progress rounded down to its
    /// twenty-tick clock. Use the checked projection before writing a
    /// historical header.
    pub fn save_snapshot_v29(&self) -> terri_core::SaveSnapshotV29 {
        let mut snapshot = self.save_snapshot_v30();
        save::v26::project_legacy_clock(&mut snapshot.editable, pool::SavedPoolClock::ForwardHop);
        snapshot
    }

    /// Published V42 carries gathering dinner seating/eating runtime and cooldown state.
    pub fn save_snapshot_v42(&self) -> terri_core::SaveSnapshotV42 {
        build_transaction::committed(&self.world)
            .cloned()
            .unwrap_or_else(|| save::v42::capture(self))
    }

    /// Published V41 carries optional career minigame state and queued commands.
    pub fn save_snapshot_v41(&self) -> terri_core::SaveSnapshotV41 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.previous.clone())
            .unwrap_or_else(|| save::v41::capture(self))
    }

    /// Published V40 carries persistent neighbors, on-lot visitors, and get-togethers.
    pub fn save_snapshot_v40(&self) -> terri_core::SaveSnapshotV40 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.previous.previous.clone())
            .unwrap_or_else(|| save::v40::capture(self))
    }

    /// The current household, including sick days (illness slice 2).
    /// Published V39 carries personal honesty, card-game state, and queued card commands.
    pub fn save_snapshot_v39(&self) -> terri_core::SaveSnapshotV39 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.previous.previous.previous.clone())
            .unwrap_or_else(|| save::v39::capture(self))
    }

    pub fn save_snapshot_v38(&self) -> terri_core::SaveSnapshotV38 {
        build_transaction::committed(&self.world)
            .map(|snapshot| snapshot.previous.previous.previous.previous.clone())
            .unwrap_or_else(|| save::v38::capture(self))
    }

    /// The published V37 projection carries illness and the common illness
    /// setting. It has no place for sick days.
    pub fn save_snapshot_v37(&self) -> terri_core::SaveSnapshotV37 {
        build_transaction::committed(&self.world)
            .map(|snapshot| {
                snapshot
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .clone()
            })
            .unwrap_or_else(|| save::v37::capture(self))
    }

    /// The published V36 projection carries the previous position of each
    /// walker whose samples differed. It has no place for illness or for a
    /// waiting illness setting.
    pub fn save_snapshot_v36(&self) -> terri_core::SaveSnapshotV36 {
        build_transaction::committed(&self.world)
            .map(|snapshot| {
                snapshot
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .clone()
            })
            .unwrap_or_else(|| save::v36::capture(self))
    }

    /// The published V35 projection carries lingering company mood, without
    /// walker steps.
    pub fn save_snapshot_v35(&self) -> terri_core::SaveSnapshotV35 {
        build_transaction::committed(&self.world)
            .map(|snapshot| {
                snapshot
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .clone()
            })
            .unwrap_or_else(|| save::v35::capture(self))
    }

    /// The published V33 projection carries active hobby mood.
    pub fn save_snapshot_v33(&self) -> terri_core::SaveSnapshotV33 {
        build_transaction::committed(&self.world)
            .map(|snapshot| {
                snapshot
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .clone()
            })
            .unwrap_or_else(|| save::v33::capture(self))
    }

    /// The published V32 projection keeps shared swimming and remembered topics.
    pub fn save_snapshot_v32(&self) -> terri_core::SaveSnapshotV31 {
        build_transaction::committed(&self.world)
            .map(|snapshot| {
                snapshot
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .clone()
            })
            .unwrap_or_else(|| save::v31::capture(self))
    }

    /// Unchecked field view of the V31 layout. Use its checked projection
    /// before writing a V31 header.
    pub fn save_snapshot_v31(&self) -> terri_core::SaveSnapshotV31 {
        self.save_snapshot_v32()
    }

    /// Unchecked editable-world field view without remembered topics. Use
    /// `try_save_snapshot_v30` before writing a V30 header.
    pub fn save_snapshot_v30(&self) -> terri_core::SaveSnapshotV30 {
        self.save_snapshot_v31().current
    }

    /// Number of simulation ticks in an ordinary pool exit.
    pub fn pool_exit_ticks(&self) -> u32 {
        pool::EXIT_TICKS
    }

    pub fn try_save_snapshot_v42(&self) -> Result<terri_core::SaveSnapshotV42, SaveError> {
        save::refuse_queued_admin(&self.world)?;
        if admin::world_broken(&self.world) {
            return Err(SaveError::AdminSessionBroken);
        }
        Ok(self.save_snapshot_v42())
    }

    pub fn try_save_snapshot_v41(&self) -> Result<terri_core::SaveSnapshotV41, SaveError> {
        Ok(self.try_save_snapshot_v42()?.previous)
    }

    pub fn try_save_snapshot_v40(&self) -> Result<terri_core::SaveSnapshotV40, SaveError> {
        Ok(self.try_save_snapshot_v41()?.previous)
    }

    pub fn try_save_snapshot_v39(&self) -> Result<terri_core::SaveSnapshotV39, SaveError> {
        Ok(self.try_save_snapshot_v40()?.previous)
    }

    /// [`Sim::save_snapshot_v38`], refusing a queue that
    /// holds an admin command, and a world a broken admin session left with
    /// edits that would not load ([AP-save-queue] in
    /// `docs/specs/2026-11-20-admin-panel.md`): no save can record one, so a
    /// save that met one would otherwise leave it out. The command paths
    /// never leave one queued; this is the check that proves it at the save
    /// boundary.
    pub fn try_save_snapshot_v38(&self) -> Result<terri_core::SaveSnapshotV38, SaveError> {
        Ok(self.try_save_snapshot_v39()?.previous)
    }

    /// [`Sim::save_snapshot_v37`], with the same refusal as the current save.
    pub fn try_save_snapshot_v37(&self) -> Result<terri_core::SaveSnapshotV37, SaveError> {
        Ok(self.try_save_snapshot_v38()?.previous)
    }

    /// [`Sim::save_snapshot_v36`], with the same refusal as the current save.
    pub fn try_save_snapshot_v36(&self) -> Result<terri_core::SaveSnapshotV36, SaveError> {
        Ok(self.try_save_snapshot_v37()?.previous)
    }

    /// [`Sim::save_snapshot_v35`], with the same refusal as the current save.
    pub fn try_save_snapshot_v35(&self) -> Result<terri_core::SaveSnapshotV35, SaveError> {
        Ok(self.try_save_snapshot_v36()?.previous)
    }

    pub fn try_save_snapshot_v33(&self) -> Result<terri_core::SaveSnapshotV33, SaveError> {
        Ok(self.try_save_snapshot_v35()?.previous)
    }

    pub fn try_save_snapshot_v32(&self) -> Result<terri_core::SaveSnapshotV31, SaveError> {
        Ok(self.try_save_snapshot_v33()?.previous)
    }

    /// A historical projection refuses ownership that needs the V32 phase tags.
    pub fn try_save_snapshot_v31(&self) -> Result<terri_core::SaveSnapshotV31, SaveError> {
        let snapshot = self.try_save_snapshot_v32()?;
        save::v31::validate_exclusive_pools(&snapshot, self.world.resource::<Content>().0)?;
        Ok(snapshot)
    }

    /// A checked V30 projection, which has no place for remembered topic
    /// preferences.
    pub fn try_save_snapshot_v30(&self) -> Result<terri_core::SaveSnapshotV30, SaveError> {
        Ok(self.try_save_snapshot_v31()?.current)
    }

    /// A checked V29 projection that requires exact progress on its exit clock.
    pub fn try_save_snapshot_v29(&self) -> Result<terri_core::SaveSnapshotV29, SaveError> {
        let mut snapshot = self.try_save_snapshot_v30()?;
        if !pool::legacy_exit_clock_is_exact(&snapshot.pools) {
            return Err(SaveError::InvalidValue);
        }
        save::v26::project_legacy_clock(&mut snapshot.editable, pool::SavedPoolClock::ForwardHop);
        Ok(snapshot)
    }

    /// A checked V28 projection that requires exact exit progress and a V28 phase.
    pub fn try_save_snapshot_v28(&self) -> Result<terri_core::SaveSnapshotV28, SaveError> {
        let mut snapshot = self.try_save_snapshot_v30()?;
        if !pool::legacy_exit_clock_is_exact(&snapshot.pools)
            || snapshot
                .pools
                .iter()
                .any(|episode| episode.phase == pool::CANCELED_LANDING)
        {
            return Err(SaveError::InvalidValue);
        }
        save::v26::project_legacy_clock(&mut snapshot.editable, pool::SavedPoolClock::Legacy);
        Ok(snapshot)
    }

    /// A checked projection for callers using the published V27 format.
    pub fn try_save_snapshot_v27(&self) -> Result<terri_core::SaveSnapshotV27, SaveError> {
        let snapshot = self.try_save_snapshot_v30()?;
        Ok(terri_core::SaveSnapshotV27 {
            legacy: snapshot.editable.previous,
            need_mood: snapshot.need_mood,
        })
    }

    pub fn load_snapshot_v27(
        &mut self,
        snapshot: terri_core::SaveSnapshotV27,
    ) -> Result<(), SaveError> {
        let candidate = save::v27::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_v28(
        &mut self,
        snapshot: terri_core::SaveSnapshotV28,
    ) -> Result<(), SaveError> {
        let candidate = save::v28::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    pub fn load_snapshot_v29(
        &mut self,
        snapshot: terri_core::SaveSnapshotV29,
    ) -> Result<(), SaveError> {
        let candidate = save::v28::restore_forward_hop(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    pub fn load_snapshot_v30(
        &mut self,
        snapshot: terri_core::SaveSnapshotV30,
    ) -> Result<(), SaveError> {
        let candidate = save::v28::restore_current(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    /// Loads a published V31 save with single-occupant pools.
    pub fn load_snapshot_v31(
        &mut self,
        snapshot: terri_core::SaveSnapshotV31,
    ) -> Result<(), SaveError> {
        let candidate = save::v31::restore_published(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    /// Loads a published V32 save with shared swimming.
    pub fn load_snapshot_v32(
        &mut self,
        snapshot: terri_core::SaveSnapshotV31,
    ) -> Result<(), SaveError> {
        let candidate = save::v31::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    pub fn load_snapshot_v42(
        &mut self,
        snapshot: terri_core::SaveSnapshotV42,
    ) -> Result<(), SaveError> {
        let candidate = save::v42::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v41(
        &mut self,
        snapshot: terri_core::SaveSnapshotV41,
    ) -> Result<(), SaveError> {
        let candidate = save::v41::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v40(
        &mut self,
        snapshot: terri_core::SaveSnapshotV40,
    ) -> Result<(), SaveError> {
        let candidate = save::v40::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v39(
        &mut self,
        snapshot: terri_core::SaveSnapshotV39,
    ) -> Result<(), SaveError> {
        let candidate = save::v39::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v38(
        &mut self,
        snapshot: terri_core::SaveSnapshotV38,
    ) -> Result<(), SaveError> {
        let candidate = save::v38::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v37(
        &mut self,
        snapshot: terri_core::SaveSnapshotV37,
    ) -> Result<(), SaveError> {
        let candidate = save::v37::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v36(
        &mut self,
        snapshot: terri_core::SaveSnapshotV36,
    ) -> Result<(), SaveError> {
        let candidate = save::v36::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v35(
        &mut self,
        snapshot: terri_core::SaveSnapshotV35,
    ) -> Result<(), SaveError> {
        let candidate = save::v35::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_with_activity_policy(candidate, false, false, false, false)
    }

    pub fn load_snapshot_v33(
        &mut self,
        snapshot: terri_core::SaveSnapshotV33,
    ) -> Result<(), SaveError> {
        let candidate = save::v33::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    /// Loads the private hobby-preview V32 with its original pool policy.
    pub fn load_private_hobby_snapshot_v32(
        &mut self,
        snapshot: terri_core::SaveSnapshotV33,
    ) -> Result<(), SaveError> {
        let candidate = save::v33::restore_private_v32(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    pub fn load_snapshot_v22(
        &mut self,
        snapshot: terri_core::SaveSnapshotV22,
    ) -> Result<(), SaveError> {
        let candidate = save::v22::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_editable_world_v23(
        &mut self,
        snapshot: terri_core::LegacyEditableWorldSnapshotV23,
    ) -> Result<(), SaveError> {
        let candidate = save::editable_v23::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_complete_activity_state(candidate)
    }

    pub fn load_snapshot_editable_world_v22(
        &mut self,
        snapshot: terri_core::LegacyEditableWorldSnapshotV22,
    ) -> Result<(), SaveError> {
        let candidate = save::editable_v22::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_editable_world_v21(
        &mut self,
        snapshot: terri_core::LegacyEditableWorldSnapshotV21,
    ) -> Result<(), SaveError> {
        let candidate = save::editable_v21::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_v21(
        &mut self,
        snapshot: terri_core::SaveSnapshotV21,
    ) -> Result<(), SaveError> {
        let candidate = save::v21::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_v20(
        &mut self,
        snapshot: terri_core::SaveSnapshotV20,
    ) -> Result<(), SaveError> {
        let candidate = save::v20::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_restored(candidate, false, false)
    }

    pub fn load_snapshot_v19(
        &mut self,
        snapshot: terri_core::SaveSnapshotV19,
    ) -> Result<(), SaveError> {
        let candidate = save::v19::restore(
            snapshot,
            self.world.resource::<Content>().0,
            save::Carried::for_older_load(&self.world),
        )?;
        self.adopt_current_with_saved_state(candidate)
    }

    pub fn load_snapshot_v18(
        &mut self,
        snapshot: terri_core::SaveSnapshotV18,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let carried = save::Carried::for_older_load(&self.world);
        let candidate = save::v18::restore(snapshot, content, carried)?;
        self.adopt_current_with_saved_state(candidate)
    }

    pub fn career_attendance_of(&self, index: u32) -> Vec<f32> {
        let Some(mut people) = self
            .world
            .try_query_filtered::<Entity, With<terri_core::Agent>>()
        else {
            return vec![];
        };
        people
            .iter(&self.world)
            .find(|e| e.index_u32() == index)
            .map_or_else(Vec::new, |person| attendance::report(&self.world, person))
    }

    pub fn load_snapshot_v17(
        &mut self,
        snapshot: terri_core::SaveSnapshotV17,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let carried = save::Carried::for_older_load(&self.world);
        let candidate = save::v17::restore(snapshot, content, carried)?;
        self.adopt_current_with_saved_state(candidate)
    }

    pub fn load_snapshot_v14(
        &mut self,
        snapshot: terri_core::SaveSnapshotV14,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_older_load(&self.world);
        let candidate = save::v14::restore(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    pub fn load_snapshot_v11(
        &mut self,
        snapshot: terri_core::SaveSnapshotV11,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v11::restore(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    /// The two historical V9 producers shared a header, but never a record layout.
    /// Validate both candidates without touching the live world; refuse ambiguity.
    pub fn load_historical_v9_candidates(
        &mut self,
        social: Option<terri_core::SaveSnapshotV9>,
        character: Option<terri_core::save_v10::LegacyCharacterSnapshotV9>,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let social = social.and_then(|snapshot| {
            save::v6::restore_with_social(
                snapshot.legacy,
                snapshot.social,
                content,
                portals.clone(),
            )
            .ok()
        });
        let character = character.and_then(|snapshot| {
            save::v10::restore_legacy_character_v9(snapshot, content, portals).ok()
        });
        let candidate = match (social, character) {
            (Some(candidate), None) | (None, Some(candidate)) => candidate,
            _ => return Err(SaveError::InvalidValue),
        };
        self.adopt_current(candidate)?;
        Ok(())
    }

    pub fn load_snapshot_v6(
        &mut self,
        snapshot: terri_core::SaveSnapshotV6,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v6::restore(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    pub fn load_snapshot_v7(
        &mut self,
        snapshot: terri_core::SaveSnapshotV6,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v6::restore_historical_v7(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    /// Decode the immutable unpublished owned-book envelope under its original contract.
    pub fn load_frozen_owned_snapshot(
        &mut self,
        snapshot: terri_core::save_v6::FrozenSaveSnapshotV6,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::v6::restore_frozen_owned(snapshot, content, portals)?;
        self.adopt_current(candidate)?;
        Ok(())
    }

    /// Production V1-V5 migration. Native older helpers remain legacy projections.
    pub fn load_legacy_snapshot(&mut self, snapshot: LegacySnapshot) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let portals = save::Carried::for_load(&self.world);
        let candidate = save::books_migration::restore(snapshot, content, portals)?;
        self.adopt(candidate)?;
        Ok(())
    }

    /// Validates the complete candidate before replacing the running simulation.
    pub fn load_snapshot_v4(
        &mut self,
        snapshot: terri_core::SaveSnapshotV4,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let active_portals = save::Carried::for_load(&self.world);
        let mut restored = save::architecture::restore_v4(snapshot, content, active_portals)?;
        save::sleeping_places::migrate_legacy(&mut restored.world)?;
        // [SK-save]: no envelope before V5 carries practice, so every
        // person is seeded once from their worn capabilities' saved states.
        save::skills::restore(&mut restored.world, content, None)?;
        // [OA-values]: nor values, so every person draws them once.
        save::affinities::restore(&mut restored.world, content, None)?;
        restored.sync_render_buffer_after_commands();
        self.adopt(restored)?;
        Ok(())
    }

    /// Validates the complete candidate before replacing the running simulation.
    pub fn load_snapshot_v3(
        &mut self,
        snapshot: terri_core::SaveSnapshotV3,
    ) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let active_portals = save::Carried::for_load(&self.world);
        let mut restored = save::architecture::restore_v3(snapshot, content, active_portals)?;
        save::sleeping_places::migrate_legacy(&mut restored.world)?;
        // [SK-save]: no envelope before V5 carries practice, so every
        // person is seeded once from their worn capabilities' saved states.
        save::skills::restore(&mut restored.world, content, None)?;
        // [OA-values]: nor values, so every person draws them once.
        save::affinities::restore(&mut restored.world, content, None)?;
        restored.sync_render_buffer_after_commands();
        self.adopt(restored)?;
        Ok(())
    }

    /// Replaces the running simulation with a restored one that passed every
    /// check. The lot's revision moves on so the shell rereads the lot. The
    /// portal rows are rebuilt last: the restore synced them before it put the
    /// saved walls in, and the interior doors are drawn from those walls
    /// ([DR-derived]), so without this a loaded house would show its doorways
    /// doorless until the next tick.
    ///
    /// A house saved before the yard grows into it first ([OS-migrate]), so
    /// every loader passes through the same growth.
    fn adopt(&mut self, mut restored: Sim) -> Result<(), SaveError> {
        let content = restored.world.resource::<Content>().0;
        save::yard::grow(&mut restored, content);
        save::self_preservation::migrate(&mut restored.world);
        recipe_actions::migrate_legacy(&mut restored)?;
        self.adopt_current(restored)
    }

    fn adopt_current(&mut self, restored: Sim) -> Result<(), SaveError> {
        self.adopt_restored(restored, true, true)
    }

    fn adopt_current_with_saved_state(&mut self, restored: Sim) -> Result<(), SaveError> {
        self.adopt_restored(restored, false, true)
    }

    fn adopt_restored(
        &mut self,
        restored: Sim,
        infer_legacy_state: bool,
        adopt_legacy_conflicts: bool,
    ) -> Result<(), SaveError> {
        self.adopt_with_activity_policy(
            restored,
            infer_legacy_state,
            adopt_legacy_conflicts,
            true,
            true,
        )
    }

    fn adopt_complete_activity_state(&mut self, restored: Sim) -> Result<(), SaveError> {
        self.adopt_with_activity_policy(restored, false, false, false, true)
    }

    /// Native candidates already carry the company state of their current snapshot.
    fn adopt_native_transaction(&mut self, restored: Sim) -> Result<(), SaveError> {
        self.adopt_with_activity_policy(restored, false, false, true, false)
    }

    fn adopt_with_activity_policy(
        &mut self,
        mut restored: Sim,
        infer_legacy_state: bool,
        adopt_legacy_conflicts: bool,
        infer_legacy_bath: bool,
        seed_company: bool,
    ) -> Result<(), SaveError> {
        rooms::migration::migrate(&mut restored)?;
        let migrated_geometry = !world_geometry::current(&restored.world)
            && !terri_data::is_pre_books_pack(restored.world.resource::<Content>().0);
        // Frozen producer packs remain historical controls. Every historical
        // input adopted into the current content pack receives current geometry.
        if !terri_data::is_pre_books_pack(restored.world.resource::<Content>().0) {
            world_geometry::materialize(&mut restored.world)?;
        }
        player_actions::continue_session(&self.world, &mut restored.world);
        if infer_legacy_state {
            recipe_actions::adopt_legacy_activity(&mut restored.world);
            attendance::migrate_legacy(&mut restored.world);
            let ownership = player_actions::save(&restored.world);
            player_actions::restore(&mut restored.world, ownership)?;
            social_episode::adopt_published_player_requests(&mut restored.world);
            player_actions::adopt_published_social_phases(&mut restored.world);
            player_actions::adopt_legacy_order_phases(&mut restored.world);
            social_episode::requests::migrate_legacy(&mut restored.world);
        }

        if adopt_legacy_conflicts {
            social_conflicts::adopt_legacy(&mut restored.world);
        }
        if migrated_geometry {
            world_geometry::normalize_legacy_occupied_objects(&mut restored.world)?;
            world_geometry::admit_legacy_people(&mut restored.world)?;
            world_geometry::revalidate_routes(&mut restored.world);
        }
        attendance::pin_historical_open_base_pay(&mut restored.world);
        character_draft::ensure_appearance_components(&mut restored.world);
        // The current format already requires a complete current bath continuation.
        if infer_legacy_bath {
            bath::adopt_legacy(&mut restored.world);
        }
        if seed_company {
            company_mood::bootstrap(&mut restored.world);
        }
        // Restoration attaches activity state in stages; seed interpolation from the final snapshot.
        restored.render_rows.clear();
        restored.sync_render_buffer_after_commands();
        restored
            .world
            .resource_mut::<placement::LotEditState>()
            .revision = self
            .world
            .resource::<placement::LotEditState>()
            .revision
            .saturating_add(1);
        build_transaction::carry_adoption(&self.world, &mut restored)?;
        let log_enabled = self
            .world
            .get_resource::<activity_log::ActivityLog>()
            .is_none_or(activity_log::ActivityLog::enabled);
        restored.set_activity_log_enabled(log_enabled);
        *self = restored;
        portals::sync_portals(&mut self.world, &mut self.portals);
        self.portals
            .previous_openness
            .clone_from(&self.portals.openness);
        Ok(())
    }

    /// Loads a historical V1 payload, including reviewed layout migrations.
    /// On any error `self` is untouched.
    pub fn load_snapshot(&mut self, snapshot: terri_core::SaveSnapshotV1) -> Result<(), SaveError> {
        let content = self.world.resource::<Content>().0;
        let active_portals = save::Carried::for_load(&self.world);
        let mut restored = save::restore(snapshot, content, active_portals)?;
        save::sleeping_places::migrate_legacy(&mut restored.world)?;
        // [SK-save]: no envelope before V5 carries practice, so every
        // person is seeded once from their worn capabilities' saved states.
        save::skills::restore(&mut restored.world, content, None)?;
        // [OA-values]: nor values, so every person draws them once.
        save::affinities::restore(&mut restored.world, content, None)?;
        restored.sync_render_buffer_after_commands();
        self.adopt(restored)?;
        Ok(())
    }

    /// Creates a sim with a **1x1 placeholder lot**, so only tile (0, 0)
    /// is walkable.
    ///
    /// Only suitable for worlds that never path: need decay, clock, and
    /// component-level tests. Any world built with `Sim::new` or
    /// `Sim::default` that contains a smart object will have every
    /// `find_path` return `None` on every tick, so agents silently never
    /// go anywhere - no panic, no log, and the sim looks alive because
    /// needs still decay. Use [`Sim::new_with_lot`] whenever agents are
    /// expected to move, or [`Sim::new_from_lot`] to load an authored
    /// lot with its walls and objects.
    pub fn new() -> Self {
        Self::new_with_content(Content(terri_data::pack()))
    }

    /// Choose the catalogue and its RNG seed before creating any world state.
    pub fn new_with_content(content: Content) -> Self {
        let pack = content.0;
        let mut world = World::new();
        world.insert_resource(SimClock::default());
        world.insert_resource(completion_sounds::CompletionSounds::default());
        // Unsaved and unhashed, like the completion sounds: [AL-boundary].
        world.insert_resource(activity_log::ActivityLog::default());
        world.insert_resource(relationship_effects::RelationshipDiagnostics::default());
        world.insert_resource(relationship_dynamics::RelationshipContext::default());
        world.insert_resource(social_company::SocialCompany::default());
        world.insert_resource(social_episode::SocialEpisodes::default());
        world.insert_resource(social_episode::requests::ConversationRequests::default());
        world.register_component::<social_episode::requests::CommittedConversation>();
        world.insert_resource(burnt_meals::BurntMeals::default());
        world.insert_resource(fights::Fights::default());
        world.insert_resource(social_conflicts::State::default());
        world.insert_resource(careers::Careers::default());
        world.insert_resource(attendance::Attendance::default());
        // Bills (issue 298): pristine until a world with a lot counts its
        // first day, and out of the hash until then.
        world.insert_resource(bills::Bills::default());
        // The lingering lift of liked furniture (issue 344): empty until
        // someone stands among things they like, and out of the hash until
        // then.
        world.insert_resource(presence_fade::PresenceFade::default());
        // Remembered topic preferences (issue 359): empty until a chat is
        // remembered, and out of the hash until then. An old save loads
        // with this empty list, so nothing is remembered.
        world.insert_resource(topic_memory::TopicMemory::default());
        // Issue 380: nobody is ill and common illnesses are on.
        world.insert_resource(illness::Illnesses::default());
        world.insert_resource(illness::IllnessDiagnostics::default());
        // Illness slice 2: nobody is kept home and no sick day is settled.
        world.insert_resource(attendance::SickDays::default());
        world.insert_resource(attendance::SickDayDiagnostics::default());
        // Career minigames (issue #397): offers enabled by default with no active offer.
        world.insert_resource(career_minigames::CareerMinigames::default());
        // Previous walker positions (issue 372): presentation only, and out
        // of the hash. An old save loads with this empty, so a corner that
        // was saved before the field existed still uses the next path leg.
        world.insert_resource(walk_steps::WalkSteps::default());
        world.insert_resource(player_actions::PlayerActions::default());
        world.insert_resource(player_actions::ActionDiagnostics::default());
        world.insert_resource(privacy::BoundaryDecisions::default());
        world.insert_resource(terri_core::save::SavedMortality {
            enabled: true,
            ..Default::default()
        });
        // A placeholder lot so Res<TileGrid> never panics. Callers that
        // care about the lot use new_with_lot, which replaces this.
        world.insert_resource(terri_core::TileGrid::new(1, 1));
        world.insert_resource(if terri_data::is_pre_books_pack(pack) {
            terri_core::layout::SavedLayout::default()
        } else {
            terri_core::layout::SavedLayout::EdgeWallsV1 { edges: vec![] }
        });
        world.insert_resource(content);
        world.insert_resource(books::BookLibrary::new(pack.tuning.rng_seed));
        // The simulation PRNG, as a world resource per [D-3]. Randomness
        // must not mean nondeterminism: the golden hashes, replay, the
        // save-file command log and the planned multiplayer all rest on
        // the simulation being bit-reproducible, so every draw comes from
        // here and the seed is content rather than a wall clock.
        //
        // Seeded from the pack, which means from `content/tuning.toml`.
        // A test that installs its own pack must reseed to match - see
        // `test_content::sim_with`, which does.
        world.insert_resource(terri_core::SimRng::from_seed(pack.tuning.rng_seed));
        // The staging area for player input - [D-2]. It has to exist from
        // construction rather than on first use, because `drain_commands`
        // takes it as `ResMut` and a missing resource is a panic on the
        // first tick rather than a command that quietly does nothing.
        world.insert_resource(terri_core::CommandQueue::default());
        world.insert_resource(systems::command::CommandFeedback::default());
        world.insert_resource(placement::LotEditState::default());
        world.insert_resource(beds::BedAssignments::default());
        world.insert_resource(beds::AssignmentFeedback::default());

        // Register components eagerly. This is NOT optional bookkeeping:
        // World::try_query returns None if ANY component in the query is
        // unregistered, including one behind Option<&T>. Task 7's
        // world_hash uses try_query, so without this a world that never
        // spawned a Needs would hash zero rows and the determinism test
        // would pass by comparing two empty hashes - green while testing
        // nothing. Later tasks must add their components here too.
        world.register_component::<terri_core::Position>();
        world.register_component::<terri_core::Agent>();
        world.register_component::<terri_core::Visitor>();
        world.register_component::<terri_core::SelfPreservation>();
        world.register_component::<terri_core::Needs>();
        world.register_component::<terri_core::SmartObject>();
        world.register_component::<terri_core::Reserved>();
        world.register_component::<terri_core::Path>();
        world.register_component::<terri_core::Target>();
        world.register_component::<terri_core::SleepPlace>();
        world.register_component::<terri_core::Eating>();
        world.register_component::<terri_core::Restless>();
        world.register_component::<terri_core::Wander>();
        // M1b Task 4's two. Neither is in `world_hash`'s query today, so
        // an unregistered one would not silently empty the digest the way
        // [L3] describes - but `try_query` is what every determinism test
        // in this file reaches for, and a component missing from this
        // list turns those into panics for a reason that has nothing to
        // do with what they test.
        // `the_components_m1b_added_are_registered_before_any_system_runs`
        // is what fails if either line goes.
        world.register_component::<terri_core::Selected>();
        world.register_component::<terri_core::IntentQueue>();
        // Habituation, and this one IS in `world_hash`'s query, so [L3] bites
        // directly: unregistered, `try_query` returns None and the digest goes
        // empty rather than wrong, which compares equal to another empty digest
        // and passes every determinism test while testing nothing.
        world.register_component::<terri_core::Habituation>();
        // M2c's three. `Personality` sits behind `Option<&Personality>` in
        // three systems' queries, and `try_query` returns None for an
        // unregistered component even behind an Option, so this line is
        // what keeps every determinism test in this file from panicking
        // for an unrelated reason.
        world.register_component::<terri_core::SimId>();
        world.register_component::<terri_core::SimName>();
        world.register_component::<terri_core::Personality>();
        world.register_component::<terri_core::Shyness>();
        world.register_component::<terri_core::Honesty>();
        // M2d's two. `Relationships` is in `world_hash`'s query, so [L3]
        // bites the way it does for Habituation: unregistered, the digest
        // goes EMPTY rather than wrong, and empty compares equal to
        // empty. `Socialising` is not in the digest, but `select_action`
        // filters on it and `try_query` panics tests for unregistered
        // components even behind filters.
        world.register_component::<terri_core::Relationships>();
        world.register_component::<terri_core::Socialising>();
        // Registered for the same reason `Socialising` is: a save restores it
        // into a world that may never have run a conversation, and `try_query`
        // panics on an unregistered component even behind a filter.
        world.register_component::<terri_core::ConversationVoice>();
        // M2e's two. `Satisfaction` is in `world_hash`'s query, so [L3]
        // bites exactly as it does for Habituation and Relationships:
        // unregistered, the digest goes EMPTY rather than wrong.
        // Creator hobby edits are hashed as deviations from authored household values.
        world.register_component::<terri_core::Satisfaction>();
        world.register_component::<terri_core::Hobbies>();
        // The exhaustion counter. Registered for [L3]'s reason like the
        // rest: `select_action` reads it behind an `Option`, and an
        // unregistered component makes `try_query` panic in tests rather
        // than reporting absence.
        world.register_component::<terri_core::SleepPressure>();
        // M2e PR 2's two. `Traits` is in `world_hash`'s query - [L3]'s
        // empty-digest trap, the standing reason. `Fumbled` is not (the
        // same transient-action class as Eating), but tests reach it
        // through `try_query`.
        world.register_component::<terri_core::Traits>();
        world.register_component::<terri_core::Fumbled>();
        // [SK-model]: `traits_of` and `skills_of` read practice through
        // `try_query`, which needs the component registered to report
        // absence rather than no query at all.
        world.register_component::<terri_core::Skills>();
        // A-11's facing carrier. In `sync_render_buffer`'s query (a
        // plain `World::query`, which self-registers) rather than the
        // digest's `try_query`, so this line is for the determinism
        // tests' benefit, like Selected and IntentQueue above.
        world.register_component::<terri_core::SpriteVariant>();
        world.register_component::<terri_core::ObjectFacing>();
        // Object-local sockets are presentation-only, but tests use
        // `try_query` to prove their spawn and restore boundaries. Registering
        // the carrier here makes an absent component mean "no sockets" rather
        // than "this world has never heard of sockets".
        world.register_component::<ResolvedActionSockets>();
        world.register_component::<ForegroundSprite>();
        // M2e PR 3's three. `AtWork` is in `world_hash`'s query - [L3]'s
        // empty-digest trap, the standing reason. `Career` and
        // `Commuting` are not (spawn-time content and transient action
        // state respectively), but tests reach both through `try_query`.
        world.register_component::<terri_core::Career>();
        world.register_component::<terri_core::Commuting>();
        world.register_component::<terri_core::AtWork>();
        // M2f's two. Both in `world_hash`'s query - [L3]'s empty-digest
        // trap, the standing reason: the chain's program counter is
        // the resume state, and the carried item is what the counter
        // is about.
        world.register_component::<terri_core::ChainState>();
        world.register_component::<terri_core::Carrying>();
        // Not hashed (the Eating class), but tests reach it through
        // `try_query`.
        world.register_component::<terri_core::StepWork>();
        world.register_component::<terri_core::StepWorkTotal>();
        // The household's money - [E4]. From construction like the
        // SimId allocator, so a save file can restore it before any
        // shift completes.
        world.insert_resource(terri_core::Funds::default());
        // The identity counter - [H1]. From construction rather than on
        // first spawn, so a save file can restore it before any sim exists.
        world.insert_resource(terri_core::SimIdAllocator::default());

        let mut schedule = Schedule::default();
        // M0 runs single-threaded on purpose. Parallelism is [A9]/[D4]
        // and requires the commutativity rule; keeping it off now makes
        // determinism trivially safe.
        schedule.set_executor_kind(ExecutorKind::SingleThreaded);
        // Order matches the tick pipeline in ARCHITECTURE.md [D5],
        // reduced to the systems M0 needs.
        schedule.add_systems(
            (
                // **First, before anything else in the tick** - [D-2].
                // Player input is asynchronous and lands in a staging
                // queue; this is the full tick's command boundary. The
                // paused schedule below runs the same system alone, which
                // keeps a recorded command log replaying to the same world.
                //
                // Before `serve_intents` specifically, because an intent
                // pushed here has to be servable on the same tick: a
                // click that took a tick to have any effect would leave
                // the sim choosing for itself in the meantime, and at 10
                // ticks a second the player would see the sim start
                // walking somewhere else first.
                // `a_use_object_command_is_served_on_the_tick_it_arrives`
                // is what fails if this line moves.
                systems::command::drain_commands,
                (mortality::cleanup, waiting::clear, beds::automatic::assign).chain(),
                // A new day is counted, and a month's bills issued, right
                // after the clock and before anything this tick counts a use
                // or a trip, so a use on a month's first tick belongs to the
                // new month ([WB-usage]).
                // Illness recoveries and the daily origin roll, directly
                // after the clock so they read this minute and the stream as
                // it stands when the minute begins, and after the command
                // drain so a setting change governs this minute's roll.
                // Before every mood read in the minute.
                (advance_clock, bills::begin_day, illness::tick).chain(),
                systems::needs::decay_needs,
                // Immediately after decay, because it reads the energy
                // decay just produced. Before selection, because
                // selection is what spends the pressure it accumulates -
                // a sim must be able to act on this tick's exhaustion on
                // this tick rather than one later.
                systems::circadian::accumulate_sleep_pressure,
                // A shift start IS a command, issued by the clock - the
                // same preemption a player click gets - so it sits
                // where commands become state: before `serve_intents`
                // and `select_action`, which both skip a commuting or
                // working sim outright. After `advance_clock`, because
                // the day clock it reads must be THIS tick's.
                (
                    // A moodlet whose tick has passed is gone before any
                    // mood read this tick; the list is tiny.
                    burnt_meals::expire,
                    fights::expire,
                    // The weekly review and the job search, before the
                    // shift start so a person hired or moved today leaves
                    // for the job they now hold.
                    careers::tick,
                    reading::reconcile,
                    card_games::maintain,
                    gatherings::maintain_diners,
                    social_episode::maintain,
                    systems::career::start_shift,
                    media::maintain,
                    social_company::refresh,
                )
                    .chain(),
                // Strictly before selection, because a player-issued
                // intent overrides autonomy rather than competing with
                // it - [D-3]. Running it first means the object is
                // already `Reserved` and the agent already has a
                // `Target` by the time `select_action` looks, so no
                // other agent can be handed the thing the player just
                // asked for.
                //
                // It also sees agents that are mid-walk or mid-meal,
                // which `select_action` deliberately does not, because
                // an intent PREEMPTS a running interaction. See that
                // function's docs for why that is the choice.
                (
                    reading::prepare,
                    systems::action::serve_intents,
                    social_episode::requests::before_choices,
                    crate::relationship_effects::reset,
                    domestic::tick,
                    targeted_cleanup::tick,
                    chores::tick,
                    // After the board has settled today's duties and before
                    // selection, so a fight it starts is an order selection
                    // sees on the next tick, served as a player's would be.
                    social_conflicts::tick,
                    fights::provoke,
                    social_company::refresh,
                    relationship_dynamics::refresh_profiles,
                    systems::interpersonal::prepare,
                    // Directly before selection: a housemate between
                    // activities with no need critical walks to a book left
                    // on the floor first, and selection then leaves the walk
                    // alone as it leaves a stroll ([LB-floor]). No random
                    // draw, and nothing happens with no book on the floor.
                    (
                        reading::floor::claim,
                        gatherings::maybe_start_autonomous,
                        card_games::maybe_start_autonomous,
                        systems::action::select_action,
                    )
                        .chain(),
                )
                    .chain(),
                // Directly after selection, so a chain chosen this
                // tick (or resumed after an interruption) gets its
                // station walk on the same tick a chosen fridge gets
                // its path - and there is exactly ONE targeting code
                // path for chains, this system ([K4]).
                (dining::advance, systems::chain::advance_chains).chain(),
                // Strictly after selection and strictly before movement,
                // and both halves matter. After, because it reads the
                // `Restless` marker selection has just written, so a sim
                // that found something worth doing this tick never gets
                // as far as considering a stroll. Before, because a
                // wander path is then walked on the tick it is chosen,
                // exactly like a path to an object - a wander that had
                // to wait a tick would read as a hesitation.
                systems::idle::wander,
                (
                    social_company::refresh,
                    privacy::route,
                    systems::interpersonal::refresh_routes,
                    social_episode::requests::before_movement,
                    pool::prepare,
                    hobby_mood::prune_inactive,
                    systems::movement::follow_path,
                    social_episode::begin_topics,
                    social_company::extend_episodes,
                    systems::interpersonal::apply,
                    relationship_dynamics::tick,
                    // Directly after ordinary company, in the same pass:
                    // a person bothered by another's use loses feeling
                    // toward the user once per tick ([OA-use]).
                    affinity::bother,
                )
                    .chain(),
                // Directly after movement, because arrival at the door
                // is a fact `follow_path` establishes (an exhausted
                // target-less path is removed there - the wander shape,
                // reused). Handles clock-in, the countdown, and the
                // paid return.
                systems::career::commute_and_work,
                // Immediately after the paid return, so pay a shift settles
                // this tick is in Funds before the bills look, and before any
                // command next tick can spend money a bill is owed
                // ([WB-paying] in docs/specs/2026-10-18-wages-and-bills.md).
                bills::pay_due,
                (
                    // Before the journeys tick, so a housemate who reached
                    // a floor book this tick picks it up and the return's
                    // first step runs as any return's does ([LB-floor]).
                    reading::floor::pick_up_arrivals,
                    reading::tick,
                    card_games::maintain,
                    card_games::tick,
                    gatherings::tick,
                    career_minigames::tick,
                    domestic::gather_diners,
                    social_company::tick_meals,
                    need_interactions::tick,
                    pool::tick,
                    bath::begin,
                    systems::interact::tick_interactions,
                    bath::maintain,
                )
                    .chain(),
                // Beside tick_interactions because it is the same job
                // for chain steps: run the clock at the station, and
                // pay - whole, terminal-only - when the last one ends.
                systems::chain::tick_chain_steps,
                // Beside `tick_interactions` because it is the same job
                // for conversations: deliver per tick, complete, release
                // the reservation. After `follow_path` so a conversation
                // begins delivering on the tick after arrival, exactly
                // as a meal does.
                (systems::social::tick_social, social_episode::maintain).chain(),
                // Decay after completion rewards and before the later mood
                // projection. Mood-derived satisfaction reads both repetition
                // and relationship state, so those values must already be current.
                systems::habituation::decay_habituation,
                systems::social::decay_relationships,
                // Neglect uses the current Needs before mood adds its separate
                // contribution to Satisfaction. The hobby PAYOUT is not
                // here - completions pay inside tick_interactions and
                // tick_social, where the completion-only rule already
                // lives.
                systems::satisfaction::bleed_neglect,
                // After movement and the deaths of this tick, before mood
                // adds its contribution: whoever stands among liked
                // furniture now has the lift recorded, and a fade that has
                // ended is dropped (issue 344).
                // Remembered topic preferences that have faded to nothing
                // are dropped here too (issue 359).
                (
                    mortality::tick,
                    chores::prune,
                    presence_fade::refresh_all,
                    topic_memory::expire,
                )
                    .chain(),
                // Sample the minute's settled needs before recording their
                // mood contribution to satisfaction.
                (
                    need_mood::accrue,
                    hobby_mood::prune,
                    company_mood::accrue,
                    mood::accrue_satisfaction,
                    // Directly after mood's contribution, so the limit of
                    // 100 cannot absorb an illness's loss (issue 380).
                    illness::mood::bleed_satisfaction,
                    privacy::maintain,
                )
                    .chain(),
            )
                .chain(),
        );

        // Pausing stops full simulation ticks, but it must not freeze player
        // input. This schedule applies the same deterministic command drain
        // without advancing the clock, decaying needs, or running autonomy.
        // It is separate from the full schedule because Bevy owns each
        // system instance from initialisation onward.
        let mut command_schedule = Schedule::default();
        command_schedule.set_executor_kind(ExecutorKind::SingleThreaded);
        command_schedule.add_systems(systems::command::drain_commands);

        if !terri_data::is_pre_books_pack(pack) {
            rooms::initialize(&mut world).expect("empty current lot has valid rooms");
            world_geometry::blank(&mut world);
        }
        Self {
            world,
            schedule,
            command_schedule,
            render: render_buffer::RenderBuffer::default(),
            portals: portals::PortalBuffer::default(),
            socket_projected_entities: std::collections::HashSet::new(),
            render_rows: Vec::new(),
        }
    }

    /// Creates a sim with an empty walkable lot of the given size.
    pub fn new_with_lot(width: usize, height: usize) -> Self {
        Self::new_with_lot_and_content(width, height, Content(terri_data::pack()))
    }

    pub fn new_with_lot_and_content(width: usize, height: usize, content: Content) -> Self {
        let mut sim = Self::new_with_content(content);
        sim.world
            .insert_resource(terri_core::TileGrid::new(width, height));
        if !terri_data::is_pre_books_pack(content.0) {
            rooms::initialize(sim.world_mut()).expect("empty current lot has valid rooms");
            world_geometry::blank(sim.world_mut());
        }
        sim
    }

    /// Creates a sim holding a compiled lot: the grid sized to it, its
    /// walls **and every placed object's footprint** marked unwalkable, and
    /// every placed object spawned.
    ///
    /// This is what makes `content/lot.toml` reach the game. Everything
    /// it reads is post-validation, so nothing here re-checks it:
    /// `terri-data`'s `compile` rejects a wall or a placement outside the
    /// lot, a footprint that leaves it or crosses a wall, two footprints
    /// that overlap, and an object nothing can walk up to; and `build.rs`
    /// runs that validation over the shipped content at build time, so a
    /// pack that exists cannot hold any of them. That is what lets
    /// `set_blocked` be called without a bounds test - it asserts, and an
    /// assertion firing here would mean the content gate had been removed
    /// rather than that this function needs a guard.
    ///
    /// **Footprint tiles are blocked rather than merely used for adjacency**,
    /// which is [F3]. Leaving them walkable would be cheaper and would leave
    /// sims pathing straight through the furniture, which is the defect
    /// footprints exist to fix wearing a different hat; blocking them is
    /// also what makes "two objects cannot overlap" enforceable at all. The
    /// risk it creates - an object in a doorway sealing a room - is what
    /// [F5]'s reachability rule exists to catch, and it catches it at build
    /// time rather than here.
    ///
    /// **`objects` is needed because a footprint is a property of the object
    /// DEFINITION, not of the placement.** A placement carries an
    /// `ObjectDefId`, so the extent has to be looked up; the alternative -
    /// copying each footprint into `CompiledPlacement` - would put the same
    /// fact in the pack twice with nothing to disambiguate the copies.
    ///
    /// Both are passed in rather than read from `terri_data::pack()` so a
    /// test can build them, for the same reason [`Content`] is a resource
    /// rather than a direct call into the content crate.
    pub fn new_from_lot(
        lot: &terri_data::CompiledLot,
        objects: &[terri_data::CompiledObject],
    ) -> Self {
        Self::place_initial_lot(Self::new(), lot, objects, true)
    }

    pub fn new_from_lot_and_content(lot: &terri_data::CompiledLot, content: Content) -> Self {
        let objects = &content.0.objects;
        Self::place_initial_lot(Self::new_with_content(content), lot, objects, true)
    }

    #[cfg(test)]
    pub(crate) fn new_from_historical_lot(
        lot: &terri_data::CompiledLot,
        objects: &[terri_data::CompiledObject],
    ) -> Self {
        Self::place_initial_lot(Self::new(), lot, objects, false)
    }
    #[cfg(test)]
    pub(crate) fn new_from_historical_lot_and_content(
        lot: &terri_data::CompiledLot,
        content: Content,
    ) -> Self {
        Self::place_initial_lot(
            Self::new_with_content(content),
            lot,
            &content.0.objects,
            false,
        )
    }

    fn place_initial_lot(
        mut sim: Self,
        lot: &terri_data::CompiledLot,
        objects: &[terri_data::CompiledObject],
        materialize: bool,
    ) -> Self {
        sim.world.remove_resource::<world_geometry::WorldSurfaces>();
        let mut grid = terri_core::TileGrid::new(lot.width as usize, lot.height as usize);
        for &(x, y) in &lot.walls {
            grid.set_blocked(x as usize, y as usize, true);
        }

        let layout = if lot.wall_edges.is_empty() {
            terri_core::layout::SavedLayout::LegacyCells {
                walls: lot.walls.clone(),
            }
        } else {
            for edge in &lot.wall_edges {
                if !edge.doorway {
                    let [from, to] = edge.cells();
                    grid.set_edge_blocked(from, to, true);
                }
            }
            terri_core::layout::SavedLayout::EdgeWallsV1 {
                edges: lot.wall_edges.clone(),
            }
        };
        sim.world.insert_resource(layout);

        for placement in &lot.placements {
            // The tile the object stands in is the tile its coordinates fall
            // in, which for a non-negative `f32` is the truncating cast. Same
            // rule `compile_lot` applies when it validates the rectangle, so
            // the tiles blocked here are exactly the tiles it checked.
            let (tile_x, tile_y) = (placement.x as u32, placement.y as u32);
            let footprint = objects[placement.object.0 as usize].footprint_at(placement.facing);
            for y in tile_y..tile_y + footprint.depth {
                for x in tile_x..tile_x + footprint.width {
                    grid.set_blocked(x as usize, y as usize, true);
                }
            }
        }
        sim.world.insert_resource(grid);
        // The content lot stands at the grid's origin until land is bought
        // west or north of it (land expansion, issue 254).
        if (lot.width, lot.height)
            == (
                sim.world.resource::<Content>().0.lot.width,
                sim.world.resource::<Content>().0.lot.height,
            )
        {
            sim.world.insert_resource(LotFrame::default());
        }

        for placement in &lot.placements {
            let origin = terri_core::Position {
                x: placement.x,
                y: placement.y,
            };
            let entity = sim
                .world
                .spawn((origin, terri_core::SmartObject(placement.object)))
                .id();
            apply_object_placement(
                &mut sim.world,
                entity,
                &objects[placement.object.0 as usize],
                origin,
                placement.facing,
            );
        }

        if !terri_data::is_pre_books_pack(sim.world.resource::<Content>().0) {
            rooms::initialize(sim.world_mut()).expect("authored current lot has valid rooms");
            if materialize {
                world_geometry::materialize(sim.world_mut())
                    .expect("authored geometry can be materialized");
            }
        }
        sim
    }

    /// Creates a person on validated floor with stable identity and random instinct.
    /// The public browser boundary validates coordinates before calling this seam.
    pub fn spawn_agent(&mut self, position: terri_core::Position, hunger: f32) -> Entity {
        let instinct = creation_instinct::sample_for_world(&mut self.world);
        let id = self
            .world
            .resource_mut::<terri_core::SimIdAllocator>()
            .issue();
        self.world
            .spawn((
                terri_core::Agent,
                id,
                position,
                terri_core::Needs::with(terri_core::NeedId::Hunger, hunger),
                terri_core::SelfPreservation(instinct),
                terri_core::Skills::default(),
            ))
            .id()
    }

    /// Spawns one runtime object at its definition's base direction.
    ///
    /// The public WASM object-spawn path delegates here so it cannot create a
    /// usable reading chair whose action position disappeared at the crate
    /// boundary. This deliberately does not alter grid occupancy, matching the
    /// existing dynamic-spawn behavior exactly.
    pub fn spawn_object(
        &mut self,
        position: terri_core::Position,
        object: terri_data::ObjectDefId,
    ) -> Entity {
        let content = self.world.resource::<Content>().0;
        let definition = content.object(object);
        let entity = self
            .world
            .spawn((position, terri_core::SmartObject(object)))
            .id();
        apply_object_placement(
            &mut self.world,
            entity,
            definition,
            position,
            definition.base_facing,
        );
        entity
    }

    /// The lot the game ships, compiled from `content/lot.toml`, with the
    /// household from `content/household.toml` living in it.
    ///
    /// A convenience over [`Sim::new_from_lot`] for callers that do not
    /// depend on `terri-data` themselves. `terri-wasm` is the one that
    /// matters: it is the boundary crate, and keeping the content crate
    /// out of its manifest keeps its dependency list as small as the [D1]
    /// purity rule can make it.
    pub fn new_from_shipped_lot() -> Self {
        Self::new_from_shipped_lot_with_seed(terri_data::pack().tuning.rng_seed)
    }

    /// Seeds household draws before any person is created.
    pub fn new_from_shipped_lot_with_seed(seed: u64) -> Self {
        Self::new_household_with_content(Content(terri_data::pack()), seed)
    }

    /// Initialize the chosen era's lot, seed, portals and people in that order.
    pub fn new_household_with_content(content: Content, seed: u64) -> Self {
        let pack = content.0;
        let mut sim = Self::new_from_lot_and_content(&pack.lot, content);
        sim.world
            .insert_resource(terri_core::SimRng::from_seed(seed));
        sim.world.insert_resource(books::BookLibrary::new(seed));
        sim.world
            .insert_resource(portals::ActivePortals::from_content(pack));
        sim.spawn_household(&pack.personalities, &pack.household, &pack.traits);
        // A new household starts with its content's starting funds, enough
        // for the first month's bills ([WB-rulings] ruling 18); historical
        // content starts with nothing, as those households did.
        sim.world
            .insert_resource(terri_core::Funds(pack.bills.starting_funds_cents));
        if pack.reading.is_some()
            && books::MIGRATION_STARTER_TITLES[..3]
                .iter()
                .all(|id| pack.books.iter().any(|title| title.id == *id))
        {
            let mut library = sim.world.resource::<books::BookLibrary>().clone();
            books::with_book_world(&sim.world, |context| {
                library.grant_new_household_starters(context)
            })
            .expect("fresh current household has a valid starter catalogue");
            sim.world.insert_resource(library);
        }
        if !terri_data::is_pre_books_pack(pack) {
            rooms::initialize(sim.world_mut()).expect("authored household has valid rooms");
        }
        sim
    }

    /// The shipped household in its house as it stood before the yard
    /// ([OS-grow]): the lot cut back to the house, without the walls on the
    /// house's outside lines, which were then the lot's edge. Every save made
    /// before the yard was made on this lot.
    #[cfg(test)]
    pub(crate) fn new_from_pre_yard_lot() -> Self {
        Self::new_from_pre_yard_lot_with_content(Content(terri_data::pack()))
    }

    #[cfg(test)]
    pub(crate) fn new_from_pre_yard_lot_with_content(content: Content) -> Self {
        let pack = content.0;
        let (width, height) = pack.lot.house;
        let lot = terri_data::CompiledLot {
            width,
            height,
            wall_edges: pack
                .lot
                .wall_edges
                .iter()
                .filter(|edge| edge.in_bounds(width, height))
                .copied()
                .collect(),
            ..test_content::historical_lot(pack)
        };
        let mut sim = Self::new_from_historical_lot_and_content(&lot, content);
        sim.world
            .insert_resource(portals::ActivePortals::from_content(pack));
        sim.spawn_household(&pack.personalities, &pack.household, &pack.traits);
        sim
    }

    /// Spawns the authored household - [H2] - in declaration order, which
    /// is what fixes each member's [`terri_core::SimId`]: the first sim in
    /// the file is SimId 0, for as long as nobody is born or dies before
    /// load finishes.
    ///
    /// Separate from [`Sim::new_from_lot`] rather than folded into it, so
    /// the lot-geometry tests stay statements about geometry and a test
    /// can put ANY household on any lot. Everything read here is
    /// post-validation: `compile` has already rejected a member whose
    /// archetype does not resolve, whose spawn tile is blocked or sealed
    /// off, or whose starting needs leave `[0, 100]` - which is what
    /// makes the `personalities[..]` index below unable to panic on a
    /// pack that exists.
    pub fn spawn_household(
        &mut self,
        personalities: &[terri_data::CompiledPersonality],
        household: &[terri_data::CompiledHouseholdMember],
        traits: &[terri_data::CompiledTrait],
    ) {
        for member in household {
            household::spawn_member(
                &mut self.world,
                personalities,
                traits,
                household::Member {
                    name: member.name.clone(),
                    personality: member.personality,
                    position: terri_core::Position {
                        x: member.x,
                        y: member.y,
                    },
                    needs: member.needs,
                    hobbies: member.hobbies.clone(),
                    traits: &member.traits,
                    career: member.career,
                    instinct: None,
                },
            );
        }
    }

    pub fn tick(&mut self) {
        if !self.build_active() {
            player_actions::observe(&mut self.world);
        }
        if build_transaction::needs_atomic_drain(&self.world) {
            self.flush_commands();
            self.world
                .insert_resource(build_transaction::SkipCommandDrain);
        }
        // [AP-undo-model] item 3: no game time passes under an admin
        // session's baseline, as none passes under Build's.
        if self.build_active() || self.admin_active() {
            self.flush_commands();
            return;
        }
        self.clear_completion_sounds();
        self.schedule.run(&mut self.world);
        neglect::refresh(&mut self.world);
        chore_repair::reconcile(&mut self.world);
        social_conflicts::tick(&mut self.world);
        player_actions::observe(&mut self.world);
        activity_log::finish_tick(&mut self.world);
        // Standalone ECS needs explicit update boundaries to retire removal history.
        self.world.clear_trackers();
    }

    /// Applies staged player input without advancing simulation time.
    ///
    /// The browser calls this while paused. Commands still enter through the
    /// same serialized queue and the same drain system as a full tick, so
    /// replay ordering does not acquire a second implementation. Nothing
    /// after command step zero in [D5] runs here.
    pub fn flush_commands(&mut self) {
        self.apply_staged_commands();
        hobby_mood::prune(&mut self.world);
        // Commands can settle events too, so a paused frame ends with the
        // same activity log pass a full tick does.
        activity_log::finish_tick(&mut self.world);
    }

    fn apply_staged_commands(&mut self) {
        if !self.build_active() {
            player_actions::observe(&mut self.world);
        }
        if build_transaction::needs_atomic_drain(&self.world) {
            build_transaction::run_atomic_drain(self);
            bath::maintain(&mut self.world);
            return;
        }
        self.clear_completion_sounds();
        self.command_schedule.run(&mut self.world);
        bath::maintain(&mut self.world);
        if self.build_active()
            || build_transaction::has_error(&self.world)
            || build_transaction::native_batch(&self.world)
        {
            self.world.clear_trackers();
            return;
        }
        seating::maintain(&mut self.world);
        privacy::maintain(&mut self.world);
        media::maintain(&mut self.world);
        social_episode::maintain(&mut self.world);
        neglect::refresh(&mut self.world);
        chore_repair::reconcile(&mut self.world);
        social_conflicts::tick(&mut self.world);
        player_actions::observe(&mut self.world);
        // Paused frames can remove components too; keep the same observation window.
        self.world.clear_trackers();
    }

    /// Moves every staged activity log record into `out`, twelve words
    /// each and oldest first, and returns how many it moved ([AL-bridge]).
    pub fn take_activity_log(&mut self, out: &mut Vec<u32>) -> u32 {
        self.world
            .resource_mut::<activity_log::ActivityLog>()
            .take_into(out)
    }

    /// Moves every staged record into the log's export buffer and returns
    /// how many it moved; [`Sim::activity_log_export`] then reads them. The
    /// wasm bridge's consuming take ([AL-bridge]).
    pub fn take_activity_log_export(&mut self) -> u32 {
        self.world
            .resource_mut::<activity_log::ActivityLog>()
            .take_export()
    }

    /// The records the last [`Sim::take_activity_log_export`] moved.
    pub fn activity_log_export(&self) -> &[u32] {
        self.world
            .resource::<activity_log::ActivityLog>()
            .exported()
    }

    /// The strings a record's `label` and `label2` words index.
    pub fn activity_log_labels(&self) -> &[String] {
        activity_log::labels(self.world.resource::<Content>().0).names()
    }

    /// For each activity log label, the render value of the topic the label
    /// names, or 0 for a label that is not a topic tag ([RT-identity] 4).
    pub fn activity_log_topic_rows(&self) -> &[u32] {
        activity_log::labels(self.world.resource::<Content>().0).topic_rows()
    }

    /// The topic table the shell reads once ([RT-identity] 3): one line per
    /// row in row order, the kind, the icon and the label, tab separated. A
    /// render column value of `n` names line `n - 1`, ignoring the random-fight
    /// bit.
    pub fn conversation_topic_table(&self) -> Vec<String> {
        self.world
            .resource::<Content>()
            .0
            .topics
            .iter()
            .map(|row| format!("{}\t{}\t{}", row.kind.name(), row.icon, row.label))
            .collect()
    }

    /// Records overwritten before anything drained them. Diagnostic only.
    pub fn activity_log_dropped(&self) -> u32 {
        self.world.resource::<activity_log::ActivityLog>().dropped()
    }

    /// Turns the activity log off for the disabled performance baseline. The
    /// choice survives a Load, which otherwise starts an empty log.
    pub fn set_activity_log_enabled(&mut self, on: bool) {
        self.world
            .resource_mut::<activity_log::ActivityLog>()
            .set_enabled(on);
    }

    pub fn activity_log(&self) -> &activity_log::ActivityLog {
        self.world.resource::<activity_log::ActivityLog>()
    }

    pub fn completion_sounds(&self) -> &[u32] {
        &self
            .world
            .resource::<completion_sounds::CompletionSounds>()
            .0
    }

    pub fn clear_completion_sounds(&mut self) {
        self.world
            .resource_mut::<completion_sounds::CompletionSounds>()
            .0
            .clear();
    }

    /// Returns and clears the number of object or social orders refused
    /// because their sim already held `max_queued_intents` orders.
    ///
    /// Enqueue acceptance is deliberately separate: it covers command bytes
    /// and the staging queue, while this result can only be decided after the
    /// simulation resolves the command and applies its ordered batch.
    pub fn take_intent_capacity_rejections(&mut self) -> u32 {
        self.world
            .resource_mut::<systems::command::CommandFeedback>()
            .take_intent_capacity_rejections()
    }

    /// Returns and clears the number of orders dropped from the back of a
    /// full queue to make room for a front-placed order. The dropped order
    /// is whichever was last in line: usually one still waiting, but after
    /// enough front placements the one the sim is carrying out, which the
    /// drain then releases. The new order was accepted; an older one fell
    /// off, and the shell's sentence for that is different from a
    /// refusal's.
    pub fn take_intent_displacements(&mut self) -> u32 {
        self.world
            .resource_mut::<systems::command::CommandFeedback>()
            .take_intent_displacements()
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// Surface, visual setting and stable dish identity for every visible pile.
    pub fn dish_piles(&self) -> Vec<u32> {
        targeted_cleanup::piles(&self.world)
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// One id per compiled voice clip, in the index order the render
    /// buffer's voice columns use.
    ///
    /// Borrowed rather than owned: the pack outlives the simulation, and the
    /// boundary crate is the only caller that needs owned strings.
    pub fn voice_clip_ids(&self) -> Vec<&str> {
        self.world
            .resource::<Content>()
            .0
            .voice_clips
            .iter()
            .map(|clip| clip.id.as_str())
            .collect()
    }

    /// Copies render-relevant state into the struct-of-arrays buffer that
    /// JavaScript views directly. Called once per tick, before the
    /// renderer reads.
    ///
    /// Entities are sorted by index so an entity keeps its slot between
    /// frames. This is load-bearing rather than tidiness: the renderer
    /// interpolates slot `i` of `prev_positions` towards slot `i` of
    /// `positions` and assumes both belong to the same entity. Query
    /// iteration is archetype order, which shifts every time any entity
    /// gains or loses a component, so without the sort entities would
    /// smear across each other's positions whenever an agent started or
    /// stopped eating. `entity_slots_survive_archetype_churn` pins it;
    /// deleting the sort must fail that test.
    pub fn sync_render_buffer(&mut self) {
        self.sync_render_buffer_inner(true);
    }

    /// Refreshes command-visible render metadata without advancing the two
    /// position samples used for interpolation.
    ///
    /// A paused command can change selection or activity, but no movement
    /// system ran. Swapping position frames here would collapse an in-flight
    /// interpolation into a snap even when the command queue was empty.
    pub fn sync_render_buffer_after_commands(&mut self) {
        self.sync_render_buffer_inner(false);
    }

    fn sync_render_buffer_inner(&mut self, advance_interpolation: bool) {
        if advance_interpolation {
            self.portals
                .previous_openness
                .clone_from(&self.portals.openness);
        }
        portals::sync_portals(&mut self.world, &mut self.portals);
        use std::collections::{HashMap, HashSet};

        use terri_core::{Agent, Position, SmartObject};

        let mut previous_socket_projection = std::mem::take(&mut self.socket_projected_entities);
        let discontinuities = std::mem::take(
            &mut self
                .world
                .resource_mut::<placement::LotEditState>()
                .discontinuities,
        );

        if advance_interpolation {
            std::mem::swap(&mut self.render.prev_positions, &mut self.render.positions);
            std::mem::swap(
                &mut self.render.prev_pool_phases,
                &mut self.render.pool_phases,
            );
            std::mem::swap(
                &mut self.render.prev_pool_slots,
                &mut self.render.pool_slots,
            );
            std::mem::swap(
                &mut self.render.prev_pool_elapsed,
                &mut self.render.pool_elapsed,
            );
            std::mem::swap(
                &mut self.render.prev_pool_exit_origins,
                &mut self.render.pool_exit_origins,
            );
            self.render
                .prev_pool_targets
                .clone_from(&self.render.interaction_targets);
            std::mem::swap(&mut self.render.prev_bath_toys, &mut self.render.bath_toys);
            std::mem::swap(
                &mut self.render.prev_bath_elapsed,
                &mut self.render.bath_elapsed,
            );
            self.render
                .prev_bath_targets
                .clone_from(&self.render.interaction_targets);
        }
        self.render.positions.clear();
        self.render.kinds.clear();
        self.render.sim_ids.clear();
        self.render.footprint_widths.clear();
        self.render.footprint_depths.clear();
        self.render.sprites.clear();
        self.render.foreground_sprites.clear();
        self.render.colourways.clear();
        self.render.ids.clear();
        self.render.activities.clear();
        self.render.conversation_topics.clear();
        self.render.conversation_preferences.clear();
        self.render.visual_actions.clear();
        self.render.chore_progress.clear();
        self.render.pool_phases.clear();
        self.render.pool_slots.clear();
        self.render.pool_elapsed.clear();
        self.render.pool_exit_origins.clear();
        self.render.bath_toys.clear();
        self.render.bath_elapsed.clear();
        self.render.interaction_targets.clear();
        self.render.meal_tables.clear();
        self.render.sleeping_beds.clear();
        self.render.sleeping_places.clear();
        self.render.facings.clear();
        self.render.sound_actions.clear();
        self.render.sound_sources.clear();
        self.render.carrying.clear();
        self.render.carried_books.clear();
        self.render.shelf_book_offsets.clear();
        self.render.shelf_book_counts.clear();
        self.render.shelf_book_masks.clear();
        self.render.dropped_book_ids.clear();
        self.render.dropped_book_positions.clear();
        self.render.reading_stages.clear();
        self.render.reading_copies.clear();
        self.render.reading_seats.clear();
        self.render.seated_furniture.clear();
        self.render.seated_places.clear();
        self.render.seated_whole.clear();
        self.render.reading_home_shelves.clear();
        self.render.reading_home_slots.clear();
        self.render.reading_reach_remaining.clear();
        self.render.reading_reach_totals.clear();
        self.render.dirty_dishes.clear();
        self.render.dirty_settings.clear();
        self.render.surface_grime.clear();
        self.render.bin_waste.clear();
        self.render.floor_grime.clear();
        self.render.carried_dishes.clear();
        self.render.meal_portions.clear();
        self.render.voice_firsts.clear();
        self.render.voice_seconds.clear();
        self.render.conversation_owners.clear();
        self.render.conversation_end_lows.clear();
        self.render.conversation_end_highs.clear();

        // Read before the query, because `Content` is a resource and the
        // query below borrows the world. `ContentPack` is behind a
        // &'static so this is a pointer copy, not a clone.
        let content = self.world.resource::<Content>().0;

        // The receiving side of every conversation, collected first: a
        // partner carries only `Reserved`, so "is being talked TO" is a
        // fact about some OTHER entity's `Socialising` and needs its own
        // pass before the per-row loop can answer it.
        let mut partners: HashSet<Entity> = HashSet::new();
        let mut conversation_visuals: HashMap<Entity, (u32, u32)> = HashMap::new();
        // Filled for both participants from the one authoritative record.
        // Their identical instance identity lets the shell deduplicate rows
        // without merging separate conversations or choosing a representative.
        let mut conversation_voices: HashMap<Entity, ConversationAudioProjection> = HashMap::new();
        let tick = self.world.resource::<SimClock>().tick;
        {
            let mut talks = self.world.query::<(Entity, &terri_core::Socialising)>();
            for (initiator, talk) in talks.iter(&self.world) {
                partners.insert(talk.partner);
                // Read before the visual checks below, which skip a
                // conversation whose interaction authors no talk pose. The
                // voice is about the conversation existing, not about how
                // it is drawn, so gating it on the pose would silence a
                // talk that is perfectly real and merely invisible.
                if let Some(voice) = self.world.get::<terri_core::ConversationVoice>(initiator) {
                    let owner = self
                        .world
                        .get::<terri_core::SimId>(initiator)
                        .map_or(render_buffer::NO_SIM_ID, |id| id.0);
                    // The clock rises as remaining ticks fall. Their wrapping
                    // sum stays fixed for this instance without saved state or
                    // another random draw; two words preserve all 64 bits in JS.
                    let end = if owner == render_buffer::NO_SIM_ID {
                        0
                    } else {
                        tick.wrapping_add(u64::from(talk.remaining_ticks))
                    };
                    let projection = ConversationAudioProjection {
                        first: voice.first,
                        second: voice.second,
                        owner,
                        end_low: end as u32,
                        end_high: (end >> 32) as u32,
                    };
                    conversation_voices.insert(initiator, projection);
                    conversation_voices.insert(talk.partner, projection);
                }
                let Some(interaction) = content.social.get(talk.interaction as usize) else {
                    continue;
                };
                if !is_authored_talk_visual(interaction)
                    || self.world.get::<Agent>(initiator).is_none()
                    || self.world.get::<Agent>(talk.partner).is_none()
                {
                    continue;
                }
                let Some(initiator_position) = self.world.get::<Position>(initiator) else {
                    continue;
                };
                let Some(partner_position) = self.world.get::<Position>(talk.partner) else {
                    continue;
                };
                let initiator_facing = facing_toward(
                    initiator,
                    initiator_position,
                    talk.partner,
                    partner_position,
                );
                conversation_visuals
                    .entry(initiator)
                    .or_insert((render_buffer::visual_action::TALK, initiator_facing));
                conversation_visuals.entry(talk.partner).or_insert((
                    render_buffer::visual_action::TALK,
                    opposite_facing(initiator_facing),
                ));
            }
        }

        // World::query (not try_query) registers components on demand and
        // cannot fail, so there is no Option to handle here. It returns an
        // owned QueryState, which ends the &mut borrow immediately and
        // leaves self.render free to write below.
        #[allow(clippy::type_complexity)]
        let mut state = self.world.query::<(
            Entity,
            &Position,
            Has<Agent>,
            Option<&SmartObject>,
            Option<&terri_core::SpriteVariant>,
            Option<&ForegroundSprite>,
            Option<&terri_core::Eating>,
            Option<&terri_core::Socialising>,
            Option<&terri_core::ChainState>,
            Option<&terri_core::StepWork>,
            Option<&terri_core::Target>,
            Option<&terri_core::Path>,
            Has<terri_core::Reserved>,
            Has<terri_core::AtWork>,
            Option<&terri_core::Carrying>,
        )>();
        let mut rows: Vec<RenderRow> = Vec::new();
        for (
            entity,
            pos,
            is_agent,
            object,
            variant,
            foreground_sprite,
            eating,
            talking,
            chain_state,
            step_work,
            target,
            path,
            reserved,
            at_work,
            carrying,
        ) in state.iter(&self.world)
        {
            let sim_id = self.world.get::<terri_core::SimId>(entity);
            let kind = if is_agent { 0 } else { 1 };
            // An entity that is neither an agent nor a smart object has
            // no sprite of its own; the sim's is the only sensible
            // stand-in, and nothing in M1b spawns one. `world_hash`'s
            // bystander fixture is the only thing that ever has.
            //
            // A `SpriteVariant` outranks the definition's sprite: it is
            // the compile-resolved facing this particular placement was
            // authored with.
            let sprite = variant.map_or_else(
                || object.map_or(content.sim_sprite, |placed| content.object(placed.0).sprite),
                |v| v.0,
            );
            // **An object's ROW is centred on its rectangle; its Position
            // component stays on the origin tile.** The renderer anchors
            // every sprite to the projected position it is handed, and
            // it knows nothing about footprints - so a 2x2 bed anchored
            // to its origin tile was drawn one full tile-row north-west
            // of the ground it owns, painting 84% of the spine wall's
            // panel and reading as a bed through a wall, while the
            // dining table never covered its own second tile and its
            // east chair read as orphaned ([A-11]). The rectangle's
            // centre is a fact this crate owns and the shell cannot see,
            // so it is applied here, at the one place rows are written.
            //
            // Display-only by construction: `world_hash` digests the
            // Position COMPONENT, scoring and pathing read the component
            // and the footprint, and none of them read this buffer. The
            // shift also moves the pick box in the shell, which is the
            // point - the drawn sprite and the clickable area move
            // together.
            let (x, y, footprint_width, footprint_depth) = match object {
                Some(placed) => {
                    let footprint = placed_footprint(
                        content,
                        placed.0,
                        self.world.get::<terri_core::ObjectFacing>(entity),
                    );
                    (
                        pos.x + (footprint.width as f32 - 1.0) * 0.5,
                        pos.y + (footprint.depth as f32 - 1.0) * 0.5,
                        footprint.width,
                        footprint.depth,
                    )
                }
                None => (pos.x, pos.y, 1, 1),
            };
            // What this row is DOING, for the [A-11] indicator bubbles.
            // Precedence mirrors the trace's motion classifier and for
            // its reasons: a conversation's partner still carries
            // `Reserved`, so talking is tested before waiting; and an
            // eating sim keeps whatever `Wander` marker it had, so
            // interaction states come before movement ones. Sleeping is
            // told apart from eating by the interaction's `sleep` TAG -
            // `systems::circadian::is_asleep`, the same rule `decay_needs`
            // slows the needs by, so a sim wearing a Zzz is exactly a sim
            // whose hunger is slowed.
            //
            // That used to be an inference: whether the biggest positive
            // advert was energy. True of a bed, and equally true of a
            // coffee machine - so the first espresso in the catalogue
            // would have drawn a Zzz. Objects already declare tags, so
            // the answer was authored all along.
            // AT_WORK outranks everything: the row RIDES, flagged, so
            // every later entity keeps its interpolation slot (removing
            // the row would shift the slots after it and smear one
            // frame at every departure and return), and the shell skips
            // drawing it - gone is gone, at the draw call rather than
            // in the buffer ([E4]).
            let socially_active = talking.is_some() || partners.contains(&entity);
            let eating_visual = if is_agent && !socially_active && !at_work {
                authored_eating_visual(
                    content,
                    &self.world,
                    entity,
                    pos,
                    eating,
                    chain_state,
                    step_work,
                    target,
                )
            } else {
                None
            };
            let chore_visual = if is_agent && !socially_active && !at_work {
                chores::presentation::projection(&self.world, entity)
            } else {
                None
            };
            let fetch_visual = if is_agent && !socially_active && !at_work {
                fetch_projection(&self.world, entity)
            } else {
                None
            };
            let station_visual = if is_agent && !socially_active && !at_work {
                reading::projection(&self.world, entity)
                    .or_else(|| chore_visual.map(|p| p.0))
                    .or_else(|| dining::projection(&self.world, entity))
                    .or_else(|| media::projection(&self.world, entity))
                    .or_else(|| seating::ordinary_projection(&self.world, entity))
                    .or_else(|| card_games::projection(&self.world, entity))
                    .or_else(|| gatherings::seated_projection(&self.world, entity))
                    .or_else(|| cooking_projection(&self.world, entity))
                    .or_else(|| fetch_visual.map(|(projection, _)| projection))
            } else {
                None
            };
            let socket_action_visual = if is_agent && !socially_active && !at_work {
                authored_socket_action_visual(content, &self.world, eating, step_work, target)
            } else {
                None
            };
            let object_facing_visual = if is_agent && !socially_active && !at_work {
                authored_object_facing_visual(
                    content,
                    &self.world,
                    entity,
                    pos,
                    eating,
                    step_work,
                    target,
                )
            } else {
                None
            };
            let sound_projection = if is_agent && !socially_active && !at_work {
                authored_object_sound(
                    content,
                    &self.world,
                    entity,
                    eating,
                    chain_state,
                    step_work,
                    target,
                )
            } else {
                None
            };
            // Conversation and eating keep their established precedence.
            // A socket changes position only when its exact authored action
            // wins the presentation choice; malformed overlapping state must
            // not drag a talking or eating body onto furniture.
            let (visual_action, facing, x, y, socket_projected, authored_activity) =
                if let Some((action, direction)) = conversation_visuals.get(&entity).copied() {
                    (
                        action,
                        direction,
                        x,
                        y,
                        false,
                        Some(render_buffer::activity::TALKING),
                    )
                } else if let Some(diner) = station_visual {
                    (
                        diner.visual_action,
                        diner.facing,
                        diner.x,
                        diner.y,
                        true,
                        Some(diner.activity),
                    )
                } else if let Some((action, direction)) = (is_agent && !socially_active && !at_work)
                    .then(|| gatherings::standing_projection(&self.world, entity))
                    .flatten()
                {
                    (
                        action,
                        direction,
                        x,
                        y,
                        false,
                        Some(render_buffer::activity::EATING),
                    )
                } else if let Some((action, direction)) = eating_visual {
                    (
                        action,
                        direction,
                        x,
                        y,
                        false,
                        (action == render_buffer::visual_action::EAT)
                            .then_some(render_buffer::activity::EATING),
                    )
                } else if let Some(socket_action) = socket_action_visual {
                    (
                        socket_action.visual_action,
                        socket_action.facing,
                        socket_action.x,
                        socket_action.y,
                        true,
                        Some(socket_action.activity),
                    )
                } else if let Some(object_action) = object_facing_visual {
                    (
                        object_action.visual_action,
                        object_action.facing,
                        x,
                        y,
                        false,
                        Some(object_action.activity),
                    )
                } else {
                    (
                        render_buffer::visual_action::NONE,
                        render_buffer::facing::NONE,
                        x,
                        y,
                        false,
                        None,
                    )
                };
            let activity = if !is_agent {
                render_buffer::activity::NONE
            } else if self
                .world
                .get::<world_geometry::WaitingToReturn>(entity)
                .is_some()
            {
                render_buffer::activity::WAITING
            } else if at_work {
                render_buffer::activity::AT_WORK
            } else if socially_active {
                render_buffer::activity::TALKING
            } else if reading::stage_code(&self.world, entity) == 3 {
                render_buffer::activity::READING
            } else if reading::stage_code(&self.world, entity) == 5 {
                render_buffer::activity::WAITING
            } else if eating.is_some() {
                if let Some(activity) = authored_activity.or_else(|| {
                    self::authored_activity(
                        content,
                        &self.world,
                        entity,
                        eating,
                        chain_state,
                        step_work,
                        target,
                    )
                }) {
                    // An exact visual contract owns both the body pose and its
                    // activity label. Tags remain independent authored data,
                    // so a legal overlap must not split those two signals.
                    activity
                } else if eating.is_some_and(|state| eating_interaction_exists(content, state))
                    && systems::circadian::is_asleep(content, eating)
                {
                    render_buffer::activity::SLEEPING
                } else {
                    // `Eating` is the legacy storage component for every
                    // ordinary object interaction. Only exact authored eat
                    // metadata may turn that implementation name into the
                    // player-facing eating activity.
                    render_buffer::activity::USING_OBJECT
                }
            } else if step_work.is_some() {
                authored_activity
                    .or_else(|| {
                        self::authored_activity(
                            content,
                            &self.world,
                            entity,
                            eating,
                            chain_state,
                            step_work,
                            target,
                        )
                    })
                    .unwrap_or(render_buffer::activity::USING_OBJECT)
            } else if let Some(visual) = chore_visual.as_ref() {
                visual.0.activity
            } else if gatherings::is_actively_eating_dinner(&self.world, entity) {
                render_buffer::activity::EATING
            } else if card_games::is_seated(&self.world, entity) {
                render_buffer::activity::PLAYING_CARDS
            } else if path.is_some() {
                render_buffer::activity::WALKING
            } else if reserved
                || (social_episode::requests::status(&self.world, entity).is_some()
                    && self.world.get::<terri_core::Blocked>(entity).is_some())
                || (self.world.get::<terri_core::Blocked>(entity).is_some()
                    && self.world.get::<waiting::WaitingNeeds>(entity).is_some())
            {
                render_buffer::activity::WAITING
            } else {
                render_buffer::activity::NONE
            };
            // Walking body art uses the same append-only action and facing
            // columns as authored interactions, without widening the bridge.
            // It is projected only after the final activity classifier has
            // resolved precedence. The path's next step supplies a direction
            // even when Pause or Load makes both interpolation samples equal.
            let (visual_action, facing) = if activity == render_buffer::activity::WALKING {
                path.and_then(|path| facing_toward_path_step(pos, path))
                    .map_or((visual_action, facing), |direction| {
                        (render_buffer::visual_action::WALK, direction)
                    })
            } else {
                (visual_action, facing)
            };
            let (sound_action, sound_source) = sound_projection.unwrap_or((
                render_buffer::sound_action::NONE,
                render_buffer::NO_SOUND_SOURCE,
            ));
            let crossing = portals::crossing_position(&self.world, entity, Position { x, y });
            let sleeping = (is_agent && !socially_active && !at_work)
                .then(|| beds::sleeping_place(&self.world, entity))
                .flatten();
            rows.push(RenderRow {
                entity,
                index: entity.index_u32(),
                x: crossing.x,
                y: crossing.y,
                kind,
                sim_id: sim_id.map_or(render_buffer::NO_SIM_ID, |id| id.0),
                footprint_width,
                footprint_depth,
                sprite,
                foreground_sprite: foreground_sprite
                    .map_or(render_buffer::NO_FOREGROUND_SPRITE, |sprite| sprite.0),
                colourway: self
                    .world
                    .get::<terri_core::Colourway>(entity)
                    .map_or(0, |colourway| colourway.0),
                activity,
                visual_action,
                chore_progress: chore_visual.map_or_else(
                    || {
                        fetch_visual
                            .filter(|(projection, _)| Some(*projection) == station_visual)
                            .map_or(0, |(_, progress)| progress)
                    },
                    |p| p.1,
                ),
                interaction_target: station_visual
                    .or(socket_action_visual)
                    .filter(|_| socket_projected)
                    .map_or(render_buffer::NO_INTERACTION_TARGET, |projection| {
                        projection.target_entity
                    }),
                meal_table: station_visual
                    .filter(|projection| {
                        socket_projected
                            && matches!(
                                projection.visual_action,
                                render_buffer::visual_action::SEATED_EAT
                                    | render_buffer::visual_action::SIT
                            )
                    })
                    .and_then(|_| {
                        dining::claim(&self.world, entity.index_u32())
                            .map(|diner| diner.station)
                            .or_else(|| card_games::seated_table(&self.world, entity))
                            .or_else(|| gatherings::seated_table(&self.world, entity))
                    })
                    .unwrap_or(render_buffer::NO_INTERACTION_TARGET),
                sleeping_bed: sleeping.map_or(render_buffer::NO_SLEEPING_BED, |place| {
                    place.bed.index_u32()
                }),
                sleeping_place: sleeping.map_or(render_buffer::NO_SLEEPING_PLACE, |place| {
                    u32::from(place.ordinal)
                }),
                facing,
                sound_action,
                sound_source,
                socket_projected,
                carrying: carrying.map_or(render_buffer::NOT_CARRYING, |c| c.0),
                voice_first: conversation_voices
                    .get(&entity)
                    .map_or(render_buffer::NO_VOICE_CLIP, |voice| voice.first),
                voice_second: conversation_voices
                    .get(&entity)
                    .map_or(render_buffer::NO_VOICE_CLIP, |voice| voice.second),
                conversation_owner: conversation_voices
                    .get(&entity)
                    .map_or(render_buffer::NO_SIM_ID, |voice| voice.owner),
                conversation_end_low: conversation_voices
                    .get(&entity)
                    .map_or(0, |voice| voice.end_low),
                conversation_end_high: conversation_voices
                    .get(&entity)
                    .map_or(0, |voice| voice.end_high),
            });
        }
        rows.sort_by_key(|row| row.index);

        // The final path step is consumed before rendering. Its actual last
        // movement still needs a gait until interpolation reaches the endpoint.
        // Socket transitions and edits snap instead and must not imply walking.
        if advance_interpolation {
            for (index, row) in rows.iter_mut().enumerate() {
                if row.activity == render_buffer::activity::WALKING
                    && row.visual_action == render_buffer::visual_action::NONE
                    && self.render_rows.get(index) == Some(&row.entity)
                    && !row.socket_projected
                    && !previous_socket_projection.contains(&row.entity)
                    && !discontinuities.contains(&row.entity)
                {
                    if let Some(previous) = self.render.prev_positions.get(index * 2..index * 2 + 2)
                    {
                        if let Some(direction) =
                            facing_between(previous[0], previous[1], row.x, row.y)
                        {
                            row.visual_action = render_buffer::visual_action::WALK;
                            row.facing = direction;
                        }
                    }
                }
            }
        }

        let domestic_items = domestic::surface_items(&self.world);
        let chore_state = self.world.get_resource::<terri_core::chores::SavedChores>();
        if let Some(state) = chore_state {
            self.render.floor_grime.extend(
                state
                    .floors
                    .iter()
                    .flat_map(|(cell, amount)| [*cell, u32::from(*amount)]),
            );
        }
        let carried_dishes = domestic::carried_dishes(&self.world);
        let carried_books: std::collections::HashMap<_, _> = self
            .world
            .resource::<books::BookLibrary>()
            .state()
            .copies
            .iter()
            .filter_map(|copy| {
                if let terri_core::books::BookLocation::Carried(person) = copy.location {
                    Some((person.0, copy.id.0))
                } else {
                    None
                }
            })
            .collect();
        let mut shelf_ranges = std::collections::HashMap::new();
        let mut dropped: Vec<_> = self
            .world
            .resource::<books::BookLibrary>()
            .state()
            .copies
            .iter()
            .filter_map(|copy| {
                if let terri_core::books::BookLocation::Lot { x, y } = copy.location {
                    Some((copy.id.0, x, y))
                } else {
                    None
                }
            })
            .collect();
        dropped.sort_by_key(|(id, _, _)| *id);
        for (id, x, y) in dropped {
            self.render.dropped_book_ids.push(id);
            self.render.dropped_book_positions.extend([x, y]);
        }
        for row in &rows {
            self.render
                .surface_grime
                .push(chore_state.map_or(0, |s| u32::from(chores::value(&s.surfaces, row.index))));
            self.render
                .bin_waste
                .push(chore_state.map_or(0, |s| u32::from(chores::value(&s.bins, row.index))));
            self.render
                .carried_dishes
                .push(carried_dishes.get(&row.index).copied().unwrap_or(0));
            let surface = domestic_items
                .chunks_exact(3)
                .find(|items| items[0] == row.index);
            self.render
                .dirty_dishes
                .push(surface.map_or(0, |items| items[1]));
            self.render
                .dirty_settings
                .push(dining::setting_counts(&self.world, row.index));
            self.render
                .meal_portions
                .push(surface.map_or(0, |items| items[2]));
            self.render.positions.push(row.x);
            self.render.positions.push(row.y);
            self.render.kinds.push(row.kind);
            self.render.sim_ids.push(row.sim_id);
            self.render.footprint_widths.push(row.footprint_width);
            self.render.footprint_depths.push(row.footprint_depth);
            self.render.sprites.push(row.sprite);
            self.render.foreground_sprites.push(row.foreground_sprite);
            self.render.colourways.push(row.colourway);
            // The row's occupant, carried across so a click on a row can
            // name an entity in a command. See `RenderBuffer::ids` for why
            // the row number will not do.
            self.render.ids.push(row.index);
            let pool = self
                .world
                .get::<pool::PoolEpisode>(row.entity)
                .filter(|episode| episode.phase > 0);
            self.render.activities.push(if pool.is_some() {
                render_buffer::activity::SWIMMING
            } else {
                row.activity
            });
            self.render
                .pool_phases
                .push(pool.map_or(0, |e| u32::from(e.render_phase())));
            self.render.pool_slots.push(
                pool.and_then(pool::PoolEpisode::slot)
                    .map_or(u32::MAX, u32::from),
            );
            self.render.pool_elapsed.push(pool.map_or(0, |e| e.elapsed));
            self.render
                .pool_exit_origins
                .push(pool.map_or(0, |e| e.exit_origin));
            let bath = bath::current(&self.world, row.entity);
            self.render
                .bath_toys
                .push(bath.map_or(0, |episode| u32::from(episode.toy)));
            self.render
                .bath_elapsed
                .push(bath.map_or(0, |episode| episode.elapsed));
            let (topic, preference) = social_episode::bubble(&self.world, row.index);
            self.render.conversation_topics.push(topic);
            self.render.conversation_preferences.push(preference);
            self.render.visual_actions.push(if pool.is_some() {
                render_buffer::visual_action::SWIM
            } else {
                row.visual_action
            });
            let bin_progress = self
                .world
                .get_resource::<terri_core::chores::SavedChores>()
                .and_then(|state| {
                    state.tasks.iter().find(|task| {
                        task.key.kind == terri_core::chores::ChoreKind::Bins
                            && task.key.target == row.index
                    })
                })
                .and_then(|task| dining::entity(&self.world, task.person))
                .and_then(|actor| chores::presentation::projection(&self.world, actor))
                .map_or(0, |p| p.1);
            self.render
                .chore_progress
                .push(row.chore_progress.max(bin_progress));
            self.render
                .interaction_targets
                .push(pool.map_or(row.interaction_target, |e| e.pool.index_u32()));
            self.render.meal_tables.push(row.meal_table);
            self.render.sleeping_beds.push(row.sleeping_bed);
            self.render.sleeping_places.push(row.sleeping_place);
            self.render.facings.push(row.facing);
            self.render.sound_actions.push(row.sound_action);
            self.render.sound_sources.push(row.sound_source);
            self.render.carrying.push(row.carrying);
            let capacity = self
                .world
                .get::<SmartObject>(row.entity)
                .map_or(0, |o| content.object(o.0).shelf_capacity);
            let offset = self.render.shelf_book_masks.len();
            let count = usize::from(capacity).div_ceil(32);
            self.render.shelf_book_offsets.push(offset as u32);
            self.render.shelf_book_counts.push(count as u32);
            self.render.shelf_book_masks.resize(offset + count, 0);
            if count > 0 {
                shelf_ranges.insert(u64::from(row.index), (offset, capacity));
            }

            self.render
                .reading_stages
                .push(reading::stage_code(&self.world, row.entity));
            self.render.reading_copies.push(
                self.world
                    .get::<reading::ReadingJourney>(row.entity)
                    .map_or(u32::MAX, |journey| journey.copy.0),
            );
            self.render.reading_seats.push(
                self.world
                    .get::<reading::ReadingJourney>(row.entity)
                    .and_then(|j| j.seat.as_ref())
                    .map_or(u32::MAX, |(e, _)| e.index_u32()),
            );
            // The winning pose, rather than the lease alone, owns a visible seat.
            let seated = (row.socket_projected
                || (row.activity == render_buffer::activity::LOUNGING
                    && self.world.get::<terri_core::Eating>(row.entity).is_some()
                    && self.world.get::<terri_core::Path>(row.entity).is_none()))
                && matches!(
                    row.activity,
                    render_buffer::activity::SITTING
                        | render_buffer::activity::READING
                        | render_buffer::activity::EATING
                        | render_buffer::activity::WATCHING_TV
                        | render_buffer::activity::LISTENING_RADIO
                        | render_buffer::activity::CORRESPONDENCE
                        | render_buffer::activity::LOUNGING
                );
            let physical = seated
                .then(|| self.world.get::<seating::PhysicalClaim>(row.entity))
                .flatten()
                .filter(|claim| {
                    self.world.get::<terri_core::Target>(row.entity) == Some(&claim.target)
                })
                .and_then(|claim| {
                    seating::ordinal(&self.world, claim).map(|ordinal| (claim, ordinal))
                });
            self.render
                .seated_furniture
                .push(physical.map_or(u32::MAX, |(claim, _)| claim.furniture.index_u32()));
            self.render
                .seated_places
                .push(physical.map_or(u32::MAX, |(_, ordinal)| u32::from(ordinal)));
            self.render
                .seated_whole
                .push(physical.map_or(0, |(claim, _)| u32::from(claim.all)));
            let journey = self.world.get::<reading::ReadingJourney>(row.entity);
            let home = journey.and_then(|journey| {
                self.world
                    .resource::<books::BookLibrary>()
                    .copy(journey.copy)
                    .and_then(|copy| copy.home)
            });
            self.render
                .reading_home_shelves
                .push(home.map_or(u32::MAX, |home| home.shelf.0 as u32));
            self.render
                .reading_home_slots
                .push(home.map_or(u32::MAX, |home| u32::from(home.slot)));
            let reach_total = journey.map_or(0, |journey| {
                content
                    .reading
                    .as_ref()
                    .map_or(0, |tuning| match journey.stage {
                        terri_core::save_v6::ReadingStage::Pickup => tuning.pickup_ticks,
                        terri_core::save_v6::ReadingStage::Shelve => tuning.shelve_ticks,
                        _ => 0,
                    })
            });
            self.render.reading_reach_totals.push(reach_total);
            self.render.reading_reach_remaining.push(
                journey
                    .filter(|_| reach_total > 0)
                    .map_or(0, |journey| journey.reach_remaining),
            );
            self.render.carried_books.push(
                self.world
                    .get::<terri_core::SimId>(row.entity)
                    .and_then(|id| carried_books.get(&id.0).copied())
                    .unwrap_or(u32::MAX),
            );
            self.render.voice_firsts.push(row.voice_first);
            self.render.voice_seconds.push(row.voice_second);
            self.render.conversation_owners.push(row.conversation_owner);
            self.render
                .conversation_end_lows
                .push(row.conversation_end_low);
            self.render
                .conversation_end_highs
                .push(row.conversation_end_high);
        }
        for copy in &self.world.resource::<books::BookLibrary>().state().copies {
            if let terri_core::books::BookLocation::Shelf(home) = copy.location {
                if let Some(&(offset, capacity)) = shelf_ranges.get(&home.shelf.0) {
                    if home.slot < capacity {
                        self.render.shelf_book_masks[offset + usize::from(home.slot) / 32] |=
                            1u32 << (home.slot % 32);
                    }
                }
            }
        }
        self.render.count = rows.len();

        // On the first sync there is no previous frame, and a changed
        // row count invalidates the slot mapping wholesale, so seed prev
        // from the current frame to avoid interpolating from garbage or
        // from another entity's coordinates.
        //
        // An unchanged count does not imply an unchanged entity set: one
        // addition and one removal between the same two syncs, a purchase
        // and a sale in one drain, keep the length while shifting rows, and
        // a row would interpolate from another entity's last position. So
        // the guard compares the rows' entities, which catches every change
        // the length check caught and that one too ([SL-render]).
        let entities: Vec<Entity> = rows.iter().map(|row| row.entity).collect();
        if self.render_rows != entities
            || self.render.prev_positions.len() != self.render.positions.len()
        {
            self.render.prev_positions = self.render.positions.clone();
            self.render
                .prev_pool_phases
                .clone_from(&self.render.pool_phases);
            self.render
                .prev_pool_slots
                .clone_from(&self.render.pool_slots);
            self.render
                .prev_pool_elapsed
                .clone_from(&self.render.pool_elapsed);
            self.render
                .prev_pool_exit_origins
                .clone_from(&self.render.pool_exit_origins);
            self.render
                .prev_pool_targets
                .clone_from(&self.render.interaction_targets);
            self.render
                .prev_bath_toys
                .clone_from(&self.render.bath_toys);
            self.render
                .prev_bath_elapsed
                .clone_from(&self.render.bath_elapsed);
            self.render
                .prev_bath_targets
                .clone_from(&self.render.interaction_targets);
        } else {
            for (slot, row) in rows.iter().enumerate() {
                if previous_socket_projection.contains(&row.entity) != row.socket_projected
                    || discontinuities.contains(&row.entity)
                {
                    let position = slot * 2;
                    self.render.prev_positions[position] = self.render.positions[position];
                    self.render.prev_positions[position + 1] = self.render.positions[position + 1];
                    self.render.prev_pool_phases[slot] = self.render.pool_phases[slot];
                    self.render.prev_pool_slots[slot] = self.render.pool_slots[slot];
                    self.render.prev_pool_elapsed[slot] = self.render.pool_elapsed[slot];
                    self.render.prev_pool_exit_origins[slot] = self.render.pool_exit_origins[slot];
                    self.render.prev_pool_targets[slot] = self.render.interaction_targets[slot];
                    self.render.prev_bath_toys[slot] = self.render.bath_toys[slot];
                    self.render.prev_bath_elapsed[slot] = self.render.bath_elapsed[slot];
                    self.render.prev_bath_targets[slot] = self.render.interaction_targets[slot];
                }
            }
        }
        self.render_rows = entities;
        previous_socket_projection.clear();
        previous_socket_projection.extend(
            rows.iter()
                .filter(|row| row.socket_projected)
                .map(|row| row.entity),
        );
        self.socket_projected_entities = previous_socket_projection;

        // Record the step only when interpolation advances. A load or a
        // pause keeps the restored rows: both samples are equal then, so
        // recording would erase the step the load still needs.
        if advance_interpolation {
            let recorded = walk_steps::record(&self.render);
            self.world
                .insert_resource(walk_steps::WalkSteps { rows: recorded });
        }
        let steps = self.world.resource::<walk_steps::WalkSteps>().rows.clone();
        walk_steps::apply_equal_sample_facing(&mut self.render, &steps, facing_between);
    }

    pub fn render_buffer(&self) -> &render_buffer::RenderBuffer {
        &self.render
    }

    pub fn portal_buffer(&self) -> &portals::PortalBuffer {
        &self.portals
    }

    /// The seven need levels of the entity carrying `index`, or `None`
    /// if nothing live carries it or what does has no `Needs`.
    ///
    /// # Why this takes a raw index and tolerates a bad one
    ///
    /// The caller is the need-bar panel, which reads this every frame for
    /// whichever entity the shell is showing - and the shell only ever
    /// knows a raw `u32`, because JavaScript cannot construct an
    /// `Entity`. So the same two hazards `drain_commands::resolve`
    /// documents apply: the index may be stale, and it may name something
    /// that is not a sim at all. Both answer `None` here rather than
    /// panicking, which is what lets the boundary return an empty array
    /// and the panel draw nothing.
    ///
    /// A scan rather than a lookup, for the same reason `resolve` is one:
    /// `Entities` could answer liveness but not KIND, and at most one live
    /// entity carries any given index, so the answer does not depend on
    /// iteration order.
    ///
    /// **`Needs` is the filter, and that is the kind check.** A smart
    /// object has no `Needs`, so a click that selected the fridge cannot
    /// reach a level here to show.
    ///
    /// This lives in the simulation crate rather than at the boundary
    /// because it is a query over the world, and `terri-wasm` is
    /// forbidden simulation logic. The boundary's job is the `u32`, not
    /// the walk.
    pub fn needs_of(&self, index: u32) -> Option<[f32; terri_core::NEED_COUNT]> {
        let mut state = self.world.try_query::<(Entity, &terri_core::Needs)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, needs)| *needs.as_slice())
    }

    /// The stable identity of the sim carrying `index` - the key the
    /// relationships in [`Sim::relationships_of`] point at. `None` for
    /// objects, stale indices, and bare test agents, the same contract
    /// as every scan here.
    pub fn sim_id_of(&self, index: u32) -> Option<u32> {
        let mut state = self.world.try_query::<(Entity, &terri_core::SimId)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, id)| id.0)
    }

    /// The accumulated satisfaction of the sim carrying `index` - the
    /// [E1] second axis, read by both the debug overlay and the normal HUD.
    /// `None` for objects, stale indices, and bare agents with
    /// no ledger, the same contract as every scan here.
    pub fn satisfaction_of(&self, index: u32) -> Option<f32> {
        let mut state = self
            .world
            .try_query::<(Entity, &terri_core::Satisfaction)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, ledger)| ledger.value())
    }

    /// The household's money in cents - [E4], read by both the debug
    /// overlay and the normal HUD. One number for the lot, not per sim.
    pub fn funds(&self) -> i64 {
        self.world.resource::<terri_core::Funds>().0
    }

    /// The worn traits of the sim carrying `index`, as (pack trait
    /// index, value) pairs in key order - the [E3] overlay read. The value
    /// is a condition's live severity, a disposition's 0, and for a
    /// capability the mastery of the skill with its tag ([SK-hud]); a
    /// capability whose tag no skill carries reports its own state.
    /// `None` for objects, stale indices, and bare agents, the same
    /// contract as every scan here; the shell resolves the indices
    /// against the pack's labels, which it reads once.
    pub fn traits_of(&self, index: u32) -> Option<Vec<(u32, f32)>> {
        let pack = self.world.resource::<Content>().0;
        let mut state = self
            .world
            .try_query::<(Entity, &terri_core::Traits, Option<&terri_core::Skills>)>()?;
        state
            .iter(&self.world)
            .find(|(entity, ..)| entity.index_u32() == index)
            .map(|(_, worn, skills)| {
                worn.entries()
                    .iter()
                    .map(|&(trait_index, value)| {
                        let def = &pack.traits[trait_index as usize];
                        let value = match def.kind {
                            terri_data::CompiledTraitKind::Capability { .. } => {
                                skills::mastery_for_tag(skills, pack, &def.tag).unwrap_or(value)
                            }
                            _ => value,
                        };
                        (trait_index, value)
                    })
                    .collect()
            })
    }

    /// Where the person carrying `index` stands in every content skill, in
    /// pack order - [SK-hud]. `None` for anything that is not a living
    /// person. A person with no practice in a skill stands at level 0.
    pub fn skills_of(&self, index: u32) -> Option<Vec<skills::Standing>> {
        let pack = self.world.resource::<Content>().0;
        let mut people = self
            .world
            .try_query::<(Entity, &terri_core::Agent, Option<&terri_core::Skills>)>()?;
        let (_, _, held) = people
            .iter(&self.world)
            .find(|(entity, ..)| entity.index_u32() == index)?;
        let ladder = skills::Ladder::from_tuning(&pack.tuning);
        Some(
            pack.skills
                .iter()
                .enumerate()
                .map(|(skill_index, skill)| {
                    let practice = held.map_or(0.0, |held| held.practice(skill_index as u32));
                    skills::standing(&ladder, skill.levels, practice)
                })
                .collect(),
        )
    }

    /// One label per entry in the pack's trait list, in pack order -
    /// what [`Sim::traits_of`]'s indices resolve against. Here rather
    /// than in `terri-wasm` because the boundary crate is forbidden the
    /// content crate ([D1]); the strings are borrowed from the
    /// `&'static` pack like `interaction_labels`'.
    pub fn trait_labels(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .traits
                    .iter()
                    .map(|def| def.label.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One plain sentence per pack trait, aligned with [`Self::trait_labels`]
    /// - what the Traits panel prints under each label ([TL-panel]).
    pub fn trait_descriptions(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .traits
                    .iter()
                    .map(|def| def.description.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The kind of each pack trait - "disposition", "capability" or
    /// "condition" - aligned with [`Sim::trait_labels`], so an overlay
    /// can word a level and a severity differently.
    pub fn trait_kinds(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .traits
                    .iter()
                    .map(|def| match def.kind {
                        terri_data::CompiledTraitKind::Disposition { .. } => "disposition",
                        terri_data::CompiledTraitKind::Capability { .. } => "capability",
                        terri_data::CompiledTraitKind::Condition { .. } => "condition",
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One label per content skill, in pack order - what
    /// [`Sim::skills_of`]'s rows resolve against ([SK-hud]). Borrowed from
    /// the `&'static` pack like [`Sim::trait_labels`].
    pub fn skill_labels(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .skills
                    .iter()
                    .map(|skill| skill.label.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One plain sentence per content skill, aligned with
    /// [`Sim::skill_labels`].
    pub fn skill_descriptions(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .skills
                    .iter()
                    .map(|skill| skill.description.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The number of rungs on each content skill's ladder, aligned with
    /// [`Sim::skill_labels`]: the top level a person can reach.
    pub fn skill_levels(&self) -> Vec<u8> {
        self.world
            .get_resource::<Content>()
            .map(|content| content.0.skills.iter().map(|skill| skill.levels).collect())
            .unwrap_or_default()
    }

    /// The value the person carrying `index` holds for every affinity
    /// kind, in pack order, each in -1.0..=1.0 - [OA-hud]. `None` for
    /// anything that is not a living person. A person spawned without the
    /// component (a bare agent) reads 0.0, indifferent, for every kind.
    pub fn affinities_of(&self, index: u32) -> Option<Vec<f32>> {
        let pack = self.world.resource::<Content>().0;
        let mut people = self
            .world
            .try_query::<(Entity, &terri_core::Agent, Option<&terri_core::Affinities>)>()?;
        let (_, _, held) = people
            .iter(&self.world)
            .find(|(entity, ..)| entity.index_u32() == index)?;
        Some(
            (0..pack.affinities.len() as u32)
                .map(|kind| held.map_or(0.0, |held| held.value(kind)))
                .collect(),
        )
    }

    /// The word for each of the person's affinity values, in pack order -
    /// `Loves`, `Likes`, `Indifferent`, `Dislikes` or `Hates`, from the
    /// edges in tuning ([OA-hud], [`affinity::band`]). `None` for anything
    /// that is not a living person, as [`Sim::affinities_of`].
    pub fn affinity_words_of(&self, index: u32) -> Option<Vec<&'static str>> {
        let tuning = &self.world.resource::<Content>().0.tuning;
        Some(
            self.affinities_of(index)?
                .into_iter()
                .map(|value| affinity::band(value, tuning))
                .collect(),
        )
    }

    /// The word for each listed subject, in content order, for the Likes and
    /// dislikes view: the same words and edges as [`Sim::affinity_words_of`]
    /// ([RT-shell] in `docs/specs/2026-11-22-richer-topics.md`). A subject the
    /// person cannot offer, such as Work for someone without a job, reads
    /// as the empty string. `None` for anything that is not a living person.
    pub fn subject_words_of(&self, index: u32) -> Option<Vec<&'static str>> {
        let mut people = self.world.try_query::<(Entity, &terri_core::Agent)>()?;
        let (person, _) = people
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)?;
        Some(subjects::words_of(&self.world, person))
    }

    /// One label per listed subject, in content order - what
    /// [`Sim::subject_words_of`]'s words resolve against.
    pub fn subject_labels(&self) -> Vec<&'static str> {
        subjects::listed_rows(self.world.resource::<Content>().0)
            .map(|row| row.label.as_str())
            .collect()
    }

    /// One label per affinity kind, in pack order - what
    /// [`Sim::affinities_of`]'s values resolve against ([OA-hud]).
    /// Borrowed from the `&'static` pack like [`Sim::skill_labels`].
    pub fn affinity_labels(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .affinities
                    .iter()
                    .map(|kind| kind.label.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One name per entry in the pack's item-kind list, in pack order -
    /// what the render buffer's `carrying` column resolves against.
    pub fn item_kinds(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| content.0.item_kinds.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// The mid-errand status of the sim carrying `index` - "Cook dinner:
    /// Cook" with the carried kind appended when hands are full - or
    /// `None` when it is not on one. Composed here rather than in the
    /// shell because every word of it is pack content.
    ///
    /// A shift keeps an unfinished errand so it can resume at home, but
    /// while the sim is on the way to work, at work or on the way home it
    /// is not doing that errand, so this is `None`, as the chore status
    /// already is. The activity line then shows the activity code: "At
    /// work" while at work and "Walking" on the way.
    pub fn chain_status_of(&self, index: u32) -> Option<String> {
        if let Some(status) = chores::status(&self.world, index) {
            return Some(status);
        }
        let pack = self.world.get_resource::<Content>()?.0;
        let mut state = self.world.try_query::<(
            Entity,
            &terri_core::ChainState,
            Option<&terri_core::Carrying>,
        )>()?;
        state
            .iter(&self.world)
            .find(|(entity, _, _)| entity.index_u32() == index)
            .filter(|(entity, _, _)| {
                self.world.get::<terri_core::AtWork>(*entity).is_none()
                    && self.world.get::<terri_core::Commuting>(*entity).is_none()
            })
            .and_then(|(_, chain_state, carrying)| {
                // Checked lookups, unlike the systems' own indexing: a
                // system reads state it wrote against this pack, while
                // this is a DISPLAY read that a stale component (a
                // future save loaded over changed content) should turn
                // into a blank line, not a panicked overlay.
                let chain = pack.chains.get(chain_state.chain as usize)?;
                let step = chain.steps.get(chain_state.step as usize)?;
                let label = if chain.id == "cook_dinner" {
                    domestic::meal_label(
                        self.world.resource::<terri_core::SimClock>().tick,
                        pack.tuning.day_ticks,
                    )
                } else {
                    &chain.label
                };
                Some(match carrying {
                    Some(item) => {
                        let kind = pack
                            .item_kinds
                            .get(item.0 as usize)
                            .map(String::as_str)
                            .unwrap_or("something unrecognisable");
                        // "Cook dinner - step: Cook", not "Cook
                        // dinner: Cook": the panel prefixes this with a
                        // label of its own, and three colons in one
                        // line reads as nothing at all.
                        format!("{} - step: {} (carrying {})", label, step.label, kind)
                    }
                    None => format!("{} - step: {}", label, step.label),
                })
            })
    }

    /// Why the sim carrying `index` is not acting, or `None` when
    /// nothing is holding it back - the overlay's answer to "she is
    /// starving at the front door and it says idle".
    ///
    /// **Exactly two reasons exist, and they are the two markers
    /// selection writes**: `Blocked` (the best thing it could see is
    /// somebody else's) and `Restless` (nothing it could see cleared
    /// `idle_threshold`). Both can be true at once - it wanted a
    /// contested thing, but not enough to wait for it - which is why
    /// this returns a joined string rather than an enum.
    ///
    /// A pending player order is deliberately NOT in here: an order is
    /// something a sim is about to DO, not a reason it is stuck, and
    /// folding the two together is what made this function's first
    /// name ("standing") mean nothing in particular. See
    /// [`Sim::queued_orders_of`].
    pub fn stall_reason_of(&self, index: u32) -> Option<String> {
        let mut state = self.world.try_query::<(
            Entity,
            Has<terri_core::Blocked>,
            Has<terri_core::Restless>,
            Has<terri_core::Path>,
            Has<terri_core::Target>,
            Has<terri_core::Eating>,
            Has<terri_core::Socialising>,
            Has<terri_core::StepWork>,
            Has<terri_core::AtWork>,
            Has<terri_core::Commuting>,
            Has<terri_core::Reserved>,
        )>()?;
        let (
            _,
            blocked,
            restless,
            walking,
            committed,
            eating,
            talking,
            stepping,
            at_work,
            commuting,
            reserved,
        ) = state
            .iter(&self.world)
            .find(|(entity, ..)| entity.index_u32() == index)?;
        // **A sim that is DOING something is not stalled, whatever its
        // markers still say.** Both markers are written by selection and
        // outlive the moment they described: `Restless` is precisely
        // what SENDS a sim wandering, so a strolling sim carries it for
        // the length of the stroll, and the panel read "doing: walking"
        // over "stalled reason: found nothing worth doing" - two lines
        // contradicting each other about the same sim, which is worse
        // than either alone. Caught by looking at the running game.
        if walking || committed || eating || talking || stepping || at_work || commuting || reserved
        {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if blocked {
            parts.push("waiting on something in use".to_string());
        }
        if restless {
            parts.push("found nothing worth doing".to_string());
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; "))
        }
    }

    /// How many player-issued orders the sim carrying `index` still has
    /// waiting - a FACT about the queue, reported on its own line
    /// because it is not a stall reason. Zero for a sim with an empty
    /// queue or no queue at all.
    pub fn queued_orders_of(&self, index: u32) -> usize {
        self.world
            .try_query::<(Entity, &terri_core::IntentQueue)>()
            .and_then(|mut state| {
                state
                    .iter(&self.world)
                    .find(|(entity, _)| entity.index_u32() == index)
                    .map(|(_, queue)| queue.len())
            })
            .unwrap_or(0)
    }

    /// The label of the career held by the sim carrying `index`, or
    /// `None` for the unemployed and everything else - [E4]'s overlay
    /// read. The label rather than the index, because the pack lookup
    /// is a query over content this crate owns.
    pub fn career_of(&self, index: u32) -> Option<&'static str> {
        self.career_definition_of(index)
            .map(|career| career.label.as_str())
    }

    /// The shift the sim carrying `index` holds at their level, or `None`
    /// for the unemployed and everything else. The Career row reads its
    /// working days and shift hours from it ([CAL-hud] in
    /// `docs/specs/2026-10-06-calendar.md`, as issue 296's [WS-systems]
    /// amends it: the held shift, not the level's standard one).
    pub fn career_shift_of(&self, index: u32) -> Option<terri_data::ShiftView<'static>> {
        let pack = self.world.get_resource::<Content>()?.0;
        let mut state = self
            .world
            .try_query_filtered::<Entity, With<terri_core::Career>>()?;
        let entity = state
            .iter(&self.world)
            .find(|entity| entity.index_u32() == index)?;
        shifts::shift_of(&self.world, pack, entity)
    }

    /// The shifts the level of the sim carrying `index` offers, standard
    /// first then authored order ([WS-shell] item 6 in
    /// `docs/specs/2026-10-18-shifts-and-careers.md`); empty for the
    /// unemployed and everything else.
    pub fn career_offered_shifts_of(&self, index: u32) -> Vec<terri_data::ShiftView<'static>> {
        self.career_definition_of(index)
            .map_or_else(Vec::new, shifts::offered)
    }

    /// The shifts the first level of career path `path` offers, standard
    /// first then authored order; empty for an unknown path.
    pub fn career_path_offered_shifts(&self, path: u32) -> Vec<terri_data::ShiftView<'static>> {
        let Some(pack) = self
            .world
            .get_resource::<Content>()
            .map(|content| content.0)
        else {
            return Vec::new();
        };
        pack.career_paths
            .get(path as usize)
            .and_then(|path| path.levels.first())
            .and_then(|row| pack.careers.get(*row as usize))
            .map_or_else(Vec::new, shifts::offered)
    }

    /// The compiled career held by the sim carrying `index`, or `None`
    /// for the unemployed and everything else. Its hours are the level's
    /// standard shift; a person's own hours are [`Sim::career_shift_of`].
    pub fn career_definition_of(&self, index: u32) -> Option<&'static terri_data::CompiledCareer> {
        let pack = self.world.get_resource::<Content>()?.0;
        let mut state = self.world.try_query::<(Entity, &terri_core::Career)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, career)| &pack.careers[career.0 as usize])
    }

    /// The living person carrying `index`, for the career readers.
    fn person_at(&self, index: u32) -> Option<Entity> {
        let mut state = self
            .world
            .try_query_filtered::<Entity, With<terri_core::Agent>>()?;
        state
            .iter(&self.world)
            .find(|entity| entity.index_u32() == index)
    }

    /// The Career tab's numbers for the person carrying `index`
    /// (`careers::report`), or `None` without a job.
    pub fn career_report(&self, index: u32) -> Option<Vec<f32>> {
        careers::report(&self.world, self.person_at(index)?)
    }

    /// The reviewed weeks of the person carrying `index`, as `[week,
    /// performance, event]` triples; empty without a job.
    pub fn career_history(&self, index: u32) -> Vec<f32> {
        self.person_at(index)
            .map(|entity| careers::history(&self.world, entity))
            .unwrap_or_default()
    }

    /// What the Go to work box shows for the person carrying `index` at the
    /// current tick (`careers::go_to_work_status`), or `None` for anything
    /// but a living person.
    pub fn go_to_work_status(&self, index: u32) -> Option<careers::WorkStatus> {
        let entity = self.person_at(index)?;
        let now = self.world.get_resource::<terri_core::SimClock>()?.tick;
        Some(careers::go_to_work_status(&self.world, entity, now))
    }

    /// The sick day of the person carrying `index` (illness slice 2): kept
    /// home for the open shift, or the last settled shift a sick day; `None`
    /// otherwise and for anything but a living person.
    pub fn sick_day_of(&self, index: u32) -> Option<attendance::SickDayView> {
        let entity = self.person_at(index)?;
        attendance::sick_days::view(&self.world, entity)
    }

    /// The minutes until the person carrying `index` would be at work:
    /// the rest of their walk while on the way there, or the whole walk to
    /// the street if sent now, at the pace the movement system would walk
    /// it (`attendance::go_estimate::walk_ticks`). `None` at work, with no
    /// way out, and for anything but a living person.
    pub fn walk_to_street_of(&self, index: u32) -> Option<u64> {
        let entity = self.person_at(index)?;
        attendance::go_estimate::walk_ticks(&self.world, entity)
    }

    /// What sending the person carrying `index` to work now would come to
    /// while they are kept home sick (illness slice 2): the arrival, the
    /// pay and the points a late shift and a sick day cost, by the
    /// settlement's own rules. `None` without a sick day for a shift still
    /// open, and for anything but a living person.
    pub fn go_to_work_estimate_of(&self, index: u32) -> Option<attendance::GoToWorkEstimate> {
        let entity = self.person_at(index)?;
        attendance::go_estimate::estimate(&self.world, entity)
    }

    /// The ticks before a shift's start from which Go to work applies: the
    /// pack's knob, `go_to_work_window_ticks`.
    pub fn go_to_work_window_ticks(&self) -> u32 {
        self.world
            .get_resource::<Content>()
            .map_or(0, |content| content.0.tuning.go_to_work_window_ticks)
    }

    /// The weekly score inputs of the person carrying `index`
    /// (`careers::input_history`); empty without any.
    pub fn career_input_history(&self, index: u32) -> Vec<f32> {
        self.person_at(index)
            .map(|entity| careers::input_history(&self.world, entity))
            .unwrap_or_default()
    }

    /// The contributing jobs and base pay of exceptional reviewed weeks.
    pub fn career_input_sources(&self, index: u32) -> Vec<f64> {
        self.person_at(index)
            .map(|entity| careers::input_sources(&self.world, entity))
            .unwrap_or_default()
    }

    /// The inputs of the last shift scored for the person carrying `index`
    /// (`careers::last_shift_inputs`); empty before one.
    pub fn career_last_shift(&self, index: u32) -> Vec<f32> {
        self.person_at(index)
            .map(|entity| careers::last_shift_inputs(&self.world, entity))
            .unwrap_or_default()
    }

    /// The factors behind the shift score of the person carrying `index`
    /// (`careers::factors`), or `None` without a job.
    pub fn career_factors(&self, index: u32) -> Option<[f32; 6]> {
        let pack = self.world.get_resource::<Content>()?.0;
        careers::factors(&self.world, pack, self.person_at(index)?)
    }

    /// The labels of the career paths, in path order.
    pub fn career_path_labels(&self) -> Vec<String> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .career_paths
                    .iter()
                    .map(|path| path.label.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The titles of the levels of career path `path`, in level order;
    /// empty for an unknown path.
    pub fn career_level_titles(&self, path: u32) -> Vec<String> {
        self.world
            .get_resource::<Content>()
            .and_then(|content| {
                let pack = content.0;
                pack.career_paths.get(path as usize).map(|path| {
                    path.levels
                        .iter()
                        .map(|&row| pack.careers[row as usize].label.clone())
                        .collect()
                })
            })
            .unwrap_or_default()
    }

    /// How many career commands the drain has handled, applied or
    /// refused: the shell reads it to tell a fresh result from the last.
    pub fn career_command_count(&self) -> u64 {
        self.world
            .get_resource::<Careers>()
            .map_or(0, |careers| careers.commands)
    }

    /// What the drain did with the last career command.
    pub fn last_career_result(&self) -> Option<careers::CareerResult> {
        self.world
            .get_resource::<Careers>()
            .and_then(|careers| careers.last_result)
    }

    /// Whether people change path on their own: the household setting.
    pub fn career_change_autonomy(&self) -> bool {
        self.world
            .get_resource::<Careers>()
            .is_none_or(|careers| careers.autonomous_change)
    }

    /// Whether the person carrying entity index `index` looks for work on
    /// their own while unemployed; `None` for anything but a living person.
    pub fn job_search_of(&self, index: u32) -> Option<bool> {
        let sim = family::sim_id_at(&self.world, index)?;
        Some(
            self.world
                .get_resource::<Careers>()
                .is_none_or(|careers| careers.searches(terri_core::SimId(sim))),
        )
    }

    /// The primary type, or legacy name, of a smart object. Includes decorative
    /// objects; returns `None` for sims and stale indices.
    pub fn object_name_of(&self, index: u32) -> Option<&'static str> {
        self.object_definition_of(index)
            .map(|definition| definition.display_name())
    }

    /// Current content for a placed object, independent of its saved presentation.
    pub fn object_definition_of(&self, index: u32) -> Option<&'static terri_data::CompiledObject> {
        let pack = self.world.get_resource::<Content>()?.0;
        let mut state = self
            .world
            .try_query::<(Entity, &terri_core::SmartObject)>()?;
        let object = state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)?
            .1;
        pack.objects.get((object.0).0 as usize)
    }

    /// The personality multipliers of the sim carrying `index`: `drain`
    /// for all seven needs, then `satisfaction` for all seven - drain
    /// FIRST, pinned by a test with asymmetric halves, because fourteen
    /// floats have no field names once they cross the boundary.
    ///
    /// Read-only debug surface for the [A-11] stats overlay; nothing on
    /// a frame path calls it.
    pub fn personality_of(&self, index: u32) -> Option<[f32; terri_core::NEED_COUNT * 2]> {
        let mut state = self
            .world
            .try_query::<(Entity, &terri_core::Personality)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, personality)| {
                let mut out = [0.0; terri_core::NEED_COUNT * 2];
                out[..terri_core::NEED_COUNT].copy_from_slice(&personality.drain);
                out[terri_core::NEED_COUNT..].copy_from_slice(&personality.satisfaction);
                out
            })
    }

    pub fn cleanliness_of(&self, index: u32) -> Option<f32> {
        let entity_index = bevy_ecs::entity::EntityIndex::from_raw_u32(index)?;
        let person = self.world.entities().resolve_from_index(entity_index);
        self.world.get::<terri_core::Agent>(person)?;
        Some(domestic::cleanliness(&self.world, person))
    }

    /// How the sim carrying `index` feels about everyone it knows, as
    /// interleaved `[sim_id, feeling, sim_id, feeling, ...]` pairs in
    /// the component's own key-sorted order.
    ///
    /// The ids ride as `f32` because wasm-bindgen cannot return a vector
    /// of tuples and two parallel arrays would need an atomicity
    /// contract between two boundary calls. Lossless below 2^24, and
    /// `SimId`s are allocated monotonically from zero in a game whose
    /// household is single digits - the margin is seven orders of
    /// magnitude. Debug surface only, like `personality_of`.
    pub fn relationships_of(&self, index: u32) -> Option<Vec<f32>> {
        let mut state = self
            .world
            .try_query::<(Entity, &terri_core::Relationships)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, relationships)| {
                let mut out = Vec::with_capacity(relationships.entries().len() * 2);
                for (id, feeling) in relationships.entries() {
                    out.push(id.0 as f32);
                    out.push(*feeling);
                }
                out
            })
    }

    /// The display name of the sim carrying `index`, or `None` when
    /// nothing live carries it or what does has no name - which includes
    /// every object and every bare test agent, so `SimName` is the kind
    /// check the way `Needs` is for [`Sim::needs_of`].
    ///
    /// A scan over a raw index tolerating a stale one, for the reasons
    /// `needs_of` gives; it lives here rather than at the boundary
    /// because it is a query over the world, and `terri-wasm` is
    /// forbidden simulation logic.
    pub fn name_of(&self, index: u32) -> Option<&str> {
        let mut state = self.world.try_query::<(Entity, &terri_core::SimName)>()?;
        state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)
            .map(|(_, name)| name.0.as_str())
    }

    /// The labels of the interactions the smart object carrying `index`
    /// offers, in the order `content/objects.toml` declares them, or
    /// `None` when nothing live carries that index or what does is not a
    /// smart object.
    ///
    /// # Why the shell needs this at all
    ///
    /// The right-click flyout lists one row per interaction, and a row's
    /// POSITION is `Intent::interaction`. So this is not decoration: the
    /// order is the index space, and a list built in TypeScript would be a
    /// second copy of every object's interaction list, kept in sync by
    /// nobody. It would fail the way a mislabelled need bar fails - every
    /// row drawn, every click accepted, and the wording attached to the
    /// wrong verb - which is the coupling [D1] exists to prevent.
    ///
    /// # A scan, a raw index, and a tolerated bad one
    ///
    /// All three for the same reasons [`Sim::needs_of`] gives: the caller
    /// only ever knows a `u32` because JavaScript cannot construct an
    /// `Entity`, the index may be stale, and it may name something that is
    /// not an object. Every one of those answers `None` rather than
    /// panicking, which is what lets the boundary hand back an empty list
    /// and the shell open no menu.
    ///
    /// **`SmartObject` is the filter, and that is the kind check.** A sim
    /// does not carry one, so a right click that landed on a sim cannot
    /// reach a label here - which is what makes "this pick has no
    /// interactions" and "this pick is not an object" the same answer,
    /// deliberately, because the useful response to both is identical.
    ///
    /// It lives here rather than at the boundary because it is a query over
    /// the world and `terri-wasm` is forbidden simulation logic. The
    /// borrowed strings come from the `&'static` pack, so no allocation
    /// happens until the boundary copies them across.
    pub fn interaction_labels(&self, index: u32) -> Option<Vec<&'static str>> {
        let pack = self.world.get_resource::<Content>()?.0;
        let mut state = self
            .world
            .try_query::<(Entity, &terri_core::SmartObject)>()?;
        let (_, object) = state
            .iter(&self.world)
            .find(|(entity, _)| entity.index_u32() == index)?;
        // The object's chains ride AFTER its interactions - [K5]'s row
        // mapping, which is what lets the flyout, this list and
        // serve_intents all agree without the wire changing: row n
        // past the interactions is the object's nth chain.
        Some(
            action_rows::rows(pack, object.0)
                .into_iter()
                .filter(|row| row.public)
                .map(|row| {
                    row.label(
                        self.world.resource::<SimClock>().tick,
                        pack.tuning.day_ticks,
                    )
                })
                .collect(),
        )
    }

    /// The interaction a left click on the object at `index` starts: the
    /// content's named default, or the first. Anything that is not a live
    /// object answers the first, which the command path then validates.
    pub fn default_interaction(&self, index: u32) -> u32 {
        let Some(pack) = self.world.get_resource::<Content>().map(|c| c.0) else {
            return 0;
        };
        self.world
            .try_query::<(Entity, &terri_core::SmartObject)>()
            .and_then(|mut state| {
                state
                    .iter(&self.world)
                    .find(|(entity, _)| entity.index_u32() == index)
                    .map(|(_, object)| pack.object(object.0).default_interaction)
            })
            .unwrap_or(0)
    }

    /// Sentinel returned by [`Sim::table_action_rows`] when Sit or Eat
    /// prepared food is unavailable for the inspected table.
    pub const NO_TABLE_ACTION_ROW: u32 = u32::MAX;

    pub fn table_action_rows(&self, index: u32) -> Vec<u32> {
        let selected = self.selected_index();
        dining::table_actions(&self.world, index, selected).map_or_else(Vec::new, |(sit, eat)| {
            vec![
                sit.unwrap_or(Self::NO_TABLE_ACTION_ROW),
                eat.unwrap_or(Self::NO_TABLE_ACTION_ROW),
            ]
        })
    }

    /// One label per entry in the pack's SOCIAL vocabulary, in index
    /// order - the same order-IS-the-index contract as
    /// [`Sim::interaction_labels`], for the flyout drawn over a fellow
    /// sim. Not per-target: the vocabulary is what a sim advertises,
    /// and per-sim variation enters through relationships, not menus.
    pub fn social_labels(&self) -> Vec<&'static str> {
        self.world
            .get_resource::<Content>()
            .map(|content| {
                content
                    .0
                    .social
                    .iter()
                    .map(|act| act.label.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The raw index of the selected sim, or `None` when nothing is
    /// selected.
    ///
    /// Selection lives in the simulation rather than in the shell ([D-5]):
    /// it is state a replay has to reproduce, so the DOM renders it back
    /// out rather than owning it. This is the read half of that, and
    /// `SimCommand::Select` is the write half.
    ///
    /// At most one entity carries `Selected` - `drain_commands` is its
    /// only writer and maintains that. `min` is the answer that does not
    /// depend on query order if a future writer ever breaks the
    /// invariant, matching what the drain itself does.
    ///
    /// **`min` is deliberately untested and this says so rather than
    /// hiding it.** Swapping it for `max` was hand-mutated at M1b Task 6
    /// and the whole workspace stayed green, because on a set of at most
    /// one element the two agree - so no legal world can tell them
    /// apart, and the only fixture that could is one that inserts a
    /// second `Selected` behind the drain's back. That would pin an
    /// arbitrary tie-break rather than a behaviour. What IS pinned is
    /// everything above the tie-break: `selected_index_tracks_the_
    /// selection_the_simulation_holds` in `terri-wasm` fails on `None`,
    /// on any constant, and on reporting a sim the command did not name.
    /// The mutation is also outside `cargo mutants`' grammar, which
    /// replaces return values rather than rewriting an iterator method,
    /// so the sweep will not report it either. Whoever gives `Selected`
    /// a second writer owns making this observable.
    pub fn selected_index(&self) -> Option<u32> {
        let mut state = self
            .world
            .try_query_filtered::<Entity, With<terri_core::Selected>>()?;
        state.iter(&self.world).map(|e| e.index_u32()).min()
    }

    pub fn shyness_of(&self, index: u32) -> Option<u8> {
        let index = bevy_ecs::entity::EntityIndex::from_raw_u32(index)?;
        let entity = self.world.entities().resolve_from_index(index);
        self.world.get::<terri_core::Agent>(entity)?;
        Some(shyness::of(&self.world, entity).value())
    }

    pub fn honesty_of(&self, index: u32) -> Option<u8> {
        let index = bevy_ecs::entity::EntityIndex::from_raw_u32(index)?;
        let entity = self.world.entities().resolve_from_index(index);
        self.world.get::<terri_core::Agent>(entity)?;
        Some(honesty::of(&self.world, entity).value())
    }

    pub fn card_game_setup(&self, host: u32, table: u32) -> Option<card_games::CardGameSetupView> {
        card_games::setup_view(&self.world, host, table)
    }

    pub fn active_card_games(&self) -> Vec<card_games::CardGameSessionView> {
        card_games::active_views(&self.world)
    }

    pub fn entity_card_game(&self, entity: u32) -> Option<card_games::CardGameSessionView> {
        card_games::entity_view(&self.world, entity)
    }

    pub fn take_card_game_feedback(&mut self) -> Option<String> {
        card_games::take_feedback(&mut self.world)
    }

    /// True when `entity` is a visiting neighbor temporarily promoted onto the active lot.
    pub fn is_visitor(&self, entity: u32) -> bool {
        bevy_ecs::entity::EntityIndex::from_raw_u32(entity)
            .map(|idx| self.world.entities().resolve_from_index(idx))
            .filter(|e| self.world.get_entity(*e).is_ok())
            .is_some_and(|e| self.world.get::<terri_core::Visitor>(e).is_some())
    }

    pub fn gathering_planner(
        &self,
        host: u32,
        start_hour: u32,
    ) -> Option<gatherings::GatheringPlannerView> {
        gatherings::planner_view(&self.world, host, start_hour)
    }

    pub fn active_gathering(&self) -> Option<gatherings::ActiveGatheringView> {
        gatherings::active_view(&self.world)
    }

    pub fn neighborhood_overview(
        &self,
        selected_sim: Option<u32>,
    ) -> gatherings::NeighborhoodOverview {
        gatherings::neighborhood_overview(&self.world, selected_sim)
    }

    pub fn take_gathering_feedback(&mut self) -> Option<String> {
        gatherings::take_feedback(&mut self.world)
    }

    pub fn career_minigames_enabled(&self) -> bool {
        career_minigames::offers_enabled(&self.world)
    }

    pub fn active_career_minigame_offer(&self) -> Option<career_minigames::ActiveCareerOfferView> {
        career_minigames::active_offer_view(&self.world)
    }

    pub fn career_minigame_summary(
        &self,
        entity: u32,
    ) -> career_minigames::CareerMinigameSummaryView {
        career_minigames::summary_view(&self.world, entity)
    }

    pub fn take_career_minigame_feedback(&mut self) -> Option<String> {
        career_minigames::take_feedback(&mut self.world)
    }

    /// The archetype the editor may preselect for the person at this entity
    /// index, or `None` for "Keep current personality".
    pub fn personality_archetype_of(&self, index: u32) -> Option<u32> {
        let entity = bevy_ecs::entity::EntityIndex::from_raw_u32(index)
            .map(|index| self.world().entities().resolve_from_index(index))?;
        self.world().get_entity(entity).ok()?;
        edit::archetype_of(self.world(), entity)
    }

    /// Hashes all simulation-visible state. Entities are sorted by index
    /// first, because ECS iteration order is an implementation detail and
    /// must not affect the result.
    pub fn world_hash(&self) -> u64 {
        use terri_core::{Habituation, Needs, Position, Relationships, SimId, NEED_COUNT};

        let mut hasher = terri_core::FnvHasher::default();
        rooms::hash(&self.world, &mut hasher);
        world_geometry::hash(&self.world, &mut hasher);
        pool::hash(&self.world, &mut hasher);
        bath::hash(&self.world, &mut hasher);
        hasher.write_u64(self.world.resource::<SimClock>().tick);

        // (entity index, x, y, all seven need levels). Every level is
        // NO_NEEDS for entities carrying no `Needs` at all, which
        // distinguishes "no needs" from "desperate on all of them".
        //
        // All seven are hashed. The shape was fixed while only hunger
        // moved, deliberately: the digest is a published format across
        // the WASM boundary, so settling it once cost one golden-vector
        // update instead of one per need as the others came alive. Task 7
        // made all seven decay and moved the vector's VALUE without
        // touching its shape, which is the payoff.
        const NO_NEEDS: f32 = -1.0;

        // **Habituation is in the digest, and it has to be.** It changes what a
        // sim chooses, so a replay that did not reproduce it would diverge from
        // the run it is replaying - which is the whole thing [D12] exists to
        // prevent. Its entries are a sorted `Vec`, so hashing them in order is
        // reproducible; see `Habituation`'s own note on why that container.
        //
        // **`Relationships` and `SimId` are in the digest, as of M2d.**
        // Relationships change what a sim chooses - the same argument that
        // put habituation in - and they are keyed on `SimId`, so the key
        // space enters with them exactly as the M2c exclusion note
        // promised: a digest carrying "SimId 3 likes SimId 5" without
        // carrying which sim IS SimId 3 would let two differently-labelled
        // worlds hash identically.
        //
        // `SimName` is presentation: a rename must not diverge a replay.
        // Personality multipliers and dispositions are hashed in the sparse
        // `personality-effects-v1` suffix below, because [ES-personality]
        // edits them during play. Chronotype is hashed in its own sparse
        // suffix: historical people can have zero while new people receive
        // authored offsets, even when both came from the same pack.
        //
        // NO_SIM_ID is in-band the way NO_NEEDS is, and safer: `SimId`
        // wraps a u32 allocated monotonically from 0, so u64::MAX is
        // unreachable by construction rather than merely unclamped.
        // **`Satisfaction` is in the digest, as of M2e.** Not because it
        // changes what a sim chooses - today nothing reads it back into
        // scoring - but because it is the axis the PLAYER is scored on,
        // and a replay that reproduced every footstep while disagreeing
        // about whether the life went well would be a replay of the
        // wrong game. In-band absent like needs: the component clamps at
        // zero, so -1 is unreachable by a real ledger. The FIELD is
        // written for every row, sentinel or not, so adding it moved the
        // golden once as a shape change - the same one-settlement cost
        // the seven-need shape paid at M1a, and paid then for this
        // exact reason.
        // **`Traits` is in the digest, as of M2e PR 2** - capabilities
        // LEARN and conditions are MANAGED, so two replays must agree
        // on both, which is the habituation argument verbatim. Entries
        // ride length-prefixed like every variable-length field here.
        // **`AtWork` is in the digest, as of M2e PR 3** - the countdown
        // ticks, so two replays must agree on it, the Satisfaction
        // argument again. `Career` is NOT (spawn-time content, the
        // Personality/Hobbies precedent, same expiry note) and neither
        // is `Commuting` (transient action state, the Eating class:
        // reproduced by the day clock on any replay). The sentinel is
        // out-of-band by construction: a shift of u64::MAX ticks cannot
        // compile - shift_ticks < day_ticks, a u32.
        // **`ChainState` and `Carrying` are in the digest, as of M2f
        // PR 2** - the chain's program counter is the RESUME state
        // ([K4]) and the carried item is what it is about, so two
        // replays must agree on where every dinner stands. Sentinels
        // out-of-band by construction, like AtWork's: both wrap u32
        // index spaces.
        const NO_SATISFACTION: f32 = -1.0;
        const NO_SIM_ID: u64 = u64::MAX;
        const NOT_AT_WORK: u64 = u64::MAX;
        const NO_CHAIN: u64 = u64::MAX;
        const NOT_CARRYING: u64 = u64::MAX;
        type Row = (
            u32,
            f32,
            f32,
            [f32; NEED_COUNT],
            Vec<(u32, u32, f32)>,
            u64,
            Vec<(u32, f32)>,
            f32,
            Vec<(u32, f32)>,
            u64,
            (u64, u64, f32),
            u64,
        );
        let mut rows: Vec<Row> = Vec::new();
        if let Some(mut state) = self.world.try_query::<(
            Entity,
            &Position,
            Option<&Needs>,
            Option<&Habituation>,
            Option<&SimId>,
            Option<&Relationships>,
            Option<&terri_core::Satisfaction>,
            Option<&terri_core::Traits>,
            Option<&terri_core::AtWork>,
            Option<&terri_core::ChainState>,
            Option<&terri_core::Carrying>,
        )>() {
            for (
                entity,
                pos,
                needs,
                habituation,
                sim_id,
                relationships,
                satisfaction,
                traits,
                at_work,
                chain,
                carrying,
            ) in state.iter(&self.world)
            {
                // The sentinel is in-band, so a real level equal to it
                // would hash as if the component were absent. `Needs`
                // holds a private array and every mutator clamps to
                // NEED_MIN = 0.0, so today the type system prevents it
                // outright - but that is a property of terri-core's
                // implementation, invisible from here, so pin it. If
                // needs ever go negative, this sentinel must move out of
                // band.
                debug_assert!(
                    needs.is_none_or(|n| n.as_slice().iter().all(|&l| l != NO_NEEDS)),
                    "a need level of {NO_NEEDS} aliases world_hash's no-Needs sentinel"
                );
                let levels = needs.map_or([NO_NEEDS; NEED_COUNT], |n| *n.as_slice());
                // Flattened to plain numbers so the digest does not depend on
                // `ObjectDefId`'s representation, and empty for an agent that
                // has never finished an interaction - which is the same value
                // an agent whose entries have all decayed away reads, because
                // `Habituation::decay` drops them. Two sims that will behave
                // identically therefore hash identically.
                let hab: Vec<(u32, u32, f32)> = habituation.map_or_else(Vec::new, |h| {
                    h.entries()
                        .iter()
                        .map(|(object, interaction, value)| (object.0, *interaction, *value))
                        .collect()
                });
                // Flattened for `ObjectDefId`'s reason applied to `SimId`,
                // and empty-for-absent for `Habituation`'s: a sim who has
                // met nobody and a sim whose feelings have all decayed
                // away behave identically, so they hash identically.
                let rel: Vec<(u32, f32)> = relationships.map_or_else(Vec::new, |r| {
                    r.entries()
                        .iter()
                        .map(|(other, feeling)| (other.0, *feeling))
                        .collect()
                });
                // Empty-for-absent like relationships: a sim wearing
                // nothing and a sim with no component behave identically
                // and hash identically.
                let worn: Vec<(u32, f32)> = traits.map_or_else(Vec::new, |t| t.entries().to_vec());
                rows.push((
                    entity.index_u32(),
                    pos.x,
                    pos.y,
                    levels,
                    hab,
                    sim_id.map_or(NO_SIM_ID, |id| id.0 as u64),
                    rel,
                    satisfaction.map_or(NO_SATISFACTION, |s| s.value()),
                    worn,
                    at_work.map_or(NOT_AT_WORK, |w| w.remaining_ticks as u64),
                    chain.map_or((NO_CHAIN, 0, 1.0), |c| {
                        (c.chain as u64, c.step as u64, c.fumble_scale)
                    }),
                    carrying.map_or(NOT_CARRYING, |c| c.0 as u64),
                ));
            }
        }
        // The sort is load-bearing: query iteration is archetype order,
        // not entity order, and archetype order shifts as components are
        // added and removed. `hash_ignores_archetype_layout_and_entity_history`
        // is what pins it; deleting this line must fail that test.
        rows.sort_by_key(|(index, ..)| *index);

        for (
            index,
            x,
            y,
            levels,
            habituation,
            sim_id,
            relationships,
            satisfaction,
            worn,
            at_work,
            (chain, step, fumble),
            carrying,
        ) in rows
        {
            hasher.write_u64(index as u64);
            hasher.write_f32(x);
            hasher.write_f32(y);
            for level in levels {
                hasher.write_f32(level);
            }
            // The COUNT first, then the entries. Without the count, a sim with
            // entries [(0,0,0.5)] and a sim with [(0,0,0.5),(1,0,0.0)] would
            // write the same bytes if the second entry happened to be zeroed -
            // a length-prefix is what keeps a variable-length field from
            // aliasing a shorter one.
            hasher.write_u64(habituation.len() as u64);
            for (object, interaction, value) in habituation {
                hasher.write_u64(object as u64);
                hasher.write_u64(interaction as u64);
                hasher.write_f32(value);
            }
            hasher.write_u64(sim_id);
            // Length-prefixed for the same aliasing reason as habituation.
            hasher.write_u64(relationships.len() as u64);
            for (other, feeling) in relationships {
                hasher.write_u64(other as u64);
                hasher.write_f32(feeling);
            }
            hasher.write_f32(satisfaction);
            // Length-prefixed for habituation's aliasing reason.
            hasher.write_u64(worn.len() as u64);
            for (trait_index, state) in worn {
                hasher.write_u64(trait_index as u64);
                hasher.write_f32(state);
            }
            hasher.write_u64(at_work);
            // Last in the row because they arrived last. The step is
            // written even under the sentinel, per the published-shape
            // rule the seven need columns set.
            hasher.write_u64(chain);
            hasher.write_u64(step);
            hasher.write_f32(fumble);
            hasher.write_u64(carrying);
        }

        // Canonical direction deviations, sorted independently of archetype order.
        let content = self.world.resource::<Content>().0;
        let mut facings = Vec::new();
        if let Some(mut query) = self.world.try_query::<(
            Entity,
            &terri_core::SmartObject,
            Option<&terri_core::ObjectFacing>,
        )>() {
            for (entity, object, facing) in query.iter(&self.world) {
                let base = content.object(object.0).base_facing;
                let value = facing.map_or(base, |f| f.0);
                if value != base {
                    facings.push((entity.index_u32(), value.code()));
                }
            }
        }
        facings.sort_unstable();
        if !facings.is_empty() {
            hasher.write_bytes(b"object-facing-v1");
            hasher.write_u64(facings.len() as u64);
            for (entity, code) in facings {
                hasher.write_u64(entity as u64);
                hasher.write_bytes(&[code]);
            }
        }

        // Which object each placed entity is - [BM-hash]. Buying makes that a
        // player's choice, so a radio and a desk chair bought for the same
        // tile at the same price are different worlds, and a digest blind to
        // it would call them equal ([L-a-blind-digest-proves-false-equalities]).
        // By id rather than pack index, as a staged purchase is, and sorted by
        // entity index independently of archetype order.
        let mut kinds = Vec::new();
        if let Some(mut query) = self.world.try_query::<(Entity, &terri_core::SmartObject)>() {
            for (entity, object) in query.iter(&self.world) {
                kinds.push((entity.index_u32(), id_digest(&content.object(object.0).id)));
            }
        }
        kinds.sort_unstable();
        if !kinds.is_empty() {
            hasher.write_bytes(b"object-kinds-v1");
            hasher.write_u64(kinds.len() as u64);
            for (entity, id) in kinds {
                hasher.write_u64(entity as u64);
                hasher.write_u64(id);
            }
        }

        // The walls, now that a player can change them - [WT-hash]. Sorted by
        // line, so the digest sees what the house IS and not the order it was
        // built in; the doorway flag is in it because a doorway and a wall
        // are different houses. Written for every edge-wall world, an empty
        // one included, because an edge world with no walls and a legacy
        // world are different saves. Legacy layouts are never edited, so
        // they add nothing, and the golden worlds, built with legacy cells,
        // keep their values.
        //
        // Every edge layout answers here, whichever variant holds it. Naming
        // one version dropped the whole block for a house with a window,
        // which is review finding [F3] on PR 126: twenty walls could then be
        // built without the digest moving.
        if let Some(layout) = self
            .world
            .get_resource::<terri_core::layout::SavedLayout>()
            .filter(|layout| layout.has_edges())
        {
            let mut lines: Vec<(u8, u32, u32, bool)> = layout
                .edges()
                .iter()
                .map(|edge| (edge.axis.code(), edge.x, edge.y, edge.doorway))
                .collect();
            lines.sort_unstable();
            hasher.write_bytes(b"wall-edges-v1");
            hasher.write_u64(lines.len() as u64);
            for (axis, x, y, doorway) in lines {
                hasher.write_bytes(&[axis]);
                hasher.write_u64(x as u64);
                hasher.write_u64(y as u64);
                hasher.write_bytes(&[u8::from(doorway)]);
            }
            // The windows, appended after the walls and only when there are
            // any ([WN-state]), so an unglazed house digests exactly as it
            // did before windows existed. Two houses that differ in where
            // their windows sit are different houses.
            if let terri_core::layout::SavedLayout::EdgeWallsV3 { windows, .. } = layout {
                let mut descriptors: Vec<_> = windows
                    .iter()
                    .map(|w| (w.line.axis.code(), w.line.x, w.line.y, w.model.id()))
                    .collect();
                descriptors.sort_unstable();
                hasher.write_bytes(b"windows-v3");
                hasher.write_u64(descriptors.len() as u64);
                for (axis, x, y, model) in descriptors {
                    hasher.write_bytes(&[axis]);
                    hasher.write_u64(x as u64);
                    hasher.write_u64(y as u64);
                    hasher.write_bytes(&[model]);
                }
            }
            let mut glazed: Vec<(u8, u32, u32)> = layout
                .windows()
                .iter()
                .map(|line| (line.axis.code(), line.x, line.y))
                .collect();
            if !glazed.is_empty() {
                glazed.sort_unstable();
                hasher.write_bytes(b"windows-v1");
                hasher.write_u64(glazed.len() as u64);
                for (axis, x, y) in glazed {
                    hasher.write_bytes(&[axis]);
                    hasher.write_u64(x as u64);
                    hasher.write_u64(y as u64);
                }
            }
        }

        // [FL-save]: what the player has laid on each floor, written only
        // when something is laid, so a house nobody has painted digests
        // exactly as it did before floors existed. A covering changes only
        // how a tile is drawn, but it is saved state the player chose, and
        // leaving it out would let a save-and-load round trip drop every
        // painted tile with the digest still matching.
        if let Some(floors) = self
            .world
            .get_resource::<terri_core::layout::SavedFloors>()
            .filter(|floors| !floors.tiles().is_empty())
        {
            hasher.write_bytes(b"floors-v1");
            hasher.write_u64(floors.tiles().len() as u64);
            for &(x, y, covering) in floors.tiles() {
                hasher.write_u64(x as u64);
                hasher.write_u64(y as u64);
                hasher.write_bytes(&[covering]);
            }
        }

        // [FM-save]: who the household are to each other, written only when
        // somebody is related to somebody, so a household of strangers
        // digests exactly as it did before ties existed.
        if let Some(family) = self
            .world
            .get_resource::<terri_core::layout::FamilyTies>()
            .filter(|family| !family.ties().is_empty())
        {
            // v2 since the ties name SimIds rather than entity indices.
            hasher.write_bytes(b"family-v2");
            hasher.write_u64(family.ties().len() as u64);
            for &(low, high, relation) in family.ties() {
                hasher.write_u64(low as u64);
                hasher.write_u64(high as u64);
                hasher.write_bytes(&[relation]);
            }
        }

        // The household's money, after the rows the way the clock sits
        // before them: world-level state, one value, in the digest
        // because a shift's pay is what the player was promised.
        beds::hash(&self.world, &mut hasher);
        character_draft::hash_hobby_changes(&self.world, &mut hasher);
        hasher.write_u64(self.world.resource::<terri_core::Funds>().0 as u64);

        let commands = self.world.resource::<terri_core::CommandQueue>();
        if !commands.is_empty() {
            hasher.write_bytes(b"queued-commands-v1");
            hasher.write_u64(commands.len() as u64);
            for command in commands.as_slice() {
                use terri_core::SimCommand::*;
                let fields: Vec<u64> = match command {
                    Character(command) => vec![30, terri_core::character_hash::command(command)],
                    BuyLand { side } => vec![31, u64::from(*side)],
                    AssignCareer { agent, path } => vec![32, u64::from(*agent), u64::from(*path)],
                    QuitCareer { agent } => vec![33, u64::from(*agent)],
                    SetCareerAutonomy { change, search } => {
                        vec![34, u64::from(*change), u64::from(*search)]
                    }
                    SetJobSearch { agent, search } => {
                        vec![36, u64::from(*agent), u64::from(*search)]
                    }
                    SetCareerChange { change } => vec![37, u64::from(*change)],
                    AssignCareerShift { agent, path, shift } => {
                        vec![38, u64::from(*agent), u64::from(*path), u64::from(*shift)]
                    }
                    ChangeShift { agent, shift } => {
                        vec![39, u64::from(*agent), u64::from(*shift)]
                    }
                    GoToWork { agent } => vec![40, u64::from(*agent)],
                    SetCommonIllness { enabled } => vec![42, u64::from(*enabled)],
                    StartCardGame {
                        host,
                        table,
                        guests,
                        duration_ticks,
                    } => {
                        let mut fields = vec![
                            43,
                            u64::from(*host),
                            u64::from(*table),
                            u64::from(*duration_ticks),
                            guests.len() as u64,
                        ];
                        fields.extend(guests.iter().copied().map(u64::from));
                        fields
                    }
                    EndCardGame { session_id } => vec![44, *session_id],
                    ScheduleGathering {
                        host,
                        start_hour,
                        guest_sim_ids,
                        include_plus_ones,
                    } => {
                        let mut fields = vec![
                            45,
                            u64::from(*host),
                            u64::from(*start_hour),
                            guest_sim_ids.len() as u64,
                            include_plus_ones.len() as u64,
                        ];
                        fields.extend(guest_sim_ids.iter().copied().map(u64::from));
                        fields.extend(include_plus_ones.iter().copied().map(u64::from));
                        fields
                    }
                    IntroduceGatheringGuest {
                        actor,
                        guest_sim_id,
                        target_sim_id,
                    } => vec![
                        46,
                        u64::from(*actor),
                        u64::from(*guest_sim_id),
                        u64::from(*target_sim_id),
                    ],
                    CallGatheringDinner { actor } => vec![47, u64::from(*actor)],
                    EndGathering { cancel } => vec![48, u64::from(*cancel)],
                    SetCareerMinigamesEnabled { enabled } => vec![49, u64::from(*enabled)],
                    DismissCareerMinigame { offer_id, expired } => {
                        vec![50, *offer_id, u64::from(*expired)]
                    }
                    SettleCareerMinigame {
                        offer_id,
                        bonus_cents,
                        score,
                        max_score,
                    } => vec![
                        51,
                        *offer_id,
                        *bonus_cents as u64,
                        u64::from(*score),
                        u64::from(*max_score),
                    ],
                    // [AP-cmd-wire] item 3: unreachable in practice, as no
                    // admin command outlives the call that staged it, but
                    // the match is exhaustive and a test pins the arm.
                    Admin(change) => {
                        let mut fields = vec![41];
                        fields.extend(change.hash_words());
                        fields
                    }
                    ConfirmedOrder {
                        fingerprint,
                        command,
                    } => {
                        vec![
                            35,
                            *fingerprint,
                            terri_core::player_order_hash::command(command),
                        ]
                    }
                    CleanChore { agent, key } | CleanChoreFirst { agent, key } => vec![
                        if matches!(command, CleanChoreFirst { .. }) {
                            26
                        } else {
                            25
                        },
                        *agent as u64,
                        key.kind as u64,
                        key.target as u64,
                    ],
                    SetChoreProfile {
                        agent,
                        responsibility,
                        preferences,
                    } => {
                        let mut v = vec![27, *agent as u64, *responsibility as u64];
                        v.extend(preferences.iter().map(|x| *x as i64 as u64));
                        v
                    }
                    SetChoreBoard { enabled } => vec![28, u64::from(*enabled)],
                    CleanDishes {
                        agent,
                        surface,
                        dishes,
                    }
                    | CleanDishesFirst {
                        agent,
                        surface,
                        dishes,
                    } => {
                        let mut fields = vec![
                            if matches!(command, CleanDishesFirst { .. }) {
                                24
                            } else {
                                23
                            },
                            *agent as u64,
                            *surface as u64,
                            u64::from(dishes.is_some()),
                        ];
                        if let Some(ids) = dishes {
                            fields.push(ids.len() as u64);
                            fields.extend(ids.iter().map(|id| *id as u64));
                        }
                        fields
                    }
                    Book(command) => {
                        use terri_core::command::BookCommand;
                        match command {
                            BookCommand::AutoPurchase { quote } => vec![
                                64,
                                id_digest(&quote.title),
                                u64::from(quote.price),
                                quote.home.shelf.0,
                                u64::from(quote.home.slot),
                                u64::from(quote.next_copy_id),
                            ],
                            BookCommand::Sell { quote } => vec![
                                65,
                                u64::from(quote.copy.0),
                                quote.shelf.0,
                                u64::from(quote.price),
                            ],
                            BookCommand::Recover { copy } => vec![66, u64::from(*copy)],
                            BookCommand::Purchase { title, shelf } => {
                                vec![22, id_digest(title), shelf.map_or(u64::MAX, u64::from)]
                            }
                            BookCommand::Transfer { copy, shelf } => {
                                vec![23, u64::from(*copy), shelf.map_or(u64::MAX, u64::from)]
                            }
                            BookCommand::Read {
                                agent,
                                object,
                                action,
                                title,
                                front,
                            } => vec![
                                24,
                                u64::from(*agent),
                                u64::from(*object),
                                id_digest(action),
                                id_digest(title),
                                u64::from(*front),
                            ],
                        }
                    }
                    SetDeathEnabled(enabled) => vec![17, u64::from(*enabled)],
                    SetBedAssignment { agent, place } => match place {
                        Some((bed, ordinal)) => {
                            vec![19, *agent as u64, 1, *bed as u64, *ordinal as u64]
                        }
                        None => vec![19, *agent as u64, 0],
                    },
                    Select(id) => vec![0, id.map_or(u64::MAX, |id| id as u64)],
                    UseObject {
                        agent,
                        object,
                        interaction,
                    } => vec![1, *agent as u64, *object as u64, *interaction as u64],
                    CancelIntents { agent } => vec![2, *agent as u64],
                    SetSpeed(speed) => vec![3, *speed as u64],
                    TalkTo {
                        agent,
                        target,
                        interaction,
                    } => vec![4, *agent as u64, *target as u64, *interaction as u64],
                    UseObjectFirst {
                        agent,
                        object,
                        interaction,
                    } => vec![5, *agent as u64, *object as u64, *interaction as u64],
                    TalkToFirst {
                        agent,
                        target,
                        interaction,
                    } => vec![6, *agent as u64, *target as u64, *interaction as u64],
                    PlaceObject {
                        object,
                        x,
                        y,
                        facing,
                    } => vec![
                        7,
                        *object as u64,
                        *x as u64,
                        *y as u64,
                        facing.code() as u64,
                    ],
                    FitWindow { axis, x, y, model } => vec![
                        20,
                        axis.code() as u64,
                        *x as u64,
                        *y as u64,
                        model.id() as u64,
                    ],
                    RemoveWindow { axis, x, y } => {
                        vec![21, axis.code() as u64, *x as u64, *y as u64]
                    }
                    SetWallEdge { axis, x, y, state } => vec![
                        8,
                        axis.code() as u64,
                        *x as u64,
                        *y as u64,
                        state.code() as u64,
                    ],
                    // [FL-command]: a staged floor change is part of the
                    // world the digest describes, as a staged wall edit is.
                    SetFloor { x, y, covering } => {
                        vec![15, *x as u64, *y as u64, *covering as u64]
                    }
                    // [FM-tie]: and so is a staged family tie.
                    SetFamilyTie { who, to, relation } => vec![
                        16,
                        *who as u64,
                        *to as u64,
                        relation.map_or(u64::MAX, |relation| relation.code() as u64),
                    ],
                    // By the id the save stores rather than the index, so a
                    // save and load cannot move the digest; `u64::MAX` for an
                    // index that names nothing, which loads as one that still
                    // names nothing.
                    BuyObject {
                        definition,
                        x,
                        y,
                        facing,
                    } => vec![
                        9,
                        self.world
                            .get_resource::<Content>()
                            .and_then(|content| content.0.objects.get(*definition as usize))
                            .map_or(u64::MAX, |object| id_digest(&object.id)),
                        *x as u64,
                        *y as u64,
                        facing.code() as u64,
                    ],
                    // A doorway writes a 1 and its line, none writes a 0, so
                    // every command's fields end where they must: a room's
                    // words can never run on into the next command's.
                    BuildRoom {
                        x0,
                        y0,
                        x1,
                        y1,
                        doorway,
                    } => {
                        let mut fields = vec![10, *x0 as u64, *y0 as u64, *x1 as u64, *y1 as u64];
                        match doorway {
                            Some(line) => fields.extend([
                                1,
                                line.axis.code() as u64,
                                line.x as u64,
                                line.y as u64,
                            ]),
                            None => fields.push(0),
                        }
                        fields
                    }
                    SellObject { object } => vec![11, *object as u64],
                    // [CS-save]: by the personality's and the traits' ids,
                    // an index naming nothing as `u64::MAX`; the name is in
                    // nobody's hash row.
                    AddHousemate {
                        personality,
                        traits,
                        ..
                    } => {
                        let content = self.world.get_resource::<Content>();
                        let mut row = vec![
                            14,
                            content
                                .and_then(|content| {
                                    content.0.personalities.get(*personality as usize)
                                })
                                .map_or(u64::MAX, |personality| id_digest(&personality.id)),
                            traits.len() as u64,
                        ];
                        row.extend(traits.iter().map(|&index| {
                            content
                                .and_then(|content| content.0.traits.get(index as usize))
                                .map_or(u64::MAX, |worn| id_digest(&worn.id))
                        }));
                        row
                    }
                    AddHousemateWithInstinct {
                        personality,
                        traits,
                        instinct,
                        ..
                    } => {
                        let content = self.world.get_resource::<Content>();
                        let mut row = vec![
                            18,
                            u64::from(*instinct),
                            content
                                .and_then(|content| {
                                    content.0.personalities.get(*personality as usize)
                                })
                                .map_or(u64::MAX, |personality| id_digest(&personality.id)),
                            traits.len() as u64,
                        ];
                        row.extend(traits.iter().map(|&index| {
                            content
                                .and_then(|content| content.0.traits.get(index as usize))
                                .map_or(u64::MAX, |worn| id_digest(&worn.id))
                        }));
                        row
                    }
                    // [ES-atomic]: as a move-in, by the personality's and
                    // the traits' ids with the name in no row. A kept
                    // personality and an unknown one differ by the marker.
                    EditHousemate {
                        sim,
                        personality,
                        traits,
                        ties,
                        ..
                    } => {
                        let content = self.world.get_resource::<Content>();
                        let mut row = vec![
                            22,
                            u64::from(*sim),
                            u64::from(personality.is_some()),
                            personality.map_or(u64::MAX, |index| {
                                content
                                    .and_then(|content| content.0.personalities.get(index as usize))
                                    .map_or(u64::MAX, |personality| id_digest(&personality.id))
                            }),
                            traits.len() as u64,
                        ];
                        row.extend(traits.iter().map(|&index| {
                            content
                                .and_then(|content| content.0.traits.get(index as usize))
                                .map_or(u64::MAX, |worn| id_digest(&worn.id))
                        }));
                        row.push(ties.len() as u64);
                        for (relative, relation) in ties {
                            row.push(u64::from(*relative));
                            row.push(
                                relation.map_or(u64::MAX, |relation| u64::from(relation.code())),
                            );
                        }
                        row
                    }
                    // A purchase as `BuyObject` hashes it, then its
                    // colourway as `SetColourway` hashes one.
                    BuyObjectInColourway {
                        definition,
                        x,
                        y,
                        facing,
                        colourway,
                    } => {
                        let content = self.world.get_resource::<Content>();
                        vec![
                            13,
                            content
                                .and_then(|content| content.0.objects.get(*definition as usize))
                                .map_or(u64::MAX, |object| id_digest(&object.id)),
                            *x as u64,
                            *y as u64,
                            facing.code() as u64,
                            content
                                .filter(|content| {
                                    (*colourway as usize) < content.0.colourways.len()
                                })
                                .map_or(u64::MAX, |_| *colourway as u64),
                        ]
                    }
                    // As `BuyObject`: an index the pack has no colourway
                    // for saves as none and restores as `u32::MAX`, so it
                    // hashes as one value on both sides of a Load.
                    SetColourway { object, colourway } => vec![
                        12,
                        *object as u64,
                        self.world
                            .get_resource::<Content>()
                            .filter(|content| (*colourway as usize) < content.0.colourways.len())
                            .map_or(u64::MAX, |_| *colourway as u64),
                    ],
                };
                for field in fields {
                    hasher.write_u64(field);
                }
            }
        }

        // [SL-save]: the indices sales have retired. Two worlds with the same
        // entities but different retired indices hand the next spawn
        // different indices, so this tells them apart. Appended last.
        let retired = self
            .world
            .get_resource::<placement::sale::RetiredIndices>()
            .map_or(&[][..], |retired| retired.as_slice());
        hasher.write_u64(retired.len() as u64);
        for &index in retired {
            hasher.write_u64(u64::from(index));
        }

        // [RC-save]: each placed object's colourway, written only when some
        // object has one, so a world with every object as drawn hashes as it
        // did before colourways. Appended last.
        let mut colourways = Vec::new();
        if let Some(mut query) = self.world.try_query::<(Entity, &terri_core::Colourway)>() {
            for (entity, colourway) in query.iter(&self.world) {
                colourways.push((entity.index_u32(), colourway.0));
            }
        }
        colourways.sort_unstable();
        if !colourways.is_empty() {
            hasher.write_bytes(b"object-colourway-v1");
            hasher.write_u64(colourways.len() as u64);
            for (entity, colourway) in colourways {
                hasher.write_u64(u64::from(entity));
                hasher.write_u64(u64::from(colourway));
            }
        }

        mortality::hash(&self.world, &mut hasher);
        save::v15::hash(&self.world, &mut hasher);
        waiting::hash(&self.world, &mut hasher);
        let instincts = save::self_preservation::capture(&self.world);
        if !instincts.is_empty() {
            hasher.write_bytes(b"self-preservation-v1");
            hasher.write_u64(instincts.len() as u64);
            for (index, instinct) in instincts {
                hasher.write_u64(u64::from(index));
                hasher.write_u64(u64::from(instinct));
            }
        }
        let offsets = save::chronotype::capture(&self.world);
        if !offsets.is_empty() {
            hasher.write_bytes(b"chronotype-offsets-v1");
            hasher.write_u64(offsets.len() as u64);
            for (index, offset) in offsets {
                hasher.write_u64(u64::from(index));
                hasher.write_u64(offset as i64 as u64);
            }
        }
        // [ES-personality]: effects are runtime-editable now, so every
        // behavior-bearing field is in the digest. Sparse, like the
        // chronotype block, so worlds without personalities hash as before.
        // Exact bits, as `domestic::hash` writes cleanliness: these are
        // stored multipliers, not accumulated positions, so a one-step
        // change is a real difference and must not fall inside a 1e-4
        // `write_f32` bucket.
        let effects = edit::personality_rows(&self.world);
        if !effects.is_empty() {
            hasher.write_bytes(b"personality-effects-v1");
            hasher.write_u64(effects.len() as u64);
            for (index, personality) in effects {
                hasher.write_u64(u64::from(index));
                for value in personality.drain {
                    hasher.write_u64(u64::from(value.to_bits()));
                }
                for value in personality.satisfaction {
                    hasher.write_u64(u64::from(value.to_bits()));
                }
                let dispositions = personality.dispositions();
                hasher.write_u64(dispositions.len() as u64);
                for &(object, interaction, weight) in dispositions {
                    hasher.write_u64(u64::from(object.0));
                    hasher.write_u64(u64::from(interaction));
                    hasher.write_u64(u64::from(weight.to_bits()));
                }
            }
        }
        // [SK-save]: every person's practice, keyed on entity index and the
        // skill's id. Sparse, like the blocks above, so a world where nobody
        // holds any practice hashes as it did before skills. Exact bits:
        // practice is stored, and one f32 step can cross a level boundary.
        let rows = skills::hash_rows(&self.world);
        if !rows.is_empty() {
            let content = self.world.resource::<Content>().0;
            hasher.write_bytes(b"skills-v1");
            hasher.write_u64(rows.len() as u64);
            for (entity, skill, practice) in rows {
                hasher.write_u64(u64::from(entity));
                hasher.write_u64(id_digest(&content.skills[skill as usize].id));
                hasher.write_u64(u64::from(practice.to_bits()));
            }
        }
        // [OA-values]: every person's affinity values, keyed on entity
        // index and kind index. Sparse, like the blocks above, so a world
        // where nobody holds a value other than 0.0 hashes as it did before
        // affinities. Exact bits, as for practice: the values are stored,
        // not accumulated, so a one-step change is a real difference.
        let rows = affinity::hash_rows(&self.world);
        if !rows.is_empty() {
            hasher.write_bytes(b"affinities-v1");
            hasher.write_u64(rows.len() as u64);
            for (entity, kind, value) in rows {
                hasher.write_u64(u64::from(entity));
                hasher.write_u64(u64::from(kind));
                hasher.write_u64(u64::from(value.to_bits()));
            }
        }
        privacy::hash(&self.world, &mut hasher);
        let shyness = shyness::deviations(&self.world);
        if !shyness.is_empty() {
            hasher.write_u64(0x5348_594E_4553);
            hasher.write_u64(shyness.len() as u64);
            for (id, value) in shyness {
                hasher.write_u64(u64::from(id));
                hasher.write_u64(u64::from(value));
            }
        }
        domestic::hash(&self.world, &mut hasher);
        neglect::hash(&self.world, &mut hasher);
        dining::hash(&self.world, &mut hasher);
        targeted_cleanup::hash(&self.world, &mut hasher);
        if let Some(grime) = self.world.get_resource::<terri_core::grime::SavedGrime>() {
            grime.hash_into(&mut hasher);
        }
        if let Some(state) = chores::snapshot(&self.world) {
            state.hash_into(&mut hasher);
        }
        save::v6::hash(&self.world, &mut hasher);
        save::social::hash(&self.world, &mut hasher);
        burnt_meals::hash(&self.world, &mut hasher);
        fights::hash(&self.world, &mut hasher);
        social_conflicts::hash(&self.world, &mut hasher);
        careers::hash(&self.world, &mut hasher);
        honesty::hash(&self.world, &mut hasher);
        card_games::hash(&self.world, &mut hasher);
        neighborhood::hash(&self.world, &mut hasher);
        gatherings::hash(&self.world, &mut hasher);
        attendance::hash(&self.world, &mut hasher);
        player_actions::hash(&self.world, &mut hasher);
        recipe_actions::hash_activity(&self.world, &mut hasher);
        // The lot frame enters only once it differs from what the grid's
        // shape implies, so every older world hashes as it did.
        if let Some(frame) = lot_frame::frame(&self.world) {
            if frame != LotFrame::default() {
                hasher.write_bytes(b"lot-frame-v1");
                hasher.write_u64(u64::from(frame.origin.0));
                hasher.write_u64(u64::from(frame.origin.1));
                hasher.write_u64(u64::from(frame.purchased_area));
            }
        }
        // Bills (issue 298, [WB-determinism]): last, and only once a world
        // with a lot has counted something, so every older world hashes as
        // it did.
        bills::hash(&self.world, &mut hasher);
        // The lingering lift of liked furniture (issue 344): after the
        // bills, and only while some lift is fading, so every older world
        // hashes as it did.
        presence_fade::hash(&self.world, &mut hasher);
        // The score inputs the review window reads, only once some are held.
        careers::hash_inputs(&self.world, &mut hasher);
        careers::hash_input_sources(&self.world, &mut hasher);
        need_mood::hash(&self.world, &mut hasher);
        hobby_mood::hash(&self.world, &mut hasher);
        company_mood::hash(&self.world, &mut hasher);
        // Remembered topic preferences (issue 359): last, and only while
        // somebody remembers something, so every older world hashes as it
        // did.
        topic_memory::hash(&self.world, &mut hasher);
        // Illness (issue 380): after the topic memories, and only while the
        // setting is off or somebody is ill, so every older world hashes as
        // it did.
        illness::hash(&self.world, &mut hasher);
        // Sick days (illness slice 2): after illness, and only while
        // somebody is kept home or has a settled sick day, so every older
        // world hashes as it did.
        attendance::sick_days::hash(&self.world, &mut hasher);
        // Career minigames (issue 397): after sick days, and only while non-pristine,
        // so every older world hashes as it did.
        career_minigames::hash(&self.world, &mut hasher);
        hasher.finish()
    }
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

/// A content id as one digest word, for the world hash: the same id always
/// gives the same word, whatever position it holds in the pack.
fn id_digest(id: &str) -> u64 {
    let mut hasher = terri_core::FnvHasher::default();
    hasher.write_bytes(id.as_bytes());
    hasher.finish()
}

fn advance_clock(mut clock: ResMut<SimClock>) {
    clock.advance();
}

#[cfg(test)]
mod lot_tests {
    //! `Sim::new_from_lot` is a three-part mapping - grid size, wall
    //! tiles, placed objects - and each part is checked separately, per
    //! [L7] rule 3. The fixture is deliberately asymmetric everywhere it
    //! can be: a non-square lot, walls whose transposes are not walls,
    //! and placements whose object ids differ from their own positions in
    //! the list. [L26] is the recorded instance of a tidy fixture hiding
    //! an index-to-slot bug one layer down, and [L29] is the one where a
    //! fixture whose candidates agreed on the field being read made the
    //! read untestable.

    use super::*;
    use terri_core::{Footprint, Position, SmartObject, TileGrid};

    /// The clip names handed across the boundary are the pack's, in order.
    ///
    /// Returning an empty list, or one blank name, would leave the shell with
    /// nothing to fetch and every conversation silent, with no other symptom:
    /// the simulation would still draw pairs and still run for the right
    /// length. The mutation sweep found all three of those substitutions
    /// survived, which is what this pins.
    #[test]
    fn voice_clip_ids_are_the_packs_clip_ids_in_order() {
        let sim = Sim::new_from_shipped_lot();
        let expected: Vec<&str> = sim
            .world()
            .resource::<Content>()
            .0
            .voice_clips
            .iter()
            .map(|clip| clip.id.as_str())
            .collect();

        assert!(
            expected.len() >= 2,
            "the shipped pack needs a voice library for this to mean anything"
        );
        assert!(
            expected.iter().all(|id| !id.is_empty()),
            "a blank clip id names no file"
        );
        assert_eq!(
            sim.voice_clip_ids(),
            expected,
            "the ids must be the pack's own, in the index order the voice columns address"
        );
    }
    use terri_data::{CompiledLot, CompiledObject, CompiledPlacement, ObjectDefId};

    /// The definitions the fixture lots' placements point at, with
    /// `footprints[i]` belonging to `ObjectDefId(i)`.
    ///
    /// Three, because the fixtures place `ObjectDefId(2)` and a two-entry
    /// list would make that index a panic rather than a lookup. Index 1 is
    /// placed by nothing and is deliberately given an absurd rectangle by
    /// the callers below, so an implementation that looked a footprint up by
    /// the placement's POSITION in the list rather than by the id it names
    /// blocks a visibly wrong region instead of coincidentally the right one.
    fn object_defs(footprints: [Footprint; 3]) -> Vec<CompiledObject> {
        footprints
            .iter()
            .enumerate()
            .map(|(index, footprint)| CompiledObject {
                bill_daily: Vec::new(),
                indoor_only: false,
                default_interaction: 0,
                cooking_front: None,
                shelf_capacity: 0,
                shelf_access: vec![],
                metadata: None,
                seats: vec![],
                sleep_places: Vec::new(),
                seat_comfort_per_tick: 0.,
                id: format!("object_{index}"),
                name: format!("Object {index}"),
                presentation: None,
                sprite: 0,
                interactions: Vec::new(),
                footprint: *footprint,
                base_facing: terri_core::Facing::SouthEast,
                facing_sprites: terri_data::FacingSprites([Some(0), None, Some(2), None]),
                facing_foreground_sprites: terri_data::FacingSprites::NONE,
                roles: Vec::new(),
                action_sockets: Vec::new(),
                foreground_sprite: None,
                price: None,
            })
            .collect()
    }

    /// Every object one tile, which is what the three mapping tests below
    /// were written against and what all but one shipped object still is.
    fn one_tile_defs() -> Vec<CompiledObject> {
        object_defs([Footprint::SINGLE; 3])
    }

    /// A 6x4 lot: wider than it is tall, so a transposed `TileGrid::new`
    /// is visible; walls whose transposes and cross products are free, so
    /// a single-coordinate or swapped `set_blocked` is visible; and two
    /// placements at distinct positions carrying distinct definitions, so
    /// a definition collapsed to zero or a coordinate pair swapped is
    /// visible.
    fn a_lot() -> CompiledLot {
        CompiledLot {
            width: 6,
            height: 4,
            house: (6, 4),
            yard_look: [0.0, 1.0, 0.0],
            street_look: [0.0, 1.0, 0.0],
            front_door: None,
            walls: vec![(3, 2), (1, 0)],
            wall_edges: Vec::new(),
            placements: vec![
                CompiledPlacement {
                    object: ObjectDefId(2),
                    facing: terri_core::Facing::NorthWest,
                    x: 2.5,
                    y: 1.25,
                    sprite: 2,
                    action_sockets: Vec::new(),
                    foreground_sprite: None,
                },
                CompiledPlacement {
                    object: ObjectDefId(0),
                    facing: terri_core::Facing::SouthEast,
                    x: 4.0,
                    y: 3.5,
                    sprite: 0,
                    action_sockets: Vec::new(),
                    foreground_sprite: None,
                },
            ],
        }
    }

    /// Every (position, definition) pair in the world, sorted by entity
    /// index so the assertion can be exact.
    fn placed_objects(sim: &Sim) -> Vec<(f32, f32, ObjectDefId)> {
        let mut state = sim
            .world()
            .try_query::<(Entity, &Position, &SmartObject)>()
            .expect("Position and SmartObject are registered eagerly in Sim::new");
        let mut rows: Vec<(u32, f32, f32, ObjectDefId)> = state
            .iter(sim.world())
            .map(|(entity, pos, placed)| (entity.index_u32(), pos.x, pos.y, placed.0))
            .collect();
        rows.sort_by_key(|(index, _, _, _)| *index);
        rows.into_iter().map(|(_, x, y, def)| (x, y, def)).collect()
    }

    /// The facing guard in the spawn loop, exercised through the one
    /// path that decides: a placement whose compiled sprite DIFFERS
    /// from its definition's carries a `SpriteVariant`, and one whose
    /// sprite matches carries nothing. The fixture's two placements are
    /// one of each - sprite 2 against a definition sprite of 0, and
    /// sprite 0 against the same - so flipping the guard's `!=` swaps
    /// both outcomes and both assertions go red. The render-buffer test
    /// for the variant inserts the component directly and cannot see
    /// this decision.
    #[test]
    fn new_from_lot_gives_only_faced_placements_a_sprite_variant() {
        let lot = a_lot();
        let defs = one_tile_defs();
        assert_ne!(
            lot.placements[0].sprite, defs[2].sprite,
            "precondition: the first placement is faced"
        );
        assert_eq!(
            lot.placements[1].sprite, defs[0].sprite,
            "precondition: the second placement is plain"
        );

        let mut sim = Sim::new_from_lot(&lot, &defs);
        let mut variants: Vec<(f32, Option<u32>)> = {
            let world = sim.world_mut();
            let mut state =
                world.query::<(&Position, &SmartObject, Option<&terri_core::SpriteVariant>)>();
            state
                .iter(world)
                .map(|(pos, _, variant)| (pos.x, variant.map(|v| v.0)))
                .collect()
        };
        variants.sort_by(|a, b| a.0.total_cmp(&b.0));

        assert_eq!(
            variants,
            vec![(2.5, Some(2)), (4.0, None)],
            "the faced placement carries its resolved variant and the \
             plain one carries nothing - a flipped guard swaps both"
        );
    }

    #[test]
    fn placed_and_dynamic_objects_receive_exact_sockets_while_ordinary_objects_receive_none() {
        let mut lot = a_lot();
        let mut defs = one_tile_defs();
        defs[2].action_sockets = vec![terri_data::CompiledActionSocket {
            id: "seat".into(),
            x: -0.25,
            y: -0.25,
            facing: terri_data::CompiledSocketFacing::PositiveY,
        }];
        lot.placements[0].action_sockets = vec![terri_data::CompiledPlacementSocket {
            x: 2.75,
            y: 1.5,
            facing: terri_data::CompiledSocketFacing::NegativeY,
        }];
        let mut placed = Sim::new_from_lot(&lot, &defs);
        let placement_carriers: Vec<(f32, Option<Vec<terri_data::CompiledPlacementSocket>>)> = {
            let world = placed.world_mut();
            let mut query = world.query::<(&Position, Option<&ResolvedActionSockets>)>();
            query
                .iter(world)
                .map(|(position, sockets)| (position.x, sockets.map(|sockets| sockets.0.clone())))
                .collect()
        };
        assert!(placement_carriers.contains(&(
            2.5,
            Some(vec![terri_data::CompiledPlacementSocket {
                x: 2.75,
                y: 1.5,
                facing: terri_data::CompiledSocketFacing::NegativeY,
            }]),
        )));
        assert!(placement_carriers.contains(&(4.0, None)));

        let pack = terri_data::pack();
        let reading_chair = pack.find("reading_chair").expect("shipped reading chair");
        let fridge = pack.find("fridge").expect("shipped fridge");
        let mut dynamic = Sim::new_with_lot(20, 20);
        let chair = dynamic.spawn_object(Position { x: 7.25, y: 8.5 }, reading_chair);
        let ordinary = dynamic.spawn_object(Position { x: 10.0, y: 8.0 }, fridge);
        assert_eq!(
            dynamic
                .world()
                .get::<ResolvedActionSockets>(chair)
                .map(|sockets| sockets.0.as_slice()),
            Some(
                [terri_data::CompiledPlacementSocket {
                    x: 7.25,
                    y: 8.5,
                    facing: terri_data::CompiledSocketFacing::PositiveX,
                }]
                .as_slice()
            )
        );

        let mut wide_reader =
            test_content::object_sized("wide_reader", Vec::new(), Footprint { width: 4, depth: 2 });
        wide_reader.action_sockets = vec![terri_data::CompiledActionSocket {
            id: "seat".to_string(),
            x: 0.25,
            y: -0.25,
            facing: terri_data::CompiledSocketFacing::NegativeY,
        }];
        let wide_pack = test_content::pack(vec![wide_reader]);
        let mut wide_dynamic = test_content::sim_with(20, 20, wide_pack);
        let wide = wide_dynamic.spawn_object(Position { x: 7.25, y: 8.5 }, ObjectDefId(0));
        assert_eq!(
            wide_dynamic
                .world()
                .get::<ResolvedActionSockets>(wide)
                .map(|sockets| sockets.0.as_slice()),
            Some(
                [terri_data::CompiledPlacementSocket {
                    x: 9.0,
                    y: 8.75,
                    facing: terri_data::CompiledSocketFacing::NegativeY,
                }]
                .as_slice()
            ),
            "a dynamic asymmetric footprint resolves both centre terms through Sim::spawn_object"
        );

        assert!(
            dynamic
                .world()
                .get::<ResolvedActionSockets>(ordinary)
                .is_none(),
            "an object definition with no sockets must not receive a sentinel carrier"
        );
    }

    #[test]
    fn new_from_lot_sizes_the_grid_to_the_lot_rather_than_transposing_it() {
        let sim = Sim::new_from_lot(&a_lot(), &one_tile_defs());
        let grid = sim.world().resource::<TileGrid>();

        assert_eq!(grid.width(), 6);
        assert_eq!(grid.height(), 4);
        // The same claim through behaviour, so the two accessors above
        // cannot both be satisfied by a grid that is actually 4 by 6.
        assert!(grid.is_walkable(5, 3), "(5, 3) is the far corner of 6x4");
        assert!(!grid.is_walkable(3, 5), "(3, 5) is outside a 6x4 lot");
    }

    /// Historical wall cells become ordinary editable perimeters. Their exact
    /// coordinates still matter; transposed cells must not gain those barriers.
    #[test]
    fn new_from_lot_blocks_every_declared_wall_and_not_its_transpose() {
        let lot = a_lot();
        let sim = Sim::new_from_lot(&lot, &one_tile_defs());
        let grid = sim.world().resource::<TileGrid>();

        assert!(!lot.walls.is_empty(), "a lot with no walls blocks nothing");
        let historical = Sim::new_from_historical_lot(&lot, &one_tile_defs());
        for &(x, y) in &lot.walls {
            assert!(
                !historical
                    .world()
                    .resource::<TileGrid>()
                    .is_walkable(x as i32, y as i32),
                "frozen constructor retains the old cell body"
            );
            assert!(
                grid.is_walkable(x as i32, y as i32),
                "materialized cell interior at ({x}, {y}) is editable ground"
            );
            for (axis, ex, ey) in [
                (terri_core::layout::EdgeAxis::Vertical, x, y),
                (terri_core::layout::EdgeAxis::Vertical, x + 1, y),
                (terri_core::layout::EdgeAxis::Horizontal, x, y),
                (terri_core::layout::EdgeAxis::Horizontal, x, y + 1),
            ] {
                assert_eq!(
                    sim.world()
                        .resource::<terri_core::layout::SavedLayout>()
                        .state_of(terri_core::layout::WallLine { axis, x: ex, y: ey }),
                    terri_core::layout::WallState::Wall
                );
            }
        }
        // The transposes and the cross products of the two declared
        // walls, none of which is a wall. Without these, blocking
        // `(y, x)` or blocking a whole row or column would pass.
        for (x, y, why) in [
            (2, 3, "(2, 3) is (3, 2) transposed"),
            (0, 1, "(0, 1) is (1, 0) transposed"),
            (3, 0, "x alone must not block a tile"),
            (1, 2, "y alone must not block a tile"),
        ] {
            assert!(grid.is_walkable(x, y), "{why}");
        }
        for (a, b) in [
            ((1, 3), (2, 3)),
            ((0, 1), (0, 2)),
            ((2, 0), (3, 0)),
            ((1, 1), (1, 2)),
        ] {
            assert!(
                grid.can_cross(a, b),
                "transposed coordinates and full rows/columns must not gain wall edges"
            );
        }
    }

    /// The one-tile half of [F3]: a placement's own tile is impassable, so a
    /// sim paths round the furniture rather than through it.
    #[test]
    fn new_from_lot_blocks_the_tile_every_object_stands_on() {
        let sim = Sim::new_from_lot(&a_lot(), &one_tile_defs());
        let grid = sim.world().resource::<TileGrid>();

        // The two placements are at (2.5, 1.25) and (4.0, 3.5), so their
        // tiles are (2, 1) and (4, 3) - fractional on purpose, so a tile
        // taken from the raw coordinate rather than its floor is visible.
        assert!(
            !grid.is_walkable(2, 1),
            "the object at (2.5, 1.25) sits on (2, 1)"
        );
        assert!(
            !grid.is_walkable(4, 3),
            "the object at (4.0, 3.5) sits on (4, 3)"
        );
        // And their transposes, so a swapped pair is visible here too.
        assert!(grid.is_walkable(1, 2), "(1, 2) is (2, 1) transposed");
        assert!(
            grid.is_walkable(3, 0),
            "(3, 0) is a wall's cross product, not an object"
        );
    }

    /// A 7x5 lot holding ONE object at the fractional coordinates
    /// `(2.5, 1.25)`, so its origin tile is `(2, 1)`, plus one wall well
    /// clear of it at `(6, 0)` so walls and footprints are seen to coexist.
    ///
    /// Purpose-built rather than `a_lot` widened, because every tile around
    /// the rectangle has to be free for the test below to assert it walkable,
    /// and in `a_lot` the tile below the second column is a wall - which
    /// would make "a 2x1 is one tile deep" pass for the wrong reason.
    fn a_wide_lot() -> CompiledLot {
        CompiledLot {
            width: 7,
            height: 5,
            house: (7, 5),
            yard_look: [0.0, 1.0, 0.0],
            street_look: [0.0, 1.0, 0.0],
            front_door: None,
            walls: vec![(6, 0)],
            wall_edges: Vec::new(),
            placements: vec![CompiledPlacement {
                object: ObjectDefId(2),
                facing: terri_core::Facing::NorthWest,
                x: 2.5,
                y: 1.25,
                sprite: 2,
                action_sockets: Vec::new(),
                foreground_sprite: None,
            }],
        }
    }

    /// **A 2x1 footprint blocks BOTH of its tiles**, and every other
    /// assertion in this module is satisfied by an implementation that blocks
    /// only the origin - which is exactly why this test exists rather than an
    /// extra line on the one above.
    ///
    /// Four things are pinned, and each names a different way to get the
    /// rectangle wrong:
    ///
    /// - `(3, 1)` is blocked. **The only assertion here that a
    ///   block-the-origin-only mapping fails.**
    /// - `(4, 1)` is walkable, so "blocks two tiles" is distinguishable from
    ///   "blocks the rest of the row".
    /// - `(2, 2)` and `(3, 2)` are walkable, so a 2x1 read as 1x2 or as 2x2 -
    ///   a transposed or squared rectangle - is visible.
    /// - `(1, 1)` is walkable, so a rectangle extending -x from the origin
    ///   instead of +x is visible. [F2] fixes the direction and nothing else
    ///   in the codebase would notice it reversed.
    ///
    /// The definitions give `ObjectDefId(1)` a 4x4 rectangle that nothing
    /// places, so a lookup by the placement's position in the list rather
    /// than by the id it names blocks `(2..6, 1..5)` and fails three of the
    /// assertions rather than passing by luck.
    #[test]
    fn new_from_lot_blocks_every_tile_of_a_multi_tile_footprint_and_nothing_past_it() {
        let defs = object_defs([
            Footprint::SINGLE,
            Footprint { width: 4, depth: 4 },
            Footprint { width: 2, depth: 1 },
        ]);
        let sim = Sim::new_from_lot(&a_wide_lot(), &defs);
        let grid = sim.world().resource::<TileGrid>();

        assert!(
            !grid.is_walkable(2, 1),
            "the origin tile must be blocked; every 1x1 test already says so"
        );
        assert!(
            !grid.is_walkable(3, 1),
            "a 2x1 footprint must block its SECOND tile too, and this is the \
             one assertion here that an origin-only mapping fails"
        );
        assert!(
            grid.is_walkable(4, 1),
            "(4, 1) is one past the rectangle and must stay walkable, or the \
             mapping is blocking the row rather than the footprint"
        );
        assert!(
            grid.is_walkable(2, 2),
            "a 2x1 footprint is one tile DEEP; blocking (2, 2) means width and \
             depth are transposed or the rectangle is square"
        );
        assert!(
            grid.is_walkable(3, 2),
            "and that holds under the second column as well"
        );
        assert!(
            grid.is_walkable(1, 1),
            "the rectangle runs +x from the origin, not -x - [F2]"
        );
        // Materialization keeps the wall as an edge around its former cell.
        assert!(
            grid.is_walkable(6, 0) && !grid.can_cross((6, 0), (6, 1)),
            "the declared wall's southern perimeter must still block"
        );
    }

    #[test]
    fn new_from_lot_spawns_each_placement_at_its_own_position_and_definition() {
        assert_eq!(
            placed_objects(&Sim::new_from_lot(&a_lot(), &one_tile_defs())),
            vec![(2.5, 1.25, ObjectDefId(2)), (4.0, 3.5, ObjectDefId(0))],
            "each placement must reach the world with its own coordinates \
             and its own definition; a shared definition means the id is \
             not being carried, and swapped coordinates mean x and y are \
             transposed on the way in"
        );
    }

    #[test]
    fn the_shipped_lot_loads_its_wall_edges_door_ring_and_all_of_its_objects() {
        use terri_core::layout::{EdgeAxis, WallEdge};

        // Exercise the entry point used by WASM. Placements must retain their
        // authored mapping; literal boundaries below pin the reviewed floor
        // plan independently of what the content pack happens to contain.
        let lot = &terri_data::pack().lot;
        let sim = Sim::new_from_shipped_lot();
        let grid = sim.world().resource::<TileGrid>();

        assert_eq!(
            (grid.width(), grid.height()),
            (lot.width as usize, lot.height as usize)
        );
        assert_eq!(
            placed_objects(&sim),
            lot.placements
                .iter()
                .map(|placement| (placement.x, placement.y, placement.object))
                .collect::<Vec<_>>(),
            "every placement must keep its coordinates, definition and order"
        );
        assert!(
            placed_objects(&sim).len() >= 25,
            "goal item 8 calls for a home worth living in, written down as 25 \
             or more placed objects; got {}",
            placed_objects(&sim).len()
        );

        assert!(
            lot.walls.is_empty(),
            "interior walls no longer consume tiles"
        );
        // The 34 interior walls, 29 of them solid, and the house's 28
        // outside walls, all solid but the front door's line ([OS-walls]).
        assert_eq!(lot.wall_edges.len(), 34 + 28);
        assert_eq!(grid.blocked_edges().count(), 29 + 27);

        // Literal boundaries pin the reviewed house, including V(8,5), which
        // closes a bypass through the reclaimed former wall column, then the
        // house's east wall with the front door and its south wall.
        for (axis, fixed, range, doors) in [
            (EdgeAxis::Vertical, 8, 0..6, vec![2]),
            (EdgeAxis::Horizontal, 6, 0..16, vec![3, 13]),
            (EdgeAxis::Vertical, 6, 6..12, vec![9]),
            (EdgeAxis::Vertical, 12, 6..12, vec![8]),
            (EdgeAxis::Vertical, 16, 0..12, vec![2]),
            (EdgeAxis::Horizontal, 12, 0..16, vec![]),
        ] {
            for varying in range {
                let (x, y) = match axis {
                    EdgeAxis::Vertical => (fixed, varying),
                    EdgeAxis::Horizontal => (varying, fixed),
                };
                let edge = WallEdge {
                    axis,
                    x,
                    y,
                    doorway: doors.contains(&varying),
                };
                assert!(
                    lot.wall_edges.contains(&edge),
                    "missing reviewed edge {edge:?}"
                );
                let [from, to] = edge.cells();
                assert_eq!(grid.can_cross(from, to), edge.doorway, "{edge:?}");
                assert_eq!(grid.can_cross(to, from), edge.doorway, "{edge:?}");
                if edge.doorway {
                    assert!(grid.can_step(from, to) && grid.can_step(to, from));
                }
            }
        }

        // Every blocked cell now belongs to furniture. This catches retaining
        // invisible legacy wall tiles even when edge barriers work correctly.
        let mut occupied = std::collections::BTreeSet::new();
        for placement in &lot.placements {
            let footprint = terri_data::pack().object(placement.object).footprint;
            for y in placement.y as i32..placement.y as i32 + footprint.depth as i32 {
                for x in placement.x as i32..placement.x as i32 + footprint.width as i32 {
                    occupied.insert((x, y));
                }
            }
        }
        for y in 0..grid.height() as i32 {
            for x in 0..grid.width() as i32 {
                assert_eq!(
                    grid.is_walkable(x, y),
                    !occupied.contains(&(x, y)),
                    "tile ({x}, {y})"
                );
            }
        }

        // **The circulation is a RING, and this is what says so.**
        //
        // Plain reachability is already guaranteed by `compile`'s rule 3, so
        // asserting it again would say nothing. The ring is a stronger and
        // separate property: there are TWO routes between any pair of rooms,
        // so BLOCKING ANY ONE DOORWAY still leaves the whole house connected.
        // That is a fact about this floor plan rather than about the
        // validator, it is the reason the plan was drawn this way rather than
        // around a corridor, and losing it would be silent - the house would
        // still work, only worse.
        //
        // Written as "seal each doorway in turn and re-check", because that
        // is the claim. Two paths that merely both succeed would not be: on a
        // tree they would both succeed too, by sharing the one corridor.
        //
        // The counterfactual is the second half and it is what stops this
        // being vacuous. Sealing TWO doorways of the same room must cut that
        // room off - otherwise "sealing one is survivable" would be equally
        // true of a house with no walls in it at all.
        let ring = [
            ((7, 2), (8, 2)),
            ((3, 5), (3, 6)),
            ((13, 5), (13, 6)),
            ((5, 9), (6, 9)),
            ((11, 8), (12, 8)),
        ];
        let probes = [
            (1, 1),  // kitchen
            (9, 2),  // living room
            (3, 8),  // bedroom
            (8, 8),  // study
            (13, 7), // bathroom
        ];
        for (from, to) in ring {
            let mut cut = grid.clone();
            cut.set_edge_blocked(from, to, true);
            for probe in probes {
                // No `|| probe == probes[0]` escape: `find_path` returns
                // `Some(empty)` when from == to, so the kitchen probe against
                // itself is already satisfied by the real call. A guard there
                // would be dead code that looked like a special case.
                assert!(
                    cut.find_path(probes[0], probe).is_some(),
                    "with the doorway {from:?} -> {to:?} sealed, {probe:?} is cut \
                     off from the kitchen; the circulation is a tree rather \
                     than a ring and one blocked door strands a room"
                );
            }
        }
        // The bedroom's two doorways are H(3,6) and V(6,9). Seal both and it
        // has to become unreachable, or the ring test above is measuring a
        // house whose walls do nothing.
        let mut sealed_bedroom = grid.clone();
        sealed_bedroom.set_edge_blocked((3, 5), (3, 6), true);
        sealed_bedroom.set_edge_blocked((5, 9), (6, 9), true);
        assert!(
            sealed_bedroom.find_path((1, 1), (3, 8)).is_none(),
            "with both of the bedroom's doorways sealed it must be cut off; \
             still reachable means there is a third way in and the ring above \
             is not the structure being tested"
        );

        // And the bathroom is genuinely approachable, stated as a path to a
        // tile beside the shower rather than as a hole in a wall.
        //
        // `find_path_adjacent_to_tile` rather than `find_path`, and the change
        // is the point rather than a workaround: since [F3] the shower's own
        // tile is impassable, so `find_path` to it returns `None` for a reason
        // that has nothing to do with the doorway. What a sim actually needs
        // is a tile BESIDE the shower, which is what selection asks for. The
        // shower is 1x1, hence the one-tile form.
        assert!(
            !grid.is_walkable(14, 6),
            "the shower's own tile must be solid, or the adjacency below is \
             not testing what it claims"
        );
        assert!(
            grid.find_path_adjacent_to_tile((1, 1), (14, 6)).is_some(),
            "the shower must be approachable from the far corner of the kitchen"
        );

        // **The double bed is the 2x2 object, and all four of its tiles are
        // solid.** Literal coordinates for the same reason as the doorways
        // above. The depth axis matters as much as the width: a rule that
        // walked `width` twice would leave (0, 9) and (1, 9) walkable and a
        // sim would path straight through the bed, which is the transposition
        // trap in [L34] wearing a footprint.
        for tile in [(0, 8), (1, 8), (0, 9), (1, 9)] {
            assert!(
                !grid.is_walkable(tile.0, tile.1),
                "the double bed covers {tile:?} and it must be solid"
            );
        }
        assert!(
            grid.is_walkable(1, 7) && grid.is_walkable(1, 10),
            "both sleeping sides need a walkable approach"
        );
    }
}

#[cfg(test)]
mod household_tests {
    //! `spawn_household` is a mapping from compiled content to components,
    //! and every field is load-bearing for a different consumer: `SimId`
    //! for relationships and the save file, `SimName` for the needs
    //! panel, `Personality` for three systems, the needs array for the
    //! opening minute.

    use super::*;
    use terri_core::{Agent, NeedId, Needs, Personality, Position, SimId, SimName};

    fn people() -> (
        Vec<terri_data::CompiledPersonality>,
        Vec<terri_data::CompiledHouseholdMember>,
    ) {
        // Two archetypes and two sims wearing them CROSSED - each sim
        // wears the OTHER one's index - so a spawn that handed member N
        // personality N is visible ([L34]). Every multiplier and level is
        // pairwise distinct for the same reason.
        let personalities = vec![
            terri_data::CompiledPersonality {
                cleanliness: 0.5,
                id: "a".into(),
                drain: [1.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
                satisfaction: [1.0, 0.75, 1.0, 1.0, 1.0, 1.0, 1.0],
                dispositions: vec![(terri_core::ObjectDefId(3), 1, 0.25)],
                chronotype_offset_ticks: 0,
                description: String::new(),
            },
            terri_data::CompiledPersonality {
                cleanliness: 0.5,
                id: "b".into(),
                drain: [1.0, 1.0, 2.25, 1.0, 1.0, 1.0, 1.0],
                satisfaction: [1.0, 1.0, 1.0, 1.125, 1.0, 1.0, 1.0],
                dispositions: vec![],
                chronotype_offset_ticks: 0,
                description: String::new(),
            },
        ];
        let household = vec![
            terri_data::CompiledHouseholdMember {
                name: "Terri".into(),
                personality: 1,
                x: 3.5,
                y: 2.25,
                needs: [62.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0],
                // Distinct lists, one of them empty, so the hobby test
                // below can tell "copied per member" from "one list
                // stamped on everybody" ([L34]).
                hobbies: vec!["whittling".to_string()],
                traits: vec![],
                career: None,
            },
            terri_data::CompiledHouseholdMember {
                name: "Doug".into(),
                personality: 0,
                x: 5.0,
                y: 6.0,
                needs: [100.0, 83.0, 100.0, 100.0, 100.0, 100.0, 55.0],
                hobbies: vec![],
                traits: vec![],
                career: None,
            },
        ];
        (personalities, household)
    }

    #[test]
    fn spawn_household_maps_every_field_and_issues_ids_in_declaration_order() {
        let (personalities, household) = people();
        let mut sim = Sim::new_with_lot(8, 8);
        sim.spawn_household(&personalities, &household, &[]);

        let world = sim.world_mut();
        let mut state = world
            .try_query::<(&SimId, &SimName, &Position, &Needs, &Personality)>()
            .expect("all five components are registered eagerly in Sim::new");
        let mut rows: Vec<_> = state
            .iter(world)
            .map(|(id, name, pos, needs, personality)| {
                (
                    id.0,
                    name.0.clone(),
                    (pos.x, pos.y),
                    *needs,
                    personality.clone(),
                )
            })
            .collect();
        rows.sort_by_key(|(id, ..)| *id);

        assert_eq!(rows.len(), 2, "one spawn per member, no extras");

        let (id, name, pos, needs, personality) = &rows[0];
        assert_eq!(
            (*id, name.as_str()),
            (0, "Terri"),
            "declaration order fixes SimId 0"
        );
        assert_eq!(*pos, (3.5, 2.25), "coordinates land verbatim, not snapped");
        assert_eq!(needs.get(NeedId::Hunger), 62.0);
        assert_eq!(needs.get(NeedId::Comfort), 100.0);
        // The CROSS: Terri wears archetype "b", so a spawn that used the
        // member's own index would hand her "a" and fail here.
        assert_eq!(personality.drain[NeedId::Hygiene.index()], 2.25);
        assert_eq!(personality.satisfaction[NeedId::Bladder.index()], 1.125);

        let (id, name, _, needs, personality) = &rows[1];
        assert_eq!((*id, name.as_str()), (1, "Doug"));
        assert_eq!(needs.get(NeedId::Comfort), 55.0);
        assert_eq!(personality.drain[NeedId::Hunger.index()], 1.5);
        assert_eq!(
            personality.disposition(terri_core::ObjectDefId(3), 1),
            0.25,
            "the disposition list must arrive on the sim wearing archetype a"
        );

        let mut agents = world
            .try_query_filtered::<&SimId, With<Agent>>()
            .expect("Agent is registered");
        assert_eq!(agents.iter(world).count(), 2, "each member is an Agent");

        // The M2e pair rides per member: Terri's whittling against
        // Doug's empty list is what tells "copied per member" from "one
        // list stamped on everybody" ([L34]), and both ledgers open at
        // zero because a life is judged from move-in day.
        let mut m2e = world
            .try_query::<(&SimId, &terri_core::Hobbies, &terri_core::Satisfaction)>()
            .expect("both registered eagerly in Sim::new");
        let mut pairs: Vec<(u32, Vec<String>, f32)> = m2e
            .iter(world)
            .map(|(id, hobbies, ledger)| (id.0, hobbies.0.clone(), ledger.value()))
            .collect();
        pairs.sort_by_key(|(id, ..)| *id);
        assert_eq!(
            pairs,
            vec![(0, vec!["whittling".to_string()], 50.0), (1, vec![], 50.0),],
            "hobbies are the member's own and satisfaction starts neutral"
        );
    }

    #[test]
    fn spawn_household_supports_the_full_six_member_roster_in_order() {
        let (personalities, seed) = people();
        let household: Vec<_> = (0..terri_data::MAX_HOUSEHOLD_SIZE)
            .map(|index| {
                let mut member = seed[index % seed.len()].clone();
                member.name = format!("Person {}", index + 1);
                member
            })
            .collect();
        let mut sim = Sim::new_with_lot(8, 8);
        sim.spawn_household(&personalities, &household, &[]);

        let world = sim.world_mut();
        let mut state = world
            .try_query::<(&SimId, &SimName)>()
            .expect("registered eagerly");
        let mut rows: Vec<_> = state
            .iter(world)
            .map(|(id, name)| (id.0, name.0.clone()))
            .collect();
        rows.sort_by_key(|(id, _)| *id);

        assert_eq!(
            rows,
            vec![
                (0, "Person 1".into()),
                (1, "Person 2".into()),
                (2, "Person 3".into()),
                (3, "Person 4".into()),
                (4, "Person 5".into()),
                (5, "Person 6".into()),
            ],
            "stable ids follow declaration order through the full supported capacity"
        );
    }

    /// The shipped household, played with nobody at the controls, never
    /// strands anybody and never strands an object.
    ///
    /// Two invariants over the real house, and they are the two faces of
    /// one bug ([L-cleanup-removes-only-what-it-owns]):
    ///
    /// * **Nobody uses an object with no target.** `tick_interactions`
    ///   counts an interaction down only while its sim still carries the
    ///   `Target` it walked to. A sim holding `Eating` alone sits where it
    ///   is for good and never releases what it reserved - and with one
    ///   toilet in the house that is the whole household's bladder. It
    ///   happened at tick 1799 the first time the household was given more
    ///   traits, and nothing failed: the unit tests passed and the page
    ///   looked fine for its first half hour.
    /// * **No object is reserved with nobody coming.** The same bug, met
    ///   across the room instead of beside the object, leaves no `Eating`
    ///   at all: the sim walks its leftover path as a stroll and the object
    ///   stays claimed. Checked after every tick with no grace period,
    ///   because this household never produces even a one-tick gap; a system
    ///   that introduces one has to decide that on purpose.
    ///
    /// This is the net under content changes. It asserts invariants over the
    /// real household rather than golden values, so rebalancing the house
    /// does not break it and breaking an invariant does. 2400 ticks is two
    /// simulated days of shift starts, which is where the race lives.
    #[test]
    fn the_shipped_household_never_strands_a_sim_or_an_object() {
        use std::collections::BTreeSet;
        use terri_core::{Eating, Reserved, SimName, SmartObject, Target};

        let mut sim = Sim::new_from_shipped_lot();
        let mut interactions_seen = 0u32;
        let mut reservations_seen = 0u32;
        for tick in 0..2400u32 {
            sim.tick();
            let world = sim.world_mut();

            let mut claimed: BTreeSet<Entity> = BTreeSet::new();
            let mut agents = world.query::<(&SimName, Option<&Eating>, Option<&Target>)>();
            for (name, eating, target) in agents.iter(world) {
                if let Some(target) = target {
                    claimed.insert(target.object);
                }
                if let Some(eating) = eating {
                    interactions_seen += 1;
                    assert!(
                        target.is_some(),
                        "tick {tick}: {} is using an object with no target and will never \
                         stop ({eating:?})",
                        name.0
                    );
                }
            }

            let mut objects = world.query_filtered::<Entity, (With<SmartObject>, With<Reserved>)>();
            for object in objects.iter(world) {
                reservations_seen += 1;
                assert!(
                    claimed.contains(&object),
                    "tick {tick}: {object:?} is reserved and nobody's target names it"
                );
            }
        }
        assert!(
            interactions_seen > 1000 && reservations_seen > 1000,
            "the household must actually be using things for this to mean anything \
             ({interactions_seen} interaction ticks, {reservations_seen} reservation ticks)"
        );
    }

    #[test]
    fn the_shipped_lot_spawns_the_shipped_household() {
        // Through `new_from_shipped_lot`, which is the entry point the page
        // uses, so what is pinned is the wiring from pack to world rather
        // than the helper alone. Names are read from the pack rather than
        // restated, so re-authoring the household is not a test edit HERE;
        // the roster itself is pinned in terri-data.
        let mut sim = Sim::new_from_shipped_lot();
        let pack = terri_data::pack();
        assert!(
            pack.household.len() >= 3,
            "the shipped household is the fixture; an empty one proves nothing"
        );

        let world = sim.world_mut();
        let mut state = world
            .try_query::<(&SimId, &SimName)>()
            .expect("registered eagerly");
        let mut rows: Vec<(u32, String)> = state
            .iter(world)
            .map(|(id, name)| (id.0, name.0.clone()))
            .collect();
        rows.sort_by_key(|(id, _)| *id);

        let expected: Vec<(u32, String)> = pack
            .household
            .iter()
            .enumerate()
            .map(|(i, member)| (i as u32, member.name.clone()))
            .collect();
        assert_eq!(rows, expected);
    }
}

#[cfg(test)]
#[cfg(test)]
mod overlay_read_tests {
    //! The `?debug=1` overlay's own accessors. Nothing in the
    //! simulation reads them back, so a stub returning a constant is
    //! invisible to every behavioural test - which is exactly what the
    //! CI sweep found. Each one is pinned here against a fixture where
    //! two sims hold DIFFERENT states, so an accessor that ignores the
    //! index it was handed (the `==`-to-`!=` mutant) is visible too.

    use super::*;
    use terri_core::{Agent, Blocked, Intent, IntentQueue, Position, Restless};

    /// Two sims: one stalled both ways with two orders queued, one
    /// perfectly free with none. Returns their raw indices in that
    /// order.
    fn two_sims() -> (Sim, u32, u32) {
        let mut sim = Sim::new_with_lot(8, 8);
        let mut queue = IntentQueue::default();
        let fridge = sim.world_mut().spawn(()).id();
        queue.push(Intent {
            cleanup: None,
            chore: None,
            object: fridge,
            interaction: 0,
        });
        queue.push(Intent {
            cleanup: None,
            chore: None,
            object: fridge,
            interaction: 1,
        });
        let stuck = sim
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, Blocked, Restless, queue))
            .id()
            .index_u32();
        let free = sim
            .world_mut()
            .spawn((Agent, Position { x: 5.0, y: 5.0 }, IntentQueue::default()))
            .id()
            .index_u32();
        (sim, stuck, free)
    }

    /// A sim in MOTION has no stall reason, whatever markers it still
    /// carries - `Restless` is what sent it wandering, so it rides
    /// along for the whole stroll and would otherwise contradict the
    /// panel's own "doing: walking" one line above.
    #[test]
    fn a_sim_that_is_doing_something_reports_no_stall_reason() {
        let mut sim = Sim::new_with_lot(8, 8);
        let strolling = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 1.0, y: 1.0 },
                Restless,
                terri_core::Path {
                    steps: vec![(2, 1)],
                    cursor: 0,
                },
            ))
            .id()
            .index_u32();
        assert_eq!(
            sim.stall_reason_of(strolling),
            None,
            "a wanderer is not stalled - the marker is why it LEFT"
        );

        // Every other busy shape, one at a time, so a check that
        // covered only walking is visible. Each spawns with a stall
        // marker deliberately set, which is exactly the stale state
        // the running game showed.
        let eating = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 2.0 },
                Blocked,
                terri_core::Eating {
                    object: terri_core::ObjectDefId(0),
                    interaction: 0,
                    remaining_ticks: 5,
                },
            ))
            .id()
            .index_u32();
        let at_work = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 3.0, y: 3.0 },
                Restless,
                terri_core::AtWork {
                    remaining_ticks: 40,
                },
            ))
            .id()
            .index_u32();
        let reserved = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 4.0, y: 4.0 },
                Restless,
                terri_core::Reserved,
            ))
            .id()
            .index_u32();
        // The remaining four, so that EVERY term of the busy check has
        // a sim whose only busy state is that one. Without all eight,
        // an `||` flipped to `&&` between two untested neighbours
        // survives - which is exactly what the sweep found when this
        // test covered four.
        let target_of = sim.world_mut().spawn(()).id();
        let committed = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 5.0, y: 5.0 },
                Restless,
                terri_core::Target {
                    object: target_of,
                    interaction: 0,
                },
            ))
            .id()
            .index_u32();
        let talking = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 6.0, y: 6.0 },
                Restless,
                terri_core::Socialising {
                    interaction: 0,
                    partner: target_of,
                    remaining_ticks: 10,
                },
            ))
            .id()
            .index_u32();
        let stepping = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 7.0, y: 7.0 },
                Restless,
                terri_core::StepWork {
                    remaining_ticks: 12,
                },
            ))
            .id()
            .index_u32();
        let commuting = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 1.0, y: 7.0 },
                Restless,
                terri_core::Commuting::Outbound,
            ))
            .id()
            .index_u32();
        for (index, what) in [
            (eating, "eating"),
            (at_work, "at work"),
            (reserved, "reserved for a talk"),
            (committed, "committed to a target"),
            (talking, "in a conversation"),
            (stepping, "working a chain step"),
            (commuting, "commuting to work"),
        ] {
            assert_eq!(
                sim.stall_reason_of(index),
                None,
                "a sim {what} is not stalled"
            );
        }
    }

    #[test]
    fn the_stall_reason_names_both_markers_and_only_for_the_sim_asked() {
        let (sim, stuck, free) = two_sims();
        assert_eq!(
            sim.stall_reason_of(stuck).as_deref(),
            Some("waiting on something in use; found nothing worth doing"),
            "both markers, joined, in that order"
        );
        assert_eq!(
            sim.stall_reason_of(free),
            None,
            "a sim nothing holds back reads as no reason at all"
        );
        assert_eq!(sim.stall_reason_of(9999), None, "and a stale index too");
    }

    /// Each marker alone, because the joined string above is satisfied
    /// by an implementation that always writes both.
    #[test]
    fn each_marker_produces_only_its_own_phrase() {
        let mut sim = Sim::new_with_lot(8, 8);
        let blocked = sim
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, Blocked))
            .id()
            .index_u32();
        let restless = sim
            .world_mut()
            .spawn((Agent, Position { x: 2.0, y: 2.0 }, Restless))
            .id()
            .index_u32();
        assert_eq!(
            sim.stall_reason_of(blocked).as_deref(),
            Some("waiting on something in use")
        );
        assert_eq!(
            sim.stall_reason_of(restless).as_deref(),
            Some("found nothing worth doing")
        );
    }

    /// TWO orders rather than one, so a constant 1 is visible, and a
    /// queueless sim rather than only an empty queue, so the absent
    /// component's zero is exercised as well.
    #[test]
    fn queued_orders_counts_this_sims_own_queue() {
        let (sim, stuck, free) = two_sims();
        assert_eq!(sim.queued_orders_of(stuck), 2);
        assert_eq!(sim.queued_orders_of(free), 0, "an empty queue is none");
        assert_eq!(sim.queued_orders_of(9999), 0, "and a stale index is none");

        let mut bare = Sim::new_with_lot(4, 4);
        let queueless = bare
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }))
            .id()
            .index_u32();
        assert_eq!(
            bare.queued_orders_of(queueless),
            0,
            "no component at all is none, not a panic"
        );
    }
}

#[cfg(test)]
mod determinism_tests {
    use super::*;
    use crate::test_content::shipped_fridge;
    use terri_core::{Agent, Eating, NeedId, Needs, Position};

    fn build_scenario() -> Sim {
        build_scenario_with_historical_layout(None, Content(terri_data::pack()))
    }

    fn build_scenario_with_historical_layout(
        layout: Option<terri_core::layout::SavedLayout>,
        content: Content,
    ) -> Sim {
        let mut sim = Sim::new_with_lot_and_content(24, 24, content);
        if let Some(layout) = layout {
            sim.world.remove_resource::<terri_core::rooms::SavedRooms>();
            sim.world.remove_resource::<rooms::RoomMap>();
            sim.world.insert_resource(rooms::RoomReferenceMode::Legacy);
            sim.world.remove_resource::<world_geometry::WorldSurfaces>();
            sim.world.insert_resource(layout);
        }
        // The shipped fridge, deliberately: the golden vector below is
        // only a statement about the game if the scenario is built out of
        // the content the game ships.
        sim.world_mut()
            .spawn((Position { x: 18.0, y: 14.0 }, shipped_fridge()));
        for i in 0..8 {
            // Both targets use the same public creation seam. Identity and
            // weighted instinct draws are part of this current-runtime vector.
            sim.spawn_agent(
                Position {
                    x: 1.0 + i as f32,
                    y: 1.0,
                },
                30.0 + i as f32 * 5.0,
            );
        }
        sim
    }

    fn pre_balance_content() -> Content {
        // Restore the exact authored inputs changed by this balance pass.
        // The historical control receives them before public person creation.
        let mut pack = terri_data::pack().clone();
        // Published main had no conversation subjects.
        pack.topics = test_content::without_subjects(&pack.topics);
        pack.decay_per_tick = [0.062, 0.051, 0.072, 0.102, 0.026, 0.048, 0.032];
        pack.need_mood = terri_data::NeedMoodTuning::HISTORICAL;
        pack.tuning.walk_ticks_per_tile = terri_data::Tuning::SHIPPED_WALK_TICKS_PER_TILE;
        let historical_clips = [31u32, 25, 33, 33, 29, 36, 33, 33, 31, 35, 46, 38];
        assert_eq!(pack.voice_clips.len(), historical_clips.len());
        for (clip, ticks) in pack.voice_clips.iter_mut().zip(historical_clips) {
            clip.duration_ticks = ticks;
        }
        pack.tuning.relationship_gain_per_talk = 0.17;
        pack.tuning.fight_rules = FightRules::Published;
        pack.tuning.fight_chance_per_tick = 0.01;
        let chat = pack
            .social
            .iter_mut()
            .find(|action| action.id == "chat")
            .unwrap();
        assert_eq!(chat.duration_ticks, 21);
        chat.duration_ticks = 67;
        let social = chat
            .advertises
            .iter_mut()
            .find(|(need, _)| usize::from(*need) == NeedId::Social.index())
            .unwrap();
        assert_eq!(social.1, 31.5);
        social.1 = 50.25;
        let fun = chat
            .advertises
            .iter_mut()
            .find(|(need, _)| usize::from(*need) == NeedId::Fun.index())
            .unwrap();
        assert_eq!(fun.1, 3.15);
        fun.1 = 10.05;
        if let Some(fight) = pack.social.iter_mut().find(|action| action.id == "fight") {
            fight.duration_ticks = 67;
        }
        for object in &mut pack.objects {
            for action in &mut object.interactions {
                if action.id == "attend_correspondence" {
                    assert!(action
                        .advertises
                        .iter()
                        .any(
                            |(need, amount)| usize::from(*need) == NeedId::Social.index()
                                && *amount == 24.0
                        ));
                    action
                        .advertises
                        .retain(|(need, _)| usize::from(*need) != NeedId::Social.index());
                }
            }
        }
        Content(Box::leak(Box::new(pack)))
    }

    /// The entity indices `world_hash`'s query yields in raw ECS order,
    /// with no sorting applied. This is precisely the order the hash must
    /// NOT be sensitive to, so comparing it between two worlds is how the
    /// layout test below proves it is exercising a real ordering
    /// difference rather than passing decoratively.
    fn raw_iteration_order(sim: &Sim) -> Vec<u32> {
        let mut state = sim
            .world()
            .try_query::<(Entity, &Position, Option<&Needs>)>()
            .expect("every component in the hash query must be registered");
        state
            .iter(sim.world())
            .map(|(entity, _, _)| entity.index_u32())
            .collect()
    }

    /// An entity-free world advanced to `ticks`, for the guards below.
    ///
    /// Ticking it is load-bearing. `world_hash` writes the clock before
    /// the entity rows, so an *unticked* empty world differs from any
    /// ticked world by the clock term alone: the guard would then pass
    /// even if the row block emitted nothing at all, which is the exact
    /// failure it was written to prevent. See lessons-learned [L7].
    fn empty_world_at(ticks: usize) -> Sim {
        let mut sim = Sim::new_with_lot(24, 24);
        for _ in 0..ticks {
            sim.tick();
        }
        sim
    }

    /// Asserts `sim`'s hash is not simply an empty world's, holding
    /// every other term in the digest constant so only the entity rows
    /// can account for the difference. Guards the [L3] trap: if any
    /// queried component were unregistered, `try_query` would yield zero
    /// rows and the equality tests would pass by comparing two identical
    /// empty hashes - permanently green while testing nothing.
    fn assert_hash_sees_entities(sim: &Sim, ticks: usize) {
        let empty = empty_world_at(ticks);
        assert_eq!(
            sim.world().resource::<SimClock>().tick,
            empty.world().resource::<SimClock>().tick,
            "the empty world must sit at the same tick, or the clock term \
             alone makes this guard pass and it checks nothing"
        );
        assert_ne!(
            sim.world_hash(),
            empty.world_hash(),
            "world hash equals an empty world's at the same tick; the hash \
             is seeing no entities"
        );
    }

    fn lowest_indexed_agent(sim: &Sim) -> Entity {
        let mut state = sim
            .world()
            .try_query_filtered::<Entity, With<Agent>>()
            .expect("Agent must be registered");
        state
            .iter(sim.world())
            .min_by_key(|entity| entity.index_u32())
            .expect("the scenario spawns agents")
    }

    /// The world's PRNG exists and is seeded from `content/tuning.toml`,
    /// which is the [D-3] claim that "randomness must not mean
    /// nondeterminism" rests on. A generator seeded from a wall clock, or
    /// from a constant somebody typed, would satisfy every other test in
    /// this module.
    ///
    /// Read through `Sim::new_with_lot` rather than by reaching into
    /// `Sim::new`, because that is what every caller uses.
    ///
    /// The `assert_ne` is the vacuity guard: comparing against the tuned
    /// seed alone would also be satisfied by a generator seeded from
    /// literally anything, if the comparison were computed the same wrong
    /// way twice. A second seed that must NOT match is what excludes it.
    #[test]
    fn the_worlds_prng_is_seeded_from_the_tuned_rng_seed() {
        use terri_core::SimRng;

        let sim = Sim::new_with_lot(8, 8);
        let mut world_rng = sim.world().resource::<SimRng>().clone();
        let seed = terri_data::pack().tuning.rng_seed;

        let mut tuned = SimRng::from_seed(seed);
        let mut other = SimRng::from_seed(seed.wrapping_add(1));
        let from_world: Vec<u32> = (0..4).map(|_| world_rng.next_u32()).collect();

        assert_ne!(
            from_world[0], from_world[1],
            "a frozen generator would satisfy the rest of this test"
        );
        assert_ne!(
            from_world,
            (0..4).map(|_| other.next_u32()).collect::<Vec<_>>(),
            "the world's generator must not agree with a DIFFERENT seed, \
             or this test cannot tell the tuned value from any other"
        );
        assert_eq!(
            from_world,
            (0..4).map(|_| tuned.next_u32()).collect::<Vec<_>>(),
            "the world's generator must be the one content/tuning.toml's \
             rng_seed produces, and must not have been advanced before any \
             system ran"
        );
    }

    /// The two components M1b Task 4 added are registered by `Sim::new`
    /// itself, before any system has run.
    ///
    /// **This world is deliberately never ticked**, which is the whole
    /// mechanism: running the schedule initialises every system's query
    /// and registers their components as a side effect, so a ticked world
    /// would report success no matter what `Sim::new` did. `try_query` is
    /// the read that cares - it returns `None` on any unregistered
    /// component rather than registering on demand, which is [L3] - and
    /// several fixtures in this crate `expect` it.
    ///
    /// `Selected` has no reader at all until Task 5's command drain, so
    /// this is the only thing constraining its registration line.
    #[test]
    fn the_components_m1b_added_are_registered_before_any_system_runs() {
        use terri_core::{IntentQueue, Selected};

        let sim = Sim::new_with_lot(8, 8);
        assert!(
            sim.world()
                .try_query_filtered::<Entity, With<Selected>>()
                .is_some(),
            "Selected is not registered, so try_query returns None and \
             every fixture that reads it panics for the wrong reason"
        );
        assert!(
            sim.world()
                .try_query_filtered::<Entity, With<IntentQueue>>()
                .is_some(),
            "IntentQueue is not registered"
        );
        // The guard on the guard: a component this world has genuinely
        // never heard of must come back None, or `try_query` is not the
        // discriminating read this test assumes it is and both assertions
        // above would hold for an empty registration list.
        #[derive(Component)]
        struct NeverRegistered;
        assert!(
            sim.world()
                .try_query_filtered::<Entity, With<NeverRegistered>>()
                .is_none(),
            "try_query answered for a component nothing ever registered, \
             so it cannot tell a registered component from an unregistered \
             one and this test proves nothing"
        );
    }

    #[test]
    fn identical_scenarios_produce_identical_world_hashes() {
        const TICKS: usize = 500;

        let mut a = build_scenario();
        let mut b = build_scenario();

        for _ in 0..TICKS {
            a.tick();
            b.tick();
        }

        // Guard against the empty-hash trap before asserting equality.
        // Any test that can pass on empty input needs an assertion that
        // the input was not empty. See lessons-learned [L3] and [L7].
        assert_hash_sees_entities(&a, TICKS);

        assert_eq!(
            a.world_hash(),
            b.world_hash(),
            "simulation diverged; determinism is broken"
        );
    }

    #[test]
    fn hash_observes_relationships_and_sim_ids() {
        use terri_core::{Relationships, SimId};

        // The same frozen-world shape as
        // `hash_observes_entity_state_not_only_the_clock`, for the same
        // reason: nothing ticks, so the only term that can move the
        // digest is the one this test moves.
        let mut sim = build_scenario();
        let baseline = sim.world_hash();
        let agent = lowest_indexed_agent(&sim);

        // A feeling forms: the digest must move. Restoring an EMPTY
        // component must restore it - a sim who has met nobody and a sim
        // carrying no component behave identically, so they must hash
        // identically, or the digest depends on archaeology.
        let mut warm = Relationships::default();
        warm.bump(SimId(7), 0.5);
        sim.world_mut().entity_mut(agent).insert(warm);
        let with_feeling = sim.world_hash();
        assert_ne!(baseline, with_feeling, "world_hash ignores Relationships");
        sim.world_mut()
            .entity_mut(agent)
            .insert(Relationships::default());
        assert_eq!(
            baseline,
            sim.world_hash(),
            "an empty Relationships must hash exactly like no component"
        );

        // WHO the feeling is about is part of the state, not only that
        // one exists - two sims warm toward different people must not
        // collide.
        let mut warm_to_other = Relationships::default();
        warm_to_other.bump(SimId(8), 0.5);
        sim.world_mut().entity_mut(agent).insert(warm_to_other);
        assert_ne!(
            with_feeling,
            sim.world_hash(),
            "world_hash ignores WHO a relationship points at"
        );
        sim.world_mut().entity_mut(agent).remove::<Relationships>();
        assert_eq!(baseline, sim.world_hash());

        // And the key space itself: the same world with a different
        // SimId on one sim is a different world, per the M2c exclusion
        // note's promise that ids enter the digest the day relationships
        // do.
        sim.world_mut().entity_mut(agent).insert(SimId(41));
        let labelled = sim.world_hash();
        assert_ne!(baseline, labelled, "world_hash ignores SimId");
        sim.world_mut().entity_mut(agent).insert(SimId(42));
        assert_ne!(
            labelled,
            sim.world_hash(),
            "world_hash ignores WHICH SimId a sim carries"
        );
    }

    #[test]
    fn hash_observes_entity_state_not_only_the_clock() {
        // The other tests all move the clock, and world_hash writes the
        // clock as well as the entity rows, so a digest difference there
        // never isolates which term produced it. This test never ticks:
        // the clock is frozen, the entity set is frozen, and the only
        // thing that changes is one field on one entity. That makes it
        // the only test in the suite that can see the row block at all.
        //
        // Mutation-verified: without this, deleting the whole row
        // collection from world_hash, or just the two position writes,
        // or just the need writes, leaves every other test green.
        //
        // It checks that SOME need reaches the digest.
        // `hash_observes_every_need_not_only_hunger` below is what checks
        // that all seven do.
        let mut sim = build_scenario();
        let baseline = sim.world_hash();
        let agent = lowest_indexed_agent(&sim);

        sim.world_mut().get_mut::<Position>(agent).unwrap().x += 1.0;
        assert_ne!(baseline, sim.world_hash(), "world_hash ignores Position.x");
        sim.world_mut().get_mut::<Position>(agent).unwrap().x -= 1.0;
        assert_eq!(
            baseline,
            sim.world_hash(),
            "restoring state must restore the digest"
        );

        sim.world_mut().get_mut::<Position>(agent).unwrap().y += 1.0;
        assert_ne!(baseline, sim.world_hash(), "world_hash ignores Position.y");
        sim.world_mut().get_mut::<Position>(agent).unwrap().y -= 1.0;
        assert_eq!(
            baseline,
            sim.world_hash(),
            "restoring state must restore the digest"
        );

        let hunger = sim.world().get::<Needs>(agent).unwrap().get(NeedId::Hunger);
        sim.world_mut()
            .get_mut::<Needs>(agent)
            .unwrap()
            .set(NeedId::Hunger, hunger + 1.0);
        assert_ne!(baseline, sim.world_hash(), "world_hash ignores Needs");
    }

    /// [OA-values], Review focus 4: a person holding 0.0 for every kind
    /// hashes as one with no `Affinities` component, so a world where
    /// nobody holds a value hashes as it did before affinities. The
    /// shipped household is built twice, once with every person at all
    /// zeros (the state a save with an empty affinity list restores) and
    /// once with the component removed from everyone. The guard: one
    /// value on one person moves the digest, so the equality is not a hash
    /// that never reads the component.
    #[test]
    fn a_world_with_no_affinity_values_hashes_as_before() {
        let household = |zeros: bool| {
            let mut sim = Sim::new_from_shipped_lot();
            let people: Vec<Entity> = sim
                .world_mut()
                .query_filtered::<Entity, With<Agent>>()
                .iter(sim.world())
                .collect();
            assert!(!people.is_empty());
            for person in people {
                let mut person = sim.world_mut().entity_mut(person);
                if zeros {
                    person.insert(terri_core::Affinities::from_values(vec![0.0; 4]));
                } else {
                    person.remove::<terri_core::Affinities>();
                }
            }
            sim
        };
        let without = household(false).world_hash();
        let mut zeros = household(true);
        assert_eq!(zeros.world_hash(), without, "all zeros hashes as none");
        let agent = lowest_indexed_agent(&zeros);
        zeros
            .world_mut()
            .entity_mut(agent)
            .insert(terri_core::Affinities::from_values(vec![
                0.0, 0.0, 0.5, 0.0,
            ]));
        assert_ne!(zeros.world_hash(), without, "one value is seen");
    }

    /// [OA-values]: the digest sees a value to the last bit, which kind it
    /// is for, and whose it is.
    #[test]
    fn the_hash_sees_an_affinity_value_and_its_owner() {
        let mut sim = build_scenario();
        let first = lowest_indexed_agent(&sim);
        let second = {
            let mut state = sim
                .world()
                .try_query_filtered::<Entity, With<Agent>>()
                .unwrap();
            state
                .iter(sim.world())
                .filter(|entity| *entity != first)
                .min_by_key(|entity| entity.index_u32())
                .unwrap()
        };
        let set = |sim: &mut Sim, who: Entity, values: Vec<f32>| {
            sim.world_mut()
                .entity_mut(who)
                .insert(terri_core::Affinities::from_values(values));
        };
        let base = sim.world_hash();
        let value = 0.625f32;
        set(&mut sim, first, vec![0.0, value, 0.0, 0.0]);
        let held = sim.world_hash();
        assert_ne!(held, base, "a value");
        set(
            &mut sim,
            first,
            vec![0.0, f32::from_bits(value.to_bits() + 1), 0.0, 0.0],
        );
        assert_ne!(sim.world_hash(), held, "one f32 step of a value");
        set(&mut sim, first, vec![0.0, -value, 0.0, 0.0]);
        assert_ne!(sim.world_hash(), held, "the sign of a value");
        set(&mut sim, first, vec![0.0, 0.0, value, 0.0]);
        let other_kind = sim.world_hash();
        assert_ne!(other_kind, held, "the same value for another kind");
        set(&mut sim, first, vec![0.0, value, 0.0, 0.0]);
        assert_eq!(sim.world_hash(), held, "restored");

        set(&mut sim, first, vec![0.0; 4]);
        assert_eq!(sim.world_hash(), base);
        set(&mut sim, second, vec![0.0, value, 0.0, 0.0]);
        let moved = sim.world_hash();
        assert_ne!(moved, base);
        assert_ne!(moved, held, "the same value held by someone else");
    }

    #[test]
    fn hash_observes_every_need_not_only_hunger() {
        // Written when hunger was the only need that decayed, the only
        // one an interaction filled and the only one selection scored, so
        // that every other test in the workspace would have stayed green
        // with the other six levels absent from the digest. Task 7 made
        // all seven decay, so the golden vector would now move if a level
        // went missing - but only for a need whose rate is non-zero, and
        // only in that one scenario. This test still isolates each level
        // one at a time, on a frozen clock, which is the only thing here
        // that can name WHICH one stopped reaching the digest.
        //
        // Causal rather than comparative, per docs/testing-protocol.md
        // rule 3: perturb exactly one level, require the digest to move,
        // restore it, and require the digest to come back. Restoring is
        // what rules out a hash that merely reacts to being touched.
        let mut sim = build_scenario();
        let baseline = sim.world_hash();
        let agent = lowest_indexed_agent(&sim);

        for id in NeedId::ALL {
            let before = sim.world().get::<Needs>(agent).unwrap().get(id);
            // Downwards, so a need already sitting at NEED_MAX moves
            // instead of being clamped back to where it started.
            sim.world_mut()
                .get_mut::<Needs>(agent)
                .unwrap()
                .set(id, before - 1.0);
            assert_ne!(
                baseline,
                sim.world_hash(),
                "world_hash ignores the {} level",
                id.as_str()
            );
            sim.world_mut()
                .get_mut::<Needs>(agent)
                .unwrap()
                .set(id, before);
            assert_eq!(
                baseline,
                sim.world_hash(),
                "restoring the {} level must restore the digest",
                id.as_str()
            );
        }
    }

    /// The golden vector. Everything else in this module compares two
    /// digests computed by the same binary, which pins reproducibility
    /// but says nothing about the value itself. From Task 8 onward
    /// `world_hash` is exported across the WASM boundary and JavaScript
    /// depends on it, so the digest is a published format: a change to
    /// the hash's encoding, to the field order, to the FNV constants, or
    /// to what the simulation computes over 100 ticks would otherwise be
    /// completely invisible to the suite.
    ///
    /// **If this number changes, that is a finding, not a rebase
    /// artifact.** Update it only when you can name the simulation
    /// behaviour change that moved it, and say so in the commit message.
    /// An unexplained change means the sim is no longer computing what it
    /// computed before, which is exactly the bug this vector exists to
    /// surface.
    ///
    /// It covers **one** platform pair for free: CI runs on Linux and
    /// this machine is Windows, so a divergence in float arithmetic or
    /// iteration order between those two shows up here.
    ///
    /// It does **not** cover the platform pair Task 8 actually created,
    /// which is native versus wasm32. This test runs natively on both
    /// sides of the Linux/Windows comparison, so wasm is not among them.
    /// That gap is concrete rather than theoretical: `write_f32` calls
    /// `f32::round`, which is round-half-away-from-zero in Rust and does
    /// not map to wasm's round-half-to-even `f32.nearest`, so rustc emits
    /// a different code path there - and every position and every one of
    /// the seven need levels in this digest passes through it.
    ///
    /// The boundary is covered by
    /// `reproduces the native golden world hash across the wasm boundary`
    /// in web/tests/bridge.test.ts, which rebuilds this exact scenario
    /// through the JavaScript API and compares against the same constant.
    /// Keep the boundary vector synchronized and verify a fresh release-Wasm
    /// build before claiming agreement. Native execution alone is insufficient.
    #[test]
    fn world_hash_matches_its_golden_vector() {
        const TICKS: usize = 100;
        // Moved deliberately at Task 7's content-driven decay, and this
        // time it is a SIMULATION change rather than an encoding one.
        // Every need now drains at the rate `content/tuning.toml`
        // declares for it, so the six levels that used to sit pinned at
        // their spawn value for all 100 ticks now fall - six of the seven
        // per-entity f32s in every agent's row move, on every tick. The
        // digest's shape is untouched.
        //
        // Positions and hunger are unchanged: the fridge advertises
        // hunger only, so nothing the other six do can reach scoring, and
        // the same eight agents still eat at the same ticks. Only the
        // levels moved.
        //
        // Previous values: 0x6C37_57F1_8481_75C1 (Task 6, at the
        // Hunger-to-Needs encoding change), 0xEF60_1D50_4790_5825 before
        // that.
        //
        // Measured on wasm32 as well as natively, per [L13], rather than
        // assumed to carry across: the two agree. The boundary copy lives
        // in web/tests/bridge.test.ts.
        //
        // **M1b Task 3b did NOT move it, and that is worth knowing rather
        // than reassuring.** Selection changed from Euclidean distance to
        // A* path length, which is a real behaviour change, and this
        // scenario cannot see it: one object means there is nothing to
        // rank, and the only agent that ever claims it is still walking
        // its 30 tiles at tick 100 - movement always used A*, so its
        // position is identical either way. The metric is pinned by
        // `an_object_behind_a_wall_loses_to_a_further_one_the_agent_can_walk_to`
        // instead. Recorded as [L36]; do not read this vector as covering
        // how candidates are ordered.
        //
        // **M1c Task 3 did not move it either, for the same reason, and
        // that was predicted to be otherwise.** Selection became a
        // softmax-weighted draw rather than an argmax - the milestone's
        // central change - and this scenario still cannot see it. There
        // is one object, so every agent that gets a candidate at all gets
        // exactly one, and a one-candidate draw has one answer at every
        // temperature and every seed. `sample_softmax` even computes the
        // same weight for it, `exp(0.0)`, which is exactly 1.0 on every
        // target.
        //
        // That last sentence is load-bearing rather than trivia: it is
        // why this vector stays safe to compare across native and wasm32
        // now that selection calls `exp`. A scenario with two live
        // candidates would put a libm result inside the digest's causal
        // chain, and `f32::exp` is a platform call with no cross-target
        // bit-identity guarantee - the same hazard `score_advertisement`
        // avoids by refusing `powf`. **Anybody adding a second object to
        // this scenario is changing what this vector is exposed to, not
        // just what it covers.** Weighted selection is pinned by
        // `a_higher_scoring_object_is_chosen_more_often_and_a_lower_one_still_sometimes`
        // and by the two tie tests, all of which are robust to a
        // last-bit difference.
        //
        // **Correction, 2026-10-17:** the two paragraphs above predate the
        // wander candidate, and their reason no longer holds. Selection
        // does not call `sample_softmax` or `f32::exp`: `select_action`
        // pushes a wander candidate after every other candidate and weighs
        // them through `critical_choices::critical_choice_probabilities`,
        // whose paths call `f64::exp` in `autonomy`, so one object no
        // longer means one candidate. The conclusion no longer holds
        // either. `build_scenario` spawns its agents through
        // `Sim::spawn_agent`, which gives each one a `SimId`, and a probe
        // found each of the 12 decisions over its 100 ticks held seven
        // social candidates beside the wander candidate, so `f64::exp`
        // results are in the digest's causal chain. Agreement between
        // native and wasm32 on this vector is a measurement each time it is
        // checked, not a guarantee. The fridge still never becomes a
        // candidate, because both of its actions are chains with a
        // preparation step and there is no counter here. The later
        // paragraphs that describe agents claiming the fridge or being
        // outbid for it predate the staged snack change, and those that
        // say the agents have no identity predate `5107826ba`; both are
        // historical. [L36] records the measurements.
        //
        // **M1c Task 4 did not move it either, and this time for a
        // SECOND, independent reason worth knowing.** [D-4] made every
        // interaction's length a sampled value and put a 25-tick floor
        // under it, which raises the fridge's snack from 15 ticks. This
        // scenario cannot see that because **no agent ever eats in it**:
        // the fridge sits 30 tiles from the nearest agent, movement
        // covers 0.25 tiles a tick, so arrival is at tick ~121 and this
        // vector stops at 100. Measured, not deduced - a probe over the
        // 100 ticks found no `Eating` component at any point and exactly
        // one agent still walking at the end.
        //
        // So the scenario is blind to durations AND to the PRNG draw
        // durations consume, on top of being blind to how candidates are
        // ranked. Read together with the two paragraphs above, that is a
        // statement about this fixture rather than about the milestone:
        // one object 30 tiles away exercises decay, movement and the
        // digest, and nothing else. **Anyone who wants this vector to
        // cover selection or duration has to change the scenario**, and
        // the paragraph above sets out what a second object would cost.
        //
        // **M1c Task 5 DID move it, and this is the first M1c change that
        // this scenario could see.** [D-5] sends a sim with nothing worth
        // doing for a stroll instead of leaving it standing still, and
        // seven of these eight agents have nothing worth doing from tick
        // one: the single fridge is claimed by the lowest-indexed agent
        // and every other agent skips a reserved object, so its best
        // score is nothing at all and it is marked restless. Those seven
        // now wander. Fourteen of the sixteen coordinates in the digest
        // move, on almost every tick.
        //
        // That is a behaviour change and it is the intended one. It also
        // means this vector now covers the seeded PRNG for the first
        // time, because a wander destination is drawn from it - so a
        // change to `SimRng`, to the draw ORDER, or to the wander
        // roll will now surface here rather than only in the unit tests.
        //
        // Previous value: 0x2FC6_69EF_A725_4F2D (Task 7's content-driven
        // decay, unmoved by M1b Task 3b and by M1c Tasks 3 and 4).
        //
        // **The [C2] fix did not move it, and that was predicted rather
        // than discovered.** Giving the television a `social` advert is a
        // content change that alters what the shipped house affords, but
        // this scenario holds ONE object and it is the fridge, so no
        // television advert can reach the digest: the seven need levels
        // still decay at the same rates, the same agent still eats at the
        // same tick, and nothing else was touched. Confirmed on both
        // targets after a wasm rebuild rather than assumed. This is [L36]
        // in its expected form - the vector is silent because the fixture
        // is blind to the change, not because the change did nothing, and
        // the behaviour it DOES have is pinned by the 12 000-tick trace in
        // docs/alpha-feel-notes.md and by
        // `every_declared_need_can_be_satisfied_by_some_interaction` in
        // terri-data.
        //
        // **The [C3] fix DID move it, and that is the whole point.**
        // Previous value: 0x5A49_3BA9_F7FB_F23B.
        //
        // Which of the two causes the assertion below asks about: **the
        // simulation no longer computes what it did**, deliberately. The
        // digest encoding is untouched.
        //
        // This scenario is the exact shape the fix changes, which is why it
        // is the one golden vector that could see it. `build_scenario` holds
        // **eight agents and one object**: agent 0 claims the object and the
        // other seven used to see an empty candidate list - the object was
        // filtered out of their query by `Without<Reserved>` - come out with
        // `best_seen` at negative infinity, and be marked `Restless`. Being
        // `Restless` is what `idle::wander` reads as permission to stroll,
        // and a wander destination is a PRNG draw, so seven spurious strolls
        // per tick were both moving those agents and consuming the seeded
        // random stream.
        //
        // After the fix the seven score the object they cannot have, are not
        // marked `Restless`, and stand and wait. So the vector moves for
        // three compounding reasons: different positions, a different number
        // of draws taken from `SimRng`, and therefore a different alignment
        // of every draw after them.
        //
        // Note the contrast with the [C2] entry this replaces: that fixture
        // was blind to a content change and the vector was correctly silent
        // ([L36]). Here the fixture is maximally sensitive, and a vector that
        // had NOT moved would have been the finding.
        //
        // **The alpha duration pass moved it again**, from
        // 0x822C_A9CD_3813_3321, and again the cause is "the simulation no
        // longer computes what it did" rather than a digest change.
        //
        // This scenario's one object is the fridge, whose `duration_ticks`
        // went from 15 to 30, so the agent that eats in it now eats for twice
        // as long and fills hunger at half the per-tick rate. Both the
        // position and the need levels of that agent differ at tick 100.
        // Unlike the [C2] case, this fixture is directly sensitive: the fridge
        // is the object it holds.
        //
        // **The adjacency change did NOT move it, and that is a blindness
        // rather than a reassurance** - [L36] again, in the form that needs
        // stating. Sims now path to a tile BESIDE an object instead of onto
        // it, which alters where every sim in the game finishes its walk. This
        // vector is silent about it because of arithmetic in the fixture:
        //
        //   the agents start at (1..8, 1) and the fridge is at (18, 14), so
        //   the walk is 17 + 13 = 30 tiles; at walk_ticks_per_tile = 4 that is
        //   120 ticks, and TICKS is 100.
        //
        // **No agent ever arrives.** The adjacent path differs from the
        // on-tile path only in its last step, so the first 100 ticks of
        // walking are identical tile for tile and the digest cannot see the
        // difference.
        //
        // What that means for whoever changes pathing next: this vector covers
        // route CHOICE - a different heuristic, a different tiebreak, a
        // different neighbour order all move it - and is blind to anything
        // about ARRIVAL. Do not read a green vector as coverage of the end of
        // a path. Raising TICKS above 120 would close it, at the cost of
        // rewriting the constant and every note attached to it.
        //
        // Measured on wasm32 as well as natively, per [L13], rather than
        // assumed to carry across: the two agree. The boundary copy lives
        // in web/tests/bridge.test.ts.
        // **And the needs retune moved it again**, from
        // 0xD993_6100_876C_D55A. Every one of the seven `decay_per_tick`
        // rates was slowed, and this fixture's digest includes need levels, so
        // all eight agents differ at tick 100 by construction. The most
        // directly sensitive change of the four the vector saw today.
        // **Habituation moved it, and this fixture is directly sensitive to it
        // for a reason the earlier notes here did not have to consider: the
        // digest now carries a fifth column.**
        //
        // Two things changed at once and both are real. The digest gained
        // habituation entries per agent, so a sim that has finished an
        // interaction hashes differently from one that has not; and scoring now
        // scales a repeated interaction's benefit, so what the eight agents
        // choose differs from tick to tick. Either alone would have moved it.
        //
        // Previous value: 0xCB2C_8122_2251_D840.
        //
        // Note the fixture is NOT blind to this the way it was blind to the
        // adjacency change: its agents reach nothing in 100 ticks, but the
        // habituation column is written for every agent on every tick whether
        // they arrive or not, and the empty-vector case is length-prefixed
        // rather than absent.
        //
        // **Object footprints did NOT move it, and that is a blindness rather
        // than a reassurance** - [L36] again, and the second time on the same
        // fixture. It was expected to move, because [F3] makes every footprint
        // tile impassable and that changes where sims can walk. Two properties
        // of this fixture, and not one, are what silence it:
        //
        //   - `build_scenario` calls `Sim::new_with_lot`, so no lot is loaded
        //     and nothing blocks any tile. Footprint blocking happens in
        //     `Sim::new_from_lot`, which this scenario never touches.
        //   - Its one object is the shipped FRIDGE, which is 1x1. The bed is
        //     the only wider object in shipped content, and the rectangle
        //     search reduces to the old single-tile search exactly - the
        //     heuristic `rect_distance(n, to, 1x1)` IS `Manhattan(n, to)` - so
        //     even a loaded lot would produce identical arithmetic for it.
        //
        // Either property alone would be enough to hide the change, which is
        // why both are written down: closing one of them does not close the
        // gap. What this vector still covers is unchanged; what it does not
        // cover now includes the whole of footprints. The rectangle search is
        // pinned in `terri-core`'s `grid.rs`, the blocking in `lot_tests`
        // here, and the two production call sites in `action.rs`.
        // **Moved by M2b's balance pass, and it is a SIMULATION change rather
        // than an encoding one.** `content/tuning.toml` raised `comfort`'s decay
        // from 0.021 to 0.032, and this digest includes all seven need levels
        // for every agent - so one of the seven columns in eight agent rows
        // differs at every tick from the first.
        //
        // What did NOT move it, and is worth writing down because it looks like
        // it should have: the five-room lot, the twenty-two new objects, and
        // the five re-tuned interactions. `build_scenario` calls
        // `Sim::new_with_lot`, so it never loads `content/lot.toml` at all, and
        // its one object is the shipped fridge, which this pass did not touch.
        // A vector built on a synthetic scenario is deliberately insensitive
        // to content it does not use; see [L36] for what that insensitivity
        // has already hidden once.
        //
        // **M2d moved it by ENCODING, not behaviour: the digest gained two
        // columns.** Every row gained a SimId (the in-band `u64::MAX`
        // sentinel in that earlier scenario, which spawned plain agents)
        // and a length-prefixed relationships list (then empty). The current
        // scenario uses public creation and retains real IDs and relationships.
        // Both columns are written
        // for every entity whether populated or not, which is exactly why
        // the vector moved with zero sims and zero feelings in the
        // fixture: the SHAPE is the published format, per the same
        // decision that fixed all seven need columns while only hunger
        // decayed. Nothing about what the eight agents do changed;
        // `identical_scenarios_produce_identical_world_hashes` and every
        // behavioural test passed untouched across this move.
        //
        // Read off the wasm32 failure after a rebuild per [L13] rather than
        // copied from native - the two agree, which is a measurement each
        // time. Previous values: 0xFB84_8515_2C59_2AD8 (habituation),
        // 0xCB2C_8122_2251_D840 before that.
        //
        // **And `contested_score_multiplier` moved it**, from
        // 0x7E3F_CBE2_7849_036C. This scenario is eight agents and one
        // fridge, so seven are outbid on every tick and the knob decides,
        // for each of them, whether wanting a thing it cannot have is enough
        // to stand still for.
        //
        // Measured at tick 100 across four values, which is what makes "this
        // fixture exercises the knob" a reading rather than a claim:
        //
        //   0.10 -> 7 restless, 7 blocked, 0x9CA3_2684_8584_1091
        //   0.40 -> 3 restless, 7 blocked, 0xEC57_7C0B_CF22_05E0
        //   0.75 -> 1 restless, 7 blocked, 0xEEE5_892C_001E_DD92
        //   1.00 -> 0 restless, 7 blocked, 0x7E3F_CBE2_7849_036C
        //
        // **The last line is the control, and it is exact.** At a multiplier
        // of 1.0 the digest is bit-identical to the value this constant held
        // before the knob existed, which is the arithmetic working out: 1.0
        // attenuates nothing, so every outbid sim waits, which is precisely
        // what the [C3] fix did on its own. The knob is a pure addition and
        // the movement below is caused by it alone.
        //
        // **M2d moved it again, by ENCODING**: every digest row gained a
        // SimId column (the in-band u64::MAX sentinel here - these agents
        // carry no identity) and a length-prefixed relationships list
        // (empty here). Both are written for every entity whether
        // populated or not - the SHAPE is the published format, per the
        // same decision that fixed all seven need columns while only
        // hunger decayed. The two movements merged from parallel
        // branches, so this value was the MERGED measurement, from
        // 0x390E_E443_81C5_4B7A.
        //
        // **M2e moved it once more, by ENCODING alone**: every row gained
        // a trailing satisfaction f32 - the in-band -1.0 sentinel here,
        // since these bare agents carry no ledger - written for every
        // entity per the published-shape rule above. BEHAVIOUR was
        // untouched, from 0x390E_E443_81C5_4B7A.
        //
        // **And M2e PR 2 moved it the same way**: a trailing
        // length-prefixed Traits list per row, empty for these bare
        // agents, so the movement is one zero-length u64 per row and
        // nothing else - capabilities learn and conditions are managed,
        // so worn state is replay state by habituation's own argument.
        // Measured on native and confirmed equal on wasm32 through the
        // rebuilt module, per [L13]. That value was
        // 0xB902_5674_0958_9E88.
        //
        // **M2e PR 3 moved it by ENCODING once more, twice in one
        // settlement**: every row gained a trailing AtWork u64 (the
        // out-of-band u64::MAX sentinel here - nobody in this scenario
        // holds a job, and a real countdown cannot reach u64::MAX
        // because shift_ticks is a u32 below day_ticks), and the digest
        // gained ONE Funds u64 after the rows (zero here - the shift
        // countdown and the money are both replay state, the
        // Satisfaction argument). Behaviour untouched: these agents
        // have no Career, so the career systems never fire. That value
        // was 0x5FEB_C18C_2EFE_AC10.
        //
        // **M2f PR 2 moved it by encoding again**: every row gained a
        // trailing ChainState triple (chain u64 + step u64 + fumble
        // f32 - the out-of-band u64::MAX sentinel plus 0 plus the
        // clean 1.0 here, all written even under the sentinel per the
        // published-shape rule) and a Carrying u64 (u64::MAX here).
        // The program counter is the resume state ([K4]), the fumble
        // rides in it so a ruined dinner survives preemption, and the
        // carried item is what the counter is about - all replay
        // state. Behaviour untouched: nothing inserts a ChainState in
        // this scenario, whose agents own no chain.
        //
        // **Local idle wandering moved it by behavior**, from
        // 0x20E2_32DE_F1EB_AFF5. These eight agents become Restless after
        // the one fridge is claimed, so replacing whole-grid coordinates
        // with two radius-relative draws changes both the paths they walk
        // and every later PRNG result. The digest encoding is unchanged.
        // The new native value below was read from this failing assertion;
        // the release-wasm twin in `web/tests/bridge.test.ts` must confirm it
        // independently after rebuilding the module.
        //
        // **The digest learned which object each placed entity is** ([BM-hash],
        // buy mode), moving it from 0xC7BB_234C_419A_654C. An ENCODING change:
        // the scenario's one fridge now writes an object-kinds section. The
        // simulation computes exactly what it did.
        //
        // **The digest learned which indices sales retired** ([SL-save],
        // selling), moving it from 0xA592_DBD9_C174_B14A. An ENCODING change:
        // every world now ends with the count of retired indices, zero here,
        // and the simulation computes exactly what it did. Read from this
        // failing assertion.
        // Death defaults on and waiting records now contribute to the digest.
        // Measured from the native assertion after these state additions.
        // Varied autonomy changes selection draws and adds per-person instinct
        // state to the digest. Native and rebuilt release WASM independently
        // measured this value from the matching seeded debug-spawn scenario.
        // Staged snack work and domestic state now compose with varied autonomy.
        // This fridge-only fixture cannot prepare snacks without a counter;
        // eligibility excludes that action and changes the selection draws.
        // Usage-driven grime adds its independent random stream and patch state;
        // passive dirt aging is removed. Household chores add scoped queue flags, persistent grime, profiles,
        // assignments, daily decisions and a separate seeded stream to the digest.
        // Board autonomy can also select real floor work in this fixture.
        // Native assertion measured this encoding and behavior change.
        // Owned books append their canonical books-v1 state to the digest.
        // Continuing FNV-1a from the prior 8890656731713008279 with the empty
        // library and taste seed 20260728 yields this value exactly; rebuilt
        // release WASM independently measured the same result.
        // Current blank lots add the room prefix and explicit empty edge architecture.
        // Outside no longer grants indoor proximity friendship across the whole lot.
        // The immutable published-V15 control reconstructs pre-balance inputs
        // and checks the original producer state. The live vector below checks
        // the current balance independently.
        // Attributable arguments record a real need-interruption grievance at
        // tick 5 and spend an additional eligibility draw at tick 63. Later
        // conversation choices change even though no argument starts. Native
        // and rebuilt release WebAssembly independently measured this state.
        // The immutable published control above retains its original value.
        // V21 adds explicit base surfaces and commute direction to the digest.
        // Native and release WASM independently measured this encoding change;
        // the published historical control above remains unchanged.
        // Main's three-quarter need drain changes this scenario's need levels.
        // On 2026-11-20, native and rebuilt release WebAssembly independently
        // measured 195701637562556713 after integrating that balance with surfaces.
        // Eight actors each gain 1200 need mood units in this scenario.
        // Appending those exact saved rows to 195701637562556713 gives this
        // digest, which the native test measured after integrating the ledger.
        // Subjects change the chat choices and subsequent draws in the current
        // household. The historical control uses its published topic rows.
        // Issue 359 moved it from 17435874788369320558: an initiator now
        // steers by what they remember or guess about the listener instead
        // of the listener's true preference, so the same draw picks other
        // topics, and remembered topics join the digest. With the memory
        // resource removed the old value comes back. The published control
        // above does not move.
        // The current need rates and fading change the accumulated need
        // mood rows in the digest. Issues #394, #396, and #397 (2 ticks/tile
        // walking, 21-tick chats, and autonomous pacing) moved it from
        // 4738772603668028247. Native and release WebAssembly agree.
        const GOLDEN: u64 = 12258254450123319;

        let mut sim = build_scenario();
        let mut published = build_scenario_with_historical_layout(
            Some(terri_core::layout::SavedLayout::LegacyCells { walls: vec![] }),
            pre_balance_content(),
        );
        for _ in 0..TICKS {
            sim.tick();
            published.tick();
        }

        assert_hash_sees_entities(&sim, TICKS);
        let current_hash = sim.world_hash();
        let registry = sim
            .world
            .remove_resource::<terri_core::rooms::SavedRooms>()
            .unwrap();
        let without_registry = sim.world_hash();
        sim.world.insert_resource(registry);
        // The old digest predates only the independent neglect metadata.
        // Keep every physical, social, random and historical save field intact.
        let published_before = published.save_snapshot_v15();
        published
            .world
            .insert_resource(terri_core::save_v19::SavedNeglect::default());
        assert_eq!(
            published.save_snapshot_v15(),
            published_before,
            "historical hash inspection preserves every published V15 field"
        );

        assert_eq!(
            published.world_hash(),
            4676206450852028819,
            "the pre-spawn legacy control must reproduce exact published main"
        );
        assert_ne!(current_hash, without_registry);
        assert_eq!(
            sim.world_hash(),
            GOLDEN,
            "the world hash of a fixed scenario at tick {TICKS} changed; \
             either the digest encoding moved or the simulation no longer \
             computes what it did. Do not update the constant without \
             naming which"
        );
    }

    #[test]
    fn hash_changes_as_the_world_evolves() {
        let mut sim = build_scenario();
        let before = sim.world_hash();
        for _ in 0..50 {
            sim.tick();
        }
        assert_ne!(before, sim.world_hash());
    }

    #[test]
    fn hash_ignores_archetype_layout_and_entity_history() {
        // The test above runs two identical scenarios in one process, so
        // both share an archetype layout and cannot disagree about
        // ordering by construction - lessons-learned [L5] is three
        // recorded instances of exactly that shape being permanently
        // green. It proves the hash is REPRODUCIBLE. It does not prove
        // the hash is CORRECT.
        //
        // What Layer 2 multiplayer needs is stronger: two worlds holding
        // the same logical state, **and having allocated the same entity
        // indices for it**, must hash the same even when their ECS
        // layouts got there by different routes, because entities that
        // lived and died in a different order leave a different
        // archetype layout behind. This test builds that difference
        // deliberately and asserts the difference exists at the moment
        // the hashes are compared - without that precondition the test
        // would silently degrade into a second copy of the one above.
        //
        // The index clause is a real limit, not pedantry. world_hash
        // keys rows on Entity::index_u32(), which is itself allocation
        // history, so a peer that joined late and allocated different
        // indices for the same logical entities hashes differently. What
        // this test pins is layout-insensitivity, not history- or
        // index-insensitivity. Entity generation is unhashed as well, so
        // a despawn/respawn that reuses an index aliases with the
        // original. Both are known M0 limits; Layer 2 will need a stable
        // network id in place of the raw index.
        const TICKS: usize = 500;

        let mut a = build_scenario();
        let mut b = build_scenario();

        // b reaches the same tick count by a different route. A bystander
        // entity is born, lives one tick and dies, and one agent leaves
        // and re-enters its table. Neither changes what the simulation
        // computes: the bystander carries neither Agent nor SmartObject
        // nor Needs nor Path, so no system's query matches it, and the
        // insert/remove pair is applied between ticks where no system can
        // observe it. Both change the order the ECS yields entities in,
        // because leaving an archetype swap-removes an entity from its
        // table and re-entering appends it at the back.
        let bystander = b.world_mut().spawn(Position { x: 23.0, y: 23.0 }).id();
        let victim = lowest_indexed_agent(&b);
        b.world_mut().entity_mut(victim).insert(Eating {
            object: shipped_fridge().0,
            interaction: 0,
            remaining_ticks: 1,
        });
        b.world_mut().entity_mut(victim).remove::<Eating>();

        a.tick();
        b.tick();
        assert!(
            b.world_mut().despawn(bystander),
            "the bystander must actually be despawned or b holds an extra row"
        );

        for _ in 1..TICKS {
            a.tick();
            b.tick();
        }

        // Preconditions. Without these the test can pass while proving
        // nothing at all.
        let order_a = raw_iteration_order(&a);
        let order_b = raw_iteration_order(&b);
        assert_ne!(
            order_a, order_b,
            "the two worlds must iterate in different orders or this test \
             cannot detect an ordering dependency; got {order_a:?}"
        );
        let mut sorted_a = order_a.clone();
        let mut sorted_b = order_b.clone();
        sorted_a.sort_unstable();
        sorted_b.sort_unstable();
        assert_eq!(
            sorted_a, sorted_b,
            "the two worlds must hold the same entities; only their order \
             may differ"
        );
        assert_eq!(
            a.world().resource::<SimClock>().tick,
            b.world().resource::<SimClock>().tick,
            "both runs must have advanced the same number of ticks"
        );
        assert_hash_sees_entities(&a, TICKS);

        assert_eq!(
            a.world_hash(),
            b.world_hash(),
            "identical state hashed differently because the two worlds got \
             there by different histories; the hash depends on archetype \
             order, which breaks state comparison across peers"
        );
    }
}

#[cfg(test)]
mod current_test_snapshot;
#[cfg(test)]
mod editable_world_tests {
    use super::*;
    #[test]
    fn starting_rear_wall_can_be_removed_like_any_other_wall() {
        let mut sim = Sim::new_from_shipped_lot();
        sim.begin_build().unwrap();
        let result = crate::placement::walls::validate_wall_edit(
            sim.world(),
            crate::placement::walls::WallEdit {
                axis: terri_core::layout::EdgeAxis::Vertical,
                x: 0,
                y: 2,
                state: terri_core::layout::WallState::Open,
            },
        );
        assert!(result.is_ok(), "ordinary starting wall: {result:?}");
    }
}

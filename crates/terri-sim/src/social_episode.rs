//! Owned conversation rendezvous, topics and bounded shared activity episodes.
pub(crate) mod requests;
use bevy_ecs::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use terri_core::{Agent, Path};
use terri_core::{Eating, NeedId, Needs, SimRng, Socialising, Target};
mod execution;
mod execution_persistence;
pub(crate) use execution::{
    commit_autonomous, complete_execution, execution_order, release_order, request_order_id,
    Execution, ExecutionOwner, ExecutionPhase,
};
pub(crate) use execution_persistence::{
    adopt_legacy, adopt_published_player_requests, restore_executions, save_executions,
};
pub(crate) use requests::{
    has_casual_incoming_request, has_non_interruptible_request, has_talking_request,
};

#[derive(Resource, Default, Clone)]
pub struct SocialEpisodes {
    pub(crate) rendezvous: BTreeMap<Entity, Entity>,
    pub(crate) executions: BTreeMap<Entity, Execution>,
    pub(crate) incoming: BTreeMap<Entity, Entity>,
    pub(crate) topics: BTreeMap<Entity, Topic>,
    pub(crate) communal: BTreeMap<Entity, CommunalEpisode>,
}
/// What a conversation is about. `code` and `tag` are what a save holds;
/// `row` is the topic's place in `content/topics.toml`, resolved from them
/// when the topic is made or loaded, and is never saved or hashed.
#[derive(Clone, Debug)]
pub(crate) struct Topic {
    pub code: u32,
    pub tag: String,
    pub row: u16,
    pub initiator_preference: f32,
    pub listener_preference: f32,
}

impl Topic {
    pub(crate) fn new(
        pack: &terri_data::ContentPack,
        code: u32,
        tag: String,
        initiator_preference: f32,
        listener_preference: f32,
    ) -> Self {
        let row = terri_data::topics::resolve_topic(&pack.topics, &tag).row;
        Self {
            code,
            tag,
            row,
            initiator_preference,
            listener_preference,
        }
    }

    /// The render column's value for this topic: its row plus one, with the
    /// random-fight bit for an argument about an everyday activity.
    pub(crate) fn render_value(&self) -> u32 {
        terri_data::topics::TopicRef {
            row: self.row,
            random_fight: terri_data::topics::is_random_fight_tag(&self.tag),
        }
        .render_value()
    }
}
#[derive(Clone, Debug)]
pub(crate) struct CommunalEpisode {
    pub target: Target,
    pub extensions: u8,
    pub participants: BTreeSet<Entity>,
    pub remaining: u32,
    pub completed_novelty: Option<f32>,
}

/// Family adds value independently of affinity; dislike never removes company.
pub(crate) fn benefit(affinity: f32, strength: f32, family: bool) -> f32 {
    (1. + affinity * strength).max(0.25) + family_bonus(family)
}

pub(crate) fn family_bonus(related: bool) -> f32 {
    if related {
        0.25
    } else {
        0.
    }
}

pub(crate) fn shared_interest(topic: &Topic) -> bool {
    topic.initiator_preference > 0. && topic.listener_preference > 0.
}

pub(crate) fn is_casual(world: &World, interaction: u32) -> bool {
    world
        .resource::<crate::Content>()
        .0
        .social
        .get(interaction as usize)
        .is_some_and(|action| !crate::fights::is_fight(action))
}

pub(crate) fn recipient_departing(world: &mut World, recipient: Entity) {
    requests::cancel_waits_for_departure(world, recipient);
    execution::cancel_waits_for_departure(world, recipient);
}

pub(crate) fn urgent(world: &World, person: Entity) -> bool {
    world.get::<terri_core::AtWork>(person).is_some()
        || world.get::<terri_core::Commuting>(person).is_some()
        || world.get::<Needs>(person).is_some_and(|n| {
            [NeedId::Energy, NeedId::Hunger, NeedId::Bladder]
                .iter()
                .any(|&id| {
                    n.get(id)
                        <= world
                            .resource::<crate::Content>()
                            .0
                            .tuning
                            .mood_critical_need_level
                })
        })
}

pub(crate) fn started(world: &mut World, initiator: Entity, partner: Entity) {
    requests::started(world, initiator, partner);
    let target = world.get::<Target>(initiator).copied();
    let order = {
        let mut episodes = world.resource_mut::<SocialEpisodes>();
        episodes.topics.remove(&initiator);
        let order = episodes
            .executions
            .get_mut(&initiator)
            .and_then(|execution| {
                if execution.recipient != partner
                    || target
                        != Some(Target {
                            object: partner,
                            interaction: execution.interaction,
                        })
                {
                    return None;
                }
                execution.phase = ExecutionPhase::Running;
                match execution.owner {
                    execution::ExecutionOwner::Player(id) => Some(id),
                    _ => None,
                }
            });
        if episodes.rendezvous.get(&partner) == Some(&initiator) {
            episodes.rendezvous.remove(&partner);
        }
        order
    };
    if let Some(id) = order {
        crate::player_actions::transition(world, initiator, id, 3, true);
    }
}

/// Redirecting a recipient releases physical claims, never somebody else's order.
pub(crate) fn cancel_incoming(world: &mut World, recipient: Entity) {
    execution::redirect_recipient(world, recipient);
    requests::defer_incoming(world, recipient);
}

pub(crate) fn interrupt_casual_for_card_game(world: &mut World, person: Entity) {
    if !world.contains_resource::<SocialEpisodes>() {
        return;
    }
    execution::interrupt_casual(world, person);
    requests::cancel_casual_for_person(world, person);
    let mut episodes = world.resource_mut::<SocialEpisodes>();
    episodes.topics.remove(&person);
    episodes.incoming.remove(&person);
}

pub(crate) fn forget_person(world: &mut World, person: Entity) {
    forget_person_with_reason(world, person, "Initiator died", "Recipient died");
}

pub(crate) fn depart_person(world: &mut World, person: Entity) {
    forget_person_with_reason(world, person, "Visitor left", "Visitor left");
}

fn forget_person_with_reason(
    world: &mut World,
    person: Entity,
    initiator_reason: &str,
    recipient_reason: &str,
) {
    if !world.contains_resource::<SocialEpisodes>() {
        return;
    }
    requests::forget_person(world, person);
    let owned: Vec<_> = world
        .get_resource::<crate::player_actions::PlayerActions>()
        .map_or_else(Vec::new, |s| {
            s.orders
                .iter()
                .filter(|((actor, _), state)| {
                    *actor == person || state.entry.intent.object == person
                })
                .map(|(&(actor, id), _)| (actor, id))
                .collect()
        });
    for (actor, id) in owned {
        crate::player_actions::terminal(
            world,
            actor,
            id,
            "failed",
            Some(if actor == person {
                initiator_reason
            } else {
                recipient_reason
            }),
        );
    }
    let topics: BTreeSet<_> = world
        .resource::<SocialEpisodes>()
        .topics
        .keys()
        .copied()
        .filter(|&owner| {
            owner == person
                || world
                    .get::<Socialising>(owner)
                    .is_some_and(|s| s.partner == person)
        })
        .collect();
    execution::forget_person(world, person);
    let mut episodes = world.resource_mut::<SocialEpisodes>();
    episodes
        .rendezvous
        .retain(|&recipient, initiator| recipient != person && *initiator != person);
    episodes
        .incoming
        .retain(|&k, &mut v| k != person && v != person);
    episodes.topics.retain(|owner, _| !topics.contains(owner));
    episodes.communal.remove(&person);
    for episode in episodes.communal.values_mut() {
        episode.participants.remove(&person);
    }
}

pub(crate) fn cancel_obstructed_approach(world: &mut World, actor: Entity, target: Target) {
    if !world.contains_resource::<SocialEpisodes>() {
        return;
    }
    execution::detach_obstructed(world, actor, target);
    if world.contains_resource::<requests::ConversationRequests>() {
        requests::cancel_obstructed_target(world, actor, target);
    }
    let removed = world
        .resource::<SocialEpisodes>()
        .rendezvous
        .get(&target.object)
        == Some(&actor);
    if removed {
        world
            .resource_mut::<SocialEpisodes>()
            .rendezvous
            .remove(&target.object);
        let another_execution = world
            .resource::<SocialEpisodes>()
            .executions
            .values()
            .any(|e| e.recipient == target.object && e.admitted);
        let still_talking = world.get::<Socialising>(target.object).is_some()
            || world
                .try_query::<&Socialising>()
                .is_some_and(|mut q| q.iter(world).any(|s| s.partner == target.object));
        let still_targeted = world.try_query::<(Entity, &Target)>().is_some_and(|mut q| {
            q.iter(world)
                .any(|(other, t)| other != actor && t.object == target.object)
        });
        if !another_execution && !still_talking && !still_targeted {
            if let Ok(mut person) = world.get_entity_mut(target.object) {
                person.remove::<terri_core::Reserved>();
            }
        }
    }
}

pub(crate) fn maintain(world: &mut World) {
    crate::player_actions::observe(world);
    crate::fights::yield_to_critical_needs(world);
    execution::maintain(world);
    requests::maintain(world);
    let orphaned_rendezvous: Vec<(Entity, Entity)> = world
        .resource::<SocialEpisodes>()
        .rendezvous
        .iter()
        .filter(|(&recipient, &initiator)| {
            world
                .get::<Target>(initiator)
                .is_none_or(|t| t.object != recipient)
        })
        .map(|(&recipient, &initiator)| (recipient, initiator))
        .collect();
    for (recipient, initiator) in orphaned_rendezvous {
        if world
            .resource::<SocialEpisodes>()
            .rendezvous
            .get(&recipient)
            == Some(&initiator)
        {
            world
                .resource_mut::<SocialEpisodes>()
                .rendezvous
                .remove(&recipient);
            let still_talking = world.get::<Socialising>(recipient).is_some()
                || world
                    .try_query::<&Socialising>()
                    .is_some_and(|mut q| q.iter(world).any(|s| s.partner == recipient));
            let still_targeted = world
                .try_query::<(Entity, &Target)>()
                .is_some_and(|mut q| q.iter(world).any(|(_, t)| t.object == recipient));
            if !still_talking && !still_targeted {
                if let Ok(mut person) = world.get_entity_mut(recipient) {
                    person.remove::<terri_core::Reserved>();
                }
            }
        }
    }
    let mut held_readers: Vec<_> = world
        .resource::<SocialEpisodes>()
        .communal
        .keys()
        .copied()
        .collect();
    held_readers.sort_by_key(|person| person.index_u32());
    for person in held_readers {
        crate::reading::finish_abandoned_company(world, person);
    }
    let live: BTreeSet<_> = world
        .query::<(Entity, &Socialising)>()
        .iter(world)
        .map(|(e, _)| e)
        .collect();
    world
        .resource_mut::<SocialEpisodes>()
        .topics
        .retain(|e, _| live.contains(e));
    prune_inactive_company(world);
}

/// Geometry repair can turn active use into travel without advancing gameplay.
/// Retire only company records whose activity no longer exists.
pub(crate) fn prune_inactive_company(world: &mut World) {
    let active: BTreeSet<_> = world
        .query::<Entity>()
        .iter(world)
        .filter(|e| {
            world.get::<Eating>(*e).is_some()
                || world.get::<terri_core::StepWork>(*e).is_some()
                || world.get::<crate::reading::ReadingJourney>(*e).is_some()
        })
        .collect();
    world
        .resource_mut::<SocialEpisodes>()
        .communal
        .retain(|e, _| active.contains(e));
}

/// Every topic tag with a saved code of its own; any other tag saves the
/// generic code 7. Topics themselves live in `content/topics.toml` and name
/// their art and words there; this list survives to compute and validate the
/// codes saves already hold, and so that the activity log's label table names
/// every tag a chat can show.
pub(crate) const TOPIC_CODES: [(&str, u32); 29] = [
    ("reading", 8),
    ("exercise", 9),
    ("aquarium", 10),
    ("fish", 10),
    ("television", 14),
    ("tv", 14),
    ("music", 18),
    ("radio", 18),
    ("socialising", 4),
    ("lounging", 15),
    ("correspondence", 19),
    ("cooking", 23),
    ("eating", 3),
    ("food", 3),
    ("sleeping", 5),
    ("sleep", 5),
    ("sitting", 11),
    ("comfort", 11),
    ("showering", 12),
    ("shower", 12),
    ("toilet", 13),
    ("bathing", 20),
    ("bath", 20),
    ("washing", 16),
    ("hygiene", 16),
    ("cleaning", 17),
    // Fights (issue 248): what the fight is about, drawn in red.
    ("fight-dishes", 24),
    ("fight-chore", 25),
    ("fight", 26),
];

pub(crate) fn tag_code(tag: &str) -> u32 {
    TOPIC_CODES
        .iter()
        .find(|(known, _)| *known == tag)
        .map_or(7, |&(_, code)| code)
}
/// The topic a chat with no candidate topic falls back to. Nobody learns
/// anything from it (issue 359).
pub(crate) const SMALLTALK_TAG: &str = "smalltalk";

pub(crate) fn topic_weight(mine: f32, theirs: f32, inclination: f32) -> f32 {
    mine.max(0.) * (1. + 4. * inclination.clamp(0., 1.) * theirs.max(0.))
}

/// How inclined a person is to socialise, from 0 to 1: the largest of their
/// liking for `socialising`, their Social need's satisfaction term and their
/// socialising mastery. Topic choice and remembering a chat both read it
/// (issue 359), so the two cannot drift apart.
pub(crate) fn sociability(
    pack: &terri_data::ContentPack,
    preferences: &crate::compatibility::Preferences,
    personality: Option<&terri_core::Personality>,
    skills: Option<&terri_core::Skills>,
) -> f32 {
    preferences
        .get("socialising")
        .copied()
        .unwrap_or(0.)
        .max(0.)
        .max(personality.map_or(0., |p| {
            ((p.satisfaction[NeedId::Social.index()] - 1.) / 2.).clamp(0., 1.)
        }))
        .max(crate::skills::mastery_for_tag(skills, pack, "socialising").unwrap_or(0.))
        .clamp(0., 1.)
}

/// What one initiator's topic weights read about one listener: who they
/// are, how sociable the initiator is and what the initiator remembers
/// (issue 359). Without a `SimId` on either side there is nobody to
/// remember or guess about, and the weight reads the listener's true
/// preference as it did before memories existed.
struct Steering<'a> {
    ids: Option<(terri_core::SimId, terri_core::SimId)>,
    memory: Option<&'a crate::topic_memory::TopicMemory>,
    sociability: f32,
    clock: (u64, u64),
    avoidance: f32,
    min_factor: f32,
}

impl<'a> Steering<'a> {
    fn new(
        world: &'a World,
        pack: &terri_data::ContentPack,
        (initiator, listener): (Entity, Entity),
        sociability: f32,
    ) -> Self {
        Self {
            ids: world
                .get::<terri_core::SimId>(initiator)
                .copied()
                .zip(world.get::<terri_core::SimId>(listener).copied()),
            memory: world.get_resource::<crate::topic_memory::TopicMemory>(),
            sociability,
            clock: (
                world.resource::<terri_core::SimClock>().tick,
                crate::topic_memory::fade_ticks(pack),
            ),
            avoidance: pack.tuning.topic_memory_avoidance,
            min_factor: pack.tuning.topic_memory_min_factor,
        }
    }

    /// `mine * (1 + 4 * s * max(belief, 0))`, times the hold a remembered
    /// dislike puts on the topic.
    fn weight(&self, tag: &str, mine: f32, truth: f32) -> f32 {
        let (Some((knower, other)), Some(memory)) = (self.ids, self.memory) else {
            return topic_weight(mine, truth, self.sociability);
        };
        let belief = crate::topic_memory::belief(
            memory,
            (knower, other, tag),
            truth,
            self.sociability,
            self.clock,
        );
        topic_weight(mine, belief.value, self.sociability)
            * crate::topic_memory::avoidance_factor(
                belief,
                self.sociability,
                self.avoidance,
                self.min_factor,
            )
    }
}
pub(crate) fn begin_topics(world: &mut World) {
    let mut talks: Vec<_> = world
        .query::<(Entity, &Socialising)>()
        .iter(world)
        .map(|(e, s)| (e, s.partner, s.interaction))
        .collect();
    talks.sort_by_key(|(e, _, _)| e.index_u32());
    for (initiator, listener, interaction) in talks {
        if world
            .resource::<SocialEpisodes>()
            .topics
            .contains_key(&initiator)
        {
            continue;
        }
        let pack = world.resource::<crate::Content>().0;
        // A fight's topic is its reason, not a draw: the listener's missed
        // chore when there is one, a plain argument otherwise.
        if pack
            .social
            .get(interaction as usize)
            .is_some_and(crate::fights::is_fight)
        {
            if let Some(topic) = crate::fights::begin_topic(world, initiator, listener) {
                world
                    .resource_mut::<SocialEpisodes>()
                    .topics
                    .insert(initiator, topic);
            }
            continue;
        }
        let mine = crate::subjects::preferences_of(world, pack, initiator);
        let theirs = crate::subjects::preferences_of(world, pack, listener);
        let inclination = sociability(
            pack,
            &mine,
            world.get::<terri_core::Personality>(initiator),
            world.get::<terri_core::Skills>(initiator),
        );
        let steering = Steering::new(world, pack, (initiator, listener), inclination);
        // Activity topics first, in tag order, then the subjects the
        // initiator offers, in content order ([RT-subjects]). Each keeps the
        // listener's true preference for the chat itself; only the weight
        // reads what the initiator believes (issue 359).
        let mut candidates: Vec<_> = mine
            .iter()
            .filter(|(_, value)| **value > 0.)
            .map(|(tag, &value)| {
                let theirs = theirs.get(tag).copied().unwrap_or(0.);
                (
                    tag.clone(),
                    value,
                    theirs,
                    steering.weight(tag, value, theirs),
                )
            })
            .collect();
        candidates.extend(
            crate::subjects::offered(world, pack, (initiator, &mine), (listener, &theirs))
                .into_iter()
                .map(|offer| {
                    let weight = steering.weight(&offer.tag, offer.mine, offer.theirs);
                    (offer.tag, offer.mine, offer.theirs, weight)
                }),
        );
        let topic = if candidates.is_empty() {
            Topic::new(pack, 4, SMALLTALK_TAG.into(), 0., 0.)
        } else {
            let total: f32 = candidates.iter().map(|c| c.3).sum();
            let draw = world.resource_mut::<SimRng>().next_f32() * total;
            let mut cumulative = 0.;
            let choice = candidates
                .iter()
                .find(|c| {
                    cumulative += c.3;
                    draw < cumulative
                })
                .unwrap_or(candidates.last().unwrap());
            Topic::new(
                pack,
                tag_code(&choice.0),
                choice.0.clone(),
                choice.1,
                choice.2,
            )
        };
        world
            .resource_mut::<SocialEpisodes>()
            .topics
            .insert(initiator, topic);
    }
}

/// The render column's topic value for a row and that person's own
/// preference: `row + 1` (see [`Topic::render_value`]), or 0 outside a chat.
pub(crate) fn bubble(world: &World, index: u32) -> (u32, f32) {
    let Some(index) = bevy_ecs::entity::EntityIndex::from_raw_u32(index) else {
        return (0, 0.);
    };
    let entity = world.entities().resolve_from_index(index);
    let episodes = world.resource::<SocialEpisodes>();
    if world.get::<Socialising>(entity).is_some() {
        return episodes
            .topics
            .get(&entity)
            .map_or((0, 0.), |t| (t.render_value(), t.initiator_preference));
    }
    episodes
        .topics
        .iter()
        .find_map(|(owner, topic)| {
            world
                .get::<Socialising>(*owner)
                .filter(|talk| talk.partner == entity)
                .map(|_| (topic.render_value(), topic.listener_preference))
        })
        .unwrap_or((0, 0.))
}

#[cfg(test)]
mod tests;

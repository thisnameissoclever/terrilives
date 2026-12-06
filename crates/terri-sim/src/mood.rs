//! The HUD and the once-per-tick satisfaction contribution share this
//! read-only projection of accumulated need mood and other current effects.

use bevy_ecs::prelude::*;
use terri_core::{
    Agent, Habituation, NeedId, Needs, ObjectDefId, Position, Relationships, SimId, SimName,
    SmartObject, Traits,
};
use terri_data::{CompiledTraitKind, ContentPack, Tuning};

use crate::activity_log::{
    mood::{Cause, CauseKind, Observation},
    ActivityLog,
};
use crate::{need_mood::NeedMood, Content, Sim};

const MOOD_FROM_NEEDS: &str = "Mood from needs";

/// One active reason the derived overall mood moved.
#[derive(Debug, Clone, PartialEq)]
pub struct Moodlet {
    pub label: String,
    pub score: f32,
}

/// Where a moodlet comes from, when it has a short explanation: what the
/// admin panel shows beside it ([AP-c-sources] in
/// `docs/specs/2026-11-20-admin-panel.md`). Read only; mood stays derived.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoodSource {
    /// No short explanation. "Mood from needs" is one: its label already
    /// says where it comes from.
    Other,
    /// The job's satisfaction is below the misery or above the joy level.
    JobSatisfaction,
    /// The feeling about the person with this `SimId`, who is close by.
    Feeling { sim: u32 },
    /// A bill is overdue.
    BillsOverdue,
    /// A timed moodlet: 0 burnt dinner, 1 had a fight, 2 promoted, 3 got a
    /// raise, 4 demoted, 5 fired (the admin panel's timer codes).
    Timer { timer: u8 },
    /// The housemate's own illness, of the kind with this code (issue 380).
    Illness { kind: u16 },
    /// Worry about the ill housemate with this `SimId` (issue 380).
    Concern { sim: u32 },
}

/// One sim's current derived mood and its ordered causes.
#[derive(Debug, Clone, PartialEq)]
pub struct MoodSnapshot {
    pub overall_score: f32,
    pub overall_label: &'static str,
    pub moodlets: Vec<Moodlet>,
    /// One source per moodlet, in the same order.
    pub sources: Vec<MoodSource>,
}

/// Gives every moodlet added since the last call `source`, so `sources`
/// stays aligned with `moodlets` without touching each constructor.
fn tag(moodlets: &[Moodlet], sources: &mut Vec<MoodSource>, source: MoodSource) {
    sources.resize(moodlets.len(), source);
}

impl Sim {
    /// Derives the current mood of one live sim without changing the world.
    ///
    /// A raw entity index is all the boundary owns. Requiring `Agent`,
    /// `Needs` and `Position` makes this return `None` for furniture, stale
    /// indices and incomplete non-sim fixtures. Traits and relationships are
    /// optional because their absence is neutral.
    pub fn mood_of(&self, index: u32) -> Option<MoodSnapshot> {
        derive_mood(&self.world, index)
    }
}

/// Board decisions hold the chore resource outside the world while updating it.
/// Borrow that current state so their mood includes the same causes as the HUD.
pub(crate) fn score(
    world: &World,
    index: u32,
    chores: &terri_core::chores::SavedChores,
) -> Option<f32> {
    derive_mood_with_chores::<false>(world, index, Some(chores), &mut Observation::default())
        .map(|m| m.overall_score)
}

pub(crate) fn derive_mood(world: &World, index: u32) -> Option<MoodSnapshot> {
    derive_mood_with_chores::<false>(
        world,
        index,
        world.get_resource::<terri_core::chores::SavedChores>(),
        &mut Observation::default(),
    )
}

fn derive_mood_with_chores<const CAPTURE: bool>(
    world: &World,
    index: u32,
    chores: Option<&terri_core::chores::SavedChores>,
    observation: &mut Observation,
) -> Option<MoodSnapshot> {
    let pack = world.get_resource::<Content>()?.0;
    let mut subject_query = world.try_query_filtered::<(
        Entity,
        &Needs,
        &Position,
        Option<&Traits>,
        Option<&Relationships>,
        Option<&Habituation>,
    ), With<Agent>>()?;
    let (subject, needs, position, traits, relationships, habituation) = subject_query
        .iter(world)
        .find(|(entity, ..)| entity.index_u32() == index)?;

    let mut moodlets = Vec::new();
    let mut sources = Vec::new();
    // Record cause identities where the projection adds the actual scores.
    // Reads and the disabled Log compile out the capture paths.
    macro_rules! note {
        ($kind:expr, $other:expr) => {
            if CAPTURE {
                observation.add(Cause::new($kind, $other), moodlets.last().unwrap().score);
            }
        };
        ($kind:expr) => {
            note!($kind, None)
        };
    }
    if let Some(chores) = chores {
        moodlets.extend(crate::chores::moodlets_in(
            world,
            subject,
            chores,
            |is_mess, moodlet| {
                if CAPTURE {
                    let kind = if is_mess {
                        CauseKind::Mess
                    } else {
                        CauseKind::Chores
                    };
                    observation.add(Cause::new(kind, None), moodlet.score);
                }
            },
        ));
    }
    tag(&moodlets, &mut sources, MoodSource::Other);
    if let Some(need_mood) = world
        .get::<NeedMood>(subject)
        .filter(|need_mood| need_mood.0 != 0)
    {
        moodlets.push(Moodlet {
            label: MOOD_FROM_NEEDS.to_string(),
            score: need_mood.points(),
        });
        note!(CauseKind::Needs);
        tag(&moodlets, &mut sources, MoodSource::Other);
    }
    if let Some(score) = crate::hobby_mood::points(world, subject) {
        moodlets.push(Moodlet {
            label: "Enjoying a hobby".to_string(),
            score,
        });
        note!(CauseKind::Hobby);
        tag(&moodlets, &mut sources, MoodSource::Other);
    }

    if let Some(traits) = traits {
        for &(trait_index, severity) in traits.entries() {
            if severity.partial_cmp(&pack.tuning.mood_condition_min_severity)
                != Some(std::cmp::Ordering::Greater)
            {
                continue;
            }
            let Some(definition) = pack.traits.get(trait_index as usize) else {
                continue;
            };
            if matches!(&definition.kind, CompiledTraitKind::Condition { .. }) {
                moodlets.push(Moodlet {
                    label: definition.label.clone(),
                    score: -pack.tuning.mood_condition_penalty * severity,
                });
                note!(CauseKind::Condition);
                tag(&moodlets, &mut sources, MoodSource::Other);
            }
        }
    }

    let mut nearby = Vec::new();
    if let Some(relationships) = relationships {
        let subject_id = world.get::<SimId>(subject).copied();
        let mut people_query =
            world.try_query_filtered::<(Entity, &SimId, &SimName, &Position), With<Agent>>()?;
        for (other, sim_id, name, other_position) in people_query.iter(world) {
            if other == subject {
                continue;
            }
            let feeling = relationships.feeling(*sim_id);
            let minimum = pack.tuning.mood_relationship_min_affinity;
            let liked = crate::company_mood::qualifying_feeling(feeling, minimum);
            let disliked = feeling.is_finite() && feeling < 0.0 && -feeling >= minimum;
            if !liked && !disliked {
                continue;
            }
            let Some(raw) = crate::company_mood::raw_proximity(
                position,
                other_position,
                pack.tuning.mood_relationship_radius,
            ) else {
                continue;
            };
            let effective = if liked && pack.company_mood.fade_units_per_minute != 0 {
                subject_id.map_or(raw, |subject_id| {
                    crate::company_mood::effective_proximity(world, subject_id, *sim_id, raw)
                })
            } else {
                raw
            };
            if CAPTURE {
                observation.company(*sim_id, feeling, raw, effective);
            }
            if effective == 0.0 {
                continue;
            }
            nearby.push((
                sim_id.0,
                other.index_u32(),
                name.0.as_str(),
                liked,
                if liked {
                    pack.company_mood.positive_strength
                } else {
                    pack.tuning.mood_relationship_strength
                } * feeling
                    * effective,
            ));
        }
    }
    // SimId is the contract. Entity index is only a deterministic tie
    // breaker for an invalid world containing duplicate stable ids.
    nearby.sort_unstable_by_key(|(sim_id, entity_index, ..)| (*sim_id, *entity_index));
    for (sim_id, _, name, liked, score) in nearby {
        moodlets.push(Moodlet {
            label: if liked {
                format!("Comforted by {name}")
            } else {
                format!("Uneasy around {name}")
            },
            score,
        });
        note!(
            if liked {
                CauseKind::ComfortableCompany
            } else {
                CauseKind::UneasyCompany
            },
            Some(SimId(sim_id))
        );
        tag(&moodlets, &mut sources, MoodSource::Feeling { sim: sim_id });
    }

    if world
        .get::<SimId>(subject)
        .is_some_and(|id| !has_assigned_bed(world, *id))
    {
        moodlets.push(Moodlet {
            label: "No assigned bed".to_string(),
            score: -20.0,
        });
        note!(CauseKind::BedAssignment);
        tag(&moodlets, &mut sources, MoodSource::Other);
    }

    let now = world.resource::<terri_core::SimClock>().tick;
    let subject_id = world.get::<SimId>(subject);
    if let (Some(id), Some(burnt)) = (
        subject_id,
        world.get_resource::<crate::burnt_meals::BurntMeals>(),
    ) {
        if burnt.active(*id, now) {
            moodlets.push(Moodlet {
                label: BURNT_DINNER.to_string(),
                score: -pack.tuning.burnt_meal_mood_penalty,
            });
            note!(CauseKind::BurntDinner);
            tag(&moodlets, &mut sources, MoodSource::Timer { timer: 0 });
        }
    }
    if let (Some(id), Some(fights)) = (subject_id, world.get_resource::<crate::fights::Fights>()) {
        if fights.active(*id, now) {
            moodlets.push(Moodlet {
                label: HAD_A_FIGHT.to_string(),
                score: -pack.tuning.fight_mood_penalty,
            });
            note!(CauseKind::Fight);
            tag(&moodlets, &mut sources, MoodSource::Timer { timer: 1 });
        }
    }
    if let (Some(id), Some(careers)) = (subject_id, world.get_resource::<crate::careers::Careers>())
    {
        career_moodlets::<CAPTURE>(
            &mut moodlets,
            &mut sources,
            careers,
            *id,
            now,
            &pack.tuning,
            observation,
        );
    }
    // Bills (issue 298, [WB-paying]): derived from the bills each time, like
    // Warned at work, so it needs no timer and ends on the tick the last
    // overdue bill is paid. Bills still in their grace do not count.
    if crate::bills::any_overdue(world) {
        moodlets.push(Moodlet {
            label: BEHIND_ON_BILLS.to_string(),
            score: -pack.bills.overdue_mood,
        });
        note!(CauseKind::OverdueBills);
        tag(&moodlets, &mut sources, MoodSource::BillsOverdue);
    }
    for death in world
        .resource::<terri_core::save::SavedMortality>()
        .deaths
        .as_slice()
    {
        if subject_id.is_none_or(|id| id.0 >= death.issued_sim_ids) {
            continue;
        }
        let feeling = relationships.map_or(0.0, |r| r.feeling(SimId(death.sim_id)));
        if feeling <= pack.tuning.grief_hated_affinity {
            continue;
        }
        let closeness = feeling.max(0.0);
        let duration = (f64::from(pack.tuning.grief_min_ticks)
            + f64::from(pack.tuning.grief_ticks - pack.tuning.grief_min_ticks)
                * f64::from(closeness))
        .round() as u64;
        let elapsed = now.saturating_sub(death.tick);
        if elapsed >= duration {
            continue;
        }
        let strength = if feeling < 0.0 {
            pack.tuning.grief_min_score * (1.0 - feeling / pack.tuning.grief_hated_affinity)
        } else {
            pack.tuning.grief_min_score
                + (pack.tuning.grief_max_score - pack.tuning.grief_min_score) * closeness
        };
        moodlets.push(Moodlet {
            label: format!("Grieving {}", death.name),
            score: -strength * (1.0 - elapsed as f32 / duration as f32),
        });
        note!(CauseKind::Grief, Some(SimId(death.sim_id)));
        tag(&moodlets, &mut sources, MoodSource::Other);
    }
    // Issue 380: the subject's illness, then their worry about each ill
    // housemate, worked out from the illness like grief from the death.
    if let Some(id) = subject_id {
        for row in crate::illness::mood::rows(world, *id, relationships) {
            moodlets.push(row.moodlet);
            note!(row.cause, row.other);
            tag(&moodlets, &mut sources, row.source);
        }
    }

    if let Some(penalty) = crate::waiting::penalty(world, subject, needs) {
        moodlets.push(Moodlet {
            label: "Waiting for an item".into(),
            score: -penalty,
        });
        note!(CauseKind::Waiting);
        tag(&moodlets, &mut sources, MoodSource::Other);
    }

    if let Some(penalty) = crate::domestic::mood_penalty(world, subject) {
        moodlets.push(Moodlet {
            label: "Dirty dishes".into(),
            score: -penalty,
        });
        note!(CauseKind::Mess);
        tag(&moodlets, &mut sources, MoodSource::Other);
    }
    let repetition = overdoing_moodlets(pack, habituation);
    if CAPTURE {
        for moodlet in &repetition {
            observation.add(Cause::new(CauseKind::Repetition, None), moodlet.score);
        }
    }
    moodlets.extend(repetition);
    moodlets.extend(crate::affinity::presence_moodlets_with(
        world,
        pack,
        subject,
        |id, moodlet| {
            if CAPTURE {
                let kind = match id {
                    "plants" => CauseKind::Plants,
                    "aquarium" => CauseKind::Aquarium,
                    _ => CauseKind::Mixed,
                };
                observation.add(Cause::new(kind, None), moodlet.score);
            }
        },
    ));
    moodlets.extend(crate::affinity::use_moodlets(
        world,
        pack,
        subject,
        |user, moodlet| {
            if CAPTURE {
                let other = world.get::<SimId>(user).copied();
                observation.add(
                    Cause::new(CauseKind::DislikedObjectUse, other),
                    moodlet.score,
                );
            }
        },
    ));
    tag(&moodlets, &mut sources, MoodSource::Other);
    let overall_score = moodlets
        .iter()
        .map(|moodlet| moodlet.score)
        .sum::<f32>()
        .clamp(-100.0, 100.0);
    if CAPTURE {
        observation.score = overall_score;
    }
    Some(MoodSnapshot {
        overall_score,
        overall_label: overall_label(overall_score),
        moodlets,
        sources,
    })
}

/// The fixed label of the food-repetition moodlet, [OD-moodlets] in
/// `docs/specs/2026-10-06-overdoing-it.md`.
const FEELING_SICK: &str = "Feeling sick";
/// The moodlet a cook carries after burning a meal - issue 243.
pub(crate) const BURNT_DINNER: &str = "Burnt dinner";
/// The moodlet both sides carry after a fight - issue 248.
pub(crate) const HAD_A_FIGHT: &str = "Had a fight";
/// The moodlet every housemate carries while a bill is overdue - issue 298.
pub(crate) const BEHIND_ON_BILLS: &str = "Behind on bills";

/// The career moodlets (issue 249, rules 9 to 11): how the job sits with
/// the person, a standing warning, and the week's events while they last.
pub(crate) const ENJOYS_THE_JOB: &str = "Enjoys the job";
pub(crate) const HATES_THE_JOB: &str = "Hates the job";
pub(crate) const WARNED_AT_WORK: &str = "Warned at work";
pub(crate) const PROMOTED: &str = "Promoted";
pub(crate) const GOT_A_RAISE: &str = "Got a raise";
pub(crate) const DEMOTED: &str = "Demoted";
pub(crate) const FIRED: &str = "Fired";
#[cfg(test)]
pub(crate) const CAREER_LABELS: [&str; 7] = [
    ENJOYS_THE_JOB,
    HATES_THE_JOB,
    WARNED_AT_WORK,
    PROMOTED,
    GOT_A_RAISE,
    DEMOTED,
    FIRED,
];

fn career_moodlets<const CAPTURE: bool>(
    moodlets: &mut Vec<Moodlet>,
    sources: &mut Vec<MoodSource>,
    careers: &crate::careers::Careers,
    id: SimId,
    now: u64,
    tuning: &Tuning,
    observation: &mut Observation,
) {
    let mut note = |cause, score| {
        if CAPTURE {
            observation.add(Cause::new(cause, None), score);
        }
    };
    if let Some(record) = careers.record(id) {
        if record.job_satisfaction < tuning.career_job_misery {
            moodlets.push(Moodlet {
                label: HATES_THE_JOB.to_string(),
                score: -tuning.career_mood_misery,
            });
            note(CauseKind::WorkSatisfaction, -tuning.career_mood_misery);
            tag(moodlets, sources, MoodSource::JobSatisfaction);
        } else if record.job_satisfaction > tuning.career_job_joy {
            moodlets.push(Moodlet {
                label: ENJOYS_THE_JOB.to_string(),
                score: tuning.career_mood_joy,
            });
            note(CauseKind::WorkSatisfaction, tuning.career_mood_joy);
            tag(moodlets, sources, MoodSource::JobSatisfaction);
        }
        if record.warned() {
            moodlets.push(Moodlet {
                label: WARNED_AT_WORK.to_string(),
                score: -tuning.career_mood_warned,
            });
            note(CauseKind::Mixed, -tuning.career_mood_warned);
            tag(moodlets, sources, MoodSource::Other);
        }
    }
    let events = [
        (
            &careers.promoted,
            PROMOTED,
            tuning.career_mood_promoted,
            CauseKind::Promotion,
        ),
        (
            &careers.raised,
            GOT_A_RAISE,
            tuning.career_mood_raise,
            CauseKind::Raise,
        ),
        (
            &careers.demoted,
            DEMOTED,
            -tuning.career_mood_demoted,
            CauseKind::Demotion,
        ),
        (
            &careers.fired,
            FIRED,
            -tuning.career_mood_fired,
            CauseKind::Dismissal,
        ),
    ];
    for (offset, (timers, label, score, cause)) in events.into_iter().enumerate() {
        if timers.active(id, now) {
            moodlets.push(Moodlet {
                label: label.to_string(),
                score,
            });
            note(cause, score);
            // The admin panel's timer codes 2 to 5 follow burnt dinner and
            // the fight.
            let timer = 2 + offset as u8;
            tag(moodlets, sources, MoodSource::Timer { timer });
        }
    }
}

/// The overall mood score of the live person at entity index `index`,
/// for the careers' shift score.
pub(crate) fn overall_score(world: &World, index: u32) -> Option<f32> {
    derive_mood(world, index).map(|mood| mood.overall_score)
}

/// The mood one habituation value costs, [OD-moodlets] item 1: zero at
/// `overdoing_threshold`, the whole `overdoing_penalty` at
/// `habituation_max`, and linear between. A function rather than inline
/// arithmetic so golden values can pin it ([L55]). It does not gate:
/// `overdoing_moodlets` adds the moodlet only for a value strictly above
/// the threshold.
pub(crate) fn overdoing_score(value: f32, tuning: &Tuning) -> f32 {
    -tuning.overdoing_penalty * (value - tuning.overdoing_threshold)
        / (tuning.habituation_max - tuning.overdoing_threshold)
}

/// The moodlets repetition costs, [OD-moodlets]: one `Overdoing {activity}`
/// for every habituation entry above `overdoing_threshold`, in the entries'
/// (object, row) order, then at most one `Feeling sick` when any food row
/// is at or above `sick_threshold`. Derived from habituation alone, which
/// is already saved, so nothing new is stored; decay is the timer that
/// clears both. A row the content cannot resolve has no label and is
/// skipped, as the Sim details skip it.
fn overdoing_moodlets(pack: &ContentPack, habituation: Option<&Habituation>) -> Vec<Moodlet> {
    let tuning = &pack.tuning;
    let mut moodlets = Vec::new();
    let mut sick = false;
    for &(object, row, value) in habituation.into_iter().flat_map(Habituation::entries) {
        let Some((_, activity)) = crate::details::activity_labels(pack, object, row) else {
            continue;
        };
        if value > tuning.overdoing_threshold {
            moodlets.push(Moodlet {
                label: format!("Overdoing {activity}"),
                score: overdoing_score(value, tuning),
            });
        }
        if value >= tuning.sick_threshold && is_food(pack, object, row) {
            sick = true;
        }
    }
    if sick {
        moodlets.push(Moodlet {
            label: FEELING_SICK.to_string(),
            score: -tuning.sick_penalty,
        });
    }
    moodlets
}

/// Whether a habituation row is food: the interaction or chain it names
/// advertises a positive Hunger delta. A row that does not resolve is not.
pub(crate) fn is_food(pack: &ContentPack, object: ObjectDefId, row: u32) -> bool {
    crate::details::flyout_row(pack, object, row).is_some_and(|row| {
        row.advertises()
            .iter()
            .any(|&(need, delta)| usize::from(need) == NeedId::Hunger.index() && delta > 0.0)
    })
}

/// Integrates current mood once per simulation tick. A neutral band prevents
/// small fluctuations from accumulating; the ledger preserves sustained effects.
pub(crate) fn accrue_satisfaction(world: &mut World) {
    let tuning = world.resource::<Content>().0.tuning;
    let log_tick = world
        .get_resource::<ActivityLog>()
        .filter(|log| log.enabled())
        .map(|_| world.resource::<terri_core::SimClock>().tick);
    let mut observations = Vec::new();
    let people: Vec<_> = world
        .query_filtered::<Entity, (With<Agent>, With<terri_core::Satisfaction>)>()
        .iter(world)
        .collect();
    let changes: Vec<_> = people
        .into_iter()
        .filter_map(|person| {
            let index = person.index_u32();
            let mood = if let Some((tick, &actor)) = log_tick.zip(world.get::<SimId>(person)) {
                let mut observation = Observation::default();
                observation.tick = tick;
                let mood = derive_mood_with_chores::<true>(
                    world,
                    index,
                    world.get_resource::<terri_core::chores::SavedChores>(),
                    &mut observation,
                )?;
                observations.push((actor, observation));
                mood
            } else {
                derive_mood(world, index)?
            };
            let delta = satisfaction_change(mood.overall_score, &tuning);
            Some((person, delta))
        })
        .collect();
    for (person, delta) in changes {
        world
            .get_mut::<terri_core::Satisfaction>(person)
            .unwrap()
            .add(delta);
    }
    if let Some(tick) = log_tick {
        world
            .resource_mut::<ActivityLog>()
            .observe_mood(tick, observations);
    }
}

fn satisfaction_change(score: f32, tuning: &terri_data::Tuning) -> f32 {
    let excess = (score.abs() - tuning.satisfaction_mood_neutral_band).max(0.0);
    score.signum() * excess / (100.0 - tuning.satisfaction_mood_neutral_band)
        * tuning.satisfaction_mood_per_tick
}

/// Missing ownership is an individual concern, independent of household capacity.
fn has_assigned_bed(world: &World, person: SimId) -> bool {
    let pack = world.resource::<Content>().0;
    if pack.sleep_tag.is_empty() {
        return true;
    }
    world
        .resource::<crate::beds::BedAssignments>()
        .assigned_to(person)
        .is_some_and(|place| {
            world.get::<SmartObject>(place.bed).is_some_and(|o| {
                pack.objects
                    .get(o.0 .0 as usize)
                    .is_some_and(|o| place.ordinal < crate::beds::capacity(pack, o))
            })
        })
}

/// Classifies the exact settled score for the HUD and activity log.
/// Values are the activity log's mood band codes.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum MoodBand {
    Miserable = 1,
    Low = 2,
    Okay = 3,
    Good = 4,
    Great = 5,
}

impl MoodBand {
    pub(crate) fn for_score(score: f32) -> Self {
        if score <= -50.0 {
            Self::Miserable
        } else if score <= -15.0 {
            Self::Low
        } else if score < 15.0 {
            Self::Okay
        } else if score < 50.0 {
            Self::Good
        } else {
            Self::Great
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Miserable => "Miserable",
            Self::Low => "Low",
            Self::Okay => "Okay",
            Self::Good => "Good",
            Self::Great => "Great",
        }
    }
}

fn overall_label(score: f32) -> &'static str {
    MoodBand::for_score(score).label()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_content;
    use terri_core::{SmartObject, NEED_MAX};
    use terri_data::{CompiledTrait, ContentPack};

    fn mood_log_housemates(feeling: f32) -> (Sim, Entity, Entity) {
        let mut sim = test_content::sim_with(12, 12, test_content::pack(Vec::new()));
        let mut relationships = Relationships::default();
        relationships.bump(SimId(7), feeling);
        let subject = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(50),
                SimName("Shayla".into()),
                Position { x: 1.0, y: 1.0 },
                Needs::all_at(50.0),
                NeedMood(-44_940),
                relationships,
                terri_core::Satisfaction::default(),
            ))
            .id();
        let companion = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(7),
                SimName("Bill".into()),
                Position { x: 1.0, y: 1.0 },
            ))
            .id();
        (sim, subject, companion)
    }

    fn settle_mood_log(sim: &mut Sim, tick: u64) {
        sim.world_mut().resource_mut::<terri_core::SimClock>().tick = tick;
        crate::company_mood::accrue(sim.world_mut());
        accrue_satisfaction(sim.world_mut());
    }

    fn mood_log_rows(sim: &Sim) -> Vec<crate::activity_log::LogRecord> {
        sim.activity_log()
            .records()
            .filter(|row| row.0[2] & 0xff == 13)
            .copied()
            .collect()
    }

    #[test]
    fn mood_log_follows_leaving_company_through_its_final_score_despite_opposing_need_drift() {
        let (mut sim, person, companion) = mood_log_housemates(1.0);
        settle_mood_log(&mut sim, 488);
        assert!(
            mood_log_rows(&sim).is_empty(),
            "first sample sets the baseline"
        );

        for minute in 1..=40 {
            sim.world_mut().get_mut::<Position>(companion).unwrap().x =
                1.0 + minute.min(20) as f32 / 5.0;
            sim.world_mut().get_mut::<NeedMood>(person).unwrap().0 += 6;
            settle_mood_log(&mut sim, 488 + minute);
            if minute == 15 {
                let rows = mood_log_rows(&sim);
                assert_eq!(rows.len(), 1, "visible if the player pauses mid-change");
                assert_eq!(rows[0].label2() & 1, 0, "the hold governs most of the loss");
            }
        }

        let updates = mood_log_rows(&sim);
        assert!(updates.len() > 1);
        assert!(
            updates.len() < 10,
            "small moves should not flood the staging ring"
        );
        assert!(updates.iter().all(|row| row.value(2) == 488));
        let end = updates.last().unwrap();
        assert_eq!(end.tick(), 528);
        assert_eq!(end.actor(), 50);
        assert_eq!(end.other(), 7);
        assert_eq!(end.label(), 2);
        assert_eq!(end.label2() & 1, 0, "the final fade occurs after movement");
        assert_eq!(
            [end.value(0), end.value(1), end.value(3)],
            [-1196, -2745, -1200]
        );
    }

    #[test]
    fn mood_log_keeps_the_company_cause_when_movement_does_not_change_the_fade() {
        let (mut sim, _, companion) = mood_log_housemates(1.0);
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 4.16;
        for tick in 101..=113 {
            settle_mood_log(&mut sim, tick);
        }
        assert!(mood_log_rows(&sim).is_empty());

        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 4.2;
        settle_mood_log(&mut sim, 114);

        let rows = mood_log_rows(&sim);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label(), 2);
        assert_eq!(rows[0].other(), 7);
        assert_eq!(rows[0].value(3), -420);
        assert_eq!(rows[0].label2() & 1, 0);
    }

    #[test]
    fn mood_log_counts_prior_fade_when_movement_lowers_the_current_floor() {
        let (mut sim, _, companion) = mood_log_housemates(1.0);
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 3.04;
        for tick in 101..=120 {
            settle_mood_log(&mut sim, tick);
        }

        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 5.0;
        settle_mood_log(&mut sim, 121);

        let rows = mood_log_rows(&sim);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.value(2) == 100));
        assert_eq!(rows[1].label(), 2);
        assert_eq!(rows[1].value(3), -630);
        assert_eq!(rows[1].label2() & 1, 0);
    }

    #[test]
    fn mood_log_identifies_distance_when_live_proximity_drives_company_mood() {
        let (mut sim, _, companion) = mood_log_housemates(1.0);
        settle_mood_log(&mut sim, 100);
        for minute in 1..=28 {
            sim.world_mut().get_mut::<Position>(companion).unwrap().x = 1.0 + minute as f32 / 20.0;
            settle_mood_log(&mut sim, 100 + minute);
        }
        let rows = mood_log_rows(&sim);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value(3), -405);
        assert_eq!(rows[0].label2() & 1, 1);

        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 1.0;
        settle_mood_log(&mut sim, 129);

        let rows = mood_log_rows(&sim);
        let approach = rows.last().unwrap();
        assert_eq!(approach.value(2), 128);
        assert_eq!(approach.value(3), 420);
        assert_eq!(approach.label2() & 1, 1);
    }

    #[test]
    fn mood_log_reversal_starts_at_the_previous_extreme() {
        let (mut sim, _, companion) = mood_log_housemates(-1.0);
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 5.0;
        settle_mood_log(&mut sim, 101);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 1.0;
        settle_mood_log(&mut sim, 102);

        let updates = mood_log_rows(&sim);
        assert_eq!(updates.len(), 2);
        assert_eq!([updates[0].value(2), updates[0].value(0)], [100, 1500]);
        assert_eq!([updates[1].value(2), updates[1].value(0)], [101, -1500]);
        assert_eq!(updates[1].label2() & 1, 1);
    }

    #[test]
    fn mood_log_does_not_claim_distance_when_affinity_explains_the_change() {
        let (mut sim, person, companion) = mood_log_housemates(1.0);
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 1.25;
        sim.world_mut()
            .get_mut::<Relationships>(person)
            .unwrap()
            .bump(SimId(7), -1.0);
        settle_mood_log(&mut sim, 101);

        let updates = mood_log_rows(&sim);
        let end = updates.last().unwrap();
        assert_eq!(end.label(), 2);
        assert_eq!(end.value(3), -1200);
        assert_eq!(end.label2() & 1, 0);
    }

    #[test]
    fn disabled_mood_log_discards_the_baseline_before_reenabling() {
        let (mut sim, _, companion) = mood_log_housemates(-1.0);
        settle_mood_log(&mut sim, 101);
        sim.set_activity_log_enabled(false);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 5.0;
        settle_mood_log(&mut sim, 102);
        assert!(mood_log_rows(&sim).is_empty());
        sim.set_activity_log_enabled(true);
        settle_mood_log(&mut sim, 103);
        assert!(mood_log_rows(&sim).is_empty());
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 1.0;
        settle_mood_log(&mut sim, 104);
        let updates = mood_log_rows(&sim);
        assert_eq!(updates.len(), 1);
        assert_eq!([updates[0].value(2), updates[0].value(0)], [103, -1500]);
    }

    #[test]
    fn comfortable_company_lingers_only_while_the_direction_is_liked_and_live() {
        let (mut sim, person, companion) = mood_log_housemates(1.0);
        let lift = |sim: &Sim| {
            mood(sim, person)
                .moodlets
                .into_iter()
                .find(|moodlet| moodlet.label == "Comforted by Bill")
                .map(|moodlet| moodlet.score)
        };
        assert_eq!(lift(&sim), Some(12.0));
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 5.0;
        settle_mood_log(&mut sim, 101);
        let after_leaving = lift(&sim).unwrap();
        assert!((after_leaving - 11.7).abs() < 1e-5);
        let hash = sim.world_hash();
        sim.flush_commands();
        assert_eq!(lift(&sim), Some(after_leaving));
        assert_eq!(sim.world_hash(), hash);

        for minute in 102..=139 {
            settle_mood_log(&mut sim, minute);
        }
        assert!((lift(&sim).unwrap() - 0.3).abs() < 1e-5);
        settle_mood_log(&mut sim, 140);
        assert_eq!(lift(&sim), None);

        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 2.0;
        assert_eq!(lift(&sim), Some(9.0));
        settle_mood_log(&mut sim, 141);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 5.0;
        sim.world_mut()
            .get_mut::<Relationships>(person)
            .unwrap()
            .set(SimId(7), 0.5);
        settle_mood_log(&mut sim, 142);
        assert!((lift(&sim).unwrap() - 4.35).abs() < 1e-5);
        sim.world_mut()
            .get_mut::<Relationships>(person)
            .unwrap()
            .set(SimId(7), 0.09);
        assert_eq!(lift(&sim), None);
        settle_mood_log(&mut sim, 143);
        sim.world_mut()
            .get_mut::<Relationships>(person)
            .unwrap()
            .set(SimId(7), 1.0);
        assert_eq!(lift(&sim), None, "neutral affinity clears the prior lift");

        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 1.0;
        settle_mood_log(&mut sim, 144);
        sim.world_mut().despawn(companion);
        assert_eq!(lift(&sim), None);
    }

    #[test]
    fn a_full_tick_fades_company_using_the_minutes_settled_affinity() {
        let (mut sim, person, companion) = mood_log_housemates(1.0);
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<Position>(companion).unwrap().x = 8.0;
        sim.tick();
        let affinity = sim
            .world()
            .get::<Relationships>(person)
            .unwrap()
            .feeling(SimId(7));
        assert!(
            affinity < 1.0,
            "the relationship also decays during this minute"
        );
        let lift = mood(&sim, person)
            .moodlets
            .into_iter()
            .find(|moodlet| moodlet.label == "Comforted by Bill")
            .unwrap()
            .score;
        assert!((lift - 11.7 * affinity).abs() < 1e-5);
    }

    #[test]
    fn unpublished_mood_changes_do_not_span_a_quiet_gap() {
        let (mut sim, person, _) = mood_log_housemates(0.0);
        settle_mood_log(&mut sim, 100);
        sim.world_mut().get_mut::<NeedMood>(person).unwrap().0 += 18_000;
        for tick in 101..=1000 {
            settle_mood_log(&mut sim, tick);
        }
        sim.world_mut().get_mut::<NeedMood>(person).unwrap().0 += 12_000;
        settle_mood_log(&mut sim, 1001);

        assert!(
            mood_log_rows(&sim).is_empty(),
            "the two small rises are separate"
        );

        sim.world_mut().get_mut::<NeedMood>(person).unwrap().0 += 15_000;
        settle_mood_log(&mut sim, 1002);
        let rows = mood_log_rows(&sim);
        assert_eq!(rows.len(), 1);
        assert_eq!([rows[0].value(2), rows[0].value(0)], [1000, 450]);
    }

    #[test]
    fn unpublished_mood_change_accumulates_continuous_small_steps() {
        let (mut sim, person, _) = mood_log_housemates(0.0);
        settle_mood_log(&mut sim, 100);
        for tick in 101..=510 {
            sim.world_mut().get_mut::<NeedMood>(person).unwrap().0 += 60;
            settle_mood_log(&mut sim, tick);
        }

        let rows = mood_log_rows(&sim);
        let first = rows
            .first()
            .expect("slow continuous progress crosses four points");
        assert_eq!(first.value(2), 100);
        assert_eq!(first.label(), 1);
    }

    #[test]
    fn mood_log_band_matches_the_hud_when_the_score_rounds_to_a_boundary() {
        for (need, rounded_score, hud_label, band) in [
            (-179_994, -5000, "Low", 2),
            (30_006, -1500, "Okay", 3),
            (209_994, 1500, "Okay", 3),
            (419_994, 5000, "Good", 4),
        ] {
            let (mut sim, person, _) = mood_log_housemates(0.0);
            settle_mood_log(&mut sim, 100);
            sim.world_mut().get_mut::<NeedMood>(person).unwrap().0 = need;
            settle_mood_log(&mut sim, 101);

            let rows = mood_log_rows(&sim);
            assert_eq!(rows.len(), 1);
            assert_eq!(mood(&sim, person).overall_label, hud_label);
            assert_eq!(rows[0].value(1), rounded_score);
            assert_eq!(rows[0].label2(), band << 8);
        }
    }

    /// A condition with a reserved label would put two identical labels in
    /// the Mood panel. Traits need distinct labels across the details sheet.
    #[test]
    fn no_trait_label_repeats_a_need_moodlet() {
        let mut taken = vec![MOOD_FROM_NEEDS, FEELING_SICK, BURNT_DINNER, HAD_A_FIGHT];
        taken.extend(CAREER_LABELS);
        for trait_def in &terri_data::pack().traits {
            assert!(
                !taken
                    .iter()
                    .any(|label| label.eq_ignore_ascii_case(trait_def.label.trim())),
                "trait '{}' is labelled '{}', which the Mood panel already uses",
                trait_def.id,
                trait_def.label
            );
        }
    }

    #[test]
    fn mood_contribution_has_a_neutral_band_and_a_signed_linear_rate() {
        let tuning = terri_data::Tuning {
            satisfaction_mood_per_tick: 0.025,
            ..test_content::tuning()
        };
        for score in [-15.0, -10.0, 0.0, 10.0, 15.0] {
            assert_eq!(satisfaction_change(score, &tuning), 0.0);
        }
        for (score, expected) in [
            (-100.0, -0.025),
            (-57.5, -0.0125),
            (57.5, 0.0125),
            (100.0, 0.025),
        ] {
            assert_eq!(satisfaction_change(score, &tuning), expected);
        }
    }

    #[test]
    fn mood_reads_and_paused_commands_do_not_accrue_satisfaction() {
        let mut sim = Sim::new_from_shipped_lot();
        let before = sim.world_hash();
        let people: Vec<_> = sim
            .world_mut()
            .query_filtered::<Entity, With<Agent>>()
            .iter(sim.world())
            .collect();
        for _ in 0..20 {
            for person in &people {
                assert!(sim.mood_of(person.index_u32()).is_some());
            }
            sim.flush_commands();
        }
        assert_eq!(sim.world_hash(), before);
    }

    #[test]
    fn the_full_tick_applies_mood_after_death_and_never_to_the_dead() {
        let mut sim = Sim::new_with_lot(8, 8);
        let bed = terri_data::pack()
            .objects
            .iter()
            .position(|object| object.id == "double_bed")
            .unwrap();
        sim.world_mut().spawn((
            SmartObject(terri_core::ObjectDefId(bed as u32)),
            Position { x: 4.0, y: 4.0 },
        ));
        let victim = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(0),
                SimName("Alex".into()),
                Position { x: 1.0, y: 1.0 },
                Needs::all_at(100.0),
            ))
            .id();
        sim.world_mut()
            .get_mut::<Needs>(victim)
            .unwrap()
            .set(NeedId::Hunger, 0.0);
        let mut ledger = terri_core::Satisfaction::from_value(0.0);
        ledger.add(50.0);
        let mut feelings = Relationships::default();
        feelings.bump(SimId(0), 1.0);
        let survivor = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(1),
                SimName("Jo".into()),
                Position { x: 2.0, y: 1.0 },
                Needs::all_at(100.0),
                NeedMood(120_000),
                ledger,
                feelings,
            ))
            .id();
        sim.world_mut()
            .insert_resource(terri_core::SimIdAllocator::resumed(2));
        let threshold = sim.world().resource::<Content>().0.tuning.death_after_ticks;
        sim.world_mut()
            .resource_mut::<terri_core::save::SavedMortality>()
            .counts = vec![(victim.index_u32(), threshold - 1)];
        sim.tick();
        assert!(sim.world().get_entity(victim).is_err());
        assert!(sim
            .mood_of(survivor.index_u32())
            .unwrap()
            .moodlets
            .iter()
            .any(|m| m.label == "Grieving Alex"));
        assert_eq!(
            sim.world()
                .get::<terri_core::Satisfaction>(survivor)
                .unwrap()
                .value(),
            50.0
        );
        // Without grief this same comfortable survivor gains satisfaction.
        sim.world_mut()
            .resource_mut::<terri_core::save::SavedMortality>()
            .deaths
            .clear();
        sim.tick();
        assert!(
            sim.world()
                .get::<terri_core::Satisfaction>(survivor)
                .unwrap()
                .value()
                > 50.0
        );
    }

    #[test]
    fn sustained_mood_changes_satisfaction_in_both_directions() {
        let mut sim = Sim::new();
        let happy = subject(&mut sim, Needs::all_at(55.0));
        let sad = subject(&mut sim, Needs::all_at(55.0));
        let neutral = subject(&mut sim, Needs::all_at(55.0));
        sim.world_mut().entity_mut(happy).insert(NeedMood(120_000));
        sim.world_mut().entity_mut(sad).insert(NeedMood(-504_000));
        for person in [happy, sad, neutral] {
            let mut ledger = terri_core::Satisfaction::from_value(0.0);
            ledger.add(50.0);
            sim.world_mut().entity_mut(person).insert(ledger);
        }
        // Fixed mood isolates its effect from neglect, decay, work and hobbies.
        super::accrue_satisfaction(sim.world_mut());
        let read = |sim: &Sim, person| {
            sim.world()
                .get::<terri_core::Satisfaction>(person)
                .unwrap()
                .value()
        };
        let first_happy = read(&sim, happy);
        let first_sad = read(&sim, sad);
        assert!(first_happy > 50.0 && first_happy < 50.01);
        assert!(first_sad < 50.0 && first_sad > 49.99);
        for _ in 1..1440 {
            super::accrue_satisfaction(sim.world_mut());
        }
        assert!(read(&sim, happy) > first_happy + 0.03);
        assert!(read(&sim, sad) < first_sad - 0.1);
        assert_eq!(read(&sim, neutral), 50.0);
    }

    #[test]
    fn shipped_rates_move_extreme_mood_over_months_and_ordinary_mood_over_years() {
        let tuning = &terri_data::pack().tuning;
        for score in [-100.0, 100.0] {
            let mut ledger = terri_core::Satisfaction::default();
            let change = super::satisfaction_change(score, tuning);
            for _ in 0..30 * 1440 {
                ledger.add(change);
            }
            assert!((ledger.value() - 50.0).abs() > 16.0);
            assert!((ledger.value() - 50.0).abs() < 18.0);
            for _ in 30 * 1440..100 * 1440 {
                ledger.add(change);
            }
            assert_eq!(ledger.value(), if score > 0.0 { 100.0 } else { 0.0 });
        }
        let mut ordinary = terri_core::Satisfaction::default();
        for _ in 0..365 * 1440 {
            ordinary.add(super::satisfaction_change(20.0, tuning));
        }
        assert!((60.0..64.0).contains(&ordinary.value()));
        let mut at_ceiling = terri_core::Satisfaction::from_value(100.0);
        at_ceiling.add(-tuning.neglect_bleed_per_tick);
        assert!(
            at_ceiling.value() < 100.0,
            "neglect must survive f32 rounding at the ceiling"
        );
    }

    fn subject(sim: &mut Sim, needs: Needs) -> Entity {
        sim.world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, needs))
            .id()
    }

    fn mood(sim: &Sim, entity: Entity) -> MoodSnapshot {
        sim.mood_of(entity.index_u32())
            .expect("the fixture entity is a live sim")
    }

    fn held_needs_pack() -> ContentPack {
        ContentPack {
            decay_per_tick: [0.0; terri_core::NEED_COUNT],
            ..test_content::pack(Vec::new()).clone()
        }
    }

    #[test]
    fn hourly_need_mood_uses_each_tiers_boundaries_and_combines_all_needs() {
        let mut pack = held_needs_pack();
        pack.need_mood.balance_fade_denominator = 0;
        let pack = Box::leak(Box::new(pack));
        let mut sim = test_content::sim_with(8, 8, pack);
        let cases = [
            (0.0, 50.0, -0.30),
            (0.01, 50.0, 0.0),
            (79.99, 50.0, 0.0),
            (80.0, 50.0, 0.03),
            (90.0, 50.0, 0.03),
            (90.01, 50.0, 0.04),
            (0.0, 90.0, -0.12),
            (0.0, 100.0, -0.06),
        ]
        .map(|(hunger, other_needs, expected)| {
            let mut needs = Needs::all_at(other_needs);
            needs.set(NeedId::Hunger, hunger);
            (subject(&mut sim, needs), hunger, other_needs, expected)
        });

        for _ in 0..60 {
            sim.tick();
        }
        for (person, hunger, other_needs, expected) in cases {
            assert_eq!(
                mood(&sim, person).overall_score,
                expected,
                "Hunger {hunger}, other needs {other_needs}"
            );
        }
    }

    #[test]
    fn neutral_needs_fade_both_signs_to_about_half_in_twelve_hours() {
        let pack = Box::leak(Box::new(held_needs_pack()));
        let mut sim = test_content::sim_with(8, 8, pack);
        let positive = subject(&mut sim, Needs::all_at(50.0));
        let negative = subject(&mut sim, Needs::all_at(50.0));
        sim.world_mut()
            .entity_mut(positive)
            .insert(NeedMood(60_000));
        sim.world_mut()
            .entity_mut(negative)
            .insert(NeedMood(-60_000));

        for _ in 0..720 {
            sim.tick();
        }

        let positive = sim.world().get::<NeedMood>(positive).unwrap().0;
        let negative = sim.world().get::<NeedMood>(negative).unwrap().0;
        assert!(
            (29_900..=30_100).contains(&positive),
            "remaining balance {positive}"
        );
        assert_eq!(negative, -positive);
    }

    #[test]
    fn one_unit_of_old_need_mood_fades_to_exactly_zero() {
        let pack = Box::leak(Box::new(held_needs_pack()));
        let mut sim = test_content::sim_with(8, 8, pack);
        let positive = subject(&mut sim, Needs::all_at(50.0));
        let negative = subject(&mut sim, Needs::all_at(50.0));
        sim.world_mut().entity_mut(positive).insert(NeedMood(1));
        sim.world_mut().entity_mut(negative).insert(NeedMood(-1));

        sim.tick();
        assert_eq!(sim.world().get::<NeedMood>(positive), Some(&NeedMood(1)));
        assert_eq!(sim.world().get::<NeedMood>(negative), Some(&NeedMood(-1)));

        for _ in 1..2048 {
            sim.tick();
        }

        assert_eq!(mood(&sim, positive).overall_score, 0.0);
        assert_eq!(mood(&sim, negative).overall_score, 0.0);
        assert!(mood(&sim, positive).moodlets.is_empty());
        assert!(mood(&sim, negative).moodlets.is_empty());
    }

    #[test]
    fn healthy_needs_recover_old_losses_while_small_new_gains_still_accumulate() {
        let pack = Box::leak(Box::new(held_needs_pack()));
        let mut sim = test_content::sim_with(8, 8, pack);
        let recovering = subject(&mut sim, Needs::all_at(100.0));
        sim.world_mut()
            .entity_mut(recovering)
            .insert(NeedMood(-60_000));
        let mut needs = Needs::all_at(50.0);
        needs.set(NeedId::Hygiene, 80.0);
        let small_gain = subject(&mut sim, needs);

        for _ in 0..60 {
            sim.tick();
        }
        let small_gain = sim.world().get::<NeedMood>(small_gain).unwrap().0;
        assert!((170..=180).contains(&small_gain), "new gain {small_gain}");

        for _ in 60..720 {
            sim.tick();
        }
        let recovering = sim.world().get::<NeedMood>(recovering).unwrap().0;
        assert!(
            (-16_000..=-15_000).contains(&recovering),
            "remaining loss {recovering}"
        );
    }

    #[test]
    fn full_needs_start_neutral_and_accrue_only_during_full_ticks() {
        let mut sim = test_content::sim_with(8, 8, test_content::pack(Vec::new()));
        let person = subject(&mut sim, Needs::all_at(100.0));
        for _ in 0..5 {
            assert!(mood(&sim, person).moodlets.is_empty());
            sim.flush_commands();
        }

        sim.tick();
        assert_eq!(mood(&sim, person).overall_score, 28.0 / 6000.0);
    }

    #[test]
    fn need_mood_uses_the_levels_after_decay() {
        let pack = test_content::pack(Vec::new());
        let mut sim = test_content::sim_with(8, 8, pack);
        let mut needs = Needs::all_at(50.0);
        needs.set(NeedId::Hunger, pack.decay_per_tick[NeedId::Hunger.index()]);
        needs.set(NeedId::Energy, 80.001);
        let person = subject(&mut sim, needs);

        sim.tick();
        assert_eq!(
            sim.world()
                .get::<Needs>(person)
                .unwrap()
                .get(NeedId::Hunger),
            0.0
        );
        assert!(
            sim.world()
                .get::<Needs>(person)
                .unwrap()
                .get(NeedId::Energy)
                < 80.0
        );
        assert_eq!(mood(&sim, person).overall_score, -30.0 / 6000.0);
    }

    #[test]
    fn a_need_refilled_during_the_minute_avoids_the_empty_charge() {
        let pack = test_content::pack(vec![test_content::object(
            "meal",
            &[(NeedId::Hunger, 10.0)],
            10,
        )]);
        let mut sim = test_content::sim_with(8, 8, pack);
        let mut needs = Needs::all_at(50.0);
        needs.set(NeedId::Hunger, 0.0);
        needs.set(NeedId::Energy, 0.0);
        let person = subject(&mut sim, needs);
        let object = sim.spawn_object(Position { x: 1.0, y: 2.0 }, ObjectDefId(0));
        sim.world_mut().entity_mut(person).insert((
            terri_core::Target {
                object,
                interaction: 0,
            },
            terri_core::Eating {
                object: ObjectDefId(0),
                interaction: 0,
                remaining_ticks: 10,
            },
        ));

        sim.tick();
        assert_eq!(
            sim.world()
                .get::<Needs>(person)
                .unwrap()
                .get(NeedId::Hunger),
            1.0
        );
        assert_eq!(mood(&sim, person).overall_score, -30.0 / 6000.0);
    }

    #[test]
    fn refilling_an_empty_need_keeps_the_balance_until_time_advances() {
        let mut sim = test_content::sim_with(8, 8, test_content::pack(Vec::new()));
        let mut needs = Needs::all_at(50.0);
        needs.set(NeedId::Hunger, 0.0);
        let person = subject(&mut sim, needs);
        for _ in 0..12 {
            sim.tick();
        }
        let after_loss = mood(&sim, person).overall_score;
        assert!(after_loss < 0.0);

        sim.world_mut()
            .entity_mut(person)
            .insert(Needs::all_at(50.0));
        sim.flush_commands();
        assert_eq!(mood(&sim, person).overall_score, after_loss);
        for _ in 0..60 {
            sim.tick();
        }
        let after_fade = mood(&sim, person).overall_score;
        assert!(after_fade > after_loss && after_fade < 0.0);
    }

    #[test]
    fn need_mood_clamps_after_adding_the_minute_net_change() {
        let mut pack = test_content::pack(Vec::new()).clone();
        pack.need_mood.balance_fade_denominator = 0;
        let mut sim = test_content::sim_with(8, 8, Box::leak(Box::new(pack)));
        let high = subject(&mut sim, Needs::all_at(100.0));
        let low = subject(&mut sim, Needs::all_at(0.0));
        sim.world_mut().entity_mut(high).insert(NeedMood(599_999));
        sim.world_mut().entity_mut(low).insert(NeedMood(-599_999));

        sim.tick();
        let units = |sim: &Sim, person| sim.world().get::<NeedMood>(person).unwrap().0;
        assert_eq!(units(&sim, high), 600_000);
        assert_eq!(units(&sim, low), -600_000);

        sim.world_mut()
            .get_mut::<Needs>(high)
            .unwrap()
            .set(NeedId::Comfort, 0.0);
        sim.world_mut()
            .get_mut::<Needs>(low)
            .unwrap()
            .set(NeedId::Comfort, 100.0);
        sim.tick();
        assert_eq!(units(&sim, high), 599_994);
        assert_eq!(units(&sim, low), -600_000);
    }

    #[test]
    fn world_hash_distinguishes_need_mood_by_person_and_exact_amount() {
        let mut sim = test_content::sim_with(8, 8, test_content::pack(Vec::new()));
        let first = subject(&mut sim, Needs::all_at(50.0));
        let second = subject(&mut sim, Needs::all_at(50.0));
        let baseline = sim.world_hash();
        sim.world_mut().entity_mut(first).insert(NeedMood(0));
        assert_eq!(sim.world_hash(), baseline);

        sim.world_mut().entity_mut(first).insert(NeedMood(1));
        let positive = sim.world_hash();
        assert_ne!(positive, baseline);
        sim.world_mut().entity_mut(first).insert(NeedMood(-1));
        assert_ne!(sim.world_hash(), positive);
        sim.world_mut().entity_mut(first).insert(NeedMood(0));
        sim.world_mut().entity_mut(second).insert(NeedMood(1));
        assert_ne!(sim.world_hash(), positive);
    }

    #[test]
    fn only_unassigned_people_receive_the_bed_penalty_even_with_spare_capacity() {
        let mut sim = Sim::new_from_shipped_lot();
        crate::beds::automatic::assign(sim.world_mut());
        let people: Vec<_> = sim
            .world_mut()
            .query::<(Entity, &SimId)>()
            .iter(sim.world())
            .map(|(e, id)| (e, *id))
            .collect();
        let (person, id) = people
            .iter()
            .copied()
            .find(|(_, id)| has_assigned_bed(sim.world(), *id))
            .unwrap();
        assert!(!mood(&sim, person)
            .moodlets
            .iter()
            .any(|m| m.label == "No assigned bed"));
        let place = sim
            .world()
            .resource::<crate::beds::BedAssignments>()
            .assigned_to(id)
            .unwrap();
        sim.world_mut()
            .resource_mut::<crate::beds::BedAssignments>()
            .set(id, None);
        assert!(mood(&sim, person)
            .moodlets
            .iter()
            .any(|m| m.label == "No assigned bed" && m.score == -20.));
        sim.world_mut()
            .resource_mut::<crate::beds::BedAssignments>()
            .set(id, Some(place));
        assert!(!mood(&sim, person)
            .moodlets
            .iter()
            .any(|m| m.label == "No assigned bed"));
        sim.world_mut().despawn(place.bed);
        assert!(mood(&sim, person)
            .moodlets
            .iter()
            .any(|m| m.label == "No assigned bed" && m.score == -20.));
    }

    fn condition(label: &str) -> CompiledTrait {
        CompiledTrait {
            starting_satisfaction_offset: 0.0,
            id: label.to_lowercase().replace(' ', "_"),
            label: label.to_string(),
            tag: "resting".to_string(),
            kind: CompiledTraitKind::Condition {
                accrual_scale: 0.5,
                manage_per_completion: 0.01,
                start_severity: 0.5,
            },
            description: String::new(),
        }
    }

    fn capability(label: &str) -> CompiledTrait {
        CompiledTrait {
            starting_satisfaction_offset: 0.0,
            id: label.to_lowercase().replace(' ', "_"),
            label: label.to_string(),
            tag: "cooking".to_string(),
            kind: CompiledTraitKind::Capability {
                start_level: 0.25,
                fail_delta_scale: 0.0,
            },
            description: String::new(),
        }
    }

    fn disposition(label: &str) -> CompiledTrait {
        CompiledTrait {
            starting_satisfaction_offset: 0.0,
            id: label.to_lowercase().replace(' ', "_"),
            label: label.to_string(),
            tag: "reading".to_string(),
            kind: CompiledTraitKind::Disposition {
                score_multiplier: 1.5,
            },
            description: String::new(),
        }
    }

    fn pack_with_traits(traits: Vec<CompiledTrait>) -> &'static ContentPack {
        let base = test_content::pack(Vec::new());
        Box::leak(Box::new(ContentPack {
            traits,
            ..base.clone()
        }))
    }

    #[test]
    fn overall_labels_include_each_exact_boundary() {
        assert_eq!(overall_label(-50.0), "Miserable");
        assert_eq!(overall_label(-49.999), "Low");
        assert_eq!(overall_label(-15.0), "Low");
        assert_eq!(overall_label(-14.999), "Okay");
        assert_eq!(overall_label(14.999), "Okay");
        assert_eq!(overall_label(15.0), "Good");
        assert_eq!(overall_label(49.999), "Good");
        assert_eq!(overall_label(50.0), "Great");
    }

    #[test]
    fn every_generic_condition_contributes_in_trait_index_order_above_the_cutoff() {
        let pack = pack_with_traits(vec![
            condition("Paperwork allergy"),
            disposition("Night owl"),
            condition("Jet lag"),
            capability("Learning to cook"),
            condition("Barely present"),
        ]);
        let mut sim = test_content::sim_with(8, 8, pack);
        let subject = subject(&mut sim, Needs::all_at(50.0));
        sim.world_mut()
            .entity_mut(subject)
            .insert(Traits::from_entries(vec![
                (4, 0.05),
                (3, 0.9),
                (2, 0.2),
                (1, 0.8),
                (0, 0.5),
            ]));

        let snapshot = mood(&sim, subject);
        assert_eq!(
            snapshot.moodlets,
            vec![
                Moodlet {
                    label: "Paperwork allergy".to_string(),
                    score: -15.0,
                },
                Moodlet {
                    label: "Jet lag".to_string(),
                    score: -6.0,
                },
            ],
            "condition kind and content label drive mood; ids and other kinds do not"
        );
        assert_eq!(snapshot.overall_score, -21.0);
        assert_eq!(snapshot.overall_label, "Low");
    }

    #[test]
    fn relationship_moodlets_are_directional_proximity_bounded_and_sim_id_sorted() {
        let pack = test_content::pack(Vec::new());
        let mut sim = test_content::sim_with(12, 12, pack);
        let subject = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(50),
                SimName("Subject".to_string()),
                Position { x: 1.0, y: 1.0 },
                Needs::all_at(50.0),
                Relationships::default(),
            ))
            .id();

        let people = [
            (7, "Close friend", 1.0, 1.0),
            (2, "Awkward neighbour", 3.0, 1.0),
            (5, "Distant friend", 4.0, 1.0),
            (3, "At the boundary", 5.0, 1.0),
            (4, "Near stranger", 1.0, 2.0),
            (8, "Exactly known", 1.0, 2.0),
        ];
        let mut entities = Vec::new();
        for (sim_id, name, x, y) in people {
            entities.push(
                sim.world_mut()
                    .spawn((
                        Agent,
                        SimId(sim_id),
                        SimName(name.to_string()),
                        Position { x, y },
                        Needs::all_at(50.0),
                        Relationships::default(),
                    ))
                    .id(),
            );
        }
        // Named but not an Agent, and an Agent without a name, are not
        // live named sims for this projection.
        sim.world_mut().spawn((
            SimId(1),
            SimName("A labelled chair".to_string()),
            Position { x: 1.0, y: 1.0 },
        ));
        sim.world_mut().spawn((
            Agent,
            SimId(6),
            Position { x: 1.0, y: 1.0 },
            Needs::all_at(50.0),
        ));

        {
            let mut relationships = sim
                .world_mut()
                .get_mut::<Relationships>(subject)
                .expect("subject carries the directional map");
            relationships.bump(SimId(7), 1.0);
            relationships.bump(SimId(2), -0.8);
            relationships.bump(SimId(5), 0.5);
            relationships.bump(SimId(3), 1.0);
            relationships.bump(SimId(4), 0.099);
            relationships.bump(SimId(8), 0.1);
            relationships.bump(SimId(1), 1.0);
            relationships.bump(SimId(6), 1.0);
        }
        // Reciprocal feelings are deliberately opposite. Only Subject's map
        // may contribute.
        for (entity, reciprocal) in entities.into_iter().zip([-1.0, 1.0, -1.0, -1.0, 1.0, -1.0]) {
            sim.world_mut()
                .get_mut::<Relationships>(entity)
                .expect("other carries a map")
                .bump(SimId(50), reciprocal);
        }

        let snapshot = mood(&sim, subject);
        assert_eq!(
            snapshot
                .moodlets
                .iter()
                .map(|moodlet| moodlet.label.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Uneasy around Awkward neighbour",
                "Comforted by Distant friend",
                "Comforted by Close friend",
                "Comforted by Exactly known",
                "No assigned bed",
            ],
            "query and spawn order must collapse to stable SimId order"
        );
        let scores = snapshot
            .moodlets
            .iter()
            .map(|moodlet| moodlet.score)
            .collect::<Vec<_>>();
        assert!((scores[0] - -6.0).abs() < 1e-6);
        assert!((scores[1] - 1.5).abs() < 1e-6);
        assert!((scores[2] - 12.0).abs() < 1e-6);
        assert!((scores[3] - 0.9).abs() < 1e-6);
        assert_eq!(scores[4], -20.0);
        assert!((snapshot.overall_score - -11.6).abs() < 1e-6);
    }

    #[test]
    fn missing_stale_and_non_sim_indices_return_none_and_the_read_is_pure() {
        let pack = test_content::pack(vec![test_content::object(
            "chair",
            &[(NeedId::Comfort, 10.0)],
            5,
        )]);
        let mut sim = test_content::sim_with(8, 8, pack);
        let subject = subject(&mut sim, Needs::all_at(NEED_MAX));
        let object = sim
            .world_mut()
            .spawn((
                Position { x: 2.0, y: 2.0 },
                SmartObject(terri_core::ObjectDefId(0)),
            ))
            .id();
        let stale = sim
            .world_mut()
            .spawn((Agent, Position { x: 3.0, y: 3.0 }, Needs::all_at(50.0)))
            .id();
        let stale_index = stale.index_u32();
        assert!(sim.world_mut().despawn(stale));
        let before = sim.save_snapshot();

        assert!(sim.mood_of(u32::MAX).is_none());
        assert!(sim.mood_of(stale_index).is_none());
        assert!(sim.mood_of(object.index_u32()).is_none());
        assert!(sim.mood_of(subject.index_u32()).is_some());
        assert_eq!(
            sim.save_snapshot(),
            before,
            "a projection read must not create state that Save V1 could persist"
        );
    }

    /// Tim from the shipped household, on the shipped lot.
    fn shipped_tim() -> (Sim, Entity) {
        let mut sim = Sim::new_from_shipped_lot();
        let tim = person_named(&mut sim, "Tim");
        (sim, tim)
    }

    fn person_named(sim: &mut Sim, name: &str) -> Entity {
        sim.world_mut()
            .query::<(Entity, &SimName)>()
            .iter(sim.world())
            .find(|(_, person)| person.0 == name)
            .unwrap_or_else(|| panic!("{name} is in the shipped household"))
            .0
    }

    /// The shipped (definition, flyout row) of one object's own interaction.
    fn shipped_row(object: &str, interaction: &str) -> (ObjectDefId, u32) {
        let pack = terri_data::pack();
        let id = pack.find(object).expect("a shipped object");
        let row = pack
            .object(id)
            .interactions
            .iter()
            .position(|candidate| candidate.id == interaction)
            .expect("a shipped interaction");
        (id, row as u32)
    }

    /// Current public recipe actions carry their own stable row.
    fn shipped_chain_row(object: &str, chain: &str) -> (ObjectDefId, u32) {
        let pack = terri_data::pack();
        let id = pack.find(object).expect("a shipped object");
        let row = crate::action_rows::rows(pack, id)
            .into_iter()
            .find(|row| row.public && row.recipe.is_some_and(|(_, c)| c.id == chain))
            .expect("the object offers this recipe")
            .row;
        (id, row)
    }

    /// Replaces a person's habituation with exactly these values.
    fn set_habituation(sim: &mut Sim, person: Entity, rows: &[(ObjectDefId, u32, f32)]) {
        let cap = sim.world().resource::<Content>().0.tuning.habituation_max;
        let mut habits = Habituation::default();
        for &(object, row, value) in rows {
            habits.bump(object, row, value, cap);
        }
        for &(object, row, value) in rows {
            assert_eq!(
                habits.get(object, row),
                value,
                "the fixture sets exact values"
            );
        }
        sim.world_mut().entity_mut(person).insert(habits);
    }

    /// The moodlets [OD-moodlets] adds, in the order mood lists them.
    fn repetition_moodlets(snapshot: &MoodSnapshot) -> Vec<Moodlet> {
        snapshot
            .moodlets
            .iter()
            .filter(|moodlet| {
                moodlet.label.starts_with("Overdoing ") || moodlet.label == FEELING_SICK
            })
            .cloned()
            .collect()
    }

    fn next_above(value: f32) -> f32 {
        assert!(value > 0.0 && value.is_finite());
        f32::from_bits(value.to_bits() + 1)
    }

    fn next_below(value: f32) -> f32 {
        assert!(value > 0.0 && value.is_finite());
        f32::from_bits(value.to_bits() - 1)
    }

    /// [OD-moodlets] item 1: only a value strictly above
    /// `overdoing_threshold` costs mood, and the cost starts at zero.
    #[test]
    fn exactly_at_the_threshold_is_not_overdoing() {
        let (mut sim, tim) = shipped_tim();
        let tuning = terri_data::pack().tuning;
        let (television, watch) = shipped_row("television", "watch_tv");
        set_habituation(
            &mut sim,
            tim,
            &[(television, watch, tuning.overdoing_threshold)],
        );
        assert_eq!(
            repetition_moodlets(&mood(&sim, tim)),
            Vec::new(),
            "a value exactly at the threshold is not overdoing"
        );

        let above = next_above(tuning.overdoing_threshold);
        set_habituation(&mut sim, tim, &[(television, watch, above)]);
        let moodlets = repetition_moodlets(&mood(&sim, tim));
        assert_eq!(moodlets.len(), 1, "{moodlets:?}");
        assert_eq!(moodlets[0].label, "Overdoing Watch TV");
        assert!(
            moodlets[0].score < 0.0 && moodlets[0].score > -1e-4,
            "one f32 step above the threshold costs almost nothing: {}",
            moodlets[0].score
        );
    }

    /// [OD-moodlets] item 1 and [L55]: the score is linear from zero at the
    /// threshold to the whole penalty at the cap, and the label is the one
    /// the Sim details repetition row shows, for an interaction row and for
    /// a chain row alike.
    #[test]
    fn overdoing_score_grows_linearly_to_the_penalty_at_the_cap() {
        let shipped = terri_data::pack().tuning;
        assert_eq!(
            (
                shipped.habituation_max,
                shipped.overdoing_threshold,
                shipped.overdoing_penalty
            ),
            (3.0, 1.0, 20.0),
            "the golden values below are for the shipped tuning"
        );
        assert_eq!(overdoing_score(1.0, &shipped), 0.0);
        assert_eq!(overdoing_score(1.5, &shipped), -5.0);
        assert_eq!(overdoing_score(2.0, &shipped), -10.0);
        assert_eq!(overdoing_score(3.0, &shipped), -20.0);
        // Distinct values for every knob, so swapping any two of them in
        // the formula moves a result.
        let other = terri_data::Tuning {
            habituation_max: 5.0,
            overdoing_threshold: 2.0,
            overdoing_penalty: 30.0,
            ..shipped
        };
        assert_eq!(overdoing_score(2.0, &other), 0.0);
        assert_eq!(overdoing_score(3.5, &other), -15.0);
        assert_eq!(overdoing_score(5.0, &other), -30.0);

        let (mut sim, tim) = shipped_tim();
        let (television, watch) = shipped_row("television", "watch_tv");
        let (fridge, dinner) = shipped_chain_row("fridge", "cook_dinner");
        let midpoint = (shipped.overdoing_threshold + shipped.habituation_max) / 2.0;
        assert!(
            midpoint < shipped.sick_threshold,
            "Cook dinner is food; below the sick threshold it shows overdoing only"
        );
        set_habituation(
            &mut sim,
            tim,
            &[
                (television, watch, shipped.habituation_max),
                (fridge, dinner, midpoint),
            ],
        );
        let moodlets = repetition_moodlets(&mood(&sim, tim));
        let details = sim.details_of(tim.index_u32()).unwrap().repeated;
        let label_of = |object: ObjectDefId, row: u32| {
            let detail = details
                .iter()
                .find(|detail| detail.object == object.0 && detail.interaction == row)
                .expect("the details list the row");
            format!("Overdoing {}", detail.activity_label)
        };
        let score_of = |label: &str| {
            moodlets
                .iter()
                .find(|moodlet| moodlet.label == label)
                .unwrap_or_else(|| panic!("no '{label}' in {moodlets:?}"))
                .score
        };
        assert_eq!(moodlets.len(), 2, "{moodlets:?}");
        assert_eq!(label_of(television, watch), "Overdoing Watch TV");
        assert_eq!(label_of(fridge, dinner), "Overdoing Cook dinner");
        assert!((score_of("Overdoing Watch TV") - -shipped.overdoing_penalty).abs() < 1e-4);
        assert!(
            (score_of("Overdoing Cook dinner") - -shipped.overdoing_penalty / 2.0).abs() < 1e-4
        );
    }

    /// [OD-moodlets] item 2: one `Feeling sick` per person however many
    /// food rows qualify, from exactly `sick_threshold`, and never for an
    /// activity that does not feed.
    #[test]
    fn feeling_sick_appears_once_per_person_and_only_for_food() {
        let pack = terri_data::pack();
        let tuning = pack.tuning;
        let (fridge, snack) = shipped_row("fridge", "grab_snack");
        let (_, dinner) = shipped_chain_row("fridge", "cook_dinner");
        let (television, watch) = shipped_row("television", "watch_tv");
        let (sink, clean_dishes) = shipped_chain_row("kitchen_sink", "clean_dishes");
        // Food is a positive Hunger delta on the row, whether the row is an
        // interaction or a chain.
        assert!(is_food(pack, fridge, snack));
        assert!(is_food(pack, fridge, dinner));
        assert!(!is_food(pack, television, watch));
        assert!(
            !is_food(pack, sink, clean_dishes),
            "a chain that feeds nobody"
        );
        assert!(
            !is_food(pack, fridge, u32::MAX),
            "a row that does not exist"
        );
        let custom = test_content::pack(vec![
            test_content::object(
                "diet_pill",
                &[(NeedId::Hunger, -5.0), (NeedId::Fun, 10.0)],
                5,
            ),
            test_content::object("biscuit", &[(NeedId::Hunger, 5.0)], 5),
        ]);
        assert!(
            !is_food(custom, ObjectDefId(0), 0),
            "a row that costs hunger does not feed"
        );
        assert!(is_food(custom, ObjectDefId(1), 0));

        let (mut sim, tim) = shipped_tim();
        set_habituation(
            &mut sim,
            tim,
            &[
                (fridge, snack, tuning.sick_threshold),
                (fridge, dinner, tuning.sick_threshold),
            ],
        );
        let moodlets = repetition_moodlets(&mood(&sim, tim));
        assert_eq!(
            moodlets
                .iter()
                .map(|moodlet| moodlet.label.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Overdoing Grab a snack",
                "Overdoing Cook dinner",
                "Feeling sick"
            ],
            "two food rows at the threshold make one person sick once"
        );
        assert_eq!(moodlets[2].score, -tuning.sick_penalty);

        let below = next_below(tuning.sick_threshold);
        set_habituation(
            &mut sim,
            tim,
            &[(fridge, snack, below), (fridge, dinner, below)],
        );
        assert!(
            !repetition_moodlets(&mood(&sim, tim))
                .iter()
                .any(|moodlet| moodlet.label == FEELING_SICK),
            "just below the threshold is not sick"
        );

        set_habituation(
            &mut sim,
            tim,
            &[(television, watch, tuning.habituation_max)],
        );
        assert_eq!(
            repetition_moodlets(&mood(&sim, tim)),
            vec![Moodlet {
                label: "Overdoing Watch TV".to_string(),
                score: -tuning.overdoing_penalty,
            }],
            "an activity that does not feed never makes anyone sick"
        );

        // Per person: Bill's food rows make Bill sick and leave Tim alone.
        let bill = person_named(&mut sim, "Bill");
        set_habituation(&mut sim, bill, &[(fridge, snack, tuning.habituation_max)]);
        assert!(!mood(&sim, tim)
            .moodlets
            .iter()
            .any(|moodlet| moodlet.label == FEELING_SICK));
        assert_eq!(
            mood(&sim, bill)
                .moodlets
                .iter()
                .filter(|moodlet| moodlet.label == FEELING_SICK)
                .count(),
            1
        );
    }

    /// [OD-moodlets]: the new moodlets come after every existing one, the
    /// overdoing rows in habituation order (object, then row) and then
    /// `Feeling sick`, so the existing exact-list tests keep their order.
    #[test]
    fn new_moodlets_come_after_every_existing_one_in_habituation_order() {
        let (mut sim, tim) = shipped_tim();
        let pack = terri_data::pack();
        let tuning = pack.tuning;
        let (fridge, snack) = shipped_row("fridge", "grab_snack");
        let (television, watch) = shipped_row("television", "watch_tv");
        assert!(
            fridge.0 < television.0,
            "the sick food row sorts first, so Feeling sick must wait for the TV row"
        );

        // A condition above the cutoff.
        let condition = pack
            .traits
            .iter()
            .position(|definition| matches!(definition.kind, CompiledTraitKind::Condition { .. }))
            .expect("the shipped pack has a condition");
        sim.world_mut()
            .entity_mut(tim)
            .insert(Traits::from_entries(vec![(condition as u32, 0.5)]));

        // Bill beside Tim, both at the fridge, with a pile of Bill's dishes
        // on the fridge.
        let bill = person_named(&mut sim, "Bill");
        let bill_id = *sim.world().get::<SimId>(bill).unwrap();
        let fridge_entity = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| object.0 == fridge)
            .expect("the shipped lot has a fridge")
            .0;
        let at_fridge = *sim.world().get::<Position>(fridge_entity).unwrap();
        for person in [tim, bill] {
            *sim.world_mut().get_mut::<Position>(person).unwrap() = at_fridge;
        }
        let mut feelings = Relationships::default();
        feelings.bump(bill_id, 1.0);
        sim.world_mut().entity_mut(tim).insert(feelings);
        {
            sim.world_mut()
                .init_resource::<terri_core::save::SavedDomestic>();
            let mut domestic = sim
                .world_mut()
                .resource_mut::<terri_core::save::SavedDomestic>();
            let id = domestic.next_dish;
            domestic.next_dish += 1;
            domestic.dishes.push(terri_core::save::SavedDishes {
                id,
                surface: fridge_entity.index_u32(),
                owner: bill_id.0,
                units: 3,
            });
        }

        // The ordering fixture needs overdue dishes, not a fresh pile.
        crate::neglect::refresh(sim.world_mut());
        sim.world_mut().resource_mut::<terri_core::SimClock>().tick +=
            crate::neglect::UNFINISHED_WORK_GRACE_TICKS;
        crate::neglect::refresh(sim.world_mut());

        // Set in the reverse of habituation order.
        set_habituation(
            &mut sim,
            tim,
            &[
                (television, watch, 2.0),
                (fridge, snack, tuning.habituation_max),
            ],
        );
        let labels: Vec<String> = mood(&sim, tim)
            .moodlets
            .into_iter()
            .map(|moodlet| moodlet.label)
            .collect();
        let position = |label: &str| {
            labels
                .iter()
                .position(|candidate| candidate == label)
                .unwrap_or_else(|| panic!("no '{label}' in {labels:?}"))
        };
        let condition_at = position(&pack.traits[condition].label);
        let bill_at = position("Comforted by Bill");
        let dishes_at = position("Dirty dishes");
        assert!(
            condition_at < bill_at && bill_at < dishes_at,
            "the existing order is unchanged: {labels:?}"
        );
        assert_eq!(
            labels[dishes_at + 1..],
            [
                "Overdoing Grab a snack".to_string(),
                "Overdoing Watch TV".to_string(),
                FEELING_SICK.to_string(),
            ],
            "the new moodlets come last, in habituation order, then Feeling sick"
        );
    }

    /// [OD-evidence] item 3, played on the shipped lot: Tim is ordered to
    /// grab a snack again and again. After every completion his mood shows
    /// `Overdoing Grab a snack` exactly when the snack row is above the
    /// threshold, with the score the formula gives and a penalty that grows
    /// with each use, and `Feeling sick` exactly when the row is at or above
    /// the sick threshold. While both stand his satisfaction falls; with no
    /// further snack use, decay removes both within the tick count the tuning
    /// implies. Every snack fills hunger by the same amount, because need
    /// delivery never reads repetition.
    #[test]
    fn repeated_snacks_make_a_person_sick_and_decay_heals_them() {
        use terri_core::{Career, ChainState, CommandQueue, Satisfaction, SimClock, SimCommand};

        let (mut sim, tim) = shipped_tim();
        sim = crate::test_content::without_owned_books(sim);
        let pack = sim.world().resource::<Content>().0;
        let tuning = pack.tuning;
        let decay = tuning.habituation_decay_per_tick;
        // No shift to leave for, and no drain, so hunger moves only when a
        // snack delivers. Tim can cook, so no snack is fumbled.
        sim.world_mut().entity_mut(tim).remove::<Career>();
        sim.world_mut()
            .get_mut::<terri_core::Personality>(tim)
            .expect("Tim has a personality")
            .drain = [0.0; terri_core::NEED_COUNT];
        let fridge = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| pack.object(object.0).id == "fridge")
            .expect("the shipped lot has a fridge")
            .0;
        let (fridge_def, row) = shipped_row("fridge", "grab_snack");
        let snack_chain = pack
            .chains
            .iter()
            .position(|chain| chain.id == crate::domestic::SNACK)
            .expect("the snack chain") as u32;
        let value = |sim: &Sim| {
            sim.world()
                .get::<Habituation>(tim)
                .map_or(0.0, |h| h.get(fridge_def, row))
        };
        let clock = |sim: &Sim| sim.world().resource::<SimClock>().tick;
        let overdoing = |snapshot: &MoodSnapshot| {
            snapshot
                .moodlets
                .iter()
                .find(|moodlet| moodlet.label == "Overdoing Grab a snack")
                .map(|moodlet| moodlet.score)
        };
        let sick = |snapshot: &MoodSnapshot| {
            snapshot
                .moodlets
                .iter()
                .filter(|moodlet| moodlet.label == FEELING_SICK)
                .count()
        };

        const HUNGER: f32 = 30.0;
        let mut refills = Vec::new();
        let mut first_overdoing = None;
        let mut first_sick = None;
        let mut expected_first_sick = None;
        let mut previous_score = 0.0_f32;
        let mut capped = false;
        for snack in 1..=16_u32 {
            sim.world_mut()
                .get_mut::<Needs>(tim)
                .unwrap()
                .set(NeedId::Hunger, HUNGER);
            let before = value(&sim);
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::UseObjectFirst {
                    agent: tim.index_u32(),
                    object: fridge.index_u32(),
                    interaction: row,
                });
            let start = clock(&sim);
            let mut ticks = 0_u64;
            let mut began = false;
            let mut finished = false;
            for _ in 0..2000 {
                sim.tick();
                ticks += 1;
                let running = sim
                    .world()
                    .get::<ChainState>(tim)
                    .is_some_and(|state| state.chain == snack_chain);
                began |= running;
                if began && !running {
                    finished = true;
                    break;
                }
            }
            assert!(finished, "snack {snack} must finish within the bound");
            assert_eq!(
                clock(&sim),
                start + ticks,
                "snack {snack}: one clock tick per loop tick"
            );
            let now = value(&sim);
            let expected = ((before - decay * (ticks - 1) as f32).max(0.)
                + tuning.habituation_per_use)
                .min(tuning.habituation_max)
                - decay;
            assert!(
                (now - expected).abs() < 0.0001,
                "snack {snack}: measured duration must explain habituation {now} versus {expected}"
            );
            if expected >= tuning.sick_threshold {
                expected_first_sick.get_or_insert(snack);
            }
            assert!(
                now > before - decay * ticks as f32,
                "snack {snack} completed"
            );
            refills.push(sim.world().get::<Needs>(tim).unwrap().get(NeedId::Hunger) - HUNGER);

            let snapshot = mood(&sim, tim);
            match overdoing(&snapshot) {
                Some(score) => {
                    assert!(now > tuning.overdoing_threshold, "snack {snack}: {now}");
                    assert!((score - overdoing_score(now, &tuning)).abs() < 1e-6);
                    assert!(
                        score < previous_score,
                        "snack {snack}: the penalty grows with each use, {score} after \
                         {previous_score}"
                    );
                    previous_score = score;
                    first_overdoing.get_or_insert(snack);
                }
                None => assert!(now <= tuning.overdoing_threshold, "snack {snack}: {now}"),
            }
            assert_eq!(
                sick(&snapshot),
                usize::from(now >= tuning.sick_threshold),
                "snack {snack}: {now}"
            );
            if sick(&snapshot) > 0 {
                first_sick.get_or_insert(snack);
            }
            if now >= tuning.habituation_max - decay * 2.0 {
                capped = true;
                break;
            }
        }
        let first_overdoing = first_overdoing.expect("snacking reaches overdoing");
        let first_sick = first_sick.expect("snacking makes Tim sick");
        assert!(capped, "snacking reaches the cap within the bound");
        // Shared-world draws change chain durations and the decay between snacks.
        // Predict the first illness from measured duration, rather than a fixed snack index.
        assert_eq!(
            first_overdoing, 4,
            "three snacks in a row are not overdoing; the fourth is"
        );
        assert_eq!(
            Some(first_sick),
            expected_first_sick,
            "illness begins when accumulated repetition crosses its threshold"
        );
        assert!(refills[0] > 0.0, "a snack must fill hunger: {refills:?}");
        assert!(
            refills.iter().all(|refill| *refill == refills[0]),
            "every snack fills hunger the same: {refills:?}"
        );

        // While both stand, compare the satisfaction loss with the
        // same minute after removing only those two penalties.
        const STRETCH: u64 = 200;
        let satisfaction = |sim: &Sim| sim.world().get::<Satisfaction>(tim).unwrap().value();
        let start = clock(&sim);
        let satisfied_before = satisfaction(&sim);
        for _ in 0..STRETCH {
            sim.tick();
            let snapshot = mood(&sim, tim);
            let overdone = overdoing(&snapshot).expect("Overdoing stands");
            assert_eq!(sick(&snapshot), 1, "Feeling sick stands");
            let without = snapshot.overall_score - overdone + tuning.sick_penalty;
            assert!(
                super::satisfaction_change(snapshot.overall_score, &tuning)
                    < super::satisfaction_change(without, &tuning),
                "{} with the two moodlets, {without} without",
                snapshot.overall_score
            );
        }
        assert_eq!(clock(&sim), start + STRETCH);
        assert!(
            satisfaction(&sim) < satisfied_before,
            "{} after {satisfied_before}",
            satisfaction(&sim)
        );

        // Recovery measures decay with no further snack use. An empty order
        // queue still permits exploratory snacks, even at full hunger. Rest
        // through normal bed orders and cancel any snack already under way.
        let bed = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| pack.object(object.0).id == "bed")
            .expect("the shipped lot has a bed")
            .0;
        let (_, sleep) = shipped_row("bed", "sleep");
        if sim
            .world()
            .get::<ChainState>(tim)
            .is_some_and(|state| state.chain == snack_chain)
        {
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::CancelIntents {
                    agent: tim.index_u32(),
                });
            sim.flush_commands();
        }
        assert!(sim
            .world()
            .get::<ChainState>(tim)
            .is_none_or(|state| state.chain != snack_chain));
        // From at most the cap, no further use reaches the threshold within
        // this many ticks. Check every tick for a renewed use as well.
        let heal =
            ((tuning.habituation_max - tuning.overdoing_threshold) / decay).ceil() as u64 + 1;
        let start = clock(&sim);
        for _ in 0..heal {
            if sim
                .world()
                .get::<terri_core::IntentQueue>(tim)
                .is_none_or(|queue| queue.is_empty())
            {
                sim.world_mut()
                    .resource_mut::<CommandQueue>()
                    .push(SimCommand::UseObjectFirst {
                        agent: tim.index_u32(),
                        object: bed.index_u32(),
                        interaction: sleep,
                    });
            }
            let before = value(&sim);
            sim.tick();
            let after = value(&sim);
            assert!(
                after <= before,
                "healing restarted snack use at tick {}: {before} to {after}; chain {:?}; hunger {}",
                clock(&sim),
                sim.world().get::<ChainState>(tim),
                sim.world().get::<Needs>(tim).unwrap().get(NeedId::Hunger)
            );
        }
        assert_eq!(clock(&sim), start + heal);
        let snapshot = mood(&sim, tim);
        assert!(value(&sim) <= tuning.overdoing_threshold, "{}", value(&sim));
        assert_eq!(overdoing(&snapshot), None, "{:?}", snapshot.moodlets);
        assert_eq!(sick(&snapshot), 0, "{:?}", snapshot.moodlets);
    }
}

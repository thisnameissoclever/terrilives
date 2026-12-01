//! Behaviour trace over the shipped lot, for balance passes.
//!
//! **This exists because it kept being thrown away.** Every feel pass so far
//! has rebuilt a throwaway harness, measured against it, quoted the numbers
//! into `content/tuning.toml` and `docs/alpha-feel-notes.md`, and deleted the
//! code - which [L40] complains about directly, because the numbers in those
//! comments are then unreproducible and the next person tuning a knob is back
//! to guessing. It is an example rather than a test: it asserts nothing, it
//! prints, and nothing in CI depends on it.
//!
//! It runs the **shipped** content, the **shipped** lot and the **shipped
//! household** - Tim, Bill and Casey out of `content/household.toml`, the
//! same spawn the page performs - so what it reports is what a player would
//! get.
//!
//!     cargo run -p terri-sim --example trace -- 12000
//!
//! Issue 296's flags may appear anywhere among the arguments:
//! `--night-worker` puts Casey on the night watch's standard shift,
//! `--careers-seed <n>` reseeds the careers stream, and
//! `--pre-shift-careers` runs the career content and search from before
//! shifts (`examples/trace/shifts.rs`). Set `--lateness-limit <ticks>` to
//! change how long a critical need or a book return can delay a worker.
//! A limit of 0 disables need delays and leaves book returns uncapped.
//! The SHIFTS section reports lateness and Bladder.
//! Each late departure prints a LATE DEPARTURE line.
//! `TRACE_LATE_TICKS=1` lists what the worker did on each late tick, and
//! `TRACE_LATE_START=<tick>` keeps only the shifts starting at that tick.
//! The FLOOR BOOKS line counts books left on the floor and put back.
//!
//! What it prints, and why each column is here rather than being eyeballed
//! from the running game:
//!
//! - **Interactions per object**, with the sampled length of each. This is
//!   what catches a duration whose whole band is clipped by
//!   `min_interaction_ticks`: the min, max and mean collapse onto one number,
//!   and the object silently delivers `floor / duration_ticks` times its
//!   advertised benefit. Three objects were in that state when it was last
//!   measured.
//! - **Who does what**, per sim. Goal item 1's criterion is "visibly
//!   different behaviour traceable to personality data", and this table is
//!   that criterion as numbers: three sims whose top objects agree are three
//!   copies of one person whatever the personality file says.
//! - **The need bands, per sim.** A need pinned at zero is unsatisfiable
//!   ([C2]), and with personalities it can be unsatisfiable for ONE sim -
//!   Casey's social floor is the shipped case to watch, and her archetype's
//!   comment names this table as the place to watch it.
//! - **Objects never used at all**, because an object nobody chooses is
//!   furniture, and no static check can see it ([C6]).
//! - **Wander path lengths**, recorded from each newly observed natural
//!   targetless path. This is the measured contract for local idle wandering:
//!   endpoint distance alone cannot reveal a short-looking destination whose
//!   route takes a sim around a wall and across the house.
//! - **Bathroom uses** (issue 315): how long each toilet, shower and bath use
//!   lasted, where the need started and ended, how many ended full, the net
//!   Energy and Comfort change, and how long each fixture was occupied
//!   (`examples/trace/bathroom.rs`).
//! - **Activity log volume**: records per kind per game day, the largest
//!   tick and five-tick burst, and dropped records, drained once a tick as
//!   the shell drains once a frame. The staging ring's size rests on it.
//!   It also prints the wall time spent inside `Sim::tick`, and
//!   `TRACE_ACTIVITY_LOG=0` turns the log off, so the log's simulation cost
//!   can be compared with a disabled baseline.

use std::collections::BTreeMap;
use terri_core::{
    Eating, Entity, NeedId, Needs, Path, Relationships, Reserved, SimId, SimName, SmartObject,
    Socialising, Wander, NEED_COUNT,
};
use terri_sim::Sim;
#[path = "trace/activity_log.rs"]
mod activity_log;
#[path = "trace/bathroom.rs"]
mod bathroom;
#[path = "trace/bills.rs"]
mod bills;
#[path = "trace/catalogue.rs"]
mod catalogue;
#[path = "trace/catalogue_meals.rs"]
mod catalogue_meals;
#[path = "trace/relationships.rs"]
mod relationships;
#[path = "trace/shifts.rs"]
mod shifts;

/// Read catalogue fields from current capture, without historical room projection.
fn current_catalogue_state(sim: &Sim) -> terri_core::SaveSnapshotV6 {
    let current = sim.save_snapshot_v17();
    current
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
}

struct Interaction {
    /// Index into the `sims` vec, so per-sim and aggregate views come off
    /// one list rather than two that could disagree.
    sim: usize,
    /// Display name only - "fridge", or "chat with Bill". Never parsed
    /// back: the indices below carry the machine-readable identity, so a
    /// social id containing " with " cannot corrupt a lookup.
    object: String,
    ticks: u32,
    /// `Some(index into pack.social)` when this was a conversation - the
    /// discriminant that routes it around the object tables.
    social: Option<u32>,
    /// The partner's index in `sims`, when the partner was still a known
    /// household member at recording time.
    partner: Option<usize>,
}

/// Per-sim motion tallies. Summed for the aggregate view, so the two
/// cannot drift.
#[derive(Default, Clone)]
struct Motion {
    walking: u64,
    /// Ordinary use and owned reading/chore goals, including their held travel.
    interacting: u64,
    /// Off the lot working, or walking to the door to be - [E4]. Its
    /// own bucket because the career's whole antagonist quality is the
    /// TIME it eats, so the share has to be readable off this table.
    at_work: u64,
    /// Mid-chain, any phase - walking between stations, working one,
    /// waiting for one ([K4]). Its own bucket because a chain's cost
    /// IS this time, and the balance question is whether the payoff
    /// justifies the share.
    chaining: u64,
    /// In a conversation, either side: the initiator carrying
    /// `Socialising` or the partner it points at.
    talking: u64,
    /// Reserved by an initiator who is still walking over. Standing
    /// still on purpose - without this state every conversation's lead-up
    /// would land in `frozen` and read as a dead band.
    waiting: u64,
    blocked: u64,
    paused: u64,
    frozen: u64,
}

fn main() {
    // `--night-worker`, `--careers-seed <n>` and `--pre-shift-careers`
    // (issue 296) may appear anywhere; the positional arguments keep their
    // places without them. `--pre-shift-careers` runs the career content and
    // search from before shifts, for comparing a run with main's behavior.
    let (flags, args) = shifts::split_args(std::env::args());
    if args.get(1).map(String::as_str) == Some("meals") {
        catalogue_meals::run(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1));
        return;
    }
    let ticks: u64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(12_000);
    if ticks == 0 {
        // Zero ticks traces nothing, and the per-sim percentage lines
        // would divide by it and print NaN, which reads as a broken
        // harness rather than as an empty ask.
        eprintln!("zero ticks traces nothing; pass a positive count");
        return;
    }

    let pack = terri_data::pack();
    let seed: u64 = args
        .get(2)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(pack.tuning.rng_seed);
    let override_instinct: Option<u8> = args.get(3).and_then(|arg| arg.parse().ok());
    let mut sim = Sim::new_from_shipped_lot_with_seed(seed);
    shifts::prepare(&mut sim, &flags);
    // `TRACE_ACTIVITY_LOG=0` turns the activity log off, the disabled
    // baseline of the simulation cost comparison in [AL-perf].
    sim.set_activity_log_enabled(activity_log::enabled_from_env());
    if std::env::var_os("TRACE_CATALOGUE").is_some() {
        catalogue::print_catalogue(&sim);
    }
    let scenario = args.get(4).cloned().unwrap_or_else(|| "new".into());
    catalogue::prepare(&mut sim, seed, &scenario);
    let mut catalogue_summary = catalogue::Summary::new(&sim);
    if let Some(instinct) = override_instinct {
        assert!(instinct <= 100, "instinct must be in 0..=100");
        let entities: Vec<_> = sim
            .world_mut()
            .query_filtered::<Entity, bevy_ecs::prelude::With<terri_core::Agent>>()
            .iter(sim.world())
            .collect();
        for entity in entities {
            sim.world_mut()
                .entity_mut(entity)
                .insert(terri_core::SelfPreservation(instinct));
        }
    }
    println!("seed {seed}, instinct override {override_instinct:?}");
    let mut relationship_summary = relationships::Summary::default();
    let mut log_volume = activity_log::Volume::new(&sim);

    // The household, in SimId order - which is declaration order in
    // content/household.toml, so this trace's "sim 0" is the page's Tim.
    let sims: Vec<(Entity, String)> = {
        let world = sim.world_mut();
        let mut state = world
            .query::<(Entity, &SimId, &SimName)>()
            .iter(world)
            .map(|(entity, id, name)| (id.0, entity, name.0.clone()))
            .collect::<Vec<_>>();
        state.sort_by_key(|(id, ..)| *id);
        state
            .into_iter()
            .map(|(_, entity, name)| (entity, name))
            .collect()
    };
    if sims.is_empty() {
        // A trace of nobody would print all-zero tables that look like a
        // catastrophically broken game rather than an empty household.
        eprintln!("the shipped household is empty; nothing to trace");
        return;
    }
    // The interaction in progress per sim, as (object name, sampled length).
    //
    // **The length is read once, on first sighting, and it is
    // `remaining_ticks + 1`.** Counting ticks by observation instead gives
    // `sampled - 1` every time, because `follow_path` inserts `Eating` with
    // the full sampled length and `tick_interactions` - last in the chain -
    // decrements it within that same tick, so the first value an outside
    // observer can ever see is already one lower. The first version of this
    // harness counted by observation and reported a minimum of 11 ticks
    // against a floor of 12, which reads as the floor being violated rather
    // than as the observer being off by one.
    // (display name, sampled length, social interaction index if a
    // conversation, partner index if known) - the same fields
    // `Interaction` records, before the record is closed.
    type Open = (String, u32, Option<u32>, Option<usize>);
    let mut running: Vec<Option<Open>> = vec![None; sims.len()];
    let mut interactions: Vec<Interaction> = Vec::new();

    // Chain lifecycle counters, watched by transition: a counter
    // appearing is a start; one disappearing while its last observed
    // step was the final one is a completion, anything else an
    // abandonment (cancel or replacement).
    let mut chain_prev: Vec<Option<(u32, u32)>> = vec![None; sims.len()];
    let mut chains_started = vec![0u64; sims.len()];
    let mut chains_completed = vec![0u64; sims.len()];
    let mut chains_abandoned = vec![0u64; sims.len()];

    let mut low = vec![[f32::INFINITY; NEED_COUNT]; sims.len()];
    let mut high = vec![[f32::NEG_INFINITY; NEED_COUNT]; sims.len()];
    let mut motion = vec![Motion::default(); sims.len()];
    let mut quiet_ticks = vec![0u32; sims.len()];
    let mut longest_quiet = vec![0u32; sims.len()];
    let mut targetless_path_prev = vec![false; sims.len()];
    let mut wander_lengths: Vec<usize> = Vec::new();
    let mut wander_pauses = Vec::new();
    let mut decision_count = 0usize;
    let mut risky_choices = 0usize;
    let mut decision_bands = [0u64; 4];
    let mut probability_sums: BTreeMap<(u32, u32, u32), (f64, usize)> = BTreeMap::new();
    let mut crisis_with_relief = 0usize;
    let mut crisis_unrelated_chosen = 0usize;
    let mut crisis_unrelated_mass_max = 0.0f64;
    let mut crisis_mass_by_tier = [0.0f64; 2];
    let mut crisis_policy_violations = 0u64;
    let mut handwash_run = vec![0u32; sims.len()];
    let mut maximum_handwash_run = 0u32;
    let mut previous_positions: Vec<_> = sims
        .iter()
        .map(|(e, _)| sim.world().get::<terri_core::Position>(*e).copied())
        .collect();
    let mut previous_delta = vec![(0.0f32, 0.0f32); sims.len()];
    let mut previously_idle = vec![false; sims.len()];
    let mut idle_reversals = vec![0u64; sims.len()];
    let mut activity_context_ticks = [0u64; 9];
    let mut critical_idle_run = vec![0u32; sims.len()];
    let mut critical_idle_max = vec![0u32; sims.len()];
    let mut critical_need_ticks = [0u64; NEED_COUNT];
    let mut critical_idle_samples = 0u32;
    let mut critical_meter_rises = [0u64; NEED_COUNT];
    let mut previous_levels: Vec<[f32; NEED_COUNT]> = sims
        .iter()
        .map(|(e, _)| {
            let needs = sim.world().get::<Needs>(*e).unwrap();
            std::array::from_fn(|i| needs.get(NeedId::ALL[i]))
        })
        .collect();
    let mut previous_requests =
        BTreeMap::<u64, (terri_core::save_v15::SavedConversationRequest, u32)>::new();
    let mut request_starts = 0u64;
    let mut request_completions = 0u64;
    let mut request_disappearances = 0u64;
    let mut requests_ended_by_death = 0u64;
    let mut pending_context_ticks = BTreeMap::<&'static str, u64>::new();
    let mut pending_context_age = BTreeMap::<&'static str, u64>::new();
    let mut maximum_pending_age = 0u64;
    let mut capped_handwash_choices = 0u64;

    let mut shift_summary = shifts::Summary::new(sims.len());
    let mut bathroom_summary = bathroom::Summary::new(sims.len());
    let mut bills_summary = bills::Summary::new(&sim);
    let index_of = |entity: Entity, sims: &[(Entity, String)]| -> Option<usize> {
        sims.iter().position(|(e, _)| *e == entity)
    };

    for _ in 0..ticks {
        let tick_started = std::time::Instant::now();
        sim.tick();
        log_volume.add_tick_time(tick_started.elapsed());
        log_volume.observe(&mut sim);
        let readers = catalogue_summary.observe(&mut sim);
        relationship_summary.observe(&sim);
        bills_summary.observe(&sim);

        let current = sim.save_snapshot_v17();
        let saved_requests = current.legacy.legacy.conversation_requests;
        let now = sim.world().resource::<terri_core::SimClock>().tick;
        let mut current_requests = BTreeMap::new();
        for request in saved_requests.requests {
            let talking = request.phase == terri_core::save_v15::SavedConversationPhase::Talking;
            if talking
                && previous_requests
                    .get(&request.id)
                    .is_none_or(|(r, _)| r.phase != request.phase)
            {
                request_starts += 1;
            }
            if !talking {
                let age = now.saturating_sub(request.created);
                maximum_pending_age = maximum_pending_age.max(age);
                let person = sim
                    .world()
                    .try_query::<(Entity, &terri_core::SimId)>()
                    .unwrap()
                    .iter(sim.world())
                    .find(|(_, id)| id.0 == request.initiator)
                    .map(|(e, _)| e);
                let context = person.map_or("missing_participant", |person| {
                    if request.phase == terri_core::save_v15::SavedConversationPhase::Suspended {
                        if sim.world().get::<terri_core::AtWork>(person).is_some()
                            || sim.world().get::<terri_core::Commuting>(person).is_some()
                        {
                            "initiator_work"
                        } else {
                            "another_committed_activity"
                        }
                    } else if request.phase
                        == terri_core::save_v15::SavedConversationPhase::Approaching
                    {
                        "approaching"
                    } else {
                        match sim.activity_status_of(person.index_u32()).map(|s| s.code) {
                            Some(1) => "approaching_wait_tile",
                            Some(2) => "busy_or_queue",
                            Some(3) => "recipient_work",
                            Some(4) => "privacy",
                            Some(5) => "no_route",
                            _ => "other_activity",
                        }
                    }
                });
                *pending_context_ticks.entry(context).or_default() += 1;
                let maximum = pending_context_age.entry(context).or_default();
                *maximum = (*maximum).max(age);
            }
            let remaining = sim
                .world()
                .try_query::<(&terri_core::SimId, &Socialising)>()
                .unwrap()
                .iter(sim.world())
                .find(|(id, _)| id.0 == request.initiator)
                .map_or(0, |(_, s)| s.remaining_ticks);
            current_requests.insert(request.id, (request, remaining));
        }
        for (id, (request, remaining)) in &previous_requests {
            if !current_requests.contains_key(id) {
                if request.phase == terri_core::save_v15::SavedConversationPhase::Talking
                    && *remaining == 1
                {
                    request_completions += 1;
                } else if sim.death_records().iter().any(|death| {
                    death.sim_id == request.initiator || death.sim_id == request.recipient
                }) {
                    requests_ended_by_death += 1;
                } else {
                    request_disappearances += 1;
                }
            }
        }
        previous_requests = current_requests;
        bathroom_summary.observe(&sim, &sims);
        shift_summary.observe(
            &sim,
            &sims,
            previous_requests.values().map(|(request, _)| request),
        );

        let world = sim.world();
        if let Some(telemetry) =
            world.get_resource::<terri_sim::systems::autonomy::DecisionTelemetry>()
        {
            for decision in &telemetry.0 {
                decision_count += 1;
                let band = if decision.lowest_need <= pack.tuning.mood_critical_need_level {
                    0
                } else if decision.lowest_need <= pack.tuning.mood_low_need_level {
                    1
                } else if decision.lowest_need < pack.tuning.mood_needs_met_level {
                    2
                } else {
                    3
                };
                decision_bands[band] += 1;
                risky_choices += usize::from(decision.choices[decision.chosen].3 > 0.0);
                if band == 0 && decision.relief_masks.iter().any(|mask| *mask != 0) {
                    crisis_with_relief += 1;
                    crisis_unrelated_chosen +=
                        usize::from(decision.relief_masks[decision.chosen] == 0);
                    let unrelated = decision
                        .choices
                        .iter()
                        .zip(&decision.relief_masks)
                        .filter(|(_, mask)| **mask == 0)
                        .map(|(choice, _)| choice.4)
                        .sum::<f64>();
                    crisis_unrelated_mass_max = crisis_unrelated_mass_max.max(unrelated);
                    let tier = usize::from(decision.critical_need_count > 1);
                    crisis_mass_by_tier[tier] = crisis_mass_by_tier[tier].max(unrelated);
                    if let Some(policy) = pack.tuning.autonomy {
                        let limit = if tier == 0 {
                            policy.unrelated_single
                        } else {
                            policy.unrelated_multiple
                        };
                        crisis_policy_violations += u64::from(unrelated > f64::from(limit) + 1e-12);
                    }
                }
                let mut unrelated_handwash = false;
                if band == 0 && decision.relief_masks[decision.chosen] == 0 {
                    let choice = decision.choices[decision.chosen];
                    let is_handwash = world
                        .try_query::<(Entity, &SmartObject)>()
                        .unwrap()
                        .iter(world)
                        .find(|(e, _)| e.index_u32() == choice.0)
                        .and_then(|(_, o)| pack.object(o.0).interactions.get(choice.1 as usize))
                        .is_some_and(|a| a.id == "wash_hands");
                    capped_handwash_choices += u64::from(is_handwash);
                    unrelated_handwash = is_handwash;
                }
                if let Some(index) = sims
                    .iter()
                    .position(|(e, _)| e.index_u32() == decision.agent)
                {
                    handwash_run[index] = if unrelated_handwash {
                        handwash_run[index] + 1
                    } else {
                        0
                    };
                    maximum_handwash_run = maximum_handwash_run.max(handwash_run[index]);
                }
                let mut per_decision = BTreeMap::<(u32, u32), f64>::new();
                for (target, row, _, _, probability) in &decision.choices {
                    *per_decision.entry((*target, *row)).or_default() += probability;
                }
                for ((target, row), probability) in per_decision {
                    let total = probability_sums
                        .entry((decision.agent, target, row))
                        .or_default();
                    total.0 += probability;
                    total.1 += 1;
                }
            }
        }
        for (index, (agent, _)) in sims.iter().enumerate() {
            let agent = *agent;
            let Some(needs) = world.get::<Needs>(agent) else {
                continue;
            };
            let living = world.get::<terri_core::Agent>(agent).is_some();
            let mut idle_now = false;
            if let Some(status) = sim.activity_status_of(agent.index_u32()) {
                activity_context_ticks[status.code as usize] += 1;
                idle_now = status.code == 8;
                let critical = NeedId::ALL
                    .iter()
                    .any(|id| needs.get(*id) <= pack.tuning.mood_critical_need_level);
                critical_idle_run[index] = if status.code == 8 && critical {
                    critical_idle_run[index] + 1
                } else {
                    0
                };
                critical_idle_max[index] = critical_idle_max[index].max(critical_idle_run[index]);
                if critical_idle_run[index] == 6 && critical_idle_samples < 12 {
                    critical_idle_samples += 1;
                    let chore = world
                        .get_resource::<terri_core::chores::SavedChores>()
                        .and_then(|state| {
                            state
                                .tasks
                                .iter()
                                .find(|task| task.person == agent.index_u32())
                        })
                        .map(|task| (task.key.kind, task.remaining, task.suspended));
                    println!("CRITICAL_IDLE_SAMPLE tick {} Sim {index}: chore {chore:?}, chore marker {}, target {:?}, path {}, chain status {:?}",
                        world.resource::<terri_core::SimClock>().tick,
                        world.get::<terri_core::chores::ChoreWork>(agent).is_some(),
                        world.get::<terri_core::Target>(agent), world.get::<Path>(agent).is_some(),
                        sim.chain_status_of(agent.index_u32()));
                    let orders: Vec<_> = world
                        .get::<terri_core::IntentQueue>(agent)
                        .into_iter()
                        .flat_map(|queue| queue.entries())
                        .map(|entry| {
                            (
                                entry.id,
                                entry.intent.object.index_u32(),
                                entry.intent.interaction,
                                entry.title_id.as_deref(),
                            )
                        })
                        .collect();
                    let decision = world
                        .get_resource::<terri_sim::systems::autonomy::DecisionTelemetry>()
                        .and_then(|telemetry| {
                            telemetry
                                .0
                                .iter()
                                .find(|row| row.agent == agent.index_u32())
                        })
                        .map(|row| {
                            (
                                row.choices.get(row.chosen),
                                row.relief_masks.get(row.chosen),
                            )
                        });
                    let current = sim.save_snapshot_v17();
                    let saved = &current.legacy.legacy;
                    let shifts = &saved
                        .legacy
                        .legacy
                        .legacy
                        .legacy
                        .legacy
                        .legacy
                        .pending_shifts;
                    println!("CRITICAL_IDLE_OWNERS decision {decision:?}; orders {orders:?}; pending shifts {shifts:?}; requests {:?}; wander {:?}",
                        saved.conversation_requests.requests, world.get::<Wander>(agent));
                }
            }
            if let Some(position) = world.get::<terri_core::Position>(agent).copied() {
                if let Some(previous) = previous_positions[index] {
                    let delta = (position.x - previous.x, position.y - previous.y);
                    if living
                        && idle_now
                        && previously_idle[index]
                        && delta.0 * previous_delta[index].0 + delta.1 * previous_delta[index].1
                            < -1e-6
                    {
                        idle_reversals[index] += 1;
                    }
                    previous_delta[index] = delta;
                }
                previous_positions[index] = Some(position);
            }
            previously_idle[index] = living && idle_now;
            for (need, id) in NeedId::ALL.iter().enumerate() {
                let level = needs.get(*id);
                if living && level <= pack.tuning.mood_critical_need_level {
                    critical_need_ticks[need] += 1;
                }
                if living
                    && previous_levels[index][need] <= pack.tuning.mood_critical_need_level
                    && level > previous_levels[index][need]
                {
                    critical_meter_rises[need] += 1;
                }
                previous_levels[index][need] = level;
                low[index][need] = low[index][need].min(level);
                high[index][need] = high[index][need].max(level);
            }

            // A natural wander is the targetless path carrying the `Wander`
            // marker and not owned by a commute or multi-step chain. Those
            // systems also reuse `Path`, deliberately, and can inherit a
            // stale pause marker after interrupting a stroll. Requiring both
            // positive ownership and the exclusions keeps a future targetless
            // path type from silently contaminating this metric.
            //
            // Record only the absent-to-present transition. The path stays
            // visible for several ticks while it is followed; counting every
            // sighting would weight longer paths more heavily and make the
            // mean a disguised duration metric. `steps.len()` is the full
            // authored route even though `cursor` has already advanced by
            // the time the tick-end observer first sees it.
            let targetless_path = world.get::<Path>(agent).filter(|_| {
                world.get::<Wander>(agent).is_some()
                    && world.get::<terri_core::Target>(agent).is_none()
                    && world.get::<terri_core::Commuting>(agent).is_none()
                    && world.get::<terri_core::ChainState>(agent).is_none()
            });
            let has_targetless_path = targetless_path.is_some();
            if has_targetless_path && !targetless_path_prev[index] {
                if let Some(wander) = world.get::<Wander>(agent) {
                    wander_pauses.push(wander.pause_ticks);
                }
                wander_lengths.push(
                    targetless_path
                        .expect("the branch just established this path exists")
                        .steps
                        .len(),
                );
            }
            targetless_path_prev[index] = has_targetless_path;

            // Whether somebody's conversation currently points AT this sim,
            // which is the partner's only observable difference from a sim
            // merely reserved-and-waited-for: the partner carries nothing
            // but `Reserved`, by design.
            let is_partner = sims.iter().any(|(other, _)| {
                world
                    .get::<Socialising>(*other)
                    .is_some_and(|s| s.partner == agent)
            });

            // Motion, and **`Eating` is tested first on purpose**. A `Wander`
            // marker is not cleared while an interaction runs, so testing it
            // before `Eating` counts every tick of every meal as a wander
            // pause: the first version of this harness reported 52.3% of the
            // run paused and 0.2% interacting, for 124 interactions averaging
            // 30 ticks, which cannot both be true. The ordering here is the
            // whole difference between that and a usable figure.
            //
            // `Socialising`/partner before `Reserved`, for the same class of
            // reason: a conversing partner is still Reserved, and testing
            // Reserved first would count every tick of every conversation's
            // receiving end as waiting.
            // AtWork first: a working sim carries nothing else, and a
            // commuter's walk belongs to the job rather than to the
            // errand tally. The chain next, for the same whole-errand
            // reason: its walks and waits belong to the dinner.
            let previous_unclassified = motion[index].frozen;
            if world.get::<terri_core::AtWork>(agent).is_some()
                || world.get::<terri_core::Commuting>(agent).is_some()
            {
                motion[index].at_work += 1;
            } else if world.get::<terri_core::ChainState>(agent).is_some() {
                motion[index].chaining += 1;
            } else if world.get::<Eating>(agent).is_some()
                || world.get::<terri_core::chores::ChoreWork>(agent).is_some()
                || readers.contains(&agent.index_u32())
            {
                motion[index].interacting += 1;
            } else if world.get::<Socialising>(agent).is_some() || is_partner {
                motion[index].talking += 1;
            } else if world.get::<Reserved>(agent).is_some() {
                motion[index].waiting += 1;
            } else if world.get::<Path>(agent).is_some() {
                motion[index].walking += 1;
            } else if world.get::<terri_core::Blocked>(agent).is_some() {
                motion[index].blocked += 1;
            } else if world.get::<Wander>(agent).is_some() {
                motion[index].paused += 1;
            } else {
                motion[index].frozen += 1;
                quiet_ticks[index] += 1;
                longest_quiet[index] = longest_quiet[index].max(quiet_ticks[index]);
            }
            if motion[index].frozen == previous_unclassified {
                quiet_ticks[index] = 0;
            }

            // The chain lifecycle, by transition against last tick.
            let chain_now = world
                .get::<terri_core::ChainState>(agent)
                .map(|c| (c.chain, c.step));
            match (chain_prev[index], chain_now) {
                (None, Some(_)) => chains_started[index] += 1,
                (Some((chain, step)), None) => {
                    let terminal = step as usize + 1 == pack.chains[chain as usize].steps.len();
                    if terminal {
                        chains_completed[index] += 1;
                    } else {
                        chains_abandoned[index] += 1;
                    }
                }
                (Some(_), Some(_)) | (None, None) => {}
            }
            chain_prev[index] = chain_now;

            // One record per meal OR conversation, the same off-by-one
            // correction for both: the ticking system runs after the
            // inserting one inside a single tick, so the first observable
            // value is already one lower than the sample.
            let open_now: Option<(String, u32, Option<u32>, Option<usize>)> =
                if let Some(eating) = world.get::<Eating>(agent) {
                    Some((
                        pack.object(eating.object).id.clone(),
                        eating.remaining_ticks + 1,
                        None,
                        None,
                    ))
                } else {
                    world.get::<Socialising>(agent).map(|s| {
                        let partner = index_of(s.partner, &sims);
                        let with = partner
                            .map(|p| sims[p].1.as_str())
                            .unwrap_or("someone gone");
                        (
                            format!("{} with {}", pack.social[s.interaction as usize].id, with),
                            s.remaining_ticks + 1,
                            Some(s.interaction),
                            partner,
                        )
                    })
                };

            match (open_now, running[index].take()) {
                // Already counted; carry it forward untouched.
                (Some(_), Some(open)) => running[index] = Some(open),
                (Some(fresh), None) => running[index] = Some(fresh),
                (None, Some((object, sampled, social, partner))) => {
                    interactions.push(Interaction {
                        sim: index,
                        object,
                        ticks: sampled,
                        social,
                        partner,
                    })
                }
                (None, None) => {}
            }
        }
    }
    for (index, open) in running.iter().enumerate() {
        if let Some((object, elapsed, _, _)) = open {
            // Counted, and flagged, because an interaction still running at
            // the end is truncated and its length is a floor, not a sample.
            println!(
                "({}'s {object} interaction was still running at tick {ticks}: \
                 {elapsed} ticks so far, not counted)",
                sims[index].1
            );
        }
    }

    // Conversations are routed to their own table: the object table below
    // iterates `pack.objects`, and a chat has no object behind it.
    let mut per_object: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for entry in interactions.iter().filter(|i| i.social.is_none()) {
        per_object
            .entry(entry.object.as_str())
            .or_default()
            .push(entry.ticks);
    }

    println!(
        "\n{ticks} ticks ({:.1} min at 1x), household of {}\n",
        ticks as f64 / 600.0,
        sims.len()
    );

    println!("INTERACTIONS  {} total, all sims", interactions.len());
    println!(
        "{:<20} {:>5} {:>6} {:>5} {:>5} {:>6}  {:<12}",
        "object", "count", "share", "min", "max", "mean", "content"
    );
    for object in &pack.objects {
        let lengths = per_object.get(object.id.as_str());
        let declared: Vec<String> = object
            .interactions
            .iter()
            .map(|i| i.duration_ticks.to_string())
            .collect();
        match lengths {
            // **"Never used" and "not usable" are different rows, and telling
            // them apart is worth the branch.** Roughly a third of the house
            // advertises nothing at all - the counter, the coat rack, the box
            // nobody unpacked - and they are meant to. Flagging those as a
            // finding buried the interactive objects that really were at zero
            // under twelve that never could be anything else, which is
            // docs/testing-protocol.md rule 5 from the other end: a signal
            // that fires on everything says nothing.
            None if object.interactions.is_empty() => println!(
                "{:<20} {:>5} {:>6} {:>5} {:>5} {:>6}  {:<12} (scenery)",
                object.id, "-", "-", "-", "-", "-", ""
            ),
            None => println!(
                "{:<20} {:>5} {:>6} {:>5} {:>5} {:>6}  {:<12} <-- NEVER USED",
                object.id,
                0,
                "0.0%",
                "-",
                "-",
                "-",
                declared.join(",")
            ),
            Some(lengths) => {
                let min = *lengths.iter().min().expect("non-empty");
                let max = *lengths.iter().max().expect("non-empty");
                let mean = lengths.iter().sum::<u32>() as f64 / lengths.len() as f64;
                // The tell for a clipped band: no variance at all across
                // repeated interactions means the floor, not the content,
                // is setting the length.
                //
                // **Two samples minimum, or this fires on noise.** A single
                // interaction trivially has min == max, so an object used
                // once was reported as pinned - which is how the sink looked
                // right after its duration was raised, when the real finding
                // was the opposite: it had stopped being chosen. A false
                // "band clipped" pointing at the number that was just fixed
                // is worse than no flag at all.
                let pinned = if min == max && lengths.len() > 1 {
                    "  <-- PINNED, band clipped"
                } else if lengths.len() < 3 {
                    "  <-- too few uses to say anything"
                } else {
                    ""
                };
                println!(
                    "{:<20} {:>5} {:>5.1}% {:>5} {:>5} {:>6.1}  {:<12}{}",
                    object.id,
                    lengths.len(),
                    100.0 * lengths.len() as f64 / interactions.len().max(1) as f64,
                    min,
                    max,
                    mean,
                    declared.join(","),
                    pinned
                );
            }
        }
    }

    // CONVERSATIONS, by ordered pair: who sought whom out, how often, and
    // for how long. Goal item 2's criterion made countable - and ordered
    // on purpose, because "Casey chats Bill up 9 times and Bill never once
    // returns the favour" is exactly the asymmetry [H5] stores.
    {
        let talks: Vec<&Interaction> = interactions.iter().filter(|i| i.social.is_some()).collect();
        println!("\nCONVERSATIONS  {} total", talks.len());
        if !talks.is_empty() {
            let mut per_pair: BTreeMap<(usize, usize), Vec<u32>> = BTreeMap::new();
            for entry in &talks {
                // A talk whose partner left the household is counted in
                // the total above but has no pair row to sit in.
                let Some(partner) = entry.partner else {
                    continue;
                };
                per_pair
                    .entry((entry.sim, partner))
                    .or_default()
                    .push(entry.ticks);
            }
            println!(
                "{:<22} {:>5} {:>5} {:>5} {:>6}",
                "initiator -> partner", "count", "min", "max", "mean"
            );
            for ((initiator, partner), lengths) in &per_pair {
                let min = *lengths.iter().min().expect("non-empty");
                let max = *lengths.iter().max().expect("non-empty");
                let mean = lengths.iter().sum::<u32>() as f64 / lengths.len() as f64;
                println!(
                    "{:<22} {:>5} {:>5} {:>5} {:>6.1}",
                    format!("{} -> {}", sims[*initiator].1, sims[*partner].1),
                    lengths.len(),
                    min,
                    max,
                    mean
                );
            }
        }
    }

    // WHO DOES WHAT. Goal item 1's "visibly different behaviour traceable to
    // personality data", as numbers: each sim's interactions by object, most
    // used first. Three sims with the same top three are three copies of one
    // person, whatever content/personalities.toml says - and per-sim
    // back-to-back repeats sit here too, because [C5] is a fact about one
    // sim's sequence and an aggregate over interleaved sims would understate
    // it in proportion to the household size.
    println!("\nWHO DOES WHAT");
    for (index, (_, name)) in sims.iter().enumerate() {
        let mine: Vec<&Interaction> = interactions.iter().filter(|i| i.sim == index).collect();
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in &mine {
            *counts.entry(entry.object.as_str()).or_default() += 1;
        }
        let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));

        let repeats = mine
            .windows(2)
            .filter(|pair| pair[0].object == pair[1].object)
            .count();
        let listed = ranked
            .iter()
            .map(|(object, count)| format!("{object} {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "{:<8} {:>3} interactions, {} back to back  |  {}",
            name,
            mine.len(),
            repeats,
            listed
        );
    }

    // WHY an object never wins, rather than only that it does not: what
    // selection saw for every object at the end of the run, PER SIM, since
    // personality entered scoring - the same score_advertisement, the same
    // habituation multiplier, the same disposition and satisfaction weights,
    // the same distance. A table that skipped the personality terms would be
    // the trace lying about exactly the thing it exists to explain.
    {
        use terri_core::{Habituation, Personality, Position, SmartObject, TileGrid};
        use terri_sim::systems::advertise::{benefit_scale, scaled_delta, score_advertisement};

        let grid = sim.world().resource::<TileGrid>().clone();
        let mut state = sim.world_mut().query::<(&Position, &SmartObject)>();
        let placed: Vec<(Position, SmartObject)> = {
            let world = sim.world();
            state.iter(world).map(|(p, o)| (*p, *o)).collect()
        };

        for (agent, name) in &sims {
            let agent = *agent;
            let world = sim.world();
            let Some(agent_pos) = world.get::<Position>(agent).copied() else {
                continue;
            };
            let hab = world.get::<Habituation>(agent).cloned().unwrap_or_default();
            let personality = world.get::<Personality>(agent).cloned().unwrap_or_default();
            let worn_traits = world.get::<terri_core::Traits>(agent).cloned();
            let Some(needs) = world.get::<Needs>(agent).copied() else {
                continue;
            };
            let from = (agent_pos.x.round() as i32, agent_pos.y.round() as i32);

            println!("\nRAW ADVERTISEMENT AUDIT (before instinct, risk and leisure) at tick {ticks}: {name} at {from:?}");
            println!(
                "{:<14} {:>5} {:>6} {:>6} {:>6} {:>6} {:>9}  contributions",
                "object", "dist", "hab", "disp", "trait", "scale", "score"
            );
            for (pos, object) in &placed {
                let def = pack.object(object.0);
                let to = (pos.x.round() as i32, pos.y.round() as i32);
                // The object's own rectangle, matching `select_action`.
                // Passing 1x1 here would print a distance the simulation
                // does not use for any object wider than a tile.
                let Some(steps) = grid.find_path_adjacent(from, to, def.footprint) else {
                    if !def.interactions.is_empty() {
                        println!("{:<14} unreachable", def.id);
                    }
                    continue;
                };
                let distance = steps.len() as f32;
                for (index, act) in def.interactions.iter().enumerate() {
                    let h = hab.get(object.0, index as u32);
                    let disposition = personality.disposition(object.0, index as u32);
                    // The worn traits' pull on this activity's tags, the
                    // second disposition source `select_action` composes.
                    // Left out, Bill's television printed 0.83 where the
                    // engine used 0.83 x 1.5, and nine of the fifteen
                    // traits are dispositions.
                    let trait_pull = terri_sim::systems::trait_effects::disposition_multiplier(
                        worn_traits.as_ref(),
                        pack,
                        &act.tags,
                    );
                    let scale =
                        benefit_scale(h, pack.tuning.habituation_floor) * disposition * trait_pull;
                    let mut total = 0.0;
                    let mut parts = String::new();
                    for (need_index, delta) in &act.advertises {
                        let id = NeedId::ALL[*need_index as usize];
                        let satisfaction = personality.satisfaction[*need_index as usize];
                        let d = scaled_delta(*delta, scale * satisfaction);
                        let c = score_advertisement(
                            needs.deficit(id),
                            d,
                            act.duration_ticks,
                            distance,
                            pack.tuning.walk_ticks_per_tile,
                        );
                        total += c;
                        parts.push_str(&format!("{id:?} {c:.4} (lvl {:.0}) ", needs.get(id)));
                    }
                    println!(
                        "{:<14} {:>5.0} {:>6.2} {:>6.2} {:>6.2} {:>6.2} {:>9.4}  {}",
                        def.id, distance, h, disposition, trait_pull, scale, total, parts
                    );
                }
            }
            // The PEOPLE, with the same ARITHMETIC selection uses: no
            // habituation, no archetype disposition, the relationship
            // through `relationship_scale` in their place - [H7]/[H8] -
            // and the worn traits' pull on the talk's tags, which weighs a
            // person exactly as it weighs an object. A table
            // that showed only the furniture would be the trace lying
            // about the newest thing selection weighs. Eligibility is a
            // separate question from arithmetic, and rows the live query
            // would filter out - a sim mid-meal, mid-walk, or already in
            // a conversation - are printed anyway with a (busy) marker,
            // because "what would this be worth if they were free" is
            // exactly what a balance pass wants to know.
            let feelings = world
                .get::<Relationships>(agent)
                .cloned()
                .unwrap_or_default();
            for (other, other_name) in &sims {
                if *other == agent {
                    continue;
                }
                let busy = world.get::<terri_core::Target>(*other).is_some()
                    || world.get::<Eating>(*other).is_some()
                    || world.get::<Socialising>(*other).is_some()
                    || world.get::<Path>(*other).is_some()
                    || world.get::<Reserved>(*other).is_some();
                let (Some(other_pos), Some(other_id)) =
                    (world.get::<Position>(*other), world.get::<SimId>(*other))
                else {
                    continue;
                };
                let to = (other_pos.x.round() as i32, other_pos.y.round() as i32);
                let Some(steps) = grid.find_path_adjacent_to_tile(from, to) else {
                    println!("{:<14} unreachable (person)", other_name);
                    continue;
                };
                let distance = steps.len() as f32;
                let feeling = feelings.feeling(*other_id);
                let relationship = terri_sim::systems::advertise::relationship_scale(
                    feeling,
                    pack.tuning.relationship_delta_scale,
                );
                for act in &pack.social {
                    let trait_pull = terri_sim::systems::trait_effects::disposition_multiplier(
                        worn_traits.as_ref(),
                        pack,
                        &act.tags,
                    );
                    let scale = relationship * trait_pull;
                    let mut total = 0.0;
                    let mut parts = String::new();
                    for (need_index, delta) in &act.advertises {
                        let id = NeedId::ALL[*need_index as usize];
                        let satisfaction = personality.satisfaction[*need_index as usize];
                        let d = scaled_delta(*delta, scale * satisfaction);
                        let c = score_advertisement(
                            needs.deficit(id),
                            d,
                            act.duration_ticks,
                            distance,
                            pack.tuning.walk_ticks_per_tile,
                        );
                        total += c;
                        parts.push_str(&format!("{id:?} {c:.4} (lvl {:.0}) ", needs.get(id)));
                    }
                    println!(
                        "{:<14} {:>5.0} {:>6.2} {:>6.2} {:>6.2} {:>6.2} {:>9.4}  {} ({}){}",
                        other_name,
                        distance,
                        feeling,
                        relationship,
                        trait_pull,
                        scale,
                        total,
                        parts,
                        act.id,
                        if busy { " (busy)" } else { "" }
                    );
                }
            }
        }
        println!(
            "(action_threshold {:.3}, idle_threshold {:.3}, temperature {:.3}; \
             person rows: `hab` is the feeling and `disp` the relationship scale)",
            pack.tuning.action_threshold,
            pack.tuning.idle_threshold,
            pack.tuning.choice_temperature
        );
    }

    // RELATIONSHIPS at the end of the run: every ordered pair, so the
    // asymmetry is visible - [H5] stores A's feeling about B apart from
    // B's about A precisely so these two numbers can disagree.
    println!("\nRELATIONSHIPS at tick {ticks} (row feels about column)");
    {
        let world = sim.world();
        let header = sims
            .iter()
            .map(|(_, name)| format!("{name:>8}"))
            .collect::<Vec<_>>()
            .join("");
        println!("{:<8}{header}", "");
        for (agent, name) in &sims {
            let feelings = world
                .get::<Relationships>(*agent)
                .cloned()
                .unwrap_or_default();
            let row = sims
                .iter()
                .map(|(other, _)| {
                    if other == agent {
                        format!("{:>8}", "-")
                    } else {
                        world.get::<SimId>(*other).map_or_else(
                            || format!("{:>8}", "dead"),
                            |id| format!("{:>8.3}", feelings.feeling(*id)),
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join("");
            println!("{name:<8}{row}");
        }
    }

    // SUPPLY AGAINST DEMAND, per need. The column that would have found [C6]
    // and the sink immediately instead of after five wrong guesses between
    // them.
    //
    // Drain now sums each sim's own multiplied rate, because Casey's social
    // genuinely drains 1.4x as fast as the file rate and a table that used
    // the bare rate would overstate every ratio she is part of.
    {
        use terri_core::Personality;

        // Supply is what was DELIVERED, so each earning sim's satisfaction
        // multiplier applies - the same asymmetry the drain column already
        // honours, and it matters most on the social row this table exists
        // to watch: Casey receives 0.75x every social delta she earns, and
        // counting her at full strength would overstate exactly the need
        // [A-9] singles out.
        let satisfaction_of: Vec<[f32; NEED_COUNT]> = sims
            .iter()
            .map(|(agent, _)| {
                sim.world()
                    .get::<terri_core::Personality>(*agent)
                    .map(|p| p.satisfaction)
                    .unwrap_or([1.0; NEED_COUNT])
            })
            .collect();
        let mut supply = [0.0f32; NEED_COUNT];
        for entry in &interactions {
            match entry.social {
                // A conversation supplies BOTH participants, each through
                // their own satisfaction - the partner half only while the
                // partner is a known household member. The relationship
                // multiplier is deliberately omitted: it drifts across the
                // run as feelings form and cool, so any single factor here
                // would be wrong for most of the interactions it
                // multiplied. This column is an estimate and says so.
                Some(social) => {
                    let act = &pack.social[social as usize];
                    for (need_index, delta) in &act.advertises {
                        if *delta > 0.0 {
                            let mut earned = satisfaction_of[entry.sim][*need_index as usize];
                            if let Some(partner) = entry.partner {
                                earned += satisfaction_of[partner][*need_index as usize];
                            }
                            supply[*need_index as usize] += delta * earned;
                        }
                    }
                }
                None => {
                    let def = pack
                        .objects
                        .iter()
                        .find(|o| o.id == entry.object)
                        .expect("traced object is in the pack");
                    // The FIRST interaction, matching what UseObject and
                    // single-interaction content both do. Good enough for a
                    // supply estimate.
                    for (need_index, delta) in &def.interactions[0].advertises {
                        if *delta > 0.0 {
                            supply[*need_index as usize] +=
                                delta * satisfaction_of[entry.sim][*need_index as usize];
                        }
                    }
                }
            }
        }
        let mut drained = [0.0f32; NEED_COUNT];
        for (agent, _) in &sims {
            let personality = sim
                .world()
                .get::<Personality>(*agent)
                .cloned()
                .unwrap_or_default();
            for (index, total) in drained.iter_mut().enumerate() {
                *total += pack.decay_per_tick[index] * personality.drain[index] * ticks as f32;
            }
        }

        println!("\nLEGACY SUPPLY vs DRAIN estimate over {ticks} ticks, all sims");
        println!("This estimate uses ordinary interactions and first-action profiles; it omits recipes, owned reading, clamping and work/sleep decay scales. Use observed need bands and FOOD/CRITICAL totals below for catalogue assessment.");
        println!(
            "{:<10} {:>9} {:>9} {:>8}   floors: {}",
            "need",
            "supplied",
            "drained",
            "ratio",
            sims.iter()
                .map(|(_, name)| format!("{name:>7}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        for (index, id) in NeedId::ALL.iter().enumerate() {
            let ratio = supply[index] / drained[index].max(0.0001);
            // **The FLOOR is the diagnostic, not the ratio**, and calibrating
            // this the other way round was a mistake worth leaving a note
            // about; the ratio is kept beside it as the explanation rather
            // than the test. What kills a single-need object is the need's
            // LEVEL never falling far, because score is `delta * deficit^3`
            // and a cubed small deficit is indistinguishable from zero. With
            // a household the flag reads the LOWEST floor across sims: an
            // object is worth keeping if it is worth something to somebody.
            let worst = (0..sims.len())
                .map(|s| low[s][index])
                .fold(f32::INFINITY, f32::min);
            let flag = if worst > 75.0 {
                "  <-- FLOOR TOO HIGH: an object advertising only this scores ~0 for everyone"
            } else if worst < 8.0 {
                "  <-- floor near zero: somebody is barely being served"
            } else {
                ""
            };
            println!(
                "{:<10} {:>9.0} {:>9.0} {:>8.2}           {}{}",
                format!("{id:?}").to_lowercase(),
                supply[index],
                drained[index],
                ratio,
                (0..sims.len())
                    .map(|s| format!("{:>7.1}", low[s][index]))
                    .collect::<Vec<_>>()
                    .join(" "),
                flag
            );
        }
    }

    println!("\nNEED BANDS, per sim");
    for (index, (_, name)) in sims.iter().enumerate() {
        println!("{name}:");
        for (need, id) in NeedId::ALL.iter().enumerate() {
            let pinned = if low[index][need] <= 0.0 {
                "  <-- hit zero"
            } else {
                ""
            };
            println!(
                "  {:<10} {:>6.1} to {:>6.1}{}",
                format!("{id:?}").to_lowercase(),
                low[index][need],
                high[index][need],
                pinned
            );
        }
    }

    // Aggregate motion is per sim-tick, so the shares still sum to 100
    // whatever the household size; the per-sim idle column is where a lone
    // couch potato would show.
    let total: Motion = motion.iter().fold(Motion::default(), |sum, m| Motion {
        walking: sum.walking + m.walking,
        interacting: sum.interacting + m.interacting,
        at_work: sum.at_work + m.at_work,
        chaining: sum.chaining + m.chaining,
        talking: sum.talking + m.talking,
        waiting: sum.waiting + m.waiting,
        blocked: sum.blocked + m.blocked,
        paused: sum.paused + m.paused,
        frozen: sum.frozen + m.frozen,
    });
    let sim_ticks = (ticks * sims.len() as u64).max(1);
    println!("\nMOTION, all sims");
    println!(
        "walking     {:>6}  {:>5.1}%",
        total.walking,
        100.0 * total.walking as f64 / sim_ticks as f64
    );
    println!(
        "interacting {:>6}  {:>5.1}%",
        total.interacting,
        100.0 * total.interacting as f64 / sim_ticks as f64
    );
    println!(
        "talking     {:>6}  {:>5.1}%",
        total.talking,
        100.0 * total.talking as f64 / sim_ticks as f64
    );
    println!(
        "waiting     {:>6}  {:>5.1}%   <-- reserved for a talk, initiator inbound",
        total.waiting,
        100.0 * total.waiting as f64 / sim_ticks as f64
    );
    println!(
        "wander pause{:>6}  {:>5.1}%",
        total.paused,
        100.0 * total.paused as f64 / sim_ticks as f64
    );
    println!(
        "blocked     {:>6}  {:>5.1}%   <-- waiting for an occupied target",
        total.blocked,
        100.0 * total.blocked as f64 / sim_ticks as f64
    );
    println!(
        "unclassified{:>6}  {:>5.1}%   <-- includes completion and decision transitions",
        total.frozen,
        100.0 * total.frozen as f64 / sim_ticks as f64
    );
    println!("longest unclassified interval per Sim: {longest_quiet:?} ticks");
    println!(
        "at work     {:>6}  {:>5.1}%   <-- the rabbit hole, commute included",
        total.at_work,
        100.0 * total.at_work as f64 / sim_ticks as f64
    );
    println!(
        "chaining    {:>6}  {:>5.1}%   <-- mid-errand: walks, stations, waits",
        total.chaining,
        100.0 * total.chaining as f64 / sim_ticks as f64
    );
    for (index, (_, name)) in sims.iter().enumerate() {
        let m = &motion[index];
        println!(
            "  {:<8} walk {:>4.1}%  interact {:>4.1}%  talk {:>4.1}%  work {:>4.1}%  idle {:>4.1}%",
            name,
            100.0 * m.walking as f64 / ticks as f64,
            100.0 * m.interacting as f64 / ticks as f64,
            100.0 * (m.talking + m.waiting) as f64 / ticks as f64,
            100.0 * m.at_work as f64 / ticks as f64,
            100.0 * (m.paused + m.frozen) as f64 / ticks as f64
        );
    }

    println!("\nWANDER PATHS, newly observed natural strolls");
    if wander_lengths.is_empty() {
        println!("count 0  min -  mean -  p95 -  max -");
    } else {
        wander_lengths.sort_unstable();
        let count = wander_lengths.len();
        let min = wander_lengths[0];
        let max = wander_lengths[count - 1];
        let mean = wander_lengths.iter().sum::<usize>() as f64 / count as f64;
        // Nearest-rank percentile: the smallest observed length whose
        // cumulative share reaches 95%. Unlike interpolation, this remains
        // an actual number of path tiles a sim walked.
        let p95_index = (count * 95).div_ceil(100) - 1;
        let p95 = wander_lengths[p95_index];
        println!(
            "count {count}  min {min}  mean {mean:.2}  p95 {p95}  max {max}  tuned cap {}",
            pack.tuning.wander_radius_tiles
        );
    }

    // The second axis, per sim - what a whole session earned each LIFE
    // ([E1]). Read straight off the components rather than accumulated
    // in the loop, because the ledger IS the accumulator.
    println!("\nLIFE SATISFACTION (accrued over the whole run)");
    for (entity, name) in &sims {
        let ledger = sim
            .world()
            .get::<terri_core::Satisfaction>(*entity)
            .map_or(-1.0, |s| s.value());
        let hobbies = sim
            .world()
            .get::<terri_core::Hobbies>(*entity)
            .map_or_else(String::new, |h| h.0.join(", "));
        let job = sim
            .world()
            .get::<terri_core::Career>(*entity)
            .map(|c| pack.careers[c.0 as usize].label.as_str());
        match job {
            Some(label) => {
                println!("  {name:<8} {ledger:>8.1}   loves: {hobbies}   works: {label}")
            }
            None => println!("  {name:<8} {ledger:>8.1}   loves: {hobbies}"),
        }
        // Worn traits with their live states ([E3]): a capability's
        // level says how the learning went, a condition's severity how
        // the managing did. Where the whole trait pass gets measured.
        if let Some(worn) = sim.world().get::<terri_core::Traits>(*entity) {
            for (index, state) in worn.entries() {
                let def = &pack.traits[*index as usize];
                let kind = match def.kind {
                    terri_data::CompiledTraitKind::Disposition { score_multiplier } => {
                        format!("disposition x{score_multiplier}")
                    }
                    terri_data::CompiledTraitKind::Capability { .. } => {
                        format!("capability, level {state:.2}")
                    }
                    terri_data::CompiledTraitKind::Condition { .. } => {
                        format!("condition, severity {state:.2}")
                    }
                };
                println!("           traits: {} ({kind})", def.label);
            }
        }
    }

    // The chain ledger, per sim - what the errand share above BOUGHT.
    println!("\nCHAINS (started / completed / abandoned)");
    for (index, (_, name)) in sims.iter().enumerate() {
        println!(
            "  {:<8} {:>3} / {:>3} / {:>3}",
            name, chains_started[index], chains_completed[index], chains_abandoned[index]
        );
    }

    // The household's money - [E4]. One number; what earned it is
    // readable off the "at work" share above and the career line per
    // worker.
    println!(
        "\nAUTONOMOUS CHOICES {decision_count}; survival-risk choices {risky_choices}; deaths {}",
        sim.death_records().len()
    );
    for (entity, name) in &sims {
        println!(
            "  {name} instinct {:?}",
            sim.world()
                .get::<terri_core::SelfPreservation>(*entity)
                .map(|v| v.0)
        );
    }
    if !wander_pauses.is_empty() {
        println!(
            "wander pause ticks min {} max {} mean {:.2}",
            wander_pauses.iter().min().unwrap(),
            wander_pauses.iter().max().unwrap(),
            wander_pauses.iter().sum::<u32>() as f64 / wander_pauses.len() as f64
        );
    }
    println!(
        "decision need bands critical {} low {} recovering {} comfortable {}",
        decision_bands[0], decision_bands[1], decision_bands[2], decision_bands[3]
    );
    println!("ACTUAL CHOICE PROBABILITIES (mean while candidate available)");
    println!("maximum unrelated mass [one critical, multiple critical]: {crisis_mass_by_tier:?}; policy violations {crisis_policy_violations}");
    println!("pending request ticks by context: {pending_context_ticks:?}; maximum age since creation by context: {pending_context_age:?}");
    println!("request cancellations involving a recorded death {requests_ended_by_death}; unexplained disappearances {request_disappearances}");
    println!("consecutive unrelated handwash choices while critical: {maximum_handwash_run}; consecutive idle-context movement reversals per Sim: {idle_reversals:?}");
    println!("critical decisions with viable relief {crisis_with_relief}; unrelated choices {crisis_unrelated_chosen}; maximum unrelated mass {crisis_unrelated_mass_max:.9}");
    println!("activity context ticks [active,approach,wait,work,privacy,no-route,no-relief,pause,idle]: {activity_context_ticks:?}");
    println!("longest critical Idle interval per Sim: {critical_idle_max:?} ticks");
    println!("living critical ticks by need: {critical_need_ticks:?}; meter rises starting critical, including exits: {critical_meter_rises:?}");
    println!("conversation request starts {request_starts}; completions {request_completions}; other disappearances {request_disappearances}; maximum pending age {maximum_pending_age} ticks; unrelated hand-washing choices while critical {capped_handwash_choices}");
    for ((agent, target, row), (sum, count)) in probability_sums {
        println!(
            "  Sim {agent} target {target} row {row}: {:.6} ({count} decisions)",
            sum / count as f64
        );
    }
    shift_summary.print(&sim, &sims);
    bathroom_summary.print(ticks);
    bills_summary.print(&sim);
    println!("\nFUNDS {}", sim.funds());

    println!("\nworld hash {:#018x}", sim.world_hash());
    relationship_summary.print(&sim);
    catalogue_summary.print(&sim);
    log_volume.print(&sim, ticks);
}

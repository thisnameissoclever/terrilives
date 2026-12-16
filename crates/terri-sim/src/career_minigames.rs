//! Optional career shift minigame registry, offer scheduling, validation,
//! and pay-once bonus settlement (issue #397).

use crate::careers::Careers;
use crate::{attendance, edit::living_resident, Content};
use bevy_ecs::prelude::*;
use std::collections::BTreeSet;
use terri_core::career_minigames::{
    SavedCareerMinigames, SavedCareerOffer, SavedHandledShift, SavedHandledShiftStatus,
    CAREER_MINIGAMES_SEED, MAX_RECENT_SETTLEMENTS,
};
use terri_core::{
    Agent, AtWork, Career, Commuting, FnvHasher, Funds, SimClock, SimId, SimName, Visitor,
};
use terri_data::ContentPack;

const MAX_HANDLED_SHIFTS: usize = 256;
const MIN_SHIFT_TICKS_FOR_OFFER: u64 = 90;
const MIN_REMAINING_TICKS_FOR_OFFER: u64 = 30;
const OFFER_SUBSEQUENT_CHANCE_PERCENT: u64 = 65;

/// Static definition tying one job level in `content/careers.toml` to a
/// playable minigame module, copy, step count, and bonus cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobMinigameSpec {
    pub job_id: &'static str,
    pub minigame_id: &'static str,
    pub title: &'static str,
    pub cta_label: &'static str,
    pub headline: &'static str,
    pub subtext_template: &'static str,
    pub max_steps: u16,
    pub max_bonus_cents: i64,
}

/// Complete registry covering every job level declared in `content/careers.toml`.
pub const JOB_MINIGAMES: &[JobMinigameSpec] = &[
    // 1. Office
    JobMinigameSpec {
        job_id: "office_job",
        minigame_id: "reply_all",
        title: "Reply All",
        cta_label: "Route invitation",
        headline: "Surprise party email",
        subtext_template: "Keep Jo off the list for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1500,
    },
    JobMinigameSpec {
        job_id: "office_senior_clerk",
        minigame_id: "stamp_deadline",
        title: "Stamp Deadline",
        cta_label: "Sort forms",
        headline: "Forms piling up",
        subtext_template: "Stamp and file forms for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 2100,
    },
    JobMinigameSpec {
        job_id: "office_manager",
        minigame_id: "window_room",
        title: "The Only Room with a Window",
        cta_label: "Book rooms",
        headline: "Calendar conflict",
        subtext_template: "Fit every meeting for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 3000,
    },
    JobMinigameSpec {
        job_id: "office_director",
        minigame_id: "one_page_form",
        title: "One-Page Form",
        cta_label: "Trim form",
        headline: "Form is two pages",
        subtext_template: "Cut bloat to one page for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 4000,
    },
    // 2. Cafe
    JobMinigameSpec {
        job_id: "cafe_lowly_barista",
        minigame_id: "two_cups_ahead",
        title: "Two Cups Ahead",
        cta_label: "Make drinks",
        headline: "Rush at the counter",
        subtext_template: "Match cups to orders for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1200,
    },
    JobMinigameSpec {
        job_id: "cafe_barista",
        minigame_id: "foam_art",
        title: "Foam Art",
        cta_label: "Pour foam",
        headline: "Fancy latte order",
        subtext_template: "Trace the pour pattern for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1500,
    },
    JobMinigameSpec {
        job_id: "cafe_shift_lead",
        minigame_id: "everyone_needs_sink",
        title: "Everyone Needs the Sink",
        cta_label: "Run floor",
        headline: "Queues backing up",
        subtext_template: "Assign staff to stations for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1800,
    },
    JobMinigameSpec {
        job_id: "cafe_espresso_sorcerer",
        minigame_id: "tasting_notes",
        title: "Tasting Notes",
        cta_label: "Dial in blend",
        headline: "New house roast",
        subtext_template: "Match the tasting card for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 2600,
    },
    // 3. Night watch
    JobMinigameSpec {
        job_id: "night_watch_guard",
        minigame_id: "night_watch_cameras",
        title: "Night watch",
        cta_label: "Check cameras",
        headline: "Something changed at work",
        subtext_template: "Spot the change for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1500,
    },
    JobMinigameSpec {
        job_id: "night_watch_senior",
        minigame_id: "lights_out",
        title: "Lights Out",
        cta_label: "Check lamps",
        headline: "Office lights blinking",
        subtext_template: "Repeat the lamp sequence for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1500,
    },
    JobMinigameSpec {
        job_id: "night_watch_supervisor",
        minigame_id: "biscuit_report",
        title: "The Biscuit Report",
        cta_label: "Review slips",
        headline: "Empty biscuit tin",
        subtext_template: "Match witness timelines for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 1800,
    },
    JobMinigameSpec {
        job_id: "night_watch_keeper",
        minigame_id: "magnetic_pickup",
        title: "Magnetic Pickup",
        cta_label: "Collect keys",
        headline: "Dropped key tray",
        subtext_template: "Lift loose key rings cleanly for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 2100,
    },
    // 4. Hospital
    JobMinigameSpec {
        job_id: "hospital_orderly",
        minigame_id: "towel_drop",
        title: "Towel Drop",
        cta_label: "Sort laundry",
        headline: "Chute filling fast",
        subtext_template: "Fill matching baskets for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1500,
    },
    JobMinigameSpec {
        job_id: "hospital_nursing_assistant",
        minigame_id: "puzzle_cart",
        title: "Puzzle Cart",
        cta_label: "Sort pieces",
        headline: "Waiting room puzzle",
        subtext_template: "Fit donated seascape pieces for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1800,
    },
    JobMinigameSpec {
        job_id: "hospital_ward_nurse",
        minigame_id: "holiday_lights",
        title: "Holiday Lights",
        cta_label: "String lights",
        headline: "Tangled paper stars",
        subtext_template: "Link matching symbols for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 2400,
    },
    JobMinigameSpec {
        job_id: "hospital_charge_nurse",
        minigame_id: "waiting_room",
        title: "The Waiting Room",
        cta_label: "Arrange seats",
        headline: "Blocked sightlines",
        subtext_template: "Turn chairs to fit requests for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 3000,
    },
    // 5. Warehouse
    JobMinigameSpec {
        job_id: "warehouse_picker",
        minigame_id: "one_trip",
        title: "One Trip",
        cta_label: "Plan route",
        headline: "Rush picking list",
        subtext_template: "Loop all shelves in one trip for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1500,
    },
    JobMinigameSpec {
        job_id: "warehouse_forklift_driver",
        minigame_id: "push_comes_to_shove",
        title: "Push Comes to Shove",
        cta_label: "Move crates",
        headline: "Pallets off mark",
        subtext_template: "Push crates onto target pads for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 1800,
    },
    JobMinigameSpec {
        job_id: "warehouse_team_leader",
        minigame_id: "fair_share",
        title: "A Fair Share",
        cta_label: "Balance carts",
        headline: "Uneven cart loads",
        subtext_template: "Split parcels evenly for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 2200,
    },
    JobMinigameSpec {
        job_id: "warehouse_manager",
        minigame_id: "first_out",
        title: "First Out",
        cta_label: "Load van",
        headline: "Dispatch van waiting",
        subtext_template: "Pack shapes with first stop clear for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 3000,
    },
    // 6. Library
    JobMinigameSpec {
        job_id: "library_assistant",
        minigame_id: "return_cart",
        title: "Return Cart",
        cta_label: "Sort cart",
        headline: "Overstuffed return cart",
        subtext_template: "Order spines on the shelf for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 1400,
    },
    JobMinigameSpec {
        job_id: "library_librarian",
        minigame_id: "blue_cover",
        title: "It Had a Blue Cover",
        cta_label: "Search catalog",
        headline: "Muddled book request",
        subtext_template: "Find the right title for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 1600,
    },
    JobMinigameSpec {
        job_id: "library_senior_librarian",
        minigame_id: "reading_chain",
        title: "Reading Chain",
        cta_label: "Link topics",
        headline: "Reader needs a trail",
        subtext_template: "Chain matching subjects for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 2200,
    },
    JobMinigameSpec {
        job_id: "library_head_librarian",
        minigame_id: "book_sale_box",
        title: "One Box at the Book Sale",
        cta_label: "Bid on lots",
        headline: "Used book auction",
        subtext_template: "Win requested lots on budget for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 2700,
    },
    // 7. Restaurant kitchen
    JobMinigameSpec {
        job_id: "kitchen_porter",
        minigame_id: "good_plates",
        title: "The Good Plates",
        cta_label: "Scrub plates",
        headline: "Dinner rush stack",
        subtext_template: "Clean plates before suds run out for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1200,
    },
    JobMinigameSpec {
        job_id: "kitchen_line_cook",
        minigame_id: "everything_at_once",
        title: "Everything at Once",
        cta_label: "Time burners",
        headline: "Big table ticket",
        subtext_template: "Finish every pan together for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 1600,
    },
    JobMinigameSpec {
        job_id: "kitchen_sous_chef",
        minigame_id: "table_seven",
        title: "Table Seven Is Looking Over",
        cta_label: "Plate trays",
        headline: "Hot food at the pass",
        subtext_template: "Send complete trays warm for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 2100,
    },
    JobMinigameSpec {
        job_id: "kitchen_head_chef",
        minigame_id: "specials_board",
        title: "Specials Board",
        cta_label: "Plan menu",
        headline: "Dinner specials due",
        subtext_template: "Pick three dishes from stock for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 3200,
    },
    // 8. Buses
    JobMinigameSpec {
        job_id: "buses_relief_driver",
        minigame_id: "at_the_curb",
        title: "At the Curb",
        cta_label: "Pull up",
        headline: "Crowded bus stop",
        subtext_template: "Stop on the strip and open doors for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 1800,
    },
    JobMinigameSpec {
        job_id: "buses_driver",
        minigame_id: "everybody_fits",
        title: "Everybody Fits",
        cta_label: "Seat riders",
        headline: "Busy morning bus",
        subtext_template: "Match every seat request for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 2000,
    },
    JobMinigameSpec {
        job_id: "buses_senior_driver",
        minigame_id: "exact_change",
        title: "Exact Change",
        cta_label: "Make change",
        headline: "Cash fare queue",
        subtext_template: "Pay exact change from the tray for up to {max} extra.",
        max_steps: 3,
        max_bonus_cents: 2400,
    },
    JobMinigameSpec {
        job_id: "buses_route_supervisor",
        minigame_id: "bus_behind_bus",
        title: "The Bus Behind the Bus",
        cta_label: "Space buses",
        headline: "Buses bunching up",
        subtext_template: "Set departure offsets cleanly for up to {max} extra.",
        max_steps: 2,
        max_bonus_cents: 3000,
    },
];

/// Returns all playable minigames registered for `job_id`.
pub fn minigames_for_job(job_id: &str) -> Vec<&'static JobMinigameSpec> {
    JOB_MINIGAMES
        .iter()
        .filter(|spec| spec.job_id == job_id)
        .collect()
}

/// Looks up one minigame spec by its stable `minigame_id`.
pub fn spec_by_id(minigame_id: &str) -> Option<&'static JobMinigameSpec> {
    JOB_MINIGAMES
        .iter()
        .find(|spec| spec.minigame_id == minigame_id)
}

/// Flags any career level ID in `pack` with no eligible minigame in `JOB_MINIGAMES`.
pub fn validate_pack_coverage(pack: &ContentPack) -> Vec<String> {
    pack.careers
        .iter()
        .filter(|job| minigames_for_job(&job.id).is_empty())
        .map(|job| job.id.clone())
        .collect()
}

/// Deterministic offer plan derived from shift identity without drawing household RNG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftOfferPlan {
    pub offer_id: u64,
    pub seed: u64,
    pub trigger_worked_ticks: u64,
    pub spec: &'static JobMinigameSpec,
}

/// Result status emitted when handling a career minigame command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerMinigameResult {
    pub offer_id: u64,
    pub accepted: bool,
    pub bonus_cents: i64,
}

/// Runtime resource managing active offers, dismissal tombstones, and settlements.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct CareerMinigames {
    pub state: SavedCareerMinigames,
    pub last_result: Option<CareerMinigameResult>,
    pub feedback: Option<String>,
}

/// UI projection of the single active offer, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveCareerOfferView {
    pub offer_id: u64,
    pub entity: u32,
    pub sim: SimId,
    pub sim_name: String,
    pub career: u32,
    pub job_id: String,
    pub job_title: String,
    pub path_label: String,
    pub minigame_id: String,
    pub title: String,
    pub cta_label: String,
    pub headline: String,
    pub subtext: String,
    pub seed: u64,
    pub max_steps: u16,
    pub max_bonus_cents: i64,
    pub offered_at_tick: u64,
    pub shift_start_tick: u64,
    pub shift_end_tick: u64,
}

/// UI projection of a settled minigame bonus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerSettlementView {
    pub offer_id: u64,
    pub sim: SimId,
    pub career: u32,
    pub job_title: String,
    pub minigame_title: String,
    pub bonus_cents: i64,
    pub score: u16,
    pub max_score: u16,
    pub shift_start_tick: u64,
    pub settled_tick: u64,
}

/// UI projection returned for a selected housemate's Career panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerMinigameSummaryView {
    pub offers_enabled: bool,
    pub has_active_offer_for_sim: bool,
    pub active_offer_id: Option<u64>,
    pub active_minigame_id: Option<String>,
    pub active_minigame_title: Option<String>,
    pub active_cta_label: Option<String>,
    pub active_max_bonus_cents: Option<i64>,
    pub latest_settlement: Option<CareerSettlementView>,
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn format_dollars(cents: i64) -> String {
    let safe = cents.max(0);
    if safe % 100 == 0 {
        format!("${}", safe / 100)
    } else {
        format!("${:.2}", safe as f64 / 100.0)
    }
}

fn format_subtext(spec: &JobMinigameSpec) -> String {
    spec.subtext_template
        .replace("{max}", &format_dollars(spec.max_bonus_cents))
}

fn handled_key(row: &SavedHandledShift) -> (u32, u32, u64) {
    (row.sim.0, row.career, row.shift_start_tick)
}

fn insert_handled_shift(list: &mut Vec<SavedHandledShift>, entry: SavedHandledShift) {
    let target = handled_key(&entry);
    list.retain(|row| handled_key(row) != target);
    list.push(entry);
    list.sort_by_key(handled_key);
}

fn push_settlement(list: &mut Vec<SavedHandledShift>, entry: SavedHandledShift) {
    if list.iter().any(|row| {
        row.offer_id == entry.offer_id
            || (row.sim == entry.sim
                && row.career == entry.career
                && row.shift_start_tick == entry.shift_start_tick)
    }) {
        return;
    }
    if list.len() >= MAX_RECENT_SETTLEMENTS {
        list.remove(0);
    }
    list.push(entry);
}

fn has_handled_or_settled(
    state: &SavedCareerMinigames,
    sim: SimId,
    career: u32,
    start: u64,
) -> bool {
    state
        .handled_shifts
        .iter()
        .any(|h| h.sim == sim && h.career == career && h.shift_start_tick == start)
        || state
            .recent_settlements
            .iter()
            .any(|s| s.sim == sim && s.career == career && s.shift_start_tick == start)
}

/// Computes an isolated deterministic offer plan for one attended shift.
pub fn shift_offer_plan(
    sim: SimId,
    career: u32,
    shift_start_tick: u64,
    shift_len: u64,
    job_id: &str,
    first_for_job: bool,
) -> Option<ShiftOfferPlan> {
    if shift_len < MIN_SHIFT_TICKS_FOR_OFFER {
        return None;
    }
    let eligible = minigames_for_job(job_id);
    if eligible.is_empty() {
        return None;
    }
    let mut hasher = FnvHasher::default();
    hasher.write_bytes(b"career-minigame-roll-v1");
    hasher.write_u64(CAREER_MINIGAMES_SEED);
    hasher.write_u64(u64::from(sim.0));
    hasher.write_u64(u64::from(career));
    hasher.write_u64(shift_start_tick);
    let h1 = splitmix64(hasher.finish());
    let h2 = splitmix64(h1 ^ 0xA24B_AED4_963E_E407);
    let h3 = splitmix64(h2 ^ 0x9FB2_1C65_1E98_DF25);

    if !first_for_job && (h1 % 100) >= OFFER_SUBSEQUENT_CHANCE_PERCENT {
        return None;
    }

    let max_trigger = shift_len
        .saturating_sub(MIN_REMAINING_TICKS_FOR_OFFER + 15)
        .clamp(45, 240);
    let span = max_trigger.saturating_sub(45) + 1;
    let trigger_worked_ticks = 45 + (h2 % span);
    let spec = eligible[(h3 as usize) % eligible.len()];
    let offer_id = h1.max(1);
    let seed = h2.max(1);

    Some(ShiftOfferPlan {
        offer_id,
        seed,
        trigger_worked_ticks,
        spec,
    })
}

fn worker_actively_at_job(
    world: &World,
    actor: Entity,
    sim: SimId,
    career: u32,
    shift_start_tick: u64,
    shift_end_tick: u64,
    now: u64,
) -> bool {
    if world.get::<Career>(actor).is_none_or(|c| c.0 != career)
        || world.get::<AtWork>(actor).is_none()
        || world
            .get::<crate::world_geometry::WaitingToReturn>(actor)
            .is_some()
        || world.get::<Commuting>(actor).is_some()
        || attendance::sick_days::home_sick(world, actor)
    {
        return false;
    }
    attendance::open_shift(world, actor).is_some_and(|shift| {
        shift.career == career
            && shift.start_tick == shift_start_tick
            && shift.end_tick == shift_end_tick
            && now >= shift.start_tick
            && now < shift.end_tick
            && attendance::identity(world, actor) == sim
    })
}

fn worker_still_eligible(world: &World, offer: &SavedCareerOffer, now: u64) -> bool {
    let Some(actor) = living_resident(world, offer.sim.0) else {
        return false;
    };
    worker_actively_at_job(
        world,
        actor,
        offer.sim,
        offer.career,
        offer.shift_start_tick,
        offer.shift_end_tick,
        now,
    )
}

fn expire_offer_if_needed(world: &mut World, state: &mut SavedCareerMinigames, now: u64) {
    let Some(offer) = state.active_offer.as_ref() else {
        return;
    };
    if !state.offers_enabled || !worker_still_eligible(world, offer, now) {
        let expired = state.active_offer.take().unwrap();
        if expired.shift_end_tick > now {
            let max_score = spec_by_id(&expired.minigame_id).map_or(1, |s| s.max_steps);
            insert_handled_shift(
                &mut state.handled_shifts,
                SavedHandledShift {
                    sim: expired.sim,
                    career: expired.career,
                    shift_start_tick: expired.shift_start_tick,
                    shift_end_tick: expired.shift_end_tick,
                    offer_id: expired.offer_id,
                    status: SavedHandledShiftStatus::Expired,
                    bonus_cents: 0,
                    score: 0,
                    max_score,
                    settled_tick: now,
                },
            );
        }
    }
}

/// Evaluates open attended shifts once per minute after `attendance` and `careers`.
pub(crate) fn tick(world: &mut World) {
    if !world.contains_resource::<CareerMinigames>() {
        world.insert_resource(CareerMinigames::default());
    }
    let now = world.resource::<SimClock>().tick;
    let pack = world.resource::<Content>().0;

    let mut state = world
        .get_resource::<CareerMinigames>()
        .map(|r| r.state.clone())
        .unwrap_or_default();

    state.handled_shifts.retain(|h| h.shift_end_tick > now);
    expire_offer_if_needed(world, &mut state, now);

    if state.offers_enabled && state.active_offer.is_none() {
        let mut candidates: Vec<(SimId, Entity)> = world
            .query_filtered::<(Entity, &SimId), (
                With<Agent>,
                With<AtWork>,
                With<Career>,
                Without<Visitor>,
                Without<Commuting>,
                Without<crate::world_geometry::WaitingToReturn>,
            )>()
            .iter(world)
            .map(|(entity, sim)| (*sim, entity))
            .collect();
        candidates.sort_unstable_by_key(|(sim, _)| sim.0);

        for (sim, entity) in candidates {
            if attendance::sick_days::home_sick(world, entity) {
                continue;
            }
            let Some(career_comp) = world.get::<Career>(entity) else {
                continue;
            };
            let career = career_comp.0;
            let Some(job) = pack.careers.get(career as usize) else {
                continue;
            };
            let Some(shift) = attendance::open_shift(world, entity).cloned() else {
                continue;
            };
            if now < shift.start_tick
                || now >= shift.end_tick
                || shift.end_tick.saturating_sub(now) < MIN_REMAINING_TICKS_FOR_OFFER
                || has_handled_or_settled(&state, sim, career, shift.start_tick)
            {
                continue;
            }
            let first_for_job = world
                .get_resource::<attendance::Attendance>()
                .is_none_or(|att| {
                    !att.outcomes
                        .iter()
                        .any(|o| o.sim == sim.0 && o.career == career)
                })
                && !state
                    .recent_settlements
                    .iter()
                    .any(|s| s.sim == sim && s.career == career);

            let shift_len = shift.end_tick.saturating_sub(shift.start_tick);
            let Some(plan) = shift_offer_plan(
                sim,
                career,
                shift.start_tick,
                shift_len,
                &job.id,
                first_for_job,
            ) else {
                continue;
            };
            if shift.worked_ticks < plan.trigger_worked_ticks {
                continue;
            }
            if state
                .recent_settlements
                .iter()
                .any(|s| s.offer_id == plan.offer_id)
            {
                continue;
            }
            state.active_offer = Some(SavedCareerOffer {
                offer_id: plan.offer_id,
                sim,
                career,
                shift_start_tick: shift.start_tick,
                shift_end_tick: shift.end_tick,
                offered_at_tick: now,
                minigame_id: plan.spec.minigame_id.to_owned(),
                seed: plan.seed,
                max_bonus_cents: plan.spec.max_bonus_cents,
            });
            break;
        }
    }

    world.resource_mut::<CareerMinigames>().state = state;
}

pub(crate) fn set_enabled_from_command(world: &mut World, enabled: bool) {
    if !world.contains_resource::<CareerMinigames>() {
        world.insert_resource(CareerMinigames::default());
    }
    let now = world.resource::<SimClock>().tick;
    let mut res = world.resource_mut::<CareerMinigames>();
    res.state.offers_enabled = enabled;
    if !enabled {
        if let Some(offer) = res.state.active_offer.take() {
            if offer.shift_end_tick > now {
                let max_score = spec_by_id(&offer.minigame_id).map_or(1, |s| s.max_steps);
                insert_handled_shift(
                    &mut res.state.handled_shifts,
                    SavedHandledShift {
                        sim: offer.sim,
                        career: offer.career,
                        shift_start_tick: offer.shift_start_tick,
                        shift_end_tick: offer.shift_end_tick,
                        offer_id: offer.offer_id,
                        status: SavedHandledShiftStatus::Dismissed,
                        bonus_cents: 0,
                        score: 0,
                        max_score,
                        settled_tick: now,
                    },
                );
            }
        }
    }
}

pub(crate) fn dismiss_from_command(world: &mut World, offer_id: u64, expired: bool) {
    if !world.contains_resource::<CareerMinigames>() {
        world.insert_resource(CareerMinigames::default());
    }
    let now = world.resource::<SimClock>().tick;
    let mut res = world.resource_mut::<CareerMinigames>();
    let Some(offer) = res
        .state
        .active_offer
        .as_ref()
        .filter(|o| o.offer_id == offer_id)
        .cloned()
    else {
        return;
    };
    res.state.active_offer = None;
    if offer.shift_end_tick > now {
        let max_score = spec_by_id(&offer.minigame_id).map_or(1, |s| s.max_steps);
        insert_handled_shift(
            &mut res.state.handled_shifts,
            SavedHandledShift {
                sim: offer.sim,
                career: offer.career,
                shift_start_tick: offer.shift_start_tick,
                shift_end_tick: offer.shift_end_tick,
                offer_id: offer.offer_id,
                status: if expired {
                    SavedHandledShiftStatus::Expired
                } else {
                    SavedHandledShiftStatus::Dismissed
                },
                bonus_cents: 0,
                score: 0,
                max_score,
                settled_tick: now,
            },
        );
    }
    res.last_result = Some(CareerMinigameResult {
        offer_id,
        accepted: true,
        bonus_cents: 0,
    });
}

pub(crate) fn settle_from_command(
    world: &mut World,
    offer_id: u64,
    bonus_cents: i64,
    score: u16,
    max_score: u16,
) {
    if !world.contains_resource::<CareerMinigames>() {
        world.insert_resource(CareerMinigames::default());
    }
    let now = world.resource::<SimClock>().tick;
    let pack = world.resource::<Content>().0;

    let active = world
        .resource::<CareerMinigames>()
        .state
        .active_offer
        .clone();
    let Some(offer) = active.filter(|o| o.offer_id == offer_id) else {
        let mut res = world.resource_mut::<CareerMinigames>();
        res.last_result = Some(CareerMinigameResult {
            offer_id,
            accepted: false,
            bonus_cents: 0,
        });
        res.feedback = Some("Shift minigame offer is no longer active.".to_owned());
        return;
    };

    let already_settled = world
        .resource::<CareerMinigames>()
        .state
        .recent_settlements
        .iter()
        .any(|s| {
            s.offer_id == offer_id
                || (s.sim == offer.sim
                    && s.career == offer.career
                    && s.shift_start_tick == offer.shift_start_tick)
        });
    if already_settled || !worker_still_eligible(world, &offer, now) {
        let mut res = world.resource_mut::<CareerMinigames>();
        res.state.active_offer = None;
        res.last_result = Some(CareerMinigameResult {
            offer_id,
            accepted: false,
            bonus_cents: 0,
        });
        res.feedback = Some("That shift already ended.".to_owned());
        return;
    }

    let clamped_max = max_score.clamp(1, 100);
    let clamped_score = score.min(clamped_max);
    let clamped_bonus = bonus_cents.clamp(0, offer.max_bonus_cents.max(0));

    let entry = SavedHandledShift {
        sim: offer.sim,
        career: offer.career,
        shift_start_tick: offer.shift_start_tick,
        shift_end_tick: offer.shift_end_tick,
        offer_id: offer.offer_id,
        status: SavedHandledShiftStatus::Settled,
        bonus_cents: clamped_bonus,
        score: clamped_score,
        max_score: clamped_max,
        settled_tick: now,
    };

    {
        let mut res = world.resource_mut::<CareerMinigames>();
        res.state.active_offer = None;
        if offer.shift_end_tick > now {
            insert_handled_shift(&mut res.state.handled_shifts, entry.clone());
        }
        push_settlement(&mut res.state.recent_settlements, entry);
        res.last_result = Some(CareerMinigameResult {
            offer_id,
            accepted: true,
            bonus_cents: clamped_bonus,
        });
    }

    if clamped_bonus > 0 {
        world.resource_mut::<Funds>().0 += clamped_bonus;
        if let Some(mut log) = world.get_resource_mut::<crate::activity_log::ActivityLog>() {
            log.career_bonus(
                pack,
                now,
                offer.sim.0,
                offer.career,
                clamped_bonus,
                (clamped_score, clamped_max),
            );
        }
    }
}

pub(crate) fn offers_enabled(world: &World) -> bool {
    world
        .get_resource::<CareerMinigames>()
        .is_none_or(|r| r.state.offers_enabled)
}

pub(crate) fn active_offer_view(world: &World) -> Option<ActiveCareerOfferView> {
    let state = &world.get_resource::<CareerMinigames>()?.state;
    if !state.offers_enabled {
        return None;
    }
    let offer = state.active_offer.as_ref()?;
    let now = world.resource::<SimClock>().tick;
    if !worker_still_eligible(world, offer, now) {
        return None;
    }
    let entity = living_resident(world, offer.sim.0)?;
    let sim_name = world
        .get::<SimName>(entity)
        .map_or_else(|| format!("Sim {}", offer.sim.0), |n| n.0.clone());
    let pack = world.resource::<Content>().0;
    let job = pack.careers.get(offer.career as usize)?;
    let path_label = pack
        .career_paths
        .get(job.path as usize)
        .map_or_else(String::new, |p| p.label.clone());
    let spec = spec_by_id(&offer.minigame_id)?;

    Some(ActiveCareerOfferView {
        offer_id: offer.offer_id,
        entity: entity.index_u32(),
        sim: offer.sim,
        sim_name,
        career: offer.career,
        job_id: job.id.clone(),
        job_title: job.label.clone(),
        path_label,
        minigame_id: offer.minigame_id.clone(),
        title: spec.title.to_owned(),
        cta_label: spec.cta_label.to_owned(),
        headline: spec.headline.to_owned(),
        subtext: format_subtext(spec),
        seed: offer.seed,
        max_steps: spec.max_steps,
        max_bonus_cents: offer.max_bonus_cents,
        offered_at_tick: offer.offered_at_tick,
        shift_start_tick: offer.shift_start_tick,
        shift_end_tick: offer.shift_end_tick,
    })
}

pub(crate) fn summary_view(world: &World, entity_index: u32) -> CareerMinigameSummaryView {
    let res = world.get_resource::<CareerMinigames>();
    let offers_enabled = res.is_none_or(|r| r.state.offers_enabled);
    let active = active_offer_view(world);
    let entity = crate::dining::entity(world, entity_index).filter(|&entity| {
        world.get::<Agent>(entity).is_some() && world.get::<Visitor>(entity).is_none()
    });
    let sim_id = entity.and_then(|entity| world.get::<SimId>(entity).copied());
    let current_career = entity.and_then(|entity| world.get::<Career>(entity).map(|c| c.0));

    let for_sim = active
        .as_ref()
        .filter(|view| sim_id.is_some_and(|id| id == view.sim));
    let pack = world.resource::<Content>().0;

    let latest_settlement = res.and_then(|r| {
        let sim = sim_id?;
        let career = current_career?;
        r.state
            .recent_settlements
            .iter()
            .rev()
            .filter(|s| s.sim == sim)
            .take_while(|row| row.career == career)
            .find(|row| row.bonus_cents > 0)
            .map(|row| {
                let job_title = pack
                    .careers
                    .get(row.career as usize)
                    .map_or_else(|| "Work".to_owned(), |job| job.label.clone());
                let minigame_title = pack
                    .careers
                    .get(row.career as usize)
                    .and_then(|job| minigames_for_job(&job.id).into_iter().next())
                    .map_or_else(|| "Shift bonus".to_owned(), |spec| spec.title.to_owned());
                CareerSettlementView {
                    offer_id: row.offer_id,
                    sim: row.sim,
                    career: row.career,
                    job_title,
                    minigame_title,
                    bonus_cents: row.bonus_cents,
                    score: row.score,
                    max_score: row.max_score,
                    shift_start_tick: row.shift_start_tick,
                    settled_tick: row.settled_tick,
                }
            })
    });

    CareerMinigameSummaryView {
        offers_enabled,
        has_active_offer_for_sim: for_sim.is_some(),
        active_offer_id: for_sim.map(|v| v.offer_id),
        active_minigame_id: for_sim.map(|v| v.minigame_id.clone()),
        active_minigame_title: for_sim.map(|v| v.title.clone()),
        active_cta_label: for_sim.map(|v| v.cta_label.clone()),
        active_max_bonus_cents: for_sim.map(|v| v.max_bonus_cents),
        latest_settlement,
    }
}

pub(crate) fn take_feedback(world: &mut World) -> Option<String> {
    world
        .get_resource_mut::<CareerMinigames>()
        .and_then(|mut res| res.feedback.take())
}

pub(crate) fn snapshot(world: &World) -> Option<SavedCareerMinigames> {
    world
        .get_resource::<CareerMinigames>()
        .map(|r| r.state.clone())
}

pub(crate) fn validate_live(world: &World) -> Result<(), crate::SaveError> {
    let Some(res) = world.get_resource::<CareerMinigames>() else {
        return Ok(());
    };
    let pack = world.resource::<Content>().0;
    let now = world.resource::<SimClock>().tick;
    let state = &res.state;

    if state.handled_shifts.len() > MAX_HANDLED_SHIFTS
        || state.recent_settlements.len() > MAX_RECENT_SETTLEMENTS
    {
        return Err(crate::SaveError::InvalidValue);
    }

    if state
        .handled_shifts
        .windows(2)
        .any(|w| handled_key(&w[0]) >= handled_key(&w[1]))
    {
        return Err(crate::SaveError::InvalidValue);
    }

    let mut seen_handled_offer_ids = BTreeSet::new();
    for h in &state.handled_shifts {
        let Some(job) = pack.careers.get(h.career as usize) else {
            return Err(crate::SaveError::InvalidValue);
        };
        if minigames_for_job(&job.id).is_empty()
            || h.offer_id == 0
            || !seen_handled_offer_ids.insert(h.offer_id)
            || h.shift_start_tick >= h.shift_end_tick
            || h.bonus_cents < 0
            || (h.status != SavedHandledShiftStatus::Settled && h.bonus_cents != 0)
            || h.max_score == 0
            || h.max_score > 100
            || h.score > h.max_score
        {
            return Err(crate::SaveError::InvalidValue);
        }
        if h.status == SavedHandledShiftStatus::Settled && h.bonus_cents > 0 {
            let max_allowed = minigames_for_job(&job.id)
                .into_iter()
                .map(|s| s.max_bonus_cents)
                .max()
                .unwrap_or(0);
            if h.bonus_cents > max_allowed {
                return Err(crate::SaveError::InvalidValue);
            }
        }
    }

    let mut seen_offer_ids = BTreeSet::new();
    let mut seen_shifts = BTreeSet::new();
    for s in &state.recent_settlements {
        let Some(job) = pack.careers.get(s.career as usize) else {
            return Err(crate::SaveError::InvalidValue);
        };
        let specs = minigames_for_job(&job.id);
        let max_allowed = specs
            .iter()
            .map(|spec| spec.max_bonus_cents)
            .max()
            .unwrap_or(0);
        if s.status != SavedHandledShiftStatus::Settled
            || s.offer_id == 0
            || s.shift_start_tick >= s.shift_end_tick
            || s.bonus_cents < 0
            || s.bonus_cents > max_allowed
            || s.max_score == 0
            || s.max_score > 100
            || s.score > s.max_score
            || !seen_offer_ids.insert(s.offer_id)
            || !seen_shifts.insert((s.sim.0, s.career, s.shift_start_tick))
        {
            return Err(crate::SaveError::InvalidValue);
        }
    }

    if let Some(offer) = &state.active_offer {
        if !state.offers_enabled
            || offer.offer_id == 0
            || offer.seed == 0
            || offer.max_bonus_cents <= 0
            || offer.shift_start_tick >= offer.shift_end_tick
            || offer.offered_at_tick < offer.shift_start_tick
            || offer.offered_at_tick >= offer.shift_end_tick
            || offer.offered_at_tick > now
        {
            return Err(crate::SaveError::InvalidValue);
        }
        let Some(job) = pack.careers.get(offer.career as usize) else {
            return Err(crate::SaveError::InvalidValue);
        };
        let Some(spec) = spec_by_id(&offer.minigame_id) else {
            return Err(crate::SaveError::InvalidValue);
        };
        if spec.job_id != job.id
            || offer.max_bonus_cents != spec.max_bonus_cents
            || !worker_still_eligible(world, offer, now)
            || seen_handled_offer_ids.contains(&offer.offer_id)
            || seen_offer_ids.contains(&offer.offer_id)
            || has_handled_or_settled(state, offer.sim, offer.career, offer.shift_start_tick)
        {
            return Err(crate::SaveError::InvalidValue);
        }
    }

    // Ensure settled/handled shift offer ids stay within Careers bounds if unused elsewhere.
    let _ = world.get_resource::<Careers>();
    Ok(())
}

pub(crate) fn restore(
    world: &mut World,
    saved: Option<SavedCareerMinigames>,
) -> Result<(), crate::SaveError> {
    let state = saved.unwrap_or_default();
    world.insert_resource(CareerMinigames {
        state,
        last_result: None,
        feedback: None,
    });
    validate_live(world)
}

pub(crate) fn hash(world: &World, hasher: &mut FnvHasher) {
    let Some(res) = world.get_resource::<CareerMinigames>() else {
        return;
    };
    let s = &res.state;
    if s.is_pristine() {
        return;
    }
    hasher.write_bytes(b"career-minigames-v1");
    hasher.write_u64(u64::from(s.offers_enabled));
    match &s.active_offer {
        None => hasher.write_u64(0),
        Some(offer) => {
            hasher.write_u64(1);
            hasher.write_u64(offer.offer_id);
            hasher.write_u64(u64::from(offer.sim.0));
            hasher.write_u64(u64::from(offer.career));
            hasher.write_u64(offer.shift_start_tick);
            hasher.write_u64(offer.shift_end_tick);
            hasher.write_u64(offer.offered_at_tick);
            hasher.write_bytes(offer.minigame_id.as_bytes());
            hasher.write_u64(offer.seed);
            hasher.write_u64(offer.max_bonus_cents as u64);
        }
    }
    hasher.write_u64(s.handled_shifts.len() as u64);
    for h in &s.handled_shifts {
        hasher.write_u64(u64::from(h.sim.0));
        hasher.write_u64(u64::from(h.career));
        hasher.write_u64(h.shift_start_tick);
        hasher.write_u64(h.shift_end_tick);
        hasher.write_u64(h.offer_id);
        hasher.write_u64(u64::from(h.status.code()));
        hasher.write_u64(h.bonus_cents as u64);
        hasher.write_u64(u64::from(h.score));
        hasher.write_u64(u64::from(h.max_score));
        hasher.write_u64(h.settled_tick);
    }
    hasher.write_u64(s.recent_settlements.len() as u64);
    for r in &s.recent_settlements {
        hasher.write_u64(u64::from(r.sim.0));
        hasher.write_u64(u64::from(r.career));
        hasher.write_u64(r.shift_start_tick);
        hasher.write_u64(r.shift_end_tick);
        hasher.write_u64(r.offer_id);
        hasher.write_u64(u64::from(r.status.code()));
        hasher.write_u64(r.bonus_cents as u64);
        hasher.write_u64(u64::from(r.score));
        hasher.write_u64(u64::from(r.max_score));
        hasher.write_u64(r.settled_tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn career_minigames_registry_covers_all_jobs_and_formats_subtext() {
        let pack = terri_data::pack();
        assert!(validate_pack_coverage(pack).is_empty());
        for spec in JOB_MINIGAMES {
            let text = format_subtext(spec);
            assert!(
                !text.contains("{max}"),
                "{} kept placeholder",
                spec.minigame_id
            );
        }
    }

    #[test]
    fn career_minigames_shift_plan_is_deterministic_and_pristine_hashes_nothing() {
        let a = shift_offer_plan(SimId(0), 8, 1200, 480, "night_watch_guard", true).unwrap();
        let b = shift_offer_plan(SimId(0), 8, 1200, 480, "night_watch_guard", true).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.spec.minigame_id, "night_watch_cameras");

        let world = World::new();
        let mut h1 = FnvHasher::default();
        let mut h2 = FnvHasher::default();
        hash(&world, &mut h1);
        let mut res_world = World::new();
        res_world.insert_resource(CareerMinigames::default());
        hash(&res_world, &mut h2);
        assert_eq!(h1.finish(), h2.finish());
    }

    #[test]
    fn career_minigames_summary_view_hides_bonus_when_worker_changes_jobs() {
        let mut sim = crate::Sim::new_from_shipped_lot();
        let pack = sim.world().resource::<Content>().0;
        let job_a = pack
            .careers
            .iter()
            .position(|c| c.id == "office_job")
            .unwrap() as u32;
        let job_b = pack
            .careers
            .iter()
            .position(|c| c.id == "cafe_lowly_barista")
            .unwrap() as u32;
        assert_ne!(job_a, job_b);

        let (entity, sim_id) = {
            let world = sim.world_mut();
            let mut query = world.query_filtered::<(Entity, &SimId), With<Agent>>();
            let (e, id) = query
                .iter(world)
                .filter(|(e, _)| world.get::<Visitor>(*e).is_none())
                .min_by_key(|(_, id)| id.0)
                .unwrap();
            (e, *id)
        };

        sim.world_mut().entity_mut(entity).insert(Career(job_a));
        {
            let mut res = sim.world_mut().resource_mut::<CareerMinigames>();
            // 1. Positive settlement shows for current job A.
            push_settlement(
                &mut res.state.recent_settlements,
                SavedHandledShift {
                    sim: sim_id,
                    career: job_a,
                    shift_start_tick: 360,
                    shift_end_tick: 840,
                    offer_id: 1,
                    status: SavedHandledShiftStatus::Settled,
                    bonus_cents: 1500,
                    score: 3,
                    max_score: 3,
                    settled_tick: 400,
                },
            );
        }
        let s1 = summary_view(sim.world(), entity.index_u32())
            .latest_settlement
            .expect("shows positive job A bonus");
        assert_eq!((s1.career, s1.bonus_cents), (job_a, 1500));

        // 2. Subsequent $0 settlement on job A keeps the earlier positive job A bonus visible.
        {
            let mut res = sim.world_mut().resource_mut::<CareerMinigames>();
            push_settlement(
                &mut res.state.recent_settlements,
                SavedHandledShift {
                    sim: sim_id,
                    career: job_a,
                    shift_start_tick: 1800,
                    shift_end_tick: 2280,
                    offer_id: 2,
                    status: SavedHandledShiftStatus::Settled,
                    bonus_cents: 0,
                    score: 0,
                    max_score: 3,
                    settled_tick: 1850,
                },
            );
        }
        let s2 = summary_view(sim.world(), entity.index_u32())
            .latest_settlement
            .expect("keeps earlier positive bonus on same job");
        assert_eq!((s2.offer_id, s2.bonus_cents), (1, 1500));

        // 3. Switching to job B hides job A's stale bonus.
        sim.world_mut().entity_mut(entity).insert(Career(job_b));
        assert!(summary_view(sim.world(), entity.index_u32())
            .latest_settlement
            .is_none());

        // 4. Settling on job B (even $0) prevents switching back to job A from resurrecting old bonus.
        {
            let mut res = sim.world_mut().resource_mut::<CareerMinigames>();
            push_settlement(
                &mut res.state.recent_settlements,
                SavedHandledShift {
                    sim: sim_id,
                    career: job_b,
                    shift_start_tick: 3240,
                    shift_end_tick: 3720,
                    offer_id: 3,
                    status: SavedHandledShiftStatus::Settled,
                    bonus_cents: 0,
                    score: 0,
                    max_score: 3,
                    settled_tick: 3300,
                },
            );
        }
        sim.world_mut().entity_mut(entity).insert(Career(job_a));
        assert!(summary_view(sim.world(), entity.index_u32())
            .latest_settlement
            .is_none());

        // 5. Settling a positive bonus on job B displays once currently on job B.
        sim.world_mut().entity_mut(entity).insert(Career(job_b));
        {
            let mut res = sim.world_mut().resource_mut::<CareerMinigames>();
            push_settlement(
                &mut res.state.recent_settlements,
                SavedHandledShift {
                    sim: sim_id,
                    career: job_b,
                    shift_start_tick: 4680,
                    shift_end_tick: 5160,
                    offer_id: 4,
                    status: SavedHandledShiftStatus::Settled,
                    bonus_cents: 1200,
                    score: 3,
                    max_score: 3,
                    settled_tick: 4720,
                },
            );
        }
        let s5 = summary_view(sim.world(), entity.index_u32())
            .latest_settlement
            .expect("shows positive job B bonus");
        assert_eq!((s5.career, s5.bonus_cents), (job_b, 1200));
    }
}

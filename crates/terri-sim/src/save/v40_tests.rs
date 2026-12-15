//! Verification and schema V40 round-trip tests for issue #396
//! (persistent neighborhoods, visitor isolation, get-togethers, and save restore).

use crate::card_games::CardDeclineReason;
use crate::{edit::living_resident, household::household_size, neighborhood::Neighborhood, Sim};
use terri_core::card_games::{SavedCheatDistrust, SavedCheatMethod};
use terri_core::neighborhood::{
    gathering_food_cost_cents, GatheringDeclineReason, GatheringGuestStatus, GatheringPhase,
    PersonLocation, NEIGHBORHOOD_SEED, NEIGHBOR_SIM_ID_BASE,
};
use terri_core::{Agent, CommandQueue, Funds, Reserved, SimClock, SimCommand, SimId, Socialising};

fn resident_entities(sim: &Sim) -> Vec<(SimId, terri_core::Entity)> {
    let mut rows: Vec<_> = sim
        .world()
        .try_query_filtered::<(terri_core::Entity, &SimId), (
            bevy_ecs::prelude::With<Agent>,
            bevy_ecs::prelude::Without<terri_core::Visitor>,
        )>()
        .unwrap()
        .iter(sim.world())
        .map(|(e, id)| (*id, e))
        .collect();
    rows.sort_unstable_by_key(|(id, _)| id.0);
    rows
}

fn dining_table_index(sim: &Sim) -> u32 {
    sim.world()
        .try_query_filtered::<terri_core::Entity, bevy_ecs::prelude::With<terri_core::SmartObject>>(
        )
        .unwrap()
        .iter(sim.world())
        .find(|e| crate::dining::table_role(sim.world(), *e))
        .expect("shipped dining table")
        .index_u32()
}

fn seed_cheat_distrust(sim: &mut Sim, witness_id: u32, cheater_sim: SimId) {
    crate::neighborhood::ensure_initialized(sim.world_mut());
    {
        let mut hood = sim.world_mut().resource_mut::<Neighborhood>();
        if let Some(n) = hood
            .state
            .neighbors
            .iter_mut()
            .find(|n| n.sim.0 == witness_id)
        {
            crate::neighborhood::generator::set_feeling(&mut n.relationships, cheater_sim.0, -0.45);
        }
    }
    sim.world_mut()
        .get_resource_or_insert_with(crate::card_games::CardGames::default)
        .state
        .distrust
        .push(SavedCheatDistrust {
            witness: SimId(witness_id),
            cheater: cheater_sim,
            incident_tick: 12,
            session_id: 9,
            method: SavedCheatMethod::MarkedCard,
        });
}

#[test]
fn invite_conflicts_distrust_plus_one_and_single_upfront_cost() {
    let mut sim = Sim::new_from_shipped_lot();
    let res = resident_entities(&sim);
    let cheater_entity = res[1].1.index_u32(); // Bill
    let cheater_res = res[1].0;
    let innocent_entity = res[2].1.index_u32(); // Casey
    let mara_id = NEIGHBOR_SIM_ID_BASE; // 10_000
    let elena_id = NEIGHBOR_SIM_ID_BASE + 1; // 10_001
    let sam_id = NEIGHBOR_SIM_ID_BASE + 2; // 10_002 (sibling plus-one)
    let devon_id = NEIGHBOR_SIM_ID_BASE + 3; // 10_003 (late shift conflict)
    let priya_id = NEIGHBOR_SIM_ID_BASE + 4; // 10_004

    // Seed card-game cheating distrust and lowered feeling from an earlier game against Bill.
    seed_cheat_distrust(&mut sim, mara_id, cheater_res);

    // When Bill hosts at 19:00, Mara flags distrust_refusal and Devon flags work_conflict.
    let bill_planner = sim
        .gathering_planner(cheater_entity, 19)
        .expect("planner renders on shipped lot");
    assert!(
        bill_planner
            .neighbors
            .iter()
            .find(|n| n.sim_id == mara_id)
            .unwrap()
            .distrust_refusal
    );
    assert!(
        bill_planner
            .neighbors
            .iter()
            .find(|n| n.sim_id == devon_id)
            .unwrap()
            .work_conflict
    );
    let elena_row = bill_planner
        .neighbors
        .iter()
        .find(|n| n.sim_id == elena_id)
        .unwrap();
    assert_eq!(elena_row.plus_one_sim_id, Some(sam_id));

    // When Casey hosts instead, Mara accepts dinner without distrust refusal.
    let casey_planner = sim
        .gathering_planner(innocent_entity, 19)
        .expect("casey planner");
    assert!(
        !casey_planner
            .neighbors
            .iter()
            .find(|n| n.sim_id == mara_id)
            .unwrap()
            .distrust_refusal
    );

    let funds_before = sim.world().resource::<Funds>().0;
    // Invite with Bill hosting: Mara declines (cheat distrust), Devon declines (work shift at 19),
    // Elena + Sam plus-one + Priya attend (3 attending + 3 residents = 6 diners = $54).
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: cheater_entity,
            start_hour: 19,
            guest_sim_ids: vec![mara_id, elena_id, devon_id, priya_id],
            include_plus_ones: vec![sam_id],
        });
    sim.flush_commands();

    let view = sim.active_gathering().expect("gathering scheduled");
    assert_eq!(view.food_cost_cents, gathering_food_cost_cents(6));
    assert_eq!(
        sim.world().resource::<Funds>().0,
        funds_before - gathering_food_cost_cents(6),
        "food prep cost deducted once upfront"
    );
    assert_eq!(
        view.guests
            .iter()
            .find(|g| g.sim_id == mara_id)
            .unwrap()
            .decline_reason,
        GatheringDeclineReason::CardCheatDistrust
    );
    assert_eq!(
        view.guests
            .iter()
            .find(|g| g.sim_id == devon_id)
            .unwrap()
            .decline_reason,
        GatheringDeclineReason::WorkShiftConflict
    );
    assert_eq!(
        view.guests
            .iter()
            .find(|g| g.sim_id == sam_id)
            .unwrap()
            .plus_one_of,
        Some(elena_id)
    );
}

#[test]
fn innocent_host_invites_witness_who_still_refuses_cards_with_cheater() {
    let mut sim = Sim::new_from_shipped_lot();
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 18) / 24;
    crate::neighborhood::ensure_initialized(sim.world_mut());

    let res = resident_entities(&sim);
    let bill_id = res[1].0;
    let bill_entity = res[1].1.index_u32();
    let casey_entity = res[2].1.index_u32();
    let mara_id = NEIGHBOR_SIM_ID_BASE;

    seed_cheat_distrust(&mut sim, mara_id, bill_id);

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: casey_entity,
            start_hour: 18,
            guest_sim_ids: vec![mara_id],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..16 {
        sim.tick();
    }

    let active = sim.active_gathering().expect("dinner active");
    assert_eq!(active.guests[0].status, GatheringGuestStatus::OnLot);

    let table = dining_table_index(&sim);
    let setup = sim
        .card_game_setup(bill_entity, table)
        .expect("bill can inspect table setup");
    let mara_companion = setup
        .companions
        .iter()
        .find(|c| c.sim_id == mara_id)
        .expect("visiting Mara appears at card table");
    assert!(!mara_companion.available);
    assert_eq!(
        mara_companion.reason,
        Some(CardDeclineReason::RefusedCheat {
            witness: mara_id,
            cheater: bill_id.0,
            method: SavedCheatMethod::MarkedCard,
        })
    );
}

#[test]
fn gathering_lifecycle_introduces_serves_five_at_four_chairs_isolates_visitors_and_roundtrips_v40()
{
    let mut sim = Sim::new_from_shipped_lot();
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 18) / 24;
    crate::neighborhood::ensure_initialized(sim.world_mut());

    let res = resident_entities(&sim);
    let host_entity = res[2].1.index_u32(); // Casey
    let bill_sim = res[1].0; // Bill
    let mara_id = NEIGHBOR_SIM_ID_BASE;
    let elena_id = NEIGHBOR_SIM_ID_BASE + 1;
    let sam_id = NEIGHBOR_SIM_ID_BASE + 2;
    let priya_id = NEIGHBOR_SIM_ID_BASE + 4;

    // Schedule starting at 18:00 (off-shift for Mara, Elena, Sam, Priya): 4 guests + 3 residents = 7 people > 4 table chairs!
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host_entity,
            start_hour: 18,
            guest_sim_ids: vec![mara_id, elena_id, priya_id],
            include_plus_ones: vec![sam_id],
        });
    sim.flush_commands();

    // Advance enough ticks for all attending guests (4) to promote and habits to trigger.
    for _ in 0..48 {
        sim.tick();
    }

    let active = sim.active_gathering().expect("active gathering");
    assert!(
        active
            .guests
            .iter()
            .filter(|g| g.status == GatheringGuestStatus::OnLot)
            .count()
            >= 3
    );

    // Visitors remain isolated from resident-only APIs and household size.
    assert_eq!(household_size(sim.world()), 3);
    for guest in &active.guests {
        if let Some(entity_idx) = guest.entity {
            assert!(sim.is_visitor(entity_idx));
            assert!(living_resident(sim.world(), guest.sim_id).is_none());
            assert!(sim.bed_places_of(entity_idx).is_none());
        }
    }

    // Introduce Elena (unmet by Bill) through Casey.
    let elena_before = crate::neighborhood::feeling_between(sim.world(), bill_sim, SimId(elena_id));
    assert!(!crate::neighborhood::have_met(
        sim.world(),
        bill_sim,
        SimId(elena_id)
    ));
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::IntroduceGatheringGuest {
            actor: host_entity,
            guest_sim_id: elena_id,
            target_sim_id: bill_sim.0,
        });
    sim.flush_commands();
    assert!(crate::neighborhood::have_met(
        sim.world(),
        bill_sim,
        SimId(elena_id)
    ));
    let elena_after = crate::neighborhood::feeling_between(sim.world(), bill_sim, SimId(elena_id));
    assert!(elena_after > elena_before);

    // Call dinner with 6+ people present on lot (more than 4 dining chairs).
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner { actor: host_entity });
    sim.flush_commands();

    let after_dinner = sim.active_gathering().expect("still live");
    assert_eq!(after_dinner.phase, GatheringPhase::DinnerCalled);
    assert!(after_dinner.dinners_served >= 5);
    assert!(after_dinner.extra_dinners_served >= 1);

    // Mid-gathering V40 save/load roundtrip preserves exact world_hash & replay divergence = 0.
    let mid_snap = sim
        .try_save_snapshot_v40()
        .expect("saves V40 mid-gathering");
    let mut branch = Sim::new_from_shipped_lot();
    branch
        .load_snapshot_v40(mid_snap.clone())
        .expect("loads V40 cleanly");
    assert_eq!(branch.world_hash(), sim.world_hash());

    for _ in 0..20 {
        sim.tick();
        branch.tick();
    }
    assert_eq!(sim.world_hash(), branch.world_hash());

    // End gathering cleanly and walk until visitors demote.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndGathering { cancel: false });
    sim.flush_commands();
    for _ in 0..60 {
        sim.tick();
    }

    assert!(sim.active_gathering().is_none());
    assert!(crate::neighborhood::present_sim_entity(sim.world(), SimId(mara_id)).is_none());
    let hood_after = &sim.world().resource::<Neighborhood>().state;
    assert!(!matches!(
        hood_after.neighbors[0].location,
        PersonLocation::VisitingLot { .. }
    ));
    assert!(
        hood_after.neighbors[0].habits[0].triggered_count >= 1,
        "Mara's coaster habit triggered and persisted for repeat visits"
    );
}

#[test]
fn corrupt_v40_payloads_are_rejected_atomically() {
    let mut sim = Sim::new_from_shipped_lot();
    let res = resident_entities(&sim);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: res[0].1.index_u32(),
            start_hour: 0,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..5 {
        sim.tick();
    }
    let valid = sim.try_save_snapshot_v40().expect("saves valid V40");

    // 1. Visitor holding non-existent entity index rejected.
    let mut bad_visitor = valid.clone();
    bad_visitor.visitors.push(99_999);
    assert!(sim.load_snapshot_v40(bad_visitor).is_err());

    // 2. Duplicate met_sims entry rejected.
    let mut bad_met = valid.clone();
    bad_met.met_sims = vec![(0, vec![10_000, 10_000])];
    assert!(sim.load_snapshot_v40(bad_met).is_err());

    // 3. Resident with a queued card/gathering mix preserves queue order across V40 reload.
    let mut q_sim = Sim::new_from_shipped_lot();
    let mut q = q_sim.world_mut().resource_mut::<CommandQueue>();
    q.push(SimCommand::SetCommonIllness { enabled: false });
    q.push(SimCommand::ScheduleGathering {
        host: res[0].1.index_u32(),
        start_hour: 19,
        guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
        include_plus_ones: vec![],
    });
    q.push(SimCommand::EndGathering { cancel: true });
    let q_snap = q_sim.try_save_snapshot_v40().expect("saves queued V40");
    let mut q_reloaded = Sim::new_from_shipped_lot();
    q_reloaded
        .load_snapshot_v40(q_snap.clone())
        .expect("restores queue order");
    assert_eq!(q_reloaded.save_snapshot_v40(), q_snap);
}

#[test]
fn guest_with_upcoming_shift_leaves_mid_conversation_without_stuck_links() {
    let mut sim = Sim::new_from_shipped_lot();
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );
    // Place the world at 09:00 so Devon's late shift (12:00 to 20:00) starts 3 hours later.
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 9) / 24;
    crate::neighborhood::ensure_initialized(sim.world_mut());

    let res = resident_entities(&sim);
    let casey_entity = res[2].1;
    let casey_idx = casey_entity.index_u32();
    let devon_id = NEIGHBOR_SIM_ID_BASE + 3;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: casey_idx,
            start_hour: 9,
            guest_sim_ids: vec![devon_id],
            include_plus_ones: vec![],
        });
    sim.flush_commands();

    for _ in 0..16 {
        sim.tick();
    }
    let devon_entity = crate::neighborhood::present_sim_entity(sim.world(), SimId(devon_id))
        .expect("Devon arrived before shift");

    // Clear any prior autonomous activity on Casey and Devon, then pair them in conversation.
    crate::neighborhood::clear_social_and_target_links(sim.world_mut(), casey_entity);
    crate::neighborhood::clear_social_and_target_links(sim.world_mut(), devon_entity);
    sim.world_mut()
        .entity_mut(casey_entity)
        .insert(Socialising {
            interaction: 0,
            partner: devon_entity,
            remaining_ticks: 24,
        });
    sim.world_mut().entity_mut(devon_entity).insert(Reserved);

    // Jump to Devon's 12:00 shift boundary so Devon must excuse himself mid-chat.
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 12) / 24 + 2;
    sim.tick();

    assert!(
        sim.world().get::<Socialising>(casey_entity).is_none(),
        "resident's Socialising link must clear cleanly when guest starts leaving"
    );
    assert!(
        sim.world().get::<Reserved>(casey_entity).is_none(),
        "resident must not remain Reserved by a departing guest"
    );
    assert!(sim.world().get::<Reserved>(devon_entity).is_none());

    for _ in 0..60 {
        sim.tick();
    }
    assert!(crate::neighborhood::present_sim_entity(sim.world(), SimId(devon_id)).is_none());
    let hood = &sim.world().resource::<Neighborhood>().state;
    assert!(matches!(
        hood.neighbors[3].location,
        PersonLocation::AtWork { .. }
    ));
}

#[test]
fn cancel_planned_gathering_before_arrival_clears_active_state() {
    let mut sim = Sim::new_from_shipped_lot();
    let res = resident_entities(&sim);
    let initial_funds = sim.world().resource::<Funds>().0;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: res[2].1.index_u32(),
            start_hour: 19,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();

    let planned = sim.active_gathering().expect("planned gathering exists");
    assert_eq!(planned.phase, GatheringPhase::Planned);
    assert_eq!(
        sim.world().resource::<Funds>().0,
        initial_funds - planned.food_cost_cents
    );

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndGathering { cancel: true });
    sim.flush_commands();

    assert!(sim.active_gathering().is_none());
    assert_eq!(sim.world().resource::<Funds>().0, initial_funds);
    assert!(
        crate::neighborhood::present_sim_entity(sim.world(), SimId(NEIGHBOR_SIM_ID_BASE)).is_none()
    );

    // Ending an already-active gathering with arrivals keeps the spent food cost.
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 19) / 24;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: res[2].1.index_u32(),
            start_hour: 19,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..8 {
        sim.tick();
    }
    let spent_funds = sim.world().resource::<Funds>().0;
    assert!(spent_funds < initial_funds);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndGathering { cancel: false });
    sim.flush_commands();
    assert_eq!(sim.world().resource::<Funds>().0, spent_funds);
}

#[test]
fn overnight_v40_save_load_preserves_hash_without_story_replay() {
    let mut sim = Sim::new_from_shipped_lot();
    let res = resident_entities(&sim);
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: res[2].1.index_u32(),
            start_hour: 0,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE + 1],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..12 {
        sim.tick();
    }

    // Advance straight across midnight to test V40 save/load continuity across days.
    sim.world_mut().resource_mut::<SimClock>().tick = day_ticks - 2;
    for _ in 0..6 {
        sim.tick();
    }
    let story_hour_before = sim.world().resource::<Neighborhood>().state.last_story_hour;
    let snap = sim.try_save_snapshot_v40().expect("saves overnight V40");

    let mut branch = Sim::new_from_shipped_lot();
    branch
        .load_snapshot_v40(snap)
        .expect("loads overnight V40 cleanly");
    assert_eq!(
        branch
            .world()
            .resource::<Neighborhood>()
            .state
            .last_story_hour,
        story_hour_before
    );
    assert_eq!(sim.world_hash(), branch.world_hash());

    for _ in 0..24 {
        sim.tick();
        branch.tick();
    }
    assert_eq!(sim.world_hash(), branch.world_hash());
}

#[test]
fn repeat_visit_remembers_introductions_and_advances_habit_callbacks() {
    let mut sim = Sim::new_from_shipped_lot();
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 18) / 24;
    crate::neighborhood::ensure_initialized(sim.world_mut());

    let res = resident_entities(&sim);
    let casey_entity = res[2].1.index_u32();
    let bill_sim = res[1].0;
    let mara_id = NEIGHBOR_SIM_ID_BASE;
    let elena_id = NEIGHBOR_SIM_ID_BASE + 1;

    // Visit 1: invite Mara and Elena at 18:00, introduce Elena to Bill, and wrap up after Mara's habit triggers.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: casey_entity,
            start_hour: 18,
            guest_sim_ids: vec![mara_id, elena_id],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..36 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::IntroduceGatheringGuest {
            actor: casey_entity,
            guest_sim_id: elena_id,
            target_sim_id: bill_sim.0,
        });
    sim.flush_commands();

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndGathering { cancel: false });
    sim.flush_commands();
    for _ in 0..60 {
        sim.tick();
    }
    assert!(sim.active_gathering().is_none());
    let first_count =
        sim.world().resource::<Neighborhood>().state.neighbors[0].habits[0].triggered_count;
    assert_eq!(first_count, 1);

    // Visit 2: Elena should no longer list Bill as unmet, and Mara's habit repeats with callback count >= 2.
    let now_hour = u32::from(
        crate::neighborhood::minute_of_day(sim.world(), sim.world().resource::<SimClock>().tick)
            / 60,
    );
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: casey_entity,
            start_hour: now_hour,
            guest_sim_ids: vec![mara_id, elena_id],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..36 {
        sim.tick();
    }

    let visit2 = sim.active_gathering().expect("second visit active");
    let elena_view = visit2
        .guests
        .iter()
        .find(|g| g.sim_id == elena_id)
        .expect("Elena attending visit 2");
    assert!(
        !elena_view
            .unmet_residents
            .iter()
            .any(|(id, _)| *id == bill_sim.0),
        "saved introduction to Bill must persist on repeat visit"
    );
    assert!(
        sim.world().resource::<Neighborhood>().state.neighbors[0].habits[0].triggered_count >= 2,
        "Mara's habit counter should advance on repeat visit"
    );
}

#[test]
fn seeded_cast_is_repeatable_and_distinct_across_seeds() {
    let mut world_a1 = Sim::new_from_shipped_lot();
    let mut world_a2 = Sim::new_from_shipped_lot();
    let mut world_b = Sim::new_from_shipped_lot();
    let pack = terri_data::pack();

    let hood_a1 = crate::neighborhood::generator::generate_initial(
        world_a1.world_mut(),
        pack,
        NEIGHBORHOOD_SEED,
        0,
    );
    let hood_a2 = crate::neighborhood::generator::generate_initial(
        world_a2.world_mut(),
        pack,
        NEIGHBORHOOD_SEED,
        0,
    );
    let hood_b = crate::neighborhood::generator::generate_initial(
        world_b.world_mut(),
        pack,
        NEIGHBORHOOD_SEED ^ 0x55AA_55AA_1234,
        0,
    );

    assert_eq!(hood_a1, hood_a2);
    let names_a: Vec<&str> = hood_a1.neighbors.iter().map(|n| n.name.as_str()).collect();
    let names_b: Vec<&str> = hood_b.neighbors.iter().map(|n| n.name.as_str()).collect();
    assert_ne!(names_a, names_b);
}

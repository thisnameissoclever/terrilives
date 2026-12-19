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

    // Pre-dinner V40 backward roundtrip preserves exact world_hash & replay divergence = 0.
    let v40_snap = sim
        .try_save_snapshot_v40()
        .expect("saves V40 mid-gathering");
    let mut v40_branch = Sim::new_from_shipped_lot();
    v40_branch
        .load_snapshot_v40(v40_snap)
        .expect("loads V40 cleanly");
    assert_eq!(v40_branch.world_hash(), sim.world_hash());

    // Call dinner with 6+ people present on lot: chairs and dirty dishes never cap guests.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner { actor: host_entity });
    sim.flush_commands();

    let after_dinner = sim.active_gathering().expect("still live");
    assert_eq!(after_dinner.phase, GatheringPhase::DinnerCalled);
    assert!(after_dinner.dinners_served >= 5);
    assert_eq!(after_dinner.extra_dinners_served, 0);

    // Mid-dinner V42 save/load roundtrip preserves exact world_hash & replay divergence = 0.
    let mid_snap = sim.try_save_snapshot_v42().expect("saves V42 mid-dinner");
    let mut branch = Sim::new_from_shipped_lot();
    branch
        .load_snapshot_v42(mid_snap.clone())
        .expect("loads V42 cleanly");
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
    let world_a1 = Sim::new_from_shipped_lot();
    let world_a2 = Sim::new_from_shipped_lot();
    let world_b = Sim::new_from_shipped_lot();
    let pack = terri_data::pack();
    let ids_a1: Vec<u32> = resident_entities(&world_a1)
        .into_iter()
        .map(|(id, _)| id.0)
        .collect();
    let ids_a2: Vec<u32> = resident_entities(&world_a2)
        .into_iter()
        .map(|(id, _)| id.0)
        .collect();
    let ids_b: Vec<u32> = resident_entities(&world_b)
        .into_iter()
        .map(|(id, _)| id.0)
        .collect();

    let hood_a1 =
        crate::neighborhood::generator::generate_initial(&ids_a1, pack, NEIGHBORHOOD_SEED, 0);
    let hood_a2 =
        crate::neighborhood::generator::generate_initial(&ids_a2, pack, NEIGHBORHOOD_SEED, 0);
    let hood_b = crate::neighborhood::generator::generate_initial(
        &ids_b,
        pack,
        NEIGHBORHOOD_SEED ^ 0x55AA_55AA_1234,
        0,
    );

    assert_eq!(hood_a1, hood_a2);
    let names_a: Vec<&str> = hood_a1.neighbors.iter().map(|n| n.name.as_str()).collect();
    let names_b: Vec<&str> = hood_b.neighbors.iter().map(|n| n.name.as_str()).collect();
    assert_ne!(names_a, names_b);
}

#[test]
fn departing_visitor_clears_transient_state_skips_illness_and_roundtrips_v40() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::neighborhood::ensure_initialized(sim.world_mut());
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetCommonIllness { enabled: true });
    sim.flush_commands();

    let res = resident_entities(&sim);
    let (res_sim, res_entity) = res[0];
    let visitor_sim = SimId(NEIGHBOR_SIM_ID_BASE);
    let visitor_entity = crate::neighborhood::promote_to_active_lot(sim.world_mut(), visitor_sim)
        .expect("visitor promoted");

    // Step straight across illness.roll_minute with visitor present on lot.
    let pack = sim.world().resource::<crate::Content>().0;
    let day_ticks = u64::from(pack.tuning.day_ticks.max(1));
    let target_tick = (day_ticks * 2) + u64::from(pack.illness.roll_minute);
    sim.world_mut().resource_mut::<SimClock>().tick = target_tick.saturating_sub(1);
    sim.tick();
    assert!(
        sim.world()
            .resource::<crate::illness::Illnesses>()
            .get(visitor_sim)
            .is_none(),
        "visitors must not catch household illnesses on roll_minute"
    );

    // Populate TopicMemory, PresenceFade, Fights, CompanyMood, SocialConflicts, and IntentQueue.
    let cap = crate::save::MAX_LIST_ENTRIES;
    let now = sim.world().resource::<SimClock>().tick;
    sim.world_mut()
        .resource_mut::<crate::topic_memory::TopicMemory>()
        .remember(
            crate::topic_memory::Memory {
                knower: res_sim,
                other: visitor_sim,
                tag: "reading".into(),
                preference: 0.6,
                tick: now,
            },
            cap,
        );
    sim.world_mut()
        .resource_mut::<crate::presence_fade::PresenceFade>()
        .refresh(visitor_sim, 0, now, 60);
    sim.world_mut()
        .resource_mut::<crate::fights::Fights>()
        .timers
        .record(visitor_sim, now + 60);
    crate::company_mood::from_validated_rows(sim.world_mut(), vec![(res_sim, visitor_sim, 100)]);
    if let Some(mut queue) = sim
        .world_mut()
        .get_mut::<terri_core::IntentQueue>(res_entity)
    {
        queue.push(terri_core::Intent {
            cleanup: None,
            chore: None,
            object: visitor_entity,
            interaction: 0,
        });
    }

    crate::neighborhood::demote_to_story_tier(sim.world_mut(), visitor_sim);

    assert!(sim
        .world()
        .resource::<crate::placement::sale::RetiredIndices>()
        .as_slice()
        .contains(&visitor_entity.index_u32()));
    assert!(sim
        .world()
        .resource::<crate::topic_memory::TopicMemory>()
        .entries()
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::presence_fade::PresenceFade>()
        .entries()
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::fights::Fights>()
        .timers
        .entries()
        .is_empty());
    assert!(crate::company_mood::rows(sim.world()).is_empty());
    assert!(sim
        .world()
        .get::<terri_core::IntentQueue>(res_entity)
        .is_none_or(|q| !q.names(visitor_entity)));

    let snap = sim
        .try_save_snapshot_v40()
        .expect("V40 saves after visitor departure");
    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v40(snap)
        .expect("V40 loads cleanly after visitor departure");
    assert_eq!(reloaded.world_hash(), sim.world_hash());
}

#[test]
fn gathering_commands_before_earlier_schema_commands_preserve_queue_order() {
    let mut sim = Sim::new_from_shipped_lot();
    let res = resident_entities(&sim);
    let host = res[2].1.index_u32();
    let res0 = res[0].1.index_u32();
    let table = dining_table_index(&sim);

    let expected = vec![
        SimCommand::ScheduleGathering {
            host,
            start_hour: 19,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        },
        SimCommand::SetJobSearch {
            agent: res0,
            search: false,
        },
        SimCommand::AssignCareerShift {
            agent: res0,
            path: 0,
            shift: 0,
        },
        SimCommand::GoToWork { agent: res0 },
        SimCommand::SetCommonIllness { enabled: true },
        SimCommand::StartCardGame {
            host,
            table,
            guests: vec![res0],
            duration_ticks: 36,
        },
        SimCommand::EndGathering { cancel: true },
    ];
    for cmd in &expected {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(cmd.clone());
    }

    let snap = sim
        .try_save_snapshot_v40()
        .expect("saves V40 command order");
    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v40(snap)
        .expect("restores interleaved gathering and earlier schema commands");
    assert_eq!(
        reloaded.world().resource::<CommandQueue>().as_slice(),
        expected.as_slice()
    );
}

#[test]
fn uninitialized_preview_and_planner_show_per_resident_met_status() {
    let sim = Sim::new_from_shipped_lot();
    assert!(
        sim.world().get_resource::<Neighborhood>().is_none(),
        "test starts before neighborhood initialization"
    );
    let res = resident_entities(&sim);
    let bill_sim = res[1].0 .0;
    let bill_entity = res[1].1.index_u32();
    let casey_sim = res[2].0 .0;
    let casey_entity = res[2].1.index_u32();

    let casey_overview = crate::gatherings::neighborhood_overview(sim.world(), Some(casey_sim));
    assert!(
        casey_overview.neighbors.iter().all(|n| n.met_by_household),
        "Casey starts having met every seeded neighbor even before initialization"
    );
    assert!(
        casey_overview
            .neighbors
            .iter()
            .all(|n| n.feeling_with_selected != 0.0),
        "Casey starts with non-zero seeded feelings in preview"
    );

    let bill_overview = crate::gatherings::neighborhood_overview(sim.world(), Some(bill_sim));
    let bill_unmet: Vec<bool> = bill_overview
        .neighbors
        .iter()
        .map(|n| n.met_by_household)
        .collect();
    assert_eq!(bill_unmet, vec![true, false, true, true, false, false]);

    let casey_plan =
        crate::gatherings::planner_view(sim.world(), casey_entity, 19).expect("Casey planner");
    assert!(casey_plan.neighbors.iter().all(|n| n.met_household));

    let bill_plan =
        crate::gatherings::planner_view(sim.world(), bill_entity, 19).expect("Bill planner");
    let bill_plan_met: Vec<bool> = bill_plan
        .neighbors
        .iter()
        .map(|n| n.met_household)
        .collect();
    assert_eq!(bill_plan_met, vec![true, false, true, true, false, false]);
}

#[test]
fn zeroed_resident_feeling_persists_across_demote_and_repromote() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::neighborhood::ensure_initialized(sim.world_mut());
    let res = resident_entities(&sim);
    let (casey_sim, casey_entity) = res[2];
    let neighbor_sim = SimId(NEIGHBOR_SIM_ID_BASE);

    assert!(
        crate::neighborhood::feeling_between(sim.world(), casey_sim, neighbor_sim) > 0.2,
        "Casey starts warm toward Mara"
    );

    crate::neighborhood::promote_to_active_lot(sim.world_mut(), neighbor_sim).expect("promoted");
    sim.world_mut()
        .entity_mut(casey_entity)
        .get_mut::<terri_core::Relationships>()
        .unwrap()
        .set(neighbor_sim, 0.0);

    crate::neighborhood::demote_to_story_tier(sim.world_mut(), neighbor_sim);
    assert_eq!(
        crate::neighborhood::feeling_between(sim.world(), casey_sim, neighbor_sim),
        0.0,
        "zeroed feeling must not revert to off-lot seed after departure"
    );

    crate::neighborhood::promote_to_active_lot(sim.world_mut(), neighbor_sim).expect("repromoted");
    let live = sim
        .world()
        .get::<terri_core::Relationships>(casey_entity)
        .map_or(0.0, |r| r.feeling(neighbor_sim));
    assert_eq!(
        live, 0.0,
        "re-promotion must not restore overwritten initial feeling"
    );
}

#[test]
fn dinners_served_excludes_residents_currently_at_work() {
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
    let at_work_entity = res[0].1;
    sim.world_mut()
        .entity_mut(at_work_entity)
        .insert(terri_core::AtWork {
            remaining_ticks: 60,
        });

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: casey_entity,
            start_hour: 18,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE, NEIGHBOR_SIM_ID_BASE + 1],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..20 {
        sim.tick();
    }

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: casey_entity,
        });
    sim.flush_commands();

    let view = sim.active_gathering().expect("active gathering view");
    // 2 guests + 2 at-home residents (Tim is AtWork).
    assert_eq!(view.dinners_served, 4);
}

#[test]
fn exhaustion_only_decline_names_exhaustion_without_blaming_shifts_or_distrust() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::neighborhood::ensure_initialized(sim.world_mut());
    {
        let mut hood = sim.world_mut().resource_mut::<Neighborhood>();
        let neighbor = &mut hood.state.neighbors[3];
        neighbor.career = None;
        neighbor.needs[terri_core::NeedId::Energy.index()] = 10.0;
    }
    let neighbor_id = sim.world().resource::<Neighborhood>().state.neighbors[3]
        .sim
        .0;
    let host_entity = resident_entities(&sim)[2].1.index_u32();

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host_entity,
            start_hour: 18,
            guest_sim_ids: vec![neighbor_id],
            include_plus_ones: vec![],
        });
    sim.flush_commands();

    let feedback = crate::gatherings::take_feedback(sim.world_mut()).expect("feedback set");
    assert!(feedback.contains("exhaustion"), "got: {feedback}");
    assert!(!feedback.contains("work shifts"), "got: {feedback}");
    assert!(!feedback.contains("distrust"), "got: {feedback}");
}

#[test]
fn habit_visitor_walks_toward_anchor_without_modifying_furniture_layout() {
    let mut sim = Sim::new_from_shipped_lot();
    let day_ticks = u64::from(
        sim.world()
            .resource::<crate::Content>()
            .0
            .tuning
            .day_ticks
            .max(24),
    );
    sim.world_mut().resource_mut::<SimClock>().tick = (day_ticks * 12) / 24;
    crate::neighborhood::ensure_initialized(sim.world_mut());
    {
        let mut hood = sim.world_mut().resource_mut::<Neighborhood>();
        hood.state.neighbors[0].career = None;
    }

    let mut initial_objects: Vec<(u32, i32, i32)> = sim
        .world_mut()
        .query::<(
            terri_core::Entity,
            &terri_core::SmartObject,
            &terri_core::Position,
        )>()
        .iter(sim.world())
        .map(|(e, _, p)| (e.index_u32(), p.x.round() as i32, p.y.round() as i32))
        .collect();
    initial_objects.sort_unstable();

    let host_entity = resident_entities(&sim)[2].1.index_u32();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host_entity,
            start_hour: 12,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();

    let mut door_pos = None;
    let mut observed_move = false;
    for _ in 0..36 {
        sim.tick();
        if let Some(visitor) =
            crate::neighborhood::present_sim_entity(sim.world(), SimId(NEIGHBOR_SIM_ID_BASE))
        {
            let pos = sim.world().get::<terri_core::Position>(visitor).copied();
            if door_pos.is_none() {
                door_pos = pos;
            } else if let (Some(a), Some(b)) = (door_pos, pos) {
                if (a.x - b.x).abs() > 0.1 || (a.y - b.y).abs() > 0.1 {
                    observed_move = true;
                }
            }
        }
        if sim
            .active_gathering()
            .is_some_and(|v| v.guests.iter().any(|g| g.habit_acted))
        {
            break;
        }
    }

    assert!(
        observed_move,
        "habit visitor should physically walk inside the household"
    );
    let mut after_objects: Vec<(u32, i32, i32)> = sim
        .world_mut()
        .query::<(
            terri_core::Entity,
            &terri_core::SmartObject,
            &terri_core::Position,
        )>()
        .iter(sim.world())
        .map(|(e, _, p)| (e.index_u32(), p.x.round() as i32, p.y.round() as i32))
        .collect();
    after_objects.sort_unstable();
    assert_eq!(
        initial_objects, after_objects,
        "visitor habits must not modify furniture layout"
    );
}

#[test]
fn admin_reads_ignore_on_lot_visitors() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::neighborhood::ensure_initialized(sim.world_mut());
    let resident_sim = resident_entities(&sim)[0].0 .0;
    let visitor_sim = SimId(NEIGHBOR_SIM_ID_BASE);
    crate::neighborhood::promote_to_active_lot(sim.world_mut(), visitor_sim).expect("promoted");

    assert!(!crate::admin::reads::person(sim.world(), resident_sim).is_empty());
    assert!(crate::admin::reads::person(sim.world(), visitor_sim.0).is_empty());
}

#[test]
fn off_lot_decayed_resident_feeling_stays_zero_across_save_load_and_repromote() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::neighborhood::ensure_initialized(sim.world_mut());
    let res = resident_entities(&sim);
    let (casey_sim, casey_entity) = res[2];
    let neighbor_sim = SimId(NEIGHBOR_SIM_ID_BASE);

    assert!(
        crate::neighborhood::feeling_between(sim.world(), casey_sim, neighbor_sim) > 0.2,
        "Casey starts warm toward Mara before first visit"
    );

    crate::neighborhood::promote_to_active_lot(sim.world_mut(), neighbor_sim).expect("promoted");
    // Depart while Casey's relationship is still positive.
    crate::neighborhood::demote_to_story_tier(sim.world_mut(), neighbor_sim);
    assert!(crate::neighborhood::present_sim_entity(sim.world(), neighbor_sim).is_none());
    assert!(
        crate::neighborhood::feeling_between(sim.world(), casey_sim, neighbor_sim) > 0.2,
        "Positive feeling persists right after demotion"
    );

    // Simulate off-lot relationship decay reaching zero and pruning the entry.
    sim.world_mut()
        .entity_mut(casey_entity)
        .get_mut::<terri_core::Relationships>()
        .expect("Casey has Relationships after transfer")
        .decay_except(1.0, &[]);

    assert_eq!(
        crate::neighborhood::feeling_between(sim.world(), casey_sim, neighbor_sim),
        0.0,
        "Decayed off-lot entry must read as 0.0 instead of reverting to initial seed"
    );

    let snap = sim.try_save_snapshot_v40().expect("saves V40");
    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded.load_snapshot_v40(snap).expect("loads V40");
    assert_eq!(
        crate::neighborhood::feeling_between(reloaded.world(), casey_sim, neighbor_sim),
        0.0,
        "Zeroed feeling must remain 0.0 after save/load"
    );

    let reloaded_casey = living_resident(reloaded.world(), casey_sim.0).expect("Casey alive");
    crate::neighborhood::promote_to_active_lot(reloaded.world_mut(), neighbor_sim)
        .expect("repromoted");
    let live = reloaded
        .world()
        .get::<terri_core::Relationships>(reloaded_casey)
        .map_or(0.0, |r| r.feeling(neighbor_sim));
    assert_eq!(
        live, 0.0,
        "Re-promotion must not restore stale seed after off-lot decay"
    );
}

#[test]
fn introductions_skip_away_housemates_and_ignore_duplicate_commands() {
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
    let (casey_sim, casey_entity) = res[2];
    let (bill_sim, bill_entity) = res[1];

    // Second neighbor (NEIGHBOR_SIM_ID_BASE + 1) starts unmet with Bill under the seeded cast.
    let guest_sim = SimId(NEIGHBOR_SIM_ID_BASE + 1);
    {
        let mut hood = sim.world_mut().resource_mut::<Neighborhood>();
        let guest = hood
            .state
            .neighbors
            .iter_mut()
            .find(|n| n.sim == guest_sim)
            .expect("second neighbor");
        guest.career = None;
        guest.needs[terri_core::NeedId::Energy.index()] = 100.0;
    }
    assert!(
        !crate::neighborhood::have_met(sim.world(), bill_sim, guest_sim),
        "Bill should start unmet with second neighbor"
    );

    // Mark Bill AtWork before scheduling and ticking until the guest arrives.
    sim.world_mut()
        .entity_mut(bill_entity)
        .insert(terri_core::AtWork {
            remaining_ticks: 60,
        });

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: casey_entity.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![guest_sim.0],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..20 {
        sim.tick();
    }

    let view = sim.active_gathering().expect("active gathering");
    let guest_row = view
        .guests
        .iter()
        .find(|g| g.sim_id == guest_sim.0)
        .expect("guest row");
    assert_eq!(guest_row.status, GatheringGuestStatus::OnLot);
    assert!(
        guest_row
            .unmet_residents
            .iter()
            .all(|(id, _)| *id != bill_sim.0),
        "AtWork resident must not be offered in unmet_residents"
    );
    assert!(
        !crate::gatherings::introduce_from_command(
            sim.world_mut(),
            casey_entity.index_u32(),
            guest_sim.0,
            bill_sim.0,
        ),
        "Introducing guest to AtWork resident must be rejected"
    );
    assert!(
        !crate::gatherings::introduce_from_command(
            sim.world_mut(),
            bill_entity.index_u32(),
            guest_sim.0,
            casey_sim.0,
        ),
        "AtWork actor must not execute introductions"
    );

    // Switch Bill to Commuting::Outbound and verify the same rejection.
    sim.world_mut()
        .entity_mut(bill_entity)
        .remove::<terri_core::AtWork>()
        .insert(terri_core::Commuting::Outbound);
    let view_commuting = sim.active_gathering().expect("active gathering");
    let guest_row_commuting = view_commuting
        .guests
        .iter()
        .find(|g| g.sim_id == guest_sim.0)
        .expect("guest row");
    assert!(
        guest_row_commuting
            .unmet_residents
            .iter()
            .all(|(id, _)| *id != bill_sim.0),
        "Commuting resident must not be offered in unmet_residents"
    );
    assert!(
        !crate::gatherings::introduce_from_command(
            sim.world_mut(),
            casey_entity.index_u32(),
            guest_sim.0,
            bill_sim.0,
        ),
        "Introducing guest to Commuting resident must be rejected"
    );

    // Once Bill returns on-lot, introduction succeeds once and duplicate calls are idempotent.
    sim.world_mut()
        .entity_mut(bill_entity)
        .remove::<terri_core::Commuting>();
    let before_feeling = crate::neighborhood::feeling_between(sim.world(), bill_sim, guest_sim);
    let before_notes = sim
        .active_gathering()
        .expect("active gathering")
        .activity_notes
        .len();
    assert!(crate::gatherings::introduce_from_command(
        sim.world_mut(),
        casey_entity.index_u32(),
        guest_sim.0,
        bill_sim.0,
    ));
    let after_first = crate::neighborhood::feeling_between(sim.world(), bill_sim, guest_sim);
    assert!(
        (after_first - before_feeling - 0.12).abs() < 0.02,
        "First introduction adds ~0.12 opinion lift"
    );
    assert!(!crate::gatherings::introduce_from_command(
        sim.world_mut(),
        casey_entity.index_u32(),
        guest_sim.0,
        bill_sim.0,
    ));
    let after_second = crate::neighborhood::feeling_between(sim.world(), bill_sim, guest_sim);
    assert_eq!(
        after_second, after_first,
        "Duplicate introduction must not reapply opinion lift"
    );
    assert_eq!(
        sim.active_gathering()
            .expect("active gathering")
            .activity_notes
            .len(),
        before_notes + 1,
        "Duplicate introduction must not append a duplicate activity note"
    );
}

#[test]
fn departing_visitor_clears_active_interaction_and_shows_walking() {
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
    {
        let mut hood = sim.world_mut().resource_mut::<Neighborhood>();
        hood.state.neighbors[0].career = None;
    }

    let host_entity = resident_entities(&sim)[2].1.index_u32();
    let visitor_sim = SimId(NEIGHBOR_SIM_ID_BASE);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host_entity,
            start_hour: 18,
            guest_sim_ids: vec![visitor_sim.0],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..24 {
        sim.tick();
    }

    let visitor_entity =
        crate::neighborhood::present_sim_entity(sim.world(), visitor_sim).expect("on lot");
    if let Some((door_x, door_y)) = crate::lot_frame::front_door(sim.world()) {
        if let Some(mut pos) = sim
            .world_mut()
            .get_mut::<terri_core::Position>(visitor_entity)
        {
            if pos.x.round() as u32 == door_x && pos.y.round() as u32 == door_y {
                pos.x = (door_x + 2) as f32;
                pos.y = (door_y + 2) as f32;
            }
        }
    }
    sim.world_mut().entity_mut(visitor_entity).insert((
        terri_core::Eating {
            object: terri_data::ObjectDefId(0),
            interaction: 0,
            remaining_ticks: 25,
        },
        terri_core::StepWork {
            remaining_ticks: 10,
        },
        terri_core::StepWorkTotal { ticks: 20 },
        terri_core::ChainState::begin(0),
        terri_core::Restless,
    ));

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndGathering { cancel: false });
    sim.flush_commands();

    assert!(sim
        .world()
        .get::<terri_core::Eating>(visitor_entity)
        .is_none());
    assert!(sim
        .world()
        .get::<terri_core::StepWork>(visitor_entity)
        .is_none());
    assert!(sim
        .world()
        .get::<terri_core::StepWorkTotal>(visitor_entity)
        .is_none());
    assert!(sim
        .world()
        .get::<terri_core::ChainState>(visitor_entity)
        .is_none());
    assert!(sim
        .world()
        .get::<terri_core::Restless>(visitor_entity)
        .is_none());
    assert!(sim
        .world()
        .get::<terri_core::Path>(visitor_entity)
        .is_some());

    sim.sync_render_buffer_after_commands();
    let rb = sim.render_buffer();
    let row = rb
        .ids
        .iter()
        .position(|&id| id == visitor_entity.index_u32())
        .expect("visitor rendered");
    assert_eq!(
        rb.activities[row],
        crate::render_buffer::activity::WALKING,
        "Departing visitor must render as Walking instead of USING_OBJECT or SLEEPING"
    );
}

#[test]
fn tampered_v40_visitor_and_neighbor_invariants_rejected() {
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
    {
        let mut hood = sim.world_mut().resource_mut::<Neighborhood>();
        hood.state.neighbors[0].career = None;
    }
    let host_entity = resident_entities(&sim)[2].1.index_u32();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host_entity,
            start_hour: 18,
            guest_sim_ids: vec![NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..8 {
        sim.tick();
    }
    let valid = sim.try_save_snapshot_v40().expect("saves valid V40");
    assert!(!valid.visitors.is_empty());

    // (a) Selected flag on a Visitor entity must be rejected with InvalidValue.
    let mut bad_selected = valid.clone();
    let visitor_raw = bad_selected.visitors[0];
    for e in &mut bad_selected
        .editable
        .room_world_v16_mut()
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .world
        .entities
    {
        e.selected = e.index == visitor_raw;
    }
    assert_eq!(
        sim.load_snapshot_v40(bad_selected),
        Err(crate::SaveError::InvalidValue)
    );

    // (b) Visitor entity omitted from gatherings.on_lot_visitors must be rejected with InvalidValue.
    let mut bad_orphan = valid.clone();
    bad_orphan
        .gatherings
        .as_mut()
        .expect("saved gatherings")
        .on_lot_visitors
        .clear();
    assert_eq!(
        sim.load_snapshot_v40(bad_orphan),
        Err(crate::SaveError::InvalidValue)
    );

    // (c) Unsorted neighbor met_sims must be rejected with InvalidValue.
    let mut bad_unsorted = valid.clone();
    bad_unsorted
        .neighborhood
        .as_mut()
        .expect("saved neighborhood")
        .neighbors[0]
        .met_sims = vec![2, 1];
    assert_eq!(
        sim.load_snapshot_v40(bad_unsorted),
        Err(crate::SaveError::InvalidValue)
    );

    // (d) Non-empty on_lot_visitors when gatherings.active is None must be rejected.
    let mut bad_no_active = valid.clone();
    bad_no_active
        .gatherings
        .as_mut()
        .expect("saved gatherings")
        .active = None;
    assert_eq!(
        sim.load_snapshot_v40(bad_no_active),
        Err(crate::SaveError::InvalidValue)
    );

    // (e) Non-empty on_lot_visitors when active gathering is Ended must be rejected.
    let mut bad_ended = valid;
    bad_ended
        .gatherings
        .as_mut()
        .expect("saved gatherings")
        .active
        .as_mut()
        .expect("active gathering")
        .phase = GatheringPhase::Ended;
    assert_eq!(
        sim.load_snapshot_v40(bad_ended),
        Err(crate::SaveError::InvalidValue)
    );
}

#[test]
fn chore_repair_ignores_on_lot_visitors() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::neighborhood::ensure_initialized(sim.world_mut());
    crate::chores::ensure(sim.world_mut());
    let residents = resident_entities(&sim);
    let (bill_sim, _) = residents[0];
    let (casey_sim, casey_entity) = residents[2];
    let visitor_sim = SimId(NEIGHBOR_SIM_ID_BASE);
    let visitor_entity =
        crate::neighborhood::promote_to_active_lot(sim.world_mut(), visitor_sim).expect("promoted");

    let dishes_key = terri_core::chores::ChoreKey {
        kind: terri_core::chores::ChoreKind::Dishes,
        target: 0,
    };
    let table_id = dining_table_index(&sim);
    {
        let mut chores = sim
            .world_mut()
            .resource_mut::<terri_core::chores::SavedChores>();
        chores.assignments.retain(|row| row.key != dishes_key);
        chores
            .assignments
            .push(terri_core::chores::ChoreAssignment {
                key: dishes_key,
                owner: bill_sim.0,
                week: 0,
            });
        chores.assignments.sort_by_key(|row| row.key);
    }
    {
        sim.world_mut()
            .init_resource::<terri_core::save::SavedDomestic>();
        let mut domestic = sim
            .world_mut()
            .resource_mut::<terri_core::save::SavedDomestic>();
        domestic.dishes = vec![terri_core::save::SavedDishes {
            id: 1,
            surface: table_id,
            owner: visitor_sim.0,
            units: 6,
        }];
        domestic.next_dish = 2;
    }
    crate::neglect::refresh(sim.world_mut());
    let bill_scope = crate::chore_repair::obligation(sim.world(), dishes_key, bill_sim)
        .expect("bill dishes obligation");

    let visitor_feeling_before = sim
        .world()
        .get::<terri_core::Relationships>(visitor_entity)
        .map_or(0.0, |r| r.feeling(casey_sim));
    let casey_feeling_before = sim
        .world()
        .get::<terri_core::Relationships>(casey_entity)
        .map_or(0.0, |r| r.feeling(visitor_sim));

    crate::chore_repair::appreciate(sim.world_mut(), casey_entity.index_u32(), 1);
    crate::chore_repair::appreciate(sim.world_mut(), visitor_entity.index_u32(), 1);

    let cleanup_chain = sim
        .world()
        .resource::<crate::Content>()
        .0
        .chains
        .iter()
        .position(|chain| chain.id == crate::domestic::CLEANUP)
        .expect("cleanup chain") as u32;
    sim.world_mut()
        .entity_mut(visitor_entity)
        .insert(terri_core::ChainState {
            chain: cleanup_chain,
            step: 1,
            fumble_scale: 1.0,
        });
    {
        let mut domestic = sim
            .world_mut()
            .resource_mut::<terri_core::save::SavedDomestic>();
        domestic.cleanup.push(terri_core::save::SavedCleanup {
            person: visitor_entity.index_u32(),
            collected: vec![1],
            dishes: vec![1],
            directed: false,
        });
        domestic.cleanup.sort_by_key(|row| row.person);
    }
    assert!(
        crate::chore_repair::before_dishes_washed(sim.world_mut(), visitor_entity, 1).is_empty(),
        "On-lot visitor with active cleanup task must not log dish contributions for chore repair"
    );
    assert!(
        sim.world()
            .get_resource::<crate::social_conflicts::State>()
            .is_none_or(|s| s
                .dish_contributions
                .keys()
                .all(|(_, person)| *person != visitor_sim.0)),
        "On-lot visitor must not receive dish_contributions entries"
    );

    crate::chore_repair::record_annoyance(
        sim.world_mut(),
        visitor_sim,
        casey_sim,
        dishes_key,
        0.05,
    );
    assert!(
        sim.world()
            .get_resource::<crate::social_conflicts::State>()
            .is_none_or(|s| s.for_person(visitor_sim).next().is_none()),
        "On-lot visitor must not record chore annoyance grievances"
    );

    crate::chore_repair::record_annoyance(
        sim.world_mut(),
        casey_sim,
        visitor_sim,
        dishes_key,
        0.05,
    );
    assert!(
        sim.world()
            .get_resource::<crate::social_conflicts::State>()
            .is_none_or(|s| {
                s.for_person(casey_sim).next().is_none() && s.witnesses_for(bill_scope).is_empty()
            }),
        "Resident annoyance toward an on-lot visitor's dish must not log a grievance or bind resident chore witnesses"
    );

    let visitor_feeling_after = sim
        .world()
        .get::<terri_core::Relationships>(visitor_entity)
        .map_or(0.0, |r| r.feeling(casey_sim));
    let casey_feeling_after = sim
        .world()
        .get::<terri_core::Relationships>(casey_entity)
        .map_or(0.0, |r| r.feeling(visitor_sim));
    assert_eq!(
        visitor_feeling_after, visitor_feeling_before,
        "On-lot visitor must not gain ChoreFulfilled appreciation when a housemate finishes a chore"
    );
    assert_eq!(
        casey_feeling_after, casey_feeling_before,
        "Housemate must not gain ChoreFulfilled appreciation when an on-lot visitor finishes a chore"
    );

    crate::neighborhood::demote_to_story_tier(sim.world_mut(), visitor_sim);
    crate::chore_repair::record_annoyance(
        sim.world_mut(),
        casey_sim,
        visitor_sim,
        dishes_key,
        0.05,
    );
    assert!(
        sim.world()
            .get_resource::<crate::social_conflicts::State>()
            .is_none_or(|s| {
                s.for_person(casey_sim).next().is_none() && s.witnesses_for(bill_scope).is_empty()
            }),
        "Resident annoyance toward a departed visitor's dish must not log a grievance or bind resident chore witnesses"
    );
}

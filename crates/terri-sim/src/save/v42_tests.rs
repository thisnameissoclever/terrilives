//! Schema 42 tests for visible gathering dinner, chair/dish independence,
//! gathering Social gains, and autonomous get-together scheduling.

use crate::gatherings::{
    Gatherings, AUTONOMOUS_GATHERING_CUSHION_CENTS, AUTONOMOUS_GATHERING_MIN_TICK,
};
use crate::neighborhood::Neighborhood;
use crate::{render_buffer, Content, Sim};
use bevy_ecs::prelude::*;
use terri_core::neighborhood::{gathering_food_cost_cents, GatheringGuestStatus, GatheringPhase};
use terri_core::save::{SavedDining, SavedDishes, SavedDomestic};
use terri_core::{
    Agent, CommandQueue, Funds, NeedId, Needs, SimClock, SimCommand, SimId, SmartObject, Visitor,
};

fn resident_list(sim: &Sim) -> Vec<(SimId, Entity)> {
    let mut out: Vec<_> = sim
        .world()
        .try_query_filtered::<(Entity, &SimId), (With<Agent>, Without<Visitor>)>()
        .unwrap()
        .iter(sim.world())
        .map(|(id, sim_id)| (*sim_id, id))
        .collect();
    out.sort_unstable_by_key(|(id, _)| id.0);
    out
}

#[test]
fn gathering_dinner_ignores_dirty_dishes_and_zero_chairs_and_eats_visibly() {
    let mut sim = Sim::new_from_shipped_lot();
    let res = resident_list(&sim);
    let host = res[0].1.index_u32();
    let pack = sim.world().resource::<Content>().0;

    // Remove all dining chairs and cover the dining table with dirty dish piles.
    let smart_objects: Vec<Entity> = sim
        .world()
        .try_query_filtered::<Entity, With<SmartObject>>()
        .unwrap()
        .iter(sim.world())
        .collect();
    let mut chairs_to_remove = Vec::new();
    let mut table_id = None;
    for id in smart_objects {
        if crate::dining::dining_seat(sim.world(), id) {
            chairs_to_remove.push(id);
        } else if crate::dining::table_role(sim.world(), id) && table_id.is_none() {
            table_id = Some(id.index_u32());
        }
    }
    for chair in chairs_to_remove {
        sim.world_mut().despawn(chair);
    }
    let table_idx = table_id.expect("shipped lot has dining table");
    {
        let mut domestic = sim
            .world_mut()
            .get_resource_or_insert_with(SavedDomestic::default);
        let mut next_id = 500;
        for _ in 0..4 {
            domestic.dishes.push(SavedDishes {
                id: next_id,
                surface: table_idx,
                owner: res[0].0 .0,
                units: 1,
            });
            next_id += 1;
        }
    }
    {
        let mut dining = sim
            .world_mut()
            .get_resource_or_insert_with(SavedDining::default);
        for setting in 0..4 {
            dining.settings.push((500 + u32::from(setting), setting));
        }
    }
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let planner = sim
        .gathering_planner(host, 18)
        .expect("planner works with 0 chairs");
    let guests: Vec<u32> = planner
        .neighbors
        .iter()
        .filter(|n| !n.work_conflict && !n.distrust_refusal)
        .take(3)
        .map(|n| n.sim_id)
        .collect();
    assert!(!guests.is_empty());

    for &(_, entity) in &res {
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(entity) {
            *needs = Needs::all_at(85.0);
        }
    }

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host,
            start_hour: 18,
            guest_sim_ids: guests,
            include_plus_ones: vec![],
        });
    sim.flush_commands();

    // Advance until all non-declining guests arrive on lot.
    for _ in 0..30 {
        sim.tick();
        if let Some(active) = sim.active_gathering() {
            let all_on_lot = active
                .guests
                .iter()
                .filter(|g| g.status != GatheringGuestStatus::Declined)
                .all(|g| g.status == GatheringGuestStatus::OnLot);
            if all_on_lot {
                break;
            }
        }
    }
    let mut social_before = Vec::new();
    let mut hunger_before = Vec::new();
    for (sim_id, entity) in resident_list(&sim) {
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(entity) {
            *needs = Needs::all_at(85.0);
            needs.set(NeedId::Hunger, 35.0);
            needs.set(NeedId::Social, 30.0);
            hunger_before.push((sim_id, 35.0_f32));
            social_before.push((sim_id, 30.0_f32));
        }
    }
    let visitors: Vec<Entity> = sim
        .world_mut()
        .try_query_filtered::<Entity, (With<Agent>, With<Visitor>)>()
        .unwrap()
        .iter(sim.world())
        .collect();
    for visitor in visitors {
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(visitor) {
            *needs = Needs::all_at(85.0);
            needs.set(NeedId::Hunger, 45.0);
        }
    }

    let dishes_before = sim
        .world()
        .get_resource::<SavedDomestic>()
        .map_or(0, |d| d.dishes.len());

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner { actor: host });
    sim.flush_commands();

    let active = sim.active_gathering().expect("dinner active");
    assert_eq!(active.phase, GatheringPhase::DinnerCalled);
    assert_eq!(active.extra_dinners_served, 0);
    assert!(active.dinners_served >= 3);
    assert!(
        !sim.world()
            .resource::<Gatherings>()
            .runtime
            .diners
            .is_empty(),
        "diners queued physically even with 0 chairs and dirty dishes"
    );

    // Verify no instant teleport/refill happened before ticks run.
    let mut joined_residents = Vec::new();
    for &(sim_id, entity) in &resident_list(&sim) {
        if crate::gatherings::is_eating_dinner(sim.world(), entity) {
            let h = sim
                .world()
                .get::<Needs>(entity)
                .unwrap()
                .get(NeedId::Hunger);
            assert!(
                h < 36.0,
                "dinner must refill over time rather than instantly"
            );
            joined_residents.push(sim_id);
        }
    }
    assert!(
        joined_residents.len() >= 2,
        "at least two free household residents must join gathering dinner; diners={:?}",
        sim.world().resource::<Gatherings>().runtime.diners
    );

    // Run ticks until diners stand at distinct tiles and eat visually.
    let mut saw_standing_eat = false;
    let _ = pack;
    for _ in 0..85 {
        sim.tick();
        sim.sync_render_buffer();
        let rb = sim.render_buffer();
        for row in 0..rb.count {
            if rb.kinds[row] == 0
                && rb.visual_actions[row] == render_buffer::visual_action::EAT
                && rb.activities[row] == render_buffer::activity::EATING
            {
                assert_eq!(
                    rb.interaction_targets[row],
                    render_buffer::NO_INTERACTION_TARGET
                );
                assert_eq!(rb.meal_tables[row], render_buffer::NO_INTERACTION_TARGET);
                saw_standing_eat = true;
            }
        }
        if sim
            .world()
            .resource::<Gatherings>()
            .runtime
            .diners
            .is_empty()
        {
            break;
        }
    }
    assert!(
        sim.world()
            .resource::<Gatherings>()
            .runtime
            .diners
            .is_empty(),
        "all diners finished gathering dinner within bounded ticks"
    );
    assert!(
        saw_standing_eat,
        "diners on 0-chair lot must visibly stand and eat with EAT + EATING activity"
    );
    assert_eq!(
        sim.world().resource::<SavedDomestic>().dishes.len(),
        dishes_before,
        "gathering dinner must not spawn dirty dishes"
    );

    for (sim_id, before) in hunger_before {
        if !joined_residents.contains(&sim_id) {
            continue;
        }
        let entity = resident_list(&sim)
            .into_iter()
            .find(|(id, _)| *id == sim_id)
            .unwrap()
            .1;
        let after_h = sim
            .world()
            .get::<Needs>(entity)
            .unwrap()
            .get(NeedId::Hunger);
        assert!(
            after_h > before + 20.0,
            "hunger should rise substantially from gathering dinner (before {before}, after {after_h})"
        );
    }
    for (sim_id, before) in social_before {
        if !joined_residents.contains(&sim_id) {
            continue;
        }
        let entity = resident_list(&sim)
            .into_iter()
            .find(|(id, _)| *id == sim_id)
            .unwrap()
            .1;
        let after_s = sim
            .world()
            .get::<Needs>(entity)
            .unwrap()
            .get(NeedId::Social);
        assert!(
            after_s > before + 20.0,
            "social should rise substantially during gathering + dinner (before {before}, after {after_s})"
        );
    }
}

#[test]
fn autonomous_gathering_respects_budget_cushion_and_triggers_dinner() {
    // Low funds below keep-aside + $200 + food cost: never schedules and leaves Neighborhood uninitialized.
    let mut poor = Sim::new_from_shipped_lot();
    for (_, entity) in resident_list(&poor) {
        if let Some(mut needs) = poor.world_mut().get_mut::<Needs>(entity) {
            needs.set(NeedId::Social, 20.0);
            for n in [
                NeedId::Hunger,
                NeedId::Energy,
                NeedId::Bladder,
                NeedId::Hygiene,
                NeedId::Comfort,
            ] {
                needs.set(n, 85.0);
            }
        }
    }
    let keep = crate::bills::overview(poor.world()).map_or(0, |o| o.keep_aside_cents);
    poor.world_mut().resource_mut::<Funds>().0 = keep + AUTONOMOUS_GATHERING_CUSHION_CENTS;
    poor.world_mut().resource_mut::<SimClock>().tick = 719;
    poor.tick();
    assert!(poor.active_gathering().is_none());
    assert!(
        poor.world()
            .get_resource::<Neighborhood>()
            .is_none_or(|n| !n.state.initialized),
        "skipping autonomous gathering for funds must not mutate Neighborhood"
    );

    // Funded household at noon with lonely well-rested resident auto-hosts & calls dinner.
    let mut rich = Sim::new_from_shipped_lot();
    let res = resident_list(&rich);
    let max_food = gathering_food_cost_cents(res.len() + 3);
    let rich_keep = crate::bills::overview(rich.world()).map_or(0, |o| o.keep_aside_cents);
    rich.world_mut().resource_mut::<Funds>().0 =
        rich_keep + AUTONOMOUS_GATHERING_CUSHION_CENTS + max_food + 10_000;
    for (idx, &(_, entity)) in res.iter().enumerate() {
        if let Some(mut needs) = rich.world_mut().get_mut::<Needs>(entity) {
            // Casey (res[2]) has no daytime job conflict at noon on Monday.
            needs.set(NeedId::Social, if idx == 2 { 25.0 } else { 70.0 });
            needs.set(NeedId::Hunger, 55.0);
            for n in [
                NeedId::Energy,
                NeedId::Bladder,
                NeedId::Hygiene,
                NeedId::Comfort,
            ] {
                needs.set(n, 90.0);
            }
        }
    }
    rich.world_mut().resource_mut::<SimClock>().tick = AUTONOMOUS_GATHERING_MIN_TICK.max(720) - 1;
    rich.tick();

    let active = rich
        .active_gathering()
        .expect("lonely resident with budget cushion auto-schedules get-together");
    assert!(
        active
            .guests
            .iter()
            .any(|g| g.status != GatheringGuestStatus::Declined),
        "autonomous host chose available guests"
    );

    let mut saw_auto_dinner = false;
    for _ in 0..140 {
        rich.tick();
        if let Some(a) = rich.active_gathering() {
            if a.dinner_called {
                saw_auto_dinner = true;
                break;
            }
        }
    }
    assert!(
        saw_auto_dinner,
        "autonomous get-together automatically calls group dinner"
    );
}

#[test]
fn corrupt_v42_runtime_payloads_rejected_atomically() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[2].1.index_u32();

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host,
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner { actor: host });
    sim.flush_commands();

    let valid = sim.try_save_snapshot_v42().expect("valid mid-dinner V42");
    assert!(valid
        .gathering_runtime
        .as_ref()
        .is_some_and(|r| !r.diners.is_empty()));

    let mut baseline = Sim::new_from_shipped_lot();
    for _ in 0..5 {
        baseline.tick();
    }
    let baseline_hash = baseline.world_hash();

    let mut cases = Vec::new();
    let rt = valid.gathering_runtime.clone().unwrap();

    // 1. Diners without dinner_called_tick rejected.
    let mut no_dinner = valid.clone();
    if let Some(g) = no_dinner.previous.previous.gatherings.as_mut() {
        if let Some(a) = g.active.as_mut() {
            a.dinner_called_tick = None;
        }
    }
    cases.push(("diners without dinner_called_tick", no_dinner));

    // 2. Duplicate diner sim rejected.
    let mut dup_sim = valid.clone();
    let first = rt.diners[0].clone();
    dup_sim
        .gathering_runtime
        .as_mut()
        .unwrap()
        .diners
        .push(first);
    cases.push(("duplicate diner sim", dup_sim));

    // 3. Zero total_ticks rejected.
    let mut zero_total = valid.clone();
    zero_total.gathering_runtime.as_mut().unwrap().diners[0].total_ticks = 0;
    cases.push(("zero total_ticks", zero_total));

    // 4. remaining_ticks > total_ticks rejected.
    let mut too_high = valid.clone();
    too_high.gathering_runtime.as_mut().unwrap().diners[0].remaining_ticks = 999;
    cases.push(("remaining exceeds total", too_high));

    // 5. Out-of-bounds endpoint rejected.
    let mut bad_ep = valid.clone();
    bad_ep.gathering_runtime.as_mut().unwrap().diners[0].endpoint = (999, 999);
    cases.push(("out of bounds endpoint", bad_ep));

    // 6. Standing diner with Some(table) rejected.
    let mut table_no_chair = valid.clone();
    let d = &mut table_no_chair.gathering_runtime.as_mut().unwrap().diners[0];
    d.chair = None;
    d.table = Some(1);
    cases.push(("standing diner holding table", table_no_chair));

    for (label, bad) in cases {
        assert!(
            baseline.load_snapshot_v42(bad).is_err(),
            "corrupt V42 ({label}) must fail cleanly"
        );
        assert_eq!(
            baseline.world_hash(),
            baseline_hash,
            "failed load ({label}) must not mutate live world"
        );
    }

    if let Some(diner) = rt.diners.iter().find(|d| d.chair.is_some()).cloned() {
        let chair_idx = diner.chair.unwrap();
        let mut live_check = Sim::new_from_shipped_lot();
        live_check
            .load_snapshot_v42(valid)
            .expect("valid mid-dinner V42 loads cleanly");
        let chair_entity = crate::dining::entity(live_check.world(), chair_idx)
            .expect("chair entity exists after restore");
        let owner_idx = resident_list(&live_check)[0].1.index_u32();

        live_check
            .world_mut()
            .get_resource_or_insert_with(SavedDining::default)
            .diners
            .push(terri_core::save::SavedDiner {
                person: owner_idx,
                station: chair_idx,
                chair: Some(chair_idx),
                setting: None,
                endpoint: diner.endpoint,
                obstructing: Vec::new(),
            });
        assert!(
            crate::gatherings::validate_runtime_live(live_check.world()).is_err(),
            "SavedDining claiming a dinner chair must be rejected by validate_runtime_live"
        );
        live_check
            .world_mut()
            .resource_mut::<SavedDining>()
            .diners
            .clear();

        live_check
            .world_mut()
            .entity_mut(chair_entity)
            .insert(terri_core::Reserved);
        assert!(
            crate::gatherings::validate_runtime_live(live_check.world()).is_err(),
            "reserved dinner chair must be rejected by validate_runtime_live"
        );
        live_check
            .world_mut()
            .entity_mut(chair_entity)
            .remove::<terri_core::Reserved>();

        let claim_owner = resident_list(&live_check)[0].1;
        live_check
            .world_mut()
            .entity_mut(claim_owner)
            .insert(crate::seating::PhysicalClaim {
                furniture: chair_entity,
                seat: String::new(),
                target: terri_core::Target {
                    object: chair_entity,
                    interaction: 0,
                },
                all: false,
            });
        assert!(
            crate::gatherings::validate_runtime_live(live_check.world()).is_err(),
            "physically claimed dinner chair must be rejected by validate_runtime_live"
        );
    }
}

#[test]
fn gathering_dinner_protects_player_social_recipient_and_approaching_fight() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;
    let recipient = res[1].1;
    let fighter = res[2].1;
    let (chat_idx, fight_idx) = {
        let social = &sim.world().resource::<Content>().0.social;
        let chat = social
            .iter()
            .position(|a| !crate::fights::is_fight(a))
            .expect("social interaction exists") as u32;
        let fight = social
            .iter()
            .position(crate::fights::is_fight)
            .expect("fight social interaction exists") as u32;
        (chat, fight)
    };

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![
                terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE,
                terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE + 1,
            ],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }

    // Issue a player-ordered chat from host -> recipient and place fighter approaching
    // the arriving guest with a Fight target.
    let guest_entity = sim
        .world_mut()
        .query_filtered::<Entity, With<Visitor>>()
        .iter(sim.world())
        .next()
        .expect("neighbor guest on lot");
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::TalkTo {
            agent: host.index_u32(),
            target: recipient.index_u32(),
            interaction: chat_idx,
        });
    sim.flush_commands();
    sim.tick();
    assert!(
        crate::social_episode::request_order_id(sim.world(), host).is_some(),
        "player TalkTo order must be active before dinner call"
    );

    crate::neighborhood::clear_social_and_target_links(sim.world_mut(), fighter);
    crate::neighborhood::clear_social_and_target_links(sim.world_mut(), guest_entity);
    sim.world_mut().entity_mut(fighter).remove::<(
        terri_core::IntentQueue,
        terri_core::Reserved,
        terri_core::Path,
        terri_core::Target,
        terri_core::Eating,
    )>();
    sim.world_mut().entity_mut(guest_entity).remove::<(
        terri_core::Reserved,
        terri_core::Path,
        terri_core::Target,
        terri_core::Eating,
    )>();
    crate::social_episode::commit_autonomous(
        sim.world_mut(),
        fighter,
        guest_entity,
        fight_idx,
        Vec::new(),
    );
    assert!(
        sim.world().get::<terri_core::Target>(fighter).is_some(),
        "fight target must be active before dinner call"
    );

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    assert!(
        crate::social_episode::request_order_id(sim.world(), host).is_some(),
        "calling dinner must not cancel an active player TalkTo via its recipient"
    );
    assert!(
        !crate::gatherings::is_eating_dinner(sim.world(), host)
            && !crate::gatherings::is_eating_dinner(sim.world(), recipient),
        "neither player social initiator nor recipient may be drafted into dinner"
    );
    assert!(
        !crate::gatherings::is_eating_dinner(sim.world(), fighter),
        "approaching Fight initiator must not be drafted into dinner"
    );
}

#[test]
fn gathering_dinner_uses_seated_eat_projection_when_chairs_exist() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let has_chair_diner = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .any(|d| d.chair.is_some());
    assert!(
        has_chair_diner,
        "shipped lot with dining chairs must assign chairs to dinner diners"
    );

    let mut saw_seated_eat = false;
    for _ in 0..70 {
        sim.tick();
        sim.sync_render_buffer();
        let rb = sim.render_buffer();
        for row in 0..rb.count {
            if rb.kinds[row] == 0
                && rb.visual_actions[row] == render_buffer::visual_action::SEATED_EAT
                && rb.activities[row] == render_buffer::activity::EATING
            {
                assert_ne!(
                    rb.interaction_targets[row],
                    render_buffer::NO_INTERACTION_TARGET
                );
                saw_seated_eat = true;
            }
        }
        if saw_seated_eat {
            break;
        }
    }
    assert!(
        saw_seated_eat,
        "seated gathering diner on a lot with chairs must emit SEATED_EAT + EATING"
    );
}

#[test]
fn gathering_dinner_survives_rear_right_land_growth() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(Funds::from_dollars(500_000));
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let before_diners: Vec<_> = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .map(|d| (d.sim, d.endpoint, d.face_target))
        .collect();
    assert!(!before_diners.is_empty());

    let strip_depth = sim.world().resource::<Content>().0.tuning.land_strip_depth as i32;
    sim.begin_build().expect("begin build succeeds");
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::BuyLand { side: 0 });
    sim.flush_commands();
    let review = sim
        .prepare_build_commit(crate::rooms::RoomChoices::default())
        .expect("prepare_build_commit succeeds after rear land purchase");
    sim.commit_build(review.token)
        .expect("commit_build succeeds after rear land purchase");

    let after = &sim.world().resource::<Gatherings>().runtime.diners;
    assert_eq!(after.len(), before_diners.len());
    for ((sim_id, old_ep, old_face), diner) in before_diners.iter().zip(after.iter()) {
        assert_eq!(diner.sim, *sim_id);
        assert_eq!(diner.endpoint, (old_ep.0 + strip_depth, old_ep.1));
        assert_eq!(diner.face_target, (old_face.0 + strip_depth, old_face.1));
    }

    let snap = sim.try_save_snapshot_v42().expect("V42 snapshot valid");
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_snapshot_v42(snap).expect("V42 snapshot loads");
}

#[test]
fn build_over_walking_standing_diner_endpoint_reconciles_cleanly() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(Funds::from_dollars(500_000));
    let chairs: Vec<Entity> = sim
        .world()
        .try_query_filtered::<Entity, With<SmartObject>>()
        .unwrap()
        .iter(sim.world())
        .filter(|e| crate::dining::dining_seat(sim.world(), *e))
        .collect();
    for chair in chairs {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::SellObject {
                object: chair.index_u32(),
            });
    }
    sim.flush_commands();
    assert_eq!(
        sim.world()
            .try_query_filtered::<Entity, With<SmartObject>>()
            .unwrap()
            .iter(sim.world())
            .filter(|e| crate::dining::dining_seat(sim.world(), *e))
            .count(),
        0,
        "all dining chairs sold before test setup continues"
    );

    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let plant_def = sim
        .world()
        .resource::<Content>()
        .0
        .objects
        .iter()
        .position(|o| o.id == "potted_plant")
        .expect("potted_plant object exists") as u32;
    let facing = sim
        .world()
        .resource::<Content>()
        .0
        .object(terri_core::ObjectDefId(plant_def))
        .base_facing;
    let plant_entity = sim
        .world()
        .try_query::<(Entity, &SmartObject)>()
        .unwrap()
        .iter(sim.world())
        .find(|(_, smart)| smart.0 .0 == plant_def)
        .map(|(entity, _)| entity.index_u32())
        .expect("shipped lot has a potted_plant entity");

    sim.begin_build().expect("begin build succeeds");
    let walking_ep = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .find_map(|d| {
            let e = crate::neighborhood::present_sim_entity(sim.world(), d.sim)?;
            let pos = sim.world().get::<terri_core::Position>(e)?;
            let tile = (pos.x.round() as i32, pos.y.round() as i32);
            (!d.seated
                && d.chair.is_none()
                && d.endpoint != tile
                && d.endpoint.0 >= 0
                && d.endpoint.1 >= 0
                && crate::placement::validate_placement(
                    sim.world(),
                    plant_entity,
                    (d.endpoint.0 as u32, d.endpoint.1 as u32),
                    facing,
                )
                .is_ok())
            .then_some(d.endpoint)
        })
        .expect(
            "at least one walking standing diner endpoint accepts a placed object in build mode",
        );

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::PlaceObject {
            object: plant_entity,
            x: walking_ep.0 as u32,
            y: walking_ep.1 as u32,
            facing,
        });
    sim.flush_commands();
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_result
            .expect("placement result recorded")
            .reason,
        None,
        "object placement succeeds in build mode"
    );
    assert!(
        !sim.world()
            .resource::<terri_core::TileGrid>()
            .is_walkable(walking_ep.0, walking_ep.1),
        "placed object occupies the standing diner's former endpoint"
    );

    let review = sim
        .prepare_build_commit(crate::rooms::RoomChoices::default())
        .expect("prepare_build_commit reconciles covered standing endpoint cleanly");
    sim.commit_build(review.token)
        .expect("commit_build succeeds");
    assert!(crate::gatherings::validate_runtime_live(sim.world()).is_ok());

    let snap = sim.try_save_snapshot_v42().expect("V42 snapshot valid");
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_snapshot_v42(snap).expect("V42 snapshot loads");
}

#[test]
fn dying_gathering_diner_is_removed_from_runtime_before_save() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let (dead_sim, dead_entity) = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .find_map(|d| {
            crate::neighborhood::present_sim_entity(sim.world(), d.sim)
                .filter(|&e| sim.world().get::<Visitor>(e).is_none())
                .map(|e| (d.sim, e))
        })
        .expect("active resident diner present");

    crate::mortality::remove_person(sim.world_mut(), dead_entity);

    assert!(
        !sim.world()
            .resource::<Gatherings>()
            .runtime
            .diners
            .iter()
            .any(|d| d.sim == dead_sim),
        "dead diner must be removed from Gatherings.runtime.diners immediately"
    );
    assert!(crate::gatherings::validate_runtime_live(sim.world()).is_ok());
    let snap = sim.try_save_snapshot_v42().expect("V42 snapshot valid");
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_snapshot_v42(snap).expect("V42 snapshot loads");
}

#[test]
fn overriding_use_object_and_commute_preserve_path_while_walking_to_gathering_dinner() {
    use terri_core::{Commuting, Eating, Path, Position, Target, TileGrid};

    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let (walking_sim, walking_entity, d_pos) = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .find_map(|d| {
            let e = crate::neighborhood::present_sim_entity(sim.world(), d.sim)?;
            let pos = sim.world().get::<Position>(e)?;
            (!d.seated
                && sim.world().get::<Visitor>(e).is_none()
                && sim.world().get::<Path>(e).is_some())
            .then_some((d.sim, e, (pos.x.round() as i32, pos.y.round() as i32)))
        })
        .expect("at least one walking resident diner present");

    let pack = sim.world().resource::<Content>().0;
    let tv_obj = sim
        .world()
        .try_query::<(Entity, &SmartObject, &Position)>()
        .unwrap()
        .iter(sim.world())
        .find(|(_, smart, pos)| {
            pack.object(smart.0).id == "television"
                && (pos.x.round() as i32 - d_pos.0).abs() + (pos.y.round() as i32 - d_pos.1).abs()
                    >= 3
        })
        .map(|(entity, _, _)| entity)
        .expect("shipped lot has television at least 3 tiles away");

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: walking_entity.index_u32(),
            object: tv_obj.index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    sim.tick();

    assert!(
        !sim.world()
            .resource::<Gatherings>()
            .runtime
            .diners
            .iter()
            .any(|d| d.sim == walking_sim),
        "overriding player UseObject removes diner from gathering dinner"
    );
    assert!(
        sim.world().get::<Target>(walking_entity).is_some(),
        "overriding player UseObject keeps its Target"
    );
    assert!(
        sim.world().get::<Path>(walking_entity).is_some()
            || sim.world().get::<Eating>(walking_entity).is_some(),
        "gatherings::tick must not strip the active player order's Path"
    );
    let started_tv = sim.world().get::<Eating>(walking_entity).is_some()
        || (0..40).any(|_| {
            sim.tick();
            sim.world().get::<Eating>(walking_entity).is_some()
        });
    assert!(
        started_tv,
        "sim reaches and starts overriding UseObject instead of stalling with Target and no Path"
    );

    // Verify Commuting::Outbound inserted mid-tick keeps its path when gatherings::tick runs.
    let mut commute_sim = Sim::new_from_shipped_lot();
    commute_sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let c_host = resident_list(&commute_sim)[0].1;
    commute_sim
        .world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: c_host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    commute_sim.flush_commands();
    for _ in 0..45 {
        commute_sim.tick();
    }
    commute_sim
        .world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: c_host.index_u32(),
        });
    commute_sim.flush_commands();

    let (c_sim_id, c_entity, c_pos) = commute_sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .find_map(|d| {
            let e = crate::neighborhood::present_sim_entity(commute_sim.world(), d.sim)?;
            let pos = commute_sim.world().get::<Position>(e)?;
            (!d.seated && commute_sim.world().get::<Visitor>(e).is_none()).then_some((
                d.sim,
                e,
                (pos.x.round() as i32, pos.y.round() as i32),
            ))
        })
        .expect("walking resident diner for commute override check");

    let steps = {
        let grid = commute_sim.world().resource::<TileGrid>();
        let mut found = None;
        for y in 0..grid.height() as i32 {
            for x in 0..grid.width() as i32 {
                if grid.is_walkable(x, y) && (x - c_pos.0).abs() + (y - c_pos.1).abs() >= 3 {
                    if let Some(path) = grid.find_path(c_pos, (x, y)) {
                        if path.len() >= 2 {
                            found = Some(path);
                            break;
                        }
                    }
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.expect("walkable distant commute path exists")
    };
    commute_sim
        .world_mut()
        .entity_mut(c_entity)
        .insert((Commuting::Outbound, Path { steps, cursor: 0 }));

    crate::gatherings::tick(commute_sim.world_mut());

    assert!(
        !commute_sim
            .world()
            .resource::<Gatherings>()
            .runtime
            .diners
            .iter()
            .any(|d| d.sim == c_sim_id),
        "commuting diner drops out of gathering dinner"
    );
    assert_eq!(
        commute_sim.world().get::<Commuting>(c_entity),
        Some(&Commuting::Outbound),
        "outbound commute state preserved"
    );
    assert!(
        commute_sim.world().get::<Path>(c_entity).is_some(),
        "outbound commute Path must remain intact across gatherings::tick"
    );
}

#[test]
fn autonomous_and_manual_dinner_respect_active_card_games() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;
    let p1 = res[1].1;
    let p2 = res[2].1;

    for person in [host, p1, p2] {
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(person) {
            for need in [
                NeedId::Hunger,
                NeedId::Social,
                NeedId::Fun,
                NeedId::Energy,
                NeedId::Hygiene,
                NeedId::Bladder,
            ] {
                needs.set(need, 95.0);
            }
        }
    }

    let table = sim
        .world()
        .try_query_filtered::<Entity, With<SmartObject>>()
        .unwrap()
        .iter(sim.world())
        .find(|e| crate::dining::table_role(sim.world(), *e))
        .expect("shipped lot has dining table");

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: p1.index_u32(),
            table: table.index_u32(),
            guests: vec![p2.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();
    sim.tick();
    assert!(crate::card_games::is_participating(sim.world(), p1));
    assert!(crate::card_games::is_participating(sim.world(), p2));
    assert!(crate::card_games::is_in_player_session(sim.world(), p1));

    for _ in 0..44 {
        sim.tick();
    }

    // Set card players moderately hungry/social (<= 68, above critical) to test autonomous dinner.
    for player in [p1, p2] {
        let mut needs = sim.world_mut().get_mut::<Needs>(player).unwrap();
        needs.set(NeedId::Hunger, 50.0);
        needs.set(NeedId::Social, 50.0);
    }
    if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(host) {
        needs.set(NeedId::Hunger, 95.0);
        needs.set(NeedId::Social, 95.0);
    }

    // Advance past min_time_ok (start_tick + 75); guest arrives well before 45 ticks.
    for _ in 0..40 {
        sim.tick();
    }
    assert!(
        crate::card_games::is_participating(sim.world(), p1)
            && crate::card_games::is_participating(sim.world(), p2),
        "autonomous dinner check must not interrupt an active card game"
    );

    // Manual CallGatheringDinner also preserves a player-started card game.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();
    assert!(
        crate::card_games::is_participating(sim.world(), p1)
            && crate::card_games::is_participating(sim.world(), p2),
        "manual dinner call preserves a player-started card game"
    );

    // Switch card game to autonomous and clear dinner state: autonomous dinner still skips them.
    {
        let mut g = sim.world_mut().resource_mut::<Gatherings>();
        if let Some(active) = &mut g.state.active {
            active.phase = GatheringPhase::Active;
            active.dinner_called_tick = None;
        }
        g.runtime.diners.clear();
    }
    {
        let mut cg = sim
            .world_mut()
            .resource_mut::<crate::card_games::CardGames>();
        cg.state.sessions[0].autonomous = true;
    }
    for _ in 0..5 {
        sim.tick();
    }
    assert!(
        crate::card_games::is_participating(sim.world(), p1)
            && crate::card_games::is_participating(sim.world(), p2),
        "autonomous dinner must also skip an autonomous card game"
    );

    // Manual CallGatheringDinner can still draft idle autonomous card-game participants.
    {
        let mut g = sim.world_mut().resource_mut::<Gatherings>();
        if let Some(active) = &mut g.state.active {
            active.phase = GatheringPhase::Active;
            active.dinner_called_tick = None;
        }
        g.runtime.diners.clear();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();
    assert!(
        !crate::card_games::is_participating(sim.world(), p1)
            && !crate::card_games::is_participating(sim.world(), p2),
        "manual dinner call can pull participants out of an autonomous card game"
    );
}

#[test]
fn reconcile_runtime_two_pass_preserves_later_diner_endpoint() {
    use terri_core::{Position, TileGrid};

    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let blocked_tile = {
        let grid = sim.world().resource::<TileGrid>();
        let mut found = None;
        for y in 0..grid.height() as i32 {
            for x in 0..grid.width() as i32 {
                if !grid.is_walkable(x, y) {
                    found = Some((x, y));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.expect("shipped lot has an unwalkable tile")
    };

    let (diner_a_sim, diner_a_entity, diner_b_sim, protected_ep) = {
        let g = sim.world().resource::<Gatherings>();
        assert!(g.runtime.diners.len() >= 2, "at least 2 diners present");
        let a_sim = g.runtime.diners[0].sim;
        let b_sim = g.runtime.diners[1].sim;
        let b_ep = g.runtime.diners[1].endpoint;
        let a_ent = crate::neighborhood::present_sim_entity(sim.world(), a_sim)
            .expect("diner A entity present");
        (a_sim, a_ent, b_sim, b_ep)
    };

    {
        let mut g = sim.world_mut().resource_mut::<Gatherings>();
        let diner_a = &mut g.runtime.diners[0];
        diner_a.endpoint = blocked_tile;
        diner_a.seated = false;
        diner_a.chair = None;
        diner_a.table = None;
    }
    sim.world_mut().entity_mut(diner_a_entity).insert(Position {
        x: protected_ep.0 as f32,
        y: protected_ep.1 as f32,
    });

    crate::gatherings::reconcile_runtime(sim.world_mut());

    let diners = &sim.world().resource::<Gatherings>().runtime.diners;
    assert!(
        diners
            .iter()
            .any(|d| d.sim == diner_b_sim && d.endpoint == protected_ep),
        "later diner B keeps its valid original endpoint"
    );
    assert!(
        !diners
            .iter()
            .any(|d| d.sim == diner_a_sim && d.endpoint == protected_ep),
        "displaced diner A must not steal diner B's valid endpoint"
    );
    assert!(crate::gatherings::validate_runtime_live(sim.world()).is_ok());
}

#[test]
fn build_wall_between_gathering_diner_and_chair_demotes_to_standing_and_v42_rejects_broken_contact()
{
    use terri_core::layout::{EdgeAxis, WallState};
    use terri_core::{Position, TileGrid};

    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    let res = resident_list(&sim);
    let host = res[0].1;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: host.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    for _ in 0..45 {
        sim.tick();
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CallGatheringDinner {
            actor: host.index_u32(),
        });
    sim.flush_commands();

    let (target_sim, chair_entity, ep, chair_tile) = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .find_map(|d| {
            let chair_idx = d.chair?;
            let chair_entity = crate::dining::entity(sim.world(), chair_idx)?;
            let pos = sim.world().get::<Position>(chair_entity)?;
            let ct = (pos.x.round() as i32, pos.y.round() as i32);
            let dist = (d.endpoint.0 - ct.0).abs() + (d.endpoint.1 - ct.1).abs();
            (dist == 1).then_some((d.sim, chair_entity, d.endpoint, ct))
        })
        .expect("at least one gathering diner has an orthogonally adjacent chair");

    // Part B: V42 loader rejects a non-adjacent / broken-contact chair claim.
    let valid_snap = sim.try_save_snapshot_v42().expect("valid V42 snapshot");
    let occupied: std::collections::BTreeSet<(i32, i32)> = valid_snap
        .gathering_runtime
        .as_ref()
        .unwrap()
        .diners
        .iter()
        .map(|d| d.endpoint)
        .collect();
    let other_tile = {
        let grid = sim.world().resource::<TileGrid>();
        let mut found = None;
        for y in 0..grid.height() as i32 {
            for x in 0..grid.width() as i32 {
                if grid.is_walkable(x, y)
                    && !occupied.contains(&(x, y))
                    && !crate::dining::chair_contact(sim.world(), chair_entity, (x, y))
                {
                    found = Some((x, y));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.expect("walkable tile without chair contact exists")
    };
    let mut tampered = valid_snap;
    tampered
        .gathering_runtime
        .as_mut()
        .unwrap()
        .diners
        .iter_mut()
        .find(|d| d.sim == target_sim)
        .unwrap()
        .endpoint = other_tile;
    let mut loader = Sim::new_from_shipped_lot();
    assert_eq!(
        loader.load_snapshot_v42(tampered).unwrap_err(),
        crate::SaveError::InvalidValue,
        "V42 loader rejects gathering diner whose chair has no contact with endpoint"
    );

    // Part A: Building a wall between endpoint and chair demotes the diner to standing.
    let (axis, wx, wy) = if ep.1 == chair_tile.1 {
        (
            EdgeAxis::Vertical,
            ep.0.max(chair_tile.0) as u32,
            chair_tile.1 as u32,
        )
    } else {
        (
            EdgeAxis::Horizontal,
            chair_tile.0 as u32,
            ep.1.max(chair_tile.1) as u32,
        )
    };
    sim.begin_build().expect("begin build succeeds");
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetWallEdge {
            axis,
            x: wx,
            y: wy,
            state: WallState::Wall,
        });
    sim.flush_commands();
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_wall_result
            .expect("wall result recorded")
            .reason,
        None,
        "wall placement succeeds between endpoint and chair"
    );
    assert!(
        !crate::dining::chair_contact(sim.world(), chair_entity, ep),
        "wall breaks chair contact with endpoint"
    );

    let review = sim
        .prepare_build_commit(crate::rooms::RoomChoices::default())
        .expect("prepare_build_commit reconciles wall-separated chair claim");
    sim.commit_build_with_access_ack(review.token)
        .expect("commit_build_with_access_ack succeeds");

    let diner = sim
        .world()
        .resource::<Gatherings>()
        .runtime
        .diners
        .iter()
        .find(|d| d.sim == target_sim)
        .expect("diner remains standing at walkable endpoint");
    assert_eq!(diner.endpoint, ep);
    assert_eq!(diner.chair, None);
    assert_eq!(diner.table, None);
    assert!(crate::gatherings::validate_runtime_live(sim.world()).is_ok());

    let post_snap = sim
        .try_save_snapshot_v42()
        .expect("post-build V42 snapshot valid");
    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v42(post_snap)
        .expect("post-build V42 snapshot loads");
}

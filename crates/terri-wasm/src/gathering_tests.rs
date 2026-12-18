use super::*;
use terri_core::{Agent, SaveSnapshotV39, SaveSnapshotV42, SimId};

fn first_residents(handle: &mut SimHandle) -> Vec<(u32, u32)> {
    let mut list: Vec<(u32, u32)> = handle
        .sim
        .world_mut()
        .query::<(terri_core::Entity, &SimId, &Agent)>()
        .iter(handle.sim.world())
        .map(|(entity, sim_id, _)| (sim_id.0, entity.index_u32()))
        .collect();
    list.sort_by_key(|(sim_id, _)| *sim_id);
    list
}

#[test]
fn gathering_commands_wire_views_and_v40_save_roundtrip_work() {
    let mut handle = SimHandle::from_lot();
    let residents = first_residents(&mut handle);
    assert!(residents.len() >= 2, "shipped lot has residents");
    let (host_sim_id, host_entity) = residents[0];

    let overview = handle.sim.neighborhood_overview(Some(host_sim_id));
    let overview_bytes = handle.neighborhood_overview(Some(host_sim_id));
    assert_eq!(overview_bytes[0], 1);
    assert_eq!(
        overview_bytes,
        browser_gatherings::encode_neighborhood(&overview)
    );
    assert!(overview.neighbors.len() >= 6);

    let empty_handle = SimHandle::new(12, 12);
    assert!(empty_handle.gathering_planner(u32::MAX, 18).is_empty());
    let fallback_planner = handle
        .sim
        .gathering_planner(u32::MAX, 18)
        .expect("falls back to first living resident");
    assert_eq!(fallback_planner.host_entity, host_entity);

    let planner = handle
        .sim
        .gathering_planner(host_entity, 18)
        .expect("planner for resident");
    let planner_bytes = handle.gathering_planner(host_entity, planner.current_hour);
    assert_eq!(planner_bytes[0], 1);

    let live_planner = handle
        .sim
        .gathering_planner(host_entity, planner.current_hour)
        .expect("current-hour planner");
    let candidate = live_planner
        .neighbors
        .iter()
        .find(|n| !n.work_conflict && !n.distrust_refusal)
        .expect("at least one available neighbor");
    let plus_ones: Vec<u32> = candidate
        .plus_one_sim_id
        .map(|id| vec![id])
        .unwrap_or_default();

    assert!(handle.schedule_gathering(
        host_entity,
        live_planner.current_hour,
        &[candidate.sim_id],
        &plus_ones,
    ));

    let mut visitor_entity = None;
    for _ in 0..80 {
        handle.tick();
        if let Some(active) = handle.sim.active_gathering() {
            if let Some(guest) = active.guests.iter().find(|g| g.entity.is_some()) {
                visitor_entity = guest.entity;
                break;
            }
        }
    }
    let visitor = visitor_entity.expect("invited neighbor arrives on lot");
    assert!(handle.is_visitor(visitor));
    assert!(!handle.is_visitor(host_entity));

    let select_host = postcard::to_allocvec(&terri_core::SimCommand::Select(Some(host_entity)))
        .expect("select host");
    assert!(handle.enqueue_command(&select_host));
    handle.tick();
    assert_eq!(handle.selected_index(), Some(host_entity));

    let select_visitor = postcard::to_allocvec(&terri_core::SimCommand::Select(Some(visitor)))
        .expect("select visitor");
    assert!(handle.enqueue_command(&select_visitor));
    handle.tick();
    assert_eq!(
        handle.selected_index(),
        Some(host_entity),
        "visitors cannot become the active resident selection"
    );

    let active_view = handle
        .sim
        .active_gathering()
        .expect("active gathering view");
    let active_bytes = handle.active_gathering();
    assert_eq!(active_bytes[0], 1);
    assert_eq!(
        active_bytes,
        browser_gatherings::encode_active(Some(&active_view))
    );

    if let Some(guest) = active_view
        .guests
        .iter()
        .find(|g| !g.unmet_residents.is_empty())
    {
        let (target_res_sim_id, _) = guest.unmet_residents[0];
        assert!(handle.introduce_gathering_guest(host_entity, guest.sim_id, target_res_sim_id));
        handle.tick();
    }

    assert!(handle.call_gathering_dinner(host_entity));
    handle.tick();
    assert!(handle
        .sim
        .active_gathering()
        .is_some_and(|g| g.dinner_called));

    let saved = handle.save_bytes();
    assert_eq!(
        &saved[SAVE_MAGIC.len()..SAVE_HEADER_BYTES],
        &terri_core::SAVE_SCHEMA_VERSION.to_le_bytes()
    );
    let (decoded, tail) =
        postcard::take_from_bytes::<SaveSnapshotV42>(&saved[SAVE_HEADER_BYTES..]).unwrap();
    assert!(tail.is_empty());
    assert!(decoded.neighborhood.is_some());
    assert!(decoded.gatherings.is_some());
    assert!(!decoded.visitors.is_empty());
    assert!(decoded
        .gathering_runtime
        .as_ref()
        .is_some_and(|r| !r.diners.is_empty()));

    let mut restored = SimHandle::from_lot();
    assert!(restored.load_bytes(&saved));
    assert_eq!(restored.world_hash(), handle.world_hash());
    assert_eq!(restored.save_bytes(), saved);
    assert!(restored.is_visitor(visitor));

    let mut truncated = saved.clone();
    truncated.pop();
    let before = restored.world_hash();
    assert!(!restored.load_bytes(&truncated));
    assert_eq!(restored.world_hash(), before);

    assert!(handle.end_gathering(false));
    for _ in 0..160 {
        handle.tick();
        if handle.sim.active_gathering().is_none() && !handle.is_visitor(visitor) {
            break;
        }
    }
    assert!(handle.sim.active_gathering().is_none());
    assert!(!handle.is_visitor(visitor));
}

#[test]
fn v39_save_loads_via_wasm_and_upgrades_to_v40_lazily() {
    let source = SimHandle::from_lot();
    let v39_snapshot: SaveSnapshotV39 = source.sim.save_snapshot_v39();
    let mut v39_bytes = SAVE_MAGIC.to_vec();
    v39_bytes.extend_from_slice(&39u16.to_le_bytes());
    v39_bytes.extend_from_slice(&postcard::to_allocvec(&v39_snapshot).unwrap());

    let mut loaded = SimHandle::from_lot();
    assert!(loaded.load_bytes(&v39_bytes));
    let upgraded = loaded.save_bytes();
    assert_eq!(
        &upgraded[SAVE_MAGIC.len()..SAVE_HEADER_BYTES],
        &terri_core::SAVE_SCHEMA_VERSION.to_le_bytes()
    );
    let (decoded, tail) =
        postcard::take_from_bytes::<SaveSnapshotV42>(&upgraded[SAVE_HEADER_BYTES..]).unwrap();
    assert!(tail.is_empty());
    assert!(decoded.neighborhood.is_none());
    assert!(decoded.gatherings.is_none());

    let residents = first_residents(&mut loaded);
    let overview_bytes = loaded.neighborhood_overview(Some(residents[0].0));
    assert_eq!(overview_bytes[0], 1);
}

use super::*;
use terri_core::{Facing, Honesty, Position, SaveSnapshotV41, SimCommand, SimRng, SmartObject};
use terri_sim::Content;

fn table_and_people(handle: &mut SimHandle) -> (u32, Vec<(u32, terri_core::Entity)>) {
    let pack = handle.sim.world().resource::<Content>().0;
    let table = handle
        .sim
        .world_mut()
        .query::<(terri_core::Entity, &SmartObject)>()
        .iter(handle.sim.world())
        .find(|(_, obj)| pack.objects[obj.0 .0 as usize].id == "dining_table")
        .expect("shipped dining table")
        .0;
    let table_id = table.index_u32();
    let table_pos = *handle.sim.world().get::<Position>(table).unwrap();
    let chair_def = pack.find("chair").expect("chair def");
    for (x, y) in [
        (table_pos.x, table_pos.y + 1.0),
        (table_pos.x + 1.0, table_pos.y + 1.0),
    ] {
        let chair = handle.sim.spawn_object(Position { x, y }, chair_def);
        terri_sim::apply_object_placement(
            handle.sim.world_mut(),
            chair,
            pack.object(chair_def),
            Position { x, y },
            Facing::NorthWest,
        );
    }
    let mut people: Vec<(u32, terri_core::Entity)> = handle
        .sim
        .world_mut()
        .query::<(terri_core::Entity, &terri_core::SimId, &terri_core::Agent)>()
        .iter(handle.sim.world())
        .map(|(e, id, _)| (id.0, e))
        .collect();
    people.sort_by_key(|(sim_id, _)| *sim_id);
    (table_id, people)
}

#[test]
fn honesty_setup_start_end_and_v39_save_roundtrip_work_across_wasm_boundary() {
    let mut handle = SimHandle::from_lot();
    let (table, people) = table_and_people(&mut handle);
    let host_entity = people[0].1;
    let host = host_entity.index_u32();
    let guest1 = people[1].1.index_u32();
    let guest2 = people[2].1.index_u32();

    for &(_, entity) in &people {
        let val = handle.honesty_of(entity.index_u32());
        assert!((1..=100).contains(&val), "honesty {val} in bounds");
    }
    assert_eq!(handle.honesty_of(u32::MAX), 0);

    let setup_bytes = handle.card_game_setup(host, table);
    assert!(!setup_bytes.is_empty(), "setup encoded");
    assert_eq!(setup_bytes[0], 1, "setup wire version 1");
    assert!(handle.card_game_setup(u32::MAX, table).is_empty());

    assert!(handle.start_card_game(host, table, &[guest1, guest2], 120));
    handle.tick();

    let active_bytes = handle.active_card_games();
    assert!(active_bytes.len() > 5);
    assert_eq!(active_bytes[0], 1);
    let host_bytes = handle.entity_card_game(host);
    assert!(!host_bytes.is_empty());
    assert!(handle.entity_card_game(u32::MAX).is_empty());

    // Roundtrip V40 save preserves active card session and honesty edits.
    handle
        .sim
        .world_mut()
        .entity_mut(host_entity)
        .insert(Honesty::new(7).unwrap());
    assert_eq!(handle.honesty_of(host), 7);

    let saved = handle.save_bytes();
    assert_eq!(
        u16::from_le_bytes([saved[SAVE_MAGIC.len()], saved[SAVE_MAGIC.len() + 1]]),
        terri_core::SAVE_SCHEMA_VERSION
    );
    let (decoded, tail) =
        postcard::take_from_bytes::<SaveSnapshotV41>(&saved[SAVE_HEADER_BYTES..]).unwrap();
    assert!(tail.is_empty());
    assert_eq!(decoded.honesty.len(), 1);
    let session = decoded
        .card_games
        .as_ref()
        .and_then(|cg| cg.sessions.first())
        .expect("saved session present");
    let session_id = session.session_id;

    // Truncated V40 tail and trailing byte are refused cleanly.
    let mut restored = SimHandle::from_lot();
    let baseline = restored.save_bytes();
    let mut truncated = saved.clone();
    truncated.pop();
    assert!(!restored.load_bytes(&truncated));
    assert_eq!(restored.save_bytes(), baseline);
    let mut trailing = saved.clone();
    trailing.push(0);
    assert!(!restored.load_bytes(&trailing));
    assert_eq!(restored.save_bytes(), baseline);

    assert!(restored.load_bytes(&saved));
    assert_eq!(restored.honesty_of(host), 7);
    assert!(!restored.entity_card_game(host).is_empty());

    // End game cleanly via split 64-bit session id.
    let lo = (session_id & 0xffff_ffff) as u32;
    let hi = ((session_id >> 32) & 0xffff_ffff) as u32;
    assert!(restored.end_card_game(lo, hi));
    restored.tick();
    assert!(restored.entity_card_game(host).is_empty());

    // V38 legacy save still loads cleanly and resets card games to None with default honesty.
    let v38_snap = restored.sim.save_snapshot_v38();
    let mut v38_bytes = SAVE_MAGIC.to_vec();
    v38_bytes.extend(38u16.to_le_bytes());
    v38_bytes.extend(postcard::to_allocvec(&v38_snap).unwrap());
    let mut v38_target = SimHandle::from_lot();
    assert!(v38_target.load_bytes(&v38_bytes));
    assert!(v38_target.entity_card_game(host).is_empty());
    let _ = v38_target.take_card_game_feedback();
    let _ = SimRng::from_seed(1);
    let _ = SimCommand::EndCardGame { session_id: 1 };
}

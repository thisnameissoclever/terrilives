//! Schema 39: personal honesty deviations, card-game sessions, cheat distrust,
//! queued card commands, and V38 backward-compatibility (issue #394).

use crate::{Content, SaveError, Sim};
use bevy_ecs::prelude::*;
use terri_core::{
    card_games::SavedCardPhase, Agent, Career, CommandQueue, Honesty, Needs, Relationships,
    SimCommand, SimId, SimRng, SmartObject, NEED_MAX,
};

fn dining_table(sim: &mut Sim) -> Entity {
    let pack = sim.world().resource::<Content>().0;
    sim.world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, obj)| pack.object(obj.0).id == "dining_table")
        .map(|(e, _)| e)
        .expect("shipped lot has a dining table")
}

fn sorted_agents(sim: &mut Sim) -> Vec<(SimId, Entity)> {
    let mut out: Vec<_> = sim
        .world_mut()
        .query_filtered::<(&SimId, Entity), With<Agent>>()
        .iter(sim.world())
        .map(|(id, e)| (*id, e))
        .collect();
    out.sort_unstable();
    out
}

fn free_from_work_and_illness(sim: &mut Sim) {
    crate::test_content::without_illness(sim);
    let people = sorted_agents(sim);
    for (_, e) in &people {
        sim.world_mut().entity_mut(*e).remove::<Career>();
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(*e) {
            *needs = Needs::all_at(NEED_MAX);
        }
    }
    if let Some(mut att) = sim
        .world_mut()
        .get_resource_mut::<crate::attendance::Attendance>()
    {
        *att = crate::attendance::Attendance::default();
    }
}

fn add_dining_chairs(sim: &mut Sim, table: Entity) {
    let pack = sim.world().resource::<Content>().0;
    let chair_idx = pack
        .objects
        .iter()
        .position(|o| o.id == "chair")
        .expect("chair object exists");
    let chair_id = terri_data::ObjectDefId(chair_idx as u32);
    let def = pack.object(chair_id);
    let pos = *sim.world().get::<terri_core::Position>(table).unwrap();
    for dx in [0.0_f32, 1.0_f32] {
        let origin = terri_core::Position {
            x: pos.x + dx,
            y: pos.y + 1.0,
        };
        sim.world_mut()
            .resource_mut::<terri_core::TileGrid>()
            .set_blocked(origin.x as usize, origin.y as usize, true);
        let entity = sim
            .world_mut()
            .spawn((origin, terri_core::SmartObject(chair_id)))
            .id();
        crate::apply_object_placement(
            sim.world_mut(),
            entity,
            def,
            origin,
            terri_core::Facing::NorthWest,
        );
    }
}

#[test]
fn mid_game_v39_save_before_and_after_cheat_preserves_state_and_prevents_double_penalty() {
    let mut live = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut live);
    let table = dining_table(&mut live);
    add_dining_chairs(&mut live, table);
    let people = sorted_agents(&mut live);
    let (cheater_id, cheater) = people[0];
    let (witness_id, witness) = people[1];
    let (missed_id, _) = people[2];

    live.world_mut()
        .entity_mut(cheater)
        .insert(Honesty::new(1).unwrap());
    live.world_mut()
        .entity_mut(witness)
        .insert(Honesty::new(92).unwrap());
    for (self_id, e) in &people {
        let mut rel = live
            .world()
            .get::<Relationships>(*e)
            .cloned()
            .unwrap_or_default();
        for (other_id, _) in &people {
            if other_id != self_id {
                rel.set(*other_id, 0.35);
            }
        }
        live.world_mut().entity_mut(*e).insert(rel);
    }

    // Build one seated baseline snapshot once and probe RNG seeds against it.
    let mut base = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut base);
    let base_table = dining_table(&mut base);
    add_dining_chairs(&mut base, base_table);
    let b_people = sorted_agents(&mut base);
    base.world_mut()
        .entity_mut(b_people[0].1)
        .insert(Honesty::new(1).unwrap());
    base.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: b_people[0].1.index_u32(),
            table: base_table.index_u32(),
            guests: vec![b_people[1].1.index_u32(), b_people[2].1.index_u32()],
            duration_ticks: 120,
        });
    base.flush_commands();
    for _ in 0..100 {
        if base
            .active_card_games()
            .first()
            .is_some_and(|g| g.phase == SavedCardPhase::Playing)
        {
            break;
        }
        base.tick();
    }
    assert_eq!(
        base.active_card_games().first().map(|g| g.phase),
        Some(SavedCardPhase::Playing),
        "seated baseline reached Playing: {:?}",
        base.active_card_games()
    );
    let seed = crate::card_games::find_cheat_seed_on_seated(&mut base, |cheat| {
        cheat.cheater_sim_id == cheater_id.0
            && cheat.witnesses.len() == 1
            && cheat.witnesses[0].sim_id == witness_id.0
            && cheat.missed.iter().any(|(id, _)| *id == missed_id.0)
    });
    live.world_mut()
        .insert_resource(crate::card_games::CardGames {
            state: terri_core::card_games::SavedCardGames {
                rng: SimRng::from_seed(seed),
                ..Default::default()
            },
            feedback: None,
        });
    live.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: cheater.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
            duration_ticks: 120,
        });
    live.flush_commands();

    // Save BEFORE cheat resolution (while seated in Playing, hand 0/1) and confirm exact replay.
    while live
        .active_card_games()
        .first()
        .is_none_or(|g| g.phase != SavedCardPhase::Playing || g.hand_number != 1)
    {
        live.tick();
    }
    let pre_cheat_save = live.try_save_snapshot_v39().expect("saves pre-cheat");
    assert_eq!(
        pre_cheat_save.honesty,
        vec![(cheater_id.0, 1), (witness_id.0, 92)]
    );
    let mut pre_loaded = Sim::new_from_shipped_lot();
    pre_loaded
        .load_snapshot_v39(pre_cheat_save.clone())
        .expect("loads pre-cheat");
    assert_eq!(pre_loaded.world_hash(), live.world_hash());
    assert_eq!(pre_loaded.honesty_of(cheater.index_u32()), Some(1));
    assert_eq!(pre_loaded.honesty_of(witness.index_u32()), Some(92));

    // Advance past caught cheat and save AGAIN to verify no double penalty on reload.
    for _ in 0..80 {
        live.tick();
        pre_loaded.tick();
        assert_eq!(pre_loaded.world_hash(), live.world_hash());
        if live
            .active_card_games()
            .first()
            .is_some_and(|g| g.resolved_cheat.is_some())
        {
            break;
        }
    }
    let feeling_after_catch = live
        .world()
        .get::<Relationships>(witness)
        .unwrap()
        .feeling(cheater_id);
    assert!(
        feeling_after_catch <= -0.20,
        "witness dropped to Dislikes: {feeling_after_catch}"
    );

    let post_cheat_save = live.try_save_snapshot_v39().expect("saves post-cheat");
    let mut post_loaded = Sim::new_from_shipped_lot();
    post_loaded
        .load_snapshot_v39(post_cheat_save.clone())
        .expect("loads post-cheat");
    assert_eq!(post_loaded.world_hash(), live.world_hash());
    let post_witness = sorted_agents(&mut post_loaded)[1].1;
    assert_eq!(
        post_loaded
            .world()
            .get::<Relationships>(post_witness)
            .unwrap()
            .feeling(cheater_id),
        feeling_after_catch,
        "reloading after cheat detection never applies a second penalty"
    );

    // Continue both runs past session end and confirm seats release identically.
    for _ in 0..100 {
        live.tick();
        post_loaded.tick();
        assert_eq!(post_loaded.world_hash(), live.world_hash());
    }
    assert!(live.active_card_games().is_empty());
    assert!(post_loaded.active_card_games().is_empty());
}

#[test]
fn queued_card_commands_and_v38_backward_compat_restore_cleanly() {
    let mut sim = Sim::new_from_shipped_lot();
    let table = dining_table(&mut sim);
    let people = sorted_agents(&mut sim);

    // V38 load works on clean world and leaves CardGames empty + Honesty at deterministic defaults.
    let v38 = sim.try_save_snapshot_v38().expect("saves v38");
    let mut from_v38 = Sim::new_from_shipped_lot();
    from_v38.load_snapshot_v38(v38).expect("loads v38 cleanly");
    assert!(from_v38.active_card_games().is_empty());
    assert_eq!(
        from_v38.honesty_of(people[0].1.index_u32()),
        Some(Honesty::initial(people[0].0).value())
    );

    // Interleaved commands across SetCommonIllness, StartCardGame, EndCardGame preserve exact queue order.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetCommonIllness { enabled: false });
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32()],
            duration_ticks: 60,
        });
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndCardGame { session_id: 9 });
    let snap = sim.try_save_snapshot_v39().expect("saves queued commands");
    assert_eq!(snap.queued_card_commands.len(), 2);

    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v39(snap.clone())
        .expect("loads queued commands");
    assert_eq!(reloaded.save_snapshot_v39(), snap);
    assert_eq!(reloaded.world_hash(), sim.world_hash());
}

#[test]
fn corrupt_v39_payloads_are_rejected_atomically() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = sorted_agents(&mut sim);
    let table = dining_table(&mut sim);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    sim.tick();

    let baseline_hash = sim.world_hash();
    let valid = sim.try_save_snapshot_v39().expect("saves valid");

    // 1. Out-of-bounds Honesty (0)
    let mut bad_honesty = valid.clone();
    bad_honesty.honesty = vec![(people[0].0 .0, 0)];
    assert!(matches!(
        sim.load_snapshot_v39(bad_honesty),
        Err(SaveError::InvalidValue)
    ));

    // 2. Session id == 0
    let mut bad_session_id = valid.clone();
    bad_session_id.card_games.as_mut().unwrap().sessions[0].session_id = 0;
    assert!(matches!(
        sim.load_snapshot_v39(bad_session_id),
        Err(SaveError::InvalidValue)
    ));

    // 3. Out-of-range dealer_index
    let mut bad_dealer = valid.clone();
    bad_dealer.card_games.as_mut().unwrap().sessions[0].dealer_index = 9;
    assert!(matches!(
        sim.load_snapshot_v39(bad_dealer),
        Err(SaveError::InvalidValue)
    ));

    // 4. Duplicate Sim in session
    let mut dup_sim = valid.clone();
    dup_sim.card_games.as_mut().unwrap().sessions[0].participants[1].sim = people[0].0;
    assert!(matches!(
        sim.load_snapshot_v39(dup_sim),
        Err(SaveError::InvalidValue)
    ));

    // 5. Overlong guest list in queued StartCardGame command
    let mut overlong_cmd = valid.clone();
    overlong_cmd.queued_card_commands.push((
        0,
        terri_core::card_games::SavedCardCommand::Start {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![0; crate::save::MAX_LIST_ENTRIES + 1],
            duration_ticks: 60,
        },
    ));
    assert!(matches!(
        sim.load_snapshot_v39(overlong_cmd),
        Err(SaveError::InvalidValue)
    ));

    // Live world stayed untouched through every refused load.
    assert_eq!(sim.world_hash(), baseline_hash);
}

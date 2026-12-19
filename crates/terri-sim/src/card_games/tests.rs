use super::*;
use crate::activity_log::{LogRecord, RECORD_WORDS};
use crate::relationship_effects::{RelationshipCause, RelationshipDiagnostics};
use crate::Sim;
use bevy_ecs::prelude::*;
use terri_core::card_games::{SavedCardPhase, SavedCheatMethod};
use terri_core::{
    Agent, Career, CommandQueue, Honesty, NeedId, Needs, Relationships, SimClock, SimCommand,
    SimId, SimRng, SmartObject, NEED_MAX,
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

fn people_sorted(sim: &mut Sim) -> Vec<(SimId, Entity)> {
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
    let people = people_sorted(sim);
    for (_, e) in &people {
        sim.world_mut()
            .entity_mut(*e)
            .remove::<Career>()
            .remove::<Target>()
            .remove::<Path>()
            .remove::<Eating>()
            .remove::<StepWork>()
            .remove::<ChainState>()
            .remove::<Reserved>()
            .remove::<Socialising>()
            .remove::<Wander>()
            .remove::<Restless>();
        if let Some(mut queue) = sim.world_mut().get_mut::<terri_core::IntentQueue>(*e) {
            queue.clear();
        }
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

fn sit_at_table(sim: &mut Sim, person: Entity, table: Entity) {
    let pack = sim.world().resource::<Content>().0;
    let obj_id = sim.world().get::<SmartObject>(table).unwrap().0;
    let sit = pack
        .object(obj_id)
        .interactions
        .iter()
        .position(|a| a.id == "sit_properly")
        .expect("dining table has sit_properly") as u32;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: person.index_u32(),
            object: table.index_u32(),
            interaction: sit,
        });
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
        sim.world_mut().resource_mut::<TileGrid>().set_blocked(
            origin.x as usize,
            origin.y as usize,
            true,
        );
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

fn find_seed_with<F>(cheater_honesty: u8, predicate: F) -> u64
where
    F: FnMut(&CardCheatView) -> bool,
{
    let mut base = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut base);
    let table = dining_table(&mut base);
    add_dining_chairs(&mut base, table);
    let people = people_sorted(&mut base);
    base.world_mut()
        .entity_mut(people[0].1)
        .insert(Honesty::new(cheater_honesty).unwrap());
    base.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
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
    find_cheat_seed_on_seated(&mut base, predicate)
}

#[test]
fn autonomous_card_game_starts_plays_warms_and_releases_seats() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    sim.set_activity_log_enabled(true);
    let people = people_sorted(&mut sim);
    for (_, e) in &people {
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(*e) {
            needs.set(NeedId::Social, 45.0);
            needs.set(NeedId::Fun, 45.0);
        }
    }
    // Pin RNG so the autonomous trigger fires promptly once tick >= 240.
    for seed in 1_u64..100 {
        let mut r = SimRng::from_seed(seed);
        if r.next_f32() < AUTONOMOUS_START_CHANCE {
            sim.world_mut().insert_resource(CardGames {
                state: SavedCardGames {
                    rng: SimRng::from_seed(seed),
                    ..Default::default()
                },
                feedback: None,
            });
            break;
        }
    }

    let mut started = false;
    let mut saw_playing = false;
    let mut saw_seated_projection = false;
    let mut finished = false;
    let mut seen_session_id = None;
    let mut max_hands = 0;

    sim.world_mut().resource_mut::<SimClock>().tick = AUTONOMOUS_START_MIN_TICK - 2;
    sim.tick();
    assert!(
        sim.active_card_games().is_empty(),
        "never starts before min tick"
    );

    for _ in 0..360 {
        sim.tick();
        if let Some(view) = sim.active_card_games().first().cloned() {
            started = true;
            assert!(view.autonomous);
            assert!(view.participants.len() >= 2);
            seen_session_id = Some(view.session_id);
            max_hands = max_hands.max(view.hand_number);
            if view.phase == SavedCardPhase::Playing {
                saw_playing = true;
                let host_entity = dining::entity(sim.world(), view.participants[0].entity).unwrap();
                if let Some(p) = projection(sim.world(), host_entity) {
                    assert_eq!(p.visual_action, crate::render_buffer::visual_action::SIT);
                    assert_eq!(p.activity, crate::render_buffer::activity::PLAYING_CARDS);
                    saw_seated_projection = true;
                }
            }
        } else if started {
            finished = true;
            break;
        }
    }

    assert!(
        started && saw_playing && saw_seated_projection && finished,
        "started={started}, saw_playing={saw_playing}, saw_seated_projection={saw_seated_projection}, finished={finished}"
    );
    assert!(seen_session_id.is_some());
    assert!(max_hands >= 2, "completed multiple hands, got {max_hands}");
    let table = dining_table(&mut sim);
    assert!(!uses_object(sim.world(), table.index_u32()));

    // Check everyone (even a zero-win player) warmed positively if no cheat ruined their view.
    let mut warmed_count = 0;
    for (id_a, e_a) in &people {
        let feeling_sum: f32 = people
            .iter()
            .filter(|(id_b, _)| id_b != id_a)
            .map(|(id_b, _)| {
                sim.world()
                    .get::<Relationships>(*e_a)
                    .map_or(0.0, |r| r.feeling(*id_b))
            })
            .sum();
        if feeling_sum > 0.0 {
            warmed_count += 1;
        }
    }
    assert!(warmed_count >= 2, "players warmed toward companions");

    // Activity log emitted CardGame records that are visible under Social filter (never hidden).
    let mut raw = Vec::new();
    sim.take_activity_log(&mut raw);
    let hidden: Vec<_> = raw
        .chunks_exact(RECORD_WORDS)
        .map(|w| LogRecord(w.try_into().unwrap()))
        .filter(|r| r.parent() == 0 && r.triggers() == 0)
        .collect();
    assert!(
        hidden.is_empty(),
        "every emitted log record is filterable: {hidden:?}"
    );
}

#[test]
fn shift_travel_buffer_allows_short_game_and_declines_longer_ones() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::test_content::without_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    let worker = people
        .iter()
        .find_map(|(_, e)| sim.world().get::<Career>(*e).map(|_| *e))
        .expect("shipped lot has an employed housemate");
    let host = people.iter().find(|(_, e)| *e != worker).unwrap().1;
    let next_shift =
        next_shift_tick(sim.world(), worker).expect("employed worker has upcoming shift");
    // Wind clock so shift is 125 ticks away: 1h (60 + 45 = 105) fits, 2h (120 + 45 = 165) declines.
    let target_tick = next_shift.saturating_sub(125);
    sim.world_mut().resource_mut::<SimClock>().tick = target_tick;

    let setup = sim
        .card_game_setup(host.index_u32(), table.index_u32())
        .expect("setup available");
    let worker_opt = setup
        .companions
        .iter()
        .find(|c| c.entity == worker.index_u32())
        .unwrap();
    assert!(
        worker_opt.available,
        "1h default duration fits before shift"
    );
    assert_eq!(worker_opt.next_shift_tick, Some(next_shift));

    // Attempt 2h (120 ticks): declined because 120 + 45 > 125.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: host.index_u32(),
            table: table.index_u32(),
            guests: vec![worker.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();
    assert!(sim.active_card_games().is_empty());
    let fb = sim
        .take_card_game_feedback()
        .expect("decline feedback surfaced");
    assert!(fb.contains("shift too soon"), "unexpected feedback: {fb}");

    // Attempt 1h (60 ticks): accepted!
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: host.index_u32(),
            table: table.index_u32(),
            guests: vec![worker.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    assert_eq!(sim.active_card_games().len(), 1);
    assert_eq!(sim.active_card_games()[0].planned_duration, 60);
}

#[test]
fn card_game_never_steals_diner_seat_or_yields_seat_until_done() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let chairs = dining::table_chairs_with_settings(sim.world(), table);
    assert!(chairs.len() >= 3);
    assert_eq!(
        free_table_chairs_releasing(sim.world(), table, &[]).len(),
        chairs.len(),
        "every placed chair initially free: {:?}",
        chairs
    );

    // Position person 0 right next to the table chair so nobody else claims a chair meanwhile.
    sim.world_mut()
        .entity_mut(people[0].1)
        .insert(terri_core::Position { x: 1.0, y: 2.0 });
    sit_at_table(&mut sim, people[0].1, table);
    for _ in 0..15 {
        sim.tick();
        if crate::dining::ordinary_sitting(sim.world(), people[0].1) == Some(table)
            && crate::seating::claim(sim.world(), people[0].1.index_u32()).is_some()
        {
            break;
        }
    }
    let diner_claim = crate::seating::claim(sim.world(), people[0].1.index_u32())
        .expect("diner claimed a real chair")
        .clone();
    let diner_chair = diner_claim.chair.expect("diner has chair");

    // Clear any transient autonomy started by non-diners during the diner's brief walk.
    for (_, e) in &people[1..] {
        crate::seating::release(sim.world_mut(), e.index_u32());
        sim.world_mut()
            .entity_mut(*e)
            .remove::<Target>()
            .remove::<Path>()
            .remove::<Eating>()
            .remove::<StepWork>()
            .remove::<ChainState>()
            .remove::<Reserved>()
            .remove::<Socialising>()
            .remove::<Wander>()
            .remove::<Restless>();
    }
    for (c, _, _) in &chairs {
        if c.index_u32() != diner_chair {
            sim.world_mut().entity_mut(*c).remove::<Reserved>();
        }
    }

    let free_now = free_table_chairs_releasing(sim.world(), table, &[]);
    assert!(
        !free_now
            .iter()
            .any(|(c, _, _)| c.index_u32() == diner_chair),
        "diner's chair must stay excluded from card game seats"
    );
    let setup = sim
        .card_game_setup(people[1].1.index_u32(), table.index_u32())
        .unwrap();
    assert_eq!(setup.free_chairs as usize, free_now.len());
    let chair_diag: Vec<_> = chairs
        .iter()
        .map(|(c, s, eps)| {
            (
                c.index_u32(),
                sim.world().get::<Reserved>(*c).is_some(),
                seating_object_in_use(sim.world(), c.index_u32()),
                dining_claims_chair(sim.world(), c.index_u32(), table.index_u32(), *s),
                eps.len(),
            )
        })
        .collect();
    assert_eq!(
        setup.free_chairs as usize,
        chairs.len() - 1,
        "chair_diag={chair_diag:?}"
    );

    // Start card game with people 1 & 2 on the remaining free chairs.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[1].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[2].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    let feedback = sim.take_card_game_feedback();
    let games = sim.active_card_games();
    let game = games
        .first()
        .unwrap_or_else(|| panic!("card game started cleanly, feedback={feedback:?}"));
    assert!(game.participants.iter().all(|p| p.chair != diner_chair));
    // Diner's claim stays untouched!
    assert_eq!(
        crate::seating::claim(sim.world(), people[0].1.index_u32()).and_then(|c| c.chair),
        Some(diner_chair)
    );
    // And dining chair loop cannot grab a chair held by card players.
    for p in &game.participants {
        assert!(uses_chair(sim.world(), p.chair));
    }
}

#[test]
fn witness_catches_cheat_and_drops_friendly_to_dislikes_while_other_stays_friendly() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let (cheater_id, cheater) = people[0];
    let (witness_id, witness) = people[1];
    let (missed_id, missed) = people[2];

    let seed = find_seed_with(1, |cheat| {
        cheat.cheater_sim_id == cheater_id.0
            && cheat.witnesses.len() == 1
            && cheat.witnesses[0].sim_id == witness_id.0
            && cheat.missed.iter().any(|(id, _)| *id == missed_id.0)
    });

    sim.world_mut()
        .entity_mut(cheater)
        .insert(Honesty::new(1).unwrap());
    for (self_id, e) in &people {
        let mut rel = sim
            .world()
            .get::<Relationships>(*e)
            .cloned()
            .unwrap_or_default();
        for (other_id, _) in &people {
            if other_id != self_id {
                rel.set(*other_id, 0.35); // Friendly
            }
        }
        sim.world_mut().entity_mut(*e).insert(rel);
    }
    sim.world_mut().insert_resource(CardGames {
        state: SavedCardGames {
            rng: SimRng::from_seed(seed),
            ..Default::default()
        },
        feedback: None,
    });
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: cheater.index_u32(),
            table: table.index_u32(),
            guests: vec![witness.index_u32(), missed.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();

    let mut caught_seen = false;
    let mut missed_log = Vec::new();
    for _ in 0..125 {
        sim.tick();
        for eff in sim.world().resource::<RelationshipDiagnostics>().effects() {
            if eff.affected == missed_id && eff.responsible == cheater_id {
                missed_log.push((eff.tick, eff.cause, eff.actual));
            }
        }
        if let Some(view) = sim.active_card_games().first() {
            if let Some(cheat) = &view.resolved_cheat {
                assert_eq!(cheat.witnesses.len(), 1);
                caught_seen = true;
                break;
            }
        }
    }
    assert!(caught_seen, "witness caught cheater");

    // Witness moved from Friendly (0.35) to Dislikes (<= -0.20 and > -0.60).
    let witness_feeling = sim
        .world()
        .get::<Relationships>(witness)
        .unwrap()
        .feeling(cheater_id);
    assert!(
        (-0.59..=-0.20).contains(&witness_feeling),
        "expected Dislikes range, got {witness_feeling}"
    );
    // Unaware companion stayed Friendly (>= 0.20) and holds zero distrust.
    let missed_feeling = sim
        .world()
        .get::<Relationships>(missed)
        .unwrap()
        .feeling(cheater_id);
    assert!(
        missed_feeling >= 0.35,
        "unaware companion unaffected: {missed_feeling}, log={missed_log:?}"
    );

    // Finish session, then confirm only witness refuses a rematch with cheater.
    for _ in 0..120 {
        if sim.active_card_games().is_empty() {
            break;
        }
        sim.tick();
    }
    assert!(sim.active_card_games().is_empty());

    let setup_with_cheater = sim
        .card_game_setup(cheater.index_u32(), table.index_u32())
        .unwrap();
    let witness_opt = setup_with_cheater
        .companions
        .iter()
        .find(|c| c.sim_id == witness_id.0)
        .unwrap();
    let missed_opt = setup_with_cheater
        .companions
        .iter()
        .find(|c| c.sim_id == missed_id.0)
        .unwrap();
    assert!(!witness_opt.available);
    assert!(matches!(
        witness_opt.reason,
        Some(CardDeclineReason::RefusedCheat { .. })
    ));
    assert!(
        missed_opt.available,
        "unaware companion remains welcome to play again: {:?}",
        missed_opt
    );

    // Trust recovery: when witness's feeling warms to >= 0.10, rematch refusal lifts!
    sim.world_mut()
        .get_mut::<Relationships>(witness)
        .unwrap()
        .set(cheater_id, TRUST_RECOVERY_FEELING);
    sim.tick();
    assert!(
        has_cheat_distrust(sim.world(), witness_id, cheater_id).is_none(),
        "distrust record cleared once trust reached TRUST_RECOVERY_FEELING"
    );
    let recovered_setup = sim
        .card_game_setup(cheater.index_u32(), table.index_u32())
        .unwrap();
    let recovered_witness = recovered_setup
        .companions
        .iter()
        .find(|c| c.sim_id == witness_id.0)
        .unwrap();
    assert!(
        !matches!(
            recovered_witness.reason,
            Some(CardDeclineReason::RefusedCheat { .. })
        ),
        "witness no longer refuses on cheating grounds: {:?}",
        recovered_witness
    );
}

#[test]
fn uncaught_cheat_leaves_no_penalty_and_two_witnesses_react_once_each() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let (cheater_id, cheater) = people[0];

    let uncaught_seed = find_seed_with(1, |cheat| {
        cheat.cheater_sim_id == cheater_id.0 && cheat.witnesses.is_empty()
    });
    sim.world_mut()
        .entity_mut(cheater)
        .insert(Honesty::new(1).unwrap());
    sim.world_mut().insert_resource(CardGames {
        state: SavedCardGames {
            rng: SimRng::from_seed(uncaught_seed),
            ..Default::default()
        },
        feedback: None,
    });
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: cheater.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();
    for _ in 0..125 {
        sim.tick();
        if sim
            .active_card_games()
            .first()
            .is_some_and(|g| g.resolved_cheat.is_some())
        {
            break;
        }
    }
    let cg = sim.world().resource::<CardGames>();
    let ev = cg.state.sessions[0]
        .resolved_cheat
        .as_ref()
        .expect("uncaught cheat logged internally");
    assert!(!ev.consequences_applied);
    assert!(cg.state.distrust.is_empty());
    assert_eq!(sim.active_card_games().len(), 1);

    // Now test MarkedCard with two independent witnesses reacting once each.
    let mut two_witness_sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut two_witness_sim);
    let p2 = people_sorted(&mut two_witness_sim);
    let tbl2 = dining_table(&mut two_witness_sim);
    add_dining_chairs(&mut two_witness_sim, tbl2);
    let seed2 = find_seed_with(1, |cheat| {
        cheat.cheater_sim_id == p2[0].0 .0
            && cheat.method == SavedCheatMethod::MarkedCard
            && cheat.witnesses.len() == 2
    });
    two_witness_sim
        .world_mut()
        .entity_mut(p2[0].1)
        .insert(Honesty::new(1).unwrap());
    two_witness_sim.world_mut().insert_resource(CardGames {
        state: SavedCardGames {
            rng: SimRng::from_seed(seed2),
            ..Default::default()
        },
        feedback: None,
    });
    two_witness_sim
        .world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: p2[0].1.index_u32(),
            table: tbl2.index_u32(),
            guests: vec![p2[1].1.index_u32(), p2[2].1.index_u32()],
            duration_ticks: 120,
        });
    two_witness_sim.flush_commands();
    let mut total_cheat_effects = 0usize;
    for _ in 0..140 {
        two_witness_sim.tick();
        total_cheat_effects += two_witness_sim
            .world()
            .resource::<RelationshipDiagnostics>()
            .effects()
            .iter()
            .filter(|e| e.cause == RelationshipCause::CardGameCheat)
            .count();
    }
    assert_eq!(
        total_cheat_effects, 2,
        "exactly one CardGameCheat penalty per witness across entire session"
    );
}

#[test]
fn honesty_controls_cheat_rarity_and_single_cheat_cap() {
    let mut base = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut base);
    let table = dining_table(&mut base);
    add_dining_chairs(&mut base, table);
    let base_people = people_sorted(&mut base);
    base.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: base_people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![base_people[1].1.index_u32(), base_people[2].1.index_u32()],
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
        "honesty baseline reached Playing: {:?}",
        base.active_card_games()
    );
    let saved_session = base.world().resource::<CardGames>().state.sessions[0].clone();
    let hand_len = hand_ticks(base.world());
    let mut dishonest_cheats = 0u32;
    let mut honest_cheats = 0u32;
    let mut trial_session = saved_session.clone();
    for seed in 1_u64..120 {
        for (honesty_val, bucket) in [(1_u8, &mut dishonest_cheats), (100_u8, &mut honest_cheats)] {
            let people = people_sorted(&mut base);
            for (_, e) in &people {
                base.world_mut()
                    .entity_mut(*e)
                    .insert(Honesty::new(honesty_val).unwrap());
            }
            {
                let mut cg = base.world_mut().resource_mut::<CardGames>();
                cg.state.distrust.clear();
                cg.state.rng = SimRng::from_seed(seed);
            }
            trial_session.clone_from(&saved_session);
            let mut recorded_hand: Option<u16> = None;
            for _ in 0..4 {
                complete_hand(base.world_mut(), &mut trial_session, hand_len);
                if let Some(cheat) = &trial_session.resolved_cheat {
                    if let Some(hand) = recorded_hand {
                        // Never a second cheat event in the same session.
                        assert_eq!(cheat.hand_number, hand);
                    } else {
                        recorded_hand = Some(cheat.hand_number);
                        *bucket += 1;
                    }
                }
            }
        }
    }
    assert!(
        dishonest_cheats > honest_cheats * 3,
        "dishonest ({dishonest_cheats}) should cheat far more than honest ({honest_cheats})"
    );
}

#[test]
fn interruptions_shift_need_order_death_and_table_removal_release_cleanly() {
    // 1. Shift reassignment mid-game releases worker while remaining two continue.
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
            duration_ticks: 180,
        });
    sim.flush_commands();
    for _ in 0..35 {
        sim.tick();
    }
    assert_eq!(sim.active_card_games()[0].participants.len(), 3);
    // Assign a career whose shift starts inside travel buffer so player 2 leaves cleanly.
    let pack = sim.world().resource::<Content>().0;
    let first_career_row = pack.career_paths[0].levels[0];
    sim.world_mut()
        .entity_mut(people[2].1)
        .insert(Career(first_career_row));
    if let Some((start, _)) = crate::shifts::next_start(
        sim.world(),
        pack,
        people[2].1,
        sim.world().resource::<SimClock>().tick,
        7,
    ) {
        sim.world_mut().resource_mut::<SimClock>().tick = start.saturating_sub(20);
        // Push end_tick forward so session didn't already expire during clock jump.
        if let Some(mut cg) = sim.world_mut().get_resource_mut::<CardGames>() {
            cg.state.sessions[0].end_tick = start + 100;
        }
        sim.tick();
        assert_eq!(sim.active_card_games()[0].participants.len(), 2);
        assert!(sim.active_card_games()[0]
            .participants
            .iter()
            .all(|p| p.sim_id != people[2].0 .0));
    }

    // 2. Shared panel identity across all participants & table, then urgent need departure.
    let g_by_table = sim.entity_card_game(table.index_u32()).unwrap();
    let g_by_p0 = sim.entity_card_game(people[0].1.index_u32()).unwrap();
    let g_by_p1 = sim.entity_card_game(people[1].1.index_u32()).unwrap();
    assert_eq!(g_by_table.session_id, g_by_p0.session_id);
    assert_eq!(g_by_table.session_id, g_by_p1.session_id);
    // Sale is refused while table is in use for cards.
    assert!(matches!(
        crate::placement::sale::validate_sale(sim.world(), table.index_u32()),
        Err(crate::placement::PlacementRefusal::InUse)
    ));

    sim.world_mut()
        .get_mut::<Needs>(people[0].1)
        .unwrap()
        .set(NeedId::Hunger, 5.0);
    sim.tick();
    // Dropping from 2 to 1 ends the whole game cleanly.
    assert!(sim.active_card_games().is_empty());
    assert!(!uses_object(sim.world(), table.index_u32()));

    // 3. Death and table despawn during a game release cleanly.
    free_from_work_and_illness(&mut sim);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    assert_eq!(sim.active_card_games().len(), 1);
    crate::mortality::remove_person(sim.world_mut(), people[1].1);
    assert!(sim.active_card_games().is_empty());

    // 4. Despawning the table while gathering/playing clears sessions on maintain.
    let alive = people_sorted(&mut sim);
    if alive.len() >= 2 {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::StartCardGame {
                host: alive[0].1.index_u32(),
                table: table.index_u32(),
                guests: vec![alive[1].1.index_u32()],
                duration_ticks: 60,
            });
        sim.flush_commands();
        assert_eq!(sim.active_card_games().len(), 1);
        sim.world_mut().despawn(table);
        sim.tick();
        assert!(sim.active_card_games().is_empty());
    }
}

#[test]
fn end_card_game_command_and_player_order_preempt_cleanly() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();
    let sid = sim.active_card_games()[0].session_id;

    // Give person 2 a fridge order -> leaves card game while 0 & 1 keep playing.
    let pack = sim.world().resource::<Content>().0;
    let fridge = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| pack.object(o.0).id == "fridge")
        .map(|(e, _)| e)
        .unwrap();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: people[2].1.index_u32(),
            object: fridge.index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    sim.tick();
    assert_eq!(sim.active_card_games()[0].participants.len(), 2);

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::EndCardGame { session_id: sid });
    sim.flush_commands();
    assert!(sim.active_card_games().is_empty());
}

#[test]
fn world_hash_is_causal_over_honesty_and_card_game_fields() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);

    let base_hash = sim.world_hash();
    let next_val = if sim.honesty_of(people[0].1.index_u32()).unwrap() == 17 {
        18
    } else {
        17
    };
    sim.world_mut()
        .entity_mut(people[0].1)
        .insert(Honesty::new(next_val).unwrap());
    assert_ne!(sim.world_hash(), base_hash);

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    let playing_hash = sim.world_hash();
    sim.world_mut().resource_mut::<CardGames>().state.sessions[0].hand_number += 1;
    assert_ne!(sim.world_hash(), playing_hash);
}

fn find_object_action(
    sim: &mut Sim,
    activity: terri_data::CompiledActivity,
) -> (Entity, terri_core::ObjectDefId, u32) {
    let pack = sim.world().resource::<Content>().0;
    sim.world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find_map(|(entity, obj)| {
            pack.object(obj.0)
                .interactions
                .iter()
                .position(|a| a.activity == Some(activity))
                .map(|idx| (entity, obj.0, idx as u32))
        })
        .unwrap_or_else(|| panic!("shipped lot has interaction with activity {activity:?}"))
}

#[test]
fn player_invite_interrupts_leisure_reading_fetch_and_casual_chat_cleanly() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);

    // 1. Companion 1 is actively watching TV (leisure Eating + Target + Reserved + PhysicalClaim).
    let (tv, tv_def, tv_act) =
        find_object_action(&mut sim, terri_data::CompiledActivity::WatchingTv);
    let tv_seat = sim
        .world()
        .resource::<Content>()
        .0
        .object(tv_def)
        .seats
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let tv_target = terri_core::Target {
        object: tv,
        interaction: tv_act,
    };
    sim.world_mut().entity_mut(tv).insert(Reserved);
    sim.world_mut().entity_mut(people[1].1).insert((
        tv_target,
        Eating {
            object: tv_def,
            interaction: tv_act,
            remaining_ticks: 30,
        },
        crate::seating::PhysicalClaim {
            furniture: tv,
            seat: tv_seat,
            target: tv_target,
            all: false,
        },
    ));

    // 2. Companion 2 has an autonomous ReadingJourney in Fetch (BookLibrary reservation) +
    //    host (people[0]) was casually chatting/approaching people[2] under Autonomous owner.
    let (shelf, read_act) = {
        let pack = sim.world().resource::<Content>().0;
        sim.world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find_map(|(entity, obj)| {
                pack.object(obj.0)
                    .interactions
                    .iter()
                    .position(|a| a.book_reading)
                    .map(|idx| (entity, idx as u32))
            })
            .expect("shipped lot has a bookcase with book_reading")
    };
    let shelf_origin = terri_core::Target {
        object: shelf,
        interaction: read_act,
    };
    let plan = crate::reading::plans(sim.world_mut(), people[2].1, shelf_origin, None)
        .into_iter()
        .next()
        .expect("bookcase reading plan available");
    let book_copy = plan.copy;
    assert!(crate::reading::commit_plan(
        sim.world_mut(),
        people[2].1,
        shelf_origin,
        None,
        plan
    ));
    let pack = sim.world().resource::<Content>().0;
    let casual_chat = pack
        .social
        .iter()
        .position(|s| !crate::fights::is_fight(s))
        .expect("shipped pack has casual social") as u32;
    sim.world_mut().entity_mut(people[2].1).insert(Reserved);
    sim.world_mut().entity_mut(people[0].1).insert((
        terri_core::Target {
            object: people[2].1,
            interaction: casual_chat,
        },
        Socialising {
            partner: people[2].1,
            interaction: casual_chat,
            remaining_ticks: 20,
        },
    ));

    // Setup view sees host and both interrupted companions as available!
    let setup = sim
        .card_game_setup(people[0].1.index_u32(), table.index_u32())
        .expect("setup available");
    assert_eq!(setup.host_reason, None);
    for guest_idx in [1, 2] {
        let opt = setup
            .companions
            .iter()
            .find(|c| c.sim_id == people[guest_idx].0 .0)
            .unwrap();
        assert!(
            opt.available && opt.reason.is_none(),
            "companion {} should be interruptible for invite: {:?}",
            opt.name,
            opt
        );
    }

    // Autonomous start can interrupt unordered solo casual TV watching, while
    // strictly respecting ReadingJourney/Socialising.
    assert_eq!(
        person_decline_reason_for(sim.world(), people[1].1, Some(60), 0.0, &[], true),
        None
    );
    assert_eq!(
        person_decline_reason_for(sim.world(), people[2].1, Some(60), 0.0, &[], true),
        Some(CardDeclineReason::Busy)
    );

    // Execute player invitation and verify clean cleanup + valid live game + save roundtrip.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    let feedback = sim.take_card_game_feedback();
    assert_eq!(sim.active_card_games().len(), 1, "feedback={feedback:?}");
    assert!(
        sim.world().get::<Reserved>(tv).is_none(),
        "TV Reserved released"
    );
    assert!(
        sim.world()
            .get::<crate::seating::PhysicalClaim>(people[1].1)
            .is_none(),
        "TV PhysicalClaim released"
    );
    assert!(
        sim.world()
            .get::<crate::reading::ReadingJourney>(people[2].1)
            .is_none(),
        "Fetch ReadingJourney finished"
    );
    let book_borrower = sim
        .world()
        .resource::<crate::books::BookLibrary>()
        .copy(book_copy)
        .and_then(|c| c.borrower);
    assert!(
        book_borrower.is_none(),
        "BookLibrary reservation released: {book_borrower:?}"
    );
    assert!(
        sim.world().get::<Socialising>(people[0].1).is_none()
            && sim.world().get::<Reserved>(people[2].1).is_none(),
        "Casual chat and partner Reserved released"
    );
    validate_live(sim.world()).expect("live state valid after interrupting leisure/fetch/chat");

    let snap = sim
        .try_save_snapshot_v39()
        .expect("V39 snapshot captures cleanly");
    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v39(snap)
        .expect("V39 roundtrip succeeds after invite");
    assert_eq!(reloaded.active_card_games().len(), 1);
}

#[test]
fn player_invite_declines_busy_commitments() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let guest = people[1].1;
    let peers = [people[0].0, people[1].0];

    let check_busy = |sim: &Sim, label: &str| {
        let reason = person_decline_reason_for(sim.world(), guest, Some(60), 0.0, &peers, false);
        assert_eq!(
            reason,
            Some(CardDeclineReason::Busy),
            "{label} should decline player invite as Busy, got {reason:?}"
        );
    };

    // 1. Queued player IntentQueue order.
    let (fridge, _, _) = find_object_action(&mut sim, terri_data::CompiledActivity::Eating);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: guest.index_u32(),
            object: fridge.index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    check_busy(&sim, "IntentQueue order");
    sim.world_mut()
        .get_mut::<IntentQueue>(guest)
        .unwrap()
        .clear();

    // 2. Active Eating activities (Eating meal, UsingToilet, Showering).
    for activity in [
        terri_data::CompiledActivity::Eating,
        terri_data::CompiledActivity::UsingToilet,
        terri_data::CompiledActivity::Showering,
    ] {
        let (_, def_id, act) = find_object_action(&mut sim, activity);
        sim.world_mut().entity_mut(guest).insert(Eating {
            object: def_id,
            interaction: act,
            remaining_ticks: 10,
        });
        check_busy(&sim, &format!("Eating({activity:?})"));
        sim.world_mut().entity_mut(guest).remove::<Eating>();
    }

    // 3. ReadingStage::Read (actively holding/reading a book).
    let (shelf, read_act) = {
        let pack = sim.world().resource::<Content>().0;
        sim.world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find_map(|(entity, obj)| {
                pack.object(obj.0)
                    .interactions
                    .iter()
                    .position(|a| a.book_reading)
                    .map(|idx| (entity, idx as u32))
            })
            .unwrap()
    };
    let origin = terri_core::Target {
        object: shelf,
        interaction: read_act,
    };
    let plan = crate::reading::plans(sim.world_mut(), guest, origin, None)
        .into_iter()
        .next()
        .unwrap();
    assert!(crate::reading::commit_plan(
        sim.world_mut(),
        guest,
        origin,
        None,
        plan
    ));
    sim.world_mut()
        .get_mut::<crate::reading::ReadingJourney>(guest)
        .unwrap()
        .stage = terri_core::save_v6::ReadingStage::Read;
    check_busy(&sim, "ReadingStage::Read");
    sim.world_mut()
        .entity_mut(guest)
        .remove::<crate::reading::ReadingJourney>();

    // 4. ChainState, ChoreWork, PoolEpisode, BathEpisode.
    sim.world_mut().entity_mut(guest).insert(ChainState {
        chain: 0,
        step: 0,
        fumble_scale: 1.0,
    });
    check_busy(&sim, "ChainState");
    sim.world_mut().entity_mut(guest).remove::<ChainState>();

    sim.world_mut()
        .entity_mut(guest)
        .insert(terri_core::chores::ChoreWork);
    check_busy(&sim, "ChoreWork");
    sim.world_mut()
        .entity_mut(guest)
        .remove::<terri_core::chores::ChoreWork>();

    sim.world_mut()
        .entity_mut(guest)
        .insert(crate::pool::PoolEpisode {
            pool: fridge,
            phase: 2,
            elapsed: 1,
            exit_origin: 0,
            interrupted: false,
            approach: (0, 0),
            place: None,
        });
    check_busy(&sim, "PoolEpisode");
    sim.world_mut()
        .entity_mut(guest)
        .remove::<crate::pool::PoolEpisode>();

    sim.world_mut()
        .entity_mut(guest)
        .insert(crate::bath::BathEpisode {
            tub: fridge,
            interaction: 0,
            toy: 1,
            total: 30,
            elapsed: 5,
        });
    check_busy(&sim, "BathEpisode");
    sim.world_mut()
        .entity_mut(guest)
        .remove::<crate::bath::BathEpisode>();

    // 5. Fight Socialising + verify StartCardGame surfaces feedback cleanly.
    let fight_idx = sim
        .world()
        .resource::<Content>()
        .0
        .social
        .iter()
        .position(crate::fights::is_fight)
        .expect("pack has fight") as u32;
    sim.world_mut().entity_mut(guest).insert(Socialising {
        partner: people[2].1,
        interaction: fight_idx,
        remaining_ticks: 15,
    });
    check_busy(&sim, "Socialising(Fight)");

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![guest.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    assert!(sim.active_card_games().is_empty());
    assert!(sim
        .take_card_game_feedback()
        .is_some_and(|msg| msg.contains("is busy right now")));
}

#[test]
fn family_witness_with_opinion_above_recovery_threshold_does_not_record_refusal() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let (cheater_id, cheater) = people[0];
    let (witness_id, witness) = people[1];
    let (missed_id, missed) = people[2];

    let seed = find_seed_with(1, |cheat| {
        cheat.cheater_sim_id == cheater_id.0
            && cheat.witnesses.len() == 1
            && cheat.witnesses[0].sim_id == witness_id.0
            && cheat.missed.iter().any(|(id, _)| *id == missed_id.0)
    });

    sim.world_mut()
        .entity_mut(cheater)
        .insert(Honesty::new(1).unwrap());
    sim.world_mut()
        .get_resource_or_insert_with(terri_core::layout::FamilyTies::default)
        .set(
            cheater_id.0,
            witness_id.0,
            Some(terri_core::layout::Relation::Sibling),
        );
    for (self_id, e) in &people {
        let mut rel = sim
            .world()
            .get::<Relationships>(*e)
            .cloned()
            .unwrap_or_default();
        for (other_id, _) in &people {
            if other_id != self_id {
                rel.set(*other_id, 0.65);
            }
        }
        sim.world_mut().entity_mut(*e).insert(rel);
    }
    sim.world_mut().insert_resource(CardGames {
        state: SavedCardGames {
            rng: SimRng::from_seed(seed),
            ..Default::default()
        },
        feedback: None,
    });
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: cheater.index_u32(),
            table: table.index_u32(),
            guests: vec![witness.index_u32(), missed.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();

    let mut caught_after = None;
    for _ in 0..125 {
        sim.tick();
        if let Some(view) = sim.active_card_games().first() {
            if let Some(cheat) = &view.resolved_cheat {
                caught_after = Some(cheat.witnesses[0].after_feeling);
                break;
            }
        }
    }
    let after = caught_after.expect("family witness caught cheat");
    assert!(
        after >= TRUST_RECOVERY_FEELING,
        "family-softened drop kept feeling >= {TRUST_RECOVERY_FEELING}, got {after}"
    );
    assert!(
        has_cheat_distrust(sim.world(), witness_id, cheater_id).is_none(),
        "no distrust record should be stored when after_feeling >= {TRUST_RECOVERY_FEELING}"
    );

    for _ in 0..120 {
        if sim.active_card_games().is_empty() {
            break;
        }
        sim.tick();
    }
    let setup = sim
        .card_game_setup(cheater.index_u32(), table.index_u32())
        .unwrap();
    let witness_opt = setup
        .companions
        .iter()
        .find(|c| c.sim_id == witness_id.0)
        .unwrap();
    assert!(
        witness_opt.available,
        "witness remains eligible without a lingering refusal: {witness_opt:?}"
    );
}

#[test]
fn seated_players_receive_chair_comfort_scaled_by_personality() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    for _ in 0..100 {
        if sim
            .active_card_games()
            .first()
            .is_some_and(|g| g.phase == SavedCardPhase::Playing)
        {
            break;
        }
        sim.tick();
    }
    let game = sim.active_card_games().into_iter().next().unwrap();
    assert_eq!(game.phase, SavedCardPhase::Playing);

    let pack = sim.world().resource::<Content>().0;
    let mut chair_rates = Vec::new();
    for (idx, p) in game.participants.iter().enumerate() {
        let person = dining::entity(sim.world(), p.entity).unwrap();
        let chair = dining::entity(sim.world(), p.chair).unwrap();
        let obj = sim.world().get::<SmartObject>(chair).unwrap().0;
        let rate = pack.object(obj).seat_comfort_rate();
        assert!(rate > 0.0, "chair has positive authored comfort rate");
        let comfort_scale = if idx == 0 { 1.5_f32 } else { 0.8_f32 };
        let social_scale = 1.0_f32;
        let fun_scale = 1.0_f32;
        let mut pers = sim
            .world_mut()
            .get_mut::<Personality>(person)
            .expect("person has Personality");
        pers.satisfaction[NeedId::Comfort.index()] = comfort_scale;
        pers.satisfaction[NeedId::Social.index()] = social_scale;
        pers.satisfaction[NeedId::Fun.index()] = fun_scale;
        sim.world_mut()
            .entity_mut(person)
            .insert(Needs::all_at(30.0));
        chair_rates.push((person, rate * comfort_scale));
    }

    super::tick(sim.world_mut());

    for (person, expected_comfort_gain) in chair_rates {
        let needs = sim.world().get::<Needs>(person).unwrap();
        let comfort = needs.get(NeedId::Comfort);
        assert!(
            (comfort - (30.0 + expected_comfort_gain)).abs() < 1e-4,
            "expected comfort {}, got {comfort}",
            30.0 + expected_comfort_gain
        );
        assert!((needs.get(NeedId::Social) - 30.55).abs() < 1e-4);
        assert!((needs.get(NeedId::Fun) - 30.30).abs() < 1e-4);
    }
}

#[test]
fn player_invite_declines_pre_arrival_walks_to_non_interruptible_objects() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let guest = people[1].1;
    let peers = [people[0].0, people[1].0];

    for activity in [
        terri_data::CompiledActivity::UsingToilet,
        terri_data::CompiledActivity::Sleeping,
    ] {
        let (target_obj, _, act) = find_object_action(&mut sim, activity);
        sim.world_mut().entity_mut(guest).insert(Target {
            object: target_obj,
            interaction: act,
        });
        assert_eq!(
            person_decline_reason_for(sim.world(), guest, Some(60), 0.0, &peers, false),
            Some(CardDeclineReason::Busy),
            "walk toward {activity:?} must decline player invite"
        );
        sim.world_mut().entity_mut(guest).remove::<Target>();
    }

    let (tv, _, tv_act) = find_object_action(&mut sim, terri_data::CompiledActivity::WatchingTv);
    sim.world_mut().entity_mut(guest).insert(Target {
        object: tv,
        interaction: tv_act,
    });
    assert_eq!(
        person_decline_reason_for(sim.world(), guest, Some(60), 0.0, &peers, false),
        None,
        "walk toward TV leisure stays interruptible for player invite"
    );
}

#[test]
fn host_leaving_three_player_session_reassigns_host_and_keeps_saves_valid() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);
    let people = people_sorted(&mut sim);

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32(), people[2].1.index_u32()],
            duration_ticks: 120,
        });
    sim.flush_commands();

    let (host_sim, guest1_sim) = (people[0].0, people[1].0);
    {
        let mut cg = sim.world_mut().resource_mut::<CardGames>();
        let sess = &mut cg.state.sessions[0];
        assert_eq!(sess.host, host_sim);
        assert_eq!(sess.participants.len(), 3);
        sess.last_winner = Some(host_sim);
    }

    // Leaving via leave_session (remove_sim_from_sessions) leaves 2 players.
    leave_session(sim.world_mut(), people[0].1);
    {
        let cg = sim.world().resource::<CardGames>();
        let sess = &cg.state.sessions[0];
        assert_eq!(sess.participants.len(), 2);
        assert_eq!(sess.host, guest1_sim);
        assert_eq!(sess.last_winner, None);
    }
    validate_live(sim.world()).expect("live state valid after host leaves via leave_session");
    let snap = sim
        .try_save_snapshot_v39()
        .expect("V39 snapshot captures after leave_session");
    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v39(snap)
        .expect("V39 roundtrip succeeds after host leave_session");
    assert_eq!(reloaded.active_card_games().len(), 1);

    // Departing host via maintain() while 2 guests remain must also reassign host.
    let mut sim2 = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim2);
    let table2 = dining_table(&mut sim2);
    add_dining_chairs(&mut sim2, table2);
    let p2 = people_sorted(&mut sim2);
    sim2.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: p2[0].1.index_u32(),
            table: table2.index_u32(),
            guests: vec![p2[1].1.index_u32(), p2[2].1.index_u32()],
            duration_ticks: 120,
        });
    sim2.flush_commands();
    {
        let mut cg = sim2.world_mut().resource_mut::<CardGames>();
        let sess = &mut cg.state.sessions[0];
        sess.last_winner = Some(p2[0].0);
    }
    if let Some(mut needs) = sim2.world_mut().get_mut::<Needs>(p2[0].1) {
        needs.set(NeedId::Hunger, 0.0);
    }
    maintain(sim2.world_mut());
    {
        let cg = sim2.world().resource::<CardGames>();
        let sess = &cg.state.sessions[0];
        assert_eq!(sess.participants.len(), 2);
        assert_eq!(sess.host, p2[1].0);
        assert_eq!(sess.last_winner, None);
    }
    validate_live(sim2.world()).expect("live state valid after host departs in maintain");
    let snap2 = sim2
        .try_save_snapshot_v39()
        .expect("V39 snapshot captures after maintain");
    let mut reloaded2 = Sim::new_from_shipped_lot();
    reloaded2
        .load_snapshot_v39(snap2)
        .expect("V39 roundtrip succeeds after maintain host departure");
    assert_eq!(reloaded2.active_card_games()[0].participants.len(), 2);
}

#[test]
fn shipped_starter_table_setup_and_start_work_without_extra_chairs() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);

    let view = setup_view(sim.world(), people[0].1.index_u32(), table.index_u32())
        .expect("starter lot dining table returns setup view");
    assert_eq!(view.free_chairs, 2);
    assert_eq!(view.host_reason, None);

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::StartCardGame {
            host: people[0].1.index_u32(),
            table: table.index_u32(),
            guests: vec![people[1].1.index_u32()],
            duration_ticks: 60,
        });
    sim.flush_commands();
    assert_eq!(sim.active_card_games().len(), 1);
    assert_eq!(sim.active_card_games()[0].participants.len(), 2);
}

#[test]
fn setup_view_reports_host_busy_before_no_seat_when_host_holds_chair_to_read() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    let host = people[0].1;
    let peer = people[1].1;

    let chairs = dining::table_chairs_with_settings(sim.world(), table);
    assert_eq!(
        chairs.len(),
        2,
        "shipped lot dining table has two end chairs"
    );
    let held_chair = chairs[0].0;

    let (shelf, read_act) = {
        let pack = sim.world().resource::<Content>().0;
        sim.world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find_map(|(entity, obj)| {
                pack.object(obj.0)
                    .interactions
                    .iter()
                    .position(|a| a.book_reading)
                    .map(|idx| (entity, idx as u32))
            })
            .unwrap()
    };
    let origin = terri_core::Target {
        object: shelf,
        interaction: read_act,
    };
    let plan = crate::reading::plans(sim.world_mut(), host, origin, None)
        .into_iter()
        .next()
        .unwrap();
    assert!(crate::reading::commit_plan(
        sim.world_mut(),
        host,
        origin,
        None,
        plan
    ));
    if let Some(old_seat) = sim
        .world()
        .get::<crate::reading::ReadingJourney>(host)
        .and_then(|j| j.seat.as_ref().map(|(e, _)| *e))
    {
        sim.world_mut().entity_mut(old_seat).remove::<Reserved>();
        crate::seating::release(sim.world_mut(), host.index_u32());
    }
    sim.world_mut().entity_mut(host).insert(Target {
        object: held_chair,
        interaction: 0,
    });
    crate::seating::install(sim.world_mut(), host, held_chair, 0, false);
    sim.world_mut().entity_mut(held_chair).insert(Reserved);
    sim.world_mut()
        .get_mut::<crate::reading::ReadingJourney>(host)
        .unwrap()
        .stage = terri_core::save_v6::ReadingStage::Travel;

    let host_view = setup_view(sim.world(), host.index_u32(), table.index_u32()).unwrap();
    assert_eq!(host_view.free_chairs, 1);
    assert_eq!(host_view.host_reason, Some(CardDeclineReason::Busy));

    let peer_view = setup_view(sim.world(), peer.index_u32(), table.index_u32()).unwrap();
    assert_eq!(peer_view.free_chairs, 1);
    assert_eq!(peer_view.host_reason, Some(CardDeclineReason::NoSeat));
}

#[test]
fn low_social_and_fun_never_block_cards_and_social_fills_strongly() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);

    for &(_, person) in &people {
        if let Some(mut pers) = sim.world_mut().get_mut::<Personality>(person) {
            pers.satisfaction[NeedId::Social.index()] = 1.0;
            pers.satisfaction[NeedId::Fun.index()] = 1.0;
        }
        let mut needs = Needs::all_at(80.0);
        needs.set(NeedId::Social, 5.0);
        needs.set(NeedId::Fun, 5.0);
        sim.world_mut().entity_mut(person).insert(needs);
    }

    // Critical bodily need still blocks, whereas critical Social/Fun never blocks.
    assert_eq!(
        person_decline_reason_for(sim.world(), people[0].1, Some(120), 0.0, &[], true),
        None
    );

    assert!(start_from_command(
        sim.world_mut(),
        people[0].1.index_u32(),
        table.index_u32(),
        vec![people[1].1.index_u32()],
        120,
    ));
    for _ in 0..75 {
        sim.tick();
    }
    for &(_, person) in &people[..2] {
        let needs = sim.world().get::<Needs>(person).unwrap();
        assert!(
            needs.get(NeedId::Social) > 35.0,
            "card game must substantially fill Social (got {})",
            needs.get(NeedId::Social)
        );
        assert!(
            needs.get(NeedId::Fun) > 20.0,
            "card game must substantially fill Fun (got {})",
            needs.get(NeedId::Fun)
        );
    }
}

#[test]
fn autonomous_card_game_interrupts_casual_tv_and_prioritizes_low_social() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);

    let tv = {
        let pack = sim.world().resource::<Content>().0;
        sim.world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, obj)| pack.object(obj.0).id == "television")
            .expect("shipped tv")
            .0
    };
    let watch_tv = {
        let pack = sim.world().resource::<Content>().0;
        let obj = sim.world().get::<SmartObject>(tv).unwrap().0;
        pack.object(obj)
            .interactions
            .iter()
            .position(|a| a.id == "watch_tv")
            .unwrap() as u32
    };

    for (idx, &(_, person)) in people.iter().enumerate() {
        let mut needs = Needs::all_at(85.0);
        needs.set(NeedId::Social, if idx == 0 { 12.0 } else { 72.0 });
        sim.world_mut().entity_mut(person).insert(needs);
    }

    // Companion 1 is casually watching TV (no player IntentQueue).
    let tv_obj = sim.world().get::<SmartObject>(tv).unwrap().0;
    sim.world_mut().entity_mut(people[1].1).insert((
        Target {
            object: tv,
            interaction: watch_tv,
        },
        Eating {
            object: tv_obj,
            interaction: watch_tv,
            remaining_ticks: 40,
        },
    ));
    assert_eq!(
        person_decline_reason_for(sim.world(), people[1].1, Some(60), 0.0, &[], true),
        None
    );

    // Player IntentQueue protects against autonomous card interruption.
    sim.world_mut()
        .entity_mut(people[2].1)
        .insert(terri_core::IntentQueue::from_intents(vec![
            terri_core::Intent {
                cleanup: None,
                chore: None,
                object: tv,
                interaction: watch_tv,
            },
        ]));
    assert_eq!(
        person_decline_reason_for(sim.world(), people[2].1, Some(60), 0.0, &[], true),
        Some(CardDeclineReason::Busy)
    );

    // Pin RNG so the autonomous trigger fires reliably at the check interval.
    for seed in 1_u64..100 {
        let mut r = SimRng::from_seed(seed);
        if r.next_f32() < AUTONOMOUS_START_CHANCE {
            sim.world_mut().insert_resource(CardGames {
                state: SavedCardGames {
                    rng: SimRng::from_seed(seed),
                    ..Default::default()
                },
                feedback: None,
            });
            break;
        }
    }

    sim.world_mut().resource_mut::<SimClock>().tick = AUTONOMOUS_START_MIN_TICK - 1;
    let mut started_with_tv_companion = false;
    for _ in 0..120 {
        sim.tick();
        if let Some(view) = sim.active_card_games().first() {
            let ids: Vec<u32> = view.participants.iter().map(|p| p.sim_id).collect();
            if ids.contains(&people[0].0 .0) && ids.contains(&people[1].0 .0) {
                started_with_tv_companion = true;
                assert!(!ids.contains(&people[2].0 .0));
                break;
            }
        }
    }
    assert!(
        started_with_tv_companion,
        "lonely Sim must autonomously invite casual TV watcher to cards while skipping ordered Sim"
    );
}

#[test]
fn autonomous_card_game_skips_departing_visitors_and_non_wander_pathers() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);

    // Promote a visiting guest onto the lot via a live get-together.
    sim.world_mut().resource_mut::<SimClock>().tick = 18 * 60;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::ScheduleGathering {
            host: people[0].1.index_u32(),
            start_hour: 18,
            guest_sim_ids: vec![terri_core::neighborhood::NEIGHBOR_SIM_ID_BASE],
            include_plus_ones: vec![],
        });
    sim.flush_commands();
    let mut visitor_pair = None;
    for _ in 0..45 {
        sim.tick();
        if let Some((e, id)) = sim
            .world_mut()
            .query_filtered::<(Entity, &SimId), With<terri_core::Visitor>>()
            .iter(sim.world())
            .next()
        {
            visitor_pair = Some((e, *id));
            break;
        }
    }
    let (visitor_entity, visitor_id) = visitor_pair.expect("neighbor promoted as visitor");

    // Put the visitor in leaving state walking toward the exit with Path and no Target,
    // and give resident 1 a non-Wander, non-Target Path (e.g. privacy reroute).
    let pathing_resident = people[1].1;
    let pather_steps = vec![(3, 3), (4, 3), (5, 3), (6, 3)];
    let mut low_social = Needs::all_at(85.0);
    low_social.set(NeedId::Social, 8.0);
    sim.world_mut()
        .entity_mut(visitor_entity)
        .insert((
            low_social,
            Path {
                steps: vec![(5, 5), (6, 5), (7, 5)],
                cursor: 0,
            },
        ))
        .remove::<Wander>()
        .remove::<Target>();
    let depart_tick = sim.world().resource::<SimClock>().tick + 120;
    if let Some(mut g) = sim
        .world_mut()
        .get_resource_mut::<crate::gatherings::Gatherings>()
    {
        if let Some(row) = g
            .state
            .on_lot_visitors
            .iter_mut()
            .find(|v| v.sim == visitor_id)
        {
            row.leaving = true;
            row.depart_after_tick = depart_tick;
        }
    }
    sim.world_mut()
        .entity_mut(pathing_resident)
        .insert((
            low_social,
            Path {
                steps: pather_steps.clone(),
                cursor: 0,
            },
        ))
        .remove::<Wander>()
        .remove::<Target>();
    for &(_, e) in &people {
        if e != pathing_resident {
            sim.world_mut().entity_mut(e).insert(Needs::all_at(45.0));
        }
    }

    assert_eq!(
        person_decline_reason_for(sim.world(), visitor_entity, Some(60), 0.0, &[], true),
        Some(CardDeclineReason::Busy)
    );
    assert_eq!(
        person_decline_reason_for(sim.world(), pathing_resident, Some(60), 0.0, &[], true),
        Some(CardDeclineReason::Busy)
    );

    for seed in 1_u64..100 {
        let mut r = SimRng::from_seed(seed);
        if r.next_f32() < AUTONOMOUS_START_CHANCE {
            sim.world_mut().insert_resource(CardGames {
                state: SavedCardGames {
                    rng: SimRng::from_seed(seed),
                    ..Default::default()
                },
                feedback: None,
            });
            break;
        }
    }

    // Advance onto an autonomous check tick and confirm neither the leaving visitor nor
    // the non-wander pathing resident gets drafted, and live save validation stays clean.
    sim.world_mut().resource_mut::<SimClock>().tick =
        ((18 * 60) / AUTONOMOUS_CHECK_INTERVAL + 1) * AUTONOMOUS_CHECK_INTERVAL - 1;
    sim.tick();

    assert!(
        !crate::card_games::is_participating(sim.world(), visitor_entity),
        "leaving visitor must not be drafted into autonomous card games"
    );
    assert!(
        !crate::card_games::is_participating(sim.world(), pathing_resident),
        "Sim walking a non-Wander, non-Target Path must not be drafted into autonomous card games"
    );
    assert!(
        sim.world().get::<Path>(pathing_resident).is_some(),
        "non-wander pather must keep its Path"
    );
    assert!(
        crate::card_games::validate_live(sim.world()).is_ok(),
        "CardGames state must stay valid without dangling visitor references"
    );
}

#[test]
fn autonomous_card_game_skips_target_of_queued_player_talk_to() {
    let mut sim = Sim::new_from_shipped_lot();
    free_from_work_and_illness(&mut sim);
    let people = people_sorted(&mut sim);
    let table = dining_table(&mut sim);
    add_dining_chairs(&mut sim, table);

    for &(_, e) in &people {
        if let Some(mut needs) = sim.world_mut().get_mut::<Needs>(e) {
            needs.set(NeedId::Social, 45.0);
            needs.set(NeedId::Fun, 45.0);
        }
    }

    let chat_idx = sim
        .world()
        .resource::<Content>()
        .0
        .social
        .iter()
        .position(|a| !crate::fights::is_fight(a))
        .expect("casual chat interaction exists") as u32;

    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::TalkTo {
            agent: people[0].1.index_u32(),
            target: people[1].1.index_u32(),
            interaction: chat_idx,
        });
    sim.flush_commands();

    assert_eq!(
        person_decline_reason_for(sim.world(), people[1].1, Some(60), 0.0, &[], true),
        Some(CardDeclineReason::Busy),
        "target of a queued player TalkTo must read as Busy for autonomous card games"
    );

    for seed in 1_u64..100 {
        let mut r = SimRng::from_seed(seed);
        if r.next_f32() < AUTONOMOUS_START_CHANCE {
            sim.world_mut().insert_resource(CardGames {
                state: SavedCardGames {
                    rng: SimRng::from_seed(seed),
                    ..Default::default()
                },
                feedback: None,
            });
            break;
        }
    }

    sim.world_mut().resource_mut::<SimClock>().tick = AUTONOMOUS_START_MIN_TICK - 1;
    sim.tick();

    assert!(
        !crate::card_games::is_participating(sim.world(), people[1].1),
        "autonomous card game must not draft the target of a queued player TalkTo"
    );
}

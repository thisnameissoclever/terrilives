use super::*;
use crate::Sim;
use terri_core::Reserved;
use terri_core::{CommandQueue, SimCommand};

#[test]
fn buying_facts_use_active_roles_and_keep_counter_dining_fallback_optional() {
    let sim = Sim::new_from_shipped_lot();
    let before = sim.current_v6_view();
    let pack = sim.world().resource::<Content>().0;
    let eating = pack
        .roles
        .iter()
        .position(|role| role == "eating_surface")
        .unwrap() as u32;
    let desk = pack.object(pack.find("desk").unwrap());
    assert!(desk.roles.contains(&eating));
    assert!(!crate::usable_buying_role(pack, desk, eating));
    let mut independent = desk.clone();
    independent.id = "independent_surface".into();
    assert!(!crate::usable_buying_role(pack, &independent, eating));
    let mut routed = pack.clone();
    routed.chains[0].steps[0].role = eating;
    assert!(crate::usable_buying_role(&routed, &independent, eating));
    let dinner = sim
        .model_interaction_chain("fridge", "cook_dinner")
        .unwrap();
    let (required, optional) = crate::recipe_buying_requirements(pack, dinner);
    assert_eq!(required, ["cold_storage", "hob", "prep_surface"]);
    assert_eq!(optional, ["dining_seat", "meal_table"]);
    let snack = sim.model_interaction_chain("fridge", "grab_snack").unwrap();
    assert_eq!(
        crate::recipe_buying_requirements(pack, snack),
        (vec!["cold_storage".into(), "prep_surface".into()], vec![])
    );
    assert_eq!(sim.current_v6_view(), before);
}

#[test]
fn recipe_station_facts_preserve_raw_roles_and_match_preparation_and_cleanup_admission() {
    let sim = Sim::new_from_shipped_lot();
    let pack = sim.world().resource::<Content>().0;
    let role = |name: &str| pack.roles.iter().position(|r| r == name).unwrap() as u32;
    let prep = role("prep_surface");
    let dishes = role("dish_sink");
    let counter = pack.object(pack.find("counter").unwrap());
    let sink = pack.object(pack.find("kitchen_sink").unwrap());
    assert!(crate::usable_recipe_role(pack, counter, prep, false));
    assert!(!crate::usable_recipe_role(pack, counter, dishes, true));
    assert!(
        sink.roles.contains(&prep),
        "historical raw role must remain"
    );
    assert!(
        !crate::usable_recipe_role(pack, sink, prep, false),
        "dishwashing stations must not advertise or perform ordinary preparation"
    );
    assert!(crate::usable_recipe_role(pack, sink, dishes, true));
    assert!(crate::usable_recipe_role(pack, sink, prep, true));
    assert_eq!(
        crate::usable_catalogue_needs(pack, pack.find("kitchen_sink").unwrap()),
        1 << NeedId::Hygiene.index()
    );
    assert_ne!(
        pack.needs_served(pack.find("kitchen_sink").unwrap()) & (1 << NeedId::Hunger.index()),
        0,
        "historical raw role projection remains available"
    );
    assert_ne!(
        crate::usable_catalogue_needs(pack, pack.find("counter").unwrap())
            & (1 << NeedId::Hunger.index()),
        0
    );
    let mut unrelated_model = sink.clone();
    unrelated_model.id = "independent_sink_model".into();
    assert!(!crate::usable_recipe_role(
        pack,
        &unrelated_model,
        prep,
        false
    ));
    unrelated_model.roles.retain(|&r| r != dishes);
    assert!(crate::usable_recipe_role(
        pack,
        &unrelated_model,
        prep,
        false
    ));
}

#[test]
fn runtime_snack_mapping_is_shared_by_model_facts_and_ignores_unrelated_actions() {
    let sim = Sim::new_from_shipped_lot();
    let pack = sim.world().resource::<Content>().0;
    let fridge = pack.object(pack.find("fridge").unwrap());
    let action = fridge
        .interactions
        .iter()
        .find(|action| action.id == "grab_snack")
        .unwrap();
    let (index, program) = interaction_chain(pack, action).unwrap();
    assert_eq!(program.id, SNACK);
    assert_eq!(pack.chains[index].id, SNACK);
    assert_eq!(
        program
            .steps
            .iter()
            .map(|step| step.duration_ticks)
            .sum::<u32>(),
        85
    );
    assert!(program
        .steps
        .iter()
        .any(|step| pack.roles[step.role as usize] == "prep_surface"));
    let saved = sim.current_v6_view();
    let hash = sim.world_hash();
    assert!(std::ptr::eq(
        sim.model_interaction_chain("fridge", "grab_snack").unwrap(),
        program
    ));
    assert!(sim
        .model_visible_chains("fridge")
        .iter()
        .all(|chain| !hidden_chain(&chain.id)));
    assert!(sim
        .model_interaction_chain("armchair", "take_the_chair")
        .is_none());
    assert!(sim
        .model_interaction_chain("unknown", "grab_snack")
        .is_none());
    let mut renamed = action.clone();
    renamed.label = "Different label".into();
    assert!(interaction_chain(pack, &renamed).is_some());
    renamed.id = "ordinary".into();
    assert!(interaction_chain(pack, &renamed).is_some());
    renamed.recipe = None;
    assert!(interaction_chain(pack, &renamed).is_none());
    assert_eq!(sim.current_v6_view(), saved);
    assert_eq!(sim.world_hash(), hash);
}

fn household() -> (Sim, Vec<Entity>, Entity, Entity, Entity) {
    let mut sim = crate::test_content::without_owned_books(Sim::new_from_shipped_lot());
    let pack = sim.world().resource::<Content>().0;
    let mut people: Vec<_> = sim
        .world_mut()
        .query::<(Entity, &SimId)>()
        .iter(sim.world())
        .map(|(person, id)| (id.0, person))
        .collect();
    people.sort_by_key(|(id, _)| *id);
    let people: Vec<_> = people.into_iter().map(|(_, person)| person).collect();
    for person in &people {
        sim.world_mut()
            .entity_mut(*person)
            .remove::<terri_core::Career>();
        let mut personality = sim.world_mut().get_mut::<Personality>(*person).unwrap();
        personality.drain = [0.0; 7];
        sim.world_mut()
            .get_mut::<Needs>(*person)
            .unwrap()
            .set(NeedId::Hunger, 30.0);
    }
    let find = |sim: &mut Sim, id: &str| {
        sim.world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| pack.object(object.0).id == id)
            .unwrap()
            .0
    };
    let fridge = find(&mut sim, "fridge");
    let counter = find(&mut sim, "counter");
    let table = find(&mut sim, "dining_table");
    (sim, people, fridge, counter, table)
}

#[test]
fn targeted_pile_claims_only_its_snapshot_and_round_trips_while_queued() {
    let (mut sim, people, _, counter, table) = household();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: people[0].index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![0]),
        });
    sim.flush_commands();
    let saved = sim.current_v6_view();
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_current_v6_view(saved).unwrap();
    assert_eq!(sim.world_hash(), loaded.world_hash());
    sim.tick();
    let task = sim
        .world()
        .resource::<SavedDomestic>()
        .cleanup
        .iter()
        .find(|t| t.person == people[0].index_u32())
        .unwrap();
    assert_eq!(task.dishes, vec![0]);
    assert!(task.directed);
    assert!(sim.action_queue_of(people[0].index_u32())[0].contains("Collect dishes"));
}

#[test]
fn targeted_cancel_while_paused_releases_queued_request_at_the_command_boundary() {
    let (mut sim, people, _, counter, _) = household();
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    let commands = &mut sim.world_mut().resource_mut::<CommandQueue>();
    commands.push(SimCommand::CleanDishes {
        agent: people[0].index_u32(),
        surface: counter.index_u32(),
        dishes: None,
    });
    commands.push(SimCommand::CancelIntents {
        agent: people[0].index_u32(),
    });
    sim.flush_commands();
    assert!(sim
        .world()
        .resource::<SavedTargetedCleanup>()
        .orders
        .is_empty());
    assert_eq!(sim.world().resource::<SavedDomestic>().dishes.len(), 1);
}

fn targeted_fixture() -> (Sim, Entity, Entity, Entity) {
    let (mut sim, people, _, counter, table) = household();
    for (i, person) in people.iter().enumerate() {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
        if i > 0 {
            sim.world_mut().entity_mut(*person).insert(AtWork {
                remaining_ticks: 10_000,
            });
        }
    }
    (sim, people[0], counter, table)
}

#[test]
fn targeted_surface_returns_for_new_dishes_and_preserves_other_surfaces_through_every_save() {
    let (mut sim, person, counter, table) = targeted_fixture();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 1, 3);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: None,
        });
    let mut added = false;
    let mut returned = false;
    let mut loads = BTreeSet::new();
    for _ in 0..1500 {
        sim.tick();
        let step = sim.world().get::<ChainState>(person).map(|c| c.step);
        if step == Some(1) && !added {
            add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
            crate::dining::maintain(sim.world_mut());
            added = true;
        } else if added && step == Some(0) {
            returned = true;
        }
        let saved = sim.current_v6_view();
        if crate::targeted_cleanup::has_active(sim.world(), person.index_u32()) {
            loads.insert(step);
        }
        let mut loaded = Sim::new_from_shipped_lot();
        loaded.load_current_v6_view(saved).unwrap_or_else(|error| {
            panic!(
                "targeted cleanup failed to load at {:?}, step {:?}: {:?}",
                sim.world().resource::<SimClock>().tick,
                step,
                error
            )
        });
        assert_eq!(sim.current_v6_view(), loaded.current_v6_view());
        assert_eq!(sim.world_hash(), loaded.world_hash());
        if added && !crate::targeted_cleanup::has_active(sim.world(), person.index_u32()) {
            break;
        }
    }
    assert!(
        added && returned,
        "the chore must make a second trip for dishes added during washing"
    );
    assert!(loads.contains(&Some(0)) && loads.contains(&Some(1)));
    let dishes = &sim.world().resource::<SavedDomestic>().dishes;
    assert!(dishes.iter().all(|d| d.surface != table.index_u32()));
    assert_eq!(
        dishes
            .iter()
            .filter(|d| d.surface == counter.index_u32())
            .map(|d| d.units)
            .sum::<u32>(),
        3
    );
}

#[test]
fn targeted_pile_skips_removed_identities_without_cleaning_replacements() {
    let (mut sim, person, _, table) = targeted_fixture();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![0]),
        });
    sim.flush_commands();
    sim.world_mut()
        .resource_mut::<SavedDomestic>()
        .dishes
        .clear();
    add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
    for _ in 0..300 {
        sim.tick();
    }
    assert!(sim
        .world()
        .resource::<SavedDomestic>()
        .dishes
        .iter()
        .any(|d| d.id == 1));
    assert!(!crate::targeted_cleanup::has_active(
        sim.world(),
        person.index_u32()
    ));
}

#[test]
fn targeted_surface_waits_for_claimed_dishes_without_stealing_them() {
    let (mut sim, person, _, table) = targeted_fixture();
    let other = sim
        .world_mut()
        .query::<(Entity, &SimId)>()
        .iter(sim.world())
        .find(|(e, _)| *e != person)
        .unwrap()
        .0;
    sim.world_mut().entity_mut(other).remove::<AtWork>();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    assert!(start_cleanup(sim.world_mut(), other, vec![0], true));
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: None,
        });
    sim.tick();
    let state = sim.world().resource::<SavedDomestic>();
    assert_eq!(
        state
            .cleanup
            .iter()
            .find(|t| t.person == other.index_u32())
            .unwrap()
            .dishes,
        vec![0]
    );
    assert!(state
        .cleanup
        .iter()
        .find(|t| t.person == person.index_u32())
        .unwrap()
        .dishes
        .is_empty());
    let saved = sim.current_v6_view();
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_current_v6_view(saved).unwrap();
    assert_eq!(sim.world_hash(), loaded.world_hash());
    abandon(sim.world_mut(), other);
    sim.world_mut().entity_mut(other).remove::<ChainState>();
    sim.tick();
    assert_eq!(
        sim.world()
            .resource::<SavedDomestic>()
            .cleanup
            .iter()
            .find(|t| t.person == person.index_u32())
            .unwrap()
            .dishes,
        vec![0]
    );
}

#[test]
fn targeted_legacy_multiset_piles_keep_distinct_visible_settings_and_conserve_units() {
    let (mut sim, person, _, table) = targeted_fixture();
    add_dishes(sim.world_mut(), table.index_u32(), 1, 3);
    crate::dining::maintain(sim.world_mut());
    let rows = sim.dish_piles();
    assert_eq!(
        rows.len(),
        9,
        "three legacy settings require independently targetable identities"
    );
    let chosen = rows[2];
    let units_before: u32 = sim
        .world()
        .resource::<SavedDomestic>()
        .dishes
        .iter()
        .map(|d| d.units)
        .sum();
    assert_eq!(units_before, 3);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![chosen]),
        });
    let mut started = false;
    for _ in 0..600 {
        sim.tick();
        if crate::targeted_cleanup::has_active(sim.world(), person.index_u32()) {
            started = true;
        } else if started {
            break;
        }
    }
    assert!(started, "the clicked legacy pile must start a real cleanup");
    let state = sim.world().resource::<SavedDomestic>();
    assert_eq!(state.dishes.iter().map(|d| d.units).sum::<u32>(), 2);
    assert!(state.dishes.iter().all(|d| d.owner == 1));
    assert_eq!(sim.dish_piles().len(), 6);
}

#[test]
fn targeted_stale_pile_does_not_interrupt_an_existing_meal() {
    let (mut sim, person, _, table) = targeted_fixture();
    let chain = sim
        .world()
        .resource::<Content>()
        .0
        .chains
        .iter()
        .position(|c| c.id == "cook_dinner")
        .unwrap();
    sim.world_mut()
        .entity_mut(person)
        .insert(ChainState::begin(chain as u32));
    for _ in 0..500 {
        sim.tick();
        if sim
            .world()
            .get::<ChainState>(person)
            .is_some_and(|c| c.step == 1)
            && sim
                .world()
                .get::<StepWork>(person)
                .is_some_and(|w| w.remaining_ticks > 5)
        {
            break;
        }
    }
    let before = sim.world().get::<Target>(person).copied().unwrap();
    let work = sim.world().get::<StepWork>(person).copied().unwrap();
    let carrying = sim.world().get::<terri_core::Carrying>(person).copied();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![0]),
        });
    sim.tick();
    assert_eq!(sim.world().get::<Target>(person), Some(&before));
    assert_eq!(
        sim.world().get::<StepWork>(person).unwrap().remaining_ticks,
        work.remaining_ticks - 1
    );
    assert_eq!(
        sim.world().get::<terri_core::Carrying>(person),
        carrying.as_ref()
    );
    assert_eq!(
        sim.world().get::<ChainState>(person).unwrap().chain,
        chain as u32
    );
}

#[test]
fn targeted_hash_changes_causally_with_scope_selection_allocator_and_queue_order() {
    let (mut sim, person, counter, table) = targeted_fixture();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishes {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![0]),
        });
    sim.flush_commands();
    let baseline = sim.world_hash();
    let original = sim.world().resource::<SavedTargetedCleanup>().clone();
    for changed in [
        {
            let mut s = original.clone();
            s.next_order += 1;
            s
        },
        {
            let mut s = original.clone();
            s.orders[0].surface = counter.index_u32();
            s
        },
        {
            let mut s = original.clone();
            s.orders[0].dishes = Some(vec![1]);
            s
        },
        {
            let mut s = original.clone();
            s.orders[0].dishes = None;
            s
        },
    ] {
        sim.world_mut().insert_resource(changed);
        assert_ne!(
            sim.world_hash(),
            baseline,
            "scope state must affect the hash without advancing time"
        );
        sim.world_mut().insert_resource(original.clone());
        assert_eq!(sim.world_hash(), baseline);
    }
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishes {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![1]),
        });
    sim.flush_commands();
    let baseline = sim.world_hash();
    let queue = sim.world().get::<IntentQueue>(person).unwrap().clone();
    let mut reversed = queue.entries().to_vec();
    reversed.reverse();
    sim.world_mut()
        .entity_mut(person)
        .insert(IntentQueue::from_entries(reversed, queue.next_id()).unwrap());
    assert_ne!(
        sim.world_hash(),
        baseline,
        "same objects and interaction indices still require cleanup order identity"
    );
    sim.world_mut().entity_mut(person).insert(queue);
    assert_eq!(sim.world_hash(), baseline);
}

#[test]
fn toilet_completion_survives_suspended_meal_and_cleanup_including_save_load() {
    for cleanup in [false, true] {
        let (mut sim, people, fridge, counter, _) = household();
        let actor = people[0];
        for person in &people {
            *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
            if *person != actor {
                sim.world_mut().entity_mut(*person).insert(AtWork {
                    remaining_ticks: 10_000,
                });
            }
        }
        let toilet = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| sim.world().resource::<Content>().0.object(object.0).id == "toilet")
            .unwrap()
            .0;
        if cleanup {
            add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
            assert!(start_cleanup(sim.world_mut(), actor, vec![0], true));
        } else {
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::UseObject {
                    agent: actor.index_u32(),
                    object: fridge.index_u32(),
                    interaction: 1,
                });
        }
        for _ in 0..10 {
            sim.tick();
        }
        let recipe = sim.world().get::<ChainState>(actor).unwrap().chain;
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: actor.index_u32(),
                object: toilet.index_u32(),
                interaction: 0,
            });
        // Make the unrelated completion explicit instead of relying on exploration.
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: people[1].index_u32(),
                object: toilet.index_u32(),
                interaction: 0,
            });
        let mut restored = None;
        let mut completions = 0;
        let mut resumed = false;
        let mut toilet_finished = false;
        let mut housemate_completions = 0;
        let toilet_def = terri_data::pack().find("toilet").unwrap();
        let at_toilet = |sim: &Sim, who: Entity| {
            sim.world()
                .get::<Eating>(who)
                .is_some_and(|e| e.object == toilet_def)
        };
        let housemates_at_toilet = |sim: &Sim| -> Vec<Entity> {
            people
                .iter()
                .copied()
                .filter(|&person| person != actor && at_toilet(sim, person))
                .collect()
        };
        for _ in 0..1800 {
            let actor_was_at_toilet = at_toilet(&sim, actor);
            let housemates_were_at_toilet = housemates_at_toilet(&sim);
            let expected_finishes = people
                .iter()
                .filter(|&&person| {
                    sim.world()
                        .get::<Eating>(person)
                        .is_some_and(|e| e.object == toilet_def && e.remaining_ticks == 1)
                })
                .count();
            sim.tick();
            // A housemate's own visit is a real completion, but not the
            // actor's. Attribute to it only the completion on the tick its
            // toilet use ends while the actor was not at the toilet; the
            // count of these is asserted below so nothing else can hide here.
            let housemate_finished = !actor_was_at_toilet
                && housemates_were_at_toilet
                    .iter()
                    .any(|&person| !at_toilet(&sim, person));
            if let Some(loaded) = restored.as_mut() {
                let loaded: &mut Sim = loaded;
                loaded.tick();
                assert_eq!(sim.world_hash(), loaded.world_hash());
                assert_eq!(sim.completion_sounds(), loaded.completion_sounds());
            }
            if restored.is_none()
                && sim
                    .world()
                    .get::<Eating>(actor)
                    .is_some_and(|e| e.object == terri_data::pack().find("toilet").unwrap())
            {
                assert_eq!(sim.world().get::<ChainState>(actor).unwrap().chain, recipe);
                assert!(sim.world().get::<StepWork>(actor).is_none());
                let mut loaded = Sim::new_from_shipped_lot();
                loaded
                    .load_current_v10_view(sim.current_v10_view())
                    .unwrap();
                assert_eq!(loaded.world_hash(), sim.world_hash());
                restored = Some(loaded);
            }
            let toilet_sounds = sim
                .completion_sounds()
                .chunks_exact(2)
                .filter(|pair| pair[1] == toilet.index_u32())
                .count();
            assert_eq!(
                toilet_sounds, expected_finishes,
                "Each actual toilet finish emits exactly one event"
            );
            if housemate_finished {
                housemate_completions += toilet_sounds;
            } else {
                completions += toilet_sounds;
            }
            if restored.is_some()
                && !toilet_finished
                && sim
                    .world()
                    .get::<Eating>(actor)
                    .is_none_or(|e| e.object != terri_data::pack().find("toilet").unwrap())
            {
                assert_eq!(completions, 1, "one real toilet completion");
                toilet_finished = true;
            }
            if completions > 0
                && sim.world().get::<StepWork>(actor).is_some()
                && sim
                    .world()
                    .get::<ChainState>(actor)
                    .is_some_and(|chain| chain.chain == recipe)
            {
                resumed = true;
            }
            if resumed
                && housemate_completions > 0
                && sim
                    .world()
                    .get::<ChainState>(actor)
                    .is_none_or(|chain| chain.chain != recipe)
            {
                break;
            }
        }
        assert!(restored.is_some(), "interrupted action must save and load");
        assert_eq!(completions, 1, "one real toilet completion");
        assert_eq!(
            housemate_completions, 1,
            "the recalled housemate's explicit visit must complete exactly once"
        );
        assert!(resumed, "the suspended work must resume");
        assert!(
            sim.world()
                .get::<ChainState>(actor)
                .is_none_or(|chain| chain.chain != recipe),
            "the resumed work must finish"
        );
        if cleanup {
            assert!(sim.world().resource::<SavedDomestic>().dishes.is_empty());
        }
    }
}

#[test]
fn needs_override_tidiness_and_slobs_rarely_clean() {
    let full = Needs::all_at(100.0);
    assert!(
        (cleanup_probability(
            1.0,
            &full,
            15.0,
            &terri_data::pack().tuning.domestic.unwrap()
        ) - 0.98)
            .abs()
            < 0.00001
    );
    assert!(
        (cleanup_probability(
            0.0,
            &full,
            15.0,
            &terri_data::pack().tuning.domestic.unwrap()
        ) - 0.01)
            .abs()
            < 0.00001
    );
    let mut tired = full;
    tired.set(NeedId::Energy, 5.0);
    assert!(
        cleanup_probability(
            1.0,
            &tired,
            15.0,
            &terri_data::pack().tuning.domestic.unwrap()
        ) < 0.005
    );
    let mut social = full;
    social.set(NeedId::Social, 1.0);
    assert!(
        cleanup_probability(
            1.0,
            &social,
            15.0,
            &terri_data::pack().tuning.domestic.unwrap()
        ) < cleanup_probability(
            1.0,
            &full,
            15.0,
            &terri_data::pack().tuning.domestic.unwrap()
        )
    );
}

#[test]
fn average_cleanliness_has_stronger_own_cleanup_and_thirty_percent_blocker_response() {
    let tuning = terri_data::pack().tuning.domestic.unwrap();
    let full = Needs::all_at(100.0);
    assert!((cleanup_probability(0.5, &full, 15.0, &tuning) - 0.6566667).abs() < 0.00001);
    assert!((blocked_cleanup_probability(0.5, &full, 15.0, &tuning) - 0.30).abs() < 0.00001);
    assert!(cleanup_probability(0.08, &full, 15.0, &tuning) < 0.025);
    assert!(blocked_cleanup_probability(0.9, &full, 15.0, &tuning) > 0.45);
    let mut exhausted = full;
    exhausted.set(NeedId::Energy, 5.0);
    assert!(blocked_cleanup_probability(1.0, &exhausted, 15.0, &tuning) < 0.003);
}

#[test]
fn busy_room_entry_defers_one_cleanup_draw_and_own_old_mess_can_trigger_it() {
    let (mut sim, people, _, counter, _) = household();
    let observer = people[1];
    for p in &people {
        sim.world_mut().entity_mut(*p).insert(ChainState::begin(0));
        *sim.world_mut().get_mut::<Needs>(*p).unwrap() = Needs::all_at(100.0);
    }
    *sim.world_mut().get_mut::<Position>(observer).unwrap() =
        *sim.world().get::<Position>(counter).unwrap();
    let owner = sim.world().get::<SimId>(observer).unwrap().0;
    add_dishes(sim.world_mut(), counter.index_u32(), owner, 1);
    sim.world_mut().resource_mut::<SavedDomestic>().cleanliness =
        people.iter().map(|p| (p.index_u32(), 1.0)).collect();
    let seed = (0..1000)
        .find(|seed| SimRng::from_seed(*seed).next_f32() < 0.35 * 0.98)
        .unwrap();
    let initial = SimRng::from_seed(seed);
    sim.world_mut().insert_resource(initial.clone());
    tick(sim.world_mut());
    assert_eq!(
        *sim.world().resource::<SimRng>(),
        initial,
        "busy entry must not consume a roll"
    );
    assert!(sim
        .world()
        .resource::<SavedDining>()
        .opportunities
        .iter()
        .any(|o| o.person == observer.index_u32() && o.pending));
    sim.world_mut().entity_mut(observer).remove::<ChainState>();
    tick(sim.world_mut());
    assert!(sim
        .world()
        .resource::<SavedDomestic>()
        .cleanup
        .iter()
        .any(|t| t.person == observer.index_u32() && t.dishes == vec![0]));
    let after = sim.world().resource::<SimRng>().clone();
    sim.world_mut()
        .resource_mut::<SavedDomestic>()
        .cleanup
        .clear();
    sim.world_mut().entity_mut(observer).remove::<ChainState>();
    tick(sim.world_mut());
    assert_eq!(
        *sim.world().resource::<SimRng>(),
        after,
        "same noticed pile cannot reroll each tick"
    );
    add_dishes(sim.world_mut(), counter.index_u32(), owner, 1);
    tick(sim.world_mut());
    assert_ne!(
        *sim.world().resource::<SimRng>(),
        after,
        "a genuinely new dish arms a new opportunity"
    );
}

#[test]
fn meal_names_follow_the_clock_boundaries() {
    assert_eq!(meal_label(0, 1440), "Cook breakfast");
    assert_eq!(meal_label(659, 1440), "Cook breakfast");
    assert_eq!(meal_label(660, 1440), "Cook lunch");
    assert_eq!(meal_label(1020, 1440), "Cook dinner");
    assert_eq!(meal_label(1440, 1440), "Cook breakfast");
}

#[test]
fn snack_and_meal_leave_real_dishes_and_every_work_stage_round_trips() {
    for (row, expected_chain, minimum, dishes) in [(0, SNACK, 30, 2), (1, "cook_dinner", 180, 4)] {
        let (mut sim, people, fridge, counter, table) = household();
        let person = people[0];
        sim.world_mut().insert_resource(SavedDomestic {
            cleanliness: people.iter().map(|p| (p.index_u32(), 0.0)).collect(),
            ..Default::default()
        });
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: fridge.index_u32(),
                interaction: row,
            });
        let mut seen = BTreeSet::new();
        let mut began = false;
        let mut ticks = 0;
        for _ in 0..2000 {
            sim.tick();
            ticks += 1;
            let active = sim.world().get::<ChainState>(person).copied();
            if let Some(chain) = active {
                if sim.world().resource::<Content>().0.chains[chain.chain as usize].id
                    == expected_chain
                {
                    began = true;
                    if sim.world().get::<StepWork>(person).is_some() {
                        seen.insert(chain.step);
                    }
                }
            }
            let snapshot = sim.current_v10_view();
            let mut restored = Sim::new_from_shipped_lot();
            restored
                .load_current_v10_view(snapshot)
                .expect("every in-flight domestic save loads");
            assert_eq!(
                sim.world_hash(),
                restored.world_hash(),
                "stage replay hash at tick {ticks}"
            );
            if began && active.is_none() {
                break;
            }
        }
        assert!(began && ticks > minimum);
        assert_eq!(seen.len(), if row == 0 { 3 } else { 6 });
        if row == 0 {
            let repetition = sim.world().get::<terri_core::Habituation>(person).unwrap();
            let pack = sim.world().resource::<Content>().0;
            let fridge_def = sim.world().get::<SmartObject>(fridge).unwrap().0;
            let visible_row = pack
                .object(fridge_def)
                .interactions
                .iter()
                .position(|action| action.id == "grab_snack")
                .unwrap() as u32;
            assert!(
                repetition.get(fridge_def, visible_row) > 0.0,
                "finishing a snack must affect its visible action's repetition"
            );
            let hidden_row = crate::action_rows::rows(pack, fridge_def)
                .into_iter()
                .find(|row| {
                    row.action.is_none() && row.recipe.is_some_and(|(_, chain)| chain.id == SNACK)
                })
                .unwrap()
                .row;
            assert_eq!(
                repetition.get(fridge_def, hidden_row),
                0.0,
                "the hidden implementation chain must not get a separate repetition row"
            );
        }
        let state = sim.world().resource::<SavedDomestic>();
        let own: Vec<_> = state.dishes.iter().filter(|dish| dish.owner == 0).collect();
        assert_eq!(own.iter().map(|dish| dish.units).sum::<u32>(), dishes);
        assert!(own.iter().any(|dish| dish.surface == counter.index_u32()));
        if row == 1 {
            assert!(own.iter().any(|dish| dish.surface == table.index_u32()));
        } else {
            assert!(own.iter().all(|dish| dish.surface == counter.index_u32()));
        }
    }
}

#[test]
fn complaints_are_directional_once_per_visit_and_stronger_for_neat_people() {
    let (mut sim, people, _, counter, _) = household();
    let dirty = people[0];
    let observer = people[1];
    let position = *sim.world().get::<Position>(counter).unwrap();
    sim.world_mut().get_mut::<Position>(observer).unwrap().x = position.x;
    sim.world_mut().get_mut::<Position>(observer).unwrap().y = position.y;
    // Pending player intent makes the observer busy without changing its room.
    sim.world_mut()
        .entity_mut(observer)
        .insert(ChainState::begin(0));
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(observer.index_u32(), 1.0)],
        ..Default::default()
    });
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    crate::neglect::tests::age(&mut sim);
    tick(sim.world_mut());
    let first = sim
        .world()
        .get::<Relationships>(observer)
        .unwrap()
        .feeling(SimId(0));
    let expected = -0.003 * 9.0 / 19.0;
    assert!((first - expected).abs() < 0.00001);
    assert!(mood_penalty(sim.world(), observer).unwrap() > 7.0);
    assert_eq!(
        sim.world()
            .get::<Relationships>(dirty)
            .map_or(0.0, |r| r.feeling(SimId(1))),
        0.0
    );
    tick(sim.world_mut());
    assert_eq!(
        sim.world()
            .get::<Relationships>(observer)
            .unwrap()
            .feeling(SimId(0)),
        first
    );
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = Position { x: 10.0, y: 1.0 };
    tick(sim.world_mut());
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = position;
    tick(sim.world_mut());
    assert!(
        (sim.world()
            .get::<Relationships>(observer)
            .unwrap()
            .feeling(SimId(0))
            - 2.0 * expected)
            .abs()
            < 0.00001
    );
    sim.world_mut()
        .resource_mut::<SavedDomestic>()
        .cleanliness
        .iter_mut()
        .find(|(id, _)| *id == observer.index_u32())
        .unwrap()
        .1 = 0.0;
    assert!(mood_penalty(sim.world(), observer).unwrap() < 2.0);
}

#[test]
fn cleanliness_dish_mood_uses_threshold_and_keeps_the_full_pile_cap() {
    for (clean, quiet_units, active_units, active_penalty, cap) in [
        (0.0, 2, 3, 0.5, 3.0),
        (0.5, 1, 2, 39.0 / 31.0, 9.0),
        (1.0, 0, 1, 35.0 / 19.0, 15.0),
    ] {
        let (mut sim, people, _, counter, _) = household();
        let person = people[1];
        *sim.world_mut().get_mut::<Position>(person).unwrap() =
            *sim.world().get::<Position>(counter).unwrap();
        sim.world_mut().insert_resource(SavedDomestic {
            cleanliness: vec![(person.index_u32(), clean)],
            ..Default::default()
        });
        for (units, expected) in [
            (quiet_units, 0.0),
            (active_units, active_penalty),
            (6, cap),
            (60, cap),
        ] {
            sim.world_mut()
                .resource_mut::<SavedDomestic>()
                .dishes
                .clear();
            if units > 0 {
                add_dishes(sim.world_mut(), counter.index_u32(), 0, units);
            }
            crate::neglect::tests::age(&mut sim);
            let actual = mood_penalty(sim.world(), person).unwrap_or(0.0);
            assert!(
                (actual - expected).abs() < 0.00001,
                "c={clean} units={units}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn cleanliness_tolerates_one_dish_but_keeps_its_real_seat_obstruction_penalty() {
    let (mut sim, people, _, _, table) = household();
    let pack = sim.world().resource::<Content>().0;
    let chain = pack
        .chains
        .iter()
        .position(|chain| chain.id == "cook_dinner")
        .unwrap() as u32;
    let dinner = pack
        .item_kinds
        .iter()
        .position(|item| item == "dinner")
        .unwrap() as u32;
    for person in &people {
        sim.world_mut().entity_mut(*person).insert((
            ChainState {
                step: 5,
                ..ChainState::begin(chain)
            },
            terri_core::Carrying(dinner),
            Needs::all_at(100.0),
            crate::test_content::completed_dinner_origin(),
        ));
    }
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: people
            .iter()
            .map(|person| (person.index_u32(), 0.0))
            .collect(),
        ..Default::default()
    });
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    crate::dining::advance(sim.world_mut());
    let place = sim
        .world()
        .resource::<SavedDining>()
        .diners
        .iter()
        .find(|place| !place.obstructing.is_empty())
        .expect("one dirty setting must deny at least one diner a chair")
        .clone();
    assert_eq!(place.obstructing, vec![0]);
    assert!(place.chair.is_none());
    let observer = entity(sim.world(), place.person).unwrap();
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = Position {
        x: place.endpoint.0 as f32,
        y: place.endpoint.1 as f32,
    };
    let (width, labels) = rooms(sim.world());
    assert_eq!(
        room_piles(
            sim.world(),
            observer,
            sim.world().resource::<SavedDomestic>(),
            width,
            &labels
        )
        .iter()
        .map(|pile| pile.units)
        .sum::<u32>(),
        1
    );
    assert_eq!(mood_penalty(sim.world(), observer), Some(1.0));
    sim.world_mut()
        .resource_mut::<SavedDining>()
        .diners
        .iter_mut()
        .find(|place| place.person == observer.index_u32())
        .unwrap()
        .obstructing
        .clear();
    assert_eq!(
        mood_penalty(sim.world(), observer),
        None,
        "the ordinary one-dish response stays below tolerance"
    );
}

#[test]
fn cleanliness_annoyance_waits_for_combined_room_load_then_charges_only_real_owners_once() {
    let (mut sim, people, _, counter, _) = household();
    let observer = people[1];
    *sim.world_mut().get_mut::<Position>(observer).unwrap() =
        *sim.world().get::<Position>(counter).unwrap();
    for person in &people {
        sim.world_mut()
            .entity_mut(*person)
            .insert(ChainState::begin(0));
    }
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(observer.index_u32(), 0.0)],
        ..Default::default()
    });
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 2, 1);
    tick(sim.world_mut());
    let visit = sim
        .world()
        .resource::<SavedDomestic>()
        .visits
        .iter()
        .find(|v| v.person == observer.index_u32())
        .unwrap();
    assert!(
        visit.seen.is_empty(),
        "below-threshold piles must remain eligible for a later reaction"
    );
    assert_eq!(
        sim.world()
            .get::<Relationships>(observer)
            .map_or(0.0, |r| r.feeling(SimId(0))),
        0.0
    );
    // Own dishes lift the room above the threshold without creating self-blame.
    add_dishes(sim.world_mut(), counter.index_u32(), 1, 1);
    crate::neglect::tests::age(&mut sim);
    tick(sim.world_mut());
    let feelings = sim.world().get::<Relationships>(observer).unwrap();
    for owner in [0, 2] {
        assert!((feelings.feeling(SimId(owner)) + 0.00005).abs() < 0.000001);
    }
    assert_eq!(feelings.feeling(SimId(1)), 0.0);
    let first = feelings.clone();
    tick(sim.world_mut());
    let feelings = sim.world().get::<Relationships>(observer).unwrap();
    for owner in [0, 1, 2] {
        assert_eq!(feelings.feeling(SimId(owner)), first.feeling(SimId(owner)));
    }
    assert_eq!(
        sim.world()
            .resource::<SavedDomestic>()
            .visits
            .iter()
            .find(|v| v.person == observer.index_u32())
            .unwrap()
            .seen
            .len(),
        2
    );
}

#[test]
fn cleanliness_same_pile_crossing_and_visit_memory_survive_save_load() {
    let (mut sim, people, fridge, counter, _) = household();
    let observer = people[1];
    let (width, labels) = rooms(sim.world());
    let counter_room = room_at(
        width,
        &labels,
        sim.world().get::<Position>(counter).unwrap(),
    );
    let grid = sim.world().resource::<TileGrid>();
    let floor = (0..grid.height())
        .flat_map(|y| (0..grid.width()).map(move |x| (x, y)))
        .find(|&(x, y)| {
            grid.is_walkable(x as i32, y as i32)
                && room_at(
                    width,
                    &labels,
                    &Position {
                        x: x as f32,
                        y: y as f32,
                    },
                ) == counter_room
        })
        .expect("the dish observer needs walkable floor in the same room");
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = Position {
        x: floor.0 as f32,
        y: floor.1 as f32,
    };
    let pack = sim.world().resource::<Content>().0;
    let interaction = pack
        .object(pack.find("fridge").unwrap())
        .interactions
        .iter()
        .position(|action| action.id == "cook_dinner")
        .unwrap() as u32;
    for person in &people {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObject {
                agent: person.index_u32(),
                object: fridge.index_u32(),
                interaction,
            });
    }
    sim.flush_commands();
    for person in &people {
        assert!(!sim.world().get::<IntentQueue>(*person).unwrap().is_empty());
    }
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(observer.index_u32(), 0.0)],
        ..Default::default()
    });
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
    crate::neglect::tests::age(&mut sim);
    tick(sim.world_mut());
    let mut loaded = Sim::new_from_shipped_lot();
    loaded
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    assert_eq!(sim.world_hash(), loaded.world_hash());
    let rng = sim.world().resource::<SimRng>().clone();
    for run in [&mut sim, &mut loaded] {
        run.world_mut().resource_mut::<SavedDomestic>().dishes[0].units = 3;
        tick(run.world_mut());
        assert!(
            (run.world()
                .get::<Relationships>(observer)
                .unwrap()
                .feeling(SimId(0))
                + 0.00005)
                .abs()
                < 0.000001
        );
        assert_eq!(*run.world().resource::<SimRng>(), rng);
    }
    assert_eq!(sim.world_hash(), loaded.world_hash());
    loaded
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    for _ in 0..3 {
        tick(sim.world_mut());
        tick(loaded.world_mut());
        assert_eq!(sim.world_hash(), loaded.world_hash());
        assert_eq!(*sim.world().resource::<SimRng>(), rng);
    }
    assert!(
        (sim.world()
            .get::<Relationships>(observer)
            .unwrap()
            .feeling(SimId(0))
            + 0.00005)
            .abs()
            < 0.000001
    );
}

#[test]
fn cleanliness_tolerance_keeps_small_directed_dish_orders_available() {
    let (mut sim, people, _, counter, _) = household();
    let person = people[0];
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(person.index_u32(), 0.0)],
        ..Default::default()
    });
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: counter.index_u32(),
            dishes: Some(vec![0]),
        });
    sim.flush_commands();
    sim.tick();
    let task = sim
        .world()
        .resource::<SavedDomestic>()
        .cleanup
        .iter()
        .find(|t| t.person == person.index_u32())
        .unwrap();
    assert!(task.directed);
    assert_eq!(task.dishes, vec![0]);
}

#[test]
fn cleanup_collects_each_surface_and_washes_only_its_claimed_dishes() {
    let (mut sim, people, _, counter, table) = household();
    let mut pack = sim.world().resource::<Content>().0.clone();
    // Zero is an authored, valid cutoff for critical-need cleanup willingness.
    pack.tuning
        .domestic
        .as_mut()
        .unwrap()
        .critical_cleanup_scale = 0.;
    let pack = Box::leak(Box::new(pack));
    sim.world_mut().insert_resource(Content(pack));
    for person in &people {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
    }
    // Hold bystanders below cleanup readiness throughout this ownership test
    // and give them an absorbing Hygiene deficit so zero-utility autonomy never
    // sends a resting bystander to prepare a stray snack mid-cleanup.
    for other in &people[1..] {
        let mut needs = sim.world_mut().get_mut::<Needs>(*other).unwrap();
        needs.set(NeedId::Energy, 0.);
        needs.set(NeedId::Hygiene, 5.0);
        sim.world_mut()
            .get_mut::<Personality>(*other)
            .unwrap()
            .satisfaction[NeedId::Energy.index()] = 0.;
    }
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 1, 1);
    assert!(start_cleanup(sim.world_mut(), people[0], vec![0, 1], true));
    let mut seen = BTreeSet::new();
    let mut seen_loads = BTreeSet::new();
    let mut table_collection = false;
    for _ in 0..1000 {
        sim.tick();
        for other in &people[1..] {
            assert_eq!(
                sim.world()
                    .get::<Needs>(*other)
                    .unwrap()
                    .get(NeedId::Energy),
                0.
            );
            assert!(
                !sim.world()
                    .resource::<SavedDomestic>()
                    .cleanup
                    .iter()
                    .any(|claim| claim.person == other.index_u32()),
                "Bystanders must stay outside the isolated ownership test"
            );
        }
        sim.sync_render_buffer();
        let carrier = sim
            .render_buffer()
            .ids
            .iter()
            .position(|id| *id == people[0].index_u32())
            .unwrap();
        let load = sim.render_buffer().carried_dishes[carrier];
        seen_loads.insert(load);
        let visible: u32 = sim.render_buffer().dirty_dishes.iter().sum();
        if !sim.world().resource::<SavedDomestic>().cleanup.is_empty() {
            assert_eq!(
                visible + load,
                5,
                "pickup transfers dishes rather than losing or duplicating them"
            );
        }
        let saved = sim.current_v10_view();
        let mut loaded = Sim::new_from_shipped_lot();
        loaded.world_mut().insert_resource(Content(pack));
        loaded
            .load_current_v10_view(saved)
            .expect("cleanup saves load, including washing completion");
        assert_eq!(loaded.world_hash(), sim.world_hash());
        assert_eq!(
            loaded.render_buffer().carried_dishes,
            sim.render_buffer().carried_dishes
        );
        if let Some(target) = sim.world().get::<Target>(people[0]) {
            seen.insert(target.object);
            if target.object == table && sim.world().get::<StepWork>(people[0]).is_some() {
                table_collection = true;
                assert_eq!(
                    sim.render_buffer().activities[carrier],
                    crate::render_buffer::activity::WASHING_DISHES
                );
                assert_eq!(
                    sim.render_buffer().visual_actions[carrier],
                    crate::render_buffer::visual_action::PREPARE
                );
                assert_eq!(
                    loaded.render_buffer().activities[carrier],
                    crate::render_buffer::activity::WASHING_DISHES
                );
            }
        }
        if sim.world().resource::<SavedDomestic>().cleanup.is_empty() {
            break;
        }
    }
    assert!(seen.contains(&counter) && seen.contains(&table));
    assert!(
        table_collection,
        "the fixture must reach real dining-table collection work"
    );
    assert!(seen_loads.contains(&3) && seen_loads.contains(&4) && seen_loads.contains(&0));
    let state = sim.world().resource::<SavedDomestic>();
    assert!(!state.dishes.iter().any(|dish| dish.owner == 0));
    assert!(state.dishes.iter().any(|dish| dish.owner == 1));
}

#[test]
fn paused_cancel_reissue_and_furniture_sales_preserve_valid_claims() {
    let (mut sim, people, fridge, counter, table) = household();
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
    assert!(start_cleanup(sim.world_mut(), people[0], vec![0], true));
    add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
    directed_cleanup(sim.world_mut(), people[0]);
    assert_eq!(sim.world().resource::<SavedDomestic>().cleanup.len(), 1);
    assert_eq!(
        sim.world().resource::<SavedDomestic>().cleanup[0]
            .dishes
            .len(),
        2
    );
    assert!(matches!(
        crate::placement::sale::validate_sale(sim.world(), counter.index_u32()),
        Err(crate::placement::PlacementRefusal::InUse)
    ));
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: people[0].index_u32(),
            object: fridge.index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    // Intent serving happens during a tick; paused Clear orders removes the chore now.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CancelIntents {
            agent: people[0].index_u32(),
        });
    sim.flush_commands();
    assert!(sim.world().resource::<SavedDomestic>().cleanup.is_empty());
    let mut loaded = Sim::new_from_shipped_lot();
    loaded
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    assert_eq!(loaded.world_hash(), sim.world_hash());
    let sink = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, object)| {
            sim.world().resource::<Content>().0.object(object.0).id == "kitchen_sink"
        })
        .unwrap()
        .0;
    assert!(crate::placement::sale::validate_sale(sim.world(), sink.index_u32()).is_ok());
}

#[test]
fn interrupting_a_collected_cleanup_frees_the_hands_and_preserves_the_dishes() {
    let (mut sim, people, _, counter, _) = household();
    for person in &people {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
    }
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
    assert!(start_cleanup(sim.world_mut(), people[0], vec![0], true));
    for _ in 0..300 {
        sim.tick();
        if carried_dishes(sim.world()).get(&people[0].index_u32()) == Some(&2) {
            break;
        }
    }
    assert_eq!(
        carried_dishes(sim.world()).get(&people[0].index_u32()),
        Some(&2)
    );
    let pack = sim.world().resource::<Content>().0;
    let occupancy = crate::seating::occupancy(sim.world_mut());
    let from = sim.world().get::<Position>(people[0]).unwrap();
    let start = (from.x.round() as i32, from.y.round() as i32);
    let field = sim
        .world()
        .resource::<terri_core::TileGrid>()
        .distance_field(start)
        .unwrap();
    let objects: Vec<_> = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .map(|(entity, object)| (entity, object.0))
        .collect();
    // The bunk may already be occupied; use a free physical place with a real route.
    let (bed, ordinal, interaction) = sim.bed_places_of(people[0].index_u32()).unwrap()
        .into_iter()
        .filter(|place| place.occupant.is_none()
            && place.assignee.is_none_or(|person| person == people[0].index_u32()))
        .find_map(|place| {
            let &(bed, definition) = objects.iter().find(|(entity, _)| entity.index_u32() == place.bed)?;
            let definition = pack.object(definition);
            let interaction = definition.interactions.iter().position(|action| action.tags.contains(&pack.sleep_tag))? as u32;
            let access = crate::beds::navigation::Access::new(
                definition,
                &pack.sleep_tag,
                sim.world().get::<terri_core::ObjectFacing>(bed).map_or(definition.base_facing, |f| f.0),
                (place.x.round() as i32, place.y.round() as i32),
                &field,
            );
            let admitted = occupancy.admissions(
                pack, definition, people[0], sim.world().get::<SimId>(people[0]).copied(),
                Target { object: bed, interaction },
                sim.world().resource::<crate::beds::BedAssignments>(),
            ).into_iter().any(|admission| {
                matches!(admission, crate::beds::Admission::Sleep { ordinal, .. } if ordinal == place.ordinal)
                    && access.for_admission(admission)
                        .and_then(|reachable| reachable.route.path(sim.world().resource::<terri_core::TileGrid>(), start)).is_some()
            });
            admitted.then_some((bed, place.ordinal, interaction))
        }).expect("cleanup interruption needs an available reachable sleeping place");
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetBedAssignment {
            agent: people[0].index_u32(),
            place: Some((bed.index_u32(), ordinal)),
        });
    sim.flush_commands();
    assert!(sim
        .bed_places_of(people[0].index_u32())
        .unwrap()
        .iter()
        .any(|place| place.bed == bed.index_u32()
            && place.ordinal == ordinal
            && place.assignee == Some(people[0].index_u32())
            && place.occupant.is_none()));
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: people[0].index_u32(),
            object: bed.index_u32(),
            interaction,
        });
    sim.tick();
    sim.sync_render_buffer();
    assert_eq!(
        sim.world().get::<terri_core::SleepPlace>(people[0]),
        Some(&terri_core::SleepPlace(ordinal))
    );
    assert_eq!(
        sim.world().get::<Target>(people[0]).map(|target| target.object),
        Some(bed),
        "the sleep redirect must be admitted: blocked={} path={:?} queue={:?} events={:?} cleanup={:?}",
        sim.world().get::<terri_core::Blocked>(people[0]).is_some(),
        sim.world().get::<terri_core::Path>(people[0]),
        sim.world().get::<terri_core::IntentQueue>(people[0]),
        sim.action_events_since(0).events,
        sim.world().resource::<SavedDomestic>().cleanup,
    );
    assert_eq!(
        carried_dishes(sim.world()).get(&people[0].index_u32()),
        Some(&0),
        "admitted redirect must free the hands: chain={:?} cleanup={:?} events={:?}",
        sim.world().get::<ChainState>(people[0]),
        sim.world().resource::<SavedDomestic>().cleanup,
        sim.action_events_since(0).events,
    );
    assert_eq!(sim.world().get::<ChainState>(people[0]).unwrap().step, 0);
    assert_eq!(surface_items(sim.world()), vec![counter.index_u32(), 2, 0]);
    let mut loaded = Sim::new_from_shipped_lot();
    loaded
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    assert_eq!(loaded.world_hash(), sim.world_hash());
    assert_eq!(
        loaded.render_buffer().carried_dishes,
        sim.render_buffer().carried_dishes
    );
}

#[test]
fn selling_the_unused_last_sink_releases_pending_cleanup_and_keeps_attributed_mess() {
    let (mut sim, people, _, counter, _) = household();
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    assert!(start_cleanup(sim.world_mut(), people[0], vec![0], true));
    let sink = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, object)| {
            sim.world().resource::<Content>().0.object(object.0).id == "kitchen_sink"
        })
        .unwrap()
        .0;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SellObject {
            object: sink.index_u32(),
        });
    sim.flush_commands();
    assert!(sim.world().get_entity(sink).is_err());
    sim.tick();
    let state = sim.world().resource::<SavedDomestic>();
    assert!(state.cleanup.is_empty());
    assert_eq!(state.dishes[0].surface, counter.index_u32());
    assert_eq!(state.dishes[0].owner, 0);
    assert_eq!(state.dishes[0].units, 3);
    assert!(sim.world().get::<ChainState>(people[0]).is_none());
    let mut restored = Sim::new_from_shipped_lot();
    restored
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    assert_eq!(restored.world_hash(), sim.world_hash());
}

/// Person 0 has cooked dinner for the household and invited the three
/// hungry friends with ids 1 to 3 to the returned table; person 4 is
/// away at work.
fn shared_meal_scenario() -> (Sim, Vec<Entity>, Entity) {
    let (mut sim, _, _, counter, table) = household();
    for index in 3..5 {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::AddHousemate {
                name: format!("Guest {index}"),
                personality: 1,
                traits: vec![],
            });
        sim.flush_commands();
    }
    let mut people: Vec<Entity> = sim
        .world_mut()
        .query::<(Entity, &SimId)>()
        .iter(sim.world())
        .map(|(e, id)| (id.0, e))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    people.sort_by_key(|e| sim.world().get::<SimId>(*e).unwrap().0);
    for (index, person) in people.iter().enumerate() {
        sim.world_mut()
            .entity_mut(*person)
            .remove::<Path>()
            .remove::<terri_core::Career>();
        sim.world_mut()
            .get_mut::<Personality>(*person)
            .unwrap()
            .drain = [0.0; 7];
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
        sim.world_mut()
            .get_mut::<Needs>(*person)
            .unwrap()
            .set(NeedId::Hunger, 30.0);
        *sim.world_mut().get_mut::<Position>(*person).unwrap() = Position {
            x: 7.0 + index as f32,
            y: 8.0,
        };
    }
    let mut feelings = Relationships::default();
    for id in 1..5 {
        feelings.bump(SimId(id), 0.8);
    }
    sim.world_mut().entity_mut(people[0]).insert(feelings);
    let mut content = sim.world().resource::<Content>().0.clone();
    content.tuning.domestic.as_mut().unwrap().own_cleanup_min = 0.0;
    content.tuning.domestic.as_mut().unwrap().own_cleanup_bonus = 0.0;
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(content))));
    sim.world_mut().insert_resource(SavedDomestic::default());
    let chain = chain_index(sim.world(), "cook_dinner").unwrap();
    let food = sim
        .world()
        .resource::<Content>()
        .0
        .item_kinds
        .iter()
        .position(|item| item == "dinner")
        .unwrap() as u32;
    sim.world_mut().entity_mut(people[0]).insert((
        ChainState {
            chain,
            step: 5,
            fumble_scale: 1.0,
        },
        crate::test_content::completed_dinner_origin(),
        terri_core::Carrying(food),
    ));
    completed(sim.world_mut(), people[0], chain, 4, Some(counter), None);
    assert_eq!(
        sim.world().resource::<SavedDomestic>().meals[0].guests,
        vec![1, 2, 3]
    );
    bind_table(sim.world_mut(), people[0], table);
    sim.world_mut().entity_mut(people[4]).insert(AtWork {
        remaining_ticks: 10_000,
    });
    (sim, people, table)
}

#[test]
fn a_shared_meal_feeds_only_three_hungry_friends_at_distinct_table_positions() {
    let (mut sim, people, table) = shared_meal_scenario();
    let mut shared_seen = BTreeSet::new();
    let mut simultaneous = 0;
    let mut appreciation = std::collections::BTreeMap::<u32, usize>::new();
    for _ in 0..1000 {
        sim.tick();
        for effect in sim.relationship_effects().iter().filter(|effect| {
            effect.cause == crate::relationship_effects::RelationshipCause::MealShared
        }) {
            assert_eq!(effect.responsible, SimId(0));
            assert_eq!(
                effect.requested,
                sim.world()
                    .resource::<Content>()
                    .0
                    .tuning
                    .meal_appreciation_gain
            );
            *appreciation.entry(effect.affected.0).or_default() += 1;
        }
        let mut seats = BTreeSet::new();
        for person in &people[..4] {
            if sim
                .world()
                .get::<Target>(*person)
                .is_some_and(|target| target.object == table)
                && sim.world().get::<StepWork>(*person).is_some()
            {
                let pos = sim.world().get::<Position>(*person).unwrap();
                assert!(
                    seats.insert((pos.x.to_bits(), pos.y.to_bits())),
                    "diners have distinct seats"
                );
                shared_seen.insert(sim.world().get::<SimId>(*person).unwrap().0);
            }
        }
        if seats.len() == 4
            && sim
                .world()
                .resource::<SavedDomestic>()
                .meals
                .iter()
                .any(|meal| meal.dining_started)
        {
            simultaneous += 1;
        }
        let mut loaded = Sim::new_from_shipped_lot();
        loaded
            .world_mut()
            .insert_resource(*sim.world().resource::<Content>());
        loaded
            .load_current_v10_view(sim.current_v10_view())
            .unwrap();
        assert_eq!(loaded.world_hash(), sim.world_hash());
        // Continue the meal from the loaded snapshot, not the original world.
        sim = loaded;
        if sim.world().resource::<SavedDomestic>().meals.is_empty() {
            break;
        }
    }
    assert_eq!(
        appreciation,
        std::collections::BTreeMap::from([(1, 1), (2, 1), (3, 1)])
    );
    assert!(simultaneous >= 30 && shared_seen == BTreeSet::from([0, 1, 2, 3]), "all invited guests eat with company for a full interval: seen={shared_seen:?}, overlap={simultaneous}, state={:?}, people={:?}",
        sim.world().resource::<SavedDomestic>(), people.iter().map(|e| (*e, sim.world().get::<Position>(*e), sim.world().get::<ChainState>(*e), sim.world().get::<Target>(*e), sim.world().get::<Needs>(*e))).collect::<Vec<_>>());
    for person in &people[..4] {
        assert!(
            sim.world()
                .get::<Needs>(*person)
                .unwrap()
                .get(NeedId::Hunger)
                > 70.0
        );
    }
    assert_eq!(
        sim.world()
            .get::<Needs>(people[4])
            .unwrap()
            .get(NeedId::Hunger),
        30.0
    );
}

#[test]
fn malformed_domestic_claims_are_rejected_without_replacing_the_live_world() {
    let (mut sim, people, _, counter, _) = household();
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    start_cleanup(sim.world_mut(), people[0], vec![0], true);
    let before = sim.current_v5_view();
    for kind in 0..4 {
        let mut invalid = before.clone();
        match kind {
            0 => invalid.domestic = None,
            1 => invalid.domestic.as_mut().unwrap().cleanup[0].dishes.push(0),
            2 => invalid.domestic.as_mut().unwrap().cleanup[0].person = people[1].index_u32(),
            _ => invalid.domestic.as_mut().unwrap().dishes[0].surface = people[0].index_u32(),
        }
        assert!(sim.load_current_v5_view(invalid).is_err());
        assert_eq!(sim.current_v5_view(), before);
    }
    let mut shared = before.clone();
    let guest = shared
        .world
        .entities
        .iter_mut()
        .find(|entity| entity.index == people[1].index_u32())
        .unwrap();
    guest.chain = Some(terri_core::save::SavedChainState {
        chain: SHARED.into(),
        step: 1,
        fumble_scale: 1.0,
    });
    assert!(
        sim.load_current_v5_view(shared).is_err(),
        "an eat counter does not mint food without a real claim"
    );
}

fn plate_with_guests_finishing_their_activity() -> (Sim, Vec<Entity>, Entity) {
    let (mut sim, people, fridge, _, table) = household();
    for person in &people {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
    }
    let mut feelings = Relationships::default();
    feelings.bump(SimId(1), 0.8);
    feelings.bump(SimId(2), 0.8);
    sim.world_mut().entity_mut(people[0]).insert(feelings);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: people[0].index_u32(),
            object: fridge.index_u32(),
            interaction: 1,
        });
    let mut ready = false;
    for _ in 0..1500 {
        sim.tick();
        if sim
            .world()
            .get::<ChainState>(people[0])
            .is_some_and(|chain| chain.step == 4)
            && sim
                .world()
                .get::<StepWork>(people[0])
                .is_some_and(|work| work.remaining_ticks == 1)
        {
            ready = true;
            break;
        }
    }
    assert!(ready);
    for person in &people[1..] {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::CancelIntents {
                agent: person.index_u32(),
            });
    }
    sim.flush_commands();
    for (person, station_id) in people[1..].iter().zip(["bed", "television"]) {
        let (station, object) = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, object)| {
                sim.world().resource::<Content>().0.object(object.0).id == station_id
            })
            .map(|(station, object)| (station, object.0))
            .unwrap();
        sim.world_mut()
            .get_mut::<Needs>(*person)
            .unwrap()
            .set(NeedId::Hunger, 30.0);
        // CancelIntents keeps an autonomous ordinary use. Release its actual
        // place before replacing that target with the fixture's final tick.
        if let Some(previous) = sim.world().get::<Target>(*person).copied() {
            crate::reservations::release_now(sim.world_mut(), *person, previous);
        }
        sim.world_mut()
            .entity_mut(*person)
            .remove::<Path>()
            .insert((
                Target {
                    object: station,
                    interaction: 0,
                },
                Eating {
                    object,
                    interaction: 0,
                    remaining_ticks: 1,
                },
            ));
        let content = sim.world().resource::<Content>().0;
        if !content.sleep_tag.is_empty()
            && content.object(object).interactions[0]
                .tags
                .contains(&content.sleep_tag)
        {
            sim.world_mut()
                .entity_mut(*person)
                .insert(terri_core::SleepPlace(0));
        }
        sim.world_mut().entity_mut(station).insert(Reserved);
    }
    sim.tick();
    assert!(people[1..]
        .iter()
        .all(|person| sim.world().get::<terri_core::SleepPlace>(*person).is_none()));
    let state = sim.world().resource::<SavedDomestic>();
    assert_eq!(state.meals.len(), 1);
    assert_eq!(state.meals[0].guests, vec![1, 2]);
    assert_eq!(state.meals[0].table, None);
    assert!(people[1..].iter().all(|person| idle(sim.world(), *person)));
    (sim, people, table)
}

#[test]
fn plating_hands_idle_guests_to_shared_food_before_ordinary_autonomy() {
    let (mut sim, people, table) = plate_with_guests_finishing_their_activity();
    sim.tick();
    for guest in &people[1..] {
        let chain = sim.world().get::<ChainState>(*guest).unwrap();
        assert_eq!(
            sim.world().resource::<Content>().0.chains[chain.chain as usize].id,
            SHARED
        );
    }
    assert_eq!(
        sim.world().resource::<SavedDomestic>().meals[0].table,
        Some(table.index_u32())
    );
    for _ in 0..500 {
        sim.tick();
    }
    for guest in &people[1..] {
        assert!(
            sim.world()
                .get::<Needs>(*guest)
                .unwrap()
                .get(NeedId::Hunger)
                > 70.0
        );
    }
    assert!(sim.world().resource::<SavedDomestic>().meals.is_empty());
}

/// A guest held to wait for someone walking over to talk or argue is not
/// free for supper. Taking the plate anyway left a reserved recipient
/// cooking, a state the loader refuses, so Build mode could not open.
#[test]
fn a_guest_waiting_to_be_approached_joins_the_meal_only_when_released() {
    let (mut sim, people, _) = plate_with_guests_finishing_their_activity();
    sim.world_mut().entity_mut(people[1]).insert(Reserved);
    assert!(!idle(sim.world(), people[1]));
    sim.tick();
    assert!(sim.world().get::<ChainState>(people[1]).is_none());
    let joined = sim.world().get::<ChainState>(people[2]).unwrap();
    assert_eq!(
        sim.world().resource::<Content>().0.chains[joined.chain as usize].id,
        SHARED
    );
    sim.world_mut().entity_mut(people[1]).remove::<Reserved>();
    sim.tick();
    let late = sim.world().get::<ChainState>(people[1]).unwrap();
    assert_eq!(
        sim.world().resource::<Content>().0.chains[late.chain as usize].id,
        SHARED
    );
}

fn gathering_household() -> (Sim, Vec<Entity>, Entity) {
    let (mut sim, people, table) = plate_with_guests_finishing_their_activity();
    for _ in 0..200 {
        sim.tick();
        if sim.world().get::<StepWork>(people[0]).is_some() {
            assert!(!sim.world().resource::<SavedDomestic>().meals[0].dining_started);
            return (sim, people, table);
        }
    }
    panic!("cook never reached the gathering table");
}

#[test]
fn gathering_preserves_the_full_eating_interval_and_replays_after_loading() {
    let (mut sim, people, _) = gathering_household();
    let remaining = sim
        .world()
        .get::<StepWork>(people[0])
        .unwrap()
        .remaining_ticks;
    let mut loaded = Sim::new_from_shipped_lot();
    loaded
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    let mut gathering_ticks = 0;
    let mut began = false;
    for _ in 0..350 {
        sim.tick();
        loaded.tick();
        assert_eq!(sim.world_hash(), loaded.world_hash());
        let state = sim.world().resource::<SavedDomestic>();
        if state.meals.is_empty() {
            break;
        }
        if !state.meals[0].dining_started {
            gathering_ticks += 1;
            assert_eq!(
                sim.world()
                    .get::<StepWork>(people[0])
                    .unwrap()
                    .remaining_ticks,
                remaining
            );
        } else if !began {
            began = true;
            assert_eq!(
                sim.world()
                    .get::<StepWork>(people[0])
                    .unwrap()
                    .remaining_ticks,
                remaining - 1
            );
            assert!(people
                .iter()
                .all(|person| sim.world().get::<StepWork>(*person).is_some()));
        }
    }
    assert!(gathering_ticks > 10 && began);
    assert!(sim.world().resource::<SavedDomestic>().meals.is_empty());
}

#[test]
fn gathering_yields_to_critical_needs_player_interruptions_and_table_capacity() {
    let (sim, people, table) = gathering_household();
    let saved = sim.current_v5_view();
    for case in 0..4 {
        let mut changed = Sim::new_from_shipped_lot();
        changed.load_current_v5_view(saved.clone()).unwrap();
        match case {
            0 => changed
                .world_mut()
                .get_mut::<Needs>(people[0])
                .unwrap()
                .set(NeedId::Energy, 0.0),
            1 => {
                // Paused non-food orders take precedence; neither guest is required to arrive.
                for guest in &people[1..] {
                    changed.world_mut().entity_mut(*guest).insert(Target {
                        object: table,
                        interaction: 0,
                    });
                }
            }
            2 => {
                // Three committed diners cannot all fit while two other diners own seats.
                for id in 10..12 {
                    changed.world_mut().spawn((
                        SimId(id),
                        Target {
                            object: table,
                            interaction: crate::systems::chain::CHAIN_STEP,
                        },
                    ));
                }
            }
            _ => {
                // Walls can legally leave only two approaches to a dining table.
                let position = *changed.world().get::<Position>(table).unwrap();
                let origin = (position.x.round() as i32, position.y.round() as i32);
                let object = changed.world().get::<SmartObject>(table).unwrap();
                let footprint = crate::placed_footprint(
                    changed.world().resource::<Content>().0,
                    object.0,
                    changed.world().get::<terri_core::ObjectFacing>(table),
                );
                let cook_at = changed.world().get::<Position>(people[0]).unwrap();
                let cook_seat = (cook_at.x.round() as i32, cook_at.y.round() as i32);
                let grid = changed.world_mut().resource_mut::<TileGrid>().into_inner();
                let mut seats: Vec<_> = (origin.1 - 1..=origin.1 + footprint.depth as i32)
                    .flat_map(|y| {
                        (origin.0 - 1..=origin.0 + footprint.width as i32).map(move |x| (x, y))
                    })
                    .filter(|seat| grid.can_interact_with_rect(*seat, origin, footprint))
                    .collect();
                seats.sort_by_key(|seat| *seat != cook_seat);
                for seat in seats.into_iter().skip(2) {
                    let contact = (
                        seat.0
                            .clamp(origin.0, origin.0 + footprint.width as i32 - 1),
                        seat.1
                            .clamp(origin.1, origin.1 + footprint.depth as i32 - 1),
                    );
                    grid.set_edge_blocked(seat, contact, true);
                }
                assert_eq!(dining_capacity(changed.world(), table.index_u32()), 2);
            }
        }
        gather_diners(changed.world_mut());
        assert!(
            changed.world().resource::<SavedDomestic>().meals[0].dining_started,
            "gathering releases in case {case}"
        );
        // Gathering cannot restart when the excluding condition goes away.
        gather_diners(changed.world_mut());
        assert!(changed.world().resource::<SavedDomestic>().meals[0].dining_started);
    }
}

#[test]
fn guests_stand_to_eat_when_the_table_is_busy_and_the_cook_has_left() {
    let (mut sim, people, table) = plate_with_guests_finishing_their_activity();
    // The fixture requires a busy table across both guests' arrival. Keep a
    // real Sit long enough through authored test content, not a fabricated
    // countdown that routing can replace or loading can reject.
    let mut fixture_content = sim.world().resource::<Content>().0.clone();
    let table_kind = sim.world().get::<SmartObject>(table).unwrap().0;
    fixture_content.objects[table_kind.0 as usize].interactions[0].duration_ticks = 1000;
    let fixture_content = Box::leak(Box::new(fixture_content));
    sim.world_mut().insert_resource(Content(fixture_content));
    let other_holder = crate::household::spawn_member(
        sim.world_mut(),
        &fixture_content.personalities,
        &fixture_content.traits,
        crate::household::Member {
            name: "Seat holder".into(),
            personality: 0,
            position: Position { x: 2.0, y: 4.0 },
            needs: [100.0; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut()
        .get_mut::<Personality>(other_holder)
        .unwrap()
        .drain = [0.0; 7];
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CancelIntents {
            agent: people[0].index_u32(),
        });
    sim.flush_commands();
    *sim.world_mut().get_mut::<Position>(people[0]).unwrap() = Position { x: 2.0, y: 2.0 };
    // Occupy the table through a real Sit order and its physical chair lease.
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: people[0].index_u32(),
            object: table.index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: other_holder.index_u32(),
            object: table.index_u32(),
            interaction: 0,
        });
    sim.flush_commands();
    let mut standing_guests = BTreeSet::new();
    let mut claimed_guests = BTreeSet::new();
    let mut standing_replay: Option<Sim> = None;
    let observation_bound = fixture_content.object(table_kind).interactions[0].duration_ticks;
    for _ in 0..observation_bound {
        sim.tick();
        if let Some(restored) = &mut standing_replay {
            restored.tick();
            assert_eq!(restored.world_hash(), sim.world_hash());
        }
        if let Some(state) = sim.world().get_resource::<SavedDining>() {
            for diner in &state.diners {
                let Some(guest) = people[1..].iter().find(|p| p.index_u32() == diner.person) else {
                    continue;
                };
                // A later ordinary Sit owns a chair legitimately. Only actual
                // shared-meal work proves that the food was eaten standing.
                if crate::seating::kind(sim.world(), diner) != Some(crate::seating::UseKind::Meal) {
                    continue;
                }
                if claimed_guests.insert(diner.person) {
                    assert_eq!(
                        crate::dining::ordinary_sitting(sim.world(), people[0]),
                        Some(table)
                    );
                }
                assert_eq!(diner.chair, None);
                if sim.world().get::<StepWork>(*guest).is_none() {
                    continue;
                }
                assert_eq!(
                    crate::dining::ordinary_sitting(sim.world(), people[0]),
                    Some(table)
                );
                standing_guests.insert(diner.person);
            }
        }
        if standing_replay.is_none() && !standing_guests.is_empty() {
            let mut restored = Sim::new_from_shipped_lot();
            restored
                .world_mut()
                .insert_resource(Content(fixture_content));
            restored
                .load_current_v10_view(sim.current_v10_view())
                .unwrap();
            assert_eq!(restored.world_hash(), sim.world_hash());
            standing_replay = Some(restored);
        }
        if standing_guests.len() == people.len() - 1 {
            break;
        }
    }
    assert_eq!(
        standing_guests,
        people[1..].iter().map(|p| p.index_u32()).collect()
    );
    let mut restored = standing_replay.expect("saved during standing meal work");
    for _ in 0..500 {
        sim.tick();
        restored.tick();
        assert_eq!(restored.world_hash(), sim.world_hash());
    }
    assert!(sim.world().resource::<SavedDomestic>().meals.is_empty());
    for guest in &people[1..] {
        assert!(
            sim.world()
                .get::<Needs>(*guest)
                .unwrap()
                .get(NeedId::Hunger)
                > 70.0
        );
    }
}

#[test]
fn prepared_food_does_not_replace_player_orders_or_critical_rest() {
    let (mut sim, people, _) = plate_with_guests_finishing_their_activity();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: people[1].index_u32(),
            object: 0,
            interaction: 0,
        });
    sim.world_mut()
        .get_mut::<Needs>(people[2])
        .unwrap()
        .set(NeedId::Energy, 0.0);
    sim.tick();
    let chain = sim.world().get::<ChainState>(people[1]).unwrap();
    assert_eq!(
        sim.world().resource::<Content>().0.chains[chain.chain as usize].id,
        SNACK
    );
    assert!(sim.world().resource::<SavedDomestic>().meals[0]
        .claimed
        .is_empty());
    sim.tick();
    let chain = sim.world().get::<ChainState>(people[1]).unwrap();
    assert_eq!(
        sim.world().resource::<Content>().0.chains[chain.chain as usize].id,
        SNACK
    );
}

#[test]
fn a_later_solo_meal_does_not_inherit_an_older_shared_table() {
    let (mut sim, people, _, counter, table) = household();
    let chain = chain_index(sim.world(), "cook_dinner").unwrap();
    let state = SavedDomestic {
        meals: vec![SavedMeal {
            cook: 0,
            counter: counter.index_u32(),
            table: Some(table.index_u32()),
            guests: vec![1],
            claimed: vec![],
            collected: vec![],
            eaten: vec![],
            scale: 1.0,
            tick: 0,
            dining_started: false,
        }],
        serving_meals: vec![(0, 0)],
        ..Default::default()
    };
    sim.world_mut().insert_resource(state);
    // A new solo meal has no guests, while the earlier portion remains available.
    completed(sim.world_mut(), people[0], chain, 4, Some(counter), None);
    let state = sim.world().resource::<SavedDomestic>();
    assert!(state.serving_meals.is_empty());
    assert_eq!(
        step_station(
            state,
            people[0].index_u32(),
            Some(SimId(0)),
            "cook_dinner",
            5
        ),
        None
    );
    assert_eq!(state.meals[0].table, Some(table.index_u32()));
}

#[test]
fn table_binding_changes_only_the_current_cooks_batch_or_active_guests_plate() {
    let mut old = SavedMeal {
        cook: 0,
        counter: 1,
        table: None,
        guests: vec![1, 2],
        claimed: vec![1],
        collected: vec![],
        eaten: vec![1],
        scale: 1.0,
        tick: 1,
        dining_started: false,
    };
    let mut current = old.clone();
    current.tick = 2;
    current.guests = vec![1];
    current.eaten.clear();
    let mut state = SavedDomestic {
        meals: vec![old.clone(), current.clone()],
        serving_meals: vec![(0, 2)],
        ..Default::default()
    };
    bind_meal_table(&mut state, SimId(0), 7, "cook_dinner");
    assert_eq!(state.meals[0], old);
    assert_eq!(state.meals[1].table, Some(7));
    state.meals[1].table = None;
    bind_meal_table(&mut state, SimId(1), 8, SHARED);
    assert_eq!(state.meals[0], old);
    assert_eq!(state.meals[1].table, Some(8));
    old.table = Some(9);
    state.meals[0] = old;
    assert_eq!(
        step_station(&state, 34, Some(SimId(0)), "cook_dinner", 5),
        Some(8)
    );
    // Cancelling the cook removes only its association; the guest keeps the batch.
    state.serving_meals.clear();
    assert_eq!(
        step_station(&state, 34, Some(SimId(0)), "cook_dinner", 5),
        None
    );
    assert_eq!(step_station(&state, 35, Some(SimId(1)), SHARED, 1), Some(8));
}

#[test]
fn current_meal_identity_survives_saves_and_rejects_invalid_references() {
    let (mut sim, people, _) = plate_with_guests_finishing_their_activity();
    let saved = sim.current_v6_view();
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_current_v6_view(saved.clone()).unwrap();
    assert_eq!(loaded.world_hash(), sim.world_hash());
    for case in 0..4 {
        let mut bad = saved.clone();
        let serving = &mut bad.legacy.domestic.as_mut().unwrap().serving_meals;
        match case {
            0 => serving[0].1 += 1,
            1 => serving.push(serving[0]),
            2 => serving[0].0 = 1,
            _ => {
                let meals = &mut bad.legacy.domestic.as_mut().unwrap().meals;
                let mut duplicate = meals[0].clone();
                meals[0].guests = vec![1];
                duplicate.guests = vec![2];
                meals.push(duplicate);
            }
        }
        assert_eq!(
            loaded.load_current_v6_view(bad),
            Err(SaveError::InvalidValue)
        );
        assert_eq!(loaded.world_hash(), sim.world_hash());
    }
    sim.tick();
    let assigned = sim.current_v6_view();
    loaded.load_current_v6_view(assigned.clone()).unwrap();
    assert_eq!(loaded.world_hash(), sim.world_hash());
    assert_eq!(
        sim.world().get::<Target>(people[0]).unwrap().interaction,
        crate::systems::chain::CHAIN_STEP
    );
    let mut bad = assigned;
    bad.legacy.domestic.as_mut().unwrap().meals[0].table = None;
    assert_eq!(
        loaded.load_current_v6_view(bad),
        Err(SaveError::InvalidValue)
    );
    assert_eq!(loaded.world_hash(), sim.world_hash());
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CancelIntents {
            agent: people[0].index_u32(),
        });
    sim.flush_commands();
    assert!(sim
        .world()
        .resource::<SavedDomestic>()
        .serving_meals
        .is_empty());
    loaded
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    assert_eq!(loaded.world_hash(), sim.world_hash());
}

#[test]
fn abandoned_shared_plate_becomes_a_counter_dish_and_reservation_has_multiple_owners() {
    let (mut sim, people, _, counter, table) = household();
    sim.world_mut().insert_resource(SavedDomestic {
        meals: vec![SavedMeal {
            cook: 0,
            counter: counter.index_u32(),
            table: Some(table.index_u32()),
            guests: vec![1],
            claimed: vec![1],
            collected: vec![],
            eaten: vec![],
            scale: 0.25,
            tick: 0,
            dining_started: false,
        }],
        ..Default::default()
    });
    tick(sim.world_mut());
    let state = sim.world().resource::<SavedDomestic>();
    assert!(state.meals.is_empty());
    assert!(state
        .dishes
        .iter()
        .any(|dish| dish.surface == counter.index_u32() && dish.owner == 1));
    sim.world_mut().entity_mut(table).insert(Reserved);
    for person in &people[..2] {
        sim.world_mut().entity_mut(*person).insert(Target {
            object: table,
            interaction: crate::systems::chain::CHAIN_STEP,
        });
    }
    crate::reservations::release_now(
        sim.world_mut(),
        people[0],
        terri_core::Target {
            object: table,
            interaction: crate::systems::chain::CHAIN_STEP,
        },
    );
    assert!(sim.world().get::<Reserved>(table).is_some());
    sim.world_mut().entity_mut(people[0]).remove::<Target>();
    crate::reservations::release_now(
        sim.world_mut(),
        people[1],
        terri_core::Target {
            object: table,
            interaction: crate::systems::chain::CHAIN_STEP,
        },
    );
    assert!(sim.world().get::<Reserved>(table).is_none());
}

#[test]
fn a_visitor_draws_once_per_entry_with_the_employment_and_company_boost() {
    let (mut sim, people, _, counter, _) = household();
    let observer = people[1];
    for person in &people {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
        sim.world_mut()
            .entity_mut(*person)
            .insert(ChainState::begin(0));
    }
    let counter_position = *sim.world().get::<Position>(counter).unwrap();
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = Position {
        x: counter_position.x,
        y: counter_position.y + 1.0,
    };
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    for (employed, alone, chance) in [
        (true, false, 0.343),
        (false, false, 0.43918),
        (false, true, 0.61032),
    ] {
        let mut actor = sim.world_mut().entity_mut(observer);
        if employed {
            actor.insert(terri_core::Career(0));
        } else {
            actor.remove::<terri_core::Career>();
        }
        if alone {
            for &other in people.iter().filter(|&&person| person != observer) {
                sim.world_mut().entity_mut(other).insert(AtWork {
                    remaining_ticks: 30,
                });
            }
        }
        let mut decisions = 0;
        for seed in 0..100 {
            sim.world_mut().entity_mut(observer).remove::<ChainState>();
            if let Some(mut dining) = sim.world_mut().get_resource_mut::<SavedDining>() {
                dining.opportunities.clear();
            }
            let state = sim.world_mut().resource_mut::<SavedDomestic>().into_inner();
            state.cleanup.clear();
            state.visits.clear();
            state.cleanliness = people
                .iter()
                .map(|person| (person.index_u32(), 1.0))
                .collect();
            let mut expected = SimRng::from_seed(seed);
            let accepted = expected.next_f32() < chance;
            sim.world_mut().insert_resource(SimRng::from_seed(seed));
            tick(sim.world_mut());
            assert_eq!(
                !sim.world().resource::<SavedDomestic>().cleanup.is_empty(),
                accepted,
                "employed={employed}, alone={alone}, seed={seed}"
            );
            assert_eq!(
                *sim.world().resource::<SimRng>(),
                expected,
                "one entry consumes exactly one draw"
            );
            tick(sim.world_mut());
            assert_eq!(
                *sim.world().resource::<SimRng>(),
                expected,
                "remaining in the room does not roll again"
            );
            decisions += usize::from(accepted);
        }
        assert!(decisions > 0 && decisions < 100);
    }
}

#[test]
fn the_hash_observes_domestic_identity_memory_claims_and_quality() {
    let (mut sim, people, _, counter, table) = household();
    let state = SavedDomestic {
        cleanliness: vec![(people[0].index_u32(), 0.6)],
        dishes: vec![SavedDishes {
            id: 0,
            surface: counter.index_u32(),
            owner: 0,
            units: 3,
        }],
        visits: vec![SavedRoomVisit {
            person: people[1].index_u32(),
            room: 0,
            seen: vec![0],
        }],
        cleanup: vec![SavedCleanup {
            person: people[0].index_u32(),
            dishes: vec![0],
            collected: vec![],
            directed: true,
        }],
        meals: vec![SavedMeal {
            cook: 0,
            counter: counter.index_u32(),
            table: Some(table.index_u32()),
            guests: vec![1, 2],
            claimed: vec![1],
            collected: vec![],
            eaten: vec![],
            scale: 1.0,
            tick: 0,
            dining_started: false,
        }],
        next_dish: 1,
        serving_meals: vec![(0, 0)],
    };
    sim.world_mut().insert_resource(state.clone());
    let baseline = sim.world_hash();
    for field in 0..19 {
        let mut changed = state.clone();
        match field {
            0 => changed.cleanliness[0].1 = 0.7,
            1 => changed.dishes[0].owner = 1,
            2 => changed.dishes[0].surface = table.index_u32(),
            3 => changed.dishes[0].units = 2,
            4 => changed.next_dish += 1,
            5 => changed.visits[0].room = 1,
            6 => changed.visits[0].seen.clear(),
            7 => changed.cleanup[0].collected.push(0),
            8 => changed.cleanup[0].directed = false,
            9 => changed.meals[0].scale = 0.25,
            10 => changed.meals[0].tick = 1,
            11 => changed.meals[0].claimed.push(2),
            12 => changed.meals[0].eaten.push(1),
            13 => changed.meals[0].collected.push(1),
            14 => changed.meals[0].table = None,
            15 => changed.serving_meals.clear(),
            16 => changed.serving_meals[0].0 = 1,
            17 => changed.serving_meals[0].1 = 1,
            _ => changed.meals[0].dining_started = true,
        }
        sim.world_mut().insert_resource(changed);
        assert_ne!(
            baseline,
            sim.world_hash(),
            "hash observes domestic field {field}"
        );
        sim.world_mut().insert_resource(state.clone());
        assert_eq!(baseline, sim.world_hash());
    }
}

#[test]
fn privacy_substitution_suspends_collected_cleanup_and_replays() {
    let (mut sim, people, _, counter, _) = household();
    for person in &people {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
    }
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
    assert!(start_cleanup(sim.world_mut(), people[0], vec![0], true));
    for _ in 0..300 {
        sim.tick();
        if carried_dishes(sim.world()).get(&people[0].index_u32()) == Some(&2) {
            break;
        }
    }
    assert_eq!(
        carried_dishes(sim.world()).get(&people[0].index_u32()),
        Some(&2)
    );
    sim.world_mut()
        .get_mut::<Needs>(people[0])
        .unwrap()
        .set(NeedId::Energy, 4.0);
    let safe = sim.world().resource::<terri_core::TileGrid>().clone();
    assert!(crate::privacy::substitute(
        sim.world_mut(),
        people[0],
        NeedId::Energy as u8,
        &safe,
        false
    ));
    assert_eq!(
        carried_dishes(sim.world()).get(&people[0].index_u32()),
        Some(&0)
    );
    assert_eq!(sim.world().get::<ChainState>(people[0]).unwrap().step, 0);
    assert_eq!(surface_items(sim.world()), vec![counter.index_u32(), 2, 0]);
    let mut replay = Sim::new_from_shipped_lot();
    replay
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    for _ in 0..40 {
        sim.tick();
        replay.tick();
        assert_eq!(sim.world_hash(), replay.world_hash());
    }
}

#[test]
fn mess_diagnostics_survive_full_tick_and_report_clamping() {
    let (mut sim, people, _, counter, _) = household();
    let observer = people[1];
    let position = *sim.world().get::<Position>(counter).unwrap();
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = position;
    sim.world_mut()
        .entity_mut(observer)
        .insert(ChainState::begin(0));
    let mut feelings = Relationships::default();
    feelings.bump(SimId(0), -0.999);
    sim.world_mut().entity_mut(observer).insert(feelings);
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(observer.index_u32(), 1.0)],
        ..Default::default()
    });
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    crate::neglect::tests::age(&mut sim);
    sim.tick();
    let effect = sim
        .relationship_effects()
        .iter()
        .find(|e| {
            e.cause == crate::relationship_effects::RelationshipCause::HouseholdMess
                && e.affected == SimId(1)
                && e.responsible == SimId(0)
        })
        .unwrap();
    assert!((effect.requested + 0.003 * 9.0 / 19.0).abs() < 0.00001);
    assert!((effect.actual + 0.001).abs() < 0.00001);
}

#[test]
fn privacy_station_routes_preserve_owned_counter_and_unique_dining_seats() {
    let (mut sim, people, _, counter, table) = household();
    let pack = sim.world().resource::<Content>().0;
    let other_counter =
        sim.spawn_object(Position { x: 6.0, y: 12.0 }, pack.find("counter").unwrap());
    let shared = pack
        .chains
        .iter()
        .position(|chain| chain.id == SHARED)
        .unwrap() as u32;
    let state = SavedDomestic {
        meals: vec![SavedMeal {
            cook: 0,
            counter: counter.index_u32(),
            table: Some(table.index_u32()),
            guests: vec![1, 2],
            claimed: vec![1, 2],
            collected: vec![1, 2],
            eaten: vec![],
            scale: 1.0,
            tick: 0,
            dining_started: false,
        }],
        ..Default::default()
    };
    let grid = sim.world().resource::<terri_core::TileGrid>().clone();
    let route = |station: Entity, step, occupants: &[BoundaryOccupant], state: &SavedDomestic| {
        boundary_route(
            pack,
            Some(state),
            people[1],
            Some(SimId(1)),
            ChainState {
                chain: shared,
                step,
                ..ChainState::begin(shared)
            },
            None,
            station,
            sim.world().get::<SmartObject>(station).unwrap().0,
            sim.world().get::<terri_core::ObjectFacing>(station),
            *sim.world().get::<Position>(station).unwrap(),
            *sim.world().get::<Position>(people[1]).unwrap(),
            &grid,
            true,
            occupants,
        )
    };
    assert!(route(counter, 0, &[], &state).is_some());
    assert!(
        route(other_counter, 0, &[], &state).is_none(),
        "a different role-compatible owned pickup must fail"
    );
    assert!(
        route(table, 1, &[], &state).is_none(),
        "dining requires its exact claim"
    );
    let endpoint = grid
        .find_path_adjacent(
            (
                sim.world().get::<Position>(people[1]).unwrap().x as i32,
                sim.world().get::<Position>(people[1]).unwrap().y as i32,
            ),
            (
                sim.world().get::<Position>(table).unwrap().x as i32,
                sim.world().get::<Position>(table).unwrap().y as i32,
            ),
            crate::placed_footprint(
                pack,
                sim.world().get::<SmartObject>(table).unwrap().0,
                sim.world().get::<terri_core::ObjectFacing>(table),
            ),
        )
        .unwrap()
        .last()
        .copied()
        .unwrap();
    let claimed = BoundaryOccupant {
        actor: people[1],
        target: Target {
            object: table,
            interaction: crate::systems::chain::CHAIN_STEP,
        },
        chain: Some(ChainState {
            chain: shared,
            step: 1,
            ..ChainState::begin(shared)
        }),
        seat: endpoint,
        dining_endpoint: Some(endpoint),
    };
    assert_eq!(
        route(table, 1, std::slice::from_ref(&claimed), &state)
            .unwrap()
            .last(),
        Some(&endpoint)
    );
    assert!(
        route(other_counter, 1, &[claimed], &state).is_none(),
        "a detour cannot move the claim to another station"
    );
}

#[test]
fn own_old_dishes_lower_mood_without_self_resentment() {
    let (mut sim, people, _, counter, _) = household();
    let observer = people[1];
    let owner = sim.world().get::<SimId>(observer).unwrap().0;
    *sim.world_mut().get_mut::<Position>(observer).unwrap() =
        *sim.world().get::<Position>(counter).unwrap();
    for person in &people {
        sim.world_mut()
            .entity_mut(*person)
            .insert(ChainState::begin(0));
    }
    add_dishes(sim.world_mut(), counter.index_u32(), owner, 3);
    crate::neglect::tests::age(&mut sim);
    tick(sim.world_mut());
    assert!(mood_penalty(sim.world(), observer).unwrap() > 0.0);
    assert_eq!(
        sim.world()
            .get::<Relationships>(observer)
            .map_or(0.0, |r| r.feeling(SimId(owner))),
        0.0
    );
}

/// Queue mode appends every order ([I-plain-order-goes-first]), so three
/// `Grab a snack` orders placed in one paused moment are three snacks,
/// one after another. A chain order lives in the queue until the chain
/// it started finishes, exactly as an ordinary order lives until its
/// interaction completes: the waiting snacks stay behind the running
/// one instead of replacing it, and the order count falls by one per
/// finished snack.
#[test]
fn queued_snack_orders_run_one_after_another() {
    let (mut sim, people, fridge, _, _) = household();
    let person = people[0];
    for other in &people[1..] {
        *sim.world_mut().get_mut::<Needs>(*other).unwrap() = Needs::all_at(100.0);
    }
    let pack = sim.world().resource::<Content>().0;
    let fridge_def = sim.world().get::<SmartObject>(fridge).unwrap().0;
    let row = pack
        .object(fridge_def)
        .interactions
        .iter()
        .position(|action| action.id == "grab_snack")
        .expect("the shipped fridge offers a snack") as u32;
    let snack_chain = pack
        .chains
        .iter()
        .position(|chain| chain.id == SNACK)
        .expect("the snack chain") as u32;
    const ORDERS: usize = 3;
    for _ in 0..ORDERS {
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObject {
                agent: person.index_u32(),
                object: fridge.index_u32(),
                interaction: row,
            });
    }

    let start = sim.world().resource::<terri_core::SimClock>().tick;
    let mut ticks = 0_u64;
    let mut running = false;
    let mut finished = 0_usize;
    for _ in 0..6000 {
        sim.tick();
        ticks += 1;
        let now = sim
            .world()
            .get::<ChainState>(person)
            .is_some_and(|state| state.chain == snack_chain);
        if running && !now {
            finished += 1;
            assert_eq!(
                sim.queued_orders_of(person.index_u32()),
                ORDERS - finished,
                "snack {finished} finished: the orders still waiting"
            );
        }
        running = now;
        if finished == ORDERS {
            break;
        }
    }
    assert_eq!(
        sim.world().resource::<terri_core::SimClock>().tick,
        start + ticks,
        "one clock tick per loop tick"
    );
    assert_eq!(
        finished, ORDERS,
        "every queued snack order must run as its own snack within {ticks} ticks"
    );
}

/// A "Clean dishes" order given to a housemate already washing up on
/// their own account widens the task to every dish and marks it
/// directed, as it did when every chain order restarted its chain. The
/// order then stays queued, served by the directed task, until the
/// washing up is done.
#[test]
fn a_cleanup_order_takes_over_an_autonomous_cleanup() {
    let (mut sim, people, _, counter, _) = household();
    for person in &people {
        *sim.world_mut().get_mut::<Needs>(*person).unwrap() = Needs::all_at(100.0);
    }
    let person = people[0];
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
    add_dishes(sim.world_mut(), counter.index_u32(), 1, 2);
    assert!(start_cleanup(sim.world_mut(), person, vec![0], false));
    let pack = sim.world().resource::<Content>().0;
    let sink = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, object)| pack.object(object.0).id == "kitchen_sink")
        .expect("the shipped lot has a sink")
        .0;
    let sink_def = sim.world().get::<SmartObject>(sink).unwrap().0;
    let row = crate::action_rows::rows(pack, sink_def)
        .into_iter()
        .find(|row| row.public && row.recipe.is_some_and(|(_, chain)| chain.id == CLEANUP))
        .expect("public cleanup action")
        .row;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: person.index_u32(),
            object: sink.index_u32(),
            interaction: row,
        });
    sim.tick();
    let task = |sim: &Sim| {
        sim.world()
            .resource::<SavedDomestic>()
            .cleanup
            .iter()
            .find(|task| task.person == person.index_u32())
            .cloned()
    };
    let taken_over = task(&sim).expect("the order keeps a cleanup task");
    assert!(taken_over.directed, "the order makes the task directed");
    assert_eq!(taken_over.dishes, vec![0, 1], "the order covers every dish");
    assert_eq!(sim.queued_orders_of(person.index_u32()), 1);

    let start = sim.world().resource::<terri_core::SimClock>().tick;
    let mut ticks = 0_u64;
    let mut finished = false;
    for _ in 0..3000 {
        sim.tick();
        ticks += 1;
        match task(&sim) {
            Some(task) => {
                assert!(
                    task.directed,
                    "tick {ticks}: the directed task is not restarted"
                );
                assert_eq!(sim.queued_orders_of(person.index_u32()), 1);
            }
            None => {
                finished = true;
                break;
            }
        }
    }
    assert_eq!(
        sim.world().resource::<terri_core::SimClock>().tick,
        start + ticks,
        "one clock tick per loop tick"
    );
    assert!(finished, "the washing up finishes within the bound");
    assert_eq!(
        sim.queued_orders_of(person.index_u32()),
        0,
        "the order is settled with the task"
    );
}

#[test]
fn targeted_mixed_orders_preserve_scope_and_generic_ownership() {
    for fixed in [true, false] {
        for first in [true, false] {
            let (mut sim, person, counter, table) = targeted_fixture();
            add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
            add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
            add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::CleanDishesFirst {
                    agent: person.index_u32(),
                    surface: table.index_u32(),
                    dishes: fixed.then_some(vec![0]),
                });
            sim.tick();
            assert!(crate::targeted_cleanup::has_active(
                sim.world(),
                person.index_u32()
            ));
            let pack = sim.world().resource::<Content>().0;
            let sink = sim
                .world_mut()
                .query::<(Entity, &SmartObject)>()
                .iter(sim.world())
                .find(|(_, o)| pack.object(o.0).id == "kitchen_sink")
                .unwrap()
                .0;
            let kind = sim.world().get::<SmartObject>(sink).unwrap().0;
            let row = crate::action_rows::rows(pack, kind)
                .into_iter()
                .find(|row| row.public && row.recipe.is_some_and(|(_, chain)| chain.id == CLEANUP))
                .unwrap()
                .row;
            let command = if first {
                SimCommand::UseObjectFirst {
                    agent: person.index_u32(),
                    object: sink.index_u32(),
                    interaction: row,
                }
            } else {
                SimCommand::UseObject {
                    agent: person.index_u32(),
                    object: sink.index_u32(),
                    interaction: row,
                }
            };
            sim.world_mut().resource_mut::<CommandQueue>().push(command);
            sim.flush_commands();
            assert!(sim
                .action_queue_of(person.index_u32())
                .iter()
                .any(|label| label.contains("Clean dishes")));
            let mut restored = Sim::new_from_shipped_lot();
            restored
                .load_current_v10_view(sim.current_v10_view())
                .unwrap();
            let mut finished = false;
            for _ in 0..2000 {
                sim.tick();
                restored.tick();
                assert_eq!(sim.world_hash(), restored.world_hash());
                if !first && crate::targeted_cleanup::has_active(sim.world(), person.index_u32()) {
                    assert!(sim
                        .world()
                        .resource::<SavedDomestic>()
                        .dishes
                        .iter()
                        .any(|d| d.id == 2));
                }
                if sim.world().resource::<SavedDomestic>().dishes.is_empty() {
                    finished = true;
                    break;
                }
            }
            assert!(finished, "fixed={fixed}, first={first}");
            assert_eq!(sim.queued_orders_of(person.index_u32()), 0);
        }
    }
}

#[test]
fn targeted_queued_surface_waits_through_repeat_collection_and_stale_first() {
    let (mut sim, person, counter, table) = targeted_fixture();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: None,
        });
    sim.tick();
    let stale_id = sim.world().resource::<SavedDomestic>().next_dish;
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    sim.world_mut()
        .resource_mut::<SavedDomestic>()
        .dishes
        .retain(|d| d.id != stale_id);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: counter.index_u32(),
            dishes: Some(vec![stale_id]),
        });
    sim.flush_commands();
    assert_eq!(
        crate::targeted_cleanup::active_surface(sim.world(), person.index_u32()),
        Some(table.index_u32())
    );
    // Cancel the stale queued request while preserving the active task via a
    // fresh snapshot whose ordinary queue contains only the later surface.
    sim.world_mut()
        .get_mut::<terri_core::IntentQueue>(person)
        .unwrap()
        .clear();
    crate::targeted_cleanup::tick(sim.world_mut());
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishes {
            agent: person.index_u32(),
            surface: counter.index_u32(),
            dishes: None,
        });
    sim.flush_commands();
    let mut restored = Sim::new_from_shipped_lot();
    restored
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    let mut added = false;
    let mut finished = false;
    for _ in 0..2000 {
        sim.tick();
        restored.tick();
        assert_eq!(sim.world_hash(), restored.world_hash());
        if !added
            && sim
                .world()
                .get::<ChainState>(person)
                .is_some_and(|c| c.step > 0)
        {
            add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
            add_dishes(restored.world_mut(), table.index_u32(), 0, 1);
            added = true;
        }
        if crate::targeted_cleanup::active_surface(sim.world(), person.index_u32())
            == Some(table.index_u32())
        {
            assert!(sim
                .world()
                .resource::<SavedDomestic>()
                .dishes
                .iter()
                .any(|d| d.id == 1));
        }
        if sim.world().resource::<SavedDomestic>().dishes.is_empty() {
            finished = true;
            break;
        }
    }
    assert!(added && finished);
}

#[test]
fn targeted_first_preserves_generic_orders_waiting_behind_it() {
    let (mut sim, person, counter, table) = targeted_fixture();
    add_dishes(sim.world_mut(), table.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), table.index_u32(), 1, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    let pack = sim.world().resource::<Content>().0;
    let sink = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| pack.object(o.0).id == "kitchen_sink")
        .unwrap()
        .0;
    let row = pack
        .object(sim.world().get::<SmartObject>(sink).unwrap().0)
        .interactions
        .iter()
        .position(|action| action.id == "clean_dishes")
        .unwrap() as u32;
    let generic = SimCommand::UseObject {
        agent: person.index_u32(),
        object: sink.index_u32(),
        interaction: row,
    };
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(generic.clone());
    sim.tick();
    assert_eq!(
        sim.world().resource::<SavedDomestic>().cleanup[0]
            .dishes
            .len(),
        3
    );
    sim.world_mut().resource_mut::<CommandQueue>().push(generic);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanDishesFirst {
            agent: person.index_u32(),
            surface: table.index_u32(),
            dishes: Some(vec![0]),
        });
    sim.tick();
    assert!(crate::targeted_cleanup::has_active(
        sim.world(),
        person.index_u32()
    ));
    assert_eq!(
        sim.world().resource::<SavedDomestic>().cleanup[0].dishes,
        vec![0]
    );
    assert_eq!(sim.queued_orders_of(person.index_u32()), 2);
    assert_eq!(
        sim.action_queue_of(person.index_u32())
            .iter()
            .skip(1)
            .filter(|label| label.contains("Clean dishes"))
            .count(),
        2
    );
    let mut restored = Sim::new_from_shipped_lot();
    restored
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    let mut finished = false;
    for _ in 0..2000 {
        sim.tick();
        restored.tick();
        assert_eq!(sim.world_hash(), restored.world_hash());
        if crate::targeted_cleanup::has_active(sim.world(), person.index_u32()) {
            assert_eq!(sim.queued_orders_of(person.index_u32()), 2);
        }
        if sim.world().resource::<SavedDomestic>().dishes.is_empty()
            && sim.queued_orders_of(person.index_u32()) == 0
        {
            finished = true;
            break;
        }
    }
    assert!(finished);
}

#[test]
fn targeted_generic_order_waits_for_a_first_floor_chore() {
    let (mut sim, person, counter, _) = targeted_fixture();
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    let pack = sim.world().resource::<Content>().0;
    let sink = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| pack.object(o.0).id == "kitchen_sink")
        .unwrap()
        .0;
    let row = pack
        .object(sim.world().get::<SmartObject>(sink).unwrap().0)
        .interactions
        .iter()
        .position(|action| action.id == "clean_dishes")
        .unwrap() as u32;
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: person.index_u32(),
            object: sink.index_u32(),
            interaction: row,
        });
    sim.tick();
    let room = crate::room_regions::RoomRegions::from_world(sim.world())
        .at((1, 1))
        .unwrap();
    let cell = sim.world().resource::<TileGrid>().width() as u32 + 1;
    let mut state = sim
        .world_mut()
        .resource_mut::<terri_core::chores::SavedChores>();
    state.floors.retain(|(id, _)| *id != cell);
    state.floors.push((cell, 1000));
    state.floors.sort_unstable();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::CleanChoreFirst {
            agent: person.index_u32(),
            key: terri_core::chores::ChoreKey {
                kind: terri_core::chores::ChoreKind::Floors,
                target: room,
            },
        });
    sim.tick();
    assert!(sim
        .world()
        .get::<terri_core::chores::ChoreWork>(person)
        .is_some());
    let mut restored = Sim::new_from_shipped_lot();
    restored
        .load_current_v10_view(sim.current_v10_view())
        .unwrap();
    let mut chore_finished = false;
    let mut all_finished = false;
    for _ in 0..2000 {
        sim.tick();
        restored.tick();
        assert_eq!(sim.world_hash(), restored.world_hash());
        let state = sim.world().resource::<terri_core::chores::SavedChores>();
        if !chore_finished
            && state
                .tasks
                .iter()
                .all(|task| task.person != person.index_u32())
        {
            assert!(state
                .floors
                .iter()
                .all(|(id, amount)| *id != cell || *amount == 0));
            chore_finished = true;
        }
        if !chore_finished {
            assert_eq!(sim.queued_orders_of(person.index_u32()), 1);
        }
        if chore_finished
            && sim.world().resource::<SavedDomestic>().dishes.is_empty()
            && sim.queued_orders_of(person.index_u32()) == 0
        {
            all_finished = true;
            break;
        }
    }
    assert!(chore_finished && all_finished);
}

/// The activity log records each mess the observer notices, once per pile,
/// with the same change the diagnostic reports ([AL-sources]).
#[test]
fn mess_annoyance_logs_each_notice() {
    let (mut sim, people, _, counter, _) = household();
    let pack = sim.world().resource::<Content>().0;
    let mess = sim.activity_log().label(
        pack,
        crate::relationship_effects::RelationshipCause::HouseholdMess.log_label(),
    );
    let observer = people[1];
    let position = *sim.world().get::<Position>(counter).unwrap();
    *sim.world_mut().get_mut::<Position>(observer).unwrap() = position;
    sim.world_mut()
        .entity_mut(observer)
        .insert(ChainState::begin(0));
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(observer.index_u32(), 1.0)],
        ..Default::default()
    });
    let notices = |sim: &mut Sim| {
        let mut out = Vec::new();
        sim.take_activity_log(&mut out);
        out.chunks_exact(12)
            .map(|words| crate::activity_log::LogRecord(words.try_into().unwrap()))
            .filter(|r| r.label() == mess && r.actor() == 1 && r.other() == 0)
            .collect::<Vec<_>>()
    };
    let noticed = |sim: &Sim| {
        sim.relationship_effects()
            .iter()
            .find(|e| {
                e.cause == crate::relationship_effects::RelationshipCause::HouseholdMess
                    && e.affected == SimId(1)
                    && e.responsible == SimId(0)
            })
            .copied()
    };
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 3);
    // A pile is noticed only after its grace has passed.
    crate::neglect::tests::age(&mut sim);
    sim.tick();
    let effect = noticed(&sim).expect("the pile is noticed");
    let first = notices(&mut sim);
    assert_eq!(first.len(), 1);
    assert_eq!(
        first[0].value(2),
        crate::activity_log::opinion_units(effect.actual)
    );
    assert_eq!(first[0].triggers(), crate::activity_log::SOCIAL);

    sim.tick();
    assert!(noticed(&sim).is_none(), "a pile already seen");
    assert!(notices(&mut sim).is_empty());

    add_dishes(sim.world_mut(), counter.index_u32(), 0, 2);
    crate::neglect::tests::age(&mut sim);
    sim.tick();
    assert!(noticed(&sim).is_some(), "a new pile");
    assert_eq!(notices(&mut sim).len(), 1, "each notice is its own record");
}

/// A dirty place setting changed opinion without a trace before the activity
/// log; it now records a `DirtySetting` effect and the log line that goes
/// with it ([AL-capture] item 2).
#[test]
fn dirty_setting_annoyance_is_recorded() {
    let (mut sim, people, _, counter, _) = household();
    let pack = sim.world().resource::<Content>().0;
    let diner = people[1];
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 1);
    add_dishes(sim.world_mut(), counter.index_u32(), 1, 1);
    let ids: Vec<u32> = sim
        .world()
        .resource::<SavedDomestic>()
        .dishes
        .iter()
        .map(|dish| dish.id)
        .collect();
    crate::relationship_effects::reset(sim.world_mut());
    let before = sim
        .world()
        .get::<Relationships>(diner)
        .map_or(0.0, |r| r.feeling(SimId(0)));
    blocked_setting_annoyance(sim.world_mut(), diner, &ids);
    let after = sim
        .world()
        .get::<Relationships>(diner)
        .unwrap()
        .feeling(SimId(0));
    let effects: Vec<_> = sim.relationship_effects().to_vec();
    assert_eq!(effects.len(), 1, "the diner's own dish annoys nobody");
    let effect = effects[0];
    assert_eq!(
        effect.cause,
        crate::relationship_effects::RelationshipCause::DirtySetting
    );
    assert_eq!((effect.affected, effect.responsible), (SimId(1), SimId(0)));
    assert!(effect.requested < 0.0);
    assert_eq!(effect.actual, after - before);
    let records: Vec<_> = sim.activity_log().records().copied().collect();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].label(),
        sim.activity_log().label(
            pack,
            crate::relationship_effects::RelationshipCause::DirtySetting.log_label()
        )
    );
    assert_eq!(
        records[0].value(2),
        crate::activity_log::opinion_units(after - before)
    );
}

fn appreciation_meal() -> (Sim, Vec<Entity>, Entity) {
    let (mut sim, people, _, counter, table) = household();
    sim.world_mut().insert_resource(SavedDomestic::default());
    sim.world_mut().insert_resource(SavedDining::default());
    let mut feelings = Relationships::default();
    for person in people.iter().skip(1) {
        feelings.bump(*sim.world().get::<SimId>(*person).unwrap(), 0.8);
        sim.world_mut()
            .entity_mut(*person)
            .insert(Relationships::default());
    }
    sim.world_mut().entity_mut(people[0]).insert(feelings);
    let chain = chain_index(sim.world(), "cook_dinner").unwrap();
    completed(sim.world_mut(), people[0], chain, 4, Some(counter), None);
    let guests = sim.world().resource::<SavedDomestic>().meals[0]
        .guests
        .clone();
    let mut state = sim.world_mut().resource_mut::<SavedDomestic>();
    state.meals[0].claimed = guests.clone();
    state.meals[0].collected = guests;
    (sim, people, table)
}

fn finish_appreciation_meal(sim: &mut Sim, eater: Entity, table: Entity) {
    let chain = chain_index(sim.world(), SHARED).unwrap();
    let step = sim.world().resource::<Content>().0.chains[chain as usize]
        .steps
        .len()
        - 1;
    completed(
        sim.world_mut(),
        eater,
        chain,
        step as u32,
        Some(table),
        None,
    );
}

#[test]
fn meal_appreciation_eater_thanks_the_actual_cook_once() {
    let (mut sim, people, table) = appreciation_meal();
    let cook = *sim.world().get::<SimId>(people[0]).unwrap();
    finish_appreciation_meal(&mut sim, people[1], table);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        sim.world()
            .resource::<Content>()
            .0
            .tuning
            .meal_appreciation_gain
    );
    finish_appreciation_meal(&mut sim, people[1], table);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        sim.world()
            .resource::<Content>()
            .0
            .tuning
            .meal_appreciation_gain
    );
}

#[test]
fn meal_appreciation_each_shared_eater_thanks_only_the_cook() {
    let (mut sim, people, table) = appreciation_meal();
    let cook = *sim.world().get::<SimId>(people[0]).unwrap();
    let before = sim.world().get::<Relationships>(people[0]).unwrap().clone();
    for eater in people.iter().skip(1) {
        finish_appreciation_meal(&mut sim, *eater, table);
        assert_eq!(
            sim.world()
                .get::<Relationships>(*eater)
                .unwrap()
                .feeling(cook),
            sim.world()
                .resource::<Content>()
                .0
                .tuning
                .meal_appreciation_gain
        );
        for other in people.iter().skip(1).filter(|other| *other != eater) {
            let other = *sim.world().get::<SimId>(*other).unwrap();
            assert_eq!(
                sim.world()
                    .get::<Relationships>(*eater)
                    .unwrap()
                    .feeling(other),
                0.0
            );
        }
    }
    assert_eq!(
        sim.world().get::<Relationships>(people[0]).unwrap(),
        &before
    );
}

#[test]
fn meal_appreciation_excludes_own_meals_snacks_and_uneaten_food() {
    let (mut sim, people, _, counter, table) = household();
    sim.world_mut().insert_resource(SavedDomestic::default());
    sim.world_mut().insert_resource(SavedDining::default());
    let before: Vec<_> = people
        .iter()
        .map(|p| sim.world().get::<Relationships>(*p).cloned())
        .collect();
    for name in ["cook_dinner", SNACK] {
        let chain = chain_index(sim.world(), name).unwrap();
        let last = sim.world().resource::<Content>().0.chains[chain as usize]
            .steps
            .len()
            - 1;
        completed(
            sim.world_mut(),
            people[0],
            chain,
            last as u32,
            Some(table),
            None,
        );
    }
    let chain = chain_index(sim.world(), "cook_dinner").unwrap();
    completed(sim.world_mut(), people[0], chain, 0, Some(counter), None);
    finish_appreciation_meal(&mut sim, people[1], table);
    let after: Vec<_> = people
        .iter()
        .map(|p| sim.world().get::<Relationships>(*p).cloned())
        .collect();
    assert_eq!(after, before);
}

#[test]
fn meal_appreciation_changes_only_eater_opinion_within_one_meal() {
    let (mut rewarded, people, table) = appreciation_meal();
    let (mut control, control_people, control_table) = appreciation_meal();
    let mut pack = control.world().resource::<Content>().0.clone();
    pack.tuning.meal_appreciation_gain = 0.0;
    control
        .world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
    let original = rewarded
        .world()
        .get::<Relationships>(people[1])
        .unwrap()
        .clone();
    finish_appreciation_meal(&mut rewarded, people[1], table);
    finish_appreciation_meal(&mut control, control_people[1], control_table);
    let effect = rewarded.relationship_effects().last().unwrap();
    assert_eq!(
        effect.cause,
        crate::relationship_effects::RelationshipCause::MealShared
    );
    assert_eq!(
        effect.requested,
        rewarded
            .world()
            .resource::<Content>()
            .0
            .tuning
            .meal_appreciation_gain
    );
    assert!(effect.actual > 0.0);
    rewarded.world_mut().entity_mut(people[1]).insert(original);
    // The snapshot includes needs, meal records, cleanup, timing and random state.
    assert_eq!(rewarded.current_v10_view(), control.current_v10_view());
    assert_eq!(rewarded.world_hash(), control.world_hash());
}

#[test]
fn meal_appreciation_clamps_disliked_cooks_and_new_batches() {
    let (mut sim, people, table) = appreciation_meal();
    let cook = *sim.world().get::<SimId>(people[0]).unwrap();
    let original_meal = sim.world().resource::<SavedDomestic>().meals[0].clone();
    let mut feelings = Relationships::default();
    feelings.bump(cook, -0.9);
    sim.world_mut().entity_mut(people[1]).insert(feelings);
    let gain = sim
        .world()
        .resource::<Content>()
        .0
        .tuning
        .meal_appreciation_gain;
    finish_appreciation_meal(&mut sim, people[1], table);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        -0.9 + gain
    );
    let mut next_meal = original_meal;
    next_meal.tick += 1;
    sim.world_mut().resource_mut::<SavedDomestic>().meals = vec![next_meal];
    finish_appreciation_meal(&mut sim, people[1], table);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        (-0.9 + gain) + gain
    );
    sim.world_mut()
        .get_mut::<Relationships>(people[2])
        .unwrap()
        .bump(cook, 0.999);
    finish_appreciation_meal(&mut sim, people[2], table);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[2])
            .unwrap()
            .feeling(cook),
        1.0
    );
}

#[test]
fn meal_appreciation_plate_collection_and_abandonment_grant_nothing() {
    let (mut sim, people, table) = appreciation_meal();
    let cook = *sim.world().get::<SimId>(people[0]).unwrap();
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        0.0
    );
    let mut state = sim.world_mut().resource_mut::<SavedDomestic>();
    state.meals[0].claimed.clear();
    state.meals[0].collected.clear();
    assert!(crate::dining::take_prepared_food(
        sim.world_mut(),
        people[1],
        table
    ));
    let chain = chain_index(sim.world(), SHARED).unwrap();
    completed(sim.world_mut(), people[1], chain, 0, Some(table), None);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        0.0
    );
    abandon(sim.world_mut(), people[1]);
    finish_appreciation_meal(&mut sim, people[1], table);
    assert_eq!(
        sim.world()
            .get::<Relationships>(people[1])
            .unwrap()
            .feeling(cook),
        0.0
    );
}

#[test]
fn meal_appreciation_never_inserts_a_self_relationship() {
    let (mut sim, people, table) = appreciation_meal();
    let eater = *sim.world().get::<SimId>(people[1]).unwrap();
    sim.world_mut().resource_mut::<SavedDomestic>().meals[0].cook = eater.0;
    let before = sim.world().get::<Relationships>(people[1]).unwrap().clone();
    finish_appreciation_meal(&mut sim, people[1], table);
    assert_eq!(
        sim.world().get::<Relationships>(people[1]).unwrap(),
        &before
    );
}

#[test]
fn meal_appreciation_skips_dead_cooks_without_discarding_the_portion() {
    for prior_opinion in [0.0, 0.4] {
        let (mut sim, people, table) = appreciation_meal();
        let cook = *sim.world().get::<SimId>(people[0]).unwrap();
        let eater = *sim.world().get::<SimId>(people[1]).unwrap();
        if prior_opinion != 0.0 {
            sim.world_mut()
                .get_mut::<Relationships>(people[1])
                .unwrap()
                .bump(cook, prior_opinion);
        }
        let before = sim.world().get::<Relationships>(people[1]).unwrap().clone();
        crate::mortality::remove_person(sim.world_mut(), people[0]);
        assert!(sim.world().get_entity(people[0]).is_err());
        assert_eq!(
            sim.world().resource::<SavedDomestic>().meals[0].cook,
            cook.0
        );
        finish_appreciation_meal(&mut sim, people[1], table);
        assert_eq!(
            sim.world().get::<Relationships>(people[1]).unwrap(),
            &before
        );
        assert!(sim.world().resource::<SavedDomestic>().meals[0]
            .eaten
            .contains(&eater.0));
        assert!(!sim.relationship_effects().iter().any(
            |effect| effect.cause == crate::relationship_effects::RelationshipCause::MealShared
        ));
    }
}

/// [AL-sources]: each guest's appreciation of the cook is one Social
/// feeling attached to the line of the meal that guest finished, with the
/// change the diagnostic reports, and the log never changes the meal.
#[test]
fn meal_appreciation_is_logged_on_the_eaters_meal() {
    use crate::activity_log::{opinion_units, LogKind, LogRecord, RECORD_WORDS, SOCIAL};
    use crate::relationship_effects::RelationshipCause;
    let run = |log: bool| {
        let (mut sim, ..) = shared_meal_scenario();
        sim.set_activity_log_enabled(log);
        let (mut hashes, mut records, mut effects, mut out) = (vec![], vec![], vec![], vec![]);
        for _ in 0..1000 {
            sim.tick();
            hashes.push(sim.world_hash());
            sim.take_activity_log(&mut out);
            records.extend(
                out.chunks_exact(RECORD_WORDS)
                    .map(|words| LogRecord(words.try_into().unwrap())),
            );
            out.clear();
            effects.extend(
                sim.relationship_effects()
                    .iter()
                    .filter(|e| e.cause == RelationshipCause::MealShared)
                    .copied(),
            );
            if sim.world().resource::<SavedDomestic>().meals.is_empty() {
                break;
            }
        }
        let meal = sim.activity_log().label(
            sim.world().resource::<Content>().0,
            RelationshipCause::MealShared.log_label(),
        );
        (hashes, records, effects, meal)
    };
    let (on, records, effects, meal) = run(true);
    let (off, none, _, _) = run(false);
    assert_eq!(on, off, "the log never changes the meal");
    assert!(none.is_empty());
    assert_eq!(effects.len(), 3, "three guests thank the cook");
    for effect in &effects {
        let (eater, cook) = (effect.affected.0, effect.responsible.0);
        let feeling = records
            .iter()
            .find(|r| r.kind() == Some(LogKind::Feeling) && r.label() == meal && r.actor() == eater)
            .unwrap_or_else(|| panic!("no appreciation by {eater}: {records:?}"));
        assert_eq!(cook, 0);
        assert_eq!(feeling.other(), cook);
        assert_eq!(feeling.triggers(), SOCIAL);
        assert_eq!(feeling.value(2), opinion_units(effect.actual));
        assert_eq!(u64::from(feeling.tick()), effect.tick);
        let parent = records
            .iter()
            .find(|r| r.seq() == feeling.parent())
            .unwrap_or_else(|| panic!("appreciation by {eater} has no parent"));
        assert_eq!(parent.kind(), Some(LogKind::ActionDone));
        assert_eq!((parent.actor(), parent.tick()), (eater, feeling.tick()));
    }
}

/// [AL-capture] item 4: a recipe starts its own Social total at its first
/// step, so a solo snack after an interrupted shared activity carries none
/// of that activity's Social or company.
#[test]
fn solo_recipe_after_interrupted_company_logs_no_company() {
    use crate::activity_log::{ActivityLog, LogKind, ACTIONS, NONE};
    let (mut sim, people, fridge, _, _) = household();
    let person = people[0];
    for other in &people[1..] {
        *sim.world_mut().get_mut::<Needs>(*other).unwrap() = Needs::all_at(100.0);
    }
    let id = sim.world().get::<SimId>(person).unwrap().0;
    let pack = sim.world().resource::<Content>().0;
    let fridge_def = sim.world().get::<SmartObject>(fridge).unwrap().0;
    let row = pack
        .object(fridge_def)
        .interactions
        .iter()
        .position(|action| action.id == "grab_snack")
        .unwrap() as u32;
    let snack = chain_index(sim.world(), SNACK).unwrap();
    // An interrupted shared activity: Social and a companion, never closed.
    sim.world_mut()
        .resource_mut::<ActivityLog>()
        .social(id, 5.0, Some(99));
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObject {
            agent: person.index_u32(),
            object: fridge.index_u32(),
            interaction: row,
        });
    let (mut records, mut running) = (vec![], false);
    for _ in 0..3000 {
        sim.tick();
        records.extend(crate::activity_log_tests::drain(&mut sim));
        let now = sim
            .world()
            .get::<ChainState>(person)
            .is_some_and(|state| state.chain == snack);
        if running && !now {
            break;
        }
        running = now;
    }
    let snacks: Vec<_> = records
        .iter()
        .filter(|r| r.kind() == Some(LogKind::ActionDone) && r.actor() == id)
        .collect();
    assert_eq!(snacks.len(), 1, "{records:?}");
    assert_eq!(
        (snacks[0].other(), snacks[0].value(0), snacks[0].flags()),
        (NONE, 0, 0),
        "the snack started its own total"
    );
    assert_eq!(snacks[0].triggers(), ACTIONS);
}

/// [AL-capture] item 4: the meal gathering starts each diner's Social
/// total, so whatever a guest's total held before the table filled never
/// reaches the meal's line.
#[test]
fn meal_gathering_resets_company() {
    use crate::activity_log::{ActivityLog, LogKind, PARTIAL};
    let (mut sim, ..) = shared_meal_scenario();
    let (mut records, mut gathered) = (vec![], false);
    for _ in 0..1000 {
        sim.tick();
        records.extend(crate::activity_log_tests::drain(&mut sim));
        let state = sim.world().resource::<SavedDomestic>();
        let Some(meal) = state.meals.first() else {
            break;
        };
        gathered |= meal.dining_started;
        if !gathered {
            let guests = meal.guests.clone();
            let mut log = sim.world_mut().resource_mut::<ActivityLog>();
            for guest in guests {
                log.social(guest, 5.0, Some(99));
            }
        }
    }
    assert!(gathered, "the meal gathered");
    let meals: Vec<_> = records
        .iter()
        .filter(|r| r.kind() == Some(LogKind::ActionDone) && (1..=3).contains(&r.actor()))
        .collect();
    assert_eq!(meals.len(), 3, "{records:?}");
    for record in meals {
        assert_ne!(record.other(), 99, "{record:?}");
        assert_eq!(record.flags() & PARTIAL, 0, "{record:?}");
        assert!(record.value(0) < 50, "{record:?}");
    }
}

#[test]
fn balance_household_grace_fresh_dishes_have_no_ordinary_annoyance() {
    let (mut sim, people, _, counter, _) = household();
    let observer = people[1];
    *sim.world_mut().get_mut::<Position>(observer).unwrap() =
        *sim.world().get::<Position>(counter).unwrap();
    for person in &people {
        sim.world_mut()
            .entity_mut(*person)
            .insert(ChainState::begin(0));
    }
    sim.world_mut().insert_resource(SavedDomestic {
        cleanliness: vec![(observer.index_u32(), 1.0)],
        ..Default::default()
    });
    add_dishes(sim.world_mut(), counter.index_u32(), 0, 6);
    tick(sim.world_mut());
    assert_eq!(
        sim.world()
            .get::<Relationships>(observer)
            .map_or(0.0, |r| r.feeling(SimId(0))),
        0.0
    );
    assert_eq!(mood_penalty(sim.world(), observer), None);
    assert!(sim
        .world()
        .resource::<SavedDomestic>()
        .visits
        .iter()
        .find(|v| v.person == observer.index_u32())
        .unwrap()
        .seen
        .is_empty());
}

#[test]
fn balance_household_grace_cleanup_boundaries_clear_stale_timing() {
    let (mut sim, people, _, counter, _) = household();
    let person = people[0];
    add_dishes(sim.world_mut(), counter.index_u32(), 1, 6);
    sim.world_mut()
        .resource_mut::<SavedDomestic>()
        .cleanup
        .push(terri_core::save::SavedCleanup {
            person: person.index_u32(),
            dishes: vec![0],
            collected: vec![],
            directed: true,
        });
    crate::neglect::refresh(sim.world_mut());
    assert!(crate::neglect::snapshot(sim.world())
        .sources
        .iter()
        .any(|timer| timer.maximum_since.is_some()));
    let chain = chain_index(sim.world(), CLEANUP).unwrap();
    completed(sim.world_mut(), person, chain, 0, Some(counter), None);
    assert!(
        crate::neglect::snapshot(sim.world())
            .sources
            .iter()
            .all(|timer| timer.maximum_since.is_none()),
        "collecting hides visible maximum dirt before a save"
    );
    completed(sim.world_mut(), person, chain, 1, Some(counter), None);
    assert!(
        crate::neglect::snapshot(sim.world())
            .sources
            .iter()
            .all(|timer| !matches!(timer.source, terri_core::save_v19::NeglectSource::Dish(_))),
        "washing removes source timing before a save"
    );
}

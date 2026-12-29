use super::*;

/// The meal table's plain sitting action. A pack can list a table's actions
/// in any order, so it is found by its id and never by its position.
pub(crate) const SIT_PROPERLY: &str = "sit_properly";

/// The dining table's Eat prepared food action, also found by its id.
pub(crate) const TAKE_PREPARED_FOOD: &str = "take_prepared_food";

/// Whether `interaction` is the dining table's sitting action.
pub(crate) fn is_table_sit(object: &terri_data::CompiledObject, interaction: u32) -> bool {
    object.id == "dining_table"
        && object
            .interactions
            .get(interaction as usize)
            .is_some_and(|action| action.id == SIT_PROPERLY)
}

/// Whether `object` is a historical dining table that lists only sitting and
/// addresses its managed meal at flyout row 1, past its authored actions.
pub(crate) fn has_historical_table_meal(object: &terri_data::CompiledObject) -> bool {
    object.id == "dining_table"
        && object.interactions.len() == 1
        && object.interactions[0].id == SIT_PROPERLY
}

/// Whether `interaction` is the dining table's Eat prepared food action. A
/// historical table lists only sitting and addresses the managed meal at
/// position 1, past its authored actions.
pub(crate) fn is_table_meal(object: &terri_data::CompiledObject, interaction: u32) -> bool {
    if object.id != "dining_table" {
        return false;
    }
    match object.interactions.get(interaction as usize) {
        Some(action) => action.id == TAKE_PREPARED_FOOD,
        None => interaction == 1 && has_historical_table_meal(object),
    }
}

pub(crate) fn ordinary_sitting(world: &World, person: Entity) -> Option<Entity> {
    let target = world.get::<Target>(person)?;
    let object = world.get::<SmartObject>(target.object)?;
    let action = world
        .resource::<Content>()
        .0
        .object(object.0)
        .interactions
        .get(target.interaction as usize)?;
    (action.id == SIT_PROPERLY && role(world, target.object, "meal_table")).then_some(target.object)
}

fn chairs(world: &World, table: Entity) -> Vec<Entity> {
    let Some(mut objects) = world.try_query::<(Entity, &SmartObject)>() else {
        return vec![];
    };
    let mut chairs: Vec<_> = objects
        .iter(world)
        .filter(|(e, _)| setting_for(world, table, *e).is_some())
        .map(|(e, _)| e)
        .collect();
    chairs.sort_by_key(|e| e.index_u32());
    chairs
}

pub(crate) fn table_actions(
    world: &World,
    table: u32,
    person: Option<u32>,
) -> Option<(Option<u32>, Option<u32>)> {
    let table = entity(world, table).filter(|e| role(world, *e, "meal_table"))?;
    let object_id = world.get::<SmartObject>(table)?.0;
    let object = world.resource::<Content>().0.object(object_id);
    let sit_row = object
        .interactions
        .iter()
        .position(|action| action.id == SIT_PROPERLY)
        .map(|index| index as u32);
    let eat_row = object
        .interactions
        .iter()
        .position(|action| action.id == TAKE_PREPARED_FOOD)
        .map(|index| index as u32)
        .or_else(|| has_historical_table_meal(object).then_some(1));
    let sit = sit_row.filter(|_| !chairs(world, table).is_empty());
    let eat = eat_row.filter(|_| {
        person
            .and_then(|id| entity(world, id))
            .and_then(|e| world.get::<SimId>(e))
            .is_some_and(|id| meal_index(world, *id, table.index_u32()).is_some())
    });
    Some((sit, eat))
}

fn meal_index(world: &World, person: SimId, table: u32) -> Option<usize> {
    world
        .get_resource::<SavedDomestic>()?
        .meals
        .iter()
        .position(|m| {
            m.table.is_none_or(|id| id == table)
                && m.guests.contains(&person.0)
                && !m.claimed.contains(&person.0)
                && !m.eaten.contains(&person.0)
        })
}

pub(crate) fn take_prepared_food(world: &mut World, person: Entity, table: Entity) -> bool {
    if world
        .get::<crate::reading::ReadingJourney>(person)
        .is_some()
    {
        crate::reading::request_return(world, person);
        return false;
    }
    if !role(world, table, "meal_table") {
        return false;
    }
    let Some(id) = world.get::<SimId>(person).copied() else {
        return false;
    };
    if meal_index(world, id, table.index_u32()).is_none() {
        return false;
    }
    let Some(chain) = world
        .resource::<Content>()
        .0
        .chains
        .iter()
        .position(|c| c.id == crate::domestic::SHARED)
    else {
        return false;
    };
    crate::domestic::abandon(world, person);
    let Some(at) = meal_index(world, id, table.index_u32()) else {
        return false;
    };
    let scale = {
        let mut state = world.resource_mut::<SavedDomestic>();
        let meal = &mut state.meals[at];
        meal.claimed.push(id.0);
        meal.table = Some(table.index_u32());
        meal.scale
    };
    if let Some(target) = world.get::<Target>(person).copied() {
        crate::reservations::release_now(world, person, target);
    }
    let (mut progress, origin, activity) =
        crate::recipe_actions::internal(world.resource::<Content>().0, chain as u32);
    progress.fumble_scale = scale;
    world
        .resource_mut::<crate::privacy::BoundaryDecisions>()
        .0
        .entry(id.0)
        .or_insert(SavedBoundaryDecision {
            actor: id.0,
            expires: 0,
            lapse: false,
            waiting_since: None,
            goal: None,
            directed_chain: None,
        })
        .directed_chain = Some(chain as u32);
    world
        .entity_mut(person)
        .remove::<Target>()
        .remove::<Path>()
        .remove::<Eating>()
        .remove::<Socialising>()
        .remove::<StepWork>()
        .remove::<terri_core::Carrying>()
        .remove::<crate::recipe_actions::RecipeOrder>()
        .insert((progress, origin, activity));
    true
}

pub(super) fn route_sitting(world: &mut World) {
    maintain(world);
    let people: Vec<_> = world
        .query::<(Entity, &Target)>()
        .iter(world)
        .filter(|(e, _)| ordinary_sitting(world, *e).is_some())
        .map(|(e, t)| (e, *t))
        .collect();
    for (person, target) in people {
        if claim(world, person.index_u32()).is_some() {
            continue;
        }
        let available = chairs(world, target.object);
        let Some(pos) = world.get::<Position>(person).copied() else {
            continue;
        };
        let occupancy = crate::seating::occupancy(world);
        let grid = world.resource::<TileGrid>();
        let from = (pos.x.round() as i32, pos.y.round() as i32);
        let mut choices = vec![];
        for chair in &available {
            if !occupancy.seat_available(person, *chair, 0)
                || crate::card_games::uses_chair(world, chair.index_u32())
                || crate::gatherings::uses_chair(world, chair.index_u32())
                || world.get::<Reserved>(*chair).is_some()
                || world
                    .resource::<SavedDining>()
                    .diners
                    .iter()
                    .any(|d| d.chair == Some(chair.index_u32()))
            {
                continue;
            }
            let setting = setting_for(world, target.object, *chair).unwrap().0;
            for endpoint in chair_approaches(world, *chair) {
                if !chair_contact(world, *chair, endpoint)
                    || !occupancy.endpoint_available(crate::seating::EndpointUse {
                        owner: person,
                        endpoint,
                        kind: crate::seating::UseKind::TableSeat,
                    })
                    || world
                        .resource::<SavedDining>()
                        .diners
                        .iter()
                        .any(|d| d.endpoint == endpoint)
                {
                    continue;
                }
                if let Some(path) = grid
                    .find_path(from, endpoint)
                    .and_then(|p| grid.anchor_path((pos.x, pos.y), p))
                {
                    choices.push((path.len(), chair.index_u32(), setting, endpoint, path));
                }
            }
        }
        choices.sort_by_key(|(length, chair, _, endpoint, _)| (*length, *chair, *endpoint));
        if let Some((_, chair, setting, endpoint, path)) = choices.into_iter().next() {
            world.resource_mut::<SavedDining>().diners.push(SavedDiner {
                person: person.index_u32(),
                station: target.object.index_u32(),
                chair: Some(chair),
                setting: Some(setting),
                endpoint,
                obstructing: vec![],
            });
            world
                .resource_mut::<SavedDining>()
                .diners
                .sort_by_key(|d| d.person);
            if let Some(chair_entity) = entity(world, chair) {
                if !world
                    .resource::<Content>()
                    .0
                    .object(world.get::<SmartObject>(chair_entity).unwrap().0)
                    .seats
                    .is_empty()
                {
                    crate::seating::install(world, person, chair_entity, 0, false);
                }
            }
            world.entity_mut(person).remove::<Eating>().insert(Path {
                steps: path,
                cursor: 0,
            });
        } else {
            crate::reservations::release_now(world, person, target);
            world
                .entity_mut(person)
                .remove::<Target>()
                .remove::<Path>()
                .remove::<Eating>();
            if available.is_empty() {
                if let Some(mut queue) = world.get_mut::<IntentQueue>(person) {
                    let intent = terri_core::Intent {
                        object: target.object,
                        interaction: target.interaction,
                        cleanup: None,
                        chore: None,
                    };
                    queue.remove_first(intent);
                    crate::player_actions::terminal_matching(
                        world,
                        person,
                        intent,
                        "failed",
                        Some("No usable dining place remains"),
                    );
                }
            }
        }
    }
}

pub(super) fn projection(world: &World, person: Entity) -> Option<crate::SocketActionProjection> {
    ordinary_sitting(world, person)?;
    if world.get::<Eating>(person).is_none() || world.get::<Path>(person).is_some() {
        return None;
    }
    let diner = claim(world, person.index_u32())?;
    let chair = entity(world, diner.chair?)?;
    let pos = world.get::<Position>(chair)?;
    let axis = world
        .get::<ObjectFacing>(chair)
        .map_or(terri_core::Facing::SouthEast, |f| f.0)
        .rotate_axis(0, 1);
    Some(crate::SocketActionProjection {
        x: pos.x,
        y: pos.y,
        facing: match axis {
            (1, 0) => 1,
            (-1, 0) => 2,
            (0, 1) => 3,
            _ => 4,
        },
        target_entity: chair.index_u32(),
        visual_action: crate::render_buffer::visual_action::SIT,
        activity: crate::render_buffer::activity::SITTING,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use terri_core::{CommandQueue, NeedId, Needs, SimCommand};
    fn fixture() -> (crate::Sim, Entity, Entity) {
        let mut sim = crate::Sim::new_from_shipped_lot();
        let people: Vec<_> = sim
            .world_mut()
            .query_filtered::<Entity, With<Agent>>()
            .iter(sim.world())
            .collect();
        let person = people[0];
        for other in people.iter().skip(1) {
            sim.world_mut().entity_mut(*other).insert(AtWork {
                remaining_ticks: 10000,
            });
        }
        let table = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, o)| sim.world().resource::<Content>().0.object(o.0).id == "dining_table")
            .unwrap()
            .0;
        (sim, person, table)
    }
    /// A pack may list the table's actions in another order, as a reordered
    /// V6 restore does. Sitting is recognised by the action's id, so the
    /// table's other action is never read as sitting and sitting is never
    /// missed at its new position.
    #[test]
    fn ordinary_sitting_names_the_action_by_id_in_any_order() {
        let (mut sim, person, table) = fixture();
        let mut pack = terri_data::pack().clone();
        for object in &mut pack.objects {
            object.interactions.reverse();
        }
        let pack: &'static terri_data::ContentPack = Box::leak(Box::new(pack));
        sim.world_mut().insert_resource(Content(pack));
        let model = sim.world().get::<SmartObject>(table).unwrap().0;
        let actions = &pack.object(model).interactions;
        let sit = actions
            .iter()
            .position(|action| action.id == SIT_PROPERLY)
            .unwrap() as u32;
        assert_ne!(sit, 0, "the reversed pack moves sitting off index 0");
        for (interaction, expected) in [(sit, Some(table)), (1 - sit, None)] {
            sim.world_mut().entity_mut(person).insert(Target {
                object: table,
                interaction,
            });
            assert_eq!(
                ordinary_sitting(sim.world(), person),
                expected,
                "{}",
                actions[interaction as usize].id
            );
        }
    }

    /// A historical table lists only sitting and addresses its managed meal
    /// at position 1. Any other table names the meal by id, and a position
    /// past its actions is never the meal.
    #[test]
    fn a_historical_table_keeps_its_managed_meal_at_position_one() {
        let table = |pack: &'static terri_data::ContentPack| {
            pack.object(pack.find("dining_table").unwrap()).clone()
        };
        let historical = table(terri_data::published_pre_books_pack());
        assert_eq!(historical.interactions.len(), 1);
        assert!(is_table_sit(&historical, 0) && !is_table_meal(&historical, 0));
        assert!(is_table_meal(&historical, 1) && !is_table_sit(&historical, 1));
        assert!(!is_table_meal(&historical, 2));

        let current = table(terri_data::pack());
        assert!(is_table_sit(&current, 0) && is_table_meal(&current, 1));
        assert!(!is_table_meal(&current, 2));
        let mut extra = current.clone();
        extra.interactions.truncate(1);
        extra.interactions.push(extra.interactions[0].clone());
        extra.interactions[1].id = "another_action".into();
        assert!(!is_table_meal(&extra, 1) && !is_table_meal(&extra, 2));
        let mut chair = current.clone();
        chair.id = "chair".into();
        assert!(!is_table_sit(&chair, 0) && !is_table_meal(&chair, 1));
    }

    /// Only a table that lists exactly sitting keeps the historical managed
    /// meal at position 1. A table with no actions, or whose one action is
    /// not sitting, has no meal past its actions.
    #[test]
    fn only_the_historical_table_shape_keeps_a_meal_past_its_actions() {
        let current = terri_data::pack().object(terri_data::pack().find("dining_table").unwrap());
        let mut empty = current.clone();
        empty.interactions.clear();
        assert!(!is_table_meal(&empty, 0) && !is_table_meal(&empty, 1));
        let mut eat_only = current.clone();
        eat_only
            .interactions
            .retain(|action| action.id == TAKE_PREPARED_FOOD);
        assert_eq!(eat_only.interactions.len(), 1);
        assert!(is_table_meal(&eat_only, 0));
        assert!(
            !is_table_meal(&eat_only, 1),
            "position 1 is past a table that never sat"
        );
        let mut other = current.clone();
        other.interactions.truncate(1);
        other.interactions[0].id = "another_action".into();
        assert!(!is_table_meal(&other, 1));
    }

    /// A new order for a table position past its actions is refused when the
    /// command is accepted, unless the table is the historical one that lists
    /// only sitting.
    #[test]
    fn an_order_past_a_non_historical_tables_actions_is_refused() {
        let (mut sim, person, table) = fixture();
        let mut pack = terri_data::pack().clone();
        let id = pack.find("dining_table").unwrap();
        pack.objects
            .iter_mut()
            .find(|object| object.id == "dining_table")
            .unwrap()
            .interactions
            .retain(|action| action.id == TAKE_PREPARED_FOOD);
        let pack: &'static terri_data::ContentPack = Box::leak(Box::new(pack));
        assert_eq!(pack.object(id).interactions.len(), 1);
        sim.world_mut().insert_resource(Content(pack));
        // Refused when the command is accepted, before any tick could serve it.
        let since = sim.action_events_since(0).events.len();
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: table.index_u32(),
                interaction: 1,
            });
        sim.flush_commands();
        assert!(sim
            .world()
            .get::<terri_core::IntentQueue>(person)
            .is_none_or(|queue| queue.is_empty()));
        assert_eq!(
            sim.action_events_since(0).events[since..]
                .iter()
                .find(|event| event.phase == "failed")
                .and_then(|event| event.reason.as_deref()),
            Some("Unknown object action")
        );
    }

    /// Restoring a save names the table's actions by id. With them reversed
    /// an active sit order sits at position 1, where the meal used to be, and
    /// restores as a sit rather than being refused as a meal without one.
    #[test]
    fn a_restored_sit_order_at_position_one_is_a_sit_not_a_meal() {
        let (mut sim, person, table, sit, _) = reversed_table();
        assert_eq!(sit, 1);
        assert_eq!(order_at_table(&mut sim, person, table, sit), None);
        let active = |sim: &crate::Sim| {
            sim.world()
                .resource::<crate::player_actions::PlayerActions>()
                .orders
                .iter()
                .any(|((actor, _), order)| *actor == person && order.active)
        };
        for _ in 0..200 {
            if active(&sim) {
                break;
            }
            sim.tick();
        }
        assert!(active(&sim), "the sit order is active when saved");
        let saved = sim.save_snapshot_v38();
        let hash = sim.world_hash();
        let (mut restored, ..) = reversed_table();
        restored
            .load_snapshot_v38(saved.clone())
            .expect("an active sit order restores");
        assert_eq!(restored.save_snapshot_v38(), saved);
        assert_eq!(restored.world_hash(), hash);
        assert_eq!(
            restored
                .world()
                .get::<Target>(person)
                .map(|target| (target.object, target.interaction)),
            Some((table, sit))
        );
    }

    /// The shipped household with every object's actions listed in reverse,
    /// so the table's Eat prepared food is at position 0 and sitting at 1.
    fn reversed_table() -> (crate::Sim, Entity, Entity, u32, u32) {
        let (mut sim, person, table) = fixture();
        let mut pack = terri_data::pack().clone();
        for object in &mut pack.objects {
            object.interactions.reverse();
        }
        let pack: &'static terri_data::ContentPack = Box::leak(Box::new(pack));
        sim.world_mut().insert_resource(Content(pack));
        let model = sim.world().get::<SmartObject>(table).unwrap().0;
        let position = |id: &str| {
            pack.object(model)
                .interactions
                .iter()
                .position(|action| action.id == id)
                .unwrap() as u32
        };
        let (sit, eat) = (position(SIT_PROPERLY), position(TAKE_PREPARED_FOOD));
        assert_eq!(
            (sit, eat),
            (1, 0),
            "the reversed pack swaps the table's actions"
        );
        (sim, person, table, sit, eat)
    }

    /// The reason the person's order failed with on the next tick, if it did.
    fn order_at_table(
        sim: &mut crate::Sim,
        person: Entity,
        table: Entity,
        interaction: u32,
    ) -> Option<String> {
        let since = sim.action_events_since(0).events.len();
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: table.index_u32(),
                interaction,
            });
        sim.tick();
        sim.action_events_since(0).events[since..]
            .iter()
            .find(|event| event.phase == "failed")
            .map(|event| event.reason.clone().unwrap_or_default())
    }

    /// Serving an order at the table names its two actions by id. With the
    /// actions reversed, Eat prepared food at position 0 takes the meal path,
    /// and sitting at position 1 takes the chair path, never the meal's.
    #[test]
    fn serving_table_orders_names_sit_and_eat_by_id_in_any_order() {
        let (mut sim, person, table, sit, eat) = reversed_table();
        assert_eq!(
            order_at_table(&mut sim, person, table, eat).as_deref(),
            Some("Prepared food unavailable"),
            "nothing is prepared, so the eat order fails on the meal path"
        );
        assert_eq!(
            order_at_table(&mut sim, person, table, sit),
            None,
            "the table has chairs, so the sit order is served"
        );

        let (mut sim, person, table, sit, _) = reversed_table();
        for chair in chairs(sim.world(), table) {
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::SellObject {
                    object: chair.index_u32(),
                });
            sim.flush_commands();
        }
        assert_eq!(
            order_at_table(&mut sim, person, table, sit).as_deref(),
            Some("No usable dining chair"),
            "without chairs the sit order fails on the chair path"
        );
    }

    #[test]
    fn empty_table_offers_sitting_only_when_physical_chairs_exist() {
        let (mut sim, person, table) = fixture();
        assert_eq!(
            table_actions(sim.world(), table.index_u32(), Some(person.index_u32())),
            Some((Some(0), None))
        );
        for chair in chairs(sim.world(), table) {
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::SellObject {
                    object: chair.index_u32(),
                });
            sim.flush_commands();
        }
        assert_eq!(
            table_actions(sim.world(), table.index_u32(), Some(person.index_u32())),
            Some((None, None))
        );
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: table.index_u32(),
                interaction: 0,
            });
        sim.tick();
        assert_ne!(ordinary_sitting(sim.world(), person), Some(table));
    }
    #[test]
    fn ordinary_sitting_claims_a_real_chair_without_food_and_saves_at_each_tick() {
        for historical in [false, true] {
            let (mut sim, person, table) = fixture();
            if historical {
                // Choose the historical room namespace before any action or grime update.
                sim.world_mut()
                    .remove_resource::<terri_core::rooms::SavedRooms>();
                sim.world_mut().remove_resource::<crate::rooms::RoomMap>();
                sim.world_mut()
                    .insert_resource(crate::rooms::RoomReferenceMode::Legacy);
            }
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::UseObjectFirst {
                    agent: person.index_u32(),
                    object: table.index_u32(),
                    interaction: 0,
                });
            let mut seated = false;
            for _ in 0..400 {
                sim.tick();
                let mut loaded = crate::Sim::new_from_shipped_lot();
                if historical {
                    let frozen = sim.save_snapshot_v6();
                    let original_reader = crate::save::v6::restore(
                        frozen.clone(),
                        sim.world().resource::<Content>().0,
                        crate::save::Carried::for_load(sim.world()),
                    )
                    .unwrap();
                    assert_eq!(original_reader.save_snapshot_v6(), frozen);
                    loaded.load_snapshot_v6(frozen).unwrap();
                    crate::test_content::assert_current_admission(&loaded);
                } else {
                    loaded.load_current_v6_view(sim.current_v6_view()).unwrap();
                    assert_eq!(loaded.current_v6_view(), sim.current_v6_view());
                    assert_eq!(loaded.world_hash(), sim.world_hash());
                }
                if let Some(p) = projection(sim.world(), person) {
                    assert!(chairs(sim.world(), table)
                        .iter()
                        .any(|c| c.index_u32() == p.target_entity));
                    assert_eq!(p.visual_action, crate::render_buffer::visual_action::SIT);
                    assert!(sim.world().get::<terri_core::Carrying>(person).is_none());
                    seated = true;
                }
                if seated && ordinary_sitting(sim.world(), person).is_none() {
                    break;
                }
            }
            assert!(seated);
        }
    }
    #[test]
    fn prepared_food_order_claims_a_real_portion_and_survives_queued_and_active_saves() {
        let (mut sim, cook, table) = fixture();
        let person = sim
            .world_mut()
            .query_filtered::<Entity, With<Agent>>()
            .iter(sim.world())
            .find(|e| *e != cook)
            .unwrap();
        sim.world_mut().entity_mut(person).remove::<AtWork>();
        sim.world_mut().entity_mut(cook).insert(AtWork {
            remaining_ticks: 10000,
        });
        let id = sim.world().get::<SimId>(person).unwrap().0;
        let owner = sim.world().get::<SimId>(cook).unwrap().0;
        let counter = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, o)| sim.world().resource::<Content>().0.object(o.0).id == "counter")
            .unwrap()
            .0;
        sim.world_mut().insert_resource(SavedDomestic {
            meals: vec![SavedMeal {
                cook: owner,
                counter: counter.index_u32(),
                table: Some(table.index_u32()),
                guests: vec![id],
                claimed: vec![],
                collected: vec![],
                eaten: vec![],
                scale: 1.0,
                tick: 0,
                dining_started: true,
            }],
            ..Default::default()
        });
        sim.world_mut()
            .get_mut::<Needs>(person)
            .unwrap()
            .set(NeedId::Hunger, 30.0);
        assert_eq!(
            table_actions(sim.world(), table.index_u32(), Some(person.index_u32())),
            Some((Some(0), Some(1)))
        );
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: table.index_u32(),
                interaction: 1,
            });
        sim.flush_commands();
        let mut loaded = crate::Sim::new_from_shipped_lot();
        loaded
            .load_current_v10_view(sim.current_v10_view())
            .unwrap();
        let mut carrying = false;
        let mut ate = false;
        for _ in 0..600 {
            sim.tick();
            carrying |= sim.world().get::<terri_core::Carrying>(person).is_some();
            loaded
                .load_current_v10_view(sim.current_v10_view())
                .unwrap();
            assert_eq!(loaded.current_v10_view(), sim.current_v10_view());
            assert_eq!(loaded.world_hash(), sim.world_hash());
            if carrying
                && sim
                    .world()
                    .get::<Needs>(person)
                    .unwrap()
                    .get(NeedId::Hunger)
                    > 50.0
            {
                ate = true;
                break;
            }
        }
        assert!(carrying && ate);
        assert!(
            table_actions(sim.world(), table.index_u32(), Some(person.index_u32()))
                .unwrap()
                .1
                .is_none()
        );
    }

    #[test]
    fn table_action_rows_reports_reversed_row_indices_and_missing_sentinel() {
        let (mut sim, person, table, sit, eat) = reversed_table();
        assert_eq!((sit, eat), (1, 0));
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::Select(Some(person.index_u32())));
        sim.flush_commands();
        assert_eq!(
            sim.table_action_rows(table.index_u32()),
            vec![sit, crate::Sim::NO_TABLE_ACTION_ROW]
        );
        let id = sim.world().get::<SimId>(person).unwrap().0;
        let counter = sim
            .world_mut()
            .query::<(Entity, &SmartObject)>()
            .iter(sim.world())
            .find(|(_, o)| sim.world().resource::<Content>().0.object(o.0).id == "counter")
            .unwrap()
            .0;
        sim.world_mut().insert_resource(SavedDomestic {
            meals: vec![SavedMeal {
                cook: id,
                counter: counter.index_u32(),
                table: Some(table.index_u32()),
                guests: vec![id],
                claimed: vec![],
                collected: vec![],
                eaten: vec![],
                scale: 1.0,
                tick: 0,
                dining_started: true,
            }],
            ..Default::default()
        });
        assert_eq!(sim.table_action_rows(table.index_u32()), vec![sit, eat]);
    }

    #[test]
    fn route_sitting_fails_a_reversed_sit_order_when_chairs_disappear() {
        let (mut sim, person, table, sit, _) = reversed_table();
        assert_eq!(sit, 1);
        for chair in chairs(sim.world(), table) {
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::SellObject {
                    object: chair.index_u32(),
                });
            sim.flush_commands();
        }
        assert!(
            chairs(sim.world(), table).is_empty(),
            "all chairs removed before route_sitting runs"
        );
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: table.index_u32(),
                interaction: sit,
            });
        sim.flush_commands();
        sim.world_mut().entity_mut(person).insert(Target {
            object: table,
            interaction: sit,
        });
        assert_eq!(ordinary_sitting(sim.world(), person), Some(table));
        assert!(sim
            .world()
            .get::<terri_core::IntentQueue>(person)
            .is_some_and(|queue| !queue.is_empty()));
        let since = sim.action_events_since(0).events.len();
        route_sitting(sim.world_mut());
        assert!(sim
            .world()
            .get::<terri_core::IntentQueue>(person)
            .is_none_or(|queue| queue.is_empty()));
        assert_eq!(
            sim.action_events_since(0).events[since..]
                .iter()
                .find(|event| event.phase == "failed")
                .and_then(|event| event.reason.as_deref()),
            Some("No usable dining place remains")
        );
    }

    #[test]
    fn route_sitting_skips_chair_approach_blocked_by_wall() {
        let (mut sim, person, table) = fixture();
        let pack = sim.world().resource::<Content>().0;
        let model = sim.world().get::<SmartObject>(table).unwrap().0;
        let sit = pack
            .object(model)
            .interactions
            .iter()
            .position(|a| a.id == SIT_PROPERLY)
            .unwrap() as u32;
        let chair = chairs(sim.world(), table)
            .into_iter()
            .find(|&chair| {
                chair_approaches(sim.world(), chair)
                    .into_iter()
                    .filter(|&p| chair_contact(sim.world(), chair, p))
                    .count()
                    >= 2
            })
            .expect("a dining chair has at least two open approaches");
        let cpos = *sim.world().get::<Position>(chair).unwrap();
        let (cx, cy) = (cpos.x.round() as i32, cpos.y.round() as i32);
        let blocked = chair_approaches(sim.world(), chair)
            .into_iter()
            .find(|&p| chair_contact(sim.world(), chair, p))
            .unwrap();
        let (axis, wx, wy) = if blocked.0 == cx {
            (
                terri_core::layout::EdgeAxis::Horizontal,
                blocked.0 as u32,
                blocked.1.max(cy) as u32,
            )
        } else {
            (
                terri_core::layout::EdgeAxis::Vertical,
                blocked.0.max(cx) as u32,
                blocked.1 as u32,
            )
        };
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::SetWallEdge {
                axis,
                x: wx,
                y: wy,
                state: terri_core::layout::WallState::Wall,
            });
        sim.flush_commands();
        assert_eq!(
            sim.world()
                .resource::<crate::placement::LotEditState>()
                .last_wall_result
                .unwrap()
                .reason,
            None
        );
        assert!(!chair_contact(sim.world(), chair, blocked));
        sim.world_mut().entity_mut(person).insert(Position {
            x: blocked.0 as f32,
            y: blocked.1 as f32,
        });
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: person.index_u32(),
                object: table.index_u32(),
                interaction: sit,
            });
        sim.flush_commands();
        sim.world_mut().entity_mut(person).insert(Target {
            object: table,
            interaction: sit,
        });
        sim.world_mut().entity_mut(table).insert(Reserved);
        route_sitting(sim.world_mut());
        let diner = claim(sim.world(), person.index_u32()).expect("routed to an open approach");
        let chosen_chair = entity(sim.world(), diner.chair.unwrap()).unwrap();
        assert_ne!(diner.endpoint, blocked);
        assert!(chair_contact(sim.world(), chosen_chair, diner.endpoint));
        let saved = sim.save_snapshot_v42();
        let mut restored = crate::Sim::new_with_lot(1, 1);
        restored.load_snapshot_v42(saved.clone()).unwrap();
        assert_eq!(restored.save_snapshot_v42(), saved);
    }
}

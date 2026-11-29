use crate::{Content, Sim};
use terri_core::{Eating, Facing, Intent, IntentQueue, Path, Position, Target};

fn place_lounger_test_object(
    sim: &mut Sim,
    model: &str,
    origin: (i32, i32),
    facing: Facing,
) -> bevy_ecs::entity::Entity {
    let pack = sim.world().resource::<Content>().0;
    let id = pack.find(model).unwrap();
    let definition = pack.object(id);
    let position = Position {
        x: origin.0 as f32,
        y: origin.1 as f32,
    };
    let object = sim.spawn_object(position, id);
    crate::apply_object_placement(sim.world_mut(), object, definition, position, facing);
    let footprint = definition.footprint_at(facing);
    let mut grid = sim.world_mut().resource_mut::<terri_core::TileGrid>();
    for y in origin.1..origin.1 + footprint.depth as i32 {
        for x in origin.0..origin.0 + footprint.width as i32 {
            grid.set_blocked(x as usize, y as usize, true);
        }
    }
    object
}

fn order_lounger(
    sim: &mut Sim,
    person: bevy_ecs::entity::Entity,
    lounger: bevy_ecs::entity::Entity,
) {
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::UseObjectFirst {
            agent: person.index_u32(),
            object: lounger.index_u32(),
            interaction: 0,
        });
}

#[test]
fn an_empty_pool_lounger_with_blocked_seat_approaches_does_not_keep_an_order_waiting() {
    let mut sim = Sim::new_with_lot(16, 16);
    let lounger = place_lounger_test_object(&mut sim, "pool_lounger", (5, 5), Facing::SouthWest);
    place_lounger_test_object(&mut sim, "pool_in_ground_5x7", (6, 4), Facing::SouthEast);
    let person = sim.spawn_agent(Position { x: 3., y: 6. }, 100.);
    {
        let mut grid = sim.world_mut().resource_mut::<terri_core::TileGrid>();
        grid.set_blocked(4, 5, true);
        grid.set_blocked(4, 6, true);
    }
    let grid = sim.world().resource::<terri_core::TileGrid>();
    assert!(!grid.is_walkable(6, 5) && !grid.is_walkable(6, 6));
    assert!(grid.can_interact_with_rect(
        (5, 7),
        (5, 5),
        terri_core::Footprint { width: 1, depth: 2 },
    ));
    assert!(sim.world().get::<terri_core::Reserved>(lounger).is_none());

    order_lounger(&mut sim, person, lounger);
    sim.tick();

    assert!(sim.world().get::<IntentQueue>(person).unwrap().is_empty());
    assert!(sim.world().get::<terri_core::Blocked>(person).is_none());
    let history = sim.action_events_since(0);
    let failure = history
        .events
        .iter()
        .find(|event| event.phase == "failed")
        .unwrap();
    assert_eq!(
        failure.reason.as_deref(),
        Some("No reachable seat approach")
    );
}

#[test]
fn an_empty_pool_lounger_is_usable_from_either_long_side_in_each_facing() {
    for (facing, sides) in [
        (Facing::SouthWest, [[(6, 5), (6, 6)], [(4, 5), (4, 6)]]),
        (Facing::SouthEast, [[(5, 4), (6, 4)], [(5, 6), (6, 6)]]),
        (Facing::NorthWest, [[(5, 6), (6, 6)], [(5, 4), (6, 4)]]),
        (Facing::NorthEast, [[(4, 5), (4, 6)], [(6, 5), (6, 6)]]),
    ] {
        for [open, closed] in [sides, [sides[1], sides[0]]] {
            let mut sim = Sim::new_with_lot(16, 16);
            let lounger = place_lounger_test_object(&mut sim, "pool_lounger", (5, 5), facing);
            {
                let mut grid = sim.world_mut().resource_mut::<terri_core::TileGrid>();
                for (x, y) in [closed[0], closed[1], open[0]] {
                    grid.set_blocked(x as usize, y as usize, true);
                }
            }
            let endpoint = open[1];
            let person = sim.spawn_agent(Position { x: 3., y: 8. }, 100.);
            order_lounger(&mut sim, person, lounger);
            sim.tick();
            assert_eq!(
                sim.world()
                    .get::<Path>(person)
                    .and_then(|path| path.steps.last()),
                Some(&endpoint),
                "{facing:?}, only {endpoint:?} is open"
            );
            for _ in 0..120 {
                sim.tick();
                if sim.world().get::<Eating>(person).is_some() {
                    break;
                }
            }
            assert!(sim.world().get::<Eating>(person).is_some(), "{facing:?}");
            assert_eq!(
                sim.world()
                    .get::<super::PhysicalClaim>(person)
                    .unwrap()
                    .furniture,
                lounger
            );
        }
    }
}

#[test]
fn a_directed_pool_lounger_order_waits_for_an_actual_occupant() {
    let mut sim = Sim::new_with_lot(16, 16);
    let lounger = place_lounger_test_object(&mut sim, "pool_lounger", (5, 5), Facing::SouthWest);
    let first = sim.spawn_agent(Position { x: 6., y: 6. }, 100.);
    let second = sim.spawn_agent(Position { x: 4., y: 7. }, 100.);
    order_lounger(&mut sim, first, lounger);
    order_lounger(&mut sim, second, lounger);
    sim.tick();

    assert!(sim.world().get::<Eating>(first).is_some());
    assert!(sim.world().get::<terri_core::Blocked>(second).is_some());
    assert_eq!(sim.world().get::<IntentQueue>(second).unwrap().len(), 1);

    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::CancelIntents {
            agent: first.index_u32(),
        });
    for _ in 0..65 {
        sim.tick();
        if sim.world().get::<Eating>(second).is_some() {
            break;
        }
    }
    assert!(sim.world().get::<terri_core::Blocked>(second).is_none());
    assert_eq!(
        sim.world()
            .get::<super::PhysicalClaim>(second)
            .unwrap()
            .furniture,
        lounger
    );
    assert!(sim.world().get::<Eating>(second).is_some());
}

#[test]
fn build_replans_the_same_media_seat_and_updates_its_owned_endpoint() {
    use terri_core::layout::{EdgeAxis, WallState};
    use terri_core::{CommandQueue, SimCommand, SmartObject, TileGrid};
    let (mut sim, person, device, chair) = fixture();
    let mut pack = sim.world().resource::<Content>().0.clone();
    let model = sim.world().get::<SmartObject>(chair).unwrap().0;
    pack.objects[model.0 as usize].seats[0].approaches = vec![(-1, 0), (1, 0), (0, -1), (0, 1)];
    let pack = Box::leak(Box::new(pack));
    sim.world_mut().insert_resource(Content(pack));
    for entity in [device, chair] {
        let at = *sim.world().get::<Position>(entity).unwrap();
        let model = sim.world().get::<SmartObject>(entity).unwrap().0;
        let fp = crate::placed_footprint(
            pack,
            model,
            sim.world().get::<terri_core::ObjectFacing>(entity),
        );
        for y in at.y as usize..at.y as usize + fp.depth as usize {
            for x in at.x as usize..at.x as usize + fp.width as usize {
                sim.world_mut()
                    .resource_mut::<TileGrid>()
                    .set_blocked(x, y, true);
            }
        }
    }
    sim.world_mut()
        .entity_mut(person)
        .insert(Position { x: 5., y: 0. });
    sim.tick();
    let claim = sim
        .world()
        .get::<super::PhysicalClaim>(person)
        .unwrap()
        .clone();
    let mut expected = super::claim(sim.world(), person.index_u32())
        .unwrap()
        .clone();
    assert_eq!(expected.endpoint, (5, 2));
    let target = *sim.world().get::<Target>(person).unwrap();
    let orders = sim
        .world()
        .get::<IntentQueue>(person)
        .unwrap()
        .entries()
        .iter()
        .map(|entry| entry.id)
        .collect::<Vec<_>>();
    sim.begin_build().unwrap();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetWallEdge {
            axis: EdgeAxis::Horizontal,
            x: 5,
            y: 3,
            state: WallState::Wall,
        });
    sim.flush_commands();
    assert!(sim.world().resource::<TileGrid>().can_interact_with_rect(
        (4, 3),
        (5, 3),
        terri_core::Footprint::SINGLE
    ));
    assert!(sim
        .world()
        .resource::<TileGrid>()
        .segment_can_cross((5., 3.), (2., 3.)));
    let review = sim
        .prepare_build_commit(crate::rooms::RoomChoices::default())
        .unwrap();
    sim.commit_build_with_access_ack(review.token).unwrap();
    sim.end_build().unwrap();
    expected.endpoint = (4, 3);
    assert_eq!(
        super::claim(sim.world(), person.index_u32()),
        Some(&expected)
    );
    assert_eq!(
        sim.world().get::<super::PhysicalClaim>(person),
        Some(&claim)
    );
    assert_eq!(sim.world().get::<Target>(person), Some(&target));
    assert_eq!(
        sim.world()
            .get::<IntentQueue>(person)
            .unwrap()
            .entries()
            .iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>(),
        orders
    );
    assert_eq!(
        sim.world().get::<Path>(person).unwrap().steps.last(),
        Some(&(4, 3))
    );
    let saved = sim.save_snapshot_v28();
    sim.load_snapshot_v28(saved.clone()).unwrap();
    assert_eq!(sim.save_snapshot_v28(), saved);
}

#[test]
fn review_physical_media_prediction_includes_the_actual_company_multiplier() {
    use terri_core::{
        CommandQueue, NeedId, Needs, Personality, Relationships, Reserved, SimCommand,
    };
    let (mut sim, a, device, _) = fixture_at("radio", 10., 12., Facing::SouthWest);
    let mut pack = sim.world().resource::<Content>().0.clone();
    let model = pack.find("radio").unwrap();
    pack.objects[model.0 as usize].interactions[0].advertises =
        vec![(NeedId::Social.index() as u8, 5.)];
    pack.objects[model.0 as usize].interactions[0].duration_ticks = 38;
    pack.tuning.duration_variance = 0.;
    pack.social.clear();
    let pack = Box::leak(Box::new(pack));
    sim.world_mut().insert_resource(Content(pack));
    sim.world_mut()
        .entity_mut(a)
        .insert((Reserved, IntentQueue::default()));
    let b = sim.spawn_agent(Position { x: 0., y: 4. }, 90.);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: b.index_u32(),
            object: device.index_u32(),
            interaction: 0,
        });
    for _ in 0..40 {
        sim.tick();
        if sim.world().get::<Eating>(b).is_some() {
            break;
        }
    }
    sim.world_mut()
        .get_mut::<Eating>(b)
        .unwrap()
        .remaining_ticks = 300;
    let mut personality = Personality::neutral();
    // 8 / 3 times the shipped 0.013 is the 0.03467 a minute that 2 times the
    // 0.017333 before issue 315 gave. The test needs Social to fall faster
    // than disliked company can refill it over the use.
    personality.drain[NeedId::Social.index()] = 8. / 3.;
    let mut feelings = Relationships::default();
    feelings.bump(*sim.world().get::<terri_core::SimId>(b).unwrap(), -1.);
    let mut needs = Needs::all_at(90.);
    needs.set(NeedId::Social, 10.);
    sim.world_mut().entity_mut(a).remove::<Reserved>().insert((
        Position { x: 0., y: 10. },
        personality,
        feelings,
        needs,
    ));
    sim.tick();
    let d = sim
        .world()
        .resource::<crate::systems::autonomy::DecisionTelemetry>()
        .0
        .iter()
        .find(|d| d.agent == a.index_u32())
        .unwrap();
    let row = d
        .choices
        .iter()
        .position(|c| c.0 == device.index_u32() && c.1 == 0)
        .unwrap();
    assert_eq!(
        d.relief_masks[row], 0,
        "Disliked company cannot promise more Social than it delivers after travel"
    );
    let before = sim.world().get::<Needs>(a).unwrap().get(NeedId::Social);
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::UseObjectFirst {
            agent: a.index_u32(),
            object: device.index_u32(),
            interaction: 0,
        });
    let mut began = false;
    let mut finished = false;
    for _ in 0..180 {
        sim.tick();
        let active = sim.world().get::<Eating>(a).is_some();
        began |= active;
        if began && !active {
            finished = true;
            break;
        }
    }
    assert!(finished);
    assert!(sim.world().get::<Needs>(a).unwrap().get(NeedId::Social) < before);
}

#[test]
fn needs_correction_media_gains_only_the_occupied_seats_comfort() {
    for kind in ["television", "radio"] {
        for (seat_x, seat_y, seated) in [(5., 3., true), (10., 12., false)] {
            let (mut sim, person, _, _) = fixture_at(kind, seat_x, seat_y, Facing::SouthWest);
            sim.world_mut()
                .entity_mut(person)
                .insert(terri_core::Personality::neutral());
            for _ in 0..120 {
                sim.tick();
                if sim.world().get::<Eating>(person).is_some() {
                    break;
                }
            }
            assert!(sim.world().get::<Eating>(person).is_some());
            assert_eq!(
                crate::seating::claim(sim.world(), person.index_u32()).is_some(),
                seated
            );
            sim.world_mut()
                .get_mut::<terri_core::Needs>(person)
                .unwrap()
                .set(terri_core::NeedId::Comfort, 30.);
            sim.world_mut()
                .get_mut::<terri_core::Needs>(person)
                .unwrap()
                .set(terri_core::NeedId::Energy, 30.);
            sim.world_mut()
                .get_mut::<terri_core::Needs>(person)
                .unwrap()
                .set(terri_core::NeedId::Fun, 30.);
            sim.tick();
            let comfort_decay =
                terri_data::pack().decay_per_tick[terri_core::NeedId::Comfort.index()];
            let expected = 30. - comfort_decay + if seated { 29. / 41. } else { 0. };
            let actual = sim
                .world()
                .get::<terri_core::Needs>(person)
                .unwrap()
                .get(terri_core::NeedId::Comfort);
            assert!(
                (actual - expected).abs() < 0.00001,
                "{kind}, seated={seated}: {actual} != {expected}"
            );
            let levels = sim.world().get::<terri_core::Needs>(person).unwrap();
            let action = &sim
                .world()
                .resource::<Content>()
                .0
                .object(sim.world().resource::<Content>().0.find(kind).unwrap())
                .interactions[0];
            let fun = action
                .advertises
                .iter()
                .find(|(n, _)| *n as usize == terri_core::NeedId::Fun.index())
                .unwrap()
                .1;
            let decay = terri_data::pack().decay_per_tick;
            assert!(
                (levels.get(terri_core::NeedId::Fun)
                    - (30. - decay[terri_core::NeedId::Fun.index()]
                        + fun / action.duration_ticks as f32))
                    .abs()
                    < 0.00001
            );
            assert!(
                (levels.get(terri_core::NeedId::Energy)
                    - (30. - decay[terri_core::NeedId::Energy.index()]))
                .abs()
                    < 0.00001
            );
            let endpoint = crate::seating::claim(sim.world(), person.index_u32())
                .map_or((0, 3), |lease| lease.endpoint);
            sim.world_mut().entity_mut(person).insert(Path {
                steps: vec![endpoint],
                cursor: 0,
            });
            let before = *sim.world().get::<terri_core::Needs>(person).unwrap();
            crate::need_interactions::tick(sim.world_mut());
            assert_eq!(
                *sim.world().get::<terri_core::Needs>(person).unwrap(),
                before,
                "A reserved seat supplies no Comfort while traveling"
            );
        }
    }
}

#[test]
fn secondary_seats_supply_their_own_rate_without_fun_or_reclining_energy() {
    use terri_core::{NeedId, Needs};
    for (kind, facing, rate) in [
        ("chair", Facing::SouthWest, 37. / 62.),
        ("desk_chair", Facing::SouthWest, 37. / 62.),
        ("armchair", Facing::SouthWest, 29. / 41.),
        ("reading_chair", Facing::NorthWest, 29. / 41.),
        ("long_sofa", Facing::SouthWest, 43. / 72.),
        ("sofa", Facing::SouthEast, 20. / 40.),
    ] {
        let (mut sim, person, _, _) = fixture_with_device(
            "television",
            Position { x: 2., y: 3. },
            Position { x: 5., y: 3. },
            Facing::SouthEast,
            facing,
            kind,
        );
        if kind == "sofa" {
            let pack = sim.world().resource::<Content>().0;
            let ottoman = pack.object(pack.find(kind).unwrap());
            assert_eq!(ottoman.metadata.as_ref().unwrap().type_id, "ottoman");
            let lounge = ottoman
                .interactions
                .iter()
                .find(|a| a.id == "lounge")
                .unwrap();
            assert!(!lounge.book_reading);
            assert_eq!(lounge.duration_ticks, 40);
            assert_eq!(lounge.advertises, [(NeedId::Comfort.index() as u8, 20.)]);
        }
        sim.world_mut()
            .entity_mut(person)
            .insert(terri_core::Personality::neutral());
        for _ in 0..120 {
            sim.tick();
            if sim.world().get::<Eating>(person).is_some() {
                break;
            }
        }
        assert!(
            crate::seating::claim(sim.world(), person.index_u32()).is_some(),
            "{kind} must actually be occupied"
        );
        *sim.world_mut().get_mut::<Needs>(person).unwrap() = Needs::all_at(30.);
        crate::need_interactions::tick(sim.world_mut());
        let needs = sim.world().get::<Needs>(person).unwrap();
        assert!(
            (needs.get(NeedId::Comfort) - (30. + rate)).abs() < 0.00001,
            "{kind}"
        );
        assert_eq!(
            needs.get(NeedId::Fun),
            30.,
            "A chair is not the entertainment source"
        );
        assert_eq!(needs.get(NeedId::Energy), 30., "Sitting is not reclining");
    }
}

#[test]
fn nuisance_crossing_zero_keeps_scaled_company_relief_and_chair_comfort() {
    use terri_core::{Affinities, NeedId, Needs, Personality, Relationships, SimId};
    let (mut sim, first, device, _) = fixture_at("television", 5., 3., Facing::SouthWest);
    crate::test_content::enclose(&mut sim);
    let mut pack = sim.world().resource::<Content>().0.clone();
    pack.tuning.relationships.proximity_per_hour = 0.;
    pack.tuning.relationships.friction_per_hour = 0.;
    let pack = Box::leak(Box::new(pack));
    sim.world_mut().insert_resource(Content(pack));
    sim.world_mut()
        .entity_mut(first)
        .insert(Personality::neutral());
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(first).is_some() {
            break;
        }
    }
    assert!(crate::seating::claim(sim.world(), first.index_u32()).is_some());
    let second = crate::household::spawn_member(
        sim.world_mut(),
        &pack.personalities,
        &pack.traits,
        crate::household::Member {
            name: "Co-viewer".into(),
            personality: 0,
            position: Position { x: 3., y: 3. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut().entity_mut(second).insert((
        Personality::neutral(),
        Affinities::from_values(vec![0.; pack.affinities.len()]),
        Target {
            object: device,
            interaction: 0,
        },
        Eating {
            object: pack.find("television").unwrap(),
            interaction: 0,
            remaining_ticks: 1000,
        },
    ));
    let other = *sim.world().get::<SimId>(second).unwrap();
    let mut feelings = Relationships::default();
    feelings.bump(other, 0.0001);
    let mut likes = vec![0.; pack.affinities.len()];
    let television = pack
        .affinities
        .iter()
        .position(|a| a.id == "television")
        .unwrap();
    likes[television] = -1.;
    sim.world_mut().entity_mut(first).insert((
        feelings,
        Affinities::from_values(likes),
        Needs::all_at(30.),
    ));
    sim.tick();
    assert!(
        sim.world()
            .get::<Relationships>(first)
            .unwrap()
            .feeling(other)
            < 0.,
        "Nuisance must really cross zero"
    );
    let needs = sim.world().get::<Needs>(first).unwrap();
    assert!(
        needs.get(NeedId::Social) > 30. - pack.decay_per_tick[NeedId::Social.index()],
        "Actual company still relieves Social after nuisance crosses zero"
    );
    assert!(
        (needs.get(NeedId::Comfort)
            - (30. - pack.decay_per_tick[NeedId::Comfort.index()] + 29. / 41.))
            .abs()
            < 0.00001,
        "The chair remains physically comfortable"
    );
}

#[test]
fn solo_media_does_not_refill_social() {
    for kind in ["television", "radio"] {
        let (mut sim, person, _, _) = fixture_at(kind, 5., 3., Facing::SouthWest);
        sim.world_mut()
            .get_mut::<terri_core::Needs>(person)
            .unwrap()
            .set(terri_core::NeedId::Social, 30.);
        for _ in 0..120 {
            sim.tick();
            if sim.world().get::<Eating>(person).is_some() {
                break;
            }
        }
        assert!(
            sim.world().get::<Eating>(person).is_some(),
            "{kind} must actually start"
        );
        let before = sim
            .world()
            .get::<terri_core::Needs>(person)
            .unwrap()
            .get(terri_core::NeedId::Social);
        sim.tick();
        let after = sim
            .world()
            .get::<terri_core::Needs>(person)
            .unwrap()
            .get(terri_core::NeedId::Social);
        assert!(
            after < before,
            "Solo {kind} raised Social from {before} to {after}"
        );
    }
}

#[test]
fn waiting_for_media_with_actual_neutral_company_claims_social_relief() {
    let (mut sim, person, television, _) = fixture_at("television", 10., 12., Facing::SouthWest);
    let pack = sim.world().resource::<Content>().0;
    for (id, x) in [(101, 3.), (102, 4.)] {
        sim.world_mut().spawn((
            terri_core::Agent,
            terri_core::SimId(id),
            Position { x, y: 3. },
            terri_core::Needs::all_at(100.),
            Target {
                object: television,
                interaction: 0,
            },
            Eating {
                object: pack.find("television").unwrap(),
                interaction: 0,
                remaining_ticks: 100,
            },
        ));
    }
    sim.world_mut()
        .entity_mut(television)
        .insert(terri_core::Reserved);
    sim.world_mut()
        .get_mut::<terri_core::Needs>(person)
        .unwrap()
        .set(terri_core::NeedId::Social, 0.);
    sim.tick();
    let waiting = sim
        .world()
        .get::<crate::waiting::WaitingNeeds>(person)
        .expect("The queued request really waits for a slot");
    assert_ne!(waiting.0 & (1 << terri_core::NeedId::Social.index()), 0);
    assert_ne!(waiting.0 & (1 << terri_core::NeedId::Fun.index()), 0);
}

#[test]
fn standing_shared_media_saves_preserve_capacity_and_distinct_endpoints() {
    for kind in ["television", "radio"] {
        let (mut sim, first, device, _) = fixture_at(kind, 10., 12., Facing::SouthWest);
        let pack = sim.world().resource::<Content>().0;
        let mut spawn = |name: &str, position: Position| {
            crate::household::spawn_member(
                sim.world_mut(),
                &pack.personalities,
                &pack.traits,
                crate::household::Member {
                    name: name.into(),
                    personality: 0,
                    position,
                    needs: [100.; 7],
                    hobbies: vec![],
                    traits: &[],
                    career: None,
                    instinct: Some(50),
                },
            )
        };
        let second = spawn("Standing company", Position { x: 0., y: 4. });
        let third = spawn("Capacity probe", Position { x: 6., y: 3. });
        for person in [second, third] {
            sim.world_mut()
                .entity_mut(person)
                .insert(IntentQueue::from_intents(vec![Intent {
                    cleanup: None,
                    chore: None,
                    object: device,
                    interaction: 0,
                }]));
        }
        sim.tick();
        assert_eq!(sim.world().get::<Target>(first).unwrap().object, device);
        assert_eq!(sim.world().get::<Target>(second).unwrap().object, device);
        assert!(
            sim.world().get::<Target>(third).is_none(),
            "Two media slots must not admit a third viewer"
        );
        assert_ne!(
            sim.world().get::<Path>(first).unwrap().steps.last(),
            sim.world().get::<Path>(second).unwrap().steps.last(),
            "Standing viewers must claim distinct destinations"
        );
        let saved = sim.current_v5_view();
        assert!(
            saved.dining.as_ref().unwrap().diners.is_empty(),
            "Standing destinations are reconstructed without adding save fields"
        );
        let mut restored = Sim::new_with_lot(16, 16);
        restored.load_current_v5_view(saved).unwrap();
        for _ in 0..3 {
            sim.tick();
            restored.tick();
            assert_eq!(sim.world_hash(), restored.world_hash());
        }
        sim.world_mut()
            .entity_mut(third)
            .remove::<IntentQueue>()
            .remove::<Path>()
            .insert((
                Position { x: 6., y: 3. },
                Target {
                    object: device,
                    interaction: 0,
                },
                Eating {
                    object: pack.find(kind).unwrap(),
                    interaction: 0,
                    remaining_ticks: 20,
                },
            ));
        let before = restored.world_hash();
        assert_eq!(
            restored.load_current_v5_view(sim.current_v5_view()),
            Err(crate::SaveError::InvalidValue)
        );
        assert_eq!(restored.world_hash(), before);
        sim.world_mut()
            .entity_mut(third)
            .remove::<Target>()
            .remove::<Eating>()
            .remove::<terri_core::Agent>();
        let endpoint = *sim
            .world()
            .get::<Path>(first)
            .unwrap()
            .steps
            .last()
            .unwrap();
        sim.world_mut().get_mut::<Path>(second).unwrap().steps = vec![endpoint];
        assert_eq!(
            crate::media::validate_ownership(sim.world()),
            Err(crate::SaveError::InvalidValue)
        );
    }
}

#[test]
fn two_media_orders_share_the_device_but_reserve_distinct_positions() {
    let (mut sim, first, device, _) = fixture();
    let pack = sim.world().resource::<Content>().0;
    let second = crate::household::spawn_member(
        sim.world_mut(),
        &pack.personalities,
        &pack.traits,
        crate::household::Member {
            name: "Second viewer".into(),
            personality: 0,
            position: Position { x: 0., y: 4. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut()
        .entity_mut(second)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: device,
            interaction: 0,
        }]));
    sim.tick();
    assert_eq!(sim.world().get::<Target>(first).unwrap().object, device);
    assert_eq!(
        sim.world().get::<Target>(second).map(|t| t.object),
        Some(device)
    );
    assert_ne!(
        sim.world().get::<Path>(first).unwrap().steps.last(),
        sim.world().get::<Path>(second).unwrap().steps.last()
    );
}

/// Every autonomous draw here is decisive: the television must be each Sim's
/// top score with a negligible exploration tail, so the count of watchers
/// measures admission rather than one roll of the random stream. Each seat in
/// view admits one viewer and the television's count admits that many more
/// standing. The seat at (10, 12) is outside the television's view, so every
/// viewer stands and only the standing-place reservation keeps them apart.
#[test]
fn autonomous_viewers_fill_each_seat_in_view_and_the_standing_allowance() {
    for (seat_x, seat_y, seats_in_view) in [(5., 3., 1), (10., 12., 0)] {
        let (mut sim, first, device, _) =
            fixture_at("television", seat_x, seat_y, Facing::SouthWest);
        let mut pack = sim.world().resource::<Content>().0.clone();
        // This fixture measures device capacity, independently of company choices.
        pack.social.clear();
        pack.tuning.choice_temperature = 0.0001;
        pack.tuning.choice_comfort_temperature = 0.0001;
        pack.tuning.choice_exploration = 1e-8;
        pack.tuning.choice_comfort_exploration = 1e-8;
        let pack: &'static terri_data::ContentPack = Box::leak(Box::new(pack));
        sim.world_mut().insert_resource(Content(pack));
        let slots = pack.object(pack.find("television").unwrap()).interactions[0].slots as usize;
        sim.world_mut().entity_mut(first).remove::<IntentQueue>();
        let mut spawn = |name: &str, position: Position| {
            crate::household::spawn_member(
                sim.world_mut(),
                &pack.personalities,
                &pack.traits,
                crate::household::Member {
                    name: name.into(),
                    personality: 0,
                    position,
                    needs: [100.; 7],
                    hobbies: vec![],
                    traits: &[],
                    career: None,
                    instinct: Some(50),
                },
            )
        };
        let capacity = slots + seats_in_view;
        let mut people = vec![first];
        for at in [(0., 4.), (6., 3.), (0., 5.)].into_iter().take(capacity) {
            people.push(spawn("Viewer", Position { x: at.0, y: at.1 }));
        }
        assert_eq!(people.len(), capacity + 1, "one Sim more than can watch");
        for &person in &people {
            sim.world_mut()
                .get_mut::<terri_core::Needs>(person)
                .unwrap()
                .set(terri_core::NeedId::Fun, 0.);
        }
        sim.tick();
        let (watching, refused): (Vec<_>, Vec<_>) = people.iter().copied().partition(|person| {
            sim.world()
                .get::<Target>(*person)
                .is_some_and(|target| target.object == device)
        });
        assert_eq!(
            watching.len(),
            capacity,
            "Autonomy must admit one viewer per seat in view plus {slots} standing (seat at {seat_x}, {seat_y})"
        );
        assert_eq!(refused.len(), 1);
        assert!(
            sim.world().get::<terri_core::Blocked>(refused[0]).is_some()
                && sim.world().get::<Target>(refused[0]).is_none(),
            "The refused Sim must wait rather than act"
        );
        assert_eq!(
            sim.world()
                .get::<crate::waiting::WaitingNeeds>(refused[0])
                .map(|waiting| waiting.1),
            Some(device),
            "The refused Sim must wait for the full television, not for something else"
        );
        let seated = watching
            .iter()
            .filter(|person| crate::seating::claim(sim.world(), person.index_u32()).is_some())
            .count();
        assert_eq!(
            seated, seats_in_view,
            "Only the in-view seat may hold a viewer (seat at {seat_x}, {seat_y})"
        );
        let endpoint = |person| {
            sim.world()
                .get::<Path>(person)
                .expect("an admitted viewer is walking to its viewing place")
                .steps
                .last()
                .copied()
        };
        let mut endpoints: Vec<_> = watching.iter().map(|&person| endpoint(person)).collect();
        endpoints.sort();
        endpoints.dedup();
        assert_eq!(
            endpoints.len(),
            watching.len(),
            "Autonomous viewers must claim distinct positions (seat at {seat_x}, {seat_y})"
        );
    }
}

#[test]
fn shared_media_refill_is_directional_and_stops_when_company_leaves() {
    for kind in ["television", "radio"] {
        let (mut sim, first, device, _) = fixture_at(kind, 5., 3., Facing::SouthWest);
        let pack = sim.world().resource::<Content>().0;
        let chair = sim.spawn_object(Position { x: 5., y: 4. }, pack.find("armchair").unwrap());
        crate::apply_object_placement(
            sim.world_mut(),
            chair,
            pack.object(pack.find("armchair").unwrap()),
            Position { x: 5., y: 4. },
            Facing::SouthWest,
        );
        let second = crate::household::spawn_member(
            sim.world_mut(),
            &pack.personalities,
            &pack.traits,
            crate::household::Member {
                name: "Company".into(),
                personality: 0,
                position: Position { x: 0., y: 4. },
                needs: [100.; 7],
                hobbies: vec![],
                traits: &[],
                career: None,
                instinct: Some(50),
            },
        );
        for (me, other, affinity) in [(first, second, 0.5), (second, first, -0.5)] {
            let mut feelings = terri_core::Relationships::default();
            feelings.bump(
                *sim.world().get::<terri_core::SimId>(other).unwrap(),
                affinity,
            );
            sim.world_mut().entity_mut(me).insert(feelings);
            sim.world_mut()
                .get_mut::<terri_core::Needs>(me)
                .unwrap()
                .set(terri_core::NeedId::Social, 30.);
        }
        sim.world_mut()
            .entity_mut(second)
            .insert(IntentQueue::from_intents(vec![Intent {
                cleanup: None,
                chore: None,
                object: device,
                interaction: 0,
            }]));
        for _ in 0..120 {
            sim.tick();
            if [first, second]
                .iter()
                .all(|p| sim.world().get::<Eating>(*p).is_some())
            {
                break;
            }
        }
        assert!(
            [first, second]
                .iter()
                .all(|p| sim.world().get::<Eating>(*p).is_some()),
            "{kind} must have two active participants"
        );
        let social = |sim: &Sim, p| {
            sim.world()
                .get::<terri_core::Needs>(p)
                .unwrap()
                .get(terri_core::NeedId::Social)
        };
        let before = (social(&sim, first), social(&sim, second));
        sim.tick();
        assert!(social(&sim, first) > before.0);
        assert!(
            social(&sim, second) > before.1,
            "Disliked company still refills Social"
        );
        assert!(social(&sim, first) - before.0 > social(&sim, second) - before.1);
        let legacy_saved = sim.current_v5_view();
        let saved = sim.current_v10_view();
        let mut replay = Sim::new_with_lot(16, 16);
        replay.load_current_v10_view(saved.clone()).unwrap();
        for _ in 0..3 {
            sim.tick();
            replay.tick();
            assert_eq!(sim.world_hash(), replay.world_hash());
        }
        let other_device = sim.spawn_object(Position { x: 2., y: 4. }, pack.find(kind).unwrap());
        crate::apply_object_placement(
            sim.world_mut(),
            other_device,
            pack.object(pack.find(kind).unwrap()),
            Position { x: 2., y: 4. },
            Facing::SouthEast,
        );
        sim.world_mut()
            .entity_mut(other_device)
            .insert(terri_core::Reserved);
        sim.world_mut().get_mut::<Target>(second).unwrap().object = other_device;
        sim.world_mut()
            .resource_mut::<terri_core::save::SavedDining>()
            .diners
            .iter_mut()
            .find(|d| d.person == second.index_u32())
            .unwrap()
            .station = other_device.index_u32();
        let lease = crate::seating::claim(sim.world(), second.index_u32()).unwrap();
        assert!(
            crate::media::valid_lease(sim.world(), lease),
            "The second device is actually being used"
        );
        crate::social_company::refresh(sim.world_mut());
        assert!(
            !sim.world()
                .resource::<crate::social_company::SocialCompany>()
                .active_allowed(
                    first,
                    sim.world().get::<terri_core::Relationships>(first).unwrap()
                ),
            "Watching different devices is not communal use"
        );
        let before = social(&sim, first);
        sim.world_mut()
            .entity_mut(second)
            .remove::<Eating>()
            .remove::<Target>();
        crate::seating::release(sim.world_mut(), second.index_u32());
        crate::social_company::refresh(sim.world_mut());
        assert!(!sim
            .world()
            .resource::<crate::social_company::SocialCompany>()
            .active_allowed(
                first,
                sim.world().get::<terri_core::Relationships>(first).unwrap()
            ));
        sim.world_mut()
            .entity_mut(second)
            .remove::<terri_core::Agent>();
        sim.tick();
        assert!(social(&sim, first) < before);
        let mut invalid = legacy_saved;
        let endpoint = invalid
            .dining
            .as_ref()
            .unwrap()
            .diners
            .iter()
            .find(|d| d.person == first.index_u32())
            .unwrap()
            .endpoint;
        invalid
            .dining
            .as_mut()
            .unwrap()
            .diners
            .iter_mut()
            .find(|d| d.person == second.index_u32())
            .unwrap()
            .endpoint = endpoint;
        let hash = replay.world_hash();
        assert!(replay.load_current_v5_view(invalid).is_err());
        assert_eq!(
            replay.world_hash(),
            hash,
            "Invalid shared ownership must be rejected transactionally"
        );
    }
}

fn fixture() -> (
    Sim,
    bevy_ecs::entity::Entity,
    bevy_ecs::entity::Entity,
    bevy_ecs::entity::Entity,
) {
    fixture_at("television", 5., 3., Facing::SouthWest)
}

fn fixture_at(
    device_kind: &str,
    x: f32,
    y: f32,
    facing: Facing,
) -> (
    Sim,
    bevy_ecs::entity::Entity,
    bevy_ecs::entity::Entity,
    bevy_ecs::entity::Entity,
) {
    fixture_with_device(
        device_kind,
        Position { x: 2., y: 3. },
        Position { x, y },
        Facing::SouthEast,
        facing,
        "armchair",
    )
}

fn fixture_with_device(
    device_kind: &str,
    device_position: Position,
    seat_position: Position,
    device_facing: Facing,
    seat_facing: Facing,
    seat_kind: &str,
) -> (
    Sim,
    bevy_ecs::entity::Entity,
    bevy_ecs::entity::Entity,
    bevy_ecs::entity::Entity,
) {
    let mut sim = Sim::new_with_lot(16, 16);
    let pack = sim.world().resource::<Content>().0;
    let device = sim.spawn_object(device_position, pack.find(device_kind).unwrap());
    crate::apply_object_placement(
        sim.world_mut(),
        device,
        pack.object(pack.find(device_kind).unwrap()),
        device_position,
        device_facing,
    );
    let chair = sim.spawn_object(seat_position, pack.find(seat_kind).unwrap());
    let definition = pack.object(pack.find(seat_kind).unwrap());
    crate::apply_object_placement(
        sim.world_mut(),
        chair,
        definition,
        seat_position,
        seat_facing,
    );
    let person = crate::household::spawn_member(
        sim.world_mut(),
        &pack.personalities,
        &pack.traits,
        crate::household::Member {
            name: "Viewer".into(),
            personality: 0,
            position: Position { x: 0., y: 3. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut()
        .entity_mut(person)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: device,
            interaction: 0,
        }]));
    (sim, person, device, chair)
}

#[test]
fn television_order_routes_to_available_front_seat_but_keeps_device_target() {
    let (mut sim, person, device, chair) = fixture();
    sim.tick();
    sim.sync_render_buffer();
    let row = sim
        .render_buffer()
        .ids
        .iter()
        .position(|id| *id == person.index_u32())
        .unwrap();
    assert_eq!(sim.render_buffer().seated_furniture[row], u32::MAX);
    assert_eq!(sim.render_buffer().seated_places[row], u32::MAX);
    assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
    assert_eq!(
        sim.world().get::<Path>(person).unwrap().steps.last(),
        Some(&(4, 3)),
        "A suitable seat must replace the ordinary device-perimeter route"
    );
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let row = sim
                .render_buffer()
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(sim.render_buffer().seated_furniture[row], chair.index_u32());
            assert_eq!(sim.render_buffer().seated_places[row], 0);
            assert_eq!(sim.render_buffer().seated_whole[row], 0);
            return;
        }
    }
    panic!("Viewer never reached the seat");
}

#[test]
fn media_cone_includes_its_angle_and_radius_edges_but_excludes_outside_seats() {
    for (x, y, facing, wanted) in [
        (9., 3., Facing::SouthWest, (8, 3)),
        (5., 6., Facing::SouthWest, (4, 6)),
        (10., 3., Facing::SouthWest, (3, 3)),
        (7., 8., Facing::SouthWest, (3, 3)),
        (4., 6., Facing::SouthWest, (3, 3)),
        (1., 3., Facing::NorthEast, (3, 3)),
        (5., 3., Facing::SouthEast, (3, 3)),
    ] {
        let (mut sim, person, device, _) = fixture_at("television", x, y, facing);
        sim.tick();
        assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
        assert_eq!(
            sim.world().get::<Path>(person).unwrap().steps.last(),
            Some(&wanted),
            "Seat at {x},{y}, facing {facing:?}"
        );
    }
}

#[test]
fn radio_uses_the_same_seat_with_its_own_activity() {
    let (mut sim, person, device, chair) = fixture_at("radio", 5., 3., Facing::SouthWest);
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(buffer.activities[row], 18);
            assert_eq!(buffer.visual_actions[row], 8);
            assert_eq!(buffer.interaction_targets[row], chair.index_u32());
            assert_eq!(buffer.seated_furniture[row], chair.index_u32());
            assert_eq!(buffer.seated_places[row], 0);
            assert_eq!(buffer.seated_whole[row], 0);
            assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
            return;
        }
    }
    panic!("Radio listener never reached the seat");
}

#[test]
fn every_media_rotation_uses_its_physical_front_and_seat_front() {
    for (device_facing, seat_facing, seat, endpoint) in [
        (Facing::SouthEast, Facing::SouthWest, (11., 8.), (10, 8)),
        (Facing::SouthWest, Facing::NorthWest, (8., 11.), (8, 10)),
        (Facing::NorthWest, Facing::NorthEast, (5., 8.), (6, 8)),
        (Facing::NorthEast, Facing::SouthEast, (8., 5.), (8, 6)),
    ] {
        let (mut sim, person, device, _) = fixture_with_device(
            "television",
            Position { x: 8., y: 8. },
            Position {
                x: seat.0,
                y: seat.1,
            },
            device_facing,
            seat_facing,
            "armchair",
        );
        sim.tick();
        assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
        assert_eq!(
            sim.world().get::<Path>(person).unwrap().steps.last(),
            Some(&endpoint)
        );
    }
}

#[test]
fn farther_available_seat_beats_a_nearer_occupied_or_unreachable_seat() {
    for occupied in [false, true] {
        let (mut sim, person, device, chair) = fixture();
        let pack = sim.world().resource::<Content>().0;
        let far = sim.spawn_object(Position { x: 6., y: 4. }, pack.find("armchair").unwrap());
        crate::apply_object_placement(
            sim.world_mut(),
            far,
            pack.object(pack.find("armchair").unwrap()),
            Position { x: 6., y: 4. },
            Facing::SouthWest,
        );
        if occupied {
            let other = sim
                .world_mut()
                .spawn((
                    terri_core::Agent,
                    Position { x: 4., y: 3. },
                    Target {
                        object: chair,
                        interaction: 0,
                    },
                    Eating {
                        object: pack.find("armchair").unwrap(),
                        interaction: 0,
                        remaining_ticks: 30,
                    },
                    terri_core::Needs::all_at(100.),
                ))
                .id();
            sim.world_mut()
                .entity_mut(chair)
                .insert(terri_core::Reserved);
            assert_ne!(other, person);
        } else {
            sim.world_mut()
                .resource_mut::<terri_core::TileGrid>()
                .set_blocked(4, 3, true);
        }
        sim.tick();
        assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
        assert_eq!(
            sim.world().get::<Path>(person).unwrap().steps.last(),
            Some(&(5, 4))
        );
    }
}

#[test]
fn every_fitted_seat_type_can_supply_a_media_place() {
    for (kind, facing) in [
        ("armchair", Facing::SouthWest),
        ("chair", Facing::SouthWest),
        ("desk_chair", Facing::SouthWest),
        ("long_sofa", Facing::SouthWest),
        ("reading_chair", Facing::NorthWest),
        ("sofa", Facing::SouthEast),
    ] {
        let (mut sim, person, device, chair) = fixture_with_device(
            "television",
            Position { x: 2., y: 3. },
            Position { x: 5., y: 3. },
            Facing::SouthEast,
            facing,
            kind,
        );
        sim.tick();
        let lease = sim
            .world()
            .resource::<terri_core::save::SavedDining>()
            .diners
            .iter()
            .find(|d| d.person == person.index_u32());
        assert_eq!(
            lease.and_then(|d| d.chair),
            Some(chair.index_u32()),
            "{kind}"
        );
        assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
        assert!(
            sim.load_current_v5_view(sim.current_v5_view()).is_ok(),
            "{kind} lease must load"
        );
    }
}

/// Watching together is the point of a sofa in front of a television, so
/// each viewer takes one seat and sits upright, and the sofa fills even past
/// the television's standing count; nobody claims or lies across the whole
/// sofa while watching.
#[test]
fn television_viewers_fill_every_sofa_seat_and_never_recline() {
    let (mut sim, first, device, sofa) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "long_sofa",
    );
    let pack = sim.world().resource::<Content>().0;
    let seats = pack.object(pack.find("long_sofa").unwrap()).seats.len();
    let slots = pack.object(pack.find("television").unwrap()).interactions[0].slots as usize;
    assert!(
        seats > slots,
        "the sofa seats more than the television admits standing"
    );
    let mut viewers = vec![first];
    for at in [(0., 4.), (0., 5.), (1., 5.)].into_iter().take(seats - 1) {
        let viewer = crate::household::spawn_member(
            sim.world_mut(),
            &pack.personalities,
            &pack.traits,
            crate::household::Member {
                name: "Viewer".into(),
                personality: 0,
                position: Position { x: at.0, y: at.1 },
                needs: [100.; 7],
                hobbies: vec![],
                traits: &[],
                career: None,
                instinct: Some(50),
            },
        );
        sim.world_mut()
            .entity_mut(viewer)
            .insert(IntentQueue::from_intents(vec![Intent {
                cleanup: None,
                chore: None,
                object: device,
                interaction: 0,
            }]));
        viewers.push(viewer);
    }
    assert_eq!(viewers.len(), seats);
    let mut watching = false;
    for _ in 0..240 {
        sim.tick();
        if viewers
            .iter()
            .all(|v| sim.world().get::<Eating>(*v).is_some())
        {
            watching = true;
            break;
        }
    }
    assert!(
        watching,
        "every viewer reaches a sofa seat and starts watching"
    );
    let mut seats = Vec::new();
    for &viewer in &viewers {
        let claim = sim
            .world()
            .get::<super::PhysicalClaim>(viewer)
            .expect("each viewer holds a sofa seat");
        assert_eq!(claim.furniture, sofa);
        assert!(!claim.all, "a viewer never claims the whole sofa");
        seats.push(claim.seat.clone());
    }
    seats.sort();
    seats.dedup();
    assert_eq!(seats.len(), viewers.len(), "viewers sit on different seats");
    sim.sync_render_buffer_after_commands();
    let render = sim.render_buffer();
    for &viewer in &viewers {
        let row = render
            .ids
            .iter()
            .position(|id| *id == viewer.index_u32())
            .unwrap();
        assert_eq!(
            render.activities[row],
            crate::render_buffer::activity::WATCHING_TV
        );
        assert_eq!(
            render.visual_actions[row],
            crate::render_buffer::visual_action::SIT,
            "a viewer is drawn sitting, not lying"
        );
        assert_eq!(render.seated_furniture[row], sofa.index_u32());
        assert_eq!(render.seated_whole[row], 0);
    }
    let saved = sim.current_v6_view();
    sim.load_current_v6_view(saved.clone())
        .expect("seated viewers beyond the standing count load");
    assert_eq!(sim.current_v6_view(), saved);
}

/// Seats admit viewers beyond the television's standing count, so when those
/// seats vanish the standing count still holds: viewers who cannot stand
/// within it stop watching rather than crowd in.
#[test]
fn viewers_who_lose_their_seats_stand_only_within_the_television_count() {
    let (mut sim, first, device, sofa) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "long_sofa",
    );
    let pack = sim.world().resource::<Content>().0;
    let seats = pack.object(pack.find("long_sofa").unwrap()).seats.len();
    let slots = pack.object(pack.find("television").unwrap()).interactions[0].slots as usize;
    let mut viewers = vec![first];
    for at in [(0., 4.), (0., 5.), (1., 5.)].into_iter().take(seats - 1) {
        let viewer = crate::household::spawn_member(
            sim.world_mut(),
            &pack.personalities,
            &pack.traits,
            crate::household::Member {
                name: "Viewer".into(),
                personality: 0,
                position: Position { x: at.0, y: at.1 },
                needs: [100.; 7],
                hobbies: vec![],
                traits: &[],
                career: None,
                instinct: Some(50),
            },
        );
        sim.world_mut()
            .entity_mut(viewer)
            .insert(IntentQueue::from_intents(vec![Intent {
                cleanup: None,
                chore: None,
                object: device,
                interaction: 0,
            }]));
        viewers.push(viewer);
    }
    for _ in 0..240 {
        sim.tick();
        if viewers
            .iter()
            .all(|v| sim.world().get::<Eating>(*v).is_some())
        {
            break;
        }
    }
    assert!(
        viewers
            .iter()
            .all(|v| sim.world().get::<super::PhysicalClaim>(*v).is_some()),
        "every viewer starts seated"
    );
    sim.world_mut().despawn(sofa);
    for _ in 0..3 {
        sim.tick();
    }
    let still: Vec<_> = viewers
        .iter()
        .filter(|v| {
            sim.world()
                .get::<Target>(**v)
                .is_some_and(|target| target.object == device)
        })
        .collect();
    assert_eq!(
        still.len(),
        slots.min(seats),
        "viewers keep watching standing up to the television's count, and no further"
    );
    let saved = sim.current_v6_view();
    sim.load_current_v6_view(saved)
        .expect("the remaining standing viewers load");
}

#[test]
fn a_left_click_on_the_sofa_starts_sitting_not_lying_down() {
    let (sim, person, _, sofa) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "long_sofa",
    );
    let pack = sim.world().resource::<Content>().0;
    let actions = &pack.object(pack.find("long_sofa").unwrap()).interactions;
    let default = sim.default_interaction(sofa.index_u32()) as usize;
    assert_eq!(actions[default].id, "sit");
    assert_ne!(
        actions[0].id, "sit",
        "the default is not merely the first action"
    );
    assert_eq!(
        sim.default_interaction(person.index_u32()),
        0,
        "a sim is not furniture"
    );
    assert_eq!(sim.default_interaction(u32::MAX), 0);
}

#[test]
fn desk_work_seats_on_the_desk_chair_entered_from_a_free_side() {
    // The desk faces +x from (2, 3) and (2, 4); the chair at (3, 3) faces the
    // desk, so its front tile is the desk itself and the worker must enter
    // from (4, 3), (3, 2) or (3, 4).
    let (mut sim, person, device, chair) = fixture_with_device(
        "desk",
        Position { x: 2., y: 3. },
        Position { x: 3., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "desk_chair",
    );
    sim.tick();
    let lease = sim
        .world()
        .resource::<terri_core::save::SavedDining>()
        .diners
        .iter()
        .find(|d| d.person == person.index_u32())
        .cloned()
        .expect("desk work leases the desk chair");
    assert_eq!(lease.chair, Some(chair.index_u32()));
    assert_eq!(lease.station, device.index_u32());
    assert!(
        [(4, 3), (3, 2), (3, 4)].contains(&lease.endpoint),
        "entered from a free side, not through the desk: {:?}",
        lease.endpoint
    );
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(
                buffer.activities[row],
                crate::render_buffer::activity::CORRESPONDENCE
            );
            assert_eq!(
                buffer.visual_actions[row],
                crate::render_buffer::visual_action::SIT
            );
            assert_eq!(buffer.interaction_targets[row], chair.index_u32());
            assert_eq!(buffer.facings[row], 2, "seated facing the desk along -x");
            assert_eq!(buffer.seated_furniture[row], chair.index_u32());
            assert_eq!(buffer.seated_places[row], 0);
            assert_eq!(buffer.seated_whole[row], 0);
            assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
            assert_eq!(
                crate::need_interactions::seat_rate(sim.world(), person),
                0.,
                "seated desk work is presentation only and pays no chair Comfort"
            );
            assert!(sim.load_current_v5_view(sim.current_v5_view()).is_ok());
            return;
        }
    }
    panic!("Worker did not sit within the bounded route");
}

fn shipped_model(sim: &mut Sim, id: &str) -> bevy_ecs::entity::Entity {
    let pack = sim.world().resource::<Content>().0;
    let found: Vec<_> = sim
        .world_mut()
        .query::<(bevy_ecs::entity::Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .filter(|(_, object)| pack.object(object.0).id == id)
        .map(|(entity, _)| entity)
        .collect();
    assert_eq!(found.len(), 1, "{id}");
    found[0]
}

fn menu_row(sim: &Sim, object: bevy_ecs::entity::Entity, action: &str) -> u32 {
    let pack = sim.world().resource::<Content>().0;
    let definition = pack.object(
        sim.world()
            .get::<terri_core::SmartObject>(object)
            .unwrap()
            .0,
    );
    definition
        .interactions
        .iter()
        .position(|row| row.id == action)
        .unwrap_or_else(|| panic!("{action} is not on {}", definition.id)) as u32
}

/// Issue 371. The shipped chair faces the desk, so its front approach is
/// the desk. The west tile is bedroom floor behind the study wall. Sit
/// from the object menu uses an open side in the study.
#[test]
fn sit_on_the_shipped_study_desk_chair_uses_a_study_side() {
    let mut sim = Sim::new_from_shipped_lot();
    let chair = shipped_model(&mut sim, "desk_chair");
    let at = *sim.world().get::<Position>(chair).unwrap();
    let facing = sim
        .world()
        .get::<terri_core::ObjectFacing>(chair)
        .unwrap()
        .0;
    assert_eq!((at.x, at.y, facing), (6., 7., Facing::NorthWest));
    let definition = sim
        .world()
        .resource::<Content>()
        .0
        .object(sim.world().get::<terri_core::SmartObject>(chair).unwrap().0);
    let sit = menu_row(&sim, chair, "sit");
    assert_eq!(definition.interactions[sit as usize].label, "Sit");
    let origin = (at.x as i32, at.y as i32);
    let tiles: Vec<(i32, i32)> = definition
        .seat_approaches_at(0, facing)
        .unwrap()
        .into_iter()
        .map(|(x, y)| (origin.0 + x, origin.1 + y))
        .collect();
    assert_eq!(tiles, vec![(6, 6), (7, 7), (5, 7), (6, 8)]);
    let legal: Vec<(i32, i32)> = {
        let grid = sim.world().resource::<terri_core::TileGrid>();
        assert!(grid.is_walkable(8, 8));
        tiles
            .iter()
            .copied()
            .filter(|&tile| super::legal_contact(grid, definition, facing, origin, Some(0), tile))
            .collect()
    };
    assert_eq!(
        legal,
        vec![(7, 7), (6, 8)],
        "the desk and the bedroom wall are not ways to sit"
    );
    let person = sim.spawn_agent(Position { x: 8., y: 8. }, 100.);
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::UseObjectFirst {
            agent: person.index_u32(),
            object: chair.index_u32(),
            interaction: sit,
        });
    sim.tick();
    let failed: Vec<_> = sim
        .action_events_since(0)
        .events
        .iter()
        .filter(|event| event.phase == "failed")
        .map(|event| event.reason.clone())
        .collect();
    assert!(
        failed.is_empty(),
        "Sit from the object menu failed: {failed:?}"
    );
    let endpoint = sim
        .world()
        .get::<Path>(person)
        .and_then(|path| path.steps.last().copied())
        .expect("Sit has a route");
    assert!(
        legal.contains(&endpoint),
        "Sit walked to {endpoint:?}, not an open study side {legal:?}"
    );
    for _ in 0..80 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() && sim.world().get::<Path>(person).is_none()
        {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(
                buffer.activities[row],
                crate::render_buffer::activity::SITTING
            );
            assert_eq!(
                buffer.visual_actions[row],
                crate::render_buffer::visual_action::SIT
            );
            assert_eq!(buffer.interaction_targets[row], chair.index_u32());
            assert_eq!(buffer.seated_furniture[row], chair.index_u32());
            let claim = sim
                .world()
                .get::<super::PhysicalClaim>(person)
                .expect("Sit holds the chair");
            assert_eq!(claim.furniture, chair);
            assert_eq!(claim.seat, "seat");
            assert!(!claim.all);
            return;
        }
    }
    panic!("Sit did not reach the study desk chair");
}

/// Read a book plans through the same seat approaches as Sit, so on the
/// shipped study desk chair it too walks to a free study tile beside or
/// behind the chair and reads seated there.
#[test]
fn read_a_book_on_the_shipped_study_desk_chair_uses_a_study_side() {
    use terri_core::command::BookCommand;
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(terri_core::Funds::from_dollars(1000));
    let pack = sim.world().resource::<Content>().0;
    let chair = shipped_model(&mut sim, "desk_chair");
    let definition =
        pack.object(sim.world().get::<terri_core::SmartObject>(chair).unwrap().0);
    assert_eq!(
        definition.metadata.as_ref().map(|m| m.type_id.as_str()),
        Some("office_chair")
    );
    let read = menu_row(&sim, chair, "read");
    assert_eq!(definition.interactions[read as usize].label, "Read a book");
    assert!(definition.interactions[read as usize].book_reading);
    let shelf = sim
        .world_mut()
        .query::<(bevy_ecs::entity::Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .find(|(_, object)| pack.object(object.0).shelf_capacity > 0)
        .map(|(entity, _)| entity)
        .expect("the shipped lot has a bookcase");
    let title = pack.books[0].id.clone();
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::Book(BookCommand::Purchase {
            title: title.clone(),
            shelf: Some(shelf.index_u32()),
        }));
    sim.flush_commands();
    let results = sim.take_book_results();
    assert!(
        results.last().is_some_and(|r| r.refusal.is_none()),
        "the purchase succeeds: {results:?}"
    );
    let person = sim.spawn_agent(Position { x: 8., y: 8. }, 100.);
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::Book(BookCommand::Read {
            agent: person.index_u32(),
            object: chair.index_u32(),
            action: definition.interactions[read as usize].id.clone(),
            title,
            front: false,
        }));
    let legal = [(7, 7), (6, 8)];
    for _ in 0..600 {
        sim.tick();
        let Some(journey) = sim.world().get::<crate::reading::ReadingJourney>(person) else {
            continue;
        };
        if journey.stage != terri_core::save_v6::ReadingStage::Read
            || sim.world().get::<Path>(person).is_some()
        {
            continue;
        }
        assert_eq!(
            journey.seat.as_ref().map(|(seat, _)| *seat),
            Some(chair),
            "the reader sits on the study desk chair"
        );
        assert!(
            legal.contains(&journey.destination),
            "Read a book walked to {:?}, not a free study tile {legal:?}",
            journey.destination
        );
        let claim = sim
            .world()
            .get::<super::PhysicalClaim>(person)
            .expect("reading holds the chair");
        assert_eq!(claim.furniture, chair);
        assert_eq!(claim.seat, "seat");
        sim.sync_render_buffer();
        let buffer = sim.render_buffer();
        let row = buffer
            .ids
            .iter()
            .position(|id| *id == person.index_u32())
            .unwrap();
        assert_eq!(buffer.seated_furniture[row], chair.index_u32());
        return;
    }
    panic!(
        "Read a book never started on the study desk chair: {:?}",
        sim.world()
            .get::<crate::reading::ReadingJourney>(person)
            .map(|journey| journey.stage)
    );
}

/// Desk work seats on the same shipped chair from a free side, which is
/// not the declared front. Adding Sit approaches must not change that.
#[test]
fn desk_work_still_seats_on_the_shipped_study_chair() {
    let mut sim = Sim::new_from_shipped_lot();
    let desk = shipped_model(&mut sim, "desk");
    let chair = shipped_model(&mut sim, "desk_chair");
    let work = menu_row(&sim, desk, "attend_correspondence");
    assert!(sim
        .world()
        .resource::<terri_core::TileGrid>()
        .is_walkable(8, 8));
    let person = sim.spawn_agent(Position { x: 8., y: 8. }, 100.);
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::UseObjectFirst {
            agent: person.index_u32(),
            object: desk.index_u32(),
            interaction: work,
        });
    for _ in 0..160 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            let lease = super::claim(sim.world(), person.index_u32())
                .cloned()
                .expect("desk work leases the shipped chair");
            assert_eq!(lease.chair, Some(chair.index_u32()));
            assert_eq!(lease.station, desk.index_u32());
            assert!(
                [(7, 7), (6, 8)].contains(&lease.endpoint),
                "entered from an open study side: {:?}",
                lease.endpoint
            );
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(
                buffer.activities[row],
                crate::render_buffer::activity::CORRESPONDENCE
            );
            assert_eq!(
                buffer.visual_actions[row],
                crate::render_buffer::visual_action::SIT
            );
            assert_eq!(buffer.interaction_targets[row], chair.index_u32());
            assert_eq!(buffer.seated_furniture[row], chair.index_u32());
            return;
        }
    }
    panic!("Desk work did not sit on the shipped study chair");
}

#[test]
fn desk_work_scores_no_chair_comfort_when_choosing() {
    let pack = terri_data::pack();
    let desk = pack.object(pack.find("desk").unwrap());
    let work = desk
        .interactions
        .iter()
        .find(|a| a.id == "attend_correspondence")
        .unwrap();
    let needs = terri_core::Needs::all_at(0.);
    let scored = crate::need_interactions::benefits(pack, work, &needs, false, 0.6, false);
    assert!(
        !scored.iter().any(
            |&(need, delta)| need as usize == terri_core::NeedId::Comfort.index() && delta > 0.
        ),
        "seated desk work is presentation only: {scored:?}"
    );
}

#[test]
fn desk_work_ignores_a_facing_chair_that_does_not_touch_the_desk() {
    // A chair three tiles in front of the desk faces it inside the cone but
    // does not stand against it, so the worker takes the ordinary route.
    let (mut sim, person, device, _chair) = fixture_with_device(
        "desk",
        Position { x: 2., y: 3. },
        Position { x: 6., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "desk_chair",
    );
    for _ in 0..160 {
        sim.tick();
        assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(
                buffer.visual_actions[row],
                crate::render_buffer::visual_action::NONE
            );
            assert_eq!(buffer.seated_furniture[row], u32::MAX);
            assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
            return;
        }
    }
    panic!("Worker did not reach the desk within the bounded route");
}

#[test]
fn autonomous_desk_work_without_a_chair_still_stands_at_the_desk() {
    // The chair faces away, so no seat qualifies; autonomy must still reach
    // the desk by its ordinary perimeter route rather than skipping it.
    let (mut sim, person, device, _chair) = fixture_with_device(
        "desk",
        Position { x: 2., y: 3. },
        Position { x: 3., y: 3. },
        Facing::SouthEast,
        Facing::NorthEast,
        "desk_chair",
    );
    sim.world_mut().entity_mut(person).remove::<IntentQueue>();
    sim.world_mut()
        .get_mut::<terri_core::Needs>(person)
        .unwrap()
        .set(terri_core::NeedId::Fun, 0.);
    for _ in 0..30 {
        sim.tick();
        if sim
            .world()
            .get::<Target>(person)
            .is_some_and(|t| t.object == device)
        {
            assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
            return;
        }
    }
    panic!("Autonomy never chose the chairless desk");
}

#[test]
fn desk_work_without_a_facing_chair_stands_at_the_desk_as_before() {
    // The chair faces away from the desk, so no seat qualifies and the worker
    // takes the ordinary perimeter route without a lease or a viewing spot.
    let (mut sim, person, device, _chair) = fixture_with_device(
        "desk",
        Position { x: 2., y: 3. },
        Position { x: 3., y: 3. },
        Facing::SouthEast,
        Facing::NorthEast,
        "desk_chair",
    );
    for _ in 0..120 {
        sim.tick();
        assert!(
            crate::seating::claim(sim.world(), person.index_u32()).is_none(),
            "standing work holds no seat lease"
        );
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(
                buffer.activities[row],
                crate::render_buffer::activity::CORRESPONDENCE
            );
            assert_eq!(
                buffer.visual_actions[row],
                crate::render_buffer::visual_action::NONE
            );
            assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
            return;
        }
    }
    panic!("Worker did not reach the desk within the bounded route");
}

#[test]
fn autonomous_media_choice_uses_the_same_physical_seat_route() {
    let (mut sim, person, device, _) = fixture();
    sim.world_mut().entity_mut(person).remove::<IntentQueue>();
    sim.world_mut()
        .get_mut::<terri_core::Needs>(person)
        .unwrap()
        .set(terri_core::NeedId::Fun, 0.);
    sim.tick();
    assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
    assert_eq!(
        sim.world().get::<Path>(person).unwrap().steps.last(),
        Some(&(4, 3))
    );
}

#[test]
fn a_viewing_seat_does_not_require_reaching_the_device_perimeter() {
    for directed in [false, true] {
        let (mut sim, person, device, _) = fixture();
        for (x, y) in [(1, 3), (2, 2), (2, 4), (3, 3)] {
            sim.world_mut()
                .resource_mut::<terri_core::TileGrid>()
                .set_blocked(x, y, true);
        }
        if !directed {
            sim.world_mut().entity_mut(person).remove::<IntentQueue>();
            sim.world_mut()
                .get_mut::<terri_core::Needs>(person)
                .unwrap()
                .set(terri_core::NeedId::Fun, 0.);
        }
        sim.tick();
        assert_eq!(
            sim.world().get::<Target>(person).map(|t| t.object),
            Some(device),
            "directed={directed}"
        );
        assert_eq!(
            sim.world().get::<Path>(person).unwrap().steps.last(),
            Some(&(4, 3))
        );
    }
}

#[test]
fn cancellation_releases_media_seat_without_advancing_the_clock() {
    let (mut sim, person, _, chair) = fixture();
    sim.tick();
    let tick = sim.world().resource::<terri_core::SimClock>().tick;
    assert!(crate::seating::object_in_use(
        sim.world(),
        chair.index_u32()
    ));
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(terri_core::SimCommand::CancelIntents {
            agent: person.index_u32(),
        });
    sim.flush_commands();
    assert_eq!(sim.world().resource::<terri_core::SimClock>().tick, tick);
    assert!(!crate::seating::object_in_use(
        sim.world(),
        chair.index_u32()
    ));
    assert!(sim.world().get::<Target>(person).is_none());
    assert!(sim.load_current_v5_view(sim.current_v5_view()).is_ok());
}

#[test]
fn an_invalidated_viewing_seat_replans_to_another_available_seat() {
    let (mut sim, person, device, chair) = fixture();
    let pack = sim.world().resource::<Content>().0;
    let other = sim.spawn_object(Position { x: 6., y: 4. }, pack.find("armchair").unwrap());
    crate::apply_object_placement(
        sim.world_mut(),
        other,
        pack.object(pack.find("armchair").unwrap()),
        Position { x: 6., y: 4. },
        Facing::SouthWest,
    );
    sim.tick();
    assert_eq!(
        crate::seating::claim(sim.world(), person.index_u32())
            .unwrap()
            .chair,
        Some(chair.index_u32())
    );
    sim.world_mut()
        .resource_mut::<terri_core::TileGrid>()
        .set_edge_blocked((4, 3), (5, 3), true);
    sim.tick();
    assert_eq!(
        crate::seating::claim(sim.world(), person.index_u32())
            .unwrap()
            .chair,
        Some(other.index_u32())
    );
    assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
    assert_eq!(
        sim.world().get::<Path>(person).unwrap().steps.last(),
        Some(&(5, 4))
    );
    assert!(sim.load_current_v5_view(sim.current_v5_view()).is_ok());
}

#[test]
fn media_seat_restores_during_travel_and_active_use() {
    let (mut sim, person, _, _) = fixture();
    let mut active = false;
    for tick in 0..120 {
        sim.tick();
        if tick == 0 || sim.world().get::<Eating>(person).is_some() {
            let snapshot = sim.current_v10_view();
            let hash = sim.world_hash();
            assert!(
                sim.load_current_v10_view(snapshot.clone()).is_ok(),
                "Exact media claims must restore at tick {tick}"
            );
            assert_eq!(sim.current_v10_view(), snapshot);
            assert_eq!(sim.world_hash(), hash);
            if tick > 0 {
                active = true;
                break;
            }
        }
    }
    assert!(
        active,
        "The round-trip must include actual use, not only its path"
    );
}

#[test]
fn seated_viewer_projects_chair_contact_with_television_activity() {
    let (mut sim, person, device, chair) = fixture();
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(buffer.activities[row], 14);
            assert_eq!(buffer.visual_actions[row], 8);
            assert_eq!(buffer.interaction_targets[row], chair.index_u32());
            assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
            return;
        }
    }
    panic!("Viewer did not arrive within the bounded route");
}

#[test]
fn suspended_meal_cleanup_does_not_release_the_current_media_seat() {
    let (mut sim, person, device, chair) = fixture();
    let pack = sim.world().resource::<Content>().0;
    let chain = pack
        .chains
        .iter()
        .position(|c| c.id == "cook_dinner")
        .unwrap() as u32;
    sim.world_mut().entity_mut(person).insert((
        Target {
            object: device,
            interaction: 0,
        },
        terri_core::ChainState {
            step: 5,
            ..terri_core::ChainState::begin(chain)
        },
    ));
    let lease = terri_core::save::SavedDiner {
        person: person.index_u32(),
        station: device.index_u32(),
        chair: Some(chair.index_u32()),
        setting: None,
        endpoint: (4, 3),
        obstructing: vec![],
    };
    sim.world_mut()
        .insert_resource(terri_core::save::SavedDining {
            diners: vec![lease.clone()],
            ..Default::default()
        });
    crate::domestic::suspend_cleanup(sim.world_mut(), person);
    crate::dining::maintain(sim.world_mut());
    assert_eq!(
        sim.world()
            .resource::<terri_core::save::SavedDining>()
            .diners,
        vec![lease],
        "A suspended meal must not own the live television seat"
    );
    assert!(
        crate::dining::claim(sim.world(), person.index_u32()).is_none(),
        "Media ownership must not justify a meal station"
    );
}

#[test]
fn standing_media_routes_restore_away_from_the_device_perimeter() {
    let pack = terri_data::pack();
    let mut lot = pack.lot.clone();
    lot.walls.clear();
    lot.wall_edges.clear();
    let placement = |kind: &str, x, y| {
        let object = pack.find(kind).unwrap();
        let definition = pack.object(object);
        let facing = Facing::SouthEast;
        terri_data::CompiledPlacement {
            object,
            x,
            y,
            facing,
            sprite: definition.facing_sprites.get(facing).unwrap(),
            action_sockets: definition.sockets_at(x, y, facing),
            foreground_sprite: definition.facing_foreground_sprites.get(facing),
        }
    };
    lot.placements = vec![
        placement("television", 2., 3.),
        placement("armchair", 5., 3.),
    ];
    lot.placements.extend(
        [
            (1., 2.),
            (1., 3.),
            (1., 4.),
            (2., 2.),
            (2., 4.),
            (3., 2.),
            (3., 3.),
            (3., 4.),
        ]
        .into_iter()
        .map(|(x, y)| placement("trashcan", x, y)),
    );
    let mut sim = Sim::new_from_lot(&lot, &pack.objects);
    sim.world_mut()
        .insert_resource(terri_core::layout::SavedLayout::EdgeWallsV1 { edges: vec![] });
    let device = sim
        .world_mut()
        .query::<(bevy_ecs::entity::Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| o.0 == pack.find("television").unwrap())
        .unwrap()
        .0;
    let person = crate::household::spawn_member(
        sim.world_mut(),
        &pack.personalities,
        &pack.traits,
        crate::household::Member {
            name: "Viewer".into(),
            personality: 0,
            position: Position { x: 0., y: 3. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut()
        .entity_mut(person)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: device,
            interaction: 0,
        }]));
    for tick in 0..120 {
        sim.tick();
        if tick == 0 || sim.world().get::<Eating>(person).is_some() {
            assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
            let endpoint = sim
                .world()
                .get::<Path>(person)
                .and_then(|p| p.steps.last().copied())
                .unwrap_or_else(|| {
                    let p = sim.world().get::<Position>(person).unwrap();
                    (p.x.round() as i32, p.y.round() as i32)
                });
            assert!(
                endpoint.0 >= 4,
                "The test must exercise non-perimeter contact"
            );
            assert!(crate::media::valid_standing_contact(
                sim.world(),
                person.index_u32(),
                device.index_u32(),
                endpoint
            ));
            let saved = sim.current_v5_view();
            assert!(
                sim.load_current_v5_view(saved.clone()).is_ok(),
                "standing tick {tick}"
            );
            assert_eq!(sim.current_v5_view(), saved);
            if tick > 0 {
                return;
            }
        }
    }
    panic!("Standing viewer never arrived");
}

#[test]
fn an_invalid_current_endpoint_releases_the_media_commitment() {
    let (mut sim, person, _, chair) = fixture();
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            let endpoint = crate::seating::claim(sim.world(), person.index_u32())
                .unwrap()
                .endpoint;
            sim.world_mut()
                .resource_mut::<terri_core::TileGrid>()
                .set_blocked(endpoint.0 as usize, endpoint.1 as usize, true);
            crate::media::maintain(sim.world_mut());
            assert!(sim.world().get::<Target>(person).is_none());
            assert!(sim.world().get::<Eating>(person).is_none());
            assert!(!crate::seating::object_in_use(
                sim.world(),
                chair.index_u32()
            ));
            return;
        }
    }
    panic!("Viewer never arrived");
}

#[test]
fn media_lease_cannot_share_a_chair_with_an_ordinary_sitter() {
    let (mut sim, person, _, chair) = fixture();
    sim.tick();
    let other = crate::household::spawn_member(
        sim.world_mut(),
        &terri_data::pack().personalities,
        &terri_data::pack().traits,
        crate::household::Member {
            name: "Sitter".into(),
            personality: 0,
            position: Position { x: 4., y: 3. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut().entity_mut(other).insert(Target {
        object: chair,
        interaction: 0,
    });
    let lease = crate::seating::claim(sim.world(), person.index_u32()).unwrap();
    assert!(!crate::media::valid_lease(sim.world(), lease));
    let snapshot = sim.current_v5_view();
    let hash = sim.world_hash();
    assert!(sim.load_current_v5_view(snapshot.clone()).is_err());
    assert_eq!(sim.current_v5_view(), snapshot);
    assert_eq!(sim.world_hash(), hash);
}

#[test]
fn privacy_substitution_routes_directly_to_the_media_seat() {
    let (mut sim, person, device, chair) = fixture();
    sim.world_mut().entity_mut(person).remove::<IntentQueue>();
    sim.world_mut()
        .get_mut::<terri_core::Needs>(person)
        .unwrap()
        .set(terri_core::NeedId::Fun, 0.);
    let mut safe = sim.world().resource::<terri_core::TileGrid>().clone();
    for (x, y) in [(1, 3), (2, 2), (2, 4), (3, 3)] {
        safe.set_blocked(x, y, true);
    }
    assert!(crate::privacy::substitute(
        sim.world_mut(),
        person,
        terri_core::NeedId::Fun.index() as u8,
        &safe,
        false
    ));
    assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
    assert_eq!(
        sim.world().get::<Path>(person).unwrap().steps.last(),
        Some(&(4, 3))
    );
    assert_eq!(
        crate::seating::claim(sim.world(), person.index_u32())
            .unwrap()
            .chair,
        Some(chair.index_u32())
    );
}

#[test]
fn privacy_substitution_still_offers_a_chairless_desk_standing() {
    // The chair faces away, so desk work has no seat plan. Substitution must
    // still route to the desk by its ordinary perimeter, as before seating.
    let (mut sim, person, device, _chair) = fixture_with_device(
        "desk",
        Position { x: 2., y: 3. },
        Position { x: 3., y: 3. },
        Facing::SouthEast,
        Facing::NorthEast,
        "desk_chair",
    );
    sim.world_mut().entity_mut(person).remove::<IntentQueue>();
    sim.world_mut()
        .get_mut::<terri_core::Needs>(person)
        .unwrap()
        .set(terri_core::NeedId::Fun, 0.);
    let safe = sim.world().resource::<terri_core::TileGrid>().clone();
    assert!(crate::privacy::substitute(
        sim.world_mut(),
        person,
        terri_core::NeedId::Fun.index() as u8,
        &safe,
        false
    ));
    assert_eq!(sim.world().get::<Target>(person).unwrap().object, device);
    assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
}

#[test]
fn media_seats_refuse_move_rotation_and_sale_during_travel_and_use() {
    let pack = terri_data::pack();
    let mut lot = pack.lot.clone();
    lot.walls.clear();
    lot.wall_edges.clear();
    lot.placements = [
        ("television", 2., 3., Facing::SouthEast),
        ("armchair", 5., 3., Facing::SouthWest),
    ]
    .into_iter()
    .map(|(kind, x, y, facing)| {
        let object = pack.find(kind).unwrap();
        let def = pack.object(object);
        terri_data::CompiledPlacement {
            object,
            x,
            y,
            facing,
            sprite: def.facing_sprites.get(facing).unwrap(),
            action_sockets: def.sockets_at(x, y, facing),
            foreground_sprite: def.facing_foreground_sprites.get(facing),
        }
    })
    .collect();
    let mut sim = Sim::new_from_lot(&lot, &pack.objects);
    let objects: Vec<_> = sim
        .world_mut()
        .query::<(bevy_ecs::entity::Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .map(|(e, o)| (e, o.0))
        .collect();
    let device = objects
        .iter()
        .find(|(_, o)| *o == pack.find("television").unwrap())
        .unwrap()
        .0;
    let chair = objects
        .iter()
        .find(|(_, o)| *o == pack.find("armchair").unwrap())
        .unwrap()
        .0;
    let person = crate::household::spawn_member(
        sim.world_mut(),
        &pack.personalities,
        &pack.traits,
        crate::household::Member {
            name: "Viewer".into(),
            personality: 0,
            position: Position { x: 0., y: 3. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    assert!(crate::placement::validate_placement(
        sim.world(),
        chair.index_u32(),
        (6, 3),
        Facing::SouthWest
    )
    .is_ok());
    assert!(crate::placement::sale::validate_sale(sim.world(), chair.index_u32()).is_ok());
    sim.world_mut()
        .entity_mut(person)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: device,
            interaction: 0,
        }]));
    for tick in 0..120 {
        sim.tick();
        if tick == 0 || sim.world().get::<Eating>(person).is_some() {
            let position = *sim.world().get::<Position>(chair).unwrap();
            for (origin, facing) in [
                ((6, 3), Facing::SouthWest),
                ((position.x as u32, position.y as u32), Facing::NorthWest),
            ] {
                let result = crate::placement::validate_placement(
                    sim.world(),
                    chair.index_u32(),
                    origin,
                    facing,
                );
                assert!(
                    matches!(result, Err(crate::placement::PlacementRefusal::InUse)),
                    "{result:?}"
                );
            }
            assert!(matches!(
                crate::placement::sale::validate_sale(sim.world(), chair.index_u32()),
                Err(crate::placement::PlacementRefusal::InUse)
            ));
            if tick > 0 {
                return;
            }
        }
    }
    panic!("Viewer never arrived");
}

#[test]
fn a_standing_viewer_takes_a_seat_when_it_becomes_available() {
    let (mut sim, person, _, chair) = fixture();
    sim.world_mut()
        .entity_mut(chair)
        .insert(terri_core::ObjectFacing(Facing::SouthEast));
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
            sim.world_mut()
                .entity_mut(chair)
                .insert(terri_core::ObjectFacing(Facing::SouthWest));
            crate::media::maintain(sim.world_mut());
            assert_eq!(
                crate::seating::claim(sim.world(), person.index_u32())
                    .unwrap()
                    .chair,
                Some(chair.index_u32())
            );
            assert!(sim.world().get::<Eating>(person).is_none());
            assert!(sim.world().get::<Path>(person).is_some());
            return;
        }
    }
    panic!("Standing viewer never arrived");
}

#[test]
fn exact_release_does_not_remove_a_replacement_media_lease() {
    let (mut sim, person, device, _) = fixture();
    sim.tick();
    let pack = sim.world().resource::<Content>().0;
    let radio = sim.spawn_object(Position { x: 2., y: 4. }, pack.find("radio").unwrap());
    let previous = *sim.world().get::<Target>(person).unwrap();
    sim.world_mut().entity_mut(person).insert(Target {
        object: radio,
        interaction: 0,
    });
    sim.world_mut()
        .resource_mut::<terri_core::save::SavedDining>()
        .diners[0]
        .station = radio.index_u32();
    crate::reservations::release_now(sim.world_mut(), person, previous);
    assert_eq!(
        crate::seating::claim(sim.world(), person.index_u32())
            .unwrap()
            .station,
        radio.index_u32()
    );
    assert_eq!(sim.world().get::<Target>(person).unwrap().object, radio);
    assert_ne!(radio, device);
}

#[test]
fn exact_release_removes_the_live_media_lease_before_any_maintenance() {
    let (mut sim, person, _, _) = fixture();
    sim.tick();
    let expected = *sim.world().get::<Target>(person).unwrap();
    assert!(crate::seating::claim(sim.world(), person.index_u32()).is_some());
    crate::seating::release_exact(sim.world_mut(), person, expected);
    assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
    assert_eq!(sim.world().get::<Target>(person), Some(&expected));
}

#[test]
fn media_completion_releases_its_secondary_chair() {
    let (mut sim, person, _, chair) = fixture();
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            sim.world_mut()
                .get_mut::<Eating>(person)
                .unwrap()
                .remaining_ticks = 1;
            sim.tick();
            assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
            assert!(!crate::seating::object_in_use(
                sim.world(),
                chair.index_u32()
            ));
            return;
        }
    }
    panic!("Viewer never arrived");
}

#[test]
fn ordinary_ottoman_sitting_uses_the_fitted_body_without_a_media_lease() {
    let (mut sim, person, _, chair) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::SouthEast,
        "sofa",
    );
    sim.world_mut()
        .entity_mut(person)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: chair,
            interaction: 0,
        }]));
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == person.index_u32())
                .unwrap();
            assert_eq!(buffer.visual_actions[row], 8);
            assert_eq!(buffer.interaction_targets[row], chair.index_u32());
            assert_eq!(
                buffer.activities[row],
                crate::render_buffer::activity::SITTING
            );
            assert!(crate::seating::claim(sim.world(), person.index_u32()).is_none());
            assert!(sim.load_current_v5_view(sim.current_v5_view()).is_ok());
            return;
        }
    }
    panic!("Sitter never arrived");
}

#[test]
fn explicit_ottoman_visual_keeps_its_authored_socket_instead_of_the_neutral_fallback() {
    let shipped = terri_data::pack();
    let mut pack = shipped.clone();
    let sofa = pack.find("sofa").unwrap();
    let armchair = pack.find("armchair").unwrap();
    pack.objects[sofa.0 as usize].interactions[0].visual =
        pack.object(armchair).interactions[0].visual;
    let pack = Box::leak(Box::new(pack));
    let mut sim = Sim::new_with_lot(16, 16);
    sim.world_mut().insert_resource(Content(pack));
    let chair = sim.spawn_object(Position { x: 5., y: 3. }, sofa);
    sim.world_mut()
        .entity_mut(chair)
        .insert(crate::ResolvedActionSockets(vec![
            terri_data::CompiledPlacementSocket {
                x: 7.25,
                y: 8.5,
                facing: terri_data::CompiledSocketFacing::NegativeX,
            },
        ]));
    let person = sim
        .world_mut()
        .spawn((
            terri_core::Agent,
            Position { x: 4., y: 3. },
            Target {
                object: chair,
                interaction: 0,
            },
            Eating {
                object: sofa,
                interaction: 0,
                remaining_ticks: 20,
            },
        ))
        .id();
    assert!(crate::seating::ordinary_projection(sim.world(), person).is_none());
    sim.sync_render_buffer();
    let b = sim.render_buffer();
    let row = b
        .ids
        .iter()
        .position(|id| *id == person.index_u32())
        .unwrap();
    assert_eq!(&b.positions[row * 2..row * 2 + 2], &[7.25, 8.5]);
    assert_eq!(b.facings[row], 2);
    assert_eq!(b.visual_actions[row], 8);
}

fn sitter(
    sim: &mut Sim,
    chair: bevy_ecs::entity::Entity,
    interaction: u32,
) -> bevy_ecs::entity::Entity {
    let pack = sim.world().resource::<Content>().0;
    let person = crate::household::spawn_member(
        sim.world_mut(),
        &pack.personalities,
        &pack.traits,
        crate::household::Member {
            name: "Sitter".into(),
            personality: 0,
            position: Position { x: 0., y: 0. },
            needs: [100.; 7],
            hobbies: vec![],
            traits: &[],
            career: None,
            instinct: Some(50),
        },
    );
    sim.world_mut()
        .entity_mut(person)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: chair,
            interaction,
        }]));
    person
}

#[test]
fn physical_sofa_admits_three_travelling_sitters_and_refuses_fourth() {
    let mut sim = Sim::new_with_lot(16, 16);
    let pack = sim.world().resource::<Content>().0;
    let definition = pack.find("long_sofa").unwrap();
    let sit = pack
        .object(definition)
        .interactions
        .iter()
        .position(|a| a.id == "sit")
        .expect("Sofa has a Sit action") as u32;
    let chair = sim.spawn_object(Position { x: 5., y: 5. }, definition);
    let people: Vec<_> = (0..4).map(|_| sitter(&mut sim, chair, sit)).collect();
    sim.tick();
    assert_eq!(
        people
            .iter()
            .filter(|p| sim
                .world()
                .get::<Target>(**p)
                .is_some_and(|t| t.object == chair))
            .count(),
        3
    );
    assert!(people[..3]
        .iter()
        .all(|p| sim.world().get::<Path>(*p).is_some()));
    let saved = sim.current_v6_view();
    assert!(sim.load_current_v6_view(saved.clone()).is_ok());
    assert_eq!(sim.current_v6_view(), saved);
}

/// The autonomy pass must record each seat as it is claimed, so Sims choosing
/// in one pass take distinct seats and the one left over waits. Only Sit
/// advertises here and every draw is decisive, so the count measures seat
/// admission rather than which sofa action scores highest.
#[test]
fn autonomous_sitters_take_one_seat_each_and_the_extra_sitter_waits() {
    let mut sim = Sim::new_with_lot(16, 16);
    let mut pack = sim.world().resource::<Content>().0.clone();
    pack.tuning.choice_temperature = 0.0001;
    pack.tuning.choice_comfort_temperature = 0.0001;
    pack.tuning.choice_exploration = 1e-8;
    pack.tuning.choice_comfort_exploration = 1e-8;
    let definition = pack.find("long_sofa").unwrap();
    for action in &mut pack.objects[definition.0 as usize].interactions {
        if action.id != "sit" {
            action.advertises.clear();
        }
    }
    let pack: &'static terri_data::ContentPack = Box::leak(Box::new(pack));
    sim.world_mut().insert_resource(Content(pack));
    let seats = pack.object(definition).seats.len();
    assert!(seats >= 2, "the long sofa must have several seats to share");
    let sofa = sim.spawn_object(Position { x: 5., y: 5. }, definition);
    let people: Vec<_> = (0..=seats)
        .map(|_| {
            let person = crate::household::spawn_member(
                sim.world_mut(),
                &pack.personalities,
                &pack.traits,
                crate::household::Member {
                    name: "Sitter".into(),
                    personality: 0,
                    position: Position { x: 0., y: 0. },
                    needs: [100.; 7],
                    hobbies: vec![],
                    traits: &[],
                    career: None,
                    instinct: Some(50),
                },
            );
            sim.world_mut()
                .get_mut::<terri_core::Needs>(person)
                .unwrap()
                .set(terri_core::NeedId::Comfort, 0.);
            person
        })
        .collect();
    sim.tick();
    let (seated, refused): (Vec<_>, Vec<_>) = people.into_iter().partition(|person| {
        sim.world()
            .get::<Target>(*person)
            .is_some_and(|target| target.object == sofa)
    });
    assert_eq!(
        seated.len(),
        seats,
        "All want the sofa; autonomy must admit one sitter per seat"
    );
    let mut claimed: Vec<_> = seated
        .iter()
        .map(|person| {
            let claim = sim
                .world()
                .get::<super::PhysicalClaim>(*person)
                .expect("an admitted sitter holds a physical seat");
            assert!(!claim.all, "Sit claims one seat, not the whole sofa");
            claim.seat.clone()
        })
        .collect();
    claimed.sort();
    claimed.dedup();
    assert_eq!(
        claimed.len(),
        seats,
        "Each sitter must hold a different seat"
    );
    assert_eq!(refused.len(), 1);
    assert!(
        sim.world().get::<terri_core::Blocked>(refused[0]).is_some()
            && sim.world().get::<Target>(refused[0]).is_none(),
        "The extra sitter must wait rather than act"
    );
    let waiting = sim
        .world()
        .get::<crate::waiting::WaitingNeeds>(refused[0])
        .expect("The extra sitter must record what it waits for");
    assert_eq!(
        waiting.1, sofa,
        "The extra sitter must wait for the full sofa"
    );
    assert_ne!(
        waiting.0 & (1 << terri_core::NeedId::Comfort.index()),
        0,
        "The extra sitter must wait for the sofa's Comfort, which only Sit offers here"
    );
}

#[test]
fn physical_sit_is_available_on_each_seating_type() {
    let pack = terri_data::pack();
    for model in [
        "armchair",
        "reading_chair",
        "chair",
        "desk_chair",
        "sofa",
        "long_sofa",
    ] {
        assert!(
            pack.object(pack.find(model).unwrap())
                .interactions
                .iter()
                .any(|a| a.label == "Sit" && a.seat_use == terri_data::SeatUse::One),
            "{model}"
        );
    }
}

#[test]
fn physical_sofa_recline_blocks_all_places_and_sitting_blocks_recline() {
    for recline_first in [false, true] {
        let mut sim = Sim::new_with_lot(16, 16);
        let pack = sim.world().resource::<Content>().0;
        let def = pack.find("long_sofa").unwrap();
        let sit = pack
            .object(def)
            .interactions
            .iter()
            .position(|a| a.id == "sit")
            .expect("Sit") as u32;
        let recline = pack
            .object(def)
            .interactions
            .iter()
            .position(|a| a.id == "stretch_out")
            .unwrap() as u32;
        let sofa = sim.spawn_object(Position { x: 5., y: 5. }, def);
        let first = sitter(&mut sim, sofa, if recline_first { recline } else { sit });
        let second = sitter(&mut sim, sofa, if recline_first { sit } else { recline });
        sim.tick();
        assert!(sim.world().get::<Target>(first).is_some());
        assert!(sim.world().get::<Target>(second).is_none());
    }
}

#[test]
fn physical_sitting_round_trips_and_a_missing_claim_rolls_back() {
    let mut sim = Sim::new_with_lot(16, 16);
    let pack = sim.world().resource::<Content>().0;
    let chair = sim.spawn_object(Position { x: 5., y: 5. }, pack.find("armchair").unwrap());
    let person = sitter(&mut sim, chair, 0);
    sim.tick();
    let good = sim.current_v6_view();
    assert!(sim.load_current_v6_view(good.clone()).is_ok());
    assert!(sim.world().get::<Path>(person).is_some());
    assert_eq!(sim.current_v6_view(), good);
    assert_eq!(good.seats.len(), 1);
    let hash = sim.world_hash();
    let mut missing = good.clone();
    missing.seats.clear();
    let mut unknown = good.clone();
    unknown.seats[0].seat = "unknown".into();
    let mut duplicate = good.clone();
    duplicate.seats.push(good.seats[0].clone());
    let mut wrong_target = good.clone();
    wrong_target.seats[0].action = "wrong".into();
    let mut unreserved = good.clone();
    unreserved
        .legacy
        .world
        .entities
        .iter_mut()
        .find(|e| e.index == chair.index_u32())
        .unwrap()
        .reserved = false;
    for corrupt in [missing, unknown, duplicate, wrong_target, unreserved] {
        assert!(sim.load_current_v6_view(corrupt).is_err());
        assert_eq!(sim.current_v6_view(), good);
        assert_eq!(sim.world_hash(), hash);
    }
}

#[test]
fn physical_sit_uses_authored_front_in_every_direction() {
    for facing in Facing::ALL {
        let mut sim = Sim::new_with_lot(16, 16);
        let pack = sim.world().resource::<Content>().0;
        let def = pack.find("armchair").unwrap();
        let chair = sim.spawn_object(Position { x: 5., y: 5. }, def);
        crate::apply_object_placement(
            sim.world_mut(),
            chair,
            pack.object(def),
            Position { x: 5., y: 5. },
            facing,
        );
        let person = sitter(&mut sim, chair, 0);
        sim.tick();
        let (dx, dy) = facing.rotate_axis(0, 1);
        assert_eq!(
            sim.world().get::<Path>(person).unwrap().steps.last(),
            Some(&(5 + dx, 5 + dy))
        );
    }
}

#[test]
fn physical_sofa_places_are_reused_after_completion_cancellation_and_death() {
    for reason in 0..3 {
        let mut sim = Sim::new_with_lot(16, 16);
        let pack = sim.world().resource::<Content>().0;
        let def = pack.find("long_sofa").unwrap();
        let sit = pack
            .object(def)
            .interactions
            .iter()
            .position(|a| a.id == "sit")
            .unwrap() as u32;
        let chair = sim.spawn_object(Position { x: 5., y: 5. }, def);
        let people: Vec<_> = (0..4).map(|_| sitter(&mut sim, chair, sit)).collect();
        sim.tick();
        let expected = sim
            .world()
            .get::<super::PhysicalClaim>(people[0])
            .unwrap()
            .seat
            .clone();
        match reason {
            0 => {
                for _ in 0..180 {
                    if sim.world().get::<Eating>(people[0]).is_some() {
                        break;
                    }
                    sim.tick();
                }
                sim.world_mut()
                    .get_mut::<Eating>(people[0])
                    .unwrap()
                    .remaining_ticks = 1;
                sim.tick();
            }
            1 => {
                let target = *sim.world().get::<Target>(people[0]).unwrap();
                crate::reservations::release_now(sim.world_mut(), people[0], target);
                sim.world_mut()
                    .entity_mut(people[0])
                    .remove::<Target>()
                    .remove::<Path>()
                    .remove::<IntentQueue>();
            }
            _ => {
                sim.world_mut()
                    .get_mut::<terri_core::Needs>(people[0])
                    .unwrap()
                    .set(terri_core::NeedId::Hunger, 0.);
                let threshold = pack.tuning.death_after_ticks;
                let mut state = sim
                    .world_mut()
                    .resource_mut::<terri_core::save::SavedMortality>();
                state.enabled = true;
                state.counts = vec![(people[0].index_u32(), threshold - 1)];
                crate::mortality::tick(sim.world_mut());
            }
        }
        assert!(
            !sim.world()
                .get::<IntentQueue>(people[3])
                .unwrap()
                .is_empty(),
            "waiting order survives reason {reason}"
        );
        sim.tick();
        assert_eq!(
            sim.world()
                .get::<super::PhysicalClaim>(people[3])
                .unwrap_or_else(|| panic!("no replacement claim after reason {reason}"))
                .seat,
            expected
        );
    }
}

#[test]
fn physical_media_and_sitting_admission_share_one_chair_in_both_orders() {
    for viewer_first in [true, false] {
        let (mut sim, first, device, chair) = fixture();
        if !viewer_first {
            sim.world_mut()
                .entity_mut(first)
                .insert(IntentQueue::from_intents(vec![Intent {
                    cleanup: None,
                    chore: None,
                    object: chair,
                    interaction: 0,
                }]));
        }
        let other = sitter(&mut sim, if viewer_first { chair } else { device }, 0);
        sim.tick();
        assert_eq!(
            sim.world()
                .get::<super::PhysicalClaim>(first)
                .unwrap()
                .furniture,
            chair
        );
        assert!(sim.world().get::<super::PhysicalClaim>(other).is_none());
        if viewer_first {
            assert!(sim.world().get::<Target>(other).is_none());
        } else {
            assert_eq!(sim.world().get::<Target>(other).unwrap().object, device);
        }
    }
}

#[test]
fn physical_published_media_lease_migrates_to_stable_current_seat() {
    let frozen = Content::pre_books().0;
    let mut sim = Sim::new_with_lot_and_content(16, 16, Content::pre_books());
    let device = sim.spawn_object(
        Position { x: 2., y: 3. },
        frozen.find("television").unwrap(),
    );
    let chair = sim.spawn_object(Position { x: 5., y: 3. }, frozen.find("armchair").unwrap());
    crate::apply_object_placement(
        sim.world_mut(),
        chair,
        frozen.object(frozen.find("armchair").unwrap()),
        Position { x: 5., y: 3. },
        Facing::SouthWest,
    );
    let person = sitter(&mut sim, device, 0);
    sim.world_mut()
        .entity_mut(person)
        .insert(Position { x: 0., y: 3. });
    sim.world_mut()
        .entity_mut(person)
        .remove::<IntentQueue>()
        .insert((
            Target {
                object: device,
                interaction: 0,
            },
            Path {
                steps: vec![(0, 3), (1, 3), (1, 4), (2, 4), (3, 4), (4, 4), (4, 3)],
                cursor: 0,
            },
        ));
    sim.world_mut()
        .entity_mut(device)
        .insert(terri_core::Reserved);
    sim.world_mut()
        .insert_resource(terri_core::save::SavedDining {
            diners: vec![terri_core::save::SavedDiner {
                person: person.index_u32(),
                station: device.index_u32(),
                chair: Some(chair.index_u32()),
                setting: None,
                endpoint: (4, 3),
                obstructing: vec![],
            }],
            ..Default::default()
        });
    let saved = sim.save_snapshot_v5();
    let mut current = Sim::new_with_lot(16, 16);
    current
        .load_legacy_snapshot(crate::LegacySnapshot::V5(Box::new(saved)))
        .unwrap();
    let claims = current.current_v6_view().seats.clone();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].seat, "seat");
    assert_eq!(claims[0].furniture, chair.index_u32());
    let saved = current.current_v6_view();
    assert!(current.load_current_v6_view(saved.clone()).is_ok());
    assert_eq!(current.current_v6_view(), saved);
}

#[test]
fn physical_media_and_ordinary_users_share_distinct_sofa_places() {
    let (mut sim, viewer, _, sofa) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "long_sofa",
    );
    let pack = sim.world().resource::<Content>().0;
    let sit = pack
        .object(pack.find("long_sofa").unwrap())
        .interactions
        .iter()
        .position(|a| a.id == "sit")
        .unwrap() as u32;
    let others: Vec<_> = (0..3).map(|_| sitter(&mut sim, sofa, sit)).collect();
    sim.tick();
    assert!(sim.world().get::<super::PhysicalClaim>(viewer).is_some());
    assert_eq!(
        others
            .iter()
            .filter(|p| sim.world().get::<super::PhysicalClaim>(**p).is_some())
            .count(),
        2
    );
    let good = sim.current_v6_view();
    assert_eq!(good.seats.len(), 3);
    let mut duplicate = good.clone();
    duplicate.seats[1].seat = duplicate.seats[0].seat.clone();
    assert!(sim.load_current_v6_view(duplicate).is_err());
    assert_eq!(sim.current_v6_view(), good);
    let hash = sim.world_hash();
    sim.load_current_v6_view(good.clone()).unwrap();
    assert_eq!(sim.current_v6_view(), good);
    assert_eq!(sim.world_hash(), hash);
}

#[test]
fn physical_claims_survive_entity_generation_reuse_and_seat_definition_reordering() {
    let mut sim = Sim::new_with_lot(16, 16);
    let unused = sim.world_mut().spawn_empty().id();
    sim.world_mut().despawn(unused);
    let pack = sim.world().resource::<Content>().0;
    let def = pack.find("long_sofa").unwrap();
    let sofa = sim.spawn_object(Position { x: 5., y: 5. }, def);
    assert_eq!(sofa.index_u32(), unused.index_u32());
    assert_ne!(sofa, unused);
    let sit = pack
        .object(def)
        .interactions
        .iter()
        .position(|a| a.id == "sit")
        .unwrap() as u32;
    let people: Vec<_> = (0..3).map(|_| sitter(&mut sim, sofa, sit)).collect();
    sim.tick();
    let saved = sim.current_v6_view();
    let hash = sim.world_hash();
    let mut changed = pack.clone();
    changed.objects[def.0 as usize].seats.reverse();
    let changed = Box::leak(Box::new(changed));
    sim.world_mut().insert_resource(Content(changed));
    sim.load_current_v6_view(saved.clone()).unwrap();
    assert_eq!(sim.current_v6_view(), saved);
    assert_eq!(sim.world_hash(), hash);
    for _ in 0..180 {
        if people
            .iter()
            .all(|p| sim.world().get::<Eating>(*p).is_some())
        {
            sim.sync_render_buffer();
            let buffer = sim.render_buffer();
            let positions: std::collections::BTreeSet<_> = people
                .iter()
                .map(|p| {
                    let row = buffer
                        .ids
                        .iter()
                        .position(|id| *id == p.index_u32())
                        .unwrap();
                    assert_eq!(
                        buffer.visual_actions[row],
                        crate::render_buffer::visual_action::SIT
                    );
                    (
                        buffer.positions[2 * row].to_bits(),
                        buffer.positions[2 * row + 1].to_bits(),
                    )
                })
                .collect();
            assert_eq!(positions.len(), 3);
            let active = sim.current_v6_view();
            sim.load_current_v6_view(active.clone()).unwrap();
            assert_eq!(sim.current_v6_view(), active);
            return;
        }
        sim.tick();
    }
    panic!("All three admitted sitters must reach their individual body positions");
}

#[test]
fn regression_stale_seat_release_preserves_a_reused_person_generation() {
    let (mut sim, person, device, chair) = fixture();
    sim.tick();
    let old_target = *sim.world().get::<Target>(person).unwrap();
    crate::reservations::release_now(sim.world_mut(), person, old_target);
    sim.world_mut().despawn(person);
    let replacement = sitter(&mut sim, device, 0);
    assert_eq!(replacement.index_u32(), person.index_u32());
    assert_ne!(replacement, person);
    sim.tick();
    assert_eq!(
        sim.world()
            .get::<super::PhysicalClaim>(replacement)
            .unwrap()
            .furniture,
        chair
    );
    let before = sim.current_v6_view();
    let hash = sim.world_hash();
    crate::reservations::release_now(sim.world_mut(), person, old_target);
    assert_eq!(sim.current_v6_view(), before);
    assert_eq!(sim.world_hash(), hash);
}

#[test]
fn media_users_on_distinct_sofa_seats_share_one_approach() {
    let (mut sim, first, tv, sofa) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::SouthWest,
        "long_sofa",
    );
    let pack = sim.world().resource::<Content>().0;
    let sit = pack
        .object(pack.find("long_sofa").unwrap())
        .interactions
        .iter()
        .position(|a| a.id == "sit")
        .unwrap() as u32;
    sim.world_mut()
        .entity_mut(first)
        .insert(IntentQueue::from_intents(vec![Intent {
            cleanup: None,
            chore: None,
            object: sofa,
            interaction: sit,
        }]));
    sim.tick();
    let radio = sim.spawn_object(Position { x: 2., y: 4. }, pack.find("radio").unwrap());
    let viewer = sitter(&mut sim, tv, 0);
    let listener = sitter(&mut sim, radio, 0);
    sim.tick();
    let viewer_place = super::claim(sim.world(), viewer.index_u32())
        .unwrap()
        .clone();
    assert_eq!(viewer_place.chair, Some(sofa.index_u32()));
    assert_eq!(sim.world().get::<Target>(listener).unwrap().object, radio);
    let listener_place = super::claim(sim.world(), listener.index_u32())
        .expect("the remaining sofa seat is open to a listener")
        .clone();
    assert_eq!(listener_place.chair, Some(sofa.index_u32()));
    assert_eq!(
        viewer_place.endpoint, listener_place.endpoint,
        "this layout reaches the two seats from one approach"
    );
    let mut seats: Vec<_> = [first, viewer, listener]
        .iter()
        .map(|person| {
            sim.world()
                .get::<super::PhysicalClaim>(*person)
                .expect("each user holds a sofa seat")
                .seat
                .clone()
        })
        .collect();
    seats.sort();
    seats.dedup();
    assert_eq!(seats.len(), 3, "sharing an approach never shares a seat");
    let saved = sim.current_v6_view();
    sim.load_current_v6_view(saved.clone()).unwrap();
    assert_eq!(sim.current_v6_view(), saved);
}

#[test]
fn standing_viewing_spots_are_exclusive_while_seated_approaches_can_be_shared() {
    use super::{endpoints_conflict, EndpointUse, UseKind};
    let mut world = bevy_ecs::world::World::new();
    let first = world.spawn_empty().id();
    let second = world.spawn_empty().id();
    let reading = EndpointUse {
        owner: first,
        endpoint: (4, 4),
        kind: UseKind::Media,
    };
    let other_reading = EndpointUse {
        owner: second,
        ..reading
    };
    assert!(!endpoints_conflict(reading, other_reading, false));
    let viewer = EndpointUse {
        owner: second,
        kind: UseKind::MediaEndpoint,
        ..reading
    };
    assert!(endpoints_conflict(reading, viewer, false));
    assert!(endpoints_conflict(
        EndpointUse {
            kind: UseKind::MediaEndpoint,
            ..reading
        },
        viewer,
        false
    ));
}

#[test]
fn a_larger_book_reading_comfort_bonus_cannot_leak_into_media_seating() {
    use terri_core::{NeedId, Needs, Personality};
    let (mut sim, person, _, chair) = fixture_with_device(
        "television",
        Position { x: 2., y: 3. },
        Position { x: 5., y: 3. },
        Facing::SouthEast,
        Facing::NorthWest,
        "reading_chair",
    );
    sim.world_mut()
        .entity_mut(person)
        .insert(Personality::neutral());
    for _ in 0..120 {
        sim.tick();
        if sim.world().get::<Eating>(person).is_some() {
            break;
        }
    }
    let lease = super::claim(sim.world(), person.index_u32()).unwrap();
    assert_eq!(lease.chair, Some(chair.index_u32()));
    assert!(crate::media::valid_lease(sim.world(), lease));
    let ordinary_read = sim.reading_model_benefits("reading_chair", "settle_in")[1];
    let mut amplified = sim.world().resource::<Content>().0.clone();
    let id = amplified.find("reading_chair").unwrap();
    let reading = amplified.objects[id.0 as usize]
        .interactions
        .iter_mut()
        .find(|action| action.book_reading)
        .unwrap();
    reading
        .advertises
        .iter_mut()
        .find(|(need, _)| *need as usize == NeedId::Comfort.index())
        .unwrap()
        .1 = 100.;
    assert!(
        100. / reading.duration_ticks as f32 > 29. / 41.,
        "the counterfactual reading rate exceeds ordinary physical sitting"
    );
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(amplified))));
    assert!(sim.reading_model_benefits("reading_chair", "settle_in")[1] > ordinary_read);
    *sim.world_mut().get_mut::<Needs>(person).unwrap() = Needs::all_at(30.);
    crate::need_interactions::tick(sim.world_mut());
    let needs = sim.world().get::<Needs>(person).unwrap();
    assert!((needs.get(NeedId::Comfort) - 30. - 29. / 41.).abs() < 0.00001);
    assert_eq!(needs.get(NeedId::Fun), 30.);
    assert_eq!(needs.get(NeedId::Energy), 30.);
}

#[path = "overlap_migration_tests.rs"]
mod overlap_migration_tests;

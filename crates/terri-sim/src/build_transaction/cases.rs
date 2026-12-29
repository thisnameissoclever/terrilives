use super::*;
use terri_core::{
    layout::{EdgeAxis, SavedFloors, WallState},
    CommandQueue, SimCommand,
};

fn issue(sim: &mut Sim, command: SimCommand) {
    sim.world_mut().resource_mut::<CommandQueue>().push(command);
    sim.flush_commands();
}
fn pave(sim: &mut Sim, value: u8) {
    issue(
        sim,
        SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: value,
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_floor_result
        .unwrap()
        .reason
        .is_none());
}
fn confirm(sim: &mut Sim) -> BuildReview {
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    sim.commit_build_with_access_ack(review.token).unwrap();
    review
}

#[test]
fn first_pool_requires_contacts_only_for_the_prepared_candidate_until_confirmed() {
    let mut sim = Sim::new_with_lot(9, 9);
    sim.world_mut()
        .insert_resource(terri_core::Funds::from_dollars(10_000));
    assert!(!sim.pool_contacts_required());
    sim.begin_build().unwrap();
    let before = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(sim.build_pool_contacts_required(before.token), Ok(false));

    let pack = sim.world().resource::<Content>().0;
    let definition = pack.find("pool_above_ground_3x4").unwrap();
    issue(
        &mut sim,
        SimCommand::BuyObject {
            definition: definition.0,
            x: 4,
            y: 4,
            facing: pack.object(definition).base_facing,
        },
    );
    assert!(!sim.pool_contacts_required());
    assert_eq!(
        sim.build_pool_contacts_required(before.token),
        Err(BuildCommitError::StaleToken)
    );
    let with_pool = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(sim.build_pool_contacts_required(with_pool.token), Ok(true));
    assert!(!sim.pool_contacts_required());
    sim.commit_build_with_access_ack(with_pool.token).unwrap();
    assert!(sim.pool_contacts_required());
    sim.cancel_build().unwrap();
    assert!(sim.pool_contacts_required());
}

#[test]
fn buying_land_behind_the_house_keeps_an_active_pool_swim() {
    use crate::topic_memory::{Memory, TopicMemory};
    use terri_core::{SimClock, SimId};

    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(terri_core::Funds::from_dollars(100_000));
    let pack = sim.world().resource::<Content>().0;
    let definition = pack.find("pool_above_ground_3x4").unwrap();
    issue(
        &mut sim,
        SimCommand::BuyObject {
            definition: definition.0,
            x: 4,
            y: 12,
            facing: terri_core::Facing::SouthEast,
        },
    );
    let object = sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_purchase_result
        .unwrap()
        .object
        .expect("the pool fits in the starting yard");
    let actor = sim
        .spawn_agent(terri_core::Position { x: 3., y: 14. }, 70.)
        .index_u32();
    issue(
        &mut sim,
        SimCommand::UseObjectFirst {
            agent: actor,
            object,
            interaction: 0,
        },
    );
    let mut active = (0..60)
        .find_map(|_| {
            sim.tick();
            sim.save_snapshot_v33()
                .pools
                .iter()
                .find(|episode| episode.actor == actor && episode.phase % 8 == 2)
                .cloned()
        })
        .expect("the person enters the water");
    assert_eq!(active.approach, (3, 14));

    let tick = sim.world().resource::<SimClock>().tick;
    sim.world_mut().resource_mut::<TopicMemory>().remember(
        Memory {
            knower: SimId(1),
            other: SimId(2),
            tag: "reading".into(),
            preference: 0.5,
            tick,
        },
        100,
    );
    let memories = sim.save_snapshot_v33().previous.topic_memory;
    assert!(!memories.is_empty());

    sim.begin_build().unwrap();
    issue(&mut sim, SimCommand::BuyLand { side: 0 });
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_land_result
        .unwrap()
        .reason
        .is_none());
    confirm(&mut sim);

    active.approach.0 += pack.tuning.land_strip_depth as i32;
    let saved = sim.save_snapshot_v38();
    assert_eq!(
        saved.pools.iter().find(|row| row.actor == actor),
        Some(&active)
    );
    assert_eq!(saved.topic_memory, memories);
    sim.load_snapshot_v38(saved.clone()).unwrap();
    assert_eq!(sim.save_snapshot_v38(), saved);
}

fn wall_refusal(
    sim: &mut Sim,
    axis: EdgeAxis,
    x: u32,
    y: u32,
    state: WallState,
) -> Option<crate::placement::PlacementRefusal> {
    issue(sim, SimCommand::SetWallEdge { axis, x, y, state });
    sim.world()
        .resource::<crate::placement::LotEditState>()
        .last_wall_result
        .unwrap()
        .reason
}

fn fit_first_window(sim: &mut Sim) {
    let windowed = sim
        .world()
        .resource::<terri_core::layout::SavedLayout>()
        .edges()
        .iter()
        .filter(|edge| !edge.doorway)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .any(|edge| {
            issue(
                sim,
                SimCommand::FitWindow {
                    axis: edge.axis,
                    x: edge.x,
                    y: edge.y,
                    model: terri_core::windows::WindowModel::Sash,
                },
            );
            sim.world()
                .resource::<crate::placement::LotEditState>()
                .last_window_result
                .is_some_and(|r| r.reason.is_none())
        });
    assert!(windowed, "the shipped house takes a window somewhere");
}

/// Fits a window, then walls in one floor tile beside a piece of furniture.
/// Returns the line between the sealed tile and the furniture, which is
/// `Horizontal` and named by the sealed tile. A piece of furniture whose
/// pocket cannot be sealed is skipped with the draft cancelled, so no stray
/// wall from it changes the next try.
fn windowed_house_with_sealed_pocket(sim: &mut Sim) -> (EdgeAxis, u32, u32) {
    fit_first_window(sim);
    let content = sim.world().resource::<Content>().0;
    let objects: Vec<(u32, u32, u32)> = {
        let world = sim.world_mut();
        let mut query = world.query::<(
            &terri_core::Position,
            &terri_core::SmartObject,
            Option<&terri_core::ObjectFacing>,
        )>();
        query
            .iter(world)
            .map(|(p, object, facing)| {
                let footprint = crate::placed_footprint(content, object.0, facing);
                (p.x as u32, p.y as u32, footprint.depth)
            })
            .collect()
    };
    for (x, y, depth) in objects {
        let pocket = (x, y + depth);
        if !sim
            .world()
            .resource::<terri_core::TileGrid>()
            .is_walkable(pocket.0 as i32, pocket.1 as i32)
        {
            continue;
        }
        let sides = [
            (EdgeAxis::Horizontal, pocket.0, pocket.1),
            (EdgeAxis::Horizontal, pocket.0, pocket.1 + 1),
            (EdgeAxis::Vertical, pocket.0, pocket.1),
            (EdgeAxis::Vertical, pocket.0 + 1, pocket.1),
        ];
        if sides
            .iter()
            .all(|&(axis, x, y)| wall_refusal(sim, axis, x, y, WallState::Wall).is_none())
        {
            return sides[0];
        }
        sim.cancel_build().unwrap();
        fit_first_window(sim);
    }
    panic!("no furniture in the shipped house has a pocket to seal beside it");
}

/// Someone walking round to furniture just behind a window is not using it
/// through the glass. The whole load must accept that, so Build mode opens.
#[test]
fn build_opens_with_someone_walking_past_a_window_to_furniture_behind_it() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let content = sim.world().resource::<Content>().0;
    let objects: Vec<_> = {
        let world = sim.world_mut();
        let mut query = world.query::<(
            Entity,
            &terri_core::Position,
            &terri_core::SmartObject,
            Option<&terri_core::ObjectFacing>,
        )>();
        query
            .iter(world)
            .map(|(e, p, object, facing)| {
                let footprint = crate::placed_footprint(content, object.0, facing);
                (e, p.x as i32, p.y as i32, footprint)
            })
            .collect()
    };
    let found = objects.into_iter().find_map(|(object, x, y, footprint)| {
        let beyond = (x, y + footprint.depth as i32);
        issue(
            &mut sim,
            SimCommand::FitWindow {
                axis: EdgeAxis::Horizontal,
                x: beyond.0 as u32,
                y: beyond.1 as u32,
                model: terri_core::windows::WindowModel::Sash,
            },
        );
        let fitted = sim
            .world()
            .resource::<crate::placement::LotEditState>()
            .last_window_result
            .is_some_and(|r| r.reason.is_none());
        if !fitted {
            return None;
        }
        let grid = sim.world().resource::<terri_core::TileGrid>();
        let path = grid.find_path_adjacent(beyond, (x, y), footprint)?;
        (grid.is_walkable(beyond.0, beyond.1) && path.len() > 1).then_some((object, beyond, path))
    });
    let (object, beyond, path) = found.expect("a window fits between furniture and open floor");
    confirm(&mut sim);
    sim.end_build().unwrap();
    let walker = sim.spawn_agent(
        terri_core::Position {
            x: beyond.0 as f32,
            y: beyond.1 as f32,
        },
        100.0,
    );
    sim.world_mut().entity_mut(walker).insert((
        terri_core::Target {
            object,
            interaction: 0,
        },
        terri_core::Path {
            steps: path,
            cursor: 0,
        },
    ));
    assert_eq!(sim.begin_build(), Ok(()), "{:?}", sim.build_diagnosis());
}

/// The Room tool drawn over an already walled pocket adds no wall, only the
/// doorway; it is held to the same rule as an opened single line.
#[test]
fn a_room_doorway_into_a_sealed_pocket_requires_access_review() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let (axis, x, y) = windowed_house_with_sealed_pocket(&mut sim);
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: x,
            y0: y,
            x1: x,
            y1: y,
            doorway: Some(terri_core::layout::WallLine { axis, x, y }),
        },
    );
    let reason = sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_room_result
        .as_ref()
        .unwrap()
        .reason;
    assert_eq!(reason, None);
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert!(!review.access.regions.is_empty());
    assert_eq!(
        sim.commit_build(review.token),
        Err(BuildCommitError::AccessAcknowledgmentRequired)
    );
    sim.commit_build_with_access_ack(review.token).unwrap();
}

/// A doorway between furniture and a sealed pocket of floor makes the pocket
/// an approach to the furniture that nobody can reach. A windowed house's
/// loader refuses that, so the doorway must be refused when it is made, not
/// at Confirm, where it left Build mode unable to confirm anything.
#[test]
fn a_doorway_into_a_sealed_pocket_requires_access_review() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let (axis, x, y) = windowed_house_with_sealed_pocket(&mut sim);
    let refusal = wall_refusal(&mut sim, axis, x, y, WallState::Doorway);
    assert_eq!(refusal, None);
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert!(!review.access.regions.is_empty());
    assert_eq!(
        sim.commit_build(review.token),
        Err(BuildCommitError::AccessAcknowledgmentRequired)
    );
    sim.commit_build_with_access_ack(review.token).unwrap();
}

/// A house that will not load names the rule it breaks, not only the kind of
/// error, so the page can say what is in the way.
#[test]
fn approved_inaccessible_house_can_reenter_build_and_be_saved() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let (axis, x, y) = windowed_house_with_sealed_pocket(&mut sim);
    confirm(&mut sim);
    sim.end_build().unwrap();
    // Forced past the wall tool, as a doorway from before its rule would be.
    let layout = sim.world().resource::<terri_core::layout::SavedLayout>();
    let mut edges = layout.edges().to_vec();
    let windows = layout.window_placements();
    let edge = edges
        .iter_mut()
        .find(|e| e.axis == axis && e.x == x && e.y == y)
        .unwrap();
    edge.doorway = true;
    let [a, b] = edge.cells();
    sim.world_mut()
        .insert_resource(terri_core::layout::SavedLayout::from_window_placements(
            edges, windows,
        ));
    sim.world_mut()
        .resource_mut::<terri_core::TileGrid>()
        .set_edge_blocked(a, b, false);
    sim.begin_build().unwrap();
    assert_eq!(sim.build_diagnosis(), None);
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert!(!review.access.regions.is_empty());
    sim.commit_build_with_access_ack(review.token).unwrap();
    sim.end_build().unwrap();
    let saved = sim.save_snapshot_v28();
    sim.load_snapshot_v28(saved.clone()).unwrap();
    assert_eq!(sim.save_snapshot_v28(), saved);
}

/// Every wall, doorway, opening, window and room the tools accept must
/// confirm, with housemates walking, working and talking around the edits,
/// and Build mode must open again after play. It found the sealed-pocket
/// doorway, a reserved guest taking supper, and a walker passing a window
/// beside their target being refused at load. Run with
/// `cargo test -p terri-sim --release --lib accepted_architecture_edits_always_confirm -- --ignored`;
/// `BUILD_FUZZ_FROM` and `BUILD_FUZZ_TO` choose the seeds.
#[test]
#[ignore = "a seeded search that takes several seconds a seed; run it after changing lot-edit or load rules"]
fn accepted_architecture_edits_always_confirm() {
    let seed_env = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    };
    let (from, to) = (
        seed_env("BUILD_FUZZ_FROM", 1),
        seed_env("BUILD_FUZZ_TO", 24),
    );
    let mut cancelled_for_beds = 0;
    for seed in from..=to {
        let mut sim = Sim::new_from_shipped_lot_with_seed(seed);
        let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        for _ in 0..(200 + next(20000)) {
            sim.tick();
        }
        if let Err(e) = sim.begin_build() {
            panic!(
                "seed {seed}: Build entry refused {e:?}, {:?}",
                sim.build_diagnosis()
            );
        }
        let grid = sim.world().resource::<terri_core::TileGrid>();
        let (w, h) = (grid.width() as u64, grid.height() as u64);
        let mut accepted = 0;
        let mut refused_beds = 0;
        for step in 0..60 {
            let axis = if next(2) == 0 {
                EdgeAxis::Vertical
            } else {
                EdgeAxis::Horizontal
            };
            let mut spots: Vec<(u32, u32)> = vec![];
            {
                let world = sim.world_mut();
                let mut q = world.query::<(&terri_core::Position, Option<&terri_core::Path>)>();
                for (p, path) in q.iter(world) {
                    spots.push((p.x.round().max(0.0) as u32, p.y.round().max(0.0) as u32));
                    if let Some(path) = path {
                        for &(x, y) in path.steps.iter().skip(path.cursor) {
                            spots.push((x.max(0) as u32, y.max(0) as u32));
                        }
                    }
                }
            }
            let (x, y) = if !spots.is_empty() && next(4) != 0 {
                let (sx, sy) = spots[next(spots.len() as u64) as usize];
                (sx + next(2) as u32, sy + next(2) as u32)
            } else {
                (next(w + 1) as u32, next(h + 1) as u32)
            };
            let command = match next(6) {
                4 | 5 => {
                    let (x1, y1) = (x + 1 + next(4) as u32, y + 1 + next(4) as u32);
                    let doorway = (next(3) != 0).then(|| terri_core::layout::WallLine {
                        axis: EdgeAxis::Horizontal,
                        x: x + next((x1 - x) as u64 + 1) as u32,
                        y: if next(2) == 0 { y } else { y1 + 1 },
                    });
                    SimCommand::BuildRoom {
                        x0: x,
                        y0: y,
                        x1,
                        y1,
                        doorway,
                    }
                }
                0 => SimCommand::SetWallEdge {
                    axis,
                    x,
                    y,
                    state: WallState::Wall,
                },
                1 => SimCommand::SetWallEdge {
                    axis,
                    x,
                    y,
                    state: WallState::Doorway,
                },
                2 => SimCommand::SetWallEdge {
                    axis,
                    x,
                    y,
                    state: WallState::Open,
                },
                _ => SimCommand::FitWindow {
                    axis,
                    x,
                    y,
                    model: terri_core::windows::WindowModel::Sash,
                },
            };
            {
                let mut state = sim
                    .world_mut()
                    .resource_mut::<crate::placement::LotEditState>();
                state.last_wall_result = None;
                state.last_window_result = None;
                state.last_room_result = None;
            }
            issue(&mut sim, command.clone());
            let state = sim.world().resource::<crate::placement::LotEditState>();
            let ok = match command {
                SimCommand::FitWindow { .. } => {
                    state.last_window_result.is_some_and(|r| r.reason.is_none())
                }
                SimCommand::BuildRoom { .. } => state
                    .last_room_result
                    .as_ref()
                    .is_some_and(|r| r.reason.is_none()),
                _ => state.last_wall_result.is_some_and(|r| r.reason.is_none()),
            };
            if !ok {
                continue;
            }
            accepted += 1;
            match sim.prepare_build_commit(RoomChoices::default()) {
                // The bed rule refuses a batch that leaves a bed outside
                // ([WB-beds] in docs/specs/2026-10-18-wages-and-bills.md):
                // the search cancels that batch and goes on from the
                // confirmed layout.
                Err(crate::build_transaction::BuildCommitError::BedOutside { .. }) => {
                    refused_beds += 1;
                    cancelled_for_beds += 1;
                    sim.cancel_build().unwrap();
                    sim.end_build().unwrap();
                    if let Err(e) = sim.begin_build() {
                        panic!(
                            "seed {seed}: Build re-entry after a bed refusal refused {e:?}, {:?}",
                            sim.build_diagnosis()
                        );
                    }
                }
                Err(e) => panic!(
                    "seed {seed} step {step}, after {accepted} accepted edits, {command:?}: \
                     {e:?}, {:?}",
                    sim.build_diagnosis()
                ),
                Ok(review) if next(5) == 0 => {
                    sim.commit_build_with_access_ack(review.token).unwrap();
                    sim.end_build().unwrap();
                    for _ in 0..(50 + next(1500)) {
                        sim.tick();
                    }
                    if let Err(e) = sim.begin_build() {
                        panic!(
                            "seed {seed}: Build re-entry refused {e:?}, {:?}",
                            sim.build_diagnosis()
                        );
                    }
                }
                Ok(_) => {}
            }
        }
        eprintln!(
            "seed {seed}: {accepted} accepted edits, batches cancelled for a bed left outside: {refused_beds}"
        );
    }
    // The bed rule's refusal is part of what the search exercises: across
    // the default 24 seeds at least one batch is cancelled for it, so the
    // arm above cannot go unused unnoticed. A narrower range may miss it.
    if to.saturating_sub(from) + 1 >= 24 {
        assert!(
            cancelled_for_beds >= 1,
            "no batch was cancelled for a bed left outside across seeds {from} to {to}"
        );
    }
}

#[test]
fn dirty_query_is_semantic_pure_and_preserves_prepared_tokens() {
    let mut sim = Sim::new_from_shipped_lot();
    assert!(!sim.build_dirty());
    sim.begin_build().unwrap();
    let baseline = sim.save_snapshot_v16();
    let outside = baseline.rooms.outside_name.clone();
    let token = sim
        .prepare_build_commit(RoomChoices::default())
        .unwrap()
        .token;
    let revision = sim.rooms_revision();
    let hash = sim.world_hash();
    for _ in 0..3 {
        assert!(!sim.build_dirty());
        assert_eq!(sim.rooms_revision(), revision);
        assert_eq!(sim.world_hash(), hash);
        assert_eq!(sim.validate_build_token(token), Ok(()));
    }
    sim.stage_room_name(RoomSelection::Outside, " Garden ".into())
        .unwrap();
    assert!(sim.build_dirty());
    sim.stage_room_name(RoomSelection::Outside, outside)
        .unwrap();
    assert!(!sim.build_dirty(), "A-B-A normalized names are clean");
    pave(&mut sim, 4);
    assert!(sim.build_dirty());
    pave(&mut sim, 0);
    assert!(
        !sim.build_dirty(),
        "an accepted journal can return to its baseline"
    );
    assert_eq!(sim.save_snapshot_v16(), baseline);
    sim.world
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 4,
        });
    let pending = save::v17::capture(&sim);
    assert!(sim.build_dirty());
    assert_eq!(
        save::v17::capture(&sim),
        pending,
        "query cannot settle queued input"
    );
    sim.cancel_build().unwrap();
    assert!(!sim.build_dirty());
    assert!(sim.build_active());
}

#[test]
fn failed_review_projection_preserves_existing_preparation_and_runtime() {
    let mut sim = Sim::new_from_shipped_lot();
    let person = sim
        .world
        .query_filtered::<Entity, With<terri_core::Agent>>()
        .iter(&sim.world)
        .next()
        .unwrap();
    sim.world
        .resource_mut::<crate::social_episode::requests::ConversationRequests>()
        .delays
        .insert(person, Some(7));
    sim.begin_build().unwrap();
    pave(&mut sim, 4);
    sim.stage_room_name(RoomSelection::Outside, "Pending garden".into())
        .unwrap();
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    let baseline = sim.save_snapshot_v16();
    let draft = save::v17::capture(&sim);
    let names = sim.build_rooms().unwrap();
    let runtime = crate::social_episode::requests::runtime::capture(&sim.world);
    assert_ne!(runtime, Default::default());
    let revision = sim.rooms_revision();
    let preparation = sim.world.resource::<BuildTransaction>().preparation;
    let pending_names = sim.world.resource::<BuildTransaction>().names.clone();
    assert!(sim.world.resource::<CommandQueue>().is_empty());
    let failed: Result<(), BuildCommitError> = sim
        .prepare_build_commit_projected(RoomChoices::default(), |_| {
            Err(BuildCommitError::AllocationFailed)
        });
    assert_eq!(failed, Err(BuildCommitError::AllocationFailed));
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.build_rooms().unwrap(), names);
    assert_eq!(
        crate::social_episode::requests::runtime::capture(&sim.world),
        runtime
    );
    assert_eq!(sim.rooms_revision(), revision);
    assert_eq!(
        sim.world.resource::<BuildTransaction>().preparation,
        preparation
    );
    assert_eq!(
        sim.world.resource::<BuildTransaction>().names,
        pending_names
    );
    assert_eq!(sim.validate_build_token(review.token), Ok(()));
    sim.commit_build_with_access_ack(review.token).unwrap();
}

#[test]
fn loaded_pending_commands_settle_before_the_fresh_build_baseline() {
    let mut source = Sim::new_from_shipped_lot();
    for command in [
        SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 4,
        },
        SimCommand::SetDeathEnabled(false),
        SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 2,
        },
    ] {
        source.world.resource_mut::<CommandQueue>().push(command);
    }
    let incoming = source.save_snapshot_v16();
    source.flush_commands();
    assert_eq!(source.take_build_error(), None);
    let expected = source.save_snapshot_v16();
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    pave(&mut sim, 1);
    let old = sim
        .prepare_build_commit(RoomChoices::default())
        .unwrap()
        .token;
    sim.load_snapshot_v16(incoming).unwrap();
    assert!(sim.build_active());
    assert!(
        sim.world.resource::<CommandQueue>().is_empty(),
        "loaded stream must settle before baseline"
    );
    assert_eq!(sim.save_snapshot_v16(), expected);
    assert!(sim.world.resource::<BuildTransaction>().journal.is_empty());
    assert_eq!(sim.build_revision(), Some(0));
    let review = confirm(&mut sim);
    assert_ne!(review.token.session, old.session);
    assert_eq!(
        sim.validate_build_token(old),
        Err(BuildCommitError::StaleToken)
    );
    assert_eq!(sim.save_snapshot_v16(), expected);
}

#[test]
fn preparation_reports_counter_settlement_failure_without_a_candidate() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    sim.world.resource_mut::<BuildTransaction>().revision = u64::MAX;
    let baseline = sim.save_snapshot_v16();
    let draft = save::v17::capture(&sim);
    let view = sim.rooms_revision();
    sim.world
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 4,
        });
    assert_eq!(
        sim.prepare_build_commit(RoomChoices::default()),
        Err(BuildCommitError::CounterExhausted)
    );
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.rooms_revision(), view);
    assert!(sim.world.resource::<BuildTransaction>().prepared.is_none());
    assert_eq!(
        sim.take_build_error(),
        Some(BuildCommitError::CounterExhausted)
    );
}

#[test]
fn preparation_reports_reservation_failure_and_invalidates_an_existing_review() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let old = sim
        .prepare_build_commit(RoomChoices::default())
        .unwrap()
        .token;
    let baseline = sim.save_snapshot_v16();
    let draft = save::v17::capture(&sim);
    let revision = sim.rooms_revision();
    sim.world
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 4,
        });
    sim.world
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetDeathEnabled(false));
    commands::drain_reserving(&mut sim.world, |journal| {
        journal
            .try_reserve(usize::MAX)
            .map_err(|_| BuildCommitError::AllocationFailed)
    });
    assert_eq!(
        sim.prepare_build_commit(RoomChoices::default()),
        Err(BuildCommitError::AllocationFailed)
    );
    assert_eq!(sim.commit_build(old), Err(BuildCommitError::StaleToken));
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(sim.rooms_revision(), revision);
    assert_eq!(
        sim.take_build_error(),
        Some(BuildCommitError::AllocationFailed)
    );
}

#[test]
fn failed_loaded_command_settlement_keeps_the_existing_build_and_queue() {
    let mut incoming = Sim::new_with_lot(10, 8);
    incoming.world.resource_mut::<SavedRooms>().next_id = u32::MAX;
    incoming
        .world
        .resource_mut::<CommandQueue>()
        .push(SimCommand::BuildRoom {
            x0: 1,
            y0: 1,
            x1: 3,
            y1: 3,
            doorway: Some(WallLine {
                axis: EdgeAxis::Vertical,
                x: 4,
                y: 2,
            }),
        });
    let payload = incoming.save_snapshot_v16();
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    pave(&mut sim, 4);
    let token = sim
        .prepare_build_commit(RoomChoices::default())
        .unwrap()
        .token;
    sim.world
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 2,
        });
    let draft = save::v17::capture(&sim);
    let baseline = sim.save_snapshot_v16();
    let revision = sim.rooms_revision();
    assert_eq!(sim.load_snapshot_v16(payload), Err(SaveError::InvalidValue));
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(sim.rooms_revision(), revision);
    assert_eq!(
        sim.world
            .resource::<BuildTransaction>()
            .prepared
            .as_ref()
            .unwrap()
            .review
            .token,
        token
    );
}

#[test]
fn cancel_exit_back_and_consecutive_batches_keep_the_correct_baseline() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let first = sim.save_snapshot_v16();
    pave(&mut sim, 4);
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    sim.discard_build_review().unwrap();
    assert_eq!(
        sim.commit_build(review.token),
        Err(BuildCommitError::StaleToken)
    );
    assert_eq!(sim.world().resource::<SavedFloors>().covering(17, 13), 4);
    sim.cancel_build().unwrap();
    assert!(sim.build_active());
    assert_eq!(sim.save_snapshot_v16(), first);
    pave(&mut sim, 4);
    confirm(&mut sim);
    let second = sim.save_snapshot_v16();
    assert_ne!(first, second);
    pave(&mut sim, 1);
    sim.cancel_build().unwrap();
    assert_eq!(sim.save_snapshot_v16(), second);
    pave(&mut sim, 2);
    sim.end_build().unwrap();
    assert!(!sim.build_active());
    assert_eq!(sim.save_snapshot_v16(), second);
}

#[test]
fn tokens_never_resurrect_after_load_cancel_exit_or_repeated_submit() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    for action in 0..4 {
        let token = sim
            .prepare_build_commit(RoomChoices::default())
            .unwrap()
            .token;
        match action {
            0 => sim.cancel_build().unwrap(),
            1 => {
                let s = sim.save_snapshot_v16();
                sim.load_snapshot_v16(s).unwrap();
            }
            2 => {
                sim.end_build().unwrap();
                sim.begin_build().unwrap();
            }
            _ => sim.commit_build(token).unwrap(),
        }
        let fresh = sim.prepare_build_commit(RoomChoices::default()).unwrap();
        assert_ne!(fresh.token, token);
        assert_eq!(sim.commit_build(token), Err(BuildCommitError::StaleToken));
    }
}

#[test]
fn a_token_from_another_sim_or_new_household_cannot_adopt_a_candidate() {
    let mut first = Sim::new_from_shipped_lot();
    first.begin_build().unwrap();
    let token = first
        .prepare_build_commit(RoomChoices::default())
        .unwrap()
        .token;
    let mut replacement = Sim::new_from_shipped_lot();
    replacement.begin_build().unwrap();
    let review = replacement
        .prepare_build_commit(RoomChoices::default())
        .unwrap();
    assert_ne!(review.token.session, token.session);
    assert_eq!(
        replacement.commit_build(token),
        Err(BuildCommitError::StaleToken)
    );
}

#[test]
fn failed_submit_does_not_drain_a_queued_accepted_edit() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    sim.world_mut()
        .resource_mut::<CommandQueue>()
        .push(SimCommand::SetFloor {
            x: 17,
            y: 13,
            covering: 4,
        });
    let baseline = sim.save_snapshot_v16();
    let draft = save::v17::capture(&sim);
    let revision = sim.rooms_revision();
    let queue = sim.world().resource::<CommandQueue>().as_slice().to_vec();
    assert_eq!(
        sim.commit_build(review.token),
        Err(BuildCommitError::DraftMismatch)
    );
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.rooms_revision(), revision);
    assert_eq!(
        sim.world().resource::<CommandQueue>().as_slice(),
        queue.as_slice()
    );
    sim.discard_build_review().unwrap();
    sim.flush_commands();
    confirm(&mut sim);
    assert_eq!(sim.world().resource::<SavedFloors>().covering(17, 13), 4);
}

#[test]
fn rejected_load_replay_and_final_validation_keep_baseline_and_draft() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    pave(&mut sim, 4);
    let baseline = sim.save_snapshot_v16();
    let draft = save::v17::capture(&sim);
    let mut invalid = baseline.clone();
    invalid.rooms.next_id = 0;
    assert!(sim.load_snapshot_v16(invalid).is_err());
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    let journal = sim.world.resource::<BuildTransaction>().journal.clone();
    sim.world.resource_mut::<BuildTransaction>().journal[0].command = SimCommand::SetFloor {
        x: u32::MAX,
        y: 0,
        covering: 4,
    };
    assert!(matches!(
        sim.prepare_build_commit(RoomChoices::default()),
        Err(BuildCommitError::ReplayMismatch { entry: 0 })
    ));
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    sim.world.resource_mut::<BuildTransaction>().journal = journal;
    let revision = sim.rooms_revision();
    let refused = sim.prepare_build_commit_validated(RoomChoices::default(), |candidate| {
        assert_eq!(
            candidate.world().resource::<SavedFloors>().covering(17, 13),
            4
        );
        Err(SaveError::InvalidValue)
    });
    assert_eq!(
        refused,
        Err(BuildCommitError::Validation(SaveError::InvalidValue))
    );
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.rooms_revision(), revision);
    confirm(&mut sim);
}

#[test]
fn ordinary_construction_allocator_failure_is_atomic_and_reported() {
    let mut sim = Sim::new_with_lot(10, 8);
    sim.world_mut().resource_mut::<SavedRooms>().next_id = u32::MAX;
    let before = sim.save_snapshot_v16();
    let revision = sim.rooms_revision();
    sim.load_snapshot_v16(before.clone()).unwrap();
    let before = sim.save_snapshot_v16();
    let revision = sim.rooms_revision().max(revision);
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 1,
            y0: 1,
            x1: 3,
            y1: 3,
            doorway: Some(WallLine {
                axis: EdgeAxis::Vertical,
                x: 4,
                y: 2,
            }),
        },
    );
    assert_eq!(
        sim.take_build_error(),
        Some(BuildCommitError::Room(RoomError::IdExhausted))
    );
    assert_eq!(sim.save_snapshot_v16(), before);
    assert_eq!(sim.rooms_revision(), revision);
}

#[test]
fn every_public_snapshot_writer_reads_the_committed_baseline() {
    let mut sim = Sim::new_from_shipped_lot();
    let v1 = sim.save_snapshot();
    let v2 = sim.save_snapshot_v2();
    let v3 = sim.save_snapshot_v3();
    let v4 = sim.save_snapshot_v4();
    let v5 = sim.save_snapshot_v5();
    let v6 = sim.save_snapshot_v6();
    let v10 = sim.save_snapshot_v10();
    let v11 = sim.save_snapshot_v11();
    let v12 = sim.save_snapshot_v12();
    let v13 = sim.save_snapshot_v13();
    let v14 = sim.try_save_snapshot_v14();
    let v15 = sim
        .try_save_snapshot_v15()
        .expect("baseline is representable in V15");
    assert_eq!(sim.save_snapshot_v15(), v15);
    let v16 = sim.save_snapshot_v16();
    let v17 = sim.save_snapshot_v17();
    sim.begin_build().unwrap();
    pave(&mut sim, 4);
    assert_eq!(sim.save_snapshot(), v1);
    assert_eq!(sim.save_snapshot_v2(), v2);
    assert_eq!(sim.save_snapshot_v3(), v3);
    assert_eq!(sim.save_snapshot_v4(), v4);
    assert_eq!(sim.save_snapshot_v5(), v5);
    assert_eq!(sim.save_snapshot_v6(), v6);
    assert_eq!(sim.save_snapshot_v10(), v10);
    assert_eq!(sim.save_snapshot_v11(), v11);
    assert_eq!(sim.save_snapshot_v12(), v12);
    assert_eq!(sim.save_snapshot_v13(), v13);
    assert_eq!(sim.try_save_snapshot_v14(), v14);
    assert_eq!(sim.try_save_snapshot_v15(), Ok(v15.clone()));
    assert_eq!(sim.save_snapshot_v15(), v15);
    assert_eq!(sim.save_snapshot_v16(), v16);
    assert_eq!(sim.save_snapshot_v17(), v17);

    sim.cancel_build().unwrap();
    assert!(sim.build_active());
    assert_eq!(sim.try_save_snapshot_v15(), Ok(v15.clone()));
    assert_eq!(sim.save_snapshot_v15(), v15);
    assert_eq!(sim.save_snapshot_v16(), v16);
    assert_eq!(sim.save_snapshot_v17(), v17);

    // A no-op confirmation retains this admitted historical representation.
    // A changed Outside duty need not be representable by an older writer.
    confirm(&mut sim);
    assert!(sim.build_active());
    assert_eq!(sim.try_save_snapshot_v15(), Ok(v15.clone()));
    assert_eq!(sim.save_snapshot_v15(), v15);
    assert_eq!(sim.save_snapshot_v16(), v16);
    assert_eq!(sim.save_snapshot_v17(), v17);

    pave(&mut sim, 4);
    sim.cancel_build().unwrap();
    assert!(sim.build_active());
    assert_eq!(sim.try_save_snapshot_v15(), Ok(v15.clone()));
    assert_eq!(sim.save_snapshot_v15(), v15);
    assert_eq!(sim.save_snapshot_v16(), v16);
    assert_eq!(sim.save_snapshot_v17(), v17);
}

#[test]
fn preparations_invalidate_prior_choices_and_names_keep_one_outside_identity() {
    let mut sim = enclosed_blank();
    sim.begin_build().unwrap();
    sim.stage_room_name(RoomSelection::Outside, "  Garden  ".into())
        .unwrap();
    let first = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(
        first
            .rooms
            .iter()
            .filter(|r| r.selection == RoomSelection::Outside)
            .count(),
        1
    );
    assert_eq!(first.rooms[0].name, "Garden");
    let second = sim
        .prepare_build_commit(RoomChoices {
            outside_name: Some("Patio".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        sim.validate_build_token(first.token),
        Err(BuildCommitError::StaleToken)
    );
    assert!(sim.validate_build_token(second.token).is_ok());
    sim.commit_build(second.token).unwrap();
    assert_eq!(sim.save_snapshot_v16().rooms.outside_name, "Patio");
}

#[test]
fn no_net_change_keeps_admitted_retired_registry_and_allocators_exact() {
    let mut sim = Sim::new_from_shipped_lot();
    {
        let mut rooms = sim.world_mut().resource_mut::<SavedRooms>();
        rooms.records.push(terri_core::rooms::RoomRecord {
            id: RoomId::new(9001).unwrap(),
            name: "Former study".into(),
            anchor: None,
        });
        rooms.next_id = 9002;
    }
    let original = sim.save_snapshot_v16();
    sim.load_snapshot_v16(original.clone()).unwrap();
    sim.begin_build().unwrap();
    confirm(&mut sim);
    assert_eq!(sim.save_snapshot_v16(), original);
}

#[test]
fn temporary_paving_removal_preserves_suspended_work() {
    let mut sim = crate::chores::build_transaction_fixture::suspended_floor(true);
    sim.begin_build().unwrap();
    let before = save::v17::capture(&sim);
    pave(&mut sim, 0);
    assert_eq!(
        sim.world()
            .resource::<terri_core::chores::SavedChores>()
            .tasks,
        before
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .chores
            .as_ref()
            .unwrap()
            .tasks,
        "temporary ineligibility must not prune suspended work"
    );
    pave(&mut sim, 4);
    confirm(&mut sim);
    assert_eq!(
        save::v17::capture(&sim),
        before,
        "remove and restore must preserve all work and random streams"
    );
}

#[test]
fn temporary_wall_removal_preserves_suspended_work() {
    let mut sim = crate::chores::build_transaction_fixture::suspended_floor(false);
    sim.begin_build().unwrap();
    let before = save::v17::capture(&sim);
    let edge = sim
        .world()
        .resource::<terri_core::layout::SavedLayout>()
        .edges()
        .iter()
        .copied()
        .find(|e| e.axis == EdgeAxis::Vertical && e.x == 8 && e.doorway)
        .expect("shipped kitchen doorway");
    issue(
        &mut sim,
        SimCommand::SetWallEdge {
            axis: edge.axis,
            x: edge.x,
            y: edge.y,
            state: WallState::Open,
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_wall_result
        .unwrap()
        .reason
        .is_none());
    issue(
        &mut sim,
        SimCommand::SetWallEdge {
            axis: edge.axis,
            x: edge.x,
            y: edge.y,
            state: WallState::Doorway,
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_wall_result
        .unwrap()
        .reason
        .is_none());
    confirm(&mut sim);
    let after = save::v17::capture(&sim);
    assert_eq!(after.legacy.rooms, before.legacy.rooms);
    assert_eq!(
        after
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .chores,
        before
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .chores
    );
    assert_eq!(
        after
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .domestic,
        before
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .domestic
    );
    let mut normalized = after;
    normalized
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .layout = before
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .legacy
        .layout
        .clone();
    assert_eq!(
        normalized, before,
        "all other saved state survives temporary construction"
    );
}

#[test]
fn unchanged_drains_and_blocked_gameplay_do_not_mutate_draft() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::chores::ensure(sim.world_mut());
    {
        let mut chores = sim
            .world_mut()
            .resource_mut::<terri_core::chores::SavedChores>();
        chores.assignments.clear();
        chores.episodes.clear();
        chores.week = None;
    }
    let before = save::v17::capture(&sim);
    sim.begin_build().unwrap();
    assert_eq!(
        save::v17::capture(&sim),
        before,
        "entering Build with an empty queue must not assign existing unowned duties"
    );
    for _ in 0..3 {
        sim.flush_commands();
        sim.tick();
    }
    issue(&mut sim, SimCommand::SetDeathEnabled(false));
    assert_eq!(
        sim.take_build_error(),
        Some(BuildCommitError::CommandNotAllowed)
    );
    assert_eq!(save::v17::capture(&sim), before);
    confirm(&mut sim);
    assert_eq!(save::v17::capture(&sim), before);
}

/// Illness (issue 380, [IL-settings]): the common illness setting is a
/// household setting, not a build edit, so Build mode refuses it and the
/// draft and the setting stay as they were.
#[test]
fn the_common_illness_setting_is_refused_in_build_mode() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let before = save::v17::capture(&sim);
    issue(&mut sim, SimCommand::SetCommonIllness { enabled: false });
    assert_eq!(
        sim.take_build_error(),
        Some(BuildCommitError::CommandNotAllowed)
    );
    assert_eq!(save::v17::capture(&sim), before);
    assert!(sim.common_illness_enabled());
}

/// A shipped household with money to spend whose first housemate has a
/// seven-day flu that began at tick 0.
fn ill_household() -> (Sim, terri_core::SimId) {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(terri_core::Funds::from_dollars(100_000));
    let mut people: Vec<terri_core::SimId> = sim
        .world_mut()
        .query_filtered::<&terri_core::SimId, bevy_ecs::query::With<terri_core::Agent>>()
        .iter(sim.world())
        .copied()
        .collect();
    people.sort_unstable();
    crate::illness::start(sim.world_mut(), people[0], 2, 0, 7);
    sim.tick();
    (sim, people[0])
}

fn illness_state(sim: &Sim) -> crate::illness::Illnesses {
    sim.world().resource::<crate::illness::Illnesses>().clone()
}

/// [IL-tests] item 15 and [P15]: every path that rebuilds the world from a
/// snapshot keeps the illness. Build Cancel and an admin edit taken back
/// with Undo leave the world exactly as a world that never took the path;
/// Build Confirm and an ordinary purchase change the lot but keep the
/// illness, its severity and the setting.
#[test]
fn an_illness_survives_build_cancel_confirm_purchase_and_admin_undo() {
    let (control, who) = ill_household();
    assert!(crate::illness::view(control.world(), who).is_some());
    let same_illness = |sim: &Sim, path: &str| {
        assert_eq!(illness_state(sim), illness_state(&control), "{path}");
        assert_eq!(
            crate::illness::view(sim.world(), who),
            crate::illness::view(control.world(), who),
            "{path}"
        );
    };

    let (mut cancelled, _) = ill_household();
    cancelled.begin_build().unwrap();
    pave(&mut cancelled, 4);
    cancelled.cancel_build().unwrap();
    same_illness(&cancelled, "Build Cancel");
    assert_eq!(cancelled.world_hash(), control.world_hash(), "Build Cancel");

    let (mut confirmed, _) = ill_household();
    confirmed.begin_build().unwrap();
    pave(&mut confirmed, 4);
    confirm(&mut confirmed);
    same_illness(&confirmed, "Build Confirm");

    let (mut bought, _) = ill_household();
    let pack = bought.world().resource::<Content>().0;
    let definition = pack.find("pool_above_ground_3x4").unwrap();
    issue(
        &mut bought,
        SimCommand::BuyObject {
            definition: definition.0,
            x: 4,
            y: 12,
            facing: terri_core::Facing::SouthEast,
        },
    );
    assert!(
        bought
            .world()
            .resource::<crate::placement::LotEditState>()
            .last_purchase_result
            .unwrap()
            .object
            .is_some(),
        "the purchase went through"
    );
    same_illness(&bought, "ordinary purchase");

    let (mut undone, _) = ill_household();
    undone.begin_admin().unwrap();
    undone
        .admin_apply(terri_core::admin::AdminChange {
            edits: vec![terri_core::admin::AdminEdit::SetFunds { cents: 123_456 }],
        })
        .expect("applies");
    undone.admin_undo().expect("undoes");
    undone.end_admin();
    same_illness(&undone, "admin Undo");
    assert_eq!(undone.world_hash(), control.world_hash(), "admin Undo");
}

/// A shipped household whose worker has a ten-day flu from tick 0, at its
/// worst from day 2.5 to day 6, run from day 3 until one shift has settled
/// as a sick day and the worker is kept home for the next.
fn sick_day_household() -> Sim {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(terri_core::Funds::from_dollars(100_000));
    let mut workers: Vec<terri_core::SimId> = sim
        .world_mut()
        .query_filtered::<&terri_core::SimId, bevy_ecs::query::With<terri_core::Career>>()
        .iter(sim.world())
        .copied()
        .collect();
    workers.sort_unstable();
    crate::illness::start(sim.world_mut(), workers[0], 2, 0, 10);
    sim.world_mut().resource_mut::<terri_core::SimClock>().tick = 3 * 1440;
    let has_both = |sim: &Sim| {
        let days = sim.world().resource::<crate::attendance::SickDays>();
        days.kept_home_rows().next().is_some() && days.settled_rows().next().is_some()
    };
    for _ in 0..3 * 1440 {
        if has_both(&sim) {
            return sim;
        }
        sim.tick();
    }
    panic!("no settled sick day and kept-home shift by day 6");
}

fn sick_day_state(sim: &Sim) -> crate::attendance::SickDays {
    sim.world()
        .resource::<crate::attendance::SickDays>()
        .clone()
}

/// Illness slice 2, Task 8: every path that rebuilds the world from a
/// snapshot keeps the kept-home mark and the settled sick day. Build Cancel
/// and an admin edit taken back with Undo leave the world exactly as a
/// world that never took the path; Build Confirm and an ordinary purchase
/// change the lot but keep both marks.
#[test]
fn a_sick_day_survives_build_cancel_confirm_purchase_and_admin_undo() {
    let control = sick_day_household();
    let same_sick_days = |sim: &Sim, path: &str| {
        assert_eq!(sick_day_state(sim), sick_day_state(&control), "{path}");
    };

    let mut cancelled = sick_day_household();
    cancelled.begin_build().unwrap();
    same_sick_days(&cancelled, "Build begin");
    pave(&mut cancelled, 4);
    cancelled.cancel_build().unwrap();
    same_sick_days(&cancelled, "Build Cancel");
    assert_eq!(cancelled.world_hash(), control.world_hash(), "Build Cancel");

    let mut confirmed = sick_day_household();
    confirmed.begin_build().unwrap();
    pave(&mut confirmed, 4);
    confirm(&mut confirmed);
    same_sick_days(&confirmed, "Build Confirm");

    let mut bought = sick_day_household();
    let pack = bought.world().resource::<Content>().0;
    let definition = pack.find("pool_above_ground_3x4").unwrap();
    issue(
        &mut bought,
        SimCommand::BuyObject {
            definition: definition.0,
            x: 4,
            y: 12,
            facing: terri_core::Facing::SouthEast,
        },
    );
    assert!(
        bought
            .world()
            .resource::<crate::placement::LotEditState>()
            .last_purchase_result
            .unwrap()
            .object
            .is_some(),
        "the purchase went through"
    );
    same_sick_days(&bought, "ordinary purchase");

    let mut undone = sick_day_household();
    undone.begin_admin().unwrap();
    same_sick_days(&undone, "admin open");
    undone
        .admin_apply(terri_core::admin::AdminChange {
            edits: vec![terri_core::admin::AdminEdit::SetFunds { cents: 123_456 }],
        })
        .expect("applies");
    undone.admin_undo().expect("undoes");
    undone.end_admin();
    same_sick_days(&undone, "admin Undo");
    assert_eq!(undone.world_hash(), control.world_hash(), "admin Undo");
}

#[test]
fn view_revision_tracks_names_edits_and_adoption_without_failed_operation_churn() {
    let mut sim = Sim::new_from_shipped_lot();
    let mut previous = sim.rooms_revision();
    pave(&mut sim, 4);
    assert!(sim.rooms_revision() > previous);
    previous = sim.rooms_revision();
    sim.begin_build().unwrap();
    assert!(sim.rooms_revision() > previous);
    previous = sim.rooms_revision();
    sim.stage_room_name(RoomSelection::Outside, "Garden".into())
        .unwrap();
    assert!(sim.rooms_revision() > previous);
    previous = sim.rooms_revision();
    assert!(sim
        .stage_room_name(RoomSelection::Outside, "".into())
        .is_err());
    assert_eq!(sim.rooms_revision(), previous);
    issue(
        &mut sim,
        SimCommand::SetFloor {
            x: u32::MAX,
            y: 0,
            covering: 4,
        },
    );
    assert_eq!(sim.rooms_revision(), previous);
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(sim.rooms_revision(), previous);
    sim.commit_build_with_access_ack(review.token).unwrap();
    assert!(sim.rooms_revision() > previous);
    previous = sim.rooms_revision();
    sim.cancel_build().unwrap();
    assert!(sim.rooms_revision() > previous);
    previous = sim.rooms_revision();
    let saved = sim.save_snapshot_v16();
    sim.load_snapshot_v16(saved).unwrap();
    assert!(sim.rooms_revision() > previous);
    previous = sim.rooms_revision();
    sim.end_build().unwrap();
    assert!(sim.rooms_revision() > previous);
}

fn enclosed_blank() -> Sim {
    let mut sim = Sim::new_with_lot(10, 8);
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 1,
            y0: 1,
            x1: 7,
            y1: 5,
            doorway: Some(WallLine {
                axis: EdgeAxis::Vertical,
                x: 8,
                y: 3,
            }),
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_room_result
        .unwrap()
        .reason
        .is_none());
    let saved = sim.save_snapshot_v16();
    sim.load_snapshot_v16(saved).unwrap();
    sim
}

#[test]
fn prepared_predecessors_preserve_sparse_overlap_and_refusal_atomicity() {
    let mut sim = enclosed_blank();
    let wall = |sim: &mut Sim, x, state| {
        for y in 1..=5 {
            issue(
                sim,
                SimCommand::SetWallEdge {
                    axis: EdgeAxis::Vertical,
                    x,
                    y,
                    state,
                },
            );
        }
    };
    sim.begin_build().unwrap();
    wall(&mut sim, 4, WallState::Wall);
    confirm(&mut sim);
    sim.end_build().unwrap();
    let old = sim.world.resource::<RoomMap>().clone();
    let a = match old.selection_at((1, 1)).unwrap() {
        RoomSelection::Room(id) => id,
        _ => panic!("enclosed A"),
    };
    let b = match old.selection_at((7, 1)).unwrap() {
        RoomSelection::Room(id) => id,
        _ => panic!("enclosed B"),
    };
    assert_ne!(a, b);
    sim.begin_build().unwrap();
    wall(&mut sim, 4, WallState::Open);
    wall(&mut sim, 3, WallState::Wall);
    wall(&mut sim, 6, WallState::Wall);
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(review.groups[0].change.kind, RoomChangeKind::Repartition);
    for (anchor, expected) in [((1, 1), vec![a]), ((3, 1), vec![a, b]), ((6, 1), vec![b])] {
        let mut actual = sim
            .build_component_predecessors(review.token, anchor)
            .unwrap();
        actual.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(actual, expected);
    }
    let baseline = sim.save_snapshot_v16();
    let draft = save::v17::capture(&sim);
    let bad = RoomChoices {
        inheritance: BTreeMap::from([((1, 1), Some(b))]),
        ..Default::default()
    };
    assert_eq!(
        sim.prepare_build_commit(bad),
        Err(BuildCommitError::Room(RoomError::InvalidChoice))
    );
    assert_eq!(sim.save_snapshot_v16(), baseline);
    assert_eq!(save::v17::capture(&sim), draft);
    assert_eq!(sim.validate_build_token(review.token), Ok(()));
    assert_eq!(
        sim.build_component_predecessors(review.token, (0, 0)),
        Err(BuildCommitError::InvalidRoom)
    );
    sim.discard_build_review().unwrap();
    assert_eq!(
        sim.build_component_predecessors(review.token, (1, 1)),
        Err(BuildCommitError::StaleToken)
    );
}

#[test]
fn prepared_report_people_keep_raw_indices_across_sparse_reused_entity_slots() {
    use terri_core::{chores::SavedChores, Position, SimId, SimName};
    let mut sim = Sim::new_with_lot(10, 8);
    for x in [2, 3] {
        issue(
            &mut sim,
            SimCommand::SetFloor {
                x,
                y: 2,
                covering: 4,
            },
        );
    }
    let _retained = sim.world.spawn_empty().id();
    let hole = sim.world.spawn_empty().id();
    sim.world.despawn(hole);
    let person = sim.spawn_agent(Position { x: 1., y: 2. }, 80.);
    assert_eq!(person.index_u32(), hole.index_u32());
    let stable = sim.world.get::<SimId>(person).unwrap().0;
    assert_ne!(person.index_u32(), stable);
    sim.world
        .entity_mut(person)
        .insert(SimName("Index witness".into()));
    crate::chores::ensure(&mut sim.world);
    {
        let mut chores = sim.world.resource_mut::<SavedChores>();
        chores.board_enabled = false;
        chores.floors = vec![(22, 800), (23, 800)];
    }
    issue(
        &mut sim,
        SimCommand::CleanChore {
            agent: person.index_u32(),
            key: terri_core::chores::ChoreKey {
                kind: terri_core::chores::ChoreKind::Floors,
                target: 0,
            },
        },
    );
    for _ in 0..20 {
        if !sim.world.resource::<SavedChores>().tasks.is_empty() {
            break;
        }
        sim.tick();
    }
    assert_eq!(
        sim.world.resource::<SavedChores>().tasks[0].cells,
        vec![22, 23]
    );
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 3,
            y0: 1,
            x1: 5,
            y1: 3,
            doorway: Some(WallLine {
                axis: EdgeAxis::Vertical,
                x: 6,
                y: 2,
            }),
        },
    );
    assert!(sim
        .world
        .resource::<crate::placement::LotEditState>()
        .last_room_result
        .unwrap()
        .reason
        .is_none());
    let review = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    let people: Vec<_> = review
        .duties
        .replanned_people
        .iter()
        .chain(&review.duties.unavailable_people)
        .copied()
        .collect();
    assert_eq!(people, vec![person.index_u32()]);
    let prepared = sim
        .world
        .resource::<BuildTransaction>()
        .prepared
        .as_ref()
        .unwrap();
    let candidate = crate::dining::entity(&prepared.candidate.world, people[0]).unwrap();
    assert_ne!(
        person, candidate,
        "restoration need not preserve Entity generations"
    );
    assert_eq!(
        prepared.candidate.world.get::<SimId>(candidate).unwrap().0,
        stable
    );
    assert_eq!(
        prepared.candidate.world.get::<SimName>(candidate),
        sim.world.get::<SimName>(person)
    );
    assert_eq!(sim.validate_build_token(review.token), Ok(()));
}

#[test]
fn split_remerge_and_lost_review_use_final_token_bound_geometry() {
    let mut sim = enclosed_blank();
    sim.begin_build().unwrap();
    let original = sim.save_snapshot_v16();
    for y in 1..=5 {
        issue(
            &mut sim,
            SimCommand::SetWallEdge {
                axis: EdgeAxis::Vertical,
                x: 4,
                y,
                state: if y == 3 {
                    WallState::Doorway
                } else {
                    WallState::Wall
                },
            },
        );
        assert!(sim
            .world()
            .resource::<crate::placement::LotEditState>()
            .last_wall_result
            .unwrap()
            .reason
            .is_none());
    }
    let split = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(split.groups.len(), 1);
    assert_eq!(split.groups[0].change.kind, RoomChangeKind::Split);
    for anchor in &split.groups[0].change.final_anchors {
        assert!(!sim
            .build_component_tiles(split.token, *anchor)
            .unwrap()
            .is_empty());
    }
    for y in 1..=5 {
        issue(
            &mut sim,
            SimCommand::SetWallEdge {
                axis: EdgeAxis::Vertical,
                x: 4,
                y,
                state: WallState::Open,
            },
        );
    }
    assert_eq!(
        sim.validate_build_token(split.token),
        Err(BuildCommitError::StaleToken)
    );
    confirm(&mut sim);
    assert_eq!(sim.save_snapshot_v16().rooms, original.rooms);
    issue(
        &mut sim,
        SimCommand::SetWallEdge {
            axis: EdgeAxis::Vertical,
            x: 8,
            y: 3,
            state: WallState::Open,
        },
    );
    let lost = sim.prepare_build_commit(RoomChoices::default()).unwrap();
    assert_eq!(lost.groups[0].change.kind, RoomChangeKind::LostEnclosure);
    assert_eq!(lost.groups[0].former_tiles.len(), 35);
    assert!(lost.groups[0].openings.contains(&WallLine {
        axis: EdgeAxis::Vertical,
        x: 8,
        y: 3
    }));
    assert!(lost.groups[0].change.final_anchors.is_empty());
    sim.commit_build(lost.token).unwrap();
    assert!(sim.world().resource::<RoomMap>().component_ids.is_empty());
}

#[test]
fn unchanged_walls_with_moved_counter_reconcile_surface_membership() {
    let mut sim = Sim::new_from_shipped_lot();
    crate::chores::ensure(sim.world_mut());
    let object = sim
        .world_mut()
        .query::<(Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| sim.world().resource::<Content>().0.object(o.0).id == "counter")
        .unwrap()
        .0;
    let at = *sim.world().get::<terri_core::Position>(object).unwrap();
    let old = sim
        .world()
        .resource::<RoomMap>()
        .selection_at((at.x as u32, at.y as u32))
        .unwrap();
    let facing = sim
        .world()
        .get::<terri_core::ObjectFacing>(object)
        .unwrap()
        .0;
    let destination = (0..16)
        .flat_map(|y| (0..19).map(move |x| (x, y)))
        .find(|tile| {
            sim.world()
                .resource::<RoomMap>()
                .selection_at(*tile)
                .is_some_and(|room| room != old)
                && crate::placement::validate_placement(
                    sim.world(),
                    object.index_u32(),
                    *tile,
                    facing,
                )
                .is_ok()
        })
        .unwrap();
    sim.begin_build().unwrap();
    let rooms = sim.save_snapshot_v16().rooms;
    issue(
        &mut sim,
        SimCommand::PlaceObject {
            object: object.index_u32(),
            x: destination.0,
            y: destination.1,
            facing,
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_result
        .unwrap()
        .reason
        .is_none());
    let review = confirm(&mut sim);
    assert_eq!(sim.save_snapshot_v16().rooms, rooms);
    let new = sim
        .world()
        .resource::<RoomMap>()
        .selection_at(destination)
        .unwrap();
    assert_ne!(new, old);
    assert!(review.duties.duties.iter().any(|d| d.key.kind
        == terri_core::chores::ChoreKind::CounterSurfaces
        && d.key.target == new.key()));
}

#[test]
fn mixed_journal_replays_books_furniture_floor_money_and_land_exactly() {
    use terri_core::command::BookCommand;
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(terri_core::Funds::from_dollars(100000));
    sim.begin_build().unwrap();
    let baseline = sim.save_snapshot_v16();
    pave(&mut sim, 4);
    let pack = sim.world().resource::<Content>().0;
    let definition = pack.find("armchair").unwrap();
    let facing = pack.object(definition).base_facing;
    let placement = crate::placement::purchase::Purchase {
        definition: definition.0,
        x: 16,
        y: 13,
        facing,
    };
    assert!(crate::placement::purchase::validate_purchase(sim.world(), placement).is_ok());
    issue(
        &mut sim,
        SimCommand::BuyObjectInColourway {
            definition: definition.0,
            x: 16,
            y: 13,
            facing,
            colourway: 0,
        },
    );
    let bought = sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_purchase_result
        .unwrap()
        .object
        .unwrap();
    issue(
        &mut sim,
        SimCommand::SetColourway {
            object: bought,
            colourway: 1,
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_colourway_result
        .unwrap()
        .reason
        .is_none());
    issue(
        &mut sim,
        SimCommand::PlaceObject {
            object: bought,
            x: 17,
            y: 14,
            facing,
        },
    );
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_result
        .unwrap()
        .reason
        .is_none());
    let quote = sim.book_purchase_quote().unwrap();
    issue(
        &mut sim,
        SimCommand::Book(BookCommand::AutoPurchase {
            quote: quote.clone(),
        }),
    );
    let before_reject = save::v17::capture(&sim);
    let journal_count = sim.world.resource::<BuildTransaction>().journal.len();
    let receipt_sequence = sim.world.resource::<crate::books::BookFeedback>().sequence;
    issue(
        &mut sim,
        SimCommand::Book(BookCommand::AutoPurchase { quote }),
    );
    assert_eq!(save::v17::capture(&sim), before_reject);
    assert_eq!(
        sim.world.resource::<BuildTransaction>().journal.len(),
        journal_count
    );
    assert_eq!(
        sim.world.resource::<crate::books::BookFeedback>().sequence,
        receipt_sequence + 1,
        "refusal feedback is transient, not an identity allocation"
    );
    let copy = sim.take_book_results().iter().find_map(|r| r.copy).unwrap();
    issue(
        &mut sim,
        SimCommand::Book(BookCommand::Transfer { copy, shelf: None }),
    );
    let shelf = sim
        .book_copies()
        .iter()
        .find(|c| c.id.0 == copy)
        .unwrap()
        .home
        .unwrap()
        .shelf
        .0 as u32;
    let sale = sim.book_sale_quote(shelf).unwrap();
    issue(
        &mut sim,
        SimCommand::Book(BookCommand::Sell { quote: sale }),
    );
    issue(&mut sim, SimCommand::SellObject { object: bought });
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_sale_result
        .unwrap()
        .reason
        .is_none());
    issue(&mut sim, SimCommand::BuyLand { side: 0 });
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_land_result
        .unwrap()
        .reason
        .is_none());
    issue(&mut sim, SimCommand::BuyLand { side: 2 });
    assert!(sim
        .world()
        .resource::<crate::placement::LotEditState>()
        .last_land_result
        .unwrap()
        .reason
        .is_none());
    let draft = save::v17::capture(&sim).legacy;
    assert_eq!(sim.save_snapshot_v16(), baseline);
    confirm(&mut sim);
    let after = sim.save_snapshot_v16();
    assert_eq!(
        after.legacy.legacy.legacy.funds_cents,
        draft.legacy.legacy.legacy.funds_cents
    );
    assert_eq!(
        after.legacy.legacy.legacy.lot_frame,
        draft.legacy.legacy.legacy.lot_frame
    );
    assert_eq!(
        after.legacy.legacy.legacy.legacy.legacy.legacy.legacy.books,
        draft.legacy.legacy.legacy.legacy.legacy.legacy.legacy.books
    );
    assert_eq!(
        after
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .legacy
            .world
            .entities,
        draft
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
    );
    assert_eq!(
        after.rooms.records.iter().map(|r| r.id).collect::<Vec<_>>(),
        baseline
            .rooms
            .records
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>()
    );
    sim.load_snapshot_v16(after.clone()).unwrap();
    assert_eq!(sim.save_snapshot_v16(), after);
}

#[test]
fn paving_grass_reconciles_new_outside_duty_without_new_room_ids() {
    let mut sim = Sim::new_from_shipped_lot();
    sim.begin_build().unwrap();
    let rooms = sim.save_snapshot_v16().rooms;
    let key = terri_core::chores::ChoreKey {
        kind: terri_core::chores::ChoreKind::Floors,
        target: 0,
    };
    assert!(!crate::chores::keys(sim.world()).contains(&key));
    pave(&mut sim, 4);
    let review = confirm(&mut sim);
    assert_eq!(sim.save_snapshot_v16().rooms, rooms);
    assert!(crate::chores::keys(sim.world()).contains(&key));
    assert!(review.duties.duties.iter().any(|d| d.key == key));
}

#[test]
fn no_net_and_rename_confirm_preserve_admitted_stale_group_need() {
    for rename in [false, true] {
        let mut sim = Sim::new_from_shipped_lot();
        crate::chores::ensure(sim.world_mut());
        sim.flush_commands();
        {
            let mut state = sim
                .world_mut()
                .resource_mut::<terri_core::chores::SavedChores>();
            assert!(state.surfaces.is_empty());
            assert!(state.tasks.is_empty());
            let episode = state
                .episodes
                .iter_mut()
                .find(|e| e.key.kind.grouped())
                .unwrap();
            assert!(!episode.settled);
            episode.needed = true;
            episode.decision = Some(false);
            episode.outcome = terri_core::chores::DutyOutcome::Skipped;
        }
        let baseline = sim.save_snapshot_v16();
        sim.load_snapshot_v16(baseline.clone())
            .expect("stale daily need is admitted current state");
        assert_eq!(sim.save_snapshot_v16(), baseline);
        let chores = sim
            .world()
            .resource::<terri_core::chores::SavedChores>()
            .clone();
        let rng = sim.world().resource::<terri_core::SimRng>().clone();
        sim.begin_build().unwrap();
        if rename {
            sim.stage_room_name(RoomSelection::Outside, "Garden".into())
                .unwrap();
        }
        confirm(&mut sim);
        assert_eq!(
            sim.world().resource::<terri_core::chores::SavedChores>(),
            &chores
        );
        assert_eq!(sim.world().resource::<terri_core::SimRng>(), &rng);
        if !rename {
            assert_eq!(sim.save_snapshot_v16(), baseline);
        }
    }
}

fn social_lot() -> (Sim, Entity, Entity, u32) {
    let mut sim = Sim::new_with_lot(10, 10);
    let pack = sim.world().resource::<Content>().0;
    let chat = pack
        .social
        .iter()
        .position(|action| !crate::fights::is_fight(action))
        .expect("pack includes a casual chat") as u32;
    let mut spawn = |x: f32, y: f32| {
        let id = sim
            .world_mut()
            .resource_mut::<terri_core::SimIdAllocator>()
            .issue();
        sim.world_mut()
            .spawn((
                terri_core::Agent,
                id,
                terri_core::Position { x, y },
                terri_core::Needs::all_at(90.),
                terri_core::Relationships::default(),
            ))
            .id()
    };
    let a = spawn(2., 2.);
    let b = spawn(7., 2.);
    (sim, a, b, chat)
}

#[test]
fn obstructed_autonomous_conversation_approach_still_confirms_build() {
    let (mut sim, a, b, chat) = social_lot();
    crate::social_episode::requests::enqueue(
        sim.world_mut(),
        a,
        b,
        chat,
        crate::social_episode::requests::ConversationOrigin::Autonomous,
    )
    .expect("autonomous chat enqueues");
    crate::social_episode::requests::before_movement(sim.world_mut());
    assert_eq!(
        sim.world()
            .resource::<crate::social_episode::SocialEpisodes>()
            .rendezvous
            .get(&b),
        Some(&a)
    );
    assert!(sim.world().get::<terri_core::Path>(a).is_some());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_some());

    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    confirm(&mut sim);
    sim.end_build().unwrap();
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
    assert!(sim.world().get::<terri_core::Target>(a).is_none());
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);
}

#[test]
fn obstructed_player_talk_and_fight_approaches_still_confirm_build() {
    // Subcase 1: player TalkTo order blocked by BuildRoom.
    let (mut sim, a, b, chat) = social_lot();
    issue(
        &mut sim,
        SimCommand::TalkTo {
            agent: a.index_u32(),
            target: b.index_u32(),
            interaction: chat,
        },
    );
    sim.tick();
    assert_eq!(
        sim.world()
            .resource::<crate::social_episode::SocialEpisodes>()
            .rendezvous
            .get(&b),
        Some(&a)
    );
    assert!(crate::social_episode::execution_order(sim.world(), a).is_some());
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    confirm(&mut sim);
    sim.end_build().unwrap();
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
    assert!(sim
        .action_events_since(0)
        .events
        .iter()
        .any(|event| event.phase == "failed"
            && event.reason.as_deref() == Some("The route was blocked by a building change.")));
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);

    // Subcase 2: system fight approach blocked by BuildRoom.
    let (mut sim, a, b, _) = social_lot();
    let fight = sim
        .world()
        .resource::<Content>()
        .0
        .social
        .iter()
        .position(crate::fights::is_fight)
        .expect("pack includes a fight interaction") as u32;
    let steps = sim
        .world()
        .resource::<terri_core::TileGrid>()
        .find_path_adjacent_to_tile((2, 2), (7, 2))
        .expect("open route between agents");
    crate::social_episode::commit_autonomous(sim.world_mut(), a, b, fight, steps);
    assert_eq!(
        sim.world()
            .resource::<crate::social_episode::SocialEpisodes>()
            .rendezvous
            .get(&b),
        Some(&a)
    );
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    confirm(&mut sim);
    sim.end_build().unwrap();
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .executions
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);

    // Subcase 3: system-ordered fight (ExecutionOwner::System(Some(id))) blocked by BuildRoom.
    let (mut sim, a, b, _) = social_lot();
    let order_id = trigger_system_fight(&mut sim, a, b);
    assert_eq!(
        sim.world()
            .resource::<crate::social_episode::SocialEpisodes>()
            .rendezvous
            .get(&b),
        Some(&a)
    );
    assert_eq!(
        crate::social_episode::request_order_id(sim.world(), a),
        Some(order_id)
    );
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    confirm(&mut sim);
    sim.end_build().unwrap();
    assert!(sim
        .world()
        .get::<terri_core::IntentQueue>(a)
        .is_none_or(|q| q.order(order_id).is_none()));
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .executions
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);
}

fn trigger_system_fight(sim: &mut Sim, a: Entity, b: Entity) -> u64 {
    let affected = *sim.world().get::<terri_core::SimId>(a).unwrap();
    let responsible = *sim.world().get::<terri_core::SimId>(b).unwrap();
    crate::social_conflicts::remember(
        sim.world_mut(),
        affected,
        responsible,
        terri_core::save_v20::GrievanceKind::PrivacyStart,
        terri_core::save_v20::GrievanceSubject::None,
        0.25,
    );
    let mut pack = sim.world().resource::<Content>().0.clone();
    pack.tuning.fight_chance_per_tick = 1.;
    let fight = crate::fights::fight_index(&pack).unwrap();
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
    crate::fights::provoke(sim.world_mut());
    let id = sim
        .world()
        .get::<terri_core::IntentQueue>(a)
        .unwrap()
        .entries()
        .iter()
        .find(|entry| entry.intent.object == b && entry.intent.interaction == fight)
        .unwrap()
        .id;
    crate::social_episode::maintain(sim.world_mut());
    id
}

#[test]
fn revalidate_routes_clears_obstructed_autonomous_and_system_fight_approaches() {
    // Autonomous conversation approach cleared by revalidate_routes alone (no maintain pass).
    let (mut sim, a, b, chat) = social_lot();
    crate::social_episode::requests::enqueue(
        sim.world_mut(),
        a,
        b,
        chat,
        crate::social_episode::requests::ConversationOrigin::Autonomous,
    )
    .expect("autonomous chat enqueues");
    crate::social_episode::requests::before_movement(sim.world_mut());
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    crate::world_geometry::revalidate_routes(sim.world_mut());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::social_episode::requests::ConversationRequests>()
        .requests
        .is_empty());
    assert!(sim.world().get::<terri_core::Target>(a).is_none());
    assert!(sim.world().get::<terri_core::Path>(a).is_none());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());

    // System-ordered fight (ExecutionOwner::System(Some(order_id))) cleared by revalidate_routes alone.
    let (mut sim, a, b, _) = social_lot();
    let order_id = trigger_system_fight(&mut sim, a, b);
    assert_eq!(
        crate::social_episode::request_order_id(sim.world(), a),
        Some(order_id)
    );
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    crate::world_geometry::revalidate_routes(sim.world_mut());
    assert!(sim
        .world()
        .get::<terri_core::IntentQueue>(a)
        .is_none_or(|q| q.order(order_id).is_none()));
    assert!(!sim
        .world()
        .resource::<crate::fights::Fights>()
        .owns_order(a, order_id));
    assert!(!sim
        .world()
        .resource::<crate::social_conflicts::State>()
        .pending_fights
        .contains_key(&a));
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .executions
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);

    // Subcase 3: System(None) execution approach cleared by revalidate_routes alone
    // (guards execution::detach_obstructed directly without social_episode::maintain).
    let (mut sim, a, b, _) = social_lot();
    let fight = crate::fights::fight_index(sim.world().resource::<Content>().0).unwrap();
    let target = terri_core::Target {
        object: b,
        interaction: fight,
    };
    let steps = sim
        .world()
        .resource::<terri_core::TileGrid>()
        .find_path((1, 1), (8, 1))
        .unwrap();
    sim.world_mut()
        .entity_mut(a)
        .insert((target, terri_core::Path { steps, cursor: 0 }));
    sim.world_mut().entity_mut(b).insert(terri_core::Reserved);
    {
        let mut episodes = sim
            .world_mut()
            .resource_mut::<crate::social_episode::SocialEpisodes>();
        episodes.executions.insert(
            a,
            crate::social_episode::Execution {
                recipient: b,
                interaction: fight,
                owner: crate::social_episode::ExecutionOwner::System(None),
                phase: crate::social_episode::ExecutionPhase::Approaching,
                admitted: true,
            },
        );
        episodes.rendezvous.insert(b, a);
    }
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    crate::world_geometry::revalidate_routes(sim.world_mut());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .executions
        .is_empty());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);

    // Subcase 4: bare rendezvous + Target + Reserved (no Execution, no ConversationRequest)
    // cleared by revalidate_routes alone (guards cancel_obstructed_approach fallback).
    let (mut sim, a, b, chat) = social_lot();
    let steps = sim
        .world()
        .resource::<terri_core::TileGrid>()
        .find_path((1, 1), (8, 1))
        .unwrap();
    sim.world_mut().entity_mut(a).insert((
        terri_core::Target {
            object: b,
            interaction: chat,
        },
        terri_core::Path { steps, cursor: 0 },
    ));
    sim.world_mut().entity_mut(b).insert(terri_core::Reserved);
    sim.world_mut()
        .resource_mut::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .insert(b, a);
    sim.begin_build().unwrap();
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: 6,
            y0: 1,
            x1: 8,
            y1: 3,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        None
    );
    crate::world_geometry::revalidate_routes(sim.world_mut());
    assert!(sim
        .world()
        .resource::<crate::social_episode::SocialEpisodes>()
        .rendezvous
        .is_empty());
    assert!(sim.world().get::<terri_core::Reserved>(b).is_none());
}

#[test]
fn build_refuses_wall_between_seated_diner_and_their_chair() {
    let mut sim = Sim::new_from_shipped_lot();
    let people: Vec<Entity> = sim
        .world_mut()
        .query_filtered::<Entity, With<terri_core::Agent>>()
        .iter(sim.world())
        .collect();
    let person = people[0];
    for other in people.iter().skip(1) {
        sim.world_mut()
            .entity_mut(*other)
            .insert(terri_core::AtWork {
                remaining_ticks: 10_000,
            });
    }
    let pack = sim.world().resource::<Content>().0;
    let table = sim
        .world_mut()
        .query::<(Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| pack.object(o.0).id == "dining_table")
        .unwrap()
        .0;
    let sit = pack
        .object(sim.world().get::<terri_core::SmartObject>(table).unwrap().0)
        .interactions
        .iter()
        .position(|a| a.id == "sit_properly")
        .unwrap() as u32;
    issue(
        &mut sim,
        SimCommand::UseObjectFirst {
            agent: person.index_u32(),
            object: table.index_u32(),
            interaction: sit,
        },
    );
    let seated = (0..120).any(|_| {
        sim.tick();
        sim.world()
            .get::<crate::seating::PhysicalClaim>(person)
            .is_some()
            && sim.world().get::<terri_core::Path>(person).is_none()
            && sim.world().get::<terri_core::Eating>(person).is_some()
    });
    assert!(seated, "the resident sat down at the dining table");
    let chair = sim
        .world()
        .get::<crate::seating::PhysicalClaim>(person)
        .unwrap()
        .furniture;
    let sim_pos = *sim.world().get::<terri_core::Position>(person).unwrap();
    let chair_pos = *sim.world().get::<terri_core::Position>(chair).unwrap();
    let (sx, sy) = (sim_pos.x.round() as i32, sim_pos.y.round() as i32);
    let (cx, cy) = (chair_pos.x.round() as i32, chair_pos.y.round() as i32);
    let (axis, wx, wy) = if sx == cx {
        (EdgeAxis::Horizontal, sx as u32, sy.max(cy) as u32)
    } else {
        (EdgeAxis::Vertical, sx.max(cx) as u32, sy as u32)
    };

    sim.begin_build().unwrap();
    assert_eq!(
        wall_refusal(&mut sim, axis, wx, wy, WallState::Wall),
        Some(crate::placement::PlacementRefusal::InUse)
    );
    issue(
        &mut sim,
        SimCommand::BuildRoom {
            x0: sx as u32,
            y0: sy as u32,
            x1: sx as u32,
            y1: sy as u32,
            doorway: None,
        },
    );
    assert_eq!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_room_result
            .unwrap()
            .reason,
        Some(crate::placement::PlacementRefusal::InUse)
    );
    confirm(&mut sim);
    sim.end_build().unwrap();
    let saved = sim.save_snapshot_v42();
    let mut restored = Sim::new_with_lot(1, 1);
    restored.load_snapshot_v42(saved.clone()).unwrap();
    assert_eq!(restored.save_snapshot_v42(), saved);
}

fn edge_between(a: (i32, i32), b: (i32, i32)) -> (EdgeAxis, u32, u32) {
    if a.0 == b.0 {
        (EdgeAxis::Horizontal, a.0 as u32, a.1.max(b.1) as u32)
    } else {
        (EdgeAxis::Vertical, a.0.max(b.0) as u32, a.1 as u32)
    }
}

type ChairSpot = (Entity, u8, (i32, i32));

fn dining_table_and_two_chairs(sim: &mut Sim) -> (Entity, [ChairSpot; 2]) {
    let pack = sim.world().resource::<Content>().0;
    let table = sim
        .world_mut()
        .query::<(Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .find(|(_, o)| pack.object(o.0).id == "dining_table")
        .unwrap()
        .0;
    let chairs: Vec<(Entity, u8, (i32, i32))> = sim
        .world_mut()
        .query::<(Entity, &terri_core::SmartObject)>()
        .iter(sim.world())
        .filter_map(|(chair, _)| {
            let (setting, _) = crate::dining::setting_for(sim.world(), table, chair)?;
            let pos = *sim.world().get::<terri_core::Position>(chair)?;
            let (cx, cy) = (pos.x.round() as i32, pos.y.round() as i32);
            let grid = sim.world().resource::<terri_core::TileGrid>();
            let ep = [(cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)]
                .into_iter()
                .find(|&(x, y)| {
                    grid.is_walkable(x, y)
                        && crate::dining::chair_contact(sim.world(), chair, (x, y))
                })?;
            Some((chair, setting, ep))
        })
        .collect();
    assert!(
        chairs.len() >= 2,
        "shipped lot must have two dining chairs with walkable contact endpoints"
    );
    (table, [chairs[0], chairs[1]])
}

fn card_session_fixture(
    sim: &mut Sim,
    table: Entity,
    p0: (Entity, Entity, u8, (i32, i32), bool),
    p1: (Entity, Entity, u8, (i32, i32), bool),
    phase: terri_core::card_games::SavedCardPhase,
) {
    let s0 = *sim.world().get::<terri_core::SimId>(p0.0).unwrap();
    let s1 = *sim.world().get::<terri_core::SimId>(p1.0).unwrap();
    let now = sim.world().resource::<terri_core::SimClock>().tick;
    sim.world_mut()
        .insert_resource(crate::card_games::CardGames {
            state: terri_core::card_games::SavedCardGames {
                next_session_id: 2,
                rng: terri_core::SimRng::from_seed(11),
                last_auto_end_tick: 0,
                sessions: vec![terri_core::card_games::SavedCardSession {
                    session_id: 1,
                    table: table.index_u32(),
                    host: s0,
                    phase,
                    start_tick: now,
                    end_tick: now + 200,
                    planned_duration: 200,
                    hand_number: 0,
                    hand_progress_ticks: 0,
                    dealer_index: 0,
                    last_winner: None,
                    participants: vec![
                        terri_core::card_games::SavedCardPlayer {
                            sim: s0,
                            chair: p0.1.index_u32(),
                            setting: p0.2,
                            endpoint: p0.3,
                            seated: p0.4,
                            hands_won: 0,
                            friendship_gained_milli: 0,
                        },
                        terri_core::card_games::SavedCardPlayer {
                            sim: s1,
                            chair: p1.1.index_u32(),
                            setting: p1.2,
                            endpoint: p1.3,
                            seated: p1.4,
                            hands_won: 0,
                            friendship_gained_milli: 0,
                        },
                    ],
                    last_reaction: None,
                    cheat_attempted: false,
                    resolved_cheat: None,
                    autonomous: false,
                }],
                distrust: Vec::new(),
            },
            feedback: None,
        });
}

#[test]
fn build_refuses_wall_between_seated_card_player_or_gathering_diner_and_chair() {
    let mut sim = Sim::new_from_shipped_lot();
    let (table, [(c0, s0, ep0), (c1, s1, ep1)]) = dining_table_and_two_chairs(&mut sim);
    let people: Vec<Entity> = sim
        .world_mut()
        .query_filtered::<Entity, With<terri_core::Agent>>()
        .iter(sim.world())
        .collect();
    let (p0, p1) = (people[0], people[1]);
    for person in [p0, p1] {
        sim.world_mut()
            .entity_mut(person)
            .remove::<(terri_core::Path, terri_core::Target)>();
    }
    sim.world_mut().entity_mut(p0).insert(terri_core::Position {
        x: ep0.0 as f32,
        y: ep0.1 as f32,
    });
    sim.world_mut().entity_mut(p1).insert(terri_core::Position {
        x: ep1.0 as f32,
        y: ep1.1 as f32,
    });
    let c0_pos = *sim.world().get::<terri_core::Position>(c0).unwrap();
    let (axis, wx, wy) = edge_between(ep0, (c0_pos.x.round() as i32, c0_pos.y.round() as i32));

    // Seated card-game player.
    card_session_fixture(
        &mut sim,
        table,
        (p0, c0, s0, ep0, true),
        (p1, c1, s1, ep1, true),
        terri_core::card_games::SavedCardPhase::Playing,
    );
    sim.begin_build().unwrap();
    assert_eq!(
        wall_refusal(&mut sim, axis, wx, wy, WallState::Wall),
        Some(crate::placement::PlacementRefusal::InUse),
        "Build mode must refuse a wall between a seated card-game player and their chair"
    );
    sim.end_build().unwrap();

    // Seated gathering diner.
    sim.world_mut()
        .remove_resource::<crate::card_games::CardGames>();
    let sim0 = *sim.world().get::<terri_core::SimId>(p0).unwrap();
    let now = sim.world().resource::<terri_core::SimClock>().tick;
    sim.world_mut()
        .insert_resource(crate::gatherings::Gatherings {
            state: terri_core::neighborhood::SavedGatherings {
                next_id: 2,
                active: Some(terri_core::neighborhood::SavedGathering {
                    id: 1,
                    title: "Dinner".into(),
                    host: sim0,
                    phase: terri_core::neighborhood::GatheringPhase::Active,
                    created_tick: now,
                    start_tick: now,
                    end_tick: now + 200,
                    food_cost_cents: 0,
                    dinner_called_tick: Some(now),
                    dinners_served: 1,
                    extra_dinners_served: 0,
                    guests: Vec::new(),
                    activity_notes: Vec::new(),
                }),
                on_lot_visitors: Vec::new(),
                history: Vec::new(),
                rng: terri_core::SimRng::from_seed(13),
            },
            runtime: terri_core::neighborhood::SavedGatheringRuntime {
                diners: vec![terri_core::neighborhood::SavedGatheringDiner {
                    sim: sim0,
                    chair: Some(c0.index_u32()),
                    table: Some(table.index_u32()),
                    endpoint: ep0,
                    seated: true,
                    remaining_ticks: 50,
                    total_ticks: 50,
                    face_target: (c0_pos.x.round() as i32, c0_pos.y.round() as i32),
                }],
                last_auto_start_tick: 0,
            },
            feedback: None,
        });
    sim.begin_build().unwrap();
    assert_eq!(
        wall_refusal(&mut sim, axis, wx, wy, WallState::Wall),
        Some(crate::placement::PlacementRefusal::InUse),
        "Build mode must refuse a wall between a seated gathering diner and their chair"
    );
    sim.end_build().unwrap();
}

#[test]
fn build_reconciles_unseated_card_player_when_wall_blocks_chair_or_route() {
    for block_chair_contact in [true, false] {
        let mut sim = Sim::new_from_shipped_lot();
        let (table, [(c0, s0, ep0), (c1, s1, ep1)]) = dining_table_and_two_chairs(&mut sim);
        let people: Vec<Entity> = sim
            .world_mut()
            .query_filtered::<Entity, With<terri_core::Agent>>()
            .iter(sim.world())
            .collect();
        let (p0, p1) = (people[0], people[1]);
        for person in [p0, p1] {
            sim.world_mut()
                .entity_mut(person)
                .remove::<(terri_core::Path, terri_core::Target)>();
        }
        let start = {
            let grid = sim.world().resource::<terri_core::TileGrid>();
            (0..grid.width() as i32)
                .flat_map(|x| (0..grid.height() as i32).map(move |y| (x, y)))
                .find(|&(x, y)| {
                    (x, y) != ep0
                        && (x, y) != ep1
                        && grid.is_walkable(x, y)
                        && grid.find_path((x, y), ep1).is_some()
                })
                .expect("shipped lot has a walkable tile reaching chair 1")
        };
        let steps = sim
            .world()
            .resource::<terri_core::TileGrid>()
            .find_path(start, ep1)
            .unwrap();
        sim.world_mut().entity_mut(p0).insert(terri_core::Position {
            x: ep0.0 as f32,
            y: ep0.1 as f32,
        });
        sim.world_mut().entity_mut(p1).insert((
            terri_core::Position {
                x: start.0 as f32,
                y: start.1 as f32,
            },
            terri_core::Path { steps, cursor: 0 },
        ));
        card_session_fixture(
            &mut sim,
            table,
            (p0, c0, s0, ep0, true),
            (p1, c1, s1, ep1, false),
            terri_core::card_games::SavedCardPhase::Gathering,
        );
        let c1_pos = *sim.world().get::<terri_core::Position>(c1).unwrap();
        let (cx1, cy1) = (c1_pos.x.round() as i32, c1_pos.y.round() as i32);
        sim.begin_build().unwrap();
        if block_chair_contact {
            let (axis, wx, wy) = edge_between(ep1, (cx1, cy1));
            assert_eq!(wall_refusal(&mut sim, axis, wx, wy, WallState::Wall), None);
        } else {
            let (w, h) = {
                let grid = sim.world().resource::<terri_core::TileGrid>();
                (grid.width() as i32, grid.height() as i32)
            };
            for neighbor in [
                (start.0 + 1, start.1),
                (start.0 - 1, start.1),
                (start.0, start.1 + 1),
                (start.0, start.1 - 1),
            ] {
                if neighbor.0 >= 0 && neighbor.0 < w && neighbor.1 >= 0 && neighbor.1 < h {
                    let (axis, wx, wy) = edge_between(start, neighbor);
                    assert_eq!(wall_refusal(&mut sim, axis, wx, wy, WallState::Wall), None);
                }
            }
        }
        confirm(&mut sim);
        sim.end_build().unwrap();
        assert!(
            sim.world()
                .resource::<crate::card_games::CardGames>()
                .state
                .sessions
                .is_empty(),
            "card session below MIN_PLAYERS must reconcile away; block_chair_contact={block_chair_contact}"
        );
        assert!(
            sim.world().get::<terri_core::Path>(p1).is_none(),
            "reconciled unseated walker path must be cleared; block_chair_contact={block_chair_contact}"
        );
        let saved = sim.save_snapshot_v42();
        let mut restored = Sim::new_with_lot(1, 1);
        restored.load_snapshot_v42(saved.clone()).unwrap();
        assert_eq!(restored.save_snapshot_v42(), saved);
    }
}

#[test]
fn build_checks_reading_journey_seat_only_while_reading() {
    let mut sim = Sim::new_from_shipped_lot();
    let (_, [(chair, _, ep), _]) = dining_table_and_two_chairs(&mut sim);
    let person = sim
        .world_mut()
        .query_filtered::<Entity, With<terri_core::Agent>>()
        .iter(sim.world())
        .next()
        .unwrap();
    let chair_pos = *sim.world().get::<terri_core::Position>(chair).unwrap();
    let (axis, wx, wy) = edge_between(ep, (chair_pos.x.round() as i32, chair_pos.y.round() as i32));
    sim.begin_build().unwrap();
    sim.world_mut()
        .entity_mut(chair)
        .insert(terri_core::Reserved);
    sim.world_mut()
        .entity_mut(person)
        .remove::<(terri_core::Path, terri_core::Target)>();
    sim.world_mut().entity_mut(person).insert((
        terri_core::Position {
            x: ep.0 as f32,
            y: ep.1 as f32,
        },
        crate::seating::PhysicalClaim {
            furniture: chair,
            seat: "seat".into(),
            target: terri_core::Target {
                object: chair,
                interaction: 0,
            },
            all: false,
        },
        crate::reading::ReadingJourney {
            origin: terri_core::Target {
                object: chair,
                interaction: 0,
            },
            order: None,
            copy: terri_core::books::BookCopyId(1),
            shelf: chair,
            seat: Some((chair, "seat".into())),
            stage: terri_core::save_v6::ReadingStage::Fetch,
            transfer_contact: None,
            reach_remaining: 0,
            elapsed: 0,
            work: 0.0,
            earned_satisfaction: 0.0,
            destination: ep,
            outcome: None,
            reward_contexts: Vec::new(),
        },
    ));
    assert_eq!(
        wall_refusal(&mut sim, axis, wx, wy, WallState::Wall),
        None,
        "a reader still fetching a book may have a wall placed beside their claimed chair"
    );
    assert_eq!(wall_refusal(&mut sim, axis, wx, wy, WallState::Open), None);
    sim.world_mut()
        .get_mut::<crate::reading::ReadingJourney>(person)
        .unwrap()
        .stage = terri_core::save_v6::ReadingStage::Read;
    assert_eq!(
        wall_refusal(&mut sim, axis, wx, wy, WallState::Wall),
        Some(crate::placement::PlacementRefusal::InUse),
        "Build mode must refuse a wall between a seated reader and their claimed chair"
    );
    sim.end_build().unwrap();
}

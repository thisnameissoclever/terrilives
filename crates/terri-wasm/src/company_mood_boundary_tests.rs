use super::*;
use terri_core::{
    admin::{AdminChange, AdminEdit},
    Relationships, SaveSnapshotV35, SavedCompanyMood, SimId, SimName,
};

macro_rules! wire {
    ($version:literal, $snapshot:expr) => {{
        let mut bytes = SAVE_MAGIC.to_vec();
        bytes.extend(u16::to_le_bytes($version));
        bytes.extend(postcard::to_allocvec($snapshot).unwrap());
        bytes
    }};
}

fn company_fixture(distance: f32) -> (SimHandle, SavedCompanyMood, SimId) {
    let mut source = SimHandle::new(36, 36);
    source.sim.world_mut().spawn_empty();
    let subject = source.sim.spawn_agent(Position { x: 2., y: 2. }, 70.);
    let companion = source.sim.spawn_agent(
        Position {
            x: 2. + distance,
            y: 2.,
        },
        70.,
    );
    let unnamed = source.sim.spawn_agent(Position { x: 12., y: 12. }, 70.);
    let subject_id = *source.sim.world().get::<SimId>(subject).unwrap();
    let companion_id = *source.sim.world().get::<SimId>(companion).unwrap();
    let unnamed_id = *source.sim.world().get::<SimId>(unnamed).unwrap();
    assert_ne!(subject.index_u32(), subject_id.0);
    assert_ne!(companion.index_u32(), companion_id.0);
    let mut feelings = Relationships::default();
    feelings.set(companion_id, 1.);
    source
        .sim
        .world_mut()
        .entity_mut(subject)
        .insert((SimName("Alex".into()), feelings));
    source
        .sim
        .world_mut()
        .entity_mut(companion)
        .insert(SimName("Sam".into()));
    source.sim.sync_render_buffer();

    (
        source,
        SavedCompanyMood {
            subject: subject_id,
            companion: companion_id,
            units: 17_000,
        },
        unnamed_id,
    )
}

fn mid_fade() -> (SimHandle, SaveSnapshotV35) {
    // 28 tiles apart in a 36x36 lot keeps both Sims beyond company radius
    // across all 17 fade ticks at walk_ticks_per_tile = 2.
    let (mut source, row, _) = company_fixture(28.);
    let mut snapshot = source.sim.save_snapshot_v35();
    snapshot.company_mood = vec![row];
    assert!(source.load_bytes(&wire!(35, &snapshot)));
    // A V35 file loads with no walk steps, no illness, no sick day, default
    // honesty, and no card games, and saves as the current version.
    assert_eq!(
        decode_current(&source.save_bytes())
            .previous
            .previous
            .previous
            .previous
            .previous
            .previous
            .previous,
        snapshot
    );
    (source, snapshot)
}

#[test]
fn company_fade_round_trips_and_replays_each_remaining_minute() {
    let (mut source, _) = mid_fade();
    let current = source.save_bytes();
    assert_eq!(
        &current[8..10],
        &terri_core::SAVE_SCHEMA_VERSION.to_le_bytes()
    );

    let mut loaded = SimHandle::new(1, 1);
    assert!(loaded.load_bytes(&current));
    assert_eq!(loaded.save_bytes(), current);
    assert_eq!(loaded.world_hash(), source.world_hash());
    for minute in 1..=17 {
        source.tick();
        loaded.tick();
        assert_eq!(loaded.world_hash(), source.world_hash());
        assert_eq!(loaded.save_bytes(), source.save_bytes());
        let saved = decode_current(&loaded.save_bytes());
        if minute < 17 {
            assert_eq!(saved.company_mood[0].units, 17_000 - minute * 1_000);
        } else {
            assert!(saved.company_mood.is_empty());
        }
    }

    let (nearby, _, _) = company_fixture(1.);
    let mut no_history = nearby.sim.save_snapshot_v35();
    no_history.company_mood.clear();
    assert!(loaded.load_bytes(&wire!(35, &no_history)));
    assert!(decode_current(&loaded.save_bytes()).company_mood.is_empty());
}

#[test]
fn old_envelopes_seed_company_from_saved_positions_without_aging() {
    for distance in [1., 8.] {
        let (source, row, _) = company_fixture(distance);
        let previous = [
            wire!(32, &source.sim.save_snapshot_v32()),
            wire!(32, &source.sim.save_snapshot_v33()),
            wire!(33, &source.sim.save_snapshot_v33()),
        ];
        let expected = if distance == 1. {
            vec![SavedCompanyMood {
                units: 30_000,
                ..row
            }]
        } else {
            Vec::new()
        };
        let mut loaded = SimHandle::new(1, 1);
        for bytes in previous {
            assert!(loaded.load_bytes(&bytes));
            let current = decode_current(&loaded.save_bytes());
            assert_eq!(current.company_mood, expected);
            assert_eq!(
                current
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous
                    .previous,
                source.sim.save_snapshot_v33()
            );
        }
    }
}

#[test]
fn reserved_v34_cannot_load_through_current_or_historical_routes() {
    let (mut live, current) = mid_fade();
    let original = live.save_bytes();
    let hash = live.world_hash();
    let mut walk_preview = wire!(34, &current.previous);
    walk_preview.push(0); // An empty WALK vector following the V33 payload.
    for bytes in [
        wire!(34, &current),
        wire!(34, &current.previous),
        walk_preview,
    ] {
        assert!(!live.load_bytes(&bytes));
        assert_eq!(live.save_bytes(), original);
        assert_eq!(live.world_hash(), hash);
    }
}

#[test]
fn malformed_company_rows_leave_the_running_game_unchanged() {
    let (mut live, _) = mid_fade();
    let original = live.save_bytes();
    let hash = live.world_hash();
    let (mut fixture, row, unnamed) = company_fixture(1.);
    let snapshot = fixture.sim.save_snapshot_v35();
    let reverse = SavedCompanyMood {
        subject: row.companion,
        companion: row.subject,
        ..row
    };
    let cases = [
        vec![SavedCompanyMood { units: 0, ..row }],
        vec![SavedCompanyMood {
            units: 40_001,
            ..row
        }],
        vec![SavedCompanyMood {
            companion: row.subject,
            ..row
        }],
        vec![SavedCompanyMood {
            subject: SimId(u32::MAX),
            ..row
        }],
        vec![SavedCompanyMood {
            companion: unnamed,
            ..row
        }],
        vec![reverse],
        vec![row, row],
    ];
    for rows in cases {
        let mut invalid = snapshot.clone();
        invalid.company_mood = rows;
        assert!(
            !live.load_bytes(&wire!(35, &invalid)),
            "{:?}",
            invalid.company_mood
        );
        assert_eq!(live.save_bytes(), original);
        assert_eq!(live.world_hash(), hash);
    }
    // Both directions qualify, so reversing their order is the only defect.
    let companion = terri_sim::edit::living_entity(fixture.sim.world(), row.companion.0).unwrap();
    let mut feelings = Relationships::default();
    feelings.set(row.subject, 0.5);
    fixture
        .sim
        .world_mut()
        .entity_mut(companion)
        .insert(feelings);
    let mut two_directions = fixture.sim.save_snapshot_v35();
    two_directions.company_mood = vec![row, reverse];
    assert!(fixture.load_bytes(&wire!(35, &two_directions)));

    two_directions.company_mood.reverse();
    assert!(!live.load_bytes(&wire!(35, &two_directions)));
    assert_eq!(live.save_bytes(), original);
    assert_eq!(live.world_hash(), hash);
}

#[test]
fn native_build_and_admin_undo_keep_exact_company_fade() {
    let (mut live, baseline) = mid_fade();
    let row = baseline.company_mood[0];
    let company_lift = |handle: &SimHandle| {
        let subject = terri_sim::edit::living_entity(handle.sim.world(), row.subject.0).unwrap();
        handle
            .sim
            .mood_of(subject.index_u32())
            .unwrap()
            .moodlets
            .into_iter()
            .find(|moodlet| moodlet.label == "Comforted by Sam")
            .map(|moodlet| moodlet.score)
    };
    let initial_lift = company_lift(&live).expect("the fixture holds live comfort");
    let baseline_hash = live.world_hash();
    live.sim.begin_build().unwrap();
    live.sim.cancel_build().unwrap();
    assert_eq!(live.world_hash(), baseline_hash);
    live.sim
        .stage_room_name(terri_core::rooms::RoomSelection::Outside, "Garden".into())
        .unwrap();
    assert_eq!(live.sim.save_snapshot_v35(), baseline);
    let review = live.sim.prepare_build_commit(Default::default()).unwrap();
    live.sim.commit_build(review.token).unwrap();
    let committed = live.sim.save_snapshot_v35();
    assert_ne!(committed.previous, baseline.previous);
    assert_eq!(committed.company_mood, baseline.company_mood);
    assert_eq!(company_lift(&live), Some(initial_lift));
    live.sim.end_build().unwrap();
    assert_eq!(live.sim.save_snapshot_v35(), committed);

    live.sim.begin_admin().unwrap();
    live.sim
        .admin_apply(AdminChange {
            edits: vec![AdminEdit::SetFeeling {
                from: row.subject.0,
                to: row.companion.0,
                value: 0.,
            }],
        })
        .unwrap();
    assert!(decode_current(&live.save_bytes()).company_mood.is_empty());
    live.sim.admin_undo().unwrap();
    assert_eq!(live.sim.save_snapshot_v35(), committed);
    live.sim.end_admin();
}

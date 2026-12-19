use super::*;
use terri_core::{SaveSnapshotV40, SaveSnapshotV41, SaveSnapshotV42};

#[test]
fn career_minigame_wasm_trust_boundaries_views_and_v41_roundtrip() {
    let mut handle = SimHandle::from_lot();
    assert!(handle.career_minigames_enabled());

    // Trust-boundary checks on settle_career_minigame (never enqueue malformed numbers).
    for (bonus, score, max_score, label) in [
        (f64::NAN, 1u32, 3u32, "NaN bonus"),
        (f64::INFINITY, 1, 3, "Inf bonus"),
        (-1.0, 1, 3, "negative bonus"),
        (1.5, 1, 3, "fractional bonus"),
        (1_000_001.0, 1, 3, "excessive bonus"),
        (500.0, u32::from(u16::MAX) + 1, 3, "overflow score"),
        (500.0, 1, u32::from(u16::MAX) + 1, "overflow max_score"),
    ] {
        assert!(
            !handle.settle_career_minigame(1, 0, bonus, score, max_score),
            "trust boundary must reject {label}"
        );
    }

    assert!(handle.active_career_minigame_offer().is_empty());
    let summary_before = handle.sim.career_minigame_summary(0);
    assert_eq!(
        handle.career_minigame_summary(0),
        browser_career_minigames::encode_summary(&summary_before)
    );

    // Advance into Tim's shift until active offer appears.
    let mut offer_view = None;
    for _ in 0..840 {
        handle.tick();
        if let Some(view) = handle.sim.active_career_minigame_offer() {
            offer_view = Some(view);
            break;
        }
    }
    let offer_view = offer_view.expect("Tim receives office_job offer during first shift");
    let offer_bytes = handle.active_career_minigame_offer();
    assert_eq!(offer_bytes[0], 1);
    assert_eq!(
        offer_bytes,
        browser_career_minigames::encode_active_offer(Some(&offer_view))
    );

    let lo = (offer_view.offer_id & 0xffff_ffff) as u32;
    let hi = ((offer_view.offer_id >> 32) & 0xffff_ffff) as u32;

    // Current V42 save_bytes / load_bytes round-trip preserves active offer.
    let v42_bytes = handle.save_bytes();
    assert_eq!(
        &v42_bytes[SAVE_MAGIC.len()..SAVE_HEADER_BYTES],
        &terri_core::SAVE_SCHEMA_VERSION.to_le_bytes()
    );
    let (decoded_v42, tail) =
        postcard::take_from_bytes::<SaveSnapshotV42>(&v42_bytes[SAVE_HEADER_BYTES..]).unwrap();
    assert!(tail.is_empty());
    assert!(decoded_v42.career_minigames.is_some());

    // V41 save loads cleanly via WASM load_bytes too.
    let v41_snap: SaveSnapshotV41 = handle.sim.save_snapshot_v41();
    let mut v41_bytes = SAVE_MAGIC.to_vec();
    v41_bytes.extend_from_slice(&41u16.to_le_bytes());
    v41_bytes.extend_from_slice(&postcard::to_allocvec(&v41_snap).unwrap());
    let mut from_v41 = SimHandle::from_lot();
    assert!(from_v41.load_bytes(&v41_bytes));
    assert_eq!(from_v41.active_career_minigame_offer(), offer_bytes);

    let mut reloaded = SimHandle::from_lot();
    assert!(reloaded.load_bytes(&v42_bytes));
    assert_eq!(reloaded.world_hash(), handle.world_hash());
    assert_eq!(reloaded.active_career_minigame_offer(), offer_bytes);

    // Settle cleanly via WASM split-u64 boundary, verify pay-once + summary update.
    assert!(reloaded.settle_career_minigame(lo, hi, 1000.0, 2, 3));
    reloaded.tick();
    assert!(reloaded.active_career_minigame_offer().is_empty());
    let summary_after = reloaded.sim.career_minigame_summary(offer_view.entity);
    assert_eq!(
        reloaded.career_minigame_summary(offer_view.entity),
        browser_career_minigames::encode_summary(&summary_after)
    );
    assert_eq!(
        summary_after
            .latest_settlement
            .as_ref()
            .map(|s| s.bonus_cents),
        Some(1000)
    );

    // Re-settling the same offer sets feedback and pays nothing extra.
    assert!(reloaded.settle_career_minigame(lo, hi, 1000.0, 2, 3));
    reloaded.tick();
    assert!(!reloaded.take_career_minigame_feedback().is_empty());
    assert!(reloaded.take_career_minigame_feedback().is_empty());

    // Disabling offers clears any active offer cleanly and toggles state.
    assert!(handle.set_career_minigames_enabled(false));
    handle.tick();
    assert!(!handle.career_minigames_enabled());
    assert!(handle.active_career_minigame_offer().is_empty());
    assert!(handle.set_career_minigames_enabled(true));
    handle.tick();
    assert!(handle.career_minigames_enabled());

    // Dismissing an active offer via WASM boundary works cleanly.
    let mut day1_offer = None;
    while handle.sim.world().resource::<terri_core::SimClock>().tick < 5 * 1440 {
        handle.tick();
        if let Some(view) = handle.sim.active_career_minigame_offer() {
            day1_offer = Some(view);
            break;
        }
    }
    let day1 = day1_offer.expect("day 1 offer");
    let dlo = (day1.offer_id & 0xffff_ffff) as u32;
    let dhi = ((day1.offer_id >> 32) & 0xffff_ffff) as u32;
    assert!(handle.dismiss_career_minigame(dlo, dhi, false));
    handle.tick();
    assert!(handle.active_career_minigame_offer().is_empty());

    // V40 backward save loads cleanly via WASM load_bytes.
    let v40_snapshot: SaveSnapshotV40 = handle.sim.save_snapshot_v40();
    let mut v40_bytes = SAVE_MAGIC.to_vec();
    v40_bytes.extend_from_slice(&40u16.to_le_bytes());
    v40_bytes.extend_from_slice(&postcard::to_allocvec(&v40_snapshot).unwrap());

    let mut from_v40 = SimHandle::from_lot();
    assert!(from_v40.load_bytes(&v40_bytes));
    assert!(from_v40.career_minigames_enabled());
    assert!(from_v40.active_career_minigame_offer().is_empty());
}

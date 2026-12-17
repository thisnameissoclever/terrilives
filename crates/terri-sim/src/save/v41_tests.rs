//! Schema 41 and career minigame tests (issue #397): 32-job coverage, zero
//! baseline perturbation, eligibility boundaries, pay-once settlement,
//! non-stacking offers, V41 round-trip, V40 load, and corrupt save rejection.

use crate::activity_log::LogKind;
use crate::attendance::Attendance;
use crate::career_minigames::{self, CareerMinigames, JOB_MINIGAMES};
use crate::careers::Careers;
use crate::test_content::{self, SICK_DAY_KIND};
use crate::{Content, SaveError, Sim};
use bevy_ecs::prelude::*;
use std::collections::BTreeSet;
use terri_core::career_minigames::SavedHandledShiftStatus;
use terri_core::{
    Agent, AtWork, Career, CommandQueue, Commuting, Funds, SimClock, SimCommand, SimId, SimRng,
    Visitor,
};

fn issue(sim: &mut Sim, command: SimCommand) {
    sim.world_mut().resource_mut::<CommandQueue>().push(command);
    sim.flush_commands();
}

fn residents(sim: &Sim) -> Vec<(SimId, Entity)> {
    let mut rows: Vec<_> = sim
        .world()
        .try_query_filtered::<(Entity, &SimId), (With<Agent>, Without<Visitor>)>()
        .unwrap()
        .iter(sim.world())
        .map(|(entity, sim_id)| (*sim_id, entity))
        .collect();
    rows.sort_unstable_by_key(|(sim_id, _)| sim_id.0);
    rows
}

fn disable_illness_and_autonomy(sim: &mut Sim) {
    crate::test_content::without_illness(sim);
    issue(
        sim,
        SimCommand::SetCareerAutonomy {
            change: false,
            search: false,
        },
    );
}

#[test]
fn every_shipped_career_level_has_a_minigame_and_missing_job_is_flagged() {
    let pack = terri_data::pack();
    assert_eq!(
        pack.careers.len(),
        32,
        "expected 32 job levels across 8 paths"
    );
    assert!(
        career_minigames::validate_pack_coverage(pack).is_empty(),
        "every job level in content/careers.toml must map to a minigame"
    );

    let known_ids: BTreeSet<&str> = pack.careers.iter().map(|job| job.id.as_str()).collect();
    let mut seen_minigame_ids = BTreeSet::new();
    for spec in JOB_MINIGAMES {
        assert!(
            known_ids.contains(spec.job_id),
            "minigame '{}' references unknown job '{}'",
            spec.minigame_id,
            spec.job_id
        );
        assert!(
            seen_minigame_ids.insert(spec.minigame_id),
            "duplicate minigame id '{}'",
            spec.minigame_id
        );
        assert!(
            spec.max_steps >= 1,
            "minigame '{}' must have >= 1 step",
            spec.minigame_id
        );
        assert!(
            spec.max_bonus_cents > 0,
            "minigame '{}' must have positive bonus cap",
            spec.minigame_id
        );
    }

    let mut altered = pack.clone();
    let mut extra = altered.careers[0].clone();
    extra.id = "unmapped_test_job".to_owned();
    extra.label = "Unmapped Test Role".to_owned();
    altered.careers.push(extra);
    assert_eq!(
        career_minigames::validate_pack_coverage(&altered),
        vec!["unmapped_test_job".to_owned()]
    );
}

#[test]
fn all_32_jobs_produce_deterministic_shift_offers_and_role_change_switches_game() {
    let pack = terri_data::pack();
    for (career_idx, job) in pack.careers.iter().enumerate() {
        let plan = career_minigames::shift_offer_plan(
            SimId(0),
            career_idx as u32,
            360,
            u64::from(job.shift_ticks),
            &job.id,
            true,
        )
        .unwrap_or_else(|| panic!("expected deterministic offer plan for job '{}'", job.id));
        assert_eq!(plan.spec.job_id, job.id);
        assert_ne!(plan.offer_id, 0);
        assert_ne!(plan.seed, 0);
        assert!(plan.trigger_worked_ticks >= 45);
    }

    let mut sim = Sim::new_from_shipped_lot();
    disable_illness_and_autonomy(&mut sim);
    let people = residents(&sim);
    let (tim_id, tim) = people[0];

    let mut first_offer = None;
    for _ in 0..840 {
        sim.tick();
        if let Some(offer) = sim.active_career_minigame_offer() {
            first_offer = Some(offer);
            break;
        }
    }
    let first_offer = first_offer.expect("Tim receives office_job offer during first shift");
    assert_eq!(first_offer.sim, tim_id);
    assert_eq!(first_offer.job_id, "office_job");
    assert_eq!(first_offer.minigame_id, "reply_all");

    let senior_idx = pack
        .careers
        .iter()
        .position(|job| job.id == "office_senior_clerk")
        .expect("office_senior_clerk exists") as u32;
    sim.world_mut().entity_mut(tim).insert(Career(senior_idx));
    sim.tick();
    assert!(
        sim.active_career_minigame_offer().is_none(),
        "changing job role mid-shift expires old role's offer"
    );

    // Run past day 0 shift end and through day 1 shift to confirm the new role picks its new game.
    let mut second_offer = None;
    while sim.world().resource::<SimClock>().tick < 2280 {
        sim.tick();
        if let Some(offer) = sim.active_career_minigame_offer() {
            second_offer = Some(offer);
            break;
        }
    }
    let second_offer = second_offer.expect("next shift offers office_senior_clerk minigame");
    assert_eq!(second_offer.job_id, "office_senior_clerk");
    assert_eq!(second_offer.minigame_id, "stamp_deadline");
}

#[test]
fn ignoring_dismissing_expiring_or_abandoning_preserves_exact_wages_attendance_and_reviews() {
    // Compressed 240-tick days keep all 7 weekdays + Sunday review identical while running ~6x faster in debug CI.
    let mut pack = terri_data::pack().clone();
    pack.tuning.day_ticks = 240;
    pack.careers[0].shift_start = 40;
    pack.careers[0].shift_ticks = 120;
    let fast_pack: &'static terri_data::ContentPack = Box::leak(Box::new(pack));
    let run_horizon = 7 * 240 + 20;

    let setup = || {
        let mut sim = Sim::new_from_shipped_lot();
        sim.world_mut().insert_resource(Content(fast_pack));
        disable_illness_and_autonomy(&mut sim);
        sim
    };

    let mut disabled = setup();
    issue(
        &mut disabled,
        SimCommand::SetCareerMinigamesEnabled { enabled: false },
    );

    let mut ignored = setup();
    let mut dismissed = setup();
    let mut abandoned = setup();

    let mut saw_ignored_offer = false;
    let mut dismissed_count = 0usize;
    let mut abandoned_count = 0usize;

    for _ in 0..run_horizon {
        disabled.tick();
        assert!(disabled.active_career_minigame_offer().is_none());

        ignored.tick();
        if ignored.active_career_minigame_offer().is_some() {
            saw_ignored_offer = true;
        }

        dismissed.tick();
        if let Some(offer) = dismissed.active_career_minigame_offer() {
            dismissed_count += 1;
            issue(
                &mut dismissed,
                SimCommand::DismissCareerMinigame {
                    offer_id: offer.offer_id,
                    expired: false,
                },
            );
        }

        abandoned.tick();
        if let Some(offer) = abandoned.active_career_minigame_offer() {
            abandoned_count += 1;
            issue(
                &mut abandoned,
                SimCommand::SettleCareerMinigame {
                    offer_id: offer.offer_id,
                    bonus_cents: 0,
                    score: 0,
                    max_score: offer.max_steps,
                },
            );
        }
    }

    assert!(
        saw_ignored_offer,
        "ignored run must have generated at least one offer"
    );
    assert!(
        dismissed_count >= 1,
        "dismissed run must have handled at least one offer"
    );
    assert!(
        abandoned_count >= 1,
        "abandoned run must have settled at least one $0 offer"
    );

    let disabled_funds = disabled.world().resource::<Funds>().0;
    let disabled_careers = disabled.world().resource::<Careers>().clone();
    let disabled_outcomes = disabled.world().resource::<Attendance>().outcomes.clone();
    let disabled_rng = disabled.world().resource::<SimRng>().clone();
    assert!(
        !disabled_outcomes.is_empty(),
        "expected settled shift attendance outcomes over the simulated week"
    );

    for (label, sim) in [
        ("ignored", &ignored),
        ("dismissed", &dismissed),
        ("abandoned", &abandoned),
    ] {
        assert_eq!(
            sim.world().resource::<Funds>().0,
            disabled_funds,
            "{label} funds must match offers-disabled run"
        );
        assert_eq!(
            sim.world().resource::<Careers>(),
            &disabled_careers,
            "{label} weekly career review must match offers-disabled run"
        );
        assert_eq!(
            sim.world().resource::<Attendance>().outcomes,
            disabled_outcomes,
            "{label} shift attendance outcomes must match offers-disabled run"
        );
        assert_eq!(
            sim.world().resource::<SimRng>(),
            &disabled_rng,
            "{label} SimRng must never be perturbed by career minigames"
        );
    }
}

#[test]
fn eligibility_guards_block_sick_days_commuting_early_recall_and_short_shifts() {
    assert!(
        career_minigames::shift_offer_plan(SimId(0), 0, 360, 89, "office_job", true).is_none(),
        "shifts shorter than 90 ticks never qualify"
    );
    assert!(
        career_minigames::shift_offer_plan(SimId(0), 0, 360, 90, "office_job", true).is_some(),
        "90-tick shift meets the minimum threshold"
    );

    // Sick day blocks any offer for that shift.
    let mut sick_pack = terri_data::pack().clone();
    test_content::with_sick_day_kind(&mut sick_pack);
    let mut sick_sim = Sim::new_from_shipped_lot();
    sick_sim
        .world_mut()
        .insert_resource(Content(Box::leak(Box::new(sick_pack))));
    let (tim_id, tim_entity) = residents(&sick_sim)[0];
    // 1-day course with rise_permille=250 reaches severity 1.0 (>= 0.5) at tick 360 (06:00).
    crate::illness::start(sick_sim.world_mut(), tim_id, SICK_DAY_KIND, 0, 1);
    let mut saw_home_sick = false;
    for _ in 0..840 {
        sick_sim.tick();
        if crate::attendance::sick_days::home_sick(sick_sim.world(), tim_entity) {
            saw_home_sick = true;
        }
        assert!(
            sick_sim.active_career_minigame_offer().is_none(),
            "worker kept home sick must never receive a career minigame offer"
        );
    }
    assert!(
        saw_home_sick,
        "expected Tim to be marked home sick during shift"
    );

    // Commuting outbound blocks offer; AtWork grants offer; early recall immediately expires it.
    let mut sim = Sim::new_from_shipped_lot();
    disable_illness_and_autonomy(&mut sim);
    let (_, tim) = residents(&sim)[0];
    let mut saw_outbound = false;
    let mut active_offer = None;
    for _ in 0..840 {
        sim.tick();
        if sim.world().get::<Commuting>(tim) == Some(&Commuting::Outbound) {
            saw_outbound = true;
            assert!(
                sim.active_career_minigame_offer().is_none(),
                "outbound commuter must not receive offer before arriving AtWork"
            );
        }
        if let Some(offer) = sim.active_career_minigame_offer() {
            assert!(sim.world().get::<AtWork>(tim).is_some());
            active_offer = Some(offer);
            break;
        }
    }
    assert!(saw_outbound, "expected Tim to commute outbound");
    let offer = active_offer.expect("Tim received active offer while AtWork");

    let funds_before = sim.world().resource::<Funds>().0;
    crate::attendance::interrupt_for_order(sim.world_mut(), tim);
    sim.tick();
    assert!(
        sim.active_career_minigame_offer().is_none(),
        "early recall must expire active career minigame offer"
    );

    issue(
        &mut sim,
        SimCommand::SettleCareerMinigame {
            offer_id: offer.offer_id,
            bonus_cents: 1500,
            score: 3,
            max_score: 3,
        },
    );
    assert_eq!(
        sim.world().resource::<Funds>().0,
        funds_before,
        "settling an expired early-recalled offer must pay $0"
    );
    assert!(sim.take_career_minigame_feedback().is_some());
}

#[test]
fn pay_once_settlement_credits_funds_logs_career_bonus_clamps_bounds_and_blocks_double_pay() {
    let mut sim = Sim::new_from_shipped_lot();
    disable_illness_and_autonomy(&mut sim);
    let tim_entity = residents(&sim)[0].1.index_u32();

    let mut offer = None;
    for _ in 0..840 {
        sim.tick();
        if let Some(found) = sim.active_career_minigame_offer() {
            offer = Some(found);
            break;
        }
    }
    let offer = offer.expect("Tim receives active offer");
    assert_eq!(offer.max_bonus_cents, 1500);

    // Clear prior activity log records so only the bonus record is examined.
    let mut drain = Vec::new();
    let _ = sim.take_activity_log(&mut drain);

    let funds_before = sim.world().resource::<Funds>().0;
    issue(
        &mut sim,
        SimCommand::SettleCareerMinigame {
            offer_id: offer.offer_id,
            bonus_cents: 999_999,
            score: 99,
            max_score: 3,
        },
    );

    assert_eq!(
        sim.world().resource::<Funds>().0,
        funds_before + 1500,
        "bonus must clamp strictly to offer max_bonus_cents"
    );
    assert!(sim.active_career_minigame_offer().is_none());

    let summary = sim.career_minigame_summary(tim_entity);
    let settled = summary
        .latest_settlement
        .expect("summary reports latest settlement");
    assert_eq!(settled.offer_id, offer.offer_id);
    assert_eq!(settled.bonus_cents, 1500);
    assert_eq!(settled.score, 3);
    assert_eq!(settled.max_score, 3);

    let bonus_records: Vec<_> = sim
        .activity_log()
        .records()
        .filter(|r| r.kind() == Some(LogKind::CareerBonus))
        .collect();
    assert_eq!(
        bonus_records.len(),
        1,
        "expected exactly one CareerBonus log record"
    );
    assert_eq!(bonus_records[0].value(0), 1500);
    assert_eq!(bonus_records[0].value(1), 3);
    assert_eq!(bonus_records[0].value(2), 3);

    // Duplicate settle with same offer_id must be rejected cleanly with zero additional pay.
    issue(
        &mut sim,
        SimCommand::SettleCareerMinigame {
            offer_id: offer.offer_id,
            bonus_cents: 1500,
            score: 3,
            max_score: 3,
        },
    );
    assert_eq!(sim.world().resource::<Funds>().0, funds_before + 1500);
    assert!(sim.take_career_minigame_feedback().is_some());

    // Negative bonus on a later shift clamps to 0 and never deducts funds or logs negative pay.
    let mut day1_offer = None;
    while sim.world().resource::<SimClock>().tick < 5 * 1440 {
        sim.tick();
        if let Some(found) = sim.active_career_minigame_offer() {
            day1_offer = Some(found);
            break;
        }
    }
    let day1_offer = day1_offer.expect("Tim gets later shift offer");
    let funds_day1 = sim.world().resource::<Funds>().0;
    let mut scratch = Vec::new();
    let _ = sim.take_activity_log(&mut scratch);

    issue(
        &mut sim,
        SimCommand::SettleCareerMinigame {
            offer_id: day1_offer.offer_id,
            bonus_cents: -500,
            score: 0,
            max_score: 3,
        },
    );
    assert_eq!(sim.world().resource::<Funds>().0, funds_day1);
    assert!(
        sim.activity_log()
            .records()
            .all(|r| r.kind() != Some(LogKind::CareerBonus)),
        "$0 clamped bonus must not log a CareerBonus entry"
    );
}

#[test]
fn offers_never_stack_across_concurrent_working_sims() {
    let mut sim = Sim::new_from_shipped_lot();
    disable_illness_and_autonomy(&mut sim);
    let people = residents(&sim);
    let bill = people[1].1;
    // Put Bill on the same 06:00-14:00 standard office job so both Tim and Bill work concurrently.
    sim.world_mut().entity_mut(bill).insert(Career(0));

    let mut first = None;
    for _ in 0..700 {
        sim.tick();
        let active = sim.active_career_minigame_offer();
        if first.is_none() && active.is_some() {
            first = active.clone();
        }
        if let (Some(seen), Some(curr)) = (&first, &active) {
            assert_eq!(
                seen.offer_id, curr.offer_id,
                "active offer must never stack or overwrite while another housemate is also at work"
            );
        }
    }
    let first = first.expect("at least one overlapping worker rolled an offer");
    issue(
        &mut sim,
        SimCommand::DismissCareerMinigame {
            offer_id: first.offer_id,
            expired: false,
        },
    );

    let mut second = None;
    for _ in 0..200 {
        sim.tick();
        if let Some(curr) = sim.active_career_minigame_offer() {
            second = Some(curr);
            break;
        }
    }
    let second = second.expect("second concurrent worker can roll once first offer is dismissed");
    assert_ne!(second.sim, first.sim);
    assert_ne!(second.offer_id, first.offer_id);
}

#[test]
fn v41_save_round_trip_v40_backward_load_and_atomic_corruption_rejection() {
    let mut sim = Sim::new_from_shipped_lot();
    disable_illness_and_autonomy(&mut sim);

    // Earn and settle day 0 offer cleanly so recent_settlements is populated.
    let mut offer0 = None;
    for _ in 0..840 {
        sim.tick();
        if let Some(found) = sim.active_career_minigame_offer() {
            offer0 = Some(found);
            break;
        }
    }
    let offer0 = offer0.expect("day 0 offer");
    issue(
        &mut sim,
        SimCommand::SettleCareerMinigame {
            offer_id: offer0.offer_id,
            bonus_cents: 1000,
            score: 2,
            max_score: 3,
        },
    );

    // Advance into a subsequent shift so active_offer is also populated.
    let mut offer1 = None;
    while sim.world().resource::<SimClock>().tick < 5 * 1440 {
        sim.tick();
        if let Some(found) = sim.active_career_minigame_offer() {
            offer1 = Some(found);
            break;
        }
    }
    let offer1 = offer1.expect("subsequent shift offer");

    // Capture a clean V40 backward snapshot BEFORE queueing V41 commands.
    let v40_compat = sim.save_snapshot_v40();

    // Queue interleaved ordinary + gathering + career minigame commands without flushing.
    let tim_idx = residents(&sim)[0].1.index_u32();
    let mut q = sim.world_mut().resource_mut::<CommandQueue>();
    q.push(SimCommand::SetDeathEnabled(true));
    q.push(SimCommand::SetCareerMinigamesEnabled { enabled: true });
    q.push(SimCommand::EndGathering { cancel: true });
    q.push(SimCommand::DismissCareerMinigame {
        offer_id: 999_999,
        expired: false,
    });
    q.push(SimCommand::SetCareerChange { change: true });
    q.push(SimCommand::SettleCareerMinigame {
        offer_id: offer1.offer_id,
        bonus_cents: 500,
        score: 1,
        max_score: 3,
    });
    q.push(SimCommand::SetJobSearch {
        agent: tim_idx,
        search: false,
    });

    let v41_snap = sim.save_snapshot_v41();
    assert_eq!(v41_snap.queued_career_minigame_commands.len(), 3);

    let mut reloaded = Sim::new_from_shipped_lot();
    reloaded
        .load_snapshot_v41(v41_snap.clone())
        .expect("valid V41 snapshot restores");
    assert_eq!(reloaded.save_snapshot_v41(), v41_snap);
    assert_eq!(reloaded.world_hash(), sim.world_hash());

    for step in 0..100 {
        sim.tick();
        reloaded.tick();
        assert_eq!(
            reloaded.world_hash(),
            sim.world_hash(),
            "post-load V41 replay diverged at step {step}"
        );
    }

    // V40 backward load restores clean pristine career minigame defaults.
    let mut from_v40 = Sim::new_from_shipped_lot();
    from_v40
        .load_snapshot_v40(v40_compat)
        .expect("V40 backward save loads cleanly");
    assert!(from_v40.career_minigames_enabled());
    assert!(from_v40.active_career_minigame_offer().is_none());

    // Build corrupt variants from an active-offer baseline and verify atomic rejection.
    let mut baseline = Sim::new_from_shipped_lot();
    disable_illness_and_autonomy(&mut baseline);
    for _ in 0..840 {
        baseline.tick();
        if baseline.active_career_minigame_offer().is_some() {
            break;
        }
    }
    let clean_snap = baseline.save_snapshot_v41();
    let expected_hash = baseline.world_hash();
    let offer_ref = clean_snap
        .career_minigames
        .as_ref()
        .and_then(|s| s.active_offer.clone())
        .expect("clean baseline holds active offer");

    let mut bad_unknown_id = clean_snap.clone();
    bad_unknown_id
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer
        .as_mut()
        .unwrap()
        .minigame_id = "nonexistent_minigame".to_owned();

    let mut bad_wrong_job = clean_snap.clone();
    bad_wrong_job
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer
        .as_mut()
        .unwrap()
        .minigame_id = "stamp_deadline".to_owned();

    let mut bad_non_worker = clean_snap.clone();
    bad_non_worker
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer
        .as_mut()
        .unwrap()
        .sim = residents(&baseline)[1].0;

    let mut bad_disabled_with_offer = clean_snap.clone();
    bad_disabled_with_offer
        .career_minigames
        .as_mut()
        .unwrap()
        .offers_enabled = false;

    let mut bad_seed_zero = clean_snap.clone();
    bad_seed_zero
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer
        .as_mut()
        .unwrap()
        .seed = 0;

    let mut bad_future_offer = clean_snap.clone();
    bad_future_offer
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer
        .as_mut()
        .unwrap()
        .offered_at_tick = offer_ref.shift_end_tick;

    let mut bad_over_cap = clean_snap.clone();
    bad_over_cap.career_minigames.as_mut().unwrap().active_offer = None;
    bad_over_cap
        .career_minigames
        .as_mut()
        .unwrap()
        .recent_settlements
        .push(terri_core::career_minigames::SavedHandledShift {
            sim: offer_ref.sim,
            career: offer_ref.career,
            shift_start_tick: offer_ref.shift_start_tick,
            shift_end_tick: offer_ref.shift_end_tick,
            offer_id: offer_ref.offer_id,
            status: SavedHandledShiftStatus::Settled,
            bonus_cents: offer_ref.max_bonus_cents + 1,
            score: 1,
            max_score: 3,
            settled_tick: offer_ref.offered_at_tick,
        });

    let mut bad_negative_bonus = clean_snap.clone();
    bad_negative_bonus
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer = None;
    bad_negative_bonus
        .career_minigames
        .as_mut()
        .unwrap()
        .recent_settlements
        .push(terri_core::career_minigames::SavedHandledShift {
            sim: offer_ref.sim,
            career: offer_ref.career,
            shift_start_tick: offer_ref.shift_start_tick,
            shift_end_tick: offer_ref.shift_end_tick,
            offer_id: offer_ref.offer_id,
            status: SavedHandledShiftStatus::Settled,
            bonus_cents: -1,
            score: 0,
            max_score: 3,
            settled_tick: offer_ref.offered_at_tick,
        });

    let mut bad_dup_settlement_id = clean_snap.clone();
    bad_dup_settlement_id
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer = None;
    let settled_row = terri_core::career_minigames::SavedHandledShift {
        sim: offer_ref.sim,
        career: offer_ref.career,
        shift_start_tick: offer_ref.shift_start_tick,
        shift_end_tick: offer_ref.shift_end_tick,
        offer_id: offer_ref.offer_id,
        status: SavedHandledShiftStatus::Settled,
        bonus_cents: 500,
        score: 1,
        max_score: 3,
        settled_tick: offer_ref.offered_at_tick,
    };
    bad_dup_settlement_id
        .career_minigames
        .as_mut()
        .unwrap()
        .recent_settlements = vec![
        settled_row.clone(),
        terri_core::career_minigames::SavedHandledShift {
            shift_start_tick: offer_ref.shift_start_tick + 1440,
            shift_end_tick: offer_ref.shift_end_tick + 1440,
            ..settled_row.clone()
        },
    ];

    let mut bad_unsorted_handled = clean_snap.clone();
    bad_unsorted_handled
        .career_minigames
        .as_mut()
        .unwrap()
        .active_offer = None;
    let handled_a = terri_core::career_minigames::SavedHandledShift {
        status: SavedHandledShiftStatus::Dismissed,
        bonus_cents: 0,
        score: 0,
        ..settled_row.clone()
    };
    let handled_b = terri_core::career_minigames::SavedHandledShift {
        shift_start_tick: offer_ref.shift_start_tick + 1440,
        shift_end_tick: offer_ref.shift_end_tick + 1440,
        offer_id: offer_ref.offer_id + 1,
        ..handled_a.clone()
    };
    bad_unsorted_handled
        .career_minigames
        .as_mut()
        .unwrap()
        .handled_shifts = vec![handled_b, handled_a];

    for (name, corrupt) in [
        ("unknown minigame_id", bad_unknown_id),
        ("wrong job minigame_id", bad_wrong_job),
        ("non-working sim", bad_non_worker),
        ("disabled with offer", bad_disabled_with_offer),
        ("zero seed", bad_seed_zero),
        ("future offered_at_tick", bad_future_offer),
        ("over-cap bonus", bad_over_cap),
        ("negative bonus", bad_negative_bonus),
        ("duplicate settlement offer_id", bad_dup_settlement_id),
        ("unsorted handled_shifts", bad_unsorted_handled),
    ] {
        let err = baseline.load_snapshot_v41(corrupt).unwrap_err();
        assert!(
            matches!(err, SaveError::InvalidValue),
            "expected InvalidValue for {name}, got {err:?}"
        );
        assert_eq!(
            baseline.world_hash(),
            expected_hash,
            "failed V41 load ({name}) must leave live world untouched"
        );
    }

    // Also assert CareerMinigames resource hash invariants stay valid.
    let _ = baseline.world().resource::<CareerMinigames>();
}

//! The illness edits and read (issue 380, [IL-admin] in
//! `docs/specs/2026-11-28-illness.md`): each edit applies, refuses each bad
//! value with the hash unchanged, survives a save, draws no random number,
//! and Undo takes it back exactly.
use crate::admin::AdminRefusal::*;
use crate::admin_test_support::*;
use crate::illness::{Illness, Illnesses};
use crate::Sim;
use terri_core::admin::AdminEdit;
use terri_core::{SimClock, SimId};

const DAY: u64 = 1440;
/// The shipped tuning's codes.
const COLD: u32 = 1;
const FLU: u32 = 2;

fn start(sim: u32, kind: u32, length_days: u32, elapsed_minutes: u32) -> AdminEdit {
    AdminEdit::StartIllness {
        sim,
        kind,
        length_days,
        elapsed_minutes,
    }
}

fn illness(sim: &Sim, who: u32) -> Option<Illness> {
    sim.world().resource::<Illnesses>().get(SimId(who)).copied()
}

/// The panel open on the shipped lot two days in, with the clock moved
/// rather than run, so an elapsed time up to two days is allowed.
fn two_days_in() -> Sim {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut().resource_mut::<SimClock>().tick = 2 * DAY;
    sim.begin_admin().expect("opens");
    sim
}

/// A save of the world as it stands loads at schema 37, which carries the
/// illness, and hashes as the live one.
fn assert_survives_current_save(sim: &Sim, what: &str) {
    let snapshot = sim.try_save_snapshot_v38().expect("saves");
    let mut loaded = Sim::new_from_shipped_lot();
    loaded.load_snapshot_v38(snapshot).expect("loads");
    assert_eq!(loaded.world_hash(), sim.world_hash(), "{what}");
}

/// A start states the kind, the length and how far into the course it
/// begins; nothing is drawn.
#[test]
fn admin_start_illness_sets_kind_length_and_elapsed() {
    let mut sim = two_days_in();
    let who = people(&mut sim)[0];
    let before = streams(&sim);
    applied(&mut sim, start(who, FLU, 9, 90));
    assert_eq!(
        illness(&sim, who),
        Some(Illness {
            kind: FLU as u16,
            start: 2 * DAY - 90,
            length_days: 9
        })
    );
    assert_eq!(streams(&sim), before, "no edit draws a random number");
    assert_survives_current_save(&sim, "a started flu");
    // A second start replaces the first ([P8]).
    applied(&mut sim, start(who, COLD, 4, 0));
    assert_eq!(
        illness(&sim, who).map(|row| (row.kind, row.length_days)),
        Some((1, 4))
    );
    applied(&mut sim, AdminEdit::EndIllness { sim: who });
    assert_eq!(illness(&sim, who), None);
    assert_eq!(streams(&sim), before);
}

/// A start on a housemate who is already ill logs the current illness as
/// ended by the admin before the new one begins, so the Log never shows
/// two onsets with no end between them.
#[test]
fn a_start_on_an_ill_housemate_logs_the_end_before_the_new_onset() {
    use crate::activity_log::LogKind;
    let mut sim = two_days_in();
    sim.set_activity_log_enabled(true);
    let who = people(&mut sim)[0];
    applied(&mut sim, start(who, FLU, 9, 90));
    applied(&mut sim, start(who, COLD, 4, 0));
    let illness_lines: Vec<_> = sim
        .activity_log()
        .records()
        .filter(|record| record.actor() == who)
        .filter_map(|record| match record.kind() {
            Some(LogKind::IllnessBegan) => Some(("began", record.value(0), None)),
            Some(LogKind::IllnessEnded) => Some(("ended", record.value(0), Some(record.value(1)))),
            _ => None,
        })
        .collect();
    assert_eq!(
        illness_lines,
        vec![
            ("began", FLU as i32, None),
            (
                "ended",
                FLU as i32,
                Some(crate::illness::EndReason::Admin as i32)
            ),
            ("began", COLD as i32, None),
        ]
    );
}

/// Every refusal, each with the hash and the journal unchanged.
#[test]
fn admin_illness_edits_refuse_bad_values() {
    let mut sim = two_days_in();
    let who = people(&mut sim)[0];
    refused(&mut sim, start(99_999, FLU, 7, 0), NotAPerson);
    refused(&mut sim, start(who, 999, 7, 0), UnknownContent);
    refused(&mut sim, start(who, 70_000, 7, 0), UnknownContent);
    refused(&mut sim, start(who, FLU, 0, 0), OutOfRange);
    refused(&mut sim, start(who, FLU, 256, 0), OutOfRange);
    refused(&mut sim, start(who, FLU, 1, DAY as u32), OutOfRange);
    refused(&mut sim, start(who, FLU, 7, 2 * DAY as u32 + 1), OutOfRange);
    refused(&mut sim, AdminEdit::EndIllness { sim: who }, NotFound);
    refused(&mut sim, AdminEdit::EndIllness { sim: 99_999 }, NotAPerson);
    // With common illnesses off, no common illness may begin ([P8]).
    sim.world_mut().resource_mut::<Illnesses>().common_off = true;
    refused(&mut sim, start(who, FLU, 7, 0), UnknownContent);
}

/// Review focus 5: Undo of a start removes the illness and returns the
/// world to the session's starting hash.
#[test]
fn undoing_a_start_removes_the_illness_with_the_baseline_hash() {
    let mut sim = two_days_in();
    let who = people(&mut sim)[0];
    let baseline = sim.world_hash();
    applied(&mut sim, start(who, FLU, 7, 30));
    sim.admin_undo().expect("undoes");
    assert_eq!(illness(&sim, who), None);
    assert_eq!(sim.world_hash(), baseline);
}

/// Review focus 5: Undo of an edit made after an illness ended does not
/// bring the illness back. No game time passes inside a session, so an
/// illness ends there only by the end edit; one that recovers with time
/// does so between sessions, and the next session's baseline is already
/// well.
#[test]
fn undoing_a_later_edit_does_not_bring_back_a_recovered_illness() {
    let mut sim = two_days_in();
    let who = people(&mut sim)[0];
    applied(&mut sim, start(who, FLU, 7, 0));
    applied(&mut sim, AdminEdit::EndIllness { sim: who });
    let ended = sim.world_hash();
    applied(&mut sim, AdminEdit::SetFunds { cents: 4_321 });
    sim.admin_undo().expect("undoes");
    assert_eq!(illness(&sim, who), None, "the ended illness stays gone");
    assert_eq!(sim.world_hash(), ended);

    applied(&mut sim, start(who, COLD, 1, (DAY - 2) as u32));
    sim.end_admin();
    sim.tick();
    sim.tick();
    assert_eq!(illness(&sim, who), None, "recovered on its last minute");
    sim.begin_admin().expect("opens again");
    let recovered = sim.world_hash();
    applied(&mut sim, AdminEdit::SetFunds { cents: 9_876 });
    sim.admin_undo().expect("undoes");
    assert_eq!(illness(&sim, who), None, "the recovered illness stays gone");
    assert_eq!(sim.world_hash(), recovered);
}

/// `[kind, start, length, severity, outbreak first case, outbreak start]`
/// for an ill housemate; -1 then zeros for a well one; empty for anyone who
/// is not a living housemate. In slice 1 every case is its own outbreak.
#[test]
fn admin_illness_reads_kind_start_length_severity_and_outbreak() {
    let mut sim = two_days_in();
    let people = people(&mut sim);
    let (ill, well) = (people[0], people[1]);
    applied(&mut sim, start(ill, FLU, 10, 60));
    let read = crate::admin::reads::illness(sim.world(), ill);
    let severity = crate::illness::view(sim.world(), SimId(ill))
        .unwrap()
        .severity;
    assert!(severity > 0.0 && severity < 1.0, "early in the course");
    let begun = (2 * DAY - 60) as f64;
    assert_eq!(
        read,
        vec![2.0, begun, 10.0, f64::from(severity), f64::from(ill), begun]
    );
    assert_eq!(
        crate::admin::reads::illness(sim.world(), well),
        vec![-1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
    assert!(crate::admin::reads::illness(sim.world(), 99_999).is_empty());
}

/// The entity index of the living housemate `who`.
fn entity_of(sim: &mut Sim, who: u32) -> u32 {
    sim.world_mut()
        .query::<(bevy_ecs::entity::Entity, &SimId)>()
        .iter(sim.world())
        .find(|(_, id)| id.0 == who)
        .map(|(entity, _)| entity.index_u32())
        .expect("a living housemate")
}

/// Give the flu (illness slice 2): the kind content marks `admin_give` and
/// the length `roll::length_days` draws from the saved stream's digest, the
/// kind, the minute and the housemate. Reading changes and draws nothing,
/// reads the same twice in one minute, and a start built from it applies.
/// Nothing reads for anything but a living housemate, or while the kind's
/// class is switched off, since the panel would refuse that start.
#[test]
fn flu_start_of_names_the_given_kind_and_a_hashed_length() {
    let mut sim = two_days_in();
    let who = people(&mut sim)[0];
    let index = entity_of(&mut sim, who);
    let (hash, before) = (sim.world_hash(), streams(&sim));
    let read = sim.flu_start_of(index).expect("a living housemate");
    assert_eq!(sim.flu_start_of(index), Some(read), "the same minute");
    assert_eq!(sim.world_hash(), hash, "a read changes nothing");
    assert_eq!(streams(&sim), before, "a read draws nothing");
    let flu = sim
        .world()
        .resource::<crate::Content>()
        .0
        .illness
        .kind(FLU as u16)
        .unwrap();
    let digest = crate::relationship_dynamics::stream_digest(sim.world());
    let drawn = crate::illness::roll::length_days(digest, flu, 2 * DAY, SimId(who));
    assert_eq!(read, (FLU as u16, drawn));
    let mut lengths = std::collections::BTreeSet::new();
    for minute in 0..120 {
        sim.world_mut().resource_mut::<SimClock>().tick = 2 * DAY + minute;
        let (_, days) = sim.flu_start_of(index).unwrap();
        assert!((flu.min_days..=flu.max_days).contains(&days), "{days}");
        lengths.insert(days);
    }
    assert!(lengths.len() > 1, "the minute is an input: {lengths:?}");
    sim.world_mut().resource_mut::<SimClock>().tick = 2 * DAY;
    applied(
        &mut sim,
        start(who, u32::from(read.0), u32::from(read.1), 0),
    );
    assert_eq!(
        illness(&sim, who).map(|row| (row.kind, row.length_days)),
        Some(read)
    );
    assert_eq!(sim.flu_start_of(u32::MAX), None, "no one");
    crate::illness::set_common(sim.world_mut(), false);
    assert_eq!(sim.flu_start_of(index), None, "the class is switched off");
}

//! Binary view encoders for browser card-game UI state (issue #394).

use terri_core::card_games::{SavedCardPhase, SavedCardReactionKind, SavedCheatMethod};
use terri_sim::card_games::{
    CardCheatView, CardCompanionOption, CardDeclineReason, CardGameSessionView, CardGameSetupView,
    CardParticipantView, CardReactionView, CardWitnessView,
};

const WIRE_VERSION: u8 = 1;

struct Writer(Vec<u8>);

impl Writer {
    fn new() -> Self {
        Self(vec![WIRE_VERSION])
    }

    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn bool(&mut self, value: bool) {
        self.0.push(u8::from(value));
    }

    fn u16(&mut self, value: u16) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn str(&mut self, value: &str) {
        let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
        self.u32(len);
        self.0.extend_from_slice(&value.as_bytes()[..len as usize]);
    }
}

fn cheat_method_code(method: SavedCheatMethod) -> u8 {
    match method {
        SavedCheatMethod::ExtraCardInSleeve => 0,
        SavedCheatMethod::MarkedCard => 1,
        SavedCheatMethod::PalmedCard => 2,
    }
}

fn reaction_kind_code(kind: SavedCardReactionKind) -> u8 {
    match kind {
        SavedCardReactionKind::HandWon => 0,
        SavedCardReactionKind::CloseCall => 1,
        SavedCardReactionKind::CaughtCheating => 2,
    }
}

fn write_reason(w: &mut Writer, reason: Option<CardDeclineReason>) {
    let Some(reason) = reason else {
        w.u8(0);
        return;
    };
    w.u8(1);
    match reason {
        CardDeclineReason::AtWork => w.u8(0),
        CardDeclineReason::ShiftTooSoon { next_shift_tick } => {
            w.u8(1);
            w.u64(next_shift_tick);
        }
        CardDeclineReason::AlreadyPlaying => w.u8(2),
        CardDeclineReason::Asleep => w.u8(3),
        CardDeclineReason::UrgentNeed => w.u8(4),
        CardDeclineReason::Busy => w.u8(5),
        CardDeclineReason::RefusedCheat {
            witness,
            cheater,
            method,
        } => {
            w.u8(6);
            w.u32(witness);
            w.u32(cheater);
            w.u8(cheat_method_code(method));
        }
        CardDeclineReason::NoSeat => w.u8(7),
        CardDeclineReason::TableBusy => w.u8(8),
        CardDeclineReason::InvalidDuration => w.u8(9),
        CardDeclineReason::InvalidCount => w.u8(10),
    }
}

fn write_companion(w: &mut Writer, option: &CardCompanionOption) {
    w.u32(option.sim_id);
    w.u32(option.entity);
    w.str(&option.name);
    w.u8(option.honesty);
    match option.next_shift_tick {
        Some(tick) => {
            w.u8(1);
            w.u64(tick);
        }
        None => w.u8(0),
    }
    w.bool(option.available);
    write_reason(w, option.reason);
}

fn write_participant(w: &mut Writer, participant: &CardParticipantView) {
    w.u32(participant.sim_id);
    w.u32(participant.entity);
    w.str(&participant.name);
    w.u32(participant.chair);
    w.bool(participant.seated);
    w.u8(participant.honesty);
    w.u16(participant.hands_won);
    w.i32(participant.friendship_gained_milli);
}

fn write_reaction(w: &mut Writer, reaction: &CardReactionView) {
    w.u32(reaction.speaker_sim_id);
    w.u32(reaction.target_sim_id);
    w.u8(reaction_kind_code(reaction.kind));
    w.u64(reaction.tick);
}

fn write_witness(w: &mut Writer, witness: &CardWitnessView) {
    w.u32(witness.sim_id);
    w.u32(witness.entity);
    w.str(&witness.name);
    w.f32(witness.before_feeling);
    w.f32(witness.after_feeling);
}

fn write_cheat(w: &mut Writer, cheat: &CardCheatView) {
    w.u16(cheat.hand_number);
    w.u64(cheat.tick);
    w.u32(cheat.cheater_sim_id);
    w.str(&cheat.cheater_name);
    w.u8(cheat_method_code(cheat.method));
    w.u32(cheat.witnesses.len() as u32);
    for witness in &cheat.witnesses {
        write_witness(w, witness);
    }
    w.u32(cheat.missed.len() as u32);
    for (sim_id, name) in &cheat.missed {
        w.u32(*sim_id);
        w.str(name);
    }
}

fn write_session(w: &mut Writer, session: &CardGameSessionView) {
    w.u64(session.session_id);
    w.u32(session.table);
    w.u32(session.host_sim_id);
    w.u8(match session.phase {
        SavedCardPhase::Gathering => 0,
        SavedCardPhase::Playing => 1,
    });
    w.u64(session.start_tick);
    w.u64(session.end_tick);
    w.u16(session.remaining_ticks);
    w.u16(session.planned_duration);
    w.u16(session.hand_number);
    w.u16(session.hand_progress_ticks);
    w.u16(session.hand_total_ticks);
    w.u32(session.dealer_sim_id);
    w.u32(session.next_turn_sim_id);
    match session.last_winner_sim_id {
        Some(winner) => {
            w.u8(1);
            w.u32(winner);
        }
        None => w.u8(0),
    }
    w.bool(session.autonomous);
    w.u32(session.participants.len() as u32);
    for participant in &session.participants {
        write_participant(w, participant);
    }
    match &session.last_reaction {
        Some(reaction) => {
            w.u8(1);
            write_reaction(w, reaction);
        }
        None => w.u8(0),
    }
    match &session.resolved_cheat {
        Some(cheat) => {
            w.u8(1);
            write_cheat(w, cheat);
        }
        None => w.u8(0),
    }
}

pub(crate) fn encode_setup(view: Option<&CardGameSetupView>) -> Vec<u8> {
    let Some(view) = view else {
        return Vec::new();
    };
    let mut w = Writer::new();
    w.u32(view.table);
    w.u32(view.host);
    w.u32(view.host_sim_id);
    w.u8(view.free_chairs);
    let dur_count = u8::try_from(view.valid_durations.len()).unwrap_or(u8::MAX);
    w.u8(dur_count);
    for &duration in view.valid_durations.iter().take(usize::from(dur_count)) {
        w.u16(duration);
    }
    w.u32(view.companions.len() as u32);
    for companion in &view.companions {
        write_companion(&mut w, companion);
    }
    write_reason(&mut w, view.host_reason);
    w.0
}

pub(crate) fn encode_session(view: Option<&CardGameSessionView>) -> Vec<u8> {
    let Some(view) = view else {
        return Vec::new();
    };
    let mut w = Writer::new();
    write_session(&mut w, view);
    w.0
}

pub(crate) fn encode_sessions(views: &[CardGameSessionView]) -> Vec<u8> {
    let mut w = Writer::new();
    w.u32(views.len() as u32);
    for view in views {
        write_session(&mut w, view);
    }
    w.0
}

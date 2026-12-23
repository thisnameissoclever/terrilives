//! Binary view encoders for browser career shift minigame offers and summaries (issue #397).

use crate::binary_wire::WireWriter;
use terri_sim::career_minigames::{ActiveCareerOfferView, CareerMinigameSummaryView};

const WIRE_VERSION: u8 = 1;

pub fn encode_active_offer(view: Option<&ActiveCareerOfferView>) -> Vec<u8> {
    let Some(view) = view else {
        return Vec::new();
    };
    let mut w = WireWriter::with_version(WIRE_VERSION);
    w.u64(view.offer_id);
    w.u32(view.entity);
    w.u32(view.sim.0);
    w.str(&view.sim_name);
    w.u32(view.career);
    w.str(&view.job_id);
    w.str(&view.job_title);
    w.str(&view.path_label);
    w.str(&view.minigame_id);
    w.str(&view.title);
    w.str(&view.cta_label);
    w.str(&view.headline);
    w.str(&view.subtext);
    w.u64(view.seed);
    w.u16(view.max_steps);
    w.i64(view.max_bonus_cents);
    w.u64(view.offered_at_tick);
    w.u64(view.shift_start_tick);
    w.u64(view.shift_end_tick);
    w.into_bytes()
}

pub fn encode_summary(view: &CareerMinigameSummaryView) -> Vec<u8> {
    let mut w = WireWriter::with_version(WIRE_VERSION);
    w.bool(view.offers_enabled);
    w.bool(view.has_active_offer_for_sim);
    w.opt_u64(view.active_offer_id);
    w.opt_str(view.active_minigame_id.as_deref());
    w.opt_str(view.active_minigame_title.as_deref());
    w.opt_str(view.active_cta_label.as_deref());
    w.opt_i64(view.active_max_bonus_cents);
    match &view.latest_settlement {
        Some(s) => {
            w.bool(true);
            w.u64(s.offer_id);
            w.u32(s.sim.0);
            w.u32(s.career);
            w.str(&s.job_title);
            w.str(&s.minigame_title);
            w.i64(s.bonus_cents);
            w.u16(s.score);
            w.u16(s.max_score);
            w.u64(s.shift_start_tick);
            w.u64(s.settled_tick);
        }
        None => w.bool(false),
    }
    w.into_bytes()
}

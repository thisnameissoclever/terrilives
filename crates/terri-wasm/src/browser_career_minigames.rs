//! Binary view encoders for browser career shift minigame offers and summaries (issue #397).

use terri_sim::career_minigames::{ActiveCareerOfferView, CareerMinigameSummaryView};

const WIRE_VERSION: u8 = 1;

struct Writer(Vec<u8>);

impl Writer {
    fn new() -> Self {
        Self(vec![WIRE_VERSION])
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

    fn i64(&mut self, value: i64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn str(&mut self, value: &str) {
        let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
        self.u32(len);
        self.0.extend_from_slice(&value.as_bytes()[..len as usize]);
    }

    fn opt_u64(&mut self, value: Option<u64>) {
        match value {
            Some(v) => {
                self.bool(true);
                self.u64(v);
            }
            None => self.bool(false),
        }
    }

    fn opt_i64(&mut self, value: Option<i64>) {
        match value {
            Some(v) => {
                self.bool(true);
                self.i64(v);
            }
            None => self.bool(false),
        }
    }

    fn opt_str(&mut self, value: Option<&str>) {
        match value {
            Some(s) => {
                self.bool(true);
                self.str(s);
            }
            None => self.bool(false),
        }
    }
}

pub fn encode_active_offer(view: Option<&ActiveCareerOfferView>) -> Vec<u8> {
    let Some(view) = view else {
        return Vec::new();
    };
    let mut w = Writer::new();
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
    w.0
}

pub fn encode_summary(view: &CareerMinigameSummaryView) -> Vec<u8> {
    let mut w = Writer::new();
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
    w.0
}

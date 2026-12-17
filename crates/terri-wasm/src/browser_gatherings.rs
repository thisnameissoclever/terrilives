//! Binary view encoders for browser neighborhood and gathering UI (issue #396).

use terri_sim::gatherings::{ActiveGatheringView, GatheringPlannerView, NeighborhoodOverview};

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

    fn i64(&mut self, value: i64) {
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

    fn opt_u32(&mut self, value: Option<u32>) {
        match value {
            Some(v) => {
                self.bool(true);
                self.u32(v);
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

pub fn encode_planner(view: Option<&GatheringPlannerView>) -> Vec<u8> {
    let Some(view) = view else {
        return Vec::new();
    };
    let mut w = Writer::new();
    w.u32(view.host_entity);
    w.u32(view.host_sim_id);
    w.str(&view.host_name);
    w.u32(view.start_hour);
    w.u32(view.current_hour);
    w.u32(view.resident_count);
    w.i64(view.food_cost_per_diner_cents);
    w.i64(view.household_funds_cents);
    w.bool(view.active_gathering);
    w.u32(view.neighbors.len() as u32);
    for n in &view.neighbors {
        w.u32(n.sim_id);
        w.str(&n.name);
        w.str(&n.household_name);
        w.str(&n.home_lot_name);
        w.str(&n.career_title);
        w.str(&n.shift_summary);
        w.bool(n.work_conflict);
        w.bool(n.distrust_refusal);
        w.f32(n.feeling_with_host);
        w.bool(n.met_household);
        w.opt_str(n.habit_label.as_deref());
        w.opt_str(n.habit_detail.as_deref());
        w.opt_u32(n.plus_one_sim_id);
        w.opt_str(n.plus_one_name.as_deref());
    }
    w.0
}

pub fn encode_active(view: Option<&ActiveGatheringView>) -> Vec<u8> {
    let Some(view) = view else {
        return Vec::new();
    };
    let mut w = Writer::new();
    w.u64(view.id);
    w.str(&view.title);
    w.u32(view.host_sim_id);
    w.str(&view.host_name);
    w.u8(view.phase.code());
    w.u64(view.start_tick);
    w.u64(view.end_tick);
    w.i64(view.food_cost_cents);
    w.bool(view.dinner_called);
    w.u16(view.dinners_served);
    w.u16(view.extra_dinners_served);
    w.bool(view.can_call_dinner);
    w.u32(view.guests.len() as u32);
    for g in &view.guests {
        w.u32(g.sim_id);
        w.opt_u32(g.entity);
        w.str(&g.name);
        w.str(&g.home_lot_name);
        w.str(&g.career_title);
        w.opt_u32(g.plus_one_of);
        w.u8(g.status.code());
        w.u8(g.decline_reason.code());
        w.str(&g.goal_label);
        w.opt_str(g.habit_label.as_deref());
        w.bool(g.habit_acted);
        w.bool(g.ate_dinner);
        w.u32(g.unmet_residents.len() as u32);
        for (res_id, res_name) in &g.unmet_residents {
            w.u32(*res_id);
            w.str(res_name);
        }
    }
    w.u32(view.activity_notes.len() as u32);
    for note in &view.activity_notes {
        w.str(note);
    }
    w.0
}

pub fn encode_neighborhood(view: &NeighborhoodOverview) -> Vec<u8> {
    let mut w = Writer::new();
    w.u32(view.lot_count as u32);
    w.u32(view.workplace_count as u32);
    w.u32(view.household_count as u32);
    w.u32(view.neighbors.len() as u32);
    for n in &view.neighbors {
        w.u32(n.sim_id);
        w.str(&n.name);
        w.str(&n.household_name);
        w.str(&n.home_lot_name);
        w.str(&n.location_kind);
        w.str(&n.location_label);
        w.str(&n.tier);
        w.str(&n.career_title);
        w.str(&n.shift_summary);
        w.opt_str(n.habit_label.as_deref());
        w.u16(n.habit_count);
        w.f32(n.feeling_with_selected);
        w.bool(n.met_by_household);
        w.str(&n.last_story_summary);
        w.opt_u32(n.on_lot_entity);
    }
    w.0
}

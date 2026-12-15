//! Bounded personal honesty stat; its initial value is reproducible from saved identity.
use crate::{SimId, SimRng};
use bevy_ecs::prelude::Component;

/// How honest a Sim is when playing social games, from 1 (least honest) to 100 (most honest).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Honesty(u8);

impl Honesty {
    /// Constructs an honesty value inside `1..=100`, rejecting 0 or anything above 100.
    pub fn new(value: u8) -> Option<Self> {
        (1..=100).contains(&value).then_some(Self(value))
    }

    pub fn value(self) -> u8 {
        self.0
    }

    /// Deterministic initial honesty derived from `id` without touching the shared `SimRng`.
    pub fn initial(id: SimId) -> Self {
        Self(1 + SimRng::from_seed(0x484F_4E45_5354 ^ u64::from(id.0)).range(100) as u8)
    }

    /// Probability that this participant considers cheating once during a card session.
    /// Honest Sims rarely cheat (0.5% at 100), while low honesty raises the chance up to ~25%.
    pub fn session_cheat_probability(self) -> f32 {
        let h = f32::from(self.0) / 100.0;
        0.005 + 0.25 * (1.0 - h) * (1.0 - h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honesty_bounds_and_monotonic_cheat_probability_are_pinned() {
        assert!(Honesty::new(0).is_none());
        assert!(Honesty::new(101).is_none());
        let dishonest = Honesty::new(1).unwrap();
        let mid = Honesty::new(50).unwrap();
        let honest = Honesty::new(100).unwrap();
        assert!((honest.session_cheat_probability() - 0.005).abs() < 1e-6);
        assert!((mid.session_cheat_probability() - 0.0675).abs() < 1e-6);
        assert!((dishonest.session_cheat_probability() - 0.250025).abs() < 1e-6);
        assert!(dishonest.session_cheat_probability() > mid.session_cheat_probability());
        assert!(mid.session_cheat_probability() > honest.session_cheat_probability());
    }

    #[test]
    fn honesty_initial_values_are_stable_varied_and_bounded() {
        let values: Vec<_> = (0..100)
            .map(|id| Honesty::initial(SimId(id)).value())
            .collect();
        assert!(values.iter().all(|v| (1..=100).contains(v)));
        assert!(values.windows(2).any(|p| p[0] != p[1]));
        let repeat: Vec<_> = (0..100)
            .map(|id| Honesty::initial(SimId(id)).value())
            .collect();
        assert_eq!(values, repeat);
    }
}

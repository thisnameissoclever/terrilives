//! The hashed illness rolls ([IL-save] item 9 in
//! `docs/specs/2026-11-28-illness.md`).
//!
//! Each roll hashes a purpose label, the kind's code, a digest of the saved
//! random stream, the game minute and the housemate's permanent id. It draws
//! nothing from the shared stream, so an illness roll cannot move any later
//! outcome in the game, and it is a pure function of saved state, so a
//! replay or a reload rolls the same way.
use terri_core::{FnvHasher, SimId, SimRng};
use terri_data::pack::IllnessKind;

const ORIGIN: &[u8] = b"illness-origin-v1";
const LENGTH: &[u8] = b"illness-length-v1";

fn generator(purpose: &[u8], kind: u16, stream: u64, tick: u64, sim: SimId) -> SimRng {
    let mut hash = FnvHasher::default();
    hash.write_bytes(purpose);
    hash.write_u64(u64::from(kind));
    hash.write_u64(stream);
    hash.write_u64(tick);
    hash.write_u64(u64::from(sim.0));
    SimRng::from_seed(hash.finish())
}

/// Uniform in [0, 1): the housemate falls ill with `kind` when this is
/// below the day's chance.
pub(crate) fn origin_draw(stream: u64, kind: u16, tick: u64, sim: SimId) -> f32 {
    generator(ORIGIN, kind, stream, tick, sim).next_f32()
}

/// A whole number of game days from the kind's shortest course to its
/// longest, each equally likely.
pub(crate) fn length_days(stream: u64, kind: &IllnessKind, tick: u64, sim: SimId) -> u16 {
    let span = usize::from(kind.max_days - kind.min_days) + 1;
    let offset = generator(LENGTH, kind.code, stream, tick, sim).range(span);
    kind.min_days + offset as u16
}

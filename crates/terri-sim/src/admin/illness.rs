//! The illness edits (issue 380, [IL-admin] in
//! `docs/specs/2026-11-28-illness.md`): start an illness of a stated kind,
//! length and elapsed time, and end one. Neither draws a random number.
//! A start replaces a current illness, which first ends with the admin as
//! its reason, so the Log shows the end and then the new onset. A start of
//! a kind whose class is switched off is refused, so no illness of a
//! switched-off class exists ([P8] in the slice 1 plan).
use super::housemate::person;
use super::AdminRefusal;
use crate::illness::{self, EndReason, Illnesses};
use crate::Content;
use bevy_ecs::prelude::*;
use terri_core::admin::AdminEdit;
use terri_core::{SimClock, SimId};

pub(super) fn validate(world: &World, change: &AdminEdit) -> Result<(), AdminRefusal> {
    match *change {
        AdminEdit::StartIllness {
            sim,
            kind,
            length_days,
            elapsed_minutes,
        } => {
            person(world, sim)?;
            let pack = world.resource::<Content>().0;
            let kind = u16::try_from(kind)
                .ok()
                .and_then(|code| pack.illness.kind(code))
                .ok_or(AdminRefusal::UnknownContent)?;
            // A switched-off class has no illnesses at all. The shell has no
            // sentence of its own for this yet, so it reads as content the
            // panel cannot offer.
            if !world.resource::<Illnesses>().class_enabled(kind.class) {
                return Err(AdminRefusal::UnknownContent);
            }
            let course = u64::from(length_days) * u64::from(pack.tuning.day_ticks);
            let now = world.resource::<SimClock>().tick;
            if u64::from(elapsed_minutes) >= course || u64::from(elapsed_minutes) > now {
                return Err(AdminRefusal::OutOfRange);
            }
            Ok(())
        }
        AdminEdit::EndIllness { sim } => {
            person(world, sim)?;
            if world.resource::<Illnesses>().get(SimId(sim)).is_none() {
                return Err(AdminRefusal::NotFound);
            }
            Ok(())
        }
        _ => unreachable!("only illness edits are routed here"),
    }
}

pub(super) fn apply(world: &mut World, change: &AdminEdit) {
    match *change {
        AdminEdit::StartIllness {
            sim,
            kind,
            length_days,
            elapsed_minutes,
        } => {
            let now = world.resource::<SimClock>().tick;
            // A start on someone already ill ends that illness first, so
            // the Log shows it ending before the new one begins. On a well
            // housemate this does nothing.
            illness::end(world, SimId(sim), EndReason::Admin);
            illness::start(
                world,
                SimId(sim),
                kind as u16,
                now - u64::from(elapsed_minutes),
                length_days as u16,
            );
        }
        AdminEdit::EndIllness { sim } => illness::end(world, SimId(sim), EndReason::Admin),
        _ => unreachable!("only illness edits are routed here"),
    }
}

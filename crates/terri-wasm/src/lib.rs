//! The ONLY crate that knows JavaScript exists.
//! Nothing in here may contain simulation logic.
#[cfg(test)]
mod activity_log_tests;
#[cfg(test)]
mod player_order_tests;

#[cfg(test)]
use terri_core::Needs;
use terri_core::{
    Agent, CommandQueue, NeedId, Position, SimCommand, TileGrid, NEED_MAX, NEED_MIN, SAVE_MAGIC,
    SAVE_SCHEMA_VERSION,
};
use terri_sim::{Content, Sim};
use wasm_bindgen::prelude::*;

mod admin_exports;
mod binary_wire;
#[cfg(test)]
mod book_commerce_tests;
mod browser_bills;
mod browser_card_games;
mod browser_career_minigames;
mod browser_gatherings;
mod browser_rooms;
#[cfg(test)]
mod card_game_tests;
#[cfg(test)]
mod career_minigame_tests;
#[cfg(test)]
mod character_tests;
#[cfg(test)]
mod gathering_tests;
#[cfg(test)]
mod room_transport_tests;
mod save_before_voice;

#[cfg(test)]
mod affinity_boundary_tests;
#[cfg(test)]
mod bed_assignment_tests;
#[cfg(test)]
mod calendar_boundary_tests;
#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod save_before_voice_tests;
#[cfg(test)]
mod save_v3_tests;
#[cfg(test)]
mod sim_details_tests;
#[cfg(test)]
mod skills_boundary_tests;
#[cfg(test)]
mod spawn_boundary_tests;
#[cfg(test)]
mod targeted_cleanup_tests;
#[cfg(test)]
mod unlimited_queue_tests;

/// The level a non-finite hunger argument is replaced with. Either end of
/// the range would do; what matters is that it is finite and in range.
/// `NEED_MAX` is chosen because it is the value the sim itself produces
/// for a fully fed agent, so nothing downstream sees a level it could not
/// have reached on its own.
const HUNGER_FOR_NON_FINITE: f32 = NEED_MAX;

/// The coordinate a non-finite position argument is replaced with. Tile
/// (0, 0) exists in every lot `Sim::new_with_lot` builds.
const COORD_FOR_NON_FINITE: f32 = 0.0;

/// Hostile or corrupt browser storage is bounded before postcard can allocate
/// vectors named by the payload. Far above the alpha's real save size.
const MAX_SAVE_BYTES: usize = 16_777_216;
const SAVE_HEADER_BYTES: usize = SAVE_MAGIC.len() + std::mem::size_of::<u16>();

fn save_length_is_allowed(length: usize) -> bool {
    (SAVE_HEADER_BYTES..=MAX_SAVE_BYTES).contains(&length)
}

#[cfg(test)]
fn encode_save(snapshot: &terri_core::SaveSnapshotV1) -> Vec<u8> {
    let payload = postcard::to_allocvec(snapshot).expect("SaveSnapshotV1 serialises");
    let mut bytes = Vec::with_capacity(SAVE_HEADER_BYTES + payload.len());
    bytes.extend_from_slice(&SAVE_MAGIC);
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend(payload);
    bytes
}

/// Forces a caller-supplied hunger into `NEED_MIN..=NEED_MAX`.
///
/// This is a **trust boundary**, and it is the only one in the workspace.
/// `terri-core` and `terri-sim` are entitled to assume their inputs are
/// valid; JavaScript is not a caller that can be asked to guarantee that,
/// since every `f32` here arrives as an unconstrained JS number narrowed
/// on the way in. Two specific values are why this function exists:
///
/// 1. `-1.0` is `world_hash`'s in-band "this entity has no `Needs`"
///    sentinel. A level equal to it digests identically to a `Needs`-less
///    entity at the same position, so a JS caller could silently collapse
///    a real distinction the determinism hash depends on. `terri-sim`
///    guards that with a `debug_assert!`, which is **compiled out of the
///    release build** - and `wasm-pack build` produces a release build,
///    so on the only target that ships, the guard is not there.
///
///    **Since the `Hunger` to `Needs` migration this half is redundant**:
///    `Needs` holds a private array and `Needs::set` clamps, so a
///    negative level is no longer constructible at all. Kept because the
///    boundary should not depend on a callee's internals for a guarantee
///    it states itself, but note that removing the clamp here would no
///    longer be observable - see reason 2 for the half that would be.
/// 2. `f32::NAN` does not self-heal, and **nothing downstream catches
///    it**: `f32::clamp` propagates NaN rather than replacing it, so
///    `Needs::set` stores a NaN faithfully. `advertise.rs` documents
///    where it ends up: NaN loses every comparison, so the agent would
///    simply never choose to do anything, forever, with no panic and no
///    log. This branch is the only thing standing in the way.
fn sanitize_hunger(hunger: f32) -> f32 {
    if hunger.is_nan() {
        HUNGER_FOR_NON_FINITE
    } else {
        // Finite or infinite; clamp handles the infinities correctly and
        // only NaN needed the branch above.
        hunger.clamp(NEED_MIN, NEED_MAX)
    }
}

/// Replaces a non-finite caller-supplied coordinate with a finite one.
///
/// A NaN or infinite `Position` is not a value the sim can recover from:
/// pathfinding floors it into a tile index, the movement step arithmetic
/// keeps it non-finite forever, and `world_hash` faithfully reports a
/// digest for a world that can no longer do anything. Finite but
/// out-of-lot coordinates are deliberately left alone - they are a
/// legitimate thing to ask for and the sim already handles them.
fn sanitize_coord(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        COORD_FOR_NON_FINITE
    }
}

#[wasm_bindgen]
pub struct SimHandle {
    sim: Sim,
}

fn placement_u32(value: f64) -> Option<u32> {
    (value.is_finite() && value.fract() == 0.0 && value >= 0.0 && value <= u32::MAX as f64)
        .then_some(value as u32)
}

/// One tie's relation from its JavaScript code [ES-atomic]: 0 through 3 are
/// `Relation` codes, 4 clears the pair, and anything else (including a
/// non-integer) is `None`, which refuses the whole edit.
fn edit_tie_relation(code: f64) -> Option<Option<terri_core::layout::Relation>> {
    match placement_u32(code)? {
        4 => Some(None),
        code => terri_core::layout::Relation::from_code(u8::try_from(code).ok()?).map(Some),
    }
}

fn placement_arguments(
    object: f64,
    x: f64,
    y: f64,
    facing: f64,
) -> Option<(u32, u32, u32, terri_core::Facing)> {
    let code = placement_u32(facing)?;
    let direction = u8::try_from(code)
        .ok()
        .and_then(terri_core::Facing::from_code)?;
    Some((
        placement_u32(object)?,
        placement_u32(x)?,
        placement_u32(y)?,
        direction,
    ))
}

/// A room from hostile JavaScript numbers, or `None` - [RT-boundary]. Four
/// corner numbers, and a doorway of three (axis, x, y) or none at all.
fn room_edit_arguments(
    corners: &[f64],
    doorway: &[f64],
) -> Option<terri_sim::placement::rooms::RoomEdit> {
    let [x0, y0, x1, y1] = corners else {
        return None;
    };
    let doorway = match doorway {
        [] => None,
        [axis, x, y] => Some(terri_core::layout::WallLine {
            axis: u8::try_from(placement_u32(*axis)?)
                .ok()
                .and_then(terri_core::layout::EdgeAxis::from_code)?,
            x: placement_u32(*x)?,
            y: placement_u32(*y)?,
        }),
        _ => return None,
    };
    Some(terri_sim::placement::rooms::RoomEdit {
        x0: placement_u32(*x0)?,
        y0: placement_u32(*y0)?,
        x1: placement_u32(*x1)?,
        y1: placement_u32(*y1)?,
        doorway,
    })
}

/// The directions an object has art for, given its `supports`: bit `n` for
/// facing code `n`.
fn facing_mask(supports: impl Fn(terri_core::Facing) -> bool) -> u32 {
    terri_core::Facing::ALL
        .into_iter()
        .filter(|&f| supports(f))
        .map(|f| 1u32 << f.code())
        .sum()
}

/// A wall edit from hostile JavaScript numbers, or `None` - [WT-boundary].
fn wall_edit_arguments(
    axis: f64,
    x: f64,
    y: f64,
    state: f64,
) -> Option<terri_sim::placement::walls::WallEdit> {
    use terri_core::layout::{EdgeAxis, WallState};
    let axis = u8::try_from(placement_u32(axis)?)
        .ok()
        .and_then(EdgeAxis::from_code)?;
    let state = u8::try_from(placement_u32(state)?)
        .ok()
        .and_then(WallState::from_code)?;
    Some(terri_sim::placement::walls::WallEdit {
        axis,
        x: placement_u32(x)?,
        y: placement_u32(y)?,
        state,
    })
}

fn window_line_arguments(axis: f64, x: f64, y: f64) -> Option<terri_core::layout::WallLine> {
    Some(terri_core::layout::WallLine {
        axis: u8::try_from(placement_u32(axis)?)
            .ok()
            .and_then(terri_core::layout::EdgeAxis::from_code)?,
        x: placement_u32(x)?,
        y: placement_u32(y)?,
    })
}

fn window_fit_arguments(
    axis: f64,
    x: f64,
    y: f64,
    model: f64,
) -> Option<terri_core::windows::WindowPlacement> {
    Some(terri_core::windows::WindowPlacement {
        line: window_line_arguments(axis, x, y)?,
        model: u8::try_from(placement_u32(model)?)
            .ok()
            .and_then(terri_core::windows::WindowModel::from_id)?,
    })
}

/// Preview words: refusal, placement count (0/1), optional descriptor, then line triples.
fn window_preview(sim: &Sim, edit: Option<terri_sim::placement::windows::WindowEdit>) -> Vec<u32> {
    use terri_sim::placement::{windows::validate_window_edit, PlacementRefusal};
    let Some(edit) = edit else {
        return vec![PlacementRefusal::InvalidInput as u32, 0];
    };
    match validate_window_edit(sim.world(), edit) {
        Err(reason) => vec![reason as u32, 0],
        Ok(plan) => {
            let mut words = vec![0, u32::from(plan.placement.is_some())];
            if let Some(window) = plan.placement {
                words.extend([
                    window.line.axis.code() as u32,
                    window.line.x,
                    window.line.y,
                    window.model.id() as u32,
                ]);
            }
            for line in plan.affected_lines {
                words.extend([line.axis.code() as u32, line.x, line.y]);
            }
            words
        }
    }
}

/// A floor edit's arguments, or `None` when the numbers are not a tile and a
/// covering at all - [FL-command]. Hostile input is refused here rather than
/// rounded into something the simulation would accept.
fn floor_edit_arguments(
    x: f64,
    y: f64,
    covering: f64,
) -> Option<terri_sim::placement::floors::FloorEdit> {
    let covering = u8::try_from(placement_u32(covering)?).ok()?;
    Some(terri_sim::placement::floors::FloorEdit {
        x: placement_u32(x)?,
        y: placement_u32(y)?,
        covering,
    })
}

/// Decodes a V5 payload, including one written before the lists appended to
/// it existed - [FL-save] and [FM-save].
///
/// The same trick `decode_save_payload` uses for the sleep-pressure list, and
/// for the same reason: postcard writes a struct's fields back to back, so an
/// older payload is a prefix of a newer one and one zero byte is each empty
/// list, absent optional record or false flag it lacks. One pad per appended
/// field, and a padded decode is accepted
/// only when every field the padding could have filled comes back zero-valued and
/// the snapshot re-encodes to exactly the padded bytes, so padding can never
/// invent a floor nobody laid or a family nobody has, nor complete a cut
/// length into an empty list.
///
/// Only a payload that ran OUT of bytes is padded. Any other failure means
/// the bytes decoded into something else and stopped making sense, and
/// padding such a payload rescues a corrupt save: a name whose length byte
/// grew by one eats a terminator, and the pad puts one back. Review finding
/// [F2] on PR 128 reproduced exactly that.
const LOCAL_BED_FINGERPRINT: u64 = 0xb38e_71a1_23bb_8273;

fn decode_v5(payload: &[u8]) -> Option<terri_core::SaveSnapshotV5> {
    let (fingerprint, _) = postcard::take_from_bytes::<u64>(payload).ok()?;
    if fingerprint == LOCAL_BED_FINGERPRINT {
        return decode_local_bed_v5(payload);
    }
    decode_current_v5(payload)
}

fn decode_local_bed_v5(payload: &[u8]) -> Option<terri_core::SaveSnapshotV5> {
    use terri_core::save::LocalBedSnapshotV5;
    let mut padded = payload.to_vec();
    for pad in 0..=2 {
        match postcard::take_from_bytes::<LocalBedSnapshotV5>(&padded) {
            Ok((snapshot, [])) => {
                if snapshot.world.content_fingerprint != LOCAL_BED_FINGERPRINT
                    || snapshot.sleeping_places.is_none()
                    || (pad >= 1 && !snapshot.boundaries.is_empty())
                    || (pad >= 2 && !snapshot.shyness.is_empty())
                    || postcard::to_allocvec(&snapshot).ok().as_deref() != Some(padded.as_slice())
                {
                    return None;
                }
                return Some(snapshot.into_current());
            }
            Err(postcard::Error::DeserializeUnexpectedEnd) if pad < 2 => padded.push(0),
            _ => return None,
        }
    }
    None
}

fn decode_current_v5(payload: &[u8]) -> Option<terri_core::SaveSnapshotV5> {
    /// The lists appended to V5 since it shipped, so an older payload is
    /// this many zero bytes short of a current one.
    const APPENDED_LISTS: usize = 18;
    let mut padded = payload.to_vec();
    for pad in 0..=APPENDED_LISTS {
        match postcard::take_from_bytes::<terri_core::SaveSnapshotV5>(&padded) {
            Ok((snapshot, [])) => {
                if snapshot.sleeping_places.is_some() != (pad <= 8) {
                    return None;
                }
                // Only the LAST `pad` appended fields must be zero-valued.
                // From the tail: grime, chores, targeted cleanup, affinities, skills,
                // dining, boundaries, shyness, sleeping
                // places, domestic, chronotypes, instincts, waiting, migration
                // flag, mortality, SimId ties, legacy ties, floors. Asking every
                // appended field to be empty at every pad level is how review
                // finding [F1] on PR 131 refused those saves.
                //
                // And a padded payload must be exactly what this snapshot
                // encodes to. Postcard writes every length in its shortest
                // form but reads the long form too, so a save cut inside a
                // two-byte length such as 128 would otherwise be padded
                // into a length of zero and load with that whole list
                // gone. Review finding [F1] on PR 134.
                if pad > 0 && postcard::to_allocvec(&snapshot).ok().as_deref() != Some(&padded[..])
                {
                    return None;
                }
                let family = snapshot.family.ties().len();
                let by_index = snapshot.family_by_index.ties().len();
                let mortality = usize::from(snapshot.mortality.is_some());
                let waiting = snapshot.waiting_needs.len();
                let migrated = usize::from(snapshot.death_default_applied);
                let invented: usize = [
                    usize::from(snapshot.grime.is_some()),
                    usize::from(snapshot.chores.is_some()),
                    usize::from(snapshot.targeted_cleanup.is_some()),
                    usize::from(snapshot.affinities.is_some()),
                    usize::from(snapshot.skills.is_some()),
                    usize::from(snapshot.dining.is_some()),
                    snapshot.boundaries.len(),
                    snapshot.shyness.len(),
                    usize::from(snapshot.sleeping_places.is_some()),
                    usize::from(snapshot.domestic.is_some()),
                    snapshot.chronotype_offsets.len(),
                    snapshot.self_preservation.len(),
                    waiting,
                    migrated,
                    mortality,
                    family,
                    by_index,
                    snapshot.floors.tiles().len(),
                ]
                .iter()
                .take(pad)
                .sum();
                return (invented == 0).then_some(snapshot);
            }
            Err(postcard::Error::DeserializeUnexpectedEnd) => padded.push(0),
            _ => return None,
        }
    }
    None
}

/// Decodes V1 with its historical entity-row and empty-tail migrations.
fn decode_save_payload(payload: &[u8]) -> Option<terri_core::SaveSnapshotV1> {
    let current = match postcard::take_from_bytes::<terri_core::SaveSnapshotV1>(payload) {
        Ok((snapshot, rest)) => rest.is_empty().then_some(snapshot),
        Err(_) => {
            let mut padded = payload.to_vec();
            padded.push(0);
            match postcard::take_from_bytes::<terri_core::SaveSnapshotV1>(&padded) {
                Ok((snapshot, [])) if snapshot.sleep_pressure.is_empty() => Some(snapshot),
                _ => None,
            }
        }
    };
    current.or_else(|| save_before_voice::decode(payload))
}

#[wasm_bindgen]
impl SimHandle {
    #[wasm_bindgen(js_name = shelfBookOffsetsPtr)]
    pub fn shelf_book_offsets_ptr(&self) -> *const u32 {
        self.sim.render_buffer().shelf_book_offsets.as_ptr()
    }
    #[wasm_bindgen(js_name = shelfBookCountsPtr)]
    pub fn shelf_book_counts_ptr(&self) -> *const u32 {
        self.sim.render_buffer().shelf_book_counts.as_ptr()
    }
    #[wasm_bindgen(js_name = shelfBookMasksPtr)]
    pub fn shelf_book_masks_ptr(&self) -> *const u32 {
        self.sim.render_buffer().shelf_book_masks.as_ptr()
    }
    #[wasm_bindgen(js_name = shelfBookMaskCount)]
    pub fn shelf_book_mask_count(&self) -> usize {
        self.sim.render_buffer().shelf_book_masks.len()
    }
    #[wasm_bindgen(js_name = droppedBookIdsPtr)]
    pub fn dropped_book_ids_ptr(&self) -> *const u32 {
        self.sim.render_buffer().dropped_book_ids.as_ptr()
    }
    #[wasm_bindgen(js_name = droppedBookPositionsPtr)]
    pub fn dropped_book_positions_ptr(&self) -> *const f32 {
        self.sim.render_buffer().dropped_book_positions.as_ptr()
    }
    #[wasm_bindgen(js_name = droppedBookCount)]
    pub fn dropped_book_count(&self) -> usize {
        self.sim.render_buffer().dropped_book_ids.len()
    }
    #[wasm_bindgen(js_name = carriedBooksPtr)]
    pub fn carried_books_ptr(&self) -> *const u32 {
        self.sim.render_buffer().carried_books.as_ptr()
    }
    pub fn reading_copies_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_copies.as_ptr()
    }

    #[wasm_bindgen(js_name = readingStagesPtr)]
    pub fn reading_stages_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_stages.as_ptr()
    }
    #[wasm_bindgen(js_name = readingSeatsPtr)]
    pub fn reading_seats_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_seats.as_ptr()
    }

    pub fn seated_furniture_ptr(&self) -> *const u32 {
        self.sim.render_buffer().seated_furniture.as_ptr()
    }

    pub fn seated_places_ptr(&self) -> *const u32 {
        self.sim.render_buffer().seated_places.as_ptr()
    }

    pub fn seated_whole_ptr(&self) -> *const u32 {
        self.sim.render_buffer().seated_whole.as_ptr()
    }

    /// Resolve projected ordinals to authored IDs once when loading model metadata.
    pub fn model_seat_ids(&self, model: &str) -> Vec<String> {
        let pack = self.sim.world().resource::<terri_sim::Content>().0;
        pack.find(model).map_or_else(Vec::new, |id| {
            pack.object(id)
                .seats
                .iter()
                .map(|seat| seat.id.clone())
                .collect()
        })
    }

    pub fn reading_home_shelves_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_home_shelves.as_ptr()
    }

    pub fn reading_home_slots_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_home_slots.as_ptr()
    }

    pub fn reading_reach_remaining_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_reach_remaining.as_ptr()
    }

    pub fn reading_reach_totals_ptr(&self) -> *const u32 {
        self.sim.render_buffer().reading_reach_totals.as_ptr()
    }
    #[wasm_bindgen(js_name = readingJourneys)]
    pub fn reading_journeys(&self) -> Vec<u8> {
        postcard::to_allocvec(&self.sim.reading_journeys()).expect("reading projection serializes")
    }
    #[wasm_bindgen(js_name = readingAvailableTitles)]
    pub fn reading_available_titles(
        &mut self,
        person: f64,
        object: f64,
        action: &str,
    ) -> Vec<String> {
        let (Some(person), Some(object)) = (placement_u32(person), placement_u32(object)) else {
            return vec![];
        };
        self.sim.reading_available_titles(person, object, action)
    }
    #[wasm_bindgen(js_name = readingTransferDetails)]
    pub fn reading_transfer_details(&self) -> Vec<u32> {
        self.sim.reading_transfer_details()
    }
    #[wasm_bindgen(js_name = readingActionBenefits)]
    pub fn reading_action_benefits(&self, object: f64, action: &str) -> Vec<f32> {
        if !object.is_finite()
            || object.fract() != 0.0
            || object < 0.0
            || object >= f64::from(u32::MAX)
        {
            return vec![];
        }
        self.sim.reading_action_benefits(object as u32, action)
    }
    #[wasm_bindgen(js_name = readingProgress)]
    pub fn reading_progress(&self, person: f64, title: &str) -> Vec<u8> {
        let value = if person.is_finite()
            && person.fract() == 0.0
            && person >= 0.0
            && person < f64::from(u32::MAX)
        {
            self.sim.reading_progress(person as u32, title)
        } else {
            None
        };
        postcard::to_allocvec(&value).expect("reading progress serializes")
    }
    #[wasm_bindgen(constructor)]
    pub fn new(width: usize, height: usize) -> SimHandle {
        SimHandle {
            sim: Sim::new_with_lot(width, height),
        }
    }

    /// The shipped lot from `content/lot.toml`: sized, walled, and with
    /// every authored object already standing on it.
    ///
    /// This is how the game starts. The constructor above builds an empty
    /// room of a caller-chosen size and stays for tests and for anything
    /// that wants a blank lot; it is **not** what the page should use,
    /// because a hand-typed size and a hand-typed object list are a
    /// second copy of content that nothing keeps in sync ([L17] is what
    /// that costs to diagnose).
    ///
    /// No arguments, so nothing to sanitise: the lot comes from the
    /// compiled pack, which `build.rs` validated at build time.
    ///
    /// It syncs the render buffer, so the objects are visible to
    /// JavaScript before the first `tick`.
    pub fn from_lot() -> SimHandle {
        let mut handle = SimHandle {
            sim: Sim::new_from_shipped_lot(),
        };
        handle.sim.sync_render_buffer();
        handle
    }

    /// Constructs a new world with a 64-bit seed supplied as two unsigned halves.
    pub fn from_lot_with_seed(low: u32, high: u32) -> SimHandle {
        let seed = u64::from(low) | (u64::from(high) << 32);
        let mut handle = SimHandle {
            sim: Sim::new_from_shipped_lot_with_seed(seed),
        };
        handle.sim.sync_render_buffer();
        handle
    }

    /// The living person's integer instinct, or -1 when unavailable.
    pub fn self_preservation_of(&self, entity: u32) -> f64 {
        self.sim
            .world()
            .try_query::<(terri_core::Entity, &Agent, &terri_core::SelfPreservation)>()
            .and_then(|mut query| {
                query
                    .iter(self.sim.world())
                    .find(|(person, _, _)| person.index_u32() == entity)
                    .map(|(_, _, instinct)| f64::from(instinct.0))
            })
            .unwrap_or(-1.0)
    }

    /// The lot's width in tiles. The page needs it to place the camera
    /// and to scale depth, and reading it back from the simulation is
    /// what stops those from being a second hand-maintained copy of the
    /// lot's dimensions.
    pub fn lot_width(&self) -> usize {
        self.sim.world().resource::<TileGrid>().width()
    }

    /// The lot's height in tiles. See [`SimHandle::lot_width`].
    pub fn lot_height(&self) -> usize {
        self.sim.world().resource::<TileGrid>().height()
    }

    /// Saved base surfaces in row-major order, independent of original house coordinates.
    pub fn world_surfaces(&self) -> Vec<u8> {
        self.sim
            .world()
            .get_resource::<terri_core::WorldSurfaces>()
            .map_or_else(Vec::new, |s| s.tiles.clone())
    }
    /// Initial camera framing only. Geometry uses saved walls and surfaces.
    pub fn house_size(&self) -> Vec<u32> {
        let (width, height) = self.sim.world().resource::<Content>().0.lot.house;
        vec![width, height]
    }

    /// The street's column, the lot's last one across the yard from the front
    /// door where commutes end, or -1 when the door has no yard beyond it -
    /// [OS-street] in `docs/specs/2026-09-22-the-outside.md`.
    pub fn street_column(&self) -> i32 {
        let content = self.sim.world().resource::<Content>().0;
        let width = self.sim.world().resource::<TileGrid>().width() as u32;
        terri_sim::portals::street_exit(content, width).map_or(-1, |(x, _)| x as i32)
    }

    /// `[hue, strength, lightness]` a street tile's floor art is drawn under -
    /// [OS-street].
    pub fn street_look(&self) -> Vec<f32> {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .lot
            .street_look
            .to_vec()
    }

    /// `[hue, strength, lightness]` a yard tile's floor art is drawn under, as
    /// a colourway's - [OS-yard].
    pub fn yard_look(&self) -> Vec<f32> {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .lot
            .yard_look
            .to_vec()
    }

    /// Current fixed-step simulation tick. The shell uses this for day-based
    /// autosave scheduling; it is simulation time, never wall-clock time.
    pub fn sim_tick(&self) -> u64 {
        self.sim.world().resource::<terri_core::SimClock>().tick
    }

    /// Authored fixed-step ticks in one simulated day. Kept beside
    /// `sim_tick` so the shell never hardcodes the content calendar.
    pub fn day_ticks(&self) -> u32 {
        self.sim.world().resource::<Content>().0.tuning.day_ticks
    }

    /// The weekday of the current tick, 0 (Monday) to 6 (Sunday) - [CAL-week]
    /// in `docs/specs/2026-10-06-calendar.md`. Derived from the tick and
    /// content through `terri_core::clock::weekday`, the definition the
    /// careers schedule against, so the shell never works out a weekday of
    /// its own. Nothing about it is saved.
    pub fn weekday_index(&self) -> u32 {
        let tuning = &self.sim.world().resource::<Content>().0.tuning;
        u32::from(terri_core::clock::weekday(
            self.sim_tick(),
            tuning.day_ticks,
            tuning.first_weekday,
        ))
    }

    /// The season of the current tick, 0 (Spring) to 3 (Winter) - [SEA-year]
    /// in `docs/specs/2026-10-17-seasons.md`. Derived from the tick and
    /// content through `terri_core::clock::season`, like `weekday_index`, so
    /// the shell never works out a season of its own. Nothing about it is
    /// saved.
    pub fn season_index(&self) -> u32 {
        let tuning = &self.sim.world().resource::<Content>().0.tuning;
        u32::from(terri_core::clock::season(
            self.sim_tick(),
            tuning.day_ticks,
            tuning.days_per_season,
            tuning.first_season,
        ))
    }

    /// The yard grass's `[hue, strength, lightness]` change in each season,
    /// flattened, Spring first: twelve numbers - [SEA-yard]. Content, so the
    /// shell reads it once and composes the current season's row with
    /// `yard_look`.
    pub fn season_yard_looks(&self) -> Vec<f32> {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .tuning
            .season_yard_looks
            .concat()
    }

    /// Saved legacy wall cells, interleaved `[x0, y0, x1, y1, ...]`.
    /// Furniture occupancy is not wall ownership. V1 custom worlds retain
    /// their frozen legacy presentation; V2/V3 explicit layouts use their own
    /// saved cells. Edge layouts return no cells and use `wall_edges`.
    /// The renderer rebuilds this copied data after Load. Exterior boundaries
    /// are drawn separately from the saved lot dimensions.
    pub fn wall_tiles(&self) -> Vec<u32> {
        use terri_core::layout::{SavedLayout, LEGACY_WALL_TILES};
        let walls = match self.sim.world().resource::<SavedLayout>() {
            SavedLayout::LegacyAuthoredV1 => LEGACY_WALL_TILES.as_slice(),
            SavedLayout::LegacyCells { walls } => walls.as_slice(),
            SavedLayout::EdgeWallsV1 { .. }
            | SavedLayout::EdgeWallsV2 { .. }
            | SavedLayout::EdgeWallsV3 { .. } => &[],
        };
        walls.iter().flat_map(|&(x, y)| [x, y]).collect()
    }

    /// Three words per window: axis (0 vertical, 1 horizontal), x, y
    /// ([WN-state] in `docs/specs/2026-09-22-windows.md`). Separate from
    /// `wall_edges` rather than a fourth state in its fourth word, so a
    /// reader that has never heard of windows cannot mistake one for a
    /// doorway and walk a sim through it.
    pub fn window_lines(&self) -> Vec<u32> {
        use terri_core::layout::{EdgeAxis, SavedLayout};
        self.sim
            .world()
            .resource::<SavedLayout>()
            .window_lines()
            .iter()
            .flat_map(|line| [u32::from(line.axis == EdgeAxis::Horizontal), line.x, line.y])
            .collect()
    }

    /// Content for visual weather: seed, four daily chances, event hours,
    /// earliest/latest start hours, grounded leaf hours and falling minutes.
    /// Historical packs without weather return an empty list.
    pub fn weather_tuning(&self) -> Vec<f64> {
        let Some(weather) = self.sim.world().resource::<Content>().0.tuning.weather else {
            return Vec::new();
        };
        std::iter::once(f64::from(weather.seed))
            .chain(weather.event_day_chance.into_iter().map(f64::from))
            .chain(
                [
                    weather.event_hours,
                    weather.earliest_hour,
                    weather.latest_hour,
                    weather.leaf_ground_hours,
                    weather.fall_minutes,
                ]
                .into_iter()
                .map(f64::from),
            )
            .collect()
    }

    /// Canonical descriptors: axis, x, y, public model ID. Stride is four.
    pub fn window_placements(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_core::layout::SavedLayout>()
            .window_placements()
            .iter()
            .flat_map(|window| {
                [
                    window.line.axis.code() as u32,
                    window.line.x,
                    window.line.y,
                    window.model.id() as u32,
                ]
            })
            .collect()
    }

    /// Stable public model ID and width pairs, in catalogue order.
    pub fn window_catalogue(&self) -> Vec<u32> {
        (1..=9)
            .map(|id| terri_core::windows::WindowModel::from_id(id).unwrap())
            .flat_map(|model| [model.id() as u32, model.width()])
            .collect()
    }

    pub fn window_catalogue_names(&self) -> Vec<String> {
        [
            "Sash",
            "Cottage",
            "Arched",
            "Sliding",
            "Steel-grid",
            "Twin casement",
            "Picture",
            "Craftsman",
            "Clerestory",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    }

    pub fn window_edit_preview(&self, axis: f64, x: f64, y: f64, model: f64) -> Vec<u32> {
        window_preview(
            &self.sim,
            window_fit_arguments(axis, x, y, model)
                .map(terri_sim::placement::windows::WindowEdit::Fit),
        )
    }

    pub fn window_removal_preview(&self, axis: f64, x: f64, y: f64) -> Vec<u32> {
        window_preview(
            &self.sim,
            window_line_arguments(axis, x, y)
                .map(terri_sim::placement::windows::WindowEdit::Remove),
        )
    }

    /// Queue acceptance only. An accepted command clears the previous result.
    pub fn fit_window(&mut self, axis: f64, x: f64, y: f64, model: f64) -> bool {
        let Some(window) = window_fit_arguments(axis, x, y, model) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::FitWindow {
            axis: window.line.axis,
            x: window.line.x,
            y: window.line.y,
            model: window.model,
        })
        .expect("a window edit serializes");
        self.enqueue_command(&bytes)
    }

    /// Queue acceptance only. Read the result after tick or flush_commands.
    pub fn remove_window(&mut self, axis: f64, x: f64, y: f64) -> bool {
        let Some(line) = window_line_arguments(axis, x, y) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::RemoveWindow {
            axis: line.axis,
            x: line.x,
            y: line.y,
        })
        .expect("a window removal serializes");
        self.enqueue_command(&bytes)
    }

    /// Empty while pending or before any result, otherwise one refusal code (zero is success).
    /// Reading does not consume a result; a newly accepted window command clears it.
    pub fn last_window_edit_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_window_result
            .map_or_else(Vec::new, |result| {
                vec![result.reason.map_or(0, |reason| reason as u32)]
            })
    }

    /// 0 uses legacy wall cells; 1 uses explicit edges, including an empty set.
    pub fn wall_layout_kind(&self) -> u32 {
        u32::from(
            self.sim
                .world()
                .resource::<terri_core::layout::SavedLayout>()
                .has_edges(),
        )
    }

    /// Four words per segment: axis (0 vertical, 1 horizontal), x, y, doorway.
    pub fn wall_edges(&self) -> Vec<u32> {
        use terri_core::layout::{EdgeAxis, SavedLayout};
        match self.sim.world().resource::<SavedLayout>() {
            layout if layout.has_edges() => layout
                .edges()
                .iter()
                .flat_map(|edge| {
                    [
                        u32::from(edge.axis == EdgeAxis::Horizontal),
                        edge.x,
                        edge.y,
                        u32::from(edge.doorway),
                    ]
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Advances one fixed tick and refreshes the render buffer.
    pub fn tick(&mut self) {
        self.sim.tick();
        self.sim.sync_render_buffer();
    }

    /// Applies staged player commands while the fixed-step driver is paused.
    /// This refreshes the render buffer but deliberately does not advance the
    /// simulation clock or run needs, autonomy, movement, or interactions.
    pub fn flush_commands(&mut self) {
        self.sim.flush_commands();
        self.sim.sync_render_buffer_after_commands();
    }

    /// Owned projection: refusal code, origin, facing, rectangle, body, foreground.
    /// f64 inputs preserve hostile JS values until release-mode validation.
    pub fn placement_preview(&self, object: f64, x: f64, y: f64, facing: f64) -> Vec<f64> {
        use terri_sim::placement::{object_definition, validate_placement, PlacementRefusal};
        let mut out = vec![
            PlacementRefusal::InvalidInput as u32 as f64,
            x,
            y,
            facing,
            0.0,
            0.0,
            0.0,
            -1.0,
        ];
        let Some((object, x, y, direction)) = placement_arguments(object, x, y, facing) else {
            return out;
        };
        if let Some((_, definition, _)) = object_definition(self.sim.world(), object) {
            let footprint = definition.footprint_at(direction);
            out[4] = footprint.width as f64;
            out[5] = footprint.depth as f64;
            out[6] = definition
                .facing_sprites
                .get(direction)
                .unwrap_or(definition.sprite) as f64;
            out[7] = definition
                .facing_foreground_sprites
                .get(direction)
                .map_or(-1.0, |s| s as f64);
        }
        out[0] = validate_placement(self.sim.world(), object, (x, y), direction)
            .err()
            .map_or(0.0, |reason| reason as u32 as f64);
        out
    }

    /// Queue acceptance only. The eventual result is read after the drain.
    pub fn place_object(&mut self, object: f64, x: f64, y: f64, facing: f64) -> bool {
        let Some((object, x, y, facing)) = placement_arguments(object, x, y, facing) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::PlaceObject {
            object,
            x,
            y,
            facing,
        })
        .expect("placement serializes");
        self.enqueue_command(&bytes)
    }

    pub fn object_facing(&self, object: f64) -> Option<u32> {
        let object = placement_u32(object)?;
        terri_sim::placement::object_definition(self.sim.world(), object)
            .map(|(_, _, f)| f.code() as u32)
    }

    pub fn object_facing_mask(&self, object: f64) -> u32 {
        placement_u32(object)
            .and_then(|id| terri_sim::placement::object_definition(self.sim.world(), id))
            .map_or(0, |(_, definition, _)| {
                facing_mask(|f| definition.supports(f))
            })
    }

    /// The refusal code this wall edit would get, or zero when it would be
    /// applied - [WT-boundary]. Never writes. Axis 0 is vertical and 1
    /// horizontal, as `wall_edges` numbers them; state 0 is open, 1 a wall,
    /// 2 a doorway and 3 a window ([WN-state]). Anything else is
    /// `InvalidInput`.
    pub fn wall_edit_preview(&self, axis: f64, x: f64, y: f64, state: f64) -> u32 {
        use terri_sim::placement::{walls::validate_wall_edit, PlacementRefusal};
        let Some(edit) = wall_edit_arguments(axis, x, y, state) else {
            return PlacementRefusal::InvalidInput as u32;
        };
        validate_wall_edit(self.sim.world(), edit)
            .err()
            .map_or(0, |reason| reason as u32)
    }

    /// Queue acceptance only. The eventual result is read after the drain,
    /// from `last_wall_edit_result`.
    pub fn set_wall_edge(&mut self, axis: f64, x: f64, y: f64, state: f64) -> bool {
        let Some(edit) = wall_edit_arguments(axis, x, y, state) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::SetWallEdge {
            axis: edit.axis,
            x: edit.x,
            y: edit.y,
            state: edit.state,
        })
        .expect("a wall edit serializes");
        self.enqueue_command(&bytes)
    }

    /// `[axis, x, y, state, refusal]` of the last wall edit a drain handled,
    /// refusal zero when it was applied; empty before the first.
    pub fn last_wall_edit_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_wall_result
            .map_or_else(Vec::new, |result| {
                vec![
                    u32::from(result.edit.axis.code()),
                    result.edit.x,
                    result.edit.y,
                    u32::from(result.edit.state.code()),
                    result.reason.map_or(0, |r| r as u32),
                ]
            })
    }

    /// The floor coverings the player may choose, in content order -
    /// [FL-content] in `docs/specs/2026-09-22-floors.md`. A covering's id is
    /// its place here counted from 1; 0 is no covering at all.
    pub fn covering_names(&self) -> Vec<String> {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .coverings
            .iter()
            .map(|covering| covering.name.clone())
            .collect()
    }

    /// Three words per family tie: the lower SimId, the higher, and the
    /// relation the lower one is to the higher - [FM-save] in
    /// `docs/specs/2026-09-22-family.md`. SimIds rather than entity indices
    /// because a tie outlives the slot ([FM-identity]); `sim_id_of` gives
    /// the SimId at an entity index. Sorted, and empty for a household of
    /// strangers.
    pub fn family_ties(&self) -> Vec<u32> {
        self.sim
            .world()
            .get_resource::<terri_core::layout::FamilyTies>()
            .map_or_else(Vec::new, |family| {
                family
                    .ties()
                    .iter()
                    .flat_map(|&(low, high, relation)| [low, high, u32::from(relation)])
                    .collect()
            })
    }

    /// Whether deprivation can currently cause death.
    pub fn death_enabled(&self) -> bool {
        self.sim.death_enabled()
    }

    pub fn set_death_enabled(&mut self, enabled: bool) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::SetDeathEnabled(enabled))
            .expect("death setting serializes");
        self.enqueue_command(&bytes)
    }

    pub fn death_warning(&self, index: u32) -> String {
        self.sim.death_warning(index).unwrap_or_default()
    }

    /// Whether colds and flu can begin, on by default (issue 380).
    pub fn common_illness_enabled(&self) -> bool {
        self.sim.common_illness_enabled()
    }

    /// Stages the common illness setting. True means the command was
    /// queued; the drain applies it, and Build mode refuses it there.
    pub fn set_common_illness_enabled(&mut self, enabled: bool) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::SetCommonIllness { enabled })
            .expect("common illness setting serializes");
        self.enqueue_command(&bytes)
    }

    /// `[kind code, whole days since onset, stage code]` for the living
    /// housemate at `entity_index`, with stage 0 worsening, 1 peak and 2
    /// easing; empty for a well housemate and anything else. The length is
    /// left out on purpose ([IL-calls] item 16).
    pub fn illness_of(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .illness_of(entity_index)
            .map_or_else(Vec::new, |view| {
                vec![
                    f64::from(view.kind),
                    view.days_so_far as f64,
                    f64::from(view.stage as u8),
                ]
            })
    }

    /// The label of the housemate's illness, such as "Flu", or an empty
    /// string when they are well or are not a living housemate.
    pub fn illness_label_of(&self, entity_index: u32) -> String {
        self.sim
            .illness_of(entity_index)
            .map_or_else(String::new, |view| view.label)
    }

    /// The content label of the illness kind with code `kind`, such as
    /// "Flu", for the sick-day lines that name an illness after it has
    /// ended; empty for a code no kind has, including one too large to be a
    /// kind code.
    pub fn illness_kind_label(&self, kind: u32) -> String {
        u16::try_from(kind)
            .ok()
            .and_then(|kind| self.sim.illness_kind_label(kind))
            .map_or_else(String::new, str::to_owned)
    }

    /// Give the flu (illness slice 2): `[kind code, length days]`, what the
    /// admin panel's button sends as `StartIllness` for the housemate at
    /// `entity_index` now. The kind is the one the content marks
    /// `admin_give`; the length is drawn as a rolled onset's would be, from
    /// the saved stream's digest, the kind, the minute and the housemate, so
    /// it reads the same within a minute (`Sim::flu_start_of`). Empty for
    /// anything but a living housemate, for content with no kind to give,
    /// and while that kind's class is switched off.
    pub fn flu_start_of(&self, entity_index: u32) -> Vec<u32> {
        self.sim
            .flu_start_of(entity_index)
            .map_or_else(Vec::new, |(kind, days)| {
                vec![u32::from(kind), u32::from(days)]
            })
    }

    /// What sending the worker at `entity_index` to work now would come to
    /// while they are kept home sick (illness slice 2), as
    /// `[arrival_tick, pay_cents, late_points, stay_home_points]`: the tick
    /// they would clock in (while on the way, the tick they are expected
    /// to), the shift's pay for the minutes from then to the end, the whole
    /// points a late arrival takes off the shift's score, and the whole
    /// points staying home takes off. Every figure comes from the rules
    /// that settle the shift. Empty without a sick day for a shift still
    /// open, and for anything but a living housemate. Numbers rather than
    /// `u32`s because ticks are `u64`, as in the other tick reads. Cheap
    /// enough for once a game minute: one route search and one replay of
    /// the walk.
    pub fn go_to_work_estimate_of(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .go_to_work_estimate_of(entity_index)
            .map_or_else(Vec::new, |estimate| {
                vec![
                    estimate.arrival_tick as f64,
                    estimate.pay_cents as f64,
                    f64::from(estimate.late_points),
                    f64::from(estimate.stay_home_points),
                ]
            })
    }

    /// The sick day of the worker at `entity_index` (illness slice 2):
    /// `[1, start_tick, end_tick, kind]` while kept home for the open shift,
    /// `[2, score, base, kind]` when their last settled shift was a sick day,
    /// with the score that joined the week and the full shift's base, and
    /// empty otherwise or for anything but a living housemate. `kind` is the
    /// code of the illness kind that kept them home, kept after it ends.
    pub fn sick_day_of(&self, entity_index: u32) -> Vec<f64> {
        use terri_sim::attendance::SickDayView;
        match self.sim.sick_day_of(entity_index) {
            None => Vec::new(),
            Some(SickDayView::Home {
                start_tick,
                end_tick,
                kind,
            }) => vec![1.0, start_tick as f64, end_tick as f64, f64::from(kind)],
            Some(SickDayView::Settled { score, base, kind }) => {
                vec![2.0, f64::from(score), f64::from(base), f64::from(kind)]
            }
        }
    }

    /// The share of a full shift's score a sick day adds to the week, from
    /// the compiled illness tuning, for the sick-day wording.
    pub fn sick_day_score_share(&self) -> f32 {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .illness
            .sick_day_score_share
    }

    /// Stages recording that the sim at entity index `who` is `relation` to
    /// the sim at index `to`, with 4 for no relation at all - [FM-tie].
    /// False when the numbers are not two indices and a relation.
    pub fn set_family_tie(&mut self, who: f64, to: f64, relation: f64) -> bool {
        let code = placement_u32(relation).and_then(|code| u8::try_from(code).ok());
        let (Some(who), Some(to), Some(code)) = (placement_u32(who), placement_u32(to), code)
        else {
            return false;
        };
        // 4 is "no relation": one past the relations there are, so the wire
        // grows by appending a relation rather than by moving this.
        let relation = match code {
            4 => None,
            code => match terri_core::layout::Relation::from_code(code) {
                Some(relation) => Some(relation),
                None => return false,
            },
        };
        let bytes = postcard::to_allocvec(&SimCommand::SetFamilyTie { who, to, relation })
            .expect("a family tie serializes");
        self.enqueue_command(&bytes)
    }

    /// `[who, to, relation, refusal]` of the last tie a drain handled, the
    /// relation 4 for none and the refusal zero when it was applied; empty
    /// before the first.
    pub fn last_family_tie_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_family_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.who,
                    result.to,
                    result
                        .relation
                        .map_or(4, |relation| u32::from(relation.code())),
                    result.reason.map_or(0, |r| r as u32),
                ]
            })
    }

    /// Each covering's colour shift, three numbers each in content order -
    /// [FL-draw]. The renderer appends them to the shift table the yard and
    /// the street already use, so a painted tile writes a row of it.
    pub fn covering_looks(&self) -> Vec<f32> {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .coverings
            .iter()
            .flat_map(|covering| covering.look)
            .collect()
    }

    /// Three words per painted tile: x, y, covering - [FL-save]. Sorted by
    /// tile, and empty for a house nobody has painted.
    pub fn floor_tiles(&self) -> Vec<u32> {
        self.sim
            .world()
            .get_resource::<terri_core::layout::SavedFloors>()
            .map_or_else(Vec::new, |floors| {
                floors
                    .tiles()
                    .iter()
                    .flat_map(|&(x, y, covering)| [x, y, u32::from(covering)])
                    .collect()
            })
    }

    /// The refusal code laying this covering would get, or zero when it
    /// would be applied - [FL-command]. Never writes.
    pub fn floor_edit_preview(&self, x: f64, y: f64, covering: f64) -> u32 {
        use terri_sim::placement::{floors::validate_floor_edit, PlacementRefusal};
        let Some(edit) = floor_edit_arguments(x, y, covering) else {
            return PlacementRefusal::InvalidInput as u32;
        };
        validate_floor_edit(self.sim.world(), edit)
            .err()
            .map_or(0, |r| r as u32)
    }

    /// Stages laying `covering` on the tile at (x, y), 0 to take one away.
    /// False when the numbers are not a tile and a covering at all.
    pub fn set_floor(&mut self, x: f64, y: f64, covering: f64) -> bool {
        let Some(edit) = floor_edit_arguments(x, y, covering) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::SetFloor {
            x: edit.x,
            y: edit.y,
            covering: edit.covering,
        })
        .expect("a floor edit serializes");
        self.enqueue_command(&bytes)
    }

    /// `[x, y, covering, refusal]` of the last floor change a drain handled,
    /// refusal zero when it was applied; empty before the first.
    pub fn last_floor_edit_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_floor_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.edit.x,
                    result.edit.y,
                    u32::from(result.edit.covering),
                    result.reason.map_or(0, |r| r as u32),
                ]
            })
    }

    /// Every object for sale - [BM-shell]: four words each, the pack object
    /// index, the price, the mask of directions it has art for (bit `n` for
    /// facing code `n`) and its base direction. In pack order; the shell
    /// decides how to list them. Names come from `catalogue_names`.
    pub fn catalogue(&self) -> Vec<u32> {
        let content = self.sim.world().resource::<Content>().0;
        content
            .catalogue()
            .flat_map(|(id, object, price)| {
                [
                    id.0,
                    price,
                    facing_mask(|f| object.supports(f)),
                    u32::from(object.base_facing.code()),
                ]
            })
            .collect()
    }

    /// The display name of each object `catalogue` lists, in the same order.
    pub fn catalogue_names(&self) -> Vec<String> {
        let content = self.sim.world().resource::<Content>().0;
        content
            .catalogue()
            .map(|(_, object, _)| object.display_name().to_string())
            .collect()
    }

    /// Model name and description pairs, in the same order as `catalogue`.
    pub fn catalogue_details(&self) -> Vec<String> {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .catalogue()
            .flat_map(|(_, object, _)| {
                object
                    .presentation
                    .as_ref()
                    .map_or([String::new(), String::new()], |text| {
                        [object.name.clone(), text.description.clone()]
                    })
            })
            .collect()
    }

    /// What each object `catalogue` lists is good for, in the same order: bit
    /// `i` is set for need index `i`, the order of `need_names` - [CB-serves].
    pub fn catalogue_needs(&self) -> Vec<u32> {
        let content = self.sim.world().resource::<Content>().0;
        content
            .catalogue()
            .map(|(id, _, _)| terri_sim::usable_catalogue_needs(content, id))
            .collect()
    }

    /// The purchase preview - [BM-shell]: the same eight numbers as
    /// `placement_preview`, for an object not yet on the lot. `definition` is
    /// a pack object index from `catalogue`. Never writes.
    pub fn purchase_preview(&self, definition: f64, x: f64, y: f64, facing: f64) -> Vec<f64> {
        use terri_sim::placement::purchase::{for_sale, validate_purchase, Purchase};
        use terri_sim::placement::PlacementRefusal;
        let mut out = vec![
            PlacementRefusal::InvalidInput as u32 as f64,
            x,
            y,
            facing,
            0.0,
            0.0,
            0.0,
            -1.0,
        ];
        let Some((definition, x, y, direction)) = placement_arguments(definition, x, y, facing)
        else {
            return out;
        };
        if let Some((object, _)) = for_sale(self.sim.world(), definition) {
            let footprint = object.footprint_at(direction);
            out[4] = footprint.width as f64;
            out[5] = footprint.depth as f64;
            out[6] = object
                .facing_sprites
                .get(direction)
                .unwrap_or(object.sprite) as f64;
            out[7] = object
                .facing_foreground_sprites
                .get(direction)
                .map_or(-1.0, |s| s as f64);
        }
        out[0] = validate_purchase(
            self.sim.world(),
            Purchase {
                definition,
                x,
                y,
                facing: direction,
            },
        )
        .err()
        .map_or(0.0, |reason| reason as u32 as f64);
        out
    }

    /// Queue acceptance only. The eventual result is read after the drain,
    /// from `last_purchase_result`.
    pub fn buy_object(&mut self, definition: f64, x: f64, y: f64, facing: f64) -> bool {
        let Some((definition, x, y, facing)) = placement_arguments(definition, x, y, facing) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::BuyObject {
            definition,
            x,
            y,
            facing,
        })
        .expect("a purchase serializes");
        self.enqueue_command(&bytes)
    }

    /// `[definition, x, y, facing, refusal, object]` of the last purchase a
    /// drain handled: refusal zero when it was bought, and `object` the new
    /// object's entity index, or `u32::MAX` when nothing was bought. Empty
    /// before the first.
    pub fn last_purchase_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_purchase_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.purchase.definition,
                    result.purchase.x,
                    result.purchase.y,
                    u32::from(result.purchase.facing.code()),
                    result.reason.map_or(0, |r| r as u32),
                    result.object.unwrap_or(u32::MAX),
                ]
            })
    }

    /// Stages a new housemate named `name`, with pack personality
    /// `personality` and pack traits `traits`, moving in - [CS-command] in
    /// `docs/specs/2026-09-22-create-a-sim.md`. Queue acceptance only;
    /// `last_housemate_result` reports what the drain did. An index that is
    /// not a whole number is refused here, and so is a name or a trait
    /// list past the tuned limits: the drain would refuse it anyway, and a
    /// staged command that long could be saved and then refused by the
    /// loader's size checks.
    pub fn add_housemate(&mut self, name: &str, personality: f64, traits: &[f64]) -> bool {
        let Some(personality) = placement_u32(personality) else {
            return false;
        };
        let Some(traits) = traits
            .iter()
            .map(|&index| placement_u32(index))
            .collect::<Option<Vec<u32>>>()
        else {
            return false;
        };
        let name = name.trim();
        if !self.housemate_fields_within_bounds(name, traits.len(), 0) {
            return false;
        }
        let bytes = postcard::to_allocvec(&SimCommand::AddHousemate {
            name: name.to_string(),
            personality,
            traits,
        })
        .expect("a move-in serializes");
        self.enqueue_command(&bytes)
    }

    /// Stages a housemate with a chosen integer instinct from 0 through 100.
    pub fn add_housemate_with_instinct(
        &mut self,
        name: &str,
        personality: f64,
        traits: &[f64],
        instinct: f64,
    ) -> bool {
        let Some(instinct) = placement_u32(instinct).filter(|value| *value <= 100) else {
            return false;
        };
        let Some(personality) = placement_u32(personality) else {
            return false;
        };
        let Some(traits) = traits
            .iter()
            .map(|&index| placement_u32(index))
            .collect::<Option<Vec<u32>>>()
        else {
            return false;
        };
        let name = name.trim();
        if !self.housemate_fields_within_bounds(name, traits.len(), 0) {
            return false;
        }
        let bytes = postcard::to_allocvec(&SimCommand::AddHousemateWithInstinct {
            name: name.to_string(),
            personality,
            traits,
            instinct: instinct as u8,
        })
        .expect("a move-in serializes");
        self.enqueue_command(&bytes)
    }

    /// [ES-atomic]: stages one edit of a living person by SimId. `ties` is a
    /// flat list of relative SimId and relation code pairs; code 4 clears
    /// the pair and codes 0 through 3 are `Relation` codes. With
    /// `keep_personality` set, `personality` is ignored whatever it holds,
    /// NaN included, and never reaches the command; otherwise it must pass
    /// `placement_u32`. Every other number passes `placement_u32`, and the
    /// trimmed name, which is what gets serialized, must fit the name,
    /// trait and tie bounds; `enqueue_command` checks the bounds again for
    /// raw bytes. Queue acceptance only: read the outcome from
    /// `last_edit_result`.
    pub fn edit_housemate(
        &mut self,
        sim: f64,
        name: &str,
        keep_personality: bool,
        personality: f64,
        traits: &[f64],
        ties: &[f64],
    ) -> bool {
        let Some(sim) = placement_u32(sim) else {
            return false;
        };
        let personality = if keep_personality {
            None
        } else {
            match placement_u32(personality) {
                Some(index) => Some(index),
                None => return false,
            }
        };
        let Some(traits) = traits
            .iter()
            .map(|&index| placement_u32(index))
            .collect::<Option<Vec<u32>>>()
        else {
            return false;
        };
        if !ties.len().is_multiple_of(2) {
            return false;
        }
        let Some(ties) = ties
            .chunks_exact(2)
            .map(|pair| Some((placement_u32(pair[0])?, edit_tie_relation(pair[1])?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let name = name.trim();
        if !self.housemate_fields_within_bounds(name, traits.len(), ties.len()) {
            return false;
        }
        let bytes = postcard::to_allocvec(&SimCommand::EditHousemate {
            sim,
            name: name.to_string(),
            personality,
            traits,
            ties,
        })
        .expect("an edit serializes");
        self.enqueue_command(&bytes)
    }

    /// `[]` before any edit; otherwise the refusal code or 0, the edited
    /// person's entity index or `u32::MAX`, and the answer number
    /// [ES-atomic].
    pub fn last_edit_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_edit_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.reason.map_or(0, |reason| reason as u32),
                    result.sim.unwrap_or(u32::MAX),
                    result.handled,
                ]
            })
    }

    /// The archetype the editor may preselect for this entity index, or
    /// `u32::MAX` when the person's effects match no single archetype or
    /// nobody lives at the index ("Keep current personality").
    pub fn personality_index_of(&self, index: u32) -> u32 {
        self.sim.personality_archetype_of(index).unwrap_or(u32::MAX)
    }

    /// `[refusal, sim, handled]` of the last move-in a drain handled -
    /// [CS-command]: refusal zero when the housemate moved in, `sim` the
    /// newcomer's entity index or `u32::MAX` when nobody did, and how many
    /// move-ins this world has handled. Empty before the first.
    pub fn last_housemate_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_housemate_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.reason.map_or(0, |r| r as u32),
                    result.sim.unwrap_or(u32::MAX),
                    result.handled,
                ]
            })
    }

    /// The name of each pack personality, in pack order, as the New
    /// housemate form lists them - [CS-command].
    pub fn personality_labels(&self) -> Vec<String> {
        let content = self.sim.world().resource::<Content>().0;
        content
            .personalities
            .iter()
            .map(|personality| terri_sim::household::personality_label(&personality.id))
            .collect()
    }

    /// What each pack personality is like, aligned with
    /// `personality_labels` - [CS-personality].
    pub fn personality_descriptions(&self) -> Vec<String> {
        let content = self.sim.world().resource::<Content>().0;
        content
            .personalities
            .iter()
            .map(|personality| personality.description.clone())
            .collect()
    }

    /// How many people the household has, and the most it may have -
    /// [CS-command]: `[size, most]`.
    pub fn household_size(&self) -> Vec<u32> {
        vec![
            terri_sim::household::household_size(self.sim.world()) as u32,
            terri_sim::household::MAX_HOUSEHOLD_SIZE as u32,
        ]
    }

    /// How the sky lights the house - [OS-daylight] in
    /// `docs/specs/2026-09-22-the-outside.md`: `[interior shade at noon,
    /// exposure lost per tile]`, from the tuning file.
    pub fn daylight_tuning(&self) -> Vec<f32> {
        let tuning = self.sim.world().resource::<Content>().0.tuning;
        vec![
            tuning.interior_daylight_shade,
            tuning.daylight_reach_per_tile,
        ]
    }

    /// The most characters a new housemate's name may have, and the most
    /// traits - [CS-command]: `[name_chars, traits]`, from the tuning file.
    pub fn housemate_limits(&self) -> Vec<u32> {
        let tuning = self.sim.world().resource::<Content>().0.tuning;
        vec![tuning.housemate_name_max_chars, tuning.housemate_max_traits]
    }

    /// `[refusal, payout]` for selling the object carrying entity index
    /// `object` - [SL-shell] in `docs/specs/2026-09-22-selling-furniture.md`:
    /// the refusal code, zero when it would sell, and what the sale would pay
    /// back, zero when it would not. Never writes. An index that is not a
    /// whole number is `InvalidInput`.
    pub fn sale_preview(&self, object: f64) -> Vec<u32> {
        use terri_sim::placement::sale::validate_sale;
        use terri_sim::placement::PlacementRefusal;
        let Some(object) = placement_u32(object) else {
            return vec![PlacementRefusal::InvalidInput as u32, 0];
        };
        match validate_sale(self.sim.world(), object) {
            Ok(plan) => vec![0, plan.payout],
            Err(reason) => vec![reason as u32, 0],
        }
    }

    /// Stages the sale of the object carrying entity index `object`
    /// ([SL-command]). Queue acceptance only; `last_sale_result` reports what
    /// the drain did.
    pub fn sell_object(&mut self, object: f64) -> bool {
        let Some(object) = placement_u32(object) else {
            return false;
        };
        let bytes =
            postcard::to_allocvec(&SimCommand::SellObject { object }).expect("a sale serializes");
        self.enqueue_command(&bytes)
    }

    /// Stages a land purchase on `side` (0 behind the house, 1 the left side,
    /// 2 the right side; land expansion, issue 254). Queue acceptance only;
    /// `last_land_result` reports what the drain did.
    pub fn buy_land(&mut self, side: u32) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::BuyLand { side })
            .expect("a land purchase serializes");
        self.enqueue_command(&bytes)
    }

    /// `[length, depth, area, price_cents, remaining_cents, affordable]` for
    /// the strip on `side`, from the same numbers a purchase uses; empty for
    /// an unknown side. A quote changes nothing.
    pub fn land_quote(&self, side: u32) -> Vec<f64> {
        let Some(side) = terri_sim::land::Side::from_index(side) else {
            return Vec::new();
        };
        let quote = terri_sim::land::quote(self.sim.world(), side);
        vec![
            f64::from(quote.length),
            f64::from(quote.depth),
            f64::from(quote.area),
            quote.price_cents as f64,
            quote.remaining_cents as f64,
            if quote.affordable() { 1.0 } else { 0.0 },
        ]
    }

    /// `[side, refusal, charged_cents]` of the last land purchase a drain
    /// handled: refusal zero and the cents charged when it bought, or the
    /// refusal code and zero. Empty before any purchase.
    pub fn last_land_result(&self) -> Vec<f64> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_land_result
            .map_or_else(Vec::new, |result| {
                vec![
                    f64::from(result.side),
                    f64::from(result.reason.map_or(0, |r| r as u32)),
                    result.charged_cents.unwrap_or(0) as f64,
                ]
            })
    }

    /// `[x, y]` of the house's north-west tile: the grid's origin until land
    /// is bought behind or beside the house (land expansion, issue 254).
    pub fn house_origin(&self) -> Vec<u32> {
        let (x, y) = terri_sim::lot_frame::origin(self.sim.world());
        vec![x, y]
    }

    /// `[object, refusal, payout]` of the last sale a drain handled: refusal
    /// zero and the amount paid when it sold, or the refusal code and zero.
    /// Empty before any sale.
    pub fn last_sale_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_sale_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.object,
                    result.reason.map_or(0, |r| r as u32),
                    result.payout.unwrap_or(0),
                ]
            })
    }

    /// The colourway names, in content order - [RC-ui] in
    /// `docs/specs/2026-09-22-colourways.md`. The first is the art as drawn;
    /// a colourway's index here is the number a command and the render
    /// buffer carry.
    pub fn colourway_names(&self) -> Vec<String> {
        let content = self.sim.world().resource::<Content>().0;
        content.colourways.iter().map(|c| c.name.clone()).collect()
    }

    /// `[hue, strength, lightness]` for each colourway, in content order and
    /// flattened - [RC-shift]: the shift the shader applies.
    pub fn colourway_shifts(&self) -> Vec<f32> {
        let content = self.sim.world().resource::<Content>().0;
        content
            .colourways
            .iter()
            .flat_map(|c| [c.hue, c.strength, c.lightness])
            .collect()
    }

    /// The colourway the placed object carrying entity index `object` is
    /// drawn in, or `u32::MAX` when no placed object carries that index or it
    /// is not a whole number. Never writes.
    pub fn object_colourway(&self, object: f64) -> u32 {
        let world = self.sim.world();
        placement_u32(object)
            .and_then(|object| terri_sim::placement::object_definition(world, object))
            .map_or(u32::MAX, |(entity, _, _)| {
                world
                    .get::<terri_core::Colourway>(entity)
                    .map_or(0, |colourway| colourway.0)
            })
    }

    /// Stages drawing the object carrying entity index `object` in colourway
    /// `colourway` ([RC-command]). Queue acceptance only;
    /// `last_colourway_result` reports what the drain did.
    pub fn set_colourway(&mut self, object: f64, colourway: f64) -> bool {
        let (Some(object), Some(colourway)) = (placement_u32(object), placement_u32(colourway))
        else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::SetColourway { object, colourway })
            .expect("a colourway change serializes");
        self.enqueue_command(&bytes)
    }

    /// `[object, refusal, colourway]` of the last colourway change a drain
    /// handled: refusal zero when it applied. Empty before any.
    pub fn last_colourway_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_colourway_result
            .map_or_else(Vec::new, |result| {
                vec![
                    result.object,
                    result.reason.map_or(0, |r| r as u32),
                    result.colourway,
                ]
            })
    }

    /// Stages buying object definition `definition` at tile (x, y) facing
    /// `facing` in colourway `colourway` ([RC-slice-buy]). Queue acceptance
    /// only; `last_purchase_result` reports what the drain did.
    pub fn buy_object_in_colourway(
        &mut self,
        definition: f64,
        x: f64,
        y: f64,
        facing: f64,
        colourway: f64,
    ) -> bool {
        let (Some((definition, x, y, facing)), Some(colourway)) = (
            placement_arguments(definition, x, y, facing),
            placement_u32(colourway),
        ) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::BuyObjectInColourway {
            definition,
            x,
            y,
            facing,
            colourway,
        })
        .expect("a purchase in a colourway serializes");
        self.enqueue_command(&bytes)
    }

    /// `[refusal, changes]` for this room - [RT-boundary]: the refusal code,
    /// zero when it would be built, and 1 when building it would change the
    /// house, 0 when its outline already stands exactly. Never writes.
    /// `corners` is two opposite corner tiles, `[x0, y0, x1, y1]`; `doorway` is
    /// `[axis, x, y]` for one line of the outline, axis numbered as
    /// `wall_edges` numbers it, or empty for none. Anything else is
    /// `InvalidInput`, which changes nothing.
    pub fn room_edit_preview(&self, corners: &[f64], doorway: &[f64]) -> Vec<u32> {
        use terri_sim::placement::{rooms::validate_room, PlacementRefusal};
        let Some(edit) = room_edit_arguments(corners, doorway) else {
            return vec![PlacementRefusal::InvalidInput as u32, 0];
        };
        match validate_room(self.sim.world(), edit) {
            Ok(plan) => vec![0, u32::from(plan.changed)],
            Err(reason) => vec![reason as u32, 0],
        }
    }

    /// Queue acceptance only. The eventual result is read after the drain,
    /// from `last_room_result`.
    pub fn build_room(&mut self, corners: &[f64], doorway: &[f64]) -> bool {
        let Some(edit) = room_edit_arguments(corners, doorway) else {
            return false;
        };
        let bytes = postcard::to_allocvec(&SimCommand::BuildRoom {
            x0: edit.x0,
            y0: edit.y0,
            x1: edit.x1,
            y1: edit.y1,
            doorway: edit.doorway,
        })
        .expect("a room serializes");
        self.enqueue_command(&bytes)
    }

    /// `[x0, y0, x1, y1, refusal]` of the last room a drain handled, then the
    /// doorway's `[axis, x, y]` when it had one; refusal zero when it was
    /// built. Empty before the first.
    pub fn last_room_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_room_result
            .map_or_else(Vec::new, |result| {
                let edit = result.edit;
                let mut words = vec![
                    edit.x0,
                    edit.y0,
                    edit.x1,
                    edit.y1,
                    result.reason.map_or(0, |r| r as u32),
                ];
                if let Some(line) = edit.doorway {
                    words.extend([u32::from(line.axis.code()), line.x, line.y]);
                }
                words
            })
    }

    pub fn lot_revision(&self) -> u64 {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .revision
    }

    pub fn last_placement_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::placement::LotEditState>()
            .last_result
            .map_or_else(Vec::new, |result| {
                vec![result.object, result.reason.map_or(0, |r| r as u32)]
            })
    }

    /// Returns and clears per-sim order-capacity rejections produced by the
    /// last full-tick or paused command drains.
    ///
    /// This is separate from `enqueue_command`: enqueue validates bytes and
    /// the staging queue, while only the simulation drain can resolve the
    /// agent and apply cancellation, replacement, and append ordering before
    /// deciding whether an intent fits.
    pub fn take_intent_capacity_rejections(&mut self) -> u32 {
        self.sim.take_intent_capacity_rejections()
    }

    /// Returns and clears the number of orders a front-placed order
    /// pushed off the back of a full queue: the order last in line, which
    /// may be a waiting one or the one the sim was carrying out. Separate
    /// from `take_intent_capacity_rejections` because the shell says
    /// something different for an accepted order that displaced an older
    /// one.
    pub fn take_intent_displacements(&mut self) -> u32 {
        self.sim.take_intent_displacements()
    }

    /// Arguments are sanitised here rather than trusted. See
    /// [`sanitize_hunger`] and [`sanitize_coord`] for what that means and
    /// why the sim crates are not the place to do it. Edge-layout worlds
    /// refuse agents whose rounded tile is blocked or outside the lot, so
    /// this public API cannot create a world its architecture loader would reject.
    /// Legacy worlds retain their permissive finite-coordinate behavior.
    pub fn spawn_agent(&mut self, x: f32, y: f32, hunger: f32) {
        let x = sanitize_coord(x);
        let y = sanitize_coord(y);
        let hunger = sanitize_hunger(hunger);
        // Every edge layout, not one named version: a glazed house is still
        // an edge house, and naming the version let review finding [F4] on
        // PR 126 spawn a sim on a blocked tile once a window existed.
        if self
            .sim
            .world()
            .resource::<terri_core::layout::SavedLayout>()
            .has_edges()
            && !self
                .sim
                .world()
                .resource::<TileGrid>()
                .is_walkable(x.round() as i32, y.round() as i32)
        {
            return;
        }
        self.sim.spawn_agent(Position { x, y }, hunger);
        self.sim.sync_render_buffer();
    }

    /// Places the object `content_id` names. Returns `false`, having
    /// spawned nothing, when the content pack declares no such id, or an
    /// edge-layout object's footprint would straddle a solid wall. Doorways
    /// remain passable and dynamic spawning still does not alter occupancy.
    ///
    /// Coordinates are sanitised here rather than trusted; see
    /// [`sanitize_coord`]. The id is untrusted for the same reason and
    /// is handled differently, because the two failures are not alike:
    /// a non-finite coordinate has a sensible substitute, whereas
    /// guessing which object an unrecognised name meant would put an
    /// object the caller never asked for into the world. So the
    /// coordinate is repaired and the id is rejected.
    ///
    /// **Rejecting rather than panicking is the point of this
    /// signature.** A panic inside a `#[wasm_bindgen]` export unwinds
    /// into a JS exception and leaves the module trapped for the rest
    /// of the page's life, so one mistyped id would freeze the whole
    /// game instead of failing one call. The `expect` this replaced was
    /// safe only while the id was a literal in this file; the moment it
    /// became an argument from JavaScript it became a way for the
    /// caller to halt the simulation. That is the [L12] mistake pointed
    /// the other way: `debug_assert!` is a check that does not ship,
    /// and `expect` on caller input is a check that ships and overreacts.
    ///
    /// The pack is read through the sim's own `Content` resource rather
    /// than by calling `terri_data::pack()`, so the id resolves against
    /// the pack the running simulation will actually use.
    pub fn spawn_object(&mut self, x: f32, y: f32, content_id: &str) -> bool {
        let x = sanitize_coord(x);
        let y = sanitize_coord(y);
        // `ObjectDefId` is `Copy`, so the immutable borrow of the world
        // ends with this statement and `world_mut` below is free.
        let Some(def) = self.sim.world().resource::<Content>().0.find(content_id) else {
            return false;
        };
        if self
            .sim
            .world()
            .resource::<terri_core::layout::SavedLayout>()
            .has_edges()
        {
            let footprint = self
                .sim
                .world()
                .resource::<Content>()
                .0
                .object(def)
                .footprint;
            let origin = (x.floor() as i32, y.floor() as i32);
            let inside = |point: (i32, i32)| {
                point.0 >= origin.0
                    && point.1 >= origin.1
                    && (point.0 as i64) < origin.0 as i64 + footprint.width as i64
                    && (point.1 as i64) < origin.1 as i64 + footprint.depth as i64
            };
            if self
                .sim
                .world()
                .resource::<TileGrid>()
                .blocked_edges()
                .any(|(a, b)| inside(a) && inside(b))
            {
                return false;
            }
        }
        self.sim.spawn_object(Position { x, y }, def);
        self.sim.sync_render_buffer();
        true
    }

    pub fn entity_count(&self) -> usize {
        self.sim.render_buffer().count
    }

    /// Pointer into WASM linear memory. **Never cache it.**
    ///
    /// The rarer hazard is memory growth, which reallocates the `Vec` and
    /// moves it; see the detachment warning in web/src/bridge.ts. The
    /// constant one is a full `sync_render_buffer`, which begins with a
    /// `std::mem::swap` of `positions` and `prev_positions`. A swap
    /// exchanges the two `Vec`s' pointer/length/capacity triples, so
    /// **`positions_ptr()` and `prev_positions_ptr()` trade values on
    /// every full sync**, with no reallocation and no growth involved.
    /// Since `tick`, `spawn_agent` and every accepted `spawn_object` each
    /// perform a full sync, a pointer read before any of them is already
    /// stale afterwards and will be pointing at the other frame's data.
    /// `flush_commands` refreshes metadata while preserving both position
    /// samples, and a `spawn_object` that rejects its id does not sync,
    /// but treating that as a reason to keep a pointer would be relying
    /// on a failure path.
    ///
    /// Re-read both pointers on every access.
    pub fn positions_ptr(&self) -> *const f32 {
        self.sim.render_buffer().positions.as_ptr()
    }

    pub fn prev_positions_ptr(&self) -> *const f32 {
        self.sim.render_buffer().prev_positions.as_ptr()
    }

    pub fn kinds_ptr(&self) -> *const u32 {
        self.sim.render_buffer().kinds.as_ptr()
    }

    /// Stable authored Sim id per render row, or `u32::MAX` when the row has
    /// no persistent person identity. Re-read after every sync or memory
    /// growth like every other zero-copy render column.
    pub fn sim_ids_ptr(&self) -> *const u32 {
        self.sim.render_buffer().sim_ids.as_ptr()
    }

    /// Compiled footprint width per render row. The pointer is invalid after
    /// any sync or WASM memory growth, so the shell must build a fresh view for
    /// every access and use `entity_count()` as its length.
    pub fn footprint_widths_ptr(&self) -> *const u32 {
        self.sim.render_buffer().footprint_widths.as_ptr()
    }

    /// Compiled footprint depth per render row. Same pointer lifetime as every
    /// other zero-copy render column; never cache it or its `ArrayBuffer`.
    pub fn footprint_depths_ptr(&self) -> *const u32 {
        self.sim.render_buffer().footprint_depths.as_ptr()
    }

    /// Atlas sprite index per row. Same caching hazard as every other
    /// pointer here; re-read it on every access.
    pub fn sprites_ptr(&self) -> *const u32 {
        self.sim.render_buffer().sprites.as_ptr()
    }

    /// Facing-resolved foreground sprite index per row, or the absent-layer
    /// sentinel. Re-read after every sync or memory growth.
    pub fn foreground_sprites_ptr(&self) -> *const u32 {
        self.sim.render_buffer().foreground_sprites.as_ptr()
    }

    /// Each row's colourway, 0 for the art as drawn ([RC-render]). Re-read
    /// after every sync or memory growth.
    pub fn colourways_ptr(&self) -> *const u32 {
        self.sim.render_buffer().colourways.as_ptr()
    }

    /// Saved doorway lines, including current perimeter doors, as
    /// `[x, y]` pairs of vertical lines, sorted. The renderer draws these as
    /// portal rows, so the shell leaves out their empty doorway panels.
    pub fn interior_door_lines(&self) -> Vec<u32> {
        terri_sim::portals::interior_door_lines(self.sim.world())
            .into_iter()
            .flat_map(|(x, y)| [x, y])
            .collect()
    }

    /// Horizontal hinged doorway lines as sorted `[x, y]` pairs.
    pub fn interior_horizontal_door_lines(&self) -> Vec<u32> {
        terri_sim::portals::interior_horizontal_door_lines(self.sim.world())
            .into_iter()
            .flat_map(|(x, y)| [x, y])
            .collect()
    }

    /// Historical separately drawn entrance line, as an `[x, y]` pair.
    /// Current worlds return empty: every saved doorway uses the ordinary
    /// door projection above, without a privileged starting frame.
    pub fn front_door_lines(&self) -> Vec<u32> {
        terri_sim::portals::front_door_lines(self.sim.world())
            .into_iter()
            .flat_map(|(x, y)| [x, y])
            .collect()
    }

    /// Portals have no entity IDs and cannot become interaction targets.
    pub fn portal_count(&self) -> usize {
        self.sim.portal_buffer().states.len()
    }

    pub fn portal_positions_ptr(&self) -> *const f32 {
        self.sim.portal_buffer().positions.as_ptr()
    }

    pub fn portal_frames_ptr(&self) -> *const u32 {
        self.sim.portal_buffer().frames.as_ptr()
    }

    pub fn portal_depth_offsets_ptr(&self) -> *const f32 {
        self.sim.portal_buffer().depth_offsets.as_ptr()
    }

    pub fn portal_leaves_ptr(&self) -> *const u32 {
        self.sim.portal_buffer().leaves.as_ptr()
    }

    pub fn portal_openness_ptr(&self) -> *const f32 {
        self.sim.portal_buffer().openness.as_ptr()
    }

    pub fn portal_previous_openness_ptr(&self) -> *const f32 {
        self.sim.portal_buffer().previous_openness.as_ptr()
    }

    pub fn portal_reduced_leaves_ptr(&self) -> *const u32 {
        self.sim.portal_buffer().reduced_leaves.as_ptr()
    }

    pub fn portal_states_ptr(&self) -> *const u32 {
        self.sim.portal_buffer().states.as_ptr()
    }

    /// The tile across each portal row's line, `[x, y]` pairs, which the
    /// renderer lights the row from as well as its own tile.
    pub fn portal_far_sides_ptr(&self) -> *const f32 {
        self.sim.portal_buffer().far_sides.as_ptr()
    }

    /// What each row is doing, as `render_buffer::activity` codes -
    /// the [A-11] indicator column. Same caching hazard as every other
    /// pointer here; re-read it on every access.
    pub fn activities_ptr(&self) -> *const u32 {
        self.sim.render_buffer().activities.as_ptr()
    }

    /// What each row's conversation is about: the topic table row plus one,
    /// with bit 16 set for an argument over an everyday activity, or 0
    /// outside a conversation. Read the table once with
    /// `conversation_topic_table`.
    pub fn conversation_topics_ptr(&self) -> *const u32 {
        self.sim.render_buffer().conversation_topics.as_ptr()
    }

    pub fn conversation_preferences_ptr(&self) -> *const f32 {
        self.sim.render_buffer().conversation_preferences.as_ptr()
    }

    /// Presentation body-action code per row. Object and social actions remain
    /// content-authored; walking is derived from the live path. Re-read after
    /// every sync or memory growth, like every other zero-copy render pointer.
    pub fn visual_actions_ptr(&self) -> *const u32 {
        self.sim.render_buffer().visual_actions.as_ptr()
    }
    /// Current work phase, aligned with entity rows, for cleaning animations.
    pub fn chore_progress_ptr(&self) -> *const u32 {
        self.sim.render_buffer().chore_progress.as_ptr()
    }
    pub fn pool_phases_ptr(&self) -> *const u32 {
        self.sim.render_buffer().pool_phases.as_ptr()
    }
    pub fn pool_slots_ptr(&self) -> *const u32 {
        self.sim.render_buffer().pool_slots.as_ptr()
    }
    pub fn prev_pool_slots_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_pool_slots.as_ptr()
    }
    pub fn pool_elapsed_ptr(&self) -> *const u32 {
        self.sim.render_buffer().pool_elapsed.as_ptr()
    }
    pub fn prev_pool_phases_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_pool_phases.as_ptr()
    }
    pub fn prev_pool_elapsed_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_pool_elapsed.as_ptr()
    }
    pub fn prev_pool_exit_origins_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_pool_exit_origins.as_ptr()
    }
    pub fn prev_pool_targets_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_pool_targets.as_ptr()
    }
    pub fn pool_exit_origins_ptr(&self) -> *const u32 {
        self.sim.render_buffer().pool_exit_origins.as_ptr()
    }

    /// The native exit duration used by the character motion sampler.
    pub fn pool_exit_ticks(&self) -> u32 {
        self.sim.pool_exit_ticks()
    }
    pub fn bath_toys_ptr(&self) -> *const u32 {
        self.sim.render_buffer().bath_toys.as_ptr()
    }
    pub fn bath_elapsed_ptr(&self) -> *const u32 {
        self.sim.render_buffer().bath_elapsed.as_ptr()
    }
    pub fn prev_bath_toys_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_bath_toys.as_ptr()
    }
    pub fn prev_bath_elapsed_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_bath_elapsed.as_ptr()
    }
    pub fn prev_bath_targets_ptr(&self) -> *const u32 {
        self.sim.render_buffer().prev_bath_targets.as_ptr()
    }

    /// Authored object-audio category per row. Re-read after every sync or
    /// memory growth like every other zero-copy render column.
    pub fn sound_actions_ptr(&self) -> *const u32 {
        self.sim.render_buffer().sound_actions.as_ptr()
    }

    pub fn completion_sound_count(&self) -> u32 {
        (self.sim.completion_sounds().len() / 2) as u32
    }

    pub fn completion_sounds_ptr(&self) -> *const u32 {
        self.sim.completion_sounds().as_ptr()
    }

    pub fn clear_completion_sounds(&mut self) {
        self.sim.clear_completion_sounds();
    }

    /// Moves every staged activity log record into the export buffer and
    /// returns the record count ([AL-bridge]). Consuming, like
    /// `takeBookResults`: a second take without new events returns 0.
    pub fn activity_log_take(&mut self) -> u32 {
        self.sim.take_activity_log_export()
    }

    /// The export buffer the last take filled: `count * 12` little-endian
    /// words. Read through a fresh view and copied out before any other
    /// boundary call, because any allocation here can detach the view
    /// ([L72]).
    pub fn activity_log_ptr(&self) -> *const u32 {
        self.sim.activity_log_export().as_ptr()
    }

    /// Records overwritten in the staging ring before a take. Diagnostic.
    pub fn activity_log_dropped(&self) -> u32 {
        self.sim.activity_log_dropped()
    }

    /// Every string a record's `label` and `label2` words index, one per
    /// line in table order. Fixed by the content pack, so the shell reads
    /// it once per page.
    pub fn activity_log_labels(&self) -> String {
        self.sim.activity_log_labels().join("\n")
    }

    /// For each `activity_log_labels` entry, the conversation topic value it
    /// names (the same value the topic column carries), or 0 for a label that
    /// is not a topic tag. Fixed by the content pack.
    pub fn activity_log_topic_rows(&self) -> Vec<u32> {
        self.sim.activity_log_topic_rows().to_vec()
    }

    /// The conversation topic table, one line per row in row order: the kind
    /// (`smalltalk`, `activity`, `fight` or `subject`), the bubble sprite
    /// name and the player word, tab separated. Fixed by the content pack, so
    /// the shell reads it once per page.
    pub fn conversation_topic_table(&self) -> String {
        self.sim.conversation_topic_table().join("\n")
    }

    /// Turns the activity log off for the disabled performance baseline
    /// (`?activitylog=0`). The choice survives a Load.
    pub fn set_activity_log_enabled(&mut self, on: bool) {
        self.sim.set_activity_log_enabled(on);
    }

    /// The Likes and dislikes band edges, `affinity_band_loves` then
    /// `affinity_band_likes`, which turn a chat's topic preferences into the
    /// log's reaction words ([AL-numbers]).
    pub fn activity_log_reaction_bands(&self) -> Vec<f32> {
        let tuning = &self.sim.world().resource::<Content>().0.tuning;
        vec![tuning.affinity_band_loves, tuning.affinity_band_likes]
    }

    /// Exact SmartObject entity index that sources each authored sound, or
    /// `u32::MAX` when the row has no active object sound. Re-read after every
    /// sync or memory growth.
    pub fn sound_sources_ptr(&self) -> *const u32 {
        self.sim.render_buffer().sound_sources.as_ptr()
    }

    /// The voice clip each row's conversation plays first, or `u32::MAX`
    /// when the row is not in one. Resolves against `voice_clip_ids()`.
    ///
    /// Both participants carry the pair and one shared instance identity.
    /// Re-read after every sync or memory growth like every zero-copy column.
    pub fn voice_firsts_ptr(&self) -> *const u32 {
        self.sim.render_buffer().voice_firsts.as_ptr()
    }

    /// The clip each row's conversation plays second, or `u32::MAX`. Same
    /// caching hazard and the same resolution as `voice_firsts_ptr`.
    pub fn voice_seconds_ptr(&self) -> *const u32 {
        self.sim.render_buffer().voice_seconds.as_ptr()
    }

    /// Initiator's stable Sim ID on both participants, or `u32::MAX`.
    pub fn conversation_owners_ptr(&self) -> *const u32 {
        self.sim.render_buffer().conversation_owners.as_ptr()
    }

    /// Low word of the conversation completion token, aligned with every row.
    pub fn conversation_end_lows_ptr(&self) -> *const u32 {
        self.sim.render_buffer().conversation_end_lows.as_ptr()
    }

    /// High word of the completion token. Re-read after sync or memory growth.
    pub fn conversation_end_highs_ptr(&self) -> *const u32 {
        self.sim.render_buffer().conversation_end_highs.as_ptr()
    }

    /// One id per voice clip, in the index order the voice columns use.
    ///
    /// The id names a file: `audio/voice/<id>.wav` under the served root.
    /// Handed over rather than hardcoded in the shell for the reason [D1]
    /// exists - a list in TypeScript would be a second copy of
    /// `content/voice.toml`, stale from the first clip anybody added.
    ///
    /// Read once at start-up, not per frame: this allocates a string per
    /// clip, which is why the per-row data stays numeric.
    pub fn voice_clip_ids(&self) -> Vec<String> {
        self.sim
            .voice_clip_ids()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// Exact active socket target per row, or u32::MAX. Re-read after sync
    /// or memory growth; entity indices are not render row numbers.
    pub fn interaction_targets_ptr(&self) -> *const u32 {
        self.sim.render_buffer().interaction_targets.as_ptr()
    }

    /// Supporting table for an active seated meal, or u32::MAX; refresh after sync.
    pub fn meal_tables_ptr(&self) -> *const u32 {
        self.sim.render_buffer().meal_tables.as_ptr()
    }

    /// Exact bed IDs for running sleep-tagged place ownership, or u32::MAX. Aligned with
    /// sleeping_places_ptr; re-read both after sync, Load or memory growth.
    pub fn sleeping_beds_ptr(&self) -> *const u32 {
        self.sim.render_buffer().sleeping_beds.as_ptr()
    }

    /// Physical place within each sleeping bed, or u32::MAX. This is current
    /// sleep ownership, not an assignment, walking lease or body-art contract.
    pub fn sleeping_places_ptr(&self) -> *const u32 {
        self.sim.render_buffer().sleeping_places.as_ptr()
    }

    /// Projected lot-axis facing per row. Re-read after every sync or memory
    /// growth, like every other zero-copy render pointer.
    pub fn facings_ptr(&self) -> *const u32 {
        self.sim.render_buffer().facings.as_ptr()
    }

    /// The raw entity index occupying each row - the number a `Select` or
    /// `UseObject` command has to carry.
    ///
    /// Exported because **a row number is not an entity index**: rows are
    /// sorted by index, so a row is a rank. See `RenderBuffer::ids` for the
    /// full argument and for the despawn that ends the coincidence. Picking
    /// resolves a click to a row and then reads the entity out of here
    /// rather than assuming the two agree.
    ///
    /// Same caching hazard as every other pointer here; re-read it on every
    /// access.
    /// The carrying column - what each row holds, as an item-kind
    /// index or the u32::MAX empty-hands sentinel. Zero-copy per frame
    /// like every other view; resolves against `item_kinds()`.
    pub fn carrying_ptr(&self) -> *const u32 {
        self.sim.render_buffer().carrying.as_ptr()
    }

    pub fn dirty_dishes_ptr(&self) -> *const u32 {
        self.sim.render_buffer().dirty_dishes.as_ptr()
    }

    pub fn dirty_settings_ptr(&self) -> *const u32 {
        self.sim.render_buffer().dirty_settings.as_ptr()
    }

    pub fn carried_dishes_ptr(&self) -> *const u32 {
        self.sim.render_buffer().carried_dishes.as_ptr()
    }

    pub fn meal_portions_ptr(&self) -> *const u32 {
        self.sim.render_buffer().meal_portions.as_ptr()
    }

    pub fn ids_ptr(&self) -> *const u32 {
        self.sim.render_buffer().ids.as_ptr()
    }

    /// Stages one player command, given as postcard bytes. Returns
    /// whether it was accepted.
    ///
    /// This is the **only** way the shell affects the simulation, which
    /// is the whole of [D-2]: JavaScript never touches the world, it
    /// enqueues serialisable data that `drain_commands` applies through one
    /// serialized system: first in a full tick, or alone while paused. Split
    /// and batched drains are equivalent for one ordered stream. That keeps a
    /// replay reproducible, gives [D8]'s save-file command log something to
    /// record, and leaves Layer 2 multiplayer possible - what you would send
    /// over a wire is exactly these bytes.
    ///
    /// # Why bytes rather than four typed exports
    ///
    /// A `select(id)` export would work today and would be a second
    /// encoding of the same commands, diverging from the one a save file
    /// replays. Sending the postcard bytes means the format is exercised
    /// on every single click rather than only when somebody saves.
    ///
    /// # Malformed input returns `false`, and that is the point of the
    /// signature
    ///
    /// Every byte here is attacker-controlled in principle and
    /// typo-controlled in practice. **A panic inside a `#[wasm_bindgen]`
    /// export leaves the module trapped for the rest of the page's life**,
    /// so from the player's side one bad frame of input is the entire game
    /// freezing with no recovery short of a reload. `unwrap` on the decode
    /// would compile, ship, and survive `--release`, which is what makes
    /// it worse than the [L12] `debug_assert!` rather than better. Four
    /// shapes of bad input reach this and all four return `false`:
    ///
    /// - **empty** - no variant index at all;
    /// - **an unknown variant index** - a byte past the last variant
    ///   `SimCommand` declares, which is also what an OLDER shell
    ///   sending a NEWER format looks like;
    /// - **a truncated payload** - a variant index with its fields
    ///   missing, which is what a partial write or a sliced buffer looks
    ///   like;
    /// - **trailing bytes** - a valid command followed by junk, rejected
    ///   rather than silently ignored. That one is a deliberate strictness
    ///   choice: `take_from_bytes` is used rather than `from_bytes` so
    ///   this crate decides the rule instead of inheriting whatever a
    ///   postcard upgrade decides. A buffer holding one command plus
    ///   anything else is not a message this side wrote, and accepting the
    ///   prefix would make the wire format ambiguous the day someone
    ///   concatenates two commands and expects both to run.
    ///
    /// A stale or invented entity index is NOT rejected here, and that is
    /// also deliberate: it is a perfectly well-formed command, and
    /// `drain_commands` already resolves indices against live entities and
    /// ignores the ones that resolve to nothing. Rejecting it here would
    /// mean this crate holding a second, weaker copy of that rule.
    ///
    /// # The cap is the bound on the queue itself
    ///
    /// `max_queued_intents` bounds what one sim can be told to do, and
    /// nothing reaches it except an order command (`UseObject`, `TalkTo`
    /// or their front-placed twins) that resolved to a live agent.
    /// Everything else a player can send - every `Select`, every
    /// `SetSpeed`, every command naming an index that no longer exists -
    /// lands in the staging queue and never touches an intent queue at
    /// all, so a JavaScript loop could grow this without limit. Paused play
    /// drains the queue through `flush_commands`, but the cap still bounds a
    /// burst between frames. `max_queued_commands` in `content/tuning.toml`
    /// carries that burst budget and why overflow refuses the newest rather
    /// than evicting the oldest.
    pub fn enqueue_command(&mut self, bytes: &[u8]) -> bool {
        // `take_from_bytes` rather than `from_bytes`, so the trailing-byte
        // rule is this crate's rather than postcard's; see above.
        let Ok((command, rest)) = postcard::take_from_bytes::<SimCommand>(bytes) else {
            return false;
        };
        if !rest.is_empty() {
            return false;
        }
        // [AP-cmd-admit]: an admin change is admitted only by the admin
        // panel's own export, which drains it in the same call, so none can
        // wait in this queue for a save ([AP-save-queue]).
        if matches!(command, SimCommand::Admin(_)) {
            return false;
        }

        if let SimCommand::ConfirmedOrder { command, .. } = &command {
            if command.validate_structure().is_err() {
                return false;
            }
        }

        // Typed and raw new commerce commands share saveable ingress rules.
        if let SimCommand::Book(book) = &command {
            if matches!(
                book,
                terri_core::command::BookCommand::AutoPurchase { .. }
                    | terri_core::command::BookCommand::Sell { .. }
                    | terri_core::command::BookCommand::Recover { .. }
            ) && self.sim.validate_book_commerce(book).is_err()
            {
                return false;
            }
        }
        // Raw bytes cannot be trimmed after the fact, so the untrimmed name
        // is held to the byte limit here; see `housemate_fields_within_bounds`.
        let within_bounds = match &command {
            SimCommand::Character(command) => {
                bytes.len() <= 262_144 && command.validate_structure().is_ok()
            }
            SimCommand::SetChoreProfile {
                responsibility,
                preferences,
                ..
            } => {
                *responsibility <= 100
                    && preferences.iter().all(|value| (-100..=100).contains(value))
            }
            SimCommand::AddHousemateWithInstinct { instinct, .. } if *instinct > 100 => false,
            SimCommand::AddHousemate { name, traits, .. }
            | SimCommand::AddHousemateWithInstinct { name, traits, .. } => {
                self.housemate_fields_within_bounds(name, traits.len(), 0)
            }
            SimCommand::EditHousemate {
                name, traits, ties, ..
            } => self.housemate_fields_within_bounds(name, traits.len(), ties.len()),
            _ => true,
        };
        if !within_bounds {
            return false;
        }

        if let SimCommand::CleanDishes { dishes, .. }
        | SimCommand::CleanDishesFirst { dishes, .. } = &command
        {
            if dishes.as_ref().is_some_and(|ids| {
                ids.is_empty() || ids.len() > 100_000 || ids.windows(2).any(|p| p[0] >= p[1])
            }) {
                return false;
            }
        }
        if let SimCommand::FitWindow { axis, x, y, model } = &command {
            let placement = terri_core::windows::WindowPlacement {
                line: terri_core::layout::WallLine {
                    axis: *axis,
                    x: *x,
                    y: *y,
                },
                model: *model,
            };
            if placement.checked_lines().is_none() {
                return false;
            }
        }

        // Read before the queue is borrowed mutably. `Tuning` is `Copy`
        // behind a `&'static ContentPack`, so this is a load rather than
        // a clone.
        let cap = self
            .sim
            .world()
            .resource::<Content>()
            .0
            .tuning
            .max_queued_commands as usize;
        let mut queue = self.sim.world_mut().resource_mut::<CommandQueue>();
        if queue.len() >= cap {
            return false;
        }
        let window_command = matches!(
            command,
            SimCommand::FitWindow { .. } | SimCommand::RemoveWindow { .. }
        );
        queue.push(command);
        if window_command {
            self.sim
                .world_mut()
                .resource_mut::<terri_sim::placement::LotEditState>()
                .last_window_result = None;
        }
        true
    }

    /// Visible surface, setting and dish identity records for pointer targeting.
    pub fn dish_piles(&self) -> Vec<u32> {
        self.sim.dish_piles()
    }

    pub fn floor_grime_ptr(&self) -> *const u32 {
        self.sim.render_buffer().floor_grime.as_ptr()
    }
    pub fn floor_grime_len(&self) -> usize {
        self.sim.render_buffer().floor_grime.len()
    }
    pub fn surface_grime_ptr(&self) -> *const u32 {
        self.sim.render_buffer().surface_grime.as_ptr()
    }
    pub fn bin_waste_ptr(&self) -> *const u32 {
        self.sim.render_buffer().bin_waste.as_ptr()
    }
    pub fn chore_rows(&self) -> Vec<u32> {
        terri_sim::chores::rows(self.sim.world())
    }
    pub fn chore_history(&self) -> Vec<u32> {
        terri_sim::chores::history_rows(self.sim.world())
    }
    pub fn table_action_rows(&self, entity: u32) -> Vec<u32> {
        self.sim.table_action_rows(entity)
    }
    pub fn chore_location(&self, kind: u32, target: u32) -> String {
        terri_core::chores::ChoreKind::ALL
            .get(kind as usize)
            .map_or_else(String::new, |kind| {
                terri_sim::chores::location_label(
                    self.sim.world(),
                    terri_core::chores::ChoreKey {
                        kind: *kind,
                        target,
                    },
                )
            })
    }
    pub fn chore_options(&self, entity: u32) -> Vec<u32> {
        terri_sim::chores::options(self.sim.world(), entity)
            .into_iter()
            .flat_map(|k| [k.kind as u32, k.target])
            .collect()
    }
    pub fn floor_chore_at(&self, x: f64, y: f64) -> Vec<u32> {
        let (Some(x), Some(y)) = (placement_u32(x), placement_u32(y)) else {
            return vec![];
        };
        if x > i32::MAX as u32 || y > i32::MAX as u32 {
            return vec![];
        }
        terri_sim::chores::floor_at(self.sim.world(), x as i32, y as i32)
            .map_or(vec![], |k| vec![k.kind as u32, k.target])
    }
    pub fn chore_profile(&self, person: u32) -> Vec<i32> {
        terri_sim::chores::profile(self.sim.world(), person).map_or(vec![], |p| {
            std::iter::once(i32::from(p.responsibility))
                .chain(std::iter::once(i32::from(p.commitment)))
                .chain(p.preferences.map(i32::from))
                .collect()
        })
    }
    pub fn chore_board_enabled(&self) -> bool {
        self.sim
            .world()
            .get_resource::<terri_core::chores::SavedChores>()
            .is_some_and(|s| s.board_enabled)
    }
    pub fn set_chore_board(&mut self, enabled: bool) -> bool {
        self.enqueue_command(
            &postcard::to_allocvec(&SimCommand::SetChoreBoard { enabled })
                .expect("board command serializes"),
        )
    }
    pub fn set_chore_profile(&mut self, person: f64, values: &[f64]) -> bool {
        let Some(agent) = placement_u32(person) else {
            return false;
        };
        if values.len() != 5
            || values.iter().any(|v| !v.is_finite() || v.fract() != 0.0)
            || !(0.0..=100.0).contains(&values[0])
            || values[1..].iter().any(|v| !(-100.0..=100.0).contains(v))
        {
            return false;
        }
        let command = SimCommand::SetChoreProfile {
            agent,
            responsibility: values[0] as u8,
            preferences: std::array::from_fn(|i| values[i + 1] as i8),
        };
        self.enqueue_command(&postcard::to_allocvec(&command).expect("chore profile serializes"))
    }
    pub fn clean_chore(&mut self, person: f64, kind: f64, target: f64, first: bool) -> bool {
        let (Some(agent), Some(kind), Some(target)) = (
            placement_u32(person),
            placement_u32(kind),
            placement_u32(target),
        ) else {
            return false;
        };
        let Some(kind) = terri_core::chores::ChoreKind::ALL
            .get(kind as usize)
            .copied()
        else {
            return false;
        };
        let key = terri_core::chores::ChoreKey { kind, target };
        let command = if first {
            SimCommand::CleanChoreFirst { agent, key }
        } else {
            SimCommand::CleanChore { agent, key }
        };
        self.enqueue_command(&postcard::to_allocvec(&command).expect("chore command serializes"))
    }

    /// Stage a scoped chore without narrowing invalid JavaScript numbers.
    pub fn clean_dishes(
        &mut self,
        agent: f64,
        surface: f64,
        dishes: Option<Vec<f64>>,
        first: bool,
    ) -> bool {
        let (Some(agent), Some(surface)) = (placement_u32(agent), placement_u32(surface)) else {
            return false;
        };
        let dishes = match dishes {
            Some(ids) => {
                if ids.is_empty() || ids.len() > 100_000 {
                    return false;
                }
                let Some(ids) = ids
                    .into_iter()
                    .map(placement_u32)
                    .collect::<Option<Vec<_>>>()
                else {
                    return false;
                };
                if ids.windows(2).any(|p| p[0] >= p[1]) {
                    return false;
                }
                Some(ids)
            }
            None => None,
        };
        let command = if first {
            SimCommand::CleanDishesFirst {
                agent,
                surface,
                dishes,
            }
        } else {
            SimCommand::CleanDishes {
                agent,
                surface,
                dishes,
            }
        };
        let bytes = postcard::to_allocvec(&command).expect("scoped dish order serializes");
        self.enqueue_command(&bytes)
    }

    /// Returns the content-backed character editor catalog.
    pub fn character_catalog(&self) -> Vec<u8> {
        postcard::to_allocvec(&terri_sim::character_draft::catalog(
            self.sim.world().resource::<Content>().0,
        ))
        .expect("character catalog serializes")
    }

    pub fn character_snapshot(&self, sim: u32) -> Vec<u8> {
        postcard::to_allocvec(&terri_sim::character_draft::snapshot(self.sim.world(), sim).ok())
            .expect("character snapshot serializes")
    }

    pub fn character_results(&mut self) -> Vec<u8> {
        let results = self
            .sim
            .world_mut()
            .get_resource_mut::<terri_sim::character_draft::CharacterResults>()
            .map_or_else(Vec::new, |mut results| std::mem::take(&mut results.0));
        postcard::to_allocvec(&results).expect("character results serialize")
    }

    pub fn character_appearances(&self) -> Vec<u8> {
        let world = self.sim.world();
        let mut rows = world
            .try_query::<(terri_core::Entity, &terri_core::Agent, &terri_core::SimId)>()
            .map_or_else(Vec::new, |mut query| {
                query
                    .iter(world)
                    .map(|(entity, _, sim)| {
                        let appearance = world
                            .get::<terri_core::appearance::CharacterAppearanceV1>(entity)
                            .cloned()
                            .unwrap_or_else(|| {
                                terri_sim::character_draft::legacy_appearance(sim.0)
                            });
                        (entity.index_u32(), sim.0, appearance)
                    })
                    .collect()
            });
        rows.sort_by_key(|row| row.1);
        postcard::to_allocvec(&rows).expect("character appearances serialize")
    }

    pub fn appearance_hash(&self) -> u64 {
        self.sim.appearance_hash()
    }

    /// Serialises the running game for browser-owned persistent storage.
    /// The header identifies the schema before the payload is decoded.
    ///
    /// **Empty means refused**, never a save: a queue that holds an admin
    /// command cannot be saved ([AP-save-queue] in
    /// `docs/specs/2026-11-20-admin-panel.md`), nor can a world a broken
    /// admin session left with edits that would not load, and a refusal is an empty
    /// array rather than a panic inside the export. No valid save is empty
    /// (it always carries a header), `load_bytes` refuses an empty array,
    /// and the shell's `saveBytes` turns it into a thrown error so no caller
    /// stores it.
    pub fn save_bytes(&self) -> Vec<u8> {
        let Ok(snapshot) = self.sim.try_save_snapshot_v42() else {
            return Vec::new();
        };
        let payload = postcard::to_allocvec(&snapshot).expect("SaveSnapshotV42 serializes");
        let mut bytes = Vec::with_capacity(SAVE_HEADER_BYTES + payload.len());
        bytes.extend_from_slice(&SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_SCHEMA_VERSION.to_le_bytes());
        bytes.extend(payload);
        bytes
    }

    /// Native authored draft state; this query does not flush or prepare input.
    pub fn build_dirty(&self) -> bool {
        self.sim.build_dirty()
    }

    /// Transactionally restores browser-provided save bytes.
    ///
    /// Empty, oversized, truncated, corrupt, trailing, incompatible-version,
    /// and invalid-content payloads all return false. The live simulation is
    /// replaced only after the candidate world is fully validated and built.
    pub fn load_bytes(&mut self, bytes: &[u8]) -> bool {
        self.sim.take_legacy_book_import_notice();
        if !save_length_is_allowed(bytes.len()) {
            return false;
        }
        if bytes[..SAVE_MAGIC.len()] != SAVE_MAGIC {
            return false;
        }
        let version_start = SAVE_MAGIC.len();
        let version = u16::from_le_bytes([bytes[version_start], bytes[version_start + 1]]);
        let payload = &bytes[SAVE_HEADER_BYTES..];
        // The unpublished walk preview wrote V34. It has no public decoder;
        // its walk steps now ride on V35 as V36.
        if version == 34 {
            return false;
        }
        if version == SAVE_SCHEMA_VERSION {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV42>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v42(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 41 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV41>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v41(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 40 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV40>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v40(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 39 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV39>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v39(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 38 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV38>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v38(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 37 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV37>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v37(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 36 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV36>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v36(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 35 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV35>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v35(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 33 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV33>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v33(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 32 {
            let Ok((previous, tail)) =
                postcard::take_from_bytes::<terri_core::SaveSnapshotV31>(payload)
            else {
                return false;
            };
            // Published V32 ends after the topic-memory rows. The private hobby
            // preview appended a vector and retained exclusive pool rules.
            if tail.is_empty() {
                return self.sim.load_snapshot_v32(previous).is_ok();
            }
            let Ok((hobby_mood, [])) = postcard::take_from_bytes(tail) else {
                return false;
            };
            return self
                .sim
                .load_private_hobby_snapshot_v32(terri_core::SaveSnapshotV33 {
                    previous,
                    hobby_mood,
                })
                .is_ok();
        }
        if version == 31 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV31>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v31(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 30 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV30>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v30(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 29 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV29>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v29(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 28 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV28>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v28(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 27 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV27>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v27(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 26 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV26>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v26(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 25 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV25>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v25(snapshot).is_ok(),
                _ => false,
            };
        }
        // Private editable-world producers used the same version tags as later
        // published releases. Their content fingerprint precedes every divergence.
        let private_editable = matches!(version, 22..=24)
            && matches!(
                postcard::take_from_bytes::<u64>(payload),
                Ok((0x7229_9218_57a2_e3ae, _))
            );
        if version == 24 && private_editable {
            return match postcard::take_from_bytes::<terri_core::LegacyEditableWorldSnapshotV24>(
                payload,
            ) {
                Ok((snapshot, [])) => self.sim.load_snapshot_editable_world_v24(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 24 {
            // The unpublished editable-world branch also used V24. Only
            // the published Career fingerprint belongs to this wire format.
            if !matches!(
                postcard::take_from_bytes::<u64>(payload),
                Ok((0x5111_16ef_ac94_ae24, _))
            ) {
                return false;
            }
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV24>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v24(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 23 && private_editable {
            return match postcard::take_from_bytes::<terri_core::LegacyEditableWorldSnapshotV23>(
                payload,
            ) {
                Ok((snapshot, [])) => self.sim.load_snapshot_editable_world_v23(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 23 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV23>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v23(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 22 && private_editable {
            return match postcard::take_from_bytes::<terri_core::LegacyEditableWorldSnapshotV22>(
                payload,
            ) {
                Ok((snapshot, [])) => self.sim.load_snapshot_editable_world_v22(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 22 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV22>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v22(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 21 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV21>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v21(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 20 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV20>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v20(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 19 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV19>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v19(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 18 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV18>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v18(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 17 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV17>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v17(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 16 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV16>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v16(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 15 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV15>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v15(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 14 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV14>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v14(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 13 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV13>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v13(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 12 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV12>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v12(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 11 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV11>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v11(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 10 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV10>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v10(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 9 {
            let social = postcard::take_from_bytes::<terri_core::SaveSnapshotV9>(payload)
                .ok()
                .filter(|(_, tail)| tail.is_empty())
                .map(|(snapshot, _)| snapshot);
            let character = postcard::take_from_bytes::<
                terri_core::save_v10::LegacyCharacterSnapshotV9,
            >(payload)
            .ok()
            .filter(|(_, tail)| tail.is_empty())
            .map(|(snapshot, _)| snapshot);
            return self
                .sim
                .load_historical_v9_candidates(social, character)
                .is_ok();
        }
        if version == 6 {
            return match postcard::take_from_bytes::<terri_core::save_v6::FrozenSaveSnapshotV6>(
                payload,
            ) {
                Ok((snapshot, [])) => self.sim.load_frozen_owned_snapshot(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 7 {
            return match postcard::take_from_bytes::<terri_core::save_v7::FrozenSaveSnapshotV7>(
                payload,
            ) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v7(snapshot.into_current()).is_ok(),
                _ => false,
            };
        }
        if version == 8 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV8>(payload) {
                Ok((snapshot, [])) => self.sim.load_snapshot_v6(snapshot).is_ok(),
                _ => false,
            };
        }
        if version == 5 {
            return match decode_v5(payload) {
                Some(snapshot) => self
                    .sim
                    .load_legacy_snapshot({
                        let omitted = postcard::to_allocvec(&snapshot)
                            .expect("decoded snapshot serializes")
                            .len()
                            .saturating_sub(payload.len());
                        let source = if snapshot.affinities.is_some() && omitted >= 3 {
                            Some(terri_sim::PreBookSource::AffinitiesBeforeChores)
                        } else if snapshot.affinities.is_some() {
                            Some(terri_sim::PreBookSource::Latest)
                        } else {
                            None
                        };
                        match source {
                            Some(source) => {
                                terri_sim::LegacySnapshot::V5Source(Box::new(snapshot), source)
                            }
                            None => terri_sim::LegacySnapshot::V5(Box::new(snapshot)),
                        }
                    })
                    .is_ok(),
                None => false,
            };
        }
        if version == 4 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV4>(payload) {
                Ok((snapshot, [])) => self
                    .sim
                    .load_legacy_snapshot(terri_sim::LegacySnapshot::V4(snapshot))
                    .is_ok(),
                _ => false,
            };
        }
        if version == 3 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV3>(payload) {
                Ok((snapshot, [])) => self
                    .sim
                    .load_legacy_snapshot(terri_sim::LegacySnapshot::V3(snapshot))
                    .is_ok(),
                _ => false,
            };
        }
        if version == 2 {
            return match postcard::take_from_bytes::<terri_core::SaveSnapshotV2>(payload) {
                Ok((snapshot, [])) => self
                    .sim
                    .load_legacy_snapshot(terri_sim::LegacySnapshot::V2(snapshot))
                    .is_ok(),
                _ => false,
            };
        }
        if version != 1 {
            return false;
        }

        let Some(snapshot) = decode_save_payload(payload) else {
            return false;
        };
        self.sim
            .load_legacy_snapshot(terri_sim::LegacySnapshot::V1(snapshot))
            .is_ok()
    }

    /// The seven need levels of the entity carrying `entity_index`, in
    /// `NeedId` index order, or an EMPTY array when nothing live carries
    /// that index or what does has no needs.
    ///
    /// The panel reads this every frame for whichever sim is selected and
    /// holds nothing of its own ([D-5]): the DOM renders simulation state,
    /// it never owns it. An empty array is therefore a normal answer
    /// rather than an error - it is what a deselected panel, a
    /// just-despawned sim and a click that landed on a fridge all look
    /// like, and all three should draw no bars.
    ///
    /// A copy rather than a pointer into linear memory, unlike the render
    /// arrays. Seven floats for one entity at a throttled rate is not
    /// per-frame bulk data, and a view would have to survive every later
    /// reallocation for no benefit at all - the same trade `wall_tiles`
    /// makes.
    pub fn needs_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim
            .needs_of(entity_index)
            .map(|levels| levels.to_vec())
            .unwrap_or_default()
    }

    /// One label per social-vocabulary entry, in the index order the
    /// TalkTo command's `interaction` field uses - the flyout over a
    /// fellow sim, mirroring `interaction_labels` for objects.
    pub fn social_labels(&self) -> Vec<String> {
        self.sim
            .social_labels()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The sim's stable identity, or `u32::MAX` when the index names
    /// nothing that carries one - in-band the way the digest's sentinel
    /// is, and unreachable by real ids for the same widening reason.
    pub fn sim_id_of(&self, entity_index: u32) -> u32 {
        self.sim.sim_id_of(entity_index).unwrap_or(u32::MAX)
    }

    /// The [E1] satisfaction ledger, or -1 for anything without one -
    /// in-band the way `sim_id_of`'s MAX is, and unreachable by a real
    /// ledger for the same reason the world hash's sentinel is: the
    /// component clamps at zero.
    pub fn satisfaction_of(&self, entity_index: u32) -> f32 {
        self.sim.satisfaction_of(entity_index).unwrap_or(-1.0)
    }

    /// The household's money - [E4]. `f64` rather than the simulation's
    /// `i64` because wasm-bindgen would hand JavaScript a BigInt, and
    /// every display caller would write the same `Number(...)`; a
    /// household that earns past 2^53 has beaten the game.
    pub fn funds(&self) -> f64 {
        terri_core::Funds(self.sim.funds()).dollars() as f64
    }

    /// The household's money in cents (land expansion, issue 254), for the
    /// quotes and totals the interface shows to the cent's rounding.
    pub fn funds_cents(&self) -> f64 {
        self.sim.funds() as f64
    }

    /// Interleaved `[pack trait index, live state, ...]` pairs, or
    /// empty - the [E3] overlay read. Indices as f32 exactly like
    /// `relationships_of`'s ids, and safely: a pack has tens of traits,
    /// not 2^24.
    pub fn traits_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim
            .traits_of(entity_index)
            .map(|worn| {
                worn.into_iter()
                    .flat_map(|(index, state)| [index as f32, state])
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One label per entry in the pack's trait list, in pack order -
    /// what `traits_of`'s indices resolve against. Read once at
    /// startup, like `need_names`; the lookup lives in `terri-sim`
    /// because this crate is forbidden the content crate ([D1]).
    pub fn trait_labels(&self) -> Vec<String> {
        self.sim
            .trait_labels()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// One plain sentence per pack trait, aligned with `trait_labels` -
    /// what the Traits panel prints under each label ([TL-panel]). Read
    /// once at startup, like the labels.
    pub fn trait_descriptions(&self) -> Vec<String> {
        self.sim
            .trait_descriptions()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The kind of each pack trait - "disposition", "capability" or
    /// "condition" - aligned with `trait_labels`, so the overlay can
    /// word a level and a severity differently.
    pub fn trait_kinds(&self) -> Vec<String> {
        self.sim
            .trait_kinds()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// Where the person carrying `entity_index` stands in every content
    /// skill, in pack order, as `[level, progress, mastery]` triples - the
    /// Skills view's read ([SK-hud]). Empty for anything that is not a
    /// living person: an object, a retired index, or a number past the
    /// last entity. Levels are at most 100, so f32 carries them exactly.
    pub fn skills_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim
            .skills_of(entity_index)
            .map(|standings| {
                standings
                    .into_iter()
                    .flat_map(|standing| {
                        [
                            f32::from(standing.level),
                            standing.progress,
                            standing.mastery,
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One label per content skill, in pack order - what `skills_of`'s
    /// triples resolve against. Read once at startup, like `trait_labels`.
    pub fn skill_labels(&self) -> Vec<String> {
        self.sim
            .skill_labels()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// One plain sentence per content skill, aligned with `skill_labels`.
    pub fn skill_descriptions(&self) -> Vec<String> {
        self.sim
            .skill_descriptions()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The top level of each content skill, aligned with `skill_labels`.
    pub fn skill_levels(&self) -> Vec<u32> {
        self.sim.skill_levels().into_iter().map(u32::from).collect()
    }

    /// The word for each of the person's affinity values, in pack order,
    /// from the edges in tuning - the Likes and dislikes view's read
    /// ([OA-hud]). Empty for anything that is not a living person: an
    /// object, a retired index, or a number past the last entity.
    pub fn affinity_words_of(&self, entity_index: u32) -> Vec<String> {
        self.sim
            .affinity_words_of(entity_index)
            .map(|words| words.into_iter().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// The word for each listed subject, in content order, from the same
    /// edges as `affinity_words_of` - the Likes and dislikes view's read
    /// ([RT-shell] in `docs/specs/2026-11-22-richer-topics.md`). A subject
    /// the person cannot offer, such as Work for someone without a job,
    /// reads as the empty string. Empty for anything that is not a living
    /// person.
    pub fn subject_words_of(&self, entity_index: u32) -> Vec<String> {
        self.sim
            .subject_words_of(entity_index)
            .map(|words| words.into_iter().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// One label per listed subject, in content order - what
    /// `subject_words_of`'s words resolve against. Read once at startup.
    pub fn subject_labels(&self) -> Vec<String> {
        self.sim
            .subject_labels()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// One label per affinity kind, in pack order - what
    /// `affinity_words_of`'s words resolve against. Read once at startup,
    /// like `skill_labels`.
    pub fn affinity_labels(&self) -> Vec<String> {
        self.sim
            .affinity_labels()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The label of the career held by the sim carrying `entity_index`,
    /// or the empty string for the unemployed and everything else -
    /// empty rather than `Option` for `sim_name`'s reason.
    pub fn career_of(&self, entity_index: u32) -> String {
        self.sim
            .career_of(entity_index)
            .map(str::to_string)
            .unwrap_or_default()
    }

    /// The schedule of the shift held by the sim carrying `entity_index`,
    /// as `[working_days, shift_start, shift_ticks, kind, index]` -
    /// [CAL-hud], with the held shift of issue 296's [WS-systems] and
    /// [WS-shell] item 6: `kind` 0 to 3 is day, early, late or night, and
    /// `index` is the shift's index at the level, 0 for the standard. The
    /// mask
    /// has bit 0 for Monday through bit 6 for Sunday; the two times are
    /// ticks of the day clock. Empty for the unemployed and for anything
    /// that is not a living person: an object, a retired index, or a
    /// number past the last entity.
    pub fn career_schedule_of(&self, entity_index: u32) -> Vec<u32> {
        self.sim
            .career_shift_of(entity_index)
            .map(|shift| {
                vec![
                    u32::from(shift.working_days),
                    shift.shift_start,
                    shift.shift_ticks,
                    u32::from(shift.kind),
                    shift.index as u32,
                ]
            })
            .unwrap_or_default()
    }

    /// The Career tab's numbers for the person carrying `entity_index`
    /// (careers, issue 249): `[path, level, levels, pay, pay_min, pay_max,
    /// shifts this week, mean so far or -1, last performance or -1,
    /// consecutive poor, consecutive good, advance weeks, job satisfaction,
    /// warned, trend, poor threshold, good threshold]`, where trend is 1
    /// after three good reviews in a row and -1 after three poor, and the
    /// thresholds are the tuning's. Empty for the unemployed and for
    /// anything that is not a living person.
    pub fn career_report(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .career_report(entity_index)
            .map(|report| report.into_iter().map(f64::from).collect())
            .unwrap_or_default()
    }

    /// The reviewed weeks of the person carrying `entity_index`, as
    /// `[week, performance, event]` triples in week order; event is 0 for
    /// none, 1 promotion, 2 raise, 3 demotion, 4 dismissal, 5 a change of
    /// path. Empty without a job.
    pub fn career_history(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .career_history(entity_index)
            .into_iter()
            .map(f64::from)
            .collect()
    }

    /// Stages sending the person carrying `entity_index` to work now
    /// (issues 311 and 317, [CT-command]). Queue acceptance only;
    /// `last_career_result` reports what the drain did, with refusal 7 for a
    /// shift more than the window away and 8 for no way out to the street.
    pub fn go_to_work(&mut self, entity_index: u32) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::GoToWork {
            agent: entity_index,
        })
        .expect("a go to work command serializes");
        self.enqueue_command(&bytes)
    }

    /// What the Go to work box shows ([CT-web] item 2), as `[state,
    /// start_tick, end_tick, opens_tick]`. State 0 is no job, 1 due, 2
    /// late, 3 too early, 4 at work, 5 on the way to work and 6 on the way
    /// home. Due, late and too early name the shift: its start and end, and
    /// the tick from which the command applies (0 when that is before tick
    /// 0). Too early with no shift in the next week has all three at 0. At
    /// work has only the end tick; the rest is 0. Empty for anything but a
    /// living person.
    pub fn go_to_work_status(&self, entity_index: u32) -> Vec<f64> {
        use terri_sim::careers::WorkStatus;
        let Some(status) = self.sim.go_to_work_status(entity_index) else {
            return Vec::new();
        };
        let window = u64::from(self.sim.go_to_work_window_ticks());
        let shift = |state: u32, start_tick: u64, end_tick: u64| {
            vec![
                f64::from(state),
                start_tick as f64,
                end_tick as f64,
                start_tick.saturating_sub(window) as f64,
            ]
        };
        match status {
            WorkStatus::NoJob => vec![0.0; 4],
            WorkStatus::Due(times) => shift(1, times.start_tick, times.end_tick),
            WorkStatus::Late(times) => shift(2, times.start_tick, times.end_tick),
            WorkStatus::Early(Some(times)) => shift(3, times.start_tick, times.end_tick),
            WorkStatus::Early(None) => vec![3.0, 0.0, 0.0, 0.0],
            WorkStatus::AtWork { end_tick } => vec![4.0, 0.0, end_tick as f64, 0.0],
            WorkStatus::Outbound => vec![5.0, 0.0, 0.0, 0.0],
            WorkStatus::Inbound => vec![6.0, 0.0, 0.0, 0.0],
            // Illness slice 2: kept home sick for the started shift.
            WorkStatus::SickDay(times) => shift(7, times.start_tick, times.end_tick),
        }
    }

    /// The ticks before a shift's start from which Go to work applies:
    /// the pack's `go_to_work_window_ticks`, for the refusal text.
    pub fn go_to_work_window_ticks(&self) -> u32 {
        self.sim.go_to_work_window_ticks()
    }

    /// The weekly score inputs of the person carrying `entity_index`
    /// ([CT-web] item 3), oldest week first, fourteen numbers a row:
    /// `[week, career, path, level, shifts, attended, fit, trait_fit,
    /// social_capacity, social_demand, mastery, mood, missed_minutes,
    /// pay]`. Empty without any rows and for anything but a living person.
    pub fn career_input_history(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .career_input_history(entity_index)
            .into_iter()
            .map(f64::from)
            .collect()
    }

    /// Exceptional weekly input sources as [week, path, level, captured base pay].
    pub fn career_input_sources(&self, entity_index: u32) -> Vec<f64> {
        self.sim.career_input_sources(entity_index)
    }

    /// The inputs of the last shift scored for the person carrying
    /// `entity_index` ([CT-web] item 4): `[fit, trait_fit,
    /// social_capacity, mastery, mood, missed_minutes, attended]`, with
    /// attended 1 or 0. Empty before a shift has been scored.
    pub fn career_last_shift(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .career_last_shift(entity_index)
            .into_iter()
            .map(f64::from)
            .collect()
    }

    /// The factors behind the person's shift score, as `[fit, trait fit,
    /// social capacity, the job's social demand, skill mastery, mood term]`.
    /// Empty without a job.
    pub fn career_factors(&self, entity_index: u32) -> Vec<f64> {
        self.sim
            .career_factors(entity_index)
            .map(|factors| factors.into_iter().map(f64::from).collect())
            .unwrap_or_default()
    }

    /// The labels of the career paths, in path order.
    pub fn career_path_labels(&self) -> Vec<String> {
        self.sim.career_path_labels()
    }

    /// The titles of the levels of career path `path`, in level order;
    /// empty for an unknown path.
    pub fn career_level_titles(&self, path: u32) -> Vec<String> {
        self.sim.career_level_titles(path)
    }

    /// Stages putting the person carrying `entity_index` on the first level
    /// of career path `path`. Queue acceptance only; `last_career_result`
    /// reports what the drain did.
    pub fn assign_career(&mut self, entity_index: u32, path: u32) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::AssignCareer {
            agent: entity_index,
            path,
        })
        .expect("a career assignment serializes");
        self.enqueue_command(&bytes)
    }

    /// The shifts the first level of career path `path` offers, flattened
    /// as `[index, kind, shift_start, shift_ticks, working_days, weight]`
    /// per shift, standard first then authored order (issue 296,
    /// [WS-shell] item 6). Empty for an unknown path.
    pub fn career_path_shifts(&self, path: u32) -> Vec<u32> {
        flatten_shifts(&self.sim.career_path_offered_shifts(path))
    }

    /// The shifts the current level of the person carrying `entity_index`
    /// offers, in `career_path_shifts`'s form. Empty for anyone without a
    /// job and anything that is not a living person.
    pub fn career_shifts_of(&self, entity_index: u32) -> Vec<u32> {
        flatten_shifts(&self.sim.career_offered_shifts_of(entity_index))
    }

    /// Stages putting the person carrying `entity_index` on career path
    /// `path` holding shift index `shift` of its first level, with no draw
    /// (issue 296, [WS-select] item 1). Returns whether the queue accepted
    /// it; the drain reports the outcome through `last_career_result`.
    pub fn assign_career_shift(&mut self, entity_index: u32, path: u32, shift: u32) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::AssignCareerShift {
            agent: entity_index,
            path,
            shift,
        })
        .expect("a shift assignment serializes");
        self.enqueue_command(&bytes)
    }

    /// Stages moving the employed person carrying `entity_index` to shift
    /// index `shift` of their level ([WS-select] items 2 and 3).
    pub fn change_shift(&mut self, entity_index: u32, shift: u32) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::ChangeShift {
            agent: entity_index,
            shift,
        })
        .expect("a shift change serializes");
        self.enqueue_command(&bytes)
    }

    /// Stages making the person carrying `entity_index` unemployed.
    pub fn quit_career(&mut self, entity_index: u32) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::QuitCareer {
            agent: entity_index,
        })
        .expect("a resignation serializes");
        self.enqueue_command(&bytes)
    }

    /// `[agent, refusal]` of the last career command a drain handled:
    /// refusal 0 when it applied, else 1 for no such living person, 2 for
    /// a person at work or commuting, 3 for an unknown path, 4 for a shift
    /// the level does not offer, 5 for a person with no job, 6 for the
    /// shift already held (issue 296, [WS-select] item 4), 7 for Go to work
    /// with the next shift beyond the window and 8 for Go to work with no
    /// way out to the street ([CT-command] item 4). Empty before any
    /// career command.
    pub fn last_career_result(&self) -> Vec<f64> {
        self.sim
            .last_career_result()
            .map_or_else(Vec::new, |result| {
                vec![
                    f64::from(result.agent),
                    f64::from(result.reason.map_or(0, |r| r as u32)),
                ]
            })
    }

    /// How many career commands a drain has handled, applied or refused;
    /// rises by one with each, so the shell can tell a fresh
    /// `last_career_result` from the one it already read. The settings
    /// command does not count. The count is saved and the result is not,
    /// so after a load the count carries on while the result is empty.
    pub fn career_result_sequence(&self) -> u64 {
        self.sim.career_command_count()
    }

    /// Whether people change path on their own: the household setting.
    pub fn career_change_autonomy(&self) -> bool {
        self.sim.career_change_autonomy()
    }

    /// Stages the household setting for changing path. Queue acceptance
    /// only; the drain applies it.
    pub fn set_career_change_autonomy(&mut self, change: bool) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::SetCareerChange { change })
            .expect("the career change setting serializes");
        self.enqueue_command(&bytes)
    }

    /// `[search]`, 1 when the person carrying `entity_index` looks for work
    /// on their own while unemployed and 0 when not; empty for anything
    /// but a living person.
    pub fn job_search_of(&self, entity_index: u32) -> Vec<u8> {
        self.sim
            .job_search_of(entity_index)
            .map_or_else(Vec::new, |search| vec![u8::from(search)])
    }

    /// Stages turning one person's job search on or off. Queue acceptance
    /// only; the drain applies it, and ignores an index that names no
    /// living person.
    pub fn set_job_search(&mut self, entity_index: u32, search: bool) -> bool {
        let bytes = postcard::to_allocvec(&SimCommand::SetJobSearch {
            agent: entity_index,
            search,
        })
        .expect("the job search setting serializes");
        self.enqueue_command(&bytes)
    }

    /// Authored furniture name, or the empty string for non-objects and
    /// stale entity indices. Used by the keyboard target picker.
    pub fn object_name_of(&self, entity_index: u32) -> String {
        self.sim
            .object_name_of(entity_index)
            .map(str::to_string)
            .unwrap_or_default()
    }

    /// Model name and description; empty for objects without authored detail.
    pub fn object_details_of(&self, entity_index: u32) -> Vec<String> {
        self.sim
            .object_definition_of(entity_index)
            .and_then(|object| {
                object
                    .presentation
                    .as_ref()
                    .map(|text| vec![object.name.clone(), text.description.clone()])
            })
            .unwrap_or_default()
    }

    /// One name per pack item kind, in pack order - what the carrying
    /// column resolves against, and the `carried_<kind>` atlas
    /// convention's input. Read once at startup, like `need_names`.
    pub fn item_kinds(&self) -> Vec<String> {
        self.sim
            .item_kinds()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The sim's mid-errand status line - "Cook dinner: Cook (carrying
    /// ingredients)" - or the empty string when it is not on one,
    /// sim_name's contract. Composed sim-side: every word is pack
    /// content.
    pub fn chain_status_of(&self, entity_index: u32) -> String {
        self.sim.chain_status_of(entity_index).unwrap_or_default()
    }

    /// Why the sim is not acting - `Blocked`, `Restless` or both - or
    /// the empty string when nothing holds it back, sim_name's in-band
    /// contract.
    pub fn stall_reason_of(&self, entity_index: u32) -> String {
        self.sim.stall_reason_of(entity_index).unwrap_or_default()
    }

    pub fn activity_status_of(&self, entity_index: u32) -> Vec<u32> {
        self.sim
            .activity_status_of(entity_index)
            .map(|s| vec![s.code, s.partner.unwrap_or(u32::MAX), u32::from(s.needs)])
            .unwrap_or_default()
    }

    /// Current action followed by every waiting order, in display order.
    pub fn action_queue_of(&self, entity_index: u32) -> Vec<String> {
        self.sim.action_queue_of(entity_index)
    }

    /// Six strings per row preserve integer order identities without JS rounding.
    pub fn action_queue_rows_of(&self, entity_index: u32, max_rows: u32) -> Vec<String> {
        self.sim
            .action_queue_rows_of(entity_index, max_rows as usize)
            .into_iter()
            .flat_map(|row| {
                [
                    row.order_id.map(|id| id.to_string()).unwrap_or_default(),
                    row.label,
                    row.phase,
                    row.role,
                    row.counterpart.map(|id| id.to_string()).unwrap_or_default(),
                    row.reason.unwrap_or_default(),
                ]
            })
            .collect()
    }

    /// Optional cause for one exact session event; the event stream stays unchanged.
    pub fn order_failure_cause(&self, sequence: &str) -> String {
        if sequence.is_empty() || !sequence.bytes().all(|byte| byte.is_ascii_digit()) {
            return String::new();
        }
        sequence
            .parse::<u64>()
            .ok()
            .and_then(|sequence| self.sim.action_failure_cause(sequence))
            .map_or_else(String::new, |cause| cause.as_str().to_owned())
    }

    /// Cursor and expired flag, then nine strings per event. Reading never drains.
    pub fn order_events_since(&self, cursor: &str) -> Vec<String> {
        let Ok(cursor) = cursor.parse::<u64>() else {
            return Vec::new();
        };
        let batch = self.sim.action_events_since(cursor);
        let mut out = vec![
            batch.next_cursor.to_string(),
            u8::from(batch.expired).to_string(),
        ];
        for event in batch.events {
            out.extend([
                event.sequence.to_string(),
                event.tick.to_string(),
                event.actor.to_string(),
                event
                    .counterpart
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                event.order_id.to_string(),
                event.action,
                event.phase,
                event.reason.unwrap_or_default(),
                event.blocking_state.unwrap_or_default(),
            ]);
        }
        out
    }

    /// Work conflicts are a read-only quote; the token is checked during application.
    pub fn work_conflicts_of(&self, participants: &[u32]) -> Vec<String> {
        let quote = terri_sim::attendance::work_conflicts(self.sim.world(), participants);
        let mut out = vec![quote.fingerprint.to_string()];
        for person in quote.conflicts {
            out.extend([
                person.agent.to_string(),
                self.sim.name_of(person.agent).unwrap_or("").to_string(),
                person.phase.to_string(),
                person.remaining_minutes.to_string(),
                person.total_minutes.to_string(),
            ]);
        }
        out
    }

    pub fn career_attendance_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim.career_attendance_of(entity_index)
    }

    pub fn enqueue_confirmed_order(&mut self, bytes: &[u8], token: &str) -> bool {
        let Ok(fingerprint) = token.parse::<u64>() else {
            return false;
        };
        let Ok((command, [])) = postcard::take_from_bytes::<SimCommand>(bytes) else {
            return false;
        };
        if command
            .clone()
            .into_player_order()
            .is_none_or(|order| order.validate_structure().is_err())
            || !self.enqueue_command(bytes)
        {
            return false;
        }
        self.sim
            .world_mut()
            .resource_mut::<terri_core::CommandQueue>()
            .confirm_last_order(fingerprint)
    }

    /// Complete one synchronous typed-stage operation before the next drain.
    pub fn confirm_last_order(&mut self, token: &str) -> bool {
        let Ok(fingerprint) = token.parse::<u64>() else {
            return false;
        };
        self.sim
            .world_mut()
            .resource_mut::<terri_core::CommandQueue>()
            .confirm_last_order(fingerprint)
    }

    /// A bounded display prefix; unseen orders are not formatted or transferred.
    pub fn action_queue_window_of(&self, entity_index: u32, max_rows: u32) -> Vec<String> {
        self.sim
            .action_queue_window_of(entity_index, max_rows as usize)
    }

    /// How many player orders the sim still has waiting.
    pub fn queued_orders_of(&self, entity_index: u32) -> usize {
        self.sim.queued_orders_of(entity_index)
    }

    /// Fourteen floats - drain then satisfaction, seven each - or empty.
    /// The [A-11] debug overlay's read; see `Sim::personality_of`.
    pub fn personality_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim
            .personality_of(entity_index)
            .map(|values| values.to_vec())
            .unwrap_or_default()
    }

    pub fn cleanliness_of(&self, entity_index: u32) -> Option<f32> {
        self.sim.cleanliness_of(entity_index)
    }

    /// Signed sleep offset, seven drain factors, seven refill factors, then
    /// [object definition, activity row, repetition] triples. f64 preserves IDs
    /// and signed tick offsets exactly. Missing people have an empty projection.
    pub fn sim_details_of(&self, entity_index: f64) -> Vec<f64> {
        let Some(details) =
            placement_u32(entity_index).and_then(|index| self.sim.details_of(index))
        else {
            return Vec::new();
        };
        std::iter::once(f64::from(details.sleep_offset_ticks))
            .chain(details.drain.into_iter().map(f64::from))
            .chain(details.refill.into_iter().map(f64::from))
            .chain(details.repeated.into_iter().flat_map(|row| {
                [
                    f64::from(row.object),
                    f64::from(row.interaction),
                    f64::from(row.repetition),
                ]
            }))
            .collect()
    }

    /// Object type and activity label pairs aligned with sim_details_of's rows.
    pub fn sim_details_labels_of(&self, entity_index: f64) -> Vec<String> {
        placement_u32(entity_index)
            .and_then(|index| self.sim.details_of(index))
            .map(|details| {
                details
                    .repeated
                    .into_iter()
                    .flat_map(|row| [row.object_label.to_owned(), row.activity_label.to_owned()])
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Status header (1 for a live person, 0 otherwise), then six-value rows:
    /// bed, place, tile x, tile y, assignee entity, occupant entity. Missing owners use -1.
    pub fn bed_places_of(&self, entity_index: f64) -> Vec<f64> {
        let Some(places) =
            placement_u32(entity_index).and_then(|index| self.sim.bed_places_of(index))
        else {
            return vec![0.0];
        };
        std::iter::once(1.0)
            .chain(places.into_iter().flat_map(|place| {
                [
                    f64::from(place.bed),
                    f64::from(place.ordinal),
                    f64::from(place.x),
                    f64::from(place.y),
                    place.assignee.map_or(-1.0, f64::from),
                    place.occupant.map_or(-1.0, f64::from),
                ]
            }))
            .collect()
    }

    /// Enqueue a set or clear without narrowing invalid JavaScript numbers.
    pub fn set_bed_assignment(&mut self, agent: f64, bed: Option<f64>, ordinal: f64) -> bool {
        let Some(agent) = placement_u32(agent) else {
            return false;
        };
        let Some(ordinal) = placement_u32(ordinal).filter(|value| *value <= u8::MAX.into()) else {
            return false;
        };
        let place = match bed {
            Some(bed) => match placement_u32(bed) {
                Some(bed) => Some((bed, ordinal as u8)),
                None => return false,
            },
            None if ordinal == 0 => None,
            None => return false,
        };
        let bytes = postcard::to_allocvec(&SimCommand::SetBedAssignment { agent, place })
            .expect("bed assignment serializes");
        self.enqueue_command(&bytes)
    }

    /// u64 crosses as bigint, preserving the counter without floating-point rounding.
    pub fn bed_assignment_sequence(&self) -> u64 {
        self.sim
            .world()
            .resource::<terri_sim::beds::AssignmentFeedback>()
            .sequence
    }

    /// [agent, has place, bed, ordinal, refusal]. Empty before the first handled command.
    pub fn last_bed_assignment_result(&self) -> Vec<u32> {
        self.sim
            .world()
            .resource::<terri_sim::beds::AssignmentFeedback>()
            .last
            .map_or_else(Vec::new, |result| {
                let (bed, ordinal) = result.place.unwrap_or((0, 0));
                vec![
                    result.agent,
                    u32::from(result.place.is_some()),
                    bed,
                    ordinal.into(),
                    result.refusal.map_or(0, |reason| reason as u32),
                ]
            })
    }

    /// Interleaved `[sim_id, feeling, ...]` pairs, or empty. See
    /// `Sim::relationships_of` for the f32-id bound.
    pub fn relationships_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim.relationships_of(entity_index).unwrap_or_default()
    }

    /// Overall mood score followed by each active moodlet score, or empty
    /// when the raw index does not name a live sim. This is a copy because
    /// mood is a small derived UI read, not frame-path bulk data.
    pub fn mood_snapshot_of(&self, entity_index: u32) -> Vec<f32> {
        self.sim
            .mood_of(entity_index)
            .map(|snapshot| {
                std::iter::once(snapshot.overall_score)
                    .chain(snapshot.moodlets.into_iter().map(|moodlet| moodlet.score))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Overall mood label followed by each active moodlet label, aligned
    /// with [`SimHandle::mood_snapshot_of`]. Empty has the same absent,
    /// stale or non-sim meaning as the numeric projection.
    pub fn mood_summary_of(&self, entity_index: u32) -> Vec<String> {
        self.sim
            .mood_of(entity_index)
            .map(|snapshot| {
                std::iter::once(snapshot.overall_label.to_string())
                    .chain(snapshot.moodlets.into_iter().map(|moodlet| moodlet.label))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What the right-click flyout should list for the object carrying
    /// `entity_index`: one label per interaction, in the order
    /// `content/objects.toml` declares them, or an EMPTY array when that
    /// index names nothing live or names something that is not a smart
    /// object.
    ///
    /// An empty array is a normal answer rather than an error, exactly as
    /// it is for [`SimHandle::needs_of`]: a right click on a sim, on a sim
    /// that despawned between the frame and the handler, and on an object
    /// with no interactions authored all arrive here the same way, and all
    /// three should open no interaction rows. The shell does not have to
    /// tell them apart because the useful response is identical.
    ///
    /// **The array's ORDER is the interaction index.** Row `n` is
    /// `Intent::interaction` `n`, which is the whole reason the flyout is
    /// worth building before any object has a second verb - see [I4] in
    /// `docs/specs/2026-07-30-selection-and-input-design.md`. A shell that
    /// sorted or filtered this list would be renumbering an index the
    /// simulation owns.
    ///
    /// A copy rather than a pointer into linear memory, like `wall_tiles`
    /// and `need_names` and unlike the render arrays: it is read on a right
    /// click rather than per frame, so [D11] has nothing to say about it,
    /// and a view would have to survive every later reallocation for no
    /// benefit.
    pub fn interaction_labels(&self, entity_index: u32) -> Vec<String> {
        self.sim
            .interaction_labels(entity_index)
            .map(|labels| labels.into_iter().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// The interaction a left click on `entity_index` starts.
    pub fn default_interaction(&self, entity_index: u32) -> u32 {
        self.sim.default_interaction(entity_index)
    }

    /// The display name of the sim carrying `entity_index`, or the empty
    /// string when nothing live carries it or what does is not a named
    /// sim - an object, or a stress-mode filler agent. Empty rather than
    /// an `Option` because wasm-bindgen turns `Option<String>` into
    /// `string | undefined` and every caller would write the same
    /// `?? ''`; the needs panel treats an empty name as "hide the line".
    ///
    /// Read on selection change rather than per frame, so the copy across
    /// the boundary is outside [D11]'s concern, like `interaction_labels`.
    pub fn sim_name(&self, entity_index: u32) -> String {
        self.sim
            .name_of(entity_index)
            .map(str::to_string)
            .unwrap_or_default()
    }

    /// The raw index of the selected sim, or `None` when nothing is
    /// selected.
    ///
    /// Selection is simulation state, not shell state ([D-5]). The shell
    /// asks for a change with `SimCommand::Select` and reads the result
    /// back here, so a replay reproduces what the player had selected
    /// rather than depending on what the DOM happened to remember.
    pub fn selected_index(&self) -> Option<u32> {
        self.sim.selected_index()
    }

    /// The seven need names in `NeedId` index order, which is the order
    /// [`SimHandle::needs_of`] returns levels in.
    ///
    /// The need-bar panel labels its bars from this rather than from a
    /// list of its own. Seven strings in a TypeScript array would be a
    /// second copy of the need list, kept in sync by nobody, and the way
    /// it would fail is the worst available: every bar still drawn, every
    /// number still right, and the labels shifted by one against them.
    /// The panel would then be actively misleading rather than broken,
    /// and reading a decision against the bars - which is the entire
    /// reason the panel exists - would give the wrong answer. That is the
    /// coupling [D1] exists to prevent, in the same shape as an object's
    /// sprite.
    ///
    /// Called once at load and it allocates seven `String`s, so it is not
    /// on the throttled read path and has nothing to do with [D11].
    ///
    /// `&self` is unused: the names come from `NeedId`, which is a
    /// compile-time list rather than simulation state. It stays a method
    /// so that the shell reaches it through the same handle as everything
    /// else, rather than the shell needing to know that this one fact
    /// about the simulation is free-standing.
    pub fn need_names(&self) -> Vec<String> {
        NeedId::ALL
            .iter()
            .map(|id| id.as_str().to_string())
            .collect()
    }

    /// The level a fully satisfied need sits at, which is what a need bar
    /// draws as full.
    ///
    /// Read across the boundary rather than written as `100` in the
    /// panel, for the same reason the labels are: a hardcoded ceiling is
    /// the shell owning a piece of the need model. If `NEED_MAX` ever
    /// moved, a panel with its own copy would draw every bar at the wrong
    /// scale while every number behind it stayed correct - and a bar at
    /// half its true height is a decision misread rather than a visible
    /// fault.
    pub fn need_max(&self) -> f32 {
        NEED_MAX
    }

    /// Zero denotes a missing person; every real stat is in 1..=100.
    pub fn shyness_of(&self, index: u32) -> u32 {
        self.sim.shyness_of(index).map_or(0, u32::from)
    }

    /// Zero denotes a missing person; every real stat is in 1..=100.
    pub fn honesty_of(&self, index: u32) -> u32 {
        self.sim.honesty_of(index).map_or(0, u32::from)
    }

    /// Invites up to three companions to play cards at `table` for `duration_ticks`.
    pub fn start_card_game(
        &mut self,
        host: u32,
        table: u32,
        guests: &[u32],
        duration_ticks: u16,
    ) -> bool {
        if guests.is_empty() || guests.len() > 3 {
            return false;
        }
        let bytes = postcard::to_allocvec(&SimCommand::StartCardGame {
            host,
            table,
            guests: guests.to_vec(),
            duration_ticks,
        })
        .expect("start card game serializes");
        self.enqueue_command(&bytes)
    }

    /// Ends an active card-game session cleanly, releasing every seated participant.
    pub fn end_card_game(&mut self, session_id_lo: u32, session_id_hi: u32) -> bool {
        let session_id = u64::from(session_id_lo) | (u64::from(session_id_hi) << 32);
        let bytes = postcard::to_allocvec(&SimCommand::EndCardGame { session_id })
            .expect("end card game serializes");
        self.enqueue_command(&bytes)
    }

    pub fn card_game_setup(&self, host: u32, table: u32) -> Vec<u8> {
        browser_card_games::encode_setup(self.sim.card_game_setup(host, table).as_ref())
    }

    pub fn active_card_games(&self) -> Vec<u8> {
        browser_card_games::encode_sessions(&self.sim.active_card_games())
    }

    pub fn entity_card_game(&self, entity: u32) -> Vec<u8> {
        browser_card_games::encode_session(self.sim.entity_card_game(entity).as_ref())
    }

    pub fn take_card_game_feedback(&mut self) -> String {
        self.sim.take_card_game_feedback().unwrap_or_default()
    }

    pub fn is_visitor(&self, entity_index: u32) -> bool {
        self.sim.is_visitor(entity_index)
    }

    pub fn schedule_gathering(
        &mut self,
        host: u32,
        start_hour: u32,
        guest_sim_ids: &[u32],
        include_plus_ones: &[u32],
    ) -> bool {
        let Ok(bytes) = postcard::to_allocvec(&SimCommand::ScheduleGathering {
            host,
            start_hour,
            guest_sim_ids: guest_sim_ids.to_vec(),
            include_plus_ones: include_plus_ones.to_vec(),
        }) else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn introduce_gathering_guest(
        &mut self,
        actor: u32,
        guest_sim_id: u32,
        target_sim_id: u32,
    ) -> bool {
        let Ok(bytes) = postcard::to_allocvec(&SimCommand::IntroduceGatheringGuest {
            actor,
            guest_sim_id,
            target_sim_id,
        }) else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn call_gathering_dinner(&mut self, actor: u32) -> bool {
        let Ok(bytes) = postcard::to_allocvec(&SimCommand::CallGatheringDinner { actor }) else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn end_gathering(&mut self, cancel: bool) -> bool {
        let Ok(bytes) = postcard::to_allocvec(&SimCommand::EndGathering { cancel }) else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn gathering_planner(&self, host: u32, start_hour: u32) -> Vec<u8> {
        browser_gatherings::encode_planner(self.sim.gathering_planner(host, start_hour).as_ref())
    }

    pub fn active_gathering(&self) -> Vec<u8> {
        browser_gatherings::encode_active(self.sim.active_gathering().as_ref())
    }

    pub fn neighborhood_overview(&self, selected_sim: Option<u32>) -> Vec<u8> {
        browser_gatherings::encode_neighborhood(&self.sim.neighborhood_overview(selected_sim))
    }

    pub fn take_gathering_feedback(&mut self) -> String {
        self.sim.take_gathering_feedback().unwrap_or_default()
    }

    pub fn career_minigames_enabled(&self) -> bool {
        self.sim.career_minigames_enabled()
    }

    pub fn set_career_minigames_enabled(&mut self, enabled: bool) -> bool {
        let Ok(bytes) = postcard::to_allocvec(&SimCommand::SetCareerMinigamesEnabled { enabled })
        else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn active_career_minigame_offer(&self) -> Vec<u8> {
        browser_career_minigames::encode_active_offer(
            self.sim.active_career_minigame_offer().as_ref(),
        )
    }

    pub fn career_minigame_summary(&self, entity: u32) -> Vec<u8> {
        browser_career_minigames::encode_summary(&self.sim.career_minigame_summary(entity))
    }

    pub fn dismiss_career_minigame(
        &mut self,
        offer_id_lo: u32,
        offer_id_hi: u32,
        expired: bool,
    ) -> bool {
        let offer_id = u64::from(offer_id_lo) | (u64::from(offer_id_hi) << 32);
        let Ok(bytes) =
            postcard::to_allocvec(&SimCommand::DismissCareerMinigame { offer_id, expired })
        else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn settle_career_minigame(
        &mut self,
        offer_id_lo: u32,
        offer_id_hi: u32,
        bonus_cents: f64,
        score: u32,
        max_score: u32,
    ) -> bool {
        if !bonus_cents.is_finite()
            || bonus_cents.fract() != 0.0
            || !(0.0..=1_000_000.0).contains(&bonus_cents)
        {
            return false;
        }
        let Ok(score) = u16::try_from(score) else {
            return false;
        };
        let Ok(max_score) = u16::try_from(max_score) else {
            return false;
        };
        let offer_id = u64::from(offer_id_lo) | (u64::from(offer_id_hi) << 32);
        let Ok(bytes) = postcard::to_allocvec(&SimCommand::SettleCareerMinigame {
            offer_id,
            bonus_cents: bonus_cents as i64,
            score,
            max_score,
        }) else {
            return false;
        };
        self.enqueue_command(&bytes)
    }

    pub fn take_career_minigame_feedback(&mut self) -> String {
        self.sim.take_career_minigame_feedback().unwrap_or_default()
    }

    /// How often the shell should re-read a selected sim's needs, in real
    /// milliseconds, from `content/tuning.toml`.
    ///
    /// The one knob in the pack that no simulation system reads. It
    /// crosses here because the standing rule is that a value somebody
    /// tuning the game will want to turn lives in `content/tuning.toml`
    /// and not in a `const` buried in TypeScript - a rule with no
    /// exception for the shell. The file carries why 100 is matched to
    /// the tick rate rather than to the display refresh rate.
    ///
    /// It is a display rate and nothing else: it cannot change what the
    /// simulation does, only how often the panel asks what it did.
    pub fn need_bar_refresh_ms(&self) -> u32 {
        self.sim
            .world()
            .resource::<Content>()
            .0
            .tuning
            .need_bar_refresh_ms
    }

    pub fn world_hash(&self) -> u64 {
        self.sim.world_hash()
    }
}

impl SimHandle {
    /// Whether a move-in's or an edit's name, trait list and tie list fit
    /// [CS-command] and [ES-atomic]; a move-in passes 0 ties. The name's
    /// byte length, untrimmed, must fit `terri_sim::MAX_TEXT_BYTES`, the
    /// limit the loader holds every saved name to, so a save taken before
    /// the drain always loads. The trimmed character count, the trait
    /// count and the tie count must fit the creation bounds and the
    /// household size. The exports trim before they ask and serialize the
    /// trimmed name; `enqueue_command` asks again for raw bytes, whose
    /// name it cannot trim. The drain checks the name and trait bounds once
    /// more before mutation; it caps ties only through its unique living
    /// relative rule, so this is the explicit tie bound.
    fn housemate_fields_within_bounds(&self, name: &str, traits: usize, ties: usize) -> bool {
        let tuning = self.sim.world().resource::<Content>().0.tuning;
        name.len() <= terri_sim::MAX_TEXT_BYTES
            && name.trim().chars().count() <= tuning.housemate_name_max_chars as usize
            && traits <= tuning.housemate_max_traits as usize
            && ties <= terri_sim::household::MAX_HOUSEHOLD_SIZE
    }
}

#[cfg(test)]
fn published_empty(width: usize, height: usize) -> SimHandle {
    let sim = Sim::new_with_lot_and_content(width, height, Content::pre_books());
    assert_eq!(
        sim.world().resource::<terri_core::layout::SavedLayout>(),
        &terri_core::layout::SavedLayout::LegacyCells { walls: vec![] },
        "historical blank producer records an empty cell list"
    );
    assert_eq!(
        sim.save_snapshot().content_fingerprint,
        0xcf78_7472_e9e8_38f5
    );
    assert_eq!(
        sim.save_snapshot().rng,
        terri_core::SimRng::from_seed(Content::pre_books().0.tuning.rng_seed)
    );
    SimHandle { sim }
}

#[cfg(test)]
fn published_household() -> SimHandle {
    let content = Content::pre_books();
    let seed = content.0.tuning.rng_seed;
    let mut sim = Sim::new_household_with_content(content, seed);
    sim.sync_render_buffer();
    assert_eq!(
        sim.save_snapshot().content_fingerprint,
        0xcf78_7472_e9e8_38f5
    );
    SimHandle { sim }
}

#[cfg(test)]
fn current_world(mut world: terri_core::SaveSnapshotV1) -> terri_core::SaveSnapshotV1 {
    world.content_fingerprint = SimHandle::new(1, 1).sim.save_snapshot().content_fingerprint;
    // Expected migration delta only. Historical fixture bytes remain untouched.
    let tables: std::collections::BTreeSet<_> = world
        .entities
        .iter()
        .filter(|e| e.smart_object.as_deref() == Some("dining_table"))
        .map(|e| e.index)
        .collect();
    let retired = |object, row| tables.contains(&object) && row == 0;
    let mut released = std::collections::BTreeSet::new();
    for entity in &mut world.entities {
        if entity
            .target
            .is_some_and(|t| retired(t.object, t.interaction))
        {
            released.insert(entity.target.unwrap().object);
            entity.target = None;
            entity.path = None;
            entity.eating = None;
            entity.fumbled_delta_scale = None;
            entity.restless = true;
        }
        if let Some(intents) = &mut entity.intents {
            intents.retain(|i| !retired(i.object, i.interaction));
        }
        if let Some(habits) = &mut entity.habituation {
            habits.retain(|h| h.object != "dining_table" || h.interaction != 0);
        }
        if let Some(personality) = &mut entity.personality {
            personality
                .dispositions
                .retain(|h| h.object != "dining_table" || h.interaction != 0);
        }
    }
    let claimed: std::collections::BTreeSet<_> = world
        .entities
        .iter()
        .filter_map(|e| e.target.map(|t| t.object))
        .collect();
    for entity in &mut world.entities {
        if released.contains(&entity.index) && !claimed.contains(&entity.index) {
            entity.reserved = false;
        }
    }
    world.queued_commands.retain(|c| !matches!(c, terri_core::SavedCommand::UseObject {object,interaction,..} | terri_core::SavedCommand::UseObjectFirst {object,interaction,..} if retired(*object,*interaction)));
    world
}

#[cfg(test)]
fn current_v5(mut snapshot: terri_core::SaveSnapshotV5) -> terri_core::SaveSnapshotV5 {
    snapshot.world = current_world(snapshot.world);
    let size = (snapshot.world.grid_width, snapshot.world.grid_height);
    let (width, height) = if size == (20, 16) { (16, 12) } else { size };
    snapshot.layout = if snapshot.layout.has_edges() {
        current_test_snapshot::materialized_shell(&snapshot.layout, 0, 0, width, height)
    } else {
        current_test_snapshot::empty_cell_fixture_shell(&snapshot.layout, width, height)
    };

    if snapshot.skills.is_none() {
        let pack = SimHandle::from_lot().sim.world().resource::<Content>().0;
        let mut rows = vec![];
        for person in snapshot.world.entities.iter().filter(|e| e.agent) {
            let traits = terri_core::Traits::from_entries(
                person
                    .traits
                    .iter()
                    .flatten()
                    .map(|t| {
                        (
                            pack.traits
                                .iter()
                                .position(|d| d.id == t.id)
                                .expect("known source trait") as u32,
                            t.state,
                        )
                    })
                    .collect(),
            );
            let mut skills = terri_core::Skills::default();
            terri_sim::skills::seed_from_states(&mut skills, &traits, pack);
            rows.extend(
                skills
                    .entries()
                    .iter()
                    .filter(|(_, value)| *value > 0.0)
                    .map(|(skill, value)| {
                        (
                            person.index,
                            pack.skills[*skill as usize].id.clone(),
                            *value,
                        )
                    }),
            );
        }
        rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        snapshot.skills = Some(terri_core::save::SavedSkills { rows });
    }
    if snapshot.affinities.is_none() {
        let pack = SimHandle::from_lot().sim.world().resource::<Content>().0;
        let mut people: Vec<_> = snapshot.world.entities.iter().filter(|e| e.agent).collect();
        people.sort_by_key(|e| e.index);
        let mut rows = Vec::new();
        for person in people {
            let traits = terri_core::Traits::from_entries(
                person
                    .traits
                    .iter()
                    .flatten()
                    .map(|entry| {
                        (
                            pack.traits
                                .iter()
                                .position(|trait_def| trait_def.id == entry.id)
                                .expect("known source trait") as u32,
                            entry.state,
                        )
                    })
                    .collect(),
            );
            let values = terri_sim::affinity::draw(&mut snapshot.world.rng, pack, Some(&traits));
            rows.extend(
                pack.affinities
                    .iter()
                    .zip(values.values())
                    .filter(|(_, value)| **value != 0.0)
                    .map(|(kind, value)| (person.index, kind.id.clone(), *value)),
            );
        }
        rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        snapshot.affinities = Some(terri_core::save::SavedAffinities { rows });
    }
    snapshot
}

#[cfg(test)]
mod boundary_tests {
    //! Everything JavaScript can hand this crate that Rust could not.
    //!
    //! These run natively, but the behaviour they pin only matters in the
    //! `--release` wasm build that `wasm-pack` ships, because the guard
    //! they replace (`debug_assert!` in `terri_sim::Sim::world_hash`) is
    //! compiled out there. Asserting on the sanitiser's return value would
    //! only test the sanitiser; every test below reads the component back
    //! out of the world it was spawned into.

    use super::*;

    // Historical schemas omit instincts and affinity values. Their other
    // world fields stay exact; migration consumes one restored-RNG draw per
    // living Sim in index order for the instinct, then one per affinity kind
    // per living Sim ([OA-values]).
    fn after_legacy_load_draws(
        mut snapshot: terri_core::SaveSnapshotV1,
    ) -> terri_core::SaveSnapshotV1 {
        let agents = snapshot
            .entities
            .iter()
            .filter(|entity| entity.agent)
            .count();
        for _ in 0..agents {
            snapshot.rng.range(41);
        }
        let kinds = Sim::new_from_shipped_lot()
            .world()
            .resource::<Content>()
            .0
            .affinities
            .len();
        for _ in 0..agents * kinds {
            snapshot.rng.next_f32();
        }
        current_world(snapshot)
    }

    use terri_core::{Relationships, SimClock, SimId, SimName, Traits, NEED_COUNT};

    // Independent fixture for the published cell-wall house, not the current pack.
    const LEGACY_WALLS: [(u32, u32); 28] = [
        (7, 0),
        (7, 1),
        (7, 3),
        (7, 4),
        (0, 5),
        (1, 5),
        (2, 5),
        (4, 5),
        (5, 5),
        (6, 5),
        (7, 5),
        (8, 5),
        (9, 5),
        (10, 5),
        (11, 5),
        (12, 5),
        (14, 5),
        (15, 5),
        (5, 6),
        (5, 7),
        (5, 8),
        (5, 10),
        (5, 11),
        (11, 6),
        (11, 7),
        (11, 9),
        (11, 10),
        (11, 11),
    ];

    fn legacy_cell_handle() -> SimHandle {
        let pack = Content::pre_books().0;
        let mut lot = pack.lot.clone();
        let origins = include!("../../test-fixtures/pre-yard-placements.rs");
        assert_eq!(lot.placements.len(), origins.len());
        for (placement, (id, x, y, facing)) in lot.placements.iter_mut().zip(origins) {
            assert_eq!(pack.object(placement.object).id, id);
            (placement.x, placement.y) = (x, y);
            placement.facing = facing;
        }
        // The cell-wall house stood on the lot before the yard ([OS-grow]).
        (lot.width, lot.height) = lot.house;
        lot.wall_edges.clear();
        lot.walls = LEGACY_WALLS.to_vec();
        let mut sim = Sim::new_from_lot_and_content(&lot, Content::pre_books());
        sim.spawn_household(&pack.personalities, &pack.household, &pack.traits);
        SimHandle { sim }
    }

    fn set_legacy_walls(snapshot: &mut terri_core::SaveSnapshotV1, blocked: bool) {
        for (x, y) in LEGACY_WALLS {
            snapshot.blocked_tiles[y as usize * snapshot.grid_width as usize + x as usize] =
                blocked;
        }
    }

    /// The shipped lot's size, its house's size, and its walls outside the
    /// house ([OS-grow]), read through the simulation's content.
    #[allow(clippy::type_complexity)]
    fn shipped_lot() -> ((u32, u32), (u32, u32), Vec<terri_core::layout::WallEdge>) {
        let handle = SimHandle::from_lot();
        let lot = &handle.sim.world().resource::<Content>().0.lot;
        let (width, height) = lot.house;
        let outside = lot
            .wall_edges
            .iter()
            .filter(|edge| !edge.in_bounds(width, height))
            .copied()
            .collect();
        ((lot.width, lot.height), lot.house, outside)
    }

    /// `snapshot`, a save of the current lot, as it would have been written on
    /// the lot before the yard ([OS-grow]): the grid cut back to the house.
    /// Every save carrying a fingerprint from before the yard was made on
    /// that lot, so a fixture stamped with one is cut back first.
    fn before_the_yard(snapshot: &mut terri_core::SaveSnapshotV1) {
        let (_, (width, height), _) = shipped_lot();
        let stride = snapshot.grid_width as usize;
        let cut: Vec<bool> = (0..height as usize)
            .flat_map(|y| (0..width as usize).map(move |x| y * stride + x))
            .map(|index| snapshot.blocked_tiles[index])
            .collect();
        snapshot.blocked_tiles = cut;
        snapshot.grid_width = width;
        snapshot.grid_height = height;
    }

    /// The house's part of a save that grew into the yard on Load
    /// ([OS-migrate]), for comparing with the save that was loaded. It checks
    /// first that the save did grow, and that the yard it grew into is open
    /// ground.
    fn house_part(mut snapshot: terri_core::SaveSnapshotV1) -> terri_core::SaveSnapshotV1 {
        let ((width, height), house, _) = shipped_lot();
        assert_eq!(
            (snapshot.grid_width, snapshot.grid_height),
            (width, height),
            "the house grew into the yard"
        );
        for (index, &blocked) in snapshot.blocked_tiles.iter().enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            if x >= house.0 || y >= house.1 {
                assert!(!blocked, "yard tile ({x}, {y}) is open ground");
            }
        }
        before_the_yard(&mut snapshot);
        snapshot
    }

    /// Historical growth adds east/south walls. Current adoption also writes
    /// the former implicit north/west shell as ordinary editable edges.
    fn grown_layout(layout: &terri_core::layout::SavedLayout) -> terri_core::layout::SavedLayout {
        assert!(
            layout.has_edges(),
            "only an edge-wall house grows: {layout:?}"
        );
        let (_, _, outside) = shipped_lot();
        let grown = terri_core::layout::SavedLayout::from_parts(
            layout.edges().iter().copied().chain(outside).collect(),
            layout.windows().to_vec(),
        );
        super::current_test_snapshot::materialized_shell(&grown, 0, 0, 16, 12)
    }

    fn confirm_test_build(handle: &mut SimHandle) {
        let review = handle.sim.prepare_build_commit(Default::default()).unwrap();
        handle
            .sim
            .commit_build_with_access_ack(review.token)
            .unwrap();
        handle.sim.end_build().unwrap();
        let saved = handle.save_bytes();
        assert!(handle.load_bytes(&saved));
        assert_eq!(handle.save_bytes(), saved);
    }

    /// Hunger levels as the ECS actually stored them.
    fn stored_hungers(handle: &SimHandle) -> Vec<f32> {
        let world = handle.sim.world();
        let mut state = world
            .try_query::<&Needs>()
            .expect("Needs is registered eagerly in Sim::new");
        state
            .iter(world)
            .map(|needs| needs.get(NeedId::Hunger))
            .collect()
    }

    /// Positions as the ECS actually stored them.
    fn stored_positions(handle: &SimHandle) -> Vec<(f32, f32)> {
        let world = handle.sim.world();
        let mut state = world
            .try_query::<&Position>()
            .expect("Position is registered eagerly in Sim::new");
        state.iter(world).map(|pos| (pos.x, pos.y)).collect()
    }

    #[test]
    fn clock_accessors_report_the_tick_and_authored_day_length() {
        let mut handle = SimHandle::from_lot();
        assert_eq!(handle.sim_tick(), 0);
        assert_eq!(
            handle.day_ticks(),
            handle.sim.world().resource::<Content>().0.tuning.day_ticks
        );
        assert!(
            handle.day_ticks() > 0,
            "content validation forbids a zero day"
        );
        handle.tick();
        handle.tick();
        assert_eq!(handle.sim_tick(), 2);
    }

    #[test]
    fn save_encoding_is_pinned_by_a_golden_byte_vector() {
        // A round trip is self-consistent under any field order ([L33]).
        // This independent vector is what forces an incompatible shape or RNG
        // encoding change to become an explicit save-version decision.
        let snapshot = terri_core::SaveSnapshotV1 {
            content_fingerprint: 1,
            tick: 2,
            rng: terri_core::SimRng::from_seed(3),
            funds: -4,
            issued_sim_ids: 5,
            grid_width: 2,
            grid_height: 1,
            blocked_tiles: vec![false, true],
            entities: Vec::new(),
            queued_commands: Vec::new(),
            sleep_pressure: Vec::new(),
        };
        // The trailing `0` is the empty `sleep_pressure`. Every byte
        // before it is unchanged, which is the appending rule doing its
        // job and is also what makes the migration below possible.
        assert_eq!(
            encode_save(&snapshot),
            vec![
                84, 69, 82, 82, 73, 83, 65, 86, 1, 0, 1, 2, 201, 239, 219, 238, 207, 184, 226, 153,
                115, 7, 7, 5, 2, 1, 2, 0, 1, 0, 0, 0,
            ]
        );
    }

    #[test]
    fn a_save_written_before_sleep_pressure_still_loads() {
        let mut original = legacy_cell_handle();
        for _ in 0..40 {
            original.tick();
        }
        let current = encode_save(&original.sim.save_snapshot());
        assert_eq!(
            *current.last().expect("a save is never empty"),
            0,
            "the fixture assumes an untired household writes an empty \
             sleep_pressure, which is the single trailing zero"
        );
        let legacy = &current[..current.len() - 1];

        let mut resumed = SimHandle::from_lot();
        assert!(
            resumed.load_bytes(legacy),
            "a payload one byte short is a pre-ramp save, not a corrupt one"
        );
        // And it is the same game, not merely a game.
        let mut expected = original.sim.save_snapshot();
        let old_chair = expected
            .entities
            .iter()
            .find(|e| e.smart_object.as_deref() == Some("armchair"))
            .unwrap()
            .index;
        let walker = expected
            .entities
            .iter_mut()
            .find(|e| e.target.is_some_and(|t| t.object == old_chair))
            .expect("fixture includes the legacy armchair walk");
        assert!(walker.eating.is_none());
        assert_eq!(walker.path.as_ref().unwrap().steps.last(), Some(&(12, 0)));
        walker.path = Some(terri_core::SavedPath {
            steps: vec![(12, 1), (13, 1)],
            cursor: 0,
        });
        set_legacy_walls(&mut expected, false);
        assert_eq!(
            house_part(resumed.sim.save_snapshot()),
            after_legacy_load_draws(expected)
        );
        assert_eq!(resumed.wall_layout_kind(), 1);
        assert_eq!(resumed.wall_edges().len(), (34 + 28 + 28) * 4);

        // The retry must not turn genuine corruption into a load. Two
        // bytes short is not a shape any version ever wrote.
        let mut refused = SimHandle::from_lot();
        assert!(!refused.load_bytes(&current[..current.len() - 2]));
    }

    #[test]
    fn legacy_repair_never_completes_a_truncated_sleep_pressure_record() {
        let source = legacy_cell_handle();
        let mut snapshot = source.sim.save_snapshot();
        let agent = snapshot
            .entities
            .iter()
            .find(|entity| entity.agent)
            .unwrap()
            .index;
        snapshot.sleep_pressure = vec![(agent, 7)];
        let complete = encode_save(&snapshot);
        assert_eq!(complete.last(), Some(&7));

        let mut live = SimHandle::from_lot();
        assert!(
            live.load_bytes(&complete),
            "the complete nonempty list is valid"
        );
        assert_eq!(live.sim.save_snapshot().sleep_pressure, vec![(agent, 7)]);
        live.tick();
        let before = live.save_bytes();
        let truncated = &complete[..complete.len() - 1];
        assert!(
            !live.load_bytes(truncated),
            "a missing counter is corruption, not the historical missing list"
        );
        assert_eq!(live.save_bytes(), before);
        assert!(decode_save_payload(&truncated[SAVE_HEADER_BYTES..]).is_none());
    }

    #[test]
    fn save_length_limits_include_both_boundaries_and_exclude_their_neighbours() {
        assert!(!save_length_is_allowed(SAVE_HEADER_BYTES - 1));
        assert!(save_length_is_allowed(SAVE_HEADER_BYTES));
        assert!(save_length_is_allowed(MAX_SAVE_BYTES));
        assert!(!save_length_is_allowed(MAX_SAVE_BYTES + 1));
    }

    #[test]
    fn edge_mode_spawn_rejects_blocked_agents_and_wall_spanning_objects_before_save() {
        let mut handle = SimHandle::from_lot();
        assert_eq!(handle.wall_layout_kind(), 1);
        let before = handle.save_bytes();
        let count = handle.entity_count();
        // The fridge occupies (0,0); the other candidates are outside the lot,
        // which reaches (19, 15) with its yard ([OS-grow]).
        for (x, y) in [(0.0, 0.0), (-100.0, 1.0), (20.0, 16.0)] {
            handle.spawn_agent(x, y, 50.0);
            assert_eq!(handle.entity_count(), count);
            assert_eq!(handle.save_bytes(), before);
        }
        // The current 1x2 bathtub crosses solid H(7,6) from (7,5) to (7,6).
        assert!(!handle.spawn_object(7.0, 5.0, "bathtub"));
        assert_eq!(handle.save_bytes(), before);
        // The same footprint may span the explicit doorway H(3,6).
        assert!(handle.spawn_object(3.0, 5.0, "bathtub"));
        handle.spawn_agent(0.49, 1.49, 50.0);
        assert_eq!(handle.entity_count(), count + 2);
        let accepted = handle.save_bytes();
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&accepted));
        assert_eq!(restored.save_bytes(), accepted);
    }

    #[test]
    fn adopted_legacy_worlds_apply_current_spawn_bounds() {
        let mut legacy = SimHandle::new(4, 4);
        let source = published_empty(4, 4);
        let bytes = encode_save(&source.sim.save_snapshot());
        assert!(legacy.load_bytes(&bytes));
        assert_eq!(legacy.wall_layout_kind(), 1);
        let before = legacy.save_bytes();
        legacy.spawn_agent(30.0, 30.0, 50.0);
        assert_eq!(legacy.entity_count(), 0);
        assert_eq!(legacy.save_bytes(), before);
        legacy.spawn_agent(1.0, 1.0, 50.0);
        assert!(legacy.spawn_object(2.0, 2.0, "bathtub"));
        assert_eq!(legacy.entity_count(), 2);
        let mut positions = stored_positions(&legacy);
        positions.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        assert_eq!(positions, vec![(1.0, 1.0), (2.0, 2.0)]);
        let bytes = legacy.save_bytes();
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&bytes));
        assert_eq!(restored.save_bytes(), bytes);
    }

    #[test]
    fn existing_off_lot_v1_people_adopt_into_reloadable_current_ground() {
        let mut source = published_empty(4, 4);
        source
            .sim
            .world_mut()
            .insert_resource(terri_core::layout::SavedLayout::LegacyAuthoredV1);
        source.spawn_agent(-2.0, 1.0, 50.0);
        assert_eq!(
            source.entity_count(),
            1,
            "the historical producer accepts this position"
        );
        let historical = source.sim.save_snapshot();
        let original = historical
            .entities
            .iter()
            .find(|person| person.agent)
            .unwrap();
        let mut live = SimHandle::new(4, 4);
        assert!(
            live.load_bytes(&encode_save(&historical)),
            "valid historical actor loads"
        );
        let bytes = live.save_bytes();
        let mut resumed = SimHandle::from_lot();
        assert!(
            resumed.load_bytes(&bytes),
            "adopted actor must be reloadable under current geometry"
        );
        assert_eq!(resumed.save_bytes(), bytes);
        let saved = live.sim.save_snapshot();
        let person = saved
            .entities
            .iter()
            .find(|person| person.index == original.index)
            .unwrap();
        assert_eq!(person.sim_id, original.sim_id);
        assert_eq!(person.sim_name, original.sim_name);
        assert_eq!(person.needs, original.needs);
        assert_eq!(
            person.position,
            Some(terri_core::SavedPosition { x: 0.0, y: 1.0 })
        );
    }

    #[test]
    fn rotated_bathtub_loads_public_v1_bytes_and_resaves_idempotently() {
        let mut old = legacy_cell_handle().sim.save_snapshot();
        before_the_yard(&mut old);
        set_legacy_walls(&mut old, true);
        old.content_fingerprint = 0xa020_602a_6acd_3a90;
        old.blocked_tiles[9 * 16 + 15] = true;
        old.blocked_tiles[10 * 16 + 14] = false;
        let bytes = encode_save(&old);
        let mut migrated = SimHandle::from_lot();
        assert!(
            migrated.load_bytes(&bytes),
            "published Save V1 must survive the quarter-turn"
        );
        let snapshot = house_part(migrated.sim.save_snapshot());
        assert!(LEGACY_WALLS
            .iter()
            .all(|&(x, y)| !snapshot.blocked_tiles[y as usize * 16 + x as usize]));
        assert_eq!(migrated.wall_layout_kind(), 1);
        let mut expected = old.clone();
        expected.content_fingerprint = snapshot.content_fingerprint;
        expected.blocked_tiles[9 * 16 + 15] = false;
        expected.blocked_tiles[10 * 16 + 14] = true;
        set_legacy_walls(&mut expected, false);
        assert_eq!(
            snapshot,
            after_legacy_load_draws(expected),
            "migration preserves unrelated fields and advances RNG for missing instincts"
        );
        assert!(!snapshot.blocked_tiles[9 * 16 + 15]);
        assert!(snapshot.blocked_tiles[10 * 16 + 14]);
        assert_eq!(snapshot.entities, current_world(old.clone()).entities);
        assert_eq!(snapshot.funds, old.funds);
        assert_eq!(snapshot.tick, old.tick);
        assert_eq!(snapshot.rng, after_legacy_load_draws(old.clone()).rng);
        let tub = snapshot
            .entities
            .iter()
            .find(|entity| entity.smart_object.as_deref() == Some("bathtub"))
            .unwrap()
            .index;
        let render = migrated.sim.render_buffer();
        let row = render.ids.iter().position(|&id| id == tub).unwrap();
        assert_eq!(render.sprites[row], 1123);
        assert_eq!(render.footprint_widths[row], 1);
        assert_eq!(render.footprint_depths[row], 2);
        assert_eq!(&render.positions[row * 2..row * 2 + 2], &[14.0, 9.5]);
        let resaved = migrated.save_bytes();
        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&resaved));
        assert_eq!(resumed.save_bytes(), resaved);
        for _ in 0..300 {
            migrated.tick();
            resumed.tick();
            assert_eq!(resumed.world_hash(), migrated.world_hash());
        }
    }

    #[test]
    fn actual_prior_browser_save_survives_the_bathtub_rotation() {
        // Captured from our own local PR83 build at Day 1, 02:14. This is
        // real old-runtime output, separate from the constructed fixtures.
        let hex: String = include_str!("../tests/fixtures/pre-bathtub-rotation.hex")
            .split_whitespace()
            .collect();
        let bytes: Vec<u8> = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(bytes.len(), 2580);
        let mut expected: terri_core::SaveSnapshotV1 =
            decode_save_payload(&bytes[SAVE_HEADER_BYTES..]).unwrap();
        assert_eq!(expected.content_fingerprint, 0xa020_602a_6acd_3a90);
        let original_grid = expected.blocked_tiles.clone();
        assert!(LEGACY_WALLS
            .iter()
            .all(|&(x, y)| original_grid[y as usize * 16 + x as usize]));
        let mut migrated = SimHandle::from_lot();
        let destination_fingerprint = migrated.sim.save_snapshot().content_fingerprint;
        assert!(migrated.load_bytes(&bytes));
        expected.content_fingerprint = destination_fingerprint;
        expected.blocked_tiles[9 * 16 + 15] = false;
        expected.blocked_tiles[10 * 16 + 14] = true;
        set_legacy_walls(&mut expected, false);
        assert_eq!(
            original_grid
                .iter()
                .zip(&expected.blocked_tiles)
                .filter(|(a, b)| a != b)
                .count(),
            30
        );
        assert_eq!(
            house_part(migrated.sim.save_snapshot()),
            after_legacy_load_draws(expected)
        );
        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&migrated.save_bytes()));
        for _ in 0..300 {
            migrated.tick();
            resumed.tick();
            assert_eq!(migrated.world_hash(), resumed.world_hash());
        }
    }

    #[test]
    fn actual_pre_builder_saves_keep_work_and_return_crossing_state() {
        for (tick, hex) in [
            (600, include_str!("../tests/fixtures/pre-builder-600.hex")),
            (908, include_str!("../tests/fixtures/pre-builder-908.hex")),
        ] {
            let hex: String = hex.split_whitespace().collect();
            let bytes: Vec<u8> = hex
                .as_bytes()
                .chunks_exact(2)
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect();
            let old = decode_save_payload(&bytes[SAVE_HEADER_BYTES..]).unwrap();
            assert_eq!(old.tick, tick);
            assert_eq!(old.content_fingerprint, 0xfdf5_87d9_437f_bfd0);
            if tick == 600 {
                assert!(old.entities.iter().any(|e| e.at_work_ticks.is_some()));
            } else {
                assert!(old.entities.iter().any(|e| e.commuting && e.path.is_some()));
            }
            let mut migrated = SimHandle::from_lot();
            assert!(migrated.load_bytes(&bytes));
            let current = house_part(migrated.sim.save_snapshot());
            assert_eq!(current.entities, current_world(old.clone()).entities);
            let mut expected = old.clone();
            set_legacy_walls(&mut expected, false);
            assert_eq!(current.blocked_tiles, expected.blocked_tiles);
            assert_eq!(current.funds, old.funds);
            assert_eq!(migrated.sim.save_snapshot_v3().object_facings.len(), 34);
            let mut resumed = SimHandle::from_lot();
            assert!(resumed.load_bytes(&migrated.save_bytes()));
            for _ in 0..320 {
                migrated.tick();
                resumed.tick();
                assert_eq!(resumed.world_hash(), migrated.world_hash());
            }
        }
    }

    /// A checked-in fixture's bytes.
    fn fixture_bytes(hex: &str) -> Vec<u8> {
        let hex: String = hex.split_whitespace().collect();
        hex.as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    /// The household's worker as the world holds it: where it stands, whether
    /// it is at work and whether it is commuting, with the household's Funds.
    fn worker_state(handle: &mut SimHandle) -> ((f32, f32), bool, bool, i64) {
        let world = handle.sim.world_mut();
        world.register_component::<terri_core::AtWork>();
        world.register_component::<terri_core::Commuting>();
        let mut query = world
            .try_query::<(
                &terri_core::Career,
                &Position,
                Option<&terri_core::AtWork>,
                Option<&terri_core::Commuting>,
            )>()
            .expect("the worker's components are registered");
        let (_, position, at_work, commuting) = query
            .iter(world)
            .next()
            .expect("the household has a worker");
        (
            (position.x, position.y),
            at_work.is_some(),
            commuting.is_some(),
            world.resource::<terri_core::Funds>().dollars(),
        )
    }

    /// Ticks until the worker's state passes `done`, and returns it.
    fn tick_until(
        handle: &mut SimHandle,
        done: impl Fn(&((f32, f32), bool, bool, i64)) -> bool,
    ) -> ((f32, f32), bool, bool, i64) {
        for _ in 0..3_000 {
            handle.tick();
            let state = worker_state(handle);
            if done(&state) {
                return state;
            }
        }
        panic!("the worker never got there");
    }

    /// Published shift stages retain attendance and settle once. Current
    /// departures use a reachable plot boundary, without a designated door.
    #[test]
    fn real_saved_shifts_settle_once_and_future_departures_use_current_boundaries() {
        let main: terri_core::SaveSnapshotV3 = postcard::from_bytes(
            &fixture_bytes(include_str!("../tests/fixtures/main-commuting-366.hex"))
                [SAVE_HEADER_BYTES..],
        )
        .unwrap();
        let walking_to = main
            .world
            .entities
            .iter()
            .find(|entity| entity.commuting)
            .and_then(|entity| entity.path.as_ref())
            .and_then(|path| path.steps.last().copied());
        assert_eq!(walking_to, Some((15, 2)), "saved walking out to the door");

        for (name, hex, starts_outbound) in [
            (
                "at work",
                include_str!("../tests/fixtures/pre-builder-600.hex"),
                false,
            ),
            (
                "walking home",
                include_str!("../tests/fixtures/pre-builder-908.hex"),
                false,
            ),
            (
                "walking out",
                include_str!("../tests/fixtures/main-commuting-366.hex"),
                true,
            ),
        ] {
            let mut handle = SimHandle::from_lot();
            assert!(handle.load_bytes(&fixture_bytes(hex)), "{name}");
            // The test watches the one saved worker: the careers' search
            // (issue 249) would otherwise hire a housemate on the first
            // weekday morning and `worker_state` could find them first.
            let people: Vec<u32> = handle
                .sim
                .world()
                .try_query::<(terri_core::Entity, &terri_core::Agent, &terri_core::SimId)>()
                .expect("registered")
                .iter(handle.sim.world())
                .map(|(person, _, _)| person.index_u32())
                .collect();
            assert!(handle.set_career_change_autonomy(false));
            for person in people {
                assert!(handle.set_job_search(person, false));
            }
            handle.flush_commands();
            let attendance = handle.sim.save_snapshot_v17().attendance;
            let shift = attendance.shifts.first().cloned();
            let funds = handle.sim.world().resource::<terri_core::Funds>().0;
            let mut worked_ticks = shift.as_ref().map_or(0, |s| s.worked_ticks);
            let mut reached_home = false;
            for _ in 0..3_000 {
                let before = worker_state(&mut handle);
                let now = handle.sim.world().resource::<terri_core::SimClock>().tick;
                if before.1 && shift.as_ref().is_some_and(|s| now < s.end_tick) {
                    worked_ticks += 1;
                }
                handle.tick();
                let after = worker_state(&mut handle);
                if starts_outbound && !before.1 && after.1 {
                    let (x, y) = after.0;
                    assert!(
                        x == 0.0
                            || y == 0.0
                            || x == (handle.lot_width() - 1) as f32
                            || y == (handle.lot_height() - 1) as f32,
                        "{name}: departure reaches a current boundary"
                    );
                }
                if !after.1 && !after.2 {
                    reached_home = true;
                    break;
                }
            }
            assert!(reached_home, "{name}: the worker returns home");
            let owed = shift.as_ref().map_or(0, |s| {
                (i128::from(s.pay_cents) * i128::from(worked_ticks)
                    / i128::from(s.end_tick - s.start_tick)) as i64
            });
            let (at, ..) = worker_state(&mut handle);
            let paid = handle.sim.world().resource::<terri_core::Funds>().0;
            assert!(
                handle
                    .sim
                    .world()
                    .resource::<TileGrid>()
                    .is_walkable(at.0 as i32, at.1 as i32),
                "{name}: returned to usable ground"
            );
            assert_eq!(
                paid,
                funds + owed,
                "{name}: paid once for the measured attendance"
            );
            let outcomes = handle.sim.save_snapshot_v17().attendance.outcomes;
            if let Some(shift) = shift {
                assert_eq!(outcomes.len(), attendance.outcomes.len() + 1);
                let outcome = outcomes.last().unwrap();
                assert_eq!(outcome.worked_minutes, worked_ticks as f32);
                assert_eq!(outcome.pay_cents, owed);
                assert_eq!(
                    (outcome.start_tick, outcome.end_tick),
                    (shift.start_tick, shift.end_tick)
                );
            } else {
                assert_eq!(
                    outcomes, attendance.outcomes,
                    "{name}: no second settlement"
                );
            }
            let (at, ..) = tick_until(&mut handle, |state| state.1);
            assert!(
                at.0 == 0.0
                    || at.1 == 0.0
                    || at.0 == (handle.lot_width() - 1) as f32
                    || at.1 == (handle.lot_height() - 1) as f32,
                "{name}: next departure reaches a current boundary"
            );
        }
    }

    #[test]
    fn shyness_save_tail_preserves_values_and_accepts_the_previous_v5_shape() {
        let mut handle = SimHandle::from_lot();
        let entity = {
            let world = handle.sim.world_mut();
            let mut people = world.query::<(terri_core::Entity, &terri_core::Agent)>();
            people
                .iter(world)
                .map(|(entity, _)| entity)
                .min_by_key(|e| e.index())
                .unwrap()
        };
        let initial = handle.shyness_of(entity.index_u32());
        assert!((1..=100).contains(&initial));
        assert_eq!(handle.shyness_of(u32::MAX), 0);
        handle
            .sim
            .world_mut()
            .entity_mut(entity)
            .insert(terri_core::Shyness::new(100).unwrap());
        let bytes = handle.save_bytes();
        let hash = handle.world_hash();
        assert!(handle.load_bytes(&bytes));
        assert_eq!(handle.shyness_of(entity.index_u32()), 100);
        assert_eq!(handle.world_hash(), hash);
        let mut snapshot = published_household().sim.save_snapshot_v5();
        snapshot.shyness = handle.sim.save_snapshot_v5().shyness;
        assert!(!snapshot.shyness.is_empty());
        let shyness_tail_fixture = super::save_v3_tests::v5_bytes(&snapshot);
        let shyness_suffix = super::save_v3_tests::v5_appended_lengths(&snapshot)[11..]
            .iter()
            .sum::<usize>();
        snapshot.shyness.clear();
        let mut previous = postcard::to_allocvec(&snapshot).unwrap();
        let suffix = super::save_v3_tests::v5_appended_lengths(&snapshot)[10..]
            .iter()
            .sum::<usize>();
        previous.truncate(previous.len() - suffix);
        let old = decode_v5(&previous).unwrap();
        assert!(old.shyness.is_empty());
        let mut previous_bytes =
            super::save_v3_tests::v5_bytes(&snapshot)[..SAVE_HEADER_BYTES].to_vec();
        previous_bytes.extend(previous);
        assert!(handle.load_bytes(&previous_bytes));
        assert_eq!(handle.shyness_of(entity.index_u32()), initial);
        let before = handle.world_hash();
        assert_eq!(&shyness_tail_fixture[8..10], &[5, 0]);
        assert!(!handle
            .load_bytes(&shyness_tail_fixture[..shyness_tail_fixture.len() - shyness_suffix - 1]));
        assert_eq!(handle.world_hash(), before);
        snapshot.shyness = vec![(0, 101)];
        let mut invalid = super::save_v3_tests::v5_bytes(&snapshot)[..SAVE_HEADER_BYTES].to_vec();
        invalid.extend(postcard::to_allocvec(&snapshot).unwrap());
        assert!(!handle.load_bytes(&invalid));
        assert_eq!(handle.world_hash(), before);
    }

    /// [OS-migrate], with real bytes: a Save V5 written by the build before the
    /// yard, with a wall the player built, grows into the yard on Load. The
    /// house is kept exactly as saved, the content's walls outside it follow
    /// the saved ones, and the grown game resaves and replays alike. See
    /// tests/fixtures/README.md.
    #[test]
    fn an_actual_save_from_before_the_yard_grows_into_it() {
        let hex: String = include_str!("../tests/fixtures/pre-yard-600.hex")
            .split_whitespace()
            .collect();
        let bytes: Vec<u8> = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(&bytes[SAVE_MAGIC.len()..SAVE_HEADER_BYTES], &[5, 0]);
        // Written before the floors list was appended ([FL-save]), so it
        // decodes through the loader's own pad rather than bare postcard.
        let old = decode_v5(&bytes[SAVE_HEADER_BYTES..]).expect("a real save still decodes");
        assert!(old.floors.tiles().is_empty(), "nobody had painted a floor");
        assert_eq!(old.world.tick, 600);
        assert_eq!((old.world.grid_width, old.world.grid_height), (16, 12));
        let player_wall = terri_core::layout::WallEdge {
            axis: terri_core::layout::EdgeAxis::Horizontal,
            x: 9,
            y: 5,
            doorway: false,
        };
        assert!(matches!(
            &old.layout,
            terri_core::layout::SavedLayout::EdgeWallsV1 { edges }
                if edges.len() == 34 + 1 && edges.contains(&player_wall)
        ));

        let mut loaded = SimHandle::from_lot();
        assert!(
            loaded.load_bytes(&bytes),
            "a save from before the yard must load"
        );
        let current = loaded.sim.save_snapshot_v5();
        let mut expected = after_legacy_load_draws(old.world.clone());
        expected.content_fingerprint = Sim::new_from_shipped_lot()
            .save_snapshot()
            .content_fingerprint;
        for person in &mut expected.entities {
            if let Some(chain) = &mut person.chain {
                if chain.chain == "cook_dinner" && chain.step == 3 {
                    chain.step = 5;
                }
            }
        }
        assert_eq!(house_part(current.world.clone()), expected);
        assert_eq!(current.layout, grown_layout(&old.layout));
        assert_eq!(current.object_facings, old.object_facings);
        assert_eq!(current.retired_indices, old.retired_indices);
        assert_eq!(current.object_colourways, old.object_colourways);

        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&loaded.save_bytes()));
        assert_eq!(resumed.save_bytes(), loaded.save_bytes());
        for _ in 0..300 {
            loaded.tick();
            resumed.tick();
            assert_eq!(resumed.world_hash(), loaded.world_hash());
        }
    }

    /// [TL-old-saves], with real bytes. Both files were written by the last
    /// public build before the trait library (main at 097a849), by advancing
    /// a fresh `SimHandle::from_lot()` and calling `save_bytes()`. See
    /// tests/fixtures/README.md.
    ///
    /// The promise has two halves and the test holds both: the save LOADS,
    /// and it loads AS IT WAS SAVED - one trait per person, with the level or
    /// severity it had, and no library trait granted behind the player's back.
    #[test]
    fn actual_pre_trait_library_saves_load_with_exactly_their_saved_traits() {
        for (tick, hex) in [
            (
                600,
                include_str!("../tests/fixtures/pre-trait-library-600.hex"),
            ),
            (
                2400,
                include_str!("../tests/fixtures/pre-trait-library-2400.hex"),
            ),
        ] {
            let hex: String = hex.split_whitespace().collect();
            let bytes: Vec<u8> = hex
                .as_bytes()
                .chunks_exact(2)
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect();
            assert_eq!(&bytes[SAVE_MAGIC.len()..SAVE_HEADER_BYTES], &[3, 0]);
            let old: terri_core::SaveSnapshotV3 =
                postcard::from_bytes(&bytes[SAVE_HEADER_BYTES..]).unwrap();
            assert_eq!(old.world.tick, tick);
            assert_eq!(
                old.world.content_fingerprint, 0x4dab_6950_757c_1f15,
                "the fixture must carry the previous public digest, or it proves nothing"
            );
            let saved_traits: Vec<_> = old
                .world
                .entities
                .iter()
                .filter_map(|entity| entity.traits.clone())
                .collect();
            assert_eq!(saved_traits.len(), 3, "three people");
            assert!(saved_traits.iter().all(|worn| worn.len() == 1));

            let mut loaded = SimHandle::from_lot();
            assert!(
                loaded.load_bytes(&bytes),
                "a save from the previous public build must load"
            );
            let mut current = loaded.sim.save_snapshot_v3();
            current.world = house_part(current.world);
            assert_eq!(
                current.world.entities,
                current_world(old.world.clone()).entities
            );
            assert_eq!(current.world.funds, old.world.funds);
            assert_eq!(current.world.blocked_tiles, old.world.blocked_tiles);
            assert_eq!(current.layout, grown_layout(&old.layout));
            assert_eq!(current.object_facings, old.object_facings);
            let mut expected = old.world.clone();
            expected.content_fingerprint = current.world.content_fingerprint;
            assert_eq!(
                current.world,
                after_legacy_load_draws(expected),
                "only the digest, missing instincts and retired table references may differ"
            );
            assert_ne!(
                current.world.content_fingerprint,
                old.world.content_fingerprint
            );

            let mut resumed = SimHandle::from_lot();
            assert!(resumed.load_bytes(&loaded.save_bytes()));
            for _ in 0..320 {
                loaded.tick();
                resumed.tick();
                assert_eq!(resumed.world_hash(), loaded.world_hash());
            }
            let after: Vec<usize> = loaded
                .sim
                .save_snapshot()
                .entities
                .iter()
                .filter_map(|entity| entity.traits.as_ref().map(Vec::len))
                .collect();
            assert_eq!(after, [1, 1, 1], "play grants nothing either");
        }
    }

    /// The new game is where the library shows: a fresh household wears what
    /// household.toml authors, and the boundary's three startup reads agree
    /// on how many traits there are.
    #[test]
    fn a_new_household_wears_the_library_and_the_trait_reads_align() {
        let handle = SimHandle::from_lot();
        let labels = handle.trait_labels();
        let kinds = handle.trait_kinds();
        let descriptions = handle.trait_descriptions();
        assert_eq!(labels.len(), 15);
        assert_eq!(kinds.len(), labels.len());
        assert_eq!(descriptions.len(), labels.len());
        assert_eq!(labels[0], "Television devotee");
        assert_eq!(descriptions[0], "Loves watching television.");
        assert_eq!(labels[14], "Cooped up");
        assert_eq!(
            descriptions[14],
            "Less activity satisfaction; exercise helps; starts 3 points lower."
        );

        let worn: Vec<usize> = handle
            .sim
            .save_snapshot()
            .entities
            .iter()
            .filter_map(|entity| entity.traits.as_ref().map(Vec::len))
            .collect();
        assert_eq!(worn, [3, 4, 4]);
    }

    #[test]
    fn actual_previous_main_schema2_save_gains_explicit_outer_walls_and_current_doors() {
        // Captured from c0eca30's checked-in browser module. The JS and WASM
        // SHA-256 values were d2e855c70ad938dab7bd44646b4883366f1c6db762eaec900304f5e3946482c5
        // and eaf35f7b68825a303ccd6c96fc5d3e4b5d40c057cc46846376f29535541ac99f.
        let hex: String = include_str!("../tests/fixtures/pre-front-door-schema2.hex")
            .split_whitespace()
            .collect();
        let bytes: Vec<u8> = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(bytes.len(), 2679);
        assert_eq!(&bytes[..SAVE_MAGIC.len()], &SAVE_MAGIC);
        assert_eq!(&bytes[SAVE_MAGIC.len()..SAVE_HEADER_BYTES], &[2, 0]);

        let prior: terri_core::SaveSnapshotV2 =
            postcard::from_bytes(&bytes[SAVE_HEADER_BYTES..]).unwrap();
        assert_eq!(prior.world.content_fingerprint, 0xbcdd_476e_1e23_8ab0);
        assert!(matches!(
            &prior.layout,
            terri_core::layout::SavedLayout::EdgeWallsV1 { edges } if edges.len() == 34
        ));

        // Every authored doorway has the same current presentation.
        let mut migrated = SimHandle::from_lot();
        assert_eq!(migrated.portal_count(), 6);
        assert!(migrated.load_bytes(&bytes));
        assert_eq!(migrated.portal_count(), 6);

        // Preserve the authored walls and materialize the historical perimeter.
        let current = migrated.sim.save_snapshot_v2();
        let mut expected_world = prior.world;
        expected_world.content_fingerprint = Sim::new_from_shipped_lot()
            .save_snapshot()
            .content_fingerprint;
        assert_eq!(
            house_part(current.world.clone()),
            after_legacy_load_draws(expected_world)
        );
        assert_eq!(current.layout, grown_layout(&prior.layout));
        assert_eq!(migrated.wall_layout_kind(), 1);
        assert_eq!(migrated.wall_edges().len(), (34 + 28 + 28) * 4);

        let resaved = migrated.save_bytes();
        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&resaved));
        assert_eq!(resumed.portal_count(), 6);
        assert_eq!(resumed.sim.save_snapshot_v2(), current);
    }

    #[test]
    fn schema8_envelope_remains_readable_after_social_persistence() {
        let source = SimHandle::from_lot();
        let mut bytes = SAVE_MAGIC.to_vec();
        bytes.extend_from_slice(&8u16.to_le_bytes());
        bytes.extend(postcard::to_allocvec(&source.sim.save_snapshot_v6()).unwrap());
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&bytes));
        assert_eq!(
            restored.sim.save_snapshot_v6(),
            source.sim.save_snapshot_v6()
        );
    }

    #[test]
    fn save_bytes_round_trip_and_continue_the_running_sim() {
        let mut uninterrupted = SimHandle::from_lot();
        for _ in 0..173 {
            uninterrupted.tick();
        }

        let bytes = uninterrupted.save_bytes();
        assert_eq!(
            decode_current(&bytes),
            uninterrupted.sim.save_snapshot_v42()
        );
        assert_eq!(&bytes[..SAVE_MAGIC.len()], &SAVE_MAGIC);
        assert_eq!(
            u16::from_le_bytes([bytes[SAVE_MAGIC.len()], bytes[SAVE_MAGIC.len() + 1]]),
            SAVE_SCHEMA_VERSION,
            "the public writer must emit the complete current envelope"
        );

        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&bytes));
        assert_eq!(
            resumed.sim.save_snapshot_v33(),
            uninterrupted.sim.save_snapshot_v33()
        );
        for tick_after_load in 1..=300 {
            uninterrupted.tick();
            resumed.tick();
            assert_eq!(
                resumed.world_hash(),
                uninterrupted.world_hash(),
                "WASM handles diverged {tick_after_load} ticks after load"
            );
        }
        assert_eq!(
            resumed.sim.save_snapshot_v33(),
            uninterrupted.sim.save_snapshot_v33()
        );
    }

    #[test]
    fn v2_public_loader_preserves_custom_edges_and_materializes_only_the_historical_shell() {
        use terri_core::layout::{EdgeAxis, SavedLayout, WallEdge};
        for edges in [
            vec![
                WallEdge {
                    axis: EdgeAxis::Vertical,
                    x: 2,
                    y: 1,
                    doorway: false,
                },
                WallEdge {
                    axis: EdgeAxis::Horizontal,
                    x: 3,
                    y: 2,
                    doorway: true,
                },
            ],
            Vec::new(),
        ] {
            let mut source = published_empty(5, 4);
            source.spawn_agent(0.0, 0.0, 75.0);
            let mut snapshot = source.sim.save_snapshot_v2();
            snapshot.layout = SavedLayout::EdgeWallsV1 {
                edges: edges.clone(),
            };
            source.sim.load_snapshot_v2(snapshot.clone()).unwrap();
            let bytes = save_v3_tests::v2_bytes(&snapshot);
            assert_eq!(&bytes[8..10], &[2, 0]);
            let mut restored = SimHandle::from_lot();
            assert_eq!(restored.wall_edges().len(), (34 + 28 + 28) * 4);
            assert!(restored.load_bytes(&bytes));
            assert_eq!((restored.lot_width(), restored.lot_height()), (5, 4));
            assert_eq!(restored.wall_layout_kind(), 1);
            assert!(restored.wall_tiles().is_empty());
            let adopted = restored.sim.save_snapshot_v2();
            super::current_test_snapshot::assert_materialized_shell(
                &adopted.layout,
                &snapshot.layout,
                5,
                4,
            );
            let mut expected = snapshot;
            expected.world = after_legacy_load_draws(expected.world);
            expected.layout = adopted.layout;
            assert_eq!(restored.sim.save_snapshot_v2(), expected);
            assert_eq!(
                restored.sim.save_snapshot_v5(),
                current_v5(source.sim.save_snapshot_v5())
            );
            let grid = restored.sim.world().resource::<TileGrid>();
            assert_eq!(grid.can_cross((1, 1), (2, 1)), edges.is_empty());
            assert_eq!(grid.can_cross((2, 1), (1, 1)), edges.is_empty());
            assert!(grid.can_cross((3, 1), (3, 2)));
        }
    }

    #[test]
    fn v2_never_pads_a_truncated_payload_or_accepts_trailing_bytes_or_a_v1_body() {
        let source = published_empty(4, 4);
        let valid = save_v3_tests::v2_bytes(&source.sim.save_snapshot_v2());
        let mut positive = SimHandle::from_lot();
        assert!(
            positive.load_bytes(&valid),
            "complete historical V2 base loads"
        );
        assert_eq!(&valid[8..10], &[2, 0]);
        // LegacyCells is tag 1 followed by its empty vector. Removing the
        // final zero would become valid again if the V1 tail repair leaked in.
        assert_eq!(&valid[valid.len() - 2..], &[1, 0]);
        let mut mislabeled_v1 = encode_save(&source.sim.save_snapshot());
        mislabeled_v1[8] = 2;
        let mut trailing = valid.clone();
        trailing.push(0);
        let mut future = valid.clone();
        future[8..10].copy_from_slice(&4u16.to_le_bytes());
        let mut cases = vec![mislabeled_v1, trailing, future];
        for cut in SAVE_HEADER_BYTES..valid.len() {
            cases.push(valid[..cut].to_vec());
        }
        for invalid in cases {
            let mut live = SimHandle::from_lot();
            let before = live.save_bytes();
            assert!(
                !live.load_bytes(&invalid),
                "accepted a malformed V2 payload of {} bytes",
                invalid.len()
            );
            assert_eq!(
                live.save_bytes(),
                before,
                "rejection changed world or architecture"
            );
        }
    }

    #[test]
    fn custom_v1_collision_becomes_editable_edges_and_resaves_in_current_format() {
        let mut old = legacy_cell_handle().sim.save_snapshot();
        // An extra blocked tile makes this a custom world, not the reviewed
        // shipped shape eligible for the edge migration.
        assert!(!old.blocked_tiles[16]);
        old.blocked_tiles[16] = true;
        let mut loaded = SimHandle::from_lot();
        assert!(loaded.load_bytes(&encode_save(&old)));
        let mut expected = after_legacy_load_draws(old);
        // Static cell bodies become their editable perimeter. Object occupancy
        // and every other saved field remain unchanged in this coherent fixture.
        set_legacy_walls(&mut expected, false);
        expected.blocked_tiles[16] = false;
        assert_eq!(loaded.sim.save_snapshot(), expected);
        assert_eq!(loaded.wall_layout_kind(), 1);
        assert!(loaded.wall_tiles().is_empty());
        let edges = loaded.wall_edges();
        for edge in [[0, 0, 1, 0], [0, 1, 1, 0], [1, 0, 1, 0], [1, 0, 2, 0]] {
            assert!(
                edges.chunks_exact(4).any(|row| row == edge),
                "missing custom cell perimeter {edge:?}"
            );
        }
        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&loaded.save_bytes()));
        assert_eq!(resumed.wall_edges(), edges);
        assert_eq!(resumed.save_bytes(), loaded.save_bytes());
        resumed.sim.begin_build().unwrap();
        assert_eq!(resumed.wall_edit_preview(0.0, 1.0, 1.0, 0.0), 0);
        assert!(resumed.set_wall_edge(0.0, 1.0, 1.0, 0.0));
        resumed.flush_commands();
        assert_eq!(resumed.last_wall_edit_result(), [0, 1, 1, 0, 0]);
        confirm_test_build(&mut resumed);
        assert!(!resumed
            .wall_edges()
            .chunks_exact(4)
            .any(|row| row == [0, 1, 1, 0]));
    }

    #[test]
    fn a_legacy_fingerprint_crosses_the_public_byte_loader_and_migrates_names() {
        let source = legacy_cell_handle();
        let current_fingerprint = SimHandle::new(1, 1).sim.save_snapshot().content_fingerprint;
        let mut snapshot = source.sim.save_snapshot();
        before_the_yard(&mut snapshot);
        snapshot.content_fingerprint = 0x2eb2_02fa_e70e_4939;
        set_legacy_walls(&mut snapshot, true);
        // The historical fingerprint belongs to the old 2x1 bathtub grid.
        snapshot.blocked_tiles[9 * 16 + 15] = true;
        snapshot.blocked_tiles[10 * 16 + 14] = false;
        for entity in snapshot.entities.iter_mut().filter(|entity| entity.agent) {
            let legacy_name = match entity.sim_id {
                Some(0) => "Terri",
                Some(1) => "Doug",
                Some(2) => "Nadia",
                other => panic!("unexpected shipped SimId {other:?}"),
            };
            entity.sim_name = Some(legacy_name.to_string());
        }

        // This crosses the public byte boundary, including the TERRISAV
        // header and postcard decoder. The fingerprint is the exact value
        // emitted by public revision 72d67c5 under the retired full-pack
        // algorithm rather than a value computed by the new code. The bytes
        // are encoded here, not copied from a player's slot; the separately
        // pinned Save V1 prefix and append-only suffix,
        // and unchanged postcard/serde lock versions are the evidence that the
        // historical encoder has the same wire shape. Keep that proof boundary
        // explicit instead of calling this a captured deployed save.
        let bytes = encode_save(&snapshot);
        let mut resumed = SimHandle::from_lot();
        assert!(resumed.load_bytes(&bytes));

        let mut names: Vec<_> = {
            let world = resumed.sim.world();
            let mut query = world
                .try_query::<(&SimId, &SimName)>()
                .expect("household identity components are registered");
            query
                .iter(world)
                .map(|(id, name)| (id.0, name.0.clone()))
                .collect()
        };
        names.sort_unstable_by_key(|(id, _)| *id);
        assert_eq!(
            names,
            vec![
                (0, "Tim".to_string()),
                (1, "Bill".to_string()),
                (2, "Casey".to_string()),
            ]
        );
        assert_eq!(
            resumed.sim.save_snapshot().content_fingerprint,
            current_fingerprint,
            "the next save must leave the legacy algorithm behind"
        );
    }

    #[test]
    fn the_prior_structural_fingerprint_crosses_the_public_byte_loader_without_renaming() {
        let source = legacy_cell_handle();
        let current_fingerprint = SimHandle::new(1, 1).sim.save_snapshot().content_fingerprint;
        let mut snapshot = source.sim.save_snapshot();
        before_the_yard(&mut snapshot);
        snapshot.content_fingerprint = 0x26d5_982c_9af8_3de8;
        set_legacy_walls(&mut snapshot, true);
        snapshot.blocked_tiles[9 * 16 + 15] = true;
        snapshot.blocked_tiles[10 * 16 + 14] = false;
        snapshot
            .entities
            .iter_mut()
            .find(|entity| entity.sim_id == Some(0))
            .expect("the shipped household has SimId 0")
            .sim_name = Some("Terri".to_string());

        let bytes = encode_save(&snapshot);
        let mut resumed = SimHandle::from_lot();
        assert!(
            resumed.load_bytes(&bytes),
            "the exact pre-aquarium structural fingerprint must cross the public byte loader"
        );

        let mut expected = snapshot;
        expected.content_fingerprint = current_fingerprint;
        expected.blocked_tiles[9 * 16 + 15] = false;
        expected.blocked_tiles[10 * 16 + 14] = true;
        set_legacy_walls(&mut expected, false);
        assert_eq!(
            house_part(resumed.sim.save_snapshot()),
            after_legacy_load_draws(expected),
            "the bridge must preserve household state and queues while rotating the bathtub, opening old wall cells and updating the digest"
        );
    }

    #[test]
    fn bad_save_bytes_are_rejected_without_mutating_the_running_handle() {
        let valid = SimHandle::from_lot().save_bytes();
        let mut bad_magic = valid.clone();
        bad_magic[0] ^= 1;
        let mut bad_version = valid.clone();
        bad_version[SAVE_MAGIC.len()..SAVE_HEADER_BYTES]
            .copy_from_slice(&(SAVE_SCHEMA_VERSION + 1).to_le_bytes());
        let mut truncated = valid.clone();
        truncated.truncate(truncated.len() / 2);
        let mut trailing = valid.clone();
        trailing.push(0);
        let mut corrupt = Vec::from(SAVE_MAGIC);
        corrupt.extend_from_slice(&SAVE_SCHEMA_VERSION.to_le_bytes());
        corrupt.extend([0xff; 16]);
        let oversized = vec![0; MAX_SAVE_BYTES + 1];

        for invalid in [
            Vec::new(),
            vec![0],
            bad_magic,
            bad_version,
            truncated,
            trailing,
            corrupt,
            oversized,
        ] {
            let mut live = SimHandle::from_lot();
            for _ in 0..31 {
                live.tick();
            }
            let before = live.sim.save_snapshot();
            assert!(!live.load_bytes(&invalid));
            assert_eq!(
                live.sim.save_snapshot(),
                before,
                "rejected bytes changed the running game"
            );
        }
    }

    #[test]
    fn an_incompatible_content_fingerprint_is_rejected_at_the_wasm_boundary() {
        let source = SimHandle::from_lot();
        let mut snapshot = source.sim.save_snapshot();
        snapshot.content_fingerprint ^= 1;
        let payload = postcard::to_allocvec(&snapshot).expect("snapshot serialises");
        let mut incompatible = Vec::from(SAVE_MAGIC);
        incompatible.extend_from_slice(&1u16.to_le_bytes());
        incompatible.extend(payload);

        let mut live = SimHandle::from_lot();
        let before = live.sim.save_snapshot();
        assert!(!live.load_bytes(&incompatible));
        assert_eq!(live.sim.save_snapshot(), before);
    }

    /// The two clamp tests below assert an **end-to-end property** - a
    /// level arriving from JavaScript is stored in range - which is now
    /// enforced twice over: by `sanitize_hunger` here and by
    /// `Needs::set`'s own clamp in terri-core. Deleting either one alone
    /// therefore leaves them green.
    ///
    /// That is stated rather than hidden, because a test that cannot
    /// detect the mechanism it appears to name is the failure mode
    /// docs/testing-protocol.md exists to prevent. They are kept because
    /// the property is worth pinning and because defence in depth at a
    /// trust boundary is deliberate, not because they still isolate
    /// `sanitize_hunger`. The half of that function nothing else covers
    /// is NaN, and `spawn_agent_replaces_non_finite_hunger_with_a_finite_level`
    /// is the test that isolates it.
    #[test]
    fn spawn_agent_clamps_hunger_up_to_the_need_floor() {
        let mut handle = SimHandle::new(8, 8);
        handle.spawn_agent(1.0, 1.0, -50.0);
        assert_eq!(stored_hungers(&handle), vec![NEED_MIN]);
    }

    #[test]
    fn spawn_agent_clamps_hunger_down_to_the_need_ceiling() {
        let mut handle = SimHandle::new(8, 8);
        handle.spawn_agent(1.0, 1.0, 1_000.0);
        assert_eq!(stored_hungers(&handle), vec![NEED_MAX]);
    }

    #[test]
    fn spawn_agent_leaves_an_in_range_hunger_untouched() {
        // The other clamp tests would all pass if the sanitiser returned a
        // constant. This is what stops that.
        let mut handle = SimHandle::new(8, 8);
        handle.spawn_agent(1.0, 1.0, 37.5);
        assert_eq!(stored_hungers(&handle), vec![37.5]);
    }

    #[test]
    fn spawn_agent_replaces_non_finite_hunger_with_a_finite_level() {
        // f32::clamp PROPAGATES NaN rather than replacing it, so the
        // clamp alone does not cover this case and a test that only
        // asserted "in range" would pass on NaN as well: every comparison
        // against NaN is false, including the range assertions a careless
        // test would write. Assert finiteness explicitly.
        //
        // The NaN case is what still isolates `sanitize_hunger`, and it
        // is the only one that does. `Needs::set` clamps, so it handles
        // the two infinities on its own; it propagates NaN, so this
        // branch here is the only thing between a JS `NaN` and an agent
        // that never chooses to do anything again.
        for poison in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut handle = SimHandle::new(8, 8);
            handle.spawn_agent(1.0, 1.0, poison);
            let stored = stored_hungers(&handle);
            assert_eq!(stored.len(), 1, "the agent must have been spawned");
            assert!(
                stored[0].is_finite(),
                "spawn_agent({poison}) stored a non-finite hunger: {}; a NaN \
                 need loses every comparison, so the agent would never \
                 choose to do anything again, with no panic and no log",
                stored[0]
            );
            assert!(
                (NEED_MIN..=NEED_MAX).contains(&stored[0]),
                "spawn_agent({poison}) stored {} outside {NEED_MIN}..={NEED_MAX}",
                stored[0]
            );
        }
    }

    #[test]
    fn spawn_agent_replaces_non_finite_coordinates_with_finite_ones() {
        for poison in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut handle = SimHandle::new(8, 8);
            handle.spawn_agent(poison, poison, 50.0);
            let stored = stored_positions(&handle);
            assert_eq!(stored.len(), 1, "the agent must have been spawned");
            assert!(
                stored[0].0.is_finite() && stored[0].1.is_finite(),
                "spawn_agent stored a non-finite position from {poison}: {:?}",
                stored[0]
            );
        }
    }

    #[test]
    fn spawn_object_replaces_non_finite_coordinates_with_finite_ones() {
        for poison in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut handle = SimHandle::new(8, 8);
            assert!(handle.spawn_object(poison, poison, "fridge"));
            let stored = stored_positions(&handle);
            assert_eq!(stored.len(), 1, "the object must have been spawned");
            assert!(
                stored[0].0.is_finite() && stored[0].1.is_finite(),
                "spawn_object stored a non-finite position from {poison}: {:?}",
                stored[0]
            );
        }
    }

    #[test]
    fn spawn_leaves_finite_coordinates_untouched() {
        // Same role as the in-range hunger test: without it, a sanitiser
        // that returned 0.0 unconditionally would satisfy every assertion
        // above.
        let mut handle = SimHandle::new(8, 8);
        assert!(handle.spawn_object(3.5, 6.25, "fridge"));
        assert_eq!(stored_positions(&handle), vec![(3.5, 6.25)]);
    }

    #[test]
    fn spawning_an_unknown_content_id_is_rejected_rather_than_panicking() {
        // The mutation this is written against: resolve the id with
        // `expect` (or `unwrap`) instead of returning `false`. That
        // compiles, ships, and survives `--release` - which is exactly
        // what makes it worse than the [L12] `debug_assert!`, not
        // better. A panic in a `#[wasm_bindgen]` export leaves the
        // module trapped for the life of the page, so a single bad id
        // from JavaScript freezes the game rather than failing one call.
        let mut sim = SimHandle::new(16, 16);
        assert!(sim.spawn_object(4.0, 5.0, "fridge"));
        assert!(!sim.spawn_object(4.0, 6.0, "no_such_object"));
        assert_eq!(sim.entity_count(), 1);

        // `entity_count` reads the render buffer, which only refreshes
        // on a successful spawn, so on its own it cannot tell "nothing
        // was spawned" from "something was spawned and never synced".
        // Reading the ECS directly is what distinguishes them, and the
        // position pins that the entity present is the accepted one.
        assert_eq!(
            stored_positions(&sim),
            vec![(4.0, 5.0)],
            "the rejected spawn must leave nothing behind in the world"
        );

        // A rejection must not poison the handle either: the boundary's
        // job is to fail one call, not to end the session.
        assert!(sim.spawn_object(7.0, 8.0, "fridge"));
        assert_eq!(sim.entity_count(), 2);
    }

    #[test]
    fn a_need_level_from_js_cannot_alias_the_world_hash_no_needs_sentinel() {
        // The finding this whole boundary exists for, in its causal form.
        // `world_hash` encodes "this entity has no `Needs`" as the in-band
        // value -1.0 in every slot, so a component actually holding -1.0
        // hashed exactly like a `Needs`-less entity at the same position.
        // Measured before the fix, back when the component was
        // `Hunger(pub f32)`: both worlds below digested to
        // 0x06ef64bc902dd05f.
        //
        // **What now enforces it has changed, and saying so is the point.**
        // `Needs` holds a private array and every mutator clamps at
        // NEED_MIN = 0.0, so -1.0 is no longer constructible however this
        // crate behaves. `sanitize_hunger` is therefore no longer the
        // mechanism this test isolates; the type is. Kept as a regression
        // pin on `world_hash`'s sentinel encoding, which it does still
        // detect: drop the need levels from the digest and the two worlds
        // below collapse to the same value again.
        //
        // Everything except the need term is held constant, per [L7]:
        // both handles are built by the same constructor, both spawn
        // exactly one entity as their first spawn (so the entity indices
        // match), neither ticks (so the clock term matches), and both sit
        // at the same position. `world_hash` reads only the clock, the
        // entity index, the position and the seven levels, so the levels
        // are the only thing that can move the digest.
        let mut agent_at_sentinel_level = SimHandle::new(8, 8);
        agent_at_sentinel_level.spawn_agent(1.0, 2.0, -1.0);

        let mut entity_with_no_needs = SimHandle::new(8, 8);
        assert!(entity_with_no_needs.spawn_object(1.0, 2.0, "fridge"));

        assert_ne!(
            agent_at_sentinel_level.world_hash(),
            entity_with_no_needs.world_hash(),
            "a need level of -1.0 arriving from JavaScript hashed \
             identically to an entity with no Needs at all; world_hash's \
             in-band sentinel is reachable across the boundary and \
             terri-sim's debug_assert guard is compiled out of the release \
             wasm build that ships"
        );
    }

    // The rest of this module exists because `cargo mutants` reported
    // these four exports as the only survivors in this crate: `tick`
    // replaced with `()`, and each pointer accessor replaced with
    // `Default::default()`, which for a raw pointer is null. Raised in
    // review on #4, where the crate was also added to the CI sweep.
    //
    // A survivor is behaviour nothing constrains, and every one of these
    // is on the path JavaScript drives every frame. The `()` mutant is
    // the one that matters: a boundary tick that does nothing renders a
    // frozen world with no panic, no log, and a green suite.

    /// The clock term, read from the world rather than from the buffer.
    fn clock_tick(handle: &SimHandle) -> u64 {
        handle.sim.world().resource::<SimClock>().tick
    }

    /// The `len` elements an exported pointer addresses.
    ///
    /// Null is checked **before** the read. `from_raw_parts` requires a
    /// non-null aligned pointer even at zero length, and null is exactly
    /// what the mutants these tests kill return, so reading first would
    /// trade a named assertion for undefined behaviour. Every call site
    /// derives `len` from `entity_count`.
    fn addressed<T: Copy>(ptr: *const T, len: usize, what: &str) -> Vec<T> {
        assert!(
            !ptr.is_null(),
            "{what} handed JavaScript a null pointer; the view built on it \
             would read from address zero"
        );
        // SAFETY: non-null is asserted above, `handle` owns the buffer and
        // outlives this call, and `len` is the row count that same buffer
        // was built with.
        unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
    }

    #[test]
    fn from_lot_hands_javascript_the_shipped_objects_without_a_tick_first() {
        // Two mechanisms, and they fail differently.
        //
        // The SPAWN half is `Sim::new_from_lot`, pinned in terri-sim. The
        // half that only exists here is the `sync_render_buffer` call: the
        // render buffer is the only thing JavaScript can see, and without
        // that call `entity_count` reads zero and the first frame draws an
        // empty lot. The page would then look exactly like a lot that
        // failed to load, which is [L17]'s diagnosis cost again.
        //
        // Nothing ticks, so the sync under test is the one `from_lot`
        // does rather than the one `tick` does.
        let handle = SimHandle::from_lot();

        let placed = stored_positions(&handle);
        assert!(
            placed.len() >= 8,
            "[D-6] calls for roughly eight authored objects; got {}",
            placed.len()
        );
        assert_eq!(
            handle.entity_count(),
            placed.len(),
            "every object in the world must be in the render buffer before \
             the first tick; a count of 0 means from_lot never synced and \
             the page would draw an empty lot"
        );
        assert_eq!(
            addressed(
                handle.positions_ptr(),
                handle.entity_count() * 2,
                "positions_ptr"
            )
            .len(),
            placed.len() * 2,
            "the exported pointer must address the same rows entity_count \
             promises"
        );
    }

    #[test]
    fn portal_exports_address_the_shipped_portal_in_closed_opening_and_open_states() {
        let mut handle = SimHandle::from_lot();
        let (position, frame, closed, ajar, open) = {
            let portals = &handle.sim.world().resource::<Content>().0.portals;
            assert_eq!(portals.len(), 1, "the shipped lot has one front door");
            let portal = &portals[0];
            (
                portal.position,
                portal.frame_sprite,
                portal.closed_sprite,
                portal.ajar_sprite,
                portal.open_sprite,
            )
        };
        assert_eq!(position, (15, 2), "the test must exercise shipped content");
        assert_ne!(frame, closed, "the frame and closed leaf must be distinct");
        assert_ne!(frame, ajar, "the frame and ajar leaf must be distinct");
        assert_ne!(frame, open, "the frame and open leaf must be distinct");
        assert_ne!(closed, ajar, "the closed and ajar leaves must be distinct");
        assert_ne!(closed, open, "the closed and open leaves must be distinct");
        assert_ne!(ajar, open, "the ajar and open leaves must be distinct");

        // Current doors are sorted by saved line. Locate the starting door
        // by geometry rather than granting it a reserved render row.
        let row = addressed(
            handle.portal_positions_ptr(),
            handle.portal_count() * 2,
            "positions",
        )
        .chunks_exact(2)
        .position(|position| position == [15.0, 2.0])
        .unwrap();
        fn addressed_row<T: Copy>(ptr: *const T, row: usize, what: &str) -> Vec<T> {
            vec![addressed(ptr, row + 1, what)[row]]
        }
        assert_eq!(handle.portal_count(), 6);
        assert_eq!(handle.interior_door_lines(), [6, 9, 8, 2, 12, 8, 16, 2]);
        // Outside the front door, then the tile right of each door's line.
        assert_eq!(
            addressed(handle.portal_far_sides_ptr(), 8, "portal_far_sides_ptr"),
            vec![6.0, 9.0, 8.0, 2.0, 12.0, 8.0, 16.0, 2.0]
        );
        assert_eq!(
            addressed(
                handle.portal_positions_ptr(),
                handle.portal_count() * 2,
                "portal_positions_ptr"
            )[row * 2..row * 2 + 2],
            vec![15.0, 2.0]
        );
        assert_eq!(
            addressed_row(
                handle.portal_depth_offsets_ptr(),
                row,
                "portal_depth_offsets_ptr"
            ),
            vec![0.5]
        );
        assert_eq!(
            addressed_row(handle.portal_frames_ptr(), row, "portal_frames_ptr"),
            vec![frame]
        );
        assert_eq!(
            addressed_row(handle.portal_leaves_ptr(), row, "portal_leaves_ptr"),
            vec![closed]
        );
        assert_eq!(
            addressed_row(
                handle.portal_reduced_leaves_ptr(),
                row,
                "portal_reduced_leaves_ptr"
            ),
            vec![closed]
        );
        assert_eq!(
            addressed_row(handle.portal_states_ptr(), row, "portal_states_ptr"),
            vec![terri_sim::portals::CLOSED]
        );

        let commuter = handle
            .sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 14.75, y: 2.0 },
                terri_core::Commuting::Outbound,
                terri_core::Path {
                    steps: vec![(15, 2), (16, 2)],
                    cursor: 0,
                },
            ))
            .id();
        handle.sim.sync_render_buffer();

        assert_eq!(handle.portal_count(), 6);
        assert_eq!(
            addressed_row(handle.portal_leaves_ptr(), row, "portal_leaves_ptr"),
            vec![ajar],
            "ordinary motion exposes the authored transition leaf"
        );
        assert_eq!(
            addressed_row(
                handle.portal_reduced_leaves_ptr(),
                row,
                "portal_reduced_leaves_ptr"
            ),
            vec![open],
            "reduced motion skips the transition leaf"
        );
        assert_eq!(
            addressed_row(handle.portal_states_ptr(), row, "portal_states_ptr"),
            vec![terri_sim::portals::OPENING]
        );

        handle
            .sim
            .world_mut()
            .entity_mut(commuter)
            .insert(Position { x: 15.25, y: 2.0 });
        handle.sim.sync_render_buffer();

        assert_eq!(
            addressed_row(handle.portal_leaves_ptr(), row, "portal_leaves_ptr"),
            vec![open]
        );
        assert_eq!(
            addressed_row(
                handle.portal_reduced_leaves_ptr(),
                row,
                "portal_reduced_leaves_ptr"
            ),
            vec![open]
        );
        assert_eq!(
            addressed_row(handle.portal_states_ptr(), row, "portal_states_ptr"),
            vec![terri_sim::portals::OPEN]
        );
    }

    #[test]
    fn an_empty_custom_handle_does_not_export_the_shipped_portal() {
        let handle = SimHandle::new(8, 8);
        assert_eq!(handle.portal_count(), 0);
    }

    #[test]
    fn lot_width_and_lot_height_report_the_lot_in_that_order() {
        // The shipped lot is NOT square, which is what makes a transposed
        // pair of accessors visible here at all. Asserted rather than
        // assumed, because a future lot that happens to be square would
        // silently turn this test into a tautology - the [L34] shape,
        // where the input domain rather than the assertion is what fails.
        let handle = SimHandle::from_lot();
        let (width, height) = (handle.lot_width(), handle.lot_height());

        assert_ne!(
            width, height,
            "the lot must not be square or these two accessors are \
             interchangeable and this test proves nothing"
        );
        // The page derives its camera and its depth scale from these, so
        // they have to be the lot's own numbers rather than a default.
        //
        // There was a `width >= 16 && height >= 8` bound here. It was a
        // magic number that said nothing about correctness and broke the
        // moment the lot was legitimately resized from 24x18 to 14x10.
        // Asserting against `terri_data` instead would mean giving this
        // crate a dependency it does not otherwise need, to strengthen a
        // sanity check that was never where the teeth are: transposition
        // is caught by `assert_ne!` above, and whether these are the
        // LOT's numbers rather than some other grid's is established
        // behaviourally by `moves_from` below, which drops an agent on a
        // tile and watches whether it can walk.
        assert!(width > 1 && height > 1, "got {width}x{height}");

        /// Whether a hungry agent dropped on `tile` of the SHIPPED lot
        /// moves at all in ten ticks.
        ///
        /// An edge-layout spawn outside the lot is refused. Check that
        /// outcome before locating the new entity, or the probe would
        /// accidentally observe an existing household member instead.
        ///
        /// The world comes from `from_lot`, NOT from a lot rebuilt out of
        /// the two numbers under test. That is the load-bearing part: a
        /// helper that constructed its own lot from `width` and `height`
        /// would be self-consistent under a swap of the pair and could
        /// not see it.
        ///
        /// **Only the probe agent's own position is compared.** It used to
        /// compare every stored position, which was equivalent while the
        /// probe was the lot's only agent - and stopped being so when
        /// `from_lot` began spawning the household, whose three sims start
        /// moving immediately and would make ANY probe read as mobile.
        ///
        /// The probe is found by HIGHEST ENTITY INDEX, not by row: it is
        /// the newest spawn and nothing despawns during the run, so the
        /// index is unambiguous, while query rows come out in archetype
        /// order. Public spawns have stable Sim identities; row order still
        /// does not identify the newest entity ([L47]).
        fn moves_from(tile: (f32, f32)) -> bool {
            fn probe_position(handle: &SimHandle) -> (f32, f32) {
                use terri_core::Entity;
                let world = handle.sim.world();
                let mut state = world
                    .try_query::<(Entity, &Position)>()
                    .expect("Position is registered eagerly in Sim::new");
                state
                    .iter(world)
                    .max_by_key(|(entity, _): &(Entity, &Position)| entity.index())
                    .map(|(_, pos)| (pos.x, pos.y))
                    .expect("the probe agent was just spawned")
            }

            let mut handle = SimHandle::from_lot();
            // Existing household choices must not reserve the geometry probe.
            let household: Vec<_> = handle
                .sim
                .world_mut()
                .query::<(terri_core::Entity, &terri_core::Agent)>()
                .iter(handle.sim.world())
                .map(|(person, _)| person)
                .collect();
            for person in household {
                handle
                    .sim
                    .world_mut()
                    .entity_mut(person)
                    .insert(terri_core::Reserved);
            }
            let count = handle.entity_count();
            handle.spawn_agent(tile.0, tile.1, 20.0);
            if handle.entity_count() == count {
                return false;
            }
            assert_eq!(handle.entity_count(), count + 1);
            let start = probe_position(&handle);
            for _ in 0..10 {
                handle.tick();
            }
            probe_position(&handle) != start
        }

        // The claim through behaviour, so the pair cannot both be
        // satisfied by a lot that is really height by width. On a
        // non-square lot the far corner is inside and its transpose is
        // outside, and only the correct orientation makes these two runs
        // disagree.
        let far_corner = ((width - 1) as f32, (height - 1) as f32);
        let transposed = ((height - 1) as f32, (width - 1) as f32);
        assert!(
            moves_from(far_corner),
            "{far_corner:?} must be inside the lot, so a hungry sim \
             standing there can path somewhere"
        );
        assert!(
            !moves_from(transposed),
            "{transposed:?} must be OUTSIDE a {width}x{height} lot; a sim \
             that walks from there too means lot_width and lot_height are \
             swapped"
        );
    }

    #[test]
    fn tick_advances_the_world_clock() {
        // Isolates the `self.sim.tick()` half of `SimHandle::tick`.
        let mut handle = SimHandle::new(8, 8);
        handle.spawn_agent(1.0, 1.0, 80.0);
        assert_eq!(
            clock_tick(&handle),
            0,
            "spawning must not advance the clock, or the assertion below \
             cannot attribute the movement to the tick"
        );

        handle.tick();

        assert_eq!(
            clock_tick(&handle),
            1,
            "the boundary tick did not advance the simulation; JavaScript \
             would drive a frozen world and have nothing to show for it"
        );
    }

    #[test]
    fn tick_refreshes_the_render_buffer() {
        // Isolates the `self.sim.sync_render_buffer()` half. Spawning
        // through the ECS directly rather than through `spawn_agent` is
        // what makes the two halves separable: `spawn_agent` syncs on its
        // own, so an entity added behind its back reaches the renderer
        // only if `tick` is what syncs.
        let mut handle = SimHandle::new(8, 8);
        handle.spawn_agent(1.0, 1.0, 80.0);
        assert_eq!(handle.entity_count(), 1);

        handle.sim.world_mut().spawn((
            Agent,
            Position { x: 2.0, y: 3.0 },
            Needs::with(NeedId::Hunger, 50.0),
        ));
        assert_eq!(
            handle.entity_count(),
            1,
            "the direct spawn must not be visible before a sync, or this \
             test cannot tell a refreshed buffer from a stale one"
        );

        handle.tick();

        assert_eq!(
            handle.entity_count(),
            2,
            "the boundary tick advanced the world without refreshing the \
             render buffer; JavaScript would redraw the previous frame \
             forever while the simulation ran on without it"
        );
    }

    /// The voice library and the two voice columns actually cross the
    /// boundary.
    ///
    /// Every one of these was found unconstrained by the mutation sweep:
    /// `voice_clip_ids` could return nothing or one blank name, and either
    /// pointer could return null, and nothing failed. The cost of all four is
    /// the same and it is total - conversations play in silence while the
    /// simulation behaves perfectly - which is the failure this feature
    /// already had once before a browser caught it.
    #[test]
    fn the_voice_library_and_columns_reach_the_boundary() {
        let handle = SimHandle::from_lot();

        let ids = handle.voice_clip_ids();
        assert!(
            ids.len() >= 2,
            "the shipped pack carries a voice library; got {} ids",
            ids.len()
        );
        assert!(
            ids.iter().all(|id| !id.is_empty()),
            "a blank id names no file and would fetch nothing"
        );
        assert!(
            ids.iter().collect::<std::collections::BTreeSet<_>>().len() == ids.len(),
            "duplicate ids would make one clip likelier than the rest"
        );

        // Null pointers are the other half of the same failure: the columns
        // would read as garbage or crash rather than as "nobody is talking".
        assert!(
            !handle.voice_firsts_ptr().is_null(),
            "voice_firsts_ptr must address the render column"
        );
        assert!(
            !handle.voice_seconds_ptr().is_null(),
            "voice_seconds_ptr must address the render column"
        );

        // Nobody is talking on a freshly loaded lot, so every row carries the
        // not-talking sentinel. A zeroed array would read as clip 0 instead.
        let rows = handle.entity_count();
        assert!(rows > 0, "the shipped lot has rows");
        let firsts = addressed(handle.voice_firsts_ptr(), rows, "voice_firsts_ptr");
        let seconds = addressed(handle.voice_seconds_ptr(), rows, "voice_seconds_ptr");
        assert!(
            firsts.iter().all(|value| *value == u32::MAX),
            "an idle lot must carry the not-talking sentinel, not clip zero"
        );
        assert_eq!(
            firsts, seconds,
            "both columns are sentinel while nobody talks"
        );
    }

    #[test]
    fn conversation_identity_columns_survive_load_and_render_growth() {
        use terri_core::{
            Agent, ConversationVoice, Entity, Reserved, SimClock, SimId, Socialising, Target,
        };
        let mut handle = SimHandle::from_lot();
        let mut people: Vec<_> = handle
            .sim
            .world_mut()
            .query::<(Entity, &SimId)>()
            .iter(handle.sim.world())
            .map(|(entity, id)| (entity, id.0))
            .collect();
        people.sort_by_key(|(_, id)| *id);
        let (partner, _) = people[0];
        let (initiator, owner) = people[1];
        assert_eq!(owner, 1);
        // Save validation requires a real unobstructed conversation contact.
        let (x, y) = {
            let grid = handle.sim.world().resource::<TileGrid>();
            (0..grid.height() as i32)
                .flat_map(|y| (0..grid.width() as i32 - 1).map(move |x| (x, y)))
                .find(|&(x, y)| grid.can_step((x, y), (x + 1, y)))
                .unwrap()
        };
        handle
            .sim
            .world_mut()
            .entity_mut(initiator)
            .insert(terri_core::Position {
                x: x as f32,
                y: y as f32,
            });
        handle
            .sim
            .world_mut()
            .entity_mut(partner)
            .insert(terri_core::Position {
                x: (x + 1) as f32,
                y: y as f32,
            });
        handle.sim.world_mut().resource_mut::<SimClock>().tick = 0x0020_0001_ffff_fffc;
        handle.sim.world_mut().entity_mut(initiator).insert((
            Socialising {
                interaction: 0,
                partner,
                remaining_ticks: 10,
            },
            ConversationVoice {
                first: 0,
                second: 1,
            },
            Target {
                object: partner,
                interaction: 0,
            },
        ));
        handle.sim.world_mut().entity_mut(partner).insert(Reserved);
        handle.sim.sync_render_buffer();
        let snapshot = handle.sim.save_snapshot_v5();
        handle
            .sim
            .load_snapshot_v5(snapshot)
            .expect("the projection fixture must be loadable");
        let bytes = handle.save_bytes();
        assert!(
            handle.load_bytes(&bytes),
            "voice identity must derive from an unchanged save"
        );
        assert_eq!(handle.save_bytes(), bytes);
        let before = handle.entity_count();
        for _ in 0..48 {
            handle
                .sim
                .world_mut()
                .spawn((Agent, terri_core::Position { x: 0.0, y: 1.0 }));
        }
        handle.sim.sync_render_buffer();
        assert_eq!(handle.entity_count(), before + 48);

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let owners = addressed(
            handle.conversation_owners_ptr(),
            rows,
            "conversation_owners_ptr",
        );
        let lows = addressed(
            handle.conversation_end_lows_ptr(),
            rows,
            "conversation_end_lows_ptr",
        );
        let highs = addressed(
            handle.conversation_end_highs_ptr(),
            rows,
            "conversation_end_highs_ptr",
        );
        for (row, id) in ids.iter().enumerate() {
            let expected = if *id == initiator.index_u32() || *id == partner.index_u32() {
                (1, 6, 0x0020_0002)
            } else {
                (u32::MAX, 0, 0)
            };
            assert_eq!((owners[row], lows[row], highs[row]), expected, "row {row}");
        }
    }

    #[test]
    fn positions_ptr_addresses_the_current_frame_coordinates() {
        let mut handle = SimHandle::new(16, 16);
        handle.spawn_agent(3.5, 6.25, 50.0);

        assert_eq!(
            addressed(
                handle.positions_ptr(),
                handle.entity_count() * 2,
                "positions_ptr"
            ),
            vec![3.5, 6.25],
            "positions_ptr must address the interleaved x, y pairs of the \
             current frame"
        );
    }

    #[test]
    fn kinds_ptr_addresses_the_entity_kind_tags() {
        // One of each kind, because an all-agent lot tags every row 0 and
        // could not distinguish the real array from a zeroed one.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(1.0, 1.0, "fridge"));
        handle.spawn_agent(2.0, 2.0, 50.0);

        assert_eq!(
            addressed(handle.kinds_ptr(), handle.entity_count(), "kinds_ptr"),
            vec![1, 0],
            "kinds_ptr must address the 0 = agent, 1 = smart object tags, \
             sorted by entity index, so the object spawned first comes first"
        );
    }

    #[test]
    fn sim_ids_ptr_addresses_stable_identity_and_not_entity_ids() {
        let handle = SimHandle::from_lot();
        let count = handle.entity_count();
        let sim_ids = addressed(handle.sim_ids_ptr(), count, "sim_ids_ptr");
        let ids = addressed(handle.ids_ptr(), count, "ids_ptr");
        let kinds = addressed(handle.kinds_ptr(), count, "kinds_ptr");

        let named: Vec<u32> = sim_ids
            .iter()
            .copied()
            .filter(|&id| id != u32::MAX)
            .collect();
        assert_eq!(named, vec![0, 1, 2]);
        assert_ne!(sim_ids, ids, "stable identity is not the ECS entity index");
        assert_ne!(sim_ids, kinds, "stable identity is not the row kind tag");
    }

    #[test]
    fn sound_pointers_address_loaded_authored_action_after_growth() {
        for (object_id, interaction_id, expected_action) in [
            ("shower", "take_shower", 1),
            ("sink", "wash_hands", 3),
            ("kitchen_sink", "wash_up", 3),
        ] {
            assert_sound_pointers_after_growth(object_id, interaction_id, expected_action);
        }
    }

    fn assert_sound_pointers_after_growth(
        object_id: &str,
        interaction_id: &str,
        expected_action: u32,
    ) {
        let mut source = SimHandle::from_lot();
        let (object_entity, object_def, interaction_index) = {
            let pack = source.sim.world().resource::<Content>().0;
            let definition = pack
                .find(object_id)
                .expect("shipped sound-producing object");
            let interaction = pack
                .object(definition)
                .interactions
                .iter()
                .position(|interaction| interaction.id == interaction_id)
                .expect("shipped sound-producing interaction") as u32;
            let world = source.sim.world_mut();
            let mut objects = world.query::<(terri_core::Entity, &terri_core::SmartObject)>();
            let entity = objects
                .iter(world)
                .find_map(|(entity, object)| (object.0 == definition).then_some(entity))
                .expect("the shipped lot places the sound-producing object");
            (entity, definition, interaction)
        };
        let agent = {
            let world = source.sim.world_mut();
            let mut agents = world.query::<(terri_core::Entity, &Agent)>();
            agents
                .iter(world)
                .map(|(entity, _)| entity)
                .next()
                .expect("the shipped lot has a Sim")
        };
        // Reach the object through the public command path. Inserting Eating
        // on a Sim still standing in another room creates an invalid V2 save.
        let command = postcard::to_allocvec(&SimCommand::UseObject {
            agent: agent.index_u32(),
            object: object_entity.index_u32(),
            interaction: interaction_index,
        })
        .unwrap();
        assert!(source.enqueue_command(&command));
        let mut reached_object = false;
        for _ in 0..600 {
            source.tick();
            if source
                .sim
                .world()
                .get::<terri_core::Eating>(agent)
                .is_some_and(|action| {
                    action.object == object_def && action.interaction == interaction_index
                })
            {
                reached_object = true;
                break;
            }
        }
        assert!(
            reached_object,
            "the commanded Sim must start {object_id}/{interaction_id}"
        );
        let bytes = source.save_bytes();

        let mut completed = false;
        for _ in 0..600 {
            source.tick();
            if source
                .sim
                .world()
                .get::<terri_core::Eating>(agent)
                .is_none()
            {
                let buffer = source.sim.render_buffer();
                let row = buffer
                    .ids
                    .iter()
                    .position(|&id| id == agent.index_u32())
                    .unwrap();
                assert_eq!(
                    (buffer.sound_actions[row], buffer.sound_sources[row]),
                    (0, u32::MAX),
                    "completed {object_id}"
                );
                completed = true;
                break;
            }
        }
        assert!(completed, "{object_id} must complete");

        let mut handle = SimHandle::new(2, 2);
        assert!(handle.load_bytes(&bytes));
        let initial_rows = handle.entity_count();
        assert!(handle.sim.world().resource::<TileGrid>().is_walkable(0, 1));
        for _ in 0..48 {
            handle.spawn_agent(0.0, 1.0, 50.0);
        }
        assert_eq!(handle.entity_count(), initial_rows + 48);

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let actions = addressed(handle.sound_actions_ptr(), rows, "sound_actions_ptr");
        let sources = addressed(handle.sound_sources_ptr(), rows, "sound_sources_ptr");
        let row = ids
            .iter()
            .position(|&id| id == agent.index_u32())
            .expect("the loaded active Sim has a render row");

        assert_eq!(actions[row], expected_action, "{object_id}");
        assert_eq!(sources[row], object_entity.index_u32());
        assert!(
            actions.iter().enumerate().any(|(index, &action)| {
                index != row && action == terri_sim::render_buffer::sound_action::NONE
            }),
            "unrelated rows distinguish the authored action column from a constant"
        );
        assert!(
            sources.iter().enumerate().any(|(index, &source)| {
                index != row && source == terri_sim::render_buffer::NO_SOUND_SOURCE
            }),
            "unrelated rows distinguish the source column from entity ids"
        );
        let cancel = postcard::to_allocvec(&SimCommand::CancelIntents {
            agent: agent.index_u32(),
        })
        .unwrap();
        assert!(handle.enqueue_command(&cancel));
        handle.flush_commands();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let row = ids.iter().position(|&id| id == agent.index_u32()).unwrap();
        let actions = addressed(handle.sound_actions_ptr(), rows, "sound_actions_ptr");
        let sources = addressed(handle.sound_sources_ptr(), rows, "sound_sources_ptr");
        assert_eq!(
            (actions[row], sources[row]),
            (0, u32::MAX),
            "cancelled {object_id}"
        );
    }

    #[test]
    fn footprint_ptrs_address_distinct_content_derived_row_columns() {
        // A 2x1 object makes width differ from depth. The 2x2 object keeps
        // both columns non-constant, and the 1x1 object plus agent prove the
        // default applies row by row. Together they kill swapped pointers,
        // constant-one columns, and pointers into a same-length sibling.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(1.0, 1.0, "bed"));
        assert!(handle.spawn_object(4.0, 1.0, "double_bed"));
        assert!(handle.spawn_object(8.0, 1.0, "fridge"));
        handle.spawn_agent(11.0, 1.0, 50.0);

        let count = handle.entity_count();
        let widths = addressed(handle.footprint_widths_ptr(), count, "footprint_widths_ptr");
        let depths = addressed(handle.footprint_depths_ptr(), count, "footprint_depths_ptr");
        let kinds = addressed(handle.kinds_ptr(), count, "kinds_ptr");
        let ids = addressed(handle.ids_ptr(), count, "ids_ptr");

        assert_eq!(widths, vec![2, 2, 1, 1]);
        assert_eq!(depths, vec![1, 2, 1, 1]);
        assert_ne!(widths, depths, "the exported axes must not be swapped");
        assert_ne!(widths, kinds, "width must not point at the kind column");
        assert_ne!(depths, kinds, "depth must not point at the kind column");
        assert_ne!(widths, ids, "width must not point at the id column");
        assert_ne!(depths, ids, "depth must not point at the id column");
    }

    #[test]
    fn activities_ptr_addresses_the_activity_column() {
        // The [A-11] indicator bubbles' whole input. Same
        // null-pointer-from-`Default::default()` hazard as `ids_ptr`
        // below: nothing else on the Rust side reads through it, and a
        // null crossed into a `Uint32Array` view fails only in the page.
        //
        // The agent is hungry with the fridge across the lot, so after
        // two ticks it is mid-walk and its row reads WALKING while the
        // object's reads NONE - two different values, which is what
        // rules out a zeroed sibling column as well as a null.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(2.0, 2.0, "sink"));
        let agent = spawn_agent_at(&mut handle, 12.0, 2.0, 20.0);
        assert!(handle.enqueue_command(&use_object_bytes(agent, 0, 0)));
        handle.tick();
        handle.tick();

        assert_eq!(
            addressed(
                handle.activities_ptr(),
                handle.entity_count(),
                "activities_ptr"
            ),
            vec![
                terri_sim::render_buffer::activity::NONE,
                terri_sim::render_buffer::activity::WALKING
            ],
            "activities_ptr must address the per-row activity tags: the \
             object does nothing and the hungry agent is walking to eat"
        );
    }

    fn handle_with_projected_talk() -> (SimHandle, terri_core::Entity, terri_core::Entity) {
        let mut handle = SimHandle::from_lot();
        let mut agents = {
            let world = handle.sim.world_mut();
            let mut state = world
                .try_query::<(terri_core::Entity, &Agent)>()
                .expect("Agent is registered eagerly in Sim::new");
            state
                .iter(world)
                .map(|(entity, _)| entity)
                .collect::<Vec<_>>()
        };
        agents.sort_by_key(|entity| entity.index_u32());
        assert!(
            agents.len() >= 3,
            "the shipped household must provide a pair and an unrelated row"
        );
        let initiator = agents[0];
        let partner = agents[1];
        *handle
            .sim
            .world_mut()
            .get_mut::<Position>(initiator)
            .expect("household agents have positions") = Position { x: 1.0, y: 1.0 };
        *handle
            .sim
            .world_mut()
            .get_mut::<Position>(partner)
            .expect("household agents have positions") = Position { x: 3.0, y: 1.0 };
        handle
            .sim
            .world_mut()
            .entity_mut(initiator)
            .insert(terri_core::Socialising {
                interaction: 0,
                partner,
                remaining_ticks: 10,
            });
        handle
            .sim
            .world_mut()
            .entity_mut(partner)
            .insert(terri_core::Reserved);
        handle.sim.sync_render_buffer();
        (handle, initiator, partner)
    }

    pub(super) fn start_owned_reading(
        handle: &mut SimHandle,
        agent: terri_core::Entity,
        target: terri_core::Entity,
    ) {
        let people: Vec<_> = handle
            .sim
            .world_mut()
            .query::<(terri_core::Entity, &Agent)>()
            .iter(handle.sim.world())
            .map(|(e, _)| e)
            .collect();
        for person in people {
            if handle
                .sim
                .world()
                .get::<terri_core::SimId>(person)
                .is_none()
            {
                let id = handle
                    .sim
                    .world_mut()
                    .resource_mut::<terri_core::SimIdAllocator>()
                    .issue();
                handle.sim.world_mut().entity_mut(person).insert(id);
            }
        }
        handle
            .sim
            .world_mut()
            .insert_resource(terri_core::Funds::from_dollars(10000));
        let pack = handle.sim.world().resource::<Content>().0;
        let object = handle
            .sim
            .world()
            .get::<terri_core::SmartObject>(target)
            .unwrap()
            .0;
        let shelf = if pack.object(object).shelf_capacity > 0 {
            target
        } else {
            handle
                .sim
                .spawn_object(Position { x: 5.0, y: 5.0 }, pack.find("bookshelf").unwrap())
        };
        let title = pack.books[0].id.clone();
        assert!(handle.buy_book(title.clone(), Some(f64::from(shelf.index_u32()))));
        let action = pack
            .object(object)
            .interactions
            .iter()
            .find(|a| a.book_reading)
            .unwrap()
            .id
            .clone();
        assert!(handle.read_book(
            f64::from(agent.index_u32()),
            f64::from(target.index_u32()),
            action,
            title,
            false
        ));
        for _ in 0..500 {
            handle.tick();
            if handle.sim.reading_journeys().iter().any(|j| {
                j.owner == agent.index_u32() && j.stage == terri_core::save_v6::ReadingStage::Read
            }) {
                return;
            }
        }
        panic!("owned reader did not reach the reading stage");
    }

    fn handle_with_projected_reading() -> (SimHandle, terri_core::Entity, Position) {
        let mut handle = SimHandle::new(24, 24);
        let chair_position = Position { x: 11.5, y: 13.25 };
        assert!(handle.spawn_object(chair_position.x, chair_position.y, "reading_chair"));
        let chair = handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .find("reading_chair")
            .expect("shipped reading chair");
        let target = {
            let world = handle.sim.world_mut();
            let mut query =
                world.query::<(terri_core::Entity, &Position, &terri_core::SmartObject)>();
            query
                .iter(world)
                .find(|(_, position, object)| {
                    object.0 == chair
                        && position.x == chair_position.x
                        && position.y == chair_position.y
                })
                .map(|(entity, _, _)| entity)
                .expect("the bridge spawned the requested reading chair")
        };
        handle.spawn_agent(3.25, 4.5, 50.0);
        let agent = {
            let world = handle.sim.world_mut();
            let mut query = world.query::<(terri_core::Entity, &Agent)>();
            query
                .iter(world)
                .map(|(entity, _)| entity)
                .next()
                .expect("the bridge spawned the reader")
        };
        start_owned_reading(&mut handle, agent, target);
        (handle, agent, chair_position)
    }

    fn handle_with_projected_standing_reading() -> (SimHandle, terri_core::Entity, Position) {
        let mut handle = SimHandle::new(24, 24);
        let bookshelf_position = Position { x: 11.5, y: 13.25 };
        let agent_position = Position { x: 9.0, y: 13.25 };
        assert!(handle.spawn_object(bookshelf_position.x, bookshelf_position.y, "bookshelf"));
        let bookshelf = handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .find("bookshelf")
            .expect("shipped bookshelf");
        let target = {
            let world = handle.sim.world_mut();
            let mut query =
                world.query::<(terri_core::Entity, &Position, &terri_core::SmartObject)>();
            query
                .iter(world)
                .find(|(_, position, object)| {
                    object.0 == bookshelf
                        && position.x == bookshelf_position.x
                        && position.y == bookshelf_position.y
                })
                .map(|(entity, _, _)| entity)
                .expect("the bridge spawned the requested bookshelf")
        };
        handle.spawn_agent(agent_position.x, agent_position.y, 50.0);
        let agent = {
            let world = handle.sim.world_mut();
            let mut query = world.query::<(terri_core::Entity, &Agent)>();
            query
                .iter(world)
                .map(|(entity, _)| entity)
                .next()
                .expect("the bridge spawned the standing reader")
        };
        start_owned_reading(&mut handle, agent, target);
        let agent_position = *handle.sim.world().get::<Position>(agent).unwrap();
        (handle, agent, agent_position)
    }

    fn handle_with_projected_aquarium_and_bike() -> (
        SimHandle,
        terri_core::Entity,
        terri_core::Entity,
        Position,
        Position,
    ) {
        let mut handle = SimHandle::new(32, 32);
        let bike_position = Position { x: 18.0, y: 19.0 };
        let aquarium_position = Position { x: 12.0, y: 13.0 };
        let exerciser_position = Position { x: 15.0, y: 19.0 };
        let watcher_position = Position { x: 9.0, y: 13.0 };
        assert!(handle.spawn_object(bike_position.x, bike_position.y, "moving_box"));
        assert!(handle.spawn_object(aquarium_position.x, aquarium_position.y, "reference_shelf"));

        let content = handle.sim.world().resource::<Content>().0;
        let bike = content.find("moving_box").expect("shipped exercise bike");
        let aquarium = content.find("reference_shelf").expect("shipped aquarium");
        let exercise = content
            .object(bike)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "use_exercise_bike")
            .expect("shipped exercise interaction") as u32;
        let watch = content
            .object(aquarium)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "watch_fish")
            .expect("shipped watch interaction") as u32;
        let exercise_visual = content.object(bike).interactions[exercise as usize]
            .visual
            .as_ref()
            .expect("exercise visual");
        let saddle = &content.object(bike).action_sockets
            [exercise_visual.socket.expect("exercise socket") as usize];
        let footprint = content.object(bike).footprint;
        let saddle_position = Position {
            x: bike_position.x + (footprint.width as f32 - 1.0) * 0.5 + saddle.x,
            y: bike_position.y + (footprint.depth as f32 - 1.0) * 0.5 + saddle.y,
        };

        let (bike_target, aquarium_target) = {
            let world = handle.sim.world_mut();
            let mut query =
                world.query::<(terri_core::Entity, &Position, &terri_core::SmartObject)>();
            let mut bike_target = None;
            let mut aquarium_target = None;
            for (entity, position, object) in query.iter(world) {
                if object.0 == bike
                    && position.x == bike_position.x
                    && position.y == bike_position.y
                {
                    bike_target = Some(entity);
                }
                if object.0 == aquarium
                    && position.x == aquarium_position.x
                    && position.y == aquarium_position.y
                {
                    aquarium_target = Some(entity);
                }
            }
            (
                bike_target.expect("the bridge spawned the requested bike"),
                aquarium_target.expect("the bridge spawned the requested aquarium"),
            )
        };

        let mut household = vec![content.household[0].clone(); 2];
        for (member, (name, position)) in household.iter_mut().zip([
            ("Cyclist", exerciser_position),
            ("Watcher", watcher_position),
        ]) {
            member.name = name.into();
            member.x = position.x;
            member.y = position.y;
            member.needs = [50.; 7];
            member.career = None;
            member.hobbies.clear();
            member.traits.clear();
        }
        handle
            .sim
            .spawn_household(&content.personalities, &household, &content.traits);
        let (exerciser, watcher) = {
            let world = handle.sim.world_mut();
            let mut query = world.query::<(terri_core::Entity, &Agent, &Position)>();
            let mut exerciser = None;
            let mut watcher = None;
            for (entity, _, position) in query.iter(world) {
                if position.x == exerciser_position.x && position.y == exerciser_position.y {
                    exerciser = Some(entity);
                }
                if position.x == watcher_position.x && position.y == watcher_position.y {
                    watcher = Some(entity);
                }
            }
            (
                exerciser.expect("the bridge spawned the exerciser"),
                watcher.expect("the bridge spawned the watcher"),
            )
        };
        let idle = handle.save_bytes();
        let mut idle_control = SimHandle::new(32, 32);
        assert!(idle_control.load_bytes(&idle));
        assert_eq!(idle_control.save_bytes(), idle);
        for (person, object, interaction) in [
            (exerciser, bike_target, exercise),
            (watcher, aquarium_target, watch),
        ] {
            assert!(handle.enqueue_command(
                &postcard::to_allocvec(&SimCommand::UseObject {
                    agent: person.index_u32(),
                    object: object.index_u32(),
                    interaction
                })
                .unwrap()
            ));
        }
        let mut arrived = false;
        for _ in 0..100 {
            handle.sim.tick();
            arrived = [
                (exerciser, bike_target, bike, exercise),
                (watcher, aquarium_target, aquarium, watch),
            ]
            .iter()
            .all(|&(person, object, definition, interaction)| {
                handle
                    .sim
                    .world()
                    .get::<terri_core::Eating>(person)
                    .is_some_and(|e| e.object == definition && e.interaction == interaction)
                    && handle
                        .sim
                        .world()
                        .get::<terri_core::Target>(person)
                        .is_some_and(|t| t.object == object && t.interaction == interaction)
                    && handle.sim.world().get::<terri_core::Path>(person).is_none()
            });
            if arrived {
                break;
            }
        }
        assert!(arrived, "both authored actions must reach actual use");
        let watcher_position = *handle.sim.world().get::<Position>(watcher).unwrap();
        assert_eq!((watcher_position.x, watcher_position.y), (11., 13.));
        let active = handle.save_bytes();
        let hash = handle.world_hash();
        handle.sim.sync_render_buffer();
        assert_eq!(handle.save_bytes(), active);
        assert_eq!(handle.world_hash(), hash);
        (
            handle,
            exerciser,
            watcher,
            saddle_position,
            watcher_position,
        )
    }

    fn handle_with_projected_walk() -> (SimHandle, terri_core::Entity, Position) {
        let mut handle = SimHandle::new(24, 24);
        let position = Position { x: 7.0, y: 7.75 };
        handle.spawn_agent(position.x, position.y, 50.0);
        let agent = {
            let world = handle.sim.world_mut();
            let mut query = world.query::<(terri_core::Entity, &Agent)>();
            query
                .iter(world)
                .map(|(entity, _)| entity)
                .next()
                .expect("the bridge spawned the walker")
        };
        handle
            .sim
            .world_mut()
            .entity_mut(agent)
            .insert(terri_core::Path {
                steps: vec![(7, 7)],
                cursor: 0,
            });
        handle.sim.sync_render_buffer();
        (handle, agent, position)
    }

    #[test]
    fn walk_action_and_facing_cross_existing_columns_after_paused_load_and_growth() {
        let (mut source, walker, position) = handle_with_projected_walk();
        let bytes_before_pause = source.save_bytes();
        let hash_before_pause = source.world_hash();

        source.flush_commands();
        assert_eq!(source.save_bytes(), bytes_before_pause);
        assert_eq!(source.world_hash(), hash_before_pause);
        let source_rows = source.entity_count();
        let source_ids = addressed(source.ids_ptr(), source_rows, "ids_ptr");
        let source_row = source_ids
            .iter()
            .position(|&id| id == walker.index_u32())
            .expect("paused walker has a render row");
        let source_positions = addressed(source.positions_ptr(), source_rows * 2, "positions_ptr");
        let source_previous = addressed(
            source.prev_positions_ptr(),
            source_rows * 2,
            "prev_positions_ptr",
        );
        let source_actions = addressed(
            source.visual_actions_ptr(),
            source_rows,
            "visual_actions_ptr",
        );
        let source_activities = addressed(source.activities_ptr(), source_rows, "activities_ptr");
        let source_facings = addressed(source.facings_ptr(), source_rows, "facings_ptr");
        assert_eq!(
            (
                source_actions[source_row],
                source_activities[source_row],
                source_facings[source_row],
            ),
            (
                5,
                terri_sim::render_buffer::activity::WALKING,
                terri_sim::render_buffer::facing::NEGATIVE_Y,
            ),
            "the append-only walk literals must cross the existing bridge columns"
        );
        assert_eq!(
            (
                source_positions[source_row * 2],
                source_positions[source_row * 2 + 1],
                source_previous[source_row * 2],
                source_previous[source_row * 2 + 1],
            ),
            (position.x, position.y, position.x, position.y),
            "Pause leaves no sample delta, so the emitted facing is the directional fallback"
        );

        let mut handle = SimHandle::new(2, 2);
        assert!(handle.load_bytes(&bytes_before_pause));
        assert_eq!(handle.save_bytes(), bytes_before_pause);
        assert_eq!(handle.world_hash(), hash_before_pause);

        // Grow every render vector after Load, then reacquire each pointer.
        // The shell follows the same lifetime rule after WASM memory growth.
        let before_growth = handle.entity_count();
        for index in 0..48 {
            handle.spawn_agent(1.0 + (index % 12) as f32, 1.0 + (index / 12) as f32, 50.0);
        }
        assert_eq!(handle.entity_count(), before_growth + 48);
        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let row = ids
            .iter()
            .position(|&id| id == walker.index_u32())
            .expect("the loaded walker remains in the live prefix");
        let positions = addressed(handle.positions_ptr(), rows * 2, "positions_ptr");
        let previous = addressed(handle.prev_positions_ptr(), rows * 2, "prev_positions_ptr");
        let actions = addressed(handle.visual_actions_ptr(), rows, "visual_actions_ptr");
        let activities = addressed(handle.activities_ptr(), rows, "activities_ptr");
        let facings = addressed(handle.facings_ptr(), rows, "facings_ptr");

        assert_eq!(
            (actions[row], activities[row], facings[row]),
            (
                terri_sim::render_buffer::visual_action::WALK,
                terri_sim::render_buffer::activity::WALKING,
                terri_sim::render_buffer::facing::NEGATIVE_Y,
            )
        );
        assert_eq!(
            (
                positions[row * 2],
                positions[row * 2 + 1],
                previous[row * 2],
                previous[row * 2 + 1],
            ),
            (position.x, position.y, position.x, position.y),
            "Load and reallocating syncs keep equal samples while path-facing remains available"
        );
        assert!(
            actions
                .iter()
                .enumerate()
                .any(|(index, &action)| index != row
                    && action == terri_sim::render_buffer::visual_action::NONE),
            "an unrelated row distinguishes the walk column from a constant action"
        );
    }

    #[test]
    fn visual_actions_ptr_addresses_the_authored_action_column_after_growth() {
        let (mut handle, initiator, partner) = handle_with_projected_talk();
        // Force every render column past its small initial capacity. The
        // boundary contract is to re-read this accessor after a sync rather
        // than retain a pointer into the previous allocation.
        let initial_rows = handle.entity_count();
        assert!(handle.sim.world().resource::<TileGrid>().is_walkable(0, 1));
        for _ in 0..32 {
            handle.spawn_agent(0.0, 1.0, 50.0);
        }
        assert_eq!(handle.entity_count(), initial_rows + 32);

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let actions = addressed(handle.visual_actions_ptr(), rows, "visual_actions_ptr");
        let row_of = |entity: terri_core::Entity| {
            ids.iter()
                .position(|&id| id == entity.index_u32())
                .expect("conversation participant has a render row")
        };
        assert_eq!(
            actions[row_of(initiator)],
            terri_sim::render_buffer::visual_action::TALK
        );
        assert_eq!(
            actions[row_of(partner)],
            terri_sim::render_buffer::visual_action::TALK
        );
        assert!(
            actions
                .iter()
                .enumerate()
                .any(|(row, &action)| row != row_of(initiator)
                    && row != row_of(partner)
                    && action == terri_sim::render_buffer::visual_action::NONE),
            "an unrelated row must distinguish the live action column from a constant"
        );
    }

    #[test]
    fn interaction_targets_ptr_addresses_exact_entity_after_growth_and_cancel() {
        let mut handle = SimHandle::new(96, 96);
        handle.spawn_agent(0.0, 0.0, 50.0);
        let pack = handle.sim.world().resource::<Content>().0;
        let bike = pack.find("moving_box").expect("shipped bike");
        let interaction = pack
            .object(bike)
            .interactions
            .iter()
            .position(|value| value.id == "use_exercise_bike")
            .unwrap() as u32;
        let target = handle
            .sim
            .spawn_object(terri_core::Position { x: 8.0, y: 8.0 }, bike);
        let agent = handle
            .sim
            .world_mut()
            .spawn((
                terri_core::Agent,
                terri_core::Position { x: 7.0, y: 8.0 },
                terri_core::Eating {
                    object: bike,
                    interaction,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: target,
                    interaction,
                },
            ))
            .id();
        for index in 0..32 {
            handle.spawn_agent(20.0 + index as f32, 20.0, 50.0);
        }
        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let row = ids.iter().position(|id| *id == agent.index_u32()).unwrap();
        let targets = addressed(
            handle.interaction_targets_ptr(),
            rows,
            "interaction_targets_ptr",
        );
        assert_eq!(targets[row], target.index_u32());
        assert!(targets
            .iter()
            .enumerate()
            .all(|(index, id)| index == row
                || *id == terri_sim::render_buffer::NO_INTERACTION_TARGET));
        handle
            .sim
            .world_mut()
            .entity_mut(agent)
            .remove::<terri_core::Eating>();
        handle.sim.sync_render_buffer_after_commands();
        let targets = addressed(
            handle.interaction_targets_ptr(),
            rows,
            "interaction_targets_ptr",
        );
        assert_eq!(
            targets[row],
            terri_sim::render_buffer::NO_INTERACTION_TARGET
        );
    }

    #[test]
    fn meal_tables_ptr_keeps_support_distinct_from_chair_after_growth_and_cancel() {
        let mut handle = SimHandle::from_lot();
        let mut snapshot = handle.sim.save_snapshot_v5();
        let cook = snapshot
            .world
            .entities
            .iter()
            .find(|e| e.agent)
            .unwrap()
            .index;
        for person in &mut snapshot.world.entities {
            if person.agent {
                person.career = None;
                person.needs = Some([100.0; 7]);
                person.personality.as_mut().unwrap().drain = [0.0; 7];
            }
        }
        handle.sim.load_snapshot_v5(snapshot).unwrap();
        handle
            .sim
            .world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::UseObjectFirst {
                agent: cook,
                object: 0,
                interaction: 1,
            });
        let mut row = None;
        for _ in 0..1500 {
            handle.tick();
            row = handle
                .sim
                .render_buffer()
                .ids
                .iter()
                .position(|id| *id == cook);
            if row.is_some_and(|r| handle.sim.render_buffer().meal_tables[r] != u32::MAX) {
                break;
            }
        }
        let row = row.unwrap();
        let table = handle.sim.render_buffer().meal_tables[row];
        let chair = handle.sim.render_buffer().interaction_targets[row];
        assert_ne!(table, u32::MAX, "fixture must reach a running seated meal");
        assert_ne!(
            table, chair,
            "meal support and visible chair are different entities"
        );
        for i in 0..48 {
            handle.spawn_agent(20.0 + i as f32, 20.0, 50.0);
        }
        let values = addressed(
            handle.meal_tables_ptr(),
            handle.entity_count(),
            "meal_tables_ptr",
        );
        assert_eq!(values, handle.sim.render_buffer().meal_tables);
        assert_eq!(values[row], table);
        assert!(values
            .iter()
            .enumerate()
            .all(|(r, id)| r == row || *id == u32::MAX));
        let saved = handle.sim.save_snapshot_v5();
        handle.sim.load_snapshot_v5(saved).unwrap();
        assert_eq!(
            addressed(
                handle.meal_tables_ptr(),
                handle.entity_count(),
                "meal_tables_ptr"
            ),
            values
        );
        handle
            .sim
            .world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::CancelIntents { agent: cook });
        handle.sim.flush_commands();
        handle.sim.sync_render_buffer_after_commands();
        assert_eq!(
            addressed(
                handle.meal_tables_ptr(),
                handle.entity_count(),
                "meal_tables_ptr"
            )[row],
            u32::MAX
        );
    }

    #[test]
    fn sleeping_place_pointers_keep_both_columns_aligned_after_growth_and_clear() {
        use terri_core::{Agent, Eating, Position, SleepPlace, Target};
        let mut handle = SimHandle::new(96, 96);
        let definition = handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .find("double_bed")
            .unwrap();
        let bed = handle
            .sim
            .spawn_object(Position { x: 8.0, y: 8.0 }, definition);
        let people: Vec<_> = (0..2)
            .map(|ordinal| {
                handle
                    .sim
                    .world_mut()
                    .spawn((
                        Agent,
                        Position { x: 7.0, y: 8.0 },
                        Eating {
                            object: definition,
                            interaction: 0,
                            remaining_ticks: 10,
                        },
                        Target {
                            object: bed,
                            interaction: 0,
                        },
                        SleepPlace(ordinal),
                    ))
                    .id()
            })
            .collect();
        for index in 0..32 {
            handle.spawn_agent(20.0 + index as f32, 20.0, 50.0);
        }
        let ids = addressed(handle.ids_ptr(), handle.entity_count(), "ids_ptr");
        let beds = addressed(handle.sleeping_beds_ptr(), ids.len(), "sleeping_beds_ptr");
        let places = addressed(
            handle.sleeping_places_ptr(),
            ids.len(),
            "sleeping_places_ptr",
        );
        for (row, id) in ids.iter().enumerate() {
            let ordinal = people.iter().position(|person| person.index_u32() == *id);
            assert_eq!(beds[row], ordinal.map_or(u32::MAX, |_| bed.index_u32()));
            assert_eq!(
                places[row],
                ordinal.map_or(u32::MAX, |ordinal| ordinal as u32)
            );
        }
        handle
            .sim
            .world_mut()
            .entity_mut(people[0])
            .remove::<Eating>();
        handle.sim.sync_render_buffer_after_commands();
        let beds = addressed(handle.sleeping_beds_ptr(), ids.len(), "sleeping_beds_ptr");
        let places = addressed(
            handle.sleeping_places_ptr(),
            ids.len(),
            "sleeping_places_ptr",
        );
        let first = ids
            .iter()
            .position(|id| *id == people[0].index_u32())
            .unwrap();
        let second = ids
            .iter()
            .position(|id| *id == people[1].index_u32())
            .unwrap();
        assert_eq!((beds[first], places[first]), (u32::MAX, u32::MAX));
        assert_eq!((beds[second], places[second]), (bed.index_u32(), 1));
    }

    #[test]
    fn facings_ptr_addresses_opposite_lot_axis_facings() {
        let (handle, initiator, partner) = handle_with_projected_talk();
        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let facings = addressed(handle.facings_ptr(), rows, "facings_ptr");
        let row_of = |entity: terri_core::Entity| {
            ids.iter()
                .position(|&id| id == entity.index_u32())
                .expect("conversation participant has a render row")
        };
        assert_eq!(
            facings[row_of(initiator)],
            terri_sim::render_buffer::facing::POSITIVE_X
        );
        assert_eq!(
            facings[row_of(partner)],
            terri_sim::render_buffer::facing::NEGATIVE_X
        );
    }

    #[test]
    fn existing_render_accessors_preserve_loaded_reading_after_all_columns_grow() {
        let (source, reader, socket) = handle_with_projected_reading();
        let bytes = source.save_bytes();
        let mut handle = SimHandle::new(24, 24);
        assert!(handle.load_bytes(&bytes));

        // Force the reused render vectors past their small capacities after
        // Load. Every accessor below is intentionally read only after the last
        // allocation and sync, matching the real bridge lifetime rule.
        let before_growth = handle.entity_count();
        for index in 0..48 {
            handle.spawn_agent(1.0 + (index % 12) as f32, 1.0 + (index / 12) as f32, 50.0);
        }
        assert_eq!(handle.entity_count(), before_growth + 48);

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let row = ids
            .iter()
            .position(|&id| id == reader.index_u32())
            .expect("the loaded reader remains in the live prefix");
        let positions = addressed(handle.positions_ptr(), rows * 2, "positions_ptr");
        let previous = addressed(handle.prev_positions_ptr(), rows * 2, "prev_positions_ptr");
        let actions = addressed(handle.visual_actions_ptr(), rows, "visual_actions_ptr");
        let activities = addressed(handle.activities_ptr(), rows, "activities_ptr");
        let facings = addressed(handle.facings_ptr(), rows, "facings_ptr");

        assert_eq!(
            (actions[row], activities[row], facings[row]),
            (
                terri_sim::render_buffer::visual_action::READ,
                terri_sim::render_buffer::activity::READING,
                terri_sim::render_buffer::facing::POSITIVE_X,
            )
        );
        assert_eq!(
            (positions[row * 2], positions[row * 2 + 1]),
            (socket.x, socket.y)
        );
        assert_eq!(
            (previous[row * 2], previous[row * 2 + 1]),
            (socket.x, socket.y),
            "continued socket projection must remain planted across reallocating syncs"
        );
    }

    #[test]
    fn existing_render_accessors_preserve_loaded_standing_reading_after_all_columns_grow() {
        let (source, reader, ordinary_position) = handle_with_projected_standing_reading();
        let bytes = source.save_bytes();
        let hash = source.world_hash();
        let mut handle = SimHandle::new(24, 24);
        assert!(handle.load_bytes(&bytes));
        assert_eq!(
            handle.save_bytes(),
            bytes,
            "render metadata must not enter Save V1"
        );
        assert_eq!(handle.world_hash(), hash);

        // Reallocate every render column after Load, then reacquire every
        // pointer. The release-WASM bridge test performs the corresponding
        // real linear-memory growth and detached-view check.
        let before_growth = handle.entity_count();
        for index in 0..48 {
            handle.spawn_agent(1.0 + (index % 12) as f32, 1.0 + (index / 12) as f32, 50.0);
        }
        assert_eq!(handle.entity_count(), before_growth + 48);

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let row = ids
            .iter()
            .position(|&id| id == reader.index_u32())
            .expect("the loaded standing reader remains in the live prefix");
        let positions = addressed(handle.positions_ptr(), rows * 2, "positions_ptr");
        let previous = addressed(handle.prev_positions_ptr(), rows * 2, "prev_positions_ptr");
        let actions = addressed(handle.visual_actions_ptr(), rows, "visual_actions_ptr");
        let activities = addressed(handle.activities_ptr(), rows, "activities_ptr");
        let facings = addressed(handle.facings_ptr(), rows, "facings_ptr");

        assert_eq!(
            (actions[row], activities[row], facings[row]),
            (4, 8, terri_sim::render_buffer::facing::NEGATIVE_X,),
            "the append-only standing-read literals must cross the existing bridge columns"
        );
        assert_eq!(
            (positions[row * 2], positions[row * 2 + 1]),
            (ordinary_position.x, ordinary_position.y),
            "standing reading must keep the displayed body at its path tile"
        );
        assert_eq!(
            (previous[row * 2], previous[row * 2 + 1]),
            (ordinary_position.x, ordinary_position.y),
            "Load and reallocating syncs must preserve the ordinary standing position"
        );
    }

    #[test]
    fn existing_render_accessors_preserve_loaded_aquarium_and_bike_after_all_columns_grow() {
        let (source, exerciser, watcher, saddle, watcher_position) =
            handle_with_projected_aquarium_and_bike();
        let bytes = source.save_bytes();
        let hash = source.world_hash();
        let mut handle = SimHandle::new(2, 2);
        assert!(handle.load_bytes(&bytes));
        assert_eq!(
            handle.save_bytes(),
            bytes,
            "render-only aquarium and bike metadata must not enter Save V1"
        );
        assert_eq!(handle.world_hash(), hash);

        // Reallocate every render column after Load, then reacquire every
        // pointer. The shell follows the same lifetime rule after real WASM
        // linear-memory growth; retaining any view across this boundary is
        // deliberately unsupported.
        for index in 0..48 {
            handle.spawn_agent(40.0 + index as f32, 40.0, 50.0);
        }

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let positions = addressed(handle.positions_ptr(), rows * 2, "positions_ptr");
        let previous = addressed(handle.prev_positions_ptr(), rows * 2, "prev_positions_ptr");
        let actions = addressed(handle.visual_actions_ptr(), rows, "visual_actions_ptr");
        let activities = addressed(handle.activities_ptr(), rows, "activities_ptr");
        let facings = addressed(handle.facings_ptr(), rows, "facings_ptr");
        let row_of = |entity: terri_core::Entity| {
            ids.iter()
                .position(|&id| id == entity.index_u32())
                .expect("the loaded action owner remains in the live prefix")
        };
        let exercise_row = row_of(exerciser);
        let watch_row = row_of(watcher);

        assert_eq!(
            (
                actions[exercise_row],
                activities[exercise_row],
                facings[exercise_row],
            ),
            (6, 9, terri_sim::render_buffer::facing::POSITIVE_X),
            "exercise action 6 and activity 9 must cross the existing columns"
        );
        assert_eq!(
            (
                positions[exercise_row * 2],
                positions[exercise_row * 2 + 1],
                previous[exercise_row * 2],
                previous[exercise_row * 2 + 1],
            ),
            (saddle.x, saddle.y, saddle.x, saddle.y),
            "Load and reallocating syncs keep both samples planted on the saddle"
        );
        assert_eq!(
            (
                actions[watch_row],
                activities[watch_row],
                facings[watch_row],
            ),
            (7, 10, terri_sim::render_buffer::facing::POSITIVE_X),
            "watch action 7 and activity 10 must cross the existing columns"
        );
        assert_eq!(
            (
                positions[watch_row * 2],
                positions[watch_row * 2 + 1],
                previous[watch_row * 2],
                previous[watch_row * 2 + 1],
            ),
            (
                watcher_position.x,
                watcher_position.y,
                watcher_position.x,
                watcher_position.y,
            ),
            "aquarium watching must remain on the ordinary path tile"
        );
        assert!(
            actions
                .iter()
                .enumerate()
                .any(|(row, &action)| { row != exercise_row && row != watch_row && action == 0 }),
            "an unrelated row distinguishes both actions from a constant column"
        );
    }

    #[test]
    fn carrying_ptr_addresses_the_carrying_column() {
        // Same null-pointer-from-Default hazard as activities_ptr
        // above, found the same way: the sweep stubbed it and nothing
        // native noticed, because only the page reads through it. Two
        // rows with two different values - one full hand, one empty
        // sentinel - rule out a zeroed sibling as well as a null.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(2.0, 2.0, "fridge"));
        handle.spawn_agent(12.0, 2.0, 20.0);
        let carrier = {
            let world = handle.sim.world_mut();
            let mut state = world.query::<(terri_core::Entity, &terri_core::Needs)>();
            state
                .iter(world)
                .map(|(entity, _)| entity)
                .next()
                .expect("the agent was just spawned")
        };
        handle
            .sim
            .world_mut()
            .entity_mut(carrier)
            .insert(terri_core::Carrying(1));
        handle.flush_commands();

        assert_eq!(
            addressed(handle.carrying_ptr(), handle.entity_count(), "carrying_ptr"),
            vec![u32::MAX, 1],
            "carrying_ptr must address the per-row item kinds: the \
             object's hands read the sentinel and the agent carries \
             kind 1"
        );
    }

    #[test]
    fn social_labels_reports_the_shipped_vocabulary_in_index_order() {
        // The rows of the flyout drawn over a fellow sim, and the index
        // space `TalkTo::interaction` lives in - the same order-IS-the-
        // index contract `interaction_labels` carries for objects. The
        // expectation is the shipped `content/social.toml`; when the
        // vocabulary grows, this list grows with it, and that edit is
        // exactly the review this test wants a human to make.
        let handle = SimHandle::new(8, 8);
        assert_eq!(
            handle.social_labels(),
            vec!["Chat", "Fight"],
            "one label per social interaction, in pack order"
        );
    }

    /// `ids_ptr` must hand JavaScript a live view of the **id** column.
    ///
    /// Found by the mutation sweep rather than by hand: replacing this
    /// accessor with `Default::default()` - a null pointer straight into a
    /// `Uint32Array` constructor - survived every other test in this crate,
    /// because nothing on the Rust side read through it at all.
    ///
    /// **What this test covers and what it does not.** The three `u32`
    /// columns - `ids`, `kinds` and `sprites` - are the same type and the
    /// same length, so returning the wrong one compiles and type-checks.
    /// The fixture is one object plus one agent precisely so that all three
    /// hold *different* values, which is what lets this distinguish them;
    /// the assertions below therefore catch a null pointer and catch
    /// `ids_ptr` addressing either sibling array.
    ///
    /// It does **not** distinguish an entity index from a row number, because
    /// the two are equal on any world this crate can build - creating a hole
    /// in the index space needs a despawn, and that needs `bevy_ecs`, which
    /// `terri-wasm` deliberately does not depend on. That distinction is
    /// pinned one layer down instead, by
    /// `a_row_is_not_its_entity_index_once_an_index_is_freed` in
    /// `terri-sim`'s `render_buffer` tests, which can despawn. See [L47].
    #[test]
    fn ids_ptr_addresses_the_id_column_and_not_a_sibling_u32_column() {
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(1.0, 1.0, "sofa"));
        handle.spawn_agent(2.0, 2.0, 50.0);

        let rows = handle.entity_count();
        let ids = addressed(handle.ids_ptr(), rows, "ids_ptr");
        let kinds = addressed(handle.kinds_ptr(), rows, "kinds_ptr");
        let sprites = addressed(handle.sprites_ptr(), rows, "sprites_ptr");

        assert_ne!(
            ids, kinds,
            "the fixture must make the id and kind columns differ, or \
             returning the kinds array here is invisible"
        );
        assert_ne!(
            ids, sprites,
            "the fixture must make the id and sprite columns differ, or \
             returning the sprites array here is invisible"
        );
        assert_eq!(
            ids,
            vec![0, 1],
            "ids_ptr must address the entity index of each row, ascending, \
             so the object spawned first comes first - this is the number a \
             click becomes in a Select or UseObject command, and a wrong one \
             directs a different sim"
        );
    }

    #[test]
    fn sprites_ptr_addresses_the_content_resolved_atlas_indices() {
        // One object and one agent, because an all-object lot would tag
        // every row the same and could not distinguish the real array
        // from a constant. The expectations are read out of the pack so
        // a re-skin does not break this, and asserted to differ so that
        // reading them out cannot make the comparison vacuous.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(1.0, 1.0, "sofa"));
        handle.spawn_agent(2.0, 2.0, 50.0);

        // Through the sim's own `Content` resource rather than by
        // depending on `terri-data`. This crate deliberately does not
        // name that crate in its manifest, and it does not have to:
        // inherent methods on `ContentPack` are callable without naming
        // the type.
        let pack = handle.sim.world().resource::<Content>().0;
        let sofa = pack.object(pack.find("sofa").expect("shipped content has a sofa"));
        assert_ne!(
            sofa.sprite, pack.sim_sprite,
            "the sofa and the sim must draw differently or this proves nothing"
        );

        assert_eq!(
            addressed(handle.sprites_ptr(), handle.entity_count(), "sprites_ptr"),
            vec![sofa.sprite, pack.sim_sprite],
            "sprites_ptr must address the atlas index per row, sorted by \
             entity index, so the object spawned first comes first"
        );
    }

    #[test]
    fn colourways_ptr_addresses_the_column_after_growth() {
        let mut handle = SimHandle::new(96, 96);
        assert!(handle.spawn_object(1.0, 1.0, "armchair"));
        assert!(handle.set_colourway(0.0, 2.0));
        handle.sim.flush_commands();
        for index in 0..48 {
            handle.spawn_agent(20.0 + index as f32, 20.0, 50.0);
        }
        handle.sim.sync_render_buffer();
        let colourways = addressed(
            handle.colourways_ptr(),
            handle.entity_count(),
            "colourways_ptr",
        );
        assert_eq!(colourways[0], 2, "the recoloured armchair");
        assert!(
            colourways[1..].iter().all(|&colourway| colourway == 0),
            "sims carry the art as drawn"
        );
    }

    #[test]
    fn foreground_sprites_ptr_addresses_the_optional_layer_after_growth() {
        let mut handle = SimHandle::new(96, 96);
        let mut fixture = handle.sim.world().resource::<Content>().0.clone();
        let chair = fixture.find("armchair").expect("fixture armchair");
        let expected = fixture.object(fixture.find("floor_lamp").unwrap()).sprite;
        assert_ne!(expected, fixture.object(chair).sprite);
        fixture.objects[chair.0 as usize].foreground_sprite = Some(expected);
        fixture.objects[chair.0 as usize]
            .facing_foreground_sprites
            .0 = [Some(expected); 4];
        handle
            .sim
            .world_mut()
            .insert_resource(Content(Box::leak(Box::new(fixture))));
        assert!(handle.spawn_object(1.0, 1.0, "armchair"));
        for index in 0..48 {
            handle.spawn_agent(20.0 + index as f32, 20.0, 50.0);
        }

        let layers = addressed(
            handle.foreground_sprites_ptr(),
            handle.entity_count(),
            "foreground_sprites_ptr",
        );

        assert_eq!(layers[0], expected);
        assert!(
            layers[1..]
                .iter()
                .all(|&sprite| sprite == terri_sim::render_buffer::NO_FOREGROUND_SPRITE),
            "agent rows must use the absent-layer sentinel"
        );
    }

    /// Every reported legacy wall is impassable, which is the half of
    /// the old contract worth keeping.
    ///
    /// `wall_tiles` used to be read straight off the `TileGrid`, so this was
    /// true by construction and needed no test. It now reads the authored wall
    /// list, which can drift from the grid - and the drift would look like a sim
    /// detouring around nothing, or walking through a wall it can see. So the
    /// property moves from the implementation into an assertion.
    ///
    /// Subset, not equality: the grid is deliberately a superset now, because
    /// object footprints are impassable too and draw their own sprites.
    #[test]
    fn every_reported_wall_is_actually_impassable() {
        let handle = legacy_cell_handle();
        let tiles = handle.wall_tiles();
        assert!(!tiles.is_empty(), "an empty list would assert nothing");

        let grid = handle.sim.world().resource::<TileGrid>();
        for pair in tiles.chunks_exact(2) {
            let (x, y) = (pair[0] as i32, pair[1] as i32);
            assert!(
                !grid.is_walkable(x, y),
                "({x}, {y}) is drawn as a wall but the simulation would let a \
                 sim walk through it"
            );
        }
    }

    /// **No object tile is reported as a wall**, which is the half that broke.
    ///
    /// The moment footprints made furniture impassable, reading walls off the
    /// grid returned 17 tiles for the shipped lot instead of 8 - the 8 authored
    /// walls plus all 9 tiles covered by the 8 objects, one of which is the
    /// bed's second tile. The renderer would have drawn a 98 px wall sprite on
    /// top of every piece of furniture in the house.
    ///
    /// Nothing else could see it: the Rust and web tests both compared the
    /// export against the grid, which is what had changed underneath them.
    #[test]
    fn no_object_footprint_tile_is_reported_as_a_wall() {
        let handle = legacy_cell_handle();
        let walls: std::collections::BTreeSet<(u32, u32)> = handle
            .wall_tiles()
            .chunks_exact(2)
            .map(|p| (p[0], p[1]))
            .collect();
        assert_eq!(
            walls.len(),
            28,
            "the legacy wall export must not become empty"
        );

        let world = handle.sim.world();
        let pack = world.resource::<Content>().0;
        let mut covered = 0usize;
        let mut objects = world
            .try_query::<(
                &Position,
                &terri_core::SmartObject,
                Option<&terri_core::ObjectFacing>,
            )>()
            .unwrap();
        let mut object_count = 0;
        for (position, smart, facing) in objects.iter(world) {
            object_count += 1;
            let object = pack.object(smart.0);
            let footprint =
                object.footprint_at(facing.map_or(object.base_facing, |facing| facing.0));
            for dx in 0..footprint.width {
                for dy in 0..footprint.depth {
                    let tile = (
                        position.x.floor() as u32 + dx,
                        position.y.floor() as u32 + dy,
                    );
                    covered += 1;
                    assert!(
                        !walls.contains(&tile),
                        "{:?} is covered by '{}' but is drawn as a wall",
                        tile,
                        object.id
                    );
                }
            }
        }
        // The precondition: there ARE object tiles, and at least one object is
        // wider than a single tile - otherwise the multi-tile half of this is
        // untested and the whole thing could pass on an empty lot.
        assert!(
            object_count > 0 && covered > object_count,
            "expected more tiles than objects; got {covered}"
        );
    }

    #[test]
    fn wall_tiles_reports_explicit_legacy_geometry_instead_of_current_content() {
        let handle = legacy_cell_handle();
        let tiles = handle.wall_tiles();

        assert_eq!(tiles.len() % 2, 0, "the pairs must be interleaved x, y");
        let pairs: Vec<(u32, u32)> = tiles.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        assert!(
            !pairs.is_empty(),
            "the shipped lot has interior walls; an empty result means the \
             page would draw none of them"
        );

        // **Against the authored wall list, not against the grid, and this
        // assertion was inverted deliberately.**
        //
        // It used to require the export and the grid's blocked set to be
        // EQUAL, which held while walls were the only impassable thing.
        // Footprints made furniture impassable too, and the equality then
        // demanded the renderer draw a wall on every object - which is exactly
        // what it started doing, 17 tiles instead of 8. The subset direction is
        // pinned by `every_reported_wall_is_actually_impassable` and the
        // furniture direction by `no_object_footprint_tile_is_reported_as_a_wall`;
        // between them they say everything the equality used to, minus the part
        // that was wrong.
        let authored = LEGACY_WALLS.to_vec();
        assert_eq!(
            pairs, authored,
            "the export must be exactly the authored wall list, in order"
        );
        assert!(
            !authored.is_empty(),
            "the shipped lot has interior walls; an empty list would make \
             every assertion here vacuous"
        );

        // No tile twice. The old version got this from the grid scan; stated
        // directly now, because the authored list is a `Vec` and nothing
        // upstream forbids a duplicate entry.
        let unique: std::collections::BTreeSet<(u32, u32)> = pairs.iter().copied().collect();
        assert_eq!(
            unique.len(),
            pairs.len(),
            "wall_tiles must not repeat a tile"
        );
        assert_eq!(handle.wall_layout_kind(), 0);
        assert!(handle.wall_edges().is_empty());

        // **There is deliberately no doorway assertion here, and that is a
        // change from what this test used to do.**
        //
        // It used to name `(9, 2)` and require it absent, which the five-room
        // lot broke for a reason this export does not care about. The obvious
        // replacement was to FIND the doorways - tiles absent from the list
        // with entries either side - and require at least five. That was
        // written, and then noticed to be incapable of failing: `pairs` was
        // asserted equal to `pack.lot.walls` twenty lines above, so any
        // property computed from `pairs` is a property of the content, and
        // this test would be reporting on `lot.toml` rather than on the
        // export. It could only ever go red for an edit that
        // `the_shipped_lot_loads_its_walls_its_doorway_and_all_of_its_objects`
        // in terri-sim already catches with literal coordinates and a
        // reachability check.
        //
        // The doorways are load-bearing and they are pinned there. What is
        // pinned HERE is the export, and the equality above is the whole of
        // it.
    }

    #[test]
    fn shipped_edge_export_pins_all_explicit_segments_and_symmetric_collision() {
        let handle = SimHandle::from_lot();
        assert!(handle.wall_tiles().is_empty());
        assert_eq!(handle.wall_layout_kind(), 1);
        let packed = handle.wall_edges();
        assert_eq!(packed.len(), (34 + 28 + 28) * 4);
        let mut expected = Vec::new();
        for y in 0..6 {
            expected.extend([0, 8, y, u32::from(y == 2)]);
        }
        for x in 0..16 {
            expected.extend([1, x, 6, u32::from(x == 3 || x == 13)]);
        }
        for y in 6..12 {
            expected.extend([0, 6, y, u32::from(y == 9)]);
        }
        for y in 6..12 {
            expected.extend([0, 12, y, u32::from(y == 8)]);
        }
        // The house's east wall with the front door's line, then its south
        // wall ([OS-walls]).
        for y in 0..12 {
            expected.extend([0, 16, y, u32::from(y == 2)]);
        }
        for x in 0..16 {
            expected.extend([1, x, 12, 0]);
        }
        for y in 0..12 {
            expected.extend([0, 0, y, 0]);
        }
        for x in 0..16 {
            expected.extend([1, x, 0, 0]);
        }
        let mut rows: Vec<_> = expected.chunks_exact(4).map(|row| row.to_vec()).collect();
        rows.sort_by_key(|row| (row[0], row[1], row[2]));
        expected = rows.into_iter().flatten().collect();
        assert_eq!(
            packed, expected,
            "axis, coordinate, doorway and ordering are the wire contract"
        );
        let grid = handle.sim.world().resource::<TileGrid>();
        let mut solid = 0;
        let mut doors = 0;
        for edge in packed.chunks_exact(4) {
            let (x, y) = (edge[1] as i32, edge[2] as i32);
            let (from, to) = if edge[0] == 0 {
                ((x - 1, y), (x, y))
            } else {
                ((x, y - 1), (x, y))
            };
            let open = edge[3] == 1;
            assert_eq!(grid.can_cross(from, to), open);
            assert_eq!(grid.can_cross(to, from), open);
            if open {
                doors += 1;
                assert!(grid.can_step(from, to) && grid.can_step(to, from));
            } else {
                solid += 1;
            }
        }
        assert_eq!((solid, doors), (29 + 27 + 28, 5 + 1));
        assert_eq!(grid.blocked_edges().count(), 29 + 27);
    }

    /// `sim_name` is the needs panel's header. Three answers matter and
    /// each is a different row of the fixture: a household sim yields its
    /// authored name, an OBJECT yields the empty string (the kind check -
    /// a click that selected the fridge must not caption the panel
    /// "fridge"), and a stale or absurd index yields the empty string
    /// rather than trapping the module, because indices arrive from
    /// JavaScript and are hostile like every other.
    #[test]
    fn sim_name_reports_household_names_and_nothing_for_anything_else() {
        let handle = SimHandle::from_lot();
        // Through the Content resource rather than terri_data::pack():
        // terri-wasm deliberately does not depend on the content crate,
        // and the resource is the same &'static pack either way.
        let pack = handle.sim.world().resource::<Content>().0;
        assert!(
            !pack.household.is_empty(),
            "the shipped household is the fixture; empty proves nothing"
        );

        // The household spawns after the objects, in declaration order,
        // so its indices follow the placements'.
        let objects = pack.lot.placements.len() as u32;
        for (offset, member) in pack.household.iter().enumerate() {
            assert_eq!(
                handle.sim_name(objects + offset as u32),
                member.name,
                "member {offset} must answer with its authored name"
            );
        }

        assert_eq!(
            handle.sim_name(0),
            "",
            "index 0 is a placed object, and an object has no name to show"
        );
        assert_eq!(handle.sim_name(9_999), "");
        assert_eq!(handle.sim_name(u32::MAX), "");
    }

    #[test]
    fn object_name_reports_authored_furniture_names_only() {
        let handle = SimHandle::from_lot();
        let pack = handle.sim.world().resource::<Content>().0;
        let first = &pack.lot.placements[0];
        assert_eq!(
            handle.object_name_of(0),
            pack.objects[first.object.0 as usize].display_name()
        );
        let first_sim = pack.lot.placements.len() as u32;
        assert_eq!(handle.object_name_of(first_sim), "");
        assert_eq!(handle.object_name_of(u32::MAX), "");
    }

    #[test]
    fn object_identity_reaches_menu_and_catalogue_without_changing_saves() {
        let handle = SimHandle::from_lot();
        let before = handle.save_bytes();
        let pack = handle.sim.world().resource::<Content>().0;
        let rows = handle.catalogue();
        let names = handle.catalogue_names();
        let details = handle.catalogue_details();
        assert_eq!(details.len(), names.len() * 2);
        for (id, kind, model) in [
            ("laundry", "Washer-dryer", "Stackwell Duo"),
            ("armchair", "Armchair", "Standard Lounge"),
            ("dining_table", "Dining table", "Oakline Family"),
        ] {
            let def = pack.find(id).unwrap();
            let row = rows
                .chunks_exact(4)
                .position(|row| row[0] == def.0)
                .unwrap();
            assert_eq!(names[row], kind);
            assert_eq!(details[row * 2], model);
            assert!(!details[row * 2 + 1].is_empty());
            let mut query = handle
                .sim
                .world()
                .try_query::<(terri_core::Entity, &terri_core::SmartObject)>()
                .unwrap();
            let entity = query
                .iter(handle.sim.world())
                .find(|(_, object)| object.0 == def)
                .unwrap()
                .0
                .index_u32();
            assert_eq!(handle.object_name_of(entity), kind);
            assert_eq!(
                handle.object_details_of(entity),
                details[row * 2..row * 2 + 2]
            );
        }
        assert!(handle.object_details_of(u32::MAX).is_empty());
        assert_eq!(handle.save_bytes(), before);
    }

    // ---- Player commands ----------------------------------------------
    //
    // Everything below is about `enqueue_command`, which is where the
    // shell stops being a renderer and starts being an input. The bytes
    // are written as LITERALS rather than produced by `postcard::
    // to_allocvec`, and that is the load-bearing part rather than a
    // stylistic one: encoding with the same library that decodes is a
    // round trip, and a round trip is self-consistent under any encoding
    // at all ([L33]). What crosses this boundary in the browser is bytes
    // JavaScript wrote by hand, so bytes written by hand are what these
    // send. They match the golden vector in `terri_core::command`, which
    // is the one place the format is stated.

    /// `SimCommand::Select(Some(index))`: variant 0, `Option` tag 1, then
    /// the index as a varint. Single-byte indices only, which is all any
    /// of these fixtures uses.
    fn select_bytes(index: u32) -> Vec<u8> {
        assert!(index < 128, "the varint below is one byte only");
        vec![0x00, 0x01, index as u8]
    }

    /// `SimCommand::UseObject { agent, object, interaction }`: variant 1,
    /// then three varints, in that order.
    ///
    /// The interaction is a parameter rather than a hardcoded `0x00`
    /// because a fixture that always sends 0 cannot tell "the shell's
    /// chosen interaction crossed the boundary" from "the boundary
    /// substituted 0" - [L34] in the one place the whole field matters.
    fn use_object_bytes(agent: u32, object: u32, interaction: u32) -> Vec<u8> {
        assert!(
            agent < 128 && object < 128 && interaction < 128,
            "one-byte varints only"
        );
        vec![0x01, agent as u8, object as u8, interaction as u8]
    }

    /// `SimCommand::CancelIntents { agent }`: variant 2, then the agent
    /// index as a varint.
    fn cancel_intents_bytes(agent: u32) -> Vec<u8> {
        assert!(agent < 128, "the varint below is one byte only");
        vec![0x02, agent as u8]
    }

    /// The same command with `interaction: u32::MAX`, which one-byte
    /// varints cannot express.
    ///
    /// Five bytes for the index, because a 32-bit value needs five groups
    /// of seven bits and the last carries only four. Copied from the
    /// `u32::MAX` row of `command_encoding_is_pinned_by_a_golden_byte_vector`
    /// rather than computed here, which is the same rule the rest of this
    /// module follows: bytes are written by hand so that they are not a
    /// round trip through the encoder under test, and the golden vector is
    /// the single place that says what they are.
    fn use_object_bytes_saturated_interaction(agent: u32, object: u32) -> Vec<u8> {
        assert!(agent < 128 && object < 128, "one-byte varints only");
        vec![
            0x01,
            agent as u8,
            object as u8,
            0xFF,
            0xFF,
            0xFF,
            0xFF,
            0x0F,
        ]
    }

    /// How many commands are staged and not yet drained.
    fn staged(handle: &SimHandle) -> usize {
        handle.sim.world().resource::<CommandQueue>().len()
    }

    /// The staging cap the boundary actually enforces, read from the same
    /// content it read rather than restated as a literal. A number here
    /// would leave the cap test green while silently no longer testing
    /// the shipped value, from the first time anybody tunes it.
    fn command_cap(handle: &SimHandle) -> usize {
        handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .tuning
            .max_queued_commands as usize
    }

    /// The per-sim order cap enforced by the simulation drain.
    fn use_finite_intent_cap(handle: &mut SimHandle) {
        let mut pack = handle
            .sim
            .world()
            .resource::<terri_sim::Content>()
            .0
            .clone();
        pack.tuning.max_queued_intents = 10;
        handle
            .sim
            .world_mut()
            .insert_resource(terri_sim::Content(Box::leak(Box::new(pack))));
    }

    fn intent_cap(handle: &SimHandle) -> usize {
        handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .tuning
            .max_queued_intents as usize
    }

    /// Spawns an agent through the ECS rather than through
    /// `spawn_agent`, because these tests need its raw index and the
    /// export does not return one. Same fixture shape `spawn_agent`
    /// builds: hunger set, the other six satisfied.
    fn spawn_agent_at(handle: &mut SimHandle, x: f32, y: f32, hunger: f32) -> u32 {
        handle
            .sim
            .world_mut()
            .spawn((
                Agent,
                Position { x, y },
                Needs::with(NeedId::Hunger, hunger),
            ))
            .id()
            .index_u32()
    }

    #[test]
    fn a_well_formed_command_reaches_the_simulation() {
        // **The counterfactual for every rejection test below.** Without
        // it, `enqueue_command` returning `false` unconditionally - or
        // staging the command and never letting the drain see it - would
        // satisfy all of them, and the boundary would be closed rather
        // than open. This is the test that says it is open.
        //
        // Selection is what it checks, because selection is the one
        // command whose whole effect is observable through another
        // export: the shell asks with `Select` and reads back with
        // `selected_index`, which is [D-5]'s round trip.
        let mut handle = SimHandle::new(8, 8);
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        assert_eq!(
            handle.selected_index(),
            None,
            "nothing is selected until a command says so, or the \
             assertion below cannot attribute the selection to the command"
        );

        assert!(
            handle.enqueue_command(&select_bytes(agent)),
            "a well-formed Select must be accepted"
        );
        assert_eq!(
            staged(&handle),
            1,
            "an accepted command must be STAGED rather than applied; \
             applying it here would be JavaScript mutating the world, \
             which is the one thing [D-2] forbids"
        );
        assert_eq!(
            handle.selected_index(),
            None,
            "and it must not have taken effect before the tick that \
             drains it"
        );

        handle.tick();

        assert_eq!(
            handle.selected_index(),
            Some(agent),
            "the command must reach the simulation on the tick that \
             drains it"
        );
        assert_eq!(staged(&handle), 0, "and the drain must empty the queue");
    }

    #[test]
    fn flush_commands_applies_input_without_advancing_the_world() {
        let mut handle = SimHandle::new(8, 8);
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        let before_hunger = stored_hungers(&handle);
        assert!(handle.enqueue_command(&select_bytes(agent)));

        handle.flush_commands();

        assert_eq!(handle.selected_index(), Some(agent));
        assert_eq!(staged(&handle), 0, "the paused drain must empty the queue");
        assert_eq!(handle.sim_tick(), 0, "paused input must not advance time");
        assert_eq!(
            stored_hungers(&handle),
            before_hunger,
            "paused input must not run need decay"
        );
    }

    #[test]
    fn paused_flush_reports_exactly_the_order_past_the_cap_rejected_by_the_simulation() {
        let mut handle = SimHandle::new(8, 8);
        use_finite_intent_cap(&mut handle);
        assert!(handle.spawn_object(4.0, 4.0, "fridge"));
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        // Exercise an explicitly finite fixture rather than the unlimited shipped queue.
        let cap = intent_cap(&handle);

        for click in 1..=cap + 1 {
            assert!(
                handle.enqueue_command(&use_object_bytes(agent, 0, 0)),
                "click {click} must enter the command staging queue"
            );
        }
        assert_eq!(
            handle.queued_orders_of(agent),
            0,
            "the paused commands are staged until the shell flushes them"
        );

        handle.flush_commands();

        assert_eq!(handle.sim_tick(), 0, "the paused flush must not tick");
        assert_eq!(handle.queued_orders_of(agent), cap);
        assert_eq!(handle.take_intent_capacity_rejections(), 1);
        assert_eq!(
            handle.take_intent_capacity_rejections(),
            0,
            "one rejection must not be repeated on every rendered frame"
        );
    }

    /// `SimCommand::UseObjectFirst { agent, object, interaction }`: variant
    /// 5, then the same three varints as `use_object_bytes`. Written by
    /// hand for the reason the rest of this module gives ([L33]).
    fn use_object_first_bytes(agent: u32, object: u32, interaction: u32) -> Vec<u8> {
        assert!(
            agent < 128 && object < 128 && interaction < 128,
            "one-byte varints only"
        );
        vec![0x05, agent as u8, object as u8, interaction as u8]
    }

    /// `SimCommand::TalkToFirst { agent, target, interaction }`: variant 6.
    fn talk_to_first_bytes(agent: u32, target: u32, interaction: u32) -> Vec<u8> {
        assert!(
            agent < 128 && target < 128 && interaction < 128,
            "one-byte varints only"
        );
        vec![0x06, agent as u8, target as u8, interaction as u8]
    }

    /// The objects the agent at `agent` has queued, front first, as raw
    /// entity indices - what the shell's plain-versus-Queue distinction
    /// comes down to on this side of the boundary.
    fn queued_objects_of(handle: &SimHandle, agent: u32) -> Vec<u32> {
        let world = handle.sim.world();
        let mut state = world
            .try_query::<(terri_core::Entity, &terri_core::IntentQueue)>()
            .expect("IntentQueue is registered eagerly in Sim::new");
        state
            .iter(world)
            .find(|(entity, _)| entity.index_u32() == agent)
            .map(|(_, queue)| {
                queue
                    .intents()
                    .map(|intent| intent.object.index_u32())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn front_placed_orders_cross_the_boundary_and_land_ahead_of_appended_ones() {
        // Variant bytes 5 and 6 decode to the front placements and the
        // drain honours them: an appended fridge order, then a
        // front-placed bed order and a front-placed talk, leave the talk
        // first, the bed second and the fridge last.
        let mut handle = SimHandle::new(8, 8);
        assert!(handle.spawn_object(4.0, 4.0, "fridge"));
        assert!(handle.spawn_object(6.0, 6.0, "bed"));
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        let partner = spawn_agent_at(&mut handle, 1.0, 3.0, 80.0);
        let (fridge, bed) = (0, 1);

        assert!(handle.enqueue_command(&use_object_bytes(agent, fridge, 0)));
        assert!(handle.enqueue_command(&use_object_first_bytes(agent, bed, 0)));
        assert!(handle.enqueue_command(&talk_to_first_bytes(agent, partner, 0)));
        handle.flush_commands();

        assert_eq!(handle.queued_orders_of(agent), 3);
        assert_eq!(
            queued_objects_of(&handle, agent),
            vec![partner, bed, fridge],
            "each front placement lands ahead of everything before it"
        );
        assert_eq!(
            handle.take_intent_capacity_rejections(),
            0,
            "nothing was refused on a queue with room"
        );
        assert_eq!(
            handle.take_intent_displacements(),
            0,
            "and nothing fell off it"
        );
    }

    #[test]
    fn a_front_placement_onto_a_full_queue_reports_a_displacement_not_a_rejection() {
        let mut handle = SimHandle::new(8, 8);
        use_finite_intent_cap(&mut handle);
        assert!(handle.spawn_object(4.0, 4.0, "fridge"));
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        let cap = intent_cap(&handle);
        for _ in 0..cap {
            assert!(handle.enqueue_command(&use_object_bytes(agent, 0, 0)));
        }
        assert!(handle.enqueue_command(&use_object_first_bytes(agent, 0, 0)));
        handle.flush_commands();

        assert_eq!(
            handle.queued_orders_of(agent),
            cap,
            "the queue stays at the cap"
        );
        assert_eq!(
            handle.take_intent_capacity_rejections(),
            0,
            "the plain order was accepted, so nothing was refused"
        );
        assert_eq!(
            handle.take_intent_displacements(),
            1,
            "and exactly one waiting order fell off the back"
        );
        assert_eq!(
            handle.take_intent_displacements(),
            0,
            "one displacement must not be repeated on every rendered frame"
        );
    }

    #[test]
    fn flush_commands_preserves_an_in_flight_interpolation_pair() {
        let mut handle = SimHandle::new(8, 8);
        assert!(handle.spawn_object(4.0, 4.0, "sink"));
        let agent = spawn_agent_at(&mut handle, 1.0, 4.0, 0.0);
        assert!(handle.enqueue_command(&use_object_bytes(agent, 0, 0)));
        handle.tick();
        handle.tick();

        let before_previous = handle.sim.render_buffer().prev_positions.clone();
        let before_current = handle.sim.render_buffer().positions.clone();
        assert_ne!(
            before_previous, before_current,
            "the fixture must be between two movement samples before the paused flush"
        );

        handle.flush_commands();

        assert_eq!(handle.sim.render_buffer().prev_positions, before_previous);
        assert_eq!(handle.sim.render_buffer().positions, before_current);
    }

    #[test]
    fn flush_commands_refreshes_activity_metadata_without_a_tick() {
        let mut handle = SimHandle::new(8, 8);
        assert!(handle.spawn_object(4.0, 4.0, "sink"));
        let agent = spawn_agent_at(&mut handle, 3.0, 4.0, 0.0);
        assert!(handle.enqueue_command(&use_object_bytes(agent, 0, 0)));
        handle.tick();

        let row = handle
            .sim
            .render_buffer()
            .ids
            .iter()
            .position(|&index| index == agent)
            .expect("the agent must have a render row");
        assert_eq!(
            handle.sim.render_buffer().activities[row],
            terri_sim::render_buffer::activity::WASHING_HANDS,
            "the fixture must begin with visible interaction metadata"
        );

        assert!(handle.enqueue_command(&cancel_intents_bytes(agent)));
        handle.flush_commands();

        assert_eq!(handle.sim_tick(), 1, "the cancel must not run a full tick");
        assert_eq!(
            handle.sim.render_buffer().activities[row],
            terri_sim::render_buffer::activity::NONE,
            "command-only refresh must publish the cancelled activity"
        );
    }

    #[test]
    fn activities_ptr_carries_authored_handwashing_without_an_eating_alias() {
        let mut handle = SimHandle::new(8, 8);
        assert!(handle.spawn_object(4.0, 4.0, "sink"));
        let agent = spawn_agent_at(&mut handle, 3.0, 4.0, 0.0);
        assert!(handle.enqueue_command(&use_object_bytes(agent, 0, 0)));
        handle.tick();

        assert_eq!(
            addressed(
                handle.activities_ptr(),
                handle.entity_count(),
                "activities_ptr"
            ),
            vec![
                terri_sim::render_buffer::activity::NONE,
                terri_sim::render_buffer::activity::WASHING_HANDS,
            ],
            "the authored handwashing code must cross the existing WASM activity column"
        );
    }

    /// [WT-boundary]: a wall edit crosses the boundary as a preview that never
    /// writes, a staged command, and a result the drain leaves behind, and the
    /// renderer's `wall_edges` sees the new house.
    #[test]
    fn a_wall_edit_crosses_the_boundary_and_the_renderer_sees_it() {
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        handle.sim.begin_build().unwrap();
        let revision = handle.lot_revision();
        let edges_before = handle.wall_edges();
        let wall = 1.0;
        // The first interior vertical line the shipped house accepts a wall on,
        // found rather than hard-coded so a re-authored lot does not break it.
        let (x, y) = (1..16)
            .flat_map(|x| (0..12).map(move |y| (x, y)))
            .find(|&(x, y)| {
                handle.wall_edit_preview(0.0, x as f64, y as f64, wall) == 0
                    && !edges_before
                        .chunks_exact(4)
                        .any(|e| e[0] == 0 && e[1] == x && e[2] == y)
            })
            .expect("the shipped house has somewhere to put a wall");
        assert_eq!(handle.wall_edges(), edges_before, "a preview wrote");
        assert_eq!(handle.lot_revision(), revision, "a preview wrote");
        assert!(handle.last_wall_edit_result().is_empty());

        assert!(handle.set_wall_edge(0.0, x as f64, y as f64, wall));
        handle.flush_commands();
        assert_eq!(handle.last_wall_edit_result(), [0, x, y, 1, 0]);
        assert_eq!(handle.lot_revision(), revision + 1);
        let after = handle.wall_edges();
        assert_eq!(after.len(), edges_before.len() + 4);
        assert_eq!(&after[after.len() - 4..], &[0, x, y, 0]);

        // A doorway on the same line, then a refusal beyond the plot boundary.
        assert!(handle.set_wall_edge(0.0, x as f64, y as f64, 2.0));
        handle.flush_commands();
        assert_eq!(handle.last_wall_edit_result(), [0, x, y, 2, 0]);
        assert_eq!(&handle.wall_edges()[after.len() - 4..], &[0, x, y, 1]);
        let out = PlacementRefusal::OutOfBounds as u32;
        let outside = handle.lot_width() + 1;
        assert_eq!(
            handle.wall_edit_preview(0.0, outside as f64, 1.0, wall),
            out
        );
        assert!(handle.set_wall_edge(0.0, outside as f64, 1.0, wall));
        handle.flush_commands();
        assert_eq!(
            handle.last_wall_edit_result(),
            [0, outside as u32, 1, 1, out]
        );
        confirm_test_build(&mut handle);
    }

    /// [SL-shell]: a sale is previewed with its payout, staged, and reported,
    /// and an index that names nothing or is not a whole number is refused.
    #[test]
    fn a_sale_is_previewed_staged_and_reported_through_the_boundary() {
        let mut handle = SimHandle::from_lot();
        assert!(handle.last_sale_result().is_empty());
        // The first object the shipped house would sell now.
        let (object, payout) = (0..64)
            .find_map(|index| {
                let preview = handle.sale_preview(f64::from(index));
                (preview[0] == 0).then(|| (index, preview[1]))
            })
            .expect("the shipped house has something to sell");
        let (_, definition, _) =
            terri_sim::placement::object_definition(handle.sim.world(), object).unwrap();
        let price = definition.price.unwrap();
        assert_eq!(payout, terri_sim::placement::sale::sale_value(price, 0.5));
        assert!(payout > 0);
        let funds = handle.sim.world().resource::<terri_core::Funds>().0;
        assert!(handle.sell_object(f64::from(object)));
        handle.sim.flush_commands();
        assert_eq!(handle.last_sale_result(), vec![object, 0, payout]);
        assert_eq!(
            handle.sim.world().resource::<terri_core::Funds>().0,
            funds + i64::from(payout) * 100
        );
        // Gone, so the same index now names nothing: code 2 at every step.
        assert_eq!(handle.sale_preview(f64::from(object)), vec![2, 0]);
        assert!(handle.sell_object(f64::from(object)));
        handle.sim.flush_commands();
        assert_eq!(handle.last_sale_result(), vec![object, 2, 0]);
        // Not a whole number: refused at the boundary, nothing staged.
        assert_eq!(handle.sale_preview(1.5), vec![1, 0]);
        assert!(!handle.sell_object(1.5));
        assert!(!handle.sell_object(-1.0));
    }

    /// [RC-ui]: the colourways cross in content order with their shifts; a
    /// change is staged, reported and read back; and an index that names no
    /// object or colourway is refused by the drain, one that is not a whole
    /// number at the boundary.
    #[test]
    fn a_colourway_is_staged_reported_and_read_through_the_boundary() {
        let mut handle = SimHandle::from_lot();
        let pack = handle.sim.world().resource::<Content>().0;
        let names = handle.colourway_names();
        assert_eq!(names.len(), pack.colourways.len());
        assert_eq!(names[0], "As drawn");
        let shifts = handle.colourway_shifts();
        assert_eq!(shifts.len(), 3 * names.len());
        for (index, colourway) in pack.colourways.iter().enumerate() {
            assert_eq!(names[index], colourway.name);
            assert_eq!(
                shifts[3 * index..3 * index + 3],
                [colourway.hue, colourway.strength, colourway.lightness]
            );
        }
        assert!(handle.last_colourway_result().is_empty());
        let sofa = (0..64u32)
            .find(|&index| handle.object_colourway(f64::from(index)) == 0)
            .expect("the shipped house has an object");
        assert!(handle.set_colourway(f64::from(sofa), 2.0));
        handle.sim.flush_commands();
        assert_eq!(handle.last_colourway_result(), vec![sofa, 0, 2]);
        assert_eq!(handle.object_colourway(f64::from(sofa)), 2);
        let unknown = names.len() as f64;
        assert!(handle.set_colourway(f64::from(sofa), unknown));
        handle.sim.flush_commands();
        assert_eq!(
            handle.last_colourway_result(),
            vec![sofa, 17, unknown as u32]
        );
        assert_eq!(handle.object_colourway(f64::from(sofa)), 2);
        assert_eq!(handle.object_colourway(1.5), u32::MAX);
        assert_eq!(handle.object_colourway(99_999.0), u32::MAX);
        assert!(!handle.set_colourway(1.5, 1.0));
        assert!(!handle.set_colourway(f64::from(sofa), -1.0));
    }

    /// [OS-yard]: the boundary hands the shell the house's size and the yard's
    /// look from the content, and the lot it reports is the larger one.
    #[test]
    fn the_house_and_its_yard_reach_the_shell() {
        let handle = SimHandle::from_lot();
        assert_eq!((handle.lot_width(), handle.lot_height()), (20, 16));
        assert_eq!(handle.house_size(), vec![16, 12]);
        assert_eq!(handle.yard_look(), vec![65.0, 2.0, -0.22]);
        assert_eq!(handle.street_look(), vec![0.0, 0.15, -0.22]);
        assert_eq!(handle.street_column(), 19);
        // A lot whose front door has no yard beyond it has no street.
        assert_eq!(SimHandle::new(5, 4).street_column(), -1);
    }

    /// Review finding [F4] on PR 126: the spawn entry points check the grid
    /// for every edge house, a glazed one included. A sim spawned onto a
    /// blocked tile would be a world the loader then refuses.
    #[test]
    fn a_glazed_house_still_refuses_a_spawn_onto_a_blocked_tile() {
        let mut handle = SimHandle::from_lot();
        assert!(handle.set_wall_edge(0.0, 8.0, 4.0, 3.0));
        handle.flush_commands();
        assert_eq!(handle.window_lines(), vec![0, 8, 4]);
        let before = handle.entity_count();

        let grid = handle.sim.world().resource::<terri_core::TileGrid>();
        let (width, height) = (grid.width() as i32, grid.height() as i32);
        let blocked = (0..width)
            .flat_map(|x| (0..height).map(move |y| (x, y)))
            .find(|&(x, y)| !grid.is_walkable(x, y))
            .expect("the shipped house has a blocked tile");

        handle.spawn_agent(blocked.0 as f32, blocked.1 as f32, 50.0);
        assert_eq!(
            handle.entity_count(),
            before,
            "no sim stands where the grid is blocked"
        );
    }

    /// [FM-tie] in `docs/specs/2026-09-22-family.md`: a tie crosses as one
    /// fact, reads the same from either end, and is refused for somebody who
    /// is not a sim of this world.
    #[test]
    fn a_family_tie_crosses_the_boundary() {
        let mut handle = SimHandle::from_lot();
        assert!(handle.family_ties().is_empty());
        // The render rows name every entity, and a sim is one with an
        // identity; two of them is all this needs.
        handle.tick();
        let count = handle.entity_count();
        let kinds = unsafe { std::slice::from_raw_parts(handle.kinds_ptr(), count) };
        let ids = unsafe { std::slice::from_raw_parts(handle.ids_ptr(), count) };
        let mut sims: Vec<u32> = (0..count)
            .filter(|&row| kinds[row] == 0)
            .map(|row| ids[row])
            .collect();
        sims.sort_unstable();
        sims.dedup();
        assert!(sims.len() >= 2, "the shipped household has people in it");
        let (first, second) = (sims[0], sims[1]);

        // [FM-identity]: the command names entity indices and the tie
        // is stored on SimIds, which differ from them in the shipped lot,
        // so a tie keyed on the index would read back wrong here.
        let (id_first, id_second) = (handle.sim_id_of(first), handle.sim_id_of(second));
        assert_ne!((id_first, id_second), (first, second));

        // The first is the second's parent: one stored fact, from the lower.
        assert!(handle.set_family_tie(f64::from(first), f64::from(second), 1.0));
        handle.flush_commands();
        assert_eq!(
            handle.family_ties(),
            vec![
                id_first.min(id_second),
                id_first.max(id_second),
                if id_first < id_second { 1 } else { 2 }
            ]
        );
        assert_eq!(handle.last_family_tie_result(), vec![first, second, 1, 0]);

        // The tie survives a save and a load.
        let bytes = handle.save_bytes();
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&bytes));
        assert_eq!(restored.family_ties(), handle.family_ties());
        assert_eq!(restored.sim.world_hash(), handle.sim.world_hash());

        // 4 is no relation, which takes it away.
        assert!(handle.set_family_tie(f64::from(second), f64::from(first), 4.0));
        handle.flush_commands();
        assert!(handle.family_ties().is_empty());

        // Hostile or impossible arguments.
        assert!(!handle.set_family_tie(f64::from(first), f64::from(second), 5.0));
        assert!(!handle.set_family_tie(-1.0, f64::from(second), 0.0));
        assert!(!handle.set_family_tie(f64::from(first), 0.5, 0.0));
        handle.set_family_tie(f64::from(first), f64::from(first), 0.0);
        handle.flush_commands();
        assert_eq!(
            handle.last_family_tie_result()[3],
            terri_sim::placement::PlacementRefusal::InvalidInput as u32,
            "nobody is their own sibling"
        );
        assert!(handle.family_ties().is_empty());
    }

    /// [FL-command] in `docs/specs/2026-09-22-floors.md`: a covering crosses
    /// as the tile list, a repeat writes nothing, 0 lifts it, and a tile off
    /// the lot or a covering the content lacks is refused.
    #[test]
    fn a_floor_covering_crosses_the_boundary() {
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        let coverings = handle.covering_names();
        assert_eq!(coverings, ["Boards", "Tiles", "Carpet", "Outdoor patio"]);
        assert!(handle.floor_tiles().is_empty(), "nobody has painted yet");

        assert!(handle.set_floor(3.0, 2.0, 2.0));
        handle.flush_commands();
        assert_eq!(handle.floor_tiles(), vec![3, 2, 2]);
        assert_eq!(handle.last_floor_edit_result(), vec![3, 2, 2, 0]);

        // Sorted by tile, whatever order they were painted in.
        assert!(handle.set_floor(1.0, 0.0, 1.0));
        handle.flush_commands();
        assert_eq!(handle.floor_tiles(), vec![1, 0, 1, 3, 2, 2]);

        // Lifting it leaves the tile drawn by where it is.
        assert!(handle.set_floor(3.0, 2.0, 0.0));
        handle.flush_commands();
        assert_eq!(handle.floor_tiles(), vec![1, 0, 1]);

        // A tile off the lot and a covering the content does not have.
        assert_eq!(
            handle.floor_edit_preview(999.0, 0.0, 1.0),
            PlacementRefusal::OutOfBounds as u32
        );
        assert_eq!(
            handle.floor_edit_preview(1.0, 0.0, 9.0),
            PlacementRefusal::InvalidInput as u32
        );
        assert_eq!(handle.floor_edit_preview(1.0, 0.0, 3.0), 0);
        assert!(
            !handle.set_floor(1.0, 0.0, -1.0),
            "a negative is not a covering"
        );
        assert!(
            !handle.set_floor(0.5, 0.0, 1.0),
            "half a tile is not a tile"
        );

        handle.set_floor(999.0, 0.0, 1.0);
        handle.flush_commands();
        assert_eq!(
            handle.last_floor_edit_result(),
            vec![999, 0, 1, PlacementRefusal::OutOfBounds as u32]
        );
        assert_eq!(
            handle.floor_tiles(),
            vec![1, 0, 1],
            "a refusal writes nothing"
        );

        assert!(handle.set_floor(18.0, 2.0, 4.0));
        handle.flush_commands();
        assert_eq!(handle.floor_tiles(), vec![1, 0, 1, 18, 2, 4]);
        let bytes = handle.save_bytes();
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&bytes));
        assert_eq!(restored.floor_tiles(), handle.floor_tiles());
        assert_eq!(restored.save_bytes(), bytes);
    }

    /// [FL-save], and review findings [F1] to [F3] on PR 128: a painted
    /// house saves, loads and digests as one, a covering the content no
    /// longer has drops rather than refusing the save, and a payload that
    /// decoded wrong is never rescued by the compatibility pad.
    #[test]
    fn a_painted_house_saves_loads_and_digests() {
        let mut handle = SimHandle::from_lot();
        let bare = handle.sim.world_hash();
        assert!(handle.set_floor(3.0, 2.0, 3.0));
        assert!(handle.set_floor(1.0, 0.0, 1.0));
        handle.flush_commands();
        assert_eq!(handle.floor_tiles(), vec![1, 0, 1, 3, 2, 3]);

        // [F3]: painting changes the house, and so does painting elsewhere.
        let painted = handle.sim.world_hash();
        assert_ne!(painted, bare, "a painted floor changes the house");
        let mut elsewhere = SimHandle::from_lot();
        assert!(elsewhere.set_floor(3.0, 2.0, 3.0));
        assert!(elsewhere.set_floor(1.0, 1.0, 1.0));
        elsewhere.flush_commands();
        assert_ne!(
            elsewhere.sim.world_hash(),
            painted,
            "the same coverings on different tiles are different houses"
        );

        // The round trip, through the real save bytes.
        let bytes = handle.save_bytes();
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&bytes));
        assert_eq!(restored.floor_tiles(), vec![1, 0, 1, 3, 2, 3]);
        assert_eq!(restored.sim.world_hash(), painted);
        assert_eq!(restored.save_bytes(), bytes);

        // [F2]: a payload whose own bytes decoded wrong is refused, pad or
        // no pad. Flipping a length byte inside it is not a truncation.
        let mut corrupt = bytes.clone();
        let at = SAVE_HEADER_BYTES + 1;
        corrupt[at] = corrupt[at].wrapping_add(1);
        let before = restored.save_bytes();
        assert!(!restored.load_bytes(&corrupt) || restored.save_bytes() == before);
    }

    /// [FL-save]: a covering the content no longer has takes that tile's
    /// covering away rather than making the whole save unloadable.
    #[test]
    fn a_floor_naming_an_unknown_covering_drops_that_tile_only() {
        let mut handle = SimHandle::from_lot();
        assert!(handle.set_floor(2.0, 2.0, 1.0));
        handle.flush_commands();
        let mut snapshot = handle.sim.save_snapshot_v5();
        let tiles = vec![(2, 2, 1), (4, 4, 200)];
        snapshot.floors = terri_core::layout::SavedFloors::from_saved(tiles, 20, 16, 200)
            .expect("the fixture list is well formed");

        let mut live = SimHandle::from_lot();
        assert!(live.sim.load_snapshot_v5(snapshot).is_ok());
        assert_eq!(
            live.floor_tiles(),
            vec![2, 2, 1],
            "the known covering stays and the unknown one is dropped"
        );
    }

    /// [WN-state]: a window crosses as its own list, keeps no wall record,
    /// and stops a sim exactly where the wall it replaced did.
    #[test]
    fn a_window_crosses_the_boundary_and_stops_a_sim() {
        let mut handle = SimHandle::from_lot();
        assert!(handle.window_lines().is_empty());
        let walls_before = handle.wall_edges().len();
        // An interior wall of the shipped house with a clear tile on each
        // side, away from the front door: the vertical line at x 8, row 4.
        let blocked = |handle: &SimHandle| {
            !handle
                .sim
                .world()
                .resource::<terri_core::TileGrid>()
                .can_step((7, 4), (8, 4))
        };
        assert!(blocked(&handle), "the line starts as a wall");

        assert!(handle.set_wall_edge(0.0, 8.0, 4.0, 3.0));
        handle.flush_commands();
        assert_eq!(handle.window_lines(), vec![0, 8, 4]);
        assert_eq!(
            handle.wall_edges().len(),
            walls_before - 4,
            "the wall record moved to the window list rather than being kept in both"
        );
        assert!(blocked(&handle), "a window stops a person like a wall");

        // Opening the line takes the window away and lets a sim through.
        assert!(handle.set_wall_edge(0.0, 8.0, 4.0, 0.0));
        handle.flush_commands();
        assert!(handle.window_lines().is_empty());
        assert!(!blocked(&handle));

        // And glazing an open line blocks it again.
        assert!(handle.set_wall_edge(0.0, 8.0, 4.0, 3.0));
        handle.flush_commands();
        assert_eq!(handle.window_lines(), vec![0, 8, 4]);
        assert!(blocked(&handle));
    }

    /// [OS-daylight]: the daylight knobs cross as the tuning file sets them.
    #[test]
    fn the_daylight_tuning_crosses_the_boundary() {
        assert_eq!(SimHandle::from_lot().daylight_tuning(), vec![0.25, 0.2]);
    }

    /// Current door projection has no separately privileged starting line.
    #[test]
    fn the_front_door_line_crosses_the_boundary() {
        let handle = SimHandle::from_lot();
        assert!(handle.front_door_lines().is_empty());
        assert!(handle
            .interior_door_lines()
            .chunks_exact(2)
            .any(|line| line == [16, 2]));
    }

    /// [CS-command]: a move-in is staged through the boundary with its name
    /// carried whole, and the newcomer is a household member the shell can
    /// find by the returned index; an index that is not a whole number is
    /// refused there, and one past the table by the drain. The form's lists
    /// and limits come from content.
    #[test]
    fn a_move_in_is_staged_through_the_boundary() {
        let mut handle = SimHandle::from_lot();
        assert_eq!(handle.household_size(), vec![3, 6]);
        assert_eq!(handle.housemate_limits(), vec![24, 4]);
        assert_eq!(
            handle.personality_labels(),
            vec!["The correspondent", "The settled", "The flitting"]
        );
        let descriptions = handle.personality_descriptions();
        assert_eq!(descriptions.len(), 3);
        assert!(descriptions[1].starts_with("Keeps ordinary hours"));
        assert!(!handle.add_housemate("Ann", 1.5, &[]));
        assert!(!handle.add_housemate("Ann", 1.0, &[0.5]));
        assert!(handle.add_housemate("Ann", 99.0, &[]));
        handle.sim.flush_commands();
        assert_eq!(handle.last_housemate_result(), vec![3, u32::MAX, 1]);
        // Past the tuned limits, refused before it is queued.
        assert!(!handle.add_housemate(&"a".repeat(25), 1.0, &[]));
        assert!(!handle.add_housemate("Ann", 1.0, &[0.0, 1.0, 2.0, 3.0, 4.0]));
        assert!(handle.add_housemate(
            &format!("  {}  ", "a".repeat(24)),
            1.0,
            &[0.0, 1.0, 2.0, 3.0]
        ));
        handle.sim.flush_commands();
        assert_eq!(handle.last_housemate_result()[2], 2);
        assert!(handle.add_housemate("Ann Lee", 1.0, &[0.0, 5.0]));
        handle.sim.flush_commands();
        let result = handle.last_housemate_result();
        assert_eq!((result[0], result[2]), (0, 3));
        assert_eq!(handle.household_size(), vec![5, 6]);
        assert_eq!(handle.sim_name(result[1]), "Ann Lee");
    }

    /// [RC-slice-buy]: a purchase in a colourway is staged through the
    /// boundary and bought drawn in it; one that is not a whole number is
    /// refused there, and one past the table by the drain.
    #[test]
    fn a_purchase_in_a_colourway_is_staged_through_the_boundary() {
        let mut handle = SimHandle::from_lot();
        // The shipped house starts with nothing in the bank.
        handle
            .sim
            .world_mut()
            .insert_resource(terri_core::Funds::from_dollars(100_000));
        let catalogue = handle.catalogue();
        let (definition, facing) = (catalogue[0], catalogue[3]);
        let tile = (0..16u32)
            .flat_map(|y| (0..16u32).map(move |x| (x, y)))
            .find(|&(x, y)| {
                handle.purchase_preview(
                    f64::from(definition),
                    f64::from(x),
                    f64::from(y),
                    f64::from(facing),
                )[0] == 0.0
            })
            .expect("the shipped house has a free tile");
        let args = |colourway: f64| {
            (
                f64::from(definition),
                f64::from(tile.0),
                f64::from(tile.1),
                f64::from(facing),
                colourway,
            )
        };
        let (d, x, y, f, c) = args(1.5);
        assert!(!handle.buy_object_in_colourway(d, x, y, f, c));
        let (d, x, y, f, c) = args(99.0);
        assert!(handle.buy_object_in_colourway(d, x, y, f, c));
        handle.sim.flush_commands();
        assert_eq!(handle.last_purchase_result()[4], 17);
        let (d, x, y, f, c) = args(2.0);
        assert!(handle.buy_object_in_colourway(d, x, y, f, c));
        handle.sim.flush_commands();
        let result = handle.last_purchase_result();
        assert_eq!(result[4], 0);
        assert_eq!(handle.object_colourway(f64::from(result[5])), 2);
    }

    /// [BM-shell]: the catalogue columns use the same order for price,
    /// supported facings, base facing, names, and advertised needs.
    #[test]
    fn the_catalogue_lists_each_current_offer_in_pack_order() {
        let mut handle = SimHandle::from_lot();
        let mut pack = handle.sim.world().resource::<Content>().0.clone();
        let dropped = pack.find("coat_rack").unwrap().0 as usize;
        pack.objects[dropped].price = None;
        let pack = &*Box::leak(Box::new(pack));
        handle.sim.world_mut().insert_resource(Content(pack));
        let catalogue = handle.catalogue();
        let names = handle.catalogue_names();
        let needs = handle.catalogue_needs();
        let priced: Vec<_> = pack
            .objects
            .iter()
            .enumerate()
            .filter(|(index, object)| {
                *index != dropped && !matches!(object.id.as_str(), "pool" | "pool_rectangular")
            })
            .collect();
        assert_eq!(names.len(), priced.len());
        assert_eq!(needs.len(), priced.len());
        assert_eq!(catalogue.len(), 4 * priced.len());
        for (((row, name), served), (index, object)) in catalogue
            .chunks_exact(4)
            .zip(&names)
            .zip(&needs)
            .zip(priced)
        {
            let mask: u32 = terri_core::Facing::ALL
                .into_iter()
                .filter(|&f| object.supports(f))
                .map(|f| 1 << f.code())
                .sum();
            assert_eq!(
                row,
                [
                    index as u32,
                    object.price.unwrap(),
                    mask,
                    u32::from(object.base_facing.code())
                ],
                "{}",
                object.id
            );
            assert_eq!(name, object.display_name());
            assert_eq!(
                *served,
                terri_sim::usable_catalogue_needs(pack, pack.find(&object.id).unwrap()),
                "{}",
                object.id
            );
        }
        // The catalogue holds items that serve needs and items that serve
        // none, so a column shifted by a row shows above.
        assert!(needs.contains(&0));
        assert!(needs.iter().any(|&mask| mask != 0));
    }

    /// [BM-shell]: a purchase crosses the boundary as a preview that never
    /// writes, a staged command, and a result the drain leaves behind, and
    /// the renderer sees the new object.
    #[test]
    fn a_purchase_crosses_the_boundary_and_the_renderer_sees_it() {
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        handle
            .sim
            .world_mut()
            .insert_resource(terri_core::Funds::from_dollars(1_000));
        let pack = handle.sim.world().resource::<Content>().0;
        let chair = pack.find("chair").unwrap().0;
        let price = pack.objects[chair as usize].price.unwrap();
        let facing = handle
            .catalogue()
            .chunks_exact(4)
            .find(|row| row[0] == chair)
            .expect("the chair is for sale")[3];
        assert!(handle.last_purchase_result().is_empty());
        let revision = handle.lot_revision();
        let hash = handle.world_hash();
        let preview = |handle: &SimHandle, x: u32, y: u32| {
            handle.purchase_preview(chair as f64, x as f64, y as f64, facing as f64)
        };
        // The first tile the shipped house accepts a chair on, found rather
        // than hard-coded so a re-authored lot does not break it.
        let (x, y) = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .find(|&(x, y)| preview(&handle, x, y)[0] == 0.0)
            .expect("the shipped house has room for a chair");
        let shown = preview(&handle, x, y);
        assert_eq!(shown[1..6], [x as f64, y as f64, facing as f64, 1.0, 1.0]);
        assert!(shown[6] >= 0.0, "the ghost has art");
        assert_eq!(shown[7], -1.0, "a chair has no foreground layer");
        assert_eq!(handle.world_hash(), hash, "a preview wrote");
        assert_eq!(handle.lot_revision(), revision, "a preview wrote");

        let objects = handle.entity_count();
        assert!(handle.buy_object(chair as f64, x as f64, y as f64, facing as f64));
        handle.flush_commands();
        let result = handle.last_purchase_result();
        assert_eq!(result[..5], [chair, x, y, facing, 0]);
        assert_ne!(result[5], u32::MAX, "the bought object is named");
        assert!(handle.sim.render_buffer().ids.contains(&result[5]));
        assert_eq!(handle.entity_count(), objects + 1);
        assert_eq!(handle.lot_revision(), revision + 1);
        assert_eq!(handle.funds(), f64::from(1_000 - price));

        // Too dear now, read from the same result the shell reads.
        handle.sim.world_mut().insert_resource(terri_core::Funds(0));
        let dear = PlacementRefusal::CannotAfford as u32;
        assert_eq!(preview(&handle, x + 1, y)[0], f64::from(dear));
        assert!(handle.buy_object(chair as f64, (x + 1) as f64, y as f64, facing as f64));
        handle.flush_commands();
        assert_eq!(
            handle.last_purchase_result(),
            [chair, x + 1, y, facing, dear, u32::MAX]
        );
    }

    /// [RT-boundary]: a room crosses the boundary as a preview that never
    /// writes, a staged command, and a result the drain leaves behind, and the
    /// renderer's `wall_edges` sees the doorway it was built with.
    #[test]
    fn a_room_crosses_the_boundary_and_the_renderer_sees_it() {
        use terri_sim::placement::rooms::{validate_room, RoomEdit};
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        handle.sim.begin_build().unwrap();
        let revision = handle.lot_revision();
        let edges_before = handle.wall_edges();
        let hash = handle.world_hash();
        assert!(handle.last_room_result().is_empty());
        // The first one-tile room the shipped house accepts that adds walls,
        // found rather than hard-coded so a re-authored lot does not break it.
        let (x, y) = (1..11)
            .flat_map(|y| (1..15).map(move |x| (x, y)))
            .find(|&(x, y)| {
                let edit = RoomEdit {
                    x0: x,
                    y0: y,
                    x1: x,
                    y1: y,
                    doorway: None,
                };
                validate_room(handle.sim.world(), edit).is_ok_and(|plan| plan.changed)
            })
            .expect("the shipped house has room for a room");
        let corners = [x as f64, y as f64, x as f64, y as f64];
        assert_eq!(handle.room_edit_preview(&corners, &[]), [0, 1]);
        assert_eq!(handle.world_hash(), hash, "a preview wrote");
        assert_eq!(handle.lot_revision(), revision, "a preview wrote");

        // The right side of the one-tile room as its doorway.
        let door = [0.0, (x + 1) as f64, y as f64];
        assert_eq!(handle.room_edit_preview(&corners, &door), [0, 1]);
        assert!(handle.build_room(&corners, &door));
        handle.flush_commands();
        assert_eq!(handle.last_room_result(), [x, y, x, y, 0, 0, x + 1, y]);
        assert_eq!(handle.lot_revision(), revision + 1);
        let after = handle.wall_edges();
        assert!(after.len() > edges_before.len());
        assert!(
            after.chunks_exact(4).any(|e| e == [0, x + 1, y, 1]),
            "the doorway is drawn as one"
        );
        // Built, the same room would change nothing.
        assert_eq!(handle.room_edit_preview(&corners, &door), [0, 0]);

        // A doorway off the outline, read from the same result the shell reads.
        let inside = [0.0, (x + 5) as f64, y as f64];
        let invalid = PlacementRefusal::InvalidInput as u32;
        assert_eq!(handle.room_edit_preview(&corners, &inside), [invalid, 0]);
        assert!(handle.build_room(&corners, &inside));
        handle.flush_commands();
        assert_eq!(
            handle.last_room_result(),
            [x, y, x, y, invalid, 0, x + 5, y]
        );
        confirm_test_build(&mut handle);
    }

    #[test]
    fn hostile_room_numbers_are_refused_before_they_reach_the_simulation() {
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        let invalid = PlacementRefusal::InvalidInput as u32;
        let ok = [2.0, 2.0, 3.0, 3.0];
        for (corners, doorway) in [
            (vec![2.0, 2.0, 3.0], vec![]),
            (vec![2.0, 2.0, 3.0, 3.0, 4.0], vec![]),
            (vec![2.0, -2.0, 3.0, 3.0], vec![]),
            (vec![2.0, 2.5, 3.0, 3.0], vec![]),
            (vec![f64::NAN, 2.0, 3.0, 3.0], vec![]),
            (vec![2.0, 2.0, f64::INFINITY, 3.0], vec![]),
            (vec![2.0, 2.0, 3.0, 4_294_967_296.0], vec![]),
            (ok.to_vec(), vec![0.0, 2.0]),
            (ok.to_vec(), vec![0.0, 2.0, 2.0, 1.0]),
            (ok.to_vec(), vec![2.0, 2.0, 2.0]),
            (ok.to_vec(), vec![0.5, 2.0, 2.0]),
            (ok.to_vec(), vec![0.0, -1.0, 2.0]),
        ] {
            assert_eq!(
                handle.room_edit_preview(&corners, &doorway),
                [invalid, 0],
                "{corners:?} {doorway:?}"
            );
            assert!(
                !handle.build_room(&corners, &doorway),
                "{corners:?} {doorway:?}"
            );
        }
        handle.flush_commands();
        assert!(handle.last_room_result().is_empty(), "nothing was staged");
    }

    #[test]
    fn hostile_purchase_numbers_are_refused_before_they_reach_the_simulation() {
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        let invalid = f64::from(PlacementRefusal::InvalidInput as u32);
        for (definition, x, y, facing) in [
            (-1.0, 3.0, 2.0, 0.0),
            (0.5, 3.0, 2.0, 0.0),
            (f64::NAN, 3.0, 2.0, 0.0),
            (0.0, f64::INFINITY, 2.0, 0.0),
            (0.0, 3.5, 2.0, 0.0),
            (0.0, 3.0, -2.0, 0.0),
            (0.0, 3.0, 2.0, 4.0),
            (0.0, 3.0, 2.0, 257.0),
            (4_294_967_296.0, 3.0, 2.0, 0.0),
        ] {
            assert_eq!(
                handle.purchase_preview(definition, x, y, facing)[0],
                invalid,
                "({definition}, {x}, {y}, {facing})"
            );
            assert!(
                !handle.buy_object(definition, x, y, facing),
                "({definition}, {x}, {y}, {facing})"
            );
        }
        handle.flush_commands();
        assert!(
            handle.last_purchase_result().is_empty(),
            "nothing was staged"
        );
    }

    #[test]
    fn hostile_wall_edit_numbers_are_refused_before_they_reach_the_simulation() {
        use terri_sim::placement::PlacementRefusal;
        let mut handle = SimHandle::from_lot();
        let invalid = PlacementRefusal::InvalidInput as u32;
        for (axis, x, y, state) in [
            (2.0, 3.0, 2.0, 1.0),
            (-1.0, 3.0, 2.0, 1.0),
            (0.5, 3.0, 2.0, 1.0),
            // 3 is Window since [WN-state]; 4 is the first unused code.
            (0.0, 3.0, 2.0, 4.0),
            (0.0, 3.0, 2.0, f64::NAN),
            (0.0, f64::INFINITY, 2.0, 1.0),
            (0.0, 3.5, 2.0, 1.0),
            (0.0, 3.0, -2.0, 1.0),
            (0.0, 3.0, 2.0, 257.0),
            (0.0, 4_294_967_296.0, 2.0, 1.0),
        ] {
            assert_eq!(
                handle.wall_edit_preview(axis, x, y, state),
                invalid,
                "({axis}, {x}, {y}, {state})"
            );
            assert!(
                !handle.set_wall_edge(axis, x, y, state),
                "({axis}, {x}, {y}, {state})"
            );
        }
        handle.flush_commands();
        assert!(
            handle.last_wall_edit_result().is_empty(),
            "nothing was staged"
        );
    }

    #[test]
    fn malformed_command_bytes_are_rejected_rather_than_trapping_the_module() {
        // The well-formed twin of the SetWallEdge rows below, so a row can
        // only fail for the byte it changes.
        assert!(SimHandle::from_lot().enqueue_command(&[0x08, 0x00, 0x01, 0x02, 0x01]));
        // **The mutation this is written against: `unwrap` or `expect` on
        // the decode.** That compiles, ships, and survives `--release` -
        // which is what makes it worse than the [L12] `debug_assert!`
        // rather than better. A panic inside a `#[wasm_bindgen]` export
        // unwinds into a JS exception AND leaves the module trapped for
        // the rest of the page's life, so one malformed frame of input is
        // the whole game freezing rather than one click failing.
        //
        // Six shapes, because they fail at different points in the
        // decoder and a guard could plausibly catch some and not others.
        let mut handle = SimHandle::new(8, 8);
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        handle.enqueue_command(&select_bytes(agent));
        handle.tick();
        let baseline = handle.world_hash();

        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty - no variant index at all", vec![]),
            // This row read `[0x04, 0x00]` from before `TalkTo` became
            // variant 4, and then `[0x05, 0x00]` would have been the same
            // trap once `UseObjectFirst` took 5: each is a TRUNCATED valid
            // variant, still rejected, but no longer testing the unknown
            // index its label names. The row has to track the enum's edge.
            // And `[0x07, 0x00]` became a truncated `PlaceObject`,
            // `[0x08, 0x00]` a truncated `SetWallEdge`, and `[0x09, 0x00]` a
            // truncated `BuyObject`.
            // And `[0x0A, 0x00]` a truncated `BuildRoom`, `[0x0B]` a
            // `SellObject` with no object, `[0x0C, 0x00]` a `SetColourway`
            // with no colourway, `[0x0D, 0x00]` a truncated
            // `BuyObjectInColourway`, and `[0x0E, 0x00]` an `AddHousemate`
            // with an empty name and nothing after it. `[0x0F, 0x00]` then
            // became a truncated `SetFloor`, as each later append moved the
            // edge on to 23.
            (
                "variant index 30, one past the thirty SimCommand variants; \
                 also what an older shell sending a newer format looks like",
                vec![30, 0x00],
            ),
            (
                "AddHousemate missing its traits",
                vec![0x0E, 0x03, b'A', b'n', b'n', 0x01],
            ),
            (
                "BuyObjectInColourway missing its colourway",
                vec![0x0D, 0x01, 0x02, 0x03, 0x00],
            ),
            ("SellObject missing its object", vec![0x0B]),
            ("SetColourway missing its colourway", vec![0x0C, 0x01]),
            (
                "BuildRoom missing its doorway option",
                vec![0x0A, 0x01, 0x02, 0x03, 0x04],
            ),
            (
                "BuildRoom with a doorway axis past the two that exist",
                vec![0x0A, 0x01, 0x02, 0x03, 0x04, 0x01, 0x02, 0x03, 0x04],
            ),
            ("BuyObject missing its facing", vec![0x09, 0x01, 0x02, 0x03]),
            (
                "BuyObject with a facing past the four that exist",
                vec![0x09, 0x01, 0x02, 0x03, 0x04],
            ),
            (
                "SetWallEdge missing its state",
                vec![0x08, 0x00, 0x01, 0x02],
            ),
            (
                "SetWallEdge with a state past the four that exist",
                vec![0x08, 0x00, 0x01, 0x02, 0x04],
            ),
            (
                "SetWallEdge with an axis past the two that exist",
                vec![0x08, 0x02, 0x01, 0x02, 0x01],
            ),
            ("variant index 0xFF", vec![0xFF]),
            (
                "Select with its Option tag but no payload - a truncated \
                 write, or a sliced buffer",
                vec![0x00, 0x01],
            ),
            ("UseObject missing its second field", vec![0x01, 0x03]),
            (
                "UseObject with an agent and an object but no interaction, \
                 which is exactly what a shell still writing the old \
                 three-byte form sends; accepting it as interaction 0 \
                 would make the format silently two formats",
                vec![0x01, 0x03, 0x09],
            ),
            (
                "a valid SetSpeed(2) followed by junk; accepting the \
                 prefix would make the format ambiguous",
                vec![0x03, 0x02, 0xAA, 0xBB],
            ),
        ];

        for (what, bytes) in cases {
            assert!(
                !handle.enqueue_command(&bytes),
                "enqueue_command accepted {what}: {bytes:02X?}"
            );
            assert_eq!(
                staged(&handle),
                0,
                "a rejected command must leave nothing staged ({what})"
            );
        }

        assert_eq!(
            handle.world_hash(),
            baseline,
            "a rejected command must change nothing at all"
        );

        // **A rejection must not poison the handle.** On a genuinely
        // trapped module every later call throws rather than returning,
        // so these two are what tell a returned `false` apart from a
        // trap - the same role the follow-up spawn plays in
        // `spawning_an_unknown_content_id_is_rejected_rather_than_panicking`.
        assert!(
            handle.enqueue_command(&select_bytes(agent)),
            "the boundary's job is to fail one call, not to end the session"
        );
        handle.tick();
        assert_eq!(handle.selected_index(), Some(agent));
    }

    #[test]
    fn the_staging_queue_is_capped_at_the_tuned_depth_rather_than_growing_without_bound() {
        // Nothing downstream bounds this queue. `max_queued_intents`
        // bounds one sim's orders and is only ever reached by an order
        // command (`UseObject`, `TalkTo` or their front-placed twins)
        // that resolved to a live agent; every `Select`,
        // every `SetSpeed` and every command naming an index that no
        // longer exists lands here and touches no intent queue at all.
        // The commands below are deliberately of the kind that could
        // never reach the intent cap, so a test that passed because THAT
        // cap fired would be visible as a failure here.
        //
        // The queue waits until the shell invokes either a full tick or the
        // paused command boundary. This test invokes neither while filling
        // it, so the cap remains directly observable.
        //
        // Three past the cap rather than one, so a cap off by one in
        // either direction is still visible.
        let mut handle = SimHandle::new(8, 8);
        let cap = command_cap(&handle);
        assert!(cap >= 1, "a cap of zero is rejected at build time");

        let mut accepted = 0;
        for _ in 0..cap + 3 {
            if handle.enqueue_command(&select_bytes(9)) {
                accepted += 1;
            }
        }

        assert_eq!(
            accepted,
            cap,
            "exactly the first {cap} commands must be accepted; \
             {} were issued",
            cap + 3
        );
        assert_eq!(
            staged(&handle),
            cap,
            "the queue must stop at the tuned cap rather than growing \
             with every click"
        );

        // And the cap is a bound on the QUEUE rather than a latch on the
        // handle: draining makes room again. Without this, refusing every
        // command after the first burst forever would pass everything
        // above and make the game unplayable after six seconds of
        // clicking.
        handle.tick();
        assert_eq!(staged(&handle), 0, "the tick must have drained it");
        assert!(
            handle.enqueue_command(&select_bytes(9)),
            "a drained queue must accept commands again"
        );
    }

    /// The [A-11] debug trio, at the boundary they actually cross.
    /// Asymmetric personality halves per [L34]: drain heads 1.5 and
    /// satisfaction tails 0.75, so swapped halves fail rather than
    /// agree. The relationship pairs interleave in key order, and the
    /// absent cases flatten to empty exactly like needs_of.
    #[test]
    fn the_debug_trio_reports_identity_personality_and_feelings() {
        use terri_core::{Personality, Relationships, SimId};

        let mut handle = SimHandle::new(16, 16);
        let mut personality = Personality::neutral();
        personality.drain[0] = 1.5;
        personality.satisfaction[NEED_COUNT - 1] = 0.75;
        let mut feelings = Relationships::default();
        feelings.bump(SimId(9), 0.5);
        feelings.bump(SimId(2), -0.25);
        let mut ledger = terri_core::Satisfaction::from_value(0.0);
        ledger.add(6.5);
        let agent = handle
            .sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 1.0, y: 1.0 },
                Needs::all_at(NEED_MAX),
                SimId(4),
                personality,
                feelings,
                ledger,
            ))
            .id()
            .index_u32();
        let bare = handle
            .sim
            .world_mut()
            .spawn((Agent, Position { x: 2.0, y: 2.0 }, Needs::all_at(NEED_MAX)))
            .id()
            .index_u32();

        assert_eq!(handle.sim_id_of(agent), 4);
        assert_eq!(
            handle.sim_id_of(bare),
            u32::MAX,
            "no identity flattens to the in-band absent value"
        );

        // The M2e ledger crosses with the trio: a real value for the
        // sim that carries one, -1 in-band for the bare agent - the
        // same absent contract sim_id_of's MAX carries. 6.5 rather than
        // 0, so a boundary that flattened every ledger to the default
        // is visible ([L34]).
        assert_eq!(handle.satisfaction_of(agent), 6.5);
        assert_eq!(
            handle.satisfaction_of(bare),
            -1.0,
            "no ledger flattens to the in-band absent value"
        );

        let personality = handle.personality_of(agent);
        assert_eq!(personality.len(), NEED_COUNT * 2);
        assert_eq!(personality[0], 1.5, "drain rides FIRST");
        assert_eq!(
            personality[NEED_COUNT * 2 - 1],
            0.75,
            "satisfaction rides second"
        );
        assert!(handle.personality_of(bare).is_empty());

        assert_eq!(
            handle.relationships_of(agent),
            vec![2.0, -0.25, 9.0, 0.5],
            "interleaved pairs in the component's key-sorted order"
        );
        assert!(handle.relationships_of(bare).is_empty());
    }

    /// The overlay's two stall reads across the boundary, in-band
    /// empty for "nothing holds this sim" - and two sims in different
    /// states, so a boundary that ignored its index is visible.
    #[test]
    fn the_stall_reads_cross_the_boundary() {
        let mut handle = SimHandle::new(8, 8);
        let stuck = {
            let world = handle.sim.world_mut();
            let mut queue = terri_core::IntentQueue::default();
            let object = world.spawn(()).id();
            queue.push(terri_core::Intent {
                cleanup: None,
                chore: None,
                object,
                interaction: 0,
            });
            queue.push(terri_core::Intent {
                cleanup: None,
                chore: None,
                object,
                interaction: 1,
            });
            world
                .spawn((
                    terri_core::Agent,
                    terri_core::Position { x: 1.0, y: 1.0 },
                    terri_core::Blocked,
                    queue,
                ))
                .id()
                .index_u32()
        };
        let free = {
            let world = handle.sim.world_mut();
            world
                .spawn((terri_core::Agent, terri_core::Position { x: 4.0, y: 4.0 }))
                .id()
                .index_u32()
        };

        assert_eq!(handle.stall_reason_of(stuck), "waiting on something in use");
        assert_eq!(
            handle.stall_reason_of(free),
            "",
            "nothing holding it reads as the in-band empty string"
        );
        assert_eq!(handle.queued_orders_of(stuck), 2);
        assert_eq!(handle.queued_orders_of(free), 0);
    }

    /// The M2f PR 3 reads: the kind list crosses in pack order, the
    /// status line composes label, step and carried kind from content,
    /// and empty hands or no errand read as the in-band empty string.
    #[test]
    fn the_chain_status_reads_cross_the_boundary() {
        let mut handle = SimHandle::from_lot();
        let tim = (0..handle.entity_count() as u32)
            .find(|&index| handle.sim_name(index) == "Tim")
            .expect("the shipped lot houses Tim");

        assert_eq!(
            handle.item_kinds(),
            vec!["ingredients".to_string(), "dinner".to_string()],
            "minting order, straight off content/chains.toml"
        );
        assert_eq!(handle.chain_status_of(tim), "", "no errand yet");

        let entity = {
            let world = handle.sim.world_mut();
            let mut state = world.query::<(terri_core::Entity, &terri_core::SimName)>();
            state
                .iter(world)
                .find(|(_, name)| name.0 == "Tim")
                .map(|(e, _)| e)
                .expect("named above")
        };
        handle
            .sim
            .world_mut()
            .entity_mut(entity)
            .insert(terri_core::ChainState {
                chain: 0,
                step: 2,
                fumble_scale: 1.0,
            });
        assert_eq!(handle.chain_status_of(tim), "Cook breakfast - step: Cook");

        handle
            .sim
            .world_mut()
            .entity_mut(entity)
            .insert(terri_core::Carrying(0));
        assert_eq!(
            handle.chain_status_of(tim),
            "Cook breakfast - step: Cook (carrying ingredients)"
        );

        // A shift keeps the errand for later, but on the way to work, at
        // work and on the way home Tim is not doing it, so the line is
        // blank and the activity shows the shift; home again, it returns.
        let away =
            |handle: &mut SimHandle, commute: Option<terri_core::Commuting>, at_work: bool| {
                let mut person = handle.sim.world_mut().entity_mut(entity);
                person.remove::<(terri_core::Commuting, terri_core::AtWork)>();
                if let Some(commute) = commute {
                    person.insert(commute);
                }
                if at_work {
                    person.insert(terri_core::AtWork {
                        remaining_ticks: 60,
                    });
                }
            };
        away(&mut handle, Some(terri_core::Commuting::Outbound), false);
        assert_eq!(handle.chain_status_of(tim), "", "on the way to work");
        away(&mut handle, None, true);
        assert_eq!(handle.chain_status_of(tim), "", "at work");
        away(&mut handle, Some(terri_core::Commuting::Inbound), false);
        assert_eq!(handle.chain_status_of(tim), "", "on the way home");
        away(&mut handle, None, false);
        assert_eq!(
            handle.chain_status_of(tim),
            "Cook breakfast - step: Cook (carrying ingredients)",
            "home again, the kept errand shows"
        );
    }

    /// The M2e PR 3 overlay reads, against the SHIPPED lot so the pack
    /// lookups (labels, kinds, career) resolve real content: Tim
    /// wears low spirits and holds the office job, Bill wears the
    /// devotee disposition and holds nothing, and the household opens
    /// broke.
    #[test]
    fn the_career_and_trait_reads_cross_the_boundary() {
        let mut handle = SimHandle::from_lot();
        // Entity indices are dense from zero at spawn, so a bounded
        // scan by name needs no buffer sync.
        let index_of = |name: &str| {
            (0..handle.entity_count() as u32)
                .find(|&index| handle.sim_name(index) == name)
                .unwrap_or_else(|| panic!("the shipped lot houses {name}"))
        };
        let tim = index_of("Tim");
        let bill = index_of("Bill");

        // Zero at move-in AND a nonzero read-through, because a funds()
        // stubbed to 0.0 satisfies the first alone - the sweep found
        // exactly that mutant surviving.
        // A new household moves in with its starting funds, $400
        // ([WB-rulings] ruling 18).
        assert_eq!(handle.funds(), 400.0, "move-in day, before any shift");
        handle.sim.world_mut().resource_mut::<terri_core::Funds>().0 = 260 * 100;
        assert_eq!(handle.funds(), 260.0, "the boundary reads the ledger");
        handle.sim.world_mut().resource_mut::<terri_core::Funds>().0 = 0;
        assert_eq!(handle.career_of(tim), "Office clerk");
        assert_eq!(
            handle.career_of(bill),
            "",
            "the unemployed read as the empty string, sim_name's contract"
        );

        let labels = handle.trait_labels();
        let kinds = handle.trait_kinds();
        assert_eq!(
            labels.len(),
            kinds.len(),
            "labels and kinds are two columns of one table"
        );
        // Tim wears three ([TL-household]), and the pairs come back in pack
        // order whatever order household.toml wrote them in: the condition
        // she always had, then a disposition, then a capability. A
        // disposition carries no state, so its slot reads zero.
        let worn = handle.traits_of(tim);
        assert_eq!(worn.len(), 6, "one trait is one (index, state) pair");
        let described: Vec<(&str, &str, f32)> = worn
            .chunks_exact(2)
            .map(|pair| {
                let which = pair[0] as usize;
                (labels[which].as_str(), kinds[which].as_str(), pair[1])
            })
            .collect();
        assert_eq!(
            described,
            [
                ("Low spirits", "condition", 0.6),
                ("Bookworm", "disposition", 0.0),
                ("Out of shape", "capability", 0.42),
            ],
            "the authored start severity and start level ride as state"
        );
    }

    #[test]
    fn mood_boundary_keeps_scores_and_labels_aligned_in_causal_order() {
        let mut handle = SimHandle::new(12, 12);
        let condition_index = handle
            .sim
            .trait_kinds()
            .iter()
            .position(|kind| *kind == "condition")
            .expect("the shipped pack carries a condition") as u32;
        let subject = handle
            .sim
            .world_mut()
            .spawn((
                Agent,
                SimId(50),
                SimName("Subject".to_string()),
                Position { x: 1.0, y: 1.0 },
                Needs::all_at(50.0),
                terri_sim::need_mood::NeedMood(-222_000),
                Traits::from_entries(vec![(condition_index, 0.6)]),
                Relationships::default(),
            ))
            .id();
        // Spawn id 5 before id 2 so query order and required SimId order
        // disagree. The boundary must preserve the simulation's ordering.
        handle.sim.world_mut().spawn((
            Agent,
            SimId(5),
            SimName("Alice".to_string()),
            Position { x: 1.0, y: 1.0 },
            Needs::all_at(50.0),
        ));
        handle.sim.world_mut().spawn((
            Agent,
            SimId(2),
            SimName("Bob".to_string()),
            Position { x: 3.0, y: 1.0 },
            Needs::all_at(50.0),
        ));
        {
            let mut relationships = handle
                .sim
                .world_mut()
                .get_mut::<Relationships>(subject)
                .expect("subject carries directional feelings");
            relationships.bump(SimId(5), 0.5);
            relationships.bump(SimId(2), -0.8);
        }

        let scores = handle.mood_snapshot_of(subject.index_u32());
        let labels = handle.mood_summary_of(subject.index_u32());
        assert_eq!(
            labels,
            vec![
                "Miserable",
                "Mood from needs",
                "Low spirits",
                "Uneasy around Bob",
                "Comforted by Alice",
                "No assigned bed",
            ]
        );
        assert_eq!(scores.len(), labels.len(), "the boundary columns align");
        let expected = [-75.0, -37.0, -18.0, -6.0, 6.0, -20.0];
        for (index, (actual, expected)) in scores.iter().zip(expected).enumerate() {
            assert!(
                (*actual - expected).abs() < 1e-5,
                "score slot {index} read {actual}, expected {expected}"
            );
        }
    }

    #[test]
    fn mood_boundary_preserves_fractional_need_mood_and_empty_absence() {
        let mut handle = SimHandle::new(8, 8);
        let mut needs = Needs::all_at(50.0);
        needs.set(NeedId::Hunger, 0.0);
        let subject = handle
            .sim
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, needs))
            .id();
        let non_sim = handle
            .sim
            .world_mut()
            .spawn((Position { x: 2.0, y: 2.0 }, Needs::all_at(50.0)))
            .id();
        let stale = handle
            .sim
            .world_mut()
            .spawn((Agent, Position { x: 3.0, y: 3.0 }, Needs::all_at(50.0)))
            .id();
        let stale_index = stale.index_u32();
        assert!(handle.sim.world_mut().despawn(stale));

        assert_eq!(handle.mood_summary_of(subject.index_u32()), vec!["Okay"]);
        assert_eq!(handle.mood_snapshot_of(subject.index_u32()), vec![0.0]);
        handle.tick();
        assert_eq!(
            handle.mood_summary_of(subject.index_u32()),
            vec!["Okay", "Mood from needs"]
        );
        // PR #392 raised empty-need mood loss in content/tuning.toml to 30 hundredths per hour.
        assert_eq!(
            handle.mood_snapshot_of(subject.index_u32()),
            vec![-30.0 / 6000.0; 2]
        );
        assert!(handle.mood_summary_of(non_sim.index_u32()).is_empty());
        assert!(handle.mood_snapshot_of(non_sim.index_u32()).is_empty());
        assert!(handle.mood_summary_of(stale_index).is_empty());
        assert!(handle.mood_snapshot_of(stale_index).is_empty());
        assert!(handle.mood_summary_of(u32::MAX).is_empty());
        assert!(handle.mood_snapshot_of(u32::MAX).is_empty());
    }

    #[test]
    fn needs_of_reports_the_seven_levels_of_the_entity_the_index_names() {
        // The need-bar panel's whole input. [D-5] says the DOM renders
        // simulation state and owns none of it, so this is read every
        // frame rather than cached, and it has to be readable for an
        // arbitrary raw index because a raw index is all the shell has.
        //
        // The levels are made pairwise DISTINCT before the read, so an
        // implementation returning a constant array, or one need's level
        // seven times, is visible. A fixture where every level agreed
        // could not tell those apart ([L34]).
        let mut handle = SimHandle::new(16, 16);
        let mut needs = Needs::all_at(NEED_MAX);
        for (offset, id) in NeedId::ALL.into_iter().enumerate() {
            needs.set(id, 10.0 + offset as f32);
        }
        let agent = handle
            .sim
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, needs))
            .id()
            .index_u32();

        let levels = handle.needs_of(agent);
        assert_eq!(
            levels.len(),
            NEED_COUNT,
            "all seven levels must cross, in NeedId index order"
        );
        for (offset, _) in NeedId::ALL.into_iter().enumerate() {
            assert_eq!(
                levels[offset],
                10.0 + offset as f32,
                "slot {offset} must carry the need at that NeedId index; \
                 a transposed or constant array is what this catches"
            );
        }
    }

    #[test]
    fn needs_of_returns_an_empty_array_for_an_index_with_no_needs_to_report() {
        // Three ways an index can have nothing to show, and all three
        // must answer the same harmless way rather than panicking: the
        // panel draws no bars. A stale index is the hostile one - it is
        // what a click on a sim that despawned between the frame and the
        // handler looks like - and an object index is the ordinary one,
        // because a fridge has no needs and the shell cannot tell a
        // fridge from a sim by its number alone.
        //
        // The live agent is asserted non-empty in the same test, so
        // "returns empty" cannot be satisfied by an accessor that returns
        // empty for everything.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(2.0, 2.0, "fridge"));
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 40.0);
        let object = agent - 1;

        assert_eq!(
            handle.needs_of(agent).len(),
            NEED_COUNT,
            "the live sim must report levels, or every assertion below is \
             satisfied by an accessor that reports nothing for anything"
        );
        assert!(
            handle.needs_of(object).is_empty(),
            "a smart object has no needs; the panel must draw nothing \
             rather than seven zeroes, which would read as a desperate sim"
        );
        assert!(
            handle.needs_of(9_999).is_empty(),
            "an index past anything ever allocated must be ignored"
        );
        assert!(
            handle.needs_of(u32::MAX).is_empty(),
            "and so must u32::MAX, which is where a clamp or a wrap would \
             show"
        );
    }

    #[test]
    fn interaction_labels_report_the_named_objects_own_interactions() {
        // **The flyout's entire input.** The menu builds one row per entry
        // and the row's position is `Intent::interaction`, so an export
        // that reported the wrong object's list would label a verb with
        // another object's wording and still accept the click.
        //
        // TWO objects, with DIFFERENT labels, and both are asserted. An
        // export returning "the first object's interactions" satisfies a
        // single-object fixture, and so does one returning a constant;
        // that is [L34] wearing the flyout's costume.
        //
        // The expectations are read out of the pack rather than written as
        // literals, so re-wording a label in content/objects.toml does not
        // break this - and they are asserted to DIFFER, so reading them out
        // cannot make the comparison vacuous.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(1.0, 1.0, "fridge"));
        assert!(handle.spawn_object(3.0, 1.0, "toilet"));
        let (fridge, toilet) = (0, 1);

        let pack = handle.sim.world().resource::<Content>().0;
        let authored = |id: &str| -> Vec<String> {
            pack.object(pack.find(id).expect("shipped content declares it"))
                .interactions
                .iter()
                .map(|act| act.label.clone())
                .collect()
        };
        assert_ne!(
            authored("fridge"),
            authored("toilet"),
            "the two objects must be labelled differently, or this test \
             cannot see an export that ignores which one was named"
        );
        assert!(
            !authored("fridge").is_empty(),
            "an object with no interactions would make every assertion \
             below satisfied by an export that returns nothing"
        );

        // The fridge's rows are its interactions THEN its chains -
        // [K5]'s mapping, which is what makes row 1 the dinner without
        // the wire changing. The toilet advertises no chain, so its
        // list is its interactions alone.
        let mut fridge_rows = authored("fridge");
        fridge_rows[1] = "Cook breakfast".to_string();
        assert_eq!(handle.interaction_labels(fridge), fridge_rows);
        assert_eq!(handle.interaction_labels(toilet), authored("toilet"));

        // And the labels are the AUTHORED wording rather than the
        // interaction ids they fall back to. Shipped content labels every
        // interaction, so an implementation that reported `act.id` would
        // reach here with `grab_snack` and the menu would show a
        // placeholder for the rest of the game's life.
        assert_ne!(
            handle.interaction_labels(fridge),
            pack.object(pack.find("fridge").expect("shipped"))
                .interactions
                .iter()
                .map(|act| act.id.clone())
                .collect::<Vec<_>>(),
            "shipped content must label its interactions with something \
             other than their ids, or the fallback and the label are \
             indistinguishable here"
        );
    }

    #[test]
    fn interaction_labels_are_empty_for_anything_that_is_not_a_smart_object() {
        // Three ways an index has no interactions to offer, all of which
        // must answer the same harmless way rather than panicking: a sim,
        // which carries no `SmartObject`; an index past anything ever
        // allocated, which is what a right click on a despawned entity
        // looks like; and `u32::MAX`, where a clamp or a wrap would show.
        //
        // The live object is asserted non-empty in the same test, so
        // "returns empty" cannot be satisfied by an export that returns
        // empty for everything - the [L51] rule, one must-be-positive case
        // beside the must-be-negative ones.
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(2.0, 2.0, "fridge"));
        let agent = spawn_agent_at(&mut handle, 1.0, 1.0, 40.0);
        let object = agent - 1;

        assert!(
            !handle.interaction_labels(object).is_empty(),
            "the live object must report its interactions, or every \
             assertion below is satisfied by an export that reports \
             nothing for anything"
        );
        assert!(
            handle.interaction_labels(agent).is_empty(),
            "a sim offers no interactions; the flyout must not draw rows \
             for one, and it cannot tell a sim from an object by index"
        );
        assert!(
            handle.interaction_labels(9_999).is_empty(),
            "an index past anything ever allocated must be ignored"
        );
        assert!(
            handle.interaction_labels(u32::MAX).is_empty(),
            "and so must u32::MAX, which is where a clamp or a wrap would \
             show"
        );
    }

    #[test]
    fn need_names_label_the_slots_needs_of_returns_in_the_same_order() {
        // The two exports are a PAIR, and this is the only place the
        // pairing is checkable: the panel puts name `i` on level `i`, so
        // an ordering that disagreed between them would draw seven
        // correct numbers under seven wrong labels. Nothing renders
        // wrong, nothing errors, and every reading of the panel is off
        // by however far the lists have slipped.
        //
        // So this does not assert a literal list of names. A literal
        // list is a third copy that agrees with `need_names` by
        // construction and says nothing about `needs_of`. It sets each
        // need to a level that identifies its own INDEX and reads the
        // pair back together.
        let mut handle = SimHandle::new(16, 16);
        // A level per slot that no other slot shares, so a `needs_of`
        // returning one need's level seven times, or a constant array,
        // cannot agree with the labels by accident ([L34]).
        let mut needs = Needs::all_at(NEED_MAX);
        for (offset, id) in NeedId::ALL.into_iter().enumerate() {
            needs.set(id, 10.0 + offset as f32);
        }
        let agent = handle
            .sim
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, needs))
            .id()
            .index_u32();

        let names = handle.need_names();
        assert_eq!(
            names.len(),
            NEED_COUNT,
            "one label per need, or a bar goes unlabelled"
        );

        let levels = handle.needs_of(agent);
        assert_eq!(levels.len(), names.len());
        for (offset, id) in NeedId::ALL.into_iter().enumerate() {
            assert_eq!(
                names[offset],
                id.as_str(),
                "slot {offset} must be labelled with the need whose level \
                 needs_of puts there"
            );
            assert_eq!(
                levels[offset],
                10.0 + offset as f32,
                "slot {offset} must carry that need's level, or the two \
                 lists agree with each other and with nothing else"
            );
        }
    }

    #[test]
    fn need_max_is_the_level_a_satisfied_need_actually_reaches() {
        // Not `assert_eq!(handle.need_max(), 100.0)`, which is a second
        // copy of the constant agreeing with the first ([L29] again).
        // What the panel needs is that a need CANNOT exceed this, because
        // it is the denominator every bar is drawn against. So the check
        // is behavioural: fill a need past any plausible ceiling and read
        // back where it landed.
        let handle = SimHandle::new(8, 8);
        let ceiling = handle.need_max();

        let mut needs = Needs::all_at(NEED_MIN);
        needs.fill(NeedId::Hunger, ceiling * 10.0);
        assert_eq!(
            needs.get(NeedId::Hunger),
            ceiling,
            "a need saturates at what need_max reports, or every bar is \
             drawn against the wrong denominator"
        );
        assert!(ceiling > 0.0, "a ceiling of zero divides every bar by zero");
    }

    #[test]
    fn need_bar_refresh_ms_reports_the_authored_knob_rather_than_a_constant() {
        // This knob is read by NOTHING in the workspace - the shell reads
        // it across this boundary - so [L29] applies in full: its only
        // observable is this export. Without this test, a boundary that
        // returned a hardcoded 100 would be indistinguishable from one
        // that read the pack, and the tuning file would have stopped
        // being the knob's home the moment somebody edited it.
        //
        // So it is asserted CAUSALLY rather than by equality against the
        // shipped number. Comparing the export to the pack's own field
        // would pass for a body that returned the literal 100, since the
        // shipped knob IS 100; comparing it to the literal 100 would pass
        // for the same body even more easily. Both are the coincidence
        // docs/testing-protocol.md rule 3 warns about.
        //
        // Instead the world is pointed at a pack with a different value
        // and the export must MOVE. `Content` is a resource rather than a
        // direct call into `terri_data` precisely so a test can do this.
        let mut handle = SimHandle::from_lot();
        let shipped = handle.need_bar_refresh_ms();
        assert_ne!(
            shipped, 0,
            "the shipped value must not be zero, or the panel reads every \
             frame and the throttle this knob exists for does nothing"
        );

        // A value no other knob in the pack holds, so an export reading
        // its neighbour would report the neighbour's unchanged number.
        const RETUNED: u32 = 4_242;
        assert_ne!(shipped, RETUNED);
        let mut retuned = handle.sim.world().resource::<Content>().0.clone();
        retuned.tuning.need_bar_refresh_ms = RETUNED;
        // Leaked because `Content` holds a `&'static` - the shipped pack
        // is embedded and deserialised once. One leak in one test process
        // is the whole cost.
        handle
            .sim
            .world_mut()
            .insert_resource(Content(Box::leak(Box::new(retuned))));

        assert_eq!(
            handle.need_bar_refresh_ms(),
            RETUNED,
            "the boundary must report the pack's knob, not a constant of \
             its own and not a neighbouring field"
        );
    }

    #[test]
    fn selected_index_tracks_the_selection_the_simulation_holds() {
        // [D-5]'s round trip in full: the shell asks with a command and
        // reads the answer back out of the simulation, so a replay
        // reproduces the selection rather than the DOM remembering it.
        //
        // TWO agents, because an accessor returning "the first agent" or
        // "the only agent" would satisfy a single-agent fixture. And the
        // clear is asserted as well, because `Select(None)` is a separate
        // arm from a stale index and the two must not be conflated - one
        // clears, the other leaves the selection alone.
        let mut handle = SimHandle::new(16, 16);
        let first = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        let second = spawn_agent_at(&mut handle, 3.0, 1.0, 80.0);
        assert_ne!(first, second);

        assert!(handle.enqueue_command(&select_bytes(second)));
        handle.tick();
        assert_eq!(
            handle.selected_index(),
            Some(second),
            "the sim the command named must be the one reported, not \
             whichever the query yields first"
        );

        assert!(handle.enqueue_command(&select_bytes(first)));
        handle.tick();
        assert_eq!(
            handle.selected_index(),
            Some(first),
            "and selecting another must move it rather than leaving two \
             marked, which is a state the shell cannot render"
        );

        // `Select(None)`: variant 0, Option tag 0, no payload.
        assert!(handle.enqueue_command(&[0x00, 0x00]));
        handle.tick();
        assert_eq!(
            handle.selected_index(),
            None,
            "Select(None) must clear, or the player cannot deselect at all"
        );
    }

    #[test]
    fn a_directed_sim_overrides_what_it_would_have_chosen_for_itself() {
        // **The end-to-end claim of the whole milestone, measured through
        // the boundary rather than inside the simulation.** [D-3] says a
        // player-issued intent beats autonomy, and the simulation-side
        // test for that lives in `terri_sim::systems::command`. This one
        // exists because that test cannot see the boundary: every
        // assertion it makes would still hold with `enqueue_command`
        // returning `false` for every byte it is given.
        //
        // The sim is HUNGRY and the two objects advertise different
        // needs. Measure autonomy's eastward first step before directing
        // it at the BED; a script whose commands agree
        // with autonomy proves nothing ([L36]).
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(2.0, 8.0, "bed"));
        assert!(handle.spawn_object(11.0, 8.0, "fridge"));
        let bed = 0;
        let agent = spawn_agent_at(&mut handle, 8.0, 8.0, 0.0);
        assert!(handle.spawn_object(13.0, 8.0, "counter"));
        assert_eq!(
            (bed, agent),
            (0, 2),
            "the assertions below read the render buffer by row, and rows \
             are sorted by entity index"
        );

        // What the sim does when nothing tells it otherwise, measured
        // rather than assumed. Without this the assertion below could be
        // describing autonomy's own choice.
        let mut autonomous = SimHandle::new(16, 16);
        assert!(autonomous.spawn_object(2.0, 8.0, "bed"));
        assert!(autonomous.spawn_object(11.0, 8.0, "fridge"));
        spawn_agent_at(&mut autonomous, 8.0, 8.0, 0.0);
        assert!(autonomous.spawn_object(13.0, 8.0, "counter"));
        autonomous.tick();
        let autonomous_x = addressed(
            autonomous.positions_ptr(),
            autonomous.entity_count() * 2,
            "positions_ptr",
        )[agent as usize * 2];
        assert!(
            autonomous_x > 8.0,
            "the control must first choose the fridge"
        );
        let undirected = autonomous.world_hash();

        assert!(handle.enqueue_command(&use_object_bytes(agent, bed, 0)));
        handle.tick();

        assert_ne!(
            handle.world_hash(),
            undirected,
            "the directed run must reach a different world from the \
             undirected one; equal digests mean the command never reached \
             the simulation and this test would pass with the whole \
             boundary sealed shut"
        );

        // And it walks WEST, towards the bed, rather than east towards
        // the fridge autonomy wanted. The digest inequality above cannot
        // say which way it went; this can.
        for _ in 0..20 {
            handle.tick();
        }
        assert_eq!(handle.entity_count(), 4);
        let rows = addressed(
            handle.positions_ptr(),
            handle.entity_count() * 2,
            "positions_ptr",
        );
        let x = rows[agent as usize * 2];
        assert!(
            x < 8.0,
            "a sim directed at the bed at x=2 must move towards it; it is \
             at x={x}, which is towards the fridge it would have chosen \
             for itself"
        );
    }

    /// Directs `agent` at `object` with `interaction`, runs `ticks` whole
    /// ticks, and returns how far east or west the sim got.
    ///
    /// Shared by the two runs the test below compares so that the only
    /// difference between them is the interaction index. A second
    /// hand-written fixture would be the place a stray extra tick or a
    /// different hunger crept in, and the whole claim is an inequality
    /// between two runs.
    fn directed_x(command: &[u8], agent: u32, ticks: u32) -> f32 {
        let mut handle = SimHandle::new(16, 16);
        assert!(handle.spawn_object(2.0, 8.0, "bed"));
        assert!(handle.spawn_object(11.0, 8.0, "fridge"));
        assert_eq!(
            spawn_agent_at(&mut handle, 8.0, 8.0, 20.0),
            agent,
            "the caller names the agent by literal index"
        );
        assert!(handle.spawn_object(13.0, 8.0, "counter"));
        let entity = {
            let world = handle.sim.world_mut();
            world
                .query::<terri_core::Entity>()
                .iter(world)
                .find(|entity| entity.index_u32() == agent)
                .unwrap()
        };
        let mut needs = terri_core::Needs::all_at(100.0);
        needs.set(terri_core::NeedId::Hunger, 0.0);
        handle
            .sim
            .world_mut()
            .entity_mut(entity)
            .insert((needs, terri_core::SelfPreservation(100)));
        assert!(
            handle.enqueue_command(command),
            "the command must be accepted, or the two runs differ in \
             whether anything was sent rather than in the index"
        );
        for _ in 0..ticks {
            handle.tick();
        }
        let rows = addressed(
            handle.positions_ptr(),
            handle.entity_count() * 2,
            "positions_ptr",
        );
        rows[agent as usize * 2]
    }

    #[test]
    fn an_interaction_index_the_object_does_not_have_is_dropped_rather_than_clamped_or_trapping() {
        // **The interaction index is hostile input, exactly like the two
        // entity indices beside it** (docs/testing-protocol.md rule 8).
        // JavaScript writes all three, and `u32::MAX` is what a bug, a
        // stale menu, or someone typing into the console produces. Three
        // separate wrong answers are possible here and this rules out all
        // three:
        //
        //   - **a panic.** Nothing downstream indexes with this number
        //     until `serve_intents` has checked it, but a range check
        //     added here later "for safety" that used `expect` would trap
        //     the module for the rest of the page's life.
        //   - **a rejection at the boundary.** A well-formed command
        //     naming an index the content pack does not have is precisely
        //     what a saved command log replayed against a newer pack looks
        //     like, and `enqueue_command` deliberately leaves that to the
        //     drain rather than keeping a second, weaker copy of the rule -
        //     the same reasoning it applies to a stale entity index.
        //   - **a silent clamp.** This is the dangerous one, because it
        //     looks like it works: `min(interaction, len - 1)` or an
        //     `unwrap_or(0)` anywhere on the path would turn "use the verb
        //     that does not exist" into "use the first verb", so a shell
        //     bug would silently feed the sim instead of doing nothing.
        //
        // The clamp is what the two runs below distinguish, and nothing
        // cheaper can: interaction 0 IS a real interaction on the bed, so
        // a clamped `u32::MAX` and an honest 0 produce the same world.
        // Only comparing them says which happened.
        const TICKS: u32 = 20;
        let agent = 2;

        let honest = directed_x(&use_object_bytes(agent, 0, 0), agent, TICKS);
        assert!(
            honest < 8.0,
            "interaction 0 must send the sim WEST to the bed at x=2, or \
             the comparison below is between two sims that both ignored \
             their orders; it is at x={honest}"
        );

        let saturated = directed_x(
            &use_object_bytes_saturated_interaction(agent, 0),
            agent,
            TICKS,
        );
        assert!(
            saturated > 8.0,
            "an interaction the bed does not have must be DROPPED, leaving \
             the sim free to walk east to the fridge its hunger wanted; at \
             x={saturated} it went to the bed instead, which is the silent \
             clamp"
        );

        // And the module is still alive afterwards. On a genuinely trapped
        // module every later call throws rather than returning, so a test
        // that only measured positions could not tell a dropped intent
        // from a wasm trap that happened after the last tick.
        let mut handle = SimHandle::new(8, 8);
        let live = spawn_agent_at(&mut handle, 1.0, 1.0, 80.0);
        assert!(handle.enqueue_command(&use_object_bytes_saturated_interaction(live, 9)));
        handle.tick();
        assert!(
            handle.enqueue_command(&select_bytes(live)),
            "the boundary's job is to fail one command, not to end the \
             session"
        );
        handle.tick();
        assert_eq!(handle.selected_index(), Some(live));
    }

    #[test]
    fn prev_positions_ptr_addresses_the_frame_before_the_last_sync() {
        // Two frames with DIFFERENT coordinates. On a first sync prev is
        // seeded from the current frame, so a single-frame test would be
        // unable to tell `prev_positions_ptr` from `positions_ptr` - both
        // hypotheses predict the same numbers, per testing-protocol rule 7.
        //
        // The second frame is produced by syncing directly rather than by
        // ticking, which keeps this test about the pointer instead of
        // about what the systems do to an idle agent.
        let mut handle = SimHandle::new(16, 16);
        handle.spawn_agent(1.0, 1.0, 80.0);

        let mut state = handle.sim.world_mut().query::<&mut Position>();
        for mut position in state.iter_mut(handle.sim.world_mut()) {
            position.x = 5.0;
            position.y = 7.0;
        }
        handle.sim.sync_render_buffer();

        let rows = handle.entity_count() * 2;
        assert_eq!(
            addressed(handle.prev_positions_ptr(), rows, "prev_positions_ptr"),
            vec![1.0, 1.0],
            "prev_positions_ptr must address the frame before the last sync; \
             the renderer interpolates from it towards the current frame"
        );
        assert_eq!(
            addressed(handle.positions_ptr(), rows, "positions_ptr"),
            vec![5.0, 7.0],
            "the two pointers must address different buffers; aliasing them \
             would interpolate every entity from itself and freeze motion"
        );
    }
}

#[cfg(test)]
mod instinct_boundary_tests {
    use super::*;

    #[test]
    fn self_preservation_seed_halves_and_projection_match_sim() {
        let handle = SimHandle::from_lot_with_seed(0x89ab_cdef, 0x1234_5678);
        let expected = Sim::new_from_shipped_lot_with_seed(0x1234_5678_89ab_cdef);
        assert_eq!(handle.world_hash(), expected.world_hash());
        for (person, instinct) in expected.save_snapshot_v5().self_preservation {
            assert_eq!(handle.self_preservation_of(person), f64::from(instinct));
        }
        assert_eq!(handle.self_preservation_of(0), -1.0);
        assert_eq!(handle.self_preservation_of(u32::MAX), -1.0);
    }

    #[test]
    fn self_preservation_boundary_rejects_nonintegers_and_outside_range() {
        let mut handle = SimHandle::from_lot();
        let hash = handle.world_hash();
        for value in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            0.5,
            100.5,
            101.0,
        ] {
            assert!(!handle.add_housemate_with_instinct("Ann", 0.0, &[], value));
            assert_eq!(handle.world_hash(), hash);
        }
        let invalid = postcard::to_allocvec(&SimCommand::AddHousemateWithInstinct {
            name: "Ann".into(),
            personality: 0,
            traits: vec![],
            instinct: 101,
        })
        .unwrap();
        assert!(!handle.enqueue_command(&invalid));
        assert_eq!(handle.world_hash(), hash);
        for instinct in [0.0, 100.0] {
            assert!(handle.add_housemate_with_instinct("Ann", 0.0, &[], instinct));
            let saved = handle.save_bytes();
            let mut restored = SimHandle::from_lot();
            assert!(restored.load_bytes(&saved));
            assert_eq!(handle.world_hash(), restored.world_hash());
            handle.flush_commands();
            restored.flush_commands();
            let result = handle.last_housemate_result();
            assert_eq!(result[0], 0);
            assert_eq!(handle.self_preservation_of(result[1]), instinct);
            assert_eq!(restored.self_preservation_of(result[1]), instinct);
            assert_eq!(handle.world_hash(), restored.world_hash());
        }
    }

    /// Tim's entity index: the household spawns after the placed objects,
    /// so the first member's index is the placement count. His SimId is 0.
    fn tim_index(handle: &SimHandle) -> u32 {
        let tim = handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .lot
            .placements
            .len() as u32;
        assert_eq!(handle.sim_name(tim), "Tim");
        assert_eq!(handle.sim_id_of(tim), 0);
        tim
    }

    #[test]
    fn edit_boundary_rejects_hostile_numbers_in_release() {
        let mut handle = SimHandle::from_lot();
        let hash = handle.world_hash();
        let bytes = handle.save_bytes();
        let hostile = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            0.5,
            4_294_967_296.0,
        ];
        for value in hostile {
            assert!(
                !handle.edit_housemate(value, "Tim", true, 0.0, &[], &[]),
                "sim {value}"
            );
            assert!(
                !handle.edit_housemate(0.0, "Tim", false, value, &[], &[]),
                "personality {value}"
            );
            assert!(
                !handle.edit_housemate(0.0, "Tim", true, 0.0, &[value], &[]),
                "trait {value}"
            );
            assert!(
                !handle.edit_housemate(0.0, "Tim", true, 0.0, &[], &[value, 0.0]),
                "relative {value}"
            );
            assert!(
                !handle.edit_housemate(0.0, "Tim", true, 0.0, &[], &[1.0, value]),
                "relation {value}"
            );
        }
        assert!(
            !handle.edit_housemate(0.0, "Tim", true, 0.0, &[], &[1.0]),
            "odd tie list"
        );
        assert!(
            !handle.edit_housemate(0.0, "Tim", true, 0.0, &[], &[1.0, 5.0]),
            "relation code 5"
        );
        assert!(
            !handle.edit_housemate(0.0, "Tim", true, 0.0, &[], &[1.0, 259.0]),
            "relation code 259 must not wrap to Sibling"
        );
        assert!(
            !handle.edit_housemate(0.0, "Tim", true, 0.0, &[0.0, 1.0, 2.0, 3.0, 4.0], &[]),
            "five traits"
        );
        assert!(
            !handle.edit_housemate(0.0, &"x".repeat(25), true, 0.0, &[], &[]),
            "25 characters"
        );
        assert!(
            !handle.edit_housemate(
                0.0,
                "Tim",
                true,
                0.0,
                &[],
                &[1.0, 0.0, 2.0, 0.0, 3.0, 0.0, 4.0, 0.0, 5.0, 0.0, 6.0, 0.0, 7.0, 0.0]
            ),
            "seven ties"
        );
        assert_eq!(handle.last_edit_result(), Vec::<u32>::new());
        assert_eq!(handle.world_hash(), hash);
        assert_eq!(handle.save_bytes(), bytes);
    }

    #[test]
    fn edit_boundary_stages_an_edit_and_reports_its_numbered_answer() {
        let mut handle = SimHandle::from_lot();
        let tim = tim_index(&handle);
        assert_eq!(
            handle.personality_index_of(tim),
            0,
            "Tim is the_correspondent at pack index 0"
        );
        assert_eq!(
            handle.personality_index_of(0),
            u32::MAX,
            "index 0 is a placed object, which has no personality"
        );
        assert!(handle.edit_housemate(0.0, " Timothy ", false, 1.0, &[1.0], &[1.0, 3.0]));
        assert_eq!(
            handle.last_edit_result(),
            Vec::<u32>::new(),
            "nothing is answered before the drain"
        );
        handle.flush_commands();
        assert_eq!(handle.last_edit_result(), vec![0, tim, 1]);
        assert_eq!(handle.sim_name(tim), "Timothy");
        assert_eq!(handle.personality_index_of(tim), 1);
        assert_eq!(handle.family_ties(), vec![0, 1, 3]);
        assert!(
            handle.edit_housemate(0.0, "Timothy", true, f64::NAN, &[1.0], &[1.0, 4.0]),
            "keep ignores the personality number, NaN included"
        );
        assert!(
            matches!(
                handle.sim.world().resource::<CommandQueue>().as_slice(),
                [SimCommand::EditHousemate {
                    personality: None,
                    ..
                }]
            ),
            "the NaN never reaches the command, which keeps the personality"
        );
        handle.flush_commands();
        assert_eq!(handle.last_edit_result(), vec![0, tim, 2]);
        assert_eq!(
            handle.family_ties(),
            Vec::<u32>::new(),
            "code 4 clears the pair"
        );
        assert_eq!(handle.personality_index_of(tim), 1, "keep leaves it alone");
        assert!(handle.edit_housemate(0.0, " ", true, 0.0, &[], &[]));
        handle.flush_commands();
        assert_eq!(handle.last_edit_result(), vec![2, u32::MAX, 3]);
        assert_eq!(handle.sim_name(tim), "Timothy");
        assert_eq!(handle.personality_index_of(u32::MAX - 1), u32::MAX);
    }

    #[test]
    fn a_queued_edit_round_trips_through_save_bytes_and_applies_after_load() {
        let mut handle = SimHandle::from_lot();
        let tim = tim_index(&handle);
        assert!(handle.edit_housemate(0.0, "Timothy", false, 2.0, &[0.0], &[2.0, 0.0]));
        let bytes = handle.save_bytes();
        let mut loaded = SimHandle::from_lot();
        assert!(loaded.load_bytes(&bytes));
        assert_eq!(loaded.world_hash(), handle.world_hash());
        assert_eq!(loaded.sim_name(tim), "Tim", "loading applies nothing");
        loaded.flush_commands();
        handle.flush_commands();
        assert_eq!(loaded.last_edit_result(), vec![0, tim, 1]);
        assert_eq!(handle.last_edit_result(), vec![0, tim, 1]);
        assert_eq!(loaded.sim_name(tim), "Timothy");
        assert_eq!(loaded.personality_index_of(tim), 2);
        assert_eq!(loaded.family_ties(), vec![0, 2, 0]);
        assert_eq!(loaded.world_hash(), handle.world_hash());
    }

    #[test]
    fn a_whitespace_padded_edit_is_queued_trimmed_so_a_save_before_the_drain_loads() {
        let mut handle = SimHandle::from_lot();
        let tim = tim_index(&handle);
        let padded = format!("{}Timothy{}", " ".repeat(1_100), " ".repeat(40));
        assert!(padded.len() > terri_sim::MAX_TEXT_BYTES);
        assert!(handle.edit_housemate(0.0, &padded, true, 0.0, &[], &[]));
        let bytes = handle.save_bytes();
        let mut loaded = SimHandle::from_lot();
        assert!(
            loaded.load_bytes(&bytes),
            "a save taken before the drain loads"
        );
        assert!(matches!(
            handle.sim.world().resource::<CommandQueue>().as_slice(),
            [SimCommand::EditHousemate { name, .. }] if name == "Timothy"
        ));
        loaded.flush_commands();
        assert_eq!(loaded.last_edit_result(), vec![0, tim, 1]);
        assert_eq!(loaded.sim_name(tim), "Timothy");
    }

    #[test]
    fn a_whitespace_padded_move_in_is_queued_trimmed_so_a_save_before_the_drain_loads() {
        let mut handle = SimHandle::from_lot();
        let padded = format!("{}Ann{}", " ".repeat(1_100), " ".repeat(40));
        assert!(padded.len() > terri_sim::MAX_TEXT_BYTES);
        assert!(handle.add_housemate(&padded, 0.0, &[]));
        assert!(handle.add_housemate_with_instinct(&padded, 0.0, &[], 50.0));
        assert!(matches!(
            handle.sim.world().resource::<CommandQueue>().as_slice(),
            [
                SimCommand::AddHousemate { name: first, .. },
                SimCommand::AddHousemateWithInstinct { name: second, .. },
            ] if first == "Ann" && second == "Ann"
        ));
        let bytes = handle.save_bytes();
        let mut loaded = SimHandle::from_lot();
        assert!(
            loaded.load_bytes(&bytes),
            "a save taken before the drain loads"
        );
        loaded.flush_commands();
        let result = loaded.last_housemate_result();
        assert_eq!(
            (result[0], result[2]),
            (0, 2),
            "both move-ins were accepted"
        );
        assert_eq!(loaded.sim_name(result[1]), "Ann");
    }

    #[test]
    fn raw_housemate_names_are_held_to_the_saved_text_byte_limit() {
        let commands = |name: String| {
            [
                SimCommand::AddHousemate {
                    name: name.clone(),
                    personality: 0,
                    traits: Vec::new(),
                },
                SimCommand::AddHousemateWithInstinct {
                    name: name.clone(),
                    personality: 0,
                    traits: Vec::new(),
                    instinct: 50,
                },
                SimCommand::EditHousemate {
                    sim: 0,
                    name,
                    personality: None,
                    traits: Vec::new(),
                    ties: Vec::new(),
                },
            ]
        };
        let padded = |bytes: usize| format!("{}Tim", " ".repeat(bytes - 3));
        let mut handle = SimHandle::from_lot();
        for command in commands(padded(terri_sim::MAX_TEXT_BYTES + 1)) {
            let bytes = postcard::to_allocvec(&command).unwrap();
            assert!(
                !handle.enqueue_command(&bytes),
                "over the limit: {command:?}"
            );
        }
        assert_eq!(handle.sim.world().resource::<CommandQueue>().len(), 0);
        for command in commands(padded(terri_sim::MAX_TEXT_BYTES)) {
            let bytes = postcard::to_allocvec(&command).unwrap();
            assert!(handle.enqueue_command(&bytes), "at the limit: {command:?}");
        }
        let saved = handle.save_bytes();
        assert!(
            SimHandle::from_lot().load_bytes(&saved),
            "names at the limit still load"
        );
    }

    #[test]
    fn raw_edit_bytes_are_bounds_checked_at_enqueue() {
        let mut handle = SimHandle::from_lot();
        let too_many_ties = postcard::to_allocvec(&SimCommand::EditHousemate {
            sim: 0,
            name: "Tim".to_string(),
            personality: None,
            traits: Vec::new(),
            ties: (1..=7).map(|id| (id, None)).collect(),
        })
        .unwrap();
        assert!(!handle.enqueue_command(&too_many_ties));
        let long_name = postcard::to_allocvec(&SimCommand::EditHousemate {
            sim: 0,
            name: "x".repeat(25),
            personality: None,
            traits: Vec::new(),
            ties: Vec::new(),
        })
        .unwrap();
        assert!(!handle.enqueue_command(&long_name));
        let five_traits = postcard::to_allocvec(&SimCommand::EditHousemate {
            sim: 0,
            name: "Tim".to_string(),
            personality: None,
            traits: vec![0, 1, 2, 3, 4],
            ties: Vec::new(),
        })
        .unwrap();
        assert!(!handle.enqueue_command(&five_traits));
        assert_eq!(
            handle
                .sim
                .world()
                .resource::<terri_core::CommandQueue>()
                .len(),
            0
        );
    }

    #[test]
    fn self_preservation_debug_spawn_uses_rng_and_refused_spawn_draws_nothing() {
        let mut handle = SimHandle::new(4, 4);
        let mut reference = handle.sim.world().resource::<terri_core::SimRng>().clone();
        let (min, width) = match reference.range(100) {
            0..=4 => (11, 20),
            5..=14 => (31, 20),
            15..=24 => (51, 10),
            25..=49 => (61, 10),
            50..=79 => (71, 10),
            80..=94 => (81, 10),
            95..=99 => (91, 5),
            _ => unreachable!(),
        };
        let expected = min + reference.range(width) as u8;
        handle.spawn_agent(1.0, 1.0, 50.0);
        assert_eq!(handle.self_preservation_of(0), f64::from(expected));
        assert_eq!(
            handle.sim.world().resource::<terri_core::SimRng>(),
            &reference
        );
        let mut lot = SimHandle::from_lot();
        let rng = lot.sim.world().resource::<terri_core::SimRng>().clone();
        lot.spawn_agent(5000.0, 5000.0, 50.0);
        assert_eq!(lot.sim.world().resource::<terri_core::SimRng>(), &rng);
    }

    #[test]
    fn self_preservation_appended_tail_loads_old_v5_and_refuses_truncated_rows() {
        let source = published_household();
        let mut snapshot = source.sim.save_snapshot_v5();
        snapshot.self_preservation.clear();
        snapshot.chronotype_offsets.clear();
        snapshot.domestic = None;
        snapshot.dining = None;
        let mut payload = postcard::to_allocvec(&snapshot).unwrap();
        let suffix: usize = super::save_v3_tests::v5_appended_lengths(&snapshot)[6..]
            .iter()
            .sum();
        payload.truncate(payload.len() - suffix);
        let decoded = decode_v5(&payload).unwrap();
        assert!(decoded.self_preservation.is_empty());
        let mut loaded = SimHandle::from_lot();
        let mut bytes = super::save_v3_tests::v5_bytes(&source.sim.save_snapshot_v5())
            [..SAVE_HEADER_BYTES]
            .to_vec();
        bytes.extend(payload);
        assert!(loaded.load_bytes(&bytes));
        assert!(loaded
            .sim
            .save_snapshot_v5()
            .self_preservation
            .iter()
            .all(|(_, instinct)| (30..=70).contains(instinct)));
        let mut current = source.sim.save_snapshot_v5();
        current.chronotype_offsets.clear();
        current.domestic = None;
        current.dining = None;
        let mut truncated = super::save_v3_tests::v5_bytes(&source.sim.save_snapshot_v5())
            [..SAVE_HEADER_BYTES]
            .to_vec();
        truncated.extend(postcard::to_allocvec(&current).unwrap());
        let suffix: usize = super::save_v3_tests::v5_appended_lengths(&current)[7..]
            .iter()
            .sum();
        truncated.truncate(truncated.len() - suffix - 1);
        let before = loaded.save_bytes();
        assert!(!loaded.load_bytes(&truncated));
        assert_eq!(before, loaded.save_bytes());
    }
    #[test]
    fn published_domestic_tail_without_dining_loads_and_nested_dining_truncation_rejects() {
        use terri_core::save::{SavedCleanupOpportunity, SavedDining, SavedDishes, SavedDomestic};
        let source = published_household();
        let mut saved = source.sim.save_snapshot_v5();
        saved.domestic = Some(SavedDomestic {
            next_dish: 1,
            dishes: vec![SavedDishes {
                id: 0,
                surface: 1,
                owner: 0,
                units: 1,
            }],
            ..SavedDomestic::default()
        });
        saved.dining = None;
        saved.skills = None;
        saved.affinities = None;
        let mut old = postcard::to_allocvec(&saved).unwrap();
        // Written before dining, skills and affinities existed: none of the
        // three `None` markers.
        assert_eq!(old.pop(), Some(0));
        assert_eq!(old.pop(), Some(0));
        assert_eq!(old.pop(), Some(0));
        assert_eq!(old.pop(), Some(0));
        assert_eq!(old.pop(), Some(0));
        assert_eq!(old.pop(), Some(0));
        let decoded = decode_v5(&old).unwrap();
        assert_eq!(decoded.domestic, saved.domestic);
        assert!(decoded.dining.is_none());
        let mut bytes = super::save_v3_tests::v5_bytes(&source.sim.save_snapshot_v5())
            [..SAVE_HEADER_BYTES]
            .to_vec();
        bytes.extend(old);
        let mut loaded = SimHandle::from_lot();
        assert!(loaded.load_bytes(&bytes));
        let before = loaded.save_bytes();
        saved.dining = Some(SavedDining {
            opportunities: vec![SavedCleanupOpportunity {
                person: 34,
                room: 0,
                known: vec![0],
                pending: true,
            }],
            ..SavedDining::default()
        });
        let mut full = postcard::to_allocvec(&saved).unwrap();
        // Keep the published dining-era prefix when testing cuts inside dining.
        let lengths = crate::save_v3_tests::v5_appended_lengths(&saved);
        full.truncate(full.len() - lengths[13..].iter().sum::<usize>());
        for removed in 1..=8 {
            let mut truncated = super::save_v3_tests::v5_bytes(&source.sim.save_snapshot_v5())
                [..SAVE_HEADER_BYTES]
                .to_vec();
            truncated.extend(&full[..full.len() - removed]);
            assert!(
                !loaded.load_bytes(&truncated),
                "cut inside dining extension at {removed}"
            );
            assert_eq!(before, loaded.save_bytes());
        }
        assert_eq!(
            loaded.dirty_settings_ptr(),
            loaded.sim.render_buffer().dirty_settings.as_ptr()
        );
        assert_eq!(
            loaded.sim.render_buffer().dirty_settings.len(),
            loaded.entity_count()
        );
    }
}

#[cfg(test)]
mod window_boundary_tests {
    use super::*;
    use terri_core::{
        layout::{EdgeAxis, SavedLayout},
        SavedCommand,
    };

    fn encode(snapshot: &terri_core::SaveSnapshotV5) -> Vec<u8> {
        assert_eq!(
            snapshot.world.content_fingerprint, 0xcf78_7472_e9e8_38f5,
            "window wire fixtures are historical"
        );
        let mut bytes = SAVE_MAGIC.to_vec();
        bytes.extend(5u16.to_le_bytes());
        bytes.extend(postcard::to_allocvec(snapshot).unwrap());
        bytes
    }

    #[test]
    fn window_bridge_descriptors_catalogue_and_fresh_pending_results() {
        let mut handle = SimHandle::from_lot();
        assert_eq!(
            handle.window_catalogue(),
            [1, 1, 2, 1, 3, 1, 4, 2, 5, 2, 6, 2, 7, 3, 8, 3, 9, 3]
        );
        assert_eq!(
            handle.window_catalogue_names(),
            [
                "Sash",
                "Cottage",
                "Arched",
                "Sliding",
                "Steel-grid",
                "Twin casement",
                "Picture",
                "Craftsman",
                "Clerestory"
            ]
        );
        assert_eq!(
            handle.window_edit_preview(1., 10., 0., 7.),
            [0, 1, 1, 10, 0, 7, 1, 10, 0, 1, 11, 0, 1, 12, 0]
        );
        for _ in 0..2 {
            assert!(handle.fit_window(1., 10., 0., 7.));
            assert!(
                handle.last_window_edit_result().is_empty(),
                "old success must not satisfy new work"
            );
            handle.flush_commands();
            assert_eq!(handle.last_window_edit_result(), [0]);
            assert_eq!(
                handle.last_window_edit_result(),
                [0],
                "reads do not consume"
            );
        }
        assert_eq!(handle.window_placements(), [1, 10, 0, 7]);
        assert_eq!(handle.window_lines(), [1, 10, 0, 1, 11, 0, 1, 12, 0]);
        assert!(handle.wall_tiles().is_empty());
        let before = handle.save_bytes();
        assert_eq!(
            handle.window_removal_preview(1., 11., 0.),
            [0, 0, 1, 10, 0, 1, 11, 0, 1, 12, 0]
        );
        assert_eq!(handle.save_bytes(), before, "preview never stages work");
        // The span runs off the house's shell onto the yard's open north
        // edge, where no wall stands to hold it.
        for _ in 0..2 {
            assert!(handle.fit_window(1., 15., 0., 7.));
            assert!(
                handle.last_window_edit_result().is_empty(),
                "old refusal must not satisfy new work"
            );
            handle.flush_commands();
            assert_eq!(handle.last_window_edit_result(), [18]);
            assert_eq!(handle.save_bytes(), before);
        }
        assert!(!handle.fit_window(1., 10., 0., 10.));
        assert_eq!(
            handle.last_window_edit_result(),
            [18],
            "rejection does not clear the last applied result"
        );
        let overflow = postcard::to_allocvec(&SimCommand::FitWindow {
            axis: EdgeAxis::Horizontal,
            x: u32::MAX,
            y: 0,
            model: terri_core::windows::WindowModel::Picture,
        })
        .unwrap();
        assert!(!handle.fit_window(1., u32::MAX as f64, 0., 7.));
        assert!(!handle.enqueue_command(&overflow));
        assert_eq!(handle.last_window_edit_result(), [18]);
        assert_eq!(handle.save_bytes(), before);
        // Queue saturation refuses staging and must preserve the prior result too.
        let select = postcard::to_allocvec(&SimCommand::Select(None)).unwrap();
        let cap = handle
            .sim
            .world()
            .resource::<Content>()
            .0
            .tuning
            .max_queued_commands;
        for _ in 0..cap {
            assert!(handle.enqueue_command(&select));
        }
        let full = handle.save_bytes();
        assert!(!handle.fit_window(1., 10., 0., 7.));
        assert_eq!(handle.last_window_edit_result(), [18]);
        assert_eq!(handle.save_bytes(), full);
        handle.flush_commands();
        assert!(handle.remove_window(1., 11., 0.));
        assert!(handle.last_window_edit_result().is_empty());
        handle.flush_commands();
        assert_eq!(handle.last_window_edit_result(), [0]);
        assert!(handle.window_placements().is_empty());
    }

    #[test]
    fn window_raw_overflow_rejection_preserves_result_and_saved_queue() {
        let mut handle = SimHandle::from_lot();
        assert!(handle.fit_window(1., 10., 0., 7.));
        handle.flush_commands();
        assert_eq!(handle.last_window_edit_result(), [0]);
        let before = handle.save_bytes();
        for axis in [EdgeAxis::Vertical, EdgeAxis::Horizontal] {
            let overflow = postcard::to_allocvec(&SimCommand::FitWindow {
                axis,
                x: u32::MAX,
                y: u32::MAX,
                model: terri_core::windows::WindowModel::Picture,
            })
            .unwrap();
            assert!(
                !handle.enqueue_command(&overflow),
                "raw overflow must never be staged"
            );
            assert_eq!(handle.last_window_edit_result(), [0]);
            assert_eq!(handle.save_bytes(), before);
            assert!(!handle.fit_window(axis.code() as f64, u32::MAX as f64, u32::MAX as f64, 7.));
            assert_eq!(handle.last_window_edit_result(), [0]);
            assert_eq!(handle.save_bytes(), before);
        }
    }

    #[test]
    fn window_bridge_invalid_numbers_never_enter_the_queue() {
        let mut handle = SimHandle::from_lot();
        let before = handle.save_bytes();
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.,
            0.5,
            u32::MAX as f64 + 1.,
        ] {
            for slot in 0..4 {
                let mut args = [1., 10., 0., 7.];
                args[slot] = bad;
                assert!(!handle.fit_window(args[0], args[1], args[2], args[3]));
                assert_eq!(
                    handle.window_edit_preview(args[0], args[1], args[2], args[3]),
                    [1, 0]
                );
                if slot < 3 {
                    assert!(!handle.remove_window(args[0], args[1], args[2]));
                    assert_eq!(
                        handle.window_removal_preview(args[0], args[1], args[2]),
                        [1, 0]
                    );
                }
                assert_eq!(handle.save_bytes(), before);
            }
        }
        for model in [0., 10., 256.] {
            assert!(!handle.fit_window(1., 10., 0., model));
        }
        assert!(!handle.fit_window(2., 10., 0., 7.));
        assert!(!handle.fit_window(0., 0., u32::MAX as f64, 7.));
        assert!(!handle.fit_window(1., u32::MAX as f64, 0., 7.));
        assert_eq!(handle.save_bytes(), before);
        assert!(handle.last_window_edit_result().is_empty());
    }

    #[test]
    fn window_new_records_reject_every_truncation_and_unknown_model_atomically() {
        let mut live = SimHandle::from_lot();
        let before = live.save_bytes();
        let hash = live.world_hash();
        for model in 1..=9 {
            for (axis, x, y) in [(0., 0., 1.), (1., 10., 0.)] {
                let mut source = published_household();
                assert!(source.fit_window(axis, x, y, model as f64));
                source.flush_commands();
                assert_eq!(source.last_window_edit_result(), [0]);
                let snapshot = source.sim.save_snapshot_v5();
                let bytes = encode(&snapshot);
                let placement = snapshot.layout.window_placements()[0];
                let record_len = postcard::to_allocvec(&placement).unwrap().len();
                let end = SAVE_HEADER_BYTES
                    + postcard::to_allocvec(&snapshot.world).unwrap().len()
                    + postcard::to_allocvec(&snapshot.layout).unwrap().len();
                for cut in end - record_len..end {
                    assert!(
                        !live.load_bytes(&bytes[..cut]),
                        "model {model}, layout cut {cut}"
                    );
                    assert_eq!(live.save_bytes(), before);
                    assert_eq!(live.world_hash(), hash);
                }
                let mut unknown = bytes.clone();
                unknown[end - 1] = 9;
                assert!(!live.load_bytes(&unknown));
                assert_eq!(live.save_bytes(), before);
            }
        }
        for command in [
            SavedCommand::FitWindow {
                axis: EdgeAxis::Horizontal,
                x: 130,
                y: 260,
                model: terri_core::windows::WindowModel::Craftsman,
            },
            SavedCommand::RemoveWindow {
                axis: EdgeAxis::Vertical,
                x: 130,
                y: 260,
            },
            SavedCommand::EditHousemate {
                sim: 0,
                name: "Timothy".into(),
                personality: Some(Some("the_settled".into())),
                traits: vec![Some("bookworm".into())],
                ties: vec![(1, Some(terri_core::layout::Relation::Sibling)), (2, None)],
            },
        ] {
            let mut snapshot = published_household().sim.save_snapshot_v5();
            snapshot.world.queued_commands = vec![command.clone()];
            let bytes = encode(&snapshot);
            let end = SAVE_HEADER_BYTES + postcard::to_allocvec(&snapshot.world).unwrap().len()
                - postcard::to_allocvec(&snapshot.world.sleep_pressure)
                    .unwrap()
                    .len();
            let record_len = postcard::to_allocvec(&command).unwrap().len();
            for cut in end - record_len..end {
                assert!(!live.load_bytes(&bytes[..cut]), "command cut {cut}");
                assert_eq!(live.save_bytes(), before);
            }
            if matches!(command, SavedCommand::FitWindow { .. }) {
                let mut unknown = bytes.clone();
                unknown[end - 1] = 9;
                assert!(!live.load_bytes(&unknown));
                assert_eq!(live.save_bytes(), before);
            }
            let mut valid = SimHandle::from_lot();
            assert!(valid.load_bytes(&bytes));
            assert_eq!(
                valid.sim.save_snapshot_v5().world.queued_commands,
                snapshot.world.queued_commands,
                "complete stale commands remain pending"
            );
        }
    }

    #[test]
    fn window_v2_projection_and_coverings_keep_their_historical_shape() {
        let mut source = SimHandle::from_lot();
        assert!(source.set_wall_edge(0., 8., 4., 3.));
        source.flush_commands();
        assert!(matches!(
            source.sim.save_snapshot_v5().layout,
            SavedLayout::EdgeWallsV2 { .. }
        ));
        let saved = source.save_bytes();
        let mut restored = SimHandle::from_lot();
        assert!(restored.load_bytes(&saved));
        assert_eq!(restored.window_placements(), [0, 8, 4, 1]);
        assert_eq!(restored.window_lines(), [0, 8, 4]);
        assert_eq!(
            restored.covering_names(),
            ["Boards", "Tiles", "Carpet", "Outdoor patio"]
        );
        for id in 0..=3 {
            assert!(restored.set_floor(3., 2., id as f64));
            restored.flush_commands();
        }
        assert!(matches!(
            restored.sim.save_snapshot_v5().layout,
            SavedLayout::EdgeWallsV2 { .. }
        ));
        assert_eq!(restored.window_placements(), [0, 8, 4, 1]);
        println!(
            "compiled content fingerprint: {:#018x}",
            restored.sim.save_snapshot_v5().world.content_fingerprint
        );
    }
}

#[cfg(test)]
mod save_v6_tests;
#[cfg(test)]
mod walk_corner_tests;

impl SimHandle {
    fn enqueue_book(&mut self, command: terri_core::command::BookCommand) -> bool {
        let bytes =
            postcard::to_allocvec(&SimCommand::Book(command)).expect("book command serializes");
        self.enqueue_command(&bytes)
    }
}

#[wasm_bindgen]
impl SimHandle {
    #[wasm_bindgen(js_name = buyBook)]
    pub fn buy_book(&mut self, title: String, shelf: Option<f64>) -> bool {
        let Some(shelf) = optional_book_index(shelf) else {
            return false;
        };
        self.enqueue_book(terri_core::command::BookCommand::Purchase { title, shelf })
    }
    #[wasm_bindgen(js_name = transferBook)]
    pub fn transfer_book(&mut self, copy: f64, shelf: Option<f64>) -> bool {
        let Some(shelf) = optional_book_index(shelf) else {
            return false;
        };
        let Some(copy) = placement_u32(copy) else {
            return false;
        };
        self.enqueue_book(terri_core::command::BookCommand::Transfer { copy, shelf })
    }
    #[wasm_bindgen(js_name = readBook)]
    pub fn read_book(
        &mut self,
        agent: f64,
        object: f64,
        action: String,
        title: String,
        front: bool,
    ) -> bool {
        let (Some(agent), Some(object)) = (placement_u32(agent), placement_u32(object)) else {
            return false;
        };
        self.enqueue_book(terri_core::command::BookCommand::Read {
            agent,
            object,
            action,
            title,
            front,
        })
    }
    /// Postcard title rows: id, title, description, genre, reading minutes, price.
    #[wasm_bindgen(js_name = bookCatalogue)]
    pub fn book_catalogue(&self) -> Vec<u8> {
        postcard::to_allocvec(self.sim.book_titles()).expect("catalogue serializes")
    }
    /// Postcard BookCopy rows, including authoritative location and reserved home.
    #[wasm_bindgen(js_name = bookCopies)]
    pub fn book_copies(&self) -> Vec<u8> {
        postcard::to_allocvec(self.sim.book_copies()).expect("copies serialize")
    }
    /// Pairs of shelf entity index and capacity.
    #[wasm_bindgen(js_name = bookShelves)]
    pub fn book_shelves(&self) -> Vec<u32> {
        self.sim
            .book_shelves()
            .unwrap_or_default()
            .into_iter()
            .flat_map(|s| [s.id.0 as u32, u32::from(s.slots)])
            .collect()
    }
    #[wasm_bindgen(js_name = bookShelfSlots)]
    pub fn book_shelf_slots(&self, shelf: f64, reserved: bool) -> Vec<u32> {
        let Some(shelf) = placement_u32(shelf) else {
            return vec![];
        };
        self.sim
            .book_shelf_slots(shelf, reserved)
            .map(|slots| {
                slots
                    .into_iter()
                    .map(|id| id.map_or(u32::MAX, |i| i.0))
                    .collect()
            })
            .unwrap_or_default()
    }
    #[wasm_bindgen(js_name = bookInterestAt)]
    pub fn book_interest_at(
        &self,
        agent: f64,
        object: f64,
        action: &str,
        title: &str,
    ) -> Option<f32> {
        self.sim
            .book_interest(placement_u32(agent)?, placement_u32(object)?, action, title)
            .ok()
    }
    /// Context-free store estimate using the authored bookshelf/read baseline.
    #[wasm_bindgen(js_name = bookInterest)]
    pub fn book_interest(&self, agent: f64, title: &str) -> Option<f32> {
        self.sim
            .book_store_interest(placement_u32(agent)?, title)
            .ok()
    }
    /// Four strings per result: sequence, copy ID, order ID, literal refusal code.
    /// An empty field means absent; consuming feedback does not change saved gameplay.
    #[wasm_bindgen(js_name = takeBookResults)]
    pub fn take_book_results(&mut self) -> Vec<String> {
        self.sim
            .take_book_results()
            .into_iter()
            .flat_map(|r| {
                [
                    r.sequence.to_string(),
                    r.copy.map(|id| id.to_string()).unwrap_or_default(),
                    r.order.map(|id| id.to_string()).unwrap_or_default(),
                    r.refusal.unwrap_or("").to_string(),
                ]
            })
            .collect()
    }
    #[wasm_bindgen(js_name = takeLegacyBookImportNotice)]
    pub fn take_legacy_book_import_notice(&mut self) -> bool {
        self.sim.take_legacy_book_import_notice()
    }
}

#[cfg(test)]
mod book_tests;
#[cfg(test)]
mod inherited_runtime_tests;

mod browser_books;

fn optional_book_index(value: Option<f64>) -> Option<Option<u32>> {
    match value {
        None => Some(None),
        Some(value) => placement_u32(value).map(Some),
    }
}

#[cfg(test)]
mod upstream_integration_tests;

#[cfg(test)]
mod table_retirement_tests;

#[cfg(test)]
mod social_boundary_regressions {
    use super::*;
    #[test]
    fn historical_seated_reader_resaves_current_state() {
        let mut source = SimHandle::new(64, 64);
        assert!(source.load_bytes(include_bytes!(
            "../../../web/tests/fixtures/owned-reading-seated.sav"
        )));
        for _ in 0..120 {
            source.tick();
            let b = source.sim.render_buffer();
            if b.ids
                .iter()
                .position(|id| *id == 1)
                .is_some_and(|row| b.activities[row] == 8)
            {
                break;
            }
        }
        let saved = source.sim.save_snapshot_v28();
        let mut restored = terri_sim::Sim::new_with_lot(64, 64);
        let row = source
            .sim
            .render_buffer()
            .ids
            .iter()
            .position(|id| *id == 1)
            .unwrap();
        assert_eq!(source.sim.render_buffer().visual_actions[row], 3);
        assert_eq!(restored.load_snapshot_v28(saved.clone()), Ok(()));
        assert_eq!(restored.save_snapshot_v28(), saved);
        for _ in 0..20 {
            source.tick();
            restored.tick();
            assert_eq!(restored.world_hash(), source.sim.world_hash());
        }
    }
    #[test]
    fn front_talk_waits_for_healthy_recipient_bed_order() {
        let mut source = SimHandle::new(16, 16);
        assert!(source.spawn_object(2., 8., "bed"));
        assert!(source.spawn_object(11., 8., "radio"));
        source.spawn_agent(8., 8., 80.);
        source.spawn_agent(8., 11., 80.);
        assert!(source.enqueue_command(
            &postcard::to_allocvec(&SimCommand::UseObject {
                agent: 2,
                object: 1,
                interaction: 0
            })
            .unwrap()
        ));
        assert!(source.enqueue_command(&[5, 2, 0, 0]));
        assert!(source.enqueue_command(&[6, 3, 2, 0]));
        // A casual chat is cancelled once its recipient is asleep. Check
        // admission after one tick, as the web twin does, then that the talk
        // stays queued on every tick of the recipient's walk to bed, until
        // the first tick the recipient is asleep.
        source.tick();
        assert_eq!(source.queued_orders_of(3), 1);
        let asleep = |source: &SimHandle| {
            let buffer = source.sim.render_buffer();
            let row = buffer.ids.iter().position(|id| *id == 2).unwrap();
            buffer.activities[row] == terri_sim::render_buffer::activity::SLEEPING
        };
        let mut slept = false;
        for tick in 1..40 {
            source.tick();
            if asleep(&source) {
                slept = true;
                break;
            }
            assert_eq!(
                source.queued_orders_of(3),
                1,
                "the talk waits while its recipient walks to bed, after tick {}",
                tick + 1
            );
        }
        assert!(slept, "the recipient fell asleep within 40 ticks");
    }
}

#[cfg(test)]
mod job_search_tests;
#[cfg(test)]
mod pool_save_tests;
#[cfg(test)]
mod pool_v22_migration_tests;
#[cfg(test)]
mod published_v15_tests;
#[cfg(test)]
mod published_v19_tests;
#[cfg(test)]
mod room_save_tests;
#[cfg(test)]
mod shift_boundary_tests;
/// `[index, kind, shift_start, shift_ticks, working_days, weight]` for each
/// shift, in order ([WS-shell] item 6).
fn flatten_shifts(shifts: &[terri_sim::ShiftView<'_>]) -> Vec<u32> {
    shifts
        .iter()
        .flat_map(|shift| {
            [
                shift.index as u32,
                u32::from(shift.kind),
                shift.shift_start,
                shift.shift_ticks,
                u32::from(shift.working_days),
                shift.weight,
            ]
        })
        .collect()
}

#[cfg(test)]
mod shift_save_tests;

#[cfg(test)]
mod admin_boundary_tests;
#[cfg(test)]
mod admin_queue_tests;
#[cfg(test)]
mod bills_boundary_tests;
#[cfg(test)]
mod career_inputs_v23_tests;
#[cfg(test)]
mod career_tab_boundary_tests;
#[cfg(test)]
mod company_mood_boundary_tests;
#[cfg(test)]
mod hobby_mood_boundary_tests;
#[cfg(test)]
mod illness_boundary_tests;
#[cfg(test)]
mod illness_save_tests;
#[cfg(test)]
mod need_mood_boundary_tests;
#[cfg(test)]
mod presence_fade_boundary_tests;
#[cfg(test)]
mod published_v21_tests;
#[cfg(test)]
mod published_v24_tests;
#[cfg(test)]
mod sick_day_boundary_tests;
#[cfg(test)]
mod topic_memory_boundary_tests;

#[cfg(test)]
mod current_test_snapshot;
#[cfg(test)]
use current_test_snapshot::{decode_current, CurrentSnapshotViews};

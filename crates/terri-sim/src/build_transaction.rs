//! Native ownership of the committed household and transient construction draft.
use crate::{
    chores::{DutyChangeReport, RoomChangeContext},
    rooms::*,
    save, Content, SaveError, Sim,
};
use bevy_ecs::prelude::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use terri_core::{
    layout::WallLine,
    rooms::{validate_room_name, RoomId, RoomSelection, SavedRooms},
    SaveSnapshotV35, SaveSnapshotV37, SaveSnapshotV38, SaveSnapshotV39, SaveSnapshotV40,
    SaveSnapshotV41, SaveSnapshotV42,
};

fn saved_rooms(snapshot: &SaveSnapshotV42) -> &SavedRooms {
    &snapshot.room_world_v16().rooms
}

/// Whether two households match apart from their walk steps. A walk step is
/// presentation only and can differ between the live world and a replayed
/// candidate, so Build leaves it out of every draft comparison; career
/// minigames, neighborhoods, gatherings, card games, honesty, illness, and sick
/// days are household state and stay in.
/// The destructuring names every V42 field, so a new one has to be placed here.
pub(super) fn same_apart_from_walk_steps(a: &SaveSnapshotV42, b: &SaveSnapshotV42) -> bool {
    let SaveSnapshotV42 {
        previous,
        gathering_runtime,
    } = a;
    same_v41_apart_from_walk_steps(previous, &b.previous)
        && *gathering_runtime == b.gathering_runtime
}

/// [`same_apart_from_walk_steps`] for the V41 layers. The destructuring
/// names every V41 field.
fn same_v41_apart_from_walk_steps(a: &SaveSnapshotV41, b: &SaveSnapshotV41) -> bool {
    let SaveSnapshotV41 {
        previous,
        career_minigames,
        queued_career_minigame_commands,
    } = a;
    same_v40_apart_from_walk_steps(previous, &b.previous)
        && *career_minigames == b.career_minigames
        && *queued_career_minigame_commands == b.queued_career_minigame_commands
}

/// [`same_apart_from_walk_steps`] for the V40 layers. The destructuring
/// names every V40 field.
fn same_v40_apart_from_walk_steps(a: &SaveSnapshotV40, b: &SaveSnapshotV40) -> bool {
    let SaveSnapshotV40 {
        previous,
        visitors,
        neighborhood,
        gatherings,
        met_sims,
        queued_gathering_commands,
    } = a;
    same_v39_apart_from_walk_steps(previous, &b.previous)
        && *visitors == b.visitors
        && *neighborhood == b.neighborhood
        && *gatherings == b.gatherings
        && *met_sims == b.met_sims
        && *queued_gathering_commands == b.queued_gathering_commands
}

/// [`same_apart_from_walk_steps`] for the V39 layers. The destructuring
/// names every V39 field.
fn same_v39_apart_from_walk_steps(a: &SaveSnapshotV39, b: &SaveSnapshotV39) -> bool {
    let SaveSnapshotV39 {
        previous,
        honesty,
        card_games,
        queued_card_commands,
    } = a;
    same_v38_apart_from_walk_steps(previous, &b.previous)
        && *honesty == b.honesty
        && *card_games == b.card_games
        && *queued_card_commands == b.queued_card_commands
}

/// [`same_apart_from_walk_steps`] for the V38 layers. The destructuring
/// names every V38 field.
fn same_v38_apart_from_walk_steps(a: &SaveSnapshotV38, b: &SaveSnapshotV38) -> bool {
    let SaveSnapshotV38 {
        previous,
        kept_home,
        sick_days,
    } = a;
    same_v37_apart_from_walk_steps(previous, &b.previous)
        && *kept_home == b.kept_home
        && *sick_days == b.sick_days
}

/// [`same_apart_from_walk_steps`] for the V37 layers. The destructuring
/// names every V37 field.
fn same_v37_apart_from_walk_steps(a: &SaveSnapshotV37, b: &SaveSnapshotV37) -> bool {
    let SaveSnapshotV37 {
        previous,
        common_illness_off,
        illnesses,
        queued_common_illness,
    } = a;
    previous.previous == b.previous.previous
        && *common_illness_off == b.common_illness_off
        && *illnesses == b.illnesses
        && *queued_common_illness == b.queued_common_illness
}

#[cfg(test)]
mod cases;
mod commands;
mod ordinary;
#[cfg(test)]
mod ordinary_tests;
mod review;
pub(crate) use commands::drain;
pub use commands::{BuildJournalEntry, BuildReceipt};
pub(crate) use ordinary::{
    construction as native_construction, has_ordinary as native_has_ordinary,
};
pub(crate) use ordinary::{
    dispatch as dispatch_native, has_error, is_batch as native_batch, maintain_batch,
    needs_atomic_drain, record_error, run_atomic_drain, SkipCommandDrain,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildToken {
    pub session: u64,
    pub revision: u64,
    pub preparation: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildCommitError {
    NotActive,
    AlreadyActive,
    AllocationFailed,
    CounterExhausted,
    InvalidRoom,
    InvalidName,
    Room(RoomError),
    ReplayMismatch {
        entry: usize,
    },
    DraftMismatch,
    Validation(SaveError),
    StaleToken,
    CommandNotAllowed,
    AccessAcknowledgmentRequired,
    /// [WB-beds] in `docs/specs/2026-10-18-wages-and-bills.md`: the batch
    /// would leave a bed outside every room, one that stood inside a room or
    /// was bought or moved in this session. `object` is the bed's entity
    /// index in the draft. The draft stays open and unchanged.
    BedOutside {
        object: u32,
    },
    /// The admin panel's session is open ([AP-undo-model] item 1 in
    /// `docs/specs/2026-11-20-admin-panel.md`), so Build cannot open.
    AdminActive,
    /// Admin edits left a world that would not load ([`Sim::admin_broken`]),
    /// and saving stays refused until a load replaces the world. Build cannot
    /// open on it: ending or cancelling Build installs a restored world that
    /// would drop that mark and let a save through.
    AdminBroken,
}
/// Which load rule refused the draft when Build could not open or confirm.
/// `BuildCommitError::Validation` names only the kind of error; this names the
/// rule, so the player and the console can be told what is in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationProblem {
    /// A windowed house is held to the usability proofs a lot edit passes.
    LotUsability(crate::placement::PlacementRefusal),
    /// A housemate, their walk, or their contact with what they use, against the walls.
    EdgeWorld,
    /// The front door, its landing, or a worker's way home from the street.
    PortalReturn,
    Seating,
    Reading,
}

/// The rules a draft that will not load is checked against, first failure wins.
/// `None` when the refusal lies outside these rules.
pub(crate) fn diagnose(world: &World) -> Option<ValidationProblem> {
    let grid = world.resource::<terri_core::TileGrid>();
    // `candidate_grid_loads` reports a book problem as a walls problem; it is
    // not one, and none of these rules names it.
    if save::v6::validate_live_books(world).is_err() {
        return None;
    }
    if crate::seating::validate(world, grid).is_err() {
        return Some(ValidationProblem::Seating);
    }
    if crate::reading::persistence::validate(world, grid).is_err() {
        return Some(ValidationProblem::Reading);
    }
    match save::candidate_grid_loads(world, grid) {
        Err(save::LoadProblem::PortalReturn) => return Some(ValidationProblem::PortalReturn),
        Err(save::LoadProblem::EdgeWorld) => return Some(ValidationProblem::EdgeWorld),
        Ok(()) => {}
    }
    let windowed = matches!(
        world.get_resource::<terri_core::layout::SavedLayout>(),
        Some(terri_core::layout::SavedLayout::EdgeWallsV3 { .. })
    );
    if windowed {
        if let Err(refusal) = crate::placement::windows::validate_restored_windows(world) {
            return Some(ValidationProblem::LotUsability(refusal));
        }
    }
    None
}

#[derive(Resource, Default)]
struct BuildDiagnosis(Option<ValidationProblem>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildRoomReview {
    pub selection: RoomSelection,
    pub anchor: Option<(u32, u32)>,
    pub name: String,
    pub previous_name: Option<String>,
    pub previous_area: u32,
    pub area: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildGroupReview {
    pub change: RoomChangeGroup,
    /// Final-coordinate former footprint, including rooms that are now Outside.
    pub former_tiles: Vec<(u32, u32)>,
    /// Actual removed boundary segments touching this group's former rooms.
    pub openings: Vec<WallLine>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildReview {
    pub token: BuildToken,
    pub groups: Vec<BuildGroupReview>,
    pub rooms: Vec<BuildRoomReview>,
    pub retired_names: Vec<(RoomId, String)>,
    pub duties: DutyChangeReport,
    pub access: crate::world_geometry::AccessReport,
}
#[derive(Resource, Default)]
pub(crate) struct BuildEpoch(u64);
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
fn new_session() -> Result<u64, BuildCommitError> {
    NEXT_SESSION
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .map_err(|_| BuildCommitError::CounterExhausted)
}
/// Private replay mode cannot be selected by a saved payload.
#[derive(Resource)]
pub(crate) struct Replaying;
struct Prepared {
    review: BuildReview,
    candidate: Box<Sim>,
    draft: SaveSnapshotV42,
    overlaps: Vec<RoomOverlap>,
}
#[derive(Resource)]
pub struct BuildTransaction {
    baseline: SaveSnapshotV42,
    // The draft room map can move into a larger grid before land is confirmed.
    rent_tiles: Option<(u32, u32)>,
    pool_contacts_required: bool,
    request_runtime: crate::social_episode::requests::runtime::Runtime,
    journal: Vec<BuildJournalEntry>,
    names: BTreeMap<RoomSelection, String>,
    session: u64,
    revision: u64,
    preparation: u64,
    prepared: Option<Prepared>,
    last_error: Option<BuildCommitError>,
}
impl BuildTransaction {
    pub(crate) fn new(
        baseline: SaveSnapshotV42,
        request_runtime: crate::social_episode::requests::runtime::Runtime,
        session: u64,
        pool_contacts_required: bool,
        rent_tiles: Option<(u32, u32)>,
    ) -> Self {
        Self {
            baseline,
            rent_tiles,
            pool_contacts_required,
            request_runtime,
            session,
            journal: vec![],
            names: BTreeMap::new(),
            revision: 0,
            preparation: 0,
            prepared: None,
            last_error: None,
        }
    }
    pub(crate) fn confirmed_rent_tiles(&self) -> Option<(u32, u32)> {
        self.rent_tiles
    }

    fn invalidate(&mut self) -> Result<(), BuildCommitError> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(BuildCommitError::CounterExhausted)?;
        self.prepared = None;
        Ok(())
    }
}
impl From<RoomError> for BuildCommitError {
    fn from(e: RoomError) -> Self {
        Self::Room(e)
    }
}
impl From<SaveError> for BuildCommitError {
    fn from(e: SaveError) -> Self {
        Self::Validation(e)
    }
}
/// Whether a Build session's journal is replaying into its candidate.
pub(crate) fn replaying(world: &World) -> bool {
    world.contains_resource::<Replaying>()
}
pub(crate) fn deferred(world: &World) -> bool {
    world.contains_resource::<BuildTransaction>()
        || world.contains_resource::<Replaying>()
        || ordinary::is_batch(world)
}
pub(crate) fn next_epoch(world: &World) -> Result<u64, SaveError> {
    world
        .get_resource::<BuildEpoch>()
        .map_or(0, |epoch| epoch.0)
        .checked_add(1)
        .ok_or(SaveError::InvalidValue)
}
pub(crate) fn advance_view(world: &mut World) -> Result<(), SaveError> {
    let next = next_epoch(world)?;
    world.insert_resource(BuildEpoch(next));
    Ok(())
}
pub(crate) fn carry_adoption(old: &World, restored: &mut Sim) -> Result<(), SaveError> {
    let epoch = next_epoch(old)?;
    if old.contains_resource::<BuildTransaction>() {
        // Loaded input belongs to the loaded household. Settle it privately by
        // the same entry boundary before making a new transaction baseline.
        restored.begin_build().map_err(|error| match error {
            BuildCommitError::Validation(error) => error,
            _ => SaveError::InvalidValue,
        })?;
    }
    restored.world.insert_resource(BuildEpoch(epoch));
    Ok(())
}
pub(crate) fn committed(world: &World) -> Option<&SaveSnapshotV42> {
    world
        .get_resource::<BuildTransaction>()
        .map(|b| &b.baseline)
}

impl Sim {
    pub fn pool_contacts_required(&self) -> bool {
        self.world.get_resource::<BuildTransaction>().map_or_else(
            || crate::pool::contacts_required(&self.world),
            |build| build.pool_contacts_required,
        )
    }

    pub fn build_pool_contacts_required(
        &self,
        token: BuildToken,
    ) -> Result<bool, BuildCommitError> {
        self.prepared_build(token)
            .map(|build| crate::pool::contacts_required(&build.candidate.world))
    }

    pub fn build_active(&self) -> bool {
        self.world.contains_resource::<BuildTransaction>()
    }
    /// Read authored differences without settling input or preparing a review.
    pub fn build_dirty(&self) -> bool {
        let Some(build) = self.world.get_resource::<BuildTransaction>() else {
            return false;
        };
        self.world
            .resource::<terri_core::CommandQueue>()
            .as_slice()
            .iter()
            .any(ordinary::construction)
            || build.names.iter().any(|(selection, name)| match selection {
                RoomSelection::Outside => *name != saved_rooms(&build.baseline).outside_name,
                RoomSelection::Room(id) => saved_rooms(&build.baseline)
                    .record(*id)
                    .is_some_and(|room| room.name != *name),
            })
            || !same_authored(
                &build.baseline.previous.previous.previous.previous,
                &save::v35::capture(self),
            )
    }
    /// Exact cache identity across edits, names, sessions and successful loads.
    pub fn rooms_revision(&self) -> u64 {
        self.world
            .get_resource::<BuildEpoch>()
            .map_or(0, |epoch| epoch.0)
    }
    pub fn build_revision(&self) -> Option<u64> {
        self.world
            .get_resource::<BuildTransaction>()
            .map(|b| b.revision)
    }
    pub fn take_build_error(&mut self) -> Option<BuildCommitError> {
        // A diagnosis belongs to the entry or preparation that failed, never to
        // a later command error.
        self.world.remove_resource::<BuildDiagnosis>();
        let active = self
            .world
            .get_resource_mut::<BuildTransaction>()
            .and_then(|mut b| b.last_error.take());
        active.or_else(|| {
            self.world
                .get_resource_mut::<ordinary::NativeFeedback>()
                .and_then(|mut f| f.error.take())
        })
    }
    /// The rule that refused the latest Build entry or preparation, if it was one
    /// of the rules [`diagnose`] reads. Cleared when either is tried again, when
    /// a build error is taken, and when Build commits, cancels or ends.
    pub fn build_diagnosis(&self) -> Option<ValidationProblem> {
        self.world
            .get_resource::<BuildDiagnosis>()
            .and_then(|d| d.0)
    }
    pub fn begin_build(&mut self) -> Result<(), BuildCommitError> {
        self.world.remove_resource::<BuildDiagnosis>();
        if self.build_active() {
            return Err(BuildCommitError::AlreadyActive);
        }
        // [AP-undo-model] item 1: Build and the admin panel never overlap,
        // since each restores its own baseline.
        if self.admin_active() {
            return Err(BuildCommitError::AdminActive);
        }
        // A broken world must not be saved until a load replaces it. Build's
        // end and cancel install a restored world, which would drop that
        // mark, so Build does not open on it.
        if self.admin_broken() {
            return Err(BuildCommitError::AdminBroken);
        }
        if !self.world.resource::<terri_core::CommandQueue>().is_empty() {
            self.flush_commands();
            if let Some(error) = self.take_build_error() {
                return Err(error);
            }
        }
        let baseline = save::v42::capture(self);
        if let Err(error) = save::v42::restore(
            baseline.clone(),
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        ) {
            let problem = diagnose(&self.world);
            self.world.insert_resource(BuildDiagnosis(problem));
            return Err(error.into());
        }
        let epoch = next_epoch(&self.world).map_err(|_| BuildCommitError::CounterExhausted)?;
        let session = new_session()?;
        self.world.insert_resource(BuildEpoch(epoch));
        self.world.remove_resource::<ordinary::NativeFeedback>();
        let request_runtime = crate::social_episode::requests::runtime::capture(&self.world);
        let pool_contacts_required = crate::pool::contacts_required(&self.world);
        let rent_tiles = crate::rooms::rent_tiles(&self.world);
        self.world.insert_resource(BuildTransaction::new(
            baseline,
            request_runtime,
            session,
            pool_contacts_required,
            rent_tiles,
        ));
        Ok(())
    }
    pub fn stage_room_name(
        &mut self,
        selection: RoomSelection,
        name: String,
    ) -> Result<(), BuildCommitError> {
        let name = validate_room_name(&name).map_err(|_| BuildCommitError::InvalidName)?;
        let next = next_epoch(&self.world).map_err(|_| BuildCommitError::CounterExhausted)?;
        let mut b = self
            .world
            .get_resource_mut::<BuildTransaction>()
            .ok_or(BuildCommitError::NotActive)?;
        if let RoomSelection::Room(id) = selection {
            if saved_rooms(&b.baseline)
                .record(id)
                .is_none_or(|r| r.anchor.is_none())
            {
                return Err(BuildCommitError::InvalidRoom);
            }
        }
        if b.names.get(&selection) == Some(&name) {
            return Ok(());
        }
        b.invalidate()?;
        b.names.insert(selection, name);
        self.world.insert_resource(BuildEpoch(next));
        Ok(())
    }
    /// Selection uses translated confirmed membership, never provisional identities.
    pub fn build_rooms(&self) -> Result<Vec<BuildRoomReview>, BuildCommitError> {
        let b = self
            .world
            .get_resource::<BuildTransaction>()
            .ok_or(BuildCommitError::NotActive)?;
        let map = self.world.resource::<RoomMap>();
        let mut rows = review::rooms(
            map,
            self.world.resource::<SavedRooms>(),
            map,
            saved_rooms(&b.baseline),
        );
        for row in &mut rows {
            if let Some(name) = b.names.get(&row.selection) {
                row.name = name.clone();
            }
        }
        Ok(rows)
    }
    pub fn prepare_build_commit(
        &mut self,
        choices: RoomChoices,
    ) -> Result<BuildReview, BuildCommitError> {
        self.prepare_build_commit_projected(choices, |review| Ok(review.clone()))
    }

    /// Project a validated review before replacing the current preparation.
    /// Like ordinary preparation, this may settle newly queued input at entry.
    pub fn prepare_build_commit_projected<T>(
        &mut self,
        choices: RoomChoices,
        project: impl FnOnce(&BuildReview) -> Result<T, BuildCommitError>,
    ) -> Result<T, BuildCommitError> {
        self.prepare_build_commit_projected_validated(
            choices,
            |candidate| {
                save::v42::restore(
                    save::v42::capture(candidate),
                    candidate.world.resource::<Content>().0,
                    save::Carried::for_load(&candidate.world),
                )
                .map(|_| ())
            },
            project,
        )
    }

    /// Keep preparation atomic even when its final external-format validator refuses.
    #[cfg(test)]
    fn prepare_build_commit_validated(
        &mut self,
        choices: RoomChoices,
        validate: impl FnOnce(&Sim) -> Result<(), SaveError>,
    ) -> Result<BuildReview, BuildCommitError> {
        self.prepare_build_commit_projected_validated(
            choices,
            validate,
            |review| Ok(review.clone()),
        )
    }

    fn prepare_build_commit_projected_validated<T>(
        &mut self,
        choices: RoomChoices,
        validate: impl FnOnce(&Sim) -> Result<(), SaveError>,
        project: impl FnOnce(&BuildReview) -> Result<T, BuildCommitError>,
    ) -> Result<T, BuildCommitError> {
        self.world.remove_resource::<BuildDiagnosis>();
        if !self.build_active() {
            return Err(BuildCommitError::NotActive);
        }
        self.flush_commands();
        let b = self.world.resource::<BuildTransaction>();
        if let Some(
            error @ (BuildCommitError::CounterExhausted | BuildCommitError::AllocationFailed),
        ) = &b.last_error
        {
            return Err(error.clone());
        }
        let preparation = b
            .preparation
            .checked_add(1)
            .ok_or(BuildCommitError::CounterExhausted)?;
        let token = BuildToken {
            session: b.session,
            revision: b.revision,
            preparation,
        };
        let mut candidate = save::v42::restore(
            b.baseline.clone(),
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        ordinary::runtime::copy_feedback(&self.world, &mut candidate.world);
        let context = RoomChangeContext::capture(&candidate.world)?;
        let old_layout = candidate
            .world
            .resource::<terri_core::layout::SavedLayout>()
            .clone();
        let origin = crate::lot_frame::origin(&candidate.world);
        // [WB-beds]: the beds already outside every room before the session,
        // as an older save may hold; one left where it stood confirms.
        let outdoor_beds = beds_outside(&candidate.world, Some(&context.map.topology));
        candidate.world.insert_resource(Replaying);
        for (index, entry) in b.journal.iter().enumerate() {
            if commands::apply(&mut candidate.world, &entry.command).as_ref()
                != Some(&entry.expected)
            {
                return Err(BuildCommitError::ReplayMismatch { entry: index });
            }
            if entry.settle_inventory {
                crate::books::shelve_arrivals(&mut candidate.world);
            }
        }
        candidate.world.remove_resource::<Replaying>();
        let draft = save::v42::capture(self);
        if !same_apart_from_walk_steps(&save::v42::capture(&candidate), &draft) {
            return Err(BuildCommitError::DraftMismatch);
        }
        let no_net_change = same_authored(
            &b.baseline
                .previous
                .previous
                .previous
                .previous
                .previous
                .previous
                .previous,
            &draft
                .previous
                .previous
                .previous
                .previous
                .previous
                .previous
                .previous,
        );
        if no_net_change {
            candidate = save::v42::restore(
                b.baseline.clone(),
                self.world.resource::<Content>().0,
                save::Carried::for_load(&self.world),
            )?;
            ordinary::runtime::copy_feedback(&self.world, &mut candidate.world);
        }
        let now = crate::lot_frame::origin(&candidate.world);
        let offset = (
            now.0 as i32 - origin.0 as i32,
            now.1 as i32 - origin.1 as i32,
        );
        let topology = RoomTopology::from_world(&candidate.world)?;
        // A bed left where it stood keeps its entity and footprint, and its
        // place moves only with land bought west or north.
        let stood_outside = |(entity, definition, (x, y), footprint): &(
            Entity,
            u32,
            (u32, u32),
            terri_core::Footprint,
        )| {
            outdoor_beds.iter().any(|(e, d, (bx, by), f)| {
                e == entity
                    && d == definition
                    && f == footprint
                    && i64::from(*bx) + i64::from(offset.0) == i64::from(*x)
                    && i64::from(*by) + i64::from(offset.1) == i64::from(*y)
            })
        };
        if let Some(bed) = beds_outside(&candidate.world, Some(&topology))
            .into_iter()
            .find(|bed| !stood_outside(bed))
        {
            let object =
                draft_entity(&self.world, &candidate.world, bed.0).unwrap_or(bed.0.index_u32());
            return Err(BuildCommitError::BedOutside { object });
        }
        let proposal = match_rooms(&context.map, &topology, offset);
        let mut saved = saved_rooms(&b.baseline).clone();
        for (selection, name) in &b.names {
            match selection {
                RoomSelection::Outside => saved.outside_name = name.clone(),
                RoomSelection::Room(id) => {
                    if let Some(r) = saved.records.iter_mut().find(|r| r.id == *id) {
                        r.name = name.clone();
                    }
                }
            }
        }
        let resolved = resolve_rooms(&proposal, &choices, &saved)?;
        let groups = review::groups(
            &proposal,
            &context.map,
            offset,
            &old_layout,
            candidate
                .world
                .resource::<terri_core::layout::SavedLayout>(),
        );
        let rooms = review::rooms(
            &resolved.map,
            &resolved.saved,
            &context.map,
            saved_rooms(&b.baseline),
        );
        let retired_names = resolved
            .retired_ids
            .iter()
            .filter_map(|id| saved.record(*id).map(|r| (*id, r.name.clone())))
            .collect();
        let duties = if no_net_change && resolved.map == context.map {
            crate::rooms::install(&mut candidate.world, resolved.saved.clone())?;
            unchanged_duties(&candidate.world)
        } else {
            crate::chores::reconcile_committed_rooms(&mut candidate, &context, &resolved)?
        };
        if !no_net_change {
            final_maintenance(&mut candidate.world);
        }
        ordinary::runtime::refresh_derived(&mut candidate.world);
        if let Err(error) = validate(&candidate) {
            let problem = diagnose(&candidate.world);
            self.world.insert_resource(BuildDiagnosis(problem));
            return Err(error.into());
        }
        let review = BuildReview {
            token,
            groups,
            rooms,
            retired_names,
            duties,
            access: crate::world_geometry::access_report(&candidate.world),
        };
        let projected = project(&review)?;
        let mut b = self.world.resource_mut::<BuildTransaction>();
        b.preparation = preparation;
        b.prepared = Some(Prepared {
            review,
            candidate: Box::new(candidate),
            draft,
            overlaps: proposal.overlaps,
        });
        Ok(projected)
    }
    fn prepared_build(&self, token: BuildToken) -> Result<&Prepared, BuildCommitError> {
        let b = self
            .world
            .get_resource::<BuildTransaction>()
            .ok_or(BuildCommitError::NotActive)?;
        let prepared = b
            .prepared
            .as_ref()
            .filter(|p| {
                p.review.token == token
                    && token.session == b.session
                    && token.revision == b.revision
            })
            .ok_or(BuildCommitError::StaleToken)?;
        if !same_apart_from_walk_steps(&save::v42::capture(self), &prepared.draft) {
            return Err(BuildCommitError::DraftMismatch);
        }
        Ok(prepared)
    }
    pub fn validate_build_token(&self, token: BuildToken) -> Result<(), BuildCommitError> {
        self.prepared_build(token).map(|_| ())
    }
    /// Structural predecessor choices from the exact prepared overlap proposal.
    pub fn build_component_predecessors(
        &self,
        token: BuildToken,
        anchor: (u32, u32),
    ) -> Result<Vec<RoomId>, BuildCommitError> {
        let prepared = self.prepared_build(token)?;
        if !prepared
            .candidate
            .world
            .resource::<RoomMap>()
            .topology
            .components
            .iter()
            .any(|c| c.anchor == anchor)
        {
            return Err(BuildCommitError::InvalidRoom);
        }
        let count = prepared
            .overlaps
            .iter()
            .filter(|row| row.final_anchor == anchor)
            .count();
        let mut ids = Vec::new();
        ids.try_reserve_exact(count)
            .map_err(|_| BuildCommitError::AllocationFailed)?;
        ids.extend(
            prepared
                .overlaps
                .iter()
                .filter(|row| row.final_anchor == anchor)
                .map(|row| row.old_id),
        );
        Ok(ids)
    }
    pub fn build_component_tiles(
        &self,
        token: BuildToken,
        anchor: (u32, u32),
    ) -> Result<Vec<(u32, u32)>, BuildCommitError> {
        let map = self
            .prepared_build(token)?
            .candidate
            .world
            .resource::<RoomMap>();
        let component = map
            .topology
            .components
            .iter()
            .find(|c| c.anchor == anchor)
            .ok_or(BuildCommitError::InvalidRoom)?;
        Ok(component
            .cells
            .iter()
            .map(|c| (c % map.topology.width, c / map.topology.width))
            .collect())
    }
    pub fn commit_build(&mut self, token: BuildToken) -> Result<(), BuildCommitError> {
        self.commit_build_reviewed(token, false)
    }
    pub fn commit_build_with_access_ack(
        &mut self,
        token: BuildToken,
    ) -> Result<(), BuildCommitError> {
        self.commit_build_reviewed(token, true)
    }
    fn commit_build_reviewed(
        &mut self,
        token: BuildToken,
        acknowledged: bool,
    ) -> Result<(), BuildCommitError> {
        self.world.remove_resource::<BuildDiagnosis>();
        if !self.build_active() {
            return Err(BuildCommitError::NotActive);
        }
        if !acknowledged
            && self
                .prepared_build(token)?
                .review
                .access
                .requires_acknowledgment()
        {
            return Err(BuildCommitError::AccessAcknowledgmentRequired);
        }
        self.prepared_build(token)?;
        next_epoch(&self.world).map_err(|_| BuildCommitError::CounterExhausted)?;
        let session = new_session()?;
        let mut b = self.world.remove_resource::<BuildTransaction>().unwrap();
        let mut prepared = b.prepared.take().unwrap();
        // The review copied the activity log when it was prepared, and the
        // shell may have drained records since; installing that copy would
        // hand them over a second time.
        ordinary::runtime::carry_activity_log(&self.world, &mut prepared.candidate.world);
        let baseline = save::v42::capture(&prepared.candidate);
        let pool_contacts_required = crate::pool::contacts_required(&prepared.candidate.world);
        let rent_tiles = crate::rooms::rent_tiles(&prepared.candidate.world);
        let request_runtime =
            crate::social_episode::requests::runtime::capture(&prepared.candidate.world);
        match ordinary::runtime::install(self, *prepared.candidate) {
            Ok(()) => {
                self.world.insert_resource(BuildTransaction::new(
                    baseline,
                    request_runtime,
                    session,
                    pool_contacts_required,
                    rent_tiles,
                ));
                self.sync_render_buffer_after_commands();
                Ok(())
            }
            Err(e) => {
                self.world.insert_resource(b);
                Err(e.into())
            }
        }
    }
    pub fn discard_build_review(&mut self) -> Result<(), BuildCommitError> {
        let mut b = self
            .world
            .get_resource_mut::<BuildTransaction>()
            .ok_or(BuildCommitError::NotActive)?;
        b.preparation = b
            .preparation
            .checked_add(1)
            .ok_or(BuildCommitError::CounterExhausted)?;
        b.prepared = None;
        Ok(())
    }
    /// A world rebuilt from a session baseline, as Build's Cancel and the
    /// admin panel's Undo both build one ([AP-undo-restore] item 2 in
    /// `docs/specs/2026-11-20-admin-panel.md`): the baseline restored as a
    /// load restores it, this world's unsaved feedback copied across, the
    /// social request runtime captured with the baseline put back, and the
    /// derived caches rebuilt. Nothing is installed; the live world is
    /// untouched.
    pub(crate) fn restore_session_baseline(
        &self,
        baseline: SaveSnapshotV42,
        request_runtime: &crate::social_episode::requests::runtime::Runtime,
    ) -> Result<Sim, SaveError> {
        let mut restored = save::v42::restore(
            baseline,
            self.world.resource::<Content>().0,
            save::Carried::for_load(&self.world),
        )?;
        ordinary::runtime::copy_feedback(&self.world, &mut restored.world);
        crate::social_episode::requests::runtime::restore(request_runtime, &mut restored.world);
        ordinary::runtime::refresh_derived(&mut restored.world);
        Ok(restored)
    }
    /// Install a world rebuilt by [`Sim::restore_session_baseline`] and
    /// replayed since, as the admin panel's Undo does. A replay writes
    /// activity records the live world already holds or has handed over, so
    /// the live log is kept, as Build's Confirm keeps it.
    pub(crate) fn install_session_world(&mut self, mut candidate: Sim) -> Result<(), SaveError> {
        ordinary::runtime::carry_activity_log(&self.world, &mut candidate.world);
        ordinary::runtime::install(self, candidate)?;
        self.sync_render_buffer_after_commands();
        Ok(())
    }
    fn restore_build(&mut self, end: bool) -> Result<(), BuildCommitError> {
        self.world.remove_resource::<BuildDiagnosis>();
        let baseline = self
            .world
            .get_resource::<BuildTransaction>()
            .ok_or(BuildCommitError::NotActive)?
            .baseline
            .clone();
        let request_runtime = self
            .world
            .resource::<BuildTransaction>()
            .request_runtime
            .clone();
        let restored = self.restore_session_baseline(baseline, &request_runtime)?;
        ordinary::runtime::install(self, restored)?;
        if end {
            self.world.remove_resource::<BuildTransaction>();
        }
        self.sync_render_buffer_after_commands();
        Ok(())
    }
    pub fn cancel_build(&mut self) -> Result<(), BuildCommitError> {
        self.restore_build(false)
    }
    pub fn end_build(&mut self) -> Result<(), BuildCommitError> {
        self.restore_build(true)
    }
    pub(crate) fn committed_projection(&self) -> Option<Sim> {
        committed(&self.world).map(|snapshot| {
            save::v42::restore(
                snapshot.clone(),
                self.world.resource::<Content>().0,
                save::Carried::for_load(&self.world),
            )
            .expect("transaction baseline passed current validation")
        })
    }
}
/// The beds standing outside every room of `topology`, each with what it
/// is and where it stands, so the same bed left where it stood compares
/// equal across worlds ([WB-beds]).
fn beds_outside(
    world: &World,
    topology: Option<&RoomTopology>,
) -> Vec<(Entity, u32, (u32, u32), terri_core::Footprint)> {
    let Some(topology) = topology else {
        return Vec::new();
    };
    crate::placement::indoor_only_objects(world)
        .into_iter()
        .filter(|(_, origin, footprint)| !topology.footprint_indoors(*origin, *footprint))
        .filter_map(|(entity, origin, footprint)| {
            let definition = world.get::<terri_core::SmartObject>(entity)?.0 .0;
            Some((entity, definition, origin, footprint))
        })
        .collect()
}

/// The draft's entity index for the candidate's `entity`: the object of the
/// same definition standing at the same place.
fn draft_entity(draft: &World, candidate: &World, entity: Entity) -> Option<u32> {
    let object = candidate.get::<terri_core::SmartObject>(entity)?.0;
    let position = *candidate.get::<terri_core::Position>(entity)?;
    let mut query =
        draft.try_query::<(Entity, &terri_core::SmartObject, &terri_core::Position)>()?;
    query
        .iter(draft)
        .find(|(_, other, at)| other.0 == object && **at == position)
        .map(|(found, ..)| found.index_u32())
}

pub(crate) fn final_maintenance(world: &mut World) {
    crate::world_geometry::revalidate_routes(world);
    crate::reading::reconcile(world);
    crate::targeted_cleanup::prune(world);
    crate::seating::maintain(world);
    crate::privacy::maintain(world);
    crate::media::maintain(world);
    crate::social_episode::maintain(world);
    crate::gatherings::reconcile_runtime(world);
    crate::card_games::reconcile_runtime(world);
    crate::neglect::refresh(world);
    crate::chore_repair::reconcile(world);
    crate::social_conflicts::tick(world);
}
fn unchanged_duties(world: &World) -> DutyChangeReport {
    let assignments = world
        .get_resource::<terri_core::chores::SavedChores>()
        .map(|s| s.assignments.as_slice())
        .unwrap_or(&[]);
    DutyChangeReport {
        duties: crate::chores::keys(world)
            .into_iter()
            .map(|key| crate::chores::DutyChange {
                key,
                previous: Some(key),
                owner: assignments.iter().find(|a| a.key == key).map(|a| a.owner),
                kind: crate::chores::DutyChangeKind::Unchanged,
            })
            .collect(),
        ..Default::default()
    }
}
/// Ignore wire representation and transient activity planning when architecture
/// and every authored purchase, identity, placement and material are unchanged.
fn same_authored(a: &SaveSnapshotV35, b: &SaveSnapshotV35) -> bool {
    if a.surfaces != b.surfaces {
        return false;
    }
    // Held shifts are runtime state; compare the historical world envelope.
    let (a, b) = (a.gameplay_v20(), b.gameplay_v20());
    let a = &a.legacy.legacy.legacy.legacy;
    let b = &b.legacy.legacy.legacy.legacy;
    let av = &a.legacy.legacy.legacy.legacy.legacy.legacy.legacy.legacy;
    let bv = &b.legacy.legacy.legacy.legacy.legacy.legacy.legacy.legacy;
    let edges = |layout: &terri_core::layout::SavedLayout| {
        let mut rows = layout.edges().to_vec();
        rows.sort_by_key(|e| (e.axis as u8, e.x, e.y, e.doorway));
        rows
    };
    let windows = |layout: &terri_core::layout::SavedLayout| {
        let mut rows = layout.window_placements();
        rows.sort_by_key(|w| (w.line.axis as u8, w.line.x, w.line.y));
        rows
    };
    let architecture = if av.layout.has_edges() && bv.layout.has_edges() {
        edges(&av.layout) == edges(&bv.layout) && windows(&av.layout) == windows(&bv.layout)
    } else {
        av.layout == bv.layout
    };
    let objects = |v: &terri_core::SaveSnapshotV5| {
        v.world
            .entities
            .iter()
            .filter(|e| e.smart_object.is_some())
            .map(|e| (e.index, e.smart_object.clone(), e.position))
            .collect::<Vec<_>>()
    };
    let ab = &a.legacy.legacy.legacy.legacy.legacy.legacy.legacy.books;
    let bb = &b.legacy.legacy.legacy.legacy.legacy.legacy.legacy.books;
    architecture
        && a.legacy.legacy.legacy.lot_frame == b.legacy.legacy.legacy.lot_frame
        && a.legacy.legacy.legacy.funds_cents == b.legacy.legacy.legacy.funds_cents
        && (av.world.grid_width, av.world.grid_height)
            == (bv.world.grid_width, bv.world.grid_height)
        && av.world.blocked_tiles == bv.world.blocked_tiles
        && objects(av) == objects(bv)
        && av.object_facings == bv.object_facings
        && av.object_colourways == bv.object_colourways
        && av.retired_indices == bv.retired_indices
        && av.floors == bv.floors
        && ab.next_copy_id == bb.next_copy_id
        && ab.copies.len() == bb.copies.len()
        && ab.copies.iter().zip(&bb.copies).all(|(a, b)| {
            a.id == b.id && a.title_id == b.title_id && a.home == b.home && a.location == b.location
        })
}
pub(crate) fn reconcile_ordinary(
    world: &mut World,
    before: &RoomChangeContext,
    origin: (u32, u32),
) -> Result<(), RoomError> {
    let now = crate::lot_frame::origin(world);
    let proposal = match_rooms(
        &before.map,
        &RoomTopology::from_world(world)?,
        (
            now.0 as i32 - origin.0 as i32,
            now.1 as i32 - origin.1 as i32,
        ),
    );
    let mut saved = world.resource::<SavedRooms>().clone();
    // Matching validates records against the captured pre-edit map. Land has
    // already translated the draft anchors, so restore only their input frame.
    let offset = (
        now.0
            .checked_sub(origin.0)
            .ok_or(RoomError::InvalidArchitecture)?,
        now.1
            .checked_sub(origin.1)
            .ok_or(RoomError::InvalidArchitecture)?,
    );
    for record in &mut saved.records {
        if let Some((x, y)) = record.anchor {
            record.anchor = Some((
                x.checked_sub(offset.0).ok_or(RoomError::InvalidRegistry)?,
                y.checked_sub(offset.1).ok_or(RoomError::InvalidRegistry)?,
            ));
        }
    }
    let resolved = resolve_rooms(&proposal, &RoomChoices::default(), &saved)?;
    crate::chores::reconcile_committed_world(world, before, &resolved)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::Sim;
    use terri_core::{CommandQueue, SimClock, SimCommand};

    #[test]
    fn build_transaction_freezes_native_ticks_and_committed_saves() {
        let mut sim = Sim::new_from_shipped_lot();
        sim.begin_build().unwrap();
        let before = sim.save_snapshot_v17();
        let tick = sim.world().resource::<SimClock>().tick;
        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::SetFloor {
                x: 17,
                y: 13,
                covering: 4,
            });
        sim.flush_commands();
        assert_eq!(
            sim.save_snapshot_v17(),
            before,
            "persistence must retain the committed baseline"
        );
        sim.tick();
        assert_eq!(
            sim.world().resource::<SimClock>().tick,
            tick,
            "native tick must stay paused"
        );
    }
}

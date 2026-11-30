//! Content schema, validation, and the compiled pack.
//!
//! Deliberately free of `bevy_ecs` and of anything web. This crate is
//! read by `build.rs` at build time and by the simulation at run time,
//! so it has to compile for the host and for `wasm32-unknown-unknown`.

mod autonomy_tuning;
mod weather_tuning;
pub use weather_tuning::WeatherTuning;
pub mod books;
pub mod topics;
pub use autonomy_tuning::{AutonomyTuning, CreationInstinctBand};
pub mod compile;
#[cfg(test)]
mod published_pack_wire;
pub use books::{compile_books, BookDefinition, BooksFile, ReadingTuning};
pub mod error;
pub mod hierarchy;
mod need_tuning;
pub mod pack;
mod relationship_tuning;
pub use need_tuning::NeedInteractionTuning;
pub use relationship_tuning::RelationshipTuning;
pub mod schema;
pub mod swimming;

pub use compile::{compile, SIM_SPRITE};
pub use error::ContentError;
pub use pack::SeatUse;
pub use pack::SleepPlaceAccess;
pub use pack::{
    AffinityReach, CompiledActionSocket, CompiledActivity, CompiledAffinityKind, CompiledCareer,
    CompiledCareerPath, CompiledChain, CompiledChainStep, CompiledHouseholdMember,
    CompiledInteraction, CompiledLot, CompiledObject, CompiledPersonality, CompiledPlacement,
    CompiledPlacementSocket, CompiledPortal, CompiledPortalHinge, CompiledSkill,
    CompiledSocketFacing, CompiledSoundAction, CompiledTrait, CompiledTraitKind, CompiledVisual,
    CompiledVisualAction, CompiledVisualAnchor, CompiledVisualFacing, CompiledVoiceClip,
    ContentPack, DomesticTuning, FightRules, Footprint, ObjectDefId, Tuning,
};
pub use pack::{BillKind, BillsTuning, NeedMoodTuning, LONGEST_PRESENCE_FADE_TICKS};
pub use pack::{CompiledShift, ShiftView, SHIFT_DAY, SHIFT_EARLY, SHIFT_LATE, SHIFT_NIGHT};
pub use pack::{Facing, FacingSprites};
pub use pack::{MediaBehavior, RecipeBinding};
pub use pack::{ModelMetadata, PhysicalSeat};
pub use schema::{
    ActionSocketDef, AffinityKindDef, ArchetypeDef, AtlasFile, AtlasSpriteDef, DispositionDef,
    FrontDoorDef, FrontDoorVisualDef, HouseholdFile, HouseholdSimDef, InteractionDef, LotFile,
    NeedDef, NeedsFile, ObjectDef, ObjectsFile, PersonalitiesFile, PlacementDef, PortalEntryDef,
    SkillDef, SkillsFile, TraitDef, TraitsFile, TuningFile, VisualDef, VoiceClipDef, VoiceFile,
    WallDef, MAX_HOUSEHOLD_SIZE, SHIFT_KIND_NAMES, STANDARD_SHIFT_ID, TRAIT_KINDS, WEEKDAY_NAMES,
};

use std::sync::OnceLock;

/// Written by `build.rs` from `content/*.toml` into `OUT_DIR`, so these
/// bytes and the source content cannot disagree: they are produced by
/// the same build that compiles this file.
static PACK_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/content_pack.postcard"));

/// Frozen pre-skills definitions for older published V1-V5 source validation.
pub fn pre_books_pack() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| {
        postcard::from_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/pre_books_pack.postcard"
        )))
        .expect("build-time frozen content pack decodes")
    })
}

/// Published skills and repetition content, before owned books.
pub fn published_pre_books_pack() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| {
        postcard::from_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/published_pre_books_pack.postcard"
        )))
        .expect("build-time published content pack decodes")
    })
}

/// Published affinity and calendar contract before household chores and physical table sitting.
pub fn affinity_pre_books_pack() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| {
        postcard::from_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/affinity_pre_books_pack.postcard"
        )))
        .expect("frozen affinity pack decodes")
    })
}
/// Immutable published affinity/calendar/chore era before owned books.
pub fn latest_pre_books_pack() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| {
        postcard::from_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/latest_pre_books_pack.postcard"
        )))
        .expect("frozen published pack decodes")
    })
}
pub fn contextual_pre_books_pack() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| {
        postcard::from_bytes(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/contextual_pre_books_pack.postcard"
        )))
        .expect("frozen contextual published pack decodes")
    })
}
pub fn is_latest_pre_books_pack(pack: &ContentPack) -> bool {
    std::ptr::eq(pack, latest_pre_books_pack()) || std::ptr::eq(pack, contextual_pre_books_pack())
}

/// Explicit historical adapters apply only to these two frozen source eras.
pub fn is_pre_books_pack(pack: &ContentPack) -> bool {
    std::ptr::eq(pack, pre_books_pack())
        || std::ptr::eq(pack, published_pre_books_pack())
        || std::ptr::eq(pack, affinity_pre_books_pack())
        || is_latest_pre_books_pack(pack)
}

/// The compatibility shape of the content a Save V1 can point at, hashed.
///
/// A save records this value and refuses to load against content whose
/// answer differs, because a `SavedEating` naming interaction 2 of the
/// bookcase is nonsense against a bookcase that now offers one.
///
/// **This used to hash the whole serialised pack, and that was wrong in
/// a way the owner had to report.** Every deploy invalidated every save,
/// because every deploy changed something: a balance number, a new
/// sprite, a renamed sim. The message "Saved game is invalid. Starting a
/// new game." was accurate and useless - the save was fine, and nothing
/// it referred to had moved.
///
/// What is hashed here is the part of a `SaveSnapshotV1` address that the
/// snapshot itself cannot validate by name:
///
/// * Each object's base direction, footprint, resolved station-role names, interaction ids IN
///   ORDER, and advertised chain ids IN FLYOUT ORDER. Saves name objects by
///   string, so object declaration order is free; interaction and flyout rows
///   are numeric, so their order is not. Station roles decide where a restored
///   running chain will continue.
/// * Ordered physical sleeping-place IDs and their approach tile sets. Saved
///   ordinals keep their meaning; new paths use the current authored access.
/// * The social vocabulary's ids in order - `SavedSocialising` holds an
///   index into it.
/// * The voice clip ids IN ORDER and their durations -
///   `SavedConversationVoice` holds two indices into the list, and the
///   conversation's remaining ticks were computed from those clips' lengths.
///   Re-cutting a clip without renaming it changes what its index means just
///   as surely as reordering the list does, so the duration is hashed as well
///   as the id.
/// * Each chain's id and ordered structural steps - `SavedChainState` holds a
///   step index, so a same-length reorder must not silently resume a different
///   station or hand-off.
/// * Trait ids and their kind. Trait state is saved by id, but a capability
///   level must never be reinterpreted as a condition severity.
/// * The optional front-door coordinate plus each portal's identity and return
///   landing. Save V1 persists the old collision grid, but career shifts still
///   path to the current pack's door and an AtWork worker's future return uses
///   the current landing.
///
/// What is deliberately NOT hashed: every number in `tuning.toml`, every
/// advert delta, label, duration, tag, object-interaction visual contract,
/// chain-step visual contract, object or chain-step sound action and activity,
/// action socket,
/// every sprite index, portal facing or hinge, every sim's NAME, the rest of
/// the lot, careers,
/// carried-item declaration order, and the circadian curve. Object, career,
/// trait, chain, and carried-item string
/// references are validated against the current pack while loading. Hobbies
/// remain raw tags; removing their last matching activity makes the hobby
/// inactive rather than making the save corrupt. A save that loads into
/// retuned content simply plays under the new numbers, which is what a player
/// wants and what a designer iterating on balance needs.
///
/// The cost of the narrower rule, stated plainly: change a delta and a
/// mid-flight interaction finishes under the new one. That is a save
/// continuing into a patched game, which is the normal thing for a game
/// to do. This remains one global digest, so adding an otherwise unrelated
/// object or trait still changes it. A later save revision can remove that false rejection
/// only by persisting stable ids beside every numeric row; pretending one hash
/// can infer which definitions a particular save used would be theatre.
pub fn content_fingerprint(pack: &ContentPack) -> u64 {
    let mut hasher = terri_core::FnvHasher::default();
    hasher.write_bytes(b"terrilives-sleep-place-access-v1");
    hasher.write_u64(pre_sleep_places_fingerprint(pack));
    let mut objects: Vec<_> = pack.objects.iter().collect();
    objects.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    hash_count(&mut hasher, objects.len());
    for object in objects {
        hash_text(&mut hasher, &object.id);
        hash_count(&mut hasher, object.sleep_places.len());
        for place in &object.sleep_places {
            hash_text(&mut hasher, &place.id);
            let mut approaches = place.approaches.clone();
            approaches.sort_unstable();
            hash_count(&mut hasher, approaches.len());
            for (x, y) in approaches {
                hasher.write_bytes(&x.to_le_bytes());
                hasher.write_bytes(&y.to_le_bytes());
            }
        }
    }
    let mut shelves: Vec<_> = pack
        .objects
        .iter()
        .filter(|o| o.shelf_capacity > 0 || !o.shelf_access.is_empty())
        .collect();
    shelves.sort_by(|a, b| a.id.cmp(&b.id));
    if !shelves.is_empty() {
        hasher.write_bytes(b"shelf-access-v1");
        hash_count(&mut hasher, shelves.len());
        for shelf in shelves {
            hash_text(&mut hasher, &shelf.id);
            hasher.write_u64(shelf.shelf_capacity.into());
            let mut access = shelf.shelf_access.clone();
            access.sort();
            hash_count(&mut hasher, access.len());
            for (x, y) in access {
                hasher.write_bytes(&x.to_le_bytes());
                hasher.write_bytes(&y.to_le_bytes());
            }
        }
    }
    hasher.finish()
}

/// Frozen algorithm used before authored sleeping-place access.
fn pre_sleep_places_fingerprint(pack: &ContentPack) -> u64 {
    let mut hasher = terri_core::FnvHasher::default();
    hasher.write_bytes(b"terrilives-object-facing-v1");
    hasher.write_u64(pre_facing_fingerprint(pack));
    let mut objects: Vec<_> = pack.objects.iter().collect();
    objects.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    for object in objects {
        hash_text(&mut hasher, &object.id);
        hasher.write_bytes(&[object.base_facing.code()]);
    }
    hasher.finish()
}

/// Frozen digest algorithm used by published saves before runtime direction.
fn pre_facing_fingerprint(pack: &ContentPack) -> u64 {
    let mut hasher = terri_core::FnvHasher::default();
    hasher.write_bytes(b"terrilives-save-compatibility-v1");

    let mut objects: Vec<_> = pack.objects.iter().collect();
    objects.sort_unstable_by(|left, right| left.id.cmp(&right.id));
    hash_count(&mut hasher, objects.len());
    for object in objects {
        hash_text(&mut hasher, &object.id);
        hasher.write_u64(object.footprint.width as u64);
        hasher.write_u64(object.footprint.depth as u64);

        let mut roles: Vec<_> = object
            .roles
            .iter()
            .map(|role| pack.roles[*role as usize].as_str())
            .collect();
        roles.sort_unstable();
        hash_count(&mut hasher, roles.len());
        for role in roles {
            hash_text(&mut hasher, role);
        }

        hash_count(&mut hasher, object.interactions.len());
        for interaction in &object.interactions {
            hash_text(&mut hasher, &interaction.id);
        }

        let object_id = pack
            .find(&object.id)
            .expect("object came from this validated pack");
        let advertised_chains: Vec<_> = pack
            .chains
            .iter()
            .filter(|chain| chain.advertised_by == object_id)
            .collect();
        hash_count(&mut hasher, advertised_chains.len());
        for chain in advertised_chains {
            hash_text(&mut hasher, &chain.id);
        }
    }

    hash_count(&mut hasher, pack.social.len());
    for interaction in &pack.social {
        hash_text(&mut hasher, &interaction.id);
    }

    hash_count(&mut hasher, pack.voice_clips.len());
    for clip in &pack.voice_clips {
        hash_text(&mut hasher, &clip.id);
        hasher.write_u64(clip.duration_ticks as u64);
    }

    match pack.lot.front_door {
        Some((x, y)) => {
            hasher.write_bytes(&[1]);
            hasher.write_u64(x as u64);
            hasher.write_u64(y as u64);
        }
        None => hasher.write_bytes(&[0]),
    }

    // A portal's identity and return landing change career routing, including
    // the future route of a worker saved while AtWork. Art and hinge remain
    // presentation-only, but these coordinates must invalidate a save unless
    // an exact reviewed migration says otherwise. Facing is not hashed either,
    // though the wall rules read it to find the front door's line ([OS-door]).
    // It follows from the door's tile together with the lot's size and house,
    // for which the compiler allows exactly one facing, and those are not
    // hashed; a content change to them is a change of the lot itself, the kind
    // [OS-migrate] meets with a reviewed migration. An empty vector
    // deliberately writes no bytes so this additive extension preserves every
    // deployed pre-portal structural digest. Sort by identity because no saved
    // state refers to the vector's declaration order.
    if !pack.portals.is_empty() {
        let mut portals: Vec<_> = pack.portals.iter().collect();
        portals.sort_unstable_by_key(|portal| (portal.position, portal.inward));
        hash_count(&mut hasher, portals.len());
        for portal in portals {
            hasher.write_u64(portal.position.0 as u64);
            hasher.write_u64(portal.position.1 as u64);
            hasher.write_u64(portal.inward.0 as u64);
            hasher.write_u64(portal.inward.1 as u64);
        }
    }

    let mut chains: Vec<_> = pack.chains.iter().collect();
    chains.sort_unstable_by(|left, right| left.id.cmp(&right.id));
    hash_count(&mut hasher, chains.len());
    for chain in chains {
        hash_text(&mut hasher, &chain.id);
        hash_count(&mut hasher, chain.steps.len());
        for step in &chain.steps {
            hash_text(&mut hasher, &pack.roles[step.role as usize]);
            hash_optional_text(
                &mut hasher,
                step.yields
                    .map(|kind| pack.item_kinds[kind as usize].as_str()),
            );
            match step.transforms {
                Some((from, to)) => {
                    hasher.write_bytes(&[1]);
                    hash_text(&mut hasher, &pack.item_kinds[from as usize]);
                    hash_text(&mut hasher, &pack.item_kinds[to as usize]);
                }
                None => hasher.write_bytes(&[0]),
            }
            hash_optional_text(
                &mut hasher,
                step.consumes
                    .map(|kind| pack.item_kinds[kind as usize].as_str()),
            );
        }
    }

    let mut traits: Vec<_> = pack.traits.iter().collect();
    traits.sort_unstable_by(|left, right| left.id.cmp(&right.id));
    hash_count(&mut hasher, traits.len());
    for trait_def in traits {
        hash_text(&mut hasher, &trait_def.id);
        let kind = match trait_def.kind {
            CompiledTraitKind::Disposition { .. } => 0,
            CompiledTraitKind::Capability { .. } => 1,
            CompiledTraitKind::Condition { .. } => 2,
        };
        hasher.write_bytes(&[kind]);
    }

    hasher.finish()
}

/// The full-pack fingerprints emitted by every distinct public Save V1
/// content shape before the compatibility digest replaced that algorithm.
///
/// Each legacy key maps to the one reviewed compatibility shape it may enter.
/// Pairing both sides is important: an incompatible future content edit moves
/// the current digest and automatically closes these bridges instead of
/// treating an old opaque hash as a permanent skeleton key.
const LEGACY_FULL_PACK_FINGERPRINT_MIGRATIONS: &[(u64, u64)] = &[
    // 115ad03, where Save V1 first shipped.
    (0x9d22_8822_6933_d3c7, 0xa020_602a_6acd_3a90),
    // b772ab9 through ebfa686. Those public revisions compiled identically.
    (0x263e_ed3b_bdcb_a7d0, 0xa020_602a_6acd_3a90),
    // 3a5e936, the Muted Line and circadian release.
    (0x08ec_6011_bc11_7ad8, 0xa020_602a_6acd_3a90),
    // 72d67c5, the last public full-pack fingerprint before this migration.
    (0x2eb2_02fa_e70e_4939, 0xa020_602a_6acd_3a90),
];

// **The recorded voices moved this target, and they also moved the SAVE WIRE
// FORMAT**, which is worth knowing before reading the bridges above as a
// compatibility promise. `SavedEntity` gained `conversation_voice`, and
// postcard is not self-describing, so a file written by any earlier build
// cannot be read back: each saved entity is now one field short, and the
// one-byte padding retry in `load_bytes` cannot rescue it because the new
// field sits inside a repeated record rather than at the end of the
// snapshot. Whether such a file is rejected for running out of input or for
// failing validation after misparsing, the outcome is the same and no bridge
// below is consulted. They are kept because they cost nothing and the
// structure has to survive the next content-only change, not because a save
// from 72d67c5 can still be loaded. The player-visible consequence is that
// this release resets saved games, which the shell already reports as
// "Saved game is invalid. Starting a new game."
//
// Front-door portals moved the reviewed target again without changing the
// Save V1 wire format. Portal presence, identity and return landing affect a
// worker's route, so the digest sees them. The separate pre-portal bridge
// accepts the immediately preceding structural digest only for this exact
// reviewed landing; moving it later closes the bridge automatically.

/// Reviewed structural-digest migrations that do not carry any legacy data
/// rewrite. The first bridge adds interaction row zero to two formerly inert
/// objects while retaining their string ids, positions, footprints, entities,
/// and blocked tiles. Object declaration order is deliberately free. A valid
/// save from the source shape cannot refer to either new row because neither
/// row existed there.
///
/// Keep this separate from [`LEGACY_FULL_PACK_FINGERPRINT_MIGRATIONS`]: that
/// table also authorises the historical household-name rewrite, while an
/// ordinary current-format save carrying the source digest must retain every
/// saved name verbatim.
const PRIOR_STRUCTURAL_FINGERPRINT_MIGRATIONS: &[(u64, u64)] =
    &[(0x26d5_982c_9af8_3de8, 0xa020_602a_6acd_3a90)];

/// The exact rotated-bathtub digest immediately before front-door portals
/// gained a route landing. That source already has the current interaction
/// rows and geometry and needs no legacy data rewrite. Keeping this separate from
/// [`PRIOR_STRUCTURAL_FINGERPRINT_MIGRATIONS`] prevents a valid aquarium or
/// exercise-bike action from being mistaken for an impossible old row-zero
/// reference during load validation.
const PRE_PORTAL_FINGERPRINT_MIGRATIONS: &[(u64, u64)] =
    &[(0xbcdd_476e_1e23_8ab0, 0xfdf5_87d9_437f_bfd0)];

/// The exact digest of the last public build with three traits, paired with
/// the one reviewed shape it may enter: the same content with the twelve
/// library traits appended - [TL-old-saves] in
/// `docs/specs/2026-09-21-trait-library-and-traits-panel.md`.
///
/// Why this bridge is safe: a save names traits by string id and the loader
/// checks each id against the current pack, and the destination holds every
/// source trait id with its source kind. Nothing a source save can say changes
/// meaning. `removing_the_appended_traits_reproduces_the_previous_public_digest`
/// pins the source end and `the_trait_library_digest_is_pinned` the
/// destination end, so any other structural edit closes the bridge.
///
/// **Adding another trait moves the destination and closes this bridge.** Add
/// the digest being left as a new source row, and re-point every row here at
/// the new destination, in the same change that adds the trait.
const PRE_TRAIT_LIBRARY_FINGERPRINT_MIGRATIONS: &[(u64, u64)] =
    &[(0x4dab_6950_757c_1f15, 0xc2cf_2919_84ed_61f7)];

/// Whether a Save V1 fingerprint may load against this content pack.
///
/// New saves carry [`content_fingerprint`]. The small migration table accepts
/// every distinct fingerprint the public game emitted under the retired
/// whole-pack algorithm, but only while the current structural digest remains
/// the specifically reviewed target.
pub fn content_fingerprint_matches(pack: &ContentPack, saved: u64) -> bool {
    let exact = content_fingerprint(pack);
    let before_places = reviewed_pre_sleep_places_target(exact);
    let current = reviewed_pre_facing_target(before_places);
    if saved == exact {
        return true;
    }
    if let Some(source) = pre_meals_content(pack) {
        if content_fingerprint_matches(&source, saved) {
            return true;
        }
    }
    saved == before_places
        || saved == current
        || PRE_TRAIT_LIBRARY_FINGERPRINT_MIGRATIONS
            .iter()
            .any(|&(prior, target)| saved == prior && before_places == target)
        || LEGACY_FULL_PACK_FINGERPRINT_MIGRATIONS
            .iter()
            .any(|&(legacy, target)| saved == legacy && current == target)
        || PRIOR_STRUCTURAL_FINGERPRINT_MIGRATIONS
            .iter()
            .any(|&(prior, target)| saved == prior && current == target)
        || PRE_PORTAL_FINGERPRINT_MIGRATIONS
            .iter()
            .any(|&(prior, target)| saved == prior && current == target)
}

/// Exact content shapes whose meal program counters already use the current recipe.
/// Older accepted shapes still require meal migration and must not enter this route.
pub fn content_fingerprint_has_current_recipe(pack: &ContentPack, saved: u64) -> bool {
    let current = content_fingerprint(pack);
    saved == current || (saved == 0x85a2_d140_0dff_9da1 && current == 0xcf78_7472_e9e8_38f5)
}

/// Exact reviewed source for the six-stage meal and appended domestic chains.
/// A changed destination closes this bridge; an old program counter is mapped
/// by terri-sim before its station reference is validated against new content.
pub fn pre_meals_content(pack: &ContentPack) -> Option<ContentPack> {
    let source_digest = match content_fingerprint(pack) {
        0xcf78_7472_e9e8_38f5 => 0xb38e_71a1_23bb_8273,
        _ => return None,
    };
    let mut source = pack.clone();
    source.chains.retain(|chain| chain.id == "cook_dinner");
    let meal = source
        .chains
        .iter_mut()
        .find(|chain| chain.id == "cook_dinner")?;
    if meal.steps.len() != 6 {
        return None;
    }
    meal.steps.drain(3..5);
    let eating = source
        .roles
        .iter()
        .position(|role| role == "eating_surface")? as u32;
    source.chains[0].steps[3].role = eating;
    for role_name in ["dish_sink", "meal_table"] {
        let removed = source.roles.iter().position(|role| role == role_name)? as u32;
        source.roles.remove(removed as usize);
        for object in &mut source.objects {
            object.roles.retain(|role| *role != removed);
            for role in &mut object.roles {
                if *role > removed {
                    *role -= 1;
                }
            }
        }
        for chain in &mut source.chains {
            for step in &mut chain.steps {
                if step.role > removed {
                    step.role -= 1;
                }
            }
        }
    }
    (content_fingerprint(&source) == source_digest).then_some(source)
}

/// Whether `saved` is one of the retired whole-pack fingerprints accepted by
/// the migration table for this exact current content shape.
pub fn content_fingerprint_is_legacy(pack: &ContentPack, saved: u64) -> bool {
    if let Some(source) = pre_meals_content(pack) {
        return content_fingerprint_is_legacy(&source, saved);
    }
    let current =
        reviewed_pre_facing_target(reviewed_pre_sleep_places_target(content_fingerprint(pack)));
    LEGACY_FULL_PACK_FINGERPRINT_MIGRATIONS
        .iter()
        .any(|&(legacy, target)| saved == legacy && current == target)
}

/// Whether `saved` is the exact pre-aquarium structural digest accepted by the
/// narrow interaction-row bridge for this content pack.
///
/// Save validation uses this classification to reject impossible references
/// to the two rows that did not exist in that source shape. Keep it separate
/// from [`content_fingerprint_is_legacy`]: this bridge never authorises the
/// historical household-name rewrite.
pub fn content_fingerprint_is_prior_structural(pack: &ContentPack, saved: u64) -> bool {
    if let Some(source) = pre_meals_content(pack) {
        return content_fingerprint_is_prior_structural(&source, saved);
    }
    let current =
        reviewed_pre_facing_target(reviewed_pre_sleep_places_target(content_fingerprint(pack)));
    PRIOR_STRUCTURAL_FINGERPRINT_MIGRATIONS
        .iter()
        .any(|&(prior, target)| saved == prior && current == target)
}

/// Whether `saved` comes from any accepted public shape before the aquarium
/// and exercise-bike interaction rows existed.
///
/// Those snapshots may load against this reviewed destination, but they may
/// not reinterpret row zero on either formerly inert persistence key as a
/// historical action. The current digest is deliberately excluded.
pub fn content_fingerprint_is_pre_aquarium_bike(pack: &ContentPack, saved: u64) -> bool {
    content_fingerprint_is_legacy(pack, saved)
        || content_fingerprint_is_prior_structural(pack, saved)
}

fn hash_count(hasher: &mut terri_core::FnvHasher, count: usize) {
    hasher.write_u64(count as u64);
}

// Only these exact new structural shapes inherit the reviewed public bridges.
fn reviewed_pre_sleep_places_target(current: u64) -> u64 {
    match current {
        0xcf78_7472_e9e8_38f5 => 0x85a2_d140_0dff_9da1,
        0xb38e_71a1_23bb_8273 => 0xc2cf_2919_84ed_61f7,
        0x9ac7_e41e_24d4_c921 => 0xd396_b3f3_9e3c_6685,
        other => other,
    }
}

fn reviewed_pre_facing_target(current: u64) -> u64 {
    match current {
        // With the trait library ([TL-old-saves]): the shipped shape, and the
        // pre-rotation source `save/bathtub.rs` rebuilds from it at load time.
        0xc2cf_2919_84ed_61f7 => 0xfdf5_87d9_437f_bfd0,
        0xd396_b3f3_9e3c_6685 => 0xa020_602a_6acd_3a90,
        // The same two shapes with three traits, before the library.
        0x4dab_6950_757c_1f15 => 0xfdf5_87d9_437f_bfd0,
        0x93b0_a495_25ce_6e0c => 0xa020_602a_6acd_3a90,
        other => other,
    }
}

fn hash_text(hasher: &mut terri_core::FnvHasher, value: &str) {
    hash_count(hasher, value.len());
    hasher.write_bytes(value.as_bytes());
}

fn hash_optional_text(hasher: &mut terri_core::FnvHasher, value: Option<&str>) {
    match value {
        Some(value) => {
            hasher.write_bytes(&[1]);
            hash_text(hasher, value);
        }
        None => hasher.write_bytes(&[0]),
    }
}

/// The compiled content pack, deserialised once on first use.
///
/// Cannot fail at runtime: build.rs aborts the build on invalid content,
/// and the bytes are embedded from that same build.
pub fn pack() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| {
        postcard::from_bytes(PACK_BYTES).expect("embedded pack was written by build.rs")
    })
}

/// The shipped pack with no illness kinds, built once on first use. Tests
/// that guard a mechanism unrelated to illness run on it, so an illness
/// cannot change their recorded results ([IL-save] item 12 in
/// `docs/specs/2026-11-28-illness.md`).
pub fn shipped_without_illness() -> &'static ContentPack {
    static PACK: OnceLock<ContentPack> = OnceLock::new();
    PACK.get_or_init(|| ContentPack {
        illness: crate::pack::IllnessTable::HISTORICAL,
        ..pack().clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrated_meal_and_sleeping_digest_has_only_the_reviewed_current_recipe_bridge() {
        assert_eq!(content_fingerprint(pre_books_pack()), 0xcf78_7472_e9e8_38f5);
        assert_eq!(
            pre_sleep_places_fingerprint(pre_books_pack()),
            0x85a2_d140_0dff_9da1
        );
        assert!(content_fingerprint_has_current_recipe(
            pre_books_pack(),
            0x85a2_d140_0dff_9da1
        ));
        assert!(!content_fingerprint_has_current_recipe(
            pre_books_pack(),
            0xc2cf_2919_84ed_61f7
        ));
        assert!(!content_fingerprint_has_current_recipe(
            pre_books_pack(),
            0xb38e_71a1_23bb_8273
        ));
        let mut changed = pre_books_pack().clone();
        let bed = changed.find("double_bed").unwrap();
        changed.objects[bed.0 as usize].sleep_places[0].approaches[0].0 += 1;
        assert!(!content_fingerprint_has_current_recipe(
            &changed,
            0x85a2_d140_0dff_9da1
        ));
    }

    #[test]
    fn sleeping_place_geometry_rotates_from_the_authored_base() {
        let mut bed = pack().object(pack().find("double_bed").unwrap()).clone();
        // A nonsquare footprint makes a swapped dimension observable.
        bed.footprint = Footprint { width: 3, depth: 2 };
        bed.sleep_places[0].approaches = vec![(0, -1), (2, -1)];
        let expected = [
            vec![(0, -1), (2, -1)],
            vec![(2, 0), (2, 2)],
            vec![(2, 2), (0, 2)],
            vec![(-1, 2), (-1, 0)],
        ];
        for base in Facing::ALL {
            bed.base_facing = base;
            for (turn, expected) in expected.iter().enumerate() {
                let facing = Facing::ALL[(base.code() as usize + turn) % 4];
                assert_eq!(bed.sleep_approaches_at(0, facing).as_ref(), Some(expected));
            }
        }
    }

    #[test]
    fn sleeping_access_bridges_are_exact_and_keep_migration_classification() {
        let source = current_pre_rotation_pack();
        for (destination, saved, legacy, prior) in [
            (pre_books_pack(), 0xc2cf_2919_84ed_61f7, false, false),
            (&source, 0xd396_b3f3_9e3c_6685, false, false),
            (&source, 0x9d22_8822_6933_d3c7, true, false),
            (&source, 0x26d5_982c_9af8_3de8, false, true),
        ] {
            assert!(content_fingerprint_matches(destination, saved));
            assert_eq!(content_fingerprint_is_legacy(destination, saved), legacy);
            assert_eq!(
                content_fingerprint_is_prior_structural(destination, saved),
                prior
            );
            for change in 0..6 {
                let mut changed = destination.clone();
                let id = changed.find("double_bed").unwrap();
                let places = &mut changed.objects[id.0 as usize].sleep_places;
                match change {
                    0 => places[0].id.push_str("_changed"),
                    1 => places.swap(0, 1),
                    2 => places[0].approaches[0].0 += 1,
                    3 => places[0].approaches[0].1 -= 1,
                    4 => {
                        places[0].approaches.pop();
                    }
                    _ => {
                        places.pop();
                    }
                }
                assert!(
                    !content_fingerprint_matches(&changed, saved),
                    "mutation {change}"
                );
                assert!(!content_fingerprint_is_legacy(&changed, saved));
                assert!(!content_fingerprint_is_prior_structural(&changed, saved));
            }
        }
        for old_geometry in [
            0xd396_b3f3_9e3c_6685,
            0xa020_602a_6acd_3a90,
            0x26d5_982c_9af8_3de8,
        ] {
            assert!(
                !content_fingerprint_matches(pre_books_pack(), old_geometry),
                "rotation cannot be skipped"
            );
        }
        let mut reordered = pre_books_pack().clone();
        let id = reordered.find("double_bed").unwrap();
        reordered.objects[id.0 as usize].sleep_places[0]
            .approaches
            .reverse();
        assert_eq!(
            content_fingerprint(&reordered),
            content_fingerprint(pre_books_pack()),
            "approach tie breaking uses coordinates, not declaration order"
        );
    }

    #[test]
    fn facing_digest_targets_are_pinned() {
        assert_eq!(
            pre_sleep_places_fingerprint(&without_the_trait_library(
                pre_meals_content(pre_books_pack()).unwrap()
            )),
            0x4dab_6950_757c_1f15
        );
        let mut source = pre_rotation_pack();
        let tub = source.find("bathtub").unwrap();
        source.objects[tub.0 as usize].base_facing = Facing::SouthEast;
        assert_eq!(pre_sleep_places_fingerprint(&source), 0x93b0_a495_25ce_6e0c);
    }

    /// [TL-library]: fifteen traits, the three old ones first and unmoved,
    /// in the kinds the design names.
    #[test]
    fn the_shipped_trait_library_holds_fifteen_traits_in_a_fixed_order() {
        let ids: Vec<&str> = pack().traits.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "television_devotee",
                "cannot_cook",
                "low_spirits",
                "bookworm",
                "keen_cyclist",
                "exercise_averse",
                "fish_watcher",
                "chatterbox",
                "private_person",
                "television_averse",
                "couch_averse",
                "out_of_shape",
                "slow_reader",
                "isolated",
                "cooped_up",
            ],
            "the library is append-only: a sim's Traits component stores these indices"
        );
        let count = |wanted: u8| {
            pack()
                .traits
                .iter()
                .filter(|t| {
                    wanted
                        == match t.kind {
                            CompiledTraitKind::Disposition { .. } => 0,
                            CompiledTraitKind::Capability { .. } => 1,
                            CompiledTraitKind::Condition { .. } => 2,
                        }
                })
                .count()
        };
        assert_eq!((count(0), count(1), count(2)), (9, 3, 3));
    }

    /// [SK-content]: three skills, one per capability tag, in a fixed order,
    /// on the ladder [SK-model] names.
    #[test]
    fn the_shipped_skills_cover_the_three_capability_tags_in_a_fixed_order() {
        let pack = pack();
        let ids: Vec<&str> = pack.skills.iter().map(|skill| skill.id.as_str()).collect();
        assert_eq!(ids, ["cooking", "exercise", "reading"]);
        for skill in &pack.skills {
            assert_eq!(skill.levels, 10, "{}", skill.id);
            assert!(
                skill.practice_per_attempt > 0.0 && skill.practice_per_attempt <= 0.1,
                "{}",
                skill.id
            );
            assert!(!skill.label.is_empty() && !skill.description.is_empty());
            assert!(skill.description.len() <= 80, "{}", skill.id);
        }
        let tags: Vec<&str> = pack.skills.iter().map(|skill| skill.tag.as_str()).collect();
        assert_eq!(tags, ["cooking", "exercise", "reading"]);
        for worn in pack
            .traits
            .iter()
            .filter(|t| matches!(t.kind, CompiledTraitKind::Capability { .. }))
        {
            assert!(
                tags.contains(&worn.tag.as_str()),
                "capability {} has a skill",
                worn.id
            );
        }
        assert!((pack.tuning.skill_level_cost - 0.1).abs() < f32::EPSILON);
        // A flat ladder until the owner tunes it: every level costs the same.
        assert_eq!(pack.tuning.skill_level_growth, 1.0);
    }

    /// [OD-content]: the shipped overdoing knobs, exactly as the spec names
    /// them.
    #[test]
    fn the_shipped_overdoing_tuning_matches_the_spec() {
        let tuning = pack().tuning;
        assert_eq!(tuning.habituation_max, 3.0);
        assert_eq!(tuning.overdoing_threshold, 1.0);
        assert_eq!(tuning.overdoing_penalty, 20.0);
        assert_eq!(tuning.sick_threshold, 2.5);
        assert_eq!(tuning.sick_penalty, 25.0);
    }

    /// [CAL-week] and [CAL-careers]: a new game starts on a Monday, and the
    /// office job works Monday to Friday, so days 6 and 7 are its first
    /// weekend.
    #[test]
    fn the_shipped_calendar_content_matches_the_spec() {
        let pack = pack();
        assert_eq!(pack.tuning.first_weekday, 0);
        let office = pack
            .careers
            .iter()
            .find(|career| career.id == "office_job")
            .expect("the shipped pack declares the office job");
        assert_eq!(office.working_days, 0b0011111);
    }

    /// Shifts (issue 296, [WS-content]): eight paths in the shipped order,
    /// 32 rows, and rows 0 to 11 as they were before shifts apart from
    /// issue 298's raise, so the shipped worker's save and every older save
    /// still name the same jobs.
    #[test]
    fn the_shipped_careers_hold_eight_paths_with_the_first_twelve_rows_unchanged() {
        let pack = pack();
        let paths: Vec<&str> = pack.career_paths.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            paths,
            [
                "office",
                "cafe",
                "night_watch",
                "hospital",
                "warehouse",
                "library",
                "restaurant_kitchen",
                "buses"
            ]
        );
        assert_eq!(pack.careers.len(), 32);
        let mf = 0b0011111;
        let tue_sat = 0b0111110;
        let sun_thu = 0b1001111;
        let before: [(&str, &str, u32, u32, u8, u32, u32); 12] = [
            ("office_job", "Office clerk", 360, 480, mf, 120, 150),
            (
                "office_senior_clerk",
                "Senior clerk",
                360,
                480,
                mf,
                160,
                200,
            ),
            ("office_manager", "Office manager", 420, 540, mf, 220, 280),
            (
                "office_director",
                "Director of paperwork",
                480,
                540,
                mf,
                320,
                400,
            ),
            (
                "cafe_lowly_barista",
                "Lowly barista",
                330,
                420,
                tue_sat,
                80,
                100,
            ),
            ("cafe_barista", "Barista", 330, 420, tue_sat, 90, 120),
            ("cafe_shift_lead", "Shift lead", 360, 480, tue_sat, 130, 170),
            (
                "cafe_espresso_sorcerer",
                "Senior espresso sorcerer",
                360,
                480,
                tue_sat,
                200,
                260,
            ),
            (
                "night_watch_guard",
                "Night watch",
                1320,
                480,
                sun_thu,
                70,
                85,
            ),
            (
                "night_watch_senior",
                "Senior night watch",
                1320,
                480,
                sun_thu,
                85,
                105,
            ),
            (
                "night_watch_supervisor",
                "Night supervisor",
                1320,
                480,
                sun_thu,
                105,
                130,
            ),
            (
                "night_watch_keeper",
                "Keeper of the keys",
                1320,
                480,
                sun_thu,
                130,
                160,
            ),
        ];
        for (row, expected) in before.iter().enumerate() {
            let job = &pack.careers[row];
            assert_eq!(
                (
                    job.id.as_str(),
                    job.label.as_str(),
                    job.shift_start,
                    job.shift_ticks,
                    job.working_days,
                    job.pay,
                    job.pay_max
                ),
                {
                    // Issue 298 raised every wage by half, rounded half up
                    // ([WB-wages]); the rows keep issue 296's pay before it.
                    let raised = |pay: u32| (pay * 3).div_ceil(2);
                    let (id, label, start, ticks, days, pay, pay_max) = *expected;
                    (id, label, start, ticks, days, raised(pay), raised(pay_max))
                },
                "row {row}"
            );
            assert_eq!((job.path, job.level), (row as u32 / 4, row as u32 % 4));
        }
    }

    /// [WS-content]: each path's standard kind and every level's offered
    /// shifts, in the table's order with its times, days and weights. Every
    /// level of a path uses the same weights.
    #[test]
    fn the_shipped_shift_weights_match_the_spec() {
        const MON_FRI: u8 = 0b0011111;
        const WED_SUN: u8 = 0b1111100;
        const THU_MON: u8 = 0b1111001;
        const SUN_THU: u8 = 0b1001111;
        const FRI_TUE: u8 = 0b1110011;
        const TUE_SAT: u8 = 0b0111110;
        type Shift = (&'static str, u8, u32, u32, u8, u32);
        let expected: [(&str, u8, u32, &[Shift]); 8] = [
            (
                "office",
                SHIFT_DAY,
                19,
                &[("late", SHIFT_LATE, 720, 480, MON_FRI, 1)],
            ),
            (
                "cafe",
                SHIFT_EARLY,
                5,
                &[
                    ("day", SHIFT_DAY, 540, 420, WED_SUN, 3),
                    ("late", SHIFT_LATE, 780, 420, THU_MON, 2),
                ],
            ),
            (
                "night_watch",
                SHIFT_NIGHT,
                2,
                &[
                    ("weekend_nights", SHIFT_NIGHT, 1320, 480, WED_SUN, 2),
                    ("evening", SHIFT_LATE, 840, 480, MON_FRI, 1),
                ],
            ),
            (
                "hospital",
                SHIFT_DAY,
                4,
                &[
                    ("late", SHIFT_LATE, 900, 480, WED_SUN, 3),
                    ("night", SHIFT_NIGHT, 1380, 480, FRI_TUE, 3),
                ],
            ),
            (
                "warehouse",
                SHIFT_EARLY,
                4,
                &[
                    ("late", SHIFT_LATE, 780, 480, MON_FRI, 4),
                    ("night", SHIFT_NIGHT, 1260, 480, SUN_THU, 2),
                ],
            ),
            (
                "library",
                SHIFT_DAY,
                4,
                &[("late", SHIFT_LATE, 720, 480, MON_FRI, 1)],
            ),
            (
                "restaurant_kitchen",
                SHIFT_LATE,
                7,
                &[("day", SHIFT_DAY, 600, 480, TUE_SAT, 3)],
            ),
            (
                "buses",
                SHIFT_EARLY,
                4,
                &[
                    ("late", SHIFT_LATE, 810, 480, MON_FRI, 4),
                    ("weekend", SHIFT_EARLY, 330, 480, THU_MON, 2),
                ],
            ),
        ];
        let pack = pack();
        for (path, (id, kind, standard, shifts)) in pack.career_paths.iter().zip(expected) {
            assert_eq!(path.id, id);
            assert_eq!(path.levels.len(), 4, "{id}");
            for row in &path.levels {
                let job = &pack.careers[*row as usize];
                assert_eq!(
                    (job.standard_kind, job.standard_weight),
                    (kind, standard),
                    "{}",
                    job.id
                );
                let compiled: Vec<Shift> = job
                    .shifts
                    .iter()
                    .map(|s| {
                        (
                            s.id.as_str(),
                            s.kind,
                            s.shift_start,
                            s.shift_ticks,
                            s.working_days,
                            s.weight,
                        )
                    })
                    .collect();
                assert_eq!(compiled, shifts, "{}", job.id);
            }
        }
        // The new paths' standard shifts, from [WS-content]'s path lines.
        let first = |path: &str| {
            let path = pack
                .career_paths
                .iter()
                .find(|p| p.id == path)
                .expect("shipped");
            let job = &pack.careers[path.levels[0] as usize];
            (job.shift_start, job.shift_ticks, job.working_days)
        };
        assert_eq!(first("hospital"), (420, 480, MON_FRI));
        assert_eq!(first("warehouse"), (300, 480, MON_FRI));
        assert_eq!(first("library"), (540, 480, TUE_SAT));
        assert_eq!(first("restaurant_kitchen"), (840, 540, WED_SUN));
        assert_eq!(first("buses"), (330, 480, MON_FRI));
    }

    /// [WS-sleep] and [WS-search]: the shipped shift sleep offsets and the
    /// search temperature.
    #[test]
    fn the_shipped_shift_and_search_tuning_matches_the_spec() {
        let tuning = &pack().tuning;
        assert_eq!(
            [
                tuning.shift_sleep_offset_day,
                tuning.shift_sleep_offset_early,
                tuning.shift_sleep_offset_late,
                tuning.shift_sleep_offset_night
            ],
            [0, -60, 120, 660]
        );
        assert_eq!(tuning.career_search_temperature, 0.25);
        assert_eq!(tuning.need_fill_max_ticks, 240);
    }

    /// Issue 309 ([WL-tuning] in `docs/specs/2026-11-16-work-lateness.md`):
    /// the shipped lateness limit, ramp and remedy share, and the Bladder
    /// threshold below which a worker is relieved at work. A published pack
    /// and every frozen pre-books source reconstruct a limit of 0 and no
    /// relief, so the worlds they describe behave as before.
    #[test]
    fn the_shipped_work_lateness_tuning_matches_the_spec() {
        let tuning = &pack().tuning;
        assert_eq!(tuning.work_lateness_limit_ticks, 60);
        assert_eq!(tuning.work_lateness_ramp_ticks, 30);
        assert_eq!(tuning.work_lateness_remedy_share, 0.99);
        assert_eq!(tuning.work_bladder_relief_threshold, 50.0);
        for historical in [
            pre_books_pack(),
            published_pre_books_pack(),
            affinity_pre_books_pack(),
            latest_pre_books_pack(),
            contextual_pre_books_pack(),
        ] {
            assert_eq!(historical.tuning.work_lateness_limit_ticks, 0);
            assert_eq!(historical.tuning.work_bladder_relief_threshold, 0.0);
            assert_eq!(historical.tuning.work_lateness_ramp_ticks, 30);
            assert_eq!(historical.tuning.work_lateness_remedy_share, 0.99);
        }
    }

    /// [WB-tuning] in `docs/specs/2026-10-18-wages-and-bills.md`: the
    /// shipped night premium and every value of the `[bills]` block, the
    /// kinds in id order with their labels and charges.
    #[test]
    fn shift_pay_adds_the_night_premium_to_night_shifts_only() {
        let tuning = &pack().tuning;
        assert_eq!(tuning.shift_pay_cents(105, SHIFT_NIGHT), 12_075);
        assert_eq!(tuning.shift_pay_cents(105, SHIFT_DAY), 10_500);
        assert_eq!(tuning.shift_pay_cents(105, SHIFT_LATE), 10_500);
        assert_eq!(tuning.shift_pay_cents(1, SHIFT_NIGHT), 115);
    }

    #[test]
    fn the_shipped_bills_tuning_matches_the_spec() {
        let pack = pack();
        assert_eq!(pack.tuning.night_shift_premium_percent, 15);
        let bills = &pack.bills;
        assert_eq!(
            (
                bills.days_per_month,
                bills.grace_days,
                bills.late_fee_percent,
                bills.late_fee_cap_percent,
                bills.overdue_mood
            ),
            (7, 5, 5, 50, 8.0)
        );
        assert_eq!(
            [
                bills.rent_base_cents,
                bills.rent_indoor_tile_cents,
                bills.rent_outdoor_tile_cents,
                bills.electricity_base_cents,
                bills.water_base_cents,
                bills.transportation_base_cents,
                bills.commute_cents,
                bills.starting_funds_cents,
            ],
            [6000, 90, 20, 3000, 2000, 1000, 300, 40000]
        );
        let rows = |kinds: &[BillKind]| -> Vec<(String, String, i64, i64)> {
            kinds
                .iter()
                .map(|k| {
                    (
                        k.id.clone(),
                        k.label.clone(),
                        k.water_cents,
                        k.electricity_cents,
                    )
                })
                .collect()
        };
        let expect = |rows: &[(&str, &str, i64, i64)]| -> Vec<(String, String, i64, i64)> {
            rows.iter()
                .map(|(id, label, water, electricity)| {
                    (id.to_string(), label.to_string(), *water, *electricity)
                })
                .collect()
        };
        assert_eq!(
            rows(&bills.uses),
            expect(&[
                ("bath", "Baths", 90, 25),
                ("dishes", "Dish washing", 20, 0),
                ("hand_wash", "Hand washing", 5, 0),
                ("radio", "Radio", 0, 3),
                ("shower", "Showers", 60, 15),
                ("stove", "Stove cooking", 0, 40),
                ("television", "Television", 0, 20),
                ("toilet", "Toilet flushes", 10, 0),
            ])
        );
        assert_eq!(
            rows(&bills.daily),
            expect(&[
                ("aquarium", "Aquariums", 0, 10),
                ("fridge", "Fridges", 0, 20),
                ("lamp", "Lamps", 0, 5),
                ("pool", "Pools", 50, 60),
            ])
        );
        // A published pack and every frozen pre-books source keep the
        // shipped premium and charges, with no usage kinds, because their
        // content declares none.
        for historical in [
            pre_books_pack(),
            published_pre_books_pack(),
            affinity_pre_books_pack(),
            latest_pre_books_pack(),
            contextual_pre_books_pack(),
        ] {
            assert_eq!(historical.tuning.night_shift_premium_percent, 15);
            assert_eq!(
                historical.tuning.affinity_presence_fade_points_per_hour,
                5.0
            );
            // Issues 311 and 317: a source published before the Career tab
            // reconstructs the shipped window and history.
            assert_eq!(historical.tuning.go_to_work_window_ticks, 120);
            assert_eq!(historical.tuning.career_input_history_weeks, 52);
            // Issue 312: and the shipped admin panel knobs.
            assert_eq!(
                [
                    historical.tuning.admin_skip_max_hours,
                    historical.tuning.admin_skip_default_hours,
                    historical.tuning.admin_skip_ticks_per_frame,
                    historical.tuning.admin_bill_due_months,
                ],
                [168, 8, 300, 12]
            );
            // Issue 359: and the shipped topic memory knobs.
            assert_eq!(
                (
                    historical.tuning.topic_memory_fade_days,
                    [
                        historical.tuning.topic_memory_remember_floor,
                        historical.tuning.topic_memory_avoidance,
                        historical.tuning.topic_memory_min_factor,
                    ]
                ),
                (42, [0.3333, 0.9, 0.1])
            );
            // Illness slice 2: and the walking pace every pack had.
            assert_eq!(historical.tuning.walk_ticks_per_tile, 4);
            assert_eq!(historical.bills, BillsTuning::shipped_without_usage());
        }
        // Households from before bills started with nothing, so only the
        // starting funds differ from the shipped scalars.
        let shipped_scalars = BillsTuning {
            uses: Vec::new(),
            daily: Vec::new(),
            starting_funds_cents: 0,
            ..bills.clone()
        };
        assert_eq!(shipped_scalars, BillsTuning::shipped_without_usage());
    }

    /// [WB-wages]: every level's pay and pay maximum is the spec's table,
    /// 1.5 times the wage before issue 298, rounded half up to the dollar.
    /// The old wages are listed beside the new so a slip in either column
    /// is visible.
    #[test]
    fn the_shipped_wages_are_one_and_a_half_times_the_old_ones() {
        // Each level's old start and top pay, then the new ones.
        type Levels = [(u32, u32, u32, u32); 4];
        let table: [(&str, Levels); 8] = [
            (
                "office",
                [
                    (120, 150, 180, 225),
                    (160, 200, 240, 300),
                    (220, 280, 330, 420),
                    (320, 400, 480, 600),
                ],
            ),
            (
                "cafe",
                [
                    (80, 100, 120, 150),
                    (90, 120, 135, 180),
                    (130, 170, 195, 255),
                    (200, 260, 300, 390),
                ],
            ),
            (
                "night_watch",
                [
                    (70, 85, 105, 128),
                    (85, 105, 128, 158),
                    (105, 130, 158, 195),
                    (130, 160, 195, 240),
                ],
            ),
            (
                "hospital",
                [
                    (95, 120, 143, 180),
                    (125, 160, 188, 240),
                    (170, 220, 255, 330),
                    (235, 300, 353, 450),
                ],
            ),
            (
                "warehouse",
                [
                    (90, 110, 135, 165),
                    (110, 140, 165, 210),
                    (150, 190, 225, 285),
                    (210, 270, 315, 405),
                ],
            ),
            (
                "library",
                [
                    (85, 105, 128, 158),
                    (105, 130, 158, 195),
                    (140, 175, 210, 263),
                    (190, 240, 285, 360),
                ],
            ),
            (
                "restaurant_kitchen",
                [
                    (75, 95, 113, 143),
                    (100, 130, 150, 195),
                    (150, 195, 225, 293),
                    (230, 300, 345, 450),
                ],
            ),
            (
                "buses",
                [
                    (110, 135, 165, 203),
                    (130, 165, 195, 248),
                    (165, 205, 248, 308),
                    (205, 255, 308, 383),
                ],
            ),
        ];
        let pack = pack();
        let raised = |old: u32| (old * 3).div_ceil(2);
        let mut levels = 0;
        for (path_id, rows) in table {
            let path = pack
                .career_paths
                .iter()
                .find(|path| path.id == path_id)
                .unwrap_or_else(|| panic!("{path_id} ships"));
            assert_eq!(path.levels.len(), 4, "{path_id}");
            for (level, (old_pay, old_max, pay, pay_max)) in path.levels.iter().zip(rows) {
                let job = &pack.careers[*level as usize];
                assert_eq!((job.pay, job.pay_max), (pay, pay_max), "{}", job.id);
                assert_eq!(
                    (raised(old_pay), raised(old_max)),
                    (pay, pay_max),
                    "{}",
                    job.id
                );
                levels += 1;
            }
        }
        assert_eq!(levels, 32);
        assert_eq!(
            pack.careers.len(),
            32,
            "every shipped level is in the table"
        );
    }

    /// [WB-usage]: every usage mark of the shipped content is exactly the
    /// spec's table: each action and chain step listed carries its use
    /// kind, the listed types and the lighting category carry their daily
    /// kinds, and nothing else carries any.
    #[test]
    fn the_shipped_usage_marks_match_the_spec() {
        let pack = pack();
        let use_kind = |id: &str| pack.bills.uses.iter().position(|k| k.id == id).unwrap() as u16;
        let daily_kind =
            |id: &str| pack.bills.daily.iter().position(|k| k.id == id).unwrap() as u16;
        let mut actions = std::collections::BTreeMap::new();
        for object in &pack.objects {
            let type_id = object.metadata.as_ref().map(|m| m.type_id.as_str());
            let category = object.metadata.as_ref().map(|m| m.category_id.as_str());
            for action in &object.interactions {
                if !action.bill_uses.is_empty() {
                    actions.insert(
                        (object.id.clone(), action.id.clone()),
                        action.bill_uses.clone(),
                    );
                }
            }
            let expected_daily = match (category, type_id) {
                (Some("lighting"), _) => vec![daily_kind("lamp")],
                (_, Some("fridge")) => vec![daily_kind("fridge")],
                (_, Some("aquarium")) => vec![daily_kind("aquarium")],
                (_, Some("pool")) => vec![daily_kind("pool")],
                _ => Vec::new(),
            };
            assert_eq!(object.bill_daily, expected_daily, "{}", object.id);
        }
        // The actions by the template they come from: every model of a type
        // inherits its type's action, so each row is checked by action id.
        let expected_by_action = [
            ("take_shower", "shower"),
            ("soak", "bath"),
            ("wash_hands", "hand_wash"),
            ("wash_up", "hand_wash"),
            ("relieve_self", "toilet"),
            ("watch_tv", "television"),
            ("listen", "radio"),
        ];
        for ((object, action), uses) in &actions {
            let expected = expected_by_action
                .iter()
                .find(|(id, _)| id == action)
                .unwrap_or_else(|| {
                    panic!("{object} {action} carries {uses:?}, which the spec does not list")
                });
            assert_eq!(uses, &vec![use_kind(expected.1)], "{object} {action}");
        }
        for (action, _) in expected_by_action {
            assert!(
                actions.keys().any(|(_, id)| id == action),
                "some shipped object carries {action}"
            );
        }
        for chain in &pack.chains {
            for step in &chain.steps {
                let expected = match (chain.id.as_str(), step.label.as_str()) {
                    ("cook_dinner", "Cook") => vec![use_kind("stove")],
                    ("clean_dishes", "Wash dishes") => vec![use_kind("dishes")],
                    _ => Vec::new(),
                };
                assert_eq!(step.bill_uses, expected, "{} {}", chain.id, step.label);
            }
        }
        let simmer = pack
            .chains
            .iter()
            .find(|c| c.id == "cook_dinner")
            .and_then(|c| c.steps.iter().find(|s| s.label == "Simmer and stir"))
            .expect("the shipped dinner simmers");
        assert!(
            simmer.bill_uses.is_empty(),
            "the stove charges once, on Cook"
        );
    }

    /// [WB-beds]: the sleeping category sets `indoor_only`, so both shipped
    /// bed models carry it and no other model does.
    #[test]
    fn only_sleeping_models_are_indoor_only() {
        let indoor: Vec<&str> = pack()
            .objects
            .iter()
            .filter(|object| object.indoor_only)
            .map(|object| object.id.as_str())
            .collect();
        assert_eq!(indoor, ["bed", "double_bed"]);
        for object in &pack().objects {
            assert_eq!(
                object.indoor_only,
                object
                    .metadata
                    .as_ref()
                    .is_some_and(|m| m.category_id == "sleeping"),
                "{}",
                object.id
            );
        }
    }

    /// An exact fraction, enough for the household figure below.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Ratio(u128, u128);

    impl Ratio {
        fn new(numerator: u128, denominator: u128) -> Self {
            fn gcd(a: u128, b: u128) -> u128 {
                if b == 0 {
                    a
                } else {
                    gcd(b, a % b)
                }
            }
            let divisor = gcd(numerator, denominator).max(1);
            Ratio(numerator / divisor, denominator / divisor)
        }
        fn add(self, other: Ratio) -> Ratio {
            Ratio::new(self.0 * other.1 + other.0 * self.1, self.1 * other.1)
        }
        fn mul(self, other: Ratio) -> Ratio {
            Ratio::new(self.0 * other.0, self.1 * other.1)
        }
    }

    /// [WS-household]: three housemates each given a uniformly random path
    /// at its first level, each drawing a shift by that level's weights, all
    /// hold the same schedule (start, length and days, merged across paths)
    /// with probability 2441/512000, about 0.48 percent, and never above
    /// 1 percent, so a later content change cannot quietly undo issue 296.
    #[test]
    fn three_random_housemates_rarely_share_a_schedule() {
        let pack = pack();
        let paths = pack.career_paths.len() as u128;
        let mut schedules: Vec<((u32, u32, u8), Ratio)> = Vec::new();
        for path in &pack.career_paths {
            let job = &pack.careers[path.levels[0] as usize];
            let offered: Vec<_> = (0..job.shift_count())
                .filter_map(|index| job.shift(index))
                .filter(|shift| shift.weight > 0)
                .collect();
            let total: u128 = offered.iter().map(|shift| u128::from(shift.weight)).sum();
            for shift in offered {
                let key = (shift.shift_start, shift.shift_ticks, shift.working_days);
                let chance = Ratio::new(u128::from(shift.weight), total * paths);
                match schedules.iter_mut().find(|(known, _)| *known == key) {
                    Some((_, sum)) => *sum = sum.add(chance),
                    None => schedules.push((key, chance)),
                }
            }
        }
        let shared = schedules
            .iter()
            .fold(Ratio(0, 1), |sum, (_, p)| sum.add(p.mul(*p).mul(*p)));
        eprintln!(
            "three random housemates share a schedule with chance {}/{} over {} schedules",
            shared.0,
            shared.1,
            schedules.len()
        );
        assert_eq!(schedules.len(), 20);
        assert_eq!(shared, Ratio(2441, 512_000));
        assert!(shared.0 * 100 <= shared.1, "at most 1 percent");
    }

    /// [SEA-year] and [SEA-yard] in `docs/specs/2026-10-17-seasons.md`: a
    /// new game starts in Spring, each season lasts seven days, and Spring
    /// draws the grass as authored. The live tuning is not compared with
    /// the `Tuning::SHIPPED_*` values that packs published before the
    /// seasons reconstruct: a later retune changes the live file alone.
    #[test]
    fn the_shipped_season_content_matches_the_spec() {
        let tuning = &pack().tuning;
        assert_eq!(tuning.days_per_season, 7);
        assert_eq!(tuning.first_season, 0);
        assert_eq!(tuning.season_yard_looks[0], [0.0, 1.0, 0.0]);
        for [hue, strength, lightness] in tuning.season_yard_looks {
            assert!(hue.abs() <= 6.0, "seasonal grass must remain green");
            assert!(strength >= 0.9, "seasonal grass must retain its color");
            assert!(lightness.abs() <= 0.03, "seasonal tint must stay subtle");
        }
        // Autumn warms the green slightly and Winter lightens it: a turn
        // below zero, and a Winter strength below every other season's with
        // a lightness above every other season's.
        let [spring, summer, autumn, winter] = tuning.season_yard_looks;
        assert!(autumn[0] < 0.0);
        for other in [spring, summer, autumn] {
            assert!(winter[1] < other[1] && winter[2] > other[2]);
        }
    }

    /// [OA-kinds]: the four shipped kinds, in the order every person's values
    /// are listed in, each with its reach, its one object and, for the
    /// aquarium and the television, a trait tag.
    #[test]
    fn the_shipped_pack_has_four_affinity_kinds() {
        let pack = pack();
        let ids: Vec<&str> = pack.affinities.iter().map(|k| k.id.as_str()).collect();
        assert_eq!(ids, ["plants", "aquarium", "television", "radio"]);
        let labels: Vec<&str> = pack.affinities.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["plants", "aquarium", "television", "radio"]);
        let reaches: Vec<AffinityReach> = pack.affinities.iter().map(|k| k.reach).collect();
        assert_eq!(
            reaches,
            [
                AffinityReach::Presence,
                AffinityReach::Presence,
                AffinityReach::Use,
                AffinityReach::Use
            ]
        );
        let tags: Vec<Option<&str>> = pack
            .affinities
            .iter()
            .map(|k| k.trait_tag.as_deref())
            .collect();
        assert_eq!(tags, [None, Some("aquarium"), Some("television"), None]);

        let index = |id: &str| pack.find(id).expect("a shipped object").0;
        for (kind, object) in ["potted_plant", "reference_shelf", "television", "radio"]
            .into_iter()
            .enumerate()
        {
            assert_eq!(pack.affinities[kind].objects, [index(object)], "{object}");
            assert_eq!(
                pack.affinity_kind_of(index(object)),
                Some(kind as u32),
                "{object}"
            );
        }
        assert_eq!(pack.affinity_kind_of(index("sofa")), None);
    }

    /// [OA-values], [OA-presence], [OA-use]: the shipped affinity knobs,
    /// exactly as the plan names them.
    #[test]
    fn the_shipped_affinity_tuning_matches_the_spec() {
        let tuning = pack().tuning;
        assert_eq!(tuning.affinity_from_trait, 0.8);
        assert_eq!(tuning.affinity_presence_threshold, 0.2);
        assert_eq!(tuning.affinity_presence_points, 10.0);
        assert_eq!(tuning.affinity_presence_extra_points, 3.0);
        assert_eq!(tuning.affinity_presence_extra_cap, 3);
        assert_eq!(tuning.affinity_use_points, 15.0);
        assert_eq!(tuning.affinity_use_feeling_per_hour, 0.03);
        // Issue 344: one liked plant (10 points) fades over two game hours.
        assert_eq!(tuning.affinity_presence_fade_points_per_hour, 5.0);
        // Issues 311 and 317: Go to work opens two game hours before a
        // shift, and each person keeps 52 weeks of review inputs.
        assert_eq!(tuning.go_to_work_window_ticks, 120);
        assert_eq!(tuning.career_input_history_weeks, 52);
        // Issue 312 ([AP-tuning]): Skip ahead runs at most a game week,
        // starts at 8 hours and runs 300 ticks a frame; the Due selects
        // reach a year back.
        assert_eq!(tuning.admin_skip_max_hours, 168);
        assert_eq!(tuning.admin_skip_default_hours, 8);
        assert_eq!(tuning.admin_skip_ticks_per_frame, 300);
        assert_eq!(tuning.admin_bill_due_months, 12);
        // Issue 359: a memory fades over 42 game days; at least a third of
        // chats are remembered; a remembered dislike holds a topic back by up
        // to 0.9, never below a tenth of its weight.
        assert_eq!(tuning.topic_memory_fade_days, 42);
        assert_eq!(tuning.topic_memory_remember_floor, 0.3333);
        assert_eq!(tuning.topic_memory_avoidance, 0.9);
        assert_eq!(tuning.topic_memory_min_factor, 0.1);
        // Illness slice 2: a well housemate walks a tile in 4 minutes.
        assert_eq!(tuning.walk_ticks_per_tile, 4);
        assert_eq!(tuning.affinity_band_loves, 0.6);
        assert_eq!(tuning.affinity_band_likes, 0.2);
        assert_eq!(tuning.affinity_from_mild_trait, 0.4);
    }

    /// [SK-learning]: learning left the capability trait for the skill.
    #[test]
    fn capabilities_no_longer_carry_a_learning_rate() {
        let pack = pack();
        let cook = pack.traits.iter().find(|t| t.id == "cannot_cook").unwrap();
        assert_eq!(
            cook.kind,
            CompiledTraitKind::Capability {
                start_level: 0.25,
                fail_delta_scale: 0.0
            }
        );
    }

    /// "Avoids the couch" says sofas and armchairs, so every seat of that kind
    /// has to carry the tag the trait keys on. The reading chair is an
    /// armchair too, and was missed the first time.
    #[test]
    fn the_couch_trait_covers_every_sofa_and_armchair() {
        let couch = pack()
            .traits
            .iter()
            .find(|t| t.id == "couch_averse")
            .expect("shipped trait");
        assert_eq!(couch.tag, "lounging");
        for (object, interaction) in [
            ("sofa", "lounge"),
            ("long_sofa", "stretch_out"),
            ("armchair", "take_the_chair"),
            ("reading_chair", "settle_in"),
        ] {
            let id = pack().find(object).expect("shipped seat");
            let act = pack()
                .object(id)
                .interactions
                .iter()
                .find(|act| act.id == interaction)
                .expect("shipped interaction");
            assert!(
                act.tags.iter().any(|tag| tag == "lounging"),
                "{object}.{interaction} is a seat the couch trait claims to cover"
            );
        }
    }

    /// [L26]/[L29] applied to traits.toml: a multiplier pasted into a start
    /// level has to change some test's answer, and it cannot while two slots
    /// hold the same number. A capability carries two numbers since its
    /// learning rate moved to the skill with its tag ([SK-learning]).
    #[test]
    fn the_trait_library_numbers_are_pairwise_distinct() {
        let mut numbers: Vec<(f32, String)> = Vec::new();
        for t in &pack().traits {
            match t.kind {
                CompiledTraitKind::Disposition { score_multiplier } => {
                    numbers.push((score_multiplier, format!("{}.score_multiplier", t.id)));
                }
                CompiledTraitKind::Capability {
                    start_level,
                    fail_delta_scale,
                } => {
                    numbers.push((start_level, format!("{}.start_level", t.id)));
                    numbers.push((fail_delta_scale, format!("{}.fail_delta_scale", t.id)));
                }
                CompiledTraitKind::Condition {
                    accrual_scale,
                    manage_per_completion,
                    start_severity,
                } => {
                    numbers.push((accrual_scale, format!("{}.accrual_scale", t.id)));
                    numbers.push((
                        manage_per_completion,
                        format!("{}.manage_per_completion", t.id),
                    ));
                    numbers.push((start_severity, format!("{}.start_severity", t.id)));
                }
            }
        }
        assert_eq!(numbers.len(), 9 + 3 * 2 + 3 * 3);
        for (index, (value, name)) in numbers.iter().enumerate() {
            for (other_value, other_name) in &numbers[index + 1..] {
                assert_ne!(
                    value, other_value,
                    "{name} and {other_name} hold the same number"
                );
            }
        }
    }

    /// [TL-description]: the panel prints this sentence, so it has to exist
    /// and has to read as a sentence.
    #[test]
    fn every_shipped_trait_says_what_it_does_in_one_sentence() {
        for t in &pack().traits {
            let text = t.description.as_str();
            assert_eq!(text, text.trim(), "{}: stray whitespace", t.id);
            assert!(text.ends_with('.'), "{}: '{text}' is not a sentence", t.id);
            assert_eq!(
                text.matches(". ").count(),
                0,
                "{}: one sentence, so a row stays a few lines in the half-width phone sheet",
                t.id
            );
            assert!(text.len() <= 80, "{}: {} characters", t.id, text.len());
            assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'));
        }
    }

    /// [CS-personality]: each shipped personality says what it is like in
    /// plain sentences short enough for the New housemate form on a phone.
    #[test]
    fn every_shipped_personality_says_what_it_is_like() {
        let personalities = &pack().personalities;
        assert!(!personalities.is_empty());
        for p in personalities {
            let text = p.description.as_str();
            assert_eq!(text, text.trim(), "{}: stray whitespace", p.id);
            assert!(text.ends_with('.'), "{}: '{text}' is not a sentence", p.id);
            assert!(text.len() <= 160, "{}: {} characters", p.id, text.len());
            assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'));
        }
    }

    /// [TL-household]: each member keeps the trait old saves know them by,
    /// first in the authored list, and gains two or three.
    #[test]
    fn every_household_member_keeps_their_first_trait_and_wears_three_or_four() {
        let worn = |name: &str| -> Vec<&str> {
            let member = pack()
                .household
                .iter()
                .find(|member| member.name == name)
                .expect("shipped household member");
            member
                .traits
                .iter()
                .map(|index| pack().traits[*index as usize].id.as_str())
                .collect()
        };
        assert_eq!(worn("Tim"), ["low_spirits", "bookworm", "out_of_shape"]);
        assert_eq!(
            worn("Bill"),
            [
                "television_devotee",
                "exercise_averse",
                "private_person",
                "fish_watcher"
            ]
        );
        assert_eq!(
            worn("Casey"),
            ["cannot_cook", "chatterbox", "keen_cyclist", "slow_reader"]
        );
    }

    /// The destination end of [TL-old-saves]: the shipped shape, and the
    /// pre-rotation source the bathtub migration rebuilds from it at load
    /// time, which keeps the library because it is cloned from the shipped
    /// pack. Both values were read from this assertion failing.
    #[test]
    fn the_trait_library_digest_is_pinned() {
        assert_eq!(content_fingerprint(pre_books_pack()), 0xcf787472e9e838f5);
        let mut rebuilt = pre_meals_content(pre_books_pack()).expect("reviewed pre-meal shape");
        assert_eq!(
            pre_sleep_places_fingerprint(&rebuilt),
            0xc2cf_2919_84ed_61f7
        );
        assert_eq!(content_fingerprint(&rebuilt), 0xb38e_71a1_23bb_8273);
        let tub = rebuilt.find("bathtub").unwrap();
        rebuilt.objects[tub.0 as usize].footprint = Footprint { width: 2, depth: 1 };
        rebuilt.objects[tub.0 as usize].base_facing = Facing::SouthEast;
        rebuilt.portals.clear();
        assert_eq!(
            pre_sleep_places_fingerprint(&rebuilt),
            0xd396_b3f3_9e3c_6685
        );
        assert_eq!(content_fingerprint(&rebuilt), 0x9ac7_e41e_24d4_c921);
    }

    /// The source end of [TL-old-saves], per [L-migration-pins-both-endpoints]:
    /// the ONLY structural difference between the previous public build and
    /// this one is the appended traits. Take them away and the previous public
    /// digest comes back exactly. If this fails, something else structural
    /// moved too and the bridge below must not be trusted.
    #[test]
    fn removing_the_appended_traits_reproduces_the_previous_public_digest() {
        let before = without_the_trait_library(pre_books_pack().clone());
        assert_eq!(before.traits.len(), 3);
        assert_eq!(
            before
                .traits
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["television_devotee", "cannot_cook", "low_spirits"],
            "the three traits old saves can name stay first, in their old order"
        );
        assert_eq!(pre_sleep_places_fingerprint(&before), 0x4dab_6950_757c_1f15);
        for (before_trait, now) in before.traits.iter().zip(&pre_books_pack().traits) {
            assert_eq!(before_trait.id, now.id);
            assert_eq!(
                std::mem::discriminant(&before_trait.kind),
                std::mem::discriminant(&now.kind),
                "a saved level must never be read back as a severity"
            );
        }
    }

    #[test]
    fn a_save_from_before_the_trait_library_loads_only_into_the_reviewed_shape() {
        let previous_public = 0x4dab_6950_757c_1f15;
        assert_eq!(
            PRE_TRAIT_LIBRARY_FINGERPRINT_MIGRATIONS,
            &[(
                previous_public,
                pre_sleep_places_fingerprint(&pre_meals_content(pre_books_pack()).unwrap())
            )],
            "the bridge names one source and one reviewed destination"
        );
        assert!(content_fingerprint_matches(
            pre_books_pack(),
            previous_public
        ));
        assert!(!content_fingerprint_is_legacy(
            pre_books_pack(),
            previous_public
        ));
        assert!(!content_fingerprint_is_prior_structural(
            pre_books_pack(),
            previous_public
        ));
        assert!(!content_fingerprint_is_pre_aquarium_bike(
            pre_books_pack(),
            previous_public
        ));

        // Everything the previous public build accepted is still accepted.
        for saved in [0xfdf5_87d9_437f_bfd0, 0xbcdd_476e_1e23_8ab0] {
            assert!(
                content_fingerprint_matches(pre_books_pack(), saved),
                "{saved:#018x}"
            );
        }

        // A different sixteenth trait is an unreviewed shape: the bridge closes.
        let mut grown = pre_books_pack().clone();
        let mut extra = grown.traits[0].clone();
        extra.id = "unreviewed".to_string();
        grown.traits.push(extra);
        assert!(!content_fingerprint_matches(&grown, previous_public));

        // So does changing what an existing trait IS.
        let mut rekinded = pre_books_pack().clone();
        rekinded.traits[1].kind = rekinded.traits[2].kind.clone();
        assert!(!content_fingerprint_matches(&rekinded, previous_public));

        // The source digest is not a skeleton key into the pre-library shape's
        // own neighbours either.
        let mut other_destination = without_the_trait_library(pre_books_pack().clone());
        other_destination.traits.pop();
        assert!(!content_fingerprint_matches(
            &other_destination,
            previous_public
        ));
    }

    #[test]
    fn base_direction_changes_close_public_bridges() {
        for key in ["desk", "bathtub", "chair"] {
            let mut changed = pack().clone();
            let id = changed.find(key).unwrap();
            changed.objects[id.0 as usize].base_facing =
                changed.objects[id.0 as usize].base_facing.turned();
            assert_ne!(content_fingerprint(&changed), content_fingerprint(pack()));
            for saved in [
                0xa020_602a_6acd_3a90,
                0xbcdd_476e_1e23_8ab0,
                0xfdf5_87d9_437f_bfd0,
            ] {
                assert!(!content_fingerprint_matches(&changed, saved));
            }
        }
    }

    #[test]
    fn the_embedded_pack_deserialises_and_holds_the_fridge() {
        let p = pack();
        let id = p
            .find("fridge")
            .expect("content/objects.toml declares a fridge");
        let fridge = p.object(id);
        assert_eq!(fridge.interactions.len(), 2);
        assert_eq!(fridge.interactions[1].id, "cook_dinner");
        let act = &fridge.interactions[0];
        assert_eq!(act.id, "grab_snack");
        // The bound snack retains its existing 20/30/35 base-work stages.
        assert_eq!(act.duration_ticks, 85);
        assert_eq!(
            act.advertises,
            vec![(terri_core::NeedId::Hunger.index() as u8, 40.0)]
        );
    }

    #[test]
    fn the_shipped_front_door_carries_its_boundary_and_side_entry_contract() {
        let p = pack();
        assert_eq!(p.portals.len(), 1);
        let portal = &p.portals[0];
        assert_eq!(portal.position, (15, 2));
        assert_eq!(portal.inward, (15, 3));
        assert_eq!(portal.facing, CompiledSocketFacing::PositiveX);
        assert_eq!(portal.hinge, CompiledPortalHinge::Left);
        assert_ne!(portal.frame_sprite, portal.closed_sprite);
        assert_ne!(portal.closed_sprite, portal.ajar_sprite);
        assert_ne!(portal.ajar_sprite, portal.open_sprite);
    }

    #[test]
    fn the_shipped_fridge_faces_into_the_room_with_the_kitchen_run() {
        let p = pack();
        let fridge = p.find("fridge").expect("shipped refrigerator");
        let placement = p
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == fridge)
            .expect("refrigerator placed in the kitchen");
        assert_eq!((placement.x, placement.y), (0.0, 0.0));
        // The registered atlas contract pins SW at 1091; default SE is 1089.
        assert_eq!(
            placement.sprite, 1091,
            "fridge doors must face SW into the room, not SE into the counter"
        );
    }

    #[test]
    fn bedroom_storage_faces_open_room_space_without_moving() {
        let p = pack();
        for (id, x, y, sprite) in [("nightstand", 2.0, 6.0, 1127), ("dresser", 0.0, 10.0, 1129)] {
            let object = p.find(id).expect("bedroom storage definition");
            let placement = p
                .lot
                .placements
                .iter()
                .find(|row| row.object == object)
                .expect("authored bedroom storage placement");
            assert_eq!((placement.x, placement.y), (x, y));
            assert_eq!(
                placement.sprite, sprite,
                "{id} drawers must face the open room"
            );
        }
    }

    #[test]
    fn desk_working_face_matches_the_chair_without_moving_its_footprint() {
        let p = pack();
        let desk = p.find("desk").expect("shipped desk");
        let placement = p
            .lot
            .placements
            .iter()
            .find(|row| row.object == desk)
            .unwrap();
        assert_eq!((placement.x, placement.y), (6.0, 6.0));
        assert_eq!(
            placement.sprite, 1215,
            "desk front must face SW toward its chair"
        );
        assert_eq!(p.object(desk).footprint, Footprint { width: 2, depth: 1 });
        let chair = p.find("desk_chair").expect("existing desk chair");
        let chair_placement = p
            .lot
            .placements
            .iter()
            .find(|row| row.object == chair)
            .unwrap();
        assert_eq!((chair_placement.x, chair_placement.y), (6.0, 7.0));
    }

    /// Issue 371. The chair faces the desk, so the front approach is the
    /// desk tile (6, 6). The west neighbour (5, 7) is the bedroom, across
    /// the study wall, and is not the authored front. Sit also accepts
    /// either side and the back; east (7, 7) and south (6, 8) are open
    /// study floor.
    #[test]
    fn the_study_desk_chair_keeps_a_front_on_the_desk_and_a_side_in_the_study() {
        let p = pack();
        let chair_id = p.find("desk_chair").expect("shipped desk chair");
        let chair = p.object(chair_id);
        let placement = p
            .lot
            .placements
            .iter()
            .find(|row| row.object == chair_id)
            .expect("desk chair placement");
        assert_eq!(chair.base_facing, Facing::SouthEast);
        assert_eq!(chair.footprint, Footprint { width: 1, depth: 1 });
        assert_eq!((placement.x, placement.y), (6.0, 7.0));
        assert_eq!(placement.facing, Facing::NorthWest);
        let offsets = chair
            .seat_approaches_at(0, placement.facing)
            .expect("desk chair seat");
        let tiles: Vec<(i32, i32)> = offsets
            .iter()
            .map(|(x, y)| (placement.x as i32 + x, placement.y as i32 + y))
            .collect();
        assert_eq!(
            tiles,
            vec![(6, 6), (7, 7), (5, 7), (6, 8)],
            "front on the desk, then east, west and south"
        );
        let desk_id = p.find("desk").expect("shipped desk");
        let desk = p
            .lot
            .placements
            .iter()
            .find(|row| row.object == desk_id)
            .expect("desk placement");
        assert_eq!(desk.facing, Facing::SouthWest);
        assert_eq!(
            p.object(desk_id).footprint_at(desk.facing),
            Footprint { width: 2, depth: 1 }
        );
        assert_eq!((desk.x, desk.y), (6.0, 6.0));
    }

    #[test]
    fn decorative_chairs_face_their_table_and_desk() {
        let p = pack();
        // These chair sprites face +Y in their base SE artwork.
        // NE points +X, SW points -X, and NW points -Y.
        for (id, x, y, sprite) in [
            ("chair", 1.0, 3.0, 1253),
            ("chair", 4.0, 3.0, 1252),
            ("desk_chair", 6.0, 7.0, 1247),
        ] {
            let object = p.find(id).expect("existing decorative chair");
            let placement = p
                .lot
                .placements
                .iter()
                .find(|row| row.object == object && row.x == x && row.y == y)
                .expect("chair beside its furniture");
            assert_eq!(
                placement.sprite, sprite,
                "{id} at ({x}, {y}) faces away from its furniture"
            );
        }
    }

    #[test]
    fn every_need_has_a_finite_decay_rate() {
        // compile() fills this array from content and leaves NaN where a
        // rate is missing, so a NaN here means validation was bypassed.
        for id in terri_core::NeedId::ALL {
            let rate = pack().decay_per_tick[id.index()];
            assert!(rate.is_finite(), "{} has no decay rate", id.as_str());
        }
    }

    /// [RC-content] in `docs/specs/2026-09-22-colourways.md`: the shipped pack
    /// offers colourways, the first leaving the art as drawn and each other
    /// one changing it. The names are placeholders until the owner chooses,
    /// [T-recolour-palettes] in `docs/TIM-TODO.md`.
    #[test]
    fn the_shipped_pack_offers_colourways_starting_with_the_art_as_drawn() {
        let colourways = &pack().colourways;
        assert!(colourways.len() >= 3, "{colourways:?}");
        let first = &colourways[0];
        assert_eq!(
            (first.id.as_str(), first.name.as_str()),
            ("as_drawn", "As drawn")
        );
        assert_eq!(
            (first.hue, first.strength, first.lightness),
            (0.0, 1.0, 0.0)
        );
        for colourway in &colourways[1..] {
            assert!(
                colourway.hue != 0.0 || colourway.strength != 1.0 || colourway.lightness != 0.0,
                "{} leaves the art as drawn",
                colourway.id
            );
        }
    }

    /// The shipped dinner chain, end to end through the embedded pack:
    /// four steps at four stations, hands that add up (yield, carry,
    /// transform, consume), the cooking tag on the hob step where
    /// Bill's hobby and Casey's capability will find it, and the
    /// terminal-only payoff. A content edit that dropped a step or a
    /// station would land here before it landed in play.
    #[test]
    fn the_shipped_pack_carries_the_dinner_chain() {
        let p = pack();
        let chain = p
            .chains
            .iter()
            .find(|c| c.id == "cook_dinner")
            .expect("content/chains.toml declares cook_dinner");
        assert_eq!(p.object(chain.advertised_by).id, "fridge");
        assert_eq!(chain.steps.len(), 6);

        let role = |i: usize| p.roles[chain.steps[i].role as usize].as_str();
        assert_eq!(
            [role(0), role(1), role(2), role(3), role(4), role(5)],
            [
                "cold_storage",
                "prep_surface",
                "hob",
                "hob",
                "prep_surface",
                "meal_table"
            ]
        );
        assert_eq!(chain.steps[2].tags, vec!["cooking".to_string()]);

        let kind = |i: u32| p.item_kinds[i as usize].as_str();
        assert_eq!(chain.steps[0].yields.map(kind), Some("ingredients"));
        assert_eq!(
            chain.steps[2].transforms.map(|(f, t)| (kind(f), kind(t))),
            Some(("ingredients", "dinner"))
        );
        assert_eq!(chain.steps[5].consumes.map(kind), Some("dinner"));
        assert_eq!(
            chain
                .steps
                .iter()
                .map(|step| step.duration_ticks)
                .sum::<u32>(),
            500
        );

        assert!(
            chain.advertises.iter().any(|(_, delta)| *delta > 0.0),
            "a dinner that feeds nobody is not a dinner"
        );
        assert!(chain.satisfaction > 0.0);
    }

    #[test]
    fn the_pack_is_the_same_instance_every_call() {
        assert!(
            std::ptr::eq(pack(), pack()),
            "pack must be deserialised once"
        );
    }

    #[test]
    fn the_fingerprint_observes_numeric_interaction_and_social_rows() {
        let original = pack().clone();
        let base = content_fingerprint(&original);

        let mut renamed_object = original.clone();
        renamed_object.objects[0].id = "something_else".to_string();
        assert_ne!(base, content_fingerprint(&renamed_object), "an object id");

        let mut fewer_objects = original.clone();
        fewer_objects.objects.pop();
        assert_ne!(base, content_fingerprint(&fewer_objects), "an object count");

        let mut renamed = original.clone();
        renamed.objects[0].interactions[0].id = "something_else".to_string();
        assert_ne!(base, content_fingerprint(&renamed), "an interaction id");

        let mut longer = original.clone();
        let extra = longer.objects[0].interactions[0].clone();
        longer.objects[0].interactions.push(CompiledInteraction {
            media: None,
            recipe: None,
            book_reading: false,
            seat_use: Default::default(),
            completion_sound: None,
            id: "an_extra_row".to_string(),
            ..extra
        });
        assert_ne!(base, content_fingerprint(&longer), "an interaction count");

        assert!(!original.social.is_empty(), "the fixture needs a social");
        let mut social_fixture = original.clone();
        let mut extra_social = social_fixture.social[0].clone();
        extra_social.id = "another_social".to_string();
        social_fixture.social.push(extra_social);
        let social_base = content_fingerprint(&social_fixture);
        let mut swapped = social_fixture;
        swapped.social.swap(0, 1);
        assert_ne!(social_base, content_fingerprint(&swapped), "social order");
    }

    #[test]
    fn the_fingerprint_observes_chain_flyout_and_step_meaning() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        assert!(!original.chains.is_empty(), "the fixture needs a chain");
        assert!(
            original.chains[0].steps.len() > 1,
            "the fixture needs two chain steps"
        );

        let mut clipped = original.clone();
        clipped.chains[0].steps.pop();
        assert_ne!(base, content_fingerprint(&clipped), "a chain's length");

        let mut reordered = original.clone();
        reordered.chains[0].steps.swap(0, 1);
        assert_ne!(
            base,
            content_fingerprint(&reordered),
            "the same step count with different meanings"
        );

        let current_advertiser = original.chains[0].advertised_by;
        let replacement = original
            .objects
            .iter()
            .enumerate()
            .find(|(index, _)| *index as u32 != current_advertiser.0)
            .map(|(index, _)| ObjectDefId(index as u32))
            .expect("the shipped pack has another object");
        let mut moved = original.clone();
        moved.chains[0].advertised_by = replacement;
        assert_ne!(
            base,
            content_fingerprint(&moved),
            "moving a chain moves an object's numeric flyout row"
        );

        let mut retuned = original.clone();
        retuned.chains[0].steps[0].label.push_str(" again");
        retuned.chains[0].steps[0].duration_ticks += 1;
        retuned.chains[0].steps[0].tags.push("patched".to_string());
        assert_eq!(
            base,
            content_fingerprint(&retuned),
            "labels, duration and tags are patchable semantics"
        );
    }

    #[test]
    fn the_fingerprint_observes_footprints_and_trait_state_kind() {
        let original = pack().clone();
        let base = content_fingerprint(&original);

        let mut resized = original.clone();
        resized.objects[0].footprint.width += 1;
        assert_ne!(
            base,
            content_fingerprint(&resized),
            "the restored collision grid must agree with object width"
        );
        let mut deepened = original.clone();
        deepened.objects[0].footprint.depth += 1;
        assert_ne!(
            base,
            content_fingerprint(&deepened),
            "the restored collision grid must agree with object depth"
        );

        let (source, role) = original
            .objects
            .iter()
            .enumerate()
            .find_map(|(index, object)| object.roles.first().map(|role| (index, *role)))
            .expect("the shipped pack needs a station role");
        let destination = original
            .objects
            .iter()
            .enumerate()
            .find(|(index, object)| *index != source && !object.roles.contains(&role))
            .map(|(index, _)| index)
            .expect("the shipped pack needs another object for the role");
        let mut remapped_station = original.clone();
        remapped_station.objects[source]
            .roles
            .retain(|candidate| *candidate != role);
        remapped_station.objects[destination].roles.push(role);
        remapped_station.objects[destination].roles.sort_unstable();
        assert_ne!(
            base,
            content_fingerprint(&remapped_station),
            "a restored chain must not silently continue at another station"
        );

        let (door_x, door_y) = original
            .lot
            .front_door
            .expect("the shipped career pack needs a front door");
        let mut moved_door = original.clone();
        moved_door.lot.front_door = Some((door_x + 1, door_y));
        assert_ne!(
            base,
            content_fingerprint(&moved_door),
            "a restored worker must not path on the old grid toward a new door"
        );
        let mut removed_door = original.clone();
        removed_door.lot.front_door = None;
        assert_ne!(
            base,
            content_fingerprint(&removed_door),
            "door presence changes the restored career route"
        );

        assert!(!original.traits.is_empty(), "the fixture needs a trait");
        let mut reinterpreted = original.clone();
        reinterpreted.traits[0].kind = match original.traits[0].kind {
            CompiledTraitKind::Disposition { .. } => CompiledTraitKind::Capability {
                start_level: 0.0,
                fail_delta_scale: 1.0,
            },
            CompiledTraitKind::Capability { .. } | CompiledTraitKind::Condition { .. } => {
                CompiledTraitKind::Disposition {
                    score_multiplier: 1.0,
                }
            }
        };
        assert_ne!(
            base,
            content_fingerprint(&reinterpreted),
            "saved trait state cannot change category"
        );

        let mut retuned = original.clone();
        match &mut retuned.traits[0].kind {
            CompiledTraitKind::Disposition { score_multiplier } => *score_multiplier += 0.01,
            CompiledTraitKind::Capability {
                fail_delta_scale, ..
            } => *fail_delta_scale += 0.01,
            CompiledTraitKind::Condition {
                manage_per_completion,
                ..
            } => *manage_per_completion += 0.01,
        }
        assert_eq!(
            base,
            content_fingerprint(&retuned),
            "numbers inside one trait kind are balance"
        );

        // [SK-save]: saved practice names its skill by id, so adding,
        // removing or retuning a skill cannot reinterpret a save.
        assert!(!original.skills.is_empty(), "the fixture needs a skill");
        let mut without_skills = original.clone();
        without_skills.skills.clear();
        assert_eq!(
            base,
            content_fingerprint(&without_skills),
            "skills are not part of the content fingerprint"
        );
    }

    #[test]
    fn authored_activities_do_not_invalidate_saved_content_references() {
        let original = pack();
        let baseline = content_fingerprint(original);
        let mut changed = original.clone();
        let mut changed_rows = 0;
        for object in &mut changed.objects {
            for interaction in &mut object.interactions {
                if interaction.activity.take().is_some() {
                    changed_rows += 1;
                }
            }
        }
        assert_eq!(
            changed_rows, 29,
            "the fixture must include every shipped interaction"
        );
        assert_eq!(
            content_fingerprint(&changed),
            baseline,
            "ordinary activity metadata is presentation only"
        );
        for chain in &mut changed.chains {
            for step in &mut chain.steps {
                assert!(step.activity.is_some());
                step.activity = None;
            }
        }
        assert_eq!(
            content_fingerprint(&changed),
            baseline,
            "chain activity metadata is presentation only"
        );
        assert_ne!(
            postcard::to_allocvec(original).unwrap(),
            postcard::to_allocvec(&changed).unwrap(),
            "the compiled pack must still carry the changed activity metadata"
        );
    }

    #[test]
    fn the_fingerprint_allows_names_art_balance_and_string_table_reordering() {
        let original = pack().clone();
        let base = content_fingerprint(&original);

        let mut rewritten = original.clone();
        for object in &mut rewritten.objects {
            object.name = "Replacement model".into();
            object.presentation = Some(pack::ObjectPresentation {
                object_type: "Replacement type".into(),
                description: "Replacement description".into(),
            });
        }
        assert_eq!(
            base,
            content_fingerprint(&rewritten),
            "object copy cannot invalidate saves"
        );

        let mut retuned = original.clone();
        retuned.tuning.rng_seed ^= 1;
        retuned.tuning.action_threshold += 0.01;
        retuned.tuning.asleep_decay_scale = 1.0;
        assert_eq!(base, content_fingerprint(&retuned), "a balance pass");

        let mut reranged = original.clone();
        reranged.tuning.wander_radius_tiles += 1;
        assert_eq!(
            base,
            content_fingerprint(&reranged),
            "idle wander radius is patchable balance"
        );

        let mut renamed_sim = original.clone();
        assert!(!renamed_sim.household.is_empty(), "the fixture needs a sim");
        renamed_sim.household[0].name = "Somebody Else".to_string();
        assert_eq!(base, content_fingerprint(&renamed_sim), "a sim's name");

        let mut redrawn = original.clone();
        redrawn.sim_sprite += 1;
        redrawn.objects[0].sprite += 1;
        assert_eq!(base, content_fingerprint(&redrawn), "an art pass");

        let mut regraded = original.clone();
        regraded.objects[0].interactions[0].duration_ticks += 5;
        regraded.objects[0].interactions[0].advertises[0].1 += 1.0;
        assert_eq!(base, content_fingerprint(&regraded), "an advert edit");

        assert!(original.objects.len() > 1, "the fixture needs two objects");
        let mut objects = original.clone();
        objects.objects.swap(0, 1);
        for placement in &mut objects.lot.placements {
            placement.object = ObjectDefId(swap_zero_and_one(placement.object.0));
        }
        for personality in &mut objects.personalities {
            for (object, _, _) in &mut personality.dispositions {
                *object = ObjectDefId(swap_zero_and_one(object.0));
            }
        }
        for chain in &mut objects.chains {
            chain.advertised_by = ObjectDefId(swap_zero_and_one(chain.advertised_by.0));
        }
        assert_eq!(
            base,
            content_fingerprint(&objects),
            "saved objects resolve by id"
        );

        assert!(!original.chains.is_empty(), "the fixture needs a chain");
        let mut chain_fixture = original.clone();
        chain_fixture.chains.truncate(1);
        let mut extra_chain = chain_fixture.chains[0].clone();
        extra_chain.id = "another_chain".to_string();
        extra_chain.advertised_by = ObjectDefId(
            (0..chain_fixture.objects.len())
                .find(|index| *index as u32 != chain_fixture.chains[0].advertised_by.0)
                .expect("the shipped pack has another chain advertiser") as u32,
        );
        chain_fixture.chains.push(extra_chain);
        let chain_base = content_fingerprint(&chain_fixture);
        let mut chains = chain_fixture;
        chains.chains.swap(0, 1);
        assert_eq!(
            chain_base,
            content_fingerprint(&chains),
            "chain declaration order is free across different flyouts"
        );

        let mut flyout_fixture = original.clone();
        let mut second_flyout_chain = flyout_fixture.chains[0].clone();
        second_flyout_chain.id = "another_chain".to_string();
        flyout_fixture.chains.push(second_flyout_chain);
        let flyout_base = content_fingerprint(&flyout_fixture);
        let mut reordered_flyout = flyout_fixture;
        reordered_flyout.chains.swap(0, 1);
        assert_ne!(
            flyout_base,
            content_fingerprint(&reordered_flyout),
            "chain order within one object's numeric flyout must remain stable"
        );

        assert!(!original.careers.is_empty(), "the fixture needs a career");
        let mut career_fixture = original.clone();
        let mut extra_career = career_fixture.careers[0].clone();
        extra_career.id = "another_career".to_string();
        career_fixture.careers.push(extra_career);
        let career_base = content_fingerprint(&career_fixture);
        let mut careers = career_fixture;
        careers.careers.swap(0, 1);
        for member in &mut careers.household {
            member.career = member.career.map(swap_zero_and_one);
        }
        assert_eq!(
            career_base,
            content_fingerprint(&careers),
            "saved careers resolve by id"
        );

        assert!(
            original.item_kinds.len() > 1,
            "the fixture needs two item kinds"
        );
        let mut items = original.clone();
        items.item_kinds.swap(0, 1);
        for chain in &mut items.chains {
            for step in &mut chain.steps {
                step.yields = step.yields.map(swap_zero_and_one);
                step.transforms = step
                    .transforms
                    .map(|(from, to)| (swap_zero_and_one(from), swap_zero_and_one(to)));
                step.consumes = step.consumes.map(swap_zero_and_one);
            }
        }
        assert_eq!(
            base,
            content_fingerprint(&items),
            "saved carried items resolve by id"
        );

        assert!(original.roles.len() > 1, "the fixture needs two roles");
        let mut role_fixture = original.clone();
        role_fixture.objects[0].roles = vec![0, 1];
        let role_base = content_fingerprint(&role_fixture);
        let mut roles = role_fixture;
        roles.roles.swap(0, 1);
        for object in &mut roles.objects {
            for role in &mut object.roles {
                *role = swap_zero_and_one(*role);
            }
            object.roles.sort_unstable();
        }
        for chain in &mut roles.chains {
            for step in &mut chain.steps {
                step.role = swap_zero_and_one(step.role);
            }
        }
        assert_eq!(
            role_base,
            content_fingerprint(&roles),
            "station roles resolve by name"
        );

        assert!(original.traits.len() > 1, "the fixture needs two traits");
        let mut traits = original.clone();
        traits.traits.swap(0, 1);
        for member in &mut traits.household {
            for index in &mut member.traits {
                *index = swap_zero_and_one(*index);
            }
        }
        assert_eq!(
            base,
            content_fingerprint(&traits),
            "saved traits resolve by id"
        );
    }

    #[test]
    fn the_fingerprint_allows_visual_presentation_changes() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        assert_eq!(
            original.social[0].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Talk,
                anchor: CompiledVisualAnchor::Partner,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            }),
            "the shipped chat must exercise the complete visual contract"
        );

        let mut presentation_only = original;
        presentation_only.social[0].visual = None;
        assert_eq!(
            base,
            content_fingerprint(&presentation_only),
            "presentation metadata must not invalidate a Save V1"
        );
    }

    #[test]
    fn the_fingerprint_allows_portal_presentation_changes() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        assert_eq!(original.portals.len(), 1);

        let mut presentation_only = original;
        let portal = &mut presentation_only.portals[0];
        portal.facing = CompiledSocketFacing::NegativeX;
        portal.hinge = CompiledPortalHinge::Right;
        portal.frame_sprite = portal.frame_sprite.wrapping_add(1);
        portal.closed_sprite = portal.closed_sprite.wrapping_add(1);
        portal.ajar_sprite = portal.ajar_sprite.wrapping_add(1);
        portal.open_sprite = portal.open_sprite.wrapping_add(1);

        assert_eq!(base, content_fingerprint(&presentation_only));
    }

    #[test]
    fn the_fingerprint_observes_portal_identity_and_return_landing() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        assert_eq!(original.portals.len(), 1);

        let mut removed_portal = original.clone();
        removed_portal.portals.clear();
        assert_ne!(base, content_fingerprint(&removed_portal));

        let mut moved_door = original.clone();
        moved_door.portals[0].position = (14, 2);
        assert_ne!(base, content_fingerprint(&moved_door));

        let mut moved_landing = original;
        moved_landing.portals[0].inward = (14, 2);
        assert_ne!(base, content_fingerprint(&moved_landing));
        assert!(
            !content_fingerprint_matches(&moved_landing, base),
            "a save cannot resume against a different portal return landing"
        );
    }

    #[test]
    fn the_fingerprint_allows_object_visual_presentation_changes() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        let fridge = original.find("fridge").expect("shipped fridge exists");
        let snack = original
            .object(fridge)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "grab_snack")
            .expect("shipped snack interaction exists");
        assert_eq!(
            original.object(fridge).interactions[snack].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Eat,
                anchor: CompiledVisualAnchor::Object,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            }),
            "the shipped snack must exercise the object-eating contract"
        );

        let mut presentation_only = original;
        presentation_only.objects[fridge.0 as usize].interactions[snack].visual = None;
        assert_eq!(
            base,
            content_fingerprint(&presentation_only),
            "object visual metadata must not invalidate a Save V1"
        );
    }

    #[test]
    fn the_shipped_bookshelf_uses_standing_read_without_changing_the_fingerprint() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        let bookshelf = original
            .find("bookshelf")
            .expect("the shipped bookshelf exists");
        let read = original
            .object(bookshelf)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "read")
            .expect("the shipped bookshelf read interaction exists");
        assert_eq!(
            original.object(bookshelf).interactions[read].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Read,
                anchor: CompiledVisualAnchor::Object,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            }),
            "the bookshelf must ship the exact standing-read contract"
        );

        let mut presentation_only = original;
        presentation_only.objects[bookshelf.0 as usize].interactions[read].visual = None;
        assert_eq!(
            base,
            content_fingerprint(&presentation_only),
            "standing-read presentation metadata must not invalidate a Save V1"
        );
    }

    #[test]
    fn the_fingerprint_allows_reading_socket_presentation_changes() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        let chair = original
            .find("reading_chair")
            .expect("the shipped reading chair exists");
        let settle = original
            .object(chair)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "settle_in")
            .expect("the shipped reading interaction exists");
        assert_eq!(
            original.object(chair).interactions[settle].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Read,
                anchor: CompiledVisualAnchor::ObjectSocket,
                facing: CompiledVisualFacing::Socket,
                socket: Some(0),
            })
        );
        assert_eq!(
            original.object(chair).action_sockets,
            vec![CompiledActionSocket {
                id: "seat".to_string(),
                x: 0.0,
                y: 0.0,
                facing: CompiledSocketFacing::PositiveX,
            }]
        );
        let placement = original
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == chair)
            .expect("the shipped reading chair is placed");
        assert_eq!(
            placement.action_sockets,
            vec![CompiledPlacementSocket {
                x: placement.x,
                y: placement.y,
                facing: CompiledSocketFacing::PositiveX,
            }],
            "the shipped zero-offset SE seat resolves to its chair position"
        );

        let mut id_changed = original.clone();
        id_changed.objects[chair.0 as usize].action_sockets[0].id = "cushion".to_string();
        assert_eq!(base, content_fingerprint(&id_changed));

        let mut x_changed = original.clone();
        x_changed.objects[chair.0 as usize].action_sockets[0].x = 0.25;
        assert_eq!(base, content_fingerprint(&x_changed));

        let mut y_changed = original.clone();
        y_changed.objects[chair.0 as usize].action_sockets[0].y = -0.25;
        assert_eq!(base, content_fingerprint(&y_changed));

        let mut facing_changed = original;
        facing_changed.objects[chair.0 as usize].action_sockets[0].facing =
            CompiledSocketFacing::NegativeY;
        assert_eq!(base, content_fingerprint(&facing_changed));
    }

    #[test]
    fn the_fingerprint_allows_foreground_sprite_presentation_changes() {
        let mut original = pack().clone();
        let bed = original
            .find("armchair")
            .expect("the fixture armchair exists");
        let placement = original
            .lot
            .placements
            .iter()
            .position(|candidate| candidate.object == bed)
            .expect("the shipped lot places the armchair");
        // Optional foregrounds remain supported even when no shipped object uses one.
        let foreground = original.object(original.find("floor_lamp").unwrap()).sprite;
        assert_ne!(foreground, original.object(bed).sprite);
        original.objects[bed.0 as usize].foreground_sprite = Some(foreground);
        original.objects[bed.0 as usize].facing_foreground_sprites.0 = [Some(foreground); 4];
        original.lot.placements[placement].foreground_sprite = Some(foreground);
        let base = content_fingerprint(&original);
        assert!(original.object(bed).foreground_sprite.is_some());
        assert!(original.lot.placements[placement]
            .foreground_sprite
            .is_some());

        let mut presentation_only = original;
        presentation_only.objects[bed.0 as usize].foreground_sprite = None;
        presentation_only.objects[bed.0 as usize]
            .facing_foreground_sprites
            .0 = [None; 4];
        presentation_only.lot.placements[placement].foreground_sprite = None;
        assert_eq!(
            base,
            content_fingerprint(&presentation_only),
            "foreground layers are reconstructed presentation and must not invalidate Save V1"
        );
    }

    #[test]
    fn the_fingerprint_allows_chain_step_visual_presentation_changes() {
        let original = pack().clone();
        let base = content_fingerprint(&original);
        let dinner = original
            .chains
            .iter()
            .position(|chain| chain.id == "cook_dinner")
            .expect("shipped dinner chain exists");
        let terminal = original.chains[dinner]
            .steps
            .len()
            .checked_sub(1)
            .expect("shipped dinner has a terminal step");
        assert_eq!(
            original.chains[dinner].steps[terminal].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Eat,
                anchor: CompiledVisualAnchor::Station,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            }),
            "the shipped dinner must exercise the station-eating contract"
        );

        let mut presentation_only = original;
        presentation_only.chains[dinner].steps[terminal].visual = None;
        assert_eq!(
            base,
            content_fingerprint(&presentation_only),
            "chain-step visual metadata must not invalidate a Save V1"
        );
    }

    #[test]
    fn the_fingerprint_allows_object_and_chain_sound_presentation_changes() {
        let original = pack().clone();
        let base = content_fingerprint(&original);

        let mut without_completion = original.clone();
        let toilet = without_completion.find("toilet").unwrap();
        assert!(
            without_completion.objects[toilet.0 as usize].interactions[0]
                .completion_sound
                .is_some()
        );
        without_completion.objects[toilet.0 as usize].interactions[0].completion_sound = None;
        assert_eq!(base, content_fingerprint(&without_completion));

        for (object_id, interaction_id) in [("sink", "wash_hands"), ("kitchen_sink", "wash_up")] {
            let mut changed = original.clone();
            let definition = changed.find(object_id).expect("shipped sink");
            let interaction = changed.objects[definition.0 as usize]
                .interactions
                .iter_mut()
                .find(|interaction| interaction.id == interaction_id)
                .expect("shipped sink interaction");
            assert!(
                interaction.sound_action.is_some(),
                "{object_id} must carry sound metadata before removing it"
            );
            interaction.sound_action = None;
            assert_eq!(
                base,
                content_fingerprint(&changed),
                "{object_id} sound must not affect save compatibility"
            );
        }

        let mut presentation_only = original.clone();
        let shower = presentation_only
            .find("shower")
            .expect("the shipped pack declares the shower");
        presentation_only.objects[shower.0 as usize].interactions[0].sound_action = None;
        let dinner_index = presentation_only
            .chains
            .iter()
            .position(|chain| chain.id == "cook_dinner")
            .expect("the shipped pack declares the dinner chain");
        let hob_step = presentation_only.chains[dinner_index]
            .steps
            .iter()
            .position(|step| presentation_only.roles[step.role as usize] == "hob")
            .expect("the dinner chain has a hob step");
        presentation_only.chains[dinner_index].steps[hob_step].sound_action = None;

        assert_eq!(
            base,
            content_fingerprint(&presentation_only),
            "sound metadata is presentation-only and cannot invalidate Save V1"
        );
    }

    #[test]
    fn interaction_id_lengths_are_part_of_the_fingerprint() {
        let mut left = pack().clone();
        let mut first = left.objects[0].interactions[0].clone();
        first.id = "ab".to_string();
        let mut second = first.clone();
        second.id = "c".to_string();
        left.objects[0].interactions = vec![first.clone(), second];

        let mut right = left.clone();
        right.objects[0].interactions[0].id = "a".to_string();
        right.objects[0].interactions[1].id = "bc".to_string();
        assert_ne!(
            content_fingerprint(&left),
            content_fingerprint(&right),
            "without length prefixes both inputs flatten to the same bytes"
        );
    }

    /// The voice library is numeric save state, so the fingerprint has to see
    /// it.
    ///
    /// `SavedConversationVoice` holds two indices into `voice_clips`, and the
    /// conversation's remaining ticks were computed from those clips' lengths.
    /// Without this, reordering `content/voice.toml` or re-cutting one
    /// recording leaves the digest unchanged, an old save loads against it,
    /// and the conversation plays a pair whose lengths have nothing to do with
    /// the time left on it. That is exactly the audio-to-simulation desync the
    /// clip-driven duration exists to remove, arriving silently.
    #[test]
    fn the_fingerprint_observes_the_voice_library() {
        let base = pack().clone();
        assert!(
            base.voice_clips.len() >= 2,
            "the shipped pack needs a voice library for this to mean anything"
        );

        let mut reordered = base.clone();
        reordered.voice_clips.swap(0, 1);
        assert_ne!(
            content_fingerprint(&base),
            content_fingerprint(&reordered),
            "clip order decides what a saved index means, so it must be hashed"
        );

        let mut recut = base.clone();
        recut.voice_clips[0].duration_ticks += 1;
        assert_ne!(
            content_fingerprint(&base),
            content_fingerprint(&recut),
            "a clip's length is what a conversation's duration was built from"
        );

        let mut shorter = base.clone();
        shorter.voice_clips.pop();
        assert_ne!(
            content_fingerprint(&base),
            content_fingerprint(&shorter),
            "dropping a clip puts saved indices out of range"
        );
    }

    #[test]
    fn every_public_full_pack_fingerprint_migrates_only_to_the_reviewed_shape() {
        let reviewed = current_pre_rotation_pack();
        let pack = || &reviewed;
        assert_eq!(
            pre_facing_fingerprint(&without_the_trait_library(pack().clone())),
            0xa020_602a_6acd_3a90,
            "a structural content edit must review or retire each legacy bridge"
        );
        for &(legacy, target) in LEGACY_FULL_PACK_FINGERPRINT_MIGRATIONS {
            assert_eq!(target, 0xa020_602a_6acd_3a90);
            assert!(
                content_fingerprint_matches(pack(), legacy),
                "deployed fingerprint {legacy:#018x} lost its migration"
            );
        }
        assert!(content_fingerprint_matches(
            pack(),
            content_fingerprint(pack())
        ));
        assert!(!content_fingerprint_is_legacy(
            pack(),
            content_fingerprint(pack())
        ));
        assert!(LEGACY_FULL_PACK_FINGERPRINT_MIGRATIONS
            .iter()
            .all(|(legacy, _)| content_fingerprint_is_legacy(pack(), *legacy)));
        assert!(!content_fingerprint_matches(pack(), 0));
        assert!(!content_fingerprint_is_legacy(pack(), 0));
    }

    /// [RT-saves] 5: a restored topic carries both preferences, completion
    /// reads only those, and a row resolves from the saved tag with a
    /// fallback, so no restored state depends on topic content.
    #[test]
    fn topics_do_not_move_the_content_digest() {
        let shipped = content_fingerprint(pack());
        assert!(!pack().topics.is_empty());
        let mut without = pack().clone();
        without.topics.clear();
        assert_eq!(content_fingerprint(&without), shipped);
        let mut reworded = pack().clone();
        for row in &mut reworded.topics {
            row.label.push_str(" changed");
            row.icon = "Talk".into();
            row.code += 1;
            row.tags.push("extra".into());
        }
        reworded.topics.reverse();
        assert_eq!(content_fingerprint(&reworded), shipped);
    }

    #[test]
    fn the_prior_structural_shape_migrates_without_becoming_a_legacy_name_save() {
        let reviewed = current_pre_rotation_pack();
        let pack = || &reviewed;
        let prior = 0x26d5_982c_9af8_3de8;
        assert_eq!(
            PRIOR_STRUCTURAL_FINGERPRINT_MIGRATIONS,
            &[(prior, 0xa020_602a_6acd_3a90)],
            "each structural bridge must name exactly one reviewed destination"
        );
        assert!(content_fingerprint_matches(pack(), prior));
        assert!(content_fingerprint_is_prior_structural(pack(), prior));
        assert!(content_fingerprint_is_pre_aquarium_bike(pack(), prior));
        assert!(
            !content_fingerprint_is_legacy(pack(), prior),
            "adding interactions to inert objects must not rewrite household names"
        );
        assert!(!content_fingerprint_is_prior_structural(
            pack(),
            content_fingerprint(pack())
        ));
        assert!(!content_fingerprint_is_pre_aquarium_bike(
            pack(),
            content_fingerprint(pack())
        ));
    }

    #[test]
    fn the_pre_portal_shape_migrates_only_to_the_reviewed_landing() {
        let prior_pack = pre_portal_pack();
        let prior = pre_facing_fingerprint(&prior_pack);
        let current = pre_sleep_places_fingerprint(pre_books_pack());
        assert_eq!(prior, 0xbcdd_476e_1e23_8ab0);
        assert_eq!(current, 0x85a2_d140_0dff_9da1);
        assert_eq!(
            PRE_PORTAL_FINGERPRINT_MIGRATIONS,
            &[(prior, 0xfdf5_87d9_437f_bfd0)],
            "the pre-portal digest must name one exact reviewed destination"
        );
        assert!(content_fingerprint_matches(pre_books_pack(), prior));
        assert!(!content_fingerprint_is_legacy(pre_books_pack(), prior));
        assert!(!content_fingerprint_is_prior_structural(
            pre_books_pack(),
            prior
        ));
        assert!(!content_fingerprint_is_pre_aquarium_bike(
            pre_books_pack(),
            prior
        ));

        let mut moved_landing = pre_books_pack().clone();
        moved_landing.portals[0].inward = (14, 2);
        assert!(
            !content_fingerprint_matches(&moved_landing, prior),
            "the migration must close again if the reviewed return landing moves"
        );
    }

    #[test]
    fn the_unpublished_old_bathtub_portal_checkpoint_is_not_a_save_bridge() {
        let mut unpublished = without_the_trait_library(pre_books_pack().clone());
        let bathtub = unpublished.find("bathtub").expect("shipped bathtub");
        unpublished.objects[bathtub.0 as usize].footprint = Footprint { width: 2, depth: 1 };
        let checkpoint = pre_facing_fingerprint(&unpublished);
        assert_eq!(checkpoint, 0xd1c8_9f68_9f73_2f30);
        assert!(!content_fingerprint_matches(pre_books_pack(), checkpoint));
    }

    #[test]
    fn changing_either_new_interaction_closes_every_old_fingerprint_bridge() {
        let current = current_pre_rotation_pack();
        for object in ["moving_box", "reference_shelf"] {
            let id = current.find(object).expect("shipped persistence key");
            for (mutation, changed) in [
                ("renamed", {
                    let mut changed = current.clone();
                    changed.objects[id.0 as usize].interactions[0]
                        .id
                        .push_str("_changed");
                    changed
                }),
                ("removed", {
                    let mut changed = current.clone();
                    changed.objects[id.0 as usize].interactions.clear();
                    changed
                }),
            ] {
                assert_ne!(content_fingerprint(&changed), content_fingerprint(&current));
                for saved in [
                    0x26d5_982c_9af8_3de8,
                    0x9d22_8822_6933_d3c7,
                    0x263e_ed3b_bdcb_a7d0,
                    0x08ec_6011_bc11_7ad8,
                    0x2eb2_02fa_e70e_4939,
                ] {
                    assert!(
                        !content_fingerprint_matches(&changed, saved),
                        "{mutation} interaction on {object:?} must close bridge from {saved:#018x}"
                    );
                }
            }
        }
    }

    /// The shipped pack as it was before [TL-library]: the first three
    /// traits only. Historical digests were computed over that list.
    fn without_the_trait_library(mut source: ContentPack) -> ContentPack {
        // Historical fixtures undo the domestic structural change first.
        source = pre_meals_content(&source).unwrap_or(source);
        source.traits.truncate(3);
        source
    }

    fn current_pre_rotation_pack() -> ContentPack {
        let mut source = pre_rotation_pack();
        source.traits = pack().traits.clone();
        source
    }

    fn pre_rotation_pack() -> ContentPack {
        let mut source = without_the_trait_library(pre_books_pack().clone());
        let bathtub = source.find("bathtub").expect("shipped bathtub");
        source.objects[bathtub.0 as usize].footprint = Footprint { width: 2, depth: 1 };
        source.objects[bathtub.0 as usize].base_facing = Facing::SouthEast;
        source.portals.clear();
        source
    }

    fn pre_portal_pack() -> ContentPack {
        let mut source = without_the_trait_library(pre_books_pack().clone());
        source.portals.clear();
        source
    }

    #[test]
    fn the_shipped_pack_carries_the_exact_bike_and_aquarium_contracts() {
        let p = pack();
        let bike = p.find("moving_box").expect("bike persistence key");
        let aquarium = p.find("reference_shelf").expect("aquarium persistence key");

        assert_eq!(p.object(bike).name, "Nowhere 250");
        assert_eq!(p.object(aquarium).name, "Stillwater Cabinet");
        assert_eq!(p.object(bike).footprint, Footprint::default());
        assert_eq!(p.object(aquarium).footprint, Footprint::default());

        let bike_action = &p.object(bike).interactions[0];
        assert_eq!(bike_action.id, "use_exercise_bike");
        assert_eq!(bike_action.label, "Use the exercise bike");
        assert_eq!(
            bike_action.advertises,
            vec![(1, -8.0), (2, -5.0), (5, 32.0)]
        );
        assert_eq!((bike_action.duration_ticks, bike_action.slots), (75, 1));
        assert_eq!(bike_action.tags, vec!["exercise"]);
        assert_eq!(bike_action.satisfaction, 3.0);
        assert_eq!(
            bike_action.visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Exercise,
                anchor: CompiledVisualAnchor::ObjectSocket,
                facing: CompiledVisualFacing::Socket,
                socket: Some(0),
            })
        );
        assert_eq!(p.object(bike).action_sockets.len(), 1);
        let saddle = &p.object(bike).action_sockets[0];
        assert_eq!(saddle.id, "saddle");
        assert_eq!((saddle.x, saddle.y), (0.0, 0.0));
        assert_eq!(saddle.facing, CompiledSocketFacing::PositiveX);

        let watch = &p.object(aquarium).interactions[0];
        assert_eq!(watch.id, "watch_fish");
        assert_eq!(watch.label, "Watch the fish");
        assert_eq!(watch.advertises, vec![(5, 25.0), (6, 21.0)]);
        assert_eq!((watch.duration_ticks, watch.slots), (67, 1));
        assert_eq!(watch.tags, vec!["aquarium"]);
        assert_eq!(watch.satisfaction, 1.0);
        assert_eq!(
            watch.visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Watch,
                anchor: CompiledVisualAnchor::Object,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            })
        );

        for (object, x, y) in [(bike, 4.0, 11.0), (aquarium, 6.0, 10.0)] {
            let placement = p
                .lot
                .placements
                .iter()
                .find(|placement| placement.object == object)
                .expect("each repurposed object keeps its unique placement");
            assert_eq!((placement.x, placement.y), (x, y));
        }
        let bike_placement = p
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == bike)
            .expect("bike placement");
        assert_eq!(bike_placement.action_sockets.len(), 1);
        assert_eq!(
            (
                bike_placement.action_sockets[0].x,
                bike_placement.action_sockets[0].y,
                bike_placement.action_sockets[0].facing,
            ),
            (4.0, 11.0, CompiledSocketFacing::PositiveX)
        );
    }

    #[test]
    fn the_shipped_toilet_declares_presentation_only_seat_metadata() {
        let original = pack();
        let id = original.find("toilet").unwrap();
        let object = original.object(id);
        let action = &object.interactions[0];
        let visual = action.visual.expect("toilet use has a fitted visual");
        assert_eq!(visual.action, CompiledVisualAction::UseToilet);
        assert_eq!(visual.anchor, CompiledVisualAnchor::ObjectSocket);
        assert_eq!(visual.facing, CompiledVisualFacing::Socket);
        assert_eq!(visual.socket, Some(0));
        assert_eq!(object.action_sockets.len(), 1);
        assert_eq!(object.action_sockets[0].id, "seat");
        assert_eq!(
            (object.action_sockets[0].x, object.action_sockets[0].y),
            (0.0, 0.0)
        );
        assert_eq!(
            object.action_sockets[0].facing,
            CompiledSocketFacing::PositiveX
        );
        // 20 since issue 315, which raised the rate so a full use takes about
        // 15 minutes; it was 24.
        assert_eq!((action.duration_ticks, action.slots), (20, 1));
        let mut absent = original.clone();
        absent.objects[id.0 as usize].interactions[0].visual = None;
        absent.objects[id.0 as usize].action_sockets.clear();
        assert_eq!(content_fingerprint(original), content_fingerprint(&absent));
    }

    #[test]
    fn the_shipped_sinks_carry_the_exact_standing_wash_contract() {
        let original = pack();
        for (name, interaction, duration) in
            [("sink", "wash_hands", 21), ("kitchen_sink", "wash_up", 23)]
        {
            let id = original.find(name).unwrap();
            let object = original.object(id);
            let action = &object.interactions[0];
            assert_eq!(action.id, interaction);
            let visual = action.visual.expect("hand washing has a standing visual");
            assert_eq!(visual.action, CompiledVisualAction::Wash);
            assert_eq!(visual.anchor, CompiledVisualAnchor::Object);
            assert_eq!(visual.facing, CompiledVisualFacing::TowardAnchor);
            assert_eq!(visual.socket, None);
            assert!(object.action_sockets.is_empty());
            assert_eq!((action.duration_ticks, action.slots), (duration, 1));
            let mut absent = original.clone();
            absent.objects[id.0 as usize].interactions[0].visual = None;
            assert_eq!(content_fingerprint(original), content_fingerprint(&absent));
        }
    }

    #[test]
    fn the_shipped_bathtub_declares_presentation_only_basin_metadata() {
        let original = pack();
        let id = original.find("bathtub").unwrap();
        let object = original.object(id);
        let action = &object.interactions[0];
        let visual = action.visual.expect("bathing has a fitted visual");
        assert_eq!(visual.action, CompiledVisualAction::Bathe);
        assert_eq!(visual.anchor, CompiledVisualAnchor::ObjectSocket);
        assert_eq!(visual.facing, CompiledVisualFacing::Socket);
        assert_eq!(visual.socket, Some(0));
        assert_eq!(object.action_sockets.len(), 1);
        assert_eq!(object.action_sockets[0].id, "basin");
        assert_eq!(
            (object.action_sockets[0].x, object.action_sockets[0].y),
            (0.0, 0.0)
        );
        assert_eq!(
            object.action_sockets[0].facing,
            CompiledSocketFacing::PositiveY
        );
        // 40 since issue 315, which raised the rate so a full use takes under
        // 45 minutes; it was 78.
        assert_eq!((action.duration_ticks, action.slots), (40, 1));
        let mut absent = original.clone();
        absent.objects[id.0 as usize].interactions[0].visual = None;
        absent.objects[id.0 as usize].action_sockets.clear();
        assert_eq!(content_fingerprint(original), content_fingerprint(&absent));
    }

    #[test]
    fn the_shipped_armchair_carries_the_exact_sitting_contract() {
        let p = pack();
        let armchair = p.find("armchair").expect("shipped armchair");
        let object = p.object(armchair);
        let action = object
            .interactions
            .iter()
            .find(|interaction| interaction.id == "take_the_chair")
            .expect("shipped sitting interaction");

        assert_eq!(action.label, "Sit");
        assert_eq!((action.duration_ticks, action.slots), (41, 1));
        assert_eq!(
            action.visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Sit,
                anchor: CompiledVisualAnchor::ObjectSocket,
                facing: CompiledVisualFacing::Socket,
                socket: Some(0),
            })
        );
        assert_eq!(object.action_sockets.len(), 1);
        assert_eq!(object.action_sockets[0].id, "seat");
        assert_eq!(
            (
                object.action_sockets[0].x,
                object.action_sockets[0].y,
                object.action_sockets[0].facing,
            ),
            (0.0, 0.0, CompiledSocketFacing::PositiveY)
        );

        let placement = p
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == armchair)
            .expect("armchair placement");
        assert_eq!(placement.action_sockets.len(), 1);
        assert_eq!(
            (
                placement.action_sockets[0].x,
                placement.action_sockets[0].y,
                placement.action_sockets[0].facing,
            ),
            (13.0, 0.0, CompiledSocketFacing::PositiveY)
        );
    }

    #[test]
    fn the_shipped_bunk_carries_the_exact_lower_bunk_sleep_contract() {
        let p = pack();
        let bed = p.find("bed").expect("shipped bunk bed");
        let object = p.object(bed);
        let action = object
            .interactions
            .iter()
            .find(|interaction| interaction.id == "sleep")
            .expect("shipped sleep interaction");

        assert!(action.tags.iter().any(|tag| tag == "sleep"));
        assert_eq!(
            action.visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Sleep,
                anchor: CompiledVisualAnchor::ObjectSocket,
                facing: CompiledVisualFacing::Socket,
                socket: Some(0),
            })
        );
        assert_eq!(object.action_sockets.len(), 1);
        assert_eq!(object.action_sockets[0].id, "lower_bunk");
        assert_eq!(
            (
                object.action_sockets[0].x,
                object.action_sockets[0].y,
                object.action_sockets[0].facing,
            ),
            (0.0, 0.0, CompiledSocketFacing::PositiveX)
        );
        assert_eq!(object.foreground_sprite, None);

        let placement = p
            .lot
            .placements
            .iter()
            .find(|placement| placement.object == bed)
            .expect("bunk bed placement");
        assert_eq!(placement.foreground_sprite, None);
        assert_eq!(placement.action_sockets.len(), 1);
        assert_eq!(
            (
                placement.action_sockets[0].x,
                placement.action_sockets[0].y,
                placement.action_sockets[0].facing,
            ),
            (9.5, 6.0, CompiledSocketFacing::PositiveX)
        );
    }

    fn swap_zero_and_one(index: u32) -> u32 {
        match index {
            0 => 1,
            1 => 0,
            other => other,
        }
    }

    /// [D6] calls for enough objects that a sim has something to decide
    /// between; with one, selection is a threshold rather than a decision.
    /// Asserting the roster is what keeps a content edit that deletes half
    /// the house from being invisible to the suite.
    ///
    /// Every id is named rather than just counted, because thirty objects
    /// with the wrong names is the same number.
    ///
    /// The list grew from eight to thirty with the five-room house; see
    /// `docs/specs/2026-07-30-the-house-design.md`. About half of the new
    /// entries advertise nothing at all, which is a category rather than an
    /// omission - see `at_least_a_third_of_the_house_is_furniture_nobody_uses`
    /// below.
    #[test]
    fn the_shipped_pack_declares_every_object_the_design_calls_for() {
        let p = pack();
        let mut ids: Vec<&str> = p.objects.iter().map(|o| o.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            [
                "armchair",
                "bathtub",
                "bed",
                "bookshelf",
                "chair",
                "coat_rack",
                "counter",
                "desk",
                "desk_chair",
                "dining_table",
                "double_bed",
                "dresser",
                "floor_lamp",
                "fridge",
                "kitchen_sink",
                "laundry",
                "long_sofa",
                "moving_box",
                "nightstand",
                "patio_umbrella",
                "pool",
                "pool_above_ground_3x4",
                "pool_in_ground_5x7",
                "pool_lounger",
                "pool_rectangular",
                "potted_plant",
                "radio",
                "reading_chair",
                "reference_shelf",
                "shower",
                "sink",
                "sofa",
                "stove",
                "television",
                "toilet",
                "trashcan",
            ]
        );
    }

    /// **The house has at least 25 things standing in it.** That is goal
    /// item 8 stated as a number, and it is about PLACEMENTS rather than
    /// definitions: two counters and two chairs share one definition each,
    /// so counting `objects` would undercount what a player sees.
    ///
    /// A floor rather than an equality, because adding another chair should
    /// not be a test edit. The roster test above is what pins the exact set
    /// of definitions; this pins that the lot is furnished.
    #[test]
    fn the_shipped_lot_stands_at_least_twenty_five_objects_in_the_house() {
        let placed = pack().lot.placements.len();
        assert!(
            placed >= 25,
            "goal item 8 asks for a home worth living in, which was written \
             down as 25 or more placed objects; the lot places {placed}"
        );
    }

    /// Decorative models stay usable as scenery while physical chairs gain sitting.
    #[test]
    fn decorative_models_remain_inert_and_functional_objects_keep_actions() {
        let p = pack();
        for id in [
            "trashcan",
            "potted_plant",
            "floor_lamp",
            "coat_rack",
            "nightstand",
        ] {
            let object = p.object(p.find(id).unwrap());
            assert!(object.interactions.is_empty(), "{id} is decorative");
        }
        for id in [
            "chair",
            "desk_chair",
            "armchair",
            "sofa",
            "long_sofa",
            "fridge",
        ] {
            assert!(
                !p.object(p.find(id).unwrap()).interactions.is_empty(),
                "{id} must remain usable"
            );
        }
    }

    #[test]
    fn the_shipped_pack_carries_a_multi_need_advert_and_a_negative_one() {
        let p = pack();

        let sofa = p.object(p.find("long_sofa").expect("objects.toml declares a sofa"));
        let lounge = sofa
            .interactions
            .iter()
            .find(|a| a.id == "stretch_out")
            .unwrap();
        assert_eq!(
            lounge.advertises,
            vec![
                (terri_core::NeedId::Energy.index() as u8, 9.0),
                (terri_core::NeedId::Comfort.index() as u8, 43.0),
            ],
            "reclining advertises Energy and Comfort, index-ordered"
        );

        let shower = p.object(p.find("shower").expect("objects.toml declares a shower"));
        let take = &shower.interactions[0];
        let energy = take
            .advertises
            .iter()
            .find(|(index, _)| *index == terri_core::NeedId::Energy.index() as u8)
            .expect("the shower must advertise energy");
        assert!(
            energy.1 < 0.0,
            "the shower's energy delta is a COST and must stay negative; got {}",
            energy.1
        );
    }

    /// The lot the game actually loads. `compile` rejects a wall or a
    /// placement outside the lot, so these assertions cannot fail on
    /// shipped content without the build having failed first - which is
    /// the point: this test is what fails if the lot is ever loaded from
    /// somewhere the build gate does not cover.
    #[test]
    fn the_shipped_lot_places_every_object_inside_the_lot_and_off_the_walls() {
        let p = pack();
        let lot = &p.lot;

        assert!(lot.width > 0 && lot.height > 0);
        assert!(lot.walls.is_empty(), "the shipped house uses edge walls");
        // The 34 interior walls and five doorways, then the house's east and
        // south walls with the front door's doorway ([OS-walls]).
        assert_eq!(lot.wall_edges.len(), 34 + 28);
        assert_eq!(
            lot.wall_edges.iter().filter(|edge| edge.doorway).count(),
            5 + 1
        );
        assert_eq!((lot.width, lot.height, lot.house), (20, 16, (16, 12)));
        assert!(
            !lot.placements.is_empty(),
            "an empty lot would satisfy every assertion below vacuously"
        );

        let mut grid = terri_core::TileGrid::new(lot.width as usize, lot.height as usize);
        let mut edge_keys = std::collections::BTreeSet::new();
        for edge in &lot.wall_edges {
            assert!(
                edge.in_bounds(lot.width, lot.height),
                "wall edge {edge:?} is outside the {}x{} lot",
                lot.width,
                lot.height
            );
            assert!(edge_keys.insert((edge.axis, edge.x, edge.y)));
            let [from, to] = edge.cells();
            grid.set_edge_blocked(from, to, !edge.doorway);
        }

        for placement in &lot.placements {
            let object = p.object(placement.object);
            assert!(
                placement.x >= 0.0
                    && placement.y >= 0.0
                    && placement.x < lot.width as f32
                    && placement.y < lot.height as f32,
                "'{}' at ({}, {}) is outside the lot",
                object.id,
                placement.x,
                placement.y
            );
            let origin = (placement.x as u32, placement.y as u32);
            let end = (
                origin.0 + object.footprint.width,
                origin.1 + object.footprint.depth,
            );
            assert!(end.0 <= lot.width && end.1 <= lot.height);
            for y in origin.1..end.1 {
                for x in origin.0..end.0 {
                    grid.set_blocked(x as usize, y as usize, true);
                }
            }
            for edge in lot.wall_edges.iter().filter(|edge| !edge.doorway) {
                assert!(
                    !edge.cells().iter().all(|&(x, y)| {
                        x >= origin.0 as i32
                            && x < end.0 as i32
                            && y >= origin.1 as i32
                            && y < end.1 as i32
                    }),
                    "'{}' spans solid boundary {edge:?}",
                    object.id
                );
            }
        }
        for placement in &lot.placements {
            let object = p.object(placement.object);
            let origin = (placement.x as i32, placement.y as i32);
            assert!(
                (0..lot.height as i32).any(|y| (0..lot.width as i32)
                    .any(|x| { grid.can_interact_with_rect((x, y), origin, object.footprint) })),
                "'{}' has no walkable approach across an open boundary",
                object.id
            );
        }

        let desk = p.object(p.find("desk").unwrap());
        assert!(
            grid.is_walkable(5, 6),
            "the former bedroom wall cell is floor"
        );
        assert!(!grid.can_interact_with_rect((5, 6), (6, 6), desk.footprint));
        assert!(grid.can_interact_with_rect((8, 6), (6, 6), desk.footprint));
    }

    /// Every shipped object draws as something, and as something of its
    /// own.
    ///
    /// The build already refuses a sprite the atlas does not hold, so
    /// this is not re-checking that. What it checks is the thing
    /// validation deliberately permits and a copy-paste in
    /// `objects.toml` would produce: two objects sharing one sprite, so
    /// the sofa and the television are the same picture and the play
    /// session judges a room it cannot read. Nothing else in the
    /// pipeline treats that as an error.
    #[test]
    fn every_shipped_object_draws_as_a_different_sprite() {
        let p = pack();
        let mut sprites: Vec<u32> = p.objects.iter().map(|o| o.sprite).collect();
        // A floor rather than the exact count, which used to be `== 8`: the
        // roster is pinned by
        // `the_shipped_pack_declares_every_object_the_design_calls_for`, and
        // restating a number here only meant two tests to edit whenever the
        // house gained a chair. What this needs is that the house is big
        // enough for a shared sprite to be a plausible copy-paste at all.
        assert!(
            sprites.len() > 8,
            "the house is meant to hold more than the original eight objects; \
             got {}",
            sprites.len()
        );
        sprites.push(p.sim_sprite);
        let before = sprites.len();
        sprites.sort_unstable();
        sprites.dedup();
        assert_eq!(
            sprites.len(),
            before,
            "two shipped objects share a sprite, or one of them is drawn \
             as the sim; every id in objects.toml must name its own"
        );
    }

    /// **The shipped household: three sims, three archetypes, and the
    /// numbers that make them tellable apart.** Goal item 1 stated as
    /// content: at least three, every member on a DIFFERENT archetype -
    /// three sims sharing one personality would satisfy "three sims" while
    /// failing "visibly different behaviour traceable to personality
    /// data", which is the actual criterion.
    #[test]
    fn the_shipped_household_is_three_sims_on_three_different_archetypes() {
        let p = pack();
        assert!(
            p.household.len() >= 3,
            "goal item 1 asks for a household of at least three; got {}",
            p.household.len()
        );

        let mut worn: Vec<u32> = p.household.iter().map(|m| m.personality).collect();
        worn.sort_unstable();
        worn.dedup();
        assert_eq!(
            worn.len(),
            p.household.len(),
            "two household members share an archetype; the household would be N copies of fewer people"
        );

        for member in &p.household {
            assert!(
                (member.personality as usize) < p.personalities.len(),
                "'{}' points past the personality list",
                member.name
            );
            assert!(!member.name.trim().is_empty());
        }
    }

    /// Every shipped archetype differs from neutral somewhere, and every
    /// multiplier in the file is pairwise distinct - the [L26]/[L29]
    /// discipline the file's header promises, checked mechanically
    /// because at 20-odd values nobody keeps it by eye.
    #[test]
    fn every_shipped_archetype_is_distinct_and_none_is_secretly_neutral() {
        let p = pack();
        assert!(
            p.personalities.len() >= 3,
            "three sims on three archetypes need three archetypes"
        );

        let mut values: Vec<f32> = Vec::new();
        for personality in &p.personalities {
            let mut differs = false;
            for i in 0..terri_core::NEED_COUNT {
                if personality.drain[i] != 1.0 {
                    differs = true;
                    values.push(personality.drain[i]);
                }
                if personality.satisfaction[i] != 1.0 {
                    differs = true;
                    values.push(personality.satisfaction[i]);
                }
            }
            for (_, _, weight) in &personality.dispositions {
                differs = true;
                values.push(*weight);
            }
            assert!(
                differs,
                "archetype '{}' is neutral everywhere; a sim wearing it is indistinguishable from a sim with no personality at all",
                personality.id
            );
        }

        // Pairwise distinct across the whole file. Two equal multipliers
        // in different slots make a transposition invisible; sorting and
        // comparing neighbours finds any collision in one pass. Bitwise
        // comparison via to_bits, because every authored value is exact.
        let mut bits: Vec<u32> = values.iter().map(|v| v.to_bits()).collect();
        let before = bits.len();
        bits.sort_unstable();
        bits.dedup();
        assert_eq!(
            bits.len(),
            before,
            "two personality multipliers share a value; [L26] is why that makes them untestable apart"
        );
    }

    /// The starting needs across the household are pairwise distinct too,
    /// and each sim starts short of something: a household spawning fully
    /// content has no first move to watch, and the opening minute is the
    /// only minute a new player is guaranteed to give it.
    #[test]
    fn every_shipped_sim_arrives_wanting_something_different() {
        let p = pack();
        let mut lowered: Vec<u32> = Vec::new();
        for member in &p.household {
            let below: Vec<f32> = member
                .needs
                .iter()
                .copied()
                .filter(|level| *level < terri_core::NEED_MAX)
                .collect();
            assert!(
                !below.is_empty(),
                "'{}' arrives perfectly content and will stand still for the whole opening minute",
                member.name
            );
            lowered.extend(below.iter().map(|v| v.to_bits()));
        }
        let before = lowered.len();
        lowered.sort_unstable();
        lowered.dedup();
        assert_eq!(lowered.len(), before, "two starting needs share a value");
    }
    /// The knobs `content/tuning.toml` authors, read back off the pack
    /// the game actually loads.
    ///
    /// `compile` rejects an incoherent set, so these cannot be wrong on
    /// shipped content without the build having failed first. What this
    /// adds is the wiring: that the file is read at all, that each value
    /// lands on its own field, and that a knob is not quietly reading
    /// its neighbour. Every asserted value differs from every other, so
    /// a transposed pair moves it.
    ///
    /// The numbers are restated here rather than read from the file
    /// because that is the point - a tuning pass that changes one of
    /// them should have to say so here, which is where somebody
    /// reviewing a balance change will look.
    /// **The shipped `sleep_tag` names an interaction that exists.**
    ///
    /// This is a test rather than a compile-step rule, and the departure
    /// from [D9] is deliberate rather than an oversight. The rule needs
    /// two files at once - the tag is in `tuning.toml` and the
    /// interactions are in `objects.toml` - and enforcing it at the
    /// boundary would make every minimal fixture in `compile.rs` invalid
    /// until it grew a bed it does not want. Those fixtures are one
    /// object each on purpose.
    ///
    /// What it catches is the same failure either way, and it is a quiet
    /// one: rename the tag in one file and not the other, and no sim is
    /// ever asleep. The drive never fires, the decay never slows, no Zzz
    /// is ever drawn, and nothing anywhere says a word.
    #[test]
    fn the_shipped_sleep_tag_is_a_tag_the_shipped_objects_declare() {
        let pack = pack();
        assert!(!pack.sleep_tag.is_empty(), "the compile step rejects blank");
        let wearers: Vec<&str> = pack
            .objects
            .iter()
            .flat_map(|object| {
                object
                    .interactions
                    .iter()
                    .filter(|interaction| interaction.tags.contains(&pack.sleep_tag))
                    .map(|_| object.id.as_str())
            })
            .collect();
        assert!(
            !wearers.is_empty(),
            "no interaction in objects.toml declares {:?}, so nothing in \
             the shipped game can ever be asleep",
            pack.sleep_tag
        );
        // Both beds, not just one. A tag that reached only the bunk would
        // mean the double bed silently stopped counting as sleep - a
        // half-working feature is harder to notice than a dead one.
        assert!(
            wearers.len() >= 2,
            "only {wearers:?} declares the sleep tag; every bed in the \
             house has to count as sleeping"
        );
    }

    #[test]
    fn the_shipped_pack_carries_the_authored_tuning() {
        let t = pack().tuning;

        assert_eq!(t.action_threshold, 0.05);
        assert_eq!(t.choice_temperature, 0.06);
        assert_eq!(t.idle_threshold, 0.04);
        assert_eq!(t.wander_pause_ticks, 20);
        assert_eq!(t.duration_variance, 0.4);
        assert_eq!(t.min_interaction_ticks, 12);
        assert_eq!(t.rng_seed, 20260728);
        assert_eq!(t.max_queued_intents, 0);
        assert_eq!(t.max_queued_commands, 64);
        assert_eq!(t.need_bar_refresh_ms, 100);
        assert_eq!(t.contested_score_multiplier, 0.75);
        assert_eq!(t.wander_radius_tiles, 3);
        assert_eq!(t.resale_fraction, 0.5);
    }

    /// Every object the design declares can reach the lot: it is placed
    /// on the shipped lot, or the store sells it. An object in
    /// `objects.toml` that is neither placed nor priced can never be
    /// chosen, so it contributes nothing - and nothing else in the
    /// pipeline notices. The yard's outdoor furniture (issue 250) is
    /// sold, not placed: the starting house has no pool.
    #[test]
    fn every_declared_object_is_placed_on_the_lot() {
        let p = pack();
        let mut placed: Vec<&str> = p
            .lot
            .placements
            .iter()
            .map(|placement| p.object(placement.object).id.as_str())
            .collect();
        placed.sort_unstable();
        placed.dedup();

        let mut declared: Vec<&str> = p.objects.iter().map(|o| o.id.as_str()).collect();
        declared.sort_unstable();
        let unplaced: Vec<&str> = declared
            .iter()
            .copied()
            .filter(|id| !placed.contains(id))
            .collect();
        let unsold: Vec<&str> = unplaced
            .iter()
            .copied()
            .filter(|id| p.objects.iter().any(|o| o.id == *id && o.price.is_none()))
            .collect();
        assert!(
            unsold.is_empty(),
            "every declared object must be placed or sold: {unsold:?}"
        );
        assert_eq!(
            unplaced,
            [
                "patio_umbrella",
                "pool",
                "pool_above_ground_3x4",
                "pool_in_ground_5x7",
                "pool_lounger",
                "pool_rectangular",
            ],
            "only yard furniture is absent from the starting house"
        );
    }

    /// Every declared need has some way to be satisfied.
    ///
    /// The same shape of check as
    /// `every_declared_object_is_placed_on_the_lot` above, one layer in: an
    /// object nothing places cannot be chosen, and a need nothing
    /// advertises cannot be filled. Both are content that exists and does
    /// nothing, and neither has any behavioural effect - which is precisely
    /// why nothing else in the pipeline notices. `social` was in exactly
    /// this state until M1c's close-out: declared, decaying at 0.035 a
    /// tick, pinned at zero from about tick 2 857 onward, and invisible to
    /// the entire suite because **nothing scored it and nothing tested it,
    /// which are the same condition.** Recorded as [C2] in
    /// `docs/alpha-feel-notes.md`.
    ///
    /// The rule is a POSITIVE delta rather than mere presence, and that is
    /// load-bearing rather than pedantic. A delta may legally be negative -
    /// the shower's `energy = -12.0` is a cost, and scoring weighs it - so
    /// "appears somewhere in an advert list" is satisfied by a need that
    /// can only ever be *drained*, which is exactly as unfillable as
    /// `social` was. Energy is separately advertised `+100` by the bed, so
    /// the weaker rule would pass today either way and would go on passing
    /// through the content edit that broke it.
    ///
    /// This composes with its neighbour rather than repeating it: every
    /// declared object is placed, so an advert found here is one a sim can
    /// actually walk to.
    #[test]
    fn every_declared_need_can_be_satisfied_by_some_interaction() {
        let p = pack();

        // Per testing-protocol rule 5. A pack with no objects, or objects
        // with no interactions, would fail every assertion below for a
        // reason that is not the one this test names.
        assert!(!p.objects.is_empty(), "an empty pack advertises nothing");
        assert!(
            p.objects.iter().any(|o| !o.interactions.is_empty()),
            "objects with no interactions advertise nothing"
        );

        for id in terri_core::NeedId::ALL {
            let index = id.index() as u8;
            let satisfied_by = p.objects.iter().find(|object| {
                object.interactions.iter().any(|act| {
                    act.advertises
                        .iter()
                        .any(|(need, delta)| *need == index && *delta > 0.0)
                })
            });
            assert!(
                satisfied_by.is_some(),
                "'{}' is declared in content/needs.toml, drains every tick, \
                 and no interaction advertises a positive delta for it - so \
                 its bar can only ever empty. Either give an object an \
                 advert that fills it, or stop declaring the need until \
                 something can. See [C2] in docs/alpha-feel-notes.md.",
                id.as_str()
            );
        }
    }

    /// Property 1 of `content/objects.toml`: no two durations and no two
    /// deltas are equal.
    ///
    /// The file has stated it as a rule for whoever rebalances next since
    /// the object list was written, and nothing has enforced it. It is
    /// load-bearing rather than flavour: `select_action` looks a delta up
    /// by need index and an interaction up by position, so two slots
    /// holding the same value make a whole class of index bug
    /// unobservable. [L26] and [L29] are the two recorded instances of
    /// exactly that, and both were found by hand rather than by the suite.
    ///
    /// **It is worth a test now because the content it governs has
    /// outgrown the eye.** Shipped object content carries 19 interactions and
    /// 35 deltas, against 8 and 10 when the rule was written, and every one
    /// of those values is chosen by a person.
    ///
    /// The `social` pass shows what that already costs. The comment on
    /// `watch_tv` reasons in prose about which numbers were unavailable -
    /// "Not 22 or 26 ... those are the sink's and the bookshelf's" - which
    /// is a human doing this test's job from memory. That reasoning was
    /// right when written and **its own record has since gone stale**: the
    /// sink's hygiene delta moved 22 to 32 in the same pass that raised
    /// the short durations, so nothing advertises 22 any more. The
    /// property held through both edits; what did not hold is the prose
    /// tracking which values are taken. That is the gap this closes - not
    /// a bug today, but the only reason today's content is still correct
    /// is that somebody checked by hand each time.
    ///
    /// Deltas are compared by BIT PATTERN, because `f32` is not `Ord` and
    /// cannot key a sort. That is exact rather than approximate here:
    /// these values are TOML literals and never arithmetic results, so
    /// there is no `-0.0` versus `0.0` case and no NaN to reconcile. A
    /// pack cannot hold a non-finite delta - `compile` rejects one.
    ///
    /// Both halves sort and compare neighbours rather than counting a
    /// set, so a failure can name the two entries that collide. Labelling
    /// takes two steps to be unambiguous, and each answers a case that
    /// actually occurs: `object/interaction` rather than the interaction
    /// id alone, because `compile` deliberately allows two objects to use
    /// the same interaction id; and the need name appended on the delta
    /// side, because two needs on ONE interaction may collide with each
    /// other - `{ fun = 18.0, comfort = 18.0 }` - and the object and
    /// interaction are identical on both sides of that pair.
    #[test]
    fn frozen_interaction_fixture_has_distinct_durations_and_deltas() {
        let p = pre_books_pack();

        let mut durations: Vec<(u32, String)> = Vec::new();
        let mut deltas: Vec<(u32, String)> = Vec::new();
        for object in &p.objects {
            for act in &object.interactions {
                let where_ = format!("{}/{}", object.id, act.id);
                durations.push((act.duration_ticks, where_.clone()));
                for (need, delta) in &act.advertises {
                    // The need is part of the label rather than dropped,
                    // because two needs on the SAME interaction may
                    // collide - `{ fun = 18.0, comfort = 18.0 }` is the
                    // shape - and `object/interaction` alone names both
                    // sides of that identically. In range by
                    // construction: `compile` rejects an advert naming a
                    // need rustc does not know.
                    let need = terri_core::NeedId::ALL[*need as usize].as_str();
                    deltas.push((delta.to_bits(), format!("{where_} ({need})")));
                }
            }
        }

        // Per testing-protocol rule 5. Each list is guarded on its OWN
        // length, because a `windows(2)` over fewer than two entries runs
        // zero times and would leave that half green over content it never
        // looked at.
        //
        // Deliberately NOT "every interaction advertises at least one
        // need". That is a different rule, it is not one the pipeline
        // holds - `advertises = {}` compiles, since `compile` validates
        // the entries that are present and does not require any - and
        // asserting it here would fail this test for content that is
        // legal while saying nothing about uniqueness. If that rule is
        // wanted it belongs in its own test, next to
        // `at_least_a_third_of_the_house_is_furniture_nobody_uses`, which
        // is the deliberate case of content that advertises nothing.
        let interactions: usize = p.objects.iter().map(|o| o.interactions.len()).sum();
        assert_eq!(
            durations.len(),
            interactions,
            "every interaction must contribute exactly one duration, or \
             the collection above is skipping content this test claims to \
             cover"
        );
        assert!(
            durations.len() >= 2,
            "fewer than two shipped durations, so there is no pair to \
             compare and this half proves nothing; found {}",
            durations.len()
        );
        assert!(
            deltas.len() >= 2,
            "fewer than two shipped deltas, so there is no pair to compare \
             and this half proves nothing; found {}",
            deltas.len()
        );

        durations.sort_unstable();
        for pair in durations.windows(2) {
            assert_ne!(
                pair[0].0, pair[1].0,
                "'{}' and '{}' both last {} ticks. Property 1 in \
                 content/objects.toml requires every duration to differ, \
                 because an interaction resolved by the wrong index is \
                 unobservable when two of them are the same length - see \
                 [L26] and [L29]",
                pair[0].1, pair[1].1, pair[0].0
            );
        }

        deltas.sort_unstable();
        for pair in deltas.windows(2) {
            // The owner chose half the double bed's Comfort for bunks.
            // Their five points intentionally equal the radio's conditional Social.
            if pair[0].1 == "bed/sleep (comfort)" && pair[1].1 == "radio/listen (social)" {
                assert_eq!(f32::from_bits(pair[0].0), 5.);
                assert_eq!(f32::from_bits(pair[1].0), 5.);
                continue;
            }
            assert_ne!(
                pair[0].0,
                pair[1].0,
                "'{}' and '{}' both advertise {}. Property 1 in \
                 content/objects.toml requires every delta to differ, \
                 because a delta looked up by the wrong need index is \
                 unobservable when two of them are equal - see [L26] and \
                 [L29]",
                pair[0].1,
                pair[1].1,
                f32::from_bits(pair[0].0)
            );
        }
    }

    /// The shipped half of [H6]'s split: an empty social vocabulary is
    /// legal in a test pack, and a shipped game where sims cannot talk to
    /// each other is M2d silently absent - the same silent nothing
    /// `every_declared_object_is_placed_on_the_lot` guards for furniture.
    ///
    /// "A way to talk" means an entry with a POSITIVE social delta, not
    /// merely an entry: a vocabulary of nothing but insults would satisfy
    /// `!is_empty()` while leaving the social need exactly as
    /// unsatisfiable-by-people as it was before M2d.
    #[test]
    fn the_shipped_pack_gives_sims_a_way_to_talk() {
        let p = pack();
        assert!(
            !p.social.is_empty(),
            "content/social.toml compiled to an empty vocabulary; sims \
             have no way to satisfy each other's social need"
        );

        let social = terri_core::NeedId::Social.index() as u8;
        assert!(
            p.social.iter().any(|act| {
                act.advertises
                    .iter()
                    .any(|(need, delta)| *need == social && *delta > 0.0)
            }),
            "no social interaction advertises a positive social delta, so \
             company satisfies everything except the need it exists for"
        );
    }

    /// The shipped recordings reached the pack, and can make a pair.
    ///
    /// A pack with fewer than two clips is legal - that is how every test
    /// fixture runs - so nothing else would notice the shipped library going
    /// missing. It would simply fall back to sampled durations and the game
    /// would go quiet, which is a silent regression of exactly the kind a
    /// shipped-content assertion exists to catch.
    #[test]
    fn the_shipped_pack_carries_a_voice_library_that_can_make_a_pair() {
        let p = pack();
        assert!(
            p.voice_clips.len() >= 2,
            "content/voice.toml compiled to {} clips; a conversation plays \
             two different ones, so fewer than two means no voice at all",
            p.voice_clips.len()
        );
        assert!(
            p.voice_clips.iter().all(|clip| clip.duration_ticks > 0),
            "a clip with no audio in it would make a conversation shorter \
             than the interaction floor guarantees for everything else"
        );
    }

    /// `chat`'s authored duration still matches what the clips actually do.
    ///
    /// This is the one number in the feature that nothing computes. The clip
    /// lengths come out of the WAV files, but `duration_ticks` is typed by
    /// hand, and it sets BOTH the delivery rate and how attractive a chat is
    /// against every other thing a sim could do. Re-cutting the recordings
    /// moves the real mean and leaves that number stale, which shows up as
    /// sims quietly socialising more or less than intended rather than as
    /// anything failing.
    ///
    /// The tolerance is deliberately loose. This is a guard against the
    /// library drifting away from the tuning, not a demand that a designer
    /// retype the number over one re-trimmed clip.
    #[test]
    fn the_shipped_chat_duration_still_matches_the_shipped_clips() {
        let p = pack();
        // Asserted rather than returned on, per testing-protocol rule 5. Both
        // of these were early returns, which meant renaming `chat` in
        // content/social.toml turned this drift guard permanently green
        // without anything saying so.
        assert!(
            p.voice_clips.len() >= 2,
            "the shipped pack must carry a voice library for this guard to mean anything"
        );
        let chat = p
            .social
            .iter()
            .find(|act| act.id == "chat")
            .expect("the shipped social vocabulary must still declare 'chat'");

        let total: u32 = p.voice_clips.iter().map(|clip| clip.duration_ticks).sum();
        let mean_pair = 2.0 * f64::from(total) / p.voice_clips.len() as f64;
        let authored = f64::from(chat.duration_ticks);
        let drift = (authored - mean_pair).abs() / mean_pair;

        assert!(
            drift <= 0.1,
            "chat declares {authored} ticks but the shipped clips average \
             {mean_pair:.1} ticks a pair ({:.0}% out). Re-run \
             scripts/voice-clip-intake.cjs --measure, set duration_ticks to \
             the new mean pair, and scale `advertises` by the same factor so \
             the per-tick rate does not move.",
            drift * 100.0
        );
    }
}

//! Validation, and the compilation of validated content into a pack.
//!
//! Every failure mode in this module is a build failure by design. The
//! checks live here rather than in the schema because serde can express
//! shape but not meaning: "this need name is one rustc knows about" and
//! "every `NeedId` appears exactly once" are not shapes.

use crate::error::ContentError;
use crate::pack::{AffinityReach, CompiledAffinityKind};
use crate::pack::{Circadian, CompiledHouseholdMember, CompiledPersonality};
use crate::pack::{
    CompiledActionSocket, CompiledInteraction, CompiledLot, CompiledObject, CompiledPlacement,
    CompiledPortal, CompiledPortalHinge, CompiledSocketFacing, CompiledSoundAction, CompiledVisual,
    CompiledVisualAction, CompiledVisualAnchor, CompiledVisualFacing, CompiledVoiceClip,
    ContentPack, ObjectDefId, Tuning,
};
use crate::pack::{CompiledColourway, CompiledCovering, CompiledSkill, Facing, FacingSprites};
use crate::schema::{
    AffinityKindDef, AtlasFile, CareersFile, ChainsFile, ColourwayDef, HouseholdFile,
    InteractionDef, LotFile, NeedsFile, ObjectsFile, PersonalitiesFile, SkillsFile, SocialFile,
    TraitsFile, TuningFile, VisualDef, VoiceFile, SEASON_KEYS, WEEKDAY_NAMES,
};
use std::collections::{BTreeMap, BTreeSet};
use terri_core::layout::{EdgeAxis, WallEdge};
use terri_core::{Footprint, NeedId, TileGrid, NEED_COUNT, NEED_MAX, NEED_MIN};

/// The atlas sprite every sim is drawn with.
///
/// The one sprite name that lives in Rust rather than in `content/`,
/// because a sim is not an authored object: nothing declares one, and
/// `spawn_agent` takes a position and a hunger. Keeping it here rather
/// than in TypeScript means the render buffer can carry a sprite index
/// for **every** row, so the shell never has to ask what kind of thing a
/// row is in order to draw it.
pub const SIM_SPRITE: &str = "sim";

/// Rejects a number that is meaningless rather than merely wrong. `NaN`
/// is the dangerous one: it propagates silently through the scoring
/// arithmetic instead of failing anywhere near the content that produced
/// it. Infinity is rejected with it, because a single infinite advert
/// makes every score on the object infinite and two of them summing with
/// opposite signs produce a `NaN` after all.
fn check_finite(value: f32, context: &str) -> Result<(), ContentError> {
    if !value.is_finite() {
        return Err(ContentError::NonFiniteValue {
            context: context.to_string(),
        });
    }
    Ok(())
}

/// Finite, and non-negative as well.
///
/// Used where a negative number has no meaning at all rather than an
/// inconvenient one: a decay rate that refills a need is a sign error,
/// not a design. Advertised deltas deliberately do NOT go through this -
/// see the negative-delta note on `compile` below.
fn check_number(value: f32, context: &str) -> Result<(), ContentError> {
    check_finite(value, context)?;
    if value < 0.0 {
        return Err(ContentError::NegativeValue {
            context: context.to_string(),
        });
    }
    Ok(())
}

/// Validates content and compiles it to a pack. Every failure mode here
/// is a build failure by design: a broken pack must not be constructible,
/// so it can never reach runtime. See [D9].
///
/// **Advertised deltas may be negative.** M1a rejected them, which
/// foreclosed a shower that costs energy, and trade-off interactions are
/// a real part of how this genre reads: a sim weighing "I want to be
/// clean but I am already exhausted" is the emergent behaviour M1b
/// exists to evaluate. `score_advertisement` carries the sign through the
/// same cubed-urgency weighting it applies to a benefit, so a cost is
/// felt in proportion to how badly the need it drains is already felt.
/// A non-finite delta is still rejected; that check moved from
/// `check_number` to `check_finite` rather than being dropped.
///
/// One parameter per content file, deliberately, and the clippy arity
/// lint is answered rather than obeyed: a `ContentSources` struct would
/// hold the same names one level down, turn every call site's
/// compile-time "you forgot the new file" error into field-init noise,
/// and buy nothing else. The parameter list IS the manifest of what a
/// pack is made from, `skills.toml` last because it arrived last.
#[allow(clippy::too_many_arguments)]
pub fn compile(
    needs: NeedsFile,
    objects: ObjectsFile,
    lot: LotFile,
    atlas: AtlasFile,
    tuning: TuningFile,
    personalities: PersonalitiesFile,
    household: HouseholdFile,
    social: SocialFile,
    traits: TraitsFile,
    careers: CareersFile,
    chains: ChainsFile,
    voice: VoiceFile,
    // `voice_clip_ticks` is each clip's real length, parallel to `voice.clip`.
    // Passed in rather than read here because a clip's length lives in a WAV
    // file, and `terri-data` does no file IO: the build script reads the
    // headers and this validates what it found. Splitting it that way also
    // means a test can state a clip length without owning an audio file.
    voice_clip_ticks: Vec<u32>,
    skills: SkillsFile,
) -> Result<ContentPack, ContentError> {
    let reading = tuning.reading;
    if let Some(reading) = &reading {
        crate::books::validate_reading(reading)?;
    }
    for (owner, properties) in objects
        .action_template
        .iter()
        .map(|t| (t.id.as_str(), &t.properties))
        .chain(
            objects
                .category
                .iter()
                .flat_map(|c| c.action.iter().map(|a| (a.id.as_str(), &a.properties))),
        )
        .chain(
            objects
                .object_type
                .iter()
                .flat_map(|c| c.action.iter().map(|a| (a.id.as_str(), &a.properties))),
        )
        .chain(
            objects
                .model
                .iter()
                .flat_map(|c| c.action.iter().map(|a| (a.id.as_str(), &a.properties))),
        )
    {
        if let Some(recipe) = &properties.recipe.set {
            if !chains
                .chain
                .iter()
                .any(|c| c.id == recipe.id && (recipe.selected_step as usize) < c.step.len())
            {
                return Err(ContentError::InvalidHierarchy {
                    context: owner.into(),
                    reason: format!(
                        "unknown recipe or selected step '{}'/{}",
                        recipe.id, recipe.selected_step
                    ),
                });
            }
            let chain = chains
                .chain
                .iter()
                .find(|c| c.id == recipe.id)
                .expect("validated recipe");
            if let Some(reason) = crate::pack::binding_stage_error(
                &chain.id,
                recipe.selected_step,
                chain.step.len(),
                &chain.step[recipe.selected_step as usize].role,
            ) {
                return Err(ContentError::InvalidHierarchy {
                    context: owner.into(),
                    reason: reason.into(),
                });
            }
        }
    }
    let objects = crate::hierarchy::resolve(objects)?;
    // Bills first, because every action, chain step and object below names
    // its usage kinds by id and compiles them to indices into these lists
    // ([WB-usage]).
    let bills = compile_bills(&tuning.bills)?;
    let company_mood = tuning.company_mood;
    let hobby_mood = tuning.hobby_mood;
    // Compiled after the day length is checked, below.
    let (illness_def, day_ticks) = (tuning.illness.clone(), tuning.day_ticks);
    if !(0.0..=100.0).contains(&company_mood.positive_strength)
        || company_mood.fade_units_per_minute > crate::pack::CompanyMoodTuning::MAX_PROXIMITY
    {
        return Err(ContentError::InvalidCompanyMoodTuning);
    }
    if !(0.0..=100.0 / f32::from(crate::pack::HobbyMoodTuning::MAX_MINUTES))
        .contains(&hobby_mood.points_per_minute)
    {
        return Err(ContentError::InvalidHobbyMoodTuning);
    }
    let need_mood = tuning.need_mood;
    if !(NEED_MIN..need_mood.very_high_level).contains(&need_mood.high_level)
        || !(NEED_MIN..NEED_MAX).contains(&need_mood.very_high_level)
        || !(0..=10000).contains(&need_mood.high_gain_units)
        || !(need_mood.high_gain_units..=10000).contains(&need_mood.very_high_gain_units)
        || !(0..=10000).contains(&need_mood.empty_loss_units)
    {
        return Err(ContentError::InvalidNeedMoodTuning);
    }
    let balance_fade_denominator = if need_mood.balance_half_life_minutes == 0 {
        0
    } else {
        let fade_per_minute =
            1.0 - 0.5_f64.powf(1.0 / f64::from(need_mood.balance_half_life_minutes));
        (1.0 / fade_per_minute).round() as u32
    };
    let need_mood = crate::pack::NeedMoodTuning {
        high_level: need_mood.high_level,
        high_gain_units: need_mood.high_gain_units,
        empty_loss_units: need_mood.empty_loss_units,
        very_high_level: need_mood.very_high_level,
        very_high_gain_units: need_mood.very_high_gain_units,
        balance_half_life_minutes: need_mood.balance_half_life_minutes,
        balance_fade_denominator,
    };
    let sprite_index = |name: &str| atlas.sprite.iter().position(|s| s.name == name);
    // Colourways ride in objects.toml but apply to every object; they are
    // validated last, on their own.
    let colourway_defs = objects.colourway.clone();
    // Affinity kinds ride in objects.toml too and resolve against the
    // compiled objects and the activity tags, so they wait for both.
    let affinity_kind_defs = objects.affinity.clone();
    let sim_sprite = sprite_index(SIM_SPRITE).ok_or_else(|| ContentError::MissingSimSprite {
        sprite: SIM_SPRITE.to_string(),
    })? as u32;

    // Two files, two rules, in that order. `needs.toml` says which needs
    // EXIST; `tuning.toml`'s `[decay_per_tick]` says how fast the
    // simulation drains them. Declaration is checked first so that a
    // typo'd need name is reported against the file that named it rather
    // than as a missing rate for something nobody declared.
    //
    // A fixed-size array rather than a set: `NeedId` is `Eq + Hash` but
    // not `Ord`, and the need space is closed and small, so indexing it
    // directly needs no allocation and no ordering it does not have.
    let mut declared = [false; NEED_COUNT];

    for def in &needs.need {
        let Some(id) = NeedId::from_name(&def.id) else {
            return Err(ContentError::UnknownDeclaredNeed {
                need: def.id.clone(),
            });
        };
        if declared[id.index()] {
            return Err(ContentError::DuplicateDeclaredNeed {
                need: def.id.clone(),
            });
        }
        declared[id.index()] = true;
    }

    for id in NeedId::ALL {
        if !declared[id.index()] {
            return Err(ContentError::MissingDeclaredNeed {
                need: id.as_str().to_string(),
            });
        }
    }

    let mut decay = [f32::NAN; NEED_COUNT];
    let mut rated = [false; NEED_COUNT];

    for (need_name, rate) in &tuning.decay_per_tick {
        let Some(id) = NeedId::from_name(need_name) else {
            return Err(ContentError::UnknownNeedDecay {
                need: need_name.clone(),
            });
        };
        // No duplicate check: the table is a `BTreeMap`, so a repeated
        // key is a TOML parse error long before this runs.
        rated[id.index()] = true;
        check_number(*rate, &format!("decay_per_tick for '{need_name}'"))?;
        decay[id.index()] = *rate;
    }

    // Without this loop a need omitted from the table keeps the `NaN`
    // seeded above, and a `NaN` decay rate poisons that need's level on
    // the first tick with nothing pointing back at the content.
    for id in NeedId::ALL {
        if !rated[id.index()] {
            return Err(ContentError::MissingNeedDecay {
                need: id.as_str().to_string(),
            });
        }
    }

    let mut seen_objects = BTreeSet::new();
    let mut compiled = Vec::with_capacity(objects.object.len());
    // The station-role vocabulary, in first-appearance order across the
    // file - [K1]. First-appearance rather than sorted so that adding a
    // role to a LATER object never renumbers an earlier one's indices.
    let mut roles: Vec<String> = Vec::new();

    for object in &objects.object {
        if let Some(text) = &object.presentation {
            for (field, value) in [
                ("name", &object.name),
                ("object_type", &text.object_type),
                ("description", &text.description),
            ] {
                if value.trim().is_empty() {
                    return Err(ContentError::EmptyObjectText {
                        object: object.id.clone(),
                        field,
                    });
                }
            }
        }
        if !seen_objects.insert(object.id.clone()) {
            return Err(ContentError::DuplicateObjectId {
                id: object.id.clone(),
            });
        }

        // Resolved before the interactions, so a typo in the sprite name
        // is reported as a typo rather than as whatever the object's
        // other content happens to trip over first.
        let Some(sprite) = sprite_index(&object.sprite) else {
            return Err(ContentError::UnknownSprite {
                object: object.id.clone(),
                sprite: object.sprite.clone(),
            });
        };
        let foreground_sprite = match object.foreground_sprite.as_deref() {
            Some(name) => Some(
                sprite_index(name).ok_or_else(|| ContentError::UnknownSprite {
                    object: object.id.clone(),
                    sprite: name.to_string(),
                })? as u32,
            ),
            None => None,
        };

        // A zero dimension is the silent-nothing case one layer down from
        // `EmptyLot`: the rectangle covers no tiles, so nothing is
        // orthogonally adjacent to it, `find_path_adjacent` finds nowhere to
        // stand, and scoring quietly treats the object as unavailable for
        // ever. Checked here rather than in the lot, because it is wrong
        // about the OBJECT and stays wrong wherever it is placed - and
        // because every rectangle computation below assumes at least one
        // tile.
        if object.footprint.width == 0 || object.footprint.depth == 0 {
            return Err(ContentError::ZeroFootprint {
                object: object.id.clone(),
                width: object.footprint.width,
                depth: object.footprint.depth,
            });
        }

        let mut seen_sockets = BTreeSet::new();
        let mut action_sockets = Vec::with_capacity(object.action_socket.len());
        for socket in &object.action_socket {
            if socket.id.trim().is_empty() {
                return Err(ContentError::EmptyActionSocketId {
                    object: object.id.clone(),
                });
            }
            if !seen_sockets.insert(socket.id.clone()) {
                return Err(ContentError::DuplicateActionSocketId {
                    object: object.id.clone(),
                    socket: socket.id.clone(),
                });
            }
            check_finite(
                socket.x,
                &format!("x on action socket '{}' of '{}'", socket.id, object.id),
            )?;
            check_finite(
                socket.y,
                &format!("y on action socket '{}' of '{}'", socket.id, object.id),
            )?;
            let facing = match socket.facing.as_str() {
                "SE" => CompiledSocketFacing::PositiveX,
                "NW" => CompiledSocketFacing::NegativeX,
                "SW" => CompiledSocketFacing::PositiveY,
                "NE" => CompiledSocketFacing::NegativeY,
                unknown => {
                    return Err(ContentError::UnknownActionSocketFacing {
                        object: object.id.clone(),
                        socket: socket.id.clone(),
                        facing: unknown.to_string(),
                    })
                }
            };
            let x = (object.footprint.width - 1) as f32 / 2.0 + socket.x;
            let y = (object.footprint.depth - 1) as f32 / 2.0 + socket.y;
            check_socket_bounds(&object.id, &socket.id, x, y, object.footprint)?;
            action_sockets.push(CompiledActionSocket {
                id: socket.id.clone(),
                x: socket.x,
                y: socket.y,
                facing,
            });
        }

        // Scoped to the object, so two objects may each declare a
        // `use` interaction without colliding.
        //
        // The per-interaction rules from here down are mirrored in
        // `compile_social` with social-flavoured error variants; a rule
        // that changes here must change there too.
        let mut seen_interactions = BTreeSet::new();
        let mut interactions = Vec::with_capacity(object.interaction.len());

        if object.seat.len() > usize::from(u8::MAX) {
            return Err(ContentError::InvalidHierarchy {
                context: format!("object.{}", object.id),
                reason: format!("furniture may have at most {} seats", u8::MAX),
            });
        }
        for act in &object.interaction {
            if act.media.is_some()
                && (act.book_reading || act.seat_use != crate::pack::SeatUse::Exclusive)
            {
                return Err(ContentError::InvalidHierarchy {
                    context: format!("object.{}.action.{}", object.id, act.id),
                    reason: "media behavior cannot own books or direct physical seats".into(),
                });
            }
            if act.seat_use != crate::pack::SeatUse::Exclusive && object.seat.is_empty() {
                return Err(ContentError::InvalidHierarchy {
                    context: format!("object.{}.action.{}", object.id, act.id),
                    reason: "seat_use one or all requires physical seats".into(),
                });
            }
            if act
                .seat_use
                .capacity(object.seat.len())
                .is_some_and(|capacity| capacity != act.slots)
            {
                return Err(ContentError::InvalidHierarchy {
                    context: format!("object.{}.action.{}", object.id, act.id),
                    reason: "seat action capacity must match the furniture's seats".into(),
                });
            }
            if !seen_interactions.insert(act.id.clone()) {
                return Err(ContentError::DuplicateInteractionId {
                    object: object.id.clone(),
                    id: act.id.clone(),
                });
            }
            if act.duration_ticks == 0 {
                return Err(ContentError::ZeroDuration {
                    object: object.id.clone(),
                    interaction: act.id.clone(),
                });
            }
            if act.slots == 0 {
                return Err(ContentError::ZeroSlots {
                    object: object.id.clone(),
                    interaction: act.id.clone(),
                });
            }

            // **Absent falls back to the id; blank is rejected.** The two
            // are different authoring states and only the `Option` in the
            // schema can tell them apart: saying nothing means "the id will
            // do", and `label = ""` means a menu row with no text in it.
            //
            // `trim` rather than `is_empty`, because a label of `" "` draws
            // exactly the same nothing as `""` and TOML preserves it
            // faithfully. The stored label keeps the author's own spacing;
            // only the emptiness TEST trims, since trimming what is stored
            // would silently rewrite content.
            let label = match &act.label {
                Some(label) if label.trim().is_empty() => {
                    return Err(ContentError::EmptyInteractionLabel {
                        object: object.id.clone(),
                        interaction: act.id.clone(),
                    })
                }
                Some(label) => label.clone(),
                None => act.id.clone(),
            };

            let mut advertises = Vec::with_capacity(act.advertises.len());
            for (need_name, delta) in &act.advertises {
                let Some(id) = NeedId::from_name(need_name) else {
                    return Err(ContentError::UnknownNeed {
                        object: object.id.clone(),
                        interaction: act.id.clone(),
                        need: need_name.clone(),
                    });
                };
                // `check_finite`, not `check_number`: a negative delta is
                // legal content. See the note on this function.
                check_finite(*delta, &format!("advert '{}' on '{}'", need_name, act.id))?;
                advertises.push((id.index() as u8, *delta));
            }
            // BTreeMap iterates by name; the pack is keyed by index, so
            // sort explicitly rather than relying on the two agreeing.
            advertises.sort_unstable_by_key(|(i, _)| *i);

            let (tags, satisfaction, visual) = compile_activity_extras(
                act,
                &object.id,
                InteractionVisualOwner::Object,
                &action_sockets,
            )?;
            let sound_action = compile_sound_action(
                act.sound_action.as_deref(),
                SoundOwner::Object {
                    object: &object.id,
                    interaction: &act.id,
                },
            )?;
            let completion_sound =
                compile_completion_sound(act.completion_sound.as_deref(), &object.id, &act.id)?;
            let bill_uses = compile_bill_marks(
                &act.bill_uses,
                &bills.uses,
                "uses",
                &format!("object '{}' action '{}'", object.id, act.id),
            )?;
            if !bill_uses.is_empty() && act.recipe.is_some() {
                return Err(ContentError::InvalidBillMark {
                    context: format!("object '{}' action '{}'", object.id, act.id),
                    kind: act.bill_uses[0].clone(),
                    reason: "an action that runs a recipe charges through the recipe's steps",
                });
            }
            interactions.push(CompiledInteraction {
                bill_uses,
                media: act.media,
                recipe: act
                    .recipe
                    .as_ref()
                    .map(|recipe| crate::pack::RecipeBinding {
                        recipe: recipe.id.clone(),
                        selected_step: recipe.selected_step,
                        steps: Vec::new(),
                    }),
                book_reading: act.book_reading,
                seat_use: act.seat_use,
                completion_sound,
                id: act.id.clone(),
                advertises,
                duration_ticks: act.duration_ticks,
                slots: act.slots,
                label,
                tags,
                satisfaction,
                visual,
                sound_action,
                shared_activity: act.shared_activity.clone(),
                activity: compile_activity(
                    act.activity.as_deref(),
                    format!("'{}' interaction '{}'", object.id, act.id),
                )?,
            });
        }

        // Roles resolve into the shared vocabulary, minted on first
        // appearance. Blank and repeated entries reject: a blank role
        // is unmatchable by any chain, and a repeat is an author
        // saying one thing twice - both silent-nothing shapes ([D9]).
        let mut worn_roles = Vec::with_capacity(object.roles.len());
        for role in &object.roles {
            if role.trim().is_empty() {
                return Err(ContentError::EmptyObjectRole {
                    object: object.id.clone(),
                });
            }
            let index = match roles.iter().position(|r| r == role) {
                Some(index) => index as u32,
                None => {
                    roles.push(role.clone());
                    (roles.len() - 1) as u32
                }
            };
            if worn_roles.contains(&index) {
                return Err(ContentError::DuplicateObjectRole {
                    object: object.id.clone(),
                    role: role.clone(),
                });
            }
            worn_roles.push(index);
        }
        worn_roles.sort_unstable();

        let base_facing = match object.base_facing.as_deref() {
            None => Facing::SouthEast,
            Some(value) => crate::schema::FACINGS
                .contains(&value)
                .then(|| Facing::from_suffix(value).unwrap())
                .ok_or_else(|| ContentError::UnknownFacing {
                    object: object.id.clone(),
                    facing: value.to_string(),
                })?,
        };
        if base_facing != Facing::SouthEast {
            for name in
                std::iter::once(object.sprite.as_str()).chain(object.foreground_sprite.as_deref())
            {
                if !name.ends_with(base_facing.suffix()) {
                    return Err(ContentError::FacingSpriteMissing {
                        object: object.id.clone(),
                        facing: base_facing.suffix().to_string(),
                        sprite: format!("{name}{}", base_facing.suffix()),
                    });
                }
            }
        }
        if object.price == Some(0) {
            return Err(ContentError::ZeroPrice {
                object: object.id.clone(),
            });
        }
        check_number(
            object.seat_comfort_per_tick,
            &format!("seat Comfort on {}", object.id),
        )?;
        let definition = CompiledObject {
            bill_daily: compile_bill_marks(
                &object.bill_daily,
                &bills.daily,
                "daily",
                &format!("object '{}'", object.id),
            )?,
            indoor_only: object.indoor_only,
            cooking_front: object.cooking_front,
            shelf_capacity: object.shelf_capacity,
            shelf_access: compile_shelf_access(object)?,
            metadata: object.metadata.clone(),
            seats: compile_seats(object)?,
            sleep_places: object.sleep_place.clone(),
            seat_comfort_per_tick: object.seat_comfort_per_tick,
            default_interaction: default_interaction(object, &interactions)?,
            id: object.id.clone(),
            name: object.name.clone(),
            presentation: object.presentation.clone(),
            price: object.price,
            sprite: sprite as u32,
            interactions,
            footprint: object.footprint,
            roles: worn_roles,
            action_sockets,
            foreground_sprite,
            base_facing,
            facing_sprites: resolve_facing_sprites(&object.sprite, base_facing, &sprite_index),
            facing_foreground_sprites: object
                .foreground_sprite
                .as_deref()
                .map_or(FacingSprites::NONE, |name| {
                    resolve_facing_sprites(name, base_facing, &sprite_index)
                }),
        };
        check_direction_sockets(&definition)?;
        compiled.push(definition);
    }

    // The authored sprite names ride beside the compiled objects only
    // for the length of this call: facing resolution needs the NAME to
    // suffix, and the compiled object deliberately holds the index.
    let sprite_names: Vec<String> = objects.object.iter().map(|o| o.sprite.clone()).collect();
    let foreground_sprite_names: Vec<Option<String>> = objects
        .object
        .iter()
        .map(|object| object.foreground_sprite.clone())
        .collect();
    let (lot, portals, coverings) = compile_lot(
        lot,
        &compiled,
        &sprite_names,
        &foreground_sprite_names,
        &sprite_index,
    )?;
    let (tuning, circadian, sleep_tag, affinity) = compile_tuning(tuning)?;
    let illness = compile_illness(&illness_def, day_ticks)?;
    for object in &compiled {
        check_sleep_places(object, &sleep_tag)?;
        check_single_user_actions(object, &sleep_tag)?;
    }

    // **An interaction the floor is longer than does not do what it says.**
    //
    // Checked here rather than beside the other per-interaction rules above
    // because it is the only rule that needs two files at once: the duration
    // is content and both `min_interaction_ticks` and `duration_variance` are
    // tuning, so neither file is wrong on its own.
    //
    // The failure it prevents is quiet in three ways at once, which is what
    // earns it a build error under [D9]. An interaction below the line runs
    // for exactly the floor **every single time**, so `duration_variance` is
    // silently inert for it; and because `tick_interactions` refills at
    // `delta / duration_ticks` per tick, running for `floor` ticks instead of
    // `duration_ticks` delivers `floor / duration_ticks` times the advertised
    // amount. Nothing errors, nothing logs, and the object simply is not the
    // thing its content describes.
    //
    // All three were true of shipped content and none was noticed by a test.
    // The sink declared 8 ticks and 22 hygiene, ran for 12 ticks on 6 of 6
    // measured interactions, and delivered 33 - recorded as [C1] in
    // docs/alpha-feel-notes.md, found by a 12 000-tick trace rather than by
    // the suite. `cargo run -p terri-sim --example trace` is that trace, kept
    // in the repo this time.
    //
    // `div_ceil` because the boundary belongs to the safe side: the condition
    // is `duration * (1 - variance) >= floor`, and integer ticks mean the
    // smallest duration satisfying it is the ceiling of the quotient.
    let variance = tuning.duration_variance;
    let floor = tuning.min_interaction_ticks;
    for object in &compiled {
        for act in &object.interactions {
            if (act.duration_ticks as f32) * (1.0 - variance) < floor as f32 {
                // Safe: `duration_variance` is validated to [0, 1) above, so
                // the denominator is in (0, 1] and the scaled floor cannot
                // overflow a u32 for any floor a build accepts.
                let minimum = ((floor as f32) / (1.0 - variance)).ceil() as u32;
                return Err(ContentError::ClippedDuration {
                    object: object.id.clone(),
                    interaction: act.id.clone(),
                    duration_ticks: act.duration_ticks,
                    minimum,
                    floor,
                    variance,
                });
            }
        }
    }

    // Personalities before the household, because a household member
    // resolves an archetype by name and the typo should be reported
    // against whichever file actually contains it.
    let personalities = compile_personalities(personalities, &compiled)?;

    // Social BEFORE the household since M2e, and the order is
    // load-bearing: a hobby resolves against the union of every tag any
    // interaction carries, and the social vocabulary carries tags too -
    // "socialising" is a hobby precisely because Chat is tagged with it.
    // Social itself compiles after tuning, because the clipped-duration
    // rule needs the floor and the variance, and social interactions are
    // subject to it for exactly the reasons the object loop's copy
    // documents. Traits sit between for the same dependency shape: they
    // key on the tag universe (so after social) and the household
    // resolves them by id (so before it).
    let social = compile_social(social, &tuning)?;
    // Chains BEFORE traits and the household, because their step tags
    // join the activity-tag universe both resolve against - a cooking
    // capability keys on the hob step now that the stove's standalone
    // interaction is retired. After the lot (the coverage rule needs
    // the placements) and after tuning (steps obey the clipped rule).
    let (chains, item_kinds) = compile_chains(chains, &compiled, &roles, &lot, &tuning, &bills)?;
    finalize_recipe_bindings(&mut compiled, &chains, &roles, &tuning)?;
    // One tag universe for every definition that keys on an activity, so a
    // trait and a skill cannot disagree about what exists.
    let known_tags = activity_tags(&compiled, &social, &chains);
    check_illness_activity_tags(&illness, &known_tags)?;
    let traits = compile_traits(traits, &known_tags, affinity)?;
    // [SK-content]: skills key on the same tags as traits, and nothing
    // resolves against them at compile time.
    let skills = compile_skills(skills, &known_tags)?;
    check_skill_ladders(&skills, tuning.skill_level_cost, tuning.skill_level_growth)?;
    // [OA-kinds]: affinity kinds list objects by id and name a trait tag
    // from the same universe as traits and skills.
    let affinities = compile_affinities(&affinity_kind_defs, &compiled, &known_tags)?;
    // Careers after tuning for the day-clock cross-check, before the
    // household which resolves them by id - the traits pattern again.
    let (careers, career_paths) = compile_careers(careers, &tuning, &traits, &skills)?;
    let household = compile_household(
        household,
        &personalities,
        &compiled,
        &social,
        &traits,
        &careers,
        &chains,
        &lot,
    )?;

    // Voice last, and it depends on nothing: a clip is a recording with a
    // length, and no other compiled thing resolves against it. The link to
    // `social` runs the other way and at runtime, where the draw reads both.
    let voice_clips = compile_voice(voice, voice_clip_ticks)?;
    check_voice_floor(&voice_clips, &tuning)?;
    let colourways = compile_colourways(&colourway_defs)?;
    check_bill_kinds_used(&bills, &compiled, &chains)?;

    Ok(ContentPack {
        books: Vec::new(),
        topics: Vec::new(),
        company_mood,
        hobby_mood,
        illness,
        reading,
        career_paths,
        decay_per_tick: decay,
        objects: compiled,
        sim_sprite,
        lot,
        tuning,
        personalities,
        household,
        social,
        traits,
        careers,
        roles,
        item_kinds,
        chains,
        circadian,
        sleep_tag,
        voice_clips,
        portals,
        colourways,
        coverings,
        skills,
        affinities,
        bills,
        need_mood,
    })
}

/// Resolves usage kind ids to indices into `kinds`, ascending ([WB-usage]):
/// an id the table does not define, an empty id and a repeated id are
/// refused with the owner named.
fn compile_bill_marks(
    marks: &[String],
    kinds: &[crate::pack::BillKind],
    table: &'static str,
    context: &str,
) -> Result<Vec<u16>, ContentError> {
    let mut indices = Vec::with_capacity(marks.len());
    for mark in marks {
        let Some(index) = kinds.iter().position(|kind| kind.id == *mark) else {
            return Err(ContentError::InvalidBillMark {
                context: context.to_string(),
                kind: mark.clone(),
                reason: if table == "uses" {
                    "bill_uses names a kind [bills.uses] does not define"
                } else {
                    "bill_daily names a kind [bills.daily] does not define"
                },
            });
        };
        let index = u16::try_from(index).map_err(|_| ContentError::InvalidBillMark {
            context: context.to_string(),
            kind: mark.clone(),
            reason: "more usage kinds than the compiled index can address",
        })?;
        if indices.contains(&index) {
            return Err(ContentError::InvalidBillMark {
                context: context.to_string(),
                kind: mark.clone(),
                reason: "a usage kind is named twice",
            });
        }
        indices.push(index);
    }
    indices.sort_unstable();
    Ok(indices)
}

/// Refuses a usage kind no action, chain step or object carries
/// ([WB-usage]): a defined charge nothing can incur is a typo waiting to
/// be noticed in a bill that never moves.
fn check_bill_kinds_used(
    bills: &crate::pack::BillsTuning,
    objects: &[CompiledObject],
    chains: &[crate::pack::CompiledChain],
) -> Result<(), ContentError> {
    for (index, kind) in bills.uses.iter().enumerate() {
        let index = index as u16;
        let used = objects
            .iter()
            .flat_map(|object| &object.interactions)
            .any(|action| action.bill_uses.contains(&index))
            || chains
                .iter()
                .flat_map(|chain| &chain.steps)
                .any(|step| step.bill_uses.contains(&index));
        if !used {
            return Err(ContentError::UnusedBillKind {
                kind: kind.id.clone(),
            });
        }
    }
    for (index, kind) in bills.daily.iter().enumerate() {
        let index = index as u16;
        if !objects
            .iter()
            .any(|object| object.bill_daily.contains(&index))
        {
            return Err(ContentError::UnusedBillKind {
                kind: kind.id.clone(),
            });
        }
    }
    Ok(())
}

/// The largest hue turn a colourway may ask for, in degrees either way.
const COLOURWAY_HUE_LIMIT: f32 = 180.0;
/// The largest factor a colourway may scale the art's colours by.
const COLOURWAY_STRENGTH_MAX: f32 = 2.0;
/// The largest lightness shift a colourway may ask for, either way.
const COLOURWAY_LIGHTNESS_LIMIT: f32 = 0.25;

/// The name of the first of a colour shift's numbers outside its range
/// ([RC-content]), or `None` when all three are in range. `contains` is false
/// for NaN, so a missing number is refused too.
fn shift_out_of_range(hue: f32, strength: f32, lightness: f32) -> Option<&'static str> {
    [
        ("hue", hue, -COLOURWAY_HUE_LIMIT, COLOURWAY_HUE_LIMIT),
        ("strength", strength, 0.0, COLOURWAY_STRENGTH_MAX),
        (
            "lightness",
            lightness,
            -COLOURWAY_LIGHTNESS_LIMIT,
            COLOURWAY_LIGHTNESS_LIMIT,
        ),
    ]
    .into_iter()
    .find(|&(_, value, low, high)| !(low..=high).contains(&value))
    .map(|(field, ..)| field)
}

/// [SEA-year] and [SEA-yard] in `docs/specs/2026-10-17-seasons.md`: a
/// season lasts at least one day, the first season is one of the four, and
/// each season's yard look is a color shift in a lot look's ranges. A
/// zero-day season would divide by zero the first time anything asked the
/// season, and a first season past Winter would name none.
fn check_season_tuning(tuning: &TuningFile) -> Result<(), ContentError> {
    if tuning.days_per_season == 0 {
        return Err(ContentError::ZeroDaysPerSeason);
    }
    if tuning.first_season >= terri_core::clock::SEASON_COUNT {
        return Err(ContentError::FirstSeasonOutOfRange {
            value: tuning.first_season,
        });
    }
    for (season, &[hue, strength, lightness]) in
        SEASON_KEYS.into_iter().zip(&tuning.season_yard_looks)
    {
        if let Some(field) = shift_out_of_range(hue, strength, lightness) {
            return Err(ContentError::SeasonLookOutOfRange { season, field });
        }
    }
    Ok(())
}

/// A lot tile's look - [OS-yard], [OS-street]: the art as drawn when
/// omitted, else a colour shift checked against a colourway's ranges.
fn compile_look(
    look: &str,
    def: Option<&crate::schema::LookDef>,
) -> Result<[f32; 3], ContentError> {
    let Some(def) = def else {
        return Ok([0.0, 1.0, 0.0]);
    };
    if let Some(field) = shift_out_of_range(def.hue, def.strength, def.lightness) {
        return Err(ContentError::LookOutOfRange {
            look: look.to_string(),
            field: field.to_string(),
        });
    }
    Ok([def.hue, def.strength, def.lightness])
}

/// Validates the floor coverings declared in `content/lot.toml` -
/// [FL-content] in `docs/specs/2026-09-22-floors.md`. Each needs a name the
/// Floors tool can show, names do not repeat, and each shift is a number the
/// shader is built for, exactly as a yard's or a colourway's is. The order is
/// the covering ids, counted from 1, so a list grows by appending.
fn compile_coverings(
    defs: &[crate::schema::CoveringDef],
) -> Result<Vec<CompiledCovering>, ContentError> {
    let mut coverings = Vec::with_capacity(defs.len());
    let mut names = BTreeSet::new();
    for def in defs {
        let name = def.name.trim();
        if name.is_empty() {
            return Err(ContentError::EmptyCoveringName);
        }
        if !names.insert(name.to_string()) {
            return Err(ContentError::DuplicateCoveringName {
                name: name.to_string(),
            });
        }
        if let Some(field) = shift_out_of_range(def.hue, def.strength, def.lightness) {
            return Err(ContentError::LookOutOfRange {
                look: format!("covering {name}"),
                field: field.to_string(),
            });
        }
        coverings.push(CompiledCovering {
            name: name.to_string(),
            look: [def.hue, def.strength, def.lightness],
        });
    }
    Ok(coverings)
}

/// Validates the colourways declared in `content/objects.toml` - [RC-content]
/// and [RC-shift] in `docs/specs/2026-09-22-colourways.md`. The first must be
/// the art as drawn; ids are unique and, like names, not empty; each shift
/// is a number within the range the shader is built for.
fn compile_colourways(defs: &[ColourwayDef]) -> Result<Vec<CompiledColourway>, ContentError> {
    let mut seen = BTreeSet::new();
    for (index, def) in defs.iter().enumerate() {
        let colourway = || def.id.clone();
        if def.id.is_empty() || def.name.is_empty() {
            return Err(ContentError::EmptyColourwayText {
                colourway: colourway(),
            });
        }
        if !seen.insert(def.id.as_str()) {
            return Err(ContentError::DuplicateColourway {
                colourway: colourway(),
            });
        }
        if let Some(field) = shift_out_of_range(def.hue, def.strength, def.lightness) {
            return Err(ContentError::ColourwayOutOfRange {
                colourway: colourway(),
                field: field.to_string(),
            });
        }
        if index == 0 && (def.hue != 0.0 || def.strength != 1.0 || def.lightness != 0.0) {
            return Err(ContentError::FirstColourwayNotAsDrawn {
                colourway: colourway(),
            });
        }
    }
    Ok(defs
        .iter()
        .map(|def| CompiledColourway {
            id: def.id.clone(),
            name: def.name.clone(),
            hue: def.hue,
            strength: def.strength,
            lightness: def.lightness,
        })
        .collect())
}

/// Validates `content/voice.toml` against the lengths the build script read
/// out of the WAV files.
///
/// A pack with fewer than two clips is LEGAL and means no voice. Every test
/// fixture is in that state, and so was the game before the recordings
/// existed; conversations then take an ordinary sampled duration. Rejecting
/// it would force an audio library on every fixture that merely wants two
/// sims to talk.
///
/// One clip is treated the same as none rather than as a set of one. A
/// conversation plays two DIFFERENT clips, so a single clip cannot make a
/// pair, and silently playing it twice would be a different feature nobody
/// asked for.
fn compile_voice(
    voice: VoiceFile,
    clip_ticks: Vec<u32>,
) -> Result<Vec<CompiledVoiceClip>, ContentError> {
    if clip_ticks.len() != voice.clip.len() {
        return Err(ContentError::VoiceClipTickMismatch {
            clips: voice.clip.len(),
            ticks: clip_ticks.len(),
        });
    }

    let mut seen: Vec<&str> = Vec::with_capacity(voice.clip.len());
    let mut compiled = Vec::with_capacity(voice.clip.len());

    for (def, ticks) in voice.clip.iter().zip(clip_ticks) {
        if def.id.trim().is_empty() {
            return Err(ContentError::BlankVoiceClipId);
        }
        if seen.contains(&def.id.as_str()) {
            return Err(ContentError::DuplicateVoiceClip {
                clip: def.id.clone(),
            });
        }
        // A zero-length clip would make a conversation that is over before
        // it starts, and at worst a pair that lasts no ticks at all - which
        // the interaction floor exists to prevent for every other action.
        if ticks == 0 {
            return Err(ContentError::EmptyVoiceClip {
                clip: def.id.clone(),
            });
        }
        seen.push(&def.id);
        compiled.push(CompiledVoiceClip {
            id: def.id.clone(),
            duration_ticks: ticks,
        });
    }

    Ok(compiled)
}

/// Rejects a voice library whose shortest possible conversation would fall
/// below the interaction floor.
///
/// **The floor lost its grip on chat when the clips took over the duration.**
/// `sample_duration` is what applies `min_interaction_ticks`, and a voiced
/// conversation does not go through it: its length is the sum of two clips.
/// Without this, two one-tick recordings compile happily and produce a
/// two-tick conversation that delivers two sixty-sevenths of what it
/// advertises - verbatim the silent lie `ClippedDuration` exists to make
/// unauthorable, arriving through the one door that rule never covered.
///
/// The shortest POSSIBLE pair is the two shortest clips, because the draw is
/// uniform over distinct pairs and will eventually make that one.
fn check_voice_floor(clips: &[CompiledVoiceClip], tuning: &Tuning) -> Result<(), ContentError> {
    if clips.len() < 2 {
        return Ok(());
    }
    let mut shortest: Vec<u32> = clips.iter().map(|clip| clip.duration_ticks).collect();
    shortest.sort_unstable();
    let pair = shortest[0] + shortest[1];
    if pair < tuning.min_interaction_ticks {
        return Err(ContentError::VoicePairBelowFloor {
            ticks: pair,
            floor: tuning.min_interaction_ticks,
        });
    }
    Ok(())
}

/// Validates `content/chains.toml` - [K1]'s multi-step sequences.
///
/// Returns the compiled chains and the item-kind vocabulary their
/// steps mint. Two rules do the heavy lifting. The HANDS rule walks
/// each chain tracking what the sim would be carrying, so a step that
/// yields into a full hand, transforms or consumes the wrong thing,
/// or ends the chain still carrying has no representation. The
/// COVERAGE rule requires every step's role to be worn by an object
/// PLACED on the shipped lot - "build mode cannot author a lot where
/// eating is impossible" ([M-3]), enforced from day one. Placement
/// implies reachability: [F5] rule 3 already rejected any placed
/// object nothing can walk up to.
fn compile_chains(
    chains: ChainsFile,
    objects: &[CompiledObject],
    roles: &[String],
    lot: &CompiledLot,
    tuning: &Tuning,
    bills: &crate::pack::BillsTuning,
) -> Result<(Vec<crate::pack::CompiledChain>, Vec<String>), ContentError> {
    let mut seen = BTreeSet::new();
    let mut item_kinds: Vec<String> = Vec::new();
    let mut compiled = Vec::with_capacity(chains.chain.len());

    for def in &chains.chain {
        if !seen.insert(def.id.clone()) {
            return Err(ContentError::DuplicateChain { id: def.id.clone() });
        }
        if def.label.trim().is_empty() {
            return Err(ContentError::EmptyChainLabel { id: def.id.clone() });
        }
        let Some(advertiser) = objects.iter().position(|o| o.id == def.advertised_by) else {
            return Err(ContentError::UnknownChainAdvertiser {
                chain: def.id.clone(),
                object: def.advertised_by.clone(),
            });
        };
        if def.step.is_empty() {
            return Err(ContentError::EmptyChain { id: def.id.clone() });
        }

        let mut advertises = Vec::with_capacity(def.advertises.len());
        for (need_name, delta) in &def.advertises {
            let Some(id) = NeedId::from_name(need_name) else {
                return Err(ContentError::UnknownChainNeed {
                    chain: def.id.clone(),
                    need: need_name.clone(),
                });
            };
            check_finite(
                *delta,
                &format!("advert '{}' on chain '{}'", need_name, def.id),
            )?;
            advertises.push((id.index() as u8, *delta));
        }
        advertises.sort_unstable_by_key(|(i, _)| *i);

        check_finite(
            def.satisfaction,
            &format!("satisfaction on chain '{}'", def.id),
        )?;
        if def.satisfaction < 0.0 {
            return Err(ContentError::NegativeValue {
                context: format!("satisfaction on chain '{}'", def.id),
            });
        }

        // The hands rule's ledger: what the sim is carrying entering
        // each step, by kind name.
        let mut carrying: Option<String> = None;
        let mut steps = Vec::with_capacity(def.step.len());
        for (index, step) in def.step.iter().enumerate() {
            if step.label.trim().is_empty() {
                return Err(ContentError::EmptyChainStepLabel {
                    chain: def.id.clone(),
                    step: index,
                });
            }
            if step.duration_ticks == 0 {
                return Err(ContentError::ZeroChainStepDuration {
                    chain: def.id.clone(),
                    step: index,
                });
            }
            // The same clipped-duration rule interactions obey, and
            // for the same three-silent-failures reason - under its own
            // variant, because "object 'cook_dinner'" would send the
            // author hunting objects.toml for a chain.
            let variance = tuning.duration_variance;
            let floor = tuning.min_interaction_ticks;
            if (step.duration_ticks as f32) * (1.0 - variance) < floor as f32 {
                let minimum = ((floor as f32) / (1.0 - variance)).ceil() as u32;
                return Err(ContentError::ClippedChainStepDuration {
                    chain: def.id.clone(),
                    step: index,
                    duration_ticks: step.duration_ticks,
                    minimum,
                    floor,
                    variance,
                });
            }
            for tag in &step.tags {
                if tag.trim().is_empty() {
                    return Err(ContentError::EmptyChainStepTag {
                        chain: def.id.clone(),
                        step: index,
                    });
                }
            }
            let visual = compile_visual(
                step.visual.as_ref(),
                VisualOwner::ChainStep {
                    chain: &def.id,
                    step: index,
                },
                &[],
            )?;
            let sound_action = compile_sound_action(
                step.sound_action.as_deref(),
                SoundOwner::ChainStep {
                    chain: &def.id,
                    step: index,
                },
            )?;

            // The role, resolved against the vocabulary the objects
            // minted, then against the LOT: a role nobody wears is a
            // typo, a role nobody PLACED is a kitchen with no stove.
            let Some(role) = roles.iter().position(|r| r == &step.role) else {
                return Err(ContentError::UnknownChainRole {
                    chain: def.id.clone(),
                    step: index,
                    role: step.role.clone(),
                });
            };
            let role = role as u32;
            let placed = lot
                .placements
                .iter()
                .any(|placement| objects[placement.object.0 as usize].roles.contains(&role));
            if !placed {
                return Err(ContentError::UnstationedChainRole {
                    chain: def.id.clone(),
                    step: index,
                    role: step.role.clone(),
                });
            }

            // The hands rule. Kinds are MINTED by yields/transforms.to
            // (first appearance); from/consumes must name what is
            // actually in hand, which subsumes "unknown kind". Blank
            // names reject first - a blank would mint an empty
            // vocabulary entry and make every later hands error
            // unreadable.
            let blank = [
                step.yields.as_deref(),
                step.transforms.as_ref().map(|t| t.from.as_str()),
                step.transforms.as_ref().map(|t| t.to.as_str()),
                step.consumes.as_deref(),
            ]
            .iter()
            .any(|name| name.is_some_and(|n| n.trim().is_empty()));
            if blank {
                return Err(ContentError::EmptyChainItemKind {
                    chain: def.id.clone(),
                    step: index,
                });
            }
            let mut yields = None;
            let mut transforms = None;
            let mut consumes = None;
            let too_many = [
                step.yields.is_some(),
                step.transforms.is_some(),
                step.consumes.is_some(),
            ]
            .iter()
            .filter(|set| **set)
            .count()
                > 1;
            if too_many {
                return Err(ContentError::ChainHandsMismatch {
                    chain: def.id.clone(),
                    step: index,
                    detail: "a step does at most one thing to the hands".to_string(),
                });
            }
            if let Some(kind) = &step.yields {
                if let Some(held) = &carrying {
                    return Err(ContentError::ChainHandsMismatch {
                        chain: def.id.clone(),
                        step: index,
                        detail: format!("yields '{kind}' while already carrying '{held}'"),
                    });
                }
                yields = Some(mint_kind(&mut item_kinds, kind));
                carrying = Some(kind.clone());
            } else if let Some(change) = &step.transforms {
                if carrying.as_deref() != Some(change.from.as_str()) {
                    return Err(ContentError::ChainHandsMismatch {
                        chain: def.id.clone(),
                        step: index,
                        detail: format!(
                            "transforms '{}' while carrying {}",
                            change.from,
                            carrying.as_deref().unwrap_or("nothing")
                        ),
                    });
                }
                transforms = Some((
                    mint_kind(&mut item_kinds, &change.from),
                    mint_kind(&mut item_kinds, &change.to),
                ));
                carrying = Some(change.to.clone());
            } else if let Some(kind) = &step.consumes {
                if carrying.as_deref() != Some(kind.as_str()) {
                    return Err(ContentError::ChainHandsMismatch {
                        chain: def.id.clone(),
                        step: index,
                        detail: format!(
                            "consumes '{}' while carrying {}",
                            kind,
                            carrying.as_deref().unwrap_or("nothing")
                        ),
                    });
                }
                consumes = Some(mint_kind(&mut item_kinds, kind));
                carrying = None;
            }

            steps.push(crate::pack::CompiledChainStep {
                bill_uses: compile_bill_marks(
                    &step.bill_uses,
                    &bills.uses,
                    "uses",
                    &format!("chain '{}' step {index}", def.id),
                )?,
                role,
                label: step.label.clone(),
                duration_ticks: step.duration_ticks,
                tags: step.tags.clone(),
                yields,
                transforms,
                consumes,
                visual,
                sound_action,
                activity: compile_activity(
                    step.activity.as_deref(),
                    format!("chain '{}' step {index}", def.id),
                )?,
            });
        }
        if let Some(held) = carrying {
            return Err(ContentError::ChainEndsCarrying {
                chain: def.id.clone(),
                item: held,
            });
        }

        compiled.push(crate::pack::CompiledChain {
            id: def.id.clone(),
            label: def.label.clone(),
            advertised_by: ObjectDefId(advertiser as u32),
            advertises,
            satisfaction: def.satisfaction,
            steps,
        });
    }
    Ok((compiled, item_kinds))
}

/// The item-kind vocabulary's one writer: an existing kind's index, or
/// a fresh one minted at the tail so earlier indices never move.
fn mint_kind(item_kinds: &mut Vec<String>, name: &str) -> u32 {
    match item_kinds.iter().position(|k| k == name) {
        Some(index) => index as u32,
        None => {
            item_kinds.push(name.to_string());
            (item_kinds.len() - 1) as u32
        }
    }
}

/// Issue 309 ([WL-tuning]): the lateness allowance must be shorter than every
/// shift of every job, so a critical need can never keep a worker home for
/// the whole shift. A limit of 0 passes, since every shift has at least one
/// tick.
fn check_lateness_inside_shift(tuning: &Tuning, shift_ticks: u32) -> Result<(), ContentError> {
    if tuning.work_lateness_limit_ticks >= shift_ticks {
        return Err(ContentError::CareerTuningOutOfRange {
            key: "work_lateness_limit_ticks",
        });
    }
    Ok(())
}

/// Validates `content/careers.toml` - [E4]'s rabbit holes, now on paths
/// with titled levels (`docs/specs/2026-10-17-careers.md`, rule 1).
///
/// The one cross-file rule is the day clock: a shift that starts past
/// the day never begins, and one as long as the day (or longer) sends
/// the sim back out the moment it returns - both silent versions of
/// "the career is the whole life", which is satire the SIMULATION
/// should not commit by accident. A path's traits and skill resolve
/// against the compiled traits and skills, so a job cannot expect
/// something nobody can have. Pay climbs the levels: a level pays at
/// least the one below it and tops out higher, so a promotion always has
/// a raise to give.
fn compile_careers(
    careers: CareersFile,
    tuning: &Tuning,
    traits: &[crate::pack::CompiledTrait],
    skills: &[crate::pack::CompiledSkill],
) -> Result<
    (
        Vec<crate::pack::CompiledCareer>,
        Vec<crate::pack::CompiledCareerPath>,
    ),
    ContentError,
> {
    let mut seen = BTreeSet::new();
    let mut compiled = Vec::new();
    let mut paths = Vec::with_capacity(careers.career.len());
    for (path_index, def) in careers.career.iter().enumerate() {
        if !seen.insert(def.id.clone()) {
            return Err(ContentError::DuplicateCareer { id: def.id.clone() });
        }
        if def.label.trim().is_empty() {
            return Err(ContentError::EmptyCareerLabel { id: def.id.clone() });
        }
        check_finite(
            def.social_demand,
            &format!("social_demand on career '{}'", def.id),
        )?;
        if !(0.0..=1.0).contains(&def.social_demand) {
            return Err(ContentError::CareerSocialDemandOutOfRange { id: def.id.clone() });
        }
        let skill_tag = match &def.skill {
            None => None,
            Some(tag) => {
                if !skills.iter().any(|skill| &skill.tag == tag) {
                    return Err(ContentError::UnknownCareerSkill {
                        id: def.id.clone(),
                        skill: tag.clone(),
                    });
                }
                Some(tag.clone())
            }
        };
        let mut trait_fit = Vec::with_capacity(def.traits.len());
        for (trait_id, weight) in &def.traits {
            let Some(index) = traits.iter().position(|t| &t.id == trait_id) else {
                return Err(ContentError::UnknownCareerTrait {
                    id: def.id.clone(),
                    trait_id: trait_id.clone(),
                });
            };
            check_finite(
                *weight,
                &format!("fit of trait '{trait_id}' on career '{}'", def.id),
            )?;
            if !(-1.0..=1.0).contains(weight) {
                return Err(ContentError::CareerFitOutOfRange {
                    id: def.id.clone(),
                    trait_id: trait_id.clone(),
                });
            }
            trait_fit.push((index as u32, *weight));
        }
        trait_fit.sort_by_key(|(index, _)| *index);
        if def.level.is_empty() {
            return Err(ContentError::CareerPathWithoutLevels { id: def.id.clone() });
        }
        let standard_kind = compile_shift_kind(&def.id, &def.standard_shift)?;
        let path_shifts = compile_path_shifts(def, tuning)?;
        let mut levels = Vec::with_capacity(def.level.len());
        let mut previous: Option<(u32, u32)> = None;
        for (level_index, level) in def.level.iter().enumerate() {
            if !seen.insert(level.id.clone()) {
                return Err(ContentError::DuplicateCareer {
                    id: level.id.clone(),
                });
            }
            if level.title.trim().is_empty() {
                return Err(ContentError::EmptyCareerLabel {
                    id: level.id.clone(),
                });
            }
            if level.shift_ticks == 0 {
                return Err(ContentError::ZeroShift {
                    id: level.id.clone(),
                });
            }
            if level.shift_start >= tuning.day_ticks {
                return Err(ContentError::ShiftStartsPastTheDay {
                    id: level.id.clone(),
                    shift_start: level.shift_start,
                    day_ticks: tuning.day_ticks,
                });
            }
            if level.shift_ticks >= tuning.day_ticks {
                return Err(ContentError::ShiftLongerThanTheDay {
                    id: level.id.clone(),
                    shift_ticks: level.shift_ticks,
                    day_ticks: tuning.day_ticks,
                });
            }
            check_lateness_inside_shift(tuning, level.shift_ticks)?;
            check_finite(
                level.energy_cost,
                &format!("energy_cost on career '{}'", level.id),
            )?;
            if !(0.0..=terri_core::NEED_MAX).contains(&level.energy_cost) {
                return Err(ContentError::CareerEnergyCostOutOfRange {
                    id: level.id.clone(),
                    value: level.energy_cost,
                });
            }
            check_finite(
                level.satisfaction,
                &format!("satisfaction on career '{}'", level.id),
            )?;
            if level.satisfaction < 0.0 {
                return Err(ContentError::NegativeCareerSatisfaction {
                    id: level.id.clone(),
                    value: level.satisfaction,
                });
            }
            if level.pay_max < level.pay {
                return Err(ContentError::CareerPayRangeInverted {
                    id: level.id.clone(),
                });
            }
            if let Some((pay, pay_max)) = previous {
                if level.pay < pay || level.pay_max <= pay_max {
                    return Err(ContentError::CareerPayBelowThePrevious {
                        id: level.id.clone(),
                    });
                }
            }
            if !(1..=52).contains(&level.advance_weeks) {
                return Err(ContentError::CareerAdvanceWeeksOutOfRange {
                    id: level.id.clone(),
                });
            }
            let working_days = compile_working_days(&level.id, &level.working_days)?;
            let (standard_weight, shifts) =
                compile_level_shifts(&level.id, level.shift_weights.as_ref(), &path_shifts)?;
            levels.push(compiled.len() as u32);
            compiled.push(crate::pack::CompiledCareer {
                id: level.id.clone(),
                label: level.title.clone(),
                shift_start: level.shift_start,
                shift_ticks: level.shift_ticks,
                pay: level.pay,
                energy_cost: level.energy_cost,
                satisfaction: level.satisfaction,
                working_days,
                path: path_index as u32,
                level: level_index as u32,
                pay_max: level.pay_max,
                advance_weeks: level.advance_weeks,
                social_demand: def.social_demand,
                skill_tag: skill_tag.clone(),
                trait_fit: trait_fit.clone(),
                standard_kind,
                standard_weight,
                shifts,
            });
            previous = Some((level.pay, level.pay_max));
        }
        paths.push(crate::pack::CompiledCareerPath {
            id: def.id.clone(),
            label: def.label.clone(),
            levels,
        });
    }
    Ok((compiled, paths))
}

/// The largest weight a level may give one shift ([WS-model] in
/// `docs/specs/2026-10-18-shifts-and-careers.md`).
const MAX_SHIFT_WEIGHT: u32 = 1000;

/// A shift kind's number from its name in [`crate::schema::SHIFT_KIND_NAMES`].
fn compile_shift_kind(id: &str, kind: &str) -> Result<u8, ContentError> {
    crate::schema::SHIFT_KIND_NAMES
        .iter()
        .position(|name| *name == kind)
        .map(|index| index as u8)
        .ok_or_else(|| ContentError::UnknownShiftKind {
            id: id.to_string(),
            kind: kind.to_string(),
        })
}

/// A path's other shifts, validated as a level's own shift is, in authored
/// order with weight 0; each level sets its own weights. A shift's errors
/// name it as `path.shift`.
fn compile_path_shifts(
    def: &crate::schema::CareerDef,
    tuning: &Tuning,
) -> Result<Vec<crate::pack::CompiledShift>, ContentError> {
    let mut seen = BTreeSet::new();
    let mut shifts = Vec::with_capacity(def.shift.len());
    for shift in &def.shift {
        if shift.id == crate::schema::STANDARD_SHIFT_ID {
            return Err(ContentError::ReservedCareerShift { id: def.id.clone() });
        }
        if !seen.insert(shift.id.as_str()) {
            return Err(ContentError::DuplicateCareerShift {
                id: def.id.clone(),
                shift: shift.id.clone(),
            });
        }
        let name = format!("{}.{}", def.id, shift.id);
        let kind = compile_shift_kind(&name, &shift.kind)?;
        if shift.shift_ticks == 0 {
            return Err(ContentError::ZeroShift { id: name });
        }
        if shift.shift_start >= tuning.day_ticks {
            return Err(ContentError::ShiftStartsPastTheDay {
                id: name,
                shift_start: shift.shift_start,
                day_ticks: tuning.day_ticks,
            });
        }
        if shift.shift_ticks >= tuning.day_ticks {
            return Err(ContentError::ShiftLongerThanTheDay {
                id: name,
                shift_ticks: shift.shift_ticks,
                day_ticks: tuning.day_ticks,
            });
        }
        check_lateness_inside_shift(tuning, shift.shift_ticks)?;
        let working_days = compile_working_days(&name, &shift.working_days)?;
        shifts.push(crate::pack::CompiledShift {
            id: shift.id.clone(),
            kind,
            shift_start: shift.shift_start,
            shift_ticks: shift.shift_ticks,
            working_days,
            weight: 0,
        });
    }
    Ok(shifts)
}

/// One level's standard weight and the path shifts it names, in the
/// path's order with this level's weights. An absent table is
/// `{ standard = 1 }`; a table without `standard` gives the standard shift
/// weight 0.
fn compile_level_shifts(
    level: &str,
    weights: Option<&BTreeMap<String, u32>>,
    path_shifts: &[crate::pack::CompiledShift],
) -> Result<(u32, Vec<crate::pack::CompiledShift>), ContentError> {
    let Some(weights) = weights else {
        return Ok((1, Vec::new()));
    };
    for (shift, weight) in weights {
        if shift != crate::schema::STANDARD_SHIFT_ID
            && !path_shifts.iter().any(|known| &known.id == shift)
        {
            return Err(ContentError::UnknownShiftWeight {
                id: level.to_string(),
                shift: shift.clone(),
            });
        }
        if *weight > MAX_SHIFT_WEIGHT {
            return Err(ContentError::ShiftWeightOutOfRange {
                id: level.to_string(),
                shift: shift.clone(),
            });
        }
    }
    if weights.values().all(|weight| *weight == 0) {
        return Err(ContentError::NoShiftOffered {
            id: level.to_string(),
        });
    }
    let standard = weights
        .get(crate::schema::STANDARD_SHIFT_ID)
        .copied()
        .unwrap_or(0);
    let shifts = path_shifts
        .iter()
        .filter_map(|shift| {
            weights
                .get(&shift.id)
                .map(|weight| crate::pack::CompiledShift {
                    weight: *weight,
                    ..shift.clone()
                })
        })
        .collect();
    Ok((standard, shifts))
}

/// Compiles a career's `working_days` names into the Monday-first mask
/// `CompiledCareer::works_on` reads - [CAL-careers]. Names match
/// [`WEEKDAY_NAMES`] exactly, so `Tue` is refused. The list must name at
/// least one day and no day twice; a repeat is refused rather than merged
/// because it is almost always a typo for a missing day.
fn compile_working_days(id: &str, working_days: &[String]) -> Result<u8, ContentError> {
    if working_days.is_empty() {
        return Err(ContentError::EmptyWorkingDays { id: id.to_string() });
    }
    let mut mask = 0u8;
    for day in working_days {
        let Some(weekday) = WEEKDAY_NAMES.iter().position(|name| name == day) else {
            return Err(ContentError::UnknownWorkingDay {
                id: id.to_string(),
                day: day.clone(),
            });
        };
        let bit = 1u8 << weekday;
        if mask & bit != 0 {
            return Err(ContentError::RepeatedWorkingDay {
                id: id.to_string(),
                day: day.clone(),
            });
        }
        mask |= bit;
    }
    Ok(mask)
}

/// Validates `content/traits.toml` - [E3]'s three mechanisms, one file.
///
/// The per-kind field rules are the strictest thing here, and they cut
/// BOTH ways: a kind's own numbers are required (a capability with no
/// learning rate is a question the simulation would answer with a
/// default nobody chose), and another kind's numbers are REJECTED (a
/// `score_multiplier` on a condition is a statement the simulation
/// silently ignores - the [D9] shape, caught at build time).
/// The lines that choose a disposition trait's verb - [TL-affinity] in
/// `docs/specs/2026-09-21-trait-library-and-traits-panel.md`.
#[derive(Debug, Clone, Copy)]
struct AffinityBands {
    loves_from: f32,
    hates_to: f32,
}

/// Reads and checks the verb lines from `tuning.toml`. Love must sit above
/// 1 and hate below it, so no multiplier earns two verbs.
fn affinity_bands(tuning: &TuningFile) -> Result<AffinityBands, ContentError> {
    check_finite(
        tuning.affinity_loves_from,
        "affinity_loves_from in tuning.toml",
    )?;
    check_finite(tuning.affinity_hates_to, "affinity_hates_to in tuning.toml")?;
    if tuning.affinity_loves_from <= 1.0 {
        return Err(ContentError::AffinityBandOutOfRange {
            field: "affinity_loves_from",
            value: tuning.affinity_loves_from,
        });
    }
    if !(0.0..1.0).contains(&tuning.affinity_hates_to) {
        return Err(ContentError::AffinityBandOutOfRange {
            field: "affinity_hates_to",
            value: tuning.affinity_hates_to,
        });
    }
    Ok(AffinityBands {
        loves_from: tuning.affinity_loves_from,
        hates_to: tuning.affinity_hates_to,
    })
}

/// The verb a disposition's description opens with, from its multiplier -
/// [TL-affinity]. `None` for exactly 1, which changes nothing.
fn affinity_verb(multiplier: f32, bands: AffinityBands) -> Option<&'static str> {
    if multiplier >= bands.loves_from {
        Some("Loves")
    } else if multiplier > 1.0 {
        Some("Likes")
    } else if multiplier <= bands.hates_to {
        Some("Hates")
    } else if multiplier < 1.0 {
        Some("Dislikes")
    } else {
        None
    }
}

/// Every activity tag the pack carries: object interactions, social
/// interactions and chain steps. Traits and skills both resolve their tag
/// against this set.
fn activity_tags(
    objects: &[CompiledObject],
    social: &[CompiledInteraction],
    chains: &[crate::pack::CompiledChain],
) -> BTreeSet<String> {
    objects
        .iter()
        .flat_map(|object| &object.interactions)
        .chain(social)
        .flat_map(|act| &act.tags)
        .chain(chains.iter().flat_map(|c| &c.steps).flat_map(|s| &s.tags))
        .cloned()
        .collect()
}

fn compile_traits(
    traits: TraitsFile,
    known_tags: &BTreeSet<String>,
    affinity: AffinityBands,
) -> Result<Vec<crate::pack::CompiledTrait>, ContentError> {
    use crate::pack::{CompiledTrait, CompiledTraitKind};

    let mut seen = BTreeSet::new();
    let mut compiled = Vec::with_capacity(traits.trait_def.len());
    for def in &traits.trait_def {
        if !seen.insert(def.id.clone()) {
            return Err(ContentError::DuplicateTrait { id: def.id.clone() });
        }
        if def.label.trim().is_empty() {
            return Err(ContentError::EmptyTraitLabel { id: def.id.clone() });
        }
        if def.description.trim().is_empty() {
            return Err(ContentError::EmptyTraitDescription { id: def.id.clone() });
        }
        check_finite(
            def.starting_satisfaction_offset,
            &format!("starting_satisfaction_offset on trait '{}'", def.id),
        )?;
        if !(-9.0..=9.0).contains(&def.starting_satisfaction_offset) {
            return Err(ContentError::TraitFieldOutOfRange {
                id: def.id.clone(),
                field: "starting_satisfaction_offset".to_string(),
                value: def.starting_satisfaction_offset,
            });
        }
        if !known_tags.contains(&def.tag) {
            return Err(ContentError::TraitAboutNothing {
                id: def.id.clone(),
                tag: def.tag.clone(),
            });
        }

        // One closure per rule so every error names the trait and the
        // field, which is where the author's cursor needs to land.
        let unit = |value: Option<f32>, field: &str| -> Result<f32, ContentError> {
            let value = value.ok_or_else(|| ContentError::MissingTraitField {
                id: def.id.clone(),
                kind: def.kind.clone(),
                field: field.to_string(),
            })?;
            check_finite(value, &format!("{field} on trait '{}'", def.id))?;
            if !(0.0..=1.0).contains(&value) {
                return Err(ContentError::TraitFieldOutOfRange {
                    id: def.id.clone(),
                    field: field.to_string(),
                    value,
                });
            }
            Ok(value)
        };
        let forbid = |value: Option<f32>, field: &str| -> Result<(), ContentError> {
            if value.is_some() {
                return Err(ContentError::TraitFieldForWrongKind {
                    id: def.id.clone(),
                    kind: def.kind.clone(),
                    field: field.to_string(),
                });
            }
            Ok(())
        };

        let kind = match def.kind.as_str() {
            "disposition" => {
                let multiplier =
                    def.score_multiplier
                        .ok_or_else(|| ContentError::MissingTraitField {
                            id: def.id.clone(),
                            kind: def.kind.clone(),
                            field: "score_multiplier".to_string(),
                        })?;
                check_finite(
                    multiplier,
                    &format!("score_multiplier on trait '{}'", def.id),
                )?;
                // Zero is legal and IS the fear ([S4]); negative would
                // turn a benefit into a cost behind nobody's decision,
                // the same rule relationship_delta_scale carries.
                if multiplier < 0.0 {
                    return Err(ContentError::TraitFieldOutOfRange {
                        id: def.id.clone(),
                        field: "score_multiplier".to_string(),
                        value: multiplier,
                    });
                }
                forbid(def.start_level, "start_level")?;
                forbid(def.fail_delta_scale, "fail_delta_scale")?;
                forbid(def.accrual_scale, "accrual_scale")?;
                forbid(def.manage_per_completion, "manage_per_completion")?;
                forbid(def.start_severity, "start_severity")?;
                // [TL-affinity]: the sentence the Traits panel prints opens
                // with the verb the number earns, so the words cannot say
                // more or less than the choice tables do.
                let Some(verb) = affinity_verb(multiplier, affinity) else {
                    return Err(ContentError::DispositionChangesNothing { id: def.id.clone() });
                };
                if !def.description.starts_with(&format!("{verb} ")) {
                    return Err(ContentError::TraitVerbDisagrees {
                        id: def.id.clone(),
                        verb,
                        multiplier,
                    });
                }
                CompiledTraitKind::Disposition {
                    score_multiplier: multiplier,
                }
            }
            "capability" => {
                let start_level = unit(def.start_level, "start_level")?;
                let fail_delta_scale = unit(def.fail_delta_scale, "fail_delta_scale")?;
                forbid(def.score_multiplier, "score_multiplier")?;
                forbid(def.accrual_scale, "accrual_scale")?;
                forbid(def.manage_per_completion, "manage_per_completion")?;
                forbid(def.start_severity, "start_severity")?;
                CompiledTraitKind::Capability {
                    start_level,
                    fail_delta_scale,
                }
            }
            "condition" => {
                let accrual_scale = unit(def.accrual_scale, "accrual_scale")?;
                let manage_per_completion =
                    unit(def.manage_per_completion, "manage_per_completion")?;
                let start_severity = unit(def.start_severity, "start_severity")?;
                forbid(def.score_multiplier, "score_multiplier")?;
                forbid(def.start_level, "start_level")?;
                forbid(def.fail_delta_scale, "fail_delta_scale")?;
                CompiledTraitKind::Condition {
                    accrual_scale,
                    manage_per_completion,
                    start_severity,
                }
            }
            other => {
                return Err(ContentError::UnknownTraitKind {
                    id: def.id.clone(),
                    kind: other.to_string(),
                })
            }
        };

        compiled.push(CompiledTrait {
            id: def.id.clone(),
            starting_satisfaction_offset: def.starting_satisfaction_offset,
            label: def.label.clone(),
            tag: def.tag.clone(),
            kind,
            description: def.description.clone(),
        });
    }

    Ok(compiled)
}

/// The most rungs a skill's ladder may have - [SK-model].
const SKILL_LEVELS_MAX: u8 = 100;

/// Validates `content/skills.toml` - [SK-content] in
/// `docs/specs/2026-10-05-skills.md`. Each skill has a unique id, a label
/// and a description, a tag some activity carries, a ladder of 1 to 100
/// levels, and a finite practice step in `(0, 1]`. No two skills share a
/// tag, because the fumble roll reads the one skill with a capability's tag
/// ([SK-capability]). File order is kept, because the Overview sheet lists
/// skills in it.
pub fn compile_skills(
    file: SkillsFile,
    known_tags: &BTreeSet<String>,
) -> Result<Vec<CompiledSkill>, ContentError> {
    let mut seen = BTreeSet::new();
    // Tag to the id of the first skill that claimed it.
    let mut tags: BTreeMap<String, String> = BTreeMap::new();
    let mut compiled = Vec::with_capacity(file.skill.len());
    for def in file.skill {
        if !seen.insert(def.id.clone()) {
            return Err(ContentError::DuplicateSkill(def.id));
        }
        for (field, text) in [("label", &def.label), ("description", &def.description)] {
            if text.trim().is_empty() {
                return Err(ContentError::EmptySkillText { id: def.id, field });
            }
        }
        if !known_tags.contains(&def.tag) {
            return Err(ContentError::SkillAboutNothing {
                id: def.id,
                tag: def.tag,
            });
        }
        if let Some(first) = tags.get(&def.tag) {
            return Err(ContentError::SkillTagShared {
                first: first.clone(),
                second: def.id,
                tag: def.tag,
            });
        }
        tags.insert(def.tag.clone(), def.id.clone());
        if !(1..=SKILL_LEVELS_MAX).contains(&def.levels) {
            return Err(ContentError::SkillFieldOutOfRange {
                id: def.id,
                field: "levels",
            });
        }
        // Written as the accepted range so NaN fails it; infinity is above 1.
        if !(def.practice_per_attempt > 0.0 && def.practice_per_attempt <= 1.0) {
            return Err(ContentError::SkillFieldOutOfRange {
                id: def.id,
                field: "practice_per_attempt",
            });
        }
        compiled.push(CompiledSkill {
            id: def.id,
            label: def.label,
            description: def.description,
            tag: def.tag,
            levels: def.levels,
            practice_per_attempt: def.practice_per_attempt,
        });
    }
    Ok(compiled)
}

/// Refuses a skill whose whole ladder costs more practice than an f32 can
/// hold - [SK-model]. Level 1 costs `cost` and each later level costs
/// `growth` times the one before, summed rung by rung in ascending order
/// in f32: the arithmetic `terri_sim::skills::Ladder::cumulative` uses, so
/// the top of every shipped ladder is a finite number in the simulation.
fn check_skill_ladders(
    skills: &[CompiledSkill],
    cost: f32,
    growth: f32,
) -> Result<(), ContentError> {
    for skill in skills {
        let mut total = 0.0f32;
        for rung in 1..=skill.levels {
            total += cost * growth.powi(i32::from(rung) - 1);
        }
        if !total.is_finite() {
            return Err(ContentError::SkillLadderOverflows {
                id: skill.id.clone(),
            });
        }
    }
    Ok(())
}

/// Validates the affinity kinds declared in `content/objects.toml` -
/// [OA-kinds] in `docs/specs/2026-10-06-object-affinities.md`. Each kind has a
/// unique id and a label, a reach of `presence` or `use`, at least one object,
/// and objects no other kind lists; a `use` kind's objects each have an
/// interaction, and a trait tag, when present, is one some activity carries.
/// File order is kept, because every person's values are listed in it; a
/// kind's objects compile to ascending indices into `objects`.
pub fn compile_affinities(
    defs: &[AffinityKindDef],
    objects: &[CompiledObject],
    known_tags: &BTreeSet<String>,
) -> Result<Vec<CompiledAffinityKind>, ContentError> {
    let mut seen = BTreeSet::new();
    // Object index to the id of the first kind that listed it.
    let mut claimed: BTreeMap<u32, String> = BTreeMap::new();
    let mut compiled = Vec::with_capacity(defs.len());
    for def in defs {
        let id = || def.id.clone();
        if !seen.insert(def.id.as_str()) {
            return Err(ContentError::DuplicateAffinityKind(id()));
        }
        for (field, text) in [("id", &def.id), ("label", &def.label)] {
            if text.trim().is_empty() {
                return Err(ContentError::EmptyAffinityText { id: id(), field });
            }
        }
        let reach = match def.reach.as_str() {
            "presence" => AffinityReach::Presence,
            "use" => AffinityReach::Use,
            _ => {
                return Err(ContentError::UnknownAffinityReach {
                    id: id(),
                    reach: def.reach.clone(),
                })
            }
        };
        let mut indices = Vec::with_capacity(def.objects.len());
        for object in &def.objects {
            let Some(index) = objects.iter().position(|o| &o.id == object) else {
                return Err(ContentError::AffinityObjectUnknown {
                    id: id(),
                    object: object.clone(),
                });
            };
            let index = index as u32;
            if let Some(first) = claimed.get(&index) {
                return Err(ContentError::AffinityObjectShared {
                    first: first.clone(),
                    second: id(),
                    object: object.clone(),
                });
            }
            claimed.insert(index, id());
            indices.push(index);
        }
        if indices.is_empty() {
            return Err(ContentError::AffinityObjectEmpty { id: id() });
        }
        if reach == AffinityReach::Use {
            // In authored order, so the first object the author wrote is the
            // one reported.
            if let Some(&index) = indices
                .iter()
                .find(|&&index| objects[index as usize].interactions.is_empty())
            {
                return Err(ContentError::UseAffinityWithoutInteractions {
                    id: id(),
                    object: objects[index as usize].id.clone(),
                });
            }
        }
        if let Some(tag) = &def.trait_tag {
            if !known_tags.contains(tag) {
                return Err(ContentError::AffinityTraitTagAboutNothing {
                    id: id(),
                    tag: tag.clone(),
                });
            }
        }
        indices.sort_unstable();
        compiled.push(CompiledAffinityKind {
            id: id(),
            label: def.label.clone(),
            reach,
            objects: indices,
            trait_tag: def.trait_tag.clone(),
        });
    }
    Ok(compiled)
}

/// Validates `content/social.toml` and compiles the interactions every sim
/// advertises to other sims - [H4]/[H6].
///
/// The checks mirror the per-interaction rules in the object loop of
/// [`compile`], with their own error variants so a mistake is reported
/// against `social.toml` rather than against an object that does not
/// exist; that is the same reason the household has `SpawnOutOfBounds`
/// instead of reusing `PlacementOutOfBounds`. If a rule changes in one
/// place it must change in the other; each side carries this pointer.
///
/// An EMPTY vocabulary is legal here, because a test pack has no social
/// life and forcing one on it would push a talk interaction into every
/// fixture in the workspace. The shipped pack is the one that must let
/// sims talk, and `the_shipped_pack_gives_sims_a_way_to_talk` in
/// `lib.rs` holds that line - the same split as
/// `every_declared_object_is_placed_on_the_lot`.
fn compile_social(
    social: SocialFile,
    tuning: &Tuning,
) -> Result<Vec<CompiledInteraction>, ContentError> {
    let mut seen = BTreeSet::new();
    let mut compiled = Vec::with_capacity(social.interaction.len());

    for act in &social.interaction {
        if act.book_reading
            || act.seat_use != crate::pack::SeatUse::Exclusive
            || act.recipe.is_some()
            || act.media.is_some()
        {
            return Err(ContentError::InvalidHierarchy {
                context: format!("social.{}", act.id),
                reason: "social actions cannot own books or physical seats".into(),
            });
        }
        if !seen.insert(act.id.clone()) {
            return Err(ContentError::DuplicateSocialInteraction { id: act.id.clone() });
        }
        if act.duration_ticks == 0 {
            return Err(ContentError::SocialZeroDuration {
                interaction: act.id.clone(),
            });
        }
        if act.slots == 0 {
            return Err(ContentError::SocialZeroSlots {
                interaction: act.id.clone(),
            });
        }
        // Absent falls back to the id; blank is rejected. The object
        // loop's copy of this rule explains why the two authoring states
        // are different and why only the emptiness TEST trims.
        let label = match &act.label {
            Some(label) if label.trim().is_empty() => {
                return Err(ContentError::SocialEmptyLabel {
                    interaction: act.id.clone(),
                })
            }
            Some(label) => label.clone(),
            None => act.id.clone(),
        };

        let mut advertises = Vec::with_capacity(act.advertises.len());
        for (need_name, delta) in &act.advertises {
            let Some(id) = NeedId::from_name(need_name) else {
                return Err(ContentError::SocialUnknownNeed {
                    interaction: act.id.clone(),
                    need: need_name.clone(),
                });
            };
            check_finite(
                *delta,
                &format!("advert '{}' on social '{}'", need_name, act.id),
            )?;
            advertises.push((id.index() as u8, *delta));
        }
        advertises.sort_unstable_by_key(|(i, _)| *i);

        // The clipped-duration rule, inline rather than in a second pass,
        // because unlike the object loop this function already holds the
        // compiled tuning. Same arithmetic, same div-ceil boundary.
        let variance = tuning.duration_variance;
        let floor = tuning.min_interaction_ticks;
        if (act.duration_ticks as f32) * (1.0 - variance) < floor as f32 {
            let minimum = ((floor as f32) / (1.0 - variance)).ceil() as u32;
            return Err(ContentError::ClippedSocialDuration {
                interaction: act.id.clone(),
                duration_ticks: act.duration_ticks,
                minimum,
                floor,
                variance,
            });
        }

        let (tags, satisfaction, visual) =
            compile_activity_extras(act, "social.toml", InteractionVisualOwner::Social, &[])?;
        if let Some(action) = act.sound_action.as_ref().or(act.completion_sound.as_ref()) {
            return Err(ContentError::SocialSoundAction {
                interaction: act.id.clone(),
                action: action.clone(),
            });
        }
        let activity = compile_activity(
            act.activity.as_deref(),
            format!("social.toml interaction '{}'", act.id),
        )?;
        if let Some(kind) = act.bill_uses.first() {
            return Err(ContentError::InvalidBillMark {
                context: format!("social.toml interaction '{}'", act.id),
                kind: kind.clone(),
                reason: "a conversation uses no water or electricity",
            });
        }
        compiled.push(CompiledInteraction {
            bill_uses: Vec::new(),
            media: None,
            recipe: None,
            book_reading: act.book_reading,
            seat_use: act.seat_use,
            completion_sound: None,
            id: act.id.clone(),
            advertises,
            duration_ticks: act.duration_ticks,
            slots: act.slots,
            label,
            tags,
            satisfaction,
            visual,
            sound_action: None,
            shared_activity: None,
            activity,
        });
    }

    Ok(compiled)
}

/// Validates and copies an interaction's M2e activity fields - the tags
/// hobbies and traits key on, and the completion satisfaction ([E1]/
/// [E2] in the M2e design). One function shared VERBATIM by the object
/// loop and [`compile_social`], because the two loops' mirror comments
/// exist precisely to warn that a rule changed in one and not the other
/// - a shared body is that warning made unnecessary for these fields.
///
/// `owner` is the object id, or `social.toml` for the vocabulary, so an
/// error names the file that actually holds the mistake.
fn compile_activity_extras(
    act: &InteractionDef,
    owner: &str,
    visual_owner: InteractionVisualOwner,
    action_sockets: &[CompiledActionSocket],
) -> Result<(Vec<String>, f32, Option<CompiledVisual>), ContentError> {
    if let Some(group) = &act.shared_activity {
        if group.trim().is_empty()
            || !act.tags.contains(group)
            || matches!(visual_owner, InteractionVisualOwner::Social)
            || act.tags.iter().any(|tag| tag == "bathroom_privacy")
        {
            return Err(ContentError::InvalidSharedActivity {
                owner: owner.to_string(),
                interaction: act.id.clone(),
            });
        }
    }
    for tag in &act.tags {
        if tag.trim().is_empty() {
            return Err(ContentError::EmptyActivityTag {
                owner: owner.to_string(),
                interaction: act.id.clone(),
            });
        }
    }
    check_finite(
        act.satisfaction,
        &format!("satisfaction on '{}' of '{owner}'", act.id),
    )?;
    if act.satisfaction < 0.0 {
        return Err(ContentError::NegativeSatisfaction {
            owner: owner.to_string(),
            interaction: act.id.clone(),
            satisfaction: act.satisfaction,
        });
    }
    let visual_owner = match visual_owner {
        InteractionVisualOwner::Object => VisualOwner::Object {
            object: owner,
            interaction: &act.id,
        },
        InteractionVisualOwner::Social => VisualOwner::Social {
            interaction: &act.id,
        },
    };
    let visual = compile_visual(act.visual.as_ref(), visual_owner, action_sockets)?;
    Ok((act.tags.clone(), act.satisfaction, visual))
}

#[derive(Clone, Copy)]
enum InteractionVisualOwner {
    Object,
    Social,
}

#[derive(Clone, Copy)]
enum SoundOwner<'a> {
    Object {
        object: &'a str,
        interaction: &'a str,
    },
    ChainStep {
        chain: &'a str,
        step: usize,
    },
}

fn compile_activity(
    activity: Option<&str>,
    owner: String,
) -> Result<Option<crate::pack::CompiledActivity>, ContentError> {
    use crate::pack::CompiledActivity as Activity;
    let Some(activity) = activity else {
        return Ok(None);
    };
    let compiled = match activity {
        "eating" => Activity::Eating,
        "sleeping" => Activity::Sleeping,
        "reading" => Activity::Reading,
        "exercising" => Activity::Exercising,
        "watching_fish" => Activity::WatchingFish,
        "sitting" => Activity::Sitting,
        "showering" => Activity::Showering,
        "using_toilet" => Activity::UsingToilet,
        "watching_tv" => Activity::WatchingTv,
        "lounging" => Activity::Lounging,
        "washing_hands" => Activity::WashingHands,
        "washing_dishes" => Activity::WashingDishes,
        "listening_radio" => Activity::ListeningRadio,
        "correspondence" => Activity::Correspondence,
        "bathing" => Activity::Bathing,
        "getting_ingredients" => Activity::GettingIngredients,
        "preparing_food" => Activity::PreparingFood,
        "cooking" => Activity::Cooking,
        unknown => {
            return Err(ContentError::UnknownActivity {
                owner,
                activity: unknown.to_string(),
            })
        }
    };
    Ok(Some(compiled))
}

fn compile_sound_action(
    action: Option<&str>,
    owner: SoundOwner<'_>,
) -> Result<Option<CompiledSoundAction>, ContentError> {
    let Some(action) = action else {
        return Ok(None);
    };
    let compiled = match action {
        "shower_water" => CompiledSoundAction::ShowerWater,
        "stove_cooking" => CompiledSoundAction::StoveCooking,
        "sink_water" => CompiledSoundAction::SinkWater,
        unknown => {
            return Err(match owner {
                SoundOwner::Object {
                    object,
                    interaction,
                } => ContentError::UnknownSoundAction {
                    object: object.to_string(),
                    interaction: interaction.to_string(),
                    action: unknown.to_string(),
                },
                SoundOwner::ChainStep { chain, step } => {
                    ContentError::UnknownChainStepSoundAction {
                        chain: chain.to_string(),
                        step,
                        action: unknown.to_string(),
                    }
                }
            })
        }
    };
    Ok(Some(compiled))
}

fn compile_completion_sound(
    action: Option<&str>,
    object: &str,
    interaction: &str,
) -> Result<Option<crate::pack::CompiledCompletionSound>, ContentError> {
    match action {
        None => Ok(None),
        Some("toilet_flush") => Ok(Some(crate::pack::CompiledCompletionSound::ToiletFlush)),
        Some(action) => Err(ContentError::UnknownCompletionSound {
            object: object.to_string(),
            interaction: interaction.to_string(),
            action: action.to_string(),
        }),
    }
}

/// Check supplied names without requiring a complete action or a model's sockets.
/// Unused authored layers use the same vocabulary checks as resolved actions.
fn finalize_recipe_bindings(
    objects: &mut [CompiledObject],
    chains: &[crate::pack::CompiledChain],
    roles: &[String],
    tuning: &Tuning,
) -> Result<(), ContentError> {
    for object in objects {
        let invalid = |reason: String| ContentError::InvalidHierarchy {
            context: object.id.clone(),
            reason,
        };
        if let Some((x, y)) = object.cooking_front {
            if ![(1, 0), (0, 1), (-1, 0), (0, -1)].contains(&(x, y))
                || object.footprint.width != 1
                || object.footprint.depth != 1
            {
                return Err(invalid(
                    "cooking front must name an adjacent contact on a one-tile station".into(),
                ));
            }
        }
        for action in &mut object.interactions {
            let Some(binding) = &mut action.recipe else {
                continue;
            };
            if action.book_reading
                || action.seat_use != crate::pack::SeatUse::Exclusive
                || action.media.is_some()
            {
                return Err(invalid(format!(
                    "recipe action '{}' has incompatible requirements",
                    action.id
                )));
            }
            let chain = chains
                .iter()
                .find(|c| c.id == binding.recipe)
                .ok_or_else(|| invalid(format!("unknown recipe '{}'", binding.recipe)))?;
            if let Some(step) = chain.steps.get(binding.selected_step as usize) {
                if let Some(reason) = crate::pack::binding_stage_error(
                    &chain.id,
                    binding.selected_step,
                    chain.steps.len(),
                    &roles[step.role as usize],
                ) {
                    return Err(invalid(reason.into()));
                }
            }
            if chain
                .steps
                .get(binding.selected_step as usize)
                .is_none_or(|step| !object.roles.contains(&step.role))
            {
                return Err(invalid(format!(
                    "recipe action '{}' requires its model to provide the selected station role",
                    action.id
                )));
            }
            let total: u64 = chain
                .steps
                .iter()
                .map(|s| u64::from(s.duration_ticks))
                .sum();
            let mut remainders = Vec::new();
            for (index, step) in chain.steps.iter().enumerate() {
                let product = u64::from(action.duration_ticks) * u64::from(step.duration_ticks);
                binding.steps.push((product / total) as u32);
                remainders.push((index, product % total));
                for tag in &step.tags {
                    if !action.tags.contains(tag) {
                        action.tags.push(tag.clone());
                    }
                }
            }
            remainders.sort_by_key(|(index, remainder)| (std::cmp::Reverse(*remainder), *index));
            let allocated: u32 = binding.steps.iter().sum();
            for &(index, _) in remainders
                .iter()
                .take((action.duration_ticks - allocated) as usize)
            {
                binding.steps[index] += 1;
            }
            for &duration in &binding.steps {
                if duration == 0
                    || duration as f32 * (1.0 - tuning.duration_variance)
                        < tuning.min_interaction_ticks as f32
                {
                    return Err(invalid(format!(
                        "recipe action '{}' has a clipped effective step duration",
                        action.id
                    )));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_action_references(
    properties: &crate::hierarchy::ActionProperties,
    owner: &str,
    interaction: &str,
) -> Result<(), ContentError> {
    for adverts in [
        properties.advertises.set.as_ref(),
        properties.advertises.extend.as_ref(),
        properties.advertises.replace.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        for need in adverts.keys() {
            if NeedId::from_name(need).is_none() {
                return Err(ContentError::UnknownNeed {
                    object: owner.to_string(),
                    interaction: interaction.to_string(),
                    need: need.clone(),
                });
            }
        }
    }
    compile_sound_action(
        properties.sound_action.set.as_deref(),
        SoundOwner::Object {
            object: owner,
            interaction,
        },
    )?;
    compile_completion_sound(
        properties.completion_sound.set.as_deref(),
        owner,
        interaction,
    )?;
    compile_activity(properties.activity.set.as_deref(), owner.to_string())?;
    if let Some(visual) = &properties.visual.set {
        let owner = VisualOwner::Object {
            object: owner,
            interaction,
        };
        if let Some(action) = &visual.action {
            compile_visual_action(action, owner)?;
        }
        if let Some(anchor) = &visual.anchor {
            compile_visual_anchor(anchor, owner)?;
        }
        if let Some(facing) = &visual.facing {
            compile_visual_facing(facing, owner)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum VisualOwner<'a> {
    Object {
        object: &'a str,
        interaction: &'a str,
    },
    Social {
        interaction: &'a str,
    },
    ChainStep {
        chain: &'a str,
        step: usize,
    },
}

impl VisualOwner<'_> {
    fn incomplete(self, field: &'static str) -> ContentError {
        match self {
            Self::Object {
                object,
                interaction,
            } => ContentError::IncompleteVisual {
                owner: object.to_string(),
                interaction: interaction.to_string(),
                field,
            },
            Self::Social { interaction } => ContentError::IncompleteVisual {
                owner: "social.toml".to_string(),
                interaction: interaction.to_string(),
                field,
            },
            Self::ChainStep { chain, step } => ContentError::IncompleteChainStepVisual {
                chain: chain.to_string(),
                step,
                field,
            },
        }
    }

    fn unknown_action(self, action: &str) -> ContentError {
        match self {
            Self::Object {
                object,
                interaction,
            } => ContentError::UnknownVisualAction {
                owner: object.to_string(),
                interaction: interaction.to_string(),
                action: action.to_string(),
            },
            Self::Social { interaction } => ContentError::UnknownVisualAction {
                owner: "social.toml".to_string(),
                interaction: interaction.to_string(),
                action: action.to_string(),
            },
            Self::ChainStep { chain, step } => ContentError::UnknownChainStepVisualAction {
                chain: chain.to_string(),
                step,
                action: action.to_string(),
            },
        }
    }

    fn unknown_anchor(self, anchor: &str) -> ContentError {
        match self {
            Self::Object {
                object,
                interaction,
            } => ContentError::UnknownVisualAnchor {
                owner: object.to_string(),
                interaction: interaction.to_string(),
                anchor: anchor.to_string(),
            },
            Self::Social { interaction } => ContentError::UnknownVisualAnchor {
                owner: "social.toml".to_string(),
                interaction: interaction.to_string(),
                anchor: anchor.to_string(),
            },
            Self::ChainStep { chain, step } => ContentError::UnknownChainStepVisualAnchor {
                chain: chain.to_string(),
                step,
                anchor: anchor.to_string(),
            },
        }
    }

    fn unknown_facing(self, facing: &str) -> ContentError {
        match self {
            Self::Object {
                object,
                interaction,
            } => ContentError::UnknownVisualFacing {
                owner: object.to_string(),
                interaction: interaction.to_string(),
                facing: facing.to_string(),
            },
            Self::Social { interaction } => ContentError::UnknownVisualFacing {
                owner: "social.toml".to_string(),
                interaction: interaction.to_string(),
                facing: facing.to_string(),
            },
            Self::ChainStep { chain, step } => ContentError::UnknownChainStepVisualFacing {
                chain: chain.to_string(),
                step,
                facing: facing.to_string(),
            },
        }
    }

    fn invalid_contract(self, action: &str, anchor: &str) -> ContentError {
        let (owner, activity) = match self {
            Self::Object {
                object,
                interaction,
            } => (
                format!("object '{object}'"),
                format!("interaction '{interaction}'"),
            ),
            Self::Social { interaction } => (
                "social.toml".to_string(),
                format!("interaction '{interaction}'"),
            ),
            Self::ChainStep { chain, step } => (format!("chain '{chain}'"), format!("step {step}")),
        };
        ContentError::InvalidVisualContract {
            owner,
            activity,
            action: action.to_string(),
            anchor: anchor.to_string(),
        }
    }
}

fn compile_visual_action(
    action: &str,
    owner: VisualOwner<'_>,
) -> Result<CompiledVisualAction, ContentError> {
    Ok(match action {
        "talk" => CompiledVisualAction::Talk,
        "eat" => CompiledVisualAction::Eat,
        "read" => CompiledVisualAction::Read,
        "exercise" => CompiledVisualAction::Exercise,
        "watch" => CompiledVisualAction::Watch,
        "sit" => CompiledVisualAction::Sit,
        "sleep" => CompiledVisualAction::Sleep,
        "use_toilet" => CompiledVisualAction::UseToilet,
        "bathe" => CompiledVisualAction::Bathe,
        "fetch" => CompiledVisualAction::Fetch,
        "wash" => CompiledVisualAction::Wash,
        "cook" => CompiledVisualAction::Cook,
        "prepare" => CompiledVisualAction::Prepare,
        unknown => return Err(owner.unknown_action(unknown)),
    })
}

fn compile_visual_anchor(
    anchor: &str,
    owner: VisualOwner<'_>,
) -> Result<CompiledVisualAnchor, ContentError> {
    Ok(match anchor {
        "partner" => CompiledVisualAnchor::Partner,
        "object" => CompiledVisualAnchor::Object,
        "station" => CompiledVisualAnchor::Station,
        "object_socket" => CompiledVisualAnchor::ObjectSocket,
        unknown => return Err(owner.unknown_anchor(unknown)),
    })
}

fn compile_visual_facing(
    facing: &str,
    owner: VisualOwner<'_>,
) -> Result<CompiledVisualFacing, ContentError> {
    Ok(match facing {
        "toward_anchor" => CompiledVisualFacing::TowardAnchor,
        "socket" => CompiledVisualFacing::Socket,
        unknown => return Err(owner.unknown_facing(unknown)),
    })
}

/// Validates the authored presentation vocabulary and exact owner matrix once
/// for object interactions, social interactions, and chain steps. The schema
/// keeps strings so errors can name content; the compiled pack carries enums
/// so an unknown or mixed value cannot reach runtime.
fn compile_visual(
    visual: Option<&VisualDef>,
    owner: VisualOwner<'_>,
    action_sockets: &[CompiledActionSocket],
) -> Result<Option<CompiledVisual>, ContentError> {
    let Some(visual) = visual else {
        return Ok(None);
    };

    let action = visual
        .action
        .as_deref()
        .ok_or_else(|| owner.incomplete("action"))?;
    let anchor = visual
        .anchor
        .as_deref()
        .ok_or_else(|| owner.incomplete("anchor"))?;
    let facing = visual
        .facing
        .as_deref()
        .ok_or_else(|| owner.incomplete("facing"))?;
    let action = compile_visual_action(action, owner)?;
    let anchor = compile_visual_anchor(anchor, owner)?;
    let facing = compile_visual_facing(facing, owner)?;

    if matches!(
        action,
        CompiledVisualAction::Read
            | CompiledVisualAction::Exercise
            | CompiledVisualAction::Sit
            | CompiledVisualAction::Sleep
            | CompiledVisualAction::UseToilet
            | CompiledVisualAction::Bathe
    ) && anchor == CompiledVisualAnchor::ObjectSocket
        && visual.socket.is_none()
    {
        return Err(owner.incomplete("socket"));
    }

    let legal = matches!(
        (owner, action, anchor, facing, visual.socket.as_ref()),
        (
            VisualOwner::Social { .. },
            CompiledVisualAction::Talk,
            CompiledVisualAnchor::Partner,
            CompiledVisualFacing::TowardAnchor,
            None
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Eat,
            CompiledVisualAnchor::Object,
            CompiledVisualFacing::TowardAnchor,
            None
        ) | (
            VisualOwner::ChainStep { .. },
            CompiledVisualAction::Eat
                | CompiledVisualAction::Prepare
                | CompiledVisualAction::Cook
                | CompiledVisualAction::Wash
                | CompiledVisualAction::Fetch,
            CompiledVisualAnchor::Station,
            CompiledVisualFacing::TowardAnchor,
            None
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Read | CompiledVisualAction::Sleep | CompiledVisualAction::Wash,
            CompiledVisualAnchor::Object,
            CompiledVisualFacing::TowardAnchor,
            None
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Read,
            CompiledVisualAnchor::ObjectSocket,
            CompiledVisualFacing::Socket,
            Some(_)
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Exercise,
            CompiledVisualAnchor::ObjectSocket,
            CompiledVisualFacing::Socket,
            Some(_)
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Watch,
            CompiledVisualAnchor::Object,
            CompiledVisualFacing::TowardAnchor,
            None
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Sit,
            CompiledVisualAnchor::ObjectSocket,
            CompiledVisualFacing::Socket,
            Some(_)
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Sleep,
            CompiledVisualAnchor::ObjectSocket,
            CompiledVisualFacing::Socket,
            Some(_)
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::UseToilet,
            CompiledVisualAnchor::ObjectSocket,
            CompiledVisualFacing::Socket,
            Some(_)
        ) | (
            VisualOwner::Object { .. },
            CompiledVisualAction::Bathe,
            CompiledVisualAnchor::ObjectSocket,
            CompiledVisualFacing::Socket,
            Some(_)
        )
    );
    if !legal {
        let action = match action {
            CompiledVisualAction::Talk => "talk",
            CompiledVisualAction::Eat => "eat",
            CompiledVisualAction::Read => "read",
            CompiledVisualAction::Exercise => "exercise",
            CompiledVisualAction::Watch => "watch",
            CompiledVisualAction::Sit => "sit",
            CompiledVisualAction::Sleep => "sleep",
            CompiledVisualAction::Wash => "wash",
            CompiledVisualAction::Cook => "cook",
            CompiledVisualAction::Prepare => "prepare",
            CompiledVisualAction::UseToilet => "use_toilet",
            CompiledVisualAction::Bathe => "bathe",
            CompiledVisualAction::Fetch => "fetch",
        };
        let anchor = match anchor {
            CompiledVisualAnchor::Partner => "partner",
            CompiledVisualAnchor::Object => "object",
            CompiledVisualAnchor::Station => "station",
            CompiledVisualAnchor::ObjectSocket => "object_socket",
        };
        return Err(owner.invalid_contract(action, anchor));
    }

    let socket = match visual.socket.as_deref() {
        Some(socket) => Some(
            action_sockets
                .iter()
                .position(|candidate| candidate.id == socket)
                .ok_or_else(|| match owner {
                    VisualOwner::Object {
                        object,
                        interaction,
                    } => ContentError::UnknownVisualSocket {
                        owner: object.to_string(),
                        interaction: interaction.to_string(),
                        socket: socket.to_string(),
                    },
                    _ => owner.invalid_contract(
                        match action {
                            CompiledVisualAction::Talk => "talk",
                            CompiledVisualAction::Eat => "eat",
                            CompiledVisualAction::Read => "read",
                            CompiledVisualAction::Exercise => "exercise",
                            CompiledVisualAction::Watch => "watch",
                            CompiledVisualAction::Sit => "sit",
                            CompiledVisualAction::Sleep => "sleep",
                            CompiledVisualAction::Wash => "wash",
                            CompiledVisualAction::Cook => "cook",
                            CompiledVisualAction::Prepare => "prepare",
                            CompiledVisualAction::UseToilet => "use_toilet",
                            CompiledVisualAction::Bathe => "bathe",
                            CompiledVisualAction::Fetch => "fetch",
                        },
                        "object_socket",
                    ),
                })? as u32,
        ),
        None => None,
    };

    Ok(Some(CompiledVisual {
        action,
        anchor,
        facing,
        socket,
    }))
}

/// Validates `content/personalities.toml` against the compiled objects and
/// densifies the sparse authored maps - [H3].
///
/// Absent map entries become 1.0, so a read site is an index rather than a
/// lookup-with-default each caller could write differently. The floors
/// differ between the two maps on purpose: a DRAIN of 0 is a placid trait
/// (the need never troubles this sim), while a SATISFACTION of 0 makes the
/// need dynamically unsatisfiable for this one sim - [C2] with a face on
/// it, and invisible to the static
/// `every_declared_need_can_be_satisfied_by_some_interaction`.
fn compile_personalities(
    personalities: PersonalitiesFile,
    objects: &[CompiledObject],
) -> Result<Vec<CompiledPersonality>, ContentError> {
    let mut compiled: Vec<CompiledPersonality> = Vec::with_capacity(personalities.archetype.len());

    for archetype in &personalities.archetype {
        if compiled.iter().any(|p| p.id == archetype.id) {
            return Err(ContentError::DuplicateArchetype {
                id: archetype.id.clone(),
            });
        }
        if archetype.description.trim().is_empty() {
            return Err(ContentError::EmptyPersonalityDescription {
                id: archetype.id.clone(),
            });
        }

        check_number(archetype.cleanliness, "personality cleanliness")?;
        if archetype.cleanliness > 1.0 {
            return Err(ContentError::NonFiniteValue {
                context: "cleanliness must be between zero and one".to_string(),
            });
        }
        let mut drain = [1.0f32; NEED_COUNT];
        for (need_name, value) in &archetype.drain {
            let Some(id) = NeedId::from_name(need_name) else {
                return Err(ContentError::UnknownPersonalityNeed {
                    archetype: archetype.id.clone(),
                    map: "drain",
                    need: need_name.clone(),
                });
            };
            check_number(
                *value,
                &format!("archetype '{}' drain for '{need_name}'", archetype.id),
            )?;
            drain[id.index()] = *value;
        }

        let mut satisfaction = [1.0f32; NEED_COUNT];
        for (need_name, value) in &archetype.satisfaction {
            let Some(id) = NeedId::from_name(need_name) else {
                return Err(ContentError::UnknownPersonalityNeed {
                    archetype: archetype.id.clone(),
                    map: "satisfaction",
                    need: need_name.clone(),
                });
            };
            check_finite(
                *value,
                &format!(
                    "archetype '{}' satisfaction for '{need_name}'",
                    archetype.id
                ),
            )?;
            if *value <= 0.0 {
                return Err(ContentError::NonPositiveSatisfaction {
                    archetype: archetype.id.clone(),
                    need: need_name.clone(),
                    value: *value,
                });
            }
            satisfaction[id.index()] = *value;
        }

        let mut dispositions: Vec<(ObjectDefId, u32, f32)> = Vec::new();
        for disposition in &archetype.disposition {
            // Object first, then the interaction ON that object, so a typo
            // is reported as the mistake it is rather than as its
            // consequence - the same ordering the placement checks use.
            let Some(object_index) = objects.iter().position(|o| o.id == disposition.object) else {
                return Err(ContentError::UnknownDispositionObject {
                    archetype: archetype.id.clone(),
                    object: disposition.object.clone(),
                });
            };
            let Some(interaction_index) = objects[object_index]
                .interactions
                .iter()
                .position(|i| i.id == disposition.interaction)
            else {
                return Err(ContentError::UnknownDispositionInteraction {
                    archetype: archetype.id.clone(),
                    object: disposition.object.clone(),
                    interaction: disposition.interaction.clone(),
                });
            };
            // Weight 0 is legal and IS the "fear of couches" the design
            // brief asks for, so `check_number` (non-negative) rather than
            // a strict-positive rule.
            check_number(
                disposition.weight,
                &format!(
                    "archetype '{}' disposition toward '{}.{}'",
                    archetype.id, disposition.object, disposition.interaction
                ),
            )?;
            let key = (ObjectDefId(object_index as u32), interaction_index as u32);
            if dispositions
                .iter()
                .any(|(object, interaction, _)| (*object, *interaction) == key)
            {
                return Err(ContentError::DuplicateDisposition {
                    archetype: archetype.id.clone(),
                    object: disposition.object.clone(),
                    interaction: disposition.interaction.clone(),
                });
            }
            dispositions.push((key.0, key.1, disposition.weight));
        }
        // Sorted because `Personality::disposition` binary-searches the
        // list, and because its iteration order has to be deterministic
        // for anything that ever walks it; authored order is a fact about
        // the TOML, not about the sim.
        dispositions.sort_by_key(|(object, interaction, _)| (object.0, *interaction));

        compiled.push(CompiledPersonality {
            id: archetype.id.clone(),
            drain,
            satisfaction,
            dispositions,
            // Carried through verbatim. Unlike every other number here it
            // needs no range check: any offset is legal because the phase
            // wraps, and "three hours later than everyone" and "twenty-one
            // hours earlier" are the same sim.
            chronotype_offset_ticks: archetype.chronotype_offset_ticks,
            description: archetype.description.clone(),
            cleanliness: archetype.cleanliness,
        });
    }

    Ok(compiled)
}

/// Validates `content/household.toml` against everything else - [H2].
///
/// The geometric rules mirror the placement rules and exist for the same
/// [D9] reason, with one twist that earns the flood fill a second caller:
/// a sim spawned on a WALKABLE tile inside a sealed pocket is not a build
/// error anywhere else, because no OBJECT is unreachable - the sim itself
/// is what cannot get out, and it would starve there with no error from
/// anything.
#[allow(clippy::too_many_arguments)]
fn compile_household(
    household: HouseholdFile,
    personalities: &[CompiledPersonality],
    objects: &[CompiledObject],
    social: &[CompiledInteraction],
    traits: &[crate::pack::CompiledTrait],
    careers: &[crate::pack::CompiledCareer],
    chains: &[crate::pack::CompiledChain],
    lot: &CompiledLot,
) -> Result<Vec<CompiledHouseholdMember>, ContentError> {
    if household.sim.len() > crate::schema::MAX_HOUSEHOLD_SIZE {
        return Err(ContentError::TooManyHouseholdMembers {
            count: household.sim.len(),
            max: crate::schema::MAX_HOUSEHOLD_SIZE,
        });
    }

    // Every tag any activity in the pack carries - object and social
    // interactions plus chain STEPS - which is what a hobby must
    // resolve against ([D9]: a hobby nothing can ever pay has no
    // representation once a pack exists). A set because the question is
    // membership; BTreeSet only for determinism discipline, though
    // nothing here iterates it.
    let known_tags: BTreeSet<&str> = objects
        .iter()
        .flat_map(|object| &object.interactions)
        .chain(social)
        .flat_map(|act| &act.tags)
        .chain(chains.iter().flat_map(|c| &c.steps).flat_map(|s| &s.tags))
        .map(String::as_str)
        .collect();
    // The blocked set the simulation will actually enforce - walls plus
    // footprint tiles - rebuilt the same way `Sim::new_from_lot` builds
    // it. Everything in it is in bounds: `compile_lot` has already
    // rejected anything that is not, which is what makes the additions
    // here unable to overflow.
    let mut blocked: BTreeSet<(u32, u32)> = lot.walls.iter().copied().collect();
    for placement in &lot.placements {
        let object = &objects[placement.object.0 as usize];
        let footprint = object.footprint_at(placement.facing);
        let tile = (placement.x as u32, placement.y as u32);
        for dy in 0..footprint.depth {
            for dx in 0..footprint.width {
                blocked.insert((tile.0 + dx, tile.1 + dy));
            }
        }
    }
    let root = (0..lot.height)
        .flat_map(|y| (0..lot.width).map(move |x| (x, y)))
        .find(|tile| !blocked.contains(tile));
    let reached =
        root.map(|root| flood_fill(lot.width, lot.height, &blocked, &lot.wall_edges, root));

    let mut compiled = Vec::with_capacity(household.sim.len());
    for (index, sim) in household.sim.iter().enumerate() {
        if sim.name.trim().is_empty() {
            return Err(ContentError::EmptySimName { index });
        }
        let Some(personality) = personalities.iter().position(|p| p.id == sim.archetype) else {
            return Err(ContentError::UnknownArchetype {
                sim: sim.name.clone(),
                archetype: sim.archetype.clone(),
            });
        };

        // Finiteness before the bounds comparison, for the reason the
        // placement checks give: every comparison against NaN is false, so
        // a NaN coordinate would sail through the range check and land on
        // tile 0 after the cast.
        check_finite(sim.x, &format!("household spawn x for '{}'", sim.name))?;
        check_finite(sim.y, &format!("household spawn y for '{}'", sim.name))?;
        if sim.x < 0.0 || sim.y < 0.0 || sim.x >= lot.width as f32 || sim.y >= lot.height as f32 {
            return Err(ContentError::SpawnOutOfBounds {
                sim: sim.name.clone(),
                x: sim.x,
                y: sim.y,
                width: lot.width,
                height: lot.height,
            });
        }
        let tile = (sim.x as u32, sim.y as u32);
        if blocked.contains(&tile) {
            return Err(ContentError::SpawnOnBlockedTile {
                sim: sim.name.clone(),
                x: tile.0,
                y: tile.1,
            });
        }
        if let (Some(root), Some(reached)) = (root, reached.as_ref()) {
            let index = (tile.1 as usize) * (lot.width as usize) + tile.0 as usize;
            if !reached[index] {
                return Err(ContentError::SpawnUnreachable {
                    sim: sim.name.clone(),
                    x: tile.0,
                    y: tile.1,
                    root_x: root.0,
                    root_y: root.1,
                });
            }
        }

        // Absent needs start FULL, not at zero: the interesting authoring
        // statement is "Terri arrives hungry", and a default of zero would
        // spawn every under-specified sim in simultaneous crisis.
        let mut needs = [NEED_MAX; NEED_COUNT];
        for (need_name, value) in &sim.needs {
            let Some(id) = NeedId::from_name(need_name) else {
                return Err(ContentError::UnknownStartingNeed {
                    sim: sim.name.clone(),
                    need: need_name.clone(),
                });
            };
            check_finite(
                *value,
                &format!("household starting '{need_name}' for '{}'", sim.name),
            )?;
            if !(NEED_MIN..=NEED_MAX).contains(value) {
                return Err(ContentError::StartingNeedOutOfRange {
                    sim: sim.name.clone(),
                    need: need_name.clone(),
                    value: *value,
                });
            }
            needs[id.index()] = *value;
        }

        for hobby in &sim.hobbies {
            if !known_tags.contains(hobby.as_str()) {
                return Err(ContentError::UnknownHobby {
                    sim: sim.name.clone(),
                    hobby: hobby.clone(),
                });
            }
        }

        // Traits resolve to indices, the standing rule for every id
        // space; a worn trait nobody declared has no representation.
        // Neither has one worn twice: `Traits` keys its state by index
        // with a binary search, so a duplicate entry would leave one
        // copy stale behind every `set_state` - the review finding this
        // check answers. Rejected here so the component's sorted-unique
        // invariant is a fact about any pack that exists ([D9]).
        let mut worn = Vec::with_capacity(sim.traits.len());
        for trait_id in &sim.traits {
            let Some(index) = traits.iter().position(|t| &t.id == trait_id) else {
                return Err(ContentError::UnknownSimTrait {
                    sim: sim.name.clone(),
                    trait_id: trait_id.clone(),
                });
            };
            if worn.contains(&(index as u32)) {
                return Err(ContentError::DuplicateWornTrait {
                    sim: sim.name.clone(),
                    trait_id: trait_id.clone(),
                });
            }
            worn.push(index as u32);
        }

        // The career resolves by id like a trait, or stays None for
        // the unemployed.
        let career = match &sim.career {
            None => None,
            Some(id) => match careers.iter().position(|c| &c.id == id) {
                Some(index) => Some(index as u32),
                None => {
                    return Err(ContentError::UnknownSimCareer {
                        sim: sim.name.clone(),
                        career: id.clone(),
                    })
                }
            },
        };
        // A worker needs somewhere to leave from. Checked here rather
        // than in the lot's own validation because it is a property of
        // the PAIR: a doorless lot is fine until somebody living on it
        // holds a job.
        if career.is_some() && lot.front_door.is_none() {
            return Err(ContentError::CareerWithoutFrontDoor {
                sim: sim.name.clone(),
            });
        }

        compiled.push(CompiledHouseholdMember {
            name: sim.name.clone(),
            personality: personality as u32,
            x: sim.x,
            y: sim.y,
            needs,
            hobbies: sim.hobbies.clone(),
            traits: worn,
            career,
        });
    }

    Ok(compiled)
}

/// Checks the overdoing knobs for `compile_tuning`.
///
/// [OD-content] in `docs/specs/2026-10-06-overdoing-it.md`: the five
/// overdoing knobs, each written as its accepted range so NaN fails it too.
/// The refusal names the knob whose rule broke; for a relation between two
/// knobs that is the one the rule constrains, so a threshold at the maximum
/// names `overdoing_threshold`.
fn check_overdoing_tuning(tuning: &TuningFile) -> Result<(), ContentError> {
    let max = tuning.habituation_max;
    let threshold = tuning.overdoing_threshold;
    let rules = [
        ("habituation_max", max.is_finite() && max > 1.0),
        (
            "overdoing_threshold",
            threshold.is_finite() && threshold >= 1.0 && threshold < max,
        ),
        (
            "overdoing_penalty",
            tuning.overdoing_penalty.is_finite() && tuning.overdoing_penalty >= 0.0,
        ),
        (
            "sick_threshold",
            tuning.sick_threshold.is_finite()
                && tuning.sick_threshold > threshold
                && tuning.sick_threshold <= max,
        ),
        (
            "sick_penalty",
            tuning.sick_penalty.is_finite() && tuning.sick_penalty >= 0.0,
        ),
    ];
    match rules.into_iter().find(|(_, holds)| !holds) {
        Some((key, _)) => Err(ContentError::InvalidOverdoingTuning { key }),
        None => Ok(()),
    }
}

/// Checks the affinity knobs for `compile_tuning`.
///
/// [OA-values], [OA-presence] and [OA-use] in
/// `docs/specs/2026-10-06-object-affinities.md`: each rule is written as the
/// accepted range so NaN fails it too. `affinity_presence_extra_cap` has no
/// rule; any count of further objects, including none, is legal.
fn check_affinity_tuning(tuning: &TuningFile) -> Result<(), ContentError> {
    let finite_and_not_negative = |value: f32| value.is_finite() && value >= 0.0;
    let rules = [
        (
            "affinity_from_trait",
            tuning.affinity_from_trait > 0.0 && tuning.affinity_from_trait <= 1.0,
        ),
        (
            "affinity_presence_threshold",
            tuning.affinity_presence_threshold >= 0.0 && tuning.affinity_presence_threshold < 1.0,
        ),
        (
            "affinity_presence_points",
            finite_and_not_negative(tuning.affinity_presence_points),
        ),
        (
            "affinity_presence_extra_points",
            finite_and_not_negative(tuning.affinity_presence_extra_points),
        ),
        (
            "affinity_use_points",
            finite_and_not_negative(tuning.affinity_use_points),
        ),
        (
            "affinity_use_feeling_per_hour",
            finite_and_not_negative(tuning.affinity_use_feeling_per_hour),
        ),
        (
            "affinity_band_likes",
            tuning.affinity_band_likes > 0.0 && tuning.affinity_band_likes < 1.0,
        ),
        (
            "affinity_band_loves",
            tuning.affinity_band_loves > tuning.affinity_band_likes
                && tuning.affinity_band_loves <= 1.0,
        ),
        (
            "affinity_from_mild_trait",
            tuning.affinity_from_mild_trait > 0.0
                && tuning.affinity_from_mild_trait < tuning.affinity_from_trait,
        ),
        // Issue 344: the fade rate divides, so it is finite and above 0.
        // Written as the accepted range so NaN fails it too. Any rate is
        // safe to save: a fade never lasts past
        // `LONGEST_PRESENCE_FADE_TICKS`, whatever the rate.
        (
            "affinity_presence_fade_points_per_hour",
            tuning.affinity_presence_fade_points_per_hour > 0.0
                && tuning.affinity_presence_fade_points_per_hour.is_finite(),
        ),
    ];
    match rules.into_iter().find(|(_, holds)| !holds) {
        Some((key, _)) => Err(ContentError::AffinityTuningOutOfRange { key }),
        None => Ok(()),
    }
}

/// Validates the system knobs from `content/tuning.toml`.
///
/// Presence is serde's job - `TuningFile` defaults nothing, so a missing
/// knob is a parse error naming the field before this is reached. What
/// is left is the meaning: a value can be present, well-typed, and still
/// describe a simulation that divides by zero or contradicts itself.
///
/// Every rule here exists because breaking it fails **quietly**, which
/// is what [D9] converts into a build failure. A zero temperature makes
/// every selection weight `NaN`, and `NaN` loses every comparison, so a
/// sim would simply stop choosing anything with no panic and no log.
/// Validates the tuning knobs, and the circadian table beside them.
///
/// Returns both because the circadian rhythm is validated AGAINST tuning,
/// since every control point has to fall inside `day_ticks`, but is stored
/// beside it on the pack rather than within it: `Tuning` is `Copy` and a
/// circadian rhythm owns a `String` and a `Vec`.
/// The compiled knobs, the circadian table, the sleep tag, and the traits'
/// verb lines ([TL-affinity]), which the compiler reads and the pack never
/// holds.
type CompiledTuning = (Tuning, Option<Circadian>, String, AffinityBands);

/// The largest cent amount a bills charge may be, which keeps every month's
/// arithmetic far inside `i64` ([WB-tuning]).
const BILL_CENTS_MAX: i64 = 1_000_000;
/// The longest label a usage kind may carry, in characters, so the Bills
/// panel's lines fit ([WB-tuning]).
const BILL_LABEL_MAX_CHARS: usize = 32;

/// Validates and compiles the `[illness]` table ([IL-save] item 10 in
/// `docs/specs/2026-11-28-illness.md`). Each course's rise and fall are at
/// least one minute and fit inside its shortest length, so severity never
/// divides by zero and the two phases never overlap. Illness slice 2's
/// effect values are range checked here; their activity tags are checked
/// against the compiled actions by [`check_illness_activity_tags`].
fn compile_illness(
    def: &crate::schema::IllnessTuningDef,
    day_ticks: u32,
) -> Result<crate::pack::IllnessTable, ContentError> {
    use crate::pack::{IllnessClass, IllnessKind, IllnessTable, MAX_ILLNESS_DAYS};
    let invalid = || ContentError::InvalidIllnessTuning;
    if def.roll_minute >= day_ticks || !(0.0..=1.0).contains(&def.sick_day_score_share) {
        return Err(invalid());
    }
    let mut labels = std::collections::BTreeSet::new();
    let mut mood_labels = std::collections::BTreeSet::new();
    let mut kinds = Vec::with_capacity(def.kinds.len());
    for (at, kind) in def.kinds.iter().enumerate() {
        if at > 0 && def.kinds[at - 1].code >= kind.code {
            return Err(invalid());
        }
        let label = kind.label.trim();
        let mood_label = kind.mood_label.trim();
        if label.is_empty()
            || mood_label.is_empty()
            || !labels.insert(label)
            || !mood_labels.insert(mood_label)
        {
            return Err(invalid());
        }
        let class = match kind.class.as_str() {
            "common" => IllnessClass::Common,
            _ => return Err(invalid()),
        };
        if kind.min_days == 0 || kind.min_days > kind.max_days || kind.max_days > MAX_ILLNESS_DAYS {
            return Err(invalid());
        }
        let permille = |share: f32| {
            (share.is_finite() && share > 0.0 && share <= 1.0)
                .then(|| (f64::from(share) * 1000.0).round() as u16)
                .filter(|value| *value >= 1)
        };
        let (Some(rise_permille), Some(fall_permille)) =
            (permille(kind.rise_share), permille(kind.fall_share))
        else {
            return Err(invalid());
        };
        let shortest = u64::from(kind.min_days) * u64::from(day_ticks);
        if rise_permille + fall_permille > 1000
            || shortest * u64::from(rise_permille.min(fall_permille)) < 1000
        {
            return Err(invalid());
        }
        let chance_ok = (0.0..=1.0).contains(&kind.daily_chance)
            && kind.shift_multiplier.is_finite()
            && kind.shift_multiplier >= 1.0
            && kind.daily_chance * kind.shift_multiplier <= 1.0;
        let amount_ok = |value: f32| value.is_finite() && value >= 0.0;
        if !chance_ok
            || !amount_ok(kind.mood_penalty)
            || !amount_ok(kind.concern_strength)
            || !amount_ok(kind.satisfaction_loss_per_day)
        {
            return Err(invalid());
        }
        // Illness slice 2. Written as accepted ranges so NaN fails them.
        let mut need_decay = [1.0; terri_core::NEED_COUNT];
        for (name, value) in &kind.need_decay {
            let need = terri_core::NeedId::from_name(name).ok_or_else(invalid)?;
            if !(1.0..=3.0).contains(value) {
                return Err(invalid());
            }
            need_decay[need.index()] = *value;
        }
        let multipliers_ok = kind
            .activity_multipliers
            .iter()
            .all(|(tag, value)| !tag.trim().is_empty() && (0.0..=1.0).contains(value));
        // A NaN severity fails the comparison, so it is refused too.
        let severity_ok = kind.stay_home_severity > 0.0 && kind.stay_home_severity <= 1.0;
        if !(1.0..=2.0).contains(&kind.sleep_length)
            || kind.extra_walk_ticks > 8
            || !multipliers_ok
            || !severity_ok
        {
            return Err(invalid());
        }
        kinds.push(IllnessKind {
            code: kind.code,
            label: label.to_owned(),
            mood_label: mood_label.to_owned(),
            class,
            min_days: kind.min_days,
            max_days: kind.max_days,
            rise_permille,
            fall_permille,
            daily_chance: kind.daily_chance,
            shift_multiplier: kind.shift_multiplier,
            mood_penalty: kind.mood_penalty,
            concern_strength: kind.concern_strength,
            concern_build_days: kind.concern_build_days,
            satisfaction_loss_per_day: kind.satisfaction_loss_per_day,
            need_decay,
            sleep_length: kind.sleep_length,
            extra_walk_ticks: kind.extra_walk_ticks,
            // A `BTreeMap` iterates in key order, so the list is sorted.
            activity_multipliers: kind
                .activity_multipliers
                .iter()
                .map(|(tag, value)| (tag.clone(), *value))
                .collect(),
            stay_home_severity: kind.stay_home_severity,
            admin_give: kind.admin_give,
        });
    }
    // The admin panel's Give the flu button starts exactly one kind. The
    // historical table has no kinds and so none to give.
    let given = kinds.iter().filter(|kind| kind.admin_give).count();
    if !kinds.is_empty() && given != 1 {
        return Err(invalid());
    }
    Ok(IllnessTable {
        roll_minute: def.roll_minute,
        kinds,
        sick_day_score_share: def.sick_day_score_share,
    })
}

/// Illness slice 2: every tag an illness kind puts housemates off must be
/// carried by a compiled action or chain step, so a misspelled tag fails
/// compilation instead of quietly doing nothing.
fn check_illness_activity_tags(
    illness: &crate::pack::IllnessTable,
    known_tags: &BTreeSet<String>,
) -> Result<(), ContentError> {
    let unknown = illness
        .kinds
        .iter()
        .flat_map(|kind| &kind.activity_multipliers)
        .any(|(tag, _)| !known_tags.contains(tag));
    if unknown {
        return Err(ContentError::InvalidIllnessTuning);
    }
    Ok(())
}

/// Compiles `[bills]` ([WB-tuning] in
/// `docs/specs/2026-10-18-wages-and-bills.md`): every range checked, and
/// the two kind tables flattened into lists in id order, which the
/// compiled actions, steps and objects index.
fn compile_bills(
    bills: &crate::schema::BillsTuningDef,
) -> Result<crate::pack::BillsTuning, ContentError> {
    let percent = |value: u32| value <= 100;
    let cents = |value: i64| (0..=BILL_CENTS_MAX).contains(&value);
    let rules = [
        ("days_per_month", (1..=365).contains(&bills.days_per_month)),
        ("grace_days", bills.grace_days < bills.days_per_month),
        ("late_fee_percent", percent(bills.late_fee_percent)),
        ("late_fee_cap_percent", percent(bills.late_fee_cap_percent)),
        (
            "overdue_mood",
            bills.overdue_mood.is_finite() && bills.overdue_mood >= 0.0,
        ),
        ("rent_base_cents", cents(bills.rent_base_cents)),
        (
            "rent_indoor_tile_cents",
            cents(bills.rent_indoor_tile_cents),
        ),
        (
            "rent_outdoor_tile_cents",
            cents(bills.rent_outdoor_tile_cents),
        ),
        (
            "electricity_base_cents",
            cents(bills.electricity_base_cents),
        ),
        ("water_base_cents", cents(bills.water_base_cents)),
        (
            "transportation_base_cents",
            cents(bills.transportation_base_cents),
        ),
        ("commute_cents", cents(bills.commute_cents)),
        ("starting_funds_cents", cents(bills.starting_funds_cents)),
    ];
    if let Some((key, _)) = rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::BillsTuningOutOfRange {
            key: format!("bills.{key}"),
        });
    }
    let kinds = |table: &str,
                 rows: &std::collections::BTreeMap<String, crate::schema::BillKindDef>|
     -> Result<Vec<crate::pack::BillKind>, ContentError> {
        rows.iter()
            .map(|(id, row)| {
                if id.is_empty()
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                {
                    return Err(ContentError::InvalidBillKind {
                        id: id.clone(),
                        reason: "ids use lowercase ASCII letters, digits and underscores",
                    });
                }
                let chars = row.label.chars().count();
                if row.label.trim().is_empty() || chars > BILL_LABEL_MAX_CHARS {
                    return Err(ContentError::InvalidBillKind {
                        id: id.clone(),
                        reason: "its label must be 1 to 32 characters and not blank",
                    });
                }
                for (key, value) in [
                    ("water_cents", row.water_cents),
                    ("electricity_cents", row.electricity_cents),
                ] {
                    if !cents(value) {
                        return Err(ContentError::BillsTuningOutOfRange {
                            key: format!("bills.{table}.{id}.{key}"),
                        });
                    }
                }
                Ok(crate::pack::BillKind {
                    id: id.clone(),
                    label: row.label.clone(),
                    water_cents: row.water_cents,
                    electricity_cents: row.electricity_cents,
                })
            })
            .collect()
    };
    let uses = kinds("uses", &bills.uses)?;
    let daily = kinds("daily", &bills.daily)?;
    if let Some(repeated) = uses
        .iter()
        .find(|kind| daily.iter().any(|other| other.id == kind.id))
    {
        return Err(ContentError::InvalidBillKind {
            id: repeated.id.clone(),
            reason: "an id may name a use kind or a daily kind, not both",
        });
    }
    Ok(crate::pack::BillsTuning {
        days_per_month: bills.days_per_month,
        grace_days: bills.grace_days,
        late_fee_percent: bills.late_fee_percent,
        late_fee_cap_percent: bills.late_fee_cap_percent,
        overdue_mood: bills.overdue_mood,
        rent_base_cents: bills.rent_base_cents,
        rent_indoor_tile_cents: bills.rent_indoor_tile_cents,
        rent_outdoor_tile_cents: bills.rent_outdoor_tile_cents,
        electricity_base_cents: bills.electricity_base_cents,
        water_base_cents: bills.water_base_cents,
        transportation_base_cents: bills.transportation_base_cents,
        commute_cents: bills.commute_cents,
        starting_funds_cents: bills.starting_funds_cents,
        uses,
        daily,
    })
}

fn compile_tuning(tuning: TuningFile) -> Result<CompiledTuning, ContentError> {
    if !tuning.need_interactions.valid(tuning.mood_low_need_level) {
        return Err(ContentError::InvalidNeedInteractionTuning);
    }
    if !tuning.relationships.valid()
        || tuning.relationships.privacy_desperate_need_level > tuning.mood_critical_need_level
    {
        return Err(ContentError::InvalidInterpersonalTuning);
    }
    if !tuning.hated_communal_chance.is_finite()
        || !(0.0..=1.0).contains(&tuning.hated_communal_chance)
    {
        return Err(ContentError::InvalidInterpersonalTuning);
    }
    let chance = |value: f32| value.is_finite() && (0.0..=1.0).contains(&value);
    if !chance(tuning.meal_appreciation_gain) {
        return Err(ContentError::InvalidInterpersonalTuning);
    }
    let cooking_rules = [
        ("burn_chance_novice", chance(tuning.burn_chance_novice)),
        (
            "burn_chance_master",
            chance(tuning.burn_chance_master)
                && tuning.burn_chance_master <= tuning.burn_chance_novice,
        ),
        (
            "burnt_meal_mood_penalty",
            tuning.burnt_meal_mood_penalty.is_finite() && tuning.burnt_meal_mood_penalty >= 0.0,
        ),
        (
            "burnt_meal_mood_ticks",
            (1..=10_080).contains(&tuning.burnt_meal_mood_ticks),
        ),
    ];
    if let Some((key, _)) = cooking_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::CookingTuningOutOfRange { key });
    }
    let fight_rules = [
        (
            "fight_affinity_threshold",
            tuning.fight_affinity_threshold.is_finite()
                && (-1.0..=1.0).contains(&tuning.fight_affinity_threshold),
        ),
        (
            "fight_chance_per_tick",
            chance(tuning.fight_chance_per_tick),
        ),
        (
            "fight_relationship_loss",
            tuning.fight_relationship_loss.is_finite()
                && (0.0..=2.0).contains(&tuning.fight_relationship_loss),
        ),
        (
            "fight_mood_penalty",
            tuning.fight_mood_penalty.is_finite() && tuning.fight_mood_penalty >= 0.0,
        ),
        (
            "fight_mood_ticks",
            (1..=10_080).contains(&tuning.fight_mood_ticks),
        ),
    ];
    if let Some((key, _)) = fight_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::FightTuningOutOfRange { key });
    }
    let purposeful_fight_rules = [
        (
            "fight_grievance_ticks",
            (1..=100_800).contains(&tuning.fight_grievance_ticks),
        ),
        (
            "fight_history_ticks",
            (1..=100_800).contains(&tuning.fight_history_ticks)
                && tuning.fight_history_ticks >= tuning.fight_grievance_ticks,
        ),
        (
            "fight_repeat_grievance_ticks",
            (1..=100_800).contains(&tuning.fight_repeat_grievance_ticks),
        ),
        (
            "fight_mood_bad_multiplier",
            tuning.fight_mood_bad_multiplier.is_finite()
                && (1.0..=10.0).contains(&tuning.fight_mood_bad_multiplier),
        ),
        (
            "fight_mood_good_multiplier",
            chance(tuning.fight_mood_good_multiplier),
        ),
        (
            "fight_opinion_strength",
            chance(tuning.fight_opinion_strength),
        ),
        (
            "fight_severity_reference",
            tuning.fight_severity_reference.is_finite()
                && tuning.fight_severity_reference > 0.0
                && tuning.fight_severity_reference <= 2.0,
        ),
        (
            "chore_fight_response_base",
            chance(tuning.chore_fight_response_base),
        ),
        (
            "chore_fight_response_ticks",
            (1..=100_800).contains(&tuning.chore_fight_response_ticks),
        ),
        (
            "chore_fight_response_cleanliness",
            chance(tuning.chore_fight_response_cleanliness),
        ),
        (
            "chore_fight_response_responsibility",
            chance(tuning.chore_fight_response_responsibility),
        ),
        (
            "chore_fight_response_commitment",
            chance(tuning.chore_fight_response_commitment),
        ),
        (
            "chore_fight_response_preference",
            chance(tuning.chore_fight_response_preference),
        ),
        (
            "chore_fight_response_affinity",
            chance(tuning.chore_fight_response_affinity),
        ),
        (
            "chore_fight_response_mood",
            chance(tuning.chore_fight_response_mood),
        ),
        ("chore_repair_base", chance(tuning.chore_repair_base)),
        (
            "chore_repair_cleanliness",
            chance(tuning.chore_repair_cleanliness),
        ),
    ];
    if let Some((key, _)) = purposeful_fight_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::FightTuningOutOfRange { key });
    }
    if tuning.autonomy.is_some_and(|policy| !policy.valid()) {
        return Err(ContentError::InvalidAutonomyTuning);
    }
    if tuning.weather.is_some_and(|weather| !weather.valid()) {
        return Err(ContentError::InvalidWeatherTuning);
    }
    let land_rules = [
        (
            "land_strip_depth",
            (1..=100).contains(&tuning.land_strip_depth),
        ),
        ("land_price_cents", tuning.land_price_cents <= 1_000_000_000),
        (
            "land_price_step_cents",
            tuning.land_price_step_cents <= 1_000_000_000,
        ),
    ];
    if let Some((key, _)) = land_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::LandTuningOutOfRange { key });
    }
    let career_rules = [
        (
            "career_review_noise",
            (0.0..=50.0).contains(&tuning.career_review_noise),
        ),
        (
            "career_poor_threshold",
            (0.0..=100.0).contains(&tuning.career_poor_threshold)
                && tuning.career_poor_threshold < tuning.career_good_threshold,
        ),
        (
            "career_good_threshold",
            (0.0..=100.0).contains(&tuning.career_good_threshold),
        ),
        (
            "career_fire_base",
            (0.0..=1.0).contains(&tuning.career_fire_base),
        ),
        (
            "career_demote_base",
            (0.0..=1.0).contains(&tuning.career_demote_base),
        ),
        (
            "career_promote_base",
            (0.0..=1.0).contains(&tuning.career_promote_base),
        ),
        (
            "career_raise_base",
            (0.0..=1.0).contains(&tuning.career_raise_base),
        ),
        // Read modulo the day, so a short test day keeps the shipped tick;
        // bounded by a week as a sanity limit.
        ("career_search_tick", tuning.career_search_tick <= 10080),
        (
            "career_search_chance",
            (0.0..=1.0).contains(&tuning.career_search_chance),
        ),
        (
            "career_change_fit",
            (-1.0..=1.0).contains(&tuning.career_change_fit),
        ),
        (
            "career_change_gap",
            (0.0..=2.0).contains(&tuning.career_change_gap),
        ),
        (
            "career_change_chance",
            (0.0..=1.0).contains(&tuning.career_change_chance),
        ),
        (
            "career_satisfaction_rate",
            (0.0..=100.0).contains(&tuning.career_satisfaction_rate),
        ),
        (
            "career_job_misery",
            (0.0..=100.0).contains(&tuning.career_job_misery)
                && tuning.career_job_misery < tuning.career_job_joy,
        ),
        (
            "career_job_joy",
            (0.0..=100.0).contains(&tuning.career_job_joy),
        ),
        (
            "career_misery_satisfaction",
            tuning.career_misery_satisfaction >= 0.0,
        ),
        ("career_mood_joy", tuning.career_mood_joy >= 0.0),
        ("career_mood_misery", tuning.career_mood_misery >= 0.0),
        ("career_mood_warned", tuning.career_mood_warned >= 0.0),
        ("career_mood_promoted", tuning.career_mood_promoted >= 0.0),
        ("career_mood_raise", tuning.career_mood_raise >= 0.0),
        ("career_mood_demoted", tuning.career_mood_demoted >= 0.0),
        ("career_mood_fired", tuning.career_mood_fired >= 0.0),
        (
            "career_mood_promoted_ticks",
            (1..=10080).contains(&tuning.career_mood_promoted_ticks),
        ),
        (
            "career_mood_demoted_ticks",
            (1..=10080).contains(&tuning.career_mood_demoted_ticks),
        ),
        (
            "career_mood_fired_ticks",
            (1..=10080).contains(&tuning.career_mood_fired_ticks),
        ),
        // Shifts (issue 296): an offset of half a day either way covers
        // every rhythm, and a temperature of 2 already spreads the search
        // nearly evenly over the shipped fits.
        (
            "shift_sleep_offset_day",
            (-720..=720).contains(&tuning.shift_sleep_offset_day),
        ),
        (
            "shift_sleep_offset_early",
            (-720..=720).contains(&tuning.shift_sleep_offset_early),
        ),
        (
            "shift_sleep_offset_late",
            (-720..=720).contains(&tuning.shift_sleep_offset_late),
        ),
        (
            "shift_sleep_offset_night",
            (-720..=720).contains(&tuning.shift_sleep_offset_night),
        ),
        (
            "career_search_temperature",
            (0.0..=2.0).contains(&tuning.career_search_temperature),
        ),
        // Issue 298 ([WB-wages]): a night shift pays at most twice the day
        // rate.
        (
            "night_shift_premium_percent",
            tuning.night_shift_premium_percent <= 100,
        ),
        // Issue 309 ([WL-tuning]): up to half a day late; a ramp of at
        // least one tick and no longer than the limit it ramps within; a
        // remedy share that stays above what the autonomy rule already
        // gives remedies with one critical need, so the ramp only rises,
        // and below 1, so other choices stay possible; and a Bladder level.
        (
            "work_lateness_limit_ticks",
            tuning.work_lateness_limit_ticks <= 720,
        ),
        (
            "work_lateness_ramp_ticks",
            (1..=720).contains(&tuning.work_lateness_ramp_ticks)
                && (tuning.work_lateness_limit_ticks == 0
                    || tuning.work_lateness_ramp_ticks <= tuning.work_lateness_limit_ticks),
        ),
        (
            "work_lateness_remedy_share",
            tuning.work_lateness_remedy_share > 0.0
                && tuning.work_lateness_remedy_share < 1.0
                && tuning.autonomy.is_none_or(|policy| {
                    f64::from(tuning.work_lateness_remedy_share)
                        > 1.0 - f64::from(policy.unrelated_single)
                }),
        ),
        (
            "work_bladder_relief_threshold",
            (0.0..=100.0).contains(&tuning.work_bladder_relief_threshold),
        ),
        // Issues 311 and 317 ([CT-tuning]): up to half a day of Go to work
        // window, and from one week to ten game years of kept inputs.
        (
            "go_to_work_window_ticks",
            tuning.go_to_work_window_ticks <= 720,
        ),
        (
            "career_input_history_weeks",
            (1..=crate::pack::Tuning::MAX_CAREER_INPUT_HISTORY_WEEKS)
                .contains(&tuning.career_input_history_weeks),
        ),
    ];
    for (key, value) in [
        ("career_review_noise", tuning.career_review_noise),
        ("career_poor_threshold", tuning.career_poor_threshold),
        ("career_good_threshold", tuning.career_good_threshold),
        ("career_fire_base", tuning.career_fire_base),
        ("career_demote_base", tuning.career_demote_base),
        ("career_promote_base", tuning.career_promote_base),
        ("career_raise_base", tuning.career_raise_base),
        ("career_search_chance", tuning.career_search_chance),
        ("career_change_fit", tuning.career_change_fit),
        ("career_change_gap", tuning.career_change_gap),
        ("career_change_chance", tuning.career_change_chance),
        ("career_satisfaction_rate", tuning.career_satisfaction_rate),
        ("career_job_misery", tuning.career_job_misery),
        ("career_job_joy", tuning.career_job_joy),
        (
            "career_misery_satisfaction",
            tuning.career_misery_satisfaction,
        ),
        ("career_mood_joy", tuning.career_mood_joy),
        ("career_mood_misery", tuning.career_mood_misery),
        ("career_mood_warned", tuning.career_mood_warned),
        ("career_mood_promoted", tuning.career_mood_promoted),
        ("career_mood_raise", tuning.career_mood_raise),
        ("career_mood_demoted", tuning.career_mood_demoted),
        ("career_mood_fired", tuning.career_mood_fired),
        (
            "career_search_temperature",
            tuning.career_search_temperature,
        ),
        (
            "work_lateness_remedy_share",
            tuning.work_lateness_remedy_share,
        ),
        (
            "work_bladder_relief_threshold",
            tuning.work_bladder_relief_threshold,
        ),
    ] {
        check_finite(value, &format!("{key} in tuning.toml"))?;
    }
    if let Some((key, _)) = career_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::CareerTuningOutOfRange { key });
    }
    // Issue 312 ([AP-tuning]): a Skip ahead of up to four game weeks, a
    // starting value within it, a frame budget of up to a game day and Due
    // selects reaching up to ten billing years back.
    let admin_rules = [
        (
            "admin_skip_max_hours",
            (1..=672).contains(&tuning.admin_skip_max_hours),
        ),
        (
            "admin_skip_default_hours",
            (1..=tuning.admin_skip_max_hours).contains(&tuning.admin_skip_default_hours),
        ),
        (
            "admin_skip_ticks_per_frame",
            (1..=1440).contains(&tuning.admin_skip_ticks_per_frame),
        ),
        (
            "admin_bill_due_months",
            (1..=120).contains(&tuning.admin_bill_due_months),
        ),
    ];
    if let Some((key, _)) = admin_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::AdminTuningOutOfRange { key });
    }
    // Issue 359: memories fade over at least a day and at most a game year;
    // the floor and the avoidance are shares; the least factor is above 0 so
    // a remembered dislike never removes a topic outright. Written as the
    // accepted ranges so NaN fails them too.
    let topic_memory_rules = [
        (
            "topic_memory_fade_days",
            (1..=365).contains(&tuning.topic_memory_fade_days),
        ),
        (
            "topic_memory_remember_floor",
            (0.0..=1.0).contains(&tuning.topic_memory_remember_floor),
        ),
        (
            "topic_memory_avoidance",
            (0.0..=1.0).contains(&tuning.topic_memory_avoidance),
        ),
        (
            "topic_memory_min_factor",
            tuning.topic_memory_min_factor > 0.0 && tuning.topic_memory_min_factor <= 1.0,
        ),
    ];
    if let Some((key, _)) = topic_memory_rules.into_iter().find(|(_, holds)| !holds) {
        return Err(ContentError::TopicMemoryTuningOutOfRange { key });
    }
    // Illness slice 2 ([IL-effects] item 4): at least a minute a tile, so
    // movement never divides by zero, and at most 16.
    if !(1..=16).contains(&tuning.walk_ticks_per_tile) {
        return Err(ContentError::WalkTicksPerTileOutOfRange);
    }
    if let Some(domestic) = &tuning.domestic {
        for value in [
            domestic.own_cleanup_min,
            domestic.own_cleanup_bonus,
            domestic.visitor_cleanup_fraction,
            domestic.critical_cleanup_scale,
            domestic.other_need_floor,
            domestic.friend_affinity,
            domestic.affinity_penalty_min,
            domestic.affinity_penalty_bonus,
        ] {
            check_number(value, "domestic probability or affinity")?;
            if value > 1.0 {
                return Err(ContentError::InvalidDomesticTuning);
            }
        }
        for value in [
            domestic.ready_need_level,
            domestic.other_need_level,
            domestic.invite_hunger_level,
            domestic.accept_hunger_level,
            domestic.mood_units,
            domestic.mood_max_load,
        ] {
            check_number(value, "domestic need or load")?;
            if value <= 0.0 || value > 100.0 {
                return Err(ContentError::InvalidDomesticTuning);
            }
        }
        for value in [domestic.mood_penalty_min, domestic.mood_penalty_bonus] {
            check_number(value, "domestic mood penalty")?;
        }
        if domestic.own_cleanup_min + domestic.own_cleanup_bonus > 1.0
            || domestic.ready_need_level <= tuning.mood_critical_need_level
            || domestic.invite_hunger_level > domestic.accept_hunger_level
            || domestic.wash_ticks_per_unit == 0
            || domestic.wash_ticks_per_unit > 1000
        {
            return Err(ContentError::InvalidDomesticTuning);
        }
    }
    // Read here, with every other tuning check, so no caller can compile
    // the knobs and forget the verb lines.
    let affinity = affinity_bands(&tuning)?;
    // Finiteness first, for the same reason placement coordinates are
    // checked before their bounds: every comparison against NaN is
    // false, so `NaN <= 0.0` would let a NaN temperature through the
    // range check below and into the arithmetic it exists to protect.
    // Checking it first is also what makes the range errors' `f32`
    // payloads safe to compare with a derived `PartialEq`.
    check_finite(tuning.action_threshold, "action_threshold in tuning.toml")?;
    check_finite(
        tuning.choice_temperature,
        "choice_temperature in tuning.toml",
    )?;
    check_finite(tuning.idle_threshold, "idle_threshold in tuning.toml")?;
    check_finite(tuning.duration_variance, "duration_variance in tuning.toml")?;
    check_finite(
        tuning.contested_score_multiplier,
        "contested_score_multiplier in tuning.toml",
    )?;
    check_finite(
        tuning.habituation_per_use,
        "habituation_per_use in tuning.toml",
    )?;
    check_finite(
        tuning.habituation_decay_per_tick,
        "habituation_decay_per_tick in tuning.toml",
    )?;
    check_finite(tuning.habituation_floor, "habituation_floor in tuning.toml")?;
    check_finite(
        tuning.relationship_gain_per_talk,
        "relationship_gain_per_talk in tuning.toml",
    )?;
    check_finite(tuning.resale_fraction, "resale_fraction in tuning.toml")?;
    check_finite(
        tuning.relationship_decay_per_tick,
        "relationship_decay_per_tick in tuning.toml",
    )?;
    check_finite(
        tuning.relationship_delta_scale,
        "relationship_delta_scale in tuning.toml",
    )?;

    if tuning.choice_temperature <= 0.0 {
        return Err(ContentError::NonPositiveTemperature {
            value: tuning.choice_temperature,
        });
    }
    if tuning.min_interaction_ticks == 0 {
        return Err(ContentError::ZeroInteractionFloor);
    }
    // Issue 315: a fill may not be limited below the floor every use
    // already has, and a day is the longest a bathroom use may hold a room.
    if !(tuning.min_interaction_ticks..=1440).contains(&tuning.need_fill_max_ticks) {
        return Err(ContentError::NeedFillMaxTicksOutOfRange {
            value: tuning.need_fill_max_ticks,
            floor: tuning.min_interaction_ticks,
        });
    }
    if tuning.wander_attempts == 0 {
        return Err(ContentError::ZeroWanderAttempts);
    }
    // [CS-command]: a name of at most 256 characters is at most 1,024
    // bytes, the loader's limit on saved text.
    if !(1..=256).contains(&tuning.housemate_name_max_chars) {
        return Err(ContentError::HousemateNameLimitOutOfRange {
            value: tuning.housemate_name_max_chars,
        });
    }
    if tuning.housemate_max_traits == 0 {
        return Err(ContentError::HousemateTraitLimitIsZero);
    }
    if tuning.death_warning_ticks == 0
        || tuning.death_warning_ticks >= tuning.death_after_ticks
        || tuning.grief_min_ticks == 0
        || tuning.grief_min_ticks > tuning.grief_ticks
        || !(-1.0..0.0).contains(&tuning.grief_hated_affinity)
        || !tuning.grief_min_score.is_finite()
        || !tuning.grief_max_score.is_finite()
        || tuning.grief_min_score <= 0.0
        || tuning.grief_max_score < tuning.grief_min_score
    {
        return Err(ContentError::InvalidMortalityTuning);
    }
    for value in [
        tuning.social_unmet_need_penalty,
        tuning.social_critical_need_penalty,
        tuning.bathroom_privacy_penalty,
        tuning.social_boundary_avoidance_cost,
        tuning.shyness_annoyance_strength,
        tuning.boundary_wander_reconsider_chance,
        tuning.shyness_wander_reconsider_strength,
    ] {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(ContentError::InvalidInterpersonalTuning);
        }
    }
    if tuning.social_unmet_need_penalty > tuning.social_critical_need_penalty {
        return Err(ContentError::InvalidInterpersonalTuning);
    }
    if tuning.boundary_wander_reconsider_chance + tuning.shyness_wander_reconsider_strength > 1.0 {
        return Err(ContentError::InvalidInterpersonalTuning);
    }
    for value in [
        tuning.mood_critical_need_level,
        tuning.mood_low_need_level,
        tuning.mood_needs_met_level,
        tuning.mood_critical_need_penalty,
        tuning.mood_low_need_penalty,
        tuning.mood_needs_met_bonus,
        tuning.mood_condition_penalty,
        tuning.mood_relationship_strength,
        tuning.mood_relationship_radius,
        tuning.mood_relationship_min_affinity,
        tuning.mood_condition_min_severity,
        tuning.waiting_mood_min_penalty,
        tuning.waiting_mood_max_penalty,
        tuning.satisfaction_mood_neutral_band,
        tuning.satisfaction_mood_per_tick,
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(ContentError::InvalidMoodTuning);
        }
    }
    if tuning.mood_critical_need_level <= 0.0
        || tuning.mood_critical_need_level > tuning.mood_low_need_level
        || tuning.mood_low_need_level >= tuning.mood_needs_met_level
        || tuning.mood_needs_met_level > 100.0
        || tuning.mood_relationship_radius == 0.0
        || tuning.mood_relationship_min_affinity > 1.0
        || tuning.mood_condition_min_severity > 1.0
        || tuning.waiting_mood_min_penalty > tuning.waiting_mood_max_penalty
        || tuning.satisfaction_mood_neutral_band >= 100.0
    {
        return Err(ContentError::InvalidMoodTuning);
    }
    // [OS-daylight]: presentation numbers, checked here like every other
    // knob so a bad file fails the build rather than the picture.
    check_finite(
        tuning.interior_daylight_shade,
        "interior_daylight_shade in tuning.toml",
    )?;
    check_finite(
        tuning.daylight_reach_per_tile,
        "daylight_reach_per_tile in tuning.toml",
    )?;
    // At most a half, so a room the sky cannot reach keeps half the day's
    // light at noon, above the 0.42 floor night never goes below
    // ([ML-a11y], `AMBIENT_FLOOR` in web/src/render/daylight.ts).
    if !(0.0..=0.5).contains(&tuning.interior_daylight_shade) {
        return Err(ContentError::DaylightShadeOutOfRange {
            value: tuning.interior_daylight_shade,
        });
    }
    if !(tuning.daylight_reach_per_tile > 0.0 && tuning.daylight_reach_per_tile <= 1.0) {
        return Err(ContentError::DaylightReachOutOfRange {
            value: tuning.daylight_reach_per_tile,
        });
    }
    if tuning.wander_radius_tiles == 0 {
        return Err(ContentError::ZeroWanderRadius);
    }
    if tuning.wander_radius_tiles > i32::MAX as u32 {
        return Err(ContentError::WanderRadiusTooLarge {
            value: tuning.wander_radius_tiles,
        });
    }
    if tuning.max_queued_commands == 0 {
        return Err(ContentError::ZeroQueuedCommands);
    }
    // Habituation. Each rule guards a value that fails QUIETLY rather than
    // loudly, which is the standard this function applies.
    //
    // A rise outside [0, 1] either does nothing (0 is a legal way to disable
    // the mechanic) or saturates every entry on first use, which reads as an
    // object a sim will never touch twice and looks like a scoring bug.
    if !(0.0..=1.0).contains(&tuning.habituation_per_use) {
        return Err(ContentError::HabituationPerUseOutOfRange {
            value: tuning.habituation_per_use,
        });
    }
    // **A zero decay is rejected rather than treated as "never recover".** It
    // would make habituation a one-way ratchet: every interaction a sim has
    // ever performed would sink to the floor and stay there, so after long
    // enough the whole house is equally unappealing and selection is choosing
    // between identical numbers. That is [C6] applied to everything at once,
    // and it arrives silently over tens of minutes.
    // A plain comparison rather than the negated form used in
    // `score_advertisement`, and safe here for a reason that is not true there:
    // `check_finite` has already rejected NaN a few lines above, so `<=` cannot
    // silently pass an incomparable value through.
    if tuning.habituation_decay_per_tick <= 0.0 {
        return Err(ContentError::NonPositiveHabituationDecay {
            value: tuning.habituation_decay_per_tick,
        });
    }
    // The floor is a MULTIPLIER, so 1 disables the effect and 0 would make a
    // fully habituated interaction worth exactly nothing - permanently
    // unselectable, which is a need becoming unsatisfiable by a route
    // `every_declared_need_can_be_satisfied_by_some_interaction` cannot see
    // because it is dynamic rather than static.
    if tuning.habituation_floor <= 0.0 || tuning.habituation_floor > 1.0 {
        return Err(ContentError::HabituationFloorOutOfRange {
            value: tuning.habituation_floor,
        });
    }
    check_overdoing_tuning(&tuning)?;
    if !(0.0..1.0).contains(&tuning.duration_variance) {
        return Err(ContentError::DurationVarianceOutOfRange {
            value: tuning.duration_variance,
        });
    }
    // INCLUSIVE at both ends, unlike the variance immediately above, and
    // the difference is not an oversight. 1.0 means a contested object is
    // worth exactly what a free one is, so a sim waits for anything it
    // would have acted on - that is coherent, and it is what shipped
    // between the [C3] fix and this knob. 0.0 means it never waits.
    // Neither end is degenerate, so neither is excluded.
    if !(0.0..=1.0).contains(&tuning.contested_score_multiplier) {
        return Err(ContentError::ContestedScoreMultiplierOutOfRange {
            value: tuning.contested_score_multiplier,
        });
    }
    // The relationship trio mirrors the habituation trio rule for rule,
    // because it is the same mechanism shape pointed at people instead of
    // objects: a per-use rise, a per-tick decay, and a bounded multiplier.
    // Each guard protects against the same quiet failure its habituation
    // twin documents above.
    if !(0.0..=1.0).contains(&tuning.relationship_gain_per_talk) {
        return Err(ContentError::RelationshipGainOutOfRange {
            value: tuning.relationship_gain_per_talk,
        });
    }
    // [SL-pay]: a sale that paid more than the price would turn buying and
    // selling into a money machine, and a negative one would charge for it.
    if !(0.0..=1.0).contains(&tuning.resale_fraction) {
        return Err(ContentError::ResaleFractionOutOfRange {
            value: tuning.resale_fraction,
        });
    }
    if tuning.relationship_decay_per_tick <= 0.0 {
        return Err(ContentError::NonPositiveRelationshipDecay {
            value: tuning.relationship_decay_per_tick,
        });
    }
    // The delta-scale bound is the one rule with no habituation twin: the
    // habituation floor keeps its multiplier positive by construction,
    // while `1 + relationship * scale` goes negative the moment scale
    // exceeds 1 and a relationship is bad enough - turning an authored
    // BENEFIT into a cost, which [S2] reserves for content that says so.
    if !(0.0..=1.0).contains(&tuning.relationship_delta_scale) {
        return Err(ContentError::RelationshipDeltaScaleOutOfRange {
            value: tuning.relationship_delta_scale,
        });
    }
    if tuning.idle_threshold > tuning.action_threshold {
        return Err(ContentError::IdleThresholdAboveAction {
            idle: tuning.idle_threshold,
            action: tuning.action_threshold,
        });
    }
    // The M2e satisfaction trio ([E1]/[E2]). Finiteness first like every
    // other f32 knob, then the one range each fails quietly outside of.
    check_finite(tuning.hobby_multiplier, "hobby_multiplier in tuning.toml")?;
    check_finite(tuning.neglect_floor, "neglect_floor in tuning.toml")?;
    check_finite(
        tuning.at_work_decay_scale,
        "at_work_decay_scale in tuning.toml",
    )?;
    if !(0.0..=1.0).contains(&tuning.at_work_decay_scale) {
        return Err(ContentError::AtWorkDecayScaleOutOfRange {
            value: tuning.at_work_decay_scale,
        });
    }
    check_finite(
        tuning.asleep_decay_scale,
        "asleep_decay_scale in tuning.toml",
    )?;
    if !(0.0..=1.0).contains(&tuning.asleep_decay_scale) {
        return Err(ContentError::AsleepDecayScaleOutOfRange {
            value: tuning.asleep_decay_scale,
        });
    }
    // An empty tag matches nothing, so every reader of it - the sleep
    // drive, the decay scale, the Zzz bubble - would quietly do nothing.
    // Trimmed, because a tag of one space is the same failure wearing a
    // character.
    if tuning.sleep_tag.trim().is_empty() {
        return Err(ContentError::EmptySleepTag);
    }
    check_finite(
        tuning.neglect_bleed_per_tick,
        "neglect_bleed_per_tick in tuning.toml",
    )?;
    // Below 1 a hobby pays LESS for being loved - the mechanic inverted
    // by a typo, with no error anywhere and no test that knows what a
    // hobby is supposed to feel like. Exactly 1 is the legal disable.
    if tuning.hobby_multiplier < 1.0 {
        return Err(ContentError::HobbyMultiplierBelowOne {
            value: tuning.hobby_multiplier,
        });
    }
    // [SK-model]: a free first level puts everyone past it before any
    // practice, and a shrinking ladder makes the top cheaper than the middle.
    // Written as the accepted range so NaN fails it too.
    if !(tuning.skill_level_cost.is_finite() && tuning.skill_level_cost > 0.0) {
        return Err(ContentError::SkillLevelCostOutOfRange {
            value: tuning.skill_level_cost,
        });
    }
    if !(tuning.skill_level_growth.is_finite() && tuning.skill_level_growth >= 1.0) {
        return Err(ContentError::SkillLevelGrowthBelowOne {
            value: tuning.skill_level_growth,
        });
    }
    // The floor lives on the need scale. Above NEED_MAX every need is
    // neglected from tick one and the accumulator only ever falls,
    // which reads as a broken axis rather than as a knob set wrong.
    if !(0.0..=terri_core::NEED_MAX).contains(&tuning.neglect_floor) {
        return Err(ContentError::NeglectFloorOutOfRange {
            value: tuning.neglect_floor,
        });
    }
    // Zero is the legal disable; negative would make starvation EARN.
    if tuning.neglect_bleed_per_tick < 0.0 {
        return Err(ContentError::NegativeNeglectBleed {
            value: tuning.neglect_bleed_per_tick,
        });
    }
    // A zero-tick day makes `tick % day_ticks` a division by zero the
    // first time a career asks the hour.
    if tuning.day_ticks == 0 {
        return Err(ContentError::ZeroDayTicks);
    }
    // [CAL-week]: a weekday is 0 (Monday) to 6 (Sunday). Past that, the
    // first day would name no weekday at all.
    if tuning.first_weekday >= terri_core::clock::WEEKDAY_COUNT {
        return Err(ContentError::FirstWeekdayOutOfRange {
            value: tuning.first_weekday,
        });
    }
    check_season_tuning(&tuning)?;
    check_affinity_tuning(&tuning)?;

    // The circadian curve, if authored. Every rule here converts a shape
    // of failure that would otherwise be silent into a build error, which
    // is what [D9] exists for.
    //
    // An unsorted or out-of-range curve does not crash: it interpolates
    // to something, and the sims sleep at a plausible-looking wrong time
    // that nobody would think to question.
    let circadian = match tuning.circadian {
        None => None,
        Some(file) => {
            if file.sleep_drive.len() < 2 {
                return Err(ContentError::CircadianTooFewPoints {
                    points: file.sleep_drive.len(),
                });
            }
            let mut previous: Option<u32> = None;
            for (tick, multiplier) in &file.sleep_drive {
                if *tick >= tuning.day_ticks {
                    return Err(ContentError::CircadianPointPastTheDay {
                        tick: *tick,
                        day_ticks: tuning.day_ticks,
                    });
                }
                if !multiplier.is_finite() || *multiplier < 0.0 {
                    return Err(ContentError::CircadianNegativeMultiplier {
                        tick: *tick,
                        value: *multiplier,
                    });
                }
                // Sorted STRICTLY: two points on the same tick would make
                // the segment between them zero-length, and the
                // interpolation divide by it.
                if previous.is_some_and(|p| p >= *tick) {
                    return Err(ContentError::CircadianPointsOutOfOrder { tick: *tick });
                }
                previous = Some(*tick);
            }
            // The exhaustion ramp, validated on the same principle as the
            // curve above: each rule turns a silent wrong-looking
            // simulation into a build error.
            check_finite(file.exhaustion_energy, "exhaustion_energy in tuning.toml")?;
            if !(0.0..=100.0).contains(&file.exhaustion_energy) {
                return Err(ContentError::ExhaustionEnergyOutOfRange {
                    value: file.exhaustion_energy,
                });
            }
            if file.exhaustion_ramp_ticks == 0 {
                return Err(ContentError::ZeroExhaustionRamp);
            }
            check_finite(file.exhaustion_bonus, "exhaustion_bonus in tuning.toml")?;
            if file.exhaustion_bonus < 1.0 {
                return Err(ContentError::ExhaustionBonusBelowOne {
                    value: file.exhaustion_bonus,
                });
            }
            // **The two halves have to add up.** The curve says when bed
            // is appealing and the ramp says a tired sim eventually goes
            // anyway, but the ramp MULTIPLIES the curve - so a deep
            // enough trough survives any finite bonus and the promise
            // quietly stops being true. Content in which nobody ever
            // sleeps in the morning is a pair of numbers that never met,
            // and it reads as a simulation bug rather than as tuning.
            let trough = file
                .sleep_drive
                .iter()
                .map(|(_, value)| *value)
                .fold(f32::INFINITY, f32::min);
            if trough * file.exhaustion_bonus < 1.0 {
                return Err(ContentError::ExhaustionCannotBeatTheTrough {
                    trough,
                    bonus: file.exhaustion_bonus,
                });
            }
            Some(Circadian {
                sleep_drive: file.sleep_drive,
                exhaustion_energy: file.exhaustion_energy,
                exhaustion_ramp_ticks: file.exhaustion_ramp_ticks,
                exhaustion_bonus: file.exhaustion_bonus,
            })
        }
    };

    let positives = [
        tuning.choice_comfort_temperature,
        tuning.leisure_appeal,
        tuning.survival_risk_penalty,
        tuning.choice_probability_floor,
    ];
    let fractions = [tuning.choice_exploration, tuning.choice_comfort_exploration];
    if positives.iter().any(|v| !v.is_finite() || *v <= 0.0)
        || fractions
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0 || *v >= 1.0)
        || tuning.choice_comfort_temperature < tuning.choice_temperature
        || tuning.choice_comfort_exploration < tuning.choice_exploration
        || tuning.choice_probability_floor >= tuning.choice_exploration
        || !tuning.wander_pause_variance.is_finite()
        || !(0.0..1.0).contains(&tuning.wander_pause_variance)
        || tuning.self_preservation_curve.first().unwrap().0 != 0
        || tuning.self_preservation_curve.last().unwrap().0 != 100
        || tuning
            .self_preservation_curve
            .iter()
            .any(|(_, v)| !v.is_finite() || *v <= 0.0)
        || tuning
            .self_preservation_curve
            .windows(2)
            .any(|p| p[0].0 >= p[1].0 || p[0].1 >= p[1].1)
    {
        return Err(ContentError::InvalidAutonomyTuning);
    }

    Ok((
        Tuning {
            choice_comfort_temperature: tuning.choice_comfort_temperature,
            choice_exploration: tuning.choice_exploration,
            choice_comfort_exploration: tuning.choice_comfort_exploration,
            leisure_appeal: tuning.leisure_appeal,
            survival_risk_penalty: tuning.survival_risk_penalty,
            choice_probability_floor: tuning.choice_probability_floor,
            wander_pause_variance: tuning.wander_pause_variance,
            self_preservation_curve: tuning.self_preservation_curve,
            domestic: tuning.domestic,
            habituation_per_use: tuning.habituation_per_use,
            habituation_decay_per_tick: tuning.habituation_decay_per_tick,
            habituation_floor: tuning.habituation_floor,
            action_threshold: tuning.action_threshold,
            choice_temperature: tuning.choice_temperature,
            idle_threshold: tuning.idle_threshold,
            wander_pause_ticks: tuning.wander_pause_ticks,
            wander_attempts: tuning.wander_attempts,
            duration_variance: tuning.duration_variance,
            min_interaction_ticks: tuning.min_interaction_ticks,
            rng_seed: tuning.rng_seed,
            max_queued_intents: tuning.max_queued_intents,
            max_queued_commands: tuning.max_queued_commands,
            // Unchecked on purpose, unlike every cap above. Zero here means
            // "read every frame", which is wasteful and still correct; the
            // rules in this function exist for values that fail QUIETLY, and
            // a panel that refreshes too often is neither quiet nor a
            // failure.
            need_bar_refresh_ms: tuning.need_bar_refresh_ms,
            contested_score_multiplier: tuning.contested_score_multiplier,
            relationship_gain_per_talk: tuning.relationship_gain_per_talk,
            relationship_decay_per_tick: tuning.relationship_decay_per_tick,
            relationship_delta_scale: tuning.relationship_delta_scale,
            hobby_multiplier: tuning.hobby_multiplier,
            at_work_decay_scale: tuning.at_work_decay_scale,
            neglect_floor: tuning.neglect_floor,
            neglect_bleed_per_tick: tuning.neglect_bleed_per_tick,
            day_ticks: tuning.day_ticks,
            asleep_decay_scale: tuning.asleep_decay_scale,
            wander_radius_tiles: tuning.wander_radius_tiles,
            resale_fraction: tuning.resale_fraction,
            housemate_name_max_chars: tuning.housemate_name_max_chars,
            housemate_max_traits: tuning.housemate_max_traits,
            interior_daylight_shade: tuning.interior_daylight_shade,
            daylight_reach_per_tile: tuning.daylight_reach_per_tile,
            death_after_ticks: tuning.death_after_ticks,
            death_warning_ticks: tuning.death_warning_ticks,
            grief_ticks: tuning.grief_ticks,
            grief_min_score: tuning.grief_min_score,
            grief_max_score: tuning.grief_max_score,
            grief_min_ticks: tuning.grief_min_ticks,
            grief_hated_affinity: tuning.grief_hated_affinity,
            mood_critical_need_level: tuning.mood_critical_need_level,
            mood_low_need_level: tuning.mood_low_need_level,
            mood_needs_met_level: tuning.mood_needs_met_level,
            mood_critical_need_penalty: tuning.mood_critical_need_penalty,
            mood_low_need_penalty: tuning.mood_low_need_penalty,
            mood_needs_met_bonus: tuning.mood_needs_met_bonus,
            mood_condition_penalty: tuning.mood_condition_penalty,
            mood_relationship_strength: tuning.mood_relationship_strength,
            mood_relationship_radius: tuning.mood_relationship_radius,
            mood_relationship_min_affinity: tuning.mood_relationship_min_affinity,
            mood_condition_min_severity: tuning.mood_condition_min_severity,
            waiting_mood_min_penalty: tuning.waiting_mood_min_penalty,
            waiting_mood_max_penalty: tuning.waiting_mood_max_penalty,
            satisfaction_mood_neutral_band: tuning.satisfaction_mood_neutral_band,
            satisfaction_mood_per_tick: tuning.satisfaction_mood_per_tick,
            social_unmet_need_penalty: tuning.social_unmet_need_penalty,
            social_critical_need_penalty: tuning.social_critical_need_penalty,
            bathroom_privacy_penalty: tuning.bathroom_privacy_penalty,
            social_boundary_avoidance_cost: tuning.social_boundary_avoidance_cost,
            shyness_annoyance_strength: tuning.shyness_annoyance_strength,
            boundary_wander_reconsider_chance: tuning.boundary_wander_reconsider_chance,
            shyness_wander_reconsider_strength: tuning.shyness_wander_reconsider_strength,
            relationships: tuning.relationships,
            need_interactions: tuning.need_interactions,
            hated_communal_chance: tuning.hated_communal_chance,
            burn_chance_novice: tuning.burn_chance_novice,
            burn_chance_master: tuning.burn_chance_master,
            burnt_meal_mood_penalty: tuning.burnt_meal_mood_penalty,
            burnt_meal_mood_ticks: tuning.burnt_meal_mood_ticks,
            fight_affinity_threshold: tuning.fight_affinity_threshold,
            fight_chance_per_tick: tuning.fight_chance_per_tick,
            fight_relationship_loss: tuning.fight_relationship_loss,
            fight_mood_penalty: tuning.fight_mood_penalty,
            fight_mood_ticks: tuning.fight_mood_ticks,
            land_strip_depth: tuning.land_strip_depth,
            land_price_cents: tuning.land_price_cents,
            land_price_step_cents: tuning.land_price_step_cents,
            career_review_noise: tuning.career_review_noise,
            career_poor_threshold: tuning.career_poor_threshold,
            career_good_threshold: tuning.career_good_threshold,
            career_fire_base: tuning.career_fire_base,
            career_demote_base: tuning.career_demote_base,
            career_promote_base: tuning.career_promote_base,
            career_raise_base: tuning.career_raise_base,
            career_search_tick: tuning.career_search_tick,
            career_search_chance: tuning.career_search_chance,
            career_change_fit: tuning.career_change_fit,
            career_change_gap: tuning.career_change_gap,
            career_change_chance: tuning.career_change_chance,
            career_satisfaction_rate: tuning.career_satisfaction_rate,
            career_job_misery: tuning.career_job_misery,
            career_job_joy: tuning.career_job_joy,
            career_misery_satisfaction: tuning.career_misery_satisfaction,
            career_mood_joy: tuning.career_mood_joy,
            career_mood_misery: tuning.career_mood_misery,
            career_mood_warned: tuning.career_mood_warned,
            career_mood_promoted: tuning.career_mood_promoted,
            career_mood_raise: tuning.career_mood_raise,
            career_mood_demoted: tuning.career_mood_demoted,
            career_mood_fired: tuning.career_mood_fired,
            career_mood_promoted_ticks: tuning.career_mood_promoted_ticks,
            career_mood_demoted_ticks: tuning.career_mood_demoted_ticks,
            career_mood_fired_ticks: tuning.career_mood_fired_ticks,
            autonomy: tuning.autonomy,
            meal_appreciation_gain: tuning.meal_appreciation_gain,
            shift_sleep_offset_day: tuning.shift_sleep_offset_day,
            shift_sleep_offset_early: tuning.shift_sleep_offset_early,
            shift_sleep_offset_late: tuning.shift_sleep_offset_late,
            shift_sleep_offset_night: tuning.shift_sleep_offset_night,
            career_search_temperature: tuning.career_search_temperature,
            night_shift_premium_percent: tuning.night_shift_premium_percent,
            need_fill_max_ticks: tuning.need_fill_max_ticks,
            work_lateness_limit_ticks: tuning.work_lateness_limit_ticks,
            work_lateness_ramp_ticks: tuning.work_lateness_ramp_ticks,
            work_lateness_remedy_share: tuning.work_lateness_remedy_share,
            work_bladder_relief_threshold: tuning.work_bladder_relief_threshold,
            affinity_presence_fade_points_per_hour: tuning.affinity_presence_fade_points_per_hour,
            go_to_work_window_ticks: tuning.go_to_work_window_ticks,
            career_input_history_weeks: tuning.career_input_history_weeks,
            admin_skip_max_hours: tuning.admin_skip_max_hours,
            admin_skip_default_hours: tuning.admin_skip_default_hours,
            admin_skip_ticks_per_frame: tuning.admin_skip_ticks_per_frame,
            admin_bill_due_months: tuning.admin_bill_due_months,
            topic_memory_fade_days: tuning.topic_memory_fade_days,
            topic_memory_remember_floor: tuning.topic_memory_remember_floor,
            topic_memory_avoidance: tuning.topic_memory_avoidance,
            topic_memory_min_factor: tuning.topic_memory_min_factor,
            walk_ticks_per_tile: tuning.walk_ticks_per_tile,
            days_per_season: tuning.days_per_season,
            first_season: tuning.first_season,
            season_yard_looks: tuning.season_yard_looks,
            weather: tuning.weather,
            fight_rules: crate::pack::FightRules::Attributed,
            fight_grievance_ticks: tuning.fight_grievance_ticks,
            fight_history_ticks: tuning.fight_history_ticks,
            fight_repeat_grievance_ticks: tuning.fight_repeat_grievance_ticks,
            fight_mood_bad_multiplier: tuning.fight_mood_bad_multiplier,
            fight_mood_good_multiplier: tuning.fight_mood_good_multiplier,
            fight_opinion_strength: tuning.fight_opinion_strength,
            fight_severity_reference: tuning.fight_severity_reference,
            chore_fight_response_base: tuning.chore_fight_response_base,
            chore_fight_response_ticks: tuning.chore_fight_response_ticks,
            chore_fight_response_cleanliness: tuning.chore_fight_response_cleanliness,
            chore_fight_response_responsibility: tuning.chore_fight_response_responsibility,
            chore_fight_response_commitment: tuning.chore_fight_response_commitment,
            chore_fight_response_preference: tuning.chore_fight_response_preference,
            chore_fight_response_affinity: tuning.chore_fight_response_affinity,
            chore_fight_response_mood: tuning.chore_fight_response_mood,
            chore_repair_base: tuning.chore_repair_base,
            chore_repair_cleanliness: tuning.chore_repair_cleanliness,
            skill_level_cost: tuning.skill_level_cost,
            skill_level_growth: tuning.skill_level_growth,
            habituation_max: tuning.habituation_max,
            overdoing_threshold: tuning.overdoing_threshold,
            overdoing_penalty: tuning.overdoing_penalty,
            sick_threshold: tuning.sick_threshold,
            sick_penalty: tuning.sick_penalty,
            first_weekday: tuning.first_weekday,
            affinity_from_trait: tuning.affinity_from_trait,
            affinity_presence_threshold: tuning.affinity_presence_threshold,
            affinity_presence_points: tuning.affinity_presence_points,
            affinity_presence_extra_points: tuning.affinity_presence_extra_points,
            affinity_presence_extra_cap: tuning.affinity_presence_extra_cap,
            affinity_use_points: tuning.affinity_use_points,
            affinity_use_feeling_per_hour: tuning.affinity_use_feeling_per_hour,
            affinity_loves_from: affinity.loves_from,
            affinity_hates_to: affinity.hates_to,
            affinity_band_loves: tuning.affinity_band_loves,
            affinity_band_likes: tuning.affinity_band_likes,
            affinity_from_mild_trait: tuning.affinity_from_mild_trait,
        },
        circadian,
        tuning.sleep_tag,
        affinity,
    ))
}

/// Validates the lot against the objects that were just compiled, and
/// resolves every placement's object id to its index in them.
///
fn facing_sprite_name(name: &str, base: Facing, facing: Facing) -> String {
    if facing == base {
        return name.to_string();
    }
    let stem = if base == Facing::SouthEast {
        name
    } else {
        name.strip_suffix(base.suffix())
            .expect("directional base sprite has its facing suffix")
    };
    if facing == Facing::SouthEast {
        stem.to_string()
    } else {
        format!("{stem}{}", facing.suffix())
    }
}

fn resolve_facing_sprites(
    name: &str,
    base: Facing,
    atlas: &dyn Fn(&str) -> Option<usize>,
) -> FacingSprites {
    FacingSprites(
        Facing::ALL.map(|facing| atlas(&facing_sprite_name(name, base, facing)).map(|i| i as u32)),
    )
}

fn check_socket_bounds(
    object: &str,
    socket: &str,
    x: f32,
    y: f32,
    footprint: Footprint,
) -> Result<(), ContentError> {
    if x.floor() < 0.0
        || y.floor() < 0.0
        || x.floor() >= footprint.width as f32
        || y.floor() >= footprint.depth as f32
    {
        return Err(ContentError::ActionSocketOutsideFootprint {
            object: object.to_string(),
            socket: socket.to_string(),
            x,
            y,
        });
    }
    Ok(())
}

fn compile_shelf_access(
    object: &crate::schema::ObjectDef,
) -> Result<Vec<(i32, i32)>, ContentError> {
    let bad = || ContentError::InvalidHierarchy {
        context: format!("object.{}.shelf_access", object.id),
        reason: "shelves need nonempty, unique cardinal perimeter contacts".into(),
    };
    if object.shelf_capacity > 0 && object.shelf_access.is_empty() {
        return Err(bad());
    }
    let (width, depth) = (
        i64::from(object.footprint.width),
        i64::from(object.footprint.depth),
    );
    let mut seen = BTreeSet::new();
    for &(x, y) in &object.shelf_access {
        let (x, y) = (i64::from(x), i64::from(y));
        if !(((0..width).contains(&x) && (y == -1 || y == depth))
            || ((0..depth).contains(&y) && (x == -1 || x == width)))
            || !seen.insert((x, y))
        {
            return Err(bad());
        }
    }
    Ok(object.shelf_access.clone())
}

fn compile_seats(
    object: &crate::schema::ObjectDef,
) -> Result<Vec<crate::pack::PhysicalSeat>, ContentError> {
    let mut ids = BTreeSet::new();
    let mut bodies = BTreeSet::new();
    let invalid = |reason: &str| ContentError::InvalidHierarchy {
        context: format!("object.{}.seat", object.id),
        reason: reason.into(),
    };
    let width = i64::from(object.footprint.width);
    let depth = i64::from(object.footprint.depth);
    object
        .seat
        .iter()
        .map(|seat| {
            if seat.id.is_empty()
                || !seat
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                || !ids.insert(&seat.id)
            {
                return Err(invalid("seat IDs must be unique lowercase identifiers"));
            }
            if !seat.x.is_finite() || !seat.y.is_finite() {
                return Err(invalid("body coordinates must be finite"));
            }
            let canonical_bits = |value: f32| if value == 0.0 { 0 } else { value.to_bits() };
            if !bodies.insert((canonical_bits(seat.x), canonical_bits(seat.y))) {
                return Err(invalid("physical seats must have distinct body positions"));
            }
            let x = (object.footprint.width - 1) as f32 / 2.0 + seat.x;
            let y = (object.footprint.depth - 1) as f32 / 2.0 + seat.y;
            check_socket_bounds(&object.id, &seat.id, x, y, object.footprint)?;
            let facing = match seat.facing.as_str() {
                "SE" => CompiledSocketFacing::PositiveX,
                "NW" => CompiledSocketFacing::NegativeX,
                "SW" => CompiledSocketFacing::PositiveY,
                "NE" => CompiledSocketFacing::NegativeY,
                _ => return Err(invalid("seat facing must be NE, NW, SE, or SW")),
            };
            if seat.approaches.is_empty() {
                return Err(invalid("every seat needs an approach tile"));
            }
            let mut approaches = BTreeSet::new();
            for &(x, y) in &seat.approaches {
                let (x, y) = (i64::from(x), i64::from(y));
                let on_perimeter = ((0..width).contains(&x) && (y == -1 || y == depth))
                    || ((0..depth).contains(&y) && (x == -1 || x == width));
                if !on_perimeter || !approaches.insert((x, y)) {
                    return Err(invalid(
                        "approaches must be unique cardinal perimeter tiles within each seat",
                    ));
                }
            }
            Ok(crate::pack::PhysicalSeat {
                id: seat.id.clone(),
                x: seat.x,
                y: seat.y,
                facing,
                approaches: seat.approaches.clone(),
            })
        })
        .collect()
}

/// The interaction a left click starts: the named action, or the first.
fn default_interaction(
    object: &crate::schema::ObjectDef,
    interactions: &[CompiledInteraction],
) -> Result<u32, ContentError> {
    let Some(id) = &object.default_action else {
        return Ok(0);
    };
    interactions
        .iter()
        .position(|action| action.id == *id)
        .map(|at| at as u32)
        .ok_or_else(|| ContentError::InvalidHierarchy {
            context: format!("object.{}.default_action", object.id),
            reason: format!("names '{id}', which is not one of this object's actions"),
        })
}

/// Admission lets one person use an exclusive action; only media and sleeping
/// places read a larger count, so any other count would change nothing.
/// Applies to layered models; frozen historical content compiles unchanged.
fn check_single_user_actions(object: &CompiledObject, sleep_tag: &str) -> Result<(), ContentError> {
    if object.metadata.is_none() {
        return Ok(());
    }
    for action in &object.interactions {
        if action.seat_use == crate::pack::SeatUse::Exclusive
            && action.media.is_none()
            && !action.tags.iter().any(|tag| tag == sleep_tag)
            && action.slots != 1
        {
            return Err(ContentError::InvalidHierarchy {
                context: format!("object.{}.action.{}", object.id, action.id),
                reason: "only television, radio and sleeping actions admit more than one person"
                    .into(),
            });
        }
    }
    Ok(())
}

fn check_sleep_places(object: &CompiledObject, sleep_tag: &str) -> Result<(), ContentError> {
    let invalid = |reason: &str| ContentError::InvalidSleepPlaces {
        object: object.id.clone(),
        reason: reason.into(),
    };
    let capacity = object.sleep_capacity(sleep_tag) as usize;
    if object.sleep_places.is_empty() && capacity <= 1 {
        return Ok(());
    }
    if object.sleep_places.len() != capacity {
        return Err(invalid(
            "declare one access record per physical sleeping place",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut approaches = BTreeSet::new();
    let width = i64::from(object.footprint.width);
    let depth = i64::from(object.footprint.depth);
    for place in &object.sleep_places {
        if place.id.trim().is_empty() || !ids.insert(&place.id) {
            return Err(invalid("place IDs must be nonempty and unique"));
        }
        if place.approaches.is_empty() {
            return Err(invalid("every place needs at least one approach tile"));
        }
        for &(x, y) in &place.approaches {
            let (x, y) = (i64::from(x), i64::from(y));
            let on_perimeter = ((0..width).contains(&x) && (y == -1 || y == depth))
                || ((0..depth).contains(&y) && (x == -1 || x == width));
            if !on_perimeter || !approaches.insert((x, y)) {
                return Err(invalid(
                    "approaches must be distinct cardinal perimeter tiles",
                ));
            }
        }
    }
    Ok(())
}

fn check_direction_sockets(object: &CompiledObject) -> Result<(), ContentError> {
    for facing in Facing::ALL {
        if !object.supports(facing) {
            continue;
        }
        let footprint = object.footprint_at(facing);
        for (socket, resolved) in object
            .action_sockets
            .iter()
            .zip(object.sockets_at(0.0, 0.0, facing))
        {
            check_socket_bounds(&object.id, &socket.id, resolved.x, resolved.y, footprint)?;
        }
    }
    Ok(())
}

/// Taking the compiled objects rather than the authored ones is what
/// makes the last rule a real dangling-reference check: a placement can
/// only name something that survived object validation.
fn compile_lot(
    lot: LotFile,
    objects: &[CompiledObject],
    // The authored atlas NAME per compiled object, in the same order as
    // `objects`, because facing resolution is string arithmetic on the
    // name and the compiled object holds only the resolved index.
    sprite_names: &[String],
    foreground_sprite_names: &[Option<String>],
    sprite_index: &dyn Fn(&str) -> Option<usize>,
) -> Result<(CompiledLot, Vec<CompiledPortal>, Vec<CompiledCovering>), ContentError> {
    // A zero dimension is not merely odd; `TileGrid::new(0, h)` has no
    // walkable tile at all, so every agent on it silently never moves.
    // That is the shape of failure [D9] exists to convert into a build
    // error.
    if lot.width == 0 || lot.height == 0 {
        return Err(ContentError::EmptyLot {
            width: lot.width,
            height: lot.height,
        });
    }

    // [OS-grow]: the house stands in the lot's north-west corner.
    let house = match &lot.house {
        None => (lot.width, lot.height),
        Some(house) => {
            if house.width == 0
                || house.height == 0
                || house.width > lot.width
                || house.height > lot.height
            {
                return Err(ContentError::HouseOutsideLot {
                    width: house.width,
                    height: house.height,
                    lot_width: lot.width,
                    lot_height: lot.height,
                });
            }
            (house.width, house.height)
        }
    };
    let yard_look = compile_look("yard", lot.yard.as_ref())?;
    let street_look = compile_look("street", lot.street.as_ref())?;
    let coverings = compile_coverings(&lot.covering)?;
    // Carried out of here to the pack's own tail, so the lot's bytes do not
    // move ([FL-content]).

    if !lot.wall.is_empty() && !lot.wall_edge.is_empty() {
        return Err(ContentError::MixedWallArchitecture);
    }
    let mut wall_edges = Vec::with_capacity(lot.wall_edge.len());
    let mut edge_keys = BTreeSet::new();
    for authored in &lot.wall_edge {
        let invalid = || ContentError::WallEdgeOutOfBounds {
            axis: authored.axis,
            x: authored.x,
            y: authored.y,
            width: lot.width,
            height: lot.height,
        };
        let (Ok(x), Ok(y)) = (u32::try_from(authored.x), u32::try_from(authored.y)) else {
            return Err(invalid());
        };
        let edge = WallEdge {
            axis: authored.axis,
            x,
            y,
            doorway: authored.doorway,
        };
        if !edge.in_bounds(lot.width, lot.height) {
            return Err(invalid());
        }
        if !edge_keys.insert((edge.axis, x, y)) {
            return Err(ContentError::DuplicateWallEdge {
                axis: edge.axis,
                x,
                y,
            });
        }
        wall_edges.push(edge);
    }
    // [OS-grow]: the house is closed by content rather than by the lot's
    // edge. Every line between a house tile and a yard tile holds a wall or a
    // doorway: the east side where the house is narrower than the lot, the
    // south side where it is shorter.
    let east = (house.0 < lot.width)
        .then(|| (0..house.1).map(|y| (EdgeAxis::Vertical, house.0, y)))
        .into_iter()
        .flatten();
    let south = (house.1 < lot.height)
        .then(|| (0..house.0).map(|x| (EdgeAxis::Horizontal, x, house.1)))
        .into_iter()
        .flatten();
    if let Some((axis, x, y)) = east.chain(south).find(|line| !edge_keys.contains(line)) {
        return Err(ContentError::HouseNotClosed { axis, x, y });
    }

    let mut walls = Vec::with_capacity(lot.wall.len());
    // Membership is asked once per placement, so a set rather than a
    // scan over `walls`. Ordered, because nothing here may depend on
    // hash iteration order; see `CompiledInteraction::advertises`.
    let mut wall_tiles = BTreeSet::new();

    for wall in &lot.wall {
        // Both bounds, both axes, in one place. `u32::try_from` is what
        // rejects a negative coordinate; writing `wall.x as u32 <
        // lot.width` instead would wrap -1 to 4294967295 and reject it
        // for the wrong reason today, and accept it the day someone
        // authors a lot wider than 4 billion tiles.
        let (Ok(x), Ok(y)) = (u32::try_from(wall.x), u32::try_from(wall.y)) else {
            return Err(ContentError::WallOutOfBounds {
                x: wall.x,
                y: wall.y,
                width: lot.width,
                height: lot.height,
            });
        };
        if x >= lot.width || y >= lot.height {
            return Err(ContentError::WallOutOfBounds {
                x: wall.x,
                y: wall.y,
                width: lot.width,
                height: lot.height,
            });
        }
        walls.push((x, y));
        wall_tiles.insert((x, y));
    }

    let mut placements = Vec::with_capacity(lot.place.len());
    // What the footprint rules below need, collected as the placements are
    // resolved: the object's id for the messages, the tile it stands on, and
    // the rectangle that tile is the origin of. Declaration order is
    // preserved, which is what makes `FootprintsOverlap` name the earlier
    // object first rather than whichever one a map happened to yield.
    let mut rects: Vec<(String, (u32, u32), Footprint)> = Vec::with_capacity(lot.place.len());

    for place in &lot.place {
        // The object id is resolved FIRST, so a typo in the name is
        // reported as a typo rather than as whatever geometric
        // consequence it happens to have.
        let Some(index) = objects.iter().position(|o| o.id == place.object) else {
            return Err(ContentError::UnknownPlacedObject {
                object: place.object.clone(),
            });
        };

        // Finiteness before the bounds comparison, because every
        // comparison against NaN is false: `NaN < 0.0` and
        // `NaN >= width` are both false, so a NaN coordinate would sail
        // through an in-bounds check and land as a tile of 0 after the
        // cast.
        check_finite(place.x, &format!("placement x for '{}'", place.object))?;
        check_finite(place.y, &format!("placement y for '{}'", place.object))?;

        if place.x < 0.0
            || place.y < 0.0
            || place.x >= lot.width as f32
            || place.y >= lot.height as f32
        {
            return Err(ContentError::PlacementOutOfBounds {
                object: place.object.clone(),
                x: place.x,
                y: place.y,
                width: lot.width,
                height: lot.height,
            });
        }

        // Non-negative and below the width by the check above, so the
        // cast truncates towards zero, which for a non-negative value is
        // the floor: the tile the object stands in.
        let tile = (place.x as u32, place.y as u32);
        if wall_tiles.contains(&tile) {
            return Err(ContentError::PlacementOnWall {
                object: place.object.clone(),
                x: tile.0,
                y: tile.1,
            });
        }

        let definition = &objects[index];
        let facing = place
            .facing
            .as_deref()
            .map_or(Ok(definition.base_facing), |value| {
                Facing::from_suffix(value).ok_or_else(|| ContentError::UnknownFacing {
                    object: place.object.clone(),
                    facing: value.to_string(),
                })
            })?;
        let missing = |name: &str| ContentError::FacingSpriteMissing {
            object: place.object.clone(),
            facing: facing.suffix().to_string(),
            sprite: facing_sprite_name(name, definition.base_facing, facing),
        };
        let sprite = definition
            .facing_sprites
            .get(facing)
            .ok_or_else(|| missing(&sprite_names[index]))?;
        let foreground_sprite = foreground_sprite_names[index]
            .as_deref()
            .map(|name| {
                definition
                    .facing_foreground_sprites
                    .get(facing)
                    .ok_or_else(|| missing(name))
            })
            .transpose()?;
        let footprint = definition.footprint_at(facing);
        let action_sockets = definition.sockets_at(place.x, place.y, facing);
        rects.push((place.object.clone(), tile, footprint));
        placements.push(CompiledPlacement {
            object: ObjectDefId(index as u32),
            x: place.x,
            y: place.y,
            sprite,
            action_sockets,
            foreground_sprite,
            facing,
        });
    }

    // ---- [F5]: the three footprint rules -------------------------------
    //
    // Run in this order so that an author with two problems at once is told
    // about the more fundamental one. A rectangle running off the lot is
    // wrong on its own; an overlap needs two objects to agree they are wrong
    // together; and reachability is a property of the whole lot rather than
    // of any one placement. Reporting them the other way round would send
    // somebody to move a sofa when the real problem is that a bed is three
    // tiles wide.
    //
    // The origin tile itself is checked twice - once above by
    // `PlacementOutOfBounds` and `PlacementOnWall`, once here as the first
    // tile of the rectangle - and that is deliberate. The checks above report
    // the authored `f32` pair, which is the number in the file; these report
    // a TILE, which for anything wider than 1x1 is a number the author has to
    // derive. Two messages for two different mistakes, and the origin check
    // runs first so a 1x1 object never reports the derived one.
    let far_corner = |tile: (u32, u32), footprint: Footprint| -> Option<(u32, u32)> {
        // `checked_*` because these are authored numbers: `width = 4294967295`
        // is expressible in TOML, and a wrapping far corner would put the
        // rectangle behind its own origin and make every check below pass
        // vacuously. The `- 1` is because the origin tile is the FIRST of
        // `width`. The `checked_sub` cannot fail - `compile` rejects a zero
        // dimension before this runs - and is written this way so that a
        // future reordering is a `None` rather than a panic.
        Some((
            tile.0.checked_add(footprint.width.checked_sub(1)?)?,
            tile.1.checked_add(footprint.depth.checked_sub(1)?)?,
        ))
    };

    // Rule 2, both halves. Bounds for the whole rectangle before walls for
    // the whole rectangle, for the same "most fundamental first" reason: a
    // tile off the lot is not a tile that could hold a wall.
    let mut corners = Vec::with_capacity(rects.len());
    for (object, tile, footprint) in &rects {
        let out_of_bounds = |x: u32, y: u32| ContentError::FootprintOutOfBounds {
            object: object.clone(),
            x,
            y,
            width: lot.width,
            height: lot.height,
        };
        let Some(far) = far_corner(*tile, *footprint) else {
            return Err(out_of_bounds(tile.0, tile.1));
        };
        for y in tile.1..=far.1 {
            for x in tile.0..=far.0 {
                if x >= lot.width || y >= lot.height {
                    return Err(out_of_bounds(x, y));
                }
            }
        }
        for y in tile.1..=far.1 {
            for x in tile.0..=far.0 {
                if wall_tiles.contains(&(x, y)) {
                    return Err(ContentError::FootprintOnWall {
                        object: object.clone(),
                        x,
                        y,
                    });
                }
            }
        }
        for edge in wall_edges.iter().filter(|edge| !edge.doorway) {
            if edge.cells().iter().all(|&(x, y)| {
                x >= tile.0 as i32 && x <= far.0 as i32 && y >= tile.1 as i32 && y <= far.1 as i32
            }) {
                return Err(ContentError::FootprintSpansWallEdge {
                    object: object.clone(),
                    axis: edge.axis,
                    x: edge.x,
                    y: edge.y,
                });
            }
        }
        corners.push(far);
    }

    // Rule 1. `BTreeSet`/`BTreeMap` rather than the hash flavours for the
    // reason `CompiledInteraction::advertises` gives: nothing on the way to
    // the pack may depend on hash iteration order. Here it also decides which
    // tile a multi-tile overlap is reported at, so an unordered map would
    // make the error MESSAGE vary from build to build.
    let mut occupied: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (index, ((object, tile, _), far)) in rects.iter().zip(&corners).enumerate() {
        for y in tile.1..=far.1 {
            for x in tile.0..=far.0 {
                if let Some(previous) = occupied.insert((x, y), index) {
                    return Err(ContentError::FootprintsOverlap {
                        // `previous < index`, because placements are walked in
                        // declaration order, so `first` is always the one
                        // declared earlier.
                        first: rects[previous].0.clone(),
                        second: object.clone(),
                        x,
                        y,
                    });
                }
            }
        }
    }

    // Rule 3, and the one that pays for [F3]. Everything the walls and the
    // footprints between them make impassable, which is exactly what
    // `Sim::new_from_lot` will block.
    let mut blocked = wall_tiles.clone();
    blocked.extend(occupied.keys().copied());
    let grid = navigation_grid(lot.width, lot.height, &blocked, &wall_edges);

    // Every tile beside a rectangle that is inside the lot and walkable.
    // `i64` so a rectangle touching x = 0 can name the column before it
    // without wrapping.
    let approaches = |tile: (u32, u32), far: (u32, u32)| -> Vec<(u32, u32)> {
        let (x0, y0) = (tile.0 as i64, tile.1 as i64);
        let (x1, y1) = (far.0 as i64, far.1 as i64);
        let mut ring: Vec<(i64, i64)> = Vec::new();
        for x in x0..=x1 {
            ring.push((x, y0 - 1));
            ring.push((x, y1 + 1));
        }
        for y in y0..=y1 {
            ring.push((x0 - 1, y));
            ring.push((x1 + 1, y));
        }
        ring.into_iter()
            .map(|(x, y)| (x as u32, y as u32))
            .filter(|tile| !blocked.contains(tile))
            .filter(|&(x, y)| {
                // The shared interaction predicate rejects out-of-grid contacts
                // before adjacency arithmetic, including the ring's -1 edges.
                grid.can_interact_with_rect(
                    (x as i32, y as i32),
                    (tile.0 as i32, tile.1 as i32),
                    Footprint {
                        width: far.0 - tile.0 + 1,
                        depth: far.1 - tile.1 + 1,
                    },
                )
            })
            .collect()
    };

    // Half one, for every object, before half two for any of them: "this
    // object is walled in" and "the lot is split in two" are different
    // mistakes with different fixes, and the first is the more local.
    let mut approach_sets = Vec::with_capacity(rects.len());
    for ((object, tile, _), far) in rects.iter().zip(&corners) {
        let beside = approaches(*tile, *far);
        if beside.is_empty() {
            return Err(ContentError::NoWalkableApproach {
                object: object.clone(),
                x: tile.0,
                y: tile.1,
            });
        }
        approach_sets.push(beside);
    }

    // Half two: every approach tile has to be in ONE region, so a sim can
    // get from any object to any other. The flood fill starts at the first
    // walkable tile in the lot, which is where an agent-carrying lot will
    // have its earliest legal spawn, and is what makes "unreachable" a
    // statement about a fixed origin rather than about an arbitrary pair.
    //
    // A lot with no walkable tile at all reaches this with `root` at `None`,
    // and there is nothing to check: any object in it has already failed half
    // one, and a lot with no objects and no floor is a different problem that
    // no [F5] rule claims.
    // The front door, validated like a spawn tile: in bounds, standing
    // on floor rather than in a wall or a footprint, and connected to
    // the rest of the lot ([E4]). Bounds and blockage here; the
    // reachability half joins the flood fill below, where the bitmap
    // already exists.
    let mut portals = Vec::new();
    let front_door = match &lot.front_door {
        None => None,
        Some(door) => {
            let (Ok(x), Ok(y)) = (u32::try_from(door.x), u32::try_from(door.y)) else {
                return Err(ContentError::FrontDoorOutOfBounds {
                    x: door.x,
                    y: door.y,
                    width: lot.width,
                    height: lot.height,
                });
            };
            if x >= lot.width || y >= lot.height {
                return Err(ContentError::FrontDoorOutOfBounds {
                    x: door.x,
                    y: door.y,
                    width: lot.width,
                    height: lot.height,
                });
            }
            if blocked.contains(&(x, y)) {
                return Err(ContentError::FrontDoorBlocked { x, y });
            }
            if let Some(visual) = &door.visual {
                portals.push(compile_front_door_visual(
                    x,
                    y,
                    lot.width,
                    lot.height,
                    house,
                    &wall_edges,
                    visual,
                    &grid,
                    sprite_index,
                )?);
            }
            Some((x, y))
        }
    };

    let root = (0..lot.height)
        .flat_map(|y| (0..lot.width).map(move |x| (x, y)))
        .find(|tile| !blocked.contains(tile));
    if let Some(root) = root {
        let reached = flood_fill(lot.width, lot.height, &blocked, &wall_edges, root);
        let index_of = |x: u32, y: u32| (y as usize) * (lot.width as usize) + (x as usize);
        for ((object, _, _), beside) in rects.iter().zip(&approach_sets) {
            for &(x, y) in beside {
                if !reached[index_of(x, y)] {
                    return Err(ContentError::UnreachableApproach {
                        object: object.clone(),
                        x,
                        y,
                        root_x: root.0,
                        root_y: root.1,
                    });
                }
            }
        }
        // A door in a sealed pocket is the spawn-in-a-pocket failure
        // wearing the exit's costume: no rule about objects can see it,
        // and the symptom would be a worker pathing nowhere forever.
        if let Some((x, y)) = front_door {
            if !reached[index_of(x, y)] {
                return Err(ContentError::FrontDoorUnreachable {
                    x,
                    y,
                    root_x: root.0,
                    root_y: root.1,
                });
            }
        }
    }

    Ok((
        CompiledLot {
            width: lot.width,
            height: lot.height,
            walls,
            placements,
            front_door,
            wall_edges,
            house,
            yard_look,
            street_look,
        },
        portals,
        coverings,
    ))
}

#[allow(clippy::too_many_arguments)]
fn compile_front_door_visual(
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    house: (u32, u32),
    wall_edges: &[WallEdge],
    visual: &crate::schema::FrontDoorVisualDef,
    grid: &TileGrid,
    sprite_index: &dyn Fn(&str) -> Option<usize>,
) -> Result<CompiledPortal, ContentError> {
    let facing = match visual.facing.as_str() {
        "SE" => CompiledSocketFacing::PositiveX,
        "NW" => CompiledSocketFacing::NegativeX,
        "SW" => CompiledSocketFacing::PositiveY,
        "NE" => CompiledSocketFacing::NegativeY,
        facing => {
            return Err(ContentError::UnknownFrontDoorFacing {
                facing: facing.to_string(),
            });
        }
    };

    let on_positive_x = x == width - 1;
    let on_negative_x = x == 0;
    let on_positive_y = y == height - 1;
    let on_negative_y = y == 0;
    let edge_count = [on_positive_x, on_negative_x, on_positive_y, on_negative_y]
        .into_iter()
        .filter(|on_edge| *on_edge)
        .count();
    if edge_count > 1 {
        return Err(ContentError::FrontDoorNotOnUniqueEdge {
            x,
            y,
            width,
            height,
        });
    }

    let (expected, expected_name, default_entry) = if edge_count == 0 {
        // [OS-door]: on no edge of the lot, the door stands on the house's
        // outside wall. It faces south-east, the tile across its line is
        // yard, and the line is a doorway. Only south-east: the house stands
        // in the lot's north-west corner, so a door facing north-west or
        // north-east has no yard across it, and one facing south-west would
        // stand on a horizontal line, which has no door art.
        let inside = x < house.0 && y < house.1;
        let across_is_yard = x + 1 >= house.0;
        let doorway = wall_edges.iter().any(|edge| {
            edge.axis == EdgeAxis::Vertical && edge.x == x + 1 && edge.y == y && edge.doorway
        });
        if facing != CompiledSocketFacing::PositiveX || !inside || !across_is_yard || !doorway {
            return Err(ContentError::FrontDoorNotOutside { x, y });
        }
        (CompiledSocketFacing::PositiveX, "SE", (x - 1, y))
    } else if on_positive_x {
        (CompiledSocketFacing::PositiveX, "SE", (x - 1, y))
    } else if on_negative_x {
        (CompiledSocketFacing::NegativeX, "NW", (x + 1, y))
    } else if on_positive_y {
        (CompiledSocketFacing::PositiveY, "SW", (x, y - 1))
    } else {
        (CompiledSocketFacing::NegativeY, "NE", (x, y + 1))
    };
    if facing != expected {
        return Err(ContentError::FrontDoorFacingMismatch {
            x,
            y,
            facing: visual.facing.clone(),
            expected: expected_name.to_string(),
        });
    }

    let inward = match &visual.entry {
        None => default_entry,
        Some(entry) => {
            let in_bounds = entry.x >= 0
                && entry.y >= 0
                && (entry.x as u32) < width
                && (entry.y as u32) < height;
            let cardinally_adjacent = (i64::from(entry.x) - i64::from(x)).abs()
                + (i64::from(entry.y) - i64::from(y)).abs()
                == 1;
            if !in_bounds || !cardinally_adjacent {
                return Err(ContentError::InvalidFrontDoorEntry {
                    door_x: x,
                    door_y: y,
                    x: entry.x,
                    y: entry.y,
                    width,
                    height,
                });
            }
            (entry.x as u32, entry.y as u32)
        }
    };
    if !grid.can_step((x as i32, y as i32), (inward.0 as i32, inward.1 as i32)) {
        return Err(ContentError::FrontDoorEntryBlocked {
            x: inward.0,
            y: inward.1,
        });
    }

    let hinge = match visual.hinge.as_str() {
        "left" => CompiledPortalHinge::Left,
        "right" => CompiledPortalHinge::Right,
        hinge => {
            return Err(ContentError::UnknownFrontDoorHinge {
                hinge: hinge.to_string(),
            });
        }
    };
    let resolve_sprite = |role: &str, sprite: &str| {
        sprite_index(sprite)
            .map(|index| index as u32)
            .ok_or_else(|| ContentError::UnknownFrontDoorSprite {
                role: role.to_string(),
                sprite: sprite.to_string(),
            })
    };

    Ok(CompiledPortal {
        position: (x, y),
        inward,
        facing,
        hinge,
        frame_sprite: resolve_sprite("frame", &visual.frame_sprite)?,
        closed_sprite: resolve_sprite("closed", &visual.closed_sprite)?,
        ajar_sprite: resolve_sprite("ajar", &visual.ajar_sprite)?,
        open_sprite: resolve_sprite("open", &visual.open_sprite)?,
    })
}

/// Build the same occupancy and boundary rules used by runtime navigation.
fn navigation_grid(
    width: u32,
    height: u32,
    blocked: &BTreeSet<(u32, u32)>,
    wall_edges: &[WallEdge],
) -> TileGrid {
    let mut grid = TileGrid::new(width as usize, height as usize);
    for &(x, y) in blocked {
        grid.set_blocked(x as usize, y as usize, true);
    }
    for edge in wall_edges {
        let [from, to] = edge.cells();
        grid.set_edge_blocked(from, to, !edge.doorway);
    }
    grid
}

/// Which tiles are reachable from `root` by four-way movement over the
/// unblocked tiles, as a `width * height` row-major bitmap.
///
/// Four-way rather than eight, matching `TileGrid::NEIGHBOURS`: a diagonal
/// flood fill would call two rooms connected through a corner that no sim
/// can actually walk through, which is the reachability check passing for a
/// reason the simulation does not share.
///
/// Iterative rather than recursive. A 14x10 lot would recurse fine, but the
/// depth is bounded by the tile count and a lot is authored content that
/// nothing caps, so a deep lot would blow the build script's stack.
fn flood_fill(
    width: u32,
    height: u32,
    blocked: &BTreeSet<(u32, u32)>,
    wall_edges: &[WallEdge],
    root: (u32, u32),
) -> Vec<bool> {
    let grid = navigation_grid(width, height, blocked, wall_edges);
    let (w, h) = (width as usize, height as usize);
    let mut reached = vec![false; w * h];
    let index_of = |x: u32, y: u32| (y as usize) * w + (x as usize);
    let mut stack = vec![root];
    reached[index_of(root.0, root.1)] = true;

    // Every push marks its tile reached first, so correct code pushes each
    // tile at most once and this counter can never pass the tile count.
    // The bound exists because this loop RUNS INSIDE THE BUILD: build.rs
    // compiles the shipped content, so an unbounded revisit here is not a
    // slow test but a build that never returns. Exactly that happened -
    // mutating the `reached[index] ||` guard below into `&&` un-gates
    // revisits, and the mutant burned a full CI build-timeout (and, before
    // that timeout existed, entire runner-reclaimed jobs) instead of
    // failing anything. A hang is always a weaker signal than an assertion
    // ([L15] rule 4), so the loop carries its own bound, the same shape as
    // SimRng::draw_below_bound and roll_wander_path.
    let mut pushed = 1usize;

    while let Some((x, y)) = stack.pop() {
        for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x as i64 + dx, y as i64 + dy);
            if nx < 0 || ny < 0 || nx >= width as i64 || ny >= height as i64 {
                continue;
            }
            let next = (nx as u32, ny as u32);
            let index = index_of(next.0, next.1);
            if reached[index] || !grid.can_step((x as i32, y as i32), (nx as i32, ny as i32)) {
                continue;
            }
            reached[index] = true;
            pushed += 1;
            assert!(
                pushed <= reached.len(),
                "flood_fill pushed more tiles than the lot holds; a tile \
                 is being revisited, which marking-before-push makes \
                 impossible in correct code"
            );
            stack.push(next);
        }
    }

    // The counter is the bound's only witness, so it must be observable on
    // CORRECT runs too: without this, `pushed += 1` mutated into a no-op
    // (`*= 1`) leaves the bound above comparing 1 against the tile count
    // forever - a guard that can be silently disabled is behaviour nothing
    // constrains, which is the exact disease the mutation gate exists to
    // catch. Marking-before-push makes pushes and marked tiles the same
    // events, so the two counts are equal by construction, and any drift
    // in the counter's arithmetic fails every test that reaches here.
    assert_eq!(
        pushed,
        reached.iter().filter(|r| **r).count(),
        "flood_fill's push counter disagrees with the reached bitmap"
    );

    reached
}

#[cfg(test)]
mod tests {
    /// `compile` with no personalities and no household, which is the
    /// state every fixture predating M2c was written in. An empty
    /// household is legal content - a furnished lot with nobody home -
    /// so these fixtures stay statements about the thing each names
    /// rather than about people.
    fn compile_bare(
        needs: NeedsFile,
        objects: ObjectsFile,
        lot: LotFile,
        atlas: AtlasFile,
        tuning: TuningFile,
    ) -> Result<ContentPack, ContentError> {
        compile(
            needs,
            objects,
            lot,
            atlas,
            tuning,
            PersonalitiesFile { archetype: vec![] },
            HouseholdFile { sim: vec![] },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile { chain: vec![] },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
    }

    // `super::*` already supplies ContentError, NeedsFile, ObjectsFile,
    // NeedId and NEED_COUNT. Only the types production code does not
    // name are imported here.
    use super::*;
    use crate::schema::{
        ActionSocketDef, ArchetypeDef, AtlasSpriteDef, CareerDef, CareerLevelDef, CircadianFile,
        DispositionDef, FrontDoorVisualDef, HouseholdSimDef, InteractionDef, NeedDef, ObjectDef,
        PlacementDef, SkillDef, TraitDef, VisualDef, VoiceClipDef, WallDef,
    };

    /// The atlas every test compiles against.
    ///
    /// Six sprites in an order chosen so that no object's sprite index
    /// equals its own position in the object list, and so that the sim's
    /// is neither 0 nor last. `three_objects` declares fridge, bed, sink
    /// at positions 0, 1, 2 and they resolve to 2, 3, 4 here. Without
    /// that offset a resolver that returned the object's own position, or
    /// zero, would satisfy every assertion below - [L29] in the atlas's
    /// costume.
    fn test_atlas() -> AtlasFile {
        AtlasFile {
            sprite: [
                "couch_art",
                SIM_SPRITE,
                "fridge_art",
                "bed_art",
                "sink_art",
                "bed_foreground",
                "door_frame",
                "door_closed",
                "door_ajar",
                "door_open",
            ]
            .iter()
            .map(|name| AtlasSpriteDef {
                name: (*name).to_string(),
            })
            .collect(),
        }
    }

    /// The index `test_atlas` gives a sprite, so the expectations below
    /// read off the fixture rather than restating it.
    fn atlas_index(name: &str) -> u32 {
        test_atlas()
            .sprite
            .iter()
            .position(|s| s.name == name)
            .expect("the fixture atlas must hold this sprite") as u32
    }

    /// A decay rate that differs per need. `0.1` everywhere would let a
    /// compile step that wrote every rate into slot 0 pass unnoticed.
    fn distinct_decay(id: NeedId) -> f32 {
        (id.index() as f32 + 1.0) / 10.0
    }

    /// Regenerated only when the pack format changes on purpose. See
    /// `a_compiled_pack_serialises_to_a_stable_golden_vector`.
    ///
    /// Annotated because an opaque byte blob is a vector nobody can
    /// review. Three annotations matter: the decay block, which is in
    /// index order while the fixture declares it in reverse; the advert
    /// block, which is in index order while the fixture's map iterates it
    /// by name; and the wall block, which is in DECLARATION order while
    /// the fixture declares it out of sorted order.
    ///
    /// The tuning block was APPENDED when `content/tuning.toml` arrived,
    /// deliberately: `ContentPack` grew a field at the end, so every
    /// earlier block above kept its offset and stayed reviewable against
    /// the annotations it already had.
    ///
    /// **Habituation broke that discipline and this vector was regenerated
    /// rather than patched.** Its three knobs were inserted in the MIDDLE of
    /// `Tuning`, next to the other behaviour knobs where a designer will look
    /// for them, which shifts every tuning byte after them. Grouping won over
    /// append-only here because the annotations above only cover the object,
    /// lot and atlas blocks, and those are unaffected - the whole cost was 12
    /// bytes of tuning moving, which is exactly what this test exists to
    /// report. Regenerated from the failing assertion, not hand-edited.
    ///
    /// **Footprints moved it twice over, for two independent and both
    /// deliberate reasons.** `CompiledObject` gained a `footprint`, appended
    /// after `interactions` so nothing before it shifts - that is the
    /// `1, 1` immediately after the `15, 1` duration and slots on row 7, the
    /// fixture object's default 1x1. And `distinct_lot`'s second wall moved
    /// from `(3, 2)` to `(4, 2)`, which is the `4, 2` two bytes later; see
    /// that fixture for why, because the reason is a rule doing its job
    /// rather than a fixture being tidied.
    ///
    /// **Interaction labels moved it once more, by exactly one appended
    /// block, and this was regenerated from the failing assertion rather
    /// than hand-edited.** `CompiledInteraction` gained a `label` after
    /// `slots`, so every byte up to and including the `15, 1` duration and
    /// slots pair on row 7 kept its offset, and what follows it is new:
    /// `15` for the string's length and then `Eat standing up` in ASCII,
    /// ending `117, 112` on row 8. The `1, 1` immediately after that is the
    /// object's default 1x1 footprint, unmoved and still the next block,
    /// which is what the append discipline buys. 134 bytes to 146.
    ///
    /// The label is a DECLARED one rather than the id fallback - see
    /// `snack_advertising_three_needs` - so these bytes also pin that the
    /// author's wording, and not `grab_snack`, is what reaches the pack.
    ///
    /// **Skills moved it by nine bytes, both appended ([SK-model],
    /// [SK-content] in `docs/specs/2026-10-05-skills.md`).** `Tuning` gained
    /// `skill_level_cost` and `skill_level_growth` after `domestic`, so the
    /// eight bytes `0, 0, 176, 61, 0, 0, 172, 63` (0.0859375 and 1.34375)
    /// sit between the `domestic` byte and the nine empty fields before the
    /// sleep tag; and `ContentPack` gained `skills`, the final empty byte.
    /// Every byte before the ladder kept its offset. 480 bytes to 489.
    ///
    /// **Overdoing moved it by twenty bytes, all appended to `Tuning`
    /// ([OD-content] in `docs/specs/2026-10-06-overdoing-it.md`).** The five
    /// floats 3.25, 1.125, 17.5, 2.75 and 22.5 follow the ladder, on their
    /// own row, in declaration order. Every byte up to and including the
    /// ladder kept its offset. 489 bytes to 509.
    ///
    /// **The calendar moved it by one byte, appended to `Tuning`
    /// ([CAL-week] in `docs/specs/2026-10-06-calendar.md`).** `first_weekday`
    /// is a `u8`, one raw byte, and the fixture's 4 sits on its own row after
    /// the overdoing floats. Careers add nothing here because the fixture
    /// compiles none. Every byte up to and including the overdoing floats
    /// kept its offset. 509 bytes to 510.
    ///
    /// **Object affinities moved it by twenty-six bytes, all appended
    /// ([OA-kinds] and [OA-values] in
    /// `docs/specs/2026-10-06-object-affinities.md`).** `Tuning` gained seven
    /// knobs after `first_weekday`, on their own row: the floats 0.6875,
    /// 0.296875, 10.5 and 3.125, the cap 27 as a one-byte varint, and the
    /// floats 14.5 and 0.0234375. `ContentPack` gained `affinities` after
    /// `skills`, the final empty byte; the fixture declares no kind. Every byte
    /// up to and including `first_weekday` kept its offset. 510 bytes to 536.
    ///
    /// **The trait bands moved it by eight bytes, appended to `Tuning`
    /// ([TL-affinity], read at spawn by [OA-values]).** `affinity_loves_from`
    /// and `affinity_hates_to` follow the seven affinity knobs, on their own
    /// row: the fixture's floats 1.46875 and 0.28125. Every byte up to and
    /// including the affinity knobs kept its offset. 536 bytes to 544.
    ///
    /// **The word bands and the mild trait value moved it by twelve bytes,
    /// appended to `Tuning` ([OA-hud] and [OA-values]).**
    /// `affinity_band_loves`, `affinity_band_likes` and
    /// `affinity_from_mild_trait` follow the trait bands, on their own row:
    /// the fixture's floats 0.5625, 0.1875 and 0.34375. Every byte up to and
    /// including the trait bands kept its offset. 544 bytes to 556.
    ///
    /// **The communal hatred chance moved the live layout by four bytes,
    /// appended to `Tuning` after the need-interaction balance values
    /// (communal affinity, issue 257).** The frozen witnesses below predate
    /// it; their conversions reconstruct the shipped 0.35, which the live
    /// fixture also carries, so what they decode to is unchanged.
    ///
    /// **The burnt-meal knobs moved the live layout by fourteen more bytes,
    /// appended after the communal chance (burnt meals, issue 243):** three
    /// floats and a varint tick count. The witnesses reconstruct the shipped
    /// 0.12, 0.002, 10.0 and 240, which the live fixture also carries.
    ///
    /// **The fight knobs moved it by eighteen more, appended after the
    /// burnt-meal knobs (fights, issue 248):** four floats and a varint tick
    /// count. The witnesses reconstruct the shipped -0.9, 0.01, 0.1, 12.0
    /// and 480, which the live fixture also carries.
    ///
    /// **The land knobs moved it by four more, appended after the fight
    /// knobs (land expansion, issue 254):** three varints, 10, 15000 and 15,
    /// which the witnesses reconstruct and the live fixture also carries.
    ///
    /// **The season knobs moved it by fifty more, appended after the career
    /// knobs (seasons, issue 251; [SEA-year] and [SEA-yard] in
    /// `docs/specs/2026-10-17-seasons.md`):** the varint 7, the byte 0 and
    /// twelve floats for the four yard looks, which the witnesses
    /// reconstruct and the live fixture also carries. The frozen bytes
    /// below do not change.
    #[rustfmt::skip]
    // Relationship tuning, shared activities and bed-place metadata remain intact.
    // Classification None and an empty physical-seat vector append two zero bytes
    // to the sole object, before the following pack fields. Save structure is unchanged.
    // Owned-book false and Exclusive append two bytes to the interaction;
    // shelf capacity0 appends one byte to the object. Empty books and absent
    // reading tuning append two bytes to the pack. Save bytes and the explicit
    // compatibility fingerprint are unchanged.
    const PRE_NEEDS_GOLDEN_PACK_BYTES: &[u8] = &[
        205, 204, 204, 61, 205, 204, 76, 62, 154, 153, 153, 62, 205, 204, 204, 62, 0, 0, 0, 63,
        154, 153, 25, 63, 51, 51, 51, 63, 1, 6, 102, 114, 105, 100, 103, 101, 6, 70, 114, 105,
        100, 103, 101, 2, 1, 10, 103, 114, 97, 98, 95, 115, 110, 97, 99, 107, 3, 0, 0, 0,
        12, 66, 1, 0, 0, 64, 64, 6, 0, 0, 160, 64, 15, 1, 15, 69, 97, 116, 32, 115,
        116, 97, 110, 100, 105, 110, 103, 32, 117, 112, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0,
        0, 0, 0, 0, 1, 1, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 1, 5, 3, 2, 4, 2, 1, 0, 1, 0, 0, 0, 32, 64, 0, 0, 160, 63, 2,
        0, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0, 0, 0, 128, 63, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 128, 63, 0, 0, 0, 0, 0, 0, 128, 62, 0, 0, 0, 63, 0,
        0, 0, 62, 9, 6, 0, 0, 160, 62, 10, 215, 35, 59, 0, 0, 32, 63, 0, 0, 64,
        63, 3, 172, 2, 7, 11, 13, 0, 0, 192, 62, 0, 0, 64, 62, 0, 0, 64, 61, 0,
        0, 80, 63, 0, 0, 224, 63, 0, 0, 184, 65, 154, 153, 25, 63, 0, 0, 0, 60, 19,
        0, 0, 192, 62, 29, 0, 0, 208, 62, 23, 5, 0, 0, 32, 62, 0, 0, 96, 62, 144,
        28, 216, 4, 224, 93, 0, 0, 160, 64, 0, 0, 240, 65, 216, 4, 0, 0, 0, 191, 0,
        0, 160, 65, 0, 0, 32, 66, 0, 0, 140, 66, 0, 0, 200, 65, 0, 0, 64, 65, 0,
        0, 160, 65, 0, 0, 240, 65, 0, 0, 112, 65, 0, 0, 128, 64, 205, 204, 204, 61, 205,
        204, 76, 61, 0, 0, 0, 64, 0, 0, 240, 65, 0, 0, 112, 65, 205, 204, 204, 60, 0,
        0, 128, 63, 10, 215, 163, 59, 205, 204, 76, 62, 143, 194, 245, 61, 0, 0, 160, 64, 95,
        112, 137, 48, 205, 204, 204, 62, 0, 10, 215, 163, 60, 5, 205, 204, 204, 61, 30, 0, 0,
        64, 63, 50, 0, 0, 128, 63, 70, 51, 51, 179, 63, 100, 0, 0, 0, 64, 205, 204, 76,
        62, 51, 51, 179, 62, 102, 102, 230, 62, 10, 215, 35, 60, 0, 0, 128, 62, 205, 204, 204,
        61, 154, 153, 25, 62, 0, 0, 0, 0, 0, 0, 32, 65, 0, 0, 0, 0, 205, 204, 76,
        190, 0, 0, 128, 64, 0, 0, 0, 0, 0, 0, 0, 0, 30, 10, 0, 0, 160, 64, 0,
        0, 0, 176, 61, 0, 0, 172, 63,
        0, 0, 80, 64, 0, 0, 144, 63, 0, 0, 140, 65, 0, 0, 48, 64, 0, 0, 180, 65,
        4,
        0, 0, 48, 63, 0, 0, 152, 62, 0, 0, 40, 65, 0, 0, 72, 64, 27, 0, 0, 104, 65, 0, 0, 192, 60,
        0, 0, 188, 63, 0, 0, 144, 62,
        0, 0, 16, 63, 0, 0, 64, 62, 0, 0, 176, 62,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 115, 108, 101, 101, 112, 0, 0, 0, 0, 0, 0,
    ];

    const GOLDEN_PACK_BYTES: &[u8] = &[
        205, 204, 204, 61, 205, 204, 76, 62, 154, 153, 153, 62, 205, 204, 204, 62, 0, 0, 0, 63,
        154, 153, 25, 63, 51, 51, 51, 63, 1, 6, 102, 114, 105, 100, 103, 101, 6, 70, 114, 105, 100,
        103, 101, 2, 1, 10, 103, 114, 97, 98, 95, 115, 110, 97, 99, 107, 3, 0, 0, 0, 12, 66, 1, 0,
        0, 64, 64, 6, 0, 0, 160, 64, 15, 1, 15, 69, 97, 116, 32, 115, 116, 97, 110, 100, 105, 110,
        103, 32, 117, 112, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 1, 2, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 5, 3, 2, 4, 2, 1, 0, 1, 0, 0, 0, 32, 64, 0, 0, 160,
        63, 2, 0, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0, 0, 0, 128, 63, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128,
        63, 0, 0, 0, 0, 0, 0, 128, 62, 0, 0, 0, 63, 0, 0, 0, 62, 9, 6, 0, 0, 160, 62, 10, 215, 35,
        59, 0, 0, 32, 63, 0, 0, 64, 63, 3, 172, 2, 7, 11, 13, 0, 0, 192, 62, 0, 0, 64, 62, 0, 0,
        64, 61, 0, 0, 80, 63, 0, 0, 224, 63, 0, 0, 184, 65, 154, 153, 25, 63, 0, 0, 0, 60, 19, 0,
        0, 192, 62, 29, 0, 0, 208, 62, 23, 5, 0, 0, 32, 62, 0, 0, 96, 62, 144, 28, 216, 4, 224, 93,
        0, 0, 160, 64, 0, 0, 240, 65, 216, 4, 0, 0, 0, 191, 0, 0, 160, 65, 0, 0, 32, 66, 0, 0, 140,
        66, 0, 0, 200, 65, 0, 0, 64, 65, 0, 0, 160, 65, 0, 0, 240, 65, 0, 0, 112, 65, 0, 0, 128,
        64, 205, 204, 204, 61, 205, 204, 76, 61, 0, 0, 0, 64, 0, 0, 240, 65, 0, 0, 112, 65, 205,
        204, 204, 60, 0, 0, 128, 63, 10, 215, 163, 59, 205, 204, 76, 62, 143, 194, 245, 61, 0, 0,
        160, 64, 95, 112, 137, 48, 205, 204, 204, 62, 0, 10, 215, 163, 60, 5, 205, 204, 204, 61,
        30, 0, 0, 64, 63, 50, 0, 0, 128, 63, 70, 51, 51, 179, 63, 100, 0, 0, 0, 64, 205, 204, 76,
        62, 51, 51, 179, 62, 102, 102, 230, 62, 10, 215, 35, 60, 0, 0, 128, 62, 205, 204, 204, 61,
        154, 153, 25, 62, 0, 0, 0, 0, 0, 0, 32, 65, 0, 0, 0, 0, 205, 204, 76, 190, 0, 0, 128, 64,
        0, 0, 0, 0, 0, 0, 0, 0, 30, 10, 0, 0, 160, 64, 0, 0, 0, 176, 61, 0, 0, 172, 63, 0, 0, 80,
        64, 0, 0, 144, 63, 0, 0, 140, 65, 0, 0, 48, 64, 0, 0, 180, 65, 4, 0, 0, 48, 63, 0, 0, 152,
        62, 0, 0, 40, 65, 0, 0, 72, 64, 27, 0, 0, 104, 65, 0, 0, 192, 60, 0, 0, 188, 63, 0, 0, 144,
        62, 0, 0, 16, 63, 0, 0, 64, 62, 0, 0, 176, 62, 0, 0, 32, 66, 97, 11, 182, 60, 143, 194,
        245, 61, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 115, 108, 101, 101, 112, 0, 0, 0, 0, 0, 0,
    ];

    /// The object tests are about objects, so they compile against a lot
    /// with room for nothing in it. The lot tests below build their own.
    fn compile_objects(
        needs: NeedsFile,
        objects: ObjectsFile,
    ) -> Result<ContentPack, ContentError> {
        compile_all(needs, objects, full_tuning())
    }

    /// The three-way version, for the two tests that have to vary the
    /// needs file and the tuning file in the same compilation.
    fn compile_all(
        needs: NeedsFile,
        objects: ObjectsFile,
        tuning: TuningFile,
    ) -> Result<ContentPack, ContentError> {
        compile_bare(needs, objects, bare_lot(), test_atlas(), tuning)
    }

    fn bare_lot() -> LotFile {
        LotFile {
            wall_edge: vec![],
            house: None,
            yard: None,
            street: None,
            covering: Vec::new(),
            width: 1,
            height: 1,
            wall: Vec::new(),
            place: Vec::new(),
            front_door: None,
        }
    }

    /// A lot whose every number is distinguishable from every other:
    /// non-square, walls declared out of sorted order, and a placement
    /// on fractional coordinates whose tile is neither `(0, 0)` nor
    /// either wall.
    ///
    /// **The second wall moved from `(3, 2)` to `(4, 2)` when footprints
    /// arrived, and it moved because [F5] rule 3 rejected the old one.** With
    /// `(1, 0)` walled, `(3, 2)` walled and the fridge's own tile `(2, 1)`
    /// now impassable, a 5x3 lot splits into two regions of six tiles each -
    /// and the fridge's approach tiles land in both, `(1, 1)` and `(2, 2)` on
    /// one side and `(2, 0)` and `(3, 1)` on the other. That is precisely the
    /// doorway-seal failure the rule exists to catch, arriving unprompted in
    /// a fixture nobody wrote to demonstrate it, which is the strongest
    /// evidence available that the rule has teeth. `(4, 2)` leaves the same
    /// asymmetries in place - still out of sorted order relative to
    /// `(1, 0)`, still the far corner - and leaves the lot connected through
    /// row 2.
    fn distinct_lot() -> LotFile {
        LotFile {
            wall_edge: vec![],
            house: None,
            yard: None,
            street: None,
            covering: Vec::new(),
            width: 5,
            height: 3,
            wall: vec![WallDef { x: 4, y: 2 }, WallDef { x: 1, y: 0 }],
            place: vec![PlacementDef {
                object: "fridge".into(),
                x: 2.5,
                y: 1.25,
                facing: None,
            }],
            front_door: None,
        }
    }

    /// `distinct_lot` with `mutate` applied, for the rejection tests.
    fn lot_where(mutate: impl FnOnce(&mut LotFile)) -> LotFile {
        let mut lot = distinct_lot();
        mutate(&mut lot);
        lot
    }

    /// Three objects, so a placement resolving to index 0 is
    /// distinguishable from a placement resolving correctly. `fridge`
    /// stays first because `one_object` and the golden vector both
    /// assume it.
    fn three_objects() -> ObjectsFile {
        ObjectsFile {
            category: vec![],
            object_type: vec![],
            action_template: vec![],
            model: vec![],
            colourway: Vec::new(),
            affinity: Vec::new(),
            object: ["fridge", "bed", "sink"]
                .iter()
                .map(|id| ObjectDef {
                    bill_daily: Vec::new(),
                    indoor_only: false,
                    default_action: None,
                    cooking_front: None,
                    shelf_capacity: 0,
                    shelf_access: vec![],
                    metadata: None,
                    seat: vec![],
                    sleep_place: Vec::new(),
                    seat_comfort_per_tick: 0.,
                    roles: vec![],
                    action_socket: vec![],
                    id: (*id).to_string(),
                    name: id.to_uppercase(),
                    presentation: None,
                    sprite: format!("{id}_art"),
                    foreground_sprite: None,
                    base_facing: None,
                    // Every fixture in this module is 1x1 unless it is about
                    // footprints, and the footprint tests below build their own
                    // objects. Widening one here would silently change what
                    // `placements_resolve_to_the_declared_object_index` and the
                    // golden vector are looking at, and the first symptom would
                    // be an overlap error in a test about index resolution.
                    footprint: Footprint::SINGLE,
                    interaction: vec![snack()],
                    price: None,
                })
                .collect(),
        }
    }

    /// Valid tuning, with every knob a different value.
    ///
    /// Shared values would let a field written into the wrong slot pass
    /// unnoticed, which is [L29] in the tuning file's costume, and the
    /// golden vector below reads these bytes directly. The floats are
    /// all exact in binary32 so the assertions can be equalities.
    ///
    /// `idle_threshold` is deliberately BELOW `action_threshold` rather
    /// than equal to it, so `rejects_an_idle_threshold_above_the_action_threshold`
    /// has somewhere to move it to on either side of the boundary.
    ///
    /// The decay table is the exception: it is UNIFORM here, so a compile
    /// step that wrote every rate into one slot would pass. That is what
    /// `distinct_tuning` below exists for, and keeping the two apart is
    /// what lets every other test in this module ignore decay entirely.
    fn full_tuning() -> TuningFile {
        TuningFile {
            company_mood: crate::pack::CompanyMoodTuning::HISTORICAL,
            hobby_mood: crate::pack::HobbyMoodTuning::HISTORICAL,
            illness: crate::schema::IllnessTuningDef {
                roll_minute: 0,
                kinds: Vec::new(),
                sick_day_score_share: 0.5,
            },
            reading: None,
            choice_comfort_temperature: 1.0,
            choice_exploration: 0.005,
            choice_comfort_exploration: 0.20,
            leisure_appeal: 0.12,
            survival_risk_penalty: 5.0,
            choice_probability_floor: 0.000000001,
            wander_pause_variance: 0.4,
            self_preservation_curve: [
                (0, 0.02),
                (5, 0.10),
                (30, 0.75),
                (50, 1.0),
                (70, 1.4),
                (100, 2.0),
            ],

            relationships: crate::RelationshipTuning::default(),

            need_interactions: crate::NeedInteractionTuning::default(),
            // Equal to what the frozen witnesses reconstruct, so the golden
            // vector's conversion check still compares like with like.
            hated_communal_chance: crate::Tuning::SHIPPED_HATED_COMMUNAL_CHANCE,
            burn_chance_novice: crate::Tuning::SHIPPED_BURN_CHANCE_NOVICE,
            burn_chance_master: crate::Tuning::SHIPPED_BURN_CHANCE_MASTER,
            burnt_meal_mood_penalty: crate::Tuning::SHIPPED_BURNT_MEAL_MOOD_PENALTY,
            burnt_meal_mood_ticks: crate::Tuning::SHIPPED_BURNT_MEAL_MOOD_TICKS,
            fight_affinity_threshold: crate::Tuning::SHIPPED_FIGHT_AFFINITY_THRESHOLD,
            fight_chance_per_tick: crate::Tuning::SHIPPED_FIGHT_CHANCE_PER_TICK,
            fight_relationship_loss: crate::Tuning::SHIPPED_FIGHT_RELATIONSHIP_LOSS,
            fight_mood_penalty: crate::Tuning::SHIPPED_FIGHT_MOOD_PENALTY,
            fight_mood_ticks: crate::Tuning::SHIPPED_FIGHT_MOOD_TICKS,
            land_strip_depth: crate::Tuning::SHIPPED_LAND_STRIP_DEPTH,
            land_price_cents: crate::Tuning::SHIPPED_LAND_PRICE_CENTS,
            land_price_step_cents: crate::Tuning::SHIPPED_LAND_PRICE_STEP_CENTS,
            career_review_noise: crate::Tuning::SHIPPED_CAREER_REVIEW_NOISE,
            career_poor_threshold: crate::Tuning::SHIPPED_CAREER_POOR_THRESHOLD,
            career_good_threshold: crate::Tuning::SHIPPED_CAREER_GOOD_THRESHOLD,
            career_fire_base: crate::Tuning::SHIPPED_CAREER_FIRE_BASE,
            career_demote_base: crate::Tuning::SHIPPED_CAREER_DEMOTE_BASE,
            career_promote_base: crate::Tuning::SHIPPED_CAREER_PROMOTE_BASE,
            career_raise_base: crate::Tuning::SHIPPED_CAREER_RAISE_BASE,
            career_search_tick: crate::Tuning::SHIPPED_CAREER_SEARCH_TICK,
            career_search_chance: crate::Tuning::SHIPPED_CAREER_SEARCH_CHANCE,
            career_change_fit: crate::Tuning::SHIPPED_CAREER_CHANGE_FIT,
            career_change_gap: crate::Tuning::SHIPPED_CAREER_CHANGE_GAP,
            career_change_chance: crate::Tuning::SHIPPED_CAREER_CHANGE_CHANCE,
            career_satisfaction_rate: crate::Tuning::SHIPPED_CAREER_SATISFACTION_RATE,
            career_job_misery: crate::Tuning::SHIPPED_CAREER_JOB_MISERY,
            career_job_joy: crate::Tuning::SHIPPED_CAREER_JOB_JOY,
            career_misery_satisfaction: crate::Tuning::SHIPPED_CAREER_MISERY_SATISFACTION,
            career_mood_joy: crate::Tuning::SHIPPED_CAREER_MOOD_JOY,
            career_mood_misery: crate::Tuning::SHIPPED_CAREER_MOOD_MISERY,
            career_mood_warned: crate::Tuning::SHIPPED_CAREER_MOOD_WARNED,
            career_mood_promoted: crate::Tuning::SHIPPED_CAREER_MOOD_PROMOTED,
            career_mood_raise: crate::Tuning::SHIPPED_CAREER_MOOD_RAISE,
            career_mood_demoted: crate::Tuning::SHIPPED_CAREER_MOOD_DEMOTED,
            career_mood_fired: crate::Tuning::SHIPPED_CAREER_MOOD_FIRED,
            career_mood_promoted_ticks: crate::Tuning::SHIPPED_CAREER_MOOD_PROMOTED_TICKS,
            career_mood_demoted_ticks: crate::Tuning::SHIPPED_CAREER_MOOD_DEMOTED_TICKS,
            career_mood_fired_ticks: crate::Tuning::SHIPPED_CAREER_MOOD_FIRED_TICKS,
            shift_sleep_offset_day: crate::Tuning::SHIPPED_SHIFT_SLEEP_OFFSET_DAY,
            shift_sleep_offset_early: crate::Tuning::SHIPPED_SHIFT_SLEEP_OFFSET_EARLY,
            shift_sleep_offset_late: crate::Tuning::SHIPPED_SHIFT_SLEEP_OFFSET_LATE,
            shift_sleep_offset_night: crate::Tuning::SHIPPED_SHIFT_SLEEP_OFFSET_NIGHT,
            // The best-fit search of the published witnesses the golden
            // vector converts, which predate issue 296's temperature.
            career_search_temperature: crate::Tuning::PRE_SHIFT_CAREER_SEARCH_TEMPERATURE,
            need_fill_max_ticks: crate::Tuning::PRE_FILL_NEED_FILL_MAX_TICKS,
            autonomy: None,
            weather: None,
            fight_grievance_ticks: 360,
            fight_history_ticks: 10080,
            fight_repeat_grievance_ticks: 1440,
            fight_mood_bad_multiplier: 2.0,
            fight_mood_good_multiplier: 0.25,
            fight_opinion_strength: 0.5,
            fight_severity_reference: 0.25,
            chore_fight_response_base: 0.80,
            chore_fight_response_ticks: 240,
            chore_fight_response_cleanliness: 0.20,
            chore_fight_response_responsibility: 0.10,
            chore_fight_response_commitment: 0.05,
            chore_fight_response_preference: 0.05,
            chore_fight_response_affinity: 0.05,
            chore_fight_response_mood: 0.05,
            chore_repair_base: 0.08,
            chore_repair_cleanliness: 0.04,
            // Wages and bills (issue 298): the values the published
            // witnesses the golden vector converts reconstruct, so the
            // vector stays as it was.
            night_shift_premium_percent: crate::Tuning::SHIPPED_NIGHT_SHIFT_PREMIUM_PERCENT,
            work_lateness_limit_ticks: crate::Tuning::PRE_LATENESS_WORK_LATENESS_LIMIT_TICKS,
            work_lateness_ramp_ticks: crate::Tuning::SHIPPED_WORK_LATENESS_RAMP_TICKS,
            work_lateness_remedy_share: crate::Tuning::SHIPPED_WORK_LATENESS_REMEDY_SHARE,
            work_bladder_relief_threshold:
                crate::Tuning::PRE_LATENESS_WORK_BLADDER_RELIEF_THRESHOLD,
            // Issue 344: the value the published witnesses the golden vector
            // converts reconstruct, so the vector stays as it was.
            affinity_presence_fade_points_per_hour:
                crate::Tuning::SHIPPED_AFFINITY_PRESENCE_FADE_POINTS_PER_HOUR,
            // Issues 311 and 317: likewise the shipped window and history.
            go_to_work_window_ticks: crate::Tuning::SHIPPED_GO_TO_WORK_WINDOW_TICKS,
            career_input_history_weeks: crate::Tuning::SHIPPED_CAREER_INPUT_HISTORY_WEEKS,
            // Issue 312: and the shipped admin panel knobs.
            admin_skip_max_hours: crate::Tuning::SHIPPED_ADMIN_SKIP_MAX_HOURS,
            admin_skip_default_hours: crate::Tuning::SHIPPED_ADMIN_SKIP_DEFAULT_HOURS,
            admin_skip_ticks_per_frame: crate::Tuning::SHIPPED_ADMIN_SKIP_TICKS_PER_FRAME,
            admin_bill_due_months: crate::Tuning::SHIPPED_ADMIN_BILL_DUE_MONTHS,
            // Issue 359: and the shipped topic memory knobs.
            topic_memory_fade_days: crate::Tuning::SHIPPED_TOPIC_MEMORY_FADE_DAYS,
            topic_memory_remember_floor: crate::Tuning::SHIPPED_TOPIC_MEMORY_REMEMBER_FLOOR,
            topic_memory_avoidance: crate::Tuning::SHIPPED_TOPIC_MEMORY_AVOIDANCE,
            topic_memory_min_factor: crate::Tuning::SHIPPED_TOPIC_MEMORY_MIN_FACTOR,
            walk_ticks_per_tile: crate::Tuning::SHIPPED_WALK_TICKS_PER_TILE,
            bills: shipped_bills_def(),
            need_mood: crate::schema::NeedMoodTuningDef::default(),
            meal_appreciation_gain: 0.0,
            days_per_season: crate::Tuning::SHIPPED_DAYS_PER_SEASON,
            first_season: crate::Tuning::SHIPPED_FIRST_SEASON,
            season_yard_looks: crate::Tuning::SHIPPED_SEASON_YARD_LOOKS,
            domestic: None,
            circadian: None,
            // Not "sleep" by accident: `full_tuning` is the fixture the
            // golden vector reads, and its objects come from
            // `distinct_tuning`'s neighbours. See the fixture object in
            // `compile_tuned`, which carries this exact tag.
            sleep_tag: "sleep".to_string(),
            // Distinct from `at_work_decay_scale` below and exact in
            // binary32, for the same reason every other knob here is:
            // the golden vector reads these bytes, and two knobs sharing
            // a value cannot tell a swap from a match.
            asleep_decay_scale: 0.375,
            // The M2e trio, distinct like everything else here and exact
            // in binary32; the golden vector reads these bytes directly,
            // and a 0.0 would be indistinguishable from a dropped field.
            hobby_multiplier: 1.75,
            at_work_decay_scale: 0.6,
            neglect_floor: 23.0,
            neglect_bleed_per_tick: 0.0078125,
            action_threshold: 0.25,
            choice_temperature: 0.5,
            idle_threshold: 0.125,
            wander_pause_ticks: 9,
            wander_attempts: 6,
            duration_variance: 0.75,
            habituation_per_use: 0.3125,
            habituation_decay_per_tick: 0.0025,
            habituation_floor: 0.625,
            // [OD-content]'s five, distinct from every knob here and exact in
            // binary32; the golden vector reads these bytes.
            habituation_max: 3.25,
            overdoing_threshold: 1.125,
            overdoing_penalty: 17.5,
            sick_threshold: 2.75,
            sick_penalty: 22.5,
            // [CAL-week]: a Friday, so a dropped field (0) is visible, and a
            // number no integer knob here shares; the golden vector reads it.
            first_weekday: 4,
            min_interaction_ticks: 3,
            contested_score_multiplier: 0.375,
            rng_seed: 300,
            max_queued_intents: 7,
            max_queued_commands: 11,
            need_bar_refresh_ms: 13,
            // Distinct from every other knob in this fixture and exact in
            // binary32, like everything above: a value read off the wrong
            // slot must move an assertion somewhere.
            relationship_gain_per_talk: 0.1875,
            relationship_decay_per_tick: 0.046875,
            relationship_delta_scale: 0.8125,
            day_ticks: 19,
            wander_radius_tiles: 29,
            resale_fraction: 0.40625,
            affinity_loves_from: 1.46875,
            affinity_hates_to: 0.28125,
            housemate_name_max_chars: 23,
            housemate_max_traits: 5,
            interior_daylight_shade: 0.15625,
            daylight_reach_per_tile: 0.21875,
            death_after_ticks: 3600,
            death_warning_ticks: 600,
            grief_ticks: 12000,
            grief_min_score: 5.0,
            grief_max_score: 30.0,
            grief_min_ticks: 600,
            grief_hated_affinity: -0.5,
            mood_critical_need_level: 20.0,
            mood_low_need_level: 40.0,
            mood_needs_met_level: 70.0,
            mood_critical_need_penalty: 25.0,
            mood_low_need_penalty: 12.0,
            mood_needs_met_bonus: 20.0,
            mood_condition_penalty: 30.0,
            mood_relationship_strength: 15.0,
            mood_relationship_radius: 4.0,
            mood_relationship_min_affinity: 0.1,
            mood_condition_min_severity: 0.05,
            waiting_mood_min_penalty: 2.0,
            waiting_mood_max_penalty: 30.0,
            satisfaction_mood_neutral_band: 15.0,
            satisfaction_mood_per_tick: 0.025,
            social_unmet_need_penalty: 0.20,
            social_critical_need_penalty: 0.35,
            bathroom_privacy_penalty: 0.45,
            social_boundary_avoidance_cost: 0.01,
            shyness_annoyance_strength: 0.25,
            boundary_wander_reconsider_chance: 0.10,
            shyness_wander_reconsider_strength: 0.15,
            // [SK-model]'s ladder, distinct from every knob above and exact
            // in binary32; the golden vector reads these bytes.
            skill_level_cost: 0.0859375,
            skill_level_growth: 1.34375,
            // [OA-values], [OA-presence] and [OA-use]: distinct from every
            // knob above and exact in binary32; the golden vector reads these
            // bytes.
            affinity_from_trait: 0.6875,
            affinity_presence_threshold: 0.296875,
            affinity_presence_points: 10.5,
            affinity_presence_extra_points: 3.125,
            affinity_presence_extra_cap: 27,
            affinity_use_points: 14.5,
            affinity_use_feeling_per_hour: 0.0234375,
            affinity_band_loves: 0.5625,
            affinity_band_likes: 0.1875,
            affinity_from_mild_trait: 0.34375,

            decay_per_tick: NeedId::ALL
                .iter()
                .map(|id| (id.as_str().to_string(), 0.1))
                .collect(),
        }
    }

    /// The authored form of `BillsTuning::shipped_without_usage`: the
    /// shipped charges and no usage kinds ([WB-tuning]).
    fn shipped_bills_def() -> crate::schema::BillsTuningDef {
        let shipped = crate::pack::BillsTuning::shipped_without_usage();
        crate::schema::BillsTuningDef {
            days_per_month: shipped.days_per_month,
            grace_days: shipped.grace_days,
            late_fee_percent: shipped.late_fee_percent,
            late_fee_cap_percent: shipped.late_fee_cap_percent,
            overdue_mood: shipped.overdue_mood,
            rent_base_cents: shipped.rent_base_cents,
            rent_indoor_tile_cents: shipped.rent_indoor_tile_cents,
            rent_outdoor_tile_cents: shipped.rent_outdoor_tile_cents,
            electricity_base_cents: shipped.electricity_base_cents,
            water_base_cents: shipped.water_base_cents,
            transportation_base_cents: shipped.transportation_base_cents,
            commute_cents: shipped.commute_cents,
            starting_funds_cents: shipped.starting_funds_cents,
            uses: BTreeMap::new(),
            daily: BTreeMap::new(),
        }
    }

    /// `full_tuning` with every need on its own decay rate.
    fn distinct_tuning() -> TuningFile {
        tuning_where(|t| {
            t.decay_per_tick = NeedId::ALL
                .iter()
                .map(|id| (id.as_str().to_string(), distinct_decay(*id)))
                .collect();
        })
    }

    /// `full_tuning` with `mutate` applied, for the rejection tests.
    fn tuning_where(mutate: impl FnOnce(&mut TuningFile)) -> TuningFile {
        let mut tuning = full_tuning();
        mutate(&mut tuning);
        tuning
    }

    /// Compiles otherwise-valid content against the given tuning, so the
    /// tests below vary one knob and nothing else.
    fn compile_tuned(tuning: TuningFile) -> Result<ContentPack, ContentError> {
        compile_bare(
            full_needs(),
            one_object(snack()),
            bare_lot(),
            test_atlas(),
            tuning,
        )
    }

    /// [`compile_tuned`] with the one action tagged `exercise` and
    /// `stretching`, the tags [`two_illness_kinds`] puts housemates off.
    fn compile_illness_tuned(tuning: TuningFile) -> Result<ContentPack, ContentError> {
        compile_bare(
            full_needs(),
            one_object(InteractionDef {
                tags: vec!["exercise".into(), "stretching".into()],
                ..snack()
            }),
            bare_lot(),
            test_atlas(),
            tuning,
        )
    }

    /// A valid two-kind `[illness]` table with distinct values, so a value
    /// copied from the wrong field is visible.
    fn two_illness_kinds() -> crate::schema::IllnessTuningDef {
        use crate::schema::{IllnessKindDef, IllnessTuningDef};
        IllnessTuningDef {
            roll_minute: 1381,
            kinds: vec![
                IllnessKindDef {
                    code: 1,
                    label: "Cold".into(),
                    mood_label: "Has a cold".into(),
                    class: "common".into(),
                    min_days: 3,
                    max_days: 6,
                    rise_share: 0.3,
                    fall_share: 0.4,
                    daily_chance: 0.005,
                    shift_multiplier: 2.0,
                    mood_penalty: 15.0,
                    concern_strength: 3.0,
                    concern_build_days: 1,
                    satisfaction_loss_per_day: 0.2,
                    need_decay: [("energy".into(), 1.25), ("hygiene".into(), 1.125)]
                        .into_iter()
                        .collect(),
                    sleep_length: 1.125,
                    extra_walk_ticks: 1,
                    activity_multipliers: [("stretching".into(), 0.625), ("exercise".into(), 0.5)]
                        .into_iter()
                        .collect(),
                    stay_home_severity: 1.0,
                    admin_give: false,
                },
                IllnessKindDef {
                    code: 4,
                    label: "Flu".into(),
                    mood_label: "Has the flu".into(),
                    class: "common".into(),
                    min_days: 7,
                    max_days: 14,
                    rise_share: 0.25,
                    fall_share: 0.375,
                    daily_chance: 0.002,
                    shift_multiplier: 1.5,
                    mood_penalty: 30.0,
                    concern_strength: 6.0,
                    concern_build_days: 2,
                    satisfaction_loss_per_day: 0.35,
                    need_decay: [("fun".into(), 1.375), ("comfort".into(), 3.0)]
                        .into_iter()
                        .collect(),
                    sleep_length: 2.0,
                    extra_walk_ticks: 8,
                    activity_multipliers: [("exercise".into(), 0.0)].into_iter().collect(),
                    stay_home_severity: 0.5,
                    admin_give: true,
                },
            ],
            sick_day_score_share: 0.375,
        }
    }

    #[test]
    fn illness_tuning_compiles_shares_to_permille_and_copies_kinds() {
        use crate::pack::{IllnessClass, IllnessKind, IllnessTable};
        let pack = compile_illness_tuned(tuning_where(|t| {
            t.day_ticks = 1440;
            t.illness = two_illness_kinds();
        }))
        .unwrap();
        assert_eq!(
            pack.illness,
            IllnessTable {
                roll_minute: 1381,
                kinds: vec![
                    IllnessKind {
                        code: 1,
                        label: "Cold".into(),
                        mood_label: "Has a cold".into(),
                        class: IllnessClass::Common,
                        min_days: 3,
                        max_days: 6,
                        rise_permille: 300,
                        fall_permille: 400,
                        daily_chance: 0.005,
                        shift_multiplier: 2.0,
                        mood_penalty: 15.0,
                        concern_strength: 3.0,
                        concern_build_days: 1,
                        satisfaction_loss_per_day: 0.2,
                        need_decay: [1.0, 1.25, 1.125, 1.0, 1.0, 1.0, 1.0],
                        sleep_length: 1.125,
                        extra_walk_ticks: 1,
                        activity_multipliers: vec![
                            ("exercise".into(), 0.5),
                            ("stretching".into(), 0.625)
                        ],
                        stay_home_severity: 1.0,
                        admin_give: false,
                    },
                    IllnessKind {
                        code: 4,
                        label: "Flu".into(),
                        mood_label: "Has the flu".into(),
                        class: IllnessClass::Common,
                        min_days: 7,
                        max_days: 14,
                        rise_permille: 250,
                        fall_permille: 375,
                        daily_chance: 0.002,
                        shift_multiplier: 1.5,
                        mood_penalty: 30.0,
                        concern_strength: 6.0,
                        concern_build_days: 2,
                        satisfaction_loss_per_day: 0.35,
                        need_decay: [1.0, 1.0, 1.0, 1.0, 1.0, 1.375, 3.0],
                        sleep_length: 2.0,
                        extra_walk_ticks: 8,
                        activity_multipliers: vec![("exercise".into(), 0.0)],
                        stay_home_severity: 0.5,
                        admin_give: true,
                    },
                ],
                sick_day_score_share: 0.375,
            }
        );
        assert_eq!(pack.illness.kind(4).map(|k| k.max_days), Some(14));
        assert!(pack.illness.kind(2).is_none());
        // The historical table compiles to itself.
        let empty = compile_tuned(full_tuning()).unwrap();
        assert_eq!(empty.illness, IllnessTable::HISTORICAL);
    }

    #[test]
    fn illness_tuning_refuses_bad_values() {
        use crate::schema::{IllnessKindDef, IllnessTuningDef};
        let refused = |change: &dyn Fn(&mut IllnessTuningDef)| {
            let mut illness = two_illness_kinds();
            change(&mut illness);
            compile_illness_tuned(tuning_where(|t| {
                t.day_ticks = 1440;
                t.illness = illness;
            }))
            .unwrap_err()
        };
        let first = |change: fn(&mut IllnessKindDef)| {
            move |illness: &mut IllnessTuningDef| change(&mut illness.kinds[0])
        };
        /// A case's name and the change that makes the table invalid.
        type Case = (&'static str, Box<dyn Fn(&mut IllnessTuningDef)>);
        let cases: Vec<Case> = vec![
            (
                "roll minute at day length",
                Box::new(|i| i.roll_minute = 1440),
            ),
            ("codes repeated", Box::new(|i| i.kinds[1].code = 1)),
            ("codes descending", Box::new(|i| i.kinds[0].code = 5)),
            ("blank label", Box::new(first(|k| k.label = "  ".into()))),
            (
                "duplicate label",
                Box::new(|i| i.kinds[1].label = "Cold".into()),
            ),
            (
                "blank mood label",
                Box::new(first(|k| k.mood_label = String::new())),
            ),
            (
                "duplicate mood label",
                Box::new(|i| i.kinds[1].mood_label = "Has a cold".into()),
            ),
            (
                "unknown class",
                Box::new(first(|k| k.class = "serious".into())),
            ),
            ("zero shortest course", Box::new(first(|k| k.min_days = 0))),
            (
                "shortest above longest",
                Box::new(first(|k| k.min_days = 7)),
            ),
            (
                "longest above the limit",
                Box::new(|i| i.kinds[1].max_days = 256),
            ),
            ("zero rise", Box::new(first(|k| k.rise_share = 0.0))),
            ("zero fall", Box::new(first(|k| k.fall_share = 0.0))),
            (
                "a share below one thousandth",
                Box::new(first(|k| k.rise_share = 0.0004)),
            ),
            ("rise above one", Box::new(first(|k| k.rise_share = 1.5))),
            (
                "shares above one",
                Box::new(first(|k| {
                    k.rise_share = 0.6;
                    k.fall_share = 0.5;
                })),
            ),
            (
                "non-finite share",
                Box::new(first(|k| k.fall_share = f32::NAN)),
            ),
            (
                "negative chance",
                Box::new(first(|k| k.daily_chance = -0.1)),
            ),
            (
                "chance above one",
                Box::new(first(|k| k.daily_chance = 1.1)),
            ),
            (
                "multiplier below one",
                Box::new(first(|k| k.shift_multiplier = 0.5)),
            ),
            (
                "chance times multiplier above one",
                Box::new(first(|k| {
                    k.daily_chance = 0.6;
                    k.shift_multiplier = 2.0;
                })),
            ),
            (
                "non-finite penalty",
                Box::new(first(|k| k.mood_penalty = f32::INFINITY)),
            ),
            (
                "negative penalty",
                Box::new(first(|k| k.mood_penalty = -1.0)),
            ),
            (
                "negative strength",
                Box::new(first(|k| k.concern_strength = -1.0)),
            ),
            (
                "non-finite strength",
                Box::new(first(|k| k.concern_strength = f32::NAN)),
            ),
            (
                "negative loss",
                Box::new(first(|k| k.satisfaction_loss_per_day = -0.1)),
            ),
            (
                "non-finite loss",
                Box::new(first(|k| k.satisfaction_loss_per_day = f32::INFINITY)),
            ),
            // Illness slice 2: one case per rule in the plan's Tuning table.
            (
                "unknown need",
                Box::new(first(|k| {
                    k.need_decay.insert("thirst".into(), 1.5);
                })),
            ),
            (
                "need decay below one",
                Box::new(first(|k| {
                    k.need_decay.insert("energy".into(), 0.875);
                })),
            ),
            (
                "need decay above three",
                Box::new(first(|k| {
                    k.need_decay.insert("energy".into(), 3.125);
                })),
            ),
            (
                "non-finite need decay",
                Box::new(first(|k| {
                    k.need_decay.insert("energy".into(), f32::NAN);
                })),
            ),
            (
                "sleep below one",
                Box::new(first(|k| k.sleep_length = 0.875)),
            ),
            (
                "sleep above two",
                Box::new(first(|k| k.sleep_length = 2.125)),
            ),
            (
                "non-finite sleep",
                Box::new(first(|k| k.sleep_length = f32::NAN)),
            ),
            (
                "walk above eight",
                Box::new(first(|k| k.extra_walk_ticks = 9)),
            ),
            (
                "activity multiplier below zero",
                Box::new(first(|k| {
                    k.activity_multipliers.insert("exercise".into(), -0.125);
                })),
            ),
            (
                "activity multiplier above one",
                Box::new(first(|k| {
                    k.activity_multipliers.insert("exercise".into(), 1.125);
                })),
            ),
            (
                "non-finite activity multiplier",
                Box::new(first(|k| {
                    k.activity_multipliers.insert("exercise".into(), f32::NAN);
                })),
            ),
            (
                "activity tag no action carries",
                Box::new(first(|k| {
                    k.activity_multipliers.insert("jogging".into(), 0.5);
                })),
            ),
            (
                "blank activity tag",
                Box::new(first(|k| {
                    k.activity_multipliers.insert(" ".into(), 0.5);
                })),
            ),
            (
                "zero stay home severity",
                Box::new(first(|k| k.stay_home_severity = 0.0)),
            ),
            (
                "stay home severity above one",
                Box::new(first(|k| k.stay_home_severity = 1.125)),
            ),
            (
                "non-finite stay home severity",
                Box::new(first(|k| k.stay_home_severity = f32::NAN)),
            ),
            (
                "no kind the admin panel gives",
                Box::new(|i| i.kinds[1].admin_give = false),
            ),
            (
                "two kinds the admin panel gives",
                Box::new(|i| i.kinds[0].admin_give = true),
            ),
            (
                "share below zero",
                Box::new(|i| i.sick_day_score_share = -0.125),
            ),
            (
                "share above one",
                Box::new(|i| i.sick_day_score_share = 1.125),
            ),
            (
                "non-finite share",
                Box::new(|i| i.sick_day_score_share = f32::NAN),
            ),
        ];
        for (name, change) in cases {
            assert_eq!(
                refused(&*change),
                ContentError::InvalidIllnessTuning,
                "{name}"
            );
        }
    }

    /// Packs published before illness compile, and convert, with no kinds,
    /// so a world built from one never produces an illness.
    #[test]
    fn historical_packs_have_no_illness_kinds() {
        use crate::pack::IllnessTable;
        assert_eq!(
            crate::latest_pre_books_pack().illness,
            IllnessTable::HISTORICAL
        );
        assert_eq!(
            crate::contextual_pre_books_pack().illness,
            IllnessTable::HISTORICAL
        );
        let (published, _) = postcard::take_from_bytes::<
            crate::published_pack_wire::Published2fContentPack,
        >(GOLDEN_PACK_BYTES)
        .unwrap();
        assert_eq!(
            ContentPack::from(published).illness,
            IllnessTable::HISTORICAL
        );
        let (old, _) =
            postcard::take_from_bytes::<crate::published_pack_wire::PublishedContentPack>(
                PRE_NEEDS_GOLDEN_PACK_BYTES,
            )
            .unwrap();
        assert_eq!(ContentPack::from(old).illness, IllnessTable::HISTORICAL);
        assert_eq!(
            crate::shipped_without_illness().illness,
            IllnessTable::HISTORICAL
        );
        assert!(!crate::pack().illness.kinds.is_empty());
    }

    /// The admin panel's Give the flu button starts the one shipped kind
    /// that carries `admin_give`, and that kind is the flu.
    #[test]
    fn the_shipped_flu_is_the_one_kind_the_admin_panel_gives() {
        let given: Vec<&str> = crate::pack()
            .illness
            .kinds
            .iter()
            .filter(|kind| kind.admin_give)
            .map(|kind| kind.label.as_str())
            .collect();
        assert_eq!(given, ["Flu"]);
    }

    /// Illness slice 2: an absent need compiles to 1, tags come out sorted,
    /// the range boundaries are accepted, and a kind authored without the
    /// new keys is refused at parse time, because every new key is required.
    #[test]
    fn illness_effects_compile_need_tables_and_activity_tags() {
        let pack = compile_illness_tuned(tuning_where(|t| {
            t.day_ticks = 1440;
            t.illness = two_illness_kinds();
        }))
        .unwrap();
        let cold = pack.illness.kind(1).unwrap();
        assert_eq!(cold.need_decay[terri_core::NeedId::Hunger.index()], 1.0);
        assert_eq!(cold.need_decay[terri_core::NeedId::Energy.index()], 1.25);
        let tags: Vec<&str> = cold
            .activity_multipliers
            .iter()
            .map(|(tag, _)| tag.as_str())
            .collect();
        assert_eq!(tags, ["exercise", "stretching"]);
        let mut edges = two_illness_kinds();
        edges.sick_day_score_share = 0.0;
        edges.kinds[0].stay_home_severity = 1.0;
        edges.kinds[0].extra_walk_ticks = 0;
        edges.kinds[0].sleep_length = 1.0;
        edges.kinds[0].need_decay.insert("hunger".into(), 1.0);
        edges.kinds[0]
            .activity_multipliers
            .insert("exercise".into(), 1.0);
        assert!(compile_illness_tuned(tuning_where(|t| {
            t.day_ticks = 1440;
            t.illness = edges;
        }))
        .is_ok());
        let missing = "roll_minute = 1\nsick_day_score_share = 0.5\n[[kinds]]\ncode = 1\nlabel = \"Cold\"\nmood_label = \"Has a cold\"\nclass = \"common\"\nmin_days = 3\nmax_days = 6\nrise_share = 0.3\nfall_share = 0.4\ndaily_chance = 0.005\nshift_multiplier = 2.0\nmood_penalty = 15.0\nconcern_strength = 3.0\nconcern_build_days = 1\nsatisfaction_loss_per_day = 0.2\n";
        assert!(toml::from_str::<crate::schema::IllnessTuningDef>(missing).is_err());
    }

    #[test]
    fn walk_ticks_per_tile_is_refused_outside_one_to_sixteen() {
        for ticks in [0, 17, u32::MAX] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.walk_ticks_per_tile = ticks)).unwrap_err(),
                ContentError::WalkTicksPerTileOutOfRange,
                "{ticks}"
            );
        }
        for ticks in [1, 4, 16] {
            let pack = compile_tuned(tuning_where(|t| t.walk_ticks_per_tile = ticks)).unwrap();
            assert_eq!(pack.tuning.walk_ticks_per_tile, ticks);
        }
    }

    /// Every pack published before illness slice 2 walks four minutes a
    /// tile and carries the owner's share, half.
    #[test]
    fn historical_packs_walk_four_ticks_per_tile_and_share_half() {
        let (published, _) = postcard::take_from_bytes::<
            crate::published_pack_wire::Published2fContentPack,
        >(GOLDEN_PACK_BYTES)
        .unwrap();
        let (old, _) =
            postcard::take_from_bytes::<crate::published_pack_wire::PublishedContentPack>(
                PRE_NEEDS_GOLDEN_PACK_BYTES,
            )
            .unwrap();
        for (name, pack) in [
            ("latest pre-books", crate::latest_pre_books_pack()),
            ("contextual pre-books", crate::contextual_pre_books_pack()),
            ("published 2f", &ContentPack::from(published)),
            ("published before needs", &ContentPack::from(old)),
        ] {
            assert_eq!(pack.tuning.walk_ticks_per_tile, 4, "{name}");
            assert_eq!(pack.illness.sick_day_score_share, 0.5, "{name}");
        }
        assert_eq!(crate::Tuning::SHIPPED_WALK_TICKS_PER_TILE, 4);
        assert_eq!(
            crate::pack::IllnessTable::HISTORICAL.sick_day_score_share,
            0.5
        );
    }

    #[test]
    fn company_and_hobby_rates_compile_from_authored_values() {
        use crate::pack::{CompanyMoodTuning, HobbyMoodTuning};

        let company = CompanyMoodTuning {
            positive_strength: 9.5,
            fade_units_per_minute: 500,
        };
        let hobby = HobbyMoodTuning {
            points_per_minute: 0.125,
        };
        let pack = compile_tuned(tuning_where(|tuning| {
            tuning.company_mood = company;
            tuning.hobby_mood = hobby;
        }))
        .unwrap();
        assert_eq!(pack.company_mood, company);
        assert_eq!(pack.hobby_mood, hobby);
        for rules in [
            CompanyMoodTuning {
                positive_strength: f32::NAN,
                ..company
            },
            CompanyMoodTuning {
                positive_strength: 101.0,
                ..company
            },
            CompanyMoodTuning {
                fade_units_per_minute: 40_001,
                ..company
            },
        ] {
            assert_eq!(
                compile_tuned(tuning_where(|tuning| tuning.company_mood = rules)).unwrap_err(),
                ContentError::InvalidCompanyMoodTuning,
            );
        }
        for rate in [-0.001, 2.501, f32::INFINITY] {
            assert_eq!(
                compile_tuned(tuning_where(
                    |tuning| tuning.hobby_mood.points_per_minute = rate
                ))
                .unwrap_err(),
                ContentError::InvalidHobbyMoodTuning,
            );
        }
    }

    #[test]
    fn need_mood_rates_and_thresholds_are_checked_and_copied() {
        use crate::schema::NeedMoodTuningDef;

        let tuned = NeedMoodTuningDef {
            high_level: 89.5,
            high_gain_units: 3,
            empty_loss_units: 47,
            very_high_level: 92.5,
            very_high_gain_units: 5,
            balance_half_life_minutes: 720,
        };
        let with = |rules| compile_tuned(tuning_where(|t| t.need_mood = rules));
        assert_eq!(
            with(tuned).unwrap().need_mood,
            crate::pack::NeedMoodTuning {
                high_level: 89.5,
                high_gain_units: 3,
                empty_loss_units: 47,
                very_high_level: 92.5,
                very_high_gain_units: 5,
                balance_half_life_minutes: 720,
                balance_fade_denominator: 1039,
            }
        );
        assert_eq!(
            with(NeedMoodTuningDef::default()).unwrap().need_mood,
            crate::pack::NeedMoodTuning::HISTORICAL
        );
        for invalid in [
            NeedMoodTuningDef {
                high_level: 100.0,
                ..tuned
            },
            NeedMoodTuningDef {
                high_level: f32::NAN,
                ..tuned
            },
            NeedMoodTuningDef {
                very_high_level: 89.5,
                ..tuned
            },
            NeedMoodTuningDef {
                very_high_level: 100.0,
                ..tuned
            },
            NeedMoodTuningDef {
                very_high_level: f32::NAN,
                ..tuned
            },
            NeedMoodTuningDef {
                high_gain_units: -1,
                ..tuned
            },
            NeedMoodTuningDef {
                very_high_gain_units: 2,
                ..tuned
            },
            NeedMoodTuningDef {
                very_high_gain_units: 10001,
                ..tuned
            },
            NeedMoodTuningDef {
                empty_loss_units: 10001,
                ..tuned
            },
        ] {
            assert!(matches!(
                with(invalid),
                Err(ContentError::InvalidNeedMoodTuning)
            ));
        }
    }

    #[test]
    fn need_and_seat_rules_are_validated_and_copied_at_the_authoring_boundary() {
        let expected = crate::NeedInteractionTuning {
            handwashing_hygiene_ceiling: 30.,
            standing_meal_comfort_cost_per_tick: 0.0625,
            shared_social_per_tick: 0.1875,
        };
        let compiled = compile_tuned(tuning_where(|t| t.need_interactions = expected)).unwrap();
        assert_eq!(compiled.tuning.need_interactions, expected);
        for bad in [
            crate::NeedInteractionTuning {
                handwashing_hygiene_ceiling: 41.,
                ..expected
            },
            crate::NeedInteractionTuning {
                handwashing_hygiene_ceiling: f32::NAN,
                ..expected
            },
            crate::NeedInteractionTuning {
                standing_meal_comfort_cost_per_tick: -0.1,
                ..expected
            },
            crate::NeedInteractionTuning {
                shared_social_per_tick: f32::INFINITY,
                ..expected
            },
        ] {
            assert!(matches!(
                compile_tuned(tuning_where(|t| t.need_interactions = bad)),
                Err(ContentError::InvalidNeedInteractionTuning)
            ));
        }
        let mut objects = one_object(snack());
        objects.object[0].seat_comfort_per_tick = 0.125;
        assert_eq!(
            compile_objects(full_needs(), objects).unwrap().objects[0].seat_comfort_per_tick,
            0.125
        );
        for value in [-0.1, f32::NAN] {
            let mut objects = one_object(snack());
            objects.object[0].seat_comfort_per_tick = value;
            assert!(matches!(
                compile_objects(full_needs(), objects),
                Err(ContentError::NegativeValue { .. }) | Err(ContentError::NonFiniteValue { .. })
            ));
        }
    }

    /// Every need declared, and nothing else: `needs.toml` says which
    /// needs exist, and `tuning.toml` says how fast they drain.
    ///
    /// Declared in REVERSE `NeedId` order, so a compile step that
    /// confused a need's position in this file with its index would be
    /// visible. The rates cannot be confused that way at all any more,
    /// because they arrive keyed by name.
    fn full_needs() -> NeedsFile {
        NeedsFile {
            need: NeedId::ALL
                .iter()
                .rev()
                .map(|id| NeedDef {
                    id: id.as_str().to_string(),
                })
                .collect(),
        }
    }

    #[test]
    fn sleeping_access_requires_distinct_valid_places_and_shared_capacity() {
        let valid = || {
            let mut action = snack();
            action.tags = vec!["sleep".into()];
            action.slots = 2;
            let mut objects = one_object_sized(action, Footprint { width: 2, depth: 2 });
            objects.object[0].sleep_place = vec![
                crate::SleepPlaceAccess {
                    id: "first".into(),
                    approaches: vec![(0, -1), (1, -1)],
                },
                crate::SleepPlaceAccess {
                    id: "second".into(),
                    approaches: vec![(0, 2), (1, 2)],
                },
            ];
            objects
        };
        let mut objects = valid();
        let mut alternate = snack();
        alternate.id = "nap".into();
        alternate.tags = vec!["sleep".into()];
        alternate.slots = 1;
        objects.object[0].interaction.push(alternate);
        assert!(compile_objects(full_needs(), objects).is_ok());
        for change in 0..9 {
            let mut objects = valid();
            let object = &mut objects.object[0];
            match change {
                0 => object.sleep_place.clear(),
                1 => {
                    object.sleep_place.pop();
                }
                2 => object.sleep_place[0].id.clear(),
                3 => object.sleep_place[1].id = "first".into(),
                4 => object.sleep_place[0].approaches.clear(),
                5 => object.sleep_place[0].approaches[0] = (0, 0),
                6 => object.sleep_place[0].approaches[0] = (-1, -1),
                7 => object.sleep_place[1].approaches[0] = (0, -1),
                _ => object.interaction[0].tags.clear(),
            }
            assert!(
                matches!(
                    compile_objects(full_needs(), objects),
                    Err(ContentError::InvalidSleepPlaces { .. })
                ),
                "mutation {change}"
            );
        }
        let mut single = valid();
        single.object[0].interaction[0].slots = 1;
        single.object[0].sleep_place.clear();
        assert!(
            compile_objects(full_needs(), single).is_ok(),
            "one unauthored place retains perimeter access"
        );
    }

    fn one_object(interaction: InteractionDef) -> ObjectsFile {
        one_object_sized(interaction, Footprint::SINGLE)
    }

    /// `one_object` with a footprint, for the rules that need a rectangle.
    fn one_object_sized(interaction: InteractionDef, footprint: Footprint) -> ObjectsFile {
        ObjectsFile {
            category: vec![],
            object_type: vec![],
            action_template: vec![],
            model: vec![],
            colourway: Vec::new(),
            affinity: Vec::new(),
            object: vec![ObjectDef {
                bill_daily: Vec::new(),
                indoor_only: false,
                default_action: None,
                cooking_front: None,
                shelf_capacity: 0,
                shelf_access: vec![],
                metadata: None,
                seat: vec![],
                sleep_place: Vec::new(),
                seat_comfort_per_tick: 0.,
                roles: vec![],
                action_socket: vec![],
                id: "fridge".into(),
                name: "Fridge".into(),
                presentation: None,
                sprite: "fridge_art".into(),
                foreground_sprite: None,
                base_facing: None,
                footprint,
                interaction: vec![interaction],
                price: None,
            }],
        }
    }

    fn snack() -> InteractionDef {
        InteractionDef {
            bill_uses: Vec::new(),
            media: None,
            recipe: None,
            book_reading: false,
            seat_use: Default::default(),
            completion_sound: None,
            tags: vec![],
            satisfaction: 0.0,
            visual: None,
            sound_action: None,
            shared_activity: None,
            activity: None,
            id: "grab_snack".into(),
            // Unlabelled, which is the DEFAULTING path and therefore the
            // one most tests should exercise: an object authored before
            // the flyout existed says nothing about a label, and every
            // rule in this module has to keep working for it. The
            // labelled path gets its own fixtures below.
            label: None,
            advertises: [("hunger".to_string(), 35.0)].into_iter().collect(),
            duration_ticks: 15,
            slots: 1,
        }
    }

    #[test]
    fn shared_activity_requires_its_own_tag_and_an_ordinary_nonprivate_action() {
        let mut act = snack();
        act.tags = vec!["reading".into()];
        act.shared_activity = Some("reading".into());
        assert!(compile_activity_extras(&act, "item", InteractionVisualOwner::Object, &[]).is_ok());
        for group in ["", "aquarium"] {
            act.shared_activity = Some(group.into());
            assert!(matches!(
                compile_activity_extras(&act, "item", InteractionVisualOwner::Object, &[]),
                Err(ContentError::InvalidSharedActivity { .. })
            ));
        }
        act.shared_activity = Some("reading".into());
        assert!(matches!(
            compile_activity_extras(&act, "social", InteractionVisualOwner::Social, &[]),
            Err(ContentError::InvalidSharedActivity { .. })
        ));
        act.tags.push("bathroom_privacy".into());
        assert!(matches!(
            compile_activity_extras(&act, "item", InteractionVisualOwner::Object, &[]),
            Err(ContentError::InvalidSharedActivity { .. })
        ));
    }

    /// comfort (6), energy (1), hunger (0): the `BTreeMap`'s name order
    /// is the exact reverse of the index order the pack wants, so the
    /// two can never coincide by accident.
    ///
    /// The golden vector compiles this one, so it also carries a DECLARED
    /// label - and one that shares no characters with `grab_snack`, so a
    /// label encoded off the `id` slot moves the bytes rather than
    /// reproducing them.
    fn snack_advertising_three_needs() -> InteractionDef {
        let mut act = snack();
        act.label = Some("Eat standing up".into());
        act.advertises.insert("comfort".into(), 5.0);
        act.advertises.insert("energy".into(), 3.0);
        act.visual = Some(VisualDef {
            action: Some("eat".to_string()),
            anchor: Some("object".to_string()),
            facing: Some("toward_anchor".to_string()),
            socket: None,
        });
        act
    }

    #[test]
    fn compiles_valid_content() {
        let pack = compile_objects(full_needs(), one_object(snack())).expect("valid");
        assert_eq!(pack.objects.len(), 1);
        assert_eq!(pack.decay_per_tick.len(), NEED_COUNT);
        let act = &pack.objects[0].interactions[0];
        assert_eq!(act.advertises, vec![(NeedId::Hunger.index() as u8, 35.0)]);
        assert_eq!(act.duration_ticks, 15);
        assert_eq!(act.slots, 1);
        assert_eq!(pack.objects[0].name, "Fridge");
        assert!(pack.objects[0].action_sockets.is_empty());
        assert_eq!(pack.find("fridge"), Some(ObjectDefId(0)));
        assert_eq!(pack.find("nope"), None);
    }

    #[test]
    fn object_identity_round_trips_and_rejects_blank_copy() {
        for field in ["name", "object_type", "description", "valid"] {
            let mut objects = one_object(snack());
            let object = &mut objects.object[0];
            object.name = if field == "name" {
                "  "
            } else {
                "Perpetual Cycle"
            }
            .into();
            object.presentation = Some(crate::pack::ObjectPresentation {
                object_type: if field == "object_type" {
                    "\t"
                } else {
                    "Washing machine"
                }
                .into(),
                description: if field == "description" {
                    "\n"
                } else {
                    "Decorative appliance."
                }
                .into(),
            });
            let result = compile_objects(full_needs(), objects);
            if field == "valid" {
                let pack = result.expect("nonblank identity compiles");
                let bytes = postcard::to_allocvec(&pack).unwrap();
                let restored: ContentPack = postcard::from_bytes(&bytes).unwrap();
                assert_eq!(restored, pack);
                assert_eq!(restored.objects[0].display_name(), "Washing machine");
                assert_eq!(restored.objects[0].name, "Perpetual Cycle");
                assert_eq!(
                    restored.objects[0]
                        .presentation
                        .as_ref()
                        .unwrap()
                        .description,
                    "Decorative appliance."
                );
            } else {
                assert_eq!(
                    result.unwrap_err(),
                    ContentError::EmptyObjectText {
                        object: "fridge".into(),
                        field
                    }
                );
            }
        }
        let legacy = compile_objects(full_needs(), one_object(snack())).unwrap();
        assert_eq!(legacy.objects[0].display_name(), "Fridge");
        assert!(legacy.objects[0].presentation.is_none());
    }

    #[test]
    fn compiles_completion_sound_as_separate_closed_metadata() {
        let mut interaction = snack();
        interaction.completion_sound = Some("toilet_flush".to_string());
        let pack = compile_objects(full_needs(), one_object(interaction)).unwrap();
        assert_eq!(
            pack.objects[0].interactions[0].completion_sound,
            Some(crate::pack::CompiledCompletionSound::ToiletFlush)
        );
        assert_eq!(pack.objects[0].interactions[0].sound_action, None);
        let mut unknown = snack();
        unknown.completion_sound = Some("bathroom_noise".to_string());
        let error = compile_objects(full_needs(), one_object(unknown)).unwrap_err();
        assert_eq!(
            error,
            ContentError::UnknownCompletionSound {
                object: "fridge".to_string(),
                interaction: "grab_snack".to_string(),
                action: "bathroom_noise".to_string(),
            }
        );
        assert!(error
            .to_string()
            .contains("completion sound 'bathroom_noise'"));
        assert!(error.to_string().contains("toilet_flush"));
    }

    #[test]
    fn compiles_activity_vocabulary_and_reports_unknown_owner() {
        use crate::pack::CompiledActivity as Activity;
        let cases = [
            ("eating", Activity::Eating),
            ("sleeping", Activity::Sleeping),
            ("reading", Activity::Reading),
            ("exercising", Activity::Exercising),
            ("watching_fish", Activity::WatchingFish),
            ("sitting", Activity::Sitting),
            ("showering", Activity::Showering),
            ("using_toilet", Activity::UsingToilet),
            ("watching_tv", Activity::WatchingTv),
            ("lounging", Activity::Lounging),
            ("washing_hands", Activity::WashingHands),
            ("washing_dishes", Activity::WashingDishes),
            ("listening_radio", Activity::ListeningRadio),
            ("correspondence", Activity::Correspondence),
            ("bathing", Activity::Bathing),
            ("getting_ingredients", Activity::GettingIngredients),
            ("preparing_food", Activity::PreparingFood),
            ("cooking", Activity::Cooking),
        ];
        for (name, expected) in cases {
            let mut interaction = snack();
            interaction.activity = Some(name.into());
            let pack = compile_objects(full_needs(), one_object(interaction)).unwrap();
            assert_eq!(
                pack.objects[0].interactions[0].activity,
                Some(expected),
                "{name}"
            );
        }
        assert_eq!(compile_activity(None, "fixture".into()).unwrap(), None);
        for owner in [
            "'shower' interaction 'take_shower'",
            "chain 'cook_dinner' step 2",
        ] {
            let error = compile_activity(Some("guess_from_sprite"), owner.into()).unwrap_err();
            assert_eq!(
                error,
                ContentError::UnknownActivity {
                    owner: owner.into(),
                    activity: "guess_from_sprite".into()
                }
            );
            assert!(error.to_string().contains(owner));
        }
    }

    #[test]
    fn compiles_object_sound_actions_and_rejects_unknown_vocabulary() {
        for (name, discriminant) in [("shower_water", 0), ("stove_cooking", 1), ("sink_water", 2)] {
            let mut interaction = snack();
            interaction.sound_action = Some(name.to_string());
            let pack =
                compile_objects(full_needs(), one_object(interaction)).expect("valid sound action");
            let sound = pack.objects[0].interactions[0]
                .sound_action
                .expect("authored sound");
            assert_eq!(postcard::to_allocvec(&sound).unwrap(), vec![discriminant]);
            let bytes = postcard::to_allocvec(&pack).unwrap();
            let restored: ContentPack = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(restored, pack);
        }

        let mut unknown = snack();
        unknown.sound_action = Some("bathroom_noise".to_string());
        let error = compile_objects(full_needs(), one_object(unknown)).unwrap_err();
        assert_eq!(
            error,
            ContentError::UnknownSoundAction {
                object: "fridge".to_string(),
                interaction: "grab_snack".to_string(),
                action: "bathroom_noise".to_string(),
            }
        );
        assert!(error
            .to_string()
            .contains("the current vocabulary is shower_water, stove_cooking, sink_water"));
    }

    /// The accepting half of the sprite rule: a name that IS in the atlas
    /// resolves to that sprite's position in it.
    ///
    /// Three objects rather than one, and an atlas whose order is not the
    /// object list's, because one object cannot tell a resolved index
    /// from a hardcoded zero and three objects in declaration order
    /// cannot tell it from the object's own position. Here they are at
    /// positions 0, 1, 2 and resolve to 2, 3, 4.
    #[test]
    fn an_objects_sprite_resolves_to_its_position_in_the_atlas() {
        let pack = compile_objects(full_needs(), three_objects()).expect("valid");
        assert_eq!(
            pack.objects.len(),
            3,
            "the resolver needs something to find"
        );

        let resolved: Vec<u32> = pack.objects.iter().map(|o| o.sprite).collect();
        assert_eq!(
            resolved,
            vec![
                atlas_index("fridge_art"),
                atlas_index("bed_art"),
                atlas_index("sink_art"),
            ],
            "each object must carry its own sprite's atlas index"
        );
        assert_eq!(
            resolved,
            vec![2, 3, 4],
            "and those indices must differ from the objects' own positions, \
             or this test cannot see a resolver that returns the position"
        );
    }

    /// The dangling-reference check for sprites, the same shape as
    /// `rejects_a_placement_naming_an_object_that_does_not_exist`. An
    /// object naming a sprite the atlas does not hold must not compile,
    /// because after compilation a sprite is an index into the atlas and
    /// a bad index has no representation - WGSL clamps an out-of-range
    /// uniform-array index rather than trapping, so at run time the
    /// object would silently draw as some other object.
    #[test]
    fn rejects_an_object_naming_a_sprite_the_atlas_does_not_hold() {
        let mut objects = one_object(snack());
        objects.object[0].sprite = "hovercraft_art".into();
        assert_eq!(
            compile_objects(full_needs(), objects).unwrap_err(),
            ContentError::UnknownSprite {
                object: "fridge".into(),
                sprite: "hovercraft_art".into()
            }
        );

        // The same object against a sprite the atlas DOES hold compiles,
        // so the rejection is about the reference rather than about the
        // rule firing unconditionally.
        let mut objects = one_object(snack());
        objects.object[0].sprite = "couch_art".into();
        let pack = compile_objects(full_needs(), objects).expect("'couch_art' is in the atlas");
        assert_eq!(pack.objects[0].sprite, atlas_index("couch_art"));
    }

    #[test]
    fn foreground_sprite_is_resolved_without_changing_the_primary_sprite() {
        let mut objects = one_object(snack());
        objects.object[0].foreground_sprite = Some("bed_foreground".into());
        let pack = compile_objects(full_needs(), objects).expect("foreground sprite exists");

        assert_eq!(pack.objects[0].sprite, atlas_index("fridge_art"));
        assert_eq!(
            pack.objects[0].foreground_sprite,
            Some(atlas_index("bed_foreground"))
        );
    }

    #[test]
    fn placement_carries_the_resolved_foreground_sprite() {
        let mut objects = one_object(snack());
        objects.object[0].foreground_sprite = Some("bed_foreground".into());
        let pack = compile_bare(
            full_needs(),
            objects,
            lot_of(3, 3, &[], &[("fridge", 1.0, 1.0)]),
            test_atlas(),
            full_tuning(),
        )
        .expect("the foreground-bearing placement compiles");

        assert_eq!(
            pack.lot.placements[0].foreground_sprite,
            Some(atlas_index("bed_foreground"))
        );
    }

    #[test]
    fn rejects_an_object_naming_a_foreground_sprite_the_atlas_does_not_hold() {
        let mut objects = one_object(snack());
        objects.object[0].foreground_sprite = Some("missing_foreground".into());

        assert_eq!(
            compile_objects(full_needs(), objects).unwrap_err(),
            ContentError::UnknownSprite {
                object: "fridge".into(),
                sprite: "missing_foreground".into(),
            }
        );
    }

    /// The sim's sprite is not authored, so nothing in `content/` can
    /// break it - but an atlas regenerated without it would leave every
    /// sim drawing whatever sprite index 0 happens to be, which on the
    /// shipped atlas is the floor. Rejected at build time instead.
    #[test]
    fn rejects_an_atlas_with_no_sprite_for_a_sim() {
        let atlas = AtlasFile {
            sprite: test_atlas()
                .sprite
                .into_iter()
                .filter(|s| s.name != SIM_SPRITE)
                .collect(),
        };
        assert!(
            !atlas.sprite.is_empty(),
            "an empty atlas would fail for the other reason and prove nothing"
        );
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                bare_lot(),
                atlas,
                full_tuning()
            )
            .unwrap_err(),
            ContentError::MissingSimSprite {
                sprite: SIM_SPRITE.into()
            }
        );
    }

    /// And the accepting half: the sim resolves to its own position,
    /// which in the fixture is neither 0 nor last.
    #[test]
    fn the_sim_sprite_resolves_to_its_own_position_in_the_atlas() {
        let pack = compile_objects(full_needs(), one_object(snack())).expect("valid");
        assert_eq!(pack.sim_sprite, atlas_index(SIM_SPRITE));
        assert_eq!(
            pack.sim_sprite, 1,
            "the fixture puts the sim at index 1 precisely so that 0 and \
             `len - 1` are both wrong answers"
        );
    }

    #[test]
    fn rejects_an_advert_naming_an_unknown_need() {
        let mut act = snack();
        act.advertises.insert("vibes".into(), 1.0);
        let err = compile_objects(full_needs(), one_object(act)).unwrap_err();
        assert_eq!(
            err,
            ContentError::UnknownNeed {
                object: "fridge".into(),
                interaction: "grab_snack".into(),
                need: "vibes".into()
            }
        );
    }

    /// Which needs exist and how fast they drain are now two rules over
    /// two files, and the four tests below are one per way each can be
    /// wrong. They are separate tests rather than one, because the whole
    /// point of splitting the files is that a rate missing from
    /// `tuning.toml` and a need missing from `needs.toml` are different
    /// mistakes with different fixes, and a shared assertion could not
    /// tell an author which one they made.
    ///
    /// There is deliberately no duplicate-rate case: the decay table is a
    /// map, so a repeated key is a TOML parse error before `compile` is
    /// reached.
    #[test]
    fn rejects_a_declared_need_with_no_decay_rate() {
        let tuning = tuning_where(|t| {
            t.decay_per_tick.remove("comfort");
        });
        let err = compile_tuned(tuning).unwrap_err();
        assert_eq!(
            err,
            ContentError::MissingNeedDecay {
                need: "comfort".into()
            }
        );
    }

    #[test]
    fn rejects_a_decay_rate_for_a_need_rustc_does_not_know() {
        let tuning = tuning_where(|t| {
            t.decay_per_tick.insert("vibes".into(), 0.1);
        });
        let err = compile_tuned(tuning).unwrap_err();
        assert_eq!(
            err,
            ContentError::UnknownNeedDecay {
                need: "vibes".into()
            }
        );
    }

    #[test]
    fn rejects_an_unknown_declared_need() {
        let mut needs = full_needs();
        needs.need.push(NeedDef { id: "vibes".into() });
        let err = compile_objects(needs, one_object(snack())).unwrap_err();
        assert_eq!(
            err,
            ContentError::UnknownDeclaredNeed {
                need: "vibes".into()
            }
        );
    }

    #[test]
    fn rejects_a_duplicate_declared_need() {
        let mut needs = full_needs();
        needs.need.push(NeedDef {
            id: "hunger".into(),
        });
        let err = compile_objects(needs, one_object(snack())).unwrap_err();
        assert_eq!(
            err,
            ContentError::DuplicateDeclaredNeed {
                need: "hunger".into()
            }
        );
    }

    /// A `NeedId` variant `needs.toml` does not declare at all.
    ///
    /// The tuning table still carries its rate, so this is genuinely the
    /// declaration rule firing rather than the rate rule: without the
    /// completeness check on `needs.toml` the compilation would succeed
    /// and the need would exist in Rust while being invisible in content.
    #[test]
    fn rejects_a_need_variant_that_content_does_not_declare() {
        let mut needs = full_needs();
        needs.need.retain(|n| n.id != "comfort");
        assert!(
            full_tuning().decay_per_tick.contains_key("comfort"),
            "the tuning table must still rate comfort, or this test cannot \
             tell the declaration rule from the rate rule"
        );
        let err = compile_objects(needs, one_object(snack())).unwrap_err();
        assert_eq!(
            err,
            ContentError::MissingDeclaredNeed {
                need: "comfort".into()
            }
        );
    }

    #[test]
    fn rejects_duplicate_object_ids() {
        let mut objects = one_object(snack());
        objects.object.push(ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: vec![],
            metadata: None,
            seat: vec![],
            sleep_place: Vec::new(),
            seat_comfort_per_tick: 0.,
            roles: vec![],
            action_socket: vec![],
            id: "fridge".into(),
            name: "Another".into(),
            presentation: None,
            sprite: "fridge_art".into(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint::SINGLE,
            interaction: vec![],
            price: None,
        });
        let err = compile_objects(full_needs(), objects).unwrap_err();
        assert_eq!(
            err,
            ContentError::DuplicateObjectId {
                id: "fridge".into()
            }
        );
    }

    #[test]
    fn rejects_duplicate_interaction_ids_within_one_object() {
        let mut objects = one_object(snack());
        objects.object[0].interaction.push(snack());
        let err = compile_objects(full_needs(), objects).unwrap_err();
        assert_eq!(
            err,
            ContentError::DuplicateInteractionId {
                object: "fridge".into(),
                id: "grab_snack".into()
            }
        );
    }

    #[test]
    fn allows_the_same_interaction_id_on_different_objects() {
        let mut objects = one_object(snack());
        objects.object.push(ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: vec![],
            metadata: None,
            seat: vec![],
            sleep_place: Vec::new(),
            seat_comfort_per_tick: 0.,
            roles: vec![],
            action_socket: vec![],
            id: "vending".into(),
            name: "Vending".into(),
            presentation: None,
            sprite: "fridge_art".into(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint::SINGLE,
            interaction: vec![snack()],
            price: None,
        });
        compile_objects(full_needs(), objects).expect("ids are scoped to their object");
    }

    /// [BM-price]. A price of zero is refused, and the message says how to
    /// keep an object out of the catalogue instead; no price and a price of
    /// one both compile, onto the object. Review finding [F3] on PR 96.
    #[test]
    fn a_zero_price_is_refused_and_no_price_or_one_compiles() {
        let priced = |price| {
            let mut objects = one_object(snack());
            objects.object[0].price = price;
            compile_objects(full_needs(), objects)
        };
        let err = priced(Some(0)).unwrap_err();
        assert_eq!(
            err,
            ContentError::ZeroPrice {
                object: "fridge".into()
            }
        );
        assert!(err.to_string().contains("leave price out"), "{err}");
        assert_eq!(priced(Some(1)).unwrap().objects[0].price, Some(1));
        assert_eq!(priced(None).unwrap().objects[0].price, None);
    }

    #[test]
    fn rejects_zero_duration() {
        let mut act = snack();
        act.duration_ticks = 0;
        let err = compile_objects(full_needs(), one_object(act)).unwrap_err();
        assert_eq!(
            err,
            ContentError::ZeroDuration {
                object: "fridge".into(),
                interaction: "grab_snack".into()
            }
        );
    }

    #[test]
    fn rejects_zero_slots() {
        let mut act = snack();
        act.slots = 0;
        let err = compile_objects(full_needs(), one_object(act)).unwrap_err();
        assert_eq!(
            err,
            ContentError::ZeroSlots {
                object: "fridge".into(),
                interaction: "grab_snack".into()
            }
        );
    }

    /// **The label rule, all three of its states in one run**, because two
    /// of them are only meaningful against each other.
    ///
    /// A declared label must survive compilation verbatim; an omitted one
    /// must become the interaction's own `id`; and a blank one must be
    /// rejected. Split into three tests, the middle one would pass on an
    /// implementation that ignored `label` entirely and always used the id,
    /// and the first would pass on one that never defaulted - so the pair
    /// has to be asserted together, and the fixture's declared label shares
    /// no characters with its id so the two answers cannot be confused.
    ///
    /// The blank case covers `" "` as well as `""`. They draw the same
    /// nothing in the menu, and a rule written as `is_empty` accepts the
    /// first while rejecting the second, which is a build that passes and a
    /// menu row that is still blank.
    #[test]
    fn an_interaction_label_defaults_to_its_id_is_kept_verbatim_and_is_never_blank() {
        let compiled = |act: InteractionDef| -> Result<String, ContentError> {
            compile_objects(full_needs(), one_object(act))
                .map(|pack| pack.objects[0].interactions[0].label.clone())
        };

        assert_eq!(
            compiled(snack()).expect("valid"),
            "grab_snack",
            "an interaction that declares no label must fall back to its \
             own id; an empty string here is a blank menu row"
        );

        let mut labelled = snack();
        labelled.label = Some("Eat standing up".into());
        assert_eq!(
            compiled(labelled).expect("valid"),
            "Eat standing up",
            "a declared label must reach the pack verbatim, or the flyout \
             shows the id and content/objects.toml has stopped being where \
             the wording lives"
        );

        for blank in ["", " ", "\t"] {
            let mut act = snack();
            act.label = Some(blank.into());
            assert_eq!(
                compiled(act).unwrap_err(),
                ContentError::EmptyInteractionLabel {
                    object: "fridge".into(),
                    interaction: "grab_snack".into()
                },
                "a label of {blank:?} must be rejected rather than compiled \
                 into a clickable row of empty space"
            );
        }
    }

    /// `check_finite` guards three call sites - adverts, placement x and
    /// placement y - and `check_number` adds the sign check on top of it
    /// for decay rates. Every one of those is asserted here, because the
    /// realistic mutation is to replace one call with a bespoke test and
    /// silently drop half of what it checked.
    ///
    /// Infinity is asserted alongside `NaN` rather than assumed to follow
    /// from it: `!value.is_finite()` mutated to `value.is_nan()` accepts
    /// infinity, and an infinite advert makes every score on the object
    /// infinite while an infinite coordinate lands outside every lot.
    #[test]
    fn rejects_non_finite_numbers_everywhere_a_number_is_authored() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut act = snack();
            act.advertises.insert("hunger".into(), bad);
            assert!(
                matches!(
                    compile_objects(full_needs(), one_object(act)).unwrap_err(),
                    ContentError::NonFiniteValue { .. }
                ),
                "an advert of {bad} must be rejected"
            );

            let tuning = tuning_where(|t| {
                t.decay_per_tick.insert("hunger".into(), bad);
            });
            assert!(
                matches!(
                    compile_tuned(tuning).unwrap_err(),
                    ContentError::NonFiniteValue { .. }
                ),
                "a decay rate of {bad} must be rejected"
            );

            for axis in 0..2 {
                let lot = lot_where(|lot| {
                    if axis == 0 {
                        lot.place[0].x = bad;
                    } else {
                        lot.place[0].y = bad;
                    }
                });
                assert!(
                    matches!(
                        compile_bare(
                            full_needs(),
                            one_object(snack()),
                            lot,
                            test_atlas(),
                            full_tuning()
                        )
                        .unwrap_err(),
                        ContentError::NonFiniteValue { .. }
                    ),
                    "a placement coordinate of {bad} on axis {axis} must be rejected"
                );
            }
        }
    }

    /// The sign check applies to decay rates and NOT to adverts, and that
    /// asymmetry is the deliberate M1b decision rather than an oversight.
    /// A negative decay rate refills a need on its own, which is a sign
    /// error with no design behind it. A negative advert is a cost - a
    /// shower that drains energy - and scoring weighs it.
    ///
    /// Both halves are asserted, because a mutation that pointed adverts
    /// back at `check_number`, or decay rates at `check_finite`, would
    /// leave one half of this file's coverage green either way.
    #[test]
    fn a_negative_decay_rate_is_rejected_but_a_negative_advert_is_content() {
        let tuning = tuning_where(|t| {
            t.decay_per_tick.insert("hunger".into(), -1.0);
        });
        assert!(matches!(
            compile_tuned(tuning).unwrap_err(),
            ContentError::NegativeValue { .. }
        ));

        let mut act = snack();
        act.advertises.insert("energy".into(), -12.0);
        let pack = compile_objects(full_needs(), one_object(act))
            .expect("a negative advert is a cost, not invalid content");
        assert_eq!(
            pack.objects[0].interactions[0].advertises,
            vec![
                (NeedId::Hunger.index() as u8, 35.0),
                (NeedId::Energy.index() as u8, -12.0),
            ],
            "the negative delta must reach the pack with its sign intact, \
             and on its own need"
        );
    }

    /// Zero sits exactly on `check_number`'s boundary, and the boundary
    /// is a content decision rather than an implementation detail, so it
    /// is pinned rather than left to whichever comparison operator got
    /// typed. Both meanings are legitimate content: a decay rate of zero
    /// is a need that does not decay, and an advert of zero is a need
    /// this interaction names but does nothing for, which the sparse
    /// advert map treats as distinct from not naming it at all.
    ///
    /// Without this, `<` and `<=` are interchangeable in `check_number`
    /// and nothing in the suite moves. `cargo mutants` found exactly
    /// that survivor.
    #[test]
    fn zero_is_a_legal_decay_rate_and_a_legal_advert() {
        let tuning = tuning_where(|t| {
            t.decay_per_tick.insert("hunger".into(), 0.0);
        });
        let mut act = snack();
        act.advertises.insert("energy".into(), 0.0);

        let pack = compile_all(full_needs(), one_object(act), tuning)
            .expect("zero is in range, not invalid");
        assert_eq!(pack.decay_per_tick[NeedId::Hunger.index()], 0.0);
        assert_eq!(
            pack.objects[0].interactions[0].advertises,
            vec![
                (NeedId::Hunger.index() as u8, 35.0),
                (NeedId::Energy.index() as u8, 0.0),
            ],
            "a zero advert must survive compilation rather than being dropped"
        );
    }

    /// The pack is serialised and hashed downstream, so a
    /// nondeterministic order would surface as a spurious content diff
    /// rather than as an obvious bug.
    ///
    /// The three needs are chosen so that `BTreeMap`'s name ordering is
    /// the exact reverse of the index ordering the pack wants: comfort
    /// (6), energy (1), hunger (0). Deleting the sort therefore produces
    /// `[6, 1, 0]`, and the test cannot pass on an accidental agreement
    /// between the two orders. The precondition is asserted below rather
    /// than assumed, so renumbering `NeedId` fails loudly here instead of
    /// quietly decaying this into a tautology.
    #[test]
    fn advertises_are_sorted_by_need_index() {
        let act = snack_advertising_three_needs();

        // Read the precondition off the fixture itself rather than off a
        // second copy of it, so the two cannot drift apart. These are
        // the indices in the order the source `BTreeMap` hands them
        // over, which is what the pack must NOT keep.
        let name_order: Vec<u8> = act
            .advertises
            .keys()
            .map(|n| NeedId::from_name(n).expect("known need").index() as u8)
            .collect();
        let mut index_order = name_order.clone();
        index_order.sort_unstable();
        assert_ne!(
            name_order, index_order,
            "name order must differ from index order, or this test proves nothing"
        );

        let pack = compile_objects(full_needs(), one_object(act)).expect("valid");
        let advertises = &pack.objects[0].interactions[0].advertises;

        assert_eq!(
            *advertises,
            vec![
                (NeedId::Hunger.index() as u8, 35.0),
                (NeedId::Energy.index() as u8, 3.0),
                (NeedId::Comfort.index() as u8, 5.0),
            ],
            "adverts must be index-ordered, with each delta still on its own need"
        );

        let indices: Vec<u8> = advertises.iter().map(|(i, _)| *i).collect();
        assert_eq!(indices, index_order);
        assert_eq!(indices.len(), 3);
    }

    /// Every other test in this module gives all seven needs the same
    /// decay rate, so writing every rate into one slot, or into the
    /// wrong slot, would leave them all green.
    ///
    /// The table's iteration order pins the slot mapping for free now
    /// that the rates are keyed by name: a `BTreeMap` hands them over
    /// alphabetically - bladder, comfort, energy, fun, hunger, hygiene,
    /// social, which is indices 3, 6, 1, 5, 0, 2, 4 - so writing them out
    /// in arrival order would produce a completely different array. The
    /// precondition below states that rather than leaving it to the
    /// reader, so renumbering `NeedId` fails loudly here instead of
    /// quietly decaying this into a tautology.
    #[test]
    fn decay_rates_land_at_their_own_need_index() {
        let tuning = distinct_tuning();
        let arrival: Vec<usize> = tuning
            .decay_per_tick
            .keys()
            .map(|name| NeedId::from_name(name).expect("known need").index())
            .collect();
        let mut sorted = arrival.clone();
        sorted.sort_unstable();
        assert_ne!(
            arrival, sorted,
            "the table's name order must differ from index order, or this \
             test cannot see a rate written into the slot it arrived in"
        );

        let pack = compile_tuned(tuning).expect("valid");

        for id in NeedId::ALL {
            assert_eq!(
                pack.decay_per_tick[id.index()],
                distinct_decay(id),
                "{}'s decay landed in the wrong slot",
                id.as_str()
            );
        }
    }

    /// The byte-level determinism anchor for the whole pipeline.
    ///
    /// Task 3 could only pin that one `BTreeMap` iterates sorted, and
    /// only probabilistically, because nothing serialised anything yet.
    /// This pins the artefact Task 5's `build.rs` actually writes and
    /// the runtime actually reads, deterministically: advert order,
    /// decay slot order, field order and the postcard encoding all show
    /// up in these bytes, so an ordering regression anywhere in the
    /// pipeline moves them.
    ///
    /// The fixture is chosen so the bytes are sensitive rather than
    /// decorative: seven distinct decay rates whose alphabetical arrival
    /// order is nothing like the index order they are stored in, three
    /// adverts whose name order reverses their index order, and a
    /// non-square lot whose two walls are declared out of sorted order.
    ///
    /// If this fails, ask which of two things happened. A deliberate
    /// change to the pack format needs the vector regenerated and every
    /// previously written pack rebuilt. Anything else is a determinism
    /// regression, and the vector is doing its job.
    /// The floor still binds a conversation now that clips decide its length.
    ///
    /// `sample_duration` is what applies `min_interaction_ticks`, and a voiced
    /// conversation never reaches it. Without this check two one-tick clips
    /// compile and make a two-tick conversation that delivers a fraction of
    /// what it advertises: verbatim the silent lie `ClippedDuration` exists to
    /// make unauthorable, arriving through the one door that rule never
    /// covered.
    #[test]
    fn a_voice_pair_below_the_interaction_floor_is_rejected() {
        // The fixture's floor is 3 rather than the shipped 12, so these are
        // stated against `distinct_tuning`'s value. Reading it rather than
        // restating it is what stops the test passing for the wrong reason if
        // the fixture is ever retuned.
        let floor = distinct_tuning().min_interaction_ticks;
        assert_eq!(floor, 3, "this test is written against the fixture's floor");

        assert!(
            compile_voice_clips(&["a", "b"], vec![2, 1]).is_ok(),
            "a pair meeting the floor exactly must compile"
        );

        let err =
            compile_voice_clips(&["a", "b"], vec![1, 1]).expect_err("two ticks is under the floor");
        assert!(
            matches!(
                err,
                ContentError::VoicePairBelowFloor { ticks: 2, floor: 3 }
            ),
            "expected the floor rejection, got {err:?}"
        );

        // The SHORTEST possible pair is what matters, not the first two: the
        // draw is uniform over distinct pairs and will make that one.
        let err = compile_voice_clips(&["a", "b", "c"], vec![40, 1, 1])
            .expect_err("the two shortest still total two");
        assert!(
            matches!(err, ContentError::VoicePairBelowFloor { ticks: 2, .. }),
            "the check must sort rather than take the first two, got {err:?}"
        );

        // One clip cannot make a pair, so there is no conversation to floor.
        assert!(
            compile_voice_clips(&["a"], vec![1]).is_ok(),
            "a single clip is the no-voice case and is not subject to the floor"
        );
    }

    /// Compiles just a voice library against the shipped tuning.
    fn compile_voice_clips(ids: &[&str], ticks: Vec<u32>) -> Result<ContentPack, ContentError> {
        compile(
            full_needs(),
            one_object(snack_advertising_three_needs()),
            distinct_lot(),
            test_atlas(),
            distinct_tuning(),
            PersonalitiesFile { archetype: vec![] },
            HouseholdFile { sim: vec![] },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile { chain: vec![] },
            VoiceFile {
                clip: ids
                    .iter()
                    .map(|id| VoiceClipDef {
                        id: (*id).to_string(),
                    })
                    .collect(),
            },
            ticks,
            SkillsFile::default(),
        )
    }

    #[test]
    fn issue314_purposeful_fight_tuning_rejects_nonfinite_and_invalid_ranges() {
        macro_rules! rejects {
            ($field:ident, $value:expr) => {{
                let mut tuning = full_tuning();
                tuning.$field = $value;
                assert!(matches!(compile_tuned(tuning), Err(ContentError::FightTuningOutOfRange { key }) if key == stringify!($field)));
            }};
        }
        rejects!(fight_mood_bad_multiplier, f32::NAN);
        rejects!(fight_mood_bad_multiplier, f32::INFINITY);
        rejects!(fight_mood_good_multiplier, f32::NAN);
        rejects!(fight_mood_good_multiplier, f32::INFINITY);
        rejects!(fight_opinion_strength, f32::NAN);
        rejects!(fight_opinion_strength, f32::INFINITY);
        rejects!(fight_severity_reference, f32::NAN);
        rejects!(fight_severity_reference, f32::INFINITY);
        rejects!(chore_fight_response_base, f32::NAN);
        rejects!(chore_fight_response_base, f32::INFINITY);
        rejects!(chore_fight_response_cleanliness, f32::NAN);
        rejects!(chore_fight_response_cleanliness, f32::INFINITY);
        rejects!(chore_fight_response_responsibility, f32::NAN);
        rejects!(chore_fight_response_responsibility, f32::INFINITY);
        rejects!(chore_fight_response_commitment, f32::NAN);
        rejects!(chore_fight_response_commitment, f32::INFINITY);
        rejects!(chore_fight_response_preference, f32::NAN);
        rejects!(chore_fight_response_preference, f32::INFINITY);
        rejects!(chore_fight_response_affinity, f32::NAN);
        rejects!(chore_fight_response_affinity, f32::INFINITY);
        rejects!(chore_fight_response_mood, f32::NAN);
        rejects!(chore_fight_response_mood, f32::INFINITY);
        rejects!(chore_repair_base, f32::NAN);
        rejects!(chore_repair_base, f32::INFINITY);
        rejects!(chore_repair_cleanliness, f32::NAN);
        rejects!(chore_repair_cleanliness, f32::INFINITY);
        rejects!(fight_grievance_ticks, 0);
        rejects!(fight_history_ticks, 359);
        rejects!(fight_repeat_grievance_ticks, 100_801);
        rejects!(chore_fight_response_ticks, 0);
        rejects!(fight_mood_bad_multiplier, 0.9);
        rejects!(fight_mood_good_multiplier, 1.1);
        rejects!(fight_severity_reference, 0.0);
        rejects!(chore_fight_response_base, -0.01);
        rejects!(chore_repair_cleanliness, 1.01);
    }

    #[test]
    fn issue314_raw_content_selects_attributed_rules_without_changing_save_identity() {
        let mut pack = compile_tuned(full_tuning()).unwrap();
        assert_eq!(pack.tuning.fight_rules, crate::FightRules::Attributed);
        let fingerprint = crate::content_fingerprint(&pack);
        pack.tuning.fight_rules = crate::FightRules::Published;
        assert_eq!(crate::content_fingerprint(&pack), fingerprint);
    }

    #[test]
    fn issue314_live_values_compile_and_historical_chance_remains_published() {
        let current = crate::pack().tuning;
        assert_eq!(current.fight_chance_per_tick, 0.001);
        assert_eq!(current.fight_rules, crate::FightRules::Attributed);
        assert_eq!(current.chore_fight_response_base, 0.80);
        assert_eq!(current.fight_grievance_ticks, 360);
        assert_eq!(current.fight_history_ticks, 10_080);
        assert_eq!(current.fight_repeat_grievance_ticks, 1_440);
        assert_eq!(current.chore_fight_response_ticks, 240);
        assert_eq!(crate::Tuning::SHIPPED_FIGHT_CHANCE_PER_TICK, 0.01);
        for historical in [
            crate::pre_books_pack(),
            crate::published_pre_books_pack(),
            crate::affinity_pre_books_pack(),
            crate::latest_pre_books_pack(),
            crate::contextual_pre_books_pack(),
        ] {
            assert_eq!(historical.tuning.fight_chance_per_tick, 0.01);
            assert_eq!(historical.tuning.fight_rules, crate::FightRules::Published);
            assert_eq!(historical.tuning.chore_fight_response_base, 0.80);
        }
    }

    #[test]
    fn a_compiled_pack_serialises_to_a_stable_golden_vector() {
        let mut pack = compile_bare(
            full_needs(),
            one_object(snack_advertising_three_needs()),
            distinct_lot(),
            test_atlas(),
            distinct_tuning(),
        )
        .expect("valid");
        pack.tuning.fight_rules = crate::FightRules::Published;
        let bytes = postcard::to_allocvec(&pack).expect("pack must serialise");
        assert!(
            !GOLDEN_PACK_BYTES.is_empty(),
            "an emptied vector would assert nothing"
        );
        let (published, rest) = postcard::take_from_bytes::<
            crate::published_pack_wire::Published2fContentPack,
        >(GOLDEN_PACK_BYTES)
        .expect("frozen published witness decodes strictly");
        assert!(rest.is_empty());
        assert_eq!(
            postcard::to_allocvec(&published).unwrap(),
            GOLDEN_PACK_BYTES
        );
        let (old, rest) = postcard::take_from_bytes::<
            crate::published_pack_wire::PublishedContentPack,
        >(PRE_NEEDS_GOLDEN_PACK_BYTES)
        .expect("immutable earlier published witness");
        assert!(rest.is_empty());
        assert_eq!(
            postcard::to_allocvec(&old).unwrap(),
            PRE_NEEDS_GOLDEN_PACK_BYTES
        );
        let old: ContentPack = old.into();
        assert_eq!(bytes, postcard::to_allocvec(&old).unwrap());
        let expected: ContentPack = published.into();
        assert_eq!(bytes, postcard::to_allocvec(&expected).unwrap());
    }

    #[test]
    fn book_seat_contracts_compile_and_require_physical_seats() {
        for seat_use in [crate::SeatUse::One, crate::SeatUse::All] {
            let mut object = reading_object();
            object.interaction[0].book_reading = true;
            object.interaction[0].seat_use = seat_use;
            let mut objects = one_object(snack());
            objects.object = vec![object];
            assert!(
                compile_objects(full_needs(), objects).is_err(),
                "seated actions need physical seats"
            );

            let mut object = reading_object();
            object.interaction[0].book_reading = true;
            object.interaction[0].seat_use = seat_use;
            object.seat = vec![crate::schema::SeatDef {
                id: "place".into(),
                x: 0.0,
                y: 0.0,
                facing: "SE".into(),
                approaches: vec![(0, -1)],
            }];
            let mut objects = one_object(snack());
            objects.object = vec![object];
            let pack = compile_objects(full_needs(), objects).unwrap();
            assert!(pack.objects[0].interactions[0].book_reading);
            assert_eq!(pack.objects[0].interactions[0].seat_use, seat_use);
        }
    }

    #[test]
    fn layered_single_user_actions_must_admit_exactly_one_person() {
        let layered = || {
            Some(crate::pack::ModelMetadata {
                category_id: "other".into(),
                category_label: "Other".into(),
                type_id: "thing".into(),
                type_label: "Thing".into(),
                rooms: vec!["kitchen".into()],
            })
        };
        let media = |mut action: InteractionDef| {
            action.media = Some(crate::pack::MediaBehavior::Television);
            action
        };
        for (metadata, action, slots, accepted) in [
            (layered(), snack(), 1, true),
            (layered(), snack(), 2, false),
            (layered(), media(snack()), 2, true),
            (None, snack(), 2, true),
        ] {
            let mut action = action;
            action.slots = slots;
            let mut objects = one_object(action);
            objects.object[0].metadata = metadata.clone();
            let compiled = compile_objects(full_needs(), objects);
            assert_eq!(
                compiled.is_ok(),
                accepted,
                "layered {} with {slots}: {:?}",
                metadata.is_some(),
                compiled.err()
            );
        }
    }

    #[test]
    fn a_default_action_must_name_one_of_the_objects_actions() {
        for (default, expected) in [
            (None, Some(0)),
            (Some("second_snack"), Some(1)),
            (Some("missing"), None),
        ] {
            let mut objects = one_object(snack());
            let mut second = snack();
            second.id = "second_snack".into();
            second.duration_ticks += 1;
            objects.object[0].interaction.push(second);
            objects.object[0].default_action = default.map(str::to_string);
            let compiled = compile_objects(full_needs(), objects);
            assert_eq!(
                compiled
                    .ok()
                    .map(|pack| pack.objects[0].default_interaction),
                expected,
                "{default:?}"
            );
        }
    }

    #[test]
    fn seat_action_capacity_must_match_the_furnitures_seats() {
        let seat = |id: &str, x: f32| crate::schema::SeatDef {
            id: id.into(),
            x,
            y: 0.0,
            facing: "SE".into(),
            approaches: vec![(0, -1)],
        };
        for (seat_use, slots, accepted) in [
            (crate::SeatUse::One, 1, false),
            (crate::SeatUse::One, 2, true),
            (crate::SeatUse::One, 3, false),
            (crate::SeatUse::All, 1, true),
            (crate::SeatUse::All, 2, false),
        ] {
            let mut object = reading_object();
            object.interaction[0].seat_use = seat_use;
            object.interaction[0].slots = slots;
            object.seat = vec![seat("left", -0.25), seat("right", 0.25)];
            let mut objects = one_object(snack());
            objects.object = vec![object];
            assert_eq!(
                compile_objects(full_needs(), objects).is_ok(),
                accepted,
                "{seat_use:?} with {slots} on two seats"
            );
        }
        for (seats, accepted) in [
            (usize::from(u8::MAX), true),
            (usize::from(u8::MAX) + 1, false),
        ] {
            let mut object = reading_object();
            object.interaction[0].seat_use = crate::SeatUse::One;
            object.interaction[0].slots = u8::MAX;
            object.seat = (0..seats)
                .map(|n| seat(&format!("s{n}"), n as f32 / 1024.0 - 0.25))
                .collect();
            let mut objects = one_object(snack());
            objects.object = vec![object];
            assert_eq!(
                compile_objects(full_needs(), objects).is_ok(),
                accepted,
                "{seats} seats"
            );
        }
    }

    #[test]
    fn book_seat_contracts_cannot_attach_to_social_only_actions() {
        let tuning = compile_tuned(full_tuning()).unwrap().tuning;
        for (reading, seat_use) in [
            (true, crate::SeatUse::Exclusive),
            (false, crate::SeatUse::One),
            (false, crate::SeatUse::All),
        ] {
            let mut action = snack();
            action.visual = None;
            action.book_reading = reading;
            action.seat_use = seat_use;
            assert!(compile_social(
                SocialFile {
                    interaction: vec![action]
                },
                &tuning
            )
            .is_err());
        }
    }

    // ---- Tuning --------------------------------------------------------
    //
    // Presence is serde's rule and lives in `schema.rs`; these are the
    // rules about MEANING, each of which a well-typed file can break.
    // Per [L26] the rejection tests are half the surface, so
    // `compiles_tuning_into_the_pack` states what the validator builds
    // and every rejection below is paired with the value on the other
    // side of its boundary.

    /// The accepting half. Every knob is read back, against a fixture
    /// where no two of them are interchangeable, so a field written into
    /// a neighbouring slot is visible.
    #[test]
    fn compiles_tuning_into_the_pack() {
        let tuning = compile_tuned(full_tuning()).expect("valid").tuning;

        assert_eq!(tuning.action_threshold, 0.25);
        assert_eq!(tuning.choice_temperature, 0.5);
        assert_eq!(tuning.idle_threshold, 0.125);
        assert_eq!(tuning.wander_pause_ticks, 9);
        assert_eq!(tuning.duration_variance, 0.75);
        assert_eq!(tuning.min_interaction_ticks, 3);
        assert_eq!(tuning.rng_seed, 300);
        assert_eq!(tuning.max_queued_intents, 7);
        // 11 rather than 7, so a compile step that filled either cap
        // from the other is visible here as well as in the golden bytes.
        assert_eq!(tuning.max_queued_commands, 11);
        // 13, sharing a value with nothing above it. This knob is read
        // by nobody in the workspace - the shell reads it across the
        // WASM boundary - so [L29] applies with full force: without this
        // line, a compile step that dropped it or filled it from
        // `max_queued_commands` would be caught by the golden vector
        // alone, and a golden vector is regenerated by whoever breaks it.
        assert_eq!(tuning.need_bar_refresh_ms, 13);
        // The M2e trio, distinct values per [L29] like everything above.
        assert_eq!(tuning.hobby_multiplier, 1.75);
        assert_eq!(tuning.at_work_decay_scale, 0.6);
        assert_eq!(tuning.neglect_floor, 23.0);
        assert_eq!(tuning.neglect_bleed_per_tick, 0.0078125);
        assert_eq!(tuning.wander_radius_tiles, 29);
        assert_eq!(tuning.resale_fraction, 0.40625);
        assert_eq!(tuning.skill_level_cost, 0.0859375);
        assert_eq!(tuning.skill_level_growth, 1.34375);
        assert_eq!(tuning.habituation_max, 3.25);
        assert_eq!(tuning.overdoing_threshold, 1.125);
        assert_eq!(tuning.overdoing_penalty, 17.5);
        assert_eq!(tuning.sick_threshold, 2.75);
        assert_eq!(tuning.sick_penalty, 22.5);
        assert_eq!(tuning.first_weekday, 4);
        assert_eq!(tuning.affinity_from_trait, 0.6875);
        assert_eq!(tuning.affinity_presence_threshold, 0.296875);
        assert_eq!(tuning.affinity_presence_points, 10.5);
        assert_eq!(tuning.affinity_presence_extra_points, 3.125);
        assert_eq!(tuning.affinity_presence_extra_cap, 27);
        assert_eq!(tuning.affinity_use_points, 14.5);
        assert_eq!(tuning.affinity_use_feeling_per_hour, 0.0234375);
        assert_eq!(tuning.affinity_loves_from, 1.46875);
        assert_eq!(tuning.affinity_hates_to, 0.28125);
        assert_eq!(tuning.affinity_band_loves, 0.5625);
        assert_eq!(tuning.affinity_band_likes, 0.1875);
        assert_eq!(tuning.affinity_from_mild_trait, 0.34375);
        assert_eq!(tuning.hated_communal_chance, 0.35);
        assert_eq!(tuning.burn_chance_novice, 0.12);
        assert_eq!(tuning.burn_chance_master, 0.002);
        assert_eq!(tuning.burnt_meal_mood_penalty, 10.0);
        assert_eq!(tuning.burnt_meal_mood_ticks, 240);
        assert_eq!(tuning.fight_affinity_threshold, -0.9);
        assert_eq!(tuning.fight_chance_per_tick, 0.01);
        assert_eq!(tuning.fight_relationship_loss, 0.1);
        assert_eq!(tuning.fight_mood_penalty, 12.0);
        assert_eq!(tuning.fight_mood_ticks, 480);
        assert_eq!(tuning.land_strip_depth, 10);
        assert_eq!(tuning.land_price_cents, 15_000);
        assert_eq!(tuning.land_price_step_cents, 15);
        assert_eq!(tuning.career_review_noise, 10.0);
        assert_eq!(tuning.career_poor_threshold, 40.0);
        assert_eq!(tuning.career_good_threshold, 65.0);
        assert_eq!(tuning.career_search_tick, 540);
        assert_eq!(tuning.career_mood_fired_ticks, 5760);
        assert_eq!(tuning.days_per_season, 7);
        assert_eq!(tuning.first_season, 0);
        assert_eq!(
            tuning.season_yard_looks,
            [
                [0.0, 1.0, 0.0],
                [-20.0, 0.85, 0.04],
                [-45.0, 0.9, -0.05],
                [12.0, 0.3, 0.14]
            ]
        );
    }

    /// Careers (issue 249): each knob's range, and the two orderings.
    #[test]
    fn rejects_career_tuning_outside_its_ranges() {
        type Change = Box<dyn Fn(&mut TuningFile)>;
        let cases: Vec<(&str, Change)> = vec![
            (
                "career_review_noise",
                Box::new(|t| t.career_review_noise = 51.0),
            ),
            (
                "career_poor_threshold",
                Box::new(|t| t.career_poor_threshold = 70.0),
            ),
            (
                "career_good_threshold",
                Box::new(|t| t.career_good_threshold = 101.0),
            ),
            ("career_fire_base", Box::new(|t| t.career_fire_base = 1.5)),
            (
                "career_search_tick",
                Box::new(|t| t.career_search_tick = 10081),
            ),
            (
                "career_change_fit",
                Box::new(|t| t.career_change_fit = -2.0),
            ),
            (
                "career_job_misery",
                Box::new(|t| t.career_job_misery = 70.0),
            ),
            (
                "career_mood_fired",
                Box::new(|t| t.career_mood_fired = -1.0),
            ),
            (
                "career_mood_fired_ticks",
                Box::new(|t| t.career_mood_fired_ticks = 0),
            ),
        ];
        for (expected, change) in cases {
            match compile_tuned(tuning_where(change)) {
                Err(ContentError::CareerTuningOutOfRange { key }) => assert_eq!(key, expected),
                other => panic!("{expected}: {other:?}"),
            }
        }
    }

    /// Weighted selection divides by the temperature, so zero is a
    /// division by zero whose result is `NaN`, and `NaN` loses every
    /// comparison: a sim would stop choosing anything at all, forever,
    /// with no panic and no log. A negative temperature is worse than
    /// meaningless - it inverts the softmax, so the least urgent option
    /// becomes the most likely.
    ///
    /// **The habituation floor's two bounds, and there was no test for
    /// either.** Three mutants survived the whole workspace here, found by
    /// the M2b sweep: `||` to `&&`, and `> 1.0` to `== 1.0` and to `>= 1.0`.
    ///
    /// The floor is a MULTIPLIER applied to a fully habituated
    /// interaction's benefit, so each bound fails in its own quiet way and
    /// neither fails loudly:
    ///
    /// - **Zero** makes a saturated interaction worth exactly nothing, so
    ///   the last object satisfying some need can become permanently
    ///   unselectable. That is a need going unsatisfiable dynamically,
    ///   which `every_declared_need_can_be_satisfied_by_some_interaction`
    ///   is static and cannot see.
    /// - **Above one** turns habituation into a REWARD for repetition: the
    ///   more a sim does something the better it scores, which is the
    ///   mechanic inverted rather than disabled.
    ///
    /// Four cases, and each one is the only input that kills one of the
    /// three mutants:
    ///
    /// - `0.0` is `<= 0.0` and NOT `> 1.0`, so it separates `||` from `&&`;
    /// - `1.5` is `> 1.0` and NOT `<= 0.0`, so it separates them the other
    ///   way, and it also kills `> 1.0` becoming `== 1.0`;
    /// - `1.0` must be ACCEPTED, which is what kills `>` becoming `>=`.
    ///   A floor of 1 disables the effect and that is legal;
    /// - a negative, because the range is a range and not a sign check.
    #[test]
    fn rejects_a_hobby_multiplier_below_one_and_accepts_the_disable() {
        // 0.5 is the value that pins `<` against `==` (both reject 0.99
        // shapes only if the comparison is a real range test), and the
        // failure it guards is the mechanic INVERTED: a hobby paying
        // less for being loved, silently, behind a tuning typo.
        for bad in [0.5, 0.0, -1.0] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.hobby_multiplier = bad)).unwrap_err(),
                ContentError::HobbyMultiplierBelowOne { value: bad },
                "a hobby_multiplier of {bad} pays less for love"
            );
        }
        // Exactly 1.0 is ACCEPTED - the documented disable - and it is
        // the input that pins `<` against `<=`.
        let pack = compile_tuned(tuning_where(|t| t.hobby_multiplier = 1.0))
            .expect("1.0 is the legal disable");
        assert_eq!(pack.tuning.hobby_multiplier, 1.0);
    }

    /// [SK-model]: the first rung must cost something, or every attempt
    /// would climb the whole ladder at once, and a later rung must not cost
    /// less than the one before, or the top would arrive faster than the
    /// middle.
    #[test]
    fn rejects_a_free_skill_ladder_and_a_shrinking_one() {
        for bad in [0.0, -0.1] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.skill_level_cost = bad)).unwrap_err(),
                ContentError::SkillLevelCostOutOfRange { value: bad },
                "a skill_level_cost of {bad} makes level 1 free"
            );
        }
        for bad in [0.9, 0.0] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.skill_level_growth = bad)).unwrap_err(),
                ContentError::SkillLevelGrowthBelowOne { value: bad },
                "a skill_level_growth of {bad} makes later levels cheaper"
            );
        }
        for bad in [f32::NAN, f32::INFINITY] {
            assert!(
                matches!(
                    compile_tuned(tuning_where(|t| t.skill_level_cost = bad)),
                    Err(ContentError::SkillLevelCostOutOfRange { .. })
                ),
                "a skill_level_cost of {bad} is no ladder"
            );
            assert!(
                matches!(
                    compile_tuned(tuning_where(|t| t.skill_level_growth = bad)),
                    Err(ContentError::SkillLevelGrowthBelowOne { .. })
                ),
                "a skill_level_growth of {bad} is no ladder"
            );
        }
        // Exactly 1 is accepted: every level costs the same.
        let pack = compile_tuned(tuning_where(|t| t.skill_level_growth = 1.0))
            .expect("a flat ladder is legal");
        assert_eq!(pack.tuning.skill_level_growth, 1.0);
    }

    #[test]
    fn rejects_a_negative_neglect_bleed_and_accepts_zero() {
        // -0.25 pins `<` against `==`; the failure is [S1] broken by a
        // sign error - starvation EARNING satisfaction.
        for bad in [-0.25, -f32::MIN_POSITIVE] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.neglect_bleed_per_tick = bad)).unwrap_err(),
                ContentError::NegativeNeglectBleed { value: bad },
                "a bleed of {bad} would pay for neglect"
            );
        }
        // Zero is ACCEPTED - the documented disable - and pins `<`
        // against `<=`.
        let pack = compile_tuned(tuning_where(|t| t.neglect_bleed_per_tick = 0.0))
            .expect("0.0 is the legal disable");
        assert_eq!(pack.tuning.neglect_bleed_per_tick, 0.0);
    }

    #[test]
    fn rejects_a_habituation_floor_outside_zero_exclusive_to_one_inclusive() {
        for bad in [0.0, -0.25, 1.5, f32::MAX] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.habituation_floor = bad)).unwrap_err(),
                ContentError::HabituationFloorOutOfRange { value: bad },
                "a habituation_floor of {bad} either makes an interaction                  permanently worthless or rewards repetition"
            );
        }

        // Both ends of what IS legal. 1.0 is the one that pins `>` rather
        // than `>=`; the smallest positive float is the other side of the
        // `<=` boundary, and is legal however useless.
        for good in [1.0, f32::MIN_POSITIVE] {
            let pack = compile_tuned(tuning_where(|t| t.habituation_floor = good))
                .unwrap_or_else(|e| panic!("a floor of {good} is legal; got {e}"));
            assert_eq!(pack.tuning.habituation_floor, good);
        }
    }

    /// Zero is the case that pins `<=` rather than `<`, and the smallest
    /// positive float is the other side of that boundary.
    #[test]
    fn rejects_a_non_positive_choice_temperature() {
        for bad in [0.0, -0.5, -f32::MIN_POSITIVE] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.choice_temperature = bad)).unwrap_err(),
                ContentError::NonPositiveTemperature { value: bad },
                "a choice_temperature of {bad} divides selection by zero or inverts it"
            );
        }

        let pack = compile_tuned(tuning_where(|t| t.choice_temperature = f32::MIN_POSITIVE))
            .expect("any positive temperature is legal, however small");
        assert_eq!(pack.tuning.choice_temperature, f32::MIN_POSITIVE);
    }

    /// A floor of zero ticks is an interaction that can finish on the
    /// tick it starts. Nothing downstream divides by it, so it fails by
    /// looking wrong rather than by crashing, which is exactly the shape
    /// [D9] exists to catch at build time.
    ///
    /// One tick is asserted as legal on the other side of the boundary,
    /// so the rule cannot be "at least 2" and pass this test.
    #[test]
    fn rejects_a_zero_interaction_floor() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.min_interaction_ticks = 0)).unwrap_err(),
            ContentError::ZeroInteractionFloor
        );

        let pack = compile_tuned(tuning_where(|t| t.min_interaction_ticks = 1))
            .expect("one tick is a legal floor, if a short one");
        assert_eq!(pack.tuning.min_interaction_ticks, 1);
    }

    /// Issue 315: the fill limit runs from the interaction floor to a day.
    /// Both ends are legal, and one tick either side of them is refused, so
    /// the rule can be neither "at least the floor plus one" nor "below a
    /// day".
    #[test]
    fn rejects_a_fill_limit_outside_the_floor_and_a_day() {
        let floor = tuning_where(|_| {}).min_interaction_ticks;
        for bad in [0, floor - 1, 1441, u32::MAX] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.need_fill_max_ticks = bad)).unwrap_err(),
                ContentError::NeedFillMaxTicksOutOfRange { value: bad, floor },
                "{bad}"
            );
        }
        for legal in [floor, 240, 1440] {
            let pack = compile_tuned(tuning_where(|t| t.need_fill_max_ticks = legal))
                .unwrap_or_else(|error| panic!("{legal}: {error}"));
            assert_eq!(pack.tuning.need_fill_max_ticks, legal);
        }
    }

    /// Zero wander attempts does not mean "wander less". A wander
    /// destination is drawn and then pathed to, and the attempt count is
    /// how many draws a sim gets, so zero means the loop never runs and
    /// the sim never wanders at all - the standing-still behaviour [D-5]
    /// exists to remove, back again and looking exactly like a feature
    /// that was never built.
    ///
    /// One attempt is asserted legal on the other side of the boundary,
    /// so the rule cannot be "at least 2" and pass this test.
    #[test]
    fn rejects_zero_wander_attempts() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.wander_attempts = 0)).unwrap_err(),
            ContentError::ZeroWanderAttempts
        );

        let pack = compile_tuned(tuning_where(|t| t.wander_attempts = 1))
            .expect("a single attempt is legal, if a stubborn sim it is not");
        assert_eq!(pack.tuning.wander_attempts, 1);
    }

    /// [SL-pay]: a resale fraction is in `[0, 1]`, both ends included, and
    /// finite. Each side just past the range is refused, so neither bound can
    /// quietly move.
    #[test]
    fn validates_the_resale_fraction_range() {
        for value in [-0.001, 1.001] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.resale_fraction = value)).unwrap_err(),
                ContentError::ResaleFractionOutOfRange { value },
                "{value}"
            );
        }
        for value in [0.0, 1.0] {
            let pack = compile_tuned(tuning_where(|t| t.resale_fraction = value))
                .expect("both ends of the range are legal");
            assert_eq!(pack.tuning.resale_fraction, value);
        }
        assert!(matches!(
            compile_tuned(tuning_where(|t| t.resale_fraction = f32::NAN)).unwrap_err(),
            ContentError::NonFiniteValue { .. }
        ));
    }

    /// [CS-command]: a newcomer's name may be 1 to 256 characters long, both
    /// ends allowed, so it is never empty and always fits the loader's limit
    /// on saved text; and a newcomer may wear at least one trait.
    #[test]
    fn validates_the_housemate_limits() {
        for value in [0, 257] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.housemate_name_max_chars = value)).unwrap_err(),
                ContentError::HousemateNameLimitOutOfRange { value },
                "{value}"
            );
        }
        for value in [1, 256] {
            let pack = compile_tuned(tuning_where(|t| t.housemate_name_max_chars = value))
                .expect("both ends of the range are legal");
            assert_eq!(pack.tuning.housemate_name_max_chars, value);
        }
        assert_eq!(
            compile_tuned(tuning_where(|t| t.housemate_max_traits = 0)).unwrap_err(),
            ContentError::HousemateTraitLimitIsZero
        );
        let pack = compile_tuned(tuning_where(|t| t.housemate_max_traits = 1)).unwrap();
        assert_eq!(pack.tuning.housemate_max_traits, 1);
    }

    /// [FL-content] in `docs/specs/2026-09-22-floors.md`: a covering needs a
    /// name the tool can show, names do not repeat, and a shift outside the
    /// range the shader is built for is refused, as a yard's is.
    #[test]
    fn validates_the_floor_coverings() {
        use crate::schema::CoveringDef;
        let covering = |name: &str, hue: f32| CoveringDef {
            name: name.to_string(),
            hue,
            strength: 1.0,
            lightness: 0.0,
        };
        let compile_with = |coverings: Vec<CoveringDef>| {
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot_where(|lot| lot.covering = coverings),
                test_atlas(),
                full_tuning(),
            )
        };

        let pack = compile_with(vec![covering("Boards", 18.0), covering("Tiles", -25.0)])
            .expect("two named coverings compile");
        assert_eq!(
            pack.coverings
                .iter()
                .map(|c| (c.name.as_str(), c.look[0]))
                .collect::<Vec<_>>(),
            [("Boards", 18.0), ("Tiles", -25.0)],
            "the authored order is the covering ids"
        );
        assert!(compile_with(Vec::new())
            .expect("a lot may offer none")
            .coverings
            .is_empty());

        assert_eq!(
            compile_with(vec![covering("   ", 0.0)]).unwrap_err(),
            ContentError::EmptyCoveringName
        );
        assert_eq!(
            compile_with(vec![covering("Boards", 0.0), covering("Boards", 10.0)]).unwrap_err(),
            ContentError::DuplicateCoveringName {
                name: "Boards".to_string()
            }
        );
        assert_eq!(
            compile_with(vec![covering("Boards", 181.0)]).unwrap_err(),
            ContentError::LookOutOfRange {
                look: "covering Boards".to_string(),
                field: "hue".to_string()
            }
        );
    }

    #[test]
    fn every_mood_knob_is_copied_to_its_own_compiled_field() {
        type SetFile = fn(&mut TuningFile);
        type SetPack = fn(&mut Tuning);
        let setters: &[(SetFile, SetPack)] = &[
            (
                |t| t.mood_critical_need_level *= 0.875,
                |t| t.mood_critical_need_level *= 0.875,
            ),
            (
                |t| t.mood_low_need_level *= 1.125,
                |t| t.mood_low_need_level *= 1.125,
            ),
            (
                |t| t.mood_needs_met_level *= 0.875,
                |t| t.mood_needs_met_level *= 0.875,
            ),
            (
                |t| t.mood_critical_need_penalty *= 0.875,
                |t| t.mood_critical_need_penalty *= 0.875,
            ),
            (
                |t| t.mood_low_need_penalty *= 0.875,
                |t| t.mood_low_need_penalty *= 0.875,
            ),
            (
                |t| t.mood_needs_met_bonus *= 0.875,
                |t| t.mood_needs_met_bonus *= 0.875,
            ),
            (
                |t| t.mood_condition_penalty *= 0.875,
                |t| t.mood_condition_penalty *= 0.875,
            ),
            (
                |t| t.mood_relationship_strength *= 0.875,
                |t| t.mood_relationship_strength *= 0.875,
            ),
            (
                |t| t.mood_relationship_radius *= 0.875,
                |t| t.mood_relationship_radius *= 0.875,
            ),
            (
                |t| t.mood_relationship_min_affinity *= 0.875,
                |t| t.mood_relationship_min_affinity *= 0.875,
            ),
            (
                |t| t.mood_condition_min_severity *= 0.875,
                |t| t.mood_condition_min_severity *= 0.875,
            ),
            (
                |t| t.waiting_mood_min_penalty *= 0.875,
                |t| t.waiting_mood_min_penalty *= 0.875,
            ),
            (
                |t| t.waiting_mood_max_penalty *= 0.875,
                |t| t.waiting_mood_max_penalty *= 0.875,
            ),
            (
                |t| t.satisfaction_mood_neutral_band *= 0.875,
                |t| t.satisfaction_mood_neutral_band *= 0.875,
            ),
            (
                |t| t.satisfaction_mood_per_tick *= 0.875,
                |t| t.satisfaction_mood_per_tick *= 0.875,
            ),
        ];
        let baseline = compile_tuned(tuning_where(|_| {})).unwrap().tuning;
        for (set_file, set_pack) in setters {
            let actual = compile_tuned(tuning_where(set_file)).unwrap().tuning;
            let mut expected = baseline;
            set_pack(&mut expected);
            assert_eq!(actual, expected);
        }
    }

    /// [OD-content]: every overdoing knob reaches its own compiled field.
    /// The fixture's five values are pairwise distinct, so a knob copied
    /// from a neighbour moves exactly one assertion.
    #[test]
    fn every_overdoing_knob_is_copied_to_its_own_compiled_field() {
        type SetFile = fn(&mut TuningFile);
        type SetPack = fn(&mut Tuning);
        let setters: &[(SetFile, SetPack)] = &[
            (
                |t| t.habituation_max *= 0.875,
                |t| t.habituation_max *= 0.875,
            ),
            (
                |t| t.overdoing_threshold *= 0.9375,
                |t| t.overdoing_threshold *= 0.9375,
            ),
            (
                |t| t.overdoing_penalty *= 0.875,
                |t| t.overdoing_penalty *= 0.875,
            ),
            (|t| t.sick_threshold *= 0.875, |t| t.sick_threshold *= 0.875),
            (|t| t.sick_penalty *= 0.875, |t| t.sick_penalty *= 0.875),
        ];
        let baseline = compile_tuned(tuning_where(|_| {})).unwrap().tuning;
        for (set_file, set_pack) in setters {
            let actual = compile_tuned(tuning_where(set_file)).unwrap().tuning;
            let mut expected = baseline;
            set_pack(&mut expected);
            assert_eq!(actual, expected);
        }
    }

    /// [OD-content]: each knob's accepted range, with the value on each
    /// side of every boundary. A refusal names the knob whose rule broke.
    #[test]
    fn overdoing_tuning_rejects_each_knob_outside_its_range() {
        let refused = |tuning: TuningFile, key: &'static str| {
            assert_eq!(
                compile_tuned(tuning).unwrap_err(),
                ContentError::InvalidOverdoingTuning { key },
                "{key}"
            );
        };
        type Set = fn(&mut TuningFile, f32);
        let setters: [(&'static str, Set); 5] = [
            ("habituation_max", |t, v| t.habituation_max = v),
            ("overdoing_threshold", |t, v| t.overdoing_threshold = v),
            ("overdoing_penalty", |t, v| t.overdoing_penalty = v),
            ("sick_threshold", |t, v| t.sick_threshold = v),
            ("sick_penalty", |t, v| t.sick_penalty = v),
        ];
        for (key, set) in setters {
            for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                refused(tuning_where(|t| set(t, value)), key);
            }
        }

        // The maximum must leave room above saturation.
        refused(tuning_where(|t| t.habituation_max = 1.0), "habituation_max");
        // The threshold is at least 1 and below the maximum.
        refused(
            tuning_where(|t| t.overdoing_threshold = 0.5),
            "overdoing_threshold",
        );
        refused(
            tuning_where(|t| t.overdoing_threshold = t.habituation_max),
            "overdoing_threshold",
        );
        // Sickness starts above the threshold and at most at the maximum.
        refused(
            tuning_where(|t| t.sick_threshold = t.overdoing_threshold),
            "sick_threshold",
        );
        refused(
            tuning_where(|t| t.sick_threshold = t.overdoing_threshold - 0.0625),
            "sick_threshold",
        );
        refused(
            tuning_where(|t| t.sick_threshold = t.habituation_max + 0.0625),
            "sick_threshold",
        );
        // Penalties cost mood, never pay it.
        refused(
            tuning_where(|t| t.overdoing_penalty = -0.0625),
            "overdoing_penalty",
        );
        refused(tuning_where(|t| t.sick_penalty = -0.0625), "sick_penalty");

        // The other side of every boundary is accepted.
        for accepted in [
            tuning_where(|t| t.overdoing_threshold = 1.0),
            tuning_where(|t| t.sick_threshold = t.habituation_max),
            tuning_where(|t| {
                t.overdoing_penalty = 0.0;
                t.sick_penalty = 0.0;
            }),
            tuning_where(|t| {
                t.habituation_max = 1.0625;
                t.overdoing_threshold = 1.0;
                t.sick_threshold = 1.0625;
            }),
        ] {
            compile_tuned(accepted).expect("inside every overdoing range");
        }
    }

    #[test]
    fn interpersonal_tuning_rejects_invalid_magnitudes_and_preserves_zero() {
        for set in [
            (|t: &mut TuningFile, v| t.social_unmet_need_penalty = v) as fn(&mut TuningFile, f32),
            |t: &mut TuningFile, v| t.social_critical_need_penalty = v,
            |t: &mut TuningFile, v| t.bathroom_privacy_penalty = v,
            |t: &mut TuningFile, v| t.social_boundary_avoidance_cost = v,
            |t: &mut TuningFile, v| t.shyness_annoyance_strength = v,
            |t: &mut TuningFile, v| t.boundary_wander_reconsider_chance = v,
            |t: &mut TuningFile, v| t.shyness_wander_reconsider_strength = v,
        ] {
            for value in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
                assert!(
                    compile_tuned(tuning_where(|t| set(t, value))).is_err(),
                    "accepted {value}"
                );
            }
        }
        assert!(compile_tuned(tuning_where(|t| t.social_critical_need_penalty = 0.10)).is_err());
        assert!(compile_tuned(tuning_where(|t| {
            t.boundary_wander_reconsider_chance = 0.8;
            t.shyness_wander_reconsider_strength = 0.21;
        }))
        .is_err());
        assert!(compile_tuned(tuning_where(|t| {
            t.boundary_wander_reconsider_chance = 0.8;
            t.shyness_wander_reconsider_strength = 0.2;
        }))
        .is_ok());
        assert!(compile_tuned(tuning_where(|t| {
            t.social_unmet_need_penalty = 0.0;
            t.social_critical_need_penalty = 0.0;
            t.bathroom_privacy_penalty = 0.0;
        }))
        .is_ok());
    }

    #[test]
    fn mood_tuning_rejects_nonfinite_negative_and_reversed_ranges() {
        let setters: &[fn(&mut TuningFile, f32)] = &[
            |t, v| t.mood_critical_need_level = v,
            |t, v| t.mood_low_need_level = v,
            |t, v| t.mood_needs_met_level = v,
            |t, v| t.mood_critical_need_penalty = v,
            |t, v| t.mood_low_need_penalty = v,
            |t, v| t.mood_needs_met_bonus = v,
            |t, v| t.mood_condition_penalty = v,
            |t, v| t.mood_relationship_strength = v,
            |t, v| t.mood_relationship_radius = v,
            |t, v| t.mood_relationship_min_affinity = v,
            |t, v| t.mood_condition_min_severity = v,
            |t, v| t.waiting_mood_min_penalty = v,
            |t, v| t.waiting_mood_max_penalty = v,
            |t, v| t.satisfaction_mood_neutral_band = v,
            |t, v| t.satisfaction_mood_per_tick = v,
        ];
        for (index, set) in setters.iter().enumerate() {
            for value in [f32::NAN, f32::INFINITY, -0.01] {
                assert!(
                    compile_tuned(tuning_where(|t| set(t, value))).is_err(),
                    "accepted field {index}: {value}"
                );
            }
        }
        for bad in [
            tuning_where(|t| t.mood_critical_need_level = t.mood_low_need_level + 1.0),
            tuning_where(|t| t.mood_low_need_level = t.mood_needs_met_level + 1.0),
            tuning_where(|t| t.mood_needs_met_level = 100.1),
            tuning_where(|t| t.mood_relationship_radius = 0.0),
            tuning_where(|t| t.mood_relationship_min_affinity = 1.1),
            tuning_where(|t| t.mood_condition_min_severity = 1.1),
            tuning_where(|t| t.waiting_mood_min_penalty = t.waiting_mood_max_penalty + 1.0),
            tuning_where(|t| t.satisfaction_mood_neutral_band = 100.0),
        ] {
            assert!(compile_tuned(bad).is_err());
        }
        assert!(compile_tuned(tuning_where(|t| t.satisfaction_mood_per_tick = 0.0)).is_ok());
    }

    #[test]
    fn mortality_timing_requires_time_to_die_and_an_earlier_warning() {
        for (after, warning) in [(0, 0), (10, 0), (10, 10), (10, 11)] {
            assert!(compile_tuned(tuning_where(|t| {
                t.death_after_ticks = after;
                t.death_warning_ticks = warning;
            }))
            .is_err());
        }
        let pack = compile_tuned(tuning_where(|t| {
            t.death_after_ticks = 10;
            t.death_warning_ticks = 9;
        }))
        .unwrap();
        assert_eq!(pack.tuning.death_after_ticks, 10);
        assert_eq!(pack.tuning.death_warning_ticks, 9);
    }

    #[test]
    fn grief_tuning_requires_finite_positive_ordered_scores_and_duration() {
        for field in 0..12 {
            let bad = tuning_where(|t| match field {
                0 => t.grief_ticks = 0,
                1 => t.grief_min_score = f32::NAN,
                2 => t.grief_max_score = f32::NAN,
                3 => t.grief_min_score = 0.0,
                4 => t.grief_min_score = -1.0,
                5 => t.grief_max_score = t.grief_min_score - 1.0,
                6 => t.grief_max_score = f32::INFINITY,
                7 => t.grief_min_ticks = 0,
                8 => t.grief_min_ticks = t.grief_ticks + 1,
                9 => t.grief_hated_affinity = 0.0,
                10 => t.grief_hated_affinity = -1.01,
                _ => t.grief_hated_affinity = f32::NAN,
            });
            assert!(
                compile_tuned(bad).is_err(),
                "accepted grief tuning field {field}"
            );
        }
        let valid = compile_tuned(tuning_where(|t| {
            t.grief_ticks = 1;
            t.grief_min_ticks = 1;
            t.grief_min_score = 1.0;
            t.grief_max_score = 1.0;
        }))
        .unwrap();
        assert_eq!(valid.tuning.grief_ticks, 1);
        assert_eq!(valid.tuning.grief_max_score, 1.0);
    }

    /// [OS-daylight]: each daylight knob's range, pinned from both sides of
    /// each edge, and neither may be a non-number.
    #[test]
    fn validates_the_daylight_knobs() {
        for shade in [0.53125, -0.03125] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.interior_daylight_shade = shade)).unwrap_err(),
                ContentError::DaylightShadeOutOfRange { value: shade }
            );
        }
        for shade in [0.0, 0.5] {
            let pack = compile_tuned(tuning_where(|t| t.interior_daylight_shade = shade)).unwrap();
            assert_eq!(pack.tuning.interior_daylight_shade, shade);
        }
        for reach in [0.0, 1.03125] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.daylight_reach_per_tile = reach)).unwrap_err(),
                ContentError::DaylightReachOutOfRange { value: reach }
            );
        }
        for reach in [0.03125, 1.0] {
            let pack = compile_tuned(tuning_where(|t| t.daylight_reach_per_tile = reach)).unwrap();
            assert_eq!(pack.tuning.daylight_reach_per_tile, reach);
        }
        for bad in [
            tuning_where(|t| t.interior_daylight_shade = f32::NAN),
            tuning_where(|t| t.daylight_reach_per_tile = f32::NAN),
        ] {
            assert!(matches!(
                compile_tuned(bad).unwrap_err(),
                ContentError::NonFiniteValue { .. }
            ));
        }
    }

    /// A radius of zero cannot produce a non-empty wander path, while a radius
    /// above `i32::MAX` makes `2 * radius + 1` too large for a WebAssembly
    /// `usize` and the RNG's `u32` range. One and `i32::MAX` pin both inclusive
    /// boundaries so the validator cannot quietly narrow either one.
    #[test]
    fn validates_wander_radius_bounds() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.wander_radius_tiles = 0)).unwrap_err(),
            ContentError::ZeroWanderRadius
        );

        let pack = compile_tuned(tuning_where(|t| t.wander_radius_tiles = 1))
            .expect("a one-tile local wander is legal");
        assert_eq!(pack.tuning.wander_radius_tiles, 1);

        let pack = compile_tuned(tuning_where(|t| t.wander_radius_tiles = i32::MAX as u32))
            .expect("i32::MAX keeps the sampling diameter representable");
        assert_eq!(pack.tuning.wander_radius_tiles, i32::MAX as u32);

        assert_eq!(
            compile_tuned(tuning_where(|t| {
                t.wander_radius_tiles = i32::MAX as u32 + 1
            }))
            .unwrap_err(),
            ContentError::WanderRadiusTooLarge {
                value: i32::MAX as u32 + 1
            }
        );
    }

    /// Both unlimited and finite queue configurations compile.
    #[test]
    fn zero_max_queued_intents_means_unlimited() {
        let unlimited = compile_tuned(tuning_where(|t| t.max_queued_intents = 0))
            .expect("zero permits an unlimited player queue");
        assert_eq!(unlimited.tuning.max_queued_intents, 0);
        let finite = compile_tuned(tuning_where(|t| t.max_queued_intents = 1))
            .expect("positive finite caps remain legal");
        assert_eq!(finite.tuning.max_queued_intents, 1);
    }

    /// The staging queue's cap, which bounds a different failure from
    /// the intent cap above. `SimHandle::enqueue_command` refuses a
    /// command that would take the queue past this, so at zero the
    /// boundary refuses the FIRST command and nothing the player does
    /// reaches the simulation at all - not a click, not a selection, not
    /// a pause. The page would look entirely normal doing it.
    ///
    /// One is asserted legal on the other side of the boundary for the
    /// same reason as above: the rule must not be able to be "at least
    /// 2" and still pass.
    #[test]
    fn rejects_zero_max_queued_commands() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.max_queued_commands = 0)).unwrap_err(),
            ContentError::ZeroQueuedCommands
        );

        let pack = compile_tuned(tuning_where(|t| t.max_queued_commands = 1))
            .expect("a single queued command is legal, if a twitchy player it is not");
        assert_eq!(pack.tuning.max_queued_commands, 1);
    }

    /// Variance is a FRACTION either side of an interaction's authored
    /// duration. At 1.0 the lower bound reaches zero, so the floor
    /// rather than the content would decide every duration; above 1.0
    /// the lower bound is negative. Zero is legal and means "use the
    /// authored duration exactly".
    ///
    /// Both ends are asserted from both sides. `0.0` is the case that
    /// makes the lower bound INCLUSIVE and `1.0` the case that makes the
    /// upper bound EXCLUSIVE; without them `(0.0..1.0)`, `(0.0..=1.0)`
    /// and an exclusive lower bound are interchangeable.
    #[test]
    fn rejects_a_duration_variance_outside_zero_to_one() {
        for bad in [-f32::MIN_POSITIVE, -0.5, 1.0, 1.5] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.duration_variance = bad)).unwrap_err(),
                ContentError::DurationVarianceOutOfRange { value: bad },
                "a duration_variance of {bad} is outside [0, 1)"
            );
        }

        // In-range values, and they have to be in range **for the fixture's
        // interaction as well**, which is a coupling worth stating rather
        // than working around.
        //
        // `snack()` runs 15 ticks against a floor of 12, so its band clears
        // the floor only while `15 * (1 - variance) >= 12`, which is
        // `variance <= 0.2`. That is not this rule's business - it is
        // `ClippedDuration`'s - but it means this loop cannot use a variance
        // near 1 to demonstrate the upper bound, because such content is
        // genuinely invalid for a different and correct reason.
        //
        // The upper bound's EXCLUSIVITY is proven by `1.0` in the `bad` loop
        // above, so nothing is lost; and the case below pins the coupling
        // directly, which the old `0.9999999` silently depended on.
        for good in [0.0, 0.2] {
            let pack = compile_tuned(tuning_where(|t| t.duration_variance = good))
                .unwrap_or_else(|e| panic!("{good} is inside [0, 1); got {e}"));
            assert_eq!(pack.tuning.duration_variance, good);
        }
    }

    /// **A variance near 1 makes every finite duration clipped**, and the
    /// error must say so rather than blaming the range.
    ///
    /// `minimum` is `floor / (1 - variance)`, so as the variance approaches 1
    /// it grows without bound: at 0.9999999 and a floor of 12 no duration a
    /// designer would ever write survives. The range check accepts the value
    /// - it is inside `[0, 1)` - and the cross-file rule is what rejects the
    ///   combination, which is the division of labour this pins.
    ///
    /// Without this test the two rules could be reordered or merged and
    /// nothing would notice; with it, a build that refuses a near-1 variance
    /// has to name the interaction it cannot satisfy.
    #[test]
    fn a_variance_near_one_is_in_range_but_leaves_no_duration_unclipped() {
        let err = compile_tuned(tuning_where(|t| t.duration_variance = 0.9999999)).unwrap_err();

        match err {
            ContentError::ClippedDuration {
                interaction,
                minimum,
                ..
            } => {
                assert_eq!(interaction, "grab_snack");
                assert!(
                    minimum > 1_000_000,
                    "at a variance this close to 1 the required duration must \
                     be absurd, which is the point; got {minimum}"
                );
            }
            other => panic!(
                "a variance of 0.9999999 is inside [0, 1), so it must be \
                 rejected by the clipping rule naming the interaction it \
                 cannot satisfy, not by the range rule; got {other:?}"
            ),
        }
    }

    /// The rule that would have caught [C1] before it shipped.
    ///
    /// The sink is the real case: 8 declared ticks against a floor of 12 and a
    /// variance of 0.4, so its whole band was 4.8 to 11.2 and every use ran
    /// for exactly 12, delivering 1.5x its advertised hygiene. The numbers
    /// below are that situation.
    #[test]
    fn rejects_an_interaction_the_floor_would_set_the_length_of() {
        let mut act = snack();
        act.duration_ticks = 8;
        let err = compile_bare(
            full_needs(),
            one_object(act),
            bare_lot(),
            test_atlas(),
            tuning_where(|t| {
                t.min_interaction_ticks = 12;
                t.duration_variance = 0.4;
            }),
        )
        .unwrap_err();

        assert_eq!(
            err,
            ContentError::ClippedDuration {
                object: "fridge".into(),
                interaction: "grab_snack".into(),
                duration_ticks: 8,
                // 12 / 0.6 = 20 exactly, so the ceiling is 20 and not 21.
                minimum: 20,
                floor: 12,
                variance: 0.4,
            }
        );
    }

    /// The boundary, from both sides, because `<` and `<=` are one character
    /// apart and the difference is a duration that is exactly inert.
    ///
    /// At a floor of 12 and a variance of 0.4 the line is exactly 20: a
    /// 20-tick interaction bottoms out at 12.0, which the floor does not
    /// raise, so it is fine; 19 bottoms out at 11.4 and is not.
    #[test]
    fn the_clipping_line_is_inclusive_at_exactly_the_floor() {
        let at_the_line = |ticks: u32| {
            let mut act = snack();
            act.duration_ticks = ticks;
            compile_bare(
                full_needs(),
                one_object(act),
                bare_lot(),
                test_atlas(),
                tuning_where(|t| {
                    t.min_interaction_ticks = 12;
                    t.duration_variance = 0.4;
                }),
            )
        };

        assert!(
            at_the_line(20).is_ok(),
            "a 20-tick interaction bottoms out at exactly the 12-tick floor, \
             so the floor never raises it and the content is honest"
        );
        assert!(
            at_the_line(19).is_err(),
            "19 bottoms out at 11.4, below the floor, so part of its band is \
             clipped; accepting it means the rule is off by one"
        );
    }

    /// **Shipped content, not a fixture.** The rule above is only worth
    /// having if it is actually true of the game, and the three interactions
    /// that violated it did so for months.
    #[test]
    fn no_shipped_interaction_is_clipped_by_the_interaction_floor() {
        let pack = crate::pack();
        let floor = pack.tuning.min_interaction_ticks;
        let variance = pack.tuning.duration_variance;
        assert!(
            floor > 0 && variance > 0.0,
            "with a zero floor or zero variance this test cannot fail and \
             therefore proves nothing; floor {floor}, variance {variance}"
        );

        for object in &pack.objects {
            for act in &object.interactions {
                let band_bottom = act.duration_ticks as f32 * (1.0 - variance);
                assert!(
                    band_bottom >= floor as f32,
                    "'{}' interaction '{}' declares {} ticks, whose band \
                     bottoms out at {band_bottom:.1} against a floor of \
                     {floor}: it would run at the floor every time and \
                     deliver {:.2}x its advertised deltas",
                    object.id,
                    act.id,
                    act.duration_ticks,
                    floor as f32 / act.duration_ticks as f32,
                );
            }
        }
    }

    /// An idle threshold above the action threshold means a sim wanders
    /// off while something is worth doing. The two knobs answer "is
    /// anything worth doing" and "is nothing worth doing enough that I
    /// should mill about", and in that order the second contradicts the
    /// first - so it is incoherent rather than merely aggressive tuning,
    /// and the simulation that results looks like a pathfinding bug
    /// rather than like a tuning mistake.
    ///
    /// Equal is LEGAL, and that is the case that pins `>` rather than
    /// `>=`. The rejected case is the next representable float above it,
    /// so the rule cannot be a comparison with slack in it and still
    /// pass.
    #[test]
    fn rejects_an_idle_threshold_above_the_action_threshold() {
        const ACTION: f32 = 0.25;
        let just_above = f32::from_bits(ACTION.to_bits() + 1);
        assert!(
            just_above > ACTION,
            "the fixture must actually straddle the boundary; got {just_above}"
        );

        for bad in [just_above, 0.5] {
            assert_eq!(
                compile_tuned(tuning_where(|t| {
                    t.action_threshold = ACTION;
                    t.idle_threshold = bad;
                }))
                .unwrap_err(),
                ContentError::IdleThresholdAboveAction {
                    idle: bad,
                    action: ACTION
                },
                "an idle threshold of {bad} sits above an action threshold of {ACTION}"
            );
        }

        let pack = compile_tuned(tuning_where(|t| {
            t.action_threshold = ACTION;
            t.idle_threshold = ACTION;
        }))
        .expect("equal thresholds are coherent: nothing worth doing is also nothing to idle over");
        assert_eq!(pack.tuning.idle_threshold, ACTION);
    }

    /// `contested_score_multiplier` is closed at BOTH ends, and both ends
    /// are meaningful content rather than merely tolerated.
    ///
    /// 0.0 is "never wait for an object somebody else is using". 1.0 is
    /// "wait for anything you would have acted on", which is exactly how
    /// selection behaved between the [C3] fix and this knob, so a pack is
    /// entitled to ask for it.
    ///
    /// Asserted because the realistic mutation is to an EXCLUSIVE range,
    /// `0.0..1.0`, copied from `duration_variance` a few lines above it in
    /// the source. That would reject a perfectly good pack, and no
    /// rejection test would notice.
    #[test]
    fn accepts_a_contested_score_multiplier_at_either_end_of_its_range() {
        for good in [0.0, 1.0] {
            let pack = compile_tuned(tuning_where(|t| t.contested_score_multiplier = good))
                .expect("both ends of the range are legal content");
            assert_eq!(pack.tuning.contested_score_multiplier, good);
        }
    }

    /// Every authored float in the tuning file, against every non-finite
    /// value.
    ///
    /// All five are asserted rather than one, because the realistic
    /// mutation is to drop a single `check_finite` call, and a
    /// three-quarters-covered guard is indistinguishable from a whole
    /// one to a test that checks a single field.
    ///
    /// The variant matters as much as the rejection. `NaN` would be
    /// caught by the range rules too - every comparison against it is
    /// false, so `NaN <= 0.0` is false but `!(0.0..1.0).contains(&NaN)`
    /// is true - and being caught there would report the wrong error and
    /// would leave `action_threshold`, which has no range rule, with no
    /// guard at all. Asserting `NonFiniteValue` specifically is what
    /// pins the finiteness check running FIRST.
    #[test]
    fn autonomy_denominators_and_positive_exploration_are_validated() {
        let setters: &[fn(&mut TuningFile)] = &[
            |t| t.mood_critical_need_level = 0.0,
            |t| t.mood_low_need_level = t.mood_needs_met_level,
            |t| t.choice_comfort_temperature = f32::NAN,
            |t| t.choice_exploration = 0.0,
            |t| t.choice_comfort_exploration = 1.0,
            |t| t.choice_probability_floor = 0.0,
            |t| t.leisure_appeal = -1.0,
            |t| t.survival_risk_penalty = f32::INFINITY,
            |t| t.wander_pause_variance = 1.0,
            |t| t.self_preservation_curve[1].1 = 0.0,
            |t| t.self_preservation_curve[5].0 = 99,
        ];
        for set in setters {
            assert!(compile_tuned(tuning_where(set)).is_err());
        }
        assert!(compile_tuned(full_tuning()).is_ok());
    }

    #[test]
    fn rejects_a_non_finite_tuning_value() {
        type Setter = fn(&mut TuningFile, f32);
        const KNOBS: [(&str, Setter); 5] = [
            ("action_threshold", |t, v| t.action_threshold = v),
            ("choice_temperature", |t, v| t.choice_temperature = v),
            ("idle_threshold", |t, v| t.idle_threshold = v),
            ("duration_variance", |t, v| t.duration_variance = v),
            ("contested_score_multiplier", |t, v| {
                t.contested_score_multiplier = v
            }),
        ];

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for (knob, set) in KNOBS {
                assert_eq!(
                    compile_tuned(tuning_where(|t| set(t, bad))).unwrap_err(),
                    ContentError::NonFiniteValue {
                        context: format!("{knob} in tuning.toml")
                    },
                    "a {knob} of {bad} must be rejected as non-finite"
                );
            }
        }
    }

    /// The tuning half of the message tests, for the same reason as the
    /// other two: these strings are read by whoever just broke the build
    /// from a TOML edit, and nothing else asserts them.
    ///
    /// Each names the knob AND the file, because "must be at least 1"
    /// without either is not actionable.
    #[test]
    fn tuning_error_messages_name_the_offending_knob() {
        let cases: Vec<(TuningFile, &str)> = vec![
            (
                tuning_where(|t| t.choice_temperature = 0.0),
                "tuning.toml has choice_temperature of 0; it must be greater than 0 because selection divides by it",
            ),
            (
                tuning_where(|t| t.min_interaction_ticks = 0),
                "tuning.toml has min_interaction_ticks of 0; must be at least 1",
            ),
            (
                tuning_where(|t| t.duration_variance = 1.5),
                "tuning.toml has duration_variance of 1.5; must be at least 0 and less than 1",
            ),
            (
                tuning_where(|t| t.contested_score_multiplier = 1.5),
                "tuning.toml has contested_score_multiplier of 1.5; must be at least 0 and at most 1",
            ),
            (
                tuning_where(|t| t.contested_score_multiplier = -0.5),
                "tuning.toml has contested_score_multiplier of -0.5; must be at least 0 and at most 1",
            ),
            (
                tuning_where(|t| t.idle_threshold = 0.5),
                "tuning.toml has idle_threshold 0.5 above action_threshold 0.25; a sim would wander off while something is worth doing",
            ),
            (
                tuning_where(|t| t.max_queued_commands = 0),
                "tuning.toml has max_queued_commands of 0, so the boundary would refuse every player command and nothing the player did would reach the simulation; must be at least 1",
            ),
            (
                tuning_where(|t| t.wander_radius_tiles = i32::MAX as u32 + 1),
                "tuning.toml has wander_radius_tiles of 2147483648; it must be at most 2147483647 so the 2 * radius + 1 sampling diameter fits WebAssembly usize and the simulation RNG range",
            ),
            (
                tuning_where(|t| t.action_threshold = f32::NAN),
                "action_threshold in tuning.toml is not a finite number",
            ),
        ];

        for (tuning, expected) in cases {
            assert_eq!(compile_tuned(tuning).unwrap_err().to_string(), expected);
        }
    }

    // ---- The lot -------------------------------------------------------
    //
    // Per [L26], enumerating the error variants is coverage of half the
    // surface. `compiles_a_lot_into_the_pack` and
    // `placements_resolve_to_the_declared_object_index` are the other
    // half: what the validator BUILDS out of content it accepts.

    /// The accepting half. Every field of the compiled lot is read back,
    /// against a fixture where no two of them are interchangeable: the
    /// lot is non-square, the walls are declared out of sorted order, and
    /// the placement's coordinates are fractional and unequal.
    #[test]
    fn compiles_a_lot_into_the_pack() {
        let pack = compile_bare(
            full_needs(),
            one_object(snack()),
            distinct_lot(),
            test_atlas(),
            full_tuning(),
        )
        .expect("valid");
        let lot = &pack.lot;

        assert_eq!((lot.width, lot.height), (5, 3));
        assert_eq!(
            lot.walls,
            vec![(4, 2), (1, 0)],
            "walls must keep declaration order; sorting them would be a \
             mechanism with nothing to disambiguate"
        );
        assert_eq!(lot.placements.len(), 1);
        assert_eq!(lot.placements[0].object, ObjectDefId(0));
        assert_eq!((lot.placements[0].x, lot.placements[0].y), (2.5, 1.25));
        assert!(lot.placements[0].action_sockets.is_empty());
    }

    /// A placement's object id is an index into the pack, and one object
    /// cannot tell a resolved index from a hardcoded zero. Three objects
    /// placed in an order that is not their declaration order make both
    /// `position(...)` collapsing to 0 and the list being reordered
    /// visible. This is [L29] in the lot's costume.
    #[test]
    fn placements_resolve_to_the_declared_object_index() {
        let lot = LotFile {
            wall_edge: vec![],
            house: None,
            yard: None,
            street: None,
            covering: Vec::new(),
            front_door: None,
            width: 4,
            height: 4,
            wall: Vec::new(),
            place: ["sink", "fridge", "bed"]
                .iter()
                .enumerate()
                .map(|(i, id)| PlacementDef {
                    object: (*id).to_string(),
                    x: i as f32,
                    y: 3.0,
                    facing: None,
                })
                .collect(),
        };

        let pack = compile_bare(
            full_needs(),
            three_objects(),
            lot,
            test_atlas(),
            full_tuning(),
        )
        .expect("valid");
        assert_eq!(
            pack.objects.len(),
            3,
            "the resolver needs something to find"
        );

        // sink is declared third, fridge first, bed second; the placement
        // order deliberately matches none of that.
        let resolved: Vec<u32> = pack.lot.placements.iter().map(|p| p.object.0).collect();
        assert_eq!(resolved, vec![2, 0, 1]);
        for placement in &pack.lot.placements {
            // Stated through the pack's own lookup as well, so the
            // numbers above cannot both be wrong in the same direction.
            assert_eq!(
                pack.object(placement.object).id,
                match placement.object.0 {
                    0 => "fridge",
                    1 => "bed",
                    _ => "sink",
                }
            );
        }
    }

    /// Zero in either dimension. Both are asserted because
    /// `lot.width == 0 || lot.height == 0` mutated to `&&` still rejects
    /// a 0x0 lot, so testing only that would leave the mutant alive.
    #[test]
    fn rejects_a_lot_with_a_zero_dimension() {
        for (width, height) in [(0, 3), (5, 0), (0, 0)] {
            let lot = lot_where(|lot| {
                lot.width = width;
                lot.height = height;
                // A zero-sized lot can hold neither, and this test is
                // about the size rather than about what is on it.
                lot.wall.clear();
                lot.place.clear();
            });
            assert_eq!(
                compile_bare(
                    full_needs(),
                    one_object(snack()),
                    lot,
                    test_atlas(),
                    full_tuning()
                )
                .unwrap_err(),
                ContentError::EmptyLot { width, height },
                "a {width}x{height} lot has no walkable tile"
            );
        }
    }

    /// Walls, on all four sides of the lot.
    ///
    /// The negative cases are the ones that matter most: the coordinate
    /// type is `i32`, so `wall.x as u32` would wrap -1 to 4294967295 and
    /// happen to reject it, and would accept it again the day the bound
    /// moved. `u32::try_from` is what makes the lower bound real, and a
    /// negative on ONE axis with a valid value on the other is what
    /// stops the two checks from being collapsed into one.
    #[test]
    fn rejects_a_wall_outside_the_lot() {
        // distinct_lot is 5 wide and 3 tall, so 5 and 3 are the first
        // out-of-range values on their own axes - the off-by-one a `<=`
        // would let through.
        for (x, y) in [(5, 1), (1, 3), (-1, 1), (1, -1), (-1, -1)] {
            let lot = lot_where(|lot| lot.wall = vec![WallDef { x, y }]);
            assert_eq!(
                compile_bare(
                    full_needs(),
                    one_object(snack()),
                    lot,
                    test_atlas(),
                    full_tuning()
                )
                .unwrap_err(),
                ContentError::WallOutOfBounds {
                    x,
                    y,
                    width: 5,
                    height: 3
                },
                "a wall at ({x}, {y}) is outside a 5x3 lot"
            );
        }

        // The boundary from the other side, so the test cannot pass by
        // rejecting everything. (4, 2) is the far corner of a 5x3 lot.
        let lot = lot_where(|lot| lot.wall = vec![WallDef { x: 4, y: 2 }]);
        let pack = compile_bare(
            full_needs(),
            one_object(snack()),
            lot,
            test_atlas(),
            full_tuning(),
        )
        .expect("(4, 2) is the far corner of a 5x3 lot, not outside it");
        assert_eq!(pack.lot.walls, vec![(4, 2)]);
    }

    /// Placements, on all four sides.
    ///
    /// Coordinates are `f32`, so the boundary is `x < width` rather than
    /// `x <= width - 1`: `4.999` is inside a 5-wide lot and `5.0` is
    /// not. Both are asserted, because a bound written with `>` instead
    /// of `>=` differs on exactly `5.0` and on nothing else.
    #[test]
    fn rejects_a_placement_outside_the_lot() {
        for (x, y) in [(5.0, 1.0), (2.0, 3.0), (-0.5, 1.0), (2.0, -0.5)] {
            let lot = lot_where(|lot| {
                lot.place[0].x = x;
                lot.place[0].y = y;
            });
            assert_eq!(
                compile_bare(
                    full_needs(),
                    one_object(snack()),
                    lot,
                    test_atlas(),
                    full_tuning()
                )
                .unwrap_err(),
                ContentError::PlacementOutOfBounds {
                    object: "fridge".into(),
                    x,
                    y,
                    width: 5,
                    height: 3
                },
                "({x}, {y}) is outside a 5x3 lot"
            );
        }

        let lot = lot_where(|lot| {
            lot.place[0].x = 4.999;
            lot.place[0].y = 0.0;
            // (4, 0) must not be a wall, or this would fail for the
            // other reason and prove nothing about the bound.
            lot.wall.clear();
        });
        let pack = compile_bare(
            full_needs(),
            one_object(snack()),
            lot,
            test_atlas(),
            full_tuning(),
        )
        .expect("4.999 is inside a 5-wide lot; only 5.0 is not");
        assert_eq!(pack.lot.placements[0].x, 4.999);
    }

    /// An object standing inside a wall would be unreachable: scoring
    /// would keep advertising it and `find_path` would return `None`
    /// every tick, so the sim looks alive and simply never goes there.
    /// Exactly the silent failure [D9] exists to turn into a build error.
    #[test]
    fn rejects_a_placement_on_a_wall_tile() {
        // distinct_lot walls (4, 2) and (1, 0). The placement is on
        // FRACTIONAL coordinates inside the first of those, so the test
        // also pins that the tile is the floor of the coordinates rather
        // than the coordinates themselves.
        let lot = lot_where(|lot| {
            lot.place[0].x = 4.75;
            lot.place[0].y = 2.5;
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning()
            )
            .unwrap_err(),
            ContentError::PlacementOnWall {
                object: "fridge".into(),
                x: 4,
                y: 2
            }
        );

        // The transpose is not a wall, so the check cannot be comparing
        // one coordinate or comparing them the wrong way round.
        let lot = lot_where(|lot| {
            lot.place[0].x = 2.5;
            lot.place[0].y = 0.5;
        });
        compile_bare(
            full_needs(),
            one_object(snack()),
            lot,
            test_atlas(),
            full_tuning(),
        )
        .expect("(2, 0) is not a wall; (4, 2) and (1, 0) are");
    }

    /// The dangling-reference check, and the reason this pipeline exists
    /// ([D9]). A lot naming an object that `objects.toml` does not
    /// declare must not compile, because after compilation a placement is
    /// an index and a bad index has no representation at all.
    #[test]
    fn rejects_a_placement_naming_an_object_that_does_not_exist() {
        let lot = lot_where(|lot| lot.place[0].object = "hovercraft".into());
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning()
            )
            .unwrap_err(),
            ContentError::UnknownPlacedObject {
                object: "hovercraft".into()
            }
        );

        // The same name against a pack that DOES declare it compiles, so
        // the rejection is about the reference rather than about the
        // rule firing unconditionally.
        let lot = lot_where(|lot| lot.place[0].object = "sink".into());
        let pack = compile_bare(
            full_needs(),
            three_objects(),
            lot,
            test_atlas(),
            full_tuning(),
        )
        .expect("'sink' is declared");
        assert_eq!(pack.lot.placements[0].object, ObjectDefId(2));
    }

    /// These strings are read by whoever just broke the build, usually
    /// from a TOML edit rather than a Rust one, and nothing else asserts
    /// them. A message that lost its context - or that names the wrong
    /// interaction because a `format!` argument was swapped - is
    /// invisible until the worst possible moment.
    #[test]
    fn error_messages_name_the_offending_content() {
        let mut act = snack();
        act.advertises.insert("vibes".into(), 1.0);
        assert_eq!(
            compile_objects(full_needs(), one_object(act))
                .unwrap_err()
                .to_string(),
            "object 'fridge' interaction 'grab_snack' advertises unknown need 'vibes'"
        );

        let mut act = snack();
        act.advertises.insert("hunger".into(), f32::NAN);
        assert_eq!(
            compile_objects(full_needs(), one_object(act))
                .unwrap_err()
                .to_string(),
            "advert 'hunger' on 'grab_snack' is not a finite number"
        );

        let mut needs = full_needs();
        needs.need.retain(|n| n.id != "comfort");
        assert_eq!(
            compile_objects(needs, one_object(snack()))
                .unwrap_err()
                .to_string(),
            "needs.toml does not declare 'comfort'"
        );

        assert_eq!(
            compile_tuned(tuning_where(|t| {
                t.decay_per_tick.remove("comfort");
            }))
            .unwrap_err()
            .to_string(),
            "tuning.toml's [decay_per_tick] is missing a rate for 'comfort'"
        );

        assert_eq!(
            compile_tuned(tuning_where(|t| {
                t.decay_per_tick.insert("hunger".into(), -1.0);
            }))
            .unwrap_err()
            .to_string(),
            "decay_per_tick for 'hunger' is negative"
        );

        let mut objects = one_object(snack());
        objects.object[0].sprite = "hovercraft_art".into();
        assert_eq!(
            compile_objects(full_needs(), objects)
                .unwrap_err()
                .to_string(),
            "object 'fridge' names sprite 'hovercraft_art', which atlas.toml does not hold"
        );
    }

    /// The lot half of the message test above, kept separate only
    /// because it is a different file the author has to go and edit.
    ///
    /// Each message has to be readable by somebody who has just broken
    /// the build from a TOML edit, so each names the offending object or
    /// coordinate AND the lot it is being judged against - "outside the
    /// lot" without the size is not actionable.
    #[test]
    fn lot_error_messages_name_the_offending_placement() {
        let cases: Vec<(LotFile, &str)> = vec![
            (
                lot_where(|lot| {
                    lot.width = 0;
                    lot.wall.clear();
                    lot.place.clear();
                }),
                "lot.toml declares a 0x3 lot; both dimensions must be at least 1",
            ),
            (
                lot_where(|lot| lot.wall = vec![WallDef { x: -1, y: 7 }]),
                "lot.toml has a wall at (-1, 7), outside the 5x3 lot",
            ),
            (
                lot_where(|lot| lot.place[0].x = 9.5),
                "lot.toml places 'fridge' at (9.5, 1.25), outside the 5x3 lot",
            ),
            (
                lot_where(|lot| {
                    lot.place[0].x = 1.5;
                    lot.place[0].y = 0.5;
                }),
                "lot.toml places 'fridge' on the wall tile (1, 0)",
            ),
            (
                lot_where(|lot| lot.place[0].object = "hovercraft".into()),
                "lot.toml places 'hovercraft', which objects.toml does not declare",
            ),
        ];

        for (lot, expected) in cases {
            assert_eq!(
                compile_bare(
                    full_needs(),
                    one_object(snack()),
                    lot,
                    test_atlas(),
                    full_tuning()
                )
                .unwrap_err()
                .to_string(),
                expected
            );
        }
    }

    // ---- Footprints ----------------------------------------------------
    //
    // [F5]'s three rules, one test each, and each paired with the case on
    // the other side of its boundary per [L26]. The boundaries are where
    // these rules are easy to get wrong by one tile: a rectangle whose far
    // edge is exactly the lot's last column is legal, two rectangles that
    // TOUCH are legal, and an object with exactly one walkable tile beside
    // it is legal. All three of those look like the rejected case from a
    // distance.
    //
    // These build their own lots rather than reusing `distinct_lot`, which
    // is 5x3 and has no room for a rectangle plus the walls needed to
    // constrain it. Keeping them apart also keeps `distinct_lot`'s tests
    // about the authored COORDINATE and these about the RECTANGLE, which are
    // separately checked and separately reported.

    /// Objects with footprints. Ids are limited to the three `test_atlas`
    /// holds art for, which is enough: no rule below needs a fourth object.
    fn sized_objects(sized: &[(&str, u32, u32)]) -> ObjectsFile {
        ObjectsFile {
            category: vec![],
            object_type: vec![],
            action_template: vec![],
            model: vec![],
            colourway: Vec::new(),
            affinity: Vec::new(),
            object: sized
                .iter()
                .map(|(id, width, depth)| ObjectDef {
                    bill_daily: Vec::new(),
                    indoor_only: false,
                    default_action: None,
                    cooking_front: None,
                    shelf_capacity: 0,
                    shelf_access: vec![],
                    metadata: None,
                    seat: vec![],
                    sleep_place: Vec::new(),
                    seat_comfort_per_tick: 0.,
                    roles: vec![],
                    action_socket: vec![],
                    id: (*id).to_string(),
                    name: id.to_uppercase(),
                    presentation: None,
                    sprite: format!("{id}_art"),
                    foreground_sprite: None,
                    base_facing: None,
                    footprint: Footprint {
                        width: *width,
                        depth: *depth,
                    },
                    interaction: vec![snack()],
                    price: None,
                })
                .collect(),
        }
    }

    // ---- Personalities and the household - [H2], [H3] -------------------

    /// One archetype whose every number is distinguishable from every
    /// other and from 1.0, so a value landing in the wrong slot moves an
    /// assertion ([L34]).
    fn archetype(id: &str) -> ArchetypeDef {
        ArchetypeDef {
            cleanliness: 0.5,
            chronotype_offset_ticks: 0,
            description: format!("The {id} sort."),
            id: id.to_string(),
            drain: [("fun".to_string(), 1.5)].into_iter().collect(),
            satisfaction: [("hunger".to_string(), 0.75)].into_iter().collect(),
            disposition: vec![DispositionDef {
                object: "fridge".to_string(),
                interaction: "grab_snack".to_string(),
                weight: 1.25,
            }],
        }
    }

    fn member(name: &str, archetype: &str, x: f32, y: f32) -> HouseholdSimDef {
        HouseholdSimDef {
            traits: vec![],
            hobbies: vec![],
            career: None,
            name: name.to_string(),
            archetype: archetype.to_string(),
            x,
            y,
            needs: [("hunger".to_string(), 62.5)].into_iter().collect(),
        }
    }

    /// Compiles the standard object fixtures plus the given people, on a
    /// 4x3 lot whose fridge sits at (2, 1) with a wall at (1, 0) - so
    /// there is real walkable floor to spawn on, a real footprint to
    /// spawn into, and a real wall to spawn onto.
    fn compile_people(
        archetypes: Vec<ArchetypeDef>,
        sims: Vec<HouseholdSimDef>,
    ) -> Result<ContentPack, ContentError> {
        compile_people_with_traits(archetypes, sims, vec![])
    }

    /// The same, with a trait file - the trait tests' entry point. The
    /// snack fixture carries no tags, so trait fixtures tag their own
    /// interaction via `one_object` variants or key on the snack's need
    /// space through a tagged copy below.
    fn compile_people_with_traits(
        archetypes: Vec<ArchetypeDef>,
        sims: Vec<HouseholdSimDef>,
        trait_def: Vec<TraitDef>,
    ) -> Result<ContentPack, ContentError> {
        compile_people_full(archetypes, sims, trait_def, vec![])
    }

    /// The same again with a careers file - the career tests' entry
    /// point, and the widest of the people helpers.
    fn compile_people_full(
        archetypes: Vec<ArchetypeDef>,
        sims: Vec<HouseholdSimDef>,
        trait_def: Vec<TraitDef>,
        career: Vec<CareerDef>,
    ) -> Result<ContentPack, ContentError> {
        compile_people_tuned(full_tuning(), archetypes, sims, trait_def, career)
    }

    /// `compile_people_full` under the given tuning.
    fn compile_people_tuned(
        tuning: TuningFile,
        archetypes: Vec<ArchetypeDef>,
        sims: Vec<HouseholdSimDef>,
        trait_def: Vec<TraitDef>,
        career: Vec<CareerDef>,
    ) -> Result<ContentPack, ContentError> {
        // The snack gains one tag so traits have something real to key
        // on; untagged fixtures elsewhere are untouched because this
        // helper is the traits tests' own.
        let mut snack = snack();
        snack.tags = vec!["snacking".to_string()];
        // The far corner, free of the wall and the fridge, so the
        // career tests' holders have somewhere to leave from; the
        // doorless-lot rejection builds its own lot below.
        let mut lot = lot_of(4, 3, &[(1, 0)], &[("fridge", 2.0, 1.0)]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 3,
            y: 2,
            visual: None,
        });
        compile(
            full_needs(),
            one_object(snack),
            lot,
            test_atlas(),
            tuning,
            PersonalitiesFile {
                archetype: archetypes,
            },
            HouseholdFile { sim: sims },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def },
            CareersFile { career },
            ChainsFile { chain: vec![] },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
    }

    /// A career that passes every rule against `full_tuning`'s 19-tick
    /// day, with pairwise distinct values so a field written into the
    /// wrong slot moves an assertion - [L34] again.
    fn a_career(id: &str) -> CareerDef {
        CareerDef {
            id: format!("{id}_path"),
            label: format!("The {id} path"),
            social_demand: 0.0,
            skill: None,
            traits: Default::default(),
            standard_shift: "day".to_string(),
            shift: Vec::new(),
            level: vec![a_level(id)],
        }
    }

    /// One level of `a_career`, keeping the career id the tests resolve.
    fn a_level(id: &str) -> CareerLevelDef {
        CareerLevelDef {
            id: id.to_string(),
            title: format!("The {id} job"),
            shift_start: 5,
            shift_ticks: 7,
            pay: 130,
            pay_max: 150,
            energy_cost: 11.5,
            satisfaction: 2.25,
            // Tuesday, Thursday and Saturday: neither the shipped Monday to
            // Friday nor a mask a reversed bit order would also produce.
            working_days: vec!["tue".to_string(), "thu".to_string(), "sat".to_string()],
            advance_weeks: 2,
            shift_weights: None,
        }
    }

    /// The accepting half of the career rules: every compiled field read
    /// back, the holder resolved to the SECOND entry's index so a
    /// resolver collapsing to 0 (or to None) is visible, and a jobless
    /// member staying None so the option is real - [L29] and [L34] in
    /// the careers' costume.
    #[test]
    fn compiles_careers_and_resolves_the_household_holder() {
        let mut worker = member("Terri", "the_settled", 0.5, 2.0);
        worker.career = Some("second_job".to_string());
        let idle = member("Doug", "the_settled", 0.5, 0.0);

        let mut second = a_career("second_job");
        second.level[0].shift_start = 2;
        second.level[0].shift_ticks = 4;
        second.level[0].pay = 55;
        second.level[0].energy_cost = 8.75;
        second.level[0].satisfaction = 0.5;
        second.level[0].working_days = vec!["mon".to_string()];

        let pack = compile_people_full(
            vec![archetype("the_settled")],
            vec![worker, idle],
            vec![],
            vec![a_career("first_job"), second],
        )
        .expect("two valid careers and one holder");

        assert_eq!(pack.careers.len(), 2);
        let first = &pack.careers[0];
        assert_eq!(first.id, "first_job");
        assert_eq!(first.label, "The first_job job");
        assert_eq!(first.shift_start, 5);
        assert_eq!(first.shift_ticks, 7);
        assert_eq!(first.pay, 130);
        assert_eq!(first.energy_cost, 11.5);
        assert_eq!(first.satisfaction, 2.25);
        assert_eq!(first.working_days, 0b0101010, "tue, thu and sat");
        assert_eq!(pack.careers[1].working_days, 0b0000001, "mon alone");

        assert_eq!(
            pack.household[0].career,
            Some(1),
            "Terri holds the SECOND career, not the list's first"
        );
        assert_eq!(pack.household[1].career, None, "Doug holds no job");
    }

    #[test]
    fn rejects_a_duplicate_career_id() {
        assert_eq!(
            compile_people_full(
                vec![],
                vec![],
                vec![],
                vec![a_career("office_job"), a_career("office_job")]
            )
            .unwrap_err(),
            ContentError::DuplicateCareer {
                id: "office_job_path".into()
            }
        );
    }

    /// Every path and level refusal of rule 1 in
    /// `docs/specs/2026-10-17-careers.md`, each named after what it
    /// refuses; the shared id set also refuses a level id used twice
    /// across two paths.
    #[test]
    fn rejects_each_bad_career_path_and_level() {
        let refused = |career: CareerDef| {
            compile_people_full(vec![], vec![], vec![], vec![career]).unwrap_err()
        };
        let mut empty = a_career("office_job");
        empty.level.clear();
        assert_eq!(
            refused(empty),
            ContentError::CareerPathWithoutLevels {
                id: "office_job_path".into()
            }
        );

        let mut inverted = a_career("office_job");
        inverted.level[0].pay_max = inverted.level[0].pay - 1;
        assert_eq!(
            refused(inverted),
            ContentError::CareerPayRangeInverted {
                id: "office_job".into()
            }
        );

        let mut flat_top = a_career("office_job");
        flat_top.level.push(CareerLevelDef {
            pay: 140,
            pay_max: 150,
            ..a_level("office_senior")
        });
        assert_eq!(
            refused(flat_top),
            ContentError::CareerPayBelowThePrevious {
                id: "office_senior".into()
            },
            "a pay_max that does not climb"
        );
        let mut lower_pay = a_career("office_job");
        lower_pay.level.push(CareerLevelDef {
            pay: 129,
            pay_max: 200,
            ..a_level("office_senior")
        });
        assert_eq!(
            refused(lower_pay),
            ContentError::CareerPayBelowThePrevious {
                id: "office_senior".into()
            },
            "a pay below the level below"
        );
        let mut climbs = a_career("office_job");
        climbs.level.push(CareerLevelDef {
            pay: 130,
            pay_max: 151,
            ..a_level("office_senior")
        });
        let pack = compile_people_full(vec![], vec![], vec![], vec![climbs])
            .expect("equal pay with a higher pay_max climbs");
        assert_eq!(pack.career_paths[0].levels, vec![0, 1]);
        assert_eq!(pack.careers[1].level, 1);

        let mut unknown_trait = a_career("office_job");
        unknown_trait.traits.insert("bogus".to_string(), 0.5);
        assert_eq!(
            refused(unknown_trait),
            ContentError::UnknownCareerTrait {
                id: "office_job_path".into(),
                trait_id: "bogus".into()
            }
        );

        let mut unknown_skill = a_career("office_job");
        unknown_skill.skill = Some("juggling".to_string());
        assert_eq!(
            refused(unknown_skill),
            ContentError::UnknownCareerSkill {
                id: "office_job_path".into(),
                skill: "juggling".into()
            }
        );

        for demand in [-0.1, 1.1] {
            let mut out = a_career("office_job");
            out.social_demand = demand;
            assert_eq!(
                refused(out),
                ContentError::CareerSocialDemandOutOfRange {
                    id: "office_job_path".into()
                },
                "{demand}"
            );
        }

        for weeks in [0, 53] {
            let mut out = a_career("office_job");
            out.level[0].advance_weeks = weeks;
            assert_eq!(
                refused(out),
                ContentError::CareerAdvanceWeeksOutOfRange {
                    id: "office_job".into()
                },
                "{weeks}"
            );
        }

        let mut twice = a_career("cafe");
        twice.level[0].id = "office_job".to_string();
        assert_eq!(
            compile_people_full(vec![], vec![], vec![], vec![a_career("office_job"), twice])
                .unwrap_err(),
            ContentError::DuplicateCareer {
                id: "office_job".into()
            },
            "a level id used in two paths"
        );
    }

    /// A fit weight outside -1 to 1 is refused against a declared trait,
    /// and one inside it compiles to the trait's index.
    #[test]
    fn rejects_a_career_fit_weight_outside_its_range() {
        let mut too_keen = a_career("office_job");
        too_keen.traits.insert("tidy".to_string(), 1.5);
        assert_eq!(
            compile_people_full(vec![], vec![], vec![a_trait("tidy")], vec![too_keen]).unwrap_err(),
            ContentError::CareerFitOutOfRange {
                id: "office_job_path".into(),
                trait_id: "tidy".into()
            }
        );
        let mut keen = a_career("office_job");
        keen.traits.insert("tidy".to_string(), 0.75);
        let pack = compile_people_full(vec![], vec![], vec![a_trait("tidy")], vec![keen])
            .expect("a fit inside the range");
        assert_eq!(pack.careers[0].trait_fit, vec![(0, 0.75)]);
    }

    #[test]
    fn rejects_a_blank_career_label() {
        let mut blank = a_career("office_job");
        blank.label = "   ".to_string();
        assert_eq!(
            compile_people_full(vec![], vec![], vec![], vec![blank]).unwrap_err(),
            ContentError::EmptyCareerLabel {
                id: "office_job_path".into()
            }
        );
    }

    /// [CAL-careers]: an empty list, a repeated day and a name outside
    /// `mon` to `sun` are each refused, and each error names the career and,
    /// where there is one, the offending day. `Tue` is refused although
    /// `tue` is legal: names match exactly.
    #[test]
    fn rejects_empty_repeated_and_unknown_working_days() {
        let refused = |days: &[&str]| {
            let mut career = a_career("office_job");
            career.level[0].working_days = days.iter().map(|day| day.to_string()).collect();
            compile_people_full(vec![], vec![], vec![], vec![career]).unwrap_err()
        };

        let empty = refused(&[]);
        assert_eq!(
            empty,
            ContentError::EmptyWorkingDays {
                id: "office_job".into()
            }
        );
        assert!(empty.to_string().contains("'office_job'"), "{empty}");

        let repeated = refused(&["mon", "wed", "mon"]);
        assert_eq!(
            repeated,
            ContentError::RepeatedWorkingDay {
                id: "office_job".into(),
                day: "mon".into()
            }
        );
        let message = repeated.to_string();
        assert!(
            message.contains("'office_job'") && message.contains("'mon'"),
            "{message}"
        );

        let unknown = refused(&["mon", "Tue"]);
        assert_eq!(
            unknown,
            ContentError::UnknownWorkingDay {
                id: "office_job".into(),
                day: "Tue".into()
            }
        );
        let message = unknown.to_string();
        assert!(
            message.contains("'office_job'") && message.contains("'Tue'"),
            "{message}"
        );
    }

    /// [CAL-careers]: bit 0 is Monday and bit 6 is Sunday, and the order the
    /// days are written in does not matter. Sunday is in the list so a mask
    /// that stopped at Saturday, or numbered the week from 1, is visible.
    #[test]
    fn compiles_working_days_to_a_monday_first_mask() {
        let mask_of = |days: &[&str]| {
            let mut career = a_career("office_job");
            career.level[0].working_days = days.iter().map(|day| day.to_string()).collect();
            compile_people_full(vec![], vec![], vec![], vec![career])
                .expect("a valid working-day list")
                .careers[0]
                .working_days
        };
        assert_eq!(mask_of(&["mon", "wed", "sun"]), 0b1000101);
        assert_eq!(mask_of(&["sun", "mon", "wed"]), 0b1000101);
        assert_eq!(
            mask_of(&["mon", "tue", "wed", "thu", "fri", "sat", "sun"]),
            0b1111111
        );
    }

    #[test]
    fn rejects_a_zero_tick_shift() {
        let mut lazy = a_career("office_job");
        lazy.level[0].shift_ticks = 0;
        assert_eq!(
            compile_people_full(vec![], vec![], vec![], vec![lazy]).unwrap_err(),
            ContentError::ZeroShift {
                id: "office_job".into()
            }
        );
    }

    /// Both day-clock rules against `full_tuning`'s 19-tick day, each
    /// pinned from BOTH sides of its boundary: a start AT day_ticks is
    /// rejected (the clock counts 0..19, so 19 never comes) and 18
    /// accepted, separating `>=` from `>`; a shift OF day_ticks is
    /// rejected (return lands exactly on the next departure and the sim
    /// never lives) and 18 accepted, same separation.
    #[test]
    fn rejects_a_shift_the_day_cannot_hold() {
        let with_times = |start: u32, ticks: u32| {
            let mut career = a_career("office_job");
            career.level[0].shift_start = start;
            career.level[0].shift_ticks = ticks;
            compile_people_full(vec![], vec![], vec![], vec![career])
        };

        assert_eq!(
            with_times(19, 7).unwrap_err(),
            ContentError::ShiftStartsPastTheDay {
                id: "office_job".into(),
                shift_start: 19,
                day_ticks: 19
            }
        );
        assert!(with_times(18, 7).is_ok(), "18 of 19 is a legal start");

        assert_eq!(
            with_times(5, 19).unwrap_err(),
            ContentError::ShiftLongerThanTheDay {
                id: "office_job".into(),
                shift_ticks: 19,
                day_ticks: 19
            }
        );
        assert!(with_times(5, 18).is_ok(), "18 of 19 is a legal shift");
    }

    /// The two numeric field rules, each from both sides. Energy is on
    /// the need scale: -0.5 and 100.5 rejected, 0.0 and 100.0 accepted,
    /// separating the closed range from an open one; NaN is the shared
    /// finiteness rule with the field named. Satisfaction: -0.25
    /// rejected and 0.0 accepted, because a zero-meaning job is exactly
    /// the satire [E4] ships.
    #[test]
    fn rejects_career_numbers_off_their_scales() {
        let with_energy = |value: f32| {
            let mut career = a_career("office_job");
            career.level[0].energy_cost = value;
            compile_people_full(vec![], vec![], vec![], vec![career])
        };
        for bad in [-0.5, 100.5] {
            assert_eq!(
                with_energy(bad).unwrap_err(),
                ContentError::CareerEnergyCostOutOfRange {
                    id: "office_job".into(),
                    value: bad
                }
            );
        }
        for legal in [0.0, 100.0] {
            assert!(with_energy(legal).is_ok(), "{legal} is on the scale");
        }
        assert!(matches!(
            with_energy(f32::NAN).unwrap_err(),
            ContentError::NonFiniteValue { .. }
        ));

        let with_satisfaction = |value: f32| {
            let mut career = a_career("office_job");
            career.level[0].satisfaction = value;
            compile_people_full(vec![], vec![], vec![], vec![career])
        };
        assert_eq!(
            with_satisfaction(-0.25).unwrap_err(),
            ContentError::NegativeCareerSatisfaction {
                id: "office_job".into(),
                value: -0.25
            }
        );
        assert!(
            with_satisfaction(0.0).is_ok(),
            "a job that means nothing is legal, and is the point"
        );
    }

    /// A path shift that passes every rule against `full_tuning`'s 19-tick
    /// day, distinct from `a_level`'s own times.
    fn a_shift(id: &str, kind: &str) -> crate::schema::CareerShiftDef {
        crate::schema::CareerShiftDef {
            id: id.to_string(),
            kind: kind.to_string(),
            shift_start: 11,
            shift_ticks: 6,
            working_days: vec!["mon".to_string(), "fri".to_string()],
        }
    }

    fn weights(pairs: &[(&str, u32)]) -> Option<BTreeMap<String, u32>> {
        Some(
            pairs
                .iter()
                .map(|(id, weight)| (id.to_string(), *weight))
                .collect(),
        )
    }

    /// Shifts (issue 296, [WS-model]): a level with no `shift_weights`
    /// holds its own shift alone with weight 1, even on a path that
    /// declares other shifts, and the path's `standard_shift` sets its kind.
    #[test]
    fn compiles_a_level_without_weights_to_its_standard_shift_alone() {
        let mut career = a_career("office_job");
        career.shift = vec![a_shift("late", "late")];
        let pack = compile_people_full(vec![], vec![], vec![], vec![career])
            .expect("a path shift no level names");
        let job = &pack.careers[0];
        assert_eq!(job.standard_kind, crate::pack::SHIFT_DAY);
        assert_eq!(job.standard_weight, 1);
        assert!(job.shifts.is_empty());

        let mut nights = a_career("office_job");
        nights.standard_shift = "night".to_string();
        let pack = compile_people_full(vec![], vec![], vec![], vec![nights]).expect("night");
        assert_eq!(pack.careers[0].standard_kind, crate::pack::SHIFT_NIGHT);
    }

    /// [WS-model]: each level lists the path shifts its weights name, in the
    /// path's authored order rather than the weight table's sorted order,
    /// keeps weight-0 entries, and leaves out the shifts it does not name.
    /// A table without `standard` gives the standard shift weight 0.
    #[test]
    fn compiles_path_shifts_and_level_weights_in_authored_order() {
        let mut career = a_career("office_job");
        career.standard_shift = "early".to_string();
        career.shift = vec![
            a_shift("zeta", "late"),
            crate::schema::CareerShiftDef {
                shift_start: 0,
                shift_ticks: 18,
                working_days: vec!["sun".to_string()],
                ..a_shift("alpha", "night")
            },
            a_shift("beta", "day"),
        ];
        career.level[0].shift_weights = weights(&[("standard", 4), ("zeta", 3), ("beta", 0)]);
        career.level.push(CareerLevelDef {
            pay: 140,
            pay_max: 170,
            shift_weights: weights(&[("alpha", 2)]),
            ..a_level("office_senior")
        });
        let pack = compile_people_full(vec![], vec![], vec![], vec![career]).expect("valid");

        let first = &pack.careers[0];
        assert_eq!(first.standard_kind, crate::pack::SHIFT_EARLY);
        assert_eq!(first.standard_weight, 4);
        assert_eq!(
            first.shifts,
            vec![
                crate::pack::CompiledShift {
                    id: "zeta".to_string(),
                    kind: crate::pack::SHIFT_LATE,
                    shift_start: 11,
                    shift_ticks: 6,
                    working_days: 0b0010001,
                    weight: 3,
                },
                crate::pack::CompiledShift {
                    id: "beta".to_string(),
                    kind: crate::pack::SHIFT_DAY,
                    shift_start: 11,
                    shift_ticks: 6,
                    working_days: 0b0010001,
                    weight: 0,
                },
            ]
        );
        assert!(first.offers(1) && !first.offers(2));

        let second = &pack.careers[1];
        assert_eq!(second.standard_weight, 0);
        assert_eq!(
            second.shifts,
            vec![crate::pack::CompiledShift {
                id: "alpha".to_string(),
                kind: crate::pack::SHIFT_NIGHT,
                shift_start: 0,
                shift_ticks: 18,
                working_days: 0b1000000,
                weight: 2,
            }]
        );
        assert!(!second.offers(0) && second.offers(1));
    }

    /// Every shift and weight refusal of [WS-model], each from the side the
    /// rule refuses, with the accepting boundary where there is one.
    #[test]
    fn rejects_each_bad_shift_and_weight() {
        let refused = |career: CareerDef| {
            compile_people_full(vec![], vec![], vec![], vec![career]).unwrap_err()
        };
        let with_shift = |shift: crate::schema::CareerShiftDef| {
            let mut career = a_career("office_job");
            career.shift = vec![shift];
            career.level[0].shift_weights = weights(&[("standard", 1), ("late", 1)]);
            career
        };

        let mut standard_kind = a_career("office_job");
        standard_kind.standard_shift = "evening".to_string();
        assert_eq!(
            refused(standard_kind),
            ContentError::UnknownShiftKind {
                id: "office_job_path".into(),
                kind: "evening".into()
            }
        );
        assert_eq!(
            refused(with_shift(a_shift("late", "Late"))),
            ContentError::UnknownShiftKind {
                id: "office_job_path.late".into(),
                kind: "Late".into()
            }
        );

        let mut twice = a_career("office_job");
        twice.shift = vec![a_shift("late", "late"), a_shift("late", "night")];
        assert_eq!(
            refused(twice),
            ContentError::DuplicateCareerShift {
                id: "office_job_path".into(),
                shift: "late".into()
            }
        );

        let mut reserved = a_career("office_job");
        reserved.shift = vec![a_shift("standard", "late")];
        assert_eq!(
            refused(reserved),
            ContentError::ReservedCareerShift {
                id: "office_job_path".into()
            }
        );

        let mut unknown = a_career("office_job");
        unknown.level[0].shift_weights = weights(&[("standard", 1), ("late", 1)]);
        assert_eq!(
            refused(unknown),
            ContentError::UnknownShiftWeight {
                id: "office_job".into(),
                shift: "late".into()
            }
        );

        let mut heavy = with_shift(a_shift("late", "late"));
        heavy.level[0].shift_weights = weights(&[("standard", 1), ("late", 1001)]);
        assert_eq!(
            refused(heavy),
            ContentError::ShiftWeightOutOfRange {
                id: "office_job".into(),
                shift: "late".into()
            }
        );
        let mut heaviest = with_shift(a_shift("late", "late"));
        heaviest.level[0].shift_weights = weights(&[("standard", 1000), ("late", 1000)]);
        assert!(
            compile_people_full(vec![], vec![], vec![], vec![heaviest]).is_ok(),
            "1000 is the largest legal weight"
        );

        let mut none = with_shift(a_shift("late", "late"));
        none.level[0].shift_weights = weights(&[("standard", 0), ("late", 0)]);
        assert_eq!(
            refused(none),
            ContentError::NoShiftOffered {
                id: "office_job".into()
            }
        );

        let late = "office_job_path.late";
        let timed = |start: u32, ticks: u32| {
            with_shift(crate::schema::CareerShiftDef {
                shift_start: start,
                shift_ticks: ticks,
                ..a_shift("late", "late")
            })
        };
        assert_eq!(
            refused(timed(19, 6)),
            ContentError::ShiftStartsPastTheDay {
                id: late.into(),
                shift_start: 19,
                day_ticks: 19
            }
        );
        assert_eq!(
            refused(timed(5, 0)),
            ContentError::ZeroShift { id: late.into() }
        );
        assert_eq!(
            refused(timed(5, 19)),
            ContentError::ShiftLongerThanTheDay {
                id: late.into(),
                shift_ticks: 19,
                day_ticks: 19
            }
        );
        assert!(compile_people_full(vec![], vec![], vec![], vec![timed(18, 18)]).is_ok());

        let days = |names: &[&str]| {
            with_shift(crate::schema::CareerShiftDef {
                working_days: names.iter().map(|day| day.to_string()).collect(),
                ..a_shift("late", "late")
            })
        };
        assert_eq!(
            refused(days(&[])),
            ContentError::EmptyWorkingDays { id: late.into() }
        );
        assert_eq!(
            refused(days(&["mon", "mon"])),
            ContentError::RepeatedWorkingDay {
                id: late.into(),
                day: "mon".into()
            }
        );
        assert_eq!(
            refused(days(&["Mon"])),
            ContentError::UnknownWorkingDay {
                id: late.into(),
                day: "Mon".into()
            }
        );
    }

    /// [WS-sleep]: each shift sleep offset from -720 to 720, refused one
    /// tick past either end.
    #[test]
    fn rejects_shift_sleep_offsets_outside_their_range() {
        type Set = fn(&mut TuningFile, i32);
        let knobs: [(&str, Set); 4] = [
            ("shift_sleep_offset_day", |t, v| {
                t.shift_sleep_offset_day = v
            }),
            ("shift_sleep_offset_early", |t, v| {
                t.shift_sleep_offset_early = v
            }),
            ("shift_sleep_offset_late", |t, v| {
                t.shift_sleep_offset_late = v
            }),
            ("shift_sleep_offset_night", |t, v| {
                t.shift_sleep_offset_night = v
            }),
        ];
        for (key, set) in knobs {
            for bad in [-721, 721] {
                match compile_tuned(tuning_where(|t| set(t, bad))) {
                    Err(ContentError::CareerTuningOutOfRange { key: refused }) => {
                        assert_eq!(refused, key, "{bad}")
                    }
                    other => panic!("{key} at {bad}: {other:?}"),
                }
            }
            for legal in [-720, 720] {
                let pack = compile_tuned(tuning_where(|t| set(t, legal)))
                    .unwrap_or_else(|error| panic!("{key} at {legal}: {error}"));
                let compiled = [
                    pack.tuning.shift_sleep_offset_day,
                    pack.tuning.shift_sleep_offset_early,
                    pack.tuning.shift_sleep_offset_late,
                    pack.tuning.shift_sleep_offset_night,
                ];
                assert!(compiled.contains(&legal), "{key} at {legal}");
            }
        }
    }

    /// [WS-search]: the search temperature from 0 (the best-fit search) to
    /// 2; negative, larger and non-finite values are refused.
    #[test]
    fn rejects_a_search_temperature_outside_its_range() {
        for bad in [-0.01, 2.01] {
            match compile_tuned(tuning_where(|t| t.career_search_temperature = bad)) {
                Err(ContentError::CareerTuningOutOfRange { key }) => {
                    assert_eq!(key, "career_search_temperature", "{bad}")
                }
                other => panic!("{bad}: {other:?}"),
            }
        }
        for bad in [f32::NAN, f32::INFINITY] {
            assert!(
                matches!(
                    compile_tuned(tuning_where(|t| t.career_search_temperature = bad)),
                    Err(ContentError::NonFiniteValue { .. })
                ),
                "{bad}"
            );
        }
        for legal in [0.0, 2.0] {
            let pack = compile_tuned(tuning_where(|t| t.career_search_temperature = legal))
                .expect("a temperature inside the range");
            assert_eq!(pack.tuning.career_search_temperature, legal);
        }
    }

    #[test]
    fn rejects_a_sim_holding_an_undeclared_career() {
        let mut worker = member("Terri", "the_settled", 0.5, 2.0);
        worker.career = Some("astronaut".to_string());
        assert_eq!(
            compile_people_full(
                vec![archetype("the_settled")],
                vec![worker],
                vec![],
                vec![a_career("office_job")]
            )
            .unwrap_err(),
            ContentError::UnknownSimCareer {
                sim: "Terri".into(),
                career: "astronaut".into()
            }
        );
    }

    fn portal_visual(facing: &str) -> FrontDoorVisualDef {
        FrontDoorVisualDef {
            facing: facing.into(),
            hinge: "left".into(),
            entry: None,
            frame_sprite: "door_frame".into(),
            closed_sprite: "door_closed".into(),
            ajar_sprite: "door_ajar".into(),
            open_sprite: "door_open".into(),
        }
    }

    /// The front door's three rules, each with its accepting side. The
    /// fixture is `compile_people_full`'s own 4x3 lot (wall at (1, 0),
    /// fridge on (2, 1)) so the numbers below are checkable against one
    /// map: -1 and 4 straddle the width from both directions, (1, 0)
    /// IS the wall and (2, 1) IS the fridge's tile, and the legal door
    /// at (3, 2) is the far corner.
    #[test]
    fn a_front_door_must_stand_on_reachable_floor() {
        let with_door = |x: i32, y: i32| {
            let mut lot = lot_of(4, 3, &[(1, 0)], &[("fridge", 2.0, 1.0)]);
            lot.front_door = Some(crate::schema::FrontDoorDef { x, y, visual: None });
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
        };

        for (x, y) in [(-1, 1), (4, 1), (0, -1), (0, 3)] {
            assert_eq!(
                with_door(x, y).unwrap_err(),
                ContentError::FrontDoorOutOfBounds {
                    x,
                    y,
                    width: 4,
                    height: 3
                }
            );
        }
        assert_eq!(
            with_door(1, 0).unwrap_err(),
            ContentError::FrontDoorBlocked { x: 1, y: 0 },
            "the wall tile"
        );
        assert_eq!(
            with_door(2, 1).unwrap_err(),
            ContentError::FrontDoorBlocked { x: 2, y: 1 },
            "the fridge's own tile"
        );

        let pack = with_door(3, 2).expect("the far corner is legal floor");
        assert_eq!(
            pack.lot.front_door,
            Some((3, 2)),
            "the compiled lot must carry the door it was authored"
        );
        assert!(
            pack.portals.is_empty(),
            "legacy coordinate-only front doors must not invent portal visuals"
        );
    }

    #[test]
    fn a_visual_front_door_compiles_a_portal_row() {
        let mut lot = lot_of(4, 3, &[], &[]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 3,
            y: 1,
            visual: Some(portal_visual("SE")),
        });

        let pack = compile_bare(
            full_needs(),
            one_object(snack()),
            lot,
            test_atlas(),
            full_tuning(),
        )
        .expect("an east-edge portal with clear floor is valid");

        assert_eq!(
            pack.portals,
            vec![crate::pack::CompiledPortal {
                position: (3, 1),
                inward: (2, 1),
                facing: crate::pack::CompiledSocketFacing::PositiveX,
                hinge: crate::pack::CompiledPortalHinge::Left,
                frame_sprite: atlas_index("door_frame"),
                closed_sprite: atlas_index("door_closed"),
                ajar_sprite: atlas_index("door_ajar"),
                open_sprite: atlas_index("door_open"),
            }]
        );
    }

    #[test]
    fn every_lot_edge_resolves_its_outward_facing_and_inward_tile() {
        use crate::pack::CompiledSocketFacing::{NegativeX, NegativeY, PositiveX, PositiveY};

        for (position, facing, expected_facing, inward) in [
            ((4, 2), "SE", PositiveX, (3, 2)),
            ((0, 2), "NW", NegativeX, (1, 2)),
            ((2, 4), "SW", PositiveY, (2, 3)),
            ((2, 0), "NE", NegativeY, (2, 1)),
        ] {
            let mut lot = lot_of(5, 5, &[], &[]);
            lot.front_door = Some(crate::schema::FrontDoorDef {
                x: position.0,
                y: position.1,
                visual: Some(portal_visual(facing)),
            });

            let pack = compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
            .expect("each unique edge accepts its matching outward facing");
            assert_eq!(
                pack.portals[0].position,
                (position.0 as u32, position.1 as u32)
            );
            assert_eq!(pack.portals[0].facing, expected_facing);
            assert_eq!(pack.portals[0].inward, inward);
        }
    }

    #[test]
    fn rejects_visual_front_doors_without_one_unambiguous_outward_edge() {
        // A door on no edge must stand on the house's outside wall
        // ([OS-door]); a lot that is all house has none.
        let mut lot = lot_of(5, 5, &[], &[]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 2,
            y: 2,
            visual: Some(portal_visual("SE")),
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
            .unwrap_err(),
            ContentError::FrontDoorNotOutside { x: 2, y: 2 },
            "interior"
        );
        // A corner is on two edges, so which way it opens is ambiguous.
        let mut lot = lot_of(5, 5, &[], &[]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 0,
            y: 0,
            visual: Some(portal_visual("SE")),
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
            .unwrap_err(),
            ContentError::FrontDoorNotOnUniqueEdge {
                x: 0,
                y: 0,
                width: 5,
                height: 5,
            },
            "corner"
        );
    }

    #[test]
    fn rejects_a_visual_front_door_facing_the_wrong_way() {
        let mut lot = lot_of(5, 5, &[], &[]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 4,
            y: 2,
            visual: Some(portal_visual("NW")),
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
            .unwrap_err(),
            ContentError::FrontDoorFacingMismatch {
                x: 4,
                y: 2,
                facing: "NW".into(),
                expected: "SE".into(),
            }
        );
    }

    #[test]
    fn rejects_a_blocked_inward_portal_tile() {
        let mut lot = lot_of(4, 3, &[(2, 1)], &[]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 3,
            y: 1,
            visual: Some(portal_visual("SE")),
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
            .unwrap_err(),
            ContentError::FrontDoorEntryBlocked { x: 2, y: 1 }
        );
    }

    #[test]
    fn portal_landings_cannot_cross_solid_wall_edges() {
        use terri_core::layout::EdgeAxis;

        for (axis, edge_x, edge_y, entry) in [
            (EdgeAxis::Vertical, 4, 2, None),
            (EdgeAxis::Horizontal, 4, 3, Some((4, 3))),
        ] {
            for doorway in [false, true] {
                let mut visual = portal_visual("SE");
                visual.entry = entry.map(|(x, y)| crate::schema::PortalEntryDef { x, y });
                let mut lot = lot_of(5, 5, &[], &[]);
                lot.front_door = Some(crate::schema::FrontDoorDef {
                    x: 4,
                    y: 2,
                    visual: Some(visual),
                });
                lot.wall_edge.push(crate::schema::WallEdgeDef {
                    axis,
                    x: edge_x,
                    y: edge_y,
                    doorway,
                });
                let result = compile_bare(
                    full_needs(),
                    one_object(snack()),
                    lot,
                    test_atlas(),
                    full_tuning(),
                );
                let (x, y) = entry.unwrap_or((3, 2));
                if doorway {
                    assert_eq!(
                        result
                            .expect("an open edge permits the return step")
                            .portals[0]
                            .inward,
                        (x as u32, y as u32),
                    );
                } else {
                    assert_eq!(
                        result.unwrap_err(),
                        ContentError::FrontDoorEntryBlocked {
                            x: x as u32,
                            y: y as u32
                        },
                        "a clear landing behind a solid edge is not a valid return step",
                    );
                }
            }
        }
    }

    #[test]
    fn an_explicit_portal_entry_must_be_a_clear_cardinal_neighbor() {
        let compile_entry = |entry: Option<crate::schema::PortalEntryDef>, walls: &[(i32, i32)]| {
            let mut visual = portal_visual("SE");
            visual.entry = entry;
            let mut lot = lot_of(5, 5, walls, &[]);
            lot.front_door = Some(crate::schema::FrontDoorDef {
                x: 4,
                y: 2,
                visual: Some(visual),
            });
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
        };
        let entry = |x, y| Some(crate::schema::PortalEntryDef { x, y });

        for (x, y, label) in [(3, 2, "normal"), (4, 1, "north side"), (4, 3, "south side")] {
            let compiled = compile_entry(entry(x, y), &[])
                .expect("every clear cardinal approach inside the lot is valid");
            assert_eq!(compiled.portals[0].inward, (x as u32, y as u32), "{label}");
        }

        for (x, y, label) in [
            (2, 2, "nonadjacent"),
            (5, 2, "outside x"),
            (4, 5, "outside y"),
        ] {
            assert_eq!(
                compile_entry(entry(x, y), &[]).unwrap_err(),
                ContentError::InvalidFrontDoorEntry {
                    door_x: 4,
                    door_y: 2,
                    x,
                    y,
                    width: 5,
                    height: 5,
                },
                "{label}"
            );
        }

        assert_eq!(
            compile_entry(entry(4, 3), &[(4, 3)]).unwrap_err(),
            ContentError::FrontDoorEntryBlocked { x: 4, y: 3 }
        );

        let mut south_visual = portal_visual("SW");
        south_visual.entry = entry(2, 5);
        let mut south_lot = lot_of(5, 5, &[], &[]);
        south_lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 2,
            y: 4,
            visual: Some(south_visual),
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                south_lot,
                test_atlas(),
                full_tuning(),
            )
            .unwrap_err(),
            ContentError::InvalidFrontDoorEntry {
                door_x: 2,
                door_y: 4,
                x: 2,
                y: 5,
                width: 5,
                height: 5,
            },
            "a cardinally adjacent landing beyond the south boundary is invalid"
        );
    }

    #[test]
    fn rejects_each_missing_front_door_sprite_by_role() {
        for role in ["frame", "closed", "ajar", "open"] {
            let mut visual = portal_visual("SE");
            let missing = format!("missing_{role}");
            match role {
                "frame" => visual.frame_sprite = missing.clone(),
                "closed" => visual.closed_sprite = missing.clone(),
                "ajar" => visual.ajar_sprite = missing.clone(),
                "open" => visual.open_sprite = missing.clone(),
                _ => unreachable!(),
            }
            let mut lot = lot_of(4, 3, &[], &[]);
            lot.front_door = Some(crate::schema::FrontDoorDef {
                x: 3,
                y: 1,
                visual: Some(visual),
            });
            assert_eq!(
                compile_bare(
                    full_needs(),
                    one_object(snack()),
                    lot,
                    test_atlas(),
                    full_tuning(),
                )
                .unwrap_err(),
                ContentError::UnknownFrontDoorSprite {
                    role: role.into(),
                    sprite: missing,
                }
            );
        }
    }

    #[test]
    fn rejects_unknown_front_door_facing_and_hinge_names() {
        let compile_visual = |visual: FrontDoorVisualDef| {
            let mut lot = lot_of(4, 3, &[], &[]);
            lot.front_door = Some(crate::schema::FrontDoorDef {
                x: 3,
                y: 1,
                visual: Some(visual),
            });
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
            )
        };

        assert_eq!(
            compile_visual(portal_visual("east")).unwrap_err(),
            ContentError::UnknownFrontDoorFacing {
                facing: "east".into()
            }
        );
        let mut bad_hinge = portal_visual("SE");
        bad_hinge.hinge = "middle".into();
        assert_eq!(
            compile_visual(bad_hinge).unwrap_err(),
            ContentError::UnknownFrontDoorHinge {
                hinge: "middle".into()
            }
        );
    }

    /// The sealed-pocket half, on the sealed-spawn fixture's geometry: a
    /// wall column at x = 2 splits the 4x3 lot, the flood fill roots at
    /// (1, 0) beside the fridge on (0, 0), and a door east of the column
    /// is in the other region.
    #[test]
    fn rejects_a_front_door_sealed_off_from_the_rest_of_the_lot() {
        let mut lot = lot_of(4, 3, &[(2, 0), (2, 1), (2, 2)], &[("fridge", 0.0, 0.0)]);
        lot.front_door = Some(crate::schema::FrontDoorDef {
            x: 3,
            y: 1,
            visual: None,
        });
        assert_eq!(
            compile_bare(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning()
            )
            .unwrap_err(),
            ContentError::FrontDoorUnreachable {
                x: 3,
                y: 1,
                root_x: 1,
                root_y: 0
            }
        );
    }

    /// The pair rule: a worker needs a door, checked against the PAIR
    /// rather than either file alone - the same doorless lot is legal
    /// under a jobless household, pinned here from both sides.
    #[test]
    fn rejects_a_worker_on_a_doorless_lot() {
        let compile_doorless = |career: Option<&str>| {
            let mut worker = member("Terri", "the_settled", 0.5, 2.0);
            worker.career = career.map(str::to_string);
            compile(
                full_needs(),
                one_object(snack()),
                lot_of(4, 3, &[(1, 0)], &[("fridge", 2.0, 1.0)]),
                test_atlas(),
                full_tuning(),
                PersonalitiesFile {
                    archetype: vec![archetype("the_settled")],
                },
                HouseholdFile { sim: vec![worker] },
                SocialFile {
                    interaction: vec![],
                },
                TraitsFile { trait_def: vec![] },
                CareersFile {
                    career: vec![a_career("office_job")],
                },
                ChainsFile { chain: vec![] },
                VoiceFile { clip: vec![] },
                vec![],
                SkillsFile::default(),
            )
        };

        assert_eq!(
            compile_doorless(Some("office_job")).unwrap_err(),
            ContentError::CareerWithoutFrontDoor {
                sim: "Terri".into()
            }
        );
        assert!(
            compile_doorless(None).is_ok(),
            "the same doorless lot is legal until somebody on it works"
        );
    }

    /// The day itself: zero rejected, one accepted - the smallest legal
    /// day, absurd but arithmetically sound, separating `== 0` from a
    /// stricter floor nobody declared.
    #[test]
    fn rejects_a_zero_tick_day() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.day_ticks = 0)).unwrap_err(),
            ContentError::ZeroDayTicks
        );
        assert!(compile_tuned(tuning_where(|t| t.day_ticks = 1)).is_ok());
    }

    /// Burnt meals (issue 243): both chances are probabilities, the master
    /// chance cannot exceed the novice one, the penalty is a non-negative
    /// mood score and the moodlet lasts from one tick to a week.
    #[test]
    fn rejects_burnt_meal_tuning_outside_its_ranges() {
        // (refused key, novice, master, penalty, ticks)
        for (expected, novice, master, penalty, ticks) in [
            ("burn_chance_novice", 1.5, 0.002, 10.0, 240),
            ("burn_chance_novice", f32::NAN, 0.002, 10.0, 240),
            ("burn_chance_master", 0.12, -0.1, 10.0, 240),
            ("burn_chance_master", 0.1, 0.2, 10.0, 240),
            ("burnt_meal_mood_penalty", 0.12, 0.002, -1.0, 240),
            ("burnt_meal_mood_ticks", 0.12, 0.002, 10.0, 0),
            ("burnt_meal_mood_ticks", 0.12, 0.002, 10.0, 10_081),
        ] {
            let compiled = compile_tuned(tuning_where(|t| {
                t.burn_chance_novice = novice;
                t.burn_chance_master = master;
                t.burnt_meal_mood_penalty = penalty;
                t.burnt_meal_mood_ticks = ticks;
            }));
            match compiled {
                Err(ContentError::CookingTuningOutOfRange { key }) => assert_eq!(key, expected),
                other => panic!("{expected}: {other:?}"),
            }
        }
        let compiled = compile_tuned(tuning_where(|t| {
            t.burn_chance_novice = 0.5;
            t.burn_chance_master = 0.5;
            t.burnt_meal_mood_penalty = 0.0;
            t.burnt_meal_mood_ticks = 10_080;
        }))
        .expect("the edges are legal");
        assert_eq!(compiled.tuning.burn_chance_master, 0.5);
        assert_eq!(compiled.tuning.burnt_meal_mood_ticks, 10_080);
    }

    /// Land expansion (issue 254): a strip is one to a hundred tiles deep
    /// and the two prices are at most a thousand million cents.
    #[test]
    fn rejects_land_tuning_outside_its_ranges() {
        for (expected, depth, price, step) in [
            ("land_strip_depth", 0, 15_000, 15),
            ("land_strip_depth", 101, 15_000, 15),
            ("land_price_cents", 10, 1_000_000_001, 15),
            ("land_price_step_cents", 10, 15_000, 1_000_000_001),
        ] {
            let compiled = compile_tuned(tuning_where(|t| {
                t.land_strip_depth = depth;
                t.land_price_cents = price;
                t.land_price_step_cents = step;
            }));
            match compiled {
                Err(ContentError::LandTuningOutOfRange { key }) => assert_eq!(key, expected),
                other => panic!("{expected}: {other:?}"),
            }
        }
        let compiled = compile_tuned(tuning_where(|t| {
            t.land_strip_depth = 100;
            t.land_price_cents = 0;
            t.land_price_step_cents = 0;
        }))
        .expect("the edges are legal");
        assert_eq!(compiled.tuning.land_strip_depth, 100);
    }

    /// Fights (issue 248): the threshold is a feeling, the chance a
    /// probability, the loss a bounded feeling change, the penalty a
    /// non-negative mood score and the moodlet lasts from one tick to a week.
    #[test]
    fn rejects_fight_tuning_outside_its_ranges() {
        // (refused key, threshold, chance, loss, penalty, ticks)
        for (expected, threshold, chance, loss, penalty, ticks) in [
            ("fight_affinity_threshold", -1.5, 0.01, 0.1, 12.0, 480),
            ("fight_affinity_threshold", f32::NAN, 0.01, 0.1, 12.0, 480),
            ("fight_chance_per_tick", -0.9, 1.5, 0.1, 12.0, 480),
            ("fight_relationship_loss", -0.9, 0.01, -0.1, 12.0, 480),
            ("fight_relationship_loss", -0.9, 0.01, 2.5, 12.0, 480),
            ("fight_mood_penalty", -0.9, 0.01, 0.1, -1.0, 480),
            ("fight_mood_ticks", -0.9, 0.01, 0.1, 12.0, 0),
            ("fight_mood_ticks", -0.9, 0.01, 0.1, 12.0, 10_081),
        ] {
            let compiled = compile_tuned(tuning_where(|t| {
                t.fight_affinity_threshold = threshold;
                t.fight_chance_per_tick = chance;
                t.fight_relationship_loss = loss;
                t.fight_mood_penalty = penalty;
                t.fight_mood_ticks = ticks;
            }));
            match compiled {
                Err(ContentError::FightTuningOutOfRange { key }) => assert_eq!(key, expected),
                other => panic!("{expected}: {other:?}"),
            }
        }
        let compiled = compile_tuned(tuning_where(|t| {
            t.fight_affinity_threshold = 1.0;
            t.fight_chance_per_tick = 1.0;
            t.fight_relationship_loss = 2.0;
            t.fight_mood_penalty = 0.0;
            t.fight_mood_ticks = 10_080;
        }))
        .expect("the edges are legal");
        assert_eq!(compiled.tuning.fight_relationship_loss, 2.0);
        assert_eq!(compiled.tuning.fight_mood_ticks, 10_080);
    }

    /// Communal affinity (issue 257): the hated communal chance is a
    /// probability, so anything outside 0 to 1, or not a number, is refused;
    /// both edges are legal, since 0 and 1 are the two documented switches.
    #[test]
    fn meal_appreciation_tuning_is_finite_bounded_and_preserves_save_identity() {
        assert_eq!(crate::pack().tuning.meal_appreciation_gain, 0.009);
        for bad in [f32::NAN, f32::INFINITY, -0.001, 1.001] {
            assert!(matches!(
                compile_tuned(tuning_where(|t| t.meal_appreciation_gain = bad)),
                Err(ContentError::InvalidInterpersonalTuning)
            ));
        }
        let baseline = compile_tuned(full_tuning()).unwrap();
        for gain in [0.0, 0.009, 1.0] {
            let pack = compile_tuned(tuning_where(|t| t.meal_appreciation_gain = gain)).unwrap();
            assert_eq!(pack.tuning.meal_appreciation_gain, gain);
            assert_eq!(
                crate::content_fingerprint(&pack),
                crate::content_fingerprint(&baseline)
            );
        }
    }

    #[test]
    fn rejects_a_hated_communal_chance_outside_zero_to_one() {
        for bad in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
            assert!(
                matches!(
                    compile_tuned(tuning_where(|t| t.hated_communal_chance = bad)),
                    Err(ContentError::InvalidInterpersonalTuning)
                ),
                "{bad}"
            );
        }
        for good in [0.0, 1.0, 0.35] {
            let compiled = compile_tuned(tuning_where(|t| t.hated_communal_chance = good))
                .unwrap_or_else(|e| panic!("{good}: {e}"));
            assert_eq!(compiled.tuning.hated_communal_chance, good);
        }
    }

    /// [CAL-week]: `first_weekday` names a weekday, 0 (Monday) to 6
    /// (Sunday). 7 is refused and 6 accepted, separating `> 6` from `>= 6`.
    #[test]
    fn rejects_a_first_weekday_past_sunday() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.first_weekday = 7)).unwrap_err(),
            ContentError::FirstWeekdayOutOfRange { value: 7 }
        );
        assert!(compile_tuned(tuning_where(|t| t.first_weekday = 6)).is_ok());
    }

    /// [SEA-year]: a season lasts at least one day. 0 is refused and 1
    /// accepted, separating `== 0` from `<= 1`.
    #[test]
    fn rejects_a_season_of_no_days() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.days_per_season = 0)).unwrap_err(),
            ContentError::ZeroDaysPerSeason
        );
        let compiled = compile_tuned(tuning_where(|t| t.days_per_season = 1)).expect("one day");
        assert_eq!(compiled.tuning.days_per_season, 1);
        let compiled =
            compile_tuned(tuning_where(|t| t.days_per_season = u32::MAX)).expect("any length");
        assert_eq!(compiled.tuning.days_per_season, u32::MAX);
    }

    /// The chain world with use kinds `drip` and `tub` and daily kind
    /// `glow`, the fridge's snack carrying `tub`, the chain's first step
    /// carrying `drip`, and the sink carrying `glow` - every kind used once,
    /// so each test below breaks exactly one thing ([WB-usage]).
    fn marked_world(
        edit_objects: impl FnOnce(&mut Vec<ObjectDef>),
        edit_chain: impl FnOnce(&mut crate::schema::ChainDef),
    ) -> Result<ContentPack, ContentError> {
        let mut chain = a_chain("cook_dinner");
        chain.step[0].bill_uses = vec!["drip".into()];
        edit_chain(&mut chain);
        compile_chain_world_with(
            vec![chain],
            |objects| {
                objects[0].interaction[0].bill_uses = vec!["tub".into()];
                objects[1].bill_daily = vec!["glow".into()];
                edit_objects(objects);
            },
            bills_with_kinds(),
        )
    }

    /// [WB-usage]: the marks compile to indices into the id-ordered kind
    /// lists, on the action, the chain step and the object that carry them.
    #[test]
    fn compiles_usage_marks_to_kind_indices() {
        let pack = marked_world(|_| {}, |_| {}).expect("every kind used once");
        let uses: Vec<&str> = pack.bills.uses.iter().map(|k| k.id.as_str()).collect();
        assert_eq!(uses, ["drip", "tub"]);
        let fridge = pack.object(pack.find("fridge").unwrap());
        assert_eq!(fridge.interactions[0].bill_uses, [1], "tub is index 1");
        assert!(fridge.bill_daily.is_empty());
        let sink = pack.object(pack.find("sink").unwrap());
        assert_eq!(sink.bill_daily, [0]);
        let chain = pack.chains.iter().find(|c| c.id == "cook_dinner").unwrap();
        assert_eq!(chain.steps[0].bill_uses, [0], "drip is index 0");
        assert!(chain.steps[1].bill_uses.is_empty());
        // Two marks on one action compile ascending, whatever their order.
        let pack = marked_world(
            |objects| objects[0].interaction[0].bill_uses = vec!["tub".into(), "drip".into()],
            |_| {},
        )
        .unwrap();
        let fridge = pack.object(pack.find("fridge").unwrap());
        assert_eq!(fridge.interactions[0].bill_uses, [0, 1]);
    }

    /// [WB-usage]: an action or a chain step naming a use kind that
    /// `[bills.uses]` does not define is refused, with its owner named; a
    /// daily kind is not a use kind.
    #[test]
    fn rejects_an_unknown_use_kind_on_an_action_or_step() {
        let refused = marked_world(
            |objects| objects[0].interaction[0].bill_uses = vec!["tub".into(), "steam".into()],
            |_| {},
        );
        assert!(
            matches!(&refused, Err(ContentError::InvalidBillMark { context, kind, .. }) if kind == "steam" && context.contains("fridge")),
            "{refused:?}"
        );
        let refused = marked_world(
            |_| {},
            |chain| chain.step[1].bill_uses = vec!["glow".into()],
        );
        assert!(
            matches!(&refused, Err(ContentError::InvalidBillMark { context, kind, .. }) if kind == "glow" && context.contains("step 1")),
            "{refused:?}"
        );
        let refused = marked_world(
            |_| {},
            |chain| chain.step[0].bill_uses = vec![String::new()],
        );
        assert!(
            matches!(&refused, Err(ContentError::InvalidBillMark { kind, .. }) if kind.is_empty())
        );
    }

    /// [WB-usage]: an object naming a daily kind that `[bills.daily]` does
    /// not define is refused; a use kind is not a daily kind.
    #[test]
    fn rejects_an_unknown_daily_kind_on_an_object() {
        let refused = marked_world(|objects| objects[1].bill_daily = vec!["tub".into()], |_| {});
        assert!(
            matches!(&refused, Err(ContentError::InvalidBillMark { context, kind, .. }) if kind == "tub" && context.contains("sink")),
            "{refused:?}"
        );
    }

    /// [WB-usage]: naming one kind twice in one list is refused, on an
    /// action, a step and an object alike.
    #[test]
    fn rejects_a_repeated_kind_in_one_list() {
        for refused in [
            marked_world(
                |objects| objects[0].interaction[0].bill_uses = vec!["tub".into(), "tub".into()],
                |_| {},
            ),
            marked_world(
                |_| {},
                |chain| chain.step[0].bill_uses = vec!["drip".into(), "drip".into()],
            ),
            marked_world(
                |objects| objects[1].bill_daily = vec!["glow".into(), "glow".into()],
                |_| {},
            ),
        ] {
            assert!(
                matches!(&refused, Err(ContentError::InvalidBillMark { reason, .. }) if reason.contains("twice")),
                "{refused:?}"
            );
        }
    }

    /// [WB-usage]: a defined kind that no action, step or object carries is
    /// refused by name, for a use kind and a daily kind.
    #[test]
    fn rejects_a_defined_kind_that_nothing_uses() {
        assert_eq!(
            marked_world(|_| {}, |chain| chain.step[0].bill_uses.clear()).unwrap_err(),
            ContentError::UnusedBillKind {
                kind: "drip".into()
            }
        );
        assert_eq!(
            marked_world(
                |objects| objects[0].interaction[0].bill_uses.clear(),
                |_| {}
            )
            .unwrap_err(),
            ContentError::UnusedBillKind { kind: "tub".into() }
        );
        assert_eq!(
            marked_world(|objects| objects[1].bill_daily.clear(), |_| {}).unwrap_err(),
            ContentError::UnusedBillKind {
                kind: "glow".into()
            }
        );
        // A use kind carried only by a step still counts as used.
        marked_world(
            |objects| objects[0].interaction[0].bill_uses.clear(),
            |chain| chain.step[1].bill_uses = vec!["tub".into()],
        )
        .expect("tub is used by a step");
    }

    /// [WB-usage]: a use mark on a conversation, or on an action that runs a
    /// recipe, could never be counted, so both are refused.
    #[test]
    fn rejects_usage_marks_where_no_use_is_counted() {
        let mut chat = snack();
        chat.id = "chat".into();
        chat.bill_uses = vec!["tub".into()];
        let refused = compile_bare_with_social(vec![chat]);
        assert!(
            matches!(&refused, Err(ContentError::InvalidBillMark { context, .. }) if context.contains("social")),
            "{refused:?}"
        );
        let refused = marked_world(
            |objects| {
                objects[0].interaction[0].recipe = Some(crate::pack::RecipeDef {
                    id: "cook_dinner".into(),
                    selected_step: 0,
                });
            },
            |_| {},
        );
        assert!(
            matches!(&refused, Err(ContentError::InvalidBillMark { reason, .. }) if reason.contains("recipe")),
            "{refused:?}"
        );
    }

    /// A usage kind row for the bills tests below.
    fn bill_kind(
        label: &str,
        water_cents: i64,
        electricity_cents: i64,
    ) -> crate::schema::BillKindDef {
        crate::schema::BillKindDef {
            label: label.to_string(),
            water_cents,
            electricity_cents,
        }
    }

    /// `full_tuning` with two use kinds and a daily kind, declared out of
    /// id order.
    fn bills_with_kinds() -> TuningFile {
        tuning_where(|t| {
            t.bills.uses = [
                ("tub".to_string(), bill_kind("Tubs", 91, 26)),
                ("drip".to_string(), bill_kind("Drips", 2, 0)),
            ]
            .into_iter()
            .collect();
            t.bills.daily = [("glow".to_string(), bill_kind("Glows", 0, 6))]
                .into_iter()
                .collect();
        })
    }

    /// [WB-tuning]: every scalar is copied from its own key, and both kind
    /// tables compile to lists in id order whatever order they were written
    /// in, which is the order compiled actions and objects index.
    #[test]
    fn compiles_the_bills_section_with_kinds_in_id_order() {
        let mut tuning = bills_with_kinds();
        tuning.bills.days_per_month = 9;
        tuning.bills.grace_days = 4;
        tuning.bills.late_fee_percent = 6;
        tuning.bills.late_fee_cap_percent = 45;
        tuning.bills.overdue_mood = 7.5;
        tuning.bills.rent_base_cents = 6100;
        tuning.bills.rent_indoor_tile_cents = 111;
        tuning.bills.rent_outdoor_tile_cents = 21;
        tuning.bills.electricity_base_cents = 3100;
        tuning.bills.water_base_cents = 2100;
        tuning.bills.transportation_base_cents = 1100;
        tuning.bills.commute_cents = 301;
        let pack = compile_bills(&tuning.bills).expect("valid bills");
        assert_eq!(
            (
                pack.days_per_month,
                pack.grace_days,
                pack.late_fee_percent,
                pack.late_fee_cap_percent,
                pack.overdue_mood
            ),
            (9, 4, 6, 45, 7.5)
        );
        assert_eq!(
            [
                pack.rent_base_cents,
                pack.rent_indoor_tile_cents,
                pack.rent_outdoor_tile_cents,
                pack.electricity_base_cents,
                pack.water_base_cents,
                pack.transportation_base_cents,
                pack.commute_cents,
            ],
            [6100, 111, 21, 3100, 2100, 1100, 301]
        );
        assert_eq!(
            pack.uses,
            vec![
                crate::BillKind {
                    id: "drip".into(),
                    label: "Drips".into(),
                    water_cents: 2,
                    electricity_cents: 0,
                },
                crate::BillKind {
                    id: "tub".into(),
                    label: "Tubs".into(),
                    water_cents: 91,
                    electricity_cents: 26,
                },
            ]
        );
        assert_eq!(
            pack.daily,
            vec![crate::BillKind {
                id: "glow".into(),
                label: "Glows".into(),
                water_cents: 0,
                electricity_cents: 6,
            }]
        );
        // The whole compile carries the section onto the pack.
        let compiled = compile_tuned(tuning_where(|t| t.bills.commute_cents = 301)).unwrap();
        assert_eq!(compiled.bills.commute_cents, 301);
        assert_eq!(compiled.bills.days_per_month, 7);
    }

    /// [WB-tuning]: each refusal names the key at fault, and the value just
    /// inside each limit compiles, so a limit moved by one is visible.
    #[test]
    fn rejects_each_bad_bills_value() {
        type Edit = fn(&mut crate::schema::BillsTuningDef);
        let refused: [(&str, Edit); 14] = [
            ("bills.days_per_month", |b| b.days_per_month = 0),
            ("bills.days_per_month", |b| b.days_per_month = 366),
            ("bills.grace_days", |b| b.grace_days = b.days_per_month),
            ("bills.late_fee_percent", |b| b.late_fee_percent = 101),
            ("bills.late_fee_cap_percent", |b| {
                b.late_fee_cap_percent = 101
            }),
            ("bills.overdue_mood", |b| b.overdue_mood = -0.5),
            ("bills.overdue_mood", |b| b.overdue_mood = f32::NAN),
            ("bills.overdue_mood", |b| b.overdue_mood = f32::INFINITY),
            ("bills.rent_base_cents", |b| b.rent_base_cents = 1_000_001),
            ("bills.rent_indoor_tile_cents", |b| {
                b.rent_indoor_tile_cents = -1
            }),
            ("bills.rent_outdoor_tile_cents", |b| {
                b.rent_outdoor_tile_cents = 1_000_001
            }),
            ("bills.electricity_base_cents", |b| {
                b.electricity_base_cents = 1_000_001
            }),
            ("bills.water_base_cents", |b| b.water_base_cents = -1),
            ("bills.transportation_base_cents", |b| {
                b.transportation_base_cents = 1_000_001
            }),
        ];
        for (key, edit) in refused {
            let mut bills = shipped_bills_def();
            edit(&mut bills);
            assert_eq!(
                compile_bills(&bills),
                Err(ContentError::BillsTuningOutOfRange {
                    key: key.to_string()
                }),
                "{key}"
            );
        }
        let mut bills = shipped_bills_def();
        bills.commute_cents = 1_000_001;
        assert_eq!(
            compile_bills(&bills),
            Err(ContentError::BillsTuningOutOfRange {
                key: "bills.commute_cents".to_string()
            })
        );
        for bad in [-1, 1_000_001] {
            let mut bills = shipped_bills_def();
            bills.starting_funds_cents = bad;
            assert_eq!(
                compile_bills(&bills),
                Err(ContentError::BillsTuningOutOfRange {
                    key: "bills.starting_funds_cents".to_string()
                }),
                "{bad}"
            );
        }
        let accepted: [Edit; 8] = [
            // The shipped grace of 5 days fits a six-day month.
            |b| b.days_per_month = 6,
            |b| {
                b.days_per_month = 365;
                b.grace_days = 364;
            },
            |b| {
                b.days_per_month = 1;
                b.grace_days = 0;
            },
            |b| b.late_fee_percent = 100,
            |b| b.late_fee_cap_percent = 0,
            |b| b.overdue_mood = 0.0,
            |b| b.rent_base_cents = 1_000_000,
            |b| b.commute_cents = 0,
        ];
        for edit in accepted {
            let mut bills = shipped_bills_def();
            edit(&mut bills);
            compile_bills(&bills).expect("a value at its limit compiles");
        }
    }

    /// [WB-tuning]: a usage kind is refused for a malformed id, a blank or
    /// overlong label, an amount out of range, and an id that names both a
    /// use kind and a daily kind.
    #[test]
    fn rejects_each_bad_usage_kind() {
        let with = |table: &str, id: &str, row: crate::schema::BillKindDef| {
            let mut bills = shipped_bills_def();
            match table {
                "uses" => bills.uses.insert(id.to_string(), row),
                _ => bills.daily.insert(id.to_string(), row),
            };
            compile_bills(&bills)
        };
        for (id, row) in [
            ("", bill_kind("Empty", 1, 1)),
            ("Tub", bill_kind("Tubs", 1, 1)),
            ("tub tap", bill_kind("Tubs", 1, 1)),
            ("tub", bill_kind("", 1, 1)),
            ("tub", bill_kind("   ", 1, 1)),
            ("tub", bill_kind(&"x".repeat(33), 1, 1)),
        ] {
            assert!(
                matches!(with("uses", id, row.clone()), Err(ContentError::InvalidBillKind { id: refused, .. }) if refused == id),
                "{id:?} {row:?}"
            );
            assert!(matches!(
                with("daily", id, row),
                Err(ContentError::InvalidBillKind { .. })
            ));
        }
        with("uses", "tub", bill_kind(&"x".repeat(32), 1, 1)).expect("32 characters fit");
        with("uses", "tub", bill_kind("Täbs", 1, 1)).expect("a label counts characters");
        assert_eq!(
            with("uses", "tub", bill_kind("Tubs", 1_000_001, 0)),
            Err(ContentError::BillsTuningOutOfRange {
                key: "bills.uses.tub.water_cents".into()
            })
        );
        assert_eq!(
            with("daily", "glow", bill_kind("Glows", 0, -1)),
            Err(ContentError::BillsTuningOutOfRange {
                key: "bills.daily.glow.electricity_cents".into()
            })
        );
        let mut both = shipped_bills_def();
        both.uses.insert("glow".into(), bill_kind("Glows", 0, 1));
        both.daily.insert("glow".into(), bill_kind("Glows", 0, 1));
        assert_eq!(
            compile_bills(&both),
            Err(ContentError::InvalidBillKind {
                id: "glow".into(),
                reason: "an id may name a use kind or a daily kind, not both",
            })
        );
    }

    /// [WB-wages]: the night premium compiles from 0 to 100 and is refused
    /// above, by name.
    #[test]
    fn rejects_a_night_premium_above_one_hundred() {
        for legal in [0, 15, 100] {
            let pack =
                compile_tuned(tuning_where(|t| t.night_shift_premium_percent = legal)).unwrap();
            assert_eq!(pack.tuning.night_shift_premium_percent, legal);
        }
        assert!(matches!(
            compile_tuned(tuning_where(|t| t.night_shift_premium_percent = 101)),
            Err(ContentError::CareerTuningOutOfRange {
                key: "night_shift_premium_percent"
            })
        ));
    }

    /// Issue 309 ([WL-tuning]): the lateness limit compiles from 0 to 720
    /// ticks, the ramp from 1 to 720 and at most the limit while the limit
    /// is above 0, the remedy share strictly between `1 - unrelated_single`
    /// and 1, and the work Bladder threshold from 0 to 100; each refusal
    /// names its knob, and non-finite values are refused as such.
    #[test]
    fn rejects_work_lateness_knobs_outside_their_ranges() {
        let refused =
            |change: fn(&mut TuningFile), key: &str| match compile_tuned(tuning_where(change)) {
                Err(ContentError::CareerTuningOutOfRange { key: named }) => {
                    assert_eq!(named, key)
                }
                other => panic!("{key}: {other:?}"),
            };
        refused(
            |t| t.work_lateness_limit_ticks = 721,
            "work_lateness_limit_ticks",
        );
        refused(
            |t| t.work_lateness_ramp_ticks = 0,
            "work_lateness_ramp_ticks",
        );
        refused(
            |t| t.work_lateness_ramp_ticks = 721,
            "work_lateness_ramp_ticks",
        );
        refused(
            |t| {
                t.work_lateness_limit_ticks = 60;
                t.work_lateness_ramp_ticks = 61;
            },
            "work_lateness_ramp_ticks",
        );
        refused(
            |t| t.work_lateness_remedy_share = 1.0,
            "work_lateness_remedy_share",
        );
        refused(
            |t| t.work_lateness_remedy_share = 0.0,
            "work_lateness_remedy_share",
        );
        refused(
            |t| t.work_bladder_relief_threshold = -0.5,
            "work_bladder_relief_threshold",
        );
        refused(
            |t| t.work_bladder_relief_threshold = 100.5,
            "work_bladder_relief_threshold",
        );
        // The share must exceed what autonomy leaves unrelated with one
        // critical need (0.95 at the default 0.05), or the ramp would run
        // the wrong way.
        for bad in [0.95, 0.9] {
            match compile_tuned(tuning_where(|t| {
                t.autonomy = Some(crate::AutonomyTuning::default());
                t.work_lateness_remedy_share = bad;
            })) {
                Err(ContentError::CareerTuningOutOfRange { key }) => {
                    assert_eq!(key, "work_lateness_remedy_share", "{bad}")
                }
                other => panic!("{bad}: {other:?}"),
            }
        }
        for bad in [f32::NAN, f32::INFINITY] {
            for set in [
                (|t: &mut TuningFile, v| t.work_lateness_remedy_share = v) as fn(&mut _, f32),
                |t, v| t.work_bladder_relief_threshold = v,
            ] {
                assert!(
                    matches!(
                        compile_tuned(tuning_where(|t| set(t, bad))),
                        Err(ContentError::NonFiniteValue { .. })
                    ),
                    "{bad}"
                );
            }
        }
        // The boundaries are legal: a limit of 0 (leave on time), a ramp
        // equal to the limit, and the threshold at both ends.
        for (limit, ramp) in [(0, 1), (0, 720), (60, 60), (720, 720), (720, 1)] {
            let pack = compile_tuned(tuning_where(|t| {
                t.work_lateness_limit_ticks = limit;
                t.work_lateness_ramp_ticks = ramp;
            }))
            .unwrap_or_else(|error| panic!("{limit}/{ramp}: {error}"));
            assert_eq!(pack.tuning.work_lateness_limit_ticks, limit);
            assert_eq!(pack.tuning.work_lateness_ramp_ticks, ramp);
        }
        for threshold in [0.0, 100.0] {
            let pack = compile_tuned(tuning_where(|t| {
                t.work_bladder_relief_threshold = threshold
            }))
            .unwrap();
            assert_eq!(pack.tuning.work_bladder_relief_threshold, threshold);
        }
        let pack = compile_tuned(tuning_where(|t| t.work_lateness_remedy_share = 0.9501)).unwrap();
        assert_eq!(pack.tuning.work_lateness_remedy_share, 0.9501);
    }

    /// Issues 311 and 317 ([CT-tuning]): the Go to work window compiles from
    /// 0 to 720 ticks and the input history from 1 to 520 weeks; each
    /// refusal names its knob, each boundary is legal, and each knob reaches
    /// its own compiled field rather than its neighbour's.
    #[test]
    fn career_tab_knobs_are_ranged_and_copied_to_their_own_fields() {
        let refused =
            |change: fn(&mut TuningFile), key: &str| match compile_tuned(tuning_where(change)) {
                Err(ContentError::CareerTuningOutOfRange { key: named }) => {
                    assert_eq!(named, key)
                }
                other => panic!("{key}: {other:?}"),
            };
        refused(
            |t| t.go_to_work_window_ticks = 721,
            "go_to_work_window_ticks",
        );
        refused(
            |t| t.career_input_history_weeks = 0,
            "career_input_history_weeks",
        );
        refused(
            |t| t.career_input_history_weeks = 521,
            "career_input_history_weeks",
        );
        for window in [0, 120, 720] {
            let pack = compile_tuned(tuning_where(|t| t.go_to_work_window_ticks = window))
                .unwrap_or_else(|error| panic!("{window}: {error}"));
            assert_eq!(pack.tuning.go_to_work_window_ticks, window);
            assert_eq!(pack.tuning.career_input_history_weeks, 52);
        }
        for weeks in [1, 52, 520] {
            let pack = compile_tuned(tuning_where(|t| t.career_input_history_weeks = weeks))
                .unwrap_or_else(|error| panic!("{weeks}: {error}"));
            assert_eq!(pack.tuning.career_input_history_weeks, weeks);
            assert_eq!(pack.tuning.go_to_work_window_ticks, 120);
        }
    }

    /// Issue 312 ([AP-tuning]): the four admin panel knobs compile within
    /// their ranges, each refusal names its knob, each boundary is legal,
    /// the default may not exceed the limit, and each knob reaches its own
    /// compiled field rather than a neighbour's.
    #[test]
    fn admin_panel_knobs_are_ranged_and_copied_to_their_own_fields() {
        let refused =
            |change: fn(&mut TuningFile), key: &str| match compile_tuned(tuning_where(change)) {
                Err(ContentError::AdminTuningOutOfRange { key: named }) => {
                    assert_eq!(named, key)
                }
                other => panic!("{key}: {other:?}"),
            };
        refused(|t| t.admin_skip_max_hours = 0, "admin_skip_max_hours");
        refused(|t| t.admin_skip_max_hours = 673, "admin_skip_max_hours");
        refused(
            |t| t.admin_skip_default_hours = 0,
            "admin_skip_default_hours",
        );
        refused(
            |t| {
                t.admin_skip_max_hours = 10;
                t.admin_skip_default_hours = 11;
            },
            "admin_skip_default_hours",
        );
        refused(
            |t| t.admin_skip_ticks_per_frame = 0,
            "admin_skip_ticks_per_frame",
        );
        refused(
            |t| t.admin_skip_ticks_per_frame = 1441,
            "admin_skip_ticks_per_frame",
        );
        refused(|t| t.admin_bill_due_months = 0, "admin_bill_due_months");
        refused(|t| t.admin_bill_due_months = 121, "admin_bill_due_months");

        let compiled = |change: fn(&mut TuningFile)| {
            let tuning = compile_tuned(tuning_where(change))
                .unwrap_or_else(|error| panic!("{error}"))
                .tuning;
            [
                tuning.admin_skip_max_hours,
                tuning.admin_skip_default_hours,
                tuning.admin_skip_ticks_per_frame,
                tuning.admin_bill_due_months,
            ]
        };
        assert_eq!(compiled(|_| {}), [168, 8, 300, 12]);
        assert_eq!(
            compiled(|t| {
                t.admin_skip_max_hours = 1;
                t.admin_skip_default_hours = 1;
            }),
            [1, 1, 300, 12]
        );
        assert_eq!(
            compiled(|t| {
                t.admin_skip_max_hours = 672;
                t.admin_skip_default_hours = 672;
            }),
            [672, 672, 300, 12]
        );
        assert_eq!(
            compiled(|t| t.admin_skip_ticks_per_frame = 1),
            [168, 8, 1, 12]
        );
        assert_eq!(
            compiled(|t| t.admin_skip_ticks_per_frame = 1440),
            [168, 8, 1440, 12]
        );
        assert_eq!(compiled(|t| t.admin_bill_due_months = 1), [168, 8, 300, 1]);
        assert_eq!(
            compiled(|t| t.admin_bill_due_months = 120),
            [168, 8, 300, 120]
        );
    }

    /// Issue 359: the four topic memory knobs compile within their ranges,
    /// each refusal names its knob, each boundary is legal and each knob
    /// reaches its own compiled field rather than a neighbour's.
    #[test]
    fn topic_memory_knobs_are_ranged_and_copied_to_their_own_fields() {
        let refused =
            |change: fn(&mut TuningFile), key: &str| match compile_tuned(tuning_where(change)) {
                Err(ContentError::TopicMemoryTuningOutOfRange { key: named }) => {
                    assert_eq!(named, key)
                }
                other => panic!("{key}: {other:?}"),
            };
        refused(|t| t.topic_memory_fade_days = 0, "topic_memory_fade_days");
        refused(|t| t.topic_memory_fade_days = 366, "topic_memory_fade_days");
        type Set = fn(&mut TuningFile);
        let floats: [(&str, [Set; 4]); 3] = [
            (
                "topic_memory_remember_floor",
                [
                    |t| t.topic_memory_remember_floor = -0.0625,
                    |t| t.topic_memory_remember_floor = 1.0625,
                    |t| t.topic_memory_remember_floor = f32::NAN,
                    |t| t.topic_memory_remember_floor = f32::INFINITY,
                ],
            ),
            (
                "topic_memory_avoidance",
                [
                    |t| t.topic_memory_avoidance = -0.0625,
                    |t| t.topic_memory_avoidance = 1.0625,
                    |t| t.topic_memory_avoidance = f32::NAN,
                    |t| t.topic_memory_avoidance = f32::INFINITY,
                ],
            ),
            (
                "topic_memory_min_factor",
                [
                    |t| t.topic_memory_min_factor = 0.0,
                    |t| t.topic_memory_min_factor = 1.0625,
                    |t| t.topic_memory_min_factor = f32::NAN,
                    |t| t.topic_memory_min_factor = f32::NEG_INFINITY,
                ],
            ),
        ];
        for (key, setters) in floats {
            for set in setters {
                refused(set, key);
            }
        }

        let compiled = |change: fn(&mut TuningFile)| {
            let tuning = compile_tuned(tuning_where(change))
                .unwrap_or_else(|error| panic!("{error}"))
                .tuning;
            (
                tuning.topic_memory_fade_days,
                [
                    tuning.topic_memory_remember_floor,
                    tuning.topic_memory_avoidance,
                    tuning.topic_memory_min_factor,
                ],
            )
        };
        assert_eq!(compiled(|_| {}), (42, [0.3333, 0.9, 0.1]));
        assert_eq!(
            compiled(|t| t.topic_memory_fade_days = 1),
            (1, [0.3333, 0.9, 0.1])
        );
        assert_eq!(
            compiled(|t| t.topic_memory_fade_days = 365),
            (365, [0.3333, 0.9, 0.1])
        );
        assert_eq!(
            compiled(|t| {
                t.topic_memory_remember_floor = 0.0;
                t.topic_memory_avoidance = 0.0;
                t.topic_memory_min_factor = f32::MIN_POSITIVE;
            }),
            (42, [0.0, 0.0, f32::MIN_POSITIVE])
        );
        assert_eq!(
            compiled(|t| {
                t.topic_memory_remember_floor = 1.0;
                t.topic_memory_avoidance = 1.0;
                t.topic_memory_min_factor = 1.0;
            }),
            (42, [1.0, 1.0, 1.0])
        );
        assert_eq!(
            compiled(|t| t.topic_memory_avoidance = 0.5),
            (42, [0.3333, 0.5, 0.1])
        );
    }

    /// Issue 309 ([WL-tuning]): the lateness limit must be below the shift
    /// ticks of every job, standard or offered, so the allowance can never
    /// cover a whole shift. Equal is refused, one below is accepted, and a
    /// limit of 0 is accepted whatever the shifts.
    #[test]
    fn rejects_a_work_lateness_limit_that_could_cover_a_whole_shift() {
        let compile_with = |limit: u32, standard: u32, offered: Option<u32>| {
            let mut career = a_career("office_job");
            career.level[0].shift_ticks = standard;
            if let Some(ticks) = offered {
                let mut shift = a_shift("late", "late");
                shift.shift_ticks = ticks;
                career.shift = vec![shift];
            }
            compile_people_tuned(
                tuning_where(|t| {
                    t.work_lateness_limit_ticks = limit;
                    // The ramp must fit inside the limit.
                    t.work_lateness_ramp_ticks = limit.max(1);
                }),
                vec![],
                vec![],
                vec![],
                vec![career],
            )
        };
        let refused = ContentError::CareerTuningOutOfRange {
            key: "work_lateness_limit_ticks",
        };
        assert!(compile_with(6, 7, None).is_ok(), "one tick below the shift");
        assert_eq!(compile_with(7, 7, None).unwrap_err(), refused, "equal");
        assert_eq!(compile_with(8, 7, None).unwrap_err(), refused, "above");
        assert!(compile_with(0, 1, None).is_ok(), "0 leaves on time");
        // An offered shift is held to it too, not only the standard shift.
        assert_eq!(compile_with(6, 7, Some(6)).unwrap_err(), refused);
        assert!(compile_with(5, 7, Some(6)).is_ok());
    }

    #[test]
    fn rejects_weather_that_cannot_finish_before_midnight() {
        let good = crate::pack().tuning.weather.unwrap();
        assert_eq!(good.event_day_chance, [0.0, 0.35, 0.4, 0.2]);
        assert_eq!(good.event_hours, 2.0);
        assert_eq!(good.leaf_ground_hours, 2.0);
        type Change = Box<dyn Fn(&mut crate::WeatherTuning)>;
        let cases: Vec<Change> = vec![
            Box::new(|w| w.event_day_chance[3] = 1.01),
            Box::new(|w| w.event_day_chance[2] = -0.01),
            Box::new(|w| w.event_day_chance[1] = f32::NAN),
            Box::new(|w| w.event_day_chance[0] = 0.1),
            Box::new(|w| w.event_hours = 0.0),
            Box::new(|w| w.earliest_hour = -1.0),
            Box::new(|w| w.latest_hour = 6.0),
            Box::new(|w| w.latest_hour = 22.0),
            Box::new(|w| w.leaf_ground_hours = f32::INFINITY),
            Box::new(|w| w.leaf_ground_hours = 0.0),
            Box::new(|w| w.fall_minutes = 0.0),
            Box::new(|w| w.fall_minutes = 121.0),
        ];
        for change in cases {
            let mut weather = good;
            change(&mut weather);
            assert_eq!(
                compile_tuned(tuning_where(|t| t.weather = Some(weather))).unwrap_err(),
                ContentError::InvalidWeatherTuning
            );
        }
        for probability in [0.0, 1.0] {
            let mut weather = good;
            weather.event_day_chance[3] = probability;
            assert!(compile_tuned(tuning_where(|t| t.weather = Some(weather))).is_ok());
        }
        assert!(compile_tuned(tuning_where(|t| t.weather = None)).is_ok());
    }

    /// [SEA-year]: `first_season` names a season, 0 (Spring) to 3 (Winter).
    /// 4 is refused and 3 accepted, separating `> 3` from `>= 3`.
    #[test]
    fn rejects_a_first_season_past_winter() {
        assert_eq!(
            compile_tuned(tuning_where(|t| t.first_season = 4)).unwrap_err(),
            ContentError::FirstSeasonOutOfRange { value: 4 }
        );
        let compiled = compile_tuned(tuning_where(|t| t.first_season = 3)).expect("Winter");
        assert_eq!(compiled.tuning.first_season, 3);
    }

    /// [SEA-yard]: each season's yard look is held to a lot look's ranges,
    /// row by row, and the error names the season and the field by their
    /// keys in `tuning.toml`. The edges of each range are legal, and a value
    /// just past one is refused.
    #[test]
    fn rejects_a_season_yard_look_outside_a_look_range() {
        for (row, column, value, season, field) in [
            (0, 0, 180.5, "spring", "hue"),
            (1, 0, -180.5, "summer", "hue"),
            (2, 1, -0.01, "autumn", "strength"),
            (3, 1, 2.01, "winter", "strength"),
            (3, 2, 0.26, "winter", "lightness"),
            (1, 2, -0.26, "summer", "lightness"),
            (2, 0, f32::NAN, "autumn", "hue"),
        ] {
            let compiled =
                compile_tuned(tuning_where(|t| t.season_yard_looks[row][column] = value));
            assert_eq!(
                compiled.unwrap_err(),
                ContentError::SeasonLookOutOfRange { season, field },
                "row {row}, column {column}"
            );
        }
        let edges = [
            [180.0, 0.0, 0.25],
            [-180.0, 2.0, -0.25],
            [0.0, 1.0, 0.0],
            [12.0, 0.3, 0.14],
        ];
        let compiled =
            compile_tuned(tuning_where(|t| t.season_yard_looks = edges)).expect("edges are legal");
        assert_eq!(compiled.tuning.season_yard_looks, edges);
    }

    // ---- The circadian curve -------------------------------------------
    //
    // Four rules, each pinned at its BOUNDARY rather than with one obviously
    // bad value. The mutation sweep is why: it rewrites `<` to `<=`, `>=` to
    // `<`, and deletes `!`, and a test that only checks a wildly invalid
    // curve passes under every one of those. The first version of this
    // validation shipped with no tests at all and the sweep found ten
    // survivors across these four lines in one shard.

    /// **The two halves of the rhythm have to add up.**
    ///
    /// The ramp multiplies the curve, so a deep enough trough survives
    /// any finite bonus and the promise that an exhausted sim eventually
    /// sleeps quietly stops holding. This is the rule that makes that a
    /// build error rather than a household nobody can explain.
    #[test]
    fn rejects_a_trough_no_amount_of_exhaustion_can_beat() {
        // 0.2 x 2.5 is 0.5: still below neutral, so a sim at the worst
        // hour is talked out of bed however long it has been awake.
        let err = compile_tuned(tuning_where(|t| {
            t.day_ticks = 1440;
            let mut table = circadian(vec![(0, 1.4), (420, 0.2), (1320, 1.3)]);
            table.exhaustion_bonus = 2.5;
            t.circadian = Some(table);
        }))
        .unwrap_err();
        assert!(
            matches!(err, ContentError::ExhaustionCannotBeatTheTrough { .. }),
            "got {err:?}"
        );

        // Exactly 1.0 is the boundary and it is LEGAL: neutral is enough
        // to stop the curve vetoing, which is all the rule promises.
        assert!(
            compile_tuned(tuning_where(|t| {
                t.day_ticks = 1440;
                let mut table = circadian(vec![(0, 1.4), (420, 0.4), (1320, 1.3)]);
                table.exhaustion_bonus = 2.5;
                t.circadian = Some(table);
            }))
            .is_ok(),
            "0.4 x 2.5 is exactly 1.0, which is the edge rather than past it"
        );
    }

    #[test]
    fn rejects_an_exhaustion_ramp_that_cannot_ramp() {
        for (bad, matches_zero) in [(0u32, true), (1, false)] {
            let result = compile_tuned(tuning_where(|t| {
                t.day_ticks = 1440;
                let mut table = circadian(vec![(0, 1.4), (700, 1.2)]);
                table.exhaustion_ramp_ticks = bad;
                t.circadian = Some(table);
            }));
            if matches_zero {
                assert_eq!(result.unwrap_err(), ContentError::ZeroExhaustionRamp);
            } else {
                // One tick is a legal ramp, just an abrupt one. The rule
                // is about dividing by zero, not about taste.
                assert!(result.is_ok(), "a one-tick ramp is steep, not invalid");
            }
        }
    }

    #[test]
    fn rejects_exhaustion_knobs_outside_their_ranges() {
        for bad in [-0.001_f32, 100.001, f32::NAN] {
            let err = compile_tuned(tuning_where(|t| {
                t.day_ticks = 1440;
                let mut table = circadian(vec![(0, 1.4), (700, 1.2)]);
                table.exhaustion_energy = bad;
                t.circadian = Some(table);
            }))
            .unwrap_err();
            assert!(
                matches!(
                    err,
                    ContentError::ExhaustionEnergyOutOfRange { .. }
                        | ContentError::NonFiniteValue { .. }
                ),
                "energy {bad} must be rejected, got {err:?}"
            );
        }
        // Below 1 the mechanic inverts: exhaustion would make a bed LESS
        // attractive the longer a sim went without one.
        let err = compile_tuned(tuning_where(|t| {
            t.day_ticks = 1440;
            let mut table = circadian(vec![(0, 1.4), (700, 1.2)]);
            table.exhaustion_bonus = 0.999;
            t.circadian = Some(table);
        }))
        .unwrap_err();
        assert!(
            matches!(err, ContentError::ExhaustionBonusBelowOne { .. }),
            "got {err:?}"
        );
        // Exactly 1 is the legal way to disable the ramp.
        assert!(
            compile_tuned(tuning_where(|t| {
                t.day_ticks = 1440;
                let mut table = circadian(vec![(0, 1.4), (700, 1.2)]);
                table.exhaustion_bonus = 1.0;
                t.circadian = Some(table);
            }))
            .is_ok(),
            "exactly 1 disables the ramp rather than being invalid"
        );
    }

    /// **The sleep knobs, at their boundaries.** Same shape as the
    /// `at_work_decay_scale` rules above, because they are the same rule
    /// one need-state along.
    #[test]
    fn rejects_an_asleep_decay_scale_outside_its_range() {
        for bad in [-0.001_f32, 1.001, f32::NAN, f32::INFINITY] {
            let err = compile_tuned(tuning_where(|t| t.asleep_decay_scale = bad)).unwrap_err();
            assert!(
                matches!(
                    err,
                    ContentError::AsleepDecayScaleOutOfRange { .. }
                        | ContentError::NonFiniteValue { .. }
                ),
                "{bad} must be rejected, got {err:?}"
            );
        }
        // Both ends are LEGAL, and each one means something: 0 is a bed
        // that suspends decay entirely and 1 is the behaviour before this
        // existed, which is how the knob's effect gets measured again.
        for good in [0.0_f32, 1.0] {
            assert!(
                compile_tuned(tuning_where(|t| t.asleep_decay_scale = good)).is_ok(),
                "{good} is the legal edge of the range, not outside it"
            );
        }
    }

    #[test]
    fn rejects_a_blank_sleep_tag() {
        // An empty tag matches no interaction, so the drive, the decay
        // scale and the Zzz bubble would all quietly do nothing - the
        // silent-nothing case [D9] exists to convert into a build error.
        for blank in ["", " ", "\t", "  \n "] {
            assert_eq!(
                compile_tuned(tuning_where(|t| t.sleep_tag = blank.to_string())).unwrap_err(),
                ContentError::EmptySleepTag,
                "{blank:?} is blank and must be rejected"
            );
        }
        assert!(
            compile_tuned(tuning_where(|t| t.sleep_tag = "x".to_string())).is_ok(),
            "one non-space character is a tag"
        );
    }

    fn circadian(points: Vec<(u32, f32)>) -> CircadianFile {
        CircadianFile {
            sleep_drive: points,
            // Valid and distinct, so a rule about the CURVE cannot pass
            // or fail for a reason belonging to the ramp beside it.
            exhaustion_energy: 12.0,
            exhaustion_ramp_ticks: 240,
            exhaustion_bonus: 2.5,
        }
    }

    /// Two points is the smallest real curve; one is a constant wearing a
    /// curve's clothes, and the interpolation has nothing to interpolate.
    #[test]
    fn rejects_a_circadian_curve_with_fewer_than_two_points() {
        for points in [vec![], vec![(0, 1.0)]] {
            let count = points.len();
            assert_eq!(
                compile_tuned(tuning_where(|t| t.circadian = Some(circadian(points)))).unwrap_err(),
                ContentError::CircadianTooFewPoints { points: count }
            );
        }
        assert!(
            compile_tuned(tuning_where(
                |t| t.circadian = Some(circadian(vec![(0, 1.0), (1, 1.0)]))
            ))
            .is_ok(),
            "two points is the smallest legal curve"
        );
    }

    /// Every point must fall INSIDE the day, because the curve wraps: a
    /// point at `day_ticks` is the same instant as one at 0 and the
    /// wrapping segment's length would come out negative.
    #[test]
    fn rejects_a_circadian_point_outside_the_day() {
        // `day_ticks` itself is already outside - the last legal tick is
        // one below it. That boundary is what separates `>=` from `>`.
        assert_eq!(
            compile_tuned(tuning_where(|t| {
                t.day_ticks = 100;
                t.circadian = Some(circadian(vec![(0, 1.0), (100, 1.0)]));
            }))
            .unwrap_err(),
            ContentError::CircadianPointPastTheDay {
                tick: 100,
                day_ticks: 100
            }
        );
        assert!(
            compile_tuned(tuning_where(|t| {
                t.day_ticks = 100;
                t.circadian = Some(circadian(vec![(0, 1.0), (99, 1.0)]));
            }))
            .is_ok(),
            "one below the day is the last legal tick"
        );
    }

    /// Zero is legal and means "never chooses sleep unprompted", which is
    /// the same thing an authored fear means elsewhere. Below zero has no
    /// meaning, and a non-finite multiplier poisons every score it
    /// touches without erroring anywhere.
    #[test]
    fn rejects_a_negative_or_non_finite_sleep_multiplier() {
        // A zero point USED to be legal here, as the authored "never on
        // its own". It is not any more, and the reason is a real
        // interaction rather than a tightened rule: exhaustion multiplies
        // the curve, so a zero survives any bonus and the promise that a
        // tired sim eventually sleeps stops holding. Zero and "eventually
        // always" cannot both be true, and the trough rule is where that
        // is now said - see `rejects_a_trough_no_amount_of_exhaustion_can_beat`.
        //
        // A small POSITIVE trough is still legal and is what "barely ever
        // on its own" is written as now.
        assert!(
            compile_tuned(tuning_where(
                |t| t.circadian = Some(circadian(vec![(0, 0.4), (1, 1.0)]))
            ))
            .is_ok(),
            "a small positive trough is the authored 'barely ever'"
        );
        for bad in [-0.001_f32, f32::NAN, f32::INFINITY] {
            let err = compile_tuned(tuning_where(|t| {
                t.circadian = Some(circadian(vec![(0, bad), (1, 1.0)]))
            }))
            .unwrap_err();
            assert!(
                matches!(
                    err,
                    ContentError::CircadianNegativeMultiplier { tick: 0, .. }
                ),
                "{bad} must be rejected, got {err:?}"
            );
        }

        // **Exactly zero is rejected, but by the OTHER rule**, and which
        // one answers matters because it is the whole explanation the
        // author gets. Zero is not negative, so calling it
        // `CircadianNegativeMultiplier` would be a lie that sends someone
        // hunting for a minus sign; the trough rule says the true thing,
        // which is that no finite bonus multiplies zero up to neutral.
        //
        // Nothing else pins this. `is_err` holds under either rule, so the
        // sweep rewrote the `< 0.0` above to `<= 0.0` and every test still
        // passed while the message got worse.
        let zero = compile_tuned(tuning_where(|t| {
            t.circadian = Some(circadian(vec![(0, 0.0), (1, 1.0)]))
        }))
        .unwrap_err();
        assert!(
            matches!(zero, ContentError::ExhaustionCannotBeatTheTrough { .. }),
            "zero belongs to the trough rule, not the sign rule, got {zero:?}"
        );
    }

    /// Strictly ascending, so equal ticks are rejected too: two points on
    /// the same tick make a zero-length segment, and the interpolation
    /// divides by it.
    #[test]
    fn rejects_circadian_points_that_do_not_strictly_ascend() {
        assert_eq!(
            compile_tuned(tuning_where(
                |t| t.circadian = Some(circadian(vec![(10, 1.0), (5, 1.0)]))
            ))
            .unwrap_err(),
            ContentError::CircadianPointsOutOfOrder { tick: 5 },
            "descending is rejected"
        );
        assert_eq!(
            compile_tuned(tuning_where(
                |t| t.circadian = Some(circadian(vec![(10, 1.0), (10, 1.0)]))
            ))
            .unwrap_err(),
            ContentError::CircadianPointsOutOfOrder { tick: 10 },
            "EQUAL is rejected too - this is what separates >= from >"
        );
        assert!(
            compile_tuned(tuning_where(
                |t| t.circadian = Some(circadian(vec![(10, 1.0), (11, 1.0)]))
            ))
            .is_ok(),
            "one tick apart is enough to ascend"
        );
    }

    /// The absence of a table is not an error, and is what every pack had
    /// before the rhythm existed.
    #[test]
    fn a_pack_without_a_circadian_table_compiles_and_carries_none() {
        let pack = compile_tuned(tuning_where(|t| t.circadian = None)).expect("valid");
        assert!(pack.circadian.is_none());
    }

    /// A valid table survives compilation intact, tag and all - otherwise
    /// the rules above could all pass while the curve never reached the
    /// simulation.
    #[test]
    fn a_valid_circadian_table_reaches_the_pack() {
        // `day_ticks` set explicitly rather than assumed: the shared
        // fixture's day is 19 ticks, not the shipped 1440, and a curve
        // authored against the wrong one is rejected - correctly, which
        // is how the first draft of this test found out.
        let pack = compile_tuned(tuning_where(|t| {
            t.day_ticks = 1440;
            t.circadian = Some(circadian(vec![(0, 1.5), (700, 0.45)]));
        }))
        .expect("valid");
        let circadian = pack.circadian.expect("the table must survive compilation");
        assert_eq!(circadian.sleep_drive, vec![(0, 1.5), (700, 0.45)]);
        // The tag rides on the pack rather than on the table, so it is
        // there whether or not a rhythm was authored.
        assert_eq!(pack.sleep_tag, "sleep");
    }

    fn a_trait(id: &str) -> TraitDef {
        TraitDef {
            id: id.to_string(),
            starting_satisfaction_offset: 0.0,
            label: format!("The {id} one"),
            // "Likes", the verb 1.25 earns between the fixture's lines.
            description: format!("Likes the {id} snack."),
            kind: "disposition".to_string(),
            tag: "snacking".to_string(),
            score_multiplier: Some(1.25),
            start_level: None,
            fail_delta_scale: None,
            accrual_scale: None,
            manage_per_completion: None,
            start_severity: None,
        }
    }

    /// Starting offsets are finite and remain strictly below ten points.
    #[test]
    fn starting_satisfaction_offset_is_optional_finite_and_bounded() {
        for offset in [-9.0, 0.0, 9.0] {
            let mut definition = a_trait("initial");
            definition.starting_satisfaction_offset = offset;
            let pack = compile_people_with_traits(vec![], vec![], vec![definition]).unwrap();
            assert_eq!(pack.traits[0].starting_satisfaction_offset, offset);
        }
    }

    #[test]
    fn starting_satisfaction_offset_rejects_out_of_range_values() {
        for offset in [-9.01, 9.01] {
            let mut definition = a_trait("initial");
            definition.starting_satisfaction_offset = offset;
            assert!(compile_people_with_traits(vec![], vec![], vec![definition]).is_err());
        }
    }

    #[test]
    fn starting_satisfaction_offset_rejects_nonfinite_values() {
        for offset in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut definition = a_trait("initial");
            definition.starting_satisfaction_offset = offset;
            assert!(compile_people_with_traits(vec![], vec![], vec![definition]).is_err());
        }
    }

    /// A disposition's one range rule, pinned from BOTH sides of its
    /// boundary: negative is rejected (a benefit turned cost behind
    /// nobody's decision) and ZERO is accepted, because zero IS the
    /// authored fear ([S4]). -0.5 separates `<` from `==`; 0.0 accepted
    /// separates `<` from `<=`.
    #[test]
    fn rejects_a_negative_disposition_and_accepts_the_fear() {
        for bad in [-0.5, -f32::MIN_POSITIVE] {
            let mut t = a_trait("wary");
            t.score_multiplier = Some(bad);
            assert_eq!(
                compile_people_with_traits(vec![], vec![], vec![t]).unwrap_err(),
                ContentError::TraitFieldOutOfRange {
                    id: "wary".to_string(),
                    field: "score_multiplier".to_string(),
                    value: bad,
                },
                "a negative disposition turns benefits into costs"
            );
        }
        let mut fear = a_trait("terrified");
        fear.score_multiplier = Some(0.0);
        fear.description = "Hates snacks.".to_string();
        let pack = compile_people_with_traits(vec![], vec![], vec![fear])
            .expect("zero IS the fear and must compile");
        assert_eq!(
            pack.traits[0].kind,
            crate::pack::CompiledTraitKind::Disposition {
                score_multiplier: 0.0
            }
        );
    }

    /// [TL-affinity]: each band's own edge earns its verb, one step inside
    /// the next band earns the next, and a description opening with any
    /// other verb is refused by name. The fixture's lines are 1.46875 and
    /// 0.28125, so every multiplier here sits on or beside a line.
    #[test]
    fn a_disposition_opens_with_the_verb_its_multiplier_earns() {
        const VERBS: [&str; 4] = ["Loves", "Likes", "Dislikes", "Hates"];
        for (multiplier, earned) in [
            (1.5, "Loves"),
            (1.46875, "Loves"),
            (1.4375, "Likes"),
            (1.03125, "Likes"),
            (0.96875, "Dislikes"),
            (0.3125, "Dislikes"),
            (0.28125, "Hates"),
            (0.0, "Hates"),
        ] {
            for verb in VERBS {
                let mut worn = a_trait("keen");
                worn.score_multiplier = Some(multiplier);
                worn.description = format!("{verb} snacks.");
                let compiled = compile_people_with_traits(vec![], vec![], vec![worn]);
                if verb == earned {
                    compiled.unwrap_or_else(|e| panic!("{multiplier} {verb}: {e}"));
                } else {
                    assert_eq!(
                        compiled.unwrap_err(),
                        ContentError::TraitVerbDisagrees {
                            id: "keen".to_string(),
                            verb: earned,
                            multiplier,
                        },
                        "{multiplier} {verb}"
                    );
                }
            }
        }
        // The verb is a word of its own, not a prefix of one.
        let mut run_on = a_trait("keen");
        run_on.description = "Likesnacks.".to_string();
        assert!(matches!(
            compile_people_with_traits(vec![], vec![], vec![run_on]).unwrap_err(),
            ContentError::TraitVerbDisagrees { verb: "Likes", .. }
        ));
    }

    /// [TL-affinity]: a disposition of exactly 1 changes no choice, and is
    /// refused rather than given a verb that would say it does.
    #[test]
    fn a_disposition_that_changes_nothing_is_refused() {
        let mut idle = a_trait("idle");
        idle.score_multiplier = Some(1.0);
        assert_eq!(
            compile_people_with_traits(vec![], vec![], vec![idle]).unwrap_err(),
            ContentError::DispositionChangesNothing {
                id: "idle".to_string()
            }
        );
    }

    /// [TL-affinity]: love above 1 and hate in `[0, 1)`, each pinned from
    /// both sides of its edge, and neither may be a non-number.
    #[test]
    fn validates_the_affinity_lines() {
        let compile_banded = |loves: f32, hates: f32| {
            compile_tuned(tuning_where(|t| {
                t.affinity_loves_from = loves;
                t.affinity_hates_to = hates;
            }))
        };
        assert_eq!(
            compile_banded(1.0, 0.5).unwrap_err(),
            ContentError::AffinityBandOutOfRange {
                field: "affinity_loves_from",
                value: 1.0
            }
        );
        compile_banded(1.03125, 0.5).expect("love just above 1 compiles");
        for hates in [1.0, -0.03125] {
            assert_eq!(
                compile_banded(1.5, hates).unwrap_err(),
                ContentError::AffinityBandOutOfRange {
                    field: "affinity_hates_to",
                    value: hates
                }
            );
        }
        compile_banded(1.5, 0.0).expect("hate at zero compiles");
        compile_banded(1.5, 0.96875).expect("hate just below 1 compiles");
        // Each message names only its own line's rule.
        let message =
            |loves: f32, hates: f32| compile_banded(loves, hates).unwrap_err().to_string();
        assert!(message(1.0, 0.5).contains("affinity_loves_from is 1; it must be above 1,"));
        assert!(message(1.5, 1.0).contains("affinity_hates_to is 1; it must be in [0, 1),"));
        assert!(!message(1.5, 1.0).contains("above 1"));
        assert!(matches!(
            compile_banded(f32::NAN, 0.5).unwrap_err(),
            ContentError::NonFiniteValue { .. }
        ));
        assert!(matches!(
            compile_banded(1.5, f32::NAN).unwrap_err(),
            ContentError::NonFiniteValue { .. }
        ));
    }

    /// The two strings the Traits panel prints are both required, and each
    /// has its own error so the author is sent to the right line. One blank
    /// at a time: with both blank a test could not tell which check fired.
    #[test]
    fn rejects_a_trait_with_a_blank_label_or_a_blank_description() {
        let mut unlabelled = a_trait("mute");
        unlabelled.label = "  ".to_string();
        assert_eq!(
            compile_people_with_traits(vec![], vec![], vec![unlabelled]).unwrap_err(),
            ContentError::EmptyTraitLabel {
                id: "mute".to_string()
            }
        );

        let mut undescribed = a_trait("vague");
        undescribed.description = " \t".to_string();
        assert_eq!(
            compile_people_with_traits(vec![], vec![], vec![undescribed]).unwrap_err(),
            ContentError::EmptyTraitDescription {
                id: "vague".to_string()
            }
        );

        let described = compile_people_with_traits(vec![], vec![], vec![a_trait("plain")])
            .expect("a label and a description compile");
        assert_eq!(described.traits[0].label, "The plain one");
        assert_eq!(described.traits[0].description, "Likes the plain snack.");
    }

    /// [SK-model]: a skill keys on a tag some activity carries, once per id,
    /// with a ladder of at least one level and a practice step that moves it.
    #[test]
    fn skills_reject_unknown_tags_duplicates_and_bad_numbers() {
        let known: BTreeSet<String> = ["cooking".to_string()].into_iter().collect();
        let good = |id: &str| SkillDef {
            id: id.into(),
            label: "Cooking".into(),
            description: "Turns food into dinner.".into(),
            tag: "cooking".into(),
            levels: 10,
            practice_per_attempt: 0.015,
        };
        assert!(compile_skills(
            SkillsFile {
                skill: vec![good("cooking")]
            },
            &known
        )
        .is_ok());
        let bad_tag = SkillDef {
            tag: "knitting".into(),
            ..good("knitting")
        };
        assert!(matches!(
            compile_skills(
                SkillsFile {
                    skill: vec![bad_tag]
                },
                &known
            ),
            Err(ContentError::SkillAboutNothing { .. })
        ));
        assert!(matches!(
            compile_skills(
                SkillsFile {
                    skill: vec![good("cooking"), good("cooking")]
                },
                &known
            ),
            Err(ContentError::DuplicateSkill(_))
        ));
        for (levels, practice, field) in [
            (0u8, 0.015f32, "levels"),
            (101, 0.015, "levels"),
            (10, 0.0, "practice_per_attempt"),
            (10, -0.1, "practice_per_attempt"),
            (10, f32::NAN, "practice_per_attempt"),
            (10, 1.5, "practice_per_attempt"),
            (10, f32::INFINITY, "practice_per_attempt"),
        ] {
            let bad = SkillDef {
                levels,
                practice_per_attempt: practice,
                ..good("cooking")
            };
            assert_eq!(
                compile_skills(SkillsFile { skill: vec![bad] }, &known).unwrap_err(),
                ContentError::SkillFieldOutOfRange {
                    id: "cooking".into(),
                    field,
                },
                "levels {levels} practice {practice}"
            );
        }
        // The boundaries on the accepted side: one rung, a hundred rungs,
        // and a single attempt worth a whole unit of practice.
        for (levels, practice) in [(1u8, 0.015f32), (100, 0.015), (10, 1.0)] {
            let edge = SkillDef {
                levels,
                practice_per_attempt: practice,
                ..good("cooking")
            };
            assert!(
                compile_skills(SkillsFile { skill: vec![edge] }, &known).is_ok(),
                "levels {levels} practice {practice} is in range"
            );
        }
        let unlabelled = SkillDef {
            label: " \t".into(),
            ..good("cooking")
        };
        assert_eq!(
            compile_skills(
                SkillsFile {
                    skill: vec![unlabelled]
                },
                &known
            )
            .unwrap_err(),
            ContentError::EmptySkillText {
                id: "cooking".into(),
                field: "label",
            }
        );
        let undescribed = SkillDef {
            description: String::new(),
            ..good("cooking")
        };
        assert_eq!(
            compile_skills(
                SkillsFile {
                    skill: vec![undescribed]
                },
                &known
            )
            .unwrap_err(),
            ContentError::EmptySkillText {
                id: "cooking".into(),
                field: "description",
            }
        );
    }

    /// [SK-capability]: the fumble roll reads the one skill with the
    /// trait's tag, so two skills on one tag would leave the second learnt
    /// and never read. Two skills on different tags stay legal.
    #[test]
    fn skills_reject_two_skills_on_one_tag() {
        let known: BTreeSet<String> = ["cooking".to_string(), "baking".to_string()]
            .into_iter()
            .collect();
        let skill = |id: &str, tag: &str| SkillDef {
            id: id.into(),
            label: "Cooking".into(),
            description: "Turns food into dinner.".into(),
            tag: tag.into(),
            levels: 10,
            practice_per_attempt: 0.015,
        };
        assert_eq!(
            compile_skills(
                SkillsFile {
                    skill: vec![skill("cooking", "cooking"), skill("chef", "cooking")]
                },
                &known
            )
            .unwrap_err(),
            ContentError::SkillTagShared {
                first: "cooking".into(),
                second: "chef".into(),
                tag: "cooking".into(),
            }
        );
        assert!(compile_skills(
            SkillsFile {
                skill: vec![skill("cooking", "cooking"), skill("baking", "baking")]
            },
            &known
        )
        .is_ok());
    }

    /// [SK-model]: the top of every ladder has to be a finite amount of
    /// practice, summed the way the simulation sums it.
    #[test]
    fn skill_ladders_must_stay_finite() {
        let skill = |levels: u8| CompiledSkill {
            id: "climbing".into(),
            label: "Climbing".into(),
            description: "Going up.".into(),
            tag: "climbing".into(),
            levels,
            practice_per_attempt: 0.015,
        };
        // 0.1 * 3^99 is far beyond f32::MAX.
        assert_eq!(
            check_skill_ladders(&[skill(10), skill(100)], 0.1, 3.0).unwrap_err(),
            ContentError::SkillLadderOverflows {
                id: "climbing".into()
            }
        );
        assert!(check_skill_ladders(&[skill(10)], 0.1, 3.0).is_ok());
        // The shipped ladder at the most rungs a skill may have.
        assert!(check_skill_ladders(&[skill(100)], 0.1, 1.25).is_ok());
        // The rungs are summed, so a ladder whose top rung alone is finite
        // can still overflow: 3e38 + 3e38 * 1.0 is infinite.
        assert!(check_skill_ladders(&[skill(1)], 3.0e38, 1.0).is_ok());
        assert!(check_skill_ladders(&[skill(2)], 3.0e38, 1.0).is_err());

        // And `compile` runs the check against the pack's tuning.
        let with_skill = |levels: u8, growth: f32| {
            let mut snack_object = snack();
            snack_object.tags = vec!["snacking".into()];
            compile(
                full_needs(),
                one_object(snack_object),
                bare_lot(),
                test_atlas(),
                tuning_where(|t| t.skill_level_growth = growth),
                PersonalitiesFile { archetype: vec![] },
                HouseholdFile { sim: vec![] },
                SocialFile {
                    interaction: vec![],
                },
                TraitsFile { trait_def: vec![] },
                CareersFile { career: vec![] },
                ChainsFile { chain: vec![] },
                VoiceFile { clip: vec![] },
                vec![],
                SkillsFile {
                    skill: vec![SkillDef {
                        id: "snacking".into(),
                        label: "Snacking".into(),
                        description: "Eating between meals.".into(),
                        tag: "snacking".into(),
                        levels,
                        practice_per_attempt: 0.015,
                    }],
                },
            )
        };
        assert_eq!(
            with_skill(100, 3.0).unwrap_err(),
            ContentError::SkillLadderOverflows {
                id: "snacking".into()
            }
        );
        assert_eq!(with_skill(10, 3.0).expect("finite").skills.len(), 1);
    }

    // ---- Affinity kinds - [OA-kinds] ------------------------------------

    /// An unplaced object for the affinity tests, drawn with art
    /// `test_atlas` holds.
    fn affinity_object(id: &str, interaction: Vec<InteractionDef>) -> ObjectDef {
        ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            seat_comfort_per_tick: 0.,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: Vec::new(),
            metadata: None,
            seat: Vec::new(),
            sleep_place: Vec::new(),
            roles: vec![],
            action_socket: vec![],
            id: id.into(),
            name: id.to_uppercase(),
            presentation: None,
            sprite: "couch_art".into(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint::SINGLE,
            interaction,
            price: None,
        }
    }

    /// A sofa, a potted plant with no interaction, a television whose one
    /// interaction carries the `broadcast` tag, and a radio, at indices 0 to
    /// 3. The tag is not an object id, so a trait tag that compiles was
    /// checked against activity tags, not object ids. Only the `noise` kind
    /// below lists the sofa; in every other kind no first object sits at
    /// index 0 and none sits at the kind's own index.
    fn affinity_objects(kinds: Vec<AffinityKindDef>) -> ObjectsFile {
        let mut watch = snack();
        watch.id = "watch".into();
        watch.tags = vec!["broadcast".into()];
        ObjectsFile {
            category: Vec::new(),
            object_type: Vec::new(),
            action_template: Vec::new(),
            model: Vec::new(),
            colourway: Vec::new(),
            affinity: kinds,
            object: vec![
                affinity_object("sofa", vec![snack()]),
                affinity_object("potted_plant", vec![]),
                affinity_object("television", vec![watch]),
                affinity_object("radio", vec![snack()]),
            ],
        }
    }

    fn affinity_kind(id: &str, reach: &str, objects: &[&str]) -> AffinityKindDef {
        AffinityKindDef {
            id: id.into(),
            label: id.replace('_', " "),
            reach: reach.into(),
            objects: objects.iter().map(|object| (*object).into()).collect(),
            trait_tag: None,
        }
    }

    fn compile_affinity_kinds(kinds: Vec<AffinityKindDef>) -> Result<ContentPack, ContentError> {
        compile_objects(full_needs(), affinity_objects(kinds))
    }

    /// [OA-kinds]: kinds keep file order, each object id resolves to its
    /// index in the compiled objects, and the reach and trait tag reach the
    /// pack. A kind's indices are ascending whatever order the author wrote.
    #[test]
    fn compiles_affinity_kinds_in_file_order_with_object_indices() {
        let television = AffinityKindDef {
            trait_tag: Some("broadcast".into()),
            ..affinity_kind("television", "use", &["television"])
        };
        let pack = compile_affinity_kinds(vec![
            affinity_kind("plants", "presence", &["potted_plant"]),
            television,
        ])
        .expect("two valid kinds");
        assert_eq!(
            pack.affinities,
            vec![
                CompiledAffinityKind {
                    id: "plants".into(),
                    label: "plants".into(),
                    reach: AffinityReach::Presence,
                    objects: vec![1],
                    trait_tag: None,
                },
                CompiledAffinityKind {
                    id: "television".into(),
                    label: "television".into(),
                    reach: AffinityReach::Use,
                    objects: vec![2],
                    trait_tag: Some("broadcast".into()),
                },
            ]
        );
        assert_eq!(pack.affinity_kind_of(2), Some(1), "the television");
        assert_eq!(pack.affinity_kind_of(1), Some(0), "the potted plant");
        assert_eq!(pack.affinity_kind_of(0), None, "the sofa");

        let pack = compile_affinity_kinds(vec![affinity_kind(
            "noise",
            "use",
            &["radio", "sofa", "television"],
        )])
        .expect("one valid kind");
        assert_eq!(pack.affinities[0].objects, vec![0, 2, 3]);
        assert_eq!(pack.affinities[0].label, "noise");

        let pack = compile_affinity_kinds(vec![]).expect("no kinds is legal");
        assert!(pack.affinities.is_empty());
    }

    /// [OA-kinds]: one case per refusal, each asserting the exact error and
    /// the kind it names.
    #[test]
    fn rejects_bad_affinity_kinds() {
        let refused = |kinds: Vec<AffinityKindDef>| compile_affinity_kinds(kinds).unwrap_err();
        let plants = || affinity_kind("plants", "presence", &["potted_plant"]);

        let duplicate = refused(vec![plants(), affinity_kind("plants", "use", &["radio"])]);
        assert_eq!(
            duplicate,
            ContentError::DuplicateAffinityKind("plants".into())
        );
        assert!(duplicate.to_string().contains("'plants'"), "{duplicate}");

        for (kind, field) in [
            (
                AffinityKindDef {
                    label: " \t".into(),
                    ..plants()
                },
                "label",
            ),
            (
                AffinityKindDef {
                    id: String::new(),
                    ..plants()
                },
                "id",
            ),
        ] {
            let id = kind.id.clone();
            assert_eq!(
                refused(vec![kind]),
                ContentError::EmptyAffinityText { id, field }
            );
        }

        let smell = refused(vec![affinity_kind("plants", "smell", &["potted_plant"])]);
        assert_eq!(
            smell,
            ContentError::UnknownAffinityReach {
                id: "plants".into(),
                reach: "smell".into(),
            }
        );
        assert!(smell.to_string().contains("'smell'"), "{smell}");

        assert_eq!(
            refused(vec![affinity_kind("plants", "presence", &["unicorn"])]),
            ContentError::AffinityObjectUnknown {
                id: "plants".into(),
                object: "unicorn".into(),
            }
        );

        let shared = refused(vec![
            plants(),
            affinity_kind("greenery", "presence", &["potted_plant"]),
        ]);
        assert_eq!(
            shared,
            ContentError::AffinityObjectShared {
                first: "plants".into(),
                second: "greenery".into(),
                object: "potted_plant".into(),
            }
        );
        let message = shared.to_string();
        assert!(
            message.contains("'plants'")
                && message.contains("'greenery'")
                && message.contains("'potted_plant'"),
            "{message}"
        );
        assert_eq!(
            refused(vec![affinity_kind(
                "plants",
                "presence",
                &["potted_plant", "potted_plant"],
            )]),
            ContentError::AffinityObjectShared {
                first: "plants".into(),
                second: "plants".into(),
                object: "potted_plant".into(),
            },
            "one kind listing an object twice"
        );

        assert_eq!(
            refused(vec![affinity_kind("plants", "presence", &[])]),
            ContentError::AffinityObjectEmpty {
                id: "plants".into()
            }
        );

        // The object with no interaction is reported even when it is not the
        // first the kind lists.
        for objects in [&["potted_plant"][..], &["radio", "potted_plant"][..]] {
            assert_eq!(
                refused(vec![affinity_kind("plants", "use", objects)]),
                ContentError::UseAffinityWithoutInteractions {
                    id: "plants".into(),
                    object: "potted_plant".into(),
                },
                "{objects:?}"
            );
        }

        let flying = refused(vec![AffinityKindDef {
            trait_tag: Some("flying".into()),
            ..affinity_kind("radio", "use", &["radio"])
        }]);
        assert_eq!(
            flying,
            ContentError::AffinityTraitTagAboutNothing {
                id: "radio".into(),
                tag: "flying".into(),
            }
        );
        assert!(flying.to_string().contains("'flying'"), "{flying}");

        // The shipped kind's tag, `television`, is here an object id and no
        // activity's tag, so it is refused; the activity tag compiles.
        let with_tag = |tag: &str| {
            compile_affinity_kinds(vec![AffinityKindDef {
                trait_tag: Some(tag.into()),
                ..affinity_kind("television", "use", &["television"])
            }])
        };
        assert_eq!(
            with_tag("television").unwrap_err(),
            ContentError::AffinityTraitTagAboutNothing {
                id: "television".into(),
                tag: "television".into(),
            },
            "an object id is not an activity tag"
        );
        let pack = with_tag("broadcast").expect("the television's activity tag");
        assert_eq!(pack.affinities[0].trait_tag.as_deref(), Some("broadcast"));
    }

    /// [OA-values], [OA-presence], [OA-use]: every affinity knob, and both
    /// trait bands ([TL-affinity]) the spawn draw reads, reaches its own
    /// compiled field. The fixture's twelve values are pairwise distinct, so a
    /// knob copied from a neighbour moves exactly one assertion.
    #[test]
    fn every_affinity_knob_is_copied_to_its_own_compiled_field() {
        type SetFile = fn(&mut TuningFile);
        type SetPack = fn(&mut Tuning);
        let setters: &[(SetFile, SetPack)] = &[
            (
                |t| t.affinity_from_trait = 0.5,
                |t| t.affinity_from_trait = 0.5,
            ),
            (
                |t| t.affinity_presence_threshold = 0.5,
                |t| t.affinity_presence_threshold = 0.5,
            ),
            (
                |t| t.affinity_presence_points = 0.5,
                |t| t.affinity_presence_points = 0.5,
            ),
            (
                |t| t.affinity_presence_extra_points = 0.5,
                |t| t.affinity_presence_extra_points = 0.5,
            ),
            (
                |t| t.affinity_presence_extra_cap = 2,
                |t| t.affinity_presence_extra_cap = 2,
            ),
            (
                |t| t.affinity_use_points = 0.5,
                |t| t.affinity_use_points = 0.5,
            ),
            (
                |t| t.affinity_use_feeling_per_hour = 0.5,
                |t| t.affinity_use_feeling_per_hour = 0.5,
            ),
            (
                |t| t.affinity_loves_from = 2.0,
                |t| t.affinity_loves_from = 2.0,
            ),
            (|t| t.affinity_hates_to = 0.5, |t| t.affinity_hates_to = 0.5),
            (
                |t| t.affinity_band_loves = 0.75,
                |t| t.affinity_band_loves = 0.75,
            ),
            (
                |t| t.affinity_band_likes = 0.25,
                |t| t.affinity_band_likes = 0.25,
            ),
            (
                |t| t.affinity_from_mild_trait = 0.125,
                |t| t.affinity_from_mild_trait = 0.125,
            ),
            (
                |t| t.affinity_presence_fade_points_per_hour = 0.375,
                |t| t.affinity_presence_fade_points_per_hour = 0.375,
            ),
        ];
        let baseline = compile_tuned(tuning_where(|_| {})).unwrap().tuning;
        for (set_file, set_pack) in setters {
            let actual = compile_tuned(tuning_where(set_file)).unwrap().tuning;
            let mut expected = baseline;
            set_pack(&mut expected);
            assert_eq!(actual, expected);
        }
    }

    /// [OA-values], [OA-presence], [OA-use]: each affinity knob's accepted
    /// range, with the value on each side of every boundary. A refusal names
    /// the knob whose rule broke, and the cap takes any count.
    #[test]
    fn rejects_affinity_tuning_out_of_range() {
        let refused = |tuning: TuningFile, key: &'static str| {
            let error = compile_tuned(tuning).unwrap_err();
            assert_eq!(
                error,
                ContentError::AffinityTuningOutOfRange { key },
                "{key}"
            );
            assert!(error.to_string().starts_with(key), "{error}");
        };
        type Set = fn(&mut TuningFile, f32);
        let setters: [(&'static str, Set); 10] = [
            ("affinity_from_trait", |t, v| t.affinity_from_trait = v),
            ("affinity_presence_threshold", |t, v| {
                t.affinity_presence_threshold = v
            }),
            ("affinity_presence_points", |t, v| {
                t.affinity_presence_points = v
            }),
            ("affinity_presence_extra_points", |t, v| {
                t.affinity_presence_extra_points = v
            }),
            ("affinity_use_points", |t, v| t.affinity_use_points = v),
            ("affinity_use_feeling_per_hour", |t, v| {
                t.affinity_use_feeling_per_hour = v
            }),
            ("affinity_band_loves", |t, v| t.affinity_band_loves = v),
            ("affinity_band_likes", |t, v| t.affinity_band_likes = v),
            ("affinity_from_mild_trait", |t, v| {
                t.affinity_from_mild_trait = v
            }),
            ("affinity_presence_fade_points_per_hour", |t, v| {
                t.affinity_presence_fade_points_per_hour = v
            }),
        ];
        for (key, set) in setters {
            for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0625] {
                refused(tuning_where(|t| set(t, value)), key);
            }
        }

        // A trait sets a value inside (0, 1].
        refused(
            tuning_where(|t| t.affinity_from_trait = 0.0),
            "affinity_from_trait",
        );
        refused(
            tuning_where(|t| t.affinity_from_trait = 1.5),
            "affinity_from_trait",
        );
        // The threshold is a magnitude in [0, 1).
        refused(
            tuning_where(|t| t.affinity_presence_threshold = 1.0),
            "affinity_presence_threshold",
        );
        refused(
            tuning_where(|t| t.affinity_presence_threshold = -0.1),
            "affinity_presence_threshold",
        );
        refused(
            tuning_where(|t| t.affinity_use_points = f32::NAN),
            "affinity_use_points",
        );
        // The word bands: 0 < likes < loves <= 1. The likes rule is checked
        // first, so a likes value that breaks both names itself.
        refused(
            tuning_where(|t| t.affinity_band_loves = 1.0625),
            "affinity_band_loves",
        );
        refused(
            tuning_where(|t| t.affinity_band_loves = 0.1875),
            "affinity_band_loves",
        );
        refused(
            tuning_where(|t| t.affinity_band_likes = 0.0),
            "affinity_band_likes",
        );
        // The mild value is above 0 and below the strong one.
        refused(
            tuning_where(|t| t.affinity_from_mild_trait = 0.0),
            "affinity_from_mild_trait",
        );
        refused(
            tuning_where(|t| t.affinity_from_mild_trait = 0.6875),
            "affinity_from_mild_trait",
        );
        // Issue 344: the fade rate divides, so zero is refused, and so is
        // the smallest positive number's negative; any positive rate is
        // accepted, because a fade never lasts past a week.
        refused(
            tuning_where(|t| t.affinity_presence_fade_points_per_hour = 0.0),
            "affinity_presence_fade_points_per_hour",
        );
        refused(
            tuning_where(|t| t.affinity_presence_fade_points_per_hour = -f32::MIN_POSITIVE),
            "affinity_presence_fade_points_per_hour",
        );

        // The other side of every boundary is accepted.
        for accepted in [
            tuning_where(|t| t.affinity_from_trait = 1.0),
            tuning_where(|t| {
                t.affinity_from_trait = 0.0625;
                t.affinity_from_mild_trait = 0.03125;
            }),
            tuning_where(|t| t.affinity_band_loves = 1.0),
            tuning_where(|t| t.affinity_band_loves = 0.203125),
            tuning_where(|t| t.affinity_band_likes = 0.0078125),
            tuning_where(|t| t.affinity_from_mild_trait = 0.671875),
            tuning_where(|t| t.affinity_presence_threshold = 0.0),
            tuning_where(|t| t.affinity_presence_threshold = 0.9375),
            tuning_where(|t| {
                t.affinity_presence_points = 0.0;
                t.affinity_presence_extra_points = 0.0;
                t.affinity_use_points = 0.0;
                t.affinity_use_feeling_per_hour = 0.0;
            }),
            tuning_where(|t| t.affinity_presence_extra_cap = 0),
            tuning_where(|t| t.affinity_presence_extra_cap = u32::MAX),
            tuning_where(|t| t.affinity_presence_fade_points_per_hour = f32::MIN_POSITIVE),
            tuning_where(|t| t.affinity_presence_fade_points_per_hour = f32::MAX),
        ] {
            compile_tuned(accepted).expect("inside every affinity range");
        }
    }

    /// One trait, worn once - the review finding: `Traits` keys state
    /// by index with a binary search, so a duplicate entry would sit
    /// stale behind every write. Two DIFFERENT traits stay legal, so
    /// the test separates "repeated id" from "more than one trait".
    #[test]
    fn rejects_a_sim_wearing_the_same_trait_twice() {
        let mut sim = member("Terri", "the_settled", 0.5, 2.25);
        sim.traits = vec!["first".to_string(), "first".to_string()];
        assert_eq!(
            compile_people_with_traits(
                vec![archetype("the_settled")],
                vec![sim],
                vec![a_trait("first"), a_trait("second")]
            )
            .unwrap_err(),
            ContentError::DuplicateWornTrait {
                sim: "Terri".into(),
                trait_id: "first".into()
            }
        );

        let mut sim = member("Terri", "the_settled", 0.5, 2.25);
        sim.traits = vec!["first".to_string(), "second".to_string()];
        assert!(
            compile_people_with_traits(
                vec![archetype("the_settled")],
                vec![sim],
                vec![a_trait("first"), a_trait("second")]
            )
            .is_ok(),
            "two different traits are an outfit, not a duplicate"
        );
    }

    /// A worn trait resolves BY ID to its index - and the fixture wears
    /// the SECOND declared trait, because a resolver that matched any
    /// non-equal id (the `==`-to-`!=` mutant) or always answered zero is
    /// only visible when the right answer is not the first entry.
    #[test]
    fn a_worn_trait_resolves_to_the_index_of_its_own_id() {
        let mut sim = member("Terri", "the_settled", 0.5, 2.25);
        sim.traits = vec!["second".to_string()];
        let pack = compile_people_with_traits(
            vec![archetype("the_settled")],
            vec![sim],
            vec![a_trait("first"), a_trait("second")],
        )
        .expect("valid");
        assert_eq!(
            pack.household[0].traits,
            vec![1],
            "wearing 'second' must resolve to index 1, not to whichever \
             entry a broken comparison matched first"
        );
    }

    /// The happy path, with every landing slot asserted. Sparse authored
    /// maps become dense arrays with 1.0 in every unnamed slot - not 0.0,
    /// which would freeze decay and nullify benefits silently - and the
    /// household member's absent needs start at NEED_MAX.
    #[test]
    fn compiles_an_archetype_and_a_household_member_into_their_slots() {
        let pack = compile_people(
            vec![archetype("the_settled")],
            vec![member("Terri", "the_settled", 0.5, 2.25)],
        )
        .expect("valid people");

        let personality = &pack.personalities[0];
        assert_eq!(personality.id, "the_settled");
        for id in NeedId::ALL {
            let expected_drain = if id == NeedId::Fun { 1.5 } else { 1.0 };
            let expected_satisfaction = if id == NeedId::Hunger { 0.75 } else { 1.0 };
            assert_eq!(
                personality.drain[id.index()],
                expected_drain,
                "drain for {}",
                id.as_str()
            );
            assert_eq!(
                personality.satisfaction[id.index()],
                expected_satisfaction,
                "satisfaction for {}",
                id.as_str()
            );
        }
        assert_eq!(
            personality.dispositions,
            vec![(ObjectDefId(0), 0, 1.25)],
            "the disposition must resolve both names to indices"
        );

        let sim = &pack.household[0];
        assert_eq!(sim.name, "Terri");
        assert_eq!(sim.personality, 0);
        assert_eq!((sim.x, sim.y), (0.5, 2.25), "coordinates kept verbatim");
        for id in NeedId::ALL {
            let expected = if id == NeedId::Hunger { 62.5 } else { NEED_MAX };
            assert_eq!(sim.needs[id.index()], expected, "{}", id.as_str());
        }
    }

    /// Dispositions are stored SORTED whatever order authoring used,
    /// because the component binary-searches them and their iteration
    /// order must be deterministic. Declared out of order with distinct
    /// weights, so a sort that dropped or duplicated an entry is visible
    /// in the values.
    #[test]
    fn dispositions_compile_sorted_by_key_not_by_declaration_order() {
        let mut hostile = archetype("the_settled");
        hostile.disposition = vec![
            DispositionDef {
                object: "couch".to_string(),
                interaction: "lounge".to_string(),
                weight: 1.75,
            },
            DispositionDef {
                object: "fridge".to_string(),
                interaction: "grab_snack".to_string(),
                weight: 0.25,
            },
        ];
        // A second object so there are two ObjectDefIds to sort between.
        let mut objects = one_object(snack());
        objects.object.push(ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: vec![],
            metadata: None,
            seat: vec![],
            sleep_place: Vec::new(),
            seat_comfort_per_tick: 0.,
            roles: vec![],
            action_socket: vec![],
            id: "couch".into(),
            name: "Couch".into(),
            presentation: None,
            sprite: "couch_art".into(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint::SINGLE,
            interaction: vec![InteractionDef {
                bill_uses: Vec::new(),
                media: None,
                recipe: None,
                book_reading: false,
                seat_use: Default::default(),
                completion_sound: None,
                tags: vec![],
                satisfaction: 0.0,
                visual: None,
                sound_action: None,
                shared_activity: None,
                activity: None,
                id: "lounge".into(),
                label: None,
                advertises: [("comfort".to_string(), 20.0)].into_iter().collect(),
                duration_ticks: 25,
                slots: 1,
            }],
            price: None,
        });
        let pack = compile(
            full_needs(),
            objects,
            lot_of(5, 3, &[], &[("fridge", 2.0, 1.0), ("couch", 4.0, 1.0)]),
            test_atlas(),
            full_tuning(),
            PersonalitiesFile {
                archetype: vec![hostile],
            },
            HouseholdFile { sim: vec![] },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile { chain: vec![] },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
        .expect("two dispositions on two objects are valid");

        // fridge is ObjectDefId 0 and couch is 1, so sorted order is the
        // reverse of the declaration order above.
        assert_eq!(
            pack.personalities[0].dispositions,
            vec![(ObjectDefId(0), 0, 0.25), (ObjectDefId(1), 0, 1.75)]
        );
    }

    #[test]
    fn rejects_a_blank_personality_description_and_keeps_a_real_one() {
        let mut blank = archetype("quiet");
        blank.description = " \t".to_string();
        assert_eq!(
            compile_people(vec![blank], vec![]).unwrap_err(),
            ContentError::EmptyPersonalityDescription {
                id: "quiet".to_string()
            }
        );
        let pack = compile_people(vec![archetype("quiet")], vec![]).expect("described");
        assert_eq!(pack.personalities[0].description, "The quiet sort.");
    }

    #[test]
    fn rejects_a_duplicate_archetype_id() {
        assert_eq!(
            compile_people(
                vec![archetype("the_settled"), archetype("the_settled")],
                vec![]
            )
            .unwrap_err(),
            ContentError::DuplicateArchetype {
                id: "the_settled".into()
            }
        );
    }

    /// Both maps, because they are validated by separate loops and the
    /// `map` field in the error is what tells the author which line to
    /// fix.
    #[test]
    fn rejects_an_unknown_need_in_either_personality_map() {
        let mut bad_drain = archetype("a");
        bad_drain.drain.insert("moxie".into(), 1.1);
        assert_eq!(
            compile_people(vec![bad_drain], vec![]).unwrap_err(),
            ContentError::UnknownPersonalityNeed {
                archetype: "a".into(),
                map: "drain",
                need: "moxie".into()
            }
        );

        let mut bad_satisfaction = archetype("a");
        bad_satisfaction.satisfaction.insert("moxie".into(), 1.1);
        assert_eq!(
            compile_people(vec![bad_satisfaction], vec![]).unwrap_err(),
            ContentError::UnknownPersonalityNeed {
                archetype: "a".into(),
                map: "satisfaction",
                need: "moxie".into()
            }
        );
    }

    /// **The floors DIFFER between the two maps, and the asymmetry is the
    /// rule.** A drain of 0 is a placid trait - the need never troubles
    /// this sim - and must compile. A satisfaction of 0 makes the need
    /// dynamically unsatisfiable for this one sim, which is [C2] with a
    /// face on it, and must not.
    #[test]
    fn a_zero_drain_is_a_trait_and_a_zero_satisfaction_is_a_trap() {
        let mut placid = archetype("a");
        placid.drain.insert("social".into(), 0.0);
        compile_people(vec![placid], vec![]).expect("a need that never drains is legal content");

        let mut trapped = archetype("a");
        trapped.satisfaction.insert("social".into(), 0.0);
        assert_eq!(
            compile_people(vec![trapped], vec![]).unwrap_err(),
            ContentError::NonPositiveSatisfaction {
                archetype: "a".into(),
                need: "social".into(),
                value: 0.0
            }
        );
        // And the smallest positive float is legal, pinning `<=` rather
        // than `<`.
        let mut barely = archetype("a");
        barely
            .satisfaction
            .insert("social".into(), f32::MIN_POSITIVE);
        compile_people(vec![barely], vec![]).expect("any positive satisfaction is legal");
    }

    /// A weight of 0 is the "fear of couches" the design brief asks for
    /// and must compile; a negative weight would flip a benefit's sign
    /// inside scoring and is rejected as the sign error it is.
    #[test]
    fn a_zero_disposition_is_a_fear_and_a_negative_one_is_rejected() {
        let mut fearful = archetype("a");
        fearful.disposition[0].weight = 0.0;
        compile_people(vec![fearful], vec![]).expect("a refusal is legal content");

        let mut backwards = archetype("a");
        backwards.disposition[0].weight = -0.5;
        assert!(matches!(
            compile_people(vec![backwards], vec![]).unwrap_err(),
            ContentError::NegativeValue { .. }
        ));
    }

    #[test]
    fn rejects_a_disposition_toward_missing_content() {
        let mut no_object = archetype("a");
        no_object.disposition[0].object = "hovercraft".into();
        assert_eq!(
            compile_people(vec![no_object], vec![]).unwrap_err(),
            ContentError::UnknownDispositionObject {
                archetype: "a".into(),
                object: "hovercraft".into()
            }
        );

        let mut no_interaction = archetype("a");
        no_interaction.disposition[0].interaction = "defrost".into();
        assert_eq!(
            compile_people(vec![no_interaction], vec![]).unwrap_err(),
            ContentError::UnknownDispositionInteraction {
                archetype: "a".into(),
                object: "fridge".into(),
                interaction: "defrost".into()
            }
        );
    }

    #[test]
    fn rejects_two_dispositions_for_one_interaction() {
        let mut doubled = archetype("a");
        // Different WEIGHT, same key: the ambiguity is which weight wins,
        // and a fixture with equal weights could not show it mattered.
        let first_weight = doubled.disposition[0].weight;
        doubled.disposition.push(DispositionDef {
            object: "fridge".to_string(),
            interaction: "grab_snack".to_string(),
            weight: 0.5,
        });
        assert_ne!(doubled.disposition[1].weight, first_weight);
        assert_eq!(
            compile_people(vec![doubled], vec![]).unwrap_err(),
            ContentError::DuplicateDisposition {
                archetype: "a".into(),
                object: "fridge".into(),
                interaction: "grab_snack".into()
            }
        );
    }

    #[test]
    fn rejects_a_household_member_with_a_missing_archetype_or_a_blank_name() {
        assert_eq!(
            compile_people(vec![], vec![member("Terri", "the_settled", 0.5, 2.0)]).unwrap_err(),
            ContentError::UnknownArchetype {
                sim: "Terri".into(),
                archetype: "the_settled".into()
            }
        );
        // Whitespace, not just empty: "   " renders exactly as blank in
        // the needs panel, and a trim is what the rule uses.
        assert_eq!(
            compile_people(
                vec![archetype("the_settled")],
                vec![member("   ", "the_settled", 0.5, 2.0)]
            )
            .unwrap_err(),
            ContentError::EmptySimName { index: 0 }
        );
    }

    /// The roadmap's "up to ~6" is an actual content contract: empty remains
    /// legal for fixtures, exactly six compile in declaration order, and the
    /// first value beyond the ceiling is rejected before any member-specific
    /// validation can obscure the useful error.
    #[test]
    fn household_capacity_accepts_six_and_rejects_seven() {
        let six: Vec<_> = (0..crate::schema::MAX_HOUSEHOLD_SIZE)
            .map(|index| member(&format!("Person {}", index + 1), "the_settled", 0.5, 2.0))
            .collect();
        let pack = compile_people(vec![archetype("the_settled")], six)
            .expect("six household members are legal");
        assert_eq!(
            pack.household
                .iter()
                .map(|member| member.name.as_str())
                .collect::<Vec<_>>(),
            ["Person 1", "Person 2", "Person 3", "Person 4", "Person 5", "Person 6",],
            "compilation preserves the roster's authored order"
        );

        let seven: Vec<_> = (0..=crate::schema::MAX_HOUSEHOLD_SIZE)
            .map(|index| member("", "missing", index as f32, f32::NAN))
            .collect();
        assert_eq!(
            compile_people(vec![], seven).unwrap_err(),
            ContentError::TooManyHouseholdMembers {
                count: 7,
                max: crate::schema::MAX_HOUSEHOLD_SIZE,
            },
            "capacity is checked before irrelevant per-member errors"
        );
    }

    /// The three geometric spawn rules, each against the mistake it
    /// exists for: off the lot, inside the fridge's footprint, on the
    /// wall tile - plus NaN, which must be rejected as non-finite BEFORE
    /// the bounds comparison every NaN would pass.
    #[test]
    fn rejects_a_spawn_off_the_lot_or_inside_something_solid() {
        let people = |x, y| {
            compile_people(
                vec![archetype("the_settled")],
                vec![member("Terri", "the_settled", x, y)],
            )
        };

        assert_eq!(
            people(4.0, 1.0).unwrap_err(),
            ContentError::SpawnOutOfBounds {
                sim: "Terri".into(),
                x: 4.0,
                y: 1.0,
                width: 4,
                height: 3
            }
        );
        // **The negative side, per axis, separately - three mutants lived
        // here.** The bounds check is four clauses joined by `||`, and the
        // positive-overflow case above exercises only the third: with
        // nothing spawning at a negative coordinate, `< 0.0` was free to
        // become `== 0.0` or `<= 0.0`, and the first `||` free to become
        // `&&`, all three surviving the whole workspace - found by the M2c
        // targeted sweep. One axis negative at a time, because the `&&`
        // mutant is only visible on an input where exactly one clause
        // fires; both-negative would satisfy either operator.
        //
        // A negative spawn that slipped past this check would not stay a
        // bounds problem: `sim.x as u32` saturates a negative to 0 in Rust,
        // so the sim would silently spawn on the west wall's column instead
        // of failing - an authoring typo turned into a wrong position with
        // no error anywhere.
        assert!(matches!(
            people(-0.5, 1.0).unwrap_err(),
            ContentError::SpawnOutOfBounds { .. }
        ));
        assert!(matches!(
            people(0.5, -0.5).unwrap_err(),
            ContentError::SpawnOutOfBounds { .. }
        ));
        // And exactly 0.0 is LEGAL - the north-west walkable corner is a
        // real spawn tile, and this is the input that pins `<` against
        // `<=`. (0.0, 2.0) rather than (0.0, 0.0) because row 0 of this
        // fixture holds the wall and the check being pinned is bounds,
        // not blockedness.
        people(0.0, 2.0).expect("the lot's west edge is a legal spawn column");
        assert_eq!(
            people(2.5, 1.5).unwrap_err(),
            ContentError::SpawnOnBlockedTile {
                sim: "Terri".into(),
                x: 2,
                y: 1
            },
            "the fridge's own tile; a sim born inside a footprint can never step out"
        );
        assert_eq!(
            people(1.0, 0.0).unwrap_err(),
            ContentError::SpawnOnBlockedTile {
                sim: "Terri".into(),
                x: 1,
                y: 0
            },
            "the wall tile"
        );
        assert!(matches!(
            people(f32::NAN, 1.0).unwrap_err(),
            ContentError::NonFiniteValue { .. }
        ));
    }

    /// A sim spawned on a walkable tile inside a sealed pocket is a
    /// failure no other rule can see: no OBJECT is unreachable, so [F5]
    /// rule 3 passes - the sim itself is what cannot get out.
    #[test]
    fn rejects_a_spawn_sealed_off_from_the_rest_of_the_lot() {
        let err = compile(
            full_needs(),
            one_object(snack()),
            lot_of(4, 3, &[(2, 0), (2, 1), (2, 2)], &[("fridge", 0.0, 0.0)]),
            test_atlas(),
            full_tuning(),
            PersonalitiesFile {
                archetype: vec![archetype("the_settled")],
            },
            HouseholdFile {
                sim: vec![member("Terri", "the_settled", 3.0, 1.0)],
            },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile { chain: vec![] },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
        .unwrap_err();
        assert_eq!(
            err,
            ContentError::SpawnUnreachable {
                sim: "Terri".into(),
                x: 3,
                y: 1,
                root_x: 1,
                root_y: 0
            },
            "root is (1, 0): (0, 0) holds the fridge, so the first \
             walkable tile scanning row-major is the one east of it"
        );
    }

    #[test]
    fn rejects_a_starting_need_that_is_unknown_or_out_of_range() {
        let with_need = |need: &str, value: f32| {
            let mut sim = member("Terri", "the_settled", 0.5, 2.0);
            sim.needs = [(need.to_string(), value)].into_iter().collect();
            compile_people(vec![archetype("the_settled")], vec![sim])
        };

        assert_eq!(
            with_need("moxie", 50.0).unwrap_err(),
            ContentError::UnknownStartingNeed {
                sim: "Terri".into(),
                need: "moxie".into()
            }
        );
        assert_eq!(
            with_need("hunger", 620.0).unwrap_err(),
            ContentError::StartingNeedOutOfRange {
                sim: "Terri".into(),
                need: "hunger".into(),
                value: 620.0
            },
            "the typo this rule exists for: 620.0 written for 62.0"
        );
        assert_eq!(
            with_need("hunger", -0.5).unwrap_err(),
            ContentError::StartingNeedOutOfRange {
                sim: "Terri".into(),
                need: "hunger".into(),
                value: -0.5
            }
        );
        // Both boundaries are legal: 0 is desperate, not invalid.
        with_need("hunger", 0.0).expect("a sim may arrive at rock bottom");
        with_need("hunger", 100.0).expect("or perfectly content");
    }

    fn lot_of(
        width: u32,
        height: u32,
        walls: &[(i32, i32)],
        places: &[(&str, f32, f32)],
    ) -> LotFile {
        LotFile {
            wall_edge: vec![],
            house: None,
            yard: None,
            street: None,
            covering: Vec::new(),
            front_door: None,
            width,
            height,
            wall: walls.iter().map(|&(x, y)| WallDef { x, y }).collect(),
            place: places
                .iter()
                .map(|&(object, x, y)| PlacementDef {
                    object: object.to_string(),
                    x,
                    y,
                    facing: None,
                })
                .collect(),
        }
    }

    /// Compiles a geometry fixture against valid needs, tuning and atlas, so
    /// each test below varies only the objects and the lot.
    fn compile_geometry(objects: ObjectsFile, lot: LotFile) -> Result<ContentPack, ContentError> {
        compile_bare(full_needs(), objects, lot, test_atlas(), full_tuning())
    }

    fn wall_edge_lot(extra: &str) -> LotFile {
        toml::from_str(&format!("width = 5\nheight = 4\n{extra}")).unwrap()
    }

    fn wall_edge(axis: &str, x: i32, y: i32, doorway: bool) -> String {
        format!("\n[[wall_edge]]\naxis = '{axis}'\nx = {x}\ny = {y}\ndoorway = {doorway}\n")
    }

    /// A 6 by 4 lot whose house is 4 by 4, so the yard is the two east
    /// columns. The house's east wall is the vertical line x = 4: a doorway at
    /// `door_row`, a wall on every other row but `open_row`, then `extra`.
    fn house_lot(door_row: Option<i32>, open_row: Option<i32>, extra: &str) -> LotFile {
        let mut authored =
            String::from("width = 6\nheight = 4\nhouse = { width = 4, height = 4 }\n");
        for y in (0..4).filter(|&y| Some(y) != open_row) {
            authored += &wall_edge("vertical", 4, y, Some(y) == door_row);
        }
        toml::from_str(&(authored + extra)).unwrap()
    }

    /// [OS-grow] in `docs/specs/2026-09-22-the-outside.md`: a house smaller
    /// than its lot is closed by content. Every line between a house tile and
    /// a yard tile holds a wall or a doorway, on the east side and the south.
    #[test]
    fn a_house_smaller_than_its_lot_is_closed_by_its_walls() {
        let pack = compile_geometry(one_object(snack()), house_lot(Some(1), None, "")).unwrap();
        assert_eq!(pack.lot.house, (4, 4));
        for open in 0..4 {
            assert_eq!(
                compile_geometry(one_object(snack()), house_lot(None, Some(open), "")).unwrap_err(),
                ContentError::HouseNotClosed {
                    axis: EdgeAxis::Vertical,
                    x: 4,
                    y: open as u32
                }
            );
        }
        let short = |edges: &[(i32, bool)]| -> LotFile {
            let mut authored =
                String::from("width = 3\nheight = 3\nhouse = { width = 3, height = 2 }\n");
            for &(x, doorway) in edges {
                authored += &wall_edge("horizontal", x, 2, doorway);
            }
            toml::from_str(&authored).unwrap()
        };
        compile_geometry(
            one_object(snack()),
            short(&[(0, false), (1, true), (2, false)]),
        )
        .expect("the south side closed, one line a doorway");
        assert_eq!(
            compile_geometry(one_object(snack()), short(&[(0, false), (1, true)])).unwrap_err(),
            ContentError::HouseNotClosed {
                axis: EdgeAxis::Horizontal,
                x: 2,
                y: 2
            }
        );
    }

    /// [OS-grow]: the house is at least one tile each way and fits the lot;
    /// a house the size of the lot needs no walls of its own.
    #[test]
    fn a_house_must_fit_its_lot() {
        for (width, height) in [(0, 4), (4, 0), (7, 4), (6, 5)] {
            let lot: LotFile = toml::from_str(&format!(
                "width = 6\nheight = 4\nhouse = {{ width = {width}, height = {height} }}\n"
            ))
            .unwrap();
            assert_eq!(
                compile_geometry(one_object(snack()), lot).unwrap_err(),
                ContentError::HouseOutsideLot {
                    width,
                    height,
                    lot_width: 6,
                    lot_height: 4
                }
            );
        }
        let whole: LotFile =
            toml::from_str("width = 6\nheight = 4\nhouse = { width = 6, height = 4 }\n").unwrap();
        assert_eq!(
            compile_geometry(one_object(snack()), whole)
                .unwrap()
                .lot
                .house,
            (6, 4)
        );
    }

    /// [OS-grow], [OS-yard]: a lot that names no house is all house, and one
    /// that names no yard look draws a yard tile as the floor is drawn.
    #[test]
    fn a_lot_naming_no_house_is_all_house_and_its_yard_is_drawn_as_the_floor() {
        let pack = compile_geometry(one_object(snack()), wall_edge_lot("")).unwrap();
        assert_eq!(
            (pack.lot.house, pack.lot.yard_look),
            ((5, 4), [0.0, 1.0, 0.0])
        );
    }

    /// [OS-yard], [OS-street]: the yard's and the street's looks each have a
    /// colourway's three ranges, each limit allowed, and a number past one
    /// names the look and the number.
    #[test]
    fn the_yard_and_street_looks_have_a_colourways_ranges() {
        for look in ["yard", "street"] {
            let with = |hue: &str, strength: &str, lightness: &str| {
                let lot: LotFile = toml::from_str(&format!(
                    "width = 5\nheight = 4\n{look} = {{ hue = {hue}, strength = {strength}, lightness = {lightness} }}\n"
                ))
                .unwrap();
                compile_geometry(one_object(snack()), lot)
            };
            let pack = with("70.0", "1.5", "-0.05").unwrap();
            let (set, other) = if look == "yard" {
                (pack.lot.yard_look, pack.lot.street_look)
            } else {
                (pack.lot.street_look, pack.lot.yard_look)
            };
            assert_eq!(
                (set, other),
                ([70.0, 1.5, -0.05], [0.0, 1.0, 0.0]),
                "{look}"
            );
            with("180.0", "2.0", "0.25").expect("the upper limits");
            with("-180.0", "0.0", "-0.25").expect("the lower limits");
            for (hue, strength, lightness, field) in [
                ("180.5", "1.0", "0.0", "hue"),
                ("-180.5", "1.0", "0.0", "hue"),
                ("nan", "1.0", "0.0", "hue"),
                ("0.0", "2.1", "0.0", "strength"),
                ("0.0", "-0.1", "0.0", "strength"),
                ("0.0", "1.0", "0.3", "lightness"),
                ("0.0", "1.0", "-0.3", "lightness"),
            ] {
                assert_eq!(
                    with(hue, strength, lightness).unwrap_err(),
                    ContentError::LookOutOfRange {
                        look: look.into(),
                        field: field.into()
                    },
                    "{look} {hue} {strength} {lightness}"
                );
            }
        }
    }

    /// [OS-door]: a front door on no edge of the lot stands on the house's
    /// outside wall: inside the house, facing south-east, across a doorway
    /// onto a yard tile. Each case breaks exactly one of those.
    #[test]
    fn a_front_door_may_stand_on_the_houses_outside_wall() {
        let door = |x: i32, y: i32, facing: &str, mut lot: LotFile| {
            lot.front_door = Some(crate::schema::FrontDoorDef {
                x,
                y,
                visual: Some(portal_visual(facing)),
            });
            compile_geometry(one_object(snack()), lot)
        };
        let pack = door(3, 1, "SE", house_lot(Some(1), None, "")).expect("a door onto the yard");
        let portal = &pack.portals[0];
        assert_eq!((portal.position, portal.inward), ((3, 1), (2, 1)));
        assert_eq!(portal.facing, crate::pack::CompiledSocketFacing::PositiveX);
        // A 6 by 5 lot whose house is 4 by 3, so a south yard lies below it,
        // with a doorway on the first yard row's line east of (3, 3).
        let mut south = String::from("width = 6\nheight = 5\nhouse = { width = 4, height = 3 }\n");
        for y in 0..3 {
            south += &wall_edge("vertical", 4, y, false);
        }
        for x in 0..4 {
            south += &wall_edge("horizontal", x, 3, false);
        }
        south += &wall_edge("vertical", 4, 3, true);
        let south: LotFile = toml::from_str(&south).unwrap();
        for (x, y, facing, lot, label) in [
            (3, 3, "SE", south, "it stands in the yard below the house"),
            (
                3,
                1,
                "SE",
                house_lot(Some(2), None, ""),
                "its line is a wall",
            ),
            (
                3,
                1,
                "SE",
                house_lot(Some(2), None, &wall_edge("horizontal", 4, 1, true)),
                "the only doorway there runs along the yard",
            ),
            (
                3,
                1,
                "SW",
                house_lot(Some(1), None, ""),
                "it faces along the wall",
            ),
            (
                2,
                1,
                "SE",
                house_lot(Some(1), None, &wall_edge("vertical", 3, 1, true)),
                "the tile across is the house",
            ),
            (
                4,
                1,
                "SE",
                house_lot(Some(1), None, &wall_edge("vertical", 5, 1, true)),
                "it stands in the yard",
            ),
        ] {
            assert_eq!(
                door(x, y, facing, lot).unwrap_err(),
                ContentError::FrontDoorNotOutside {
                    x: x as u32,
                    y: y as u32
                },
                "{label}"
            );
        }
    }

    #[test]
    fn wall_edge_compilation_preserves_axis_coordinates_doorways_and_order() {
        use terri_core::layout::EdgeAxis::{Horizontal, Vertical};
        let authored = wall_edge("horizontal", 3, 2, true) + &wall_edge("vertical", 1, 3, false);
        let pack = compile_geometry(one_object(snack()), wall_edge_lot(&authored)).unwrap();
        assert_eq!(
            pack.lot.wall_edges,
            vec![
                WallEdge {
                    axis: Horizontal,
                    x: 3,
                    y: 2,
                    doorway: true
                },
                WallEdge {
                    axis: Vertical,
                    x: 1,
                    y: 3,
                    doorway: false
                },
            ]
        );
        assert!(pack.lot.walls.is_empty());
        let bytes = postcard::to_allocvec(&pack.lot).unwrap();
        let decoded: CompiledLot = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, pack.lot);
        // The house, then the yard look as three little-endian floats, are
        // appended after the wall edges ([OS-grow], [OS-yard]).
        const HOUSE_AND_LOOK: [u8; 26] = [
            5, 4, 0, 0, 0, 0, 0, 0, 128, 63, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 63, 0, 0, 0, 0,
        ];
        let (edges, appended) = bytes.split_at(bytes.len() - HOUSE_AND_LOOK.len());
        assert_eq!(appended, HOUSE_AND_LOOK);
        assert_eq!(&edges[edges.len() - 9..], &[2, 1, 3, 2, 1, 0, 1, 3, 0]);
        let legacy = compile_geometry(one_object(snack()), wall_edge_lot("")).unwrap();
        assert!(legacy.lot.wall_edges.is_empty());
        assert_eq!(
            postcard::to_allocvec(&legacy.lot).unwrap(),
            [&[5, 4, 0, 0, 0, 0][..], &HOUSE_AND_LOOK].concat()
        );
    }

    #[test]
    fn wall_edge_omitted_doorway_is_solid() {
        let pack = compile_geometry(
            one_object(snack()),
            wall_edge_lot("[[wall_edge]]\naxis='vertical'\nx=1\ny=1\n"),
        )
        .unwrap();
        assert!(!pack.lot.wall_edges[0].doorway);
    }

    #[test]
    fn wall_edge_accepts_first_and_last_interior_boundaries() {
        for (axis, x, y) in [
            ("vertical", 1, 0),
            ("vertical", 4, 3),
            ("horizontal", 0, 1),
            ("horizontal", 4, 3),
        ] {
            compile_geometry(
                one_object(snack()),
                wall_edge_lot(&wall_edge(axis, x, y, false)),
            )
            .expect("each outermost interior boundary is legal");
        }
    }

    #[test]
    fn wall_edge_rejects_out_of_bounds_on_both_axes() {
        for (axis, x, y) in [
            ("vertical", -1, 1),
            ("vertical", 0, 1),
            ("vertical", 5, 1),
            ("vertical", 2, -1),
            ("vertical", 2, 4),
            ("horizontal", -1, 2),
            ("horizontal", 5, 2),
            ("horizontal", 1, -1),
            ("horizontal", 1, 0),
            ("horizontal", 1, 4),
        ] {
            let err = compile_geometry(
                one_object(snack()),
                wall_edge_lot(&wall_edge(axis, x, y, false)),
            )
            .expect_err("an invalid interior edge must not compile");
            assert!(err.to_string().contains("outside"), "{err}");
        }
    }

    #[test]
    fn wall_edge_rejects_duplicate_and_conflicting_segments() {
        for doorway in [false, true] {
            let edges = wall_edge("vertical", 2, 1, false) + &wall_edge("vertical", 2, 1, doorway);
            let err = compile_geometry(one_object(snack()), wall_edge_lot(&edges)).unwrap_err();
            assert!(err.to_string().contains("more than once"), "{err}");
        }
    }

    #[test]
    fn wall_edge_rejects_mixed_legacy_architecture() {
        let authored = "[[wall]]\nx=0\ny=0\n".to_string() + &wall_edge("horizontal", 3, 2, true);
        let err = compile_geometry(one_object(snack()), wall_edge_lot(&authored)).unwrap_err();
        assert!(err.to_string().contains("mix"), "{err}");
    }

    #[test]
    fn wall_edge_rejects_footprint_spanning_solid_but_allows_doorway() {
        for (axis, x, y) in [("vertical", 2, 1), ("horizontal", 1, 2)] {
            for doorway in [false, true] {
                let authored = "[[place]]\nobject='fridge'\nx=1\ny=1\n".to_string()
                    + &wall_edge(axis, x, y, doorway);
                let result =
                    compile_geometry(sized_objects(&[("fridge", 2, 2)]), wall_edge_lot(&authored));
                if doorway {
                    result.expect("a passable edge does not split a footprint");
                } else {
                    assert!(result.unwrap_err().to_string().contains("spans"));
                }
            }
        }
    }

    #[test]
    fn wall_edge_blocks_interaction_approaches_even_when_floor_is_walkable() {
        let authored = "[[place]]\nobject='fridge'\nx=2\ny=1\n".to_string()
            + &wall_edge("vertical", 2, 1, false)
            + &wall_edge("vertical", 3, 1, false)
            + &wall_edge("horizontal", 2, 1, false)
            + &wall_edge("horizontal", 2, 2, false);
        assert!(matches!(
            compile_geometry(one_object(snack()), wall_edge_lot(&authored)),
            Err(ContentError::NoWalkableApproach { .. })
        ));
        let opened = authored.replacen("doorway = false", "doorway = true", 1);
        compile_geometry(one_object(snack()), wall_edge_lot(&opened)).unwrap();
    }

    fn wall_edge_divider(doorway: bool) -> String {
        (0..4)
            .map(|y| wall_edge("vertical", 2, y, doorway && y == 2))
            .collect()
    }

    #[test]
    fn wall_edge_checks_the_south_approach_even_when_other_sides_are_reachable() {
        for connected in [false, true] {
            let mut authored = "[[place]]\nobject='fridge'\nx=2\ny=2\n".to_string();
            for x in 0..5 {
                authored.push_str(&wall_edge(
                    "horizontal",
                    x,
                    3,
                    x == 2 || (connected && x == 1),
                ));
            }
            let result = compile_geometry(one_object(snack()), wall_edge_lot(&authored));
            if connected {
                result.expect("a second opening connects the south approach to the spawn region");
            } else {
                assert!(matches!(
                    result,
                    Err(ContentError::UnreachableApproach { x: 2, y: 3, .. })
                ));
            }
        }
    }

    #[test]
    fn wall_edge_sealed_room_rejects_approaches_and_front_door() {
        for doorway in [false, true] {
            let edges = wall_edge_divider(doorway);
            let furniture = "[[place]]\nobject='fridge'\nx=3\ny=1\n".to_string() + &edges;
            let result = compile_geometry(one_object(snack()), wall_edge_lot(&furniture));
            if doorway {
                result.unwrap();
            } else {
                assert!(matches!(
                    result,
                    Err(ContentError::UnreachableApproach { .. })
                ));
            }
            let door = "[front_door]\nx=4\ny=1\n".to_string() + &edges;
            let result = compile_geometry(one_object(snack()), wall_edge_lot(&door));
            if doorway {
                result.unwrap();
            } else {
                assert!(matches!(
                    result,
                    Err(ContentError::FrontDoorUnreachable { .. })
                ));
            }
        }
    }

    #[test]
    fn wall_edge_sealed_room_rejects_household_spawn() {
        for doorway in [false, true] {
            let lot = wall_edge_lot(&wall_edge_divider(doorway));
            let result = compile(
                full_needs(),
                one_object(snack()),
                lot,
                test_atlas(),
                full_tuning(),
                PersonalitiesFile {
                    archetype: vec![archetype("the_settled")],
                },
                HouseholdFile {
                    sim: vec![member("Terri", "the_settled", 3.0, 1.0)],
                },
                SocialFile {
                    interaction: vec![],
                },
                TraitsFile { trait_def: vec![] },
                CareersFile { career: vec![] },
                ChainsFile { chain: vec![] },
                VoiceFile { clip: vec![] },
                vec![],
                SkillsFile::default(),
            );
            if doorway {
                result.unwrap();
            } else {
                assert!(matches!(result, Err(ContentError::SpawnUnreachable { .. })));
            }
        }
    }

    /// The accepting half of the whole feature: a declared footprint reaches
    /// the pack, on the right object, with width and depth the right way
    /// round.
    ///
    /// 3x2 rather than square, so a transposed field moves an assertion; and
    /// a second object left at its default, so "every object gets the first
    /// one's rectangle" is visible. Without the second object a compile step
    /// that wrote one footprint over all of them would pass.
    #[test]
    fn an_objects_footprint_reaches_the_pack_with_its_width_and_depth_unswapped() {
        let pack = compile_geometry(
            sized_objects(&[("fridge", 3, 2), ("bed", 1, 1)]),
            lot_of(8, 6, &[], &[("fridge", 1.0, 1.0), ("bed", 6.0, 4.0)]),
        )
        .expect("a 3x2 rectangle at (1, 1) fits an 8x6 lot with room to walk");

        assert_eq!(
            pack.objects.len(),
            2,
            "one object cannot see a shared write"
        );
        assert_eq!(
            pack.objects[0].footprint,
            Footprint { width: 3, depth: 2 },
            "the fridge's own rectangle, 3 wide and 2 deep and not the transpose"
        );
        assert_eq!(
            pack.objects[1].footprint,
            Footprint::SINGLE,
            "the bed declared 1x1 and must still be 1x1"
        );
    }

    /// A zero dimension covers no tiles, so nothing is beside the object,
    /// `find_path_adjacent` finds nowhere to stand, and scoring drops it
    /// silently for ever - the object is furniture with an interaction
    /// nobody can reach.
    ///
    /// All three zero shapes, because `width == 0 || depth == 0` mutated to
    /// `&&` still rejects 0x0: a test of that case alone leaves the mutant
    /// alive. Same reasoning as `rejects_a_lot_with_a_zero_dimension`.
    ///
    /// 1x1 is asserted legal on the other side of the boundary, so the rule
    /// cannot be "at least 2" and pass this test.
    #[test]
    fn rejects_a_zero_footprint_dimension() {
        for (width, depth) in [(0, 1), (2, 0), (0, 0)] {
            assert_eq!(
                compile_geometry(
                    sized_objects(&[("fridge", width, depth)]),
                    lot_of(6, 4, &[], &[("fridge", 1.0, 1.0)]),
                )
                .unwrap_err(),
                ContentError::ZeroFootprint {
                    object: "fridge".into(),
                    width,
                    depth
                },
                "a {width}x{depth} footprint occupies no tiles"
            );
        }

        let pack = compile_geometry(
            sized_objects(&[("fridge", 1, 1)]),
            lot_of(6, 4, &[], &[("fridge", 1.0, 1.0)]),
        )
        .expect("one tile is the smallest legal object, and the default");
        assert_eq!(pack.objects[0].footprint, Footprint::SINGLE);
    }

    /// [F5] rule 2, first half. **The placement coordinate is inside the lot
    /// in every case here**, which is the whole reason this is not
    /// `PlacementOutOfBounds`: only the rectangle leaves, and an author told
    /// to look at the placement would find nothing wrong with it.
    ///
    /// Both axes, because a check written on one of them is invisible to a
    /// test of the other; and the far edge is asserted legal on both, so the
    /// rule cannot be off by one and still pass.
    #[test]
    fn rejects_a_footprint_that_runs_off_the_lot_though_its_placement_does_not() {
        // 3 wide from x = 4 covers 4, 5 and 6, and 6 is off a 6-wide lot.
        // 3 deep from y = 1 covers 1, 2 and 3, and 3 is off a 4-tall lot.
        for (footprint, at, offending) in
            [((3, 1), (4.0, 1.0), (6, 1)), ((1, 3), (1.0, 2.0), (1, 4))]
        {
            let lot = lot_of(6, 4, &[], &[("fridge", at.0, at.1)]);
            assert!(
                at.0 < 6.0 && at.1 < 4.0,
                "the placement itself must be inside the lot, or this test is \
                 `rejects_a_placement_outside_the_lot` wearing a hat"
            );
            assert_eq!(
                compile_geometry(sized_objects(&[("fridge", footprint.0, footprint.1)]), lot)
                    .unwrap_err(),
                ContentError::FootprintOutOfBounds {
                    object: "fridge".into(),
                    x: offending.0,
                    y: offending.1,
                    width: 6,
                    height: 4,
                },
                "a {}x{} rectangle at {at:?} runs off a 6x4 lot at {offending:?}",
                footprint.0,
                footprint.1
            );
        }

        // The other side of both boundaries: a rectangle ending ON the last
        // column, and one ending on the last row, are both inside.
        for (footprint, at) in [((3, 1), (3.0, 1.0)), ((1, 3), (1.0, 1.0))] {
            compile_geometry(
                sized_objects(&[("fridge", footprint.0, footprint.1)]),
                lot_of(6, 4, &[], &[("fridge", at.0, at.1)]),
            )
            .unwrap_or_else(|e| {
                panic!(
                    "a {}x{} rectangle at {at:?} ends on the last tile of a 6x4 \
                     lot, which is inside it; got {e}",
                    footprint.0, footprint.1
                )
            });
        }
    }

    /// [F5] rule 2, second half. The placement tile is clear of every wall in
    /// both halves, so this is the rectangle reaching one rather than
    /// `PlacementOnWall` under another name - the wall is two tiles east of
    /// where the author put the object.
    #[test]
    fn rejects_a_footprint_that_covers_a_wall_though_its_placement_does_not() {
        let wall = (5, 2);
        let at = (3.0, 2.0);

        assert_eq!(
            compile_geometry(
                sized_objects(&[("fridge", 3, 1)]),
                lot_of(8, 5, &[wall], &[("fridge", at.0, at.1)]),
            )
            .unwrap_err(),
            ContentError::FootprintOnWall {
                object: "fridge".into(),
                x: 5,
                y: 2,
            },
            "3 wide from x = 3 reaches the wall at (5, 2)"
        );

        // Two wide stops at x = 4, one tile short of the wall.
        compile_geometry(
            sized_objects(&[("fridge", 2, 1)]),
            lot_of(8, 5, &[wall], &[("fridge", at.0, at.1)]),
        )
        .expect("2 wide from x = 3 covers 3 and 4 and never touches (5, 2)");
    }

    /// [F5] rule 1, **the rule the whole feature was asked for**, and its
    /// boundary is the one the brief calls out: rectangles that TOUCH are
    /// fine, and only a shared tile is not.
    ///
    /// The two objects are the same shape and differ only in x, so the
    /// rejected and accepted cases are one tile apart. A fixture where they
    /// differed in size as well could not tell "overlaps" from "is too big".
    #[test]
    fn rejects_two_footprints_that_cover_the_same_tile_but_accepts_two_that_touch() {
        let objects = || sized_objects(&[("fridge", 2, 1), ("bed", 2, 1)]);

        // fridge covers (2, 1) and (3, 1); bed covers (3, 1) and (4, 1).
        assert_eq!(
            compile_geometry(
                objects(),
                lot_of(8, 4, &[], &[("fridge", 2.0, 1.0), ("bed", 3.0, 1.0)]),
            )
            .unwrap_err(),
            ContentError::FootprintsOverlap {
                // Declaration order, so the message does not depend on which
                // object a map happened to yield first.
                first: "fridge".into(),
                second: "bed".into(),
                x: 3,
                y: 1,
            },
            "both rectangles claim (3, 1)"
        );

        // One tile further east: fridge covers (2, 1) and (3, 1), bed covers
        // (4, 1) and (5, 1). They share an EDGE and no tile, which is a sofa
        // pushed up against a bookshelf and is exactly what a real lot does.
        let pack = compile_geometry(
            objects(),
            lot_of(8, 4, &[], &[("fridge", 2.0, 1.0), ("bed", 4.0, 1.0)]),
        )
        .expect("touching is not overlapping");
        assert_eq!(
            pack.lot.placements.len(),
            2,
            "both placements must survive, or 'accepted' means one was dropped"
        );
    }

    /// [F5] rule 3, first half. An object with nothing walkable beside it is
    /// unusable: `find_path_adjacent` returns `None`, scoring treats it as
    /// unavailable, and the sim looks perfectly alive while never touching
    /// it - for as long as the lot exists, which is why this is a build
    /// failure rather than a runtime one.
    ///
    /// The boundary is ONE walkable tile, because "at least one" and "all
    /// four" are the same thing on an open lot and differ only here.
    #[test]
    fn rejects_an_object_with_no_walkable_tile_beside_it_but_accepts_one_with_exactly_one() {
        // A 5x5 lot with the four tiles around (2, 2) walled.
        let boxed_in = [(1, 2), (3, 2), (2, 1), (2, 3)];
        assert_eq!(
            compile_geometry(
                sized_objects(&[("fridge", 1, 1)]),
                lot_of(5, 5, &boxed_in, &[("fridge", 2.0, 2.0)]),
            )
            .unwrap_err(),
            ContentError::NoWalkableApproach {
                object: "fridge".into(),
                x: 2,
                y: 2,
            }
        );

        // Open the north side only. One approach tile is enough, and it is
        // reachable from (0, 0), so the object is usable.
        let one_way: Vec<(i32, i32)> = boxed_in
            .into_iter()
            .filter(|&tile| tile != (2, 1))
            .collect();
        compile_geometry(
            sized_objects(&[("fridge", 1, 1)]),
            lot_of(5, 5, &one_way, &[("fridge", 2.0, 2.0)]),
        )
        .expect("one walkable tile beside an object is enough to use it");
    }

    /// [F5] rule 3, second half, **and the rule that pays for [F3]**: an
    /// object placed in a doorway seals a room, because footprint tiles are
    /// impassable.
    ///
    /// The fixture is two rooms divided by a wall at x = 4 with a single
    /// doorway at (4, 2). A 2x1 object at (3, 2) covers (3, 2) and (4, 2), so
    /// the doorway is gone and its own approach tile (5, 2) is left stranded
    /// in the east room. Nothing else about the lot is wrong: every rectangle
    /// is inside the lot, off the walls, non-overlapping, and has four
    /// walkable tiles beside it. Only the connectivity fails, which is
    /// precisely why the first two rules cannot cover this.
    ///
    /// The accepted case is the SAME object with the same rectangle two tiles
    /// west, so what changed is where it stands rather than what it is.
    #[test]
    fn rejects_a_footprint_that_seals_a_doorway_but_accepts_one_clear_of_it() {
        let divided = [(4, 0), (4, 1), (4, 3), (4, 4)];

        let err = compile_geometry(
            sized_objects(&[("bed", 2, 1)]),
            lot_of(7, 5, &divided, &[("bed", 3.0, 2.0)]),
        )
        .unwrap_err();
        assert_eq!(
            err,
            ContentError::UnreachableApproach {
                object: "bed".into(),
                x: 5,
                y: 2,
                root_x: 0,
                root_y: 0,
            },
            "a 2x1 at (3, 2) covers the doorway at (4, 2), so (5, 2) is cut off"
        );

        let pack = compile_geometry(
            sized_objects(&[("bed", 2, 1)]),
            lot_of(7, 5, &divided, &[("bed", 1.0, 2.0)]),
        )
        .expect("two tiles west of the doorway, the corridor through (3, 2) to (4, 2) is open");
        assert_eq!(
            pack.lot.placements.len(),
            1,
            "the placement must survive, or 'accepted' means it was dropped"
        );

        // The precondition the accepted case rests on, stated rather than
        // assumed: the doorway is a SINGLE tile, so sealing it really does
        // divide the lot. A second gap would make the rejected case pass and
        // this test would quietly stop being about connectivity.
        let gaps = (0..5)
            .filter(|y| !divided.contains(&(4, *y)))
            .collect::<Vec<i32>>();
        assert_eq!(gaps, vec![2], "the dividing wall must have one gap");
    }

    /// **The reachability flood fill moves four ways, like the simulation.**
    ///
    /// `TileGrid::NEIGHBOURS` is orthogonal-only, so two rooms touching at a
    /// corner are NOT connected for a sim. A diagonal flood fill would call
    /// them connected and accept a lot no sim can cross, which is the
    /// reachability rule passing for a reason the simulation does not share -
    /// and the failure would be invisible: the build goes green and half the
    /// house is quietly never used.
    ///
    /// **This test exists because the diagonal mutation SURVIVED the rest of
    /// this module.** Every other fixture here is connected or divided by a
    /// straight wall, and a straight wall blocks both movement rules equally,
    /// so none of them can tell the two apart. This one is the corner pinch:
    ///
    /// ```text
    ///        x=0 1 2 3
    ///   y=0    . . # #
    ///   y=1    . A # #        A = (1, 1), the region holding the root
    ///   y=2    # # B .        B = (2, 2), which only touches A diagonally
    ///   y=3    # # . O        O = the object at (3, 3)
    /// ```
    ///
    /// The accepted case opens `(2, 1)`, giving A and B a shared EDGE, so what
    /// changed between the two runs is one tile of wall rather than anything
    /// about the object.
    #[test]
    fn the_reachability_check_uses_four_way_movement_like_the_simulation_does() {
        // Two 2x2 rooms on the diagonal, mutually reachable only through the
        // (1, 1)/(2, 2) corner.
        let pinched = [
            (2, 0),
            (3, 0),
            (2, 1),
            (3, 1),
            (0, 2),
            (1, 2),
            (0, 3),
            (1, 3),
        ];
        let objects = || sized_objects(&[("fridge", 1, 1)]);
        let place = [("fridge", 3.0, 3.0)];

        assert_eq!(
            compile_geometry(objects(), lot_of(4, 4, &pinched, &place)).unwrap_err(),
            ContentError::UnreachableApproach {
                object: "fridge".into(),
                x: 3,
                y: 2,
                root_x: 0,
                root_y: 0,
            },
            "the object's room touches the root's room only at a corner, which \
             four-way movement cannot cross"
        );

        // Open the pinch into a doorway. One tile of wall is the whole
        // difference between the two runs.
        let opened: Vec<(i32, i32)> = pinched.into_iter().filter(|&tile| tile != (2, 1)).collect();
        compile_geometry(objects(), lot_of(4, 4, &opened, &place))
            .expect("with (2, 1) open the two rooms share an edge and a sim can walk between them");
    }

    /// **Shipped content, not a fixture**, and the same shape of check as
    /// `no_shipped_interaction_is_clipped_by_the_interaction_floor`: the
    /// rules are only worth having if the game actually satisfies them.
    ///
    /// This cannot fail without the build having failed first, since
    /// `build.rs` runs the same `compile` over the same files. What it adds is
    /// that the properties are stated where somebody re-authoring the lot will
    /// read them, that the SHIPPED bed is asserted to be the multi-tile object
    /// the design calls for, and that the flood fill is exercised against a
    /// real house rather than only against a seven-tile fixture. Rule 5 of the
    /// testing protocol applies with force here, so the preconditions are
    /// asserted first: with every object 1x1 this test cannot see a footprint
    /// rule at all.
    #[test]
    fn the_shipped_lot_satisfies_every_footprint_rule() {
        let pack = crate::pack();
        let lot = &pack.lot;

        assert!(lot.walls.is_empty(), "the shipped house uses edge walls");
        // The 34 interior walls and five doorways, then the house's east and
        // south walls with the front door's doorway ([OS-walls]).
        assert_eq!(lot.wall_edges.len(), 34 + 28);
        assert_eq!(
            lot.wall_edges.iter().filter(|edge| edge.doorway).count(),
            5 + 1
        );
        assert_eq!((lot.width, lot.height, lot.house), (20, 16, (16, 12)));
        for edge in &lot.wall_edges {
            assert!(edge.in_bounds(lot.width, lot.height), "{edge:?}");
        }

        assert!(
            !lot.placements.is_empty(),
            "an empty lot satisfies all three rules vacuously"
        );
        let wide: Vec<&str> = pack
            .objects
            .iter()
            .filter(|object| object.footprint != Footprint::SINGLE)
            .map(|object| object.id.as_str())
            .collect();
        assert_eq!(
            wide,
            vec![
                "bed",
                "dining_table",
                "long_sofa",
                "double_bed",
                "desk",
                "bathtub",
                "pool",
                "pool_lounger",
                "pool_rectangular",
                "pool_above_ground_3x4",
                "pool_in_ground_5x7",
            ],
            "these are the shipped multi-tile objects, in declaration order; \
             with every object 1x1 this test cannot distinguish a footprint \
             rule from no rule"
        );
        // And one of them is wider in BOTH directions, which the list above
        // cannot say on its own. Every entry there could be 2x1, and a rule
        // that walked `width` twice instead of `width` then `depth` would be
        // invisible against a house of nothing but 2x1 furniture - the
        // transposition trap in [L34], in a footprint's costume.
        assert!(
            pack.objects
                .iter()
                .any(|object| object.footprint.width > 1 && object.footprint.depth > 1),
            "no shipped object covers more than one row AND more than one \
             column, so the depth axis of every rule below is untested"
        );

        // Rule 2 and rule 1 in one pass, because both are statements about
        // one tile at a time. Rebuilt from the pack rather than read out of
        // `compile`, so the two are separate statements of the same claim.
        let mut occupied: BTreeMap<(u32, u32), &str> = BTreeMap::new();
        for placement in &lot.placements {
            let object = pack.object(placement.object);
            let tile = (placement.x as u32, placement.y as u32);
            for y in tile.1..tile.1 + object.footprint.depth {
                for x in tile.0..tile.0 + object.footprint.width {
                    assert!(
                        x < lot.width && y < lot.height,
                        "'{}' covers ({x}, {y}), outside the {}x{} lot",
                        object.id,
                        lot.width,
                        lot.height
                    );
                    if let Some(previous) = occupied.insert((x, y), object.id.as_str()) {
                        panic!("'{previous}' and '{}' both cover ({x}, {y})", object.id);
                    }
                }
            }
            for edge in lot.wall_edges.iter().filter(|edge| !edge.doorway) {
                assert!(
                    !edge.cells().iter().all(|&(x, y)| {
                        x >= tile.0 as i32
                            && x < (tile.0 + object.footprint.width) as i32
                            && y >= tile.1 as i32
                            && y < (tile.1 + object.footprint.depth) as i32
                    }),
                    "'{}' spans solid boundary {edge:?}",
                    object.id
                );
            }
        }

        // Rule 3, over the tiles the simulation will actually treat as solid.
        let blocked = occupied.keys().copied().collect();
        let grid = navigation_grid(lot.width, lot.height, &blocked, &lot.wall_edges);
        let root = (0..lot.height)
            .flat_map(|y| (0..lot.width).map(move |x| (x, y)))
            .find(|tile| !blocked.contains(tile))
            .expect("the shipped lot has somewhere to stand");
        let reached = flood_fill(lot.width, lot.height, &blocked, &lot.wall_edges, root);

        let mut checked = 0;
        let mut solid_side_approaches = 0;
        for placement in &lot.placements {
            let object = pack.object(placement.object);
            let tile = (placement.x as i64, placement.y as i64);
            let far = (
                tile.0 + object.footprint.width as i64 - 1,
                tile.1 + object.footprint.depth as i64 - 1,
            );
            let mut beside = 0;
            for (x, y) in (tile.0..=far.0)
                .flat_map(|x| [(x, tile.1 - 1), (x, far.1 + 1)])
                .chain((tile.1..=far.1).flat_map(|y| [(tile.0 - 1, y), (far.0 + 1, y)]))
            {
                if x < 0 || y < 0 || x >= lot.width as i64 || y >= lot.height as i64 {
                    continue;
                }
                let approach = (x as u32, y as u32);
                if blocked.contains(&approach) {
                    continue;
                }
                if !grid.can_interact_with_rect(
                    (x as i32, y as i32),
                    (tile.0 as i32, tile.1 as i32),
                    object.footprint,
                ) {
                    solid_side_approaches += 1;
                    continue;
                }
                beside += 1;
                assert!(
                    reached[(approach.1 as usize) * (lot.width as usize) + approach.0 as usize],
                    "the tile {approach:?} beside '{}' is cut off from {root:?}; \
                     the shipped lot is split into regions a sim cannot walk \
                     between",
                    object.id
                );
            }
            assert!(
                beside > 0,
                "'{}' has no walkable approach across an open boundary",
                object.id
            );
            checked += 1;
        }
        assert_eq!(
            checked,
            lot.placements.len(),
            "every placement must have been checked"
        );
        assert!(
            solid_side_approaches > 0,
            "the shipped fixture must exercise walkable approaches blocked by walls"
        );
    }

    /// The social-vocabulary happy path, with every compiled field
    /// asserted - [H6].
    ///
    /// Two entries, one with a declared label and one relying on the id
    /// fallback, so both authoring states of the label rule are pinned in
    /// the same pack. The advert pair is chosen because its NAME order
    /// and INDEX order disagree: the authored `BTreeMap` iterates "fun"
    /// (index 5) before "social" (index 4), so the compiled list reads
    /// social-first only if the compile actually sorted by index.
    #[test]
    fn compiles_the_social_vocabulary_into_the_pack() {
        let pack = compile_bare_with_social(vec![
            InteractionDef {
                bill_uses: Vec::new(),
                media: None,
                recipe: None,
                book_reading: false,
                seat_use: Default::default(),
                completion_sound: None,
                tags: vec![],
                satisfaction: 0.0,
                visual: Some(VisualDef {
                    action: Some("talk".into()),
                    anchor: Some("partner".into()),
                    facing: Some("toward_anchor".into()),
                    socket: None,
                }),
                sound_action: None,
                shared_activity: None,
                activity: None,
                id: "chat".into(),
                label: Some("Compare complaints".into()),
                advertises: [("social".to_string(), 30.0), ("fun".to_string(), 6.0)]
                    .into_iter()
                    .collect(),
                duration_ticks: 40,
                slots: 2,
            },
            InteractionDef {
                bill_uses: Vec::new(),
                media: None,
                recipe: None,
                book_reading: false,
                seat_use: Default::default(),
                completion_sound: None,
                tags: vec![],
                satisfaction: 0.0,
                visual: None,
                sound_action: None,
                shared_activity: None,
                activity: None,
                id: "nod_politely".into(),
                label: None,
                advertises: [("social".to_string(), 8.0)].into_iter().collect(),
                duration_ticks: 15,
                slots: 2,
            },
        ])
        .expect("a valid vocabulary compiles");

        assert_eq!(pack.social.len(), 2);
        let chat = &pack.social[0];
        assert_eq!(chat.id, "chat");
        assert_eq!(chat.label, "Compare complaints");
        assert_eq!(chat.duration_ticks, 40);
        assert_eq!(chat.slots, 2);
        assert_eq!(
            chat.visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Talk,
                anchor: CompiledVisualAnchor::Partner,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            })
        );
        // Social is need index 4 and fun is 5; name order ("fun" first in
        // the BTreeMap) disagrees with index order, so this equality holds
        // only if the compile sorted by index.
        assert_eq!(chat.advertises, vec![(4, 30.0), (5, 6.0)]);
        assert_eq!(
            pack.social[1].label, "nod_politely",
            "an absent label must fall back to the id"
        );
        assert_eq!(
            pack.social[1].visual, None,
            "an absent visual table must stay absent"
        );
    }

    /// The visual table is all-or-nothing, every authored string crosses a
    /// closed vocabulary boundary before runtime. These are the legal
    /// no-socket rows, including standing object reading and watching fish;
    /// the two exact socket rows have separate coverage below. Known vocabulary
    /// in the wrong combination is still an error rather than a request for
    /// the renderer to improvise.
    #[test]
    fn validates_the_exact_visual_contract_matrix() {
        let visual = |action: Option<&str>, anchor: Option<&str>, facing: Option<&str>| {
            Some(VisualDef {
                action: action.map(str::to_string),
                anchor: anchor.map(str::to_string),
                facing: facing.map(str::to_string),
                socket: None,
            })
        };
        let chat = |visual| InteractionDef {
            bill_uses: Vec::new(),
            media: None,
            recipe: None,
            book_reading: false,
            seat_use: Default::default(),
            completion_sound: None,
            tags: vec![],
            satisfaction: 0.0,
            visual,
            sound_action: None,
            shared_activity: None,
            activity: None,
            id: "chat".into(),
            label: None,
            advertises: [("social".to_string(), 30.0)].into_iter().collect(),
            duration_ticks: 40,
            slots: 2,
        };

        for (owner, owner_name, activity) in [
            (
                VisualOwner::Social {
                    interaction: "chat",
                },
                "social.toml",
                "interaction 'chat'",
            ),
            (
                VisualOwner::Object {
                    object: "fridge",
                    interaction: "grab_snack",
                },
                "object 'fridge'",
                "interaction 'grab_snack'",
            ),
            (
                VisualOwner::ChainStep {
                    chain: "cook_dinner",
                    step: 3,
                },
                "chain 'cook_dinner'",
                "step 3",
            ),
        ] {
            for action in [
                "talk",
                "eat",
                "read",
                "exercise",
                "watch",
                "sit",
                "sleep",
                "use_toilet",
                "bathe",
            ] {
                for anchor in ["partner", "object", "station"] {
                    let authored = visual(Some(action), Some(anchor), Some("toward_anchor"))
                        .expect("the test authors a visual");
                    let result = compile_visual(Some(&authored), owner, &[]);
                    let legal = match owner {
                        VisualOwner::Social { .. } => action == "talk" && anchor == "partner",
                        VisualOwner::Object { .. } => {
                            matches!(action, "eat" | "read" | "watch" | "sleep" | "wash")
                                && anchor == "object"
                        }
                        VisualOwner::ChainStep { .. } => action == "eat" && anchor == "station",
                    };
                    if legal {
                        assert!(result.is_ok(), "{owner_name} {activity} must compile");
                    } else {
                        assert_eq!(
                            result.unwrap_err(),
                            ContentError::InvalidVisualContract {
                                owner: owner_name.to_string(),
                                activity: activity.to_string(),
                                action: action.to_string(),
                                anchor: anchor.to_string(),
                            },
                            "{owner_name} {activity} must reject {action}/{anchor}"
                        );
                    }
                }
            }
        }

        for (missing, authored) in [
            (
                "action",
                visual(None, Some("partner"), Some("toward_anchor")),
            ),
            ("anchor", visual(Some("talk"), None, Some("toward_anchor"))),
            ("facing", visual(Some("talk"), Some("partner"), None)),
        ] {
            assert_eq!(
                compile_bare_with_social(vec![chat(authored)]).unwrap_err(),
                ContentError::IncompleteVisual {
                    owner: "social.toml".into(),
                    interaction: "chat".into(),
                    field: missing,
                }
            );
        }

        assert_eq!(
            compile_bare_with_social(vec![chat(visual(
                Some("dance"),
                Some("partner"),
                Some("toward_anchor")
            ))])
            .unwrap_err(),
            ContentError::UnknownVisualAction {
                owner: "social.toml".into(),
                interaction: "chat".into(),
                action: "dance".into(),
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(visual(
                Some("talk"),
                Some("moon"),
                Some("toward_anchor")
            ))])
            .unwrap_err(),
            ContentError::UnknownVisualAnchor {
                owner: "social.toml".into(),
                interaction: "chat".into(),
                anchor: "moon".into(),
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(visual(
                Some("talk"),
                Some("partner"),
                Some("away_from_anchor")
            ))])
            .unwrap_err(),
            ContentError::UnknownVisualFacing {
                owner: "social.toml".into(),
                interaction: "chat".into(),
                facing: "away_from_anchor".into(),
            }
        );

        let mut object_action = snack();
        object_action.visual = visual(Some("eat"), Some("object"), Some("toward_anchor"));
        let pack = compile_objects(full_needs(), one_object(object_action))
            .expect("the legal object visual compiles");
        assert_eq!(
            pack.objects[0].interactions[0].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Eat,
                anchor: CompiledVisualAnchor::Object,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            })
        );

        let mut standing_read = snack();
        standing_read.visual = visual(Some("read"), Some("object"), Some("toward_anchor"));
        let pack = compile_objects(full_needs(), one_object(standing_read))
            .expect("the legal standing-read visual compiles without a socket");
        assert_eq!(
            pack.objects[0].interactions[0].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Read,
                anchor: CompiledVisualAnchor::Object,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            })
        );

        // Exercise, watch, sit, and sleep add exact rows to the closed matrix. Walk
        // every combination of known owner, action, anchor, facing, and socket
        // state so accepting a near-miss cannot hide behind one happy-path
        // fixture.
        let action_sockets = vec![CompiledActionSocket {
            id: "saddle".to_string(),
            x: 0.0,
            y: 0.0,
            facing: CompiledSocketFacing::PositiveX,
        }];
        for (owner, owner_name) in [
            (
                VisualOwner::Social {
                    interaction: "chat",
                },
                "social",
            ),
            (
                VisualOwner::Object {
                    object: "moving_box",
                    interaction: "use_exercise_bike",
                },
                "object",
            ),
            (
                VisualOwner::ChainStep {
                    chain: "cook_dinner",
                    step: 3,
                },
                "chain step",
            ),
        ] {
            for action in [
                "talk",
                "eat",
                "read",
                "exercise",
                "watch",
                "sit",
                "sleep",
                "use_toilet",
                "bathe",
            ] {
                for anchor in ["partner", "object", "station", "object_socket"] {
                    for facing in ["toward_anchor", "socket"] {
                        for socket in [None, Some("saddle")] {
                            let authored = VisualDef {
                                action: Some(action.to_string()),
                                anchor: Some(anchor.to_string()),
                                facing: Some(facing.to_string()),
                                socket: socket.map(str::to_string),
                            };
                            let legal = matches!(
                                (owner, action, anchor, facing, socket),
                                (
                                    VisualOwner::Social { .. },
                                    "talk",
                                    "partner",
                                    "toward_anchor",
                                    None
                                ) | (
                                    VisualOwner::Object { .. },
                                    "eat" | "read" | "watch" | "sleep",
                                    "object",
                                    "toward_anchor",
                                    None
                                ) | (
                                    VisualOwner::ChainStep { .. },
                                    "eat",
                                    "station",
                                    "toward_anchor",
                                    None
                                ) | (
                                    VisualOwner::Object { .. },
                                    "read" | "exercise" | "sit" | "sleep" | "use_toilet" | "bathe",
                                    "object_socket",
                                    "socket",
                                    Some("saddle")
                                )
                            );
                            let result = compile_visual(Some(&authored), owner, &action_sockets);
                            assert_eq!(
                                result.is_ok(),
                                legal,
                                "{owner_name} must {} {action}/{anchor}/{facing}/{socket:?}",
                                if legal { "accept" } else { "reject" }
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_incomplete_and_unknown_object_visuals() {
        let visual = |action: Option<&str>, anchor: Option<&str>, facing: Option<&str>| {
            Some(VisualDef {
                action: action.map(str::to_string),
                anchor: anchor.map(str::to_string),
                facing: facing.map(str::to_string),
                socket: None,
            })
        };

        for (field, authored) in [
            (
                "action",
                visual(None, Some("object"), Some("toward_anchor")),
            ),
            ("anchor", visual(Some("eat"), None, Some("toward_anchor"))),
            ("facing", visual(Some("eat"), Some("object"), None)),
        ] {
            let mut object_action = snack();
            object_action.visual = authored;
            assert_eq!(
                compile_objects(full_needs(), one_object(object_action)).unwrap_err(),
                ContentError::IncompleteVisual {
                    owner: "fridge".to_string(),
                    interaction: "grab_snack".to_string(),
                    field,
                }
            );
        }

        for (authored, expected) in [
            (
                visual(Some("dance"), Some("object"), Some("toward_anchor")),
                ContentError::UnknownVisualAction {
                    owner: "fridge".to_string(),
                    interaction: "grab_snack".to_string(),
                    action: "dance".to_string(),
                },
            ),
            (
                visual(Some("eat"), Some("moon"), Some("toward_anchor")),
                ContentError::UnknownVisualAnchor {
                    owner: "fridge".to_string(),
                    interaction: "grab_snack".to_string(),
                    anchor: "moon".to_string(),
                },
            ),
            (
                visual(Some("eat"), Some("object"), Some("away_from_anchor")),
                ContentError::UnknownVisualFacing {
                    owner: "fridge".to_string(),
                    interaction: "grab_snack".to_string(),
                    facing: "away_from_anchor".to_string(),
                },
            ),
        ] {
            let mut object_action = snack();
            object_action.visual = authored;
            assert_eq!(
                compile_objects(full_needs(), one_object(object_action)).unwrap_err(),
                expected
            );
        }
    }

    #[test]
    fn toilet_visual_requires_a_declared_object_socket() {
        let toilet = || {
            let mut object = reading_object();
            object.interaction[0].visual.as_mut().unwrap().action = Some("use_toilet".to_string());
            object
        };
        let file = |object| ObjectsFile {
            category: Vec::new(),
            object_type: Vec::new(),
            action_template: Vec::new(),
            model: Vec::new(),
            object: vec![object],
            colourway: Vec::new(),
            affinity: Vec::new(),
        };
        let pack = compile_objects(full_needs(), file(toilet())).unwrap();
        assert_eq!(
            pack.objects[0].interactions[0].visual.unwrap().action,
            CompiledVisualAction::UseToilet
        );
        let mut missing = toilet();
        missing.interaction[0].visual.as_mut().unwrap().socket = None;
        assert!(matches!(
            compile_objects(full_needs(), file(missing)),
            Err(ContentError::IncompleteVisual {
                field: "socket",
                ..
            })
        ));
        let mut wrong = toilet();
        let visual = wrong.interaction[0].visual.as_mut().unwrap();
        visual.anchor = Some("object".to_string());
        visual.facing = Some("toward_anchor".to_string());
        visual.socket = None;
        assert!(matches!(
            compile_objects(full_needs(), file(wrong)),
            Err(ContentError::InvalidVisualContract { .. })
        ));
    }

    #[test]
    fn wash_visual_stands_toward_an_object_without_a_socket() {
        let wash = || {
            let mut object = reading_object();
            let visual = object.interaction[0].visual.as_mut().unwrap();
            visual.action = Some("wash".to_string());
            visual.anchor = Some("object".to_string());
            visual.facing = Some("toward_anchor".to_string());
            visual.socket = None;
            object
        };
        let file = |object| ObjectsFile {
            object: vec![object],
            colourway: Vec::new(),
            affinity: Vec::new(),
            category: Vec::new(),
            object_type: Vec::new(),
            action_template: Vec::new(),
            model: Vec::new(),
        };
        let pack = compile_objects(full_needs(), file(wash())).unwrap();
        let visual = pack.objects[0].interactions[0].visual.unwrap();
        assert_eq!(visual.action, CompiledVisualAction::Wash);
        assert_eq!(visual.anchor, CompiledVisualAnchor::Object);
        assert_eq!(visual.facing, CompiledVisualFacing::TowardAnchor);
        assert_eq!(visual.socket, None);
        let mut station = wash();
        station.interaction[0].visual.as_mut().unwrap().anchor = Some("station".to_string());
        assert!(matches!(
            compile_objects(full_needs(), file(station)),
            Err(ContentError::InvalidVisualContract { .. })
        ));
    }

    #[test]
    fn bath_visual_requires_a_declared_object_socket() {
        let bath = || {
            let mut object = reading_object();
            object.interaction[0].visual.as_mut().unwrap().action = Some("bathe".to_string());
            object
        };
        let file = |object| ObjectsFile {
            object: vec![object],
            colourway: Vec::new(),
            affinity: Vec::new(),
            category: Vec::new(),
            object_type: Vec::new(),
            action_template: Vec::new(),
            model: Vec::new(),
        };
        let pack = compile_objects(full_needs(), file(bath())).unwrap();
        assert_eq!(
            pack.objects[0].interactions[0].visual.unwrap().action,
            CompiledVisualAction::Bathe
        );
        let mut missing = bath();
        missing.interaction[0].visual.as_mut().unwrap().socket = None;
        assert!(matches!(
            compile_objects(full_needs(), file(missing)),
            Err(ContentError::IncompleteVisual {
                field: "socket",
                ..
            })
        ));
        let mut wrong = bath();
        let visual = wrong.interaction[0].visual.as_mut().unwrap();
        visual.anchor = Some("object".to_string());
        visual.facing = Some("toward_anchor".to_string());
        visual.socket = None;
        assert!(matches!(
            compile_objects(full_needs(), file(wrong)),
            Err(ContentError::InvalidVisualContract { .. })
        ));
    }

    fn reading_object() -> ObjectDef {
        ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: vec![],
            metadata: None,
            seat: vec![],
            sleep_place: Vec::new(),
            seat_comfort_per_tick: 0.,
            id: "reading_chair".to_string(),
            name: "Reading chair".to_string(),
            presentation: None,
            sprite: "fridge_art".to_string(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint { width: 3, depth: 3 },
            interaction: vec![InteractionDef {
                bill_uses: Vec::new(),
                media: None,
                recipe: None,
                book_reading: false,
                seat_use: Default::default(),
                completion_sound: None,
                id: "settle_in".to_string(),
                label: Some("Sit and read".to_string()),
                advertises: [("fun".to_string(), 19.0)].into_iter().collect(),
                duration_ticks: 46,
                slots: 1,
                tags: vec!["reading".to_string()],
                satisfaction: 3.0,
                visual: Some(VisualDef {
                    action: Some("read".to_string()),
                    anchor: Some("object_socket".to_string()),
                    facing: Some("socket".to_string()),
                    socket: Some("seat".to_string()),
                }),
                sound_action: None,
                shared_activity: None,
                activity: None,
            }],
            roles: vec![],
            action_socket: vec![
                ActionSocketDef {
                    id: "unused".to_string(),
                    x: -0.5,
                    y: 0.25,
                    facing: "NW".to_string(),
                },
                ActionSocketDef {
                    id: "seat".to_string(),
                    x: 0.75,
                    y: -0.25,
                    facing: "SE".to_string(),
                },
                ActionSocketDef {
                    id: "south".to_string(),
                    x: -0.25,
                    y: -0.5,
                    facing: "SW".to_string(),
                },
                ActionSocketDef {
                    id: "north".to_string(),
                    x: 0.25,
                    y: 0.5,
                    facing: "NE".to_string(),
                },
            ],
            price: None,
        }
    }

    #[test]
    fn compiles_read_against_the_owning_objects_second_socket() {
        let pack = compile_objects(
            full_needs(),
            ObjectsFile {
                category: vec![],
                object_type: vec![],
                action_template: vec![],
                model: vec![],
                colourway: Vec::new(),
                affinity: Vec::new(),
                object: vec![reading_object()],
            },
        )
        .expect("the exact reading contract compiles");

        assert_eq!(
            pack.objects[0].action_sockets,
            vec![
                CompiledActionSocket {
                    id: "unused".to_string(),
                    x: -0.5,
                    y: 0.25,
                    facing: CompiledSocketFacing::NegativeX,
                },
                CompiledActionSocket {
                    id: "seat".to_string(),
                    x: 0.75,
                    y: -0.25,
                    facing: CompiledSocketFacing::PositiveX,
                },
                CompiledActionSocket {
                    id: "south".to_string(),
                    x: -0.25,
                    y: -0.5,
                    facing: CompiledSocketFacing::PositiveY,
                },
                CompiledActionSocket {
                    id: "north".to_string(),
                    x: 0.25,
                    y: 0.5,
                    facing: CompiledSocketFacing::NegativeY,
                },
            ]
        );
        assert_eq!(
            pack.objects[0].interactions[0].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Read,
                anchor: CompiledVisualAnchor::ObjectSocket,
                facing: CompiledVisualFacing::Socket,
                socket: Some(1),
            }),
            "seat is deliberately index 1, so a hardcoded first socket fails"
        );
    }

    #[test]
    fn rejects_invalid_action_sockets_and_cross_object_lookup() {
        let compile_one = |object| {
            compile_objects(
                full_needs(),
                ObjectsFile {
                    category: vec![],
                    object_type: vec![],
                    action_template: vec![],
                    model: vec![],
                    colourway: Vec::new(),
                    affinity: Vec::new(),
                    object: vec![object],
                },
            )
        };

        let mut object = reading_object();
        object.action_socket[0].id = "  ".to_string();
        assert_eq!(
            compile_one(object).unwrap_err(),
            ContentError::EmptyActionSocketId {
                object: "reading_chair".to_string(),
            }
        );

        let mut object = reading_object();
        object.action_socket[0].id = "seat".to_string();
        assert_eq!(
            compile_one(object).unwrap_err(),
            ContentError::DuplicateActionSocketId {
                object: "reading_chair".to_string(),
                socket: "seat".to_string(),
            }
        );

        let mut object = reading_object();
        object.action_socket[1].facing = "SSE".to_string();
        assert_eq!(
            compile_one(object).unwrap_err(),
            ContentError::UnknownActionSocketFacing {
                object: "reading_chair".to_string(),
                socket: "seat".to_string(),
                facing: "SSE".to_string(),
            }
        );

        for (axis, mutate) in [
            (
                "x",
                (|socket: &mut ActionSocketDef| socket.x = f32::NAN) as fn(&mut ActionSocketDef),
            ),
            ("y", |socket: &mut ActionSocketDef| socket.y = f32::INFINITY),
        ] {
            let mut object = reading_object();
            mutate(&mut object.action_socket[1]);
            assert_eq!(
                compile_one(object).unwrap_err(),
                ContentError::NonFiniteValue {
                    context: format!("{axis} on action socket 'seat' of 'reading_chair'"),
                }
            );
        }

        let mut object = reading_object();
        object.action_socket[1].x = 2.0;
        assert_eq!(
            compile_one(object).unwrap_err(),
            ContentError::ActionSocketOutsideFootprint {
                object: "reading_chair".to_string(),
                socket: "seat".to_string(),
                x: 3.0,
                y: 0.75,
            }
        );

        for (axis, mutate, x, y) in [
            (
                "x",
                (|socket: &mut ActionSocketDef| socket.x = -1.25) as fn(&mut ActionSocketDef),
                -0.25,
                0.75,
            ),
            (
                "y",
                (|socket: &mut ActionSocketDef| socket.y = -1.25) as fn(&mut ActionSocketDef),
                1.75,
                -0.25,
            ),
        ] {
            let mut object = reading_object();
            mutate(&mut object.action_socket[1]);
            assert_eq!(
                compile_one(object).unwrap_err(),
                ContentError::ActionSocketOutsideFootprint {
                    object: "reading_chair".to_string(),
                    socket: "seat".to_string(),
                    x,
                    y,
                },
                "negative {axis} alone must place the socket outside the footprint"
            );
        }

        let mut donor = reading_object();
        donor.id = "donor_chair".to_string();
        donor.sprite = "bed_art".to_string();
        donor.interaction[0].visual = None;
        let mut reader = reading_object();
        reader.action_socket.clear();
        assert_eq!(
            compile_objects(
                full_needs(),
                ObjectsFile {
                    category: vec![],
                    object_type: vec![],
                    action_template: vec![],
                    model: vec![],
                    colourway: Vec::new(),
                    affinity: Vec::new(),
                    object: vec![donor, reader],
                }
            )
            .unwrap_err(),
            ContentError::UnknownVisualSocket {
                owner: "reading_chair".to_string(),
                interaction: "settle_in".to_string(),
                socket: "seat".to_string(),
            },
            "a socket on another object must not satisfy this visual"
        );
    }

    #[test]
    fn rejects_missing_mixed_cross_owner_and_surplus_read_fields() {
        let sockets = vec![CompiledActionSocket {
            id: "seat".to_string(),
            x: 0.0,
            y: 0.0,
            facing: CompiledSocketFacing::PositiveX,
        }];
        let authored = |action: &str, anchor: &str, facing: &str, socket: Option<&str>| VisualDef {
            action: Some(action.to_string()),
            anchor: Some(anchor.to_string()),
            facing: Some(facing.to_string()),
            socket: socket.map(str::to_string),
        };
        let object_owner = VisualOwner::Object {
            object: "reading_chair",
            interaction: "settle_in",
        };

        assert_eq!(
            compile_visual(
                Some(&authored("read", "object_socket", "socket", None)),
                object_owner,
                &sockets,
            )
            .unwrap_err(),
            ContentError::IncompleteVisual {
                owner: "reading_chair".to_string(),
                interaction: "settle_in".to_string(),
                field: "socket",
            }
        );

        for visual in [
            authored("read", "object", "socket", Some("seat")),
            authored("read", "object_socket", "toward_anchor", Some("seat")),
            authored("read", "object", "toward_anchor", Some("seat")),
            authored("eat", "object", "toward_anchor", Some("seat")),
        ] {
            assert!(matches!(
                compile_visual(Some(&visual), object_owner, &sockets),
                Err(ContentError::InvalidVisualContract { .. })
            ));
        }

        let social_owner = VisualOwner::Social {
            interaction: "chat",
        };
        let chain_owner = VisualOwner::ChainStep {
            chain: "cook_dinner",
            step: 2,
        };
        let read = authored("read", "object_socket", "socket", Some("seat"));
        assert!(matches!(
            compile_visual(Some(&read), social_owner, &sockets),
            Err(ContentError::InvalidVisualContract { .. })
        ));
        assert!(matches!(
            compile_visual(Some(&read), chain_owner, &sockets),
            Err(ContentError::InvalidVisualContract { .. })
        ));

        let standing_read = authored("read", "object", "toward_anchor", None);
        assert!(matches!(
            compile_visual(Some(&standing_read), social_owner, &sockets),
            Err(ContentError::InvalidVisualContract { .. })
        ));
        assert!(matches!(
            compile_visual(Some(&standing_read), chain_owner, &sockets),
            Err(ContentError::InvalidVisualContract { .. })
        ));
    }

    #[test]
    fn socket_facing_rotation_covers_every_source_and_placement_facing() {
        use CompiledSocketFacing::{NegativeX, NegativeY, PositiveX, PositiveY};

        for (source, expected) in [
            (PositiveX, [PositiveX, PositiveY, NegativeX, NegativeY]),
            (NegativeX, [NegativeX, NegativeY, PositiveX, PositiveY]),
            (PositiveY, [PositiveY, NegativeX, NegativeY, PositiveX]),
            (NegativeY, [NegativeY, PositiveX, PositiveY, NegativeX]),
        ] {
            for (placement, expected) in ["SE", "SW", "NW", "NE"].into_iter().zip(expected) {
                assert_eq!(
                    source.turned_with(Facing::from_suffix(placement).unwrap()),
                    expected,
                    "source {source:?} rotated by placement {placement}"
                );
            }
        }
    }

    #[test]
    fn placement_facing_rotates_both_socket_axes_and_socket_facing() {
        let atlas = || AtlasFile {
            sprite: [
                "fridge_art",
                "fridge_artSW",
                "fridge_artNW",
                "fridge_artNE",
                SIM_SPRITE,
            ]
            .iter()
            .map(|name| AtlasSpriteDef {
                name: (*name).to_string(),
            })
            .collect(),
        };

        for (placement_facing, expected) in [
            (None, (2.75, 1.75, CompiledSocketFacing::PositiveX)),
            (Some("SW"), (2.25, 2.75, CompiledSocketFacing::PositiveY)),
            (Some("NW"), (1.25, 2.25, CompiledSocketFacing::NegativeX)),
            (Some("NE"), (1.75, 1.25, CompiledSocketFacing::NegativeY)),
        ] {
            let mut lot = lot_of(6, 6, &[], &[("reading_chair", 1.0, 1.0)]);
            lot.place[0].facing = placement_facing.map(str::to_string);
            let pack = compile_bare(
                full_needs(),
                ObjectsFile {
                    category: vec![],
                    object_type: vec![],
                    action_template: vec![],
                    model: vec![],
                    colourway: Vec::new(),
                    affinity: Vec::new(),
                    object: vec![reading_object()],
                },
                lot,
                atlas(),
                full_tuning(),
            )
            .expect("the rotated socket remains inside its placement");
            let socket = &pack.lot.placements[0].action_sockets[1];
            assert_eq!((socket.x, socket.y, socket.facing), expected);
        }
    }

    #[test]
    fn socket_bounds_reject_each_axis_independently_and_accept_the_last_fractional_tile() {
        let footprint = Footprint { width: 3, depth: 2 };
        for (x, y) in [(0.0, 0.0), (2.75, 1.75)] {
            assert_eq!(
                check_socket_bounds("chair", "seat", x, y, footprint),
                Ok(())
            );
        }
        for (x, y) in [(-0.25, 0.5), (0.5, -0.25), (3.0, 0.5), (0.5, 2.0)] {
            assert_eq!(
                check_socket_bounds("chair", "seat", x, y, footprint),
                Err(ContentError::ActionSocketOutsideFootprint {
                    object: "chair".to_string(),
                    socket: "seat".to_string(),
                    x,
                    y,
                }),
                "outside coordinate ({x}, {y})"
            );
        }
    }

    #[test]
    fn direction_sockets_reject_one_negative_rotated_axis_without_a_lot_placement() {
        for (facing, x, y) in [("NW", -0.25, 0.0), ("NE", 0.0, -0.25)] {
            let compile_socket = |offset| {
                let mut object = reading_object();
                object.footprint = Footprint { width: 3, depth: 1 };
                object.action_socket = vec![ActionSocketDef {
                    id: "seat".to_string(),
                    x: offset,
                    y: 0.0,
                    facing: "SE".to_string(),
                }];
                let atlas = AtlasFile {
                    sprite: [
                        "fridge_art".to_string(),
                        format!("fridge_art{facing}"),
                        SIM_SPRITE.to_string(),
                    ]
                    .into_iter()
                    .map(|name| AtlasSpriteDef { name })
                    .collect(),
                };
                compile_bare(
                    full_needs(),
                    ObjectsFile {
                        category: vec![],
                        object_type: vec![],
                        action_template: vec![],
                        model: vec![],
                        colourway: Vec::new(),
                        affinity: Vec::new(),
                        object: vec![object],
                    },
                    bare_lot(),
                    atlas,
                    full_tuning(),
                )
            };
            let valid =
                compile_socket(0.75).expect("the centered socket fits both supported directions");
            assert!(valid.lot.placements.is_empty());
            assert_eq!(valid.objects[0].action_sockets.len(), 1);
            assert!(valid.objects[0].supports(Facing::from_suffix(facing).unwrap()));
            assert_eq!(
                compile_socket(1.25).unwrap_err(),
                ContentError::ActionSocketOutsideFootprint {
                    object: "reading_chair".to_string(),
                    socket: "seat".to_string(),
                    x,
                    y,
                },
                "{facing} moves exactly one axis below zero"
            );
        }
    }

    #[test]
    fn rejects_a_socket_inside_before_rotation_but_outside_the_rotated_non_square_footprint() {
        let mut object = reading_object();
        object.footprint = Footprint { width: 3, depth: 1 };
        object.action_socket = vec![ActionSocketDef {
            id: "seat".to_string(),
            x: 1.0,
            y: 0.25,
            facing: "SE".to_string(),
        }];

        let mut lot = lot_of(6, 4, &[], &[("reading_chair", 1.0, 1.0)]);
        lot.place[0].facing = Some("SW".to_string());
        let atlas = AtlasFile {
            sprite: ["fridge_art", "fridge_artSW", SIM_SPRITE]
                .iter()
                .map(|name| AtlasSpriteDef {
                    name: (*name).to_string(),
                })
                .collect(),
        };

        assert_eq!(
            compile_bare(
                full_needs(),
                ObjectsFile {
                    category: vec![],
                    object_type: vec![],
                    action_template: vec![],
                    model: vec![],
                    colourway: Vec::new(),
                    affinity: Vec::new(),
                    object: vec![object],
                },
                lot,
                atlas,
                full_tuning(),
            )
            .unwrap_err(),
            ContentError::ActionSocketOutsideFootprint {
                object: "reading_chair".to_string(),
                socket: "seat".to_string(),
                x: -0.25,
                y: 2.0,
            },
            "the unrotated socket is inside 3x1; SW rotation moves it beyond the width-1 rectangle"
        );

        let mut object = reading_object();
        object.footprint = Footprint { width: 3, depth: 1 };
        object.action_socket = vec![ActionSocketDef {
            id: "seat".to_string(),
            x: 1.0,
            y: 0.25,
            facing: "SE".to_string(),
        }];
        let mut lot = lot_of(6, 4, &[], &[("reading_chair", 1.0, 1.0)]);
        lot.place[0].facing = Some("NE".to_string());
        let atlas = AtlasFile {
            sprite: ["fridge_art", "fridge_artNE", SIM_SPRITE]
                .iter()
                .map(|name| AtlasSpriteDef {
                    name: (*name).to_string(),
                })
                .collect(),
        };
        let pack = compile_bare(
            full_needs(),
            ObjectsFile {
                category: vec![],
                object_type: vec![],
                action_template: vec![],
                model: vec![],
                colourway: Vec::new(),
                affinity: Vec::new(),
                object: vec![object],
            },
            lot,
            atlas,
            full_tuning(),
        )
        .expect("NE fits the correctly rotated 1x3 footprint");
        assert_eq!(pack.lot.placements[0].action_sockets[0].x, 1.25);
        assert_eq!(pack.lot.placements[0].action_sockets[0].y, 1.0);
    }

    /// One rejection test per rule, each pinning its own error variant so
    /// a mistake in social.toml is reported against social.toml - the
    /// same per-file-variant argument compile_household's tests make.
    #[test]
    fn rejects_social_content_that_breaks_each_rule() {
        let chat = |mutate: fn(&mut InteractionDef)| {
            let mut act = InteractionDef {
                bill_uses: Vec::new(),
                media: None,
                recipe: None,
                book_reading: false,
                seat_use: Default::default(),
                completion_sound: None,
                tags: vec![],
                satisfaction: 0.0,
                visual: None,
                sound_action: None,
                shared_activity: None,
                activity: None,
                id: "chat".into(),
                label: None,
                advertises: [("social".to_string(), 30.0)].into_iter().collect(),
                duration_ticks: 40,
                slots: 2,
            };
            mutate(&mut act);
            act
        };

        assert_eq!(
            compile_bare_with_social(vec![chat(|_| {}), chat(|_| {})]).unwrap_err(),
            ContentError::DuplicateSocialInteraction { id: "chat".into() }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| a.duration_ticks = 0)]).unwrap_err(),
            ContentError::SocialZeroDuration {
                interaction: "chat".into()
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| a.slots = 0)]).unwrap_err(),
            ContentError::SocialZeroSlots {
                interaction: "chat".into()
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| a.label = Some("  ".into()))]).unwrap_err(),
            ContentError::SocialEmptyLabel {
                interaction: "chat".into()
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| {
                a.advertises = [("charisma".to_string(), 5.0)].into_iter().collect();
            })])
            .unwrap_err(),
            ContentError::SocialUnknownNeed {
                interaction: "chat".into(),
                need: "charisma".into()
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| {
                a.advertises = [("social".to_string(), f32::NAN)].into_iter().collect();
            })])
            .unwrap_err(),
            ContentError::NonFiniteValue {
                context: "advert 'social' on social 'chat'".into()
            }
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| {
                a.sound_action = Some("shower_water".to_string());
            })])
            .unwrap_err(),
            ContentError::SocialSoundAction {
                interaction: "chat".to_string(),
                action: "shower_water".to_string(),
            },
            "object-source sounds are not legal on partner interactions"
        );
        assert_eq!(
            compile_bare_with_social(vec![chat(|a| {
                a.completion_sound = Some("toilet_flush".to_string());
            })])
            .unwrap_err(),
            ContentError::SocialSoundAction {
                interaction: "chat".to_string(),
                action: "toilet_flush".to_string(),
            },
            "completion sounds require a physical object source"
        );
    }

    /// The clipped-duration rule applies to a talk exactly as it applies
    /// to a shower, with the same div-ceil boundary: `full_tuning` has a
    /// floor of 3 and a variance of 0.75, so anything under
    /// ceil(3 / 0.25) = 12 is clipped and 12 itself is legal.
    #[test]
    fn rejects_a_social_interaction_the_duration_floor_would_clip() {
        let talk = |duration_ticks| InteractionDef {
            bill_uses: Vec::new(),
            media: None,
            recipe: None,
            book_reading: false,
            seat_use: Default::default(),
            completion_sound: None,
            tags: vec![],
            satisfaction: 0.0,
            visual: None,
            sound_action: None,
            shared_activity: None,
            activity: None,
            id: "chat".into(),
            label: None,
            advertises: [("social".to_string(), 30.0)].into_iter().collect(),
            duration_ticks,
            slots: 2,
        };

        assert_eq!(
            compile_bare_with_social(vec![talk(11)]).unwrap_err(),
            ContentError::ClippedSocialDuration {
                interaction: "chat".into(),
                duration_ticks: 11,
                minimum: 12,
                floor: 3,
                variance: 0.75
            }
        );
        assert!(
            compile_bare_with_social(vec![talk(12)]).is_ok(),
            "the smallest unclipped duration must compile, or the boundary is off by one on the safe-looking side"
        );
    }

    /// The [A-11] facing pipeline: a placement's `facing` resolves at
    /// compile time to a directional sprite variant by name suffix, and
    /// both ways it can be wrong are its OWN errors so lot.toml is
    /// blamed with the exact missing import named.
    #[test]
    fn a_placement_facing_resolves_a_sprite_variant_or_fails_by_name() {
        let atlas = || AtlasFile {
            sprite: ["couch_art", SIM_SPRITE, "fridge_art", "fridge_artSW"]
                .iter()
                .map(|name| AtlasSpriteDef {
                    name: (*name).to_string(),
                })
                .collect(),
        };
        let compile_facing = |facing: Option<&str>| {
            let mut lot = lot_of(4, 3, &[], &[("fridge", 2.0, 1.0)]);
            lot.place[0].facing = facing.map(str::to_string);
            compile(
                full_needs(),
                one_object(snack()),
                lot,
                atlas(),
                full_tuning(),
                PersonalitiesFile { archetype: vec![] },
                HouseholdFile { sim: vec![] },
                SocialFile {
                    interaction: vec![],
                },
                TraitsFile { trait_def: vec![] },
                CareersFile { career: vec![] },
                ChainsFile { chain: vec![] },
                VoiceFile { clip: vec![] },
                vec![],
                SkillsFile::default(),
            )
        };

        // Resolved: the SW variant's own index, not the definition's.
        let pack = compile_facing(Some("SW")).expect("an imported facing compiles");
        assert_eq!(
            pack.lot.placements[0].sprite, 3,
            "the placement must carry fridge_artSW's index"
        );
        assert_eq!(
            pack.objects[0].sprite, 2,
            "the object definition keeps its own plain sprite"
        );

        // Absent or SE: the definition's sprite, which is the SE facing.
        let pack = compile_facing(None).expect("no facing is the old world");
        assert_eq!(pack.lot.placements[0].sprite, 2);
        let pack = compile_facing(Some("SE")).expect("SE is the unsuffixed sprite");
        assert_eq!(pack.lot.placements[0].sprite, 2);

        // A typo'd facing is a typo, not a missing import.
        assert_eq!(
            compile_facing(Some("SSW")).unwrap_err(),
            ContentError::UnknownFacing {
                object: "fridge".into(),
                facing: "SSW".into()
            }
        );

        // A legal facing nobody imported names the exact atlas entry to
        // add.
        assert_eq!(
            compile_facing(Some("NE")).unwrap_err(),
            ContentError::FacingSpriteMissing {
                object: "fridge".into(),
                facing: "NE".into(),
                sprite: "fridge_artNE".into()
            }
        );
    }

    #[test]
    fn foreground_sprite_follows_the_placement_facing_and_keeps_se_unsuffixed() {
        let sprite_names = [
            "couch_art",
            SIM_SPRITE,
            "fridge_art",
            "fridge_artSW",
            "fridge_artNW",
            "fridge_artNE",
            "bed_foreground",
            "bed_foregroundSW",
            "bed_foregroundNW",
            "bed_foregroundNE",
        ];
        let atlas = || AtlasFile {
            sprite: sprite_names
                .iter()
                .map(|name| AtlasSpriteDef {
                    name: (*name).to_string(),
                })
                .collect(),
        };
        let atlas_index = |name: &str| {
            sprite_names
                .iter()
                .position(|candidate| *candidate == name)
                .expect("the expected facing sprite must exist") as u32
        };
        let compile_facing = |facing: Option<&str>| {
            let mut objects = one_object(snack());
            objects.object[0].foreground_sprite = Some("bed_foreground".into());
            let mut lot = lot_of(4, 3, &[], &[("fridge", 2.0, 1.0)]);
            lot.place[0].facing = facing.map(str::to_string);
            compile(
                full_needs(),
                objects,
                lot,
                atlas(),
                full_tuning(),
                PersonalitiesFile { archetype: vec![] },
                HouseholdFile { sim: vec![] },
                SocialFile {
                    interaction: vec![],
                },
                TraitsFile { trait_def: vec![] },
                CareersFile { career: vec![] },
                ChainsFile { chain: vec![] },
                VoiceFile { clip: vec![] },
                vec![],
                SkillsFile::default(),
            )
        };

        for (facing, primary_name, foreground_name) in [
            (None, "fridge_art", "bed_foreground"),
            (Some("SE"), "fridge_art", "bed_foreground"),
            (Some("SW"), "fridge_artSW", "bed_foregroundSW"),
            (Some("NW"), "fridge_artNW", "bed_foregroundNW"),
            (Some("NE"), "fridge_artNE", "bed_foregroundNE"),
        ] {
            let pack = compile_facing(facing).expect("every imported facing must compile");
            let placement = &pack.lot.placements[0];
            assert_eq!(
                placement.sprite,
                atlas_index(primary_name),
                "primary sprite must follow placement facing {facing:?}"
            );
            assert_eq!(
                placement.foreground_sprite,
                Some(atlas_index(foreground_name)),
                "foreground sprite must follow placement facing {facing:?}"
            );
        }
    }

    /// A legal facing with a missing foreground variant must identify that
    /// foreground entry, even when the primary sprite for the same facing is
    /// present. This keeps the error path independent from the successful
    /// all-facing coverage above.
    #[test]
    fn a_missing_foreground_facing_variant_names_its_own_atlas_entry() {
        let atlas = || AtlasFile {
            sprite: [
                "couch_art",
                SIM_SPRITE,
                "fridge_art",
                "fridge_artSW",
                "fridge_artNE",
                "fridge_front",
                "fridge_frontSW",
            ]
            .iter()
            .map(|name| AtlasSpriteDef {
                name: (*name).to_string(),
            })
            .collect(),
        };
        let mut objects = one_object(snack());
        objects.object[0].foreground_sprite = Some("fridge_front".into());
        let mut lot = lot_of(4, 3, &[], &[("fridge", 2.0, 1.0)]);
        lot.place[0].facing = Some("NE".into());

        assert_eq!(
            compile(
                full_needs(),
                objects,
                lot,
                atlas(),
                full_tuning(),
                PersonalitiesFile { archetype: vec![] },
                HouseholdFile { sim: vec![] },
                SocialFile {
                    interaction: vec![],
                },
                TraitsFile { trait_def: vec![] },
                CareersFile { career: vec![] },
                ChainsFile { chain: vec![] },
                VoiceFile { clip: vec![] },
                vec![],
                SkillsFile::default(),
            )
            .unwrap_err(),
            ContentError::FacingSpriteMissing {
                object: "fridge".into(),
                facing: "NE".into(),
                sprite: "fridge_frontNE".into()
            }
        );
    }

    // ---- Chains ---------------------------------------------------------

    /// A world with two placed stations for the chain tests: the fridge
    /// wearing cold_storage and the sink wearing eating_surface, both
    /// on a 5x3 lot. The sink doubles as a station on purpose - roles
    /// are facts about placements, not about what an object is for.
    fn compile_chain_world(
        chain: Vec<crate::schema::ChainDef>,
    ) -> Result<ContentPack, ContentError> {
        compile_chain_world_with(chain, |_| {}, full_tuning())
    }

    /// `compile_chain_world` with the two objects edited first and its own
    /// tuning, for the usage-mark tests ([WB-usage]).
    fn compile_chain_world_with(
        chain: Vec<crate::schema::ChainDef>,
        edit_objects: impl FnOnce(&mut Vec<ObjectDef>),
        tuning: TuningFile,
    ) -> Result<ContentPack, ContentError> {
        let mut fridge = one_object(snack()).object.remove(0);
        fridge.roles = vec!["cold_storage".to_string()];
        let sink = ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: vec![],
            metadata: None,
            seat: vec![],
            sleep_place: Vec::new(),
            seat_comfort_per_tick: 0.,
            roles: vec!["eating_surface".to_string()],
            action_socket: vec![],
            id: "sink".into(),
            name: "Sink".into(),
            presentation: None,
            sprite: "sink_art".into(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint::SINGLE,
            interaction: vec![],
            price: None,
        };
        compile(
            full_needs(),
            ObjectsFile {
                category: vec![],
                object_type: vec![],
                action_template: vec![],
                model: vec![],
                colourway: Vec::new(),
                affinity: Vec::new(),
                object: {
                    let mut objects = vec![fridge, sink];
                    edit_objects(&mut objects);
                    objects
                },
            },
            lot_of(5, 3, &[], &[("fridge", 1.0, 1.0), ("sink", 3.0, 1.0)]),
            test_atlas(),
            tuning,
            PersonalitiesFile { archetype: vec![] },
            HouseholdFile { sim: vec![] },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile { chain },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
    }

    /// A two-step chain that passes every rule against the world above,
    /// with pairwise distinct numbers ([L34]).
    fn a_chain(id: &str) -> crate::schema::ChainDef {
        crate::schema::ChainDef {
            id: id.to_string(),
            label: format!("The {id} errand"),
            advertised_by: "fridge".to_string(),
            advertises: [("hunger".to_string(), 41.0)].into_iter().collect(),
            satisfaction: 2.75,
            step: vec![
                crate::schema::ChainStepDef {
                    bill_uses: Vec::new(),
                    role: "cold_storage".to_string(),
                    label: "Fetch".to_string(),
                    duration_ticks: 17,
                    tags: vec![],
                    yields: Some("leftovers".to_string()),
                    transforms: None,
                    consumes: None,
                    visual: None,
                    sound_action: None,
                    activity: None,
                },
                crate::schema::ChainStepDef {
                    bill_uses: Vec::new(),
                    role: "eating_surface".to_string(),
                    label: "Eat".to_string(),
                    duration_ticks: 23,
                    tags: vec!["snacking".to_string()],
                    yields: None,
                    transforms: None,
                    consumes: Some("leftovers".to_string()),
                    visual: Some(VisualDef {
                        action: Some("eat".to_string()),
                        anchor: Some("station".to_string()),
                        facing: Some("toward_anchor".to_string()),
                        socket: None,
                    }),
                    sound_action: None,
                    activity: None,
                },
            ],
        }
    }

    /// The accepting half: every compiled field read back, against a
    /// chain whose steps sit at DIFFERENT roles and whose transform's
    /// halves differ, so nothing is interchangeable ([L34]). The item
    /// vocabulary asserts MINTING order - first appearance, not
    /// alphabetical.
    #[test]
    fn compiles_a_chain_and_mints_its_vocabularies() {
        let mut chain = a_chain("cook_dinner");
        chain.step.insert(
            1,
            crate::schema::ChainStepDef {
                bill_uses: Vec::new(),
                role: "eating_surface".to_string(),
                label: "Warm through".to_string(),
                duration_ticks: 31,
                tags: vec!["cooking".to_string()],
                yields: None,
                transforms: Some(crate::schema::TransformDef {
                    from: "leftovers".to_string(),
                    to: "dinner".to_string(),
                }),
                consumes: None,
                visual: None,
                sound_action: None,
                activity: None,
            },
        );
        chain.step[2].consumes = Some("dinner".to_string());

        let pack = compile_chain_world(vec![chain]).expect("a valid chain compiles");

        assert_eq!(
            pack.roles,
            vec!["cold_storage".to_string(), "eating_surface".to_string()],
            "the vocabulary is minted in object-declaration order"
        );
        assert_eq!(pack.objects[0].roles, vec![0], "the fridge wears index 0");
        assert_eq!(pack.objects[1].roles, vec![1]);
        assert_eq!(
            pack.item_kinds,
            vec!["leftovers".to_string(), "dinner".to_string()],
            "item kinds mint at first appearance"
        );

        let chain = &pack.chains[0];
        assert_eq!(chain.id, "cook_dinner");
        assert_eq!(chain.label, "The cook_dinner errand");
        assert_eq!(chain.advertised_by, ObjectDefId(0));
        assert_eq!(chain.advertises, vec![(0, 41.0)]);
        assert_eq!(chain.satisfaction, 2.75);
        assert_eq!(chain.steps.len(), 3);
        assert_eq!(
            (chain.steps[0].role, chain.steps[0].duration_ticks),
            (0, 17)
        );
        assert_eq!(chain.steps[0].yields, Some(0));
        assert_eq!(chain.steps[1].transforms, Some((0, 1)));
        assert_eq!(chain.steps[1].tags, vec!["cooking".to_string()]);
        assert_eq!(chain.steps[2].consumes, Some(1));
        assert_eq!(chain.steps[2].label, "Eat");
        assert_eq!(chain.steps[0].visual, None);
        assert_eq!(chain.steps[1].visual, None);
        assert_eq!(
            chain.steps[2].visual,
            Some(CompiledVisual {
                action: CompiledVisualAction::Eat,
                anchor: CompiledVisualAnchor::Station,
                facing: CompiledVisualFacing::TowardAnchor,
                socket: None,
            })
        );
    }

    #[test]
    fn compiles_chain_step_sound_actions_and_rejects_unknown_vocabulary() {
        for (name, discriminant) in [("shower_water", 0), ("stove_cooking", 1), ("sink_water", 2)] {
            let mut chain = a_chain("cook_dinner");
            chain.step[0].sound_action = Some(name.to_string());
            let pack = compile_chain_world(vec![chain]).expect("valid sound action");
            let sound = pack.chains[0].steps[0]
                .sound_action
                .expect("authored sound");
            assert_eq!(postcard::to_allocvec(&sound).unwrap(), vec![discriminant]);
            let bytes = postcard::to_allocvec(&pack).unwrap();
            let restored: ContentPack = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(restored, pack);
        }

        let mut unknown = a_chain("cook_dinner");
        unknown.step[0].sound_action = Some("kitchen_noise".to_string());
        let error = compile_chain_world(vec![unknown]).unwrap_err();
        assert_eq!(
            error,
            ContentError::UnknownChainStepSoundAction {
                chain: "cook_dinner".to_string(),
                step: 0,
                action: "kitchen_noise".to_string(),
            }
        );
        assert!(error
            .to_string()
            .contains("the current vocabulary is shower_water, stove_cooking, sink_water"));
    }

    /// Chain-step diagnostics name the chain and zero-based step rather than
    /// pretending the presentation contract belongs to an object interaction.
    #[test]
    fn rejects_incomplete_and_unknown_chain_step_visuals() {
        let visual = |action: Option<&str>, anchor: Option<&str>, facing: Option<&str>| {
            Some(VisualDef {
                action: action.map(str::to_string),
                anchor: anchor.map(str::to_string),
                facing: facing.map(str::to_string),
                socket: None,
            })
        };

        for (field, authored) in [
            (
                "action",
                visual(None, Some("station"), Some("toward_anchor")),
            ),
            ("anchor", visual(Some("eat"), None, Some("toward_anchor"))),
            ("facing", visual(Some("eat"), Some("station"), None)),
        ] {
            let mut chain = a_chain("cook_dinner");
            chain.step[1].visual = authored;
            let error = compile_chain_world(vec![chain]).unwrap_err();
            assert_eq!(
                error,
                ContentError::IncompleteChainStepVisual {
                    chain: "cook_dinner".to_string(),
                    step: 1,
                    field,
                }
            );
            assert!(
                error
                    .to_string()
                    .contains("object-socket read or exercise also requires socket"),
                "chain-step diagnostics must name the complete socket requirement"
            );
        }

        let mut chain = a_chain("cook_dinner");
        chain.step[1].visual = visual(Some("dance"), Some("station"), Some("toward_anchor"));
        let error = compile_chain_world(vec![chain]).unwrap_err();
        assert_eq!(
            error,
            ContentError::UnknownChainStepVisualAction {
                chain: "cook_dinner".to_string(),
                step: 1,
                action: "dance".to_string(),
            }
        );
        assert!(
            error
                .to_string()
                .contains("talk, eat, read, exercise, watch"),
            "chain-step diagnostics must name the complete action vocabulary"
        );

        let mut chain = a_chain("cook_dinner");
        chain.step[1].visual = visual(Some("eat"), Some("moon"), Some("toward_anchor"));
        assert_eq!(
            compile_chain_world(vec![chain]).unwrap_err(),
            ContentError::UnknownChainStepVisualAnchor {
                chain: "cook_dinner".to_string(),
                step: 1,
                anchor: "moon".to_string(),
            }
        );

        let mut chain = a_chain("cook_dinner");
        chain.step[1].visual = visual(Some("eat"), Some("station"), Some("away_from_anchor"));
        assert_eq!(
            compile_chain_world(vec![chain]).unwrap_err(),
            ContentError::UnknownChainStepVisualFacing {
                chain: "cook_dinner".to_string(),
                step: 1,
                facing: "away_from_anchor".to_string(),
            }
        );
    }

    /// Every per-chain shape rule, one rejection each.
    #[test]
    fn rejects_malformed_chains() {
        assert_eq!(
            compile_chain_world(vec![a_chain("dup"), a_chain("dup")]).unwrap_err(),
            ContentError::DuplicateChain { id: "dup".into() }
        );

        let mut blank = a_chain("blank");
        blank.label = "  ".to_string();
        assert_eq!(
            compile_chain_world(vec![blank]).unwrap_err(),
            ContentError::EmptyChainLabel { id: "blank".into() }
        );

        let mut lost = a_chain("lost");
        lost.advertised_by = "microwave".to_string();
        assert_eq!(
            compile_chain_world(vec![lost]).unwrap_err(),
            ContentError::UnknownChainAdvertiser {
                chain: "lost".into(),
                object: "microwave".into()
            }
        );

        let mut hollow = a_chain("hollow");
        hollow.step.clear();
        assert_eq!(
            compile_chain_world(vec![hollow]).unwrap_err(),
            ContentError::EmptyChain {
                id: "hollow".into()
            }
        );

        let mut moxie = a_chain("moxie");
        moxie.advertises.insert("moxie".to_string(), 1.0);
        assert_eq!(
            compile_chain_world(vec![moxie]).unwrap_err(),
            ContentError::UnknownChainNeed {
                chain: "moxie".into(),
                need: "moxie".into()
            }
        );

        // The satisfaction sign, from both sides: negative rejected
        // (content can never write the second axis downward, [S1]) and
        // exactly zero accepted - a chore chain is legal - separating
        // `<` from `<=`.
        let mut drain = a_chain("drain");
        drain.satisfaction = -0.25;
        assert!(matches!(
            compile_chain_world(vec![drain]).unwrap_err(),
            ContentError::NegativeValue { .. }
        ));
        let mut chore = a_chain("chore");
        chore.satisfaction = 0.0;
        assert!(
            compile_chain_world(vec![chore]).is_ok(),
            "a chain that means nothing is legal content"
        );
    }

    /// Every per-step rule, one rejection each - and the clipped
    /// duration rule applies to steps exactly as it does to
    /// interactions, for the same three silent failures.
    #[test]
    fn rejects_malformed_chain_steps() {
        let mut blank = a_chain("blank_step");
        blank.step[1].label = " ".to_string();
        assert_eq!(
            compile_chain_world(vec![blank]).unwrap_err(),
            ContentError::EmptyChainStepLabel {
                chain: "blank_step".into(),
                step: 1
            }
        );

        let mut zero = a_chain("zero_step");
        zero.step[0].duration_ticks = 0;
        assert_eq!(
            compile_chain_world(vec![zero]).unwrap_err(),
            ContentError::ZeroChainStepDuration {
                chain: "zero_step".into(),
                step: 0
            }
        );

        // full_tuning: floor 3, variance 0.75, so the smallest legal
        // duration is ceil(3 / 0.25) = 12 and 11 clips. The FULL
        // variant is asserted, not a matches!: `minimum` is derived
        // arithmetic the author has to act on, and the sweep proved a
        // shape-only assertion leaves every operator in it free.
        let mut clipped = a_chain("clipped");
        clipped.step[0].duration_ticks = 11;
        assert_eq!(
            compile_chain_world(vec![clipped]).unwrap_err(),
            ContentError::ClippedChainStepDuration {
                chain: "clipped".into(),
                step: 0,
                duration_ticks: 11,
                minimum: 12,
                floor: 3,
                variance: 0.75
            }
        );

        // The blank-kind rule, on every field that names one.
        for which in ["yields", "from", "to", "consumes"] {
            let mut blank = a_chain("blank_kind");
            match which {
                "yields" => blank.step[0].yields = Some("  ".to_string()),
                "consumes" => blank.step[1].consumes = Some(" ".to_string()),
                from_or_to => {
                    blank.step[1].consumes = None;
                    blank.step[1].transforms = Some(crate::schema::TransformDef {
                        from: if from_or_to == "from" {
                            " "
                        } else {
                            "leftovers"
                        }
                        .to_string(),
                        to: if from_or_to == "to" { " " } else { "dinner" }.to_string(),
                    });
                }
            }
            let err = compile_chain_world(vec![blank]).unwrap_err();
            assert!(
                matches!(err, ContentError::EmptyChainItemKind { .. }),
                "a blank {which} must reject as a blank kind; got {err}"
            );
        }

        let mut tagless = a_chain("blank_tag");
        tagless.step[1].tags = vec!["".to_string()];
        assert_eq!(
            compile_chain_world(vec![tagless]).unwrap_err(),
            ContentError::EmptyChainStepTag {
                chain: "blank_tag".into(),
                step: 1
            }
        );

        let mut nowhere = a_chain("nowhere");
        nowhere.step[1].role = "operating_theatre".to_string();
        assert_eq!(
            compile_chain_world(vec![nowhere]).unwrap_err(),
            ContentError::UnknownChainRole {
                chain: "nowhere".into(),
                step: 1,
                role: "operating_theatre".into()
            }
        );
    }

    /// The coverage rule: a role somebody DECLARES but nobody PLACES is
    /// its own error, distinct from a typo - a kitchen with no stove,
    /// not a misspelled stove. The fixture places only the fridge, so
    /// the sink's eating_surface exists in the vocabulary and stands
    /// nowhere.
    #[test]
    fn rejects_a_chain_whose_station_is_declared_but_not_placed() {
        let mut fridge = one_object(snack()).object.remove(0);
        fridge.roles = vec!["cold_storage".to_string()];
        let sink = ObjectDef {
            bill_daily: Vec::new(),
            indoor_only: false,
            default_action: None,
            cooking_front: None,
            shelf_capacity: 0,
            shelf_access: vec![],
            metadata: None,
            seat: vec![],
            sleep_place: Vec::new(),
            seat_comfort_per_tick: 0.,
            roles: vec!["eating_surface".to_string()],
            action_socket: vec![],
            id: "sink".into(),
            name: "Sink".into(),
            presentation: None,
            sprite: "sink_art".into(),
            foreground_sprite: None,
            base_facing: None,
            footprint: Footprint::SINGLE,
            interaction: vec![],
            price: None,
        };
        let err = compile(
            full_needs(),
            ObjectsFile {
                category: vec![],
                object_type: vec![],
                action_template: vec![],
                model: vec![],
                colourway: Vec::new(),
                affinity: Vec::new(),
                object: vec![fridge, sink],
            },
            lot_of(5, 3, &[], &[("fridge", 1.0, 1.0)]),
            test_atlas(),
            full_tuning(),
            PersonalitiesFile { archetype: vec![] },
            HouseholdFile { sim: vec![] },
            SocialFile {
                interaction: vec![],
            },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile {
                chain: vec![a_chain("dinner")],
            },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
        .unwrap_err();
        assert_eq!(
            err,
            ContentError::UnstationedChainRole {
                chain: "dinner".into(),
                step: 1,
                role: "eating_surface".into()
            }
        );
    }

    /// The hands rule, every way it can be wrong: yielding into a full
    /// hand, transforming or consuming what is not carried, two hand
    /// operations on one step, and a chain that ends still carrying.
    #[test]
    fn rejects_chains_whose_hands_do_not_add_up() {
        let mut full = a_chain("full_hands");
        full.step[1].yields = Some("seconds".to_string());
        full.step[1].consumes = None;
        assert!(matches!(
            compile_chain_world(vec![full]).unwrap_err(),
            ContentError::ChainHandsMismatch { chain, step: 1, .. } if chain == "full_hands"
        ));

        let mut wrong_from = a_chain("wrong_from");
        wrong_from.step[1].consumes = None;
        wrong_from.step[1].transforms = Some(crate::schema::TransformDef {
            from: "soup".to_string(),
            to: "dinner".to_string(),
        });
        assert!(matches!(
            compile_chain_world(vec![wrong_from]).unwrap_err(),
            ContentError::ChainHandsMismatch { chain, step: 1, .. } if chain == "wrong_from"
        ));

        let mut wrong_eat = a_chain("wrong_eat");
        wrong_eat.step[1].consumes = Some("soup".to_string());
        assert!(matches!(
            compile_chain_world(vec![wrong_eat]).unwrap_err(),
            ContentError::ChainHandsMismatch { chain, step: 1, .. } if chain == "wrong_eat"
        ));

        let mut greedy = a_chain("greedy");
        greedy.step[0].consumes = Some("leftovers".to_string());
        assert!(matches!(
            compile_chain_world(vec![greedy]).unwrap_err(),
            ContentError::ChainHandsMismatch { chain, step: 0, .. } if chain == "greedy"
        ));

        let mut hoarder = a_chain("hoarder");
        hoarder.step[1].consumes = None;
        assert_eq!(
            compile_chain_world(vec![hoarder]).unwrap_err(),
            ContentError::ChainEndsCarrying {
                chain: "hoarder".into(),
                item: "leftovers".into()
            }
        );
    }

    /// The role rules on OBJECTS: blank and repeated roles reject, from
    /// both sides - two different roles on one object are an outfit.
    #[test]
    fn rejects_blank_and_repeated_object_roles() {
        let with_roles = |roles: Vec<&str>| {
            let mut fridge = one_object(snack()).object.remove(0);
            fridge.roles = roles.into_iter().map(str::to_string).collect();
            compile_objects(
                full_needs(),
                ObjectsFile {
                    category: vec![],
                    object_type: vec![],
                    action_template: vec![],
                    model: vec![],
                    colourway: Vec::new(),
                    affinity: Vec::new(),
                    object: vec![fridge],
                },
            )
        };
        assert_eq!(
            with_roles(vec![" "]).unwrap_err(),
            ContentError::EmptyObjectRole {
                object: "fridge".into()
            }
        );
        assert_eq!(
            with_roles(vec!["hob", "hob"]).unwrap_err(),
            ContentError::DuplicateObjectRole {
                object: "fridge".into(),
                role: "hob".into()
            }
        );
        assert!(
            with_roles(vec!["hob", "cold_storage"]).is_ok(),
            "two different roles are an outfit, not a duplicate"
        );
    }

    /// Everything social tests compile through: the bare fixtures plus
    /// the given vocabulary.
    fn compile_bare_with_social(
        interaction: Vec<InteractionDef>,
    ) -> Result<ContentPack, ContentError> {
        compile(
            full_needs(),
            one_object(snack()),
            bare_lot(),
            test_atlas(),
            full_tuning(),
            PersonalitiesFile { archetype: vec![] },
            HouseholdFile { sim: vec![] },
            SocialFile { interaction },
            TraitsFile { trait_def: vec![] },
            CareersFile { career: vec![] },
            ChainsFile { chain: vec![] },
            VoiceFile { clip: vec![] },
            vec![],
            SkillsFile::default(),
        )
    }

    fn colourway(id: &str, hue: f32, strength: f32, lightness: f32) -> ColourwayDef {
        ColourwayDef {
            id: id.to_string(),
            name: id.to_uppercase(),
            hue,
            strength,
            lightness,
        }
    }

    fn as_drawn() -> ColourwayDef {
        colourway("as_drawn", 0.0, 1.0, 0.0)
    }

    fn with_colourways(colourways: Vec<ColourwayDef>) -> Result<ContentPack, ContentError> {
        let mut objects = three_objects();
        objects.colourway = colourways;
        compile_objects(full_needs(), objects)
    }

    /// [RC-content] in `docs/specs/2026-09-22-colourways.md`: colourways
    /// compile in content order, and a pack may have none.
    #[test]
    fn colourways_compile_in_content_order() {
        let pack =
            with_colourways(vec![as_drawn(), colourway("rich", 120.0, 1.3, -0.05)]).expect("valid");
        assert_eq!(
            pack.colourways,
            [
                CompiledColourway {
                    id: "as_drawn".into(),
                    name: "AS_DRAWN".into(),
                    hue: 0.0,
                    strength: 1.0,
                    lightness: 0.0,
                },
                CompiledColourway {
                    id: "rich".into(),
                    name: "RICH".into(),
                    hue: 120.0,
                    strength: 1.3,
                    lightness: -0.05,
                },
            ]
        );
        assert!(with_colourways(vec![])
            .expect("valid")
            .colourways
            .is_empty());
    }

    /// [RC-content]: the first colourway is the art as drawn, so an object
    /// with no colourway and one in the first look the same.
    #[test]
    fn the_first_colourway_is_the_art_as_drawn() {
        for first in [
            colourway("warm", 10.0, 1.0, 0.0),
            colourway("warm", 0.0, 0.9, 0.0),
            colourway("warm", 0.0, 1.0, 0.1),
        ] {
            assert_eq!(
                with_colourways(vec![first, as_drawn()]).unwrap_err(),
                ContentError::FirstColourwayNotAsDrawn {
                    colourway: "warm".into()
                }
            );
        }
    }

    /// [RC-content]: a save records a colourway by id, so an id names one.
    #[test]
    fn a_colourway_id_is_declared_once() {
        let err = with_colourways(vec![
            as_drawn(),
            colourway("muted", 0.0, 0.5, 0.0),
            colourway("muted", 0.0, 0.6, 0.0),
        ])
        .unwrap_err();
        assert_eq!(
            err,
            ContentError::DuplicateColourway {
                colourway: "muted".into()
            }
        );
    }

    /// [RC-content]: the Colour list shows a name, and a save an id.
    #[test]
    fn a_colourway_has_an_id_and_a_name() {
        let mut nameless = colourway("muted", 0.0, 0.5, 0.0);
        nameless.name = String::new();
        for bad in [colourway("", 0.0, 0.5, 0.0), nameless] {
            let id = bad.id.clone();
            assert_eq!(
                with_colourways(vec![as_drawn(), bad]).unwrap_err(),
                ContentError::EmptyColourwayText { colourway: id }
            );
        }
    }

    /// [RC-shift]: each shift stays in the range the shader is built for, and
    /// the ends of each range are allowed.
    #[test]
    fn colourway_shifts_stay_in_range() {
        for (hue, strength, lightness, field) in [
            (180.5, 1.0, 0.0, "hue"),
            (-180.5, 1.0, 0.0, "hue"),
            (f32::NAN, 1.0, 0.0, "hue"),
            (0.0, -0.1, 0.0, "strength"),
            (0.0, 2.1, 0.0, "strength"),
            (0.0, f32::INFINITY, 0.0, "strength"),
            (0.0, 1.0, 0.26, "lightness"),
            (0.0, 1.0, -0.26, "lightness"),
            (0.0, 1.0, f32::NAN, "lightness"),
        ] {
            assert_eq!(
                with_colourways(vec![as_drawn(), colourway("odd", hue, strength, lightness)])
                    .unwrap_err(),
                ContentError::ColourwayOutOfRange {
                    colourway: "odd".into(),
                    field: field.into(),
                },
                "{hue} {strength} {lightness}"
            );
        }
        for (hue, strength, lightness) in [(180.0, 2.0, 0.25), (-180.0, 0.0, -0.25)] {
            assert!(with_colourways(vec![
                as_drawn(),
                colourway("edge", hue, strength, lightness)
            ])
            .is_ok());
        }
    }
}

//! Content packs built in memory, for tests only.
//!
//! Several tests need two or three objects with deltas chosen to make a specific
//! comparison observable. Those fixtures live here rather than in shipped
//! content: anything in `content/` is an object every agent in the game
//! can walk up to and use, and an object tuned to produce a bitwise tie
//! is not something to ship.
//!
//! It lives in `terri-sim` rather than behind `#[cfg(test)]` in
//! `terri-data` because a `#[cfg(test)]` item is compiled only into its
//! own crate's test binary. `terri-sim`'s tests are a separate
//! compilation unit and would not see one.

use crate::{portals::ActivePortals, Content, Sim};
use terri_core::{Footprint, NeedId, SimRng, SmartObject};
use terri_data::{CompiledInteraction, CompiledObject, ContentPack, Tuning};

/// Swaps in the shipped pack without illness kinds, so a replay that guards
/// another mechanism cannot change with the illness tuning ([IL-save] item
/// 12 in docs/specs/2026-11-28-illness.md). Call it before the first tick.
pub fn without_illness(sim: &mut Sim) {
    sim.world_mut()
        .insert_resource(Content(terri_data::shipped_without_illness()));
}

/// Historical envelopes omit owned books. Their fixtures must start with that same state.
pub(crate) fn without_owned_books(mut sim: Sim) -> Sim {
    let seed = sim
        .world()
        .resource::<crate::books::BookLibrary>()
        .state()
        .taste_seed;
    sim.world_mut()
        .insert_resource(crate::books::BookLibrary::new(seed));
    sim
}

/// Explicit bindings for small manually assembled procedure fixtures. Public
/// inheritance acceptance uses the separately compiled TOML fixture instead.
pub(crate) fn bind_recipe(
    pack: &mut ContentPack,
    model: usize,
    recipe: usize,
    selected_step: u32,
) -> u32 {
    let chain = &pack.chains[recipe];
    let mut action = interaction(
        &chain.id,
        &chain
            .advertises
            .iter()
            .map(|(need, delta)| (NeedId::ALL[*need as usize], *delta))
            .collect::<Vec<_>>(),
        chain.steps.iter().map(|s| s.duration_ticks).sum(),
    );
    action.label = chain.label.clone();
    action.tags = crate::systems::chain::chain_tags(chain);
    action.satisfaction = chain.satisfaction;
    action.recipe = Some(terri_data::RecipeBinding {
        recipe: chain.id.clone(),
        selected_step,
        steps: chain.steps.iter().map(|s| s.duration_ticks).collect(),
    });
    let role = chain.steps[selected_step as usize].role;
    let object = &mut pack.objects[model];
    if !object.roles.contains(&role) {
        object.roles.push(role);
        object.roles.sort_unstable();
    }
    let row = object.interactions.len() as u32;
    object.interactions.push(action);
    row
}

pub(crate) fn completed_dinner_origin() -> crate::recipe_actions::Origin {
    crate::recipe_actions::Origin(
        terri_core::save_v6::ChainOrigin::Action {
            model: "fridge".into(),
            action: "cook_dinner".into(),
            recipe: "cook_dinner".into(),
            selected_step: 0,
        },
        crate::recipe_actions::SelectedUse::Complete,
    )
}

/// Historical placements with current definitions; callers supply the era's walls.
pub(crate) fn historical_lot(pack: &ContentPack) -> terri_data::CompiledLot {
    let origins = include!("../../test-fixtures/pre-yard-placements.rs");
    let mut lot = pack.lot.clone();
    assert_eq!(lot.placements.len(), origins.len());
    for (placement, (id, x, y, facing)) in lot.placements.iter_mut().zip(origins) {
        assert_eq!(pack.object(placement.object).id, id);
        (placement.x, placement.y) = (x, y);
        placement.facing = facing;
    }
    lot
}

/// One interaction advertising the given (need, delta) pairs.
///
/// The adverts are sorted by need index, because that is what `compile`
/// produces and what `CompiledInteraction::advertises` documents. A
/// fixture that skipped the sort would be testing a pack the pipeline
/// cannot actually build.
pub fn interaction(
    id: &str,
    advertises: &[(NeedId, f32)],
    duration_ticks: u32,
) -> CompiledInteraction {
    assert!(
        duration_ticks >= 1,
        "`compile` rejects a zero duration, so no fixture may have one; \
         the systems divide by this"
    );
    let mut advertises: Vec<(u8, f32)> = advertises
        .iter()
        .map(|(need, delta)| (need.index() as u8, *delta))
        .collect();
    advertises.sort_unstable_by_key(|(index, _)| *index);
    // Authored adverts are a `BTreeMap<String, f32>` keyed by need name,
    // and `compile` pushes one entry per key, so a compiled pack cannot
    // name the same need twice. Same reasoning as the sort above: a
    // fixture able to express that would be testing a pack the pipeline
    // cannot build. Checked after sorting, where duplicates are adjacent.
    assert!(
        advertises.windows(2).all(|w| w[0].0 != w[1].0),
        "`compile` emits at most one advert per need, so no fixture may \
         name one twice"
    );
    CompiledInteraction {
        bill_uses: Vec::new(),
        media: None,
        recipe: None,
        book_reading: false,
        seat_use: Default::default(),
        completion_sound: None,
        id: id.to_string(),
        advertises,
        duration_ticks,
        slots: 1,
        // What `compile` produces for an interaction that declares no
        // label: the id itself, never an empty string. A fixture with a
        // blank label would be a pack the pipeline refuses to build, for
        // the same reason the sort and the duplicate check above are
        // asserted rather than assumed.
        label: id.to_string(),
        // Untagged and unrewarding, which is what `compile` produces for
        // an interaction that declares neither ([E2]) - most fixtures
        // are chores. Satisfaction tests build their own tagged
        // interactions.
        tags: Vec::new(),
        satisfaction: 0.0,
        // Presentation is always explicit. Most system fixtures exercise
        // gameplay behavior rather than body art and therefore compile the
        // same absence as an interaction with no authored `visual` table.
        visual: None,
        sound_action: None,
        shared_activity: None,
        activity: None,
    }
}

/// An object offering exactly one interaction.
pub fn object(id: &str, advertises: &[(NeedId, f32)], duration_ticks: u32) -> CompiledObject {
    object_offering(id, vec![interaction("use_it", advertises, duration_ticks)])
}

/// An object offering exactly TWO interactions, each given as
/// `(need, delta, duration_ticks)`.
///
/// **All three components differ between the two on purpose, and the
/// helper exists so that they cannot accidentally stop differing.** An
/// interaction index is only observable through what running it DOES, so a
/// fixture whose two interactions advertise the same need for the same
/// amount over the same number of ticks makes "interaction 1 ran" and
/// "interaction 0 ran" agree on every measurement - which is [L34] applied
/// to the one field the whole index exists to carry. With the two
/// separated, three independent things say which one ran: the need that
/// moved, how far it moved, and how long the sim was busy.
///
/// The ids are positional rather than taken from the caller because they
/// are what `compile` uses as the default LABEL, and a menu row's position
/// is its interaction index - so a fixture whose rows read "first" and
/// "second" states the mapping the flyout depends on. `compile` rejects a
/// repeated interaction id within one object, so they must differ anyway.
pub fn object_with_two_interactions(
    id: &str,
    first: (NeedId, f32, u32),
    second: (NeedId, f32, u32),
) -> CompiledObject {
    assert!(
        first.0 != second.0 && first.1 != second.1 && first.2 != second.2,
        "the two interactions must differ in need, delta AND duration, or \
         a test cannot tell which of them ran"
    );
    object_offering(
        id,
        vec![
            interaction("first", &[(first.0, first.1)], first.2),
            interaction("second", &[(second.0, second.1)], second.2),
        ],
    )
}

/// An object offering several interactions, in the given order.
///
/// The sprite is the sim's, because nothing in `terri-sim` renders and
/// every fixture here would otherwise have to invent an atlas index that
/// no atlas backs. `render_buffer.rs` is where the sprite column is
/// actually pinned, and it uses shipped content so the index means
/// something.
pub fn object_offering(id: &str, interactions: Vec<CompiledInteraction>) -> CompiledObject {
    object_sized(id, interactions, Footprint::SINGLE)
}

/// An object of a given size, for the tests that are about footprints.
///
/// One tile is the default everywhere else on purpose. Every distance,
/// arrival tile and score in this crate's fixtures was written against a
/// one-tile object, so widening the shared helper would silently move all
/// of them at once - and the first symptom would be an unrelated scoring
/// assertion off by one step.
pub fn object_sized(
    id: &str,
    interactions: Vec<CompiledInteraction>,
    footprint: Footprint,
) -> CompiledObject {
    CompiledObject {
        bill_daily: Vec::new(),
        indoor_only: false,
        default_interaction: 0,
        cooking_front: None,
        shelf_capacity: 0,
        shelf_access: vec![],
        metadata: None,
        seats: vec![],
        sleep_places: Vec::new(),
        seat_comfort_per_tick: 0.,
        id: id.to_string(),
        name: id.to_string(),
        presentation: None,
        sprite: terri_data::pack().sim_sprite,
        interactions,
        footprint,
        // Roleless, like most furniture; chain tests wear their own.
        roles: Vec::new(),
        action_sockets: Vec::new(),
        foreground_sprite: None,
        base_facing: terri_core::Facing::SouthEast,
        facing_sprites: terri_data::FacingSprites::south_east_only(terri_data::pack().sim_sprite),
        facing_foreground_sprites: terri_data::FacingSprites::NONE,
        price: None,
    }
}

/// A pack holding exactly these objects, with the **shipped** decay
/// rates.
///
/// Copying the real rates rather than inventing them is deliberate:
/// `decay_needs` reads them, so a fixture with its own rates would
/// silently change how fast needs move in every test that installs one,
/// and every timing and threshold assertion in the suite depends on that.
///
/// Leaked because [`Content`] holds a `&'static`. One small allocation
/// per call, in a test process, bounded by the number of tests.
pub fn pack(objects: Vec<CompiledObject>) -> &'static ContentPack {
    pack_tuned(objects, tuning())
}

/// A pack holding these objects with the given knobs, for the tests that
/// have to vary one.
///
/// Three knobs are varied today. Two are because selection became a
/// WEIGHTED draw: `choice_temperature` is turned down where a test names a
/// golden winner, so the assertion is about scoring rather than about the
/// outcome of a coin toss, and `rng_seed` is varied where the draw itself
/// is what is under test. The third is `duration_variance`, turned to zero
/// where a test names an interaction by how LONG it ran - [D-4] samples a
/// duration around the content number, and two interactions' sampled bands
/// can overlap even when their content durations differ, so a measured
/// length cannot otherwise name the interaction it came from. Every caller
/// builds its override by spreading
/// [`tuning`] rather than writing literals, so nothing else moves with
/// it - `action_threshold` in particular stays the number every scoring
/// assertion in the suite is written against.
/// A pack with a SOCIAL vocabulary as well as objects - the explicit
/// opt-in `pack_tuned`'s empty default requires of every test about sims
/// talking. The entries come from [`interaction`], because a social
/// interaction IS a `CompiledInteraction`; the vocabulary is what a sim
/// advertises instead of what an object does.
pub fn pack_with_social(
    objects: Vec<CompiledObject>,
    social: Vec<CompiledInteraction>,
    tuning: Tuning,
) -> &'static ContentPack {
    let pack = pack_tuned(objects, tuning);
    // Leaked like everything here; one clone per call in a test process.
    Box::leak(Box::new(ContentPack {
        traits: Vec::new(),
        social,
        ..pack.clone()
    }))
}

/// A pack whose conversations have a voice, for the tests about one.
///
/// Explicit for the same reason the social vocabulary is, and more sharply:
/// clips DECIDE how long a conversation runs, so a fixture that carried them
/// by default would change the duration of every conversation in the suite
/// and consume two extra draws from the shared generator while doing it.
///
/// `clip_ticks` states each clip's length directly. The shipped pack reads
/// those out of WAV files, but a test has no business owning audio: what it
/// needs is a library with known lengths, and the compile step treats a
/// length the same however it was measured.
pub fn pack_with_voice(
    objects: Vec<CompiledObject>,
    social: Vec<CompiledInteraction>,
    tuning: Tuning,
    clip_ticks: &[u32],
) -> &'static ContentPack {
    let pack = pack_with_social(objects, social, tuning);
    Box::leak(Box::new(ContentPack {
        voice_clips: clip_ticks
            .iter()
            .enumerate()
            .map(|(index, ticks)| terri_data::CompiledVoiceClip {
                id: format!("clip-{index}"),
                duration_ticks: *ticks,
            })
            .collect(),
        ..pack.clone()
    }))
}

/// A pack carrying a sleep rhythm, for the tests about one.
///
/// Explicit for the same reason the social vocabulary and the household
/// are: `pack_tuned` leaves `circadian` at `None`, which is what makes
/// every fixture that predates the feature behave as though it does not
/// exist. A test about the rhythm installs one, the way a test about
/// chains installs a chain.
pub fn pack_with_circadian(
    objects: Vec<CompiledObject>,
    tuning: Tuning,
    sleep_tag: &str,
    sleep_drive: Vec<(u32, f32)>,
) -> &'static ContentPack {
    let pack = pack_tuned(objects, tuning);
    Box::leak(Box::new(ContentPack {
        traits: Vec::new(),
        sleep_tag: sleep_tag.to_string(),
        circadian: Some(terri_data::pack::Circadian {
            sleep_drive,
            // The shipped ramp, so a fixture about the CURVE is not
            // silently also a fixture about a made-up ramp.
            exhaustion_energy: 12.0,
            exhaustion_ramp_ticks: 240,
            exhaustion_bonus: 2.5,
        }),
        ..pack.clone()
    }))
}

/// The shipped topic rows without the authored subjects. A fixture pack is
/// about the activities it builds, and a subject a person happens to like
/// would add a topic draw to every chat in it. The `unknown-subject` row
/// stays, because every table needs it. Tests of subjects set their own rows.
pub fn without_subjects(
    rows: &[terri_data::topics::CompiledTopic],
) -> Vec<terri_data::topics::CompiledTopic> {
    rows.iter()
        .filter(|row| {
            row.kind != terri_data::topics::TopicKind::Subject
                || row.id == terri_data::topics::UNKNOWN_SUBJECT_ID
        })
        .cloned()
        .collect()
}

pub fn pack_tuned(objects: Vec<CompiledObject>, tuning: Tuning) -> &'static ContentPack {
    Box::leak(Box::new(ContentPack {
        books: Vec::new(),
        topics: without_subjects(&terri_data::pack().topics),
        company_mood: terri_data::pack().company_mood,
        hobby_mood: terri_data::pack().hobby_mood,
        // No illness kinds: a test about illness installs its own through
        // `pack_with_illness`.
        illness: terri_data::pack::IllnessTable::HISTORICAL,
        reading: None,
        traits: Vec::new(),
        decay_per_tick: terri_data::pack().decay_per_tick,
        objects,
        sim_sprite: terri_data::pack().sim_sprite,
        // Same reasoning as the decay rates: copy the shipped lot rather
        // than invent one. `sim_with` builds its own `TileGrid` and spawns
        // objects explicitly, but career routing still reads `front_door`
        // and the Save V1 compatibility digest observes it. A made-up lot
        // could therefore change a save or shift fixture for no reason.
        lot: terri_data::pack().lot.clone(),
        // And again: `select_action` compares against
        // `tuning.action_threshold`, so a fixture with its own knobs
        // would silently change the threshold every scoring assertion in
        // the suite is written against. `pack` passes `tuning()` here,
        // so a test stating the threshold and the pack the sim reads it
        // from have ONE source rather than two that agree today.
        tuning,
        career_paths: Vec::new(),
        // The shipped charges and usage kinds, so an object copied from the
        // shipped pack keeps usage marks that name real kinds. Bills act
        // only in a world with a lot, which `sim_with` does not build.
        bills: terri_data::pack().bills.clone(),
        need_mood: terri_data::pack().need_mood,
        // Empty rather than the shipped people, deliberately, and the
        // opposite call from the lot above. `sim_with` spawns its own
        // agents explicitly, so a fixture pack that also carried Tim,
        // Bill and Casey would let `spawn_household` in some future test
        // add three extra sims nobody's assertions account for - the
        // shipped household is content for the shipped GAME, and a
        // fixture household is whatever the test spawns.
        personalities: Vec::new(),
        household: Vec::new(),
        // Empty, the same call as the household above and for the same
        // reason: the social vocabulary makes every OTHER sim a
        // candidate, so a fixture pack that silently carried the shipped
        // "chat" would let two-agent contention fixtures start choosing
        // each other - candidates nobody's assertions account for. A
        // test about sims talking installs a vocabulary explicitly, the
        // way a test about an object spawns the object.
        social: Vec::new(),
        // Empty for the same reason as the household: a career preempts
        // its holder on the day clock, and a fixture pack that silently
        // carried the shipped job would march test sims off the lot at
        // times nobody's assertions account for. A test about careers
        // installs one explicitly.
        careers: Vec::new(),
        // Empty, the same call once more: a fixture pack that silently
        // carried the shipped dinner chain would give every hungry
        // test sim a four-station errand nobody's assertions account
        // for. A test about chains installs one explicitly.
        roles: Vec::new(),
        item_kinds: Vec::new(),
        chains: Vec::new(),
        circadian: None,
        // The shipped tag rather than an invented one, for the same
        // reason the lot and the decay rates are copied rather than made
        // up: `content/objects.toml` is what declares it, and a fixture
        // with its own would test a vocabulary the game does not have.
        sleep_tag: terri_data::pack().sleep_tag.clone(),
        // Empty, the same call as the social vocabulary above and for a
        // sharper version of the same reason. Voice clips do not merely add
        // candidates, they DECIDE how long a conversation runs: a fixture
        // that silently carried the shipped twelve would stretch every
        // conversation in the suite from its authored duration to whatever
        // pair the draw happened to make, and would consume two extra draws
        // from the shared generator while doing it. A test about the voice
        // installs clips explicitly.
        voice_clips: Vec::new(),
        // Portal rows belong to one specific lot and would make an ordinary
        // fixture's career return route through shipped geometry it did not
        // ask to exercise. Portal tests install their own compiled row.
        portals: Vec::new(),
        colourways: Vec::new(),
        coverings: Vec::new(),
        skills: Vec::new(),
        // Empty: a kind lists object indices, and the shipped kinds' indices
        // point into the shipped objects, not this fixture's. A test about
        // affinities installs its own kinds.
        affinities: Vec::new(),
    }))
}

/// The fixture pack with these illness kinds, rolled at 23:00, for tests
/// about illness (issue 380).
pub fn pack_with_illness(kinds: Vec<terri_data::pack::IllnessKind>) -> &'static ContentPack {
    let mut pack = pack(Vec::new()).clone();
    pack.illness = terri_data::pack::IllnessTable {
        roll_minute: 1380,
        kinds,
        sick_day_score_share: 0.5,
    };
    Box::leak(Box::new(pack))
}

/// Illness slice 2: the code of [`sick_day_kind`].
pub const SICK_DAY_KIND: u16 = 9;

/// Illness slice 2: a common kind that only keeps a worker home. It never
/// begins on its own, changes no need, mood, sleep, walk or appeal, rises
/// over the first quarter of its course, falls over the last twentieth and
/// keeps a worker home from severity 0.5. A one-day course is at exactly
/// 0.5 when it is 180 minutes old and at its worst from minute 360 to
/// minute 1368.
pub fn sick_day_kind() -> terri_data::pack::IllnessKind {
    terri_data::pack::IllnessKind {
        code: SICK_DAY_KIND,
        label: "Sick day test illness".into(),
        mood_label: "Has the sick day test illness".into(),
        class: terri_data::pack::IllnessClass::Common,
        min_days: 1,
        max_days: 30,
        rise_permille: 250,
        fall_permille: 50,
        daily_chance: 0.0,
        shift_multiplier: 1.0,
        mood_penalty: 0.0,
        concern_strength: 0.0,
        concern_build_days: 1,
        satisfaction_loss_per_day: 0.0,
        need_decay: [1.0; terri_core::NEED_COUNT],
        sleep_length: 1.0,
        extra_walk_ticks: 0,
        activity_multipliers: Vec::new(),
        stay_home_severity: 0.5,
        admin_give: false,
    }
}

/// Makes [`sick_day_kind`] `pack`'s only illness kind.
pub fn with_sick_day_kind(pack: &mut ContentPack) {
    pack.illness.kinds = vec![sick_day_kind()];
}

/// The knobs the simulation actually runs on, read from the same content
/// the shipped pack carries rather than restated as a literal.
///
/// This is what a test asserting "the losing candidate still clears the
/// action threshold" must compare against. Hardcoding `0.05` there would
/// leave the test green while silently no longer testing the real
/// threshold, from the first time anybody tunes it.
pub fn tuning() -> terri_data::Tuning {
    let mut tuning = terri_data::pack().tuning;
    // Finite-cap fixtures continue to exercise refusal and displacement.
    tuning.max_queued_intents = 10;
    tuning
}

/// A sim reading `content` instead of the shipped pack.
///
/// The PRNG is reseeded from `content` as well, because `Sim::new` seeds
/// it from the SHIPPED pack and selection draws from it. Without this a
/// fixture that set its own `rng_seed` would be silently ignored, and a
/// test written around a specific draw would be testing the shipped seed
/// while claiming to test its own.
pub fn sim_with(width: usize, height: usize, content: &'static ContentPack) -> Sim {
    let mut sim = Sim::new_with_lot(width, height);
    sim.world_mut().insert_resource(Content(content));
    sim.world_mut()
        .insert_resource(SimRng::from_seed(content.tuning.rng_seed));
    sim
}

/// A custom test world that explicitly draws the pack's portal rows.
///
/// Most fixture worlds are blank rooms and must not inherit a door merely
/// because their content catalog was cloned from the shipped pack. Tests about
/// portal presentation opt in through this constructor. Simulation routing
/// continues to read the fingerprinted content in every constructor.
pub fn sim_with_portals(width: usize, height: usize, content: &'static ContentPack) -> Sim {
    let mut authored = content.clone();
    authored.lot.width = width as u32;
    authored.lot.height = height as u32;
    authored.lot.house = (width as u32, height as u32);
    authored.lot.walls.clear();
    authored.lot.wall_edges.clear();
    authored.lot.placements.clear();
    let content = Box::leak(Box::new(authored));
    let mut sim = Sim::new_from_lot_and_content(&content.lot, Content(content));
    sim.world_mut()
        .insert_resource(SimRng::from_seed(content.tuning.rng_seed));
    sim.world_mut()
        .insert_resource(ActivePortals::from_content(content));
    sim
}

/// The rate `decay_needs` actually drains `need` at, read from the same
/// content the simulation reads rather than restated as a literal.
///
/// Spawning one tick's worth above a level is how several tests arrange
/// for scoring to see an exact number: decay runs immediately before
/// selection. Every need decays from Task 7 onward, so a test that pins
/// two needs to the same post-tick level has to offset both, each by its
/// own rate - the rates are deliberately all different.
pub fn decay_per_tick(need: NeedId) -> f32 {
    terri_data::pack().decay_per_tick[need.index()]
}

/// A shipped object as a component, by its `content/objects.toml` id.
///
/// Tests that are about the simulation rather than about scoring use
/// real content on purpose, so they pin behaviour the game actually has.
pub fn shipped_object(id: &str) -> SmartObject {
    SmartObject(
        terri_data::pack()
            .find(id)
            .unwrap_or_else(|| panic!("content/objects.toml declares no '{id}'")),
    )
}

/// The shipped fridge as a component.
pub fn shipped_fridge() -> SmartObject {
    shipped_object("fridge")
}

/// Isolate legacy payout tests from the separate mood contribution.
pub fn disable_mood_satisfaction(sim: &mut Sim) {
    let content = sim.world().resource::<Content>().0;
    if content.tuning.satisfaction_mood_per_tick == 0.0 {
        return;
    }
    let mut pack = content.clone();
    pack.tuning.satisfaction_mood_per_tick = 0.0;
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
}

/// Source-world fixture for published positional formats. Current actions must not leak into it.
pub(crate) fn pre_books_sim() -> Sim {
    let content = Content::pre_books();
    let seed = content.0.tuning.rng_seed;
    Sim::new_household_with_content(content, seed)
}

/// Affinity migration consumes one restored random draw per person and kind.
pub(crate) fn after_affinity_migration(snapshot: &terri_core::SaveSnapshotV5) -> SimRng {
    let mut rng = snapshot.world.rng.clone();
    if snapshot.affinities.is_none() {
        let people = snapshot
            .world
            .entities
            .iter()
            .filter(|entity| entity.agent)
            .count();
        for _ in 0..people * terri_data::pack().affinities.len() {
            rng.next_f32();
        }
    }
    rng
}

/// Author an explicit indoor perimeter for tests whose rule requires a room.
pub(crate) fn enclose(sim: &mut Sim) {
    use terri_core::layout::{EdgeAxis, SavedLayout, WallEdge};
    let grid = sim.world().resource::<terri_core::TileGrid>();
    let (width, height) = (grid.width() as u32, grid.height() as u32);
    let mut edges = sim.world().resource::<SavedLayout>().edges().to_vec();
    for x in 0..width {
        for y in [0, height] {
            edges.push(WallEdge {
                axis: EdgeAxis::Horizontal,
                x,
                y,
                doorway: false,
            });
        }
    }
    for y in 0..height {
        for x in [0, width] {
            edges.push(WallEdge {
                axis: EdgeAxis::Vertical,
                x,
                y,
                doorway: false,
            });
        }
    }
    edges.sort_by_key(|e| (e.axis as u8, e.y, e.x));
    edges.dedup_by_key(|e| (e.axis as u8, e.y, e.x));
    sim.world_mut()
        .insert_resource(SavedLayout::EdgeWallsV1 { edges });
    crate::rooms::initialize(sim.world_mut()).unwrap();
    assert!(!sim
        .world()
        .resource::<crate::rooms::RoomMap>()
        .topology
        .components
        .is_empty());
}

/// Assert complete current admission without changing the live fixture.
pub(crate) fn assert_current_admission(sim: &Sim) {
    let before = sim.current_v19_view();
    let restored = crate::save::v38::restore(
        before.0.clone(),
        sim.world().resource::<Content>().0,
        crate::save::Carried::for_load(sim.world()),
    )
    .expect("fixture must admit its complete current snapshot");
    assert_eq!(restored.current_v19_view(), before);
    assert_eq!(restored.world_hash(), sim.world_hash());
}

/// Exercise a construction command with the same explicit review lifecycle as
/// the player. Test layouts may deliberately make an object inaccessible.
pub(crate) fn reviewed_command(sim: &mut Sim, command: terri_core::SimCommand) {
    sim.begin_build().expect("coherent construction fixture");
    sim.world_mut()
        .resource_mut::<terri_core::CommandQueue>()
        .push(command);
    sim.flush_commands();
    assert_eq!(
        sim.take_build_error(),
        None,
        "construction command must be valid"
    );
    let review = sim
        .prepare_build_commit(crate::rooms::RoomChoices::default())
        .expect("reviewable construction fixture");
    sim.commit_build_with_access_ack(review.token).unwrap();
    sim.end_build().unwrap();
}

/// `bills` with every charge at zero, so no bill is ever issued ([WB-bills]
/// in `docs/specs/2026-10-18-wages-and-bills.md`: a zero bill is not issued).
/// For tests about pay alone, whose Funds must move only with pay.
pub(crate) fn free_bills(bills: &terri_data::BillsTuning) -> terri_data::BillsTuning {
    let free = |kind: &terri_data::BillKind| terri_data::BillKind {
        water_cents: 0,
        electricity_cents: 0,
        ..kind.clone()
    };
    terri_data::BillsTuning {
        rent_base_cents: 0,
        rent_indoor_tile_cents: 0,
        rent_outdoor_tile_cents: 0,
        electricity_base_cents: 0,
        water_base_cents: 0,
        transportation_base_cents: 0,
        commute_cents: 0,
        uses: bills.uses.iter().map(free).collect(),
        daily: bills.daily.iter().map(free).collect(),
        ..bills.clone()
    }
}

/// The career content and search exactly as they were before issue 296
/// (`docs/specs/2026-10-18-shifts-and-careers.md`, [WS-determinism]): `pack`
/// cut back to its first three paths and twelve rows, every row holding its
/// standard shift alone, every shift sleep offset at 0 and the search
/// temperature at 0, the best-fit rule. Pull request 303's pinned run keeps
/// main's values under it.
pub(crate) fn pre_shift_careers(pack: &ContentPack) -> &'static ContentPack {
    let mut pack = pack.clone();
    pack.careers.truncate(12);
    pack.career_paths.truncate(3);
    for job in &mut pack.careers {
        job.shifts.clear();
        job.standard_weight = 1;
    }
    pack.tuning.shift_sleep_offset_day = 0;
    pack.tuning.shift_sleep_offset_early = 0;
    pack.tuning.shift_sleep_offset_late = 0;
    pack.tuning.shift_sleep_offset_night = 0;
    pack.tuning.career_search_temperature = 0.0;
    // Issue 309: the runs this serves were published before workers could
    // be late for a critical need or were relieved of Bladder at work, so
    // they keep leaving on time with no relief, as a pack published before
    // those knobs reconstructs.
    pack.tuning.work_lateness_limit_ticks = 0;
    pack.tuning.work_bladder_relief_threshold = 0.0;
    Box::leak(Box::new(pack))
}

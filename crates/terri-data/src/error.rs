use std::fmt;

/// Every way content can be invalid.
///
/// These messages are read by whoever just broke the build, usually
/// somebody editing TOML rather than Rust, so each one names the
/// offending id and enough surrounding context to find the line. Vague
/// wording here is the difference between a five-second fix and a
/// confused half hour.
#[derive(Debug, PartialEq)]
pub enum ContentError {
    InvalidBookContent {
        context: String,
        reason: String,
    },
    InvalidTopicContent {
        context: String,
        reason: String,
    },
    InvalidHierarchy {
        context: String,
        reason: String,
    },
    InvalidSleepPlaces {
        object: String,
        reason: String,
    },
    InvalidDomesticTuning,
    InvalidAutonomyTuning,
    InvalidWeatherTuning,
    InvalidNeedInteractionTuning,
    EmptyObjectText {
        object: String,
        field: &'static str,
    },
    UnknownNeed {
        object: String,
        interaction: String,
        need: String,
    },
    /// `needs.toml` names something that is not a `NeedId` variant.
    UnknownDeclaredNeed {
        need: String,
    },
    /// `needs.toml` declares the same need twice. It is a list rather
    /// than a table, so serde cannot reject this on its own.
    DuplicateDeclaredNeed {
        need: String,
    },
    /// A `NeedId` variant that `needs.toml` does not declare. Without
    /// this the need would exist in Rust, decay at whatever the tuning
    /// table happened to hold for it, and be invisible in content.
    MissingDeclaredNeed {
        need: String,
    },
    /// `tuning.toml`'s `[decay_per_tick]` table has no rate for a need
    /// `needs.toml` declares.
    ///
    /// A missing rate is not a rate of zero: the compile step seeds the
    /// table with `NaN`, and a `NaN` decay rate poisons that need's level
    /// on the first tick with nothing pointing back at the content.
    MissingNeedDecay {
        need: String,
    },
    /// `tuning.toml`'s `[decay_per_tick]` table gives a rate for a name
    /// that is not a `NeedId` variant. There is no duplicate counterpart:
    /// the table is a map, so a repeated key is a TOML parse error before
    /// this module sees it.
    UnknownNeedDecay {
        need: String,
    },
    DuplicateObjectId {
        id: String,
    },
    DuplicateInteractionId {
        object: String,
        id: String,
    },
    ZeroDuration {
        object: String,
        interaction: String,
    },
    ZeroSlots {
        object: String,
        interaction: String,
    },
    /// An interaction whose `label` is present but blank, or is nothing but
    /// whitespace.
    ///
    /// The same silent-nothing shape as [`ContentError::ZeroSlots`] carried
    /// into the UI: the right-click flyout builds one row per interaction, so
    /// a blank label is a clickable row of empty space. It still directs the
    /// sim when picked, which makes it worse than a missing row - the player
    /// sees a gap in the menu and the game responds to it.
    ///
    /// Unreachable by omitting the field, because omitting it falls back to
    /// the interaction's `id`. This fires only on an author who typed
    /// `label = ""`.
    EmptyInteractionLabel {
        object: String,
        interaction: String,
    },
    /// An interaction whose whole sampled length sits at or below
    /// `min_interaction_ticks`, so the floor sets its duration instead of its
    /// content, `duration_variance` does nothing for it, and it delivers
    /// `floor / duration_ticks` times what it advertises.
    ///
    /// A **cross-file** rule: it needs `content/objects.toml` and
    /// `content/tuning.toml` together, which is why it is checked after both
    /// have compiled rather than beside the other per-interaction rules.
    ClippedDuration {
        object: String,
        interaction: String,
        duration_ticks: u32,
        /// The smallest `duration_ticks` that escapes the floor, which is
        /// `min_interaction_ticks / (1 - duration_variance)` rounded up.
        minimum: u32,
        floor: u32,
        variance: f32,
    },
    NonFiniteValue {
        context: String,
    },
    NegativeValue {
        context: String,
    },
    EmptyLot {
        width: u32,
        height: u32,
    },
    WallOutOfBounds {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    MixedWallArchitecture,
    WallEdgeOutOfBounds {
        axis: terri_core::layout::EdgeAxis,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    DuplicateWallEdge {
        axis: terri_core::layout::EdgeAxis,
        x: u32,
        y: u32,
    },
    FootprintSpansWallEdge {
        object: String,
        axis: terri_core::layout::EdgeAxis,
        x: u32,
        y: u32,
    },
    /// Coordinates are the authored `f32` pair, not the tile, because
    /// that is what the author has to go and edit. They are always
    /// finite here: a non-finite coordinate is rejected earlier as a
    /// [`ContentError::NonFiniteValue`], which also keeps this variant's
    /// derived `PartialEq` from having to reason about NaN.
    PlacementOutOfBounds {
        object: String,
        x: f32,
        y: f32,
        width: u32,
        height: u32,
    },
    /// Coordinates are the TILE here, not the authored pair, because the
    /// tile is the thing that collides with the wall and it is not
    /// obvious from an `f32` which tile that is.
    PlacementOnWall {
        object: String,
        x: u32,
        y: u32,
    },
    /// A `footprint` with a zero dimension. Not in [F5]'s three rules and
    /// added anyway, because it is the same silent-nothing shape as
    /// [`ContentError::EmptyLot`] one layer down: an object occupying no
    /// tiles has an empty adjacency set, so `find_path_adjacent` finds
    /// nowhere to stand, scoring treats the object as unavailable, and the
    /// object simply is furniture nobody ever uses. It is also what makes
    /// the rectangle arithmetic below safe to write without saturating
    /// subtraction.
    ZeroFootprint {
        object: String,
        width: u32,
        depth: u32,
    },
    /// [F5] rule 2, first half: part of an object's footprint is off the lot.
    ///
    /// The tile is the OFFENDING one rather than the placement's origin,
    /// which is the whole reason this is not
    /// [`ContentError::PlacementOutOfBounds`]: an object placed legally at
    /// `(12, 7)` whose 3x1 footprint runs off a 14-wide lot has an origin
    /// that is perfectly in bounds, and reporting that coordinate would send
    /// the author looking at the wrong number. Silent otherwise: the object
    /// draws fine and the tiles outside the lot are simply gone.
    FootprintOutOfBounds {
        object: String,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// [F5] rule 2, second half: part of an object's footprint sits on a
    /// wall tile.
    ///
    /// Distinct from [`ContentError::PlacementOnWall`] for the same reason as
    /// above - that one names the tile the author typed, this one names a
    /// tile the author has to derive - and equally silent: the wall wins, so
    /// the object loses a tile it believes it has.
    FootprintOnWall {
        object: String,
        x: u32,
        y: u32,
    },
    /// [F5] rule 1: two objects' footprints claim the same tile.
    ///
    /// **The rule the whole feature was asked for.** Both objects are named
    /// because either could be the one in the wrong place, and neither is
    /// identifiable from the tile alone. `first` is whichever is declared
    /// earlier in `lot.toml`, so the message is stable rather than depending
    /// on iteration order.
    FootprintsOverlap {
        first: String,
        second: String,
        x: u32,
        y: u32,
    },
    /// [F5] rule 3, first half: an object with no walkable tile beside it.
    ///
    /// The tile is the object's ORIGIN, because with nothing beside it there
    /// is no more specific tile to name. Runtime already handles this -
    /// `find_path_adjacent` returns `None` and scoring treats the object as
    /// unavailable - and that is exactly the problem: the sim looks alive and
    /// simply never uses the thing, for as long as the lot exists.
    NoWalkableApproach {
        object: String,
        x: u32,
        y: u32,
    },
    /// [F5] rule 3, second half, and the rule that pays for [F3]: a tile
    /// beside an object is walkable but **cut off** from the rest of the lot.
    ///
    /// Blocking footprint tiles makes an object placed in a doorway able to
    /// seal a room. The flood fill starts from `root`, the first walkable
    /// tile in the lot, so a failure means the named approach tile and `root`
    /// are in different regions - which is reported as the object's problem
    /// because an object is what the author can move.
    UnreachableApproach {
        object: String,
        x: u32,
        y: u32,
        root_x: u32,
        root_y: u32,
    },
    UnknownPlacedObject {
        object: String,
    },
    /// An object names a sprite the atlas manifest does not hold. The
    /// same dangling-reference shape as [`ContentError::UnknownNeed`] and
    /// [`ContentError::UnknownPlacedObject`], across one more file.
    UnknownSprite {
        object: String,
        sprite: String,
    },
    /// The atlas has no sprite for a sim. Nothing in `content/` names it,
    /// so a designer cannot cause this; regenerating the atlas from a
    /// `assets/sprites/gen/` that had dropped the sprite can.
    MissingSimSprite {
        sprite: String,
    },
    /// Weighted selection divides by the temperature, so zero is a
    /// division by zero and a negative one inverts the whole
    /// distribution: the least urgent option would become the most
    /// likely.
    ///
    /// The value is always finite, because `compile_tuning` checks
    /// finiteness before this range, which also keeps this variant's
    /// derived `PartialEq` from having to reason about NaN. Same
    /// reasoning as [`ContentError::PlacementOutOfBounds`].
    NonPositiveTemperature {
        value: f32,
    },
    /// A floor of zero ticks is not a short interaction; it is an
    /// interaction that can complete on the tick it starts, which reads
    /// as a sim teleporting through an action.
    ZeroInteractionFloor,
    /// `need_fill_max_ticks` is below `min_interaction_ticks` or above 1440.
    /// A fill limit under the floor every use already has could never bind,
    /// and one over a day would let a bathroom use hold a room indefinitely.
    NeedFillMaxTicksOutOfRange {
        value: u32,
        floor: u32,
    },
    HabituationPerUseOutOfRange {
        value: f32,
    },
    NonPositiveHabituationDecay {
        value: f32,
    },
    HabituationFloorOutOfRange {
        value: f32,
    },
    /// [OD-content]: an overdoing knob outside its range, named by `key`.
    /// Each rule guards a value that would fail quietly: a maximum of 1
    /// leaves no room to overdo anything, a threshold below 1 charges mood
    /// for ordinary appeal-level repetition, a sickness threshold outside
    /// the overdoing range is never reached or reached before overdoing, and
    /// a negative penalty pays mood for repetition.
    InvalidOverdoingTuning {
        key: &'static str,
    },
    /// Zero attempts is not "wander less"; it is a sim that can never
    /// roll a destination and therefore never wanders at all, which is
    /// exactly the standing-still behaviour [D-5] exists to remove -
    /// and it would look like the feature had simply not been built.
    ZeroWanderAttempts,
    /// A radius of zero excludes both the starting tile and every non-empty
    /// path, so every idle wander would fail without an error at runtime.
    ZeroWanderRadius,
    /// The candidate square is `2 * radius + 1` tiles wide. Values above
    /// `i32::MAX` cannot represent that diameter as a 32-bit WebAssembly
    /// `usize` or as the simulation RNG's `u32` range.
    WanderRadiusTooLarge {
        value: u32,
    },
    /// Variance is a FRACTION either side of the authored duration. At
    /// 1.0 the lower bound reaches zero, so the floor rather than the
    /// content would decide every duration; above 1.0 it goes negative.
    /// Finite by the time this is reported, as above.
    DurationVarianceOutOfRange {
        value: f32,
    },
    /// A multiplier above 1.0 would make an object somebody else is using
    /// worth MORE than the same object free, which is incoherent rather
    /// than merely extreme; below 0.0 it flips the sign of every
    /// contested score. Both ends of `[0, 1]` are legal and meaningful:
    /// 0.0 is "never wait for a contested object", and 1.0 is "wait for
    /// anything you would have acted on", which is how selection behaved
    /// between the [C3] fix and this knob. Finite by the time this is
    /// reported, as above.
    ContestedScoreMultiplierOutOfRange {
        value: f32,
    },
    /// An idle threshold above the action threshold means a sim wanders
    /// off while something is worth doing. That is incoherent rather
    /// than merely odd: the two knobs answer "is anything worth doing"
    /// and "is nothing worth doing enough that I should mill about", and
    /// in this order the second contradicts the first. Both values are
    /// finite by the time this is reported.
    IdleThresholdAboveAction {
        idle: f32,
        action: f32,
    },
    /// Retained for source compatibility; zero now means unlimited.
    #[allow(dead_code)]
    ZeroQueuedIntents,
    /// A cap of zero on the staging queue is a game that accepts no
    /// player input at all: `SimHandle::enqueue_command` refuses every
    /// command that would take the queue past this, so at zero it
    /// refuses the first one. This is a build failure because the page
    /// would load, the sim would behave, and nothing
    /// the player did would reach it.
    ZeroQueuedCommands,
    /// Two archetypes with one id: the household resolves by name, so the
    /// second is unreachable and every sim naming it silently gets the
    /// first - two definitions for one fact, resolved by declaration
    /// order nobody chose.
    DuplicateArchetype {
        id: String,
    },
    /// An archetype with a blank description - [CS-personality]. The New
    /// housemate form prints one beside each personality's name.
    EmptyPersonalityDescription {
        id: String,
    },
    /// An archetype's `drain` or `satisfaction` map names a need rustc
    /// does not know. Same dangling-reference shape as
    /// [`ContentError::UnknownNeed`], one file over.
    UnknownPersonalityNeed {
        archetype: String,
        map: &'static str,
        need: String,
    },
    /// A satisfaction multiplier of zero makes every positive delta on
    /// that need worth nothing TO THIS SIM - the need becomes dynamically
    /// unsatisfiable for one person, which is [C2] with a face on it, and
    /// `every_declared_need_can_be_satisfied_by_some_interaction` is
    /// static and cannot see it. Drain multipliers may be zero - a need
    /// that never drains is a placid trait, not a trap - which is why the
    /// two maps have different floors.
    NonPositiveSatisfaction {
        archetype: String,
        need: String,
        value: f32,
    },
    /// A disposition names an object `objects.toml` does not declare.
    UnknownDispositionObject {
        archetype: String,
        object: String,
    },
    /// A disposition names an interaction its object does not offer.
    /// Reported separately from the object case because the fixes are
    /// different edits: one is a typo in an object id, the other is
    /// usually an interaction renamed after the archetype was written.
    UnknownDispositionInteraction {
        archetype: String,
        object: String,
        interaction: String,
    },
    /// One archetype declares two weights for one interaction. Ambiguous
    /// rather than merely redundant: nothing says which wins, and the
    /// answer would be declaration order nobody chose.
    DuplicateDisposition {
        archetype: String,
        object: String,
        interaction: String,
    },
    /// A household member names an archetype `personalities.toml` does
    /// not declare.
    UnknownArchetype {
        sim: String,
        archetype: String,
    },
    /// A sim with no name renders a blank needs-panel header and a blank
    /// row in every future UI that lists the household. Same
    /// silent-nothing shape as a blank interaction label.
    ///
    /// Carries the POSITION rather than the name, because the name is
    /// what is missing: every other household error points at its sim by
    /// name, and this is the one mistake where that pointer is blank.
    EmptySimName {
        index: usize,
    },
    /// M1 promises a household of up to six. Accepting a seventh member
    /// would create content the normal player HUD cannot represent and
    /// quietly turn the roadmap ceiling into decorative prose.
    TooManyHouseholdMembers {
        count: usize,
        max: usize,
    },
    /// A household member spawns outside the lot.
    SpawnOutOfBounds {
        sim: String,
        x: f32,
        y: f32,
        width: u32,
        height: u32,
    },
    /// A household member spawns inside a wall or a footprint. Movement
    /// paths FROM the sim's tile, so a sim born in a blocked tile can
    /// never leave it: every neighbour expansion starts from a tile the
    /// grid says nothing can stand on.
    SpawnOnBlockedTile {
        sim: String,
        x: u32,
        y: u32,
    },
    /// A household member spawns on a walkable tile that is cut off from
    /// the rest of the lot - born in a sealed pocket, able to starve and
    /// not to leave. Same flood fill as
    /// [`ContentError::UnreachableApproach`], same root.
    SpawnUnreachable {
        sim: String,
        x: u32,
        y: u32,
        root_x: u32,
        root_y: u32,
    },
    /// A starting need names a need rustc does not know.
    UnknownStartingNeed {
        sim: String,
        need: String,
    },
    /// A starting need outside `[0, 100]`. Clamping silently would hide
    /// an authoring typo - `hunger = 620.0` for `62.0` - behind a sim
    /// that merely behaves oddly for its first sim-day.
    StartingNeedOutOfRange {
        sim: String,
        need: String,
        value: f32,
    },
    /// `relationship_gain_per_talk` outside `[0, 1]`. Same contract as
    /// [`ContentError::HabituationPerUseOutOfRange`]: 0 legally disables
    /// the mechanic, above 1 saturates a friendship in one conversation.
    RelationshipGainOutOfRange {
        value: f32,
    },
    /// A `resale_fraction` outside `[0, 1]` - [SL-pay]. Above 1 a sale pays
    /// more than the purchase cost; below 0 it charges for selling.
    ResaleFractionOutOfRange {
        value: f32,
    },
    /// A zero or negative relationship decay - the one-way-ratchet rule
    /// [`ContentError::NonPositiveHabituationDecay`] states, applied to
    /// relationships.
    NonPositiveRelationshipDecay {
        value: f32,
    },
    /// `relationship_delta_scale` outside `[0, 1]`. The multiplier is
    /// `1 + relationship * scale` with relationships in `-1..=1`, so a
    /// scale above 1 lets a bad relationship turn a social BENEFIT
    /// negative - a cost nobody authored, of the [S2]-violating kind.
    RelationshipDeltaScaleOutOfRange {
        value: f32,
    },
    /// A placement's `facing` is not one of the kit's four. Caught
    /// before sprite lookup so a typo reads as a typo rather than as a
    /// missing atlas entry.
    UnknownFacing {
        object: String,
        facing: String,
    },
    /// A placement's facing resolves to a sprite the atlas does not
    /// hold - legal facing, unimported art. The atlas imports variants
    /// as the lot needs them rather than all four of everything, so
    /// this is the error that says which import is missing.
    FacingSpriteMissing {
        object: String,
        facing: String,
        sprite: String,
    },
    /// `social.toml` declares the same interaction twice. Own variants
    /// rather than the object family's, so the message points at the
    /// file that actually contains the mistake - the same reason the
    /// household has `SpawnOutOfBounds` instead of reusing
    /// `PlacementOutOfBounds`.
    DuplicateSocialInteraction {
        id: String,
    },
    /// The build script handed `compile` a different number of clip lengths
    /// than `voice.toml` declares clips.
    ///
    /// Not reachable from content alone: it means the caller paired the two
    /// lists wrongly. It is an error rather than an assertion because the
    /// two come from different places - a TOML file and a directory of WAVs -
    /// and a silent zip would drop the tail of whichever list is longer,
    /// giving every clip after the mismatch somebody else's duration.
    VoiceClipTickMismatch {
        clips: usize,
        ticks: usize,
    },
    /// `voice.toml` declares the same clip twice. A duplicate would appear
    /// twice in the draw, making that clip likelier than the rest for no
    /// reason anybody could see in the file.
    DuplicateVoiceClip {
        clip: String,
    },
    /// The two shortest voice clips together fall below the interaction
    /// floor, so the shortest conversation the draw can make is shorter than
    /// every other action in the game is allowed to be.
    VoicePairBelowFloor {
        ticks: u32,
        floor: u32,
    },
    /// `voice.toml` declares a clip with a blank id. It names no file, so
    /// nothing can play it.
    BlankVoiceClipId,
    /// A clip whose WAV holds less than one whole tick of audio.
    ///
    /// A conversation's length is the sum of two clips, so a zero-length clip
    /// makes a conversation shorter than the interaction floor guarantees for
    /// every other action - and two of them would make one that lasts no time
    /// at all.
    EmptyVoiceClip {
        clip: String,
    },
    /// A social interaction with a duration of 0 - the same silent
    /// nothing as [`ContentError::ZeroDuration`], on the social file.
    SocialZeroDuration {
        interaction: String,
    },
    /// A social interaction with 0 slots - reserved space that reserves
    /// nothing, as [`ContentError::ZeroSlots`] explains for objects.
    SocialZeroSlots {
        interaction: String,
    },
    /// A social interaction with a blank label. Nothing renders social
    /// labels yet - the flyout is built from an object's interactions -
    /// but the rule mirrors [`ContentError::EmptyInteractionLabel`] so
    /// that the day a social menu exists, blank rows are already
    /// unrepresentable rather than newly discovered.
    SocialEmptyLabel {
        interaction: String,
    },
    /// A social interaction advertises a need `needs.toml` does not
    /// declare - the same rule as [`ContentError::UnknownNeed`], against
    /// the social file.
    SocialUnknownNeed {
        interaction: String,
        need: String,
    },
    /// A social interaction shorter than the interaction floor allows -
    /// the same three silent lies [`ContentError::ClippedDuration`]
    /// documents, on the social file.
    ClippedSocialDuration {
        interaction: String,
        duration_ticks: u32,
        minimum: u32,
        floor: u32,
        variance: f32,
    },
    /// An interaction tag that is blank once trimmed. A tag exists to be
    /// matched against hobbies and traits, and an empty one can only
    /// match an empty hobby - a pair of typos agreeing with each other,
    /// which is exactly the silent-nothing shape [D9] rejects at build
    /// time. `owner` is the object id, or `social.toml` for the social
    /// vocabulary, so the message names the file that holds the mistake.
    EmptyActivityTag {
        owner: String,
        interaction: String,
    },
    /// An interaction whose completion satisfaction is negative. Content
    /// can never write the second axis DOWNWARD - [S1] routes every
    /// downward write through neglect and conditions, where the player
    /// can see why - so a negative yield here is either a typo or a
    /// mechanic being smuggled in through the wrong door.
    NegativeSatisfaction {
        owner: String,
        interaction: String,
        satisfaction: f32,
    },
    EmptyActionSocketId {
        object: String,
    },
    DuplicateActionSocketId {
        object: String,
        socket: String,
    },
    UnknownActionSocketFacing {
        object: String,
        socket: String,
        facing: String,
    },
    ActionSocketOutsideFootprint {
        object: String,
        socket: String,
        x: f32,
        y: f32,
    },
    /// A present `visual` table omitted a field required by its action.
    IncompleteVisual {
        owner: String,
        interaction: String,
        field: &'static str,
    },
    /// An action outside the compiled presentation vocabulary.
    UnknownVisualAction {
        owner: String,
        interaction: String,
        action: String,
    },
    /// An anchor outside the compiled presentation vocabulary.
    UnknownVisualAnchor {
        owner: String,
        interaction: String,
        anchor: String,
    },
    /// A facing rule outside the compiled presentation vocabulary.
    UnknownVisualFacing {
        owner: String,
        interaction: String,
        facing: String,
    },
    UnknownVisualSocket {
        owner: String,
        interaction: String,
        socket: String,
    },
    /// An ordinary object interaction named a sound outside the closed
    /// object-audio vocabulary.
    UnknownSoundAction {
        object: String,
        interaction: String,
        action: String,
    },
    UnknownCompletionSound {
        object: String,
        interaction: String,
        action: String,
    },
    /// An activity indicator outside the compiled presentation vocabulary.
    UnknownActivity {
        owner: String,
        activity: String,
    },
    /// A social interaction cannot name a SmartObject sound source.
    SocialSoundAction {
        interaction: String,
        action: String,
    },
    /// A chain step's present `visual` table omitted a required field.
    IncompleteChainStepVisual {
        chain: String,
        step: usize,
        field: &'static str,
    },
    /// A chain-step action outside the compiled presentation vocabulary.
    UnknownChainStepVisualAction {
        chain: String,
        step: usize,
        action: String,
    },
    /// A chain-step anchor outside the compiled presentation vocabulary.
    UnknownChainStepVisualAnchor {
        chain: String,
        step: usize,
        anchor: String,
    },
    /// A chain-step facing rule outside the compiled presentation vocabulary.
    UnknownChainStepVisualFacing {
        chain: String,
        step: usize,
        facing: String,
    },
    /// A chain step named a sound outside the closed object-audio vocabulary.
    UnknownChainStepSoundAction {
        chain: String,
        step: usize,
        action: String,
    },
    /// All visual vocabulary members are known, but their combination is not
    /// legal for the owning social interaction, object interaction, or chain
    /// step. The legal matrix is deliberately exact rather than inferred from
    /// gameplay tags or activity codes.
    InvalidVisualContract {
        owner: String,
        activity: String,
        action: String,
        anchor: String,
    },
    /// A household sim loves a tag no interaction in the pack carries.
    /// The hobby could never pay out: the sim would live its whole life
    /// unable to do the thing it loves, with nothing anywhere saying so.
    /// A dangling reference in [D9]'s exact sense, reported against the
    /// sim so the typo is findable in `household.toml`.
    UnknownHobby {
        sim: String,
        hobby: String,
    },
    /// `hobby_multiplier` below 1. A hobby would then pay LESS for being
    /// loved, which silently inverts the mechanic ([E2]); exactly 1 is
    /// the legal way to disable hobbies without touching content.
    HobbyMultiplierBelowOne {
        value: f32,
    },
    /// `at_work_decay_scale` outside `[0, 1]`. Above 1 the office
    /// drains faster than living does - a knob meant to soften the
    /// rabbit hole silently sharpening it - and below 0 a shift would
    /// REFILL needs, making work the best place in the game to be.
    AtWorkDecayScaleOutOfRange {
        value: f32,
    },
    /// `asleep_decay_scale` outside `[0, 1]`. The same two failures as
    /// the knob above and for the same reasons: above 1 a bed drains a
    /// sim faster than being awake does, and below 0 sleeping REFILLS
    /// every need, which makes the bed the only object worth using.
    AsleepDecayScaleOutOfRange {
        value: f32,
    },
    /// `exhaustion_energy` outside the need range `[0, 100]`. Above 100
    /// every sim is exhausted from the first tick and the ramp is a
    /// constant; below 0 it is unreachable and the ramp never fires.
    ExhaustionEnergyOutOfRange {
        value: f32,
    },
    /// A zero `exhaustion_ramp_ticks`. The ramp divides by it.
    ZeroExhaustionRamp,
    /// `exhaustion_bonus` below 1. Below 1 exhaustion would make a bed
    /// LESS attractive the longer a sim went without one, which is the
    /// mechanic inverted by a typo and nothing anywhere saying so.
    ExhaustionBonusBelowOne {
        value: f32,
    },
    /// A curve whose deepest trough, even multiplied by a full
    /// exhaustion ramp, still leaves the sleep drive below neutral.
    ///
    /// That is content in which a sim can be arbitrarily exhausted and
    /// STILL be talked out of bed, forever. It looks like a bug in the
    /// simulation - "why does nobody sleep in the mornings" - and it is
    /// a pair of numbers that never met.
    ExhaustionCannotBeatTheTrough {
        trough: f32,
        bonus: f32,
    },
    /// An empty or whitespace-only `sleep_tag`. An empty tag matches no
    /// interaction, so the sleep drive, the decay scale and the Zzz
    /// bubble would all quietly do nothing, which is the silent-nothing
    /// case [D9] exists to prevent.
    EmptySleepTag,
    /// `neglect_floor` outside the need range `[0, 100]`. Above 100
    /// every need is always neglected and satisfaction bleeds from tick
    /// one, which reads as a broken accumulator rather than a tuning
    /// mistake; below 0 is unreachable but explicitly nonsense.
    NeglectFloorOutOfRange {
        value: f32,
    },
    /// A negative `neglect_bleed_per_tick`, which would make starving a
    /// sim EARN satisfaction - [S1]'s "needs never earn it" broken by a
    /// sign error.
    NegativeNeglectBleed {
        value: f32,
    },
    /// `traits.toml` declares the same trait twice - the same rule as
    /// every other id space.
    DuplicateTrait {
        id: String,
    },
    /// An object priced at zero - [BM-price]. Leave `price` out to keep an
    /// object out of the catalogue instead.
    ZeroPrice {
        object: String,
    },
    /// A trait with a blank label. Unlike an interaction there is no
    /// id-shaped fallback that reads as anything but a bug in a UI's
    /// trait list, so the label is simply required.
    EmptyTraitLabel {
        id: String,
    },
    /// A trait with a blank description. The Traits panel prints one
    /// sentence per trait, and a trait that cannot say what it does is
    /// a row of unexplained jargon - [TL-description].
    EmptyTraitDescription {
        id: String,
    },
    /// An `affinity_loves_from` at or below 1, or an `affinity_hates_to`
    /// outside `[0, 1)` - [TL-affinity]. Either would give one multiplier
    /// two verbs, or call a pull a push.
    AffinityBandOutOfRange {
        field: &'static str,
        value: f32,
    },
    /// A disposition whose multiplier is exactly 1 - [TL-affinity]. It
    /// changes no choice, so its description has nothing true to say.
    DispositionChangesNothing {
        id: String,
    },
    /// A disposition whose description does not open with the verb its
    /// multiplier earns - [TL-affinity]. The Traits panel would tell the
    /// player something the simulation does not do.
    TraitVerbDisagrees {
        id: String,
        verb: &'static str,
        multiplier: f32,
    },
    /// A trait keyed on a tag no interaction carries: a fear of nothing,
    /// a skill at nothing, a condition managed by nothing - [D9]'s
    /// dangling reference, in the trait file's own words.
    TraitAboutNothing {
        id: String,
        tag: String,
    },
    /// A trait missing a number its kind requires; the simulation would
    /// otherwise answer with a default nobody chose.
    MissingTraitField {
        id: String,
        kind: String,
        field: String,
    },
    /// A trait number outside its documented range.
    TraitFieldOutOfRange {
        id: String,
        field: String,
        value: f32,
    },
    /// A trait declaring a number a DIFFERENT kind reads - a statement
    /// the simulation would silently ignore, which is the exact quiet
    /// failure [D9] converts to a build error.
    TraitFieldForWrongKind {
        id: String,
        kind: String,
        field: String,
    },
    /// A kind that is not disposition, capability or condition.
    UnknownTraitKind {
        id: String,
        kind: String,
    },
    /// `skills.toml` declares the same skill id twice. Saves name a skill
    /// by id, so two would be one row with two meanings - [SK-model].
    DuplicateSkill(String),
    /// A skill keyed on a tag no activity carries: practice nobody could
    /// ever gain - [D9]'s dangling reference.
    SkillAboutNothing {
        id: String,
        tag: String,
    },
    /// A skill with no levels or more than 100, or a practice step that is
    /// not finite or outside `(0, 1]`.
    SkillFieldOutOfRange {
        id: String,
        field: &'static str,
    },
    /// A skill with a blank label or description. The Overview sheet
    /// prints both.
    EmptySkillText {
        id: String,
        field: &'static str,
    },
    /// Two skills keyed on one tag. A capability's fumble roll reads the
    /// one skill with its tag, so the second would be practised and never
    /// read - [SK-capability].
    SkillTagShared {
        first: String,
        second: String,
        tag: String,
    },
    /// A skill whose whole ladder, under the tuning's cost and growth,
    /// costs more practice than an f32 can hold - [SK-model].
    SkillLadderOverflows {
        id: String,
    },
    /// `skill_level_cost` not finite or not above 0. A free first level
    /// would put a person past it before any practice.
    SkillLevelCostOutOfRange {
        value: f32,
    },
    /// `skill_level_growth` not finite or below 1. A later level would
    /// cost less than the one before it.
    SkillLevelGrowthBelowOne {
        value: f32,
    },
    /// `objects.toml` declares the same affinity kind id twice. Saves name a
    /// kind by id, so two would be one value with two meanings - [OA-kinds].
    DuplicateAffinityKind(String),
    /// An affinity kind with a blank id or label. The Overview sheet prints
    /// the label, and a save records the id.
    EmptyAffinityText {
        id: String,
        field: &'static str,
    },
    /// An affinity kind whose `reach` is neither `presence` nor `use`.
    UnknownAffinityReach {
        id: String,
        reach: String,
    },
    /// An affinity kind listing an object id no object has.
    AffinityObjectUnknown {
        id: String,
        object: String,
    },
    /// One object listed by two affinity kinds, or twice by one. An object
    /// belongs to at most one kind, so a person has one feeling about it.
    AffinityObjectShared {
        first: String,
        second: String,
        object: String,
    },
    /// An affinity kind covering no object: a feeling about nothing.
    AffinityObjectEmpty {
        id: String,
    },
    /// A `use` affinity kind covering an object with no interaction, which
    /// nobody could ever be seen using - [OA-use].
    UseAffinityWithoutInteractions {
        id: String,
        object: String,
    },
    /// An affinity kind whose `trait_tag` no activity carries, so no
    /// disposition trait could ever set its starting value - [D9]'s
    /// dangling reference.
    AffinityTraitTagAboutNothing {
        id: String,
        tag: String,
    },
    /// An affinity tuning knob outside its range, named by `key` -
    /// [OA-values], [OA-presence] and [OA-use].
    AffinityTuningOutOfRange {
        key: &'static str,
    },
    /// Burnt meals (issue 243): a cooking knob outside its range.
    CookingTuningOutOfRange {
        key: &'static str,
    },
    /// Fights (issue 248): a fight knob outside its range.
    FightTuningOutOfRange {
        key: &'static str,
    },
    /// Land expansion (issue 254): a land knob outside its range.
    LandTuningOutOfRange {
        key: &'static str,
    },
    /// Careers (issue 249): a career knob outside its range.
    CareerTuningOutOfRange {
        key: &'static str,
    },
    /// The admin panel (issue 312, [AP-tuning]): an admin knob outside its
    /// range, named by `key`.
    AdminTuningOutOfRange {
        key: &'static str,
    },
    /// Remembered topic preferences (issue 359): a topic memory knob outside
    /// its range, named by `key`.
    TopicMemoryTuningOutOfRange {
        key: &'static str,
    },
    /// Illness slice 2: `walk_ticks_per_tile` outside 1 to 16.
    WalkTicksPerTileOutOfRange,
    /// Bills (issue 298, [WB-tuning]): a `[bills]` value outside its range,
    /// named by its dotted key, such as `bills.grace_days` or
    /// `bills.uses.shower.water_cents`.
    BillsTuningOutOfRange {
        key: String,
    },
    /// Bills (issue 298, [WB-tuning]): a usage kind whose id or label is
    /// malformed, or whose id names both a use kind and a daily kind.
    InvalidBillKind {
        id: String,
        reason: &'static str,
    },
    /// Bills (issue 298, [WB-usage]): an action, chain step or object whose
    /// `bill_uses` or `bill_daily` names a kind the tables do not define,
    /// names one twice, or sits where no use can be counted.
    InvalidBillMark {
        context: String,
        kind: String,
        reason: &'static str,
    },
    /// Bills (issue 298, [WB-usage]): a usage kind that no action, chain
    /// step or object carries.
    UnusedBillKind {
        kind: String,
    },
    /// A career path with no levels.
    CareerPathWithoutLevels {
        id: String,
    },
    /// A level whose `pay_max` is below its `pay`.
    CareerPayRangeInverted {
        id: String,
    },
    /// A level whose pay or pay_max does not climb from the level below.
    CareerPayBelowThePrevious {
        id: String,
    },
    /// A path naming a trait `traits.toml` does not declare.
    UnknownCareerTrait {
        id: String,
        trait_id: String,
    },
    /// A path naming a skill `skills.toml` does not declare.
    UnknownCareerSkill {
        id: String,
        skill: String,
    },
    /// A trait fit weight outside -1 to 1.
    CareerFitOutOfRange {
        id: String,
        trait_id: String,
    },
    /// A social demand outside 0 to 1.
    CareerSocialDemandOutOfRange {
        id: String,
    },
    /// An `advance_weeks` of 0 or above 52.
    CareerAdvanceWeeksOutOfRange {
        id: String,
    },
    /// A path's `standard_shift` or a shift's `kind` that names no shift
    /// kind ([WS-model] in `docs/specs/2026-10-18-shifts-and-careers.md`).
    UnknownShiftKind {
        id: String,
        kind: String,
    },
    /// A path declaring the same shift id twice.
    DuplicateCareerShift {
        id: String,
        shift: String,
    },
    /// A path shift named `standard`, the id reserved for a level's own.
    ReservedCareerShift {
        id: String,
    },
    /// A level weighting a shift its path does not declare.
    UnknownShiftWeight {
        id: String,
        shift: String,
    },
    /// A shift weight above 1000.
    ShiftWeightOutOfRange {
        id: String,
        shift: String,
    },
    /// A level whose shift weights are all 0, so no shift is offered.
    NoShiftOffered {
        id: String,
    },
    /// A household sim wearing a trait `traits.toml` does not declare.
    UnknownSimTrait {
        sim: String,
        trait_id: String,
    },
    /// A household sim wearing the same trait twice. The `Traits`
    /// component keys state by index with a binary search, so a
    /// duplicate entry would leave one copy stale behind every write.
    DuplicateWornTrait {
        sim: String,
        trait_id: String,
    },
    /// Two careers share an id.
    DuplicateCareer {
        id: String,
    },
    /// A career whose label is empty or whitespace.
    EmptyCareerLabel {
        id: String,
    },
    /// A shift of zero ticks - a job that never happens.
    ZeroShift {
        id: String,
    },
    /// A shift_start at or past day_ticks - the clock never reaches it.
    ShiftStartsPastTheDay {
        id: String,
        shift_start: u32,
        day_ticks: u32,
    },
    /// A shift as long as the day or longer - the sim never lives.
    ShiftLongerThanTheDay {
        id: String,
        shift_ticks: u32,
        day_ticks: u32,
    },
    /// A career energy cost outside the need scale.
    CareerEnergyCostOutOfRange {
        id: String,
        value: f32,
    },
    /// A negative career satisfaction - [E4]'s recorded amendment.
    NegativeCareerSatisfaction {
        id: String,
        value: f32,
    },
    /// A career that works no day of the week - [CAL-careers].
    EmptyWorkingDays {
        id: String,
    },
    /// A career that lists the same working day twice.
    RepeatedWorkingDay {
        id: String,
        day: String,
    },
    /// A working day that is not one of `mon` to `sun`.
    UnknownWorkingDay {
        id: String,
        day: String,
    },
    /// A household sim holding a career `careers.toml` does not declare.
    UnknownSimCareer {
        sim: String,
        career: String,
    },
    /// A zero-tick day - `tick % day_ticks` would divide by zero.
    ZeroDayTicks,
    /// A `first_weekday` past 6 (Sunday) - [CAL-week].
    FirstWeekdayOutOfRange {
        value: u8,
    },
    /// A zero-day season - [SEA-year]: `day / days_per_season` would divide
    /// by zero the first time anything asks the season.
    ZeroDaysPerSeason,
    /// A `first_season` past 3 (Winter) - [SEA-year].
    FirstSeasonOutOfRange {
        value: u8,
    },
    /// A season's yard look outside a lot look's ranges, named by its keys
    /// in `season_yard_looks`, for example `summer` and `hue` - [SEA-yard].
    SeasonLookOutOfRange {
        season: &'static str,
        field: &'static str,
    },
    /// A circadian curve with nothing to interpolate between.
    CircadianTooFewPoints {
        points: usize,
    },
    /// A circadian control point outside the day it describes.
    CircadianPointPastTheDay {
        tick: u32,
        day_ticks: u32,
    },
    /// A negative or non-finite sleep-drive multiplier.
    CircadianNegativeMultiplier {
        tick: u32,
        value: f32,
    },
    /// Circadian control points that do not strictly ascend.
    CircadianPointsOutOfOrder {
        tick: u32,
    },
    /// A front door off the lot.
    FrontDoorOutOfBounds {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    /// An animated front door uses a facing outside the lot-axis vocabulary.
    UnknownFrontDoorFacing {
        facing: String,
    },
    /// An animated front door is not on exactly one lot edge.
    FrontDoorNotOnUniqueEdge {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// An animated front door's facing disagrees with its lot edge.
    FrontDoorFacingMismatch {
        x: u32,
        y: u32,
        facing: String,
        expected: String,
    },
    /// An authored portal landing is outside the lot or not one cardinal step away.
    InvalidFrontDoorEntry {
        door_x: u32,
        door_y: u32,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    /// An animated front door uses a hinge outside the relative vocabulary.
    UnknownFrontDoorHinge {
        hinge: String,
    },
    /// An animated front door names an atlas sprite that does not exist.
    UnknownFrontDoorSprite {
        role: String,
        sprite: String,
    },
    /// A front door inside a wall or a footprint.
    FrontDoorBlocked {
        x: u32,
        y: u32,
    },
    /// The approach and return landing beside an animated front door is blocked.
    FrontDoorEntryBlocked {
        x: u32,
        y: u32,
    },
    /// A front door sealed off from the rest of the lot.
    FrontDoorUnreachable {
        x: u32,
        y: u32,
        root_x: u32,
        root_y: u32,
    },
    /// A household with a worker on a lot that declares no front door.
    CareerWithoutFrontDoor {
        sim: String,
    },
    /// An object role that is empty or whitespace.
    EmptyObjectRole {
        object: String,
    },
    /// An object wearing the same role twice.
    DuplicateObjectRole {
        object: String,
        role: String,
    },
    /// Two chains share an id.
    DuplicateChain {
        id: String,
    },
    /// A chain whose label is empty or whitespace.
    EmptyChainLabel {
        id: String,
    },
    /// A chain advertised by an object nobody declared.
    UnknownChainAdvertiser {
        chain: String,
        object: String,
    },
    /// A chain with no steps - a recipe for nothing.
    EmptyChain {
        id: String,
    },
    /// A chain advertising a need that is not a `NeedId` variant.
    UnknownChainNeed {
        chain: String,
        need: String,
    },
    /// A chain step whose label is empty or whitespace.
    EmptyChainStepLabel {
        chain: String,
        step: usize,
    },
    /// A chain step of zero ticks.
    ZeroChainStepDuration {
        chain: String,
        step: usize,
    },
    /// A chain step whose whole sampled band sits at or below the
    /// interaction floor - `ClippedDuration`'s rule, worded for a
    /// step: "object 'cook_dinner' interaction 'Fetch'" would send
    /// the author hunting objects.toml for a chain.
    ClippedChainStepDuration {
        chain: String,
        step: usize,
        duration_ticks: u32,
        /// The smallest duration that escapes the floor.
        minimum: u32,
        floor: u32,
        variance: f32,
    },
    /// A chain step naming a blank item kind - it would mint an empty
    /// vocabulary entry and make every later hands error unreadable.
    EmptyChainItemKind {
        chain: String,
        step: usize,
    },
    /// A chain step carrying an empty tag.
    EmptyChainStepTag {
        chain: String,
        step: usize,
    },
    /// A chain step at a role no object definition wears - a typo.
    UnknownChainRole {
        chain: String,
        step: usize,
        role: String,
    },
    /// A chain step at a role no PLACED object wears - a kitchen with
    /// no stove. The rule that keeps "a lot where eating is
    /// impossible" unbuildable ([M-3]).
    UnstationedChainRole {
        chain: String,
        step: usize,
        role: String,
    },
    /// A step doing something to the sim's hands that its hands cannot
    /// do: yielding into a full hand, transforming or consuming the
    /// wrong item, or doing two of those at once.
    ChainHandsMismatch {
        chain: String,
        step: usize,
        detail: String,
    },
    /// A chain whose last step leaves the sim still carrying - the
    /// terminal step must consume what is in hand.
    ChainEndsCarrying {
        chain: String,
        item: String,
    },
    /// [RC-content]: the first colourway changes the art, so an object with
    /// no colourway and one in the first would look different.
    FirstColourwayNotAsDrawn {
        colourway: String,
    },
    /// [RC-content]: two colourways share an id, which a save records.
    DuplicateColourway {
        colourway: String,
    },
    /// [RC-content]: a colourway with an empty id or name.
    EmptyColourwayText {
        colourway: String,
    },
    /// [RC-shift]: a colourway's hue, strength or lightness is outside the
    /// range the shader is built for, or is not a number.
    ColourwayOutOfRange {
        colourway: String,
        field: String,
    },
    /// [OS-grow]: the house is empty or larger than the lot it stands in.
    HouseOutsideLot {
        width: u32,
        height: u32,
        lot_width: u32,
        lot_height: u32,
    },
    /// [OS-grow]: a line between a house tile and a yard tile holds neither a
    /// wall nor a doorway, so the house is open to the yard.
    HouseNotClosed {
        axis: terri_core::layout::EdgeAxis,
        x: u32,
        y: u32,
    },
    /// [CS-command]: `housemate_name_max_chars` outside 1 to 256, so a name
    /// would be empty or could pass the loader's limit on saved text.
    HousemateNameLimitOutOfRange {
        value: u32,
    },
    /// [CS-command]: `housemate_max_traits` is 0, so a newcomer could wear
    /// nothing from the library.
    HousemateTraitLimitIsZero,
    /// [OS-daylight]: `interior_daylight_shade` outside `[0, 0.5]`: above a
    /// half a room the sky cannot reach would fall below the 0.42 legibility
    /// floor at noon ([ML-a11y]), and below 0 it would be brighter than the
    /// yard.
    DaylightShadeOutOfRange {
        value: f32,
    },
    /// [OS-daylight]: `daylight_reach_per_tile` outside `(0, 1]`: at 0 the
    /// sky would reach every room undimmed, and past 1 it would not get
    /// past the doorway.
    InvalidMortalityTuning,
    InvalidMoodTuning,
    InvalidCompanyMoodTuning,
    InvalidHobbyMoodTuning,
    InvalidIllnessTuning,
    InvalidInterpersonalTuning,
    InvalidNeedMoodTuning,
    InvalidSharedActivity {
        owner: String,
        interaction: String,
    },
    DaylightReachOutOfRange {
        value: f32,
    },
    /// [FL-content]: a floor covering in `content/lot.toml` has no name, so
    /// the Floors tool would offer a blank button.
    EmptyCoveringName,
    /// [FL-content]: two floor coverings share a name, so the tool would
    /// offer the same word twice for different floors.
    DuplicateCoveringName {
        name: String,
    },
    /// [OS-yard], [OS-street]: the yard's or the street's look has a number
    /// outside a colourway's range.
    LookOutOfRange {
        look: String,
        field: String,
    },
    /// [OS-door]: a front door on no edge of the lot that does not stand on
    /// the house's outside wall facing south-east across a doorway onto yard.
    FrontDoorNotOutside {
        x: u32,
        y: u32,
    },
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContentError::InvalidHierarchy { context, reason } => write!(f, "{context}: {reason}"),
            ContentError::InvalidBookContent { context, reason } => write!(f, "{context}: {reason}"),
            ContentError::InvalidTopicContent { context, reason } => write!(f, "{context}: {reason}"),
            ContentError::InvalidSleepPlaces { object, reason } => write!(
                f, "object '{object}' has invalid sleep places: {reason}"
            ),
            ContentError::InvalidDomesticTuning => write!(f, "domestic tuning has an invalid probability, need threshold or work rate"),
            ContentError::UnknownNeed {
                object,
                interaction,
                need,
            } => write!(
                f,
                "object '{object}' interaction '{interaction}' advertises unknown need '{need}'"
            ),
            ContentError::UnknownDeclaredNeed { need } => {
                write!(f, "needs.toml declares unknown need '{need}'")
            }
            ContentError::DuplicateDeclaredNeed { need } => {
                write!(f, "needs.toml declares '{need}' more than once")
            }
            ContentError::MissingDeclaredNeed { need } => {
                write!(f, "needs.toml does not declare '{need}'")
            }
            ContentError::MissingNeedDecay { need } => {
                write!(
                    f,
                    "tuning.toml's [decay_per_tick] is missing a rate for '{need}'"
                )
            }
            ContentError::UnknownNeedDecay { need } => {
                write!(
                    f,
                    "tuning.toml's [decay_per_tick] gives a rate for unknown need '{need}'"
                )
            }
            ContentError::EmptyObjectText { object, field } => {
                write!(f, "object '{object}' has empty {field} text")
            }
            ContentError::DuplicateObjectId { id } => {
                write!(f, "duplicate object id '{id}'")
            }
            ContentError::DuplicateInteractionId { object, id } => {
                write!(
                    f,
                    "object '{object}' declares interaction '{id}' more than once"
                )
            }
            ContentError::ZeroDuration {
                object,
                interaction,
            } => write!(
                f,
                "object '{object}' interaction '{interaction}' has duration_ticks of 0; must be at least 1"
            ),
            ContentError::ZeroSlots {
                object,
                interaction,
            } => write!(
                f,
                "object '{object}' interaction '{interaction}' has slots of 0; must be at least 1"
            ),
            ContentError::EmptyInteractionLabel {
                object,
                interaction,
            } => write!(
                f,
                "object '{object}' interaction '{interaction}' has a blank \
                 label; the right-click menu would draw a clickable row of \
                 empty space that still directs the sim. Omit the field \
                 entirely to fall back to '{interaction}', or write a label"
            ),
            ContentError::ClippedDuration {
                object,
                interaction,
                duration_ticks,
                minimum,
                floor,
                variance,
            } => write!(
                f,
                "object '{object}' interaction '{interaction}' has duration_ticks of \
                 {duration_ticks}, whose sampled band bottoms out at \
                 {:.1} ticks - at or below min_interaction_ticks of {floor}. \
                 The floor would set its length on every use, duration_variance \
                 of {variance} would do nothing for it, and it would deliver \
                 {:.2}x its advertised deltas because the refill rate is per \
                 content tick. Raise duration_ticks to at least {minimum}, or \
                 lower min_interaction_ticks in tuning.toml",
                *duration_ticks as f32 * (1.0 - variance),
                *floor as f32 / *duration_ticks as f32,
            ),
            ContentError::NonFiniteValue { context } => {
                write!(f, "{context} is not a finite number")
            }
            ContentError::NegativeValue { context } => {
                write!(f, "{context} is negative")
            }
            ContentError::EmptyLot { width, height } => write!(
                f,
                "lot.toml declares a {width}x{height} lot; both dimensions must be at least 1"
            ),
            ContentError::WallOutOfBounds {
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "lot.toml has a wall at ({x}, {y}), outside the {width}x{height} lot"
            ),
            ContentError::MixedWallArchitecture => write!(
                f, "lot.toml must not mix legacy wall tiles and wall edges"
            ),
            ContentError::WallEdgeOutOfBounds { axis, x, y, width, height } => write!(
                f, "lot.toml has a {axis:?} wall edge at ({x}, {y}), outside the interior boundaries of the {width}x{height} lot"
            ),
            ContentError::DuplicateWallEdge { axis, x, y } => write!(
                f, "lot.toml declares the {axis:?} wall edge at ({x}, {y}) more than once"
            ),
            ContentError::FootprintSpansWallEdge { object, axis, x, y } => write!(
                f, "lot.toml places '{object}' so its footprint spans the solid {axis:?} wall edge at ({x}, {y})"
            ),
            ContentError::PlacementOutOfBounds {
                object,
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "lot.toml places '{object}' at ({x}, {y}), outside the {width}x{height} lot"
            ),
            ContentError::PlacementOnWall { object, x, y } => {
                write!(f, "lot.toml places '{object}' on the wall tile ({x}, {y})")
            }
            ContentError::ZeroFootprint {
                object,
                width,
                depth,
            } => write!(
                f,
                "object '{object}' declares a {width}x{depth} footprint; both \
                 dimensions must be at least 1. An object occupying no tiles \
                 has nowhere to stand beside it, so no sim could ever use it"
            ),
            ContentError::FootprintOutOfBounds {
                object,
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "lot.toml places '{object}' so that its footprint covers \
                 ({x}, {y}), outside the {width}x{height} lot. The placement \
                 coordinate is inside the lot; its width or depth is what \
                 runs off the edge"
            ),
            ContentError::FootprintOnWall { object, x, y } => write!(
                f,
                "lot.toml places '{object}' so that its footprint covers the \
                 wall tile ({x}, {y}). The placement coordinate is clear of \
                 the walls; its width or depth is what reaches one"
            ),
            ContentError::FootprintsOverlap {
                first,
                second,
                x,
                y,
            } => write!(
                f,
                "lot.toml places '{first}' and '{second}' so that both \
                 footprints cover the tile ({x}, {y}); move one of them"
            ),
            ContentError::NoWalkableApproach { object, x, y } => write!(
                f,
                "lot.toml places '{object}' at tile ({x}, {y}) with no \
                 walkable tile beside its footprint, so no sim can ever \
                 stand next to it and the object would be scenery"
            ),
            ContentError::UnreachableApproach {
                object,
                x,
                y,
                root_x,
                root_y,
            } => write!(
                f,
                "lot.toml leaves the tile ({x}, {y}) beside '{object}' cut off \
                 from ({root_x}, {root_y}): the lot is split into regions a sim \
                 cannot walk between, so part of the house would never be \
                 used. An object placed in a doorway seals it, because \
                 footprint tiles are impassable"
            ),
            ContentError::UnknownPlacedObject { object } => {
                write!(
                    f,
                    "lot.toml places '{object}', which objects.toml does not declare"
                )
            }
            ContentError::UnknownSprite { object, sprite } => write!(
                f,
                "object '{object}' names sprite '{sprite}', which atlas.toml does not hold"
            ),
            ContentError::MissingSimSprite { sprite } => write!(
                f,
                "atlas.toml has no '{sprite}' sprite, so no sim could be drawn"
            ),
            ContentError::NonPositiveTemperature { value } => write!(
                f,
                "tuning.toml has choice_temperature of {value}; it must be greater than 0 because selection divides by it"
            ),
            ContentError::HabituationPerUseOutOfRange { value } => write!(
                f,
                "habituation_per_use is {value}; must be in [0, 1]. 0 disables                  habituation; above 1 saturates on first use, so an object                  would never be chosen twice"
            ),
            ContentError::NonPositiveHabituationDecay { value } => write!(
                f,
                "habituation_decay_per_tick is {value}; must be strictly                  positive. Zero makes habituation a one-way ratchet, so every                  interaction a sim has performed sinks to the floor and stays                  there and the whole house becomes equally unappealing"
            ),
            ContentError::HabituationFloorOutOfRange { value } => write!(
                f,
                "habituation_floor is {value}; must be in (0, 1]. It is a                  MULTIPLIER, so 1 disables the effect and 0 would make a fully                  habituated interaction permanently worthless"
            ),
            ContentError::InvalidOverdoingTuning { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: habituation_max must be finite and above 1; overdoing_threshold finite, at least 1 and below habituation_max; sick_threshold finite, above overdoing_threshold and at most habituation_max; overdoing_penalty and sick_penalty finite and not negative"
            ),
            ContentError::ZeroInteractionFloor => write!(
                f,
                "tuning.toml has min_interaction_ticks of 0; must be at least 1"
            ),
            ContentError::NeedFillMaxTicksOutOfRange { value, floor } => write!(
                f,
                "need_fill_max_ticks in tuning.toml is {value}; it must be from min_interaction_ticks ({floor}) to 1440"
            ),
            ContentError::ZeroWanderAttempts => write!(
                f,
                "tuning.toml has wander_attempts of 0, so an idle sim could never roll a destination and would never wander; must be at least 1"
            ),
            ContentError::ZeroWanderRadius => write!(
                f,
                "tuning.toml has wander_radius_tiles of 0, so every non-empty wander path would be rejected and an idle sim would never move; must be at least 1"
            ),
            ContentError::WanderRadiusTooLarge { value } => write!(
                f,
                "tuning.toml has wander_radius_tiles of {value}; it must be at most {} so the 2 * radius + 1 sampling diameter fits WebAssembly usize and the simulation RNG range",
                i32::MAX
            ),
            ContentError::DurationVarianceOutOfRange { value } => write!(
                f,
                "tuning.toml has duration_variance of {value}; must be at least 0 and less than 1"
            ),
            ContentError::ContestedScoreMultiplierOutOfRange { value } => write!(
                f,
                "tuning.toml has contested_score_multiplier of {value}; must be at least 0 and at most 1"
            ),
            ContentError::IdleThresholdAboveAction { idle, action } => write!(
                f,
                "tuning.toml has idle_threshold {idle} above action_threshold {action}; a sim would wander off while something is worth doing"
            ),
            ContentError::ZeroQueuedIntents => write!(
                f,
                "tuning.toml has max_queued_intents of 0, so directing a sim at an object could never do anything; must be at least 1"
            ),
            ContentError::ZeroQueuedCommands => write!(
                f,
                "tuning.toml has max_queued_commands of 0, so the boundary would refuse every player command and nothing the player did would reach the simulation; must be at least 1"
            ),
            ContentError::EmptyPersonalityDescription { id } => write!(
                f,
                "archetype '{id}' has a blank description; the New housemate \
                 form prints one beside each personality's name"
            ),
            ContentError::DuplicateArchetype { id } => write!(
                f,
                "personalities.toml declares archetype '{id}' more than once; \
                 the household resolves by name, so the second definition \
                 could never be reached"
            ),
            ContentError::UnknownPersonalityNeed {
                archetype,
                map,
                need,
            } => write!(
                f,
                "archetype '{archetype}' gives a {map} multiplier for unknown need '{need}'"
            ),
            ContentError::NonPositiveSatisfaction {
                archetype,
                need,
                value,
            } => write!(
                f,
                "archetype '{archetype}' has a satisfaction multiplier of \
                 {value} for '{need}'; it must be greater than 0, or that \
                 need becomes unsatisfiable for every sim with this \
                 personality - no interaction could ever refill it. A drain \
                 multiplier of 0 is the legal way to say a need does not \
                 trouble this sim"
            ),
            ContentError::UnknownDispositionObject { archetype, object } => write!(
                f,
                "archetype '{archetype}' has a disposition toward '{object}', \
                 which objects.toml does not declare"
            ),
            ContentError::UnknownDispositionInteraction {
                archetype,
                object,
                interaction,
            } => write!(
                f,
                "archetype '{archetype}' has a disposition toward \
                 '{object}.{interaction}', but '{object}' offers no \
                 interaction with that id"
            ),
            ContentError::DuplicateDisposition {
                archetype,
                object,
                interaction,
            } => write!(
                f,
                "archetype '{archetype}' declares two dispositions toward \
                 '{object}.{interaction}'; nothing says which weight wins"
            ),
            ContentError::UnknownArchetype { sim, archetype } => write!(
                f,
                "household.toml gives '{sim}' the archetype '{archetype}', \
                 which personalities.toml does not declare"
            ),
            ContentError::EmptySimName { index } => write!(
                f,
                "household.toml's sim number {} (counting from 1) has a blank \
                 name; the needs panel and every future household list would \
                 show an empty row",
                index + 1
            ),
            ContentError::TooManyHouseholdMembers { count, max } => write!(
                f,
                "household.toml declares {count} sims, but a household may hold at most {max}"
            ),
            ContentError::SpawnOutOfBounds {
                sim,
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "household.toml spawns '{sim}' at ({x}, {y}), outside the \
                 {width}x{height} lot"
            ),
            ContentError::SpawnOnBlockedTile { sim, x, y } => write!(
                f,
                "household.toml spawns '{sim}' on the blocked tile ({x}, {y}); \
                 movement paths FROM a sim's tile, so a sim born inside a wall \
                 or a footprint can never take a step"
            ),
            ContentError::SpawnUnreachable {
                sim,
                x,
                y,
                root_x,
                root_y,
            } => write!(
                f,
                "household.toml spawns '{sim}' at ({x}, {y}), which is cut off \
                 from ({root_x}, {root_y}): the sim would be born in a sealed \
                 pocket, able to starve and not to leave"
            ),
            ContentError::UnknownStartingNeed { sim, need } => write!(
                f,
                "household.toml gives '{sim}' a starting level for unknown need '{need}'"
            ),
            ContentError::StartingNeedOutOfRange { sim, need, value } => write!(
                f,
                "household.toml starts '{sim}' with {need} at {value}; levels \
                 are 0 to 100, and clamping silently would hide a typo behind \
                 a sim that merely behaves oddly for a day"
            ),
            ContentError::RelationshipGainOutOfRange { value } => write!(
                f,
                "relationship_gain_per_talk is {value}; must be in [0, 1]. \
                 0 disables the mechanic; above 1 saturates a friendship in \
                 a single conversation"
            ),
            ContentError::ResaleFractionOutOfRange { value } => write!(
                f,
                "resale_fraction is {value}; must be in [0, 1]. Above 1 a sale \
                 pays back more than the object cost; below 0 it charges for \
                 selling"
            ),
            ContentError::NonPositiveRelationshipDecay { value } => write!(
                f,
                "relationship_decay_per_tick is {value}; must be strictly \
                 positive, or every relationship is a one-way ratchet that \
                 only ever rises"
            ),
            ContentError::RelationshipDeltaScaleOutOfRange { value } => write!(
                f,
                "relationship_delta_scale is {value}; must be in [0, 1]. \
                 The multiplier is 1 + relationship * scale with \
                 relationships in -1..=1, so a scale above 1 would let a \
                 bad relationship turn an advertised benefit negative"
            ),
            ContentError::UnknownFacing { object, facing } => write!(
                f,
                "lot.toml places '{object}' facing '{facing}'; a facing is                  one of NE, NW, SE, SW"
            ),
            ContentError::FacingSpriteMissing {
                object,
                facing,
                sprite,
            } => write!(
                f,
                "lot.toml places '{object}' facing '{facing}', which needs                  sprite '{sprite}' - the atlas does not hold it. Add the                  variant to assets/sprites/gen/objects.py and regenerate"
            ),
            ContentError::DuplicateSocialInteraction { id } => write!(
                f,
                "social.toml declares interaction '{id}' more than once"
            ),
            ContentError::VoiceClipTickMismatch { clips, ticks } => write!(
                f,
                "voice.toml declares {clips} clips but {ticks} clip lengths \
                 were measured; these lists are paired by position and must \
                 be the same length"
            ),
            ContentError::DuplicateVoiceClip { clip } => write!(
                f,
                "voice.toml declares clip '{clip}' more than once"
            ),
            ContentError::VoicePairBelowFloor { ticks, floor } => write!(
                f,
                "the two shortest voice clips total {ticks} ticks, below \
                 the {floor}-tick interaction floor; a conversation is two \
                 clips, so the shortest one the draw can make would be \
                 shorter than any other action is allowed to be"
            ),
            ContentError::BlankVoiceClipId => write!(
                f,
                "voice.toml declares a clip with a blank id; the id names \
                 web/public/audio/voice/<id>.wav and cannot be empty"
            ),
            ContentError::EmptyVoiceClip { clip } => write!(
                f,
                "voice clip '{clip}' holds less than one tick of audio; run \
                 scripts/voice-clip-intake.cjs to trim and pad it to a tick \
                 boundary"
            ),
            ContentError::SocialZeroDuration { interaction } => write!(
                f,
                "social.toml interaction '{interaction}' has duration_ticks \
                 of 0; must be at least 1"
            ),
            ContentError::SocialZeroSlots { interaction } => write!(
                f,
                "social.toml interaction '{interaction}' has slots of 0; \
                 must be at least 1"
            ),
            ContentError::SocialEmptyLabel { interaction } => write!(
                f,
                "social.toml interaction '{interaction}' has a blank label; \
                 any future social menu would draw a clickable row of empty \
                 space. Omit the field entirely to fall back to \
                 '{interaction}', or write a label"
            ),
            ContentError::SocialUnknownNeed { interaction, need } => write!(
                f,
                "social.toml interaction '{interaction}' advertises unknown \
                 need '{need}'"
            ),
            ContentError::ClippedSocialDuration {
                interaction,
                duration_ticks,
                minimum,
                floor,
                variance,
            } => write!(
                f,
                "social.toml interaction '{interaction}' declares \
                 {duration_ticks} ticks, but min_interaction_ticks {floor} \
                 with duration_variance {variance} clips anything under \
                 {minimum}: it would run for the floor every time, deliver \
                 more than it advertises, and never vary"
            ),
            ContentError::EmptyActivityTag { owner, interaction } => write!(
                f,
                "'{owner}' interaction '{interaction}' declares a blank \
                 activity tag; a tag exists to be matched against hobbies \
                 and traits, and an empty one can only match a typo"
            ),
            ContentError::NegativeSatisfaction {
                owner,
                interaction,
                satisfaction,
            } => write!(
                f,
                "'{owner}' interaction '{interaction}' declares satisfaction \
                 {satisfaction}; content can never write the second axis \
                 downward - neglect and conditions own that direction"
            ),
            ContentError::EmptyActionSocketId { object } => write!(
                f,
                "object '{object}' declares a blank action socket id"
            ),
            ContentError::DuplicateActionSocketId { object, socket } => write!(
                f,
                "object '{object}' declares action socket '{socket}' more than once"
            ),
            ContentError::UnknownActionSocketFacing {
                object,
                socket,
                facing,
            } => write!(
                f,
                "object '{object}' action socket '{socket}' declares unknown facing \
                 '{facing}'; the current vocabulary is NE, NW, SE, SW"
            ),
            ContentError::ActionSocketOutsideFootprint {
                object,
                socket,
                x,
                y,
            } => write!(
                f,
                "object '{object}' action socket '{socket}' resolves outside its \
                 footprint at ({x}, {y})"
            ),
            ContentError::IncompleteVisual {
                owner,
                interaction,
                field,
            } => write!(
                f,
                "'{owner}' interaction '{interaction}' declares a visual \
                 contract without '{field}'; action, anchor, and facing are \
                 required when visual is present, and object-socket read, \
                 exercise, sit, sleep, or use_toilet also requires socket"
            ),
            ContentError::UnknownVisualAction {
                owner,
                interaction,
                action,
            } => write!(
                f,
                "'{owner}' interaction '{interaction}' declares unknown \
                 visual action '{action}'; the current vocabulary is talk, eat, read, \
                 exercise, watch, sit, sleep, use_toilet, bathe, wash, cook, \
                 prepare, fetch"
            ),
            ContentError::UnknownVisualAnchor {
                owner,
                interaction,
                anchor,
            } => write!(
                f,
                "'{owner}' interaction '{interaction}' declares unknown \
                 visual anchor '{anchor}'; the current vocabulary is partner, \
                 object, station, object_socket"
            ),
            ContentError::UnknownVisualFacing {
                owner,
                interaction,
                facing,
            } => write!(
                f,
                "'{owner}' interaction '{interaction}' declares unknown \
                 visual facing '{facing}'; the current vocabulary is \
                 toward_anchor, socket"
            ),
            ContentError::UnknownVisualSocket {
                owner,
                interaction,
                socket,
            } => write!(
                f,
                "'{owner}' interaction '{interaction}' references unknown action \
                 socket '{socket}'"
            ),
            ContentError::UnknownSoundAction {
                object,
                interaction,
                action,
            } => write!(
                f,
                "'{object}' interaction '{interaction}' declares unknown sound action \
                 '{action}'; the current vocabulary is shower_water, stove_cooking, sink_water"
            ),
            ContentError::UnknownCompletionSound { object, interaction, action } => write!(
                f, "'{object}' interaction '{interaction}' declares unknown completion sound '{action}'; the current vocabulary is toilet_flush"
            ),
            ContentError::UnknownActivity { owner, activity } => write!(
                f,
                "{owner} declares unknown activity '{activity}'"
            ),
            ContentError::SocialSoundAction {
                interaction,
                action,
            } => write!(
                f,
                "social.toml interaction '{interaction}' declares sound action \
                 '{action}', but object-source sounds are legal only on object \
                 interactions and chain steps"
            ),
            ContentError::IncompleteChainStepVisual { chain, step, field } => write!(
                f,
                "chain '{chain}' step {step} declares a visual contract \
                 without '{field}'; action, anchor, and facing are required when \
                 visual is present, and object-socket read or exercise also \
                 requires socket"
            ),
            ContentError::UnknownChainStepVisualAction {
                chain,
                step,
                action,
            } => write!(
                f,
                "chain '{chain}' step {step} declares unknown visual action \
                 '{action}'; the current vocabulary is talk, eat, read, \
                 exercise, watch, sit, sleep, use_toilet, bathe, wash, cook, \
                 prepare, fetch"
            ),
            ContentError::UnknownChainStepVisualAnchor {
                chain,
                step,
                anchor,
            } => write!(
                f,
                "chain '{chain}' step {step} declares unknown visual anchor \
                 '{anchor}'; the current vocabulary is partner, object, station, \
                 object_socket"
            ),
            ContentError::UnknownChainStepVisualFacing {
                chain,
                step,
                facing,
            } => write!(
                f,
                "chain '{chain}' step {step} declares unknown visual facing \
                 '{facing}'; the current vocabulary is toward_anchor, socket"
            ),
            ContentError::UnknownChainStepSoundAction {
                chain,
                step,
                action,
            } => write!(
                f,
                "chain '{chain}' step {step} declares unknown sound action \
                 '{action}'; the current vocabulary is shower_water, stove_cooking, sink_water"
            ),
            ContentError::InvalidVisualContract {
                owner,
                activity,
                action,
                anchor,
            } => write!(
                f,
                "{owner} {activity} declares visual action '{action}' with \
                 anchor '{anchor}', which is not a legal \
                 owner/action/anchor/facing/socket combination"
            ),
            ContentError::UnknownHobby { sim, hobby } => write!(
                f,
                "household sim '{sim}' loves '{hobby}', but no interaction \
                 in the pack carries that tag; the hobby could never pay out"
            ),
            ContentError::HobbyMultiplierBelowOne { value } => write!(
                f,
                "hobby_multiplier is {value}; below 1 a hobby pays LESS for \
                 being loved, and exactly 1 is the way to disable hobbies"
            ),
            ContentError::AtWorkDecayScaleOutOfRange { value } => write!(
                f,
                "at_work_decay_scale is {value}, outside 0..=1; above 1 the \
                 office drains faster than living does and below 0 it refills"
            ),
            ContentError::AsleepDecayScaleOutOfRange { value } => write!(
                f,
                "asleep_decay_scale is {value}, outside 0..=1; above 1 a bed \
                 drains faster than being awake does and below 0 it refills"
            ),
            ContentError::ExhaustionEnergyOutOfRange { value } => write!(
                f,
                "exhaustion_energy is {value}, outside the need range 0..=100"
            ),
            ContentError::ZeroExhaustionRamp => write!(
                f,
                "exhaustion_ramp_ticks is 0; the ramp divides by it"
            ),
            ContentError::ExhaustionBonusBelowOne { value } => write!(
                f,
                "exhaustion_bonus is {value}; below 1 exhaustion would make a \
                 bed LESS attractive the longer a sim went without one"
            ),
            ContentError::ExhaustionCannotBeatTheTrough { trough, bonus } => write!(
                f,
                "the sleep curve dips to {trough} and exhaustion_bonus is \
                 {bonus}, so a fully exhausted sim peaks at {} - below 1, \
                 which means it can be talked out of bed no matter how long \
                 it has been awake",
                trough * bonus
            ),
            ContentError::EmptySleepTag => write!(
                f,
                "sleep_tag in tuning.toml is empty; an empty tag matches no \
                 interaction, so nothing would ever count as asleep"
            ),
            ContentError::NeglectFloorOutOfRange { value } => write!(
                f,
                "neglect_floor is {value}, outside the need range 0..=100"
            ),
            ContentError::NegativeNeglectBleed { value } => write!(
                f,
                "neglect_bleed_per_tick is {value}; a negative bleed would \
                 make starving a sim EARN satisfaction"
            ),
            ContentError::DuplicateTrait { id } => {
                write!(f, "traits.toml declares '{id}' more than once")
            }
            ContentError::ZeroPrice { object } => write!(
                f,
                "object '{object}' has price 0; leave price out to keep it out of the catalogue"
            ),
            ContentError::EmptyTraitLabel { id } => write!(
                f,
                "trait '{id}' has a blank label; a trait list has no \
                 id-shaped fallback that reads as anything but a bug"
            ),
            ContentError::EmptyTraitDescription { id } => write!(
                f,
                "trait '{id}' has a blank description; the Traits panel \
                 prints one sentence saying what each trait does"
            ),
            ContentError::AffinityBandOutOfRange { field, value } => write!(
                f,
                "{field} is {value}; it must be {}, so each disposition earns \
                 one verb",
                if *field == "affinity_loves_from" {
                    "above 1"
                } else {
                    "in [0, 1)"
                }
            ),
            ContentError::DispositionChangesNothing { id } => write!(
                f,
                "trait '{id}' has score_multiplier 1, which changes no choice; \
                 a disposition must pull toward its activity or push away"
            ),
            ContentError::TraitVerbDisagrees {
                id,
                verb,
                multiplier,
            } => write!(
                f,
                "trait '{id}' has score_multiplier {multiplier}, so its \
                 description must open with \"{verb} \""
            ),
            ContentError::TraitAboutNothing { id, tag } => write!(
                f,
                "trait '{id}' keys on tag '{tag}', which no interaction in \
                 the pack carries - a fear of nothing, a skill at nothing"
            ),
            ContentError::MissingTraitField { id, kind, field } => write!(
                f,
                "trait '{id}' is a {kind} and must declare '{field}'"
            ),
            ContentError::TraitFieldOutOfRange { id, field, value } => write!(
                f,
                "trait '{id}' declares {field} = {value}, outside its \
                 documented range"
            ),
            ContentError::TraitFieldForWrongKind { id, kind, field } => write!(
                f,
                "trait '{id}' is a {kind} and declares '{field}', which \
                 that kind does not read - the simulation would silently \
                 ignore it"
            ),
            ContentError::UnknownTraitKind { id, kind } => write!(
                f,
                "trait '{id}' declares kind '{kind}'; the kinds are {}",
                crate::schema::TRAIT_KINDS.join(", ")
            ),
            ContentError::DuplicateSkill(id) => write!(
                f,
                "skill '{id}' is declared twice in skills.toml; saves name a \
                 skill by its id"
            ),
            ContentError::SkillAboutNothing { id, tag } => write!(
                f,
                "skill '{id}' keys on tag '{tag}', which no interaction or \
                 chain step in the pack carries, so nobody could practise it"
            ),
            ContentError::SkillFieldOutOfRange { id, field } => write!(
                f,
                "skill '{id}' has a {field} outside its range: levels 1 to \
                 100, practice_per_attempt above 0 and at most 1"
            ),
            ContentError::EmptySkillText { id, field } => write!(
                f,
                "skill '{id}' needs a {field} in skills.toml"
            ),
            ContentError::SkillTagShared { first, second, tag } => write!(
                f,
                "skills '{first}' and '{second}' both key on tag '{tag}'; \
                 one skill per tag, because a capability's fumble reads the \
                 skill with its tag"
            ),
            ContentError::SkillLadderOverflows { id } => write!(
                f,
                "skill '{id}' has a ladder whose total cost is not a finite \
                 number under skill_level_cost and skill_level_growth; use \
                 fewer levels or a smaller growth"
            ),
            ContentError::SkillLevelCostOutOfRange { value } => write!(
                f,
                "skill_level_cost is {value}; must be finite and above 0, so \
                 level 1 takes practice to reach"
            ),
            ContentError::SkillLevelGrowthBelowOne { value } => write!(
                f,
                "skill_level_growth is {value}; must be finite and at least 1, \
                 so a later level never costs less than the one before"
            ),
            ContentError::DuplicateAffinityKind(id) => write!(
                f,
                "affinity kind '{id}' is declared twice in objects.toml; saves \
                 name a kind by its id"
            ),
            ContentError::EmptyAffinityText { id, field } => write!(
                f,
                "affinity kind '{id}' needs a {field} in objects.toml"
            ),
            ContentError::UnknownAffinityReach { id, reach } => write!(
                f,
                "affinity kind '{id}' has reach '{reach}'; the reaches are \
                 presence and use"
            ),
            ContentError::AffinityObjectUnknown { id, object } => write!(
                f,
                "affinity kind '{id}' lists object '{object}', which \
                 objects.toml does not declare"
            ),
            ContentError::AffinityObjectShared {
                first,
                second,
                object,
            } => write!(
                f,
                "affinity kinds '{first}' and '{second}' both list object \
                 '{object}'; an object belongs to at most one kind, and a kind \
                 lists it once"
            ),
            ContentError::AffinityObjectEmpty { id } => write!(
                f,
                "affinity kind '{id}' lists no objects; list at least one"
            ),
            ContentError::UseAffinityWithoutInteractions { id, object } => write!(
                f,
                "affinity kind '{id}' reaches people by use, but object \
                 '{object}' has no interaction, so nobody could be seen using it"
            ),
            ContentError::AffinityTraitTagAboutNothing { id, tag } => write!(
                f,
                "affinity kind '{id}' names trait tag '{tag}', which no \
                 interaction or chain step in the pack carries, so no trait \
                 could set its starting value"
            ),
            ContentError::CookingTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: burn_chance_novice \
                 and burn_chance_master must be finite, from 0 to 1, with the \
                 master chance at most the novice chance; \
                 burnt_meal_mood_penalty finite and not negative; \
                 burnt_meal_mood_ticks from 1 to 10080"
            ),
            ContentError::AdminTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: admin_skip_max_hours \
                 from 1 to 672; admin_skip_default_hours from 1 to \
                 admin_skip_max_hours; admin_skip_ticks_per_frame from 1 to 1440; \
                 admin_bill_due_months from 1 to 120"
            ),
            ContentError::TopicMemoryTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: topic_memory_fade_days \
                 from 1 to 365; topic_memory_remember_floor and \
                 topic_memory_avoidance from 0 to 1; topic_memory_min_factor \
                 above 0 and at most 1"
            ),
            ContentError::WalkTicksPerTileOutOfRange => write!(
                f,
                "walk_ticks_per_tile in tuning.toml must be from 1 to 16"
            ),
            ContentError::LandTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: land_strip_depth \
                 from 1 to 100; land_price_cents and land_price_step_cents at \
                 most 1000000000"
            ),
            ContentError::FightTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: \
                 fight_affinity_threshold must be finite, from -1 to 1; \
                 fight_chance_per_tick finite, from 0 to 1; \
                 fight_relationship_loss finite, from 0 to 2; \
                 fight_mood_penalty finite and not negative; \
                 fight_mood_ticks from 1 to 10080; grievance, history, repeat and response \
                 ticks from 1 to 100800, with history at least grievance duration; \
                 bad-mood multiplier from 1 to 10; severity reference above 0 \
                 and at most 2; other purposeful-fight weights finite from 0 to 1"
            ),
            ContentError::AffinityTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: \
                 affinity_from_trait must be above 0 and at most 1; \
                 affinity_presence_threshold at least 0 and below 1; \
                 affinity_presence_points, affinity_presence_extra_points, \
                 affinity_use_points and affinity_use_feeling_per_hour finite \
                 and not negative; affinity_band_likes above 0 and below \
                 affinity_band_loves, which is at most 1; \
                 affinity_from_mild_trait above 0 and below affinity_from_trait; \
                 affinity_presence_fade_points_per_hour finite and above 0"
            ),
            ContentError::UnknownSimTrait { sim, trait_id } => write!(
                f,
                "household sim '{sim}' wears '{trait_id}', which \
                 traits.toml does not declare"
            ),
            ContentError::DuplicateWornTrait { sim, trait_id } => write!(
                f,
                "household sim '{sim}' wears '{trait_id}' twice - a \
                 trait is worn once or not at all"
            ),
            ContentError::DuplicateCareer { id } => {
                write!(f, "duplicate career id '{id}'")
            }
            ContentError::CareerTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: thresholds from 0 to \
                 100 with poor below good and misery below joy, chances and \
                 bases from 0 to 1, the review noise from 0 to 50, the search \
                 tick at most a week, the change fit from -1 to 1 and its gap \
                 from 0 to 2, the satisfaction rate from 0 to 100, mood \
                 amounts and the misery cost at least 0, moodlet ticks \
                 from 1 to 10080, shift sleep offsets from -720 to 720, the \
                 search temperature from 0 to 2, the night shift premium \
                 from 0 to 100, the Go to work window from 0 to 720 and the \
                 input history from 1 to 520 weeks"
            ),
            ContentError::BillsTuningOutOfRange { key } => write!(
                f,
                "{key} in tuning.toml is outside its range: days_per_month from \
                 1 to 365, grace_days below days_per_month, percentages from 0 \
                 to 100, overdue_mood finite and at least 0, and every cent \
                 amount from 0 to 1,000,000"
            ),
            ContentError::InvalidBillKind { id, reason } => {
                write!(f, "bills usage kind '{id}' in tuning.toml is invalid: {reason}")
            }
            ContentError::InvalidBillMark {
                context,
                kind,
                reason,
            } => write!(f, "{context} names usage kind '{kind}': {reason}"),
            ContentError::UnusedBillKind { kind } => write!(
                f,
                "bills usage kind '{kind}' in tuning.toml is carried by no action, \
                 chain step or object, so it can never be charged"
            ),
            ContentError::CareerPathWithoutLevels { id } => {
                write!(f, "career path '{id}' has no levels")
            }
            ContentError::CareerPayRangeInverted { id } => {
                write!(f, "career level '{id}' has pay_max below pay")
            }
            ContentError::CareerPayBelowThePrevious { id } => write!(
                f,
                "career level '{id}' must pay at least the level below it and \
                 have a higher pay_max"
            ),
            ContentError::UnknownCareerTrait { id, trait_id } => {
                write!(f, "career path '{id}' names unknown trait '{trait_id}'")
            }
            ContentError::UnknownCareerSkill { id, skill } => {
                write!(f, "career path '{id}' names unknown skill '{skill}'")
            }
            ContentError::CareerFitOutOfRange { id, trait_id } => write!(
                f,
                "career path '{id}' gives trait '{trait_id}' a fit outside -1 to 1"
            ),
            ContentError::CareerSocialDemandOutOfRange { id } => {
                write!(f, "career path '{id}' has a social demand outside 0 to 1")
            }
            ContentError::CareerAdvanceWeeksOutOfRange { id } => {
                write!(f, "career level '{id}' needs advance_weeks from 1 to 52")
            }
            ContentError::UnknownShiftKind { id, kind } => write!(
                f,
                "career '{id}' names unknown shift kind '{kind}'; use day, early, late or night"
            ),
            ContentError::DuplicateCareerShift { id, shift } => {
                write!(f, "career path '{id}' declares shift '{shift}' twice")
            }
            ContentError::ReservedCareerShift { id } => write!(
                f,
                "career path '{id}' declares a shift named 'standard', the id reserved for each level's own shift"
            ),
            ContentError::UnknownShiftWeight { id, shift } => write!(
                f,
                "career level '{id}' weights shift '{shift}', which its path does not declare"
            ),
            ContentError::ShiftWeightOutOfRange { id, shift } => write!(
                f,
                "career level '{id}' gives shift '{shift}' a weight above 1000"
            ),
            ContentError::NoShiftOffered { id } => write!(
                f,
                "career level '{id}' gives every shift a weight of 0, so no shift is offered"
            ),
            ContentError::EmptyCareerLabel { id } => {
                write!(f, "career '{id}' has an empty label")
            }
            ContentError::ZeroShift { id } => write!(
                f,
                "career '{id}' has a zero-tick shift - a job that never \
                 happens is not a job"
            ),
            ContentError::ShiftStartsPastTheDay {
                id,
                shift_start,
                day_ticks,
            } => write!(
                f,
                "career '{id}' starts at tick {shift_start} of a \
                 {day_ticks}-tick day - the clock never reaches it"
            ),
            ContentError::ShiftLongerThanTheDay {
                id,
                shift_ticks,
                day_ticks,
            } => write!(
                f,
                "career '{id}' works {shift_ticks} ticks of a \
                 {day_ticks}-tick day - the shift must leave room to live"
            ),
            ContentError::CareerEnergyCostOutOfRange { id, value } => write!(
                f,
                "career '{id}' has energy_cost {value}; the need scale is \
                 0 to {}",
                terri_core::NEED_MAX
            ),
            ContentError::NegativeCareerSatisfaction { id, value } => write!(
                f,
                "career '{id}' has satisfaction {value}; career \
                 satisfaction is non-negative - a job that drains a life \
                 is authored as a condition"
            ),
            ContentError::EmptyWorkingDays { id } => write!(
                f,
                "career '{id}' has no working_days; list at least one of \
                 mon, tue, wed, thu, fri, sat and sun"
            ),
            ContentError::RepeatedWorkingDay { id, day } => write!(
                f,
                "career '{id}' lists working day '{day}' more than once"
            ),
            ContentError::UnknownWorkingDay { id, day } => write!(
                f,
                "career '{id}' lists working day '{day}', which is not one \
                 of mon, tue, wed, thu, fri, sat and sun"
            ),
            ContentError::UnknownSimCareer { sim, career } => write!(
                f,
                "household sim '{sim}' holds career '{career}', which \
                 careers.toml does not declare"
            ),
            ContentError::ZeroDayTicks => write!(
                f,
                "day_ticks must be at least 1 - a zero-tick day divides \
                 by zero the first time a career asks the hour"
            ),
            ContentError::FirstWeekdayOutOfRange { value } => write!(
                f,
                "first_weekday is {value}; it must be 0 (Monday) to 6 (Sunday)"
            ),
            ContentError::ZeroDaysPerSeason => write!(
                f,
                "days_per_season must be at least 1 - a season of no days \
                 divides by zero the first time anything asks the season"
            ),
            ContentError::FirstSeasonOutOfRange { value } => write!(
                f,
                "first_season is {value}; it must be 0 (Spring) to 3 (Winter)"
            ),
            ContentError::SeasonLookOutOfRange { season, field } => write!(
                f,
                "season_yard_looks.{season}.{field} in tuning.toml is outside \
                 its range: hue -180 to 180, strength 0 to 2, lightness -0.25 \
                 to 0.25"
            ),
            ContentError::CircadianTooFewPoints { points } => write!(
                f,
                "[circadian] sleep_drive has {points} control point(s) and \
                 needs at least 2 - one point is a constant, not a rhythm"
            ),
            ContentError::CircadianPointPastTheDay { tick, day_ticks } => write!(
                f,
                "[circadian] sleep_drive has a control point at tick {tick}, \
                 which is not inside a {day_ticks}-tick day - the curve \
                 wraps, so every point must fall within one day"
            ),
            ContentError::CircadianNegativeMultiplier { tick, value } => write!(
                f,
                "[circadian] sleep_drive at tick {tick} has multiplier \
                 {value}, which must be finite and at least 0 - 0 means \
                 'never chooses sleep unprompted', and below that has no \
                 meaning"
            ),
            ContentError::CircadianPointsOutOfOrder { tick } => write!(
                f,
                "[circadian] sleep_drive reaches tick {tick} without \
                 strictly ascending - points must be sorted and distinct, \
                 or a zero-length segment divides the interpolation by zero"
            ),
            ContentError::FrontDoorOutOfBounds {
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "the front door at ({x}, {y}) is outside the \
                 {width}x{height} lot"
            ),
            ContentError::UnknownFrontDoorFacing { facing } => write!(
                f,
                "the front door faces '{facing}'; the current vocabulary is \
                 NE, NW, SE, SW"
            ),
            ContentError::FrontDoorNotOnUniqueEdge {
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "the animated front door at ({x}, {y}) must stand on exactly \
                 one edge of the {width}x{height} lot"
            ),
            ContentError::FrontDoorFacingMismatch {
                x,
                y,
                facing,
                expected,
            } => write!(
                f,
                "the front door at ({x}, {y}) faces '{facing}', but that lot \
                 edge opens toward '{expected}'"
            ),
            ContentError::InvalidFrontDoorEntry {
                door_x,
                door_y,
                x,
                y,
                width,
                height,
            } => write!(
                f,
                "the front door at ({door_x}, {door_y}) uses entry ({x}, {y}); \
                 an entry must be one cardinal step away and inside the \
                 {width}x{height} lot"
            ),
            ContentError::UnknownFrontDoorHinge { hinge } => write!(
                f,
                "the front door declares hinge '{hinge}'; a hinge is left or \
                 right relative to the outward facing"
            ),
            ContentError::UnknownFrontDoorSprite { role, sprite } => write!(
                f,
                "the front door names {role} sprite '{sprite}', which \
                 atlas.toml does not hold"
            ),
            ContentError::FrontDoorBlocked { x, y } => write!(
                f,
                "the front door at ({x}, {y}) stands in a wall or a \
                 footprint - nobody can leave through furniture"
            ),
            ContentError::FrontDoorEntryBlocked { x, y } => write!(
                f,
                "the front door's entry at ({x}, {y}) stands in a wall or a \
                 footprint - nobody could approach or finish crossing there"
            ),
            ContentError::FrontDoorUnreachable {
                x,
                y,
                root_x,
                root_y,
            } => write!(
                f,
                "the front door at ({x}, {y}) cannot be reached from \
                 ({root_x}, {root_y}) - a worker would path nowhere \
                 forever"
            ),
            ContentError::CareerWithoutFrontDoor { sim } => write!(
                f,
                "household sim '{sim}' holds a career but the lot \
                 declares no front_door - there is nowhere to leave from"
            ),
            ContentError::EmptyObjectRole { object } => write!(
                f,
                "object '{object}' declares an empty role - no chain \
                 step could ever match it"
            ),
            ContentError::DuplicateObjectRole { object, role } => write!(
                f,
                "object '{object}' wears role '{role}' twice - a role \
                 is worn once or not at all"
            ),
            ContentError::DuplicateChain { id } => {
                write!(f, "duplicate chain id '{id}'")
            }
            ContentError::EmptyChainLabel { id } => {
                write!(f, "chain '{id}' has an empty label")
            }
            ContentError::UnknownChainAdvertiser { chain, object } => write!(
                f,
                "chain '{chain}' is advertised_by '{object}', which \
                 objects.toml does not declare"
            ),
            ContentError::EmptyChain { id } => write!(
                f,
                "chain '{id}' has no steps - a recipe for nothing"
            ),
            ContentError::UnknownChainNeed { chain, need } => write!(
                f,
                "chain '{chain}' advertises unknown need '{need}'"
            ),
            ContentError::EmptyChainStepLabel { chain, step } => write!(
                f,
                "chain '{chain}' step {step} has an empty label"
            ),
            ContentError::ZeroChainStepDuration { chain, step } => write!(
                f,
                "chain '{chain}' step {step} takes zero ticks - a step \
                 that never happens is not a step"
            ),
            ContentError::ClippedChainStepDuration {
                chain,
                step,
                duration_ticks,
                minimum,
                floor,
                variance,
            } => write!(
                f,
                "chain '{chain}' step {step} declares {duration_ticks} \
                 ticks, whose whole sampled band (variance {variance}) \
                 sits at or below the {floor}-tick floor; the smallest \
                 honest duration is {minimum}"
            ),
            ContentError::EmptyChainItemKind { chain, step } => write!(
                f,
                "chain '{chain}' step {step} names a blank item kind"
            ),
            ContentError::EmptyChainStepTag { chain, step } => write!(
                f,
                "chain '{chain}' step {step} carries an empty tag"
            ),
            ContentError::UnknownChainRole { chain, step, role } => write!(
                f,
                "chain '{chain}' step {step} happens at role '{role}', \
                 which no object declares - see the roles list in \
                 objects.toml"
            ),
            ContentError::UnstationedChainRole { chain, step, role } => write!(
                f,
                "chain '{chain}' step {step} needs an object wearing \
                 role '{role}' PLACED on the lot, and none is - the \
                 chain would advertise a meal nobody can finish"
            ),
            ContentError::ChainHandsMismatch {
                chain,
                step,
                detail,
            } => write!(f, "chain '{chain}' step {step}: {detail}"),
            ContentError::ChainEndsCarrying { chain, item } => write!(
                f,
                "chain '{chain}' ends with the sim still carrying \
                 '{item}' - the terminal step must consume what is in \
                 hand"
            ),
            ContentError::FirstColourwayNotAsDrawn { colourway } => write!(
                f,
                "colourway '{colourway}' is first in objects.toml, so it must \
                 leave the art as drawn: hue 0, strength 1, lightness 0"
            ),
            ContentError::DuplicateColourway { colourway } => write!(
                f,
                "colourway '{colourway}' is declared twice in objects.toml; \
                 saves record a colourway by its id"
            ),
            ContentError::EmptyColourwayText { colourway } => write!(
                f,
                "colourway '{colourway}' needs both an id and a name in \
                 objects.toml"
            ),
            ContentError::ColourwayOutOfRange { colourway, field } => write!(
                f,
                "colourway '{colourway}' has a {field} outside its range: hue \
                 -180 to 180, strength 0 to 2, lightness -0.25 to 0.25"
            ),
            ContentError::HouseOutsideLot {
                width,
                height,
                lot_width,
                lot_height,
            } => write!(
                f,
                "lot.toml declares a {width}x{height} house on a \
                 {lot_width}x{lot_height} lot; the house must be at least 1 by 1 \
                 and fit the lot"
            ),
            ContentError::HouseNotClosed { axis, x, y } => write!(
                f,
                "lot.toml has no wall or doorway on the house's {axis:?} outside \
                 line at ({x}, {y}); every line between the house and the yard \
                 needs one"
            ),
            ContentError::HousemateNameLimitOutOfRange { value } => write!(
                f,
                "housemate_name_max_chars is {value}; must be from 1 to 256, so \
                 a name is never empty and always fits a save"
            ),
            ContentError::HousemateTraitLimitIsZero => write!(
                f,
                "housemate_max_traits is 0; a new housemate must be able to \
                 wear at least one trait"
            ),
            ContentError::DaylightShadeOutOfRange { value } => write!(
                f,
                "interior_daylight_shade is {value}; must be in [0, 0.5], so a \
                 room the sky cannot reach keeps at least half the day's light"
            ),
            ContentError::EmptyCoveringName => write!(
                f,
                "a floor covering in lot.toml has no name; the Floors tool                  shows the name on its button"
            ),
            ContentError::DuplicateCoveringName { name } => write!(
                f,
                "two floor coverings are both named {name}; a player choosing                  one could not tell which floor they were choosing"
            ),
            ContentError::InvalidNeedInteractionTuning => write!(f, "contextual need rates must be finite and bounded; partial washing cannot exceed the odor threshold"),
            ContentError::InvalidAutonomyTuning => write!(f, "autonomy requires positive ordered temperatures and preservation anchors, exploration fractions in (0, 1), a smaller positive probability floor, and wander variance in [0, 1)"),
            ContentError::InvalidWeatherTuning => write!(f, "weather in tuning.toml requires finite daily probabilities in [0, 1], zero Spring probability, positive event, fall and leaf durations, ordered start hours, a fall no longer than the event, and all leaves expired before midnight"),
            ContentError::InvalidMoodTuning => write!(f, "mood tuning requires finite nonnegative values, ordered need and waiting bands, a positive radius, fractions at most one and a neutral band below 100"),
            ContentError::InvalidCompanyMoodTuning => write!(f, "company_mood requires a positive strength from 0 to 100 and a fade from 0 to 40000 proximity units per game minute"),
            ContentError::InvalidHobbyMoodTuning => write!(f, "hobby_mood requires a rate from 0 to 2.5 mood points per active game minute"),
            ContentError::InvalidIllnessTuning => write!(f, "illness requires a roll minute within the day; kinds in ascending code order with distinct nonblank labels and mood labels, the common class, courses from 1 to 255 days, rise and fall shares above 0 summing to at most 1 and each at least one minute of the shortest course, a daily chance from 0 to 1, a shift multiplier of at least 1 with their product at most 1, finite nonnegative penalties, strengths and losses, need decay multipliers from 1 to 3 for known needs, a sleep length from 1 to 2, extra walk minutes from 0 to 8, activity multipliers from 0 to 1 for tags some action carries, a stay home severity above 0 and at most 1, and a sick day score share from 0 to 1"),
            ContentError::InvalidNeedMoodTuning => write!(f, "need_mood requires thresholds with 0 <= high level < very high level < 100, rates from 0 to 10000 hundredths per game hour, and a very high gain at least as large as the high gain"),
            ContentError::InvalidInterpersonalTuning => write!(f, "interpersonal penalties, hated_communal_chance and meal_appreciation_gain must be finite, from zero to one, with the critical penalty at least the low penalty"),
            ContentError::InvalidSharedActivity { owner, interaction } => write!(f, "shared activity on {owner}.{interaction} must name one of its activity tags and cannot describe a conversation or private use"),
            ContentError::InvalidMortalityTuning => write!(f, "death requires a positive duration and an earlier warning; grief requires positive ordered durations and finite ordered scores, with a hatred cutoff from -1 up to but excluding 0"),
            ContentError::DaylightReachOutOfRange { value } => write!(
                f,
                "daylight_reach_per_tile is {value}; must be in (0, 1], so the \
                 sky fades indoors and still reaches through a doorway"
            ),
            ContentError::LookOutOfRange { look, field } => write!(
                f,
                "lot.toml's {look} has a {field} outside its range: hue -180 \
                 to 180, strength 0 to 2, lightness -0.25 to 0.25"
            ),
            ContentError::FrontDoorNotOutside { x, y } => write!(
                f,
                "the animated front door at ({x}, {y}) is on no edge of the lot, \
                 so it must stand on the house's outside wall, facing SE across \
                 a doorway onto a yard tile"
            ),
        }
    }
}

impl std::error::Error for ContentError {}

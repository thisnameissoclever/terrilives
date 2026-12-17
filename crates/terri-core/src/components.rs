use crate::ids::ObjectDefId;
use crate::needs::NEED_COUNT;
use bevy_ecs::prelude::{Component, Entity, Resource};

/// World-space position in tiles. Not screen space; the renderer
/// applies the isometric projection.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

/// Marks an entity as a simulated person.
#[derive(Component, Debug, Clone, Copy)]
pub struct Agent;

/// Marks a promoted neighbor temporarily visiting the active household lot.
/// Keeps visitors isolated from resident bills, chores, beds, and careers.
#[derive(Component, Debug, Clone, Copy)]
pub struct Visitor;

/// A placed object. See [D6] and [D-1]. The advertised interactions live
/// in the content pack, not here, which is what lets an advert be a
/// variable-length list of need deltas rather than one named field.
///
/// The id indexes the pack the simulation was built with. Nothing
/// persists one - it is not stable across content edits - so a save file
/// must store the object's string id and resolve it with
/// `ContentPack::find` on load.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartObject(pub ObjectDefId);

/// Marks a smart object as claimed. Reservation is serialized and
/// ordered by entity id so two agents never claim one slot.
#[derive(Component, Debug, Clone, Copy)]
pub struct Reserved;

/// Physical sleeping place held by this agent's current Target, including travel.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepPlace(pub u8);

/// A tile path being followed. `steps` excludes the origin tile.
#[derive(Component, Debug, Clone)]
pub struct Path {
    pub steps: Vec<(i32, i32)>,
    pub cursor: usize,
}

impl Path {
    /// The tile to walk to next, or `None` once the path is exhausted.
    ///
    /// There is deliberately no `is_complete`. `follow_path` asks the same
    /// question as `next_step().is_none()`, and two ways to ask one
    /// question is a future divergence: an off-by-one fixed in one and not
    /// the other would leave an agent that both has a step to take and is
    /// finished. The `None` case is the completion signal.
    pub fn next_step(&self) -> Option<(i32, i32)> {
        self.steps.get(self.cursor).copied()
    }
}

/// The smart object this agent is currently travelling to, and which of
/// that object's advertised interactions it chose.
///
/// The interaction index is carried rather than re-derived on arrival.
/// Selection scores every (object, interaction) pair against the agent's
/// deficits at the moment of choosing; by the time the agent has walked
/// there those deficits have moved, so re-deriving the choice could pick
/// a different interaction than the one that actually won.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub object: Entity,
    /// Index into the target object's `interactions` in the content pack.
    pub interaction: u32,
}

/// Marks an agent that sampled wandering rather than another activity.
/// `select_action` owns this decision; `idle::wander` draws its destination
/// and pause without repeating the candidate scoring and pathfinding sweep.
/// A committed stroll and pause finish before ordinary selection resumes.
#[derive(Component, Debug, Clone, Copy)]
pub struct Restless;

/// How many consecutive ticks this sim has spent at or below
/// `exhaustion_energy` - the one thing the need system cannot remember.
///
/// **Energy clamps at zero, and that is why this has to exist.** A sim
/// pinned at 0 for one tick and a sim pinned at 0 for a thousand read
/// identically off `Needs`, so nothing downstream can tell "just ran out"
/// from "has been on empty all afternoon". The circadian curve alone
/// therefore cannot promise that an exhausted sim eventually sleeps: at a
/// deep enough daytime trough it would refuse a bed no matter how long
/// the sim had been upright.
///
/// Counting up rather than storing a wall-clock deadline, because a
/// deadline is a fact about WHEN and this is a fact about HOW LONG.
/// Pausing the game, or loading a save into a different hour, must not
/// change how tired somebody is.
///
/// Saved, and that is not optional: [D12] hashes the world, so a reloaded
/// sim whose counter restarted would diverge from one that had run
/// continuously, and the divergence would look like a rounding bug rather
/// than like missing state.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SleepPressure {
    pub ticks: u32,
}

/// Marks an agent waiting for an occupied object or conversation partner.
/// Autonomy can sample waiting, weighted by contested utility, alongside
/// available activities and wandering. Player orders also set this marker
/// when their requested target is occupied.
/// `stall_reason_of` projects it to the selected-person HUD; the marker is
/// diagnostic and does not determine which activity the Sim chooses next.
#[derive(Component, Debug, Clone, Copy)]
pub struct Blocked;

/// How long an idle agent waits before strolling somewhere new.
///
/// Counted down only while the agent is standing still, since the wander
/// system skips anything that still has a `Path`. So the value is the
/// gap BETWEEN wanders rather than a cooldown that expires mid-walk,
/// which is what stops a sim pacing every single tick.
///
/// `idle::wander` draws the pause from the simulation generator. Selection
/// clears it when critical needs interrupt or another activity takes ownership;
/// player commands replace a stroll or pause immediately.
#[derive(Component, Debug, Clone, Copy)]
pub struct Wander {
    pub pause_ticks: u32,
}

/// Marks the one agent the player has selected.
///
/// **Selection lives in the simulation rather than in the shell**, per
/// [D-5], and that is a determinism decision rather than a tidiness one:
/// a replay has to reproduce it, and the only state a replay reproduces
/// is state the simulation owns. The DOM holds an entity index and reads
/// everything else back through the bridge each frame.
///
/// A marker rather than a resource holding an `Entity`, because "which
/// entities carry this component" is a question the ECS already answers
/// and an `Entity` in a resource can outlive the entity it names.
/// Uniqueness - at most one agent selected - is the command drain's
/// invariant, not this type's.
#[derive(Component, Debug, Clone, Copy)]
pub struct Selected;

/// One player-issued instruction: use this object, this way.
///
/// The interaction is a `u32` rather than the `usize` the milestone plan
/// sketched, so that it is the same width as [`Target::interaction`] and
/// [`Eating::interaction`] - the two fields it is copied into. A `usize`
/// is 64 bits natively and 32 on wasm32, and a platform-width integer
/// inside simulation state is the shape of a determinism bug even when
/// today's values could never reach the difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    /// Identity of a scoped cleanup order; ordinary object and social orders omit it.
    pub cleanup: Option<u32>,
    pub chore: Option<u32>,
    pub object: Entity,
    /// Index into that object's `interactions` in the content pack.
    pub interaction: u32,
}

/// An agent's player-issued intents, front first - [D-3].
///
/// **This is a simulation structure, not UI scaffolding.** A directed
/// action has to beat autonomy or clicking feels ignored, so
/// `select_action` skips any agent whose queue is non-empty and
/// `serve_intents` turns the front intent into a `Target`. The intent
/// the sim is carrying out is popped when the interaction it names
/// completes. It is usually the front entry, and not always: a
/// front-placed order that cannot be served yet waits ahead of it (see
/// [`IntentQueue::contains`]), so completion and cancellation match the
/// served intent wherever it sits.
///
/// # `pop` takes from the FRONT
///
/// It pairs with [`IntentQueue::front`], not with `Vec::pop`. A queue
/// whose `pop` returned the back would silently serve the player's
/// instructions in reverse, which is the kind of thing that reads as
/// "the game ignored my click" rather than as an inverted container.
/// `pop_removes_the_front_so_intents_are_served_in_the_order_issued` is
/// what pins it.
///
/// `Vec` rather than `VecDeque` because the depth is a handful of
/// entries: removing from the front is a memmove of at most a few
/// elements, which is cheaper than the extra indirection, and it keeps
/// the type as plain as `CommandQueue`.
/// Stable identity within one person's queue. IDs are never reused after clearing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedOrder {
    pub id: u64,
    pub intent: Intent,
    pub title_id: Option<String>,
}

#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct IntentQueue {
    entries: Vec<QueuedOrder>,
    next_id: u64,
}

impl IntentQueue {
    pub fn from_intents(intents: Vec<Intent>) -> Self {
        let mut queue = Self::default();
        for intent in intents {
            queue.push(intent);
        }
        queue
    }

    pub fn from_entries(entries: Vec<QueuedOrder>, next_id: u64) -> Option<Self> {
        let mut ids = std::collections::BTreeSet::new();
        if entries.iter().any(|e| e.id >= next_id || !ids.insert(e.id)) {
            return None;
        }
        Some(Self { entries, next_id })
    }
    pub fn entries(&self) -> &[QueuedOrder] {
        &self.entries
    }
    pub fn next_id(&self) -> u64 {
        self.next_id
    }
    pub fn can_allocate(&self) -> bool {
        self.next_id < u64::MAX
    }
    pub fn insert_order(
        &mut self,
        intent: Intent,
        title_id: Option<String>,
        front: bool,
    ) -> Option<u64> {
        let next = self.next_id.checked_add(1)?;
        let id = self.next_id;
        let entry = QueuedOrder {
            id,
            intent,
            title_id,
        };
        if front {
            self.entries.insert(0, entry);
        } else {
            self.entries.push(entry);
        }
        self.next_id = next;
        Some(id)
    }
    pub fn order(&self, id: u64) -> Option<&QueuedOrder> {
        self.entries.iter().find(|e| e.id == id)
    }
    pub fn remove_order(&mut self, id: u64) -> Option<QueuedOrder> {
        let index = self.entries.iter().position(|e| e.id == id)?;
        Some(self.entries.remove(index))
    }
    pub fn push(&mut self, intent: Intent) {
        self.insert_order(intent, None, false);
    }
    pub fn push_front(&mut self, intent: Intent) {
        self.insert_order(intent, None, true);
    }
    pub fn pop_back_order(&mut self) -> Option<QueuedOrder> {
        self.entries.pop()
    }
    pub fn pop_back(&mut self) -> Option<Intent> {
        self.pop_back_order().map(|e| e.intent)
    }
    /// Ordinary pair helpers cannot complete a selected-title order.
    pub fn contains(&self, intent: Intent) -> bool {
        self.entries
            .iter()
            .any(|e| e.title_id.is_none() && e.intent == intent)
    }
    pub fn names(&self, object: Entity) -> bool {
        self.entries.iter().any(|e| e.intent.object == object)
    }
    pub fn remove_first(&mut self, intent: Intent) -> bool {
        if let Some(index) = self
            .entries
            .iter()
            .position(|e| e.title_id.is_none() && e.intent == intent)
        {
            self.entries.remove(index);
            true
        } else {
            false
        }
    }
    pub fn front(&self) -> Option<Intent> {
        self.entries.first().map(|e| e.intent)
    }
    pub fn pop(&mut self) -> Option<Intent> {
        if self.entries.is_empty() {
            None
        } else {
            Some(self.entries.remove(0).intent)
        }
    }
    pub fn retain(&mut self, keep: impl FnMut(&QueuedOrder) -> bool) {
        self.entries.retain(keep);
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Borrowed intent projection for consumers that do not need queue metadata.
    pub fn intents(&self) -> impl ExactSizeIterator<Item = &Intent> {
        self.entries.iter().map(|e| &e.intent)
    }
}

/// How tired of each interaction a sim currently is - [S2].
///
/// **The name is `habituation`**, the psychological term for a diminished
/// response to a repeated stimulus. It applies identically to the same meal,
/// the same television, the same gym and the same person, which is why it is not
/// called satiation: that word imports a food metaphor into a mechanic with
/// nothing to do with food.
///
/// # What it is keyed on, and why not the object
///
/// One value per `(ObjectDefId, interaction index)` - an **interaction**, not a
/// placed entity and not a need.
///
/// Not the entity, because eating at three different tables is one activity
/// while eating three different meals is not, and keying on the entity would
/// make a household with four identical chairs four separate novelties. Not the
/// need, because "tired of reading" and "tired of watching television" are
/// different feelings that both satisfy `fun`.
///
/// # Why a sorted Vec rather than a map
///
/// It is iterated by `world_hash`, and a digest over an unordered container is
/// a digest that depends on insertion history - which is [D12]'s whole problem.
/// `HashMap` iteration order is unspecified; `BTreeMap` would work but costs a
/// dependency-shaped decision for a container that holds one entry per
/// interaction a sim has ever performed, which is single digits.
///
/// So: a `Vec` kept sorted by key, with a binary search to find an entry. The
/// invariant is maintained by [`Self::bump`], which is the only thing that
/// inserts.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Habituation(Vec<(ObjectDefId, u32, f32)>);

impl Habituation {
    /// How habituated this sim is to one interaction, from 0 up to the cap
    /// [`Self::bump`] was given. An interaction never performed reads 0.
    /// Above 1 is overdoing ([OD-model] in
    /// `docs/specs/2026-10-06-overdoing-it.md`): appeal and the details meter
    /// read at most 1 and need delivery ignores habituation, so the part
    /// above 1 is for mood ([OD-moodlets]).
    pub fn get(&self, object: ObjectDefId, interaction: u32) -> f32 {
        match self.find(object, interaction) {
            Ok(i) => self.0[i].2,
            Err(_) => 0.0,
        }
    }
    /// Raises one interaction's habituation by `amount`, capped at `cap`.
    /// Every simulation caller passes the tuned `habituation_max`, so the
    /// cap lives in content rather than here.
    ///
    /// Inserting at the searched position is what keeps the Vec sorted, and the
    /// sort is what makes `world_hash` reproducible.
    pub fn bump(&mut self, object: ObjectDefId, interaction: u32, amount: f32, cap: f32) {
        match self.find(object, interaction) {
            Ok(i) => self.0[i].2 = (self.0[i].2 + amount).min(cap),
            Err(i) => self
                .0
                .insert(i, (object, interaction, amount.clamp(0.0, cap))),
        }
    }
    /// Decays every entry by `amount`, dropping any that reach zero.
    ///
    /// **Dropping is not just tidiness.** An entry pinned at 0.0 is
    /// indistinguishable in behaviour from an absent one, so keeping it would
    /// let two sims with identical behaviour hold different `Habituation`
    /// values - and therefore hash differently - purely because of what they
    /// had done hours ago. Removing them keeps the digest a function of state
    /// that matters.
    pub fn decay(&mut self, amount: f32) {
        for entry in self.0.iter_mut() {
            entry.2 -= amount;
        }
        self.0.retain(|entry| entry.2 > 0.0);
    }
    /// Sets one interaction's habituation to exactly `value`, as the admin
    /// panel does ([AP-e-rep]). A value of zero or below removes the entry,
    /// for the reason [`Self::decay`] drops entries at zero: an entry pinned
    /// at 0.0 behaves as an absent one and must not hash differently from it.
    /// Inserting at the searched position keeps the Vec sorted.
    pub fn set(&mut self, object: ObjectDefId, interaction: u32, value: f32) {
        match (self.find(object, interaction), value > 0.0) {
            (Ok(i), true) => self.0[i].2 = value,
            (Ok(i), false) => {
                self.0.remove(i);
            }
            (Err(i), true) => self.0.insert(i, (object, interaction, value)),
            (Err(_), false) => {}
        }
    }
    /// Every entry, in key order. For `world_hash` and for tests.
    pub fn entries(&self) -> &[(ObjectDefId, u32, f32)] {
        &self.0
    }
    fn find(&self, object: ObjectDefId, interaction: u32) -> Result<usize, usize> {
        self.0
            .binary_search_by(|(o, i, _)| (o.0, *i).cmp(&(object.0, interaction)))
    }
}

/// How this sim feels about each other sim it has ever dealt with -
/// [H5] in `docs/specs/2026-07-30-household-and-relationships-design.md`.
///
/// One `f32` per **ordered** pair, in `-1.0..=1.0`, where 0 is a
/// stranger: A's feeling about B lives on A and B's about A lives on B,
/// so unrequited is a real state and the asymmetry costs nothing. One
/// number rather than a friendship/romance/respect vector, because one
/// is enough to change choice and the extra dimensions should wait for
/// something in the game that distinguishes them.
///
/// Keyed on [`SimId`] rather than `Entity` for exactly the reason
/// `SimId` exists: entity indices are reused after death, and a grudge
/// that silently transfers to whoever is born next is [L47] wearing a
/// different hat.
///
/// A sorted `Vec` with the same shape, the same invariant-holder
/// ([`Self::bump`] is the only inserter) and the same reason as
/// [`Habituation`]: `world_hash` iterates it, and a digest over an
/// unordered container depends on insertion history.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Relationships(Vec<(SimId, f32)>);

impl Relationships {
    /// How this sim feels about `other`, in `-1.0..=1.0`. A stranger
    /// reads 0.
    pub fn feeling(&self, other: SimId) -> f32 {
        match self.find(other) {
            Ok(i) => self.0[i].1,
            Err(_) => 0.0,
        }
    }
    /// Moves the feeling toward `other` by `amount` - which may be
    /// negative, the day an interaction sours one - clamped to
    /// `-1.0..=1.0`.
    ///
    /// Inserting at the searched position keeps the Vec sorted, and the
    /// sort is what makes `world_hash` reproducible.
    pub fn bump(&mut self, other: SimId, amount: f32) {
        match self.find(other) {
            Ok(i) => self.0[i].1 = (self.0[i].1 + amount).clamp(-1.0, 1.0),
            Err(i) => self.0.insert(i, (other, amount.clamp(-1.0, 1.0))),
        }
    }
    /// Drifts every entry toward ZERO by `amount` - a grudge fades on
    /// the same clock a friendship does - dropping any that arrive.
    ///
    /// Dropping is the same digest argument as [`Habituation::decay`]:
    /// an entry pinned at 0.0 behaves exactly like an absent one, so
    /// keeping it would let two sims with identical behaviour hash
    /// differently because of who they once knew.
    ///
    /// The over-shoot clamp is what makes zero REACHABLE: a feeling
    /// smaller than `amount` snaps to zero rather than oscillating
    /// across it forever at one `amount` per tick.
    pub fn decay(&mut self, amount: f32) {
        self.decay_except(amount, &[]);
    }

    /// Relationships toward dead people retain their value for grief.
    pub fn decay_except(&mut self, amount: f32, preserved: &[SimId]) {
        for entry in self.0.iter_mut() {
            if preserved.contains(&entry.0) {
                continue;
            }
            if entry.1 > 0.0 {
                entry.1 = (entry.1 - amount).max(0.0);
            } else {
                entry.1 = (entry.1 + amount).min(0.0);
            }
        }
        self.0.retain(|entry| entry.1 != 0.0);
    }
    /// Sets the feeling toward `other` to exactly `value`, clamped to
    /// `-1.0..=1.0`, as the admin panel does ([AP-e-feel]). Zero removes
    /// the entry, as [`Self::decay`] does: an entry pinned at 0.0 behaves as
    /// an absent one and must not hash differently from it.
    pub fn set(&mut self, other: SimId, value: f32) {
        let value = value.clamp(-1.0, 1.0);
        match (self.find(other), value != 0.0) {
            (Ok(i), true) => self.0[i].1 = value,
            (Ok(i), false) => {
                self.0.remove(i);
            }
            (Err(i), true) => self.0.insert(i, (other, value)),
            (Err(_), false) => {}
        }
    }
    /// Every entry, in key order. For `world_hash` and for tests.
    pub fn entries(&self) -> &[(SimId, f32)] {
        &self.0
    }
    fn find(&self, other: SimId) -> Result<usize, usize> {
        self.0.binary_search_by(|(id, _)| id.cmp(&other))
    }
}

/// How well this sim's LIFE is going - the second axis, [E1] in
/// `docs/specs/2026-08-01-m2e-satisfaction-hobbies-career-design.md`.
///
/// A bounded long-term assessment. Activity completions and career shifts
/// pay authored yields, conditions scale activity accrual, and neglect costs
/// points. Sustained mood also contributes each tick, in either direction,
/// under [MW-satisfaction]. Objects never advertise satisfaction as a need.
///
/// Non-negative: a life cannot owe. [`Self::add`] holds the invariant
/// so `world_hash`, which digests this, never sees a sign a replay
/// could disagree about.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Satisfaction(f32);

impl Default for Satisfaction {
    fn default() -> Self {
        Self(Self::INITIAL)
    }
}

impl Satisfaction {
    pub const INITIAL: f32 = 50.0;
    pub const MAX: f32 = 100.0;
    pub const REWARD_SCALE: f32 = 0.001;
    /// Restore an exact score, saturating historical totals above the new cap.
    pub fn from_value(value: f32) -> Self {
        Self(value.clamp(0.0, Self::MAX))
    }
    /// The current assessment, between zero and 100.
    pub fn value(&self) -> f32 {
        self.0
    }
    /// Moves the total by `amount` - negative for the neglect bleed -
    /// clamped to the assessment's zero-to-100 range.
    pub fn add(&mut self, amount: f32) {
        self.0 = (self.0 + amount).clamp(0.0, Self::MAX);
    }

    /// Convert authored activity or career reward units to long-term points.
    pub fn reward(&mut self, authored_amount: f32) {
        self.add(authored_amount * Self::REWARD_SCALE);
    }
}

#[cfg(test)]
mod satisfaction_tests {
    use super::Satisfaction;

    #[test]
    fn starts_neutral() {
        assert_eq!(Satisfaction::default().value(), 50.0);
    }

    #[test]
    fn clamps_both_ends() {
        let mut score = Satisfaction::from_value(50.0);
        score.add(70.0);
        assert_eq!(score.value(), 100.0);
        score.add(-110.0);
        assert_eq!(score.value(), 0.0);
    }

    #[test]
    fn converts_authored_reward_units() {
        let mut score = Satisfaction::from_value(0.0);
        score.reward(1000.0);
        assert_eq!(score.value(), 1.0);
    }

    #[test]
    fn restores_exact_values_and_saturates_historical_totals_idempotently() {
        for (saved, expected) in [
            (0.0, 0.0),
            (24.25, 24.25),
            (50.0, 50.0),
            (100.0, 100.0),
            (12345.0, 100.0),
        ] {
            let score = Satisfaction::from_value(saved);
            assert_eq!(score.value(), expected);
            assert_eq!(Satisfaction::from_value(score.value()), score);
        }
    }
}

/// The activity tags this sim loves - [E2]. Content, copied from the
/// compiled household member at spawn, and NOT hashed: like
/// `Personality`, it is derivable from the pack for as long as nothing
/// mutates it, and the day something does (acquiring a hobby in play)
/// it enters `world_hash` on the same expiry note personality carries.
///
/// A `Vec` of the pack's own strings rather than interned indices: it
/// is read once per COMPLETION, not per tick, and the pack has no tag
/// table to index into - inventing one for this read rate would be
/// mechanism without a customer.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Hobbies(pub Vec<String>);

impl Hobbies {
    /// Whether any of `tags` is a hobby of this sim - the one question
    /// the payout asks.
    pub fn loves_any(&self, tags: &[String]) -> bool {
        tags.iter().any(|tag| self.0.contains(tag))
    }
}

/// Per-sim trait state - [E3]. Entries are `(index into the pack's
/// trait list, state)`, sorted by index; the state is a capability's
/// LEVEL or a condition's SEVERITY, and 0.0 for a stateless
/// disposition. In the world hash: capabilities learn and conditions
/// are managed, so two replays must agree on both.
///
/// A sorted `Vec` with one inserter, the same shape and reasons as
/// [`Habituation`] and [`Relationships`]: `world_hash` iterates it.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Traits(Vec<(u32, f32)>);

impl Traits {
    /// Built at spawn from the worn trait indices and each one's
    /// starting state (level, severity, or 0.0 for a disposition).
    ///
    /// Indices must be unique: `set_state`'s binary search would update
    /// one duplicate and leave the other stale. The content gate makes a
    /// duplicate unbuildable (`DuplicateWornTrait` in terri-data), so
    /// the assert documents the contract for any FUTURE caller - trait
    /// acquisition, a save loader - rather than guarding live content.
    pub fn from_entries(mut entries: Vec<(u32, f32)>) -> Self {
        entries.sort_unstable_by_key(|(index, _)| *index);
        debug_assert!(
            entries.windows(2).all(|w| w[0].0 != w[1].0),
            "duplicate trait index in Traits::from_entries - the compile \
             step rejects a trait worn twice, so this caller bypassed it"
        );
        Self(entries)
    }
    /// The state of the worn trait at `index`, or `None` if this sim
    /// does not wear it.
    pub fn state(&self, index: u32) -> Option<f32> {
        self.find(index).ok().map(|i| self.0[i].1)
    }
    /// Sets a WORN trait's state, clamped to `0..=1`; a trait this sim
    /// does not wear is ignored rather than acquired - acquisition is a
    /// future mechanic with its own rules, not a side effect of a
    /// clamp.
    pub fn set_state(&mut self, index: u32, value: f32) {
        if let Ok(i) = self.find(index) {
            self.0[i].1 = value.clamp(0.0, 1.0);
        }
    }
    /// Every entry, in key order. For `world_hash` and for tests.
    pub fn entries(&self) -> &[(u32, f32)] {
        &self.0
    }
    fn find(&self, index: u32) -> Result<usize, usize> {
        self.0.binary_search_by(|(i, _)| i.cmp(&index))
    }
}

/// [SK-model]: practice per pack skill index; level and progress are
/// derived by the simulation's ladder; in the world hash through the
/// `skills-v1` block. Entries are `(index into the pack's skill list,
/// practice)`, sorted by index, at most one per skill. A skill with no
/// entry has practice 0.0. See `docs/specs/2026-10-05-skills.md`.
///
/// The same sorted-`Vec` shape as [`Traits`], for the same reason: the
/// world hash and the save iterate it in key order.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Skills(Vec<(u32, f32)>);

impl Skills {
    /// Built from `(skill index, practice)` pairs in any order. Indices
    /// must be unique, as in [`Traits::from_entries`]: `set_practice`
    /// would update one duplicate and leave the other stale.
    pub fn from_entries(mut entries: Vec<(u32, f32)>) -> Self {
        entries.sort_unstable_by_key(|(index, _)| *index);
        debug_assert!(
            entries.windows(2).all(|w| w[0].0 != w[1].0),
            "duplicate skill index in Skills::from_entries"
        );
        Self(entries)
    }
    /// The practice held for the skill at `index`, or 0.0 when this person
    /// has no entry for it.
    pub fn practice(&self, index: u32) -> f32 {
        self.find(index).map_or(0.0, |i| self.0[i].1)
    }
    /// Sets the practice for the skill at `index`, inserting an entry when
    /// there is none. A negative value is stored as 0.0. The upper bound
    /// is the ladder's, which this component does not know; callers clamp
    /// against it.
    pub fn set_practice(&mut self, index: u32, value: f32) {
        let value = value.max(0.0);
        match self.find(index) {
            Ok(i) => self.0[i].1 = value,
            Err(i) => self.0.insert(i, (index, value)),
        }
    }
    /// Every entry, in key order.
    pub fn entries(&self) -> &[(u32, f32)] {
        &self.0
    }
    /// Whether this person holds no entry at all.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn find(&self, index: u32) -> Result<usize, usize> {
        self.0.binary_search_by(|(i, _)| i.cmp(&index))
    }
}

/// [OA-values]: how this person feels about each affinity kind, one value
/// per kind in the pack's kinds order, each in -1.0 (hates) ..= 1.0
/// (loves). See `docs/specs/2026-10-06-object-affinities.md`. In the world
/// hash through the `affinities-v1` block, which reads only values that are
/// not exactly 0.0, so a person holding none hashes as one with no
/// component.
///
/// Dense rather than the sorted pairs of [`Skills`]: every person is drawn
/// a value for every kind at spawn, so nearly every entry is non-zero.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Affinities(Vec<f32>);

impl Affinities {
    /// One value per kind, in kinds order. Each is clamped into
    /// -1.0..=1.0, and NaN is stored as 0.0, so a stored value is always
    /// one a save can carry.
    pub fn from_values(values: Vec<f32>) -> Self {
        Self(
            values
                .into_iter()
                .map(|value| {
                    if value.is_nan() {
                        0.0
                    } else {
                        value.clamp(-1.0, 1.0)
                    }
                })
                .collect(),
        )
    }
    /// The value for the kind at `kind`, or 0.0 past the end of the list.
    pub fn value(&self, kind: u32) -> f32 {
        self.0.get(kind as usize).copied().unwrap_or(0.0)
    }
    /// Every value, in kinds order.
    pub fn values(&self) -> &[f32] {
        &self.0
    }
}

/// This attempt is FAILING - a capability roll came up short when the
/// interaction began ([E3]). Carried beside `Eating` for the length of
/// the attempt; `delta_scale` is what the advertised BENEFITS deliver
/// (costs still bite in full, the standing `scaled_delta` rule), and a
/// fumbled completion pays no satisfaction while still teaching.
///
/// A separate component rather than a field on `Eating`, because
/// absence IS the common case (success, scale 1.0) and every fixture
/// that builds a meal by hand should not have to say so. Deliberately
/// NOT in the world hash, like `Eating` itself: transient action state,
/// reproduced by the same PRNG draw on any replay.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Fumbled {
    pub delta_scale: f32,
}

/// The job this sim holds - an index into the pack's career list
/// ([E4]). Spawn-time content like [`Hobbies`], and NOT hashed for the
/// Personality reason: derivable from the pack, immutable in M2e.
/// **That exclusion expires the moment anything mutates one** - a quit
/// or choose-career command - at which point this joins the hash the
/// way `Traits` did.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Career(pub u32);

/// This sim is walking a commute - [E4]: `Outbound` to the street's exit
/// or the front door to start a shift, `Inbound` from where it reappeared
/// to the door's landing after one. The direction is state, written by
/// whoever starts the walk, because the walk's end cannot tell them apart:
/// a worker standing on the commute's end when the shift starts arrives
/// on the shift tick without moving, and a position read as "not on the
/// door" would send it home from a shift it never clocked in to.
/// Transient action state of the same class as `Eating` and `Fumbled`,
/// deliberately NOT hashed: reproduced by the day clock on any replay.
/// A save carries only the marker, so a load reads the direction back off
/// the saved walk's destination.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commuting {
    /// Walking out to start a shift.
    Outbound,
    /// Walking home to the door's landing after a shift.
    Inbound,
}

/// This sim is off the lot, working - the rabbit hole ([E4]). Counts
/// down to the return. IN the world hash: it ticks, so two replays
/// must agree on it, exactly the `Satisfaction` argument.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtWork {
    pub remaining_ticks: u32,
}

/// The household's money - [E4]. One number for the whole lot rather
/// than per sim, because the household is the economic unit build mode
/// will spend from. `i64` so a future bill can take it negative
/// without a wrap. In the world hash.
///
/// **In cents** since land expansion (issue 254): a dollar is 100. Prices
/// authored in whole dollars (furniture, books, pay) multiply by
/// [`Funds::CENTS_PER_DOLLAR`] at the moment they are charged or paid.
/// The schema-one save field keeps whole dollars, rounded down; schema
/// thirteen saves the cents.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Funds(pub i64);

impl Funds {
    pub const CENTS_PER_DOLLAR: i64 = 100;

    /// Whole dollars, rounded down, as the interface shows funds.
    pub fn dollars(self) -> i64 {
        self.0.div_euclid(Self::CENTS_PER_DOLLAR)
    }

    pub fn from_dollars(dollars: i64) -> Self {
        Self(dollars * Self::CENTS_PER_DOLLAR)
    }
}

/// The chain this sim is partway through - [K4]'s program counter.
/// `chain` indexes the pack's chain list, `step` the next (or current)
/// step to run. IN the world hash: it is the resume state, and two
/// replays must agree on where every dinner stands.
///
/// Survives every preemption on purpose - a player click, a career
/// shift - and is removed by exactly two things: the terminal step's
/// completion, and an explicit `CancelIntents` (stop means stop).
///
/// `fumble_scale` is the chain's own fumble record, IN here rather
/// than on the transient `Fumbled` deliberately: a ruined dinner must
/// stay ruined through a preemption, and `Fumbled` is cleared by
/// every preemption path on purpose. 1.0 is a clean run; a tagged
/// step's failed roll writes its `fail_delta_scale` here and the
/// terminal delivery reads it.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ChainState {
    pub chain: u32,
    pub step: u32,
    pub fumble_scale: f32,
}

impl ChainState {
    /// A fresh chain at its first step, unfumbled.
    pub fn begin(chain: u32) -> Self {
        Self {
            chain,
            step: 0,
            fumble_scale: 1.0,
        }
    }
    /// Whether any step's capability roll failed so far.
    pub fn fumbled(&self) -> bool {
        self.fumble_scale < 1.0
    }
}

/// The item in this sim's hands, as an index into the pack's item
/// kinds - [K3]. IN the world hash. A COMPONENT rather than an entity
/// this milestone, deliberately: no shipped step puts anything down as
/// a world object, and the entity upgrade (with the project's first
/// despawn, [L47]'s minefield) lands with whatever first drops an
/// item. The working design names the trap.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carrying(pub u32);

/// A chain step in progress at its station - the chain's `Eating`.
/// Transient action state, deliberately NOT hashed (the Eating class:
/// reproduced by the same PRNG draw on any replay); [`ChainState`] is
/// the durable half. Which step is running is the counter's business,
/// so this carries only the clock.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepWork {
    pub remaining_ticks: u32,
}

/// The sampled length of the chain step whose [`StepWork`] is running.
///
/// Presentation only: progress-driven poses (the fridge reach) read it to
/// place a body within its step. It is not hashed and not saved, because the
/// length comes from the same generator draw on every replay; a loaded step
/// rebuilds it with [`StepWorkTotal::resumed`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepWorkTotal {
    pub ticks: u32,
}

impl StepWorkTotal {
    /// A loaded step's sampled length is not saved, so presentation assumes
    /// half of it has passed: a body saved mid-reach keeps reaching and still
    /// closes the door before the step ends.
    pub fn resumed(remaining_ticks: u32) -> Self {
        Self {
            ticks: remaining_ticks.saturating_mul(2),
        }
    }
}

/// The atlas sprite this entity is drawn with, when it differs from its
/// object definition's - [A-11]'s facing mechanism.
///
/// A placement may say `facing = "SW"`, and the compile step resolves
/// that to a concrete sprite index at build time; this component is how
/// the resolved index rides on the spawned entity so the render buffer
/// can read it. Presentation only: nothing in scoring, pathing or the
/// world hash reads it, exactly like `SimName`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteVariant(pub u32);

/// Runtime direction. An absent component uses the definition's base direction.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectFacing(pub crate::Facing);

/// The colourway a placed object is drawn in, an index into the content
/// pack's colourways - [RC-command] in `docs/specs/2026-09-22-colourways.md`.
/// An absent component is the first, the art as drawn; the component is
/// never stored holding the first. Saved and in the world hash.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colourway(pub u32);

/// A sim's stable identity - [H1] in
/// `docs/specs/2026-07-30-household-and-relationships-design.md`.
///
/// **This is deliberately not the entity index**, and the difference has a
/// scheduled arrival date rather than being theoretical. `bevy_ecs` reuses a
/// despawned entity's index for the next spawn, so anything keyed on the
/// index silently transfers to the new occupant - [L47] records the render
/// buffer learning this, and `drain_commands::resolve` documents living with
/// it at the wire boundary because JavaScript cannot carry a generation.
/// Three things need a name for a sim that survives all of that:
/// relationships (per-pair state pointing at *that* one), the save file
/// (an `Entity` is meaningless outside the `World` that minted it), and
/// eventually death, which is what makes index reuse reachable at all.
///
/// Allocated by [`SimIdAllocator`], monotonically, never reused.
#[derive(
    Component,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct SimId(pub u32);

/// The counter [`SimId`]s come from. A world resource rather than a static,
/// so two `Sim`s in one process - every test file - cannot interleave their
/// sequences, and so a save file can restore it and keep the guarantee.
#[derive(Resource, Debug, Default)]
pub struct SimIdAllocator(u32);

impl SimIdAllocator {
    /// Issues the next identity. Every call returns a fresh one; nothing
    /// hands them back. Named `issue` rather than `next` so it cannot be
    /// confused with `Iterator::next`, which clippy rightly flags: an
    /// allocator is not an iterator, and `for id in allocator` should not
    /// come close to compiling by accident.
    pub fn issue(&mut self) -> SimId {
        let id = SimId(self.0);
        self.0 += 1;
        id
    }
    /// How many have been issued, for the save file and for tests.
    pub fn issued(&self) -> u32 {
        self.0
    }

    /// An allocator that has already issued `count` identities, as a Load
    /// restores it: the next `issue` returns `SimId(count)`. Constant time,
    /// so restoring a saved count costs nothing whatever its size.
    pub fn resumed(count: u32) -> Self {
        Self(count)
    }
}

/// A sim's display name.
///
/// Presentation, not simulation: nothing scores it, `world_hash` must not
/// read it (a rename should not diverge a replay), and it is deliberately
/// NOT an identity - two sims may share a name, which is one of the reasons
/// [H1] rejected keying relationships on it.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct SimName(pub String);

/// The person's instinct for meeting needs before they become dangerous.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfPreservation(pub u8);

/// Who this sim is, as numbers - [H3].
///
/// Two dense arrays indexed by `NeedId::index`, plus a per-interaction
/// weight list. Two arrays and not one because the request that started
/// this was explicit: an introvert's `social` should drain slowly AND
/// refill generously, and those are different numbers read by different
/// systems - `decay_needs` reads `drain`, `tick_interactions` reads
/// `satisfaction`, and selection reads both `satisfaction` and
/// `dispositions` so what a sim seeks agrees with what delivery gives it.
///
/// Dense `[f32; NEED_COUNT]` here even though the authored TOML is sparse:
/// the compile step fills absences with 1.0, so every read site is an
/// index rather than a lookup-with-default that each caller could write
/// differently.
///
/// **Every multiplier defaults to 1.0 and every consumer treats a missing
/// `Personality` component as all-ones.** That is what keeps the world-hash
/// golden vectors still: their scenarios spawn bare agents, and a bare
/// agent must behave exactly as it did before personalities existed.
///
/// `dispositions` is the same shape as [`Habituation`] - a sorted
/// `Vec<(ObjectDefId, u32, f32)>` keyed per interaction - and that is
/// [S4]'s decision rather than a coincidence: dispositions, habituation
/// and affinities are one mechanism with several sources, and selection
/// multiplies them rather than each growing its own lookup system. A
/// weight of 0 is legal and is the "fear of couches" the design brief
/// asks for: the interaction's benefit scores as nothing, so the sim
/// never chooses it, while a commanded use still works because commands
/// do not consult scoring.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Personality {
    pub drain: [f32; NEED_COUNT],
    pub satisfaction: [f32; NEED_COUNT],
    dispositions: Vec<(ObjectDefId, u32, f32)>,
    /// Sleep-schedule displacement in ticks: negative is earlier, positive later.
    /// [ML-chrono]. Public because selection reads it directly, and 0 -
    /// "sleeps when everyone else does" - is what every sim had before
    /// the rhythm existed.
    ///
    /// This is the line that stops the household going to bed on the same
    /// tick, which reads as a screensaver rather than as a home.
    pub chronotype_offset_ticks: i32,
}

impl Personality {
    /// Multipliers of 1.0 everywhere: the sim personalities were bolted
    /// onto, behaving exactly as before they existed.
    pub fn neutral() -> Self {
        Personality {
            drain: [1.0; NEED_COUNT],
            satisfaction: [1.0; NEED_COUNT],
            dispositions: Vec::new(),
            chronotype_offset_ticks: 0,
        }
    }

    /// A personality with the given dispositions, sorted here so no caller
    /// can construct an unsorted one: `disposition` binary-searches, and
    /// the list's iteration order must be deterministic for anything that
    /// ever walks it, including the world hash, which includes the
    /// multipliers, the dispositions and the chronotype field.
    pub fn with_dispositions(
        drain: [f32; NEED_COUNT],
        satisfaction: [f32; NEED_COUNT],
        mut dispositions: Vec<(ObjectDefId, u32, f32)>,
    ) -> Self {
        dispositions.sort_by_key(|(object, interaction, _)| (object.0, *interaction));
        Personality {
            drain,
            satisfaction,
            dispositions,
            chronotype_offset_ticks: 0,
        }
    }

    /// This sim's weight on one interaction. Unlisted reads 1.0 - most
    /// sims feel nothing in particular about most furniture.
    pub fn disposition(&self, object: ObjectDefId, interaction: u32) -> f32 {
        match self
            .dispositions
            .binary_search_by(|(o, i, _)| (o.0, *i).cmp(&(object.0, interaction)))
        {
            Ok(i) => self.dispositions[i].2,
            Err(_) => 1.0,
        }
    }

    /// Every disposition, in key order. `Sim::world_hash` walks this list
    /// in its `personality-effects-v1` block.
    pub fn dispositions(&self) -> &[(ObjectDefId, u32, f32)] {
        &self.dispositions
    }
}

impl Default for Personality {
    fn default() -> Self {
        Personality::neutral()
    }
}

/// An in-progress ordinary object interaction: a reference into the content
/// pack plus how much of it is left.
///
/// It names the object DEFINITION rather than the object entity, so the
/// deltas being delivered stay resolvable for the whole interaction even
/// if the entity changes underneath it. `Target` is what still names the
/// entity, because releasing the reservation needs one.
///
/// The historical name is narrower than the component's job. Eating, sleep,
/// washing, reading, and every other ordinary object interaction share this
/// state. Player-facing activity must therefore come from the authored
/// interaction, never from this type name.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eating {
    pub object: ObjectDefId,
    /// Index into that object's `interactions` in the content pack.
    pub interaction: u32,
    pub remaining_ticks: u32,
}

/// An in-progress conversation, carried by the INITIATOR only - [H4].
///
/// The partner carries nothing but `Reserved`, exactly as a fridge in use
/// does: one talk is one interaction with a person where the object would
/// be, and `tick_social` delivers to both participants from this single
/// record. Giving the partner a mirror component would mean two counters
/// that have to agree, and the first interruption would leave one behind.
///
/// A separate component from [`Eating`] rather than a variant inside it,
/// because `Eating` names an [`ObjectDefId`] and a social interaction has
/// no object behind it: `interaction` here indexes the pack's SOCIAL
/// vocabulary. The partner is an `Entity` rather than a `SimId` because
/// releasing the reservation on completion needs the entity, the same
/// reason `Target` holds one; the relationship bump resolves the `SimId`
/// at delivery time.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Socialising {
    /// Index into the content pack's `social` vocabulary.
    pub interaction: u32,
    pub partner: Entity,
    pub remaining_ticks: u32,
}

/// Which two voice clips this conversation is made of, carried by the
/// INITIATOR beside [`Socialising`].
///
/// **These indices decided the conversation's length, rather than the other
/// way round.** `Socialising::remaining_ticks` was set to the sum of the two
/// clips' durations when the pair was drawn, so the talking stops exactly
/// when the second clip runs out. Nothing has to cut audio short or pad it.
///
/// **A SEPARATE component from `Socialising` rather than two more fields on
/// it**, because a pack with fewer than two clips has no voice at all and
/// there is nothing honest to put in those fields. Absence is the "no voice"
/// case, and it is the case every test fixture is in; a conversation without
/// this component took an ordinary sampled duration, exactly as the game
/// behaved before the recordings existed.
///
/// **The simulation chooses, and the shell obeys.** The draw comes from the
/// world's seeded generator like every other decision, which is what lets a
/// headless run, a muted player, and a reloaded save all produce the same
/// conversation. The shell is handed these indices and plays what it is told;
/// it never picks, because a choice made in the presentation layer could not
/// be replayed.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationVoice {
    /// Index into the content pack's `voice_clips`, played first.
    pub first: u32,
    /// Index into the content pack's `voice_clips`, played when `first` ends.
    /// Never equal to `first`: hearing the same babble twice in one exchange
    /// reads as a glitch rather than as a reply.
    pub second: u32,
}

#[cfg(test)]
mod intent_queue_tests {
    //! `IntentQueue`'s methods are the kind `cargo mutants` is blind to:
    //! `push`, `clear` and `remove` are statements whose only effect is on
    //! state, and the sweep rewrites expressions rather than deleting
    //! statements. Deleting the body of `push` leaves a clean report and
    //! a queue that never holds anything. See docs/testing-protocol.md
    //! rule 2; these tests are the thing standing in for the sweep.

    use super::{Intent, IntentQueue};
    use bevy_ecs::prelude::{Entity, World};

    /// Three distinct live entities to point intents at.
    ///
    /// Spawned from a real `World` rather than built from raw indices so
    /// these tests keep compiling against whatever `Entity`'s
    /// construction API is, and so the three are genuinely distinct
    /// rather than distinct by assumption.
    fn three_objects() -> (Entity, Entity, Entity) {
        let mut world = World::new();
        let a = world.spawn_empty().id();
        let b = world.spawn_empty().id();
        let c = world.spawn_empty().id();
        assert!(
            a != b && b != c && a != c,
            "the fixture needs three distinct entities or order is \
             unobservable"
        );
        (a, b, c)
    }

    fn intent(object: Entity, interaction: u32) -> Intent {
        Intent {
            cleanup: None,
            chore: None,
            object,
            interaction,
        }
    }

    #[test]
    fn pop_removes_the_front_so_intents_are_served_in_the_order_issued() {
        // **The mutation this exists for:** `pop` taking from the back.
        // `Vec::pop` does exactly that and is one keystroke away, and a
        // queue that served the player's last click first would read as
        // the game ignoring the earlier ones.
        //
        // Three entries rather than two, deliberately. With two, "front
        // first" and "back first" are the only orders and a suite could
        // not tell either from "reverse the whole thing"; with three,
        // front-first is the only order that produces this sequence.
        let (a, b, c) = three_objects();
        let mut queue = IntentQueue::default();
        queue.push(intent(a, 0));
        queue.push(intent(b, 1));
        queue.push(intent(c, 2));

        assert_eq!(
            queue.len(),
            3,
            "push must actually add; a no-op body leaves every assertion \
             below satisfiable by an empty queue"
        );
        assert_eq!(queue.front(), Some(intent(a, 0)), "front is the oldest");

        assert_eq!(queue.pop(), Some(intent(a, 0)));
        assert_eq!(
            queue.front(),
            Some(intent(b, 1)),
            "popping the front must promote the NEXT intent, not the last"
        );
        assert_eq!(queue.pop(), Some(intent(b, 1)));
        assert_eq!(queue.pop(), Some(intent(c, 2)));
        assert_eq!(queue.pop(), None, "an exhausted queue yields nothing");
        assert!(queue.is_empty());
    }

    #[test]
    fn an_empty_queue_pops_nothing_rather_than_panicking() {
        // `Vec::remove(0)` panics on an empty vector, so the guard in
        // `pop` is a real mechanism rather than a formality. Nothing
        // outside this type checks emptiness before popping.
        let mut queue = IntentQueue::default();
        assert!(queue.is_empty(), "a fresh queue holds nothing");
        assert_eq!(queue.front(), None);
        assert_eq!(queue.pop(), None);
        assert_eq!(queue.len(), 0);
    }

    #[test]
    fn clear_empties_a_queue_that_was_not_empty() {
        // Both halves matter. `is_empty` is asserted FALSE first, because
        // that is the only input on which `clear` is observable at all -
        // the same gap `the_queue_drains_in_order_and_empties` had to
        // close for `CommandQueue`.
        let (a, b, _) = three_objects();
        let mut queue = IntentQueue::from_intents(vec![intent(a, 0), intent(b, 0)]);
        assert!(
            !queue.is_empty(),
            "the queue must start non-empty or clear has nothing to do"
        );
        assert_eq!(queue.len(), 2);

        queue.clear();

        assert!(queue.is_empty(), "clear must empty the queue");
        assert_eq!(queue.len(), 0);
        assert_eq!(queue.front(), None);
    }

    #[test]
    fn from_intents_preserves_the_order_it_was_given() {
        // The constructor a save file and every fixture below reach for.
        // Reversing it here would invert the order the sim serves them
        // in, which no other test in this module could see.
        let (a, b, c) = three_objects();
        let mut queue = IntentQueue::from_intents(vec![intent(c, 2), intent(a, 0), intent(b, 1)]);
        assert_eq!(queue.pop(), Some(intent(c, 2)));
        assert_eq!(queue.pop(), Some(intent(a, 0)));
        assert_eq!(queue.pop(), Some(intent(b, 1)));
    }

    #[test]
    fn an_intent_carries_its_own_interaction_index_rather_than_a_shared_one() {
        // Two intents naming the SAME object and different interactions.
        // Without this, an `Intent` that dropped its interaction field -
        // or a `push` that stamped a constant into it - would be
        // invisible: every other fixture here uses interaction 0 on
        // distinct objects, which is the input domain that cannot see it
        // ([L34]).
        let (a, _, _) = three_objects();
        let mut queue = IntentQueue::default();
        queue.push(intent(a, 0));
        queue.push(intent(a, 3));

        assert_eq!(queue.pop(), Some(intent(a, 0)));
        assert_eq!(
            queue.pop(),
            Some(intent(a, 3)),
            "the second intent must keep its own interaction index"
        );
    }

    #[test]
    fn push_front_makes_the_new_intent_the_next_one_served_and_keeps_the_rest_in_order() {
        // Three entries already queued and a fourth pushed to the FRONT.
        // Three rather than one, so the mutants `insert(1, ..)` and
        // `push` (insert at the back) each produce a different sequence
        // from the one asserted here; with a single entry `insert(1, ..)`
        // and `push` agree.
        let (a, b, c) = three_objects();
        let mut queue = IntentQueue::from_intents(vec![intent(a, 0), intent(b, 1), intent(c, 2)]);

        queue.push_front(intent(c, 7));

        assert_eq!(queue.len(), 4, "push_front must actually add");
        assert_eq!(
            queue.front(),
            Some(intent(c, 7)),
            "the front-placed intent is served next"
        );
        assert_eq!(queue.pop(), Some(intent(c, 7)));
        assert_eq!(
            queue.intents().copied().collect::<Vec<_>>(),
            &[intent(a, 0), intent(b, 1), intent(c, 2)],
            "everything that was waiting resumes in its original order"
        );
    }

    #[test]
    fn pop_back_removes_the_last_intent_and_leaves_the_front_alone() {
        let (a, b, c) = three_objects();
        let mut queue = IntentQueue::from_intents(vec![intent(a, 0), intent(b, 1), intent(c, 2)]);

        assert_eq!(
            queue.pop_back(),
            Some(intent(c, 2)),
            "pop_back takes the intent that would have been served LAST"
        );
        assert_eq!(
            queue.intents().copied().collect::<Vec<_>>(),
            &[intent(a, 0), intent(b, 1)]
        );
        assert_eq!(queue.front(), Some(intent(a, 0)), "the front is untouched");

        let mut empty = IntentQueue::default();
        assert_eq!(empty.pop_back(), None, "an empty queue yields nothing");
    }

    #[test]
    fn remove_first_takes_the_matching_intent_wherever_it_sits_and_only_one_copy() {
        // The served intent second in line behind a blocked front order,
        // and a duplicate of it further back: completing it must remove
        // exactly the earlier copy and leave the front and the duplicate.
        // `(a, 0)` and `(a, 3)` share an object, so a match on the object
        // alone would take the wrong one.
        let (a, b, _) = three_objects();
        let mut queue =
            IntentQueue::from_intents(vec![intent(b, 1), intent(a, 3), intent(a, 0), intent(a, 0)]);
        assert!(queue.contains(intent(a, 0)));
        assert!(
            !queue.contains(intent(b, 0)),
            "same object, other interaction"
        );

        assert!(queue.remove_first(intent(a, 0)));
        assert_eq!(
            queue.intents().copied().collect::<Vec<_>>(),
            &[intent(b, 1), intent(a, 3), intent(a, 0)],
            "the FIRST copy goes; the front and the later copy stay"
        );
        assert!(
            !queue.remove_first(intent(b, 0)),
            "an intent that is not queued removes nothing"
        );
        assert_eq!(queue.len(), 3);
    }
}

#[cfg(test)]
mod identity_tests {
    //! `SimIdAllocator` and `Personality::disposition` are exactly the shape
    //! docs/testing-protocol.md rule 2 warns the sweep is blind to: state
    //! mutation and a lookup whose wrong answer is a plausible default.

    use super::*;

    #[test]
    fn sim_ids_are_issued_in_order_and_never_repeat() {
        // The whole contract: monotonic, no reuse. An `issue` that returned
        // the id BEFORE incrementing and one after differ in every value,
        // so the literal sequence pins which one shipped; `issued` is
        // asserted alongside because the save file restores it, and an
        // off-by-one there re-issues the newest sim's identity to the next
        // one born.
        let mut allocator = SimIdAllocator::default();
        assert_eq!(allocator.issued(), 0, "a fresh allocator has issued none");
        assert_eq!(allocator.issue(), SimId(0));
        assert_eq!(allocator.issue(), SimId(1));
        assert_eq!(allocator.issue(), SimId(2));
        assert_eq!(allocator.issued(), 3);
    }

    /// A Load restores the allocator from its saved count. Resuming at a
    /// count is the same allocator as issuing that many, up to `u32::MAX`.
    /// That it takes constant time is guarded by the mutation sweep's
    /// timeout, not by this test.
    #[test]
    fn a_resumed_allocator_matches_one_that_issued_as_many() {
        let mut issued = SimIdAllocator::default();
        for _ in 0..3 {
            issued.issue();
        }
        let mut resumed = SimIdAllocator::resumed(3);
        assert_eq!(resumed.issued(), 3);
        assert_eq!(resumed.issue(), issued.issue());
        assert_eq!(SimIdAllocator::resumed(0).issued(), 0);
        assert_eq!(SimIdAllocator::resumed(u32::MAX).issued(), u32::MAX);
    }

    #[test]
    fn a_disposition_reads_back_by_its_own_key_and_unlisted_reads_neutral() {
        // Three entries inserted UNSORTED with pairwise distinct weights,
        // so a lookup that returned the wrong entry - the classic
        // binary-search-over-unsorted failure - is visible in the value
        // rather than only in principle ([L34]). `with_dispositions` owns
        // the sort; this is what fails if it stops doing so.
        let personality = Personality::with_dispositions(
            [1.0; NEED_COUNT],
            [1.0; NEED_COUNT],
            vec![
                (ObjectDefId(7), 1, 0.25),
                (ObjectDefId(2), 0, 1.75),
                (ObjectDefId(7), 0, 0.5),
            ],
        );

        assert_eq!(personality.disposition(ObjectDefId(2), 0), 1.75);
        assert_eq!(personality.disposition(ObjectDefId(7), 0), 0.5);
        assert_eq!(personality.disposition(ObjectDefId(7), 1), 0.25);
        // Unlisted is neutral, not zero: most sims feel nothing about most
        // furniture, and a default of 0 would make every sim refuse every
        // interaction nobody wrote a feeling for.
        assert_eq!(personality.disposition(ObjectDefId(9), 0), 1.0);
        // Same object, unlisted interaction - the half of the key a lookup
        // matching on object alone would get wrong.
        assert_eq!(personality.disposition(ObjectDefId(2), 1), 1.0);

        // And the stored order is sorted whatever order authoring used,
        // because `world_hash` iterates it.
        let keys: Vec<(u32, u32)> = personality
            .dispositions()
            .iter()
            .map(|(o, i, _)| (o.0, *i))
            .collect();
        assert_eq!(keys, vec![(2, 0), (7, 0), (7, 1)]);
    }

    #[test]
    fn a_neutral_personality_is_all_ones_everywhere() {
        // The default every consumer leans on: a sim with no Personality
        // component must behave as before personalities existed, which is
        // what keeps the world-hash golden vectors still. All ones, not
        // all zeros - zeros would freeze decay and nullify every benefit.
        let neutral = Personality::neutral();
        for i in 0..NEED_COUNT {
            assert_eq!(neutral.drain[i], 1.0);
            assert_eq!(neutral.satisfaction[i], 1.0);
        }
        assert!(neutral.dispositions().is_empty());
        assert_eq!(neutral.disposition(ObjectDefId(0), 0), 1.0);
    }

    #[test]
    fn a_stranger_reads_zero_and_bumps_clamp_at_both_ends() {
        let mut r = Relationships::default();
        assert_eq!(r.feeling(SimId(3)), 0.0);

        // Clamped at +1 however warm it gets, and at -1 however sour: a
        // feeling past either end has no representation, which is what
        // lets `relationship_scale`'s bound arithmetic assume the range.
        r.bump(SimId(3), 0.75);
        r.bump(SimId(3), 0.75);
        assert_eq!(r.feeling(SimId(3)), 1.0);
        r.bump(SimId(3), -3.5);
        assert_eq!(r.feeling(SimId(3)), -1.0);

        // And a first impression is clamped too, not just an update: one
        // bump of 7.0 must land at 1.0 rather than storing the raw amount.
        r.bump(SimId(9), 7.0);
        assert_eq!(r.feeling(SimId(9)), 1.0);
    }

    /// The digest argument: entry order must be a function of the KEYS,
    /// never of the order feelings formed - two sims who met the same
    /// people in a different order must hash identically.
    #[test]
    fn relationship_entries_are_key_sorted_regardless_of_meeting_order() {
        let mut met_low_first = Relationships::default();
        met_low_first.bump(SimId(1), 0.25);
        met_low_first.bump(SimId(8), 0.5);

        let mut met_high_first = Relationships::default();
        met_high_first.bump(SimId(8), 0.5);
        met_high_first.bump(SimId(1), 0.25);

        assert_eq!(met_low_first, met_high_first);
        let keys: Vec<u32> = met_low_first.entries().iter().map(|(id, _)| id.0).collect();
        assert_eq!(keys, vec![1, 8]);
    }

    /// Decay drifts TOWARD ZERO from both signs - a grudge fades on the
    /// same clock a friendship does - and an entry that arrives is
    /// dropped, for `Habituation::decay`'s digest reason.
    #[test]
    fn relationships_decay_toward_zero_from_both_sides_and_spent_entries_drop() {
        let mut r = Relationships::default();
        r.bump(SimId(1), 0.5);
        r.bump(SimId(2), -0.5);
        r.decay(0.125);
        assert_eq!(r.feeling(SimId(1)), 0.375, "warm cools toward zero");
        assert_eq!(r.feeling(SimId(2)), -0.375, "sour sweetens toward zero");

        // A feeling smaller than the step must SNAP to zero and drop,
        // not overshoot and oscillate across it forever.
        let mut faint = Relationships::default();
        faint.bump(SimId(1), 0.1);
        faint.bump(SimId(2), -0.1);
        faint.decay(0.25);
        assert!(
            faint.entries().is_empty(),
            "entries that reach zero must drop, or two sims with identical \
             behaviour hash differently because of who they once knew; got \
             {:?}",
            faint.entries()
        );
    }
}

#[cfg(test)]
mod order_identity_tests {
    use super::*;
    fn order() -> Intent {
        Intent {
            cleanup: None,
            chore: None,
            object: Entity::PLACEHOLDER,
            interaction: 0,
        }
    }
    #[test]
    fn exact_title_orders_survive_mutators_and_never_reuse_ids() {
        let mut q = IntentQueue::default();
        let a = q.insert_order(order(), Some("a".into()), false).unwrap();
        let b = q.insert_order(order(), Some("b".into()), true).unwrap();
        assert_ne!(a, b);
        assert!(!q.remove_first(order()));
        assert_eq!(q.remove_order(a).unwrap().title_id.as_deref(), Some("a"));
        assert_eq!(q.order(b).unwrap().title_id.as_deref(), Some("b"));
        q.clear();
        assert!(q.insert_order(order(), None, false).unwrap() > b);
    }
    #[test]
    fn all_mutators_keep_remaining_metadata_and_allocator() {
        let mut q = IntentQueue::from_intents(vec![order(), order()]);
        let chosen = q
            .insert_order(order(), Some("chosen".into()), true)
            .unwrap();
        q.push_front(order());
        assert_eq!(q.next_id(), 4);
        q.pop();
        q.pop_back();
        assert_eq!(
            q.entries().iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![chosen, 0]
        );
        q.retain(|e| e.title_id.is_some());
        assert_eq!(q.entries()[0].title_id.as_deref(), Some("chosen"));
        assert_eq!(q.next_id(), 4);
        q.clear();
        assert_eq!(q.next_id(), 4);
        assert_eq!(q.insert_order(order(), None, false), Some(4));
        let last = q.pop_back_order().unwrap();
        assert_eq!(last.id, 4);
        assert!(q.is_empty());
        assert_eq!(q.next_id(), 5);
        let mut exhausted = IntentQueue::from_entries(vec![], u64::MAX).unwrap();
        exhausted.push(order());
        exhausted.push_front(order());
        assert!(exhausted.is_empty());
        assert_eq!(exhausted.next_id(), u64::MAX);
    }
    #[test]
    fn exhausted_allocator_refuses_without_mutation() {
        let mut q = IntentQueue::from_entries(Vec::new(), u64::MAX).unwrap();
        let before = q.clone();
        assert_eq!(q.insert_order(order(), None, true), None);
        assert_eq!(q, before);
    }
}

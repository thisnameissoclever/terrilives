//! The only simulation state that crosses into JavaScript.
//!
//! This module knows nothing about JavaScript, WASM, or `wasm-bindgen`.
//! It produces flat typed arrays; `terri-wasm` is the only crate allowed
//! to hand pointers to them across the boundary.

/// Struct-of-arrays snapshot of render-relevant state, laid out so
/// JavaScript can view it directly with no copying and no per-entity
/// objects. See [D11].
#[derive(Debug, Default)]
pub struct RenderBuffer {
    /// Interleaved [x0, y0, x1, y1, ...] for the current tick.
    pub positions: Vec<f32>,
    /// Same layout, previous tick. The renderer interpolates between them.
    pub prev_positions: Vec<f32>,
    /// 0 = agent, 1 = smart object.
    ///
    /// Not what the renderer draws - `sprites` is - and kept because the
    /// two answer different questions. This one is a simulation fact
    /// (does the row carry `Agent`), and the renderer uses it to decide
    /// which within-tile depth layer the row belongs on, so that a sim
    /// standing on an object is drawn in front of it rather than losing
    /// the depth test to it.
    pub kinds: Vec<u32>,
    /// Stable authored Sim identity for each row, or [`NO_SIM_ID`].
    ///
    /// This is aligned with `ids`, not a replacement for it. `ids` names the
    /// current ECS entity used by commands and picking; this column names the
    /// person across save/load world replacement. Objects, unnamed stress
    /// agents, and presentation-only bystanders carry the sentinel.
    pub sim_ids: Vec<u32>,
    /// Compiled footprint width in lot tiles, one per row.
    ///
    /// Smart objects carry the content definition's width. Agents and
    /// presentation-only bystanders carry 1 so every row has usable geometry
    /// without making the shell reconstruct simulation facts.
    pub footprint_widths: Vec<u32>,
    /// Compiled footprint depth in lot tiles, one per row.
    ///
    /// Kept as a sibling column rather than packed with width so JavaScript can
    /// view both directly as `Uint32Array`s. Like every render column, its row
    /// order is the sorted `ids` order.
    pub footprint_depths: Vec<u32>,
    /// Index into the sprite atlas, one per row.
    ///
    /// It is here rather than derived in the shell because it comes from
    /// **content**: an object's `sprite` field is resolved against the
    /// atlas manifest when the pack is compiled. A lookup table in
    /// TypeScript keyed on object id would be a second copy of the object
    /// list, which is the coupling [D1] exists to prevent.
    pub sprites: Vec<u32>,
    /// Optional atlas layer drawn after bodies occupying this object.
    /// [`NO_FOREGROUND_SPRITE`] means the row has no foreground layer.
    pub foreground_sprites: Vec<u32>,
    /// Each row's colourway, an index into the content pack's colourways -
    /// [RC-render] in `docs/specs/2026-09-22-colourways.md`. 0, the art as
    /// drawn, for every sim and for every object not recoloured.
    pub colourways: Vec<u32>,
    /// The raw entity index occupying each row.
    ///
    /// **A ROW IS NOT AN ENTITY INDEX.** `sync_render_buffer` sorts rows by
    /// entity index for determinism, so a row number is that entity's
    /// *rank* among the live ones, not its index. The two coincide exactly
    /// while entities occupy 0..count with no gaps, which is every
    /// situation the game has been in so far and is why this column did
    /// not exist until something needed it.
    ///
    /// What needed it is **picking**. A click inverts the projection to a
    /// tile, finds the row standing there, and has to name that entity in a
    /// `Select` or `UseObject` command - and those carry raw indices,
    /// because JavaScript cannot construct an `Entity`. Sending the row
    /// number instead works until the first despawn leaves a hole, after
    /// which every click past the hole selects or directs the wrong entity,
    /// with nothing in the type system or the tests to say so. That is the
    /// [L3] family again: correct by coincidence, and the coincidence ends
    /// with the first despawn that leaves a reusable entity-index hole.
    ///
    /// So the shell reads the mapping rather than assuming it.
    /// `a_row_is_not_its_entity_index_once_an_index_is_freed` is the test
    /// that fails if this ever silently becomes the identity again.
    pub ids: Vec<u32>,
    /// What each row is DOING right now, as the [A-11] activity codes:
    /// 0 none, 1 walking, 2 waiting (for an occupied item or a conversation
    /// whose initiator is still inbound), 3 exact authored eating, 4 talking
    /// (either side of a conversation), 5 sleeping (a valid sleep-tagged
    /// object interaction), 6 at work, 7 ordinary object use without a
    /// narrower authored activity, 8 exact authored reading, 9 exercising,
    /// 10 watching fish, 11 sitting, 12 showering, 13 using the toilet,
    /// 14 watching TV, 15 lying down, 16 washing hands, 17 washing dishes,
    /// 18 listening to the radio, 19 correspondence, 20 bathing,
    /// 21 getting ingredients, 22 preparing food, and 23 cooking.
    ///
    /// Exists because the owner's play report put it plainly: "if you
    /// can't see what they're doing, they may as well not be doing
    /// anything." The simulation had all of these as components; this
    /// column is how the shell learns them without a query per frame.
    /// Objects are always 0 - activity is a fact about agents.
    pub activities: Vec<u32>,
    /// Topic activity icon, or zero outside a conversation.
    pub conversation_topics: Vec<u32>,
    /// Each participant's own topic preference, from -1 to 1.
    pub conversation_preferences: Vec<f32>,
    /// Body-action presentation for each row. See [`visual_action`] for the
    /// stable codes handed to the shell.
    ///
    /// This is deliberately separate from [`RenderBuffer::activities`].
    /// Activity 3 names exact authored object or chain eating. Activity 7
    /// names generic object use. Object and social body art still comes from
    /// an authored interaction or chain-step visual contract rather than
    /// guessing whether generic use is bathing, reading, or something else.
    /// Walking is the deliberate exception: it is presentation-owned and
    /// derived from the live path's next step.
    pub visual_actions: Vec<u32>,
    /// Derived timed-chore phase in thousandths; zero for inactive rows.
    pub chore_progress: Vec<u32>,
    /// Native pool phase: 0 approach/inactive, 1 entry, 2 swim, 3 exit,
    /// 4 reversed entry, 6 waiting to exit, 7 swimming back to the ladder.
    pub pool_phases: Vec<u32>,
    /// Reserved water position, or u32::MAX for inactive and mono outings.
    pub pool_slots: Vec<u32>,
    pub pool_elapsed: Vec<u32>,
    pub pool_exit_origins: Vec<u32>,
    /// Previous native pool projection, advanced with the position interpolation pair.
    pub prev_pool_phases: Vec<u32>,
    pub prev_pool_slots: Vec<u32>,
    pub prev_pool_elapsed: Vec<u32>,
    pub prev_pool_exit_origins: Vec<u32>,
    pub prev_pool_targets: Vec<u32>,
    /// Stable toy identity and elapsed native bath time; zero means inactive.
    pub bath_toys: Vec<u32>,
    pub bath_elapsed: Vec<u32>,
    pub prev_bath_toys: Vec<u32>,
    pub prev_bath_elapsed: Vec<u32>,
    pub prev_bath_targets: Vec<u32>,
    /// Exact target entity index for a winning socket interaction, or the
    /// absent-target sentinel. This is derived presentation state, not a save field.
    pub interaction_targets: Vec<u32>,
    /// Actual supporting table for a validated running seated meal, or u32::MAX.
    /// The occupied body targets its chair; the separate plate uses this table.
    /// Walking, standing, interrupted and completed meals carry the sentinel.
    pub meal_tables: Vec<u32>,
    /// Exact bed entity for running sleep-tagged place ownership, or [`NO_SLEEPING_BED`].
    /// Independent visual metadata still owns the body pose and activity label.
    pub sleeping_beds: Vec<u32>,
    /// Physical place within `sleeping_beds`, or [`NO_SLEEPING_PLACE`].
    /// Walking leases and permanent assignments alone carry no sleeping pair.
    pub sleeping_places: Vec<u32>,
    /// Lot-axis direction each projected body action faces. See [`facing`].
    /// A row whose visual action is [`visual_action::NONE`] also carries
    /// [`facing::NONE`].
    pub facings: Vec<u32>,
    /// Authored object-audio category for each row. See [`sound_action`].
    ///
    /// Only a Sim actively using a validated object interaction or running a
    /// validated chain step may carry a nonzero code. Object rows and every
    /// inactive or malformed row carry [`sound_action::NONE`].
    pub sound_actions: Vec<u32>,
    /// Raw entity index of the exact SmartObject producing this row's sound,
    /// or [`NO_SOUND_SOURCE`].
    ///
    /// Kept beside the action rather than inferred in JavaScript. Ordinary
    /// interactions source `Target::object`; running chain steps source their
    /// resolved station. Every row stays aligned with `ids`.
    pub sound_sources: Vec<u32>,
    /// What each row is CARRYING, as an index into the pack's item
    /// kinds, or [`NOT_CARRYING`] - the [K3] hands, made visible. The
    /// shell resolves the index against `item_kinds()` and the
    /// `carried_<kind>` atlas convention.
    pub carrying: Vec<u32>,
    /// Canonical book transport; u32::MAX means no carried copy. Separate from food.
    pub carried_books: Vec<u32>,
    /// Per-entity range into shelf_book_masks; empty for non-shelves.
    pub shelf_book_offsets: Vec<u32>,
    pub shelf_book_counts: Vec<u32>,
    /// Little-endian slot bits in consecutive 32-slot words, covering the full capacity.
    pub shelf_book_masks: Vec<u32>,
    /// Independent physical-copy rows for dropped books, sorted by copy ID.
    pub dropped_book_ids: Vec<u32>,
    pub dropped_book_positions: Vec<f32>,
    /// 0 none, 1 fetch, 2 seat travel, 3 read, 4 return, 5 blocked return,
    /// 6 pickup reach, 7 shelving reach.
    pub reading_stages: Vec<u32>,
    /// Exact journey copy, including pickup before carrying. u32::MAX means absent.
    pub reading_copies: Vec<u32>,
    /// Selected seat furniture identity, or u32::MAX. Stable seat ID is in reading_journeys.
    pub reading_seats: Vec<u32>,
    /// Active physical furniture, not an inbound reservation; u32::MAX is absent.
    pub seated_furniture: Vec<u32>,
    /// Current definition ordinal resolved from the claim's stable seat ID.
    pub seated_places: Vec<u32>,
    /// One when the active action owns the whole furniture, otherwise zero.
    pub seated_whole: Vec<u32>,
    /// Canonical home shelf and slot for a reading journey; u32::MAX is absent.
    pub reading_home_shelves: Vec<u32>,
    pub reading_home_slots: Vec<u32>,
    /// Runtime reach timing; zero outside pickup and shelving.
    pub reading_reach_remaining: Vec<u32>,
    pub reading_reach_totals: Vec<u32>,
    /// Visible dirty dish units and unclaimed meal plates on each surface row.
    pub dirty_dishes: Vec<u32>,
    /// Four table-setting nibbles, each the visible dish count capped at 15.
    pub dirty_settings: Vec<u32>,
    pub surface_grime: Vec<u32>,
    pub bin_waste: Vec<u32>,
    pub floor_grime: Vec<u32>,
    /// Collected cleanup load, derived from the saved cleanup claims.
    pub carried_dishes: Vec<u32>,
    pub meal_portions: Vec<u32>,
    /// The voice clip played first by the conversation this row is in, or
    /// [`NO_VOICE_CLIP`].
    ///
    /// Both participants carry the pair and the same conversation identity.
    /// The simulation keeps one record on the initiator; the shell deduplicates
    /// the projected rows by that identity, independent of render-row order.
    ///
    /// An index into the pack's voice clips rather than a file name, for the
    /// same reason every other column is an index: a name would make each row
    /// carry a string, and the shell already learns the names once.
    pub voice_firsts: Vec<u32>,
    /// The clip played when the first ends, or [`NO_VOICE_CLIP`]. A sibling
    /// column rather than a pair packed into one, so JavaScript can view each
    /// directly as a `Uint32Array` - the reasoning on `footprint_depths`.
    pub voice_seconds: Vec<u32>,
    /// Initiator's stable Sim ID on both conversation rows, or [`NO_SIM_ID`].
    pub conversation_owners: Vec<u32>,
    /// Low word of the wrapping fixed-tick completion token. Combined with
    /// owner, high word and clip pair, this identifies a conversation instance.
    pub conversation_end_lows: Vec<u32>,
    /// High word of the completion token; zero on inactive rows.
    pub conversation_end_highs: Vec<u32>,
    pub count: usize,
}

/// The `carrying` column's empty-hands sentinel. Out of band: a pack's
/// item-kind list is a handful of entries, not four billion.
pub const NOT_CARRYING: u32 = u32::MAX;
/// The `foreground_sprites` column's absent-layer sentinel.
pub const NO_FOREGROUND_SPRITE: u32 = u32::MAX;
/// No active, validated socket interaction owns this presentation row.
pub const NO_INTERACTION_TARGET: u32 = u32::MAX;
/// No validated current sleeping ownership on this row.
pub const NO_SLEEPING_BED: u32 = u32::MAX;
/// No physical sleeping place on this row; zero is a real place.
pub const NO_SLEEPING_PLACE: u32 = u32::MAX;
/// The `sim_ids` column's absent authored-identity sentinel.
pub const NO_SIM_ID: u32 = u32::MAX;
/// The `sound_sources` column's absent-source sentinel.
pub const NO_SOUND_SOURCE: u32 = u32::MAX;
/// The voice columns' not-talking sentinel. Out of band for the same reason
/// `NOT_CARRYING` is: a voice library is a handful of recordings.
pub const NO_VOICE_CLIP: u32 = u32::MAX;

/// Authored object-audio codes. Existing values are append-only because the
/// TypeScript shell interprets these values across the WASM boundary.
pub mod sound_action {
    pub const NONE: u32 = 0;
    pub const SHOWER_WATER: u32 = 1;
    pub const STOVE_COOKING: u32 = 2;
    pub const SINK_WATER: u32 = 3;
}

/// The `activities` codes, named. `u32` like every other column so the
/// JavaScript view is one more `Uint32Array` over the same memory.
pub mod activity {
    pub const NONE: u32 = 0;
    pub const WALKING: u32 = 1;
    pub const WAITING: u32 = 2;
    pub const EATING: u32 = 3;
    pub const TALKING: u32 = 4;
    pub const SLEEPING: u32 = 5;
    /// Off the lot working - [E4]. Not an indicator: the shell skips
    /// the whole row's draw (sprite, indicator, pick box), so the sim
    /// is gone without its interpolation slot moving.
    pub const AT_WORK: u32 = 6;
    /// Ordinary object or chain use without a validated authored activity.
    pub const USING_OBJECT: u32 = 7;
    /// Exact authored reading, either at a validated object socket or toward
    /// a validated object anchor.
    pub const READING: u32 = 8;
    /// Exact authored exercise at a validated object socket.
    pub const EXERCISING: u32 = 9;
    /// Exact authored aquarium watching toward a validated object anchor.
    pub const WATCHING_FISH: u32 = 10;
    /// Exact authored ordinary sitting, with or without a body-action socket.
    pub const SITTING: u32 = 11;
    pub const SHOWERING: u32 = 12;
    pub const USING_TOILET: u32 = 13;
    pub const WATCHING_TV: u32 = 14;
    pub const LOUNGING: u32 = 15;
    pub const WASHING_HANDS: u32 = 16;
    pub const WASHING_DISHES: u32 = 17;
    pub const LISTENING_RADIO: u32 = 18;
    pub const CORRESPONDENCE: u32 = 19;
    pub const BATHING: u32 = 20;
    pub const GETTING_INGREDIENTS: u32 = 21;
    pub const PREPARING_FOOD: u32 = 22;
    pub const COOKING: u32 = 23;
    pub const MOPPING: u32 = 24;
    pub const WIPING: u32 = 25;
    pub const EMPTYING_BIN: u32 = 26;
    pub const SWIMMING: u32 = 27;
    pub const PLAYING_CARDS: u32 = 28;
}

/// Presentation body-action codes. Kept as `u32` so JavaScript can view the
/// column directly in WASM linear memory. Object and social actions require
/// authored content contracts; walking is derived from the live path.
pub mod visual_action {
    pub const NONE: u32 = 0;
    pub const TALK: u32 = 1;
    pub const EAT: u32 = 2;
    /// Seated reading at an object-local action socket.
    pub const READ: u32 = 3;
    /// Standing reading toward an object's footprint centre.
    pub const STANDING_READ: u32 = 4;
    /// Articulated travel toward the live path's next step.
    pub const WALK: u32 = 5;
    /// Seated exercise at an object-local action socket.
    pub const EXERCISE: u32 = 6;
    /// Standing aquarium watching toward the object's footprint centre.
    pub const WATCH: u32 = 7;
    /// Ordinary sitting at an object-local action socket.
    pub const SIT: u32 = 8;
    /// Horizontal sleeping body art at an object-local action socket.
    pub const SLEEP: u32 = 9;
    pub const PREPARE: u32 = 10;
    pub const COOK: u32 = 11;
    pub const WASH: u32 = 12;
    pub const SEATED_EAT: u32 = 13;
    pub const MOP: u32 = 14;
    pub const WIPE_COUNTER: u32 = 15;
    pub const WIPE_TABLE: u32 = 16;
    pub const EMPTY_BIN: u32 = 17;
    /// Sitting on the exact target toilet's authored seat socket.
    pub const USE_TOILET: u32 = 18;
    /// Sitting in the exact target bathtub's authored basin socket.
    pub const BATHE: u32 = 19;
    /// Standing hand washing toward the exact target sink's footprint centre.
    /// Code 20 is reserved for the shower. The web draws this with the
    /// prop-free prepare clip until a dedicated hand-washing clip ships.
    pub const WASH_HANDS: u32 = 21;
    /// Opening the exact target fridge, reaching inside and closing it, from
    /// the tile in front of its door. The web selects the drawn sample from
    /// the step's progress in `chore_progress`, not from a looping clock.
    pub const FETCH: u32 = 22;
    pub const SWIM: u32 = 23;
}

/// Lot-axis facing codes for projected body actions.
///
/// Positive and negative refer to the simulation's x and y axes, not screen
/// directions after the isometric projection.
pub mod facing {
    pub const NONE: u32 = 0;
    pub const POSITIVE_X: u32 = 1;
    pub const NEGATIVE_X: u32 = 2;
    pub const POSITIVE_Y: u32 = 3;
    pub const NEGATIVE_Y: u32 = 4;
}

#[cfg(test)]
mod tests {
    mod toilet_projection_tests {
        include!("render_buffer/toilet_projection_tests.rs");
    }

    mod bath_projection_tests {
        include!("render_buffer/bath_projection_tests.rs");
    }

    mod fridge_reach_projection_tests {
        include!("render_buffer/fridge_reach_projection_tests.rs");
    }

    fn neutral_instincts(sim: &mut Sim) {
        let people: Vec<_> = sim
            .world_mut()
            .query_filtered::<Entity, (
                bevy_ecs::query::With<Agent>,
                bevy_ecs::query::Without<terri_core::SelfPreservation>,
            )>()
            .iter(sim.world())
            .collect();
        for person in people {
            sim.world_mut()
                .entity_mut(person)
                .insert(terri_core::SelfPreservation(50));
        }
    }

    use super::NO_FOREGROUND_SPRITE;
    use crate::test_content::shipped_fridge as a_smart_object;
    use crate::Sim;
    use bevy_ecs::prelude::*;
    use terri_core::{Agent, Eating, NeedId, Needs, Position, SimId, SmartObject, Target};

    /// Entity indices in the raw order `sync_render_buffer`'s query
    /// yields them, with no sorting applied. This is precisely the order
    /// the buffer must NOT inherit, so comparing it against ascending
    /// index order is how the slot-stability test below proves it is
    /// exercising a real ordering difference rather than passing
    /// decoratively.
    fn raw_render_order(sim: &mut Sim) -> Vec<u32> {
        let mut state = sim.world_mut().query::<(Entity, &Position, Has<Agent>)>();
        state
            .iter(sim.world())
            .map(|(entity, _, _)| entity.index_u32())
            .collect()
    }

    /// The [A-11] anchor rule: an object's ROW is centred on its
    /// footprint rectangle while its Position component stays on the
    /// origin tile. Every other fixture in this module is 1x1, where
    /// centring is the identity - so without this test the whole
    /// mechanism deletes cleanly ([L53]'s shape: a rule correct for
    /// every case the fixtures can express is not a tested rule).
    #[test]
    fn a_multi_tile_object_row_is_centred_on_its_rectangle_not_its_origin_tile() {
        let mut sim = Sim::new_with_lot(16, 16);
        let bed = terri_data::pack()
            .find("double_bed")
            .expect("the shipped pack declares the 2x2 bed");
        let entity = sim
            .world_mut()
            .spawn((Position { x: 3.0, y: 6.0 }, SmartObject(bed)))
            .id();

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        assert_eq!(buf.count, 1);
        assert_eq!(
            (buf.positions[0], buf.positions[1]),
            (3.5, 6.5),
            "a 2x2 footprint's centre is origin plus half a tile on each \
             axis; the origin-anchored row is what drew the bed through \
             the bedroom wall"
        );

        // The component is simulation state and must not move: scoring
        // distance, pathing, and the world hash all read it.
        let pos = sim.world().get::<Position>(entity).expect("still placed");
        assert_eq!((pos.x, pos.y), (3.0, 6.0));
    }

    /// Footprint presentation metadata comes from the same compiled content
    /// as placement and pathing. The fixture deliberately includes different
    /// rectangular shapes, a 1x1 object, an agent, and a bystander. That makes
    /// width and depth distinguishable and makes a constant-one, swapped-axis,
    /// or entity-kind implementation fail rather than pass by coincidence.
    #[test]
    fn every_render_row_carries_its_content_footprint_or_one_by_one() {
        let pack = terri_data::pack();
        let bed = pack.find("bed").expect("the shipped pack declares the bed");
        let double_bed = pack
            .find("double_bed")
            .expect("the shipped pack declares the double bed");
        let fridge = pack
            .find("fridge")
            .expect("the shipped pack declares the fridge");

        let mut sim = Sim::new_with_lot(16, 16);
        sim.world_mut()
            .spawn((Position { x: 1.0, y: 1.0 }, SmartObject(bed)));
        sim.world_mut()
            .spawn((Position { x: 4.0, y: 1.0 }, SmartObject(double_bed)));
        sim.world_mut()
            .spawn((Position { x: 8.0, y: 1.0 }, SmartObject(fridge)));
        sim.world_mut().spawn((
            Agent,
            Position { x: 11.0, y: 1.0 },
            Needs::with(NeedId::Hunger, 50.0),
        ));
        // A row with neither `Agent` nor `SmartObject` is the bystander case
        // used by world-hash tests. It still needs valid presentation geometry.
        sim.world_mut().spawn(Position { x: 13.0, y: 1.0 });

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        assert_eq!(buf.count, 5);
        assert_eq!(buf.footprint_widths, vec![2, 2, 1, 1, 1]);
        assert_eq!(buf.footprint_depths, vec![1, 2, 1, 1, 1]);
        assert_ne!(
            buf.footprint_widths, buf.footprint_depths,
            "a non-square shipped object must keep width and depth distinguishable"
        );
        assert_ne!(
            buf.footprint_widths, buf.kinds,
            "footprint width must not accidentally expose the sibling kind column"
        );
        assert_ne!(
            buf.footprint_depths, buf.kinds,
            "footprint depth must not accidentally expose the sibling kind column"
        );
    }

    #[test]
    fn stable_sim_ids_are_aligned_and_absent_rows_use_the_sentinel() {
        let mut sim = Sim::new_with_lot(8, 8);
        let named = sim
            .world_mut()
            .spawn((Agent, Position { x: 1.0, y: 1.0 }, SimId(41)))
            .id();
        let bare = sim
            .world_mut()
            .spawn((Agent, Position { x: 2.0, y: 1.0 }))
            .id();
        let object = sim
            .world_mut()
            .spawn((Position { x: 3.0, y: 1.0 }, a_smart_object()))
            .id();

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        let row_of = |entity: Entity| {
            buf.ids
                .iter()
                .position(|&id| id == entity.index_u32())
                .expect("the spawned entity has a render row")
        };

        assert_eq!(buf.sim_ids[row_of(named)], 41);
        assert_eq!(buf.sim_ids[row_of(bare)], super::NO_SIM_ID);
        assert_eq!(buf.sim_ids[row_of(object)], super::NO_SIM_ID);
        assert_eq!(buf.sim_ids.len(), buf.count);
    }

    fn sound_projection_of(buffer: &super::RenderBuffer, entity: Entity) -> (u32, u32) {
        let row = buffer
            .ids
            .iter()
            .position(|&id| id == entity.index_u32())
            .expect("the fixture entity has a render row");
        (buffer.sound_actions[row], buffer.sound_sources[row])
    }

    #[test]
    fn authored_sound_codes_are_append_only_and_none_has_no_source() {
        assert_eq!(super::sound_action::NONE, 0);
        assert_eq!(super::sound_action::SHOWER_WATER, 1);
        assert_eq!(super::sound_action::STOVE_COOKING, 2);
        assert_eq!(super::sound_action::SINK_WATER, 3);
        assert_eq!(super::NO_SOUND_SOURCE, u32::MAX);
    }

    #[test]
    fn shower_sound_projects_the_exact_target_and_clears_when_use_stops() {
        let pack = terri_data::pack();
        let shower = pack.find("shower").expect("shipped shower");
        let take_shower = shipped_interaction_index(shower, "take_shower");
        let mut sim = Sim::new_with_lot(24, 24);
        let decoy = sim.spawn_object(Position { x: 4.0, y: 4.0 }, shower);
        let exact = sim.spawn_object(Position { x: 12.0, y: 4.0 }, shower);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 11.0, y: 4.0 },
                Eating {
                    object: shower,
                    interaction: take_shower,
                    remaining_ticks: 10,
                },
                Target {
                    object: exact,
                    interaction: take_shower,
                },
            ))
            .id();

        sim.sync_render_buffer();
        assert_eq!(
            sound_projection_of(sim.render_buffer(), agent),
            (super::sound_action::SHOWER_WATER, exact.index_u32())
        );
        assert_ne!(exact.index_u32(), decoy.index_u32());
        assert_eq!(
            sound_projection_of(sim.render_buffer(), decoy),
            (super::sound_action::NONE, super::NO_SOUND_SOURCE)
        );
        assert_eq!(
            sim.render_buffer().sound_actions.len(),
            sim.render_buffer().count
        );
        assert_eq!(
            sim.render_buffer().sound_sources.len(),
            sim.render_buffer().count
        );

        sim.world_mut().entity_mut(agent).remove::<Eating>();
        sim.sync_render_buffer();
        assert_eq!(
            sound_projection_of(sim.render_buffer(), agent),
            (super::sound_action::NONE, super::NO_SOUND_SOURCE),
            "an inactive row must clear both columns rather than retaining the previous source"
        );
    }

    #[test]
    fn sink_sound_projects_each_exact_target_and_clears_when_use_stops() {
        for (object_id, interaction_id) in [("sink", "wash_hands"), ("kitchen_sink", "wash_up")] {
            let definition = terri_data::pack().find(object_id).expect("shipped sink");
            let interaction = shipped_interaction_index(definition, interaction_id);
            let mut sim = Sim::new_with_lot(24, 24);
            let decoy = sim.spawn_object(Position { x: 4.0, y: 4.0 }, definition);
            let exact = sim.spawn_object(Position { x: 12.0, y: 4.0 }, definition);
            let agent = sim
                .world_mut()
                .spawn((
                    Agent,
                    Position { x: 11.0, y: 4.0 },
                    Eating {
                        object: definition,
                        interaction,
                        remaining_ticks: 10,
                    },
                    Target {
                        object: exact,
                        interaction,
                    },
                ))
                .id();
            sim.sync_render_buffer();
            assert_eq!(
                sound_projection_of(sim.render_buffer(), agent),
                (3, exact.index_u32()),
                "{object_id}"
            );
            assert_ne!(exact.index_u32(), decoy.index_u32());
            assert_eq!(
                sound_projection_of(sim.render_buffer(), decoy),
                (0, super::NO_SOUND_SOURCE)
            );
            sim.world_mut().entity_mut(agent).remove::<Eating>();
            sim.sync_render_buffer();
            assert_eq!(
                sound_projection_of(sim.render_buffer(), agent),
                (0, super::NO_SOUND_SOURCE)
            );
        }
    }

    #[test]
    fn non_authored_and_malformed_object_use_emit_no_sound_source() {
        let pack = terri_data::pack();
        let shower = pack.find("shower").expect("shipped shower");
        let bookshelf = pack.find("bookshelf").expect("shipped bookshelf");
        let take_shower = shipped_interaction_index(shower, "take_shower");
        let read = shipped_interaction_index(bookshelf, "read");
        let mut sim = Sim::new_with_lot(24, 24);
        let bookshelf_target = sim.spawn_object(Position { x: 8.0, y: 8.0 }, bookshelf);
        let shower_target = sim.spawn_object(Position { x: 12.0, y: 8.0 }, shower);
        let no_smart_object = sim.world_mut().spawn(Position { x: 10.0, y: 8.0 }).id();
        let generic = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 7.0, y: 8.0 },
                Eating {
                    object: bookshelf,
                    interaction: read,
                    remaining_ticks: 10,
                },
                Target {
                    object: bookshelf_target,
                    interaction: read,
                },
            ))
            .id();
        let malformed = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 9.0, y: 8.0 },
                Eating {
                    object: shower,
                    interaction: take_shower,
                    remaining_ticks: 10,
                },
                Target {
                    object: no_smart_object,
                    interaction: take_shower,
                },
            ))
            .id();
        let non_agent = sim
            .world_mut()
            .spawn((
                Position { x: 13.0, y: 8.0 },
                Eating {
                    object: shower,
                    interaction: take_shower,
                    remaining_ticks: 10,
                },
                Target {
                    object: shower_target,
                    interaction: take_shower,
                },
            ))
            .id();
        sim.sync_render_buffer();
        for entity in [generic, malformed, non_agent] {
            assert_eq!(
                sound_projection_of(sim.render_buffer(), entity),
                (super::sound_action::NONE, super::NO_SOUND_SOURCE),
                "malformed ordinary action state must not borrow a valid target interaction's sound"
            );
        }
    }

    #[test]
    fn authored_object_sound_rejects_a_mismatched_interaction_identity() {
        let pack = terri_data::pack();
        let shower = pack.find("shower").expect("shipped shower");
        let take_shower = shipped_interaction_index(shower, "take_shower");
        let mut sim = Sim::new_with_lot(24, 24);
        let shower_target = sim.spawn_object(Position { x: 12.0, y: 8.0 }, shower);
        let person = sim
            .world_mut()
            .spawn((Agent, Position { x: 11.0, y: 8.0 }))
            .id();
        let action = Eating {
            object: shower,
            interaction: take_shower + 1,
            remaining_ticks: 10,
        };
        let target = Target {
            object: shower_target,
            interaction: take_shower,
        };

        assert_eq!(
            crate::authored_object_sound(
                pack,
                sim.world(),
                person,
                Some(&action),
                None,
                None,
                Some(&target),
            ),
            None,
            "valid target metadata must not lend its sound to a different action interaction"
        );
    }

    #[test]
    fn stove_chain_sound_projects_only_the_exact_hob_station() {
        use terri_core::{ChainState, StepWork};

        let pack = terri_data::pack();
        let stove = pack.find("stove").expect("shipped stove");
        let fridge = pack.find("fridge").expect("shipped fridge");
        let chain_index = pack
            .chains
            .iter()
            .position(|chain| chain.id == "cook_dinner")
            .expect("shipped dinner chain") as u32;
        let hob_step = pack.chains[chain_index as usize]
            .steps
            .iter()
            .position(|step| pack.roles[step.role as usize] == "hob")
            .expect("dinner has a hob step") as u32;
        let mut sim = Sim::new_with_lot(24, 24);
        let decoy = sim.spawn_object(Position { x: 4.0, y: 12.0 }, stove);
        let exact = sim.spawn_object(Position { x: 12.0, y: 12.0 }, stove);
        let wrong_role = sim.spawn_object(Position { x: 16.0, y: 12.0 }, fridge);
        let action_state = || {
            (
                ChainState {
                    chain: chain_index,
                    step: hob_step,
                    fumble_scale: 1.0,
                },
                StepWork {
                    remaining_ticks: 10,
                },
            )
        };
        let valid = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 11.0, y: 12.0 },
                action_state(),
                Target {
                    object: exact,
                    interaction: crate::systems::chain::CHAIN_STEP,
                },
            ))
            .id();
        let malformed = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 15.0, y: 12.0 },
                action_state(),
                Target {
                    object: wrong_role,
                    interaction: crate::systems::chain::CHAIN_STEP,
                },
            ))
            .id();

        sim.sync_render_buffer();
        assert_eq!(
            sound_projection_of(sim.render_buffer(), valid),
            (super::sound_action::STOVE_COOKING, exact.index_u32())
        );
        assert_ne!(exact.index_u32(), decoy.index_u32());
        assert_eq!(
            sound_projection_of(sim.render_buffer(), malformed),
            (super::sound_action::NONE, super::NO_SOUND_SOURCE)
        );
    }

    /// A `SpriteVariant` - the compiled form of a placement's `facing` -
    /// outranks the object definition's sprite in the buffer, and its
    /// absence changes nothing. Without this, dropping the variant read
    /// deletes the whole facing feature silently: every placement falls
    /// back to the definition sprite, which is exactly the wrong-facing
    /// kitchen [A-11] reported.
    #[test]
    fn a_sprite_variant_outranks_the_definition_sprite() {
        let mut sim = Sim::new_with_lot(8, 8);
        sim.world_mut().spawn((
            Position { x: 2.0, y: 2.0 },
            a_smart_object(),
            terri_core::SpriteVariant(7),
        ));
        sim.world_mut()
            .spawn((Position { x: 4.0, y: 4.0 }, a_smart_object()));

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        assert_eq!(buf.count, 2);
        assert_eq!(
            buf.sprites[0], 7,
            "the faced placement draws its resolved variant"
        );
        assert_ne!(
            buf.sprites[1], 7,
            "the plain placement still draws the definition's sprite"
        );
    }

    /// The [A-11] activity column, every code from one world: a talker,
    /// its partner, an eater, a reader, a generic object user, a sleeper, a
    /// walker, a waiter, an idler, and objects. Each code has exactly one
    /// producer here, so a classifier that collapses two states - the bug the
    /// precedence comments exist to prevent - collides somewhere visible.
    #[test]
    fn the_activity_column_names_what_each_row_is_doing() {
        use crate::render_buffer::activity;
        use terri_core::{Path, Relationships, Reserved, Socialising, Target};

        let pack = terri_data::pack();
        let fridge = pack.find("fridge").expect("shipped");
        let sink = pack.find("sink").expect("shipped");
        let bed = pack.find("bed").expect("shipped");
        let chair = pack.find("reading_chair").expect("shipped");
        let snack = shipped_interaction_index(fridge, "grab_snack");
        let wash_hands = shipped_interaction_index(sink, "wash_hands");
        let settle_in = shipped_interaction_index(chair, "settle_in");
        let _ = Relationships::default();

        let mut sim = Sim::new_with_lot(16, 16);
        let object = sim
            .world_mut()
            .spawn((Position { x: 9.0, y: 9.0 }, SmartObject(fridge)))
            .id();
        let generic_object = sim
            .world_mut()
            .spawn((Position { x: 10.0, y: 9.0 }, SmartObject(sink)))
            .id();
        let reading_object = sim.spawn_object(Position { x: 11.0, y: 9.0 }, chair);
        let spawn_agent = |sim: &mut Sim, x: f32| {
            sim.world_mut()
                .spawn((
                    Agent,
                    Position { x, y: 1.0 },
                    Needs::with(NeedId::Hunger, 50.0),
                ))
                .id()
        };
        let idler = spawn_agent(&mut sim, 1.0);
        let eater = spawn_agent(&mut sim, 2.0);
        let generic_user = spawn_agent(&mut sim, 3.0);
        let sleeper = spawn_agent(&mut sim, 4.0);
        let walker = spawn_agent(&mut sim, 5.0);
        let waiter = spawn_agent(&mut sim, 6.0);
        let talker = spawn_agent(&mut sim, 7.0);
        let partner = spawn_agent(&mut sim, 8.0);
        let reader = spawn_agent(&mut sim, 9.0);

        sim.world_mut().entity_mut(eater).insert((
            Eating {
                object: fridge,
                interaction: snack,
                remaining_ticks: 5,
            },
            Target {
                object,
                interaction: snack,
            },
        ));
        sim.world_mut().entity_mut(generic_user).insert((
            Eating {
                object: sink,
                interaction: wash_hands,
                remaining_ticks: 5,
            },
            Target {
                object: generic_object,
                interaction: wash_hands,
            },
        ));
        sim.world_mut().entity_mut(reader).insert((
            Eating {
                object: chair,
                interaction: settle_in,
                remaining_ticks: 5,
            },
            Target {
                object: reading_object,
                interaction: settle_in,
            },
        ));
        // The bunk's one interaction owns the shipped sleep tag. That exact
        // authored meaning is what the classifier reads, not the object name.
        sim.world_mut().entity_mut(sleeper).insert(Eating {
            object: bed,
            interaction: 0,
            remaining_ticks: 50,
        });
        sim.world_mut().entity_mut(walker).insert(Path {
            steps: vec![(4, 2)],
            cursor: 0,
        });
        sim.world_mut().entity_mut(waiter).insert(Reserved);
        sim.world_mut().entity_mut(talker).insert((
            Socialising {
                interaction: 0,
                partner,
                remaining_ticks: 10,
            },
            Target {
                object: partner,
                interaction: 0,
            },
        ));
        // The partner carries Reserved ONLY - discriminating it from the
        // waiter is exactly the partner-set pass's job.
        sim.world_mut().entity_mut(partner).insert(Reserved);

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        let of = |entity: bevy_ecs::entity::Entity| -> u32 {
            let row = buf
                .ids
                .iter()
                .position(|&id| id == entity.index_u32())
                .expect("every spawned entity has a row");
            buf.activities[row]
        };

        assert_eq!(of(object), activity::NONE, "objects do nothing");
        assert_eq!(of(generic_object), activity::NONE, "objects do nothing");
        assert_eq!(of(reading_object), activity::NONE, "objects do nothing");
        assert_eq!(of(idler), activity::NONE);
        assert_eq!(of(eater), activity::EATING);
        assert_eq!(of(generic_user), activity::WASHING_HANDS);
        assert_eq!(of(reader), activity::READING);
        assert_eq!(of(sleeper), activity::SLEEPING);
        assert_eq!(of(walker), activity::WALKING);
        assert_eq!(of(waiter), activity::WAITING);
        assert_eq!(of(talker), activity::TALKING);
        assert_eq!(
            of(partner),
            activity::TALKING,
            "the receiving side is talking too, though it carries only \
             Reserved - the waiter above is what a wrong partner pass \
             turns it into"
        );
    }

    fn authored_talk_interaction(id: &str) -> terri_data::CompiledInteraction {
        let mut interaction = crate::test_content::interaction(id, &[(NeedId::Social, 20.0)], 20);
        interaction.visual = Some(terri_data::CompiledVisual {
            action: terri_data::CompiledVisualAction::Talk,
            anchor: terri_data::CompiledVisualAnchor::Partner,
            facing: terri_data::CompiledVisualFacing::TowardAnchor,
            socket: None,
        });
        interaction
    }

    fn projection_of(buffer: &super::RenderBuffer, entity: Entity) -> (u32, u32, u32) {
        let row = buffer
            .ids
            .iter()
            .position(|&id| id == entity.index_u32())
            .expect("the fixture entity has a render row");
        (
            buffer.visual_actions[row],
            buffer.facings[row],
            buffer.activities[row],
        )
    }

    fn shipped_interaction_index(object: terri_data::ObjectDefId, interaction_id: &str) -> u32 {
        terri_data::pack()
            .object(object)
            .interactions
            .iter()
            .position(|interaction| interaction.id == interaction_id)
            .unwrap_or_else(|| panic!("the shipped object declares '{interaction_id}'"))
            as u32
    }

    fn displayed_position_of(
        buffer: &super::RenderBuffer,
        entity: Entity,
    ) -> ((f32, f32), (f32, f32)) {
        let row = buffer
            .ids
            .iter()
            .position(|&id| id == entity.index_u32())
            .expect("the fixture entity has a render row");
        let offset = row * 2;
        (
            (buffer.positions[offset], buffer.positions[offset + 1]),
            (
                buffer.prev_positions[offset],
                buffer.prev_positions[offset + 1],
            ),
        )
    }

    #[test]
    fn authored_object_codes_append_after_every_existing_render_code() {
        use crate::render_buffer::{activity, visual_action};

        assert_eq!(visual_action::WALK, 5, "walking remains action 5");
        assert_eq!(visual_action::EXERCISE, 6, "exercise appends as action 6");
        assert_eq!(visual_action::WATCH, 7, "watching fish appends as action 7");
        assert_eq!(visual_action::SIT, 8, "sitting appends as action 8");
        assert_eq!(visual_action::SLEEP, 9, "sleeping appends as action 9");
        assert_eq!(activity::READING, 8, "reading remains activity 8");
        assert_eq!(activity::EXERCISING, 9, "exercise appends as activity 9");
        assert_eq!(
            activity::WATCHING_FISH,
            10,
            "watching fish appends as activity 10"
        );
        assert_eq!(activity::SITTING, 11, "sitting appends as activity 11");
    }

    #[test]
    fn walking_visual_uses_the_live_next_step_for_all_four_lot_axes_only() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Path;

        assert_eq!(visual_action::WALK, 5, "walking is append-only action 5");

        let mut sim = Sim::new_with_lot(24, 24);
        let cases = [
            (Position { x: 8.25, y: 8.0 }, (9, 8), facing::POSITIVE_X),
            (Position { x: 8.75, y: 8.0 }, (8, 8), facing::NEGATIVE_X),
            (Position { x: 8.0, y: 8.25 }, (8, 9), facing::POSITIVE_Y),
            (Position { x: 8.0, y: 8.75 }, (8, 8), facing::NEGATIVE_Y),
        ];
        let mut agents = Vec::new();
        for (position, next_step, expected_facing) in cases {
            let agent = sim.world_mut().spawn((Agent, position)).id();
            agents.push((agent, position, next_step, expected_facing));
        }
        sim.sync_render_buffer();
        let row_count_without_paths = sim.render_buffer().count;

        for (agent, _, next_step, _) in &agents {
            sim.world_mut().entity_mut(*agent).insert(Path {
                steps: vec![*next_step],
                cursor: 0,
            });
        }
        let save_before_projection = sim.save_snapshot();
        let hash_before_projection = sim.world_hash();
        sim.sync_render_buffer();

        assert_eq!(sim.render_buffer().count, row_count_without_paths);
        for (agent, position, _, expected_facing) in agents {
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                (visual_action::WALK, expected_facing, activity::WALKING)
            );
            assert_eq!(
                displayed_position_of(sim.render_buffer(), agent),
                ((position.x, position.y), (position.x, position.y)),
                "walking action metadata must not create another row or move either sample"
            );
            assert_eq!(sim.world().get::<Position>(agent).copied(), Some(position));
        }
        assert_eq!(sim.save_snapshot(), save_before_projection);
        assert_eq!(sim.world_hash(), hash_before_projection);
    }

    #[test]
    fn walking_visual_falls_back_for_exhausted_coincident_and_absent_paths() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{AtWork, Path};

        let mut sim = Sim::new_with_lot(16, 16);
        let no_path = sim
            .world_mut()
            .spawn((Agent, Position { x: 2.0, y: 2.0 }))
            .id();
        let exhausted = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 4.0, y: 4.0 },
                Path {
                    steps: vec![(5, 4)],
                    cursor: 1,
                },
            ))
            .id();
        let coincident = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 6.0, y: 6.0 },
                Path {
                    steps: vec![(6, 6)],
                    cursor: 0,
                },
            ))
            .id();
        let off_lot = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 8.0, y: 8.0 },
                Path {
                    steps: vec![(9, 8)],
                    cursor: 0,
                },
                AtWork { remaining_ticks: 5 },
            ))
            .id();
        let object_with_path = sim
            .world_mut()
            .spawn((
                Position { x: 10.0, y: 10.0 },
                SmartObject(a_smart_object().0),
                Path {
                    steps: vec![(11, 10)],
                    cursor: 0,
                },
            ))
            .id();

        sim.sync_render_buffer();

        assert_eq!(
            projection_of(sim.render_buffer(), no_path),
            (visual_action::NONE, facing::NONE, activity::NONE)
        );
        for agent in [exhausted, coincident] {
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                (visual_action::NONE, facing::NONE, activity::WALKING),
                "a Path marker without a directional next step keeps the old activity but cannot select walk art"
            );
        }
        assert_eq!(
            projection_of(sim.render_buffer(), off_lot),
            (visual_action::NONE, facing::NONE, activity::AT_WORK),
            "a directional path must not emit walk art unless WALKING wins the final activity"
        );
        assert_eq!(
            projection_of(sim.render_buffer(), object_with_path),
            (visual_action::NONE, facing::NONE, activity::NONE),
            "a Path on a non-Agent row cannot make furniture select character art"
        );
    }

    #[test]
    fn authored_action_precedence_cannot_be_overwritten_by_a_walk_path() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Path, Reserved, Socialising, Target};

        let pack = terri_data::pack();
        let mut sim = Sim::new_with_lot(32, 32);
        let walking_path = || Path {
            steps: vec![(4, 3)],
            cursor: 0,
        };

        let partner = sim
            .world_mut()
            .spawn((Agent, Position { x: 5.0, y: 3.0 }, Reserved))
            .id();
        let talker = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 3.0, y: 3.0 },
                Socialising {
                    interaction: 0,
                    partner,
                    remaining_ticks: 10,
                },
                walking_path(),
            ))
            .id();

        let fridge = pack.find("fridge").expect("shipped fridge");
        let snack = shipped_interaction_index(fridge, "grab_snack");
        let fridge_target = sim.spawn_object(Position { x: 10.0, y: 3.0 }, fridge);
        let eater = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 8.0, y: 3.0 },
                Eating {
                    object: fridge,
                    interaction: snack,
                    remaining_ticks: 10,
                },
                Target {
                    object: fridge_target,
                    interaction: snack,
                },
                Path {
                    steps: vec![(9, 3)],
                    cursor: 0,
                },
            ))
            .id();

        let (seated_reader, _, _, _) = spawn_shipped_reader(
            &mut sim,
            Position { x: 15.0, y: 3.0 },
            Position { x: 13.0, y: 3.0 },
        );
        sim.world_mut().entity_mut(seated_reader).insert(Path {
            steps: vec![(14, 3)],
            cursor: 0,
        });
        let (standing_reader, _, _, _) = spawn_shipped_standing_reader(
            &mut sim,
            Position { x: 20.0, y: 3.0 },
            Position { x: 18.0, y: 3.0 },
        );
        sim.world_mut().entity_mut(standing_reader).insert(Path {
            steps: vec![(19, 3)],
            cursor: 0,
        });
        let (exerciser, _, _, _) = spawn_shipped_exerciser(
            &mut sim,
            Position { x: 25.0, y: 3.0 },
            Position { x: 23.0, y: 3.0 },
        );
        sim.world_mut().entity_mut(exerciser).insert(Path {
            steps: vec![(24, 3)],
            cursor: 0,
        });
        let (watcher, _, _, _) = spawn_shipped_fish_watcher(
            &mut sim,
            Position { x: 30.0, y: 3.0 },
            Position { x: 28.0, y: 3.0 },
        );
        sim.world_mut().entity_mut(watcher).insert(Path {
            steps: vec![(29, 3)],
            cursor: 0,
        });

        sim.sync_render_buffer();

        assert_eq!(
            projection_of(sim.render_buffer(), talker),
            (visual_action::TALK, facing::POSITIVE_X, activity::TALKING)
        );
        assert_eq!(
            projection_of(sim.render_buffer(), eater),
            (visual_action::EAT, facing::POSITIVE_X, activity::EATING)
        );
        assert_eq!(
            projection_of(sim.render_buffer(), seated_reader),
            (visual_action::READ, facing::POSITIVE_X, activity::READING)
        );
        assert_eq!(
            projection_of(sim.render_buffer(), standing_reader),
            (
                visual_action::STANDING_READ,
                facing::POSITIVE_X,
                activity::READING,
            )
        );
        assert_eq!(
            projection_of(sim.render_buffer(), exerciser),
            (
                visual_action::EXERCISE,
                facing::POSITIVE_X,
                activity::EXERCISING,
            )
        );
        assert_eq!(
            projection_of(sim.render_buffer(), watcher),
            (
                visual_action::WATCH,
                facing::POSITIVE_X,
                activity::WATCHING_FISH,
            )
        );
    }

    #[test]
    fn paused_sync_and_load_keep_walk_facing_when_position_samples_are_equal() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Path;

        let mut sim = Sim::new_with_lot(16, 16);
        let position = Position { x: 7.25, y: 8.0 };
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                position,
                Path {
                    steps: vec![(8, 8)],
                    cursor: 0,
                },
            ))
            .id();
        sim.sync_render_buffer();
        neutral_instincts(&mut sim);
        let snapshot = sim.save_snapshot_v28();
        let hash = sim.world_hash();

        sim.sync_render_buffer_after_commands();
        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (visual_action::WALK, facing::POSITIVE_X, activity::WALKING)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            ((position.x, position.y), (position.x, position.y)),
            "a paused metadata refresh has no position delta from which Web could infer facing"
        );
        assert_eq!(sim.save_snapshot_v28(), snapshot);
        assert_eq!(sim.world_hash(), hash);

        let mut restored = Sim::new_with_lot(1, 1);
        restored
            .load_snapshot_v28(snapshot.clone())
            .expect("walking current save state is valid");
        assert_eq!(
            projection_of(restored.render_buffer(), agent),
            (visual_action::WALK, facing::POSITIVE_X, activity::WALKING)
        );
        assert_eq!(
            displayed_position_of(restored.render_buffer(), agent),
            ((position.x, position.y), (position.x, position.y)),
            "Load reseeds both samples, so the path-derived facing is the only directional signal"
        );
        assert_eq!(restored.save_snapshot_v28(), snapshot);
        assert_eq!(restored.world_hash(), hash);
    }

    fn spawn_shipped_reader(
        sim: &mut Sim,
        chair_at: Position,
        agent_at: Position,
    ) -> (Entity, Entity, terri_data::ObjectDefId, u32) {
        let chair = sim
            .world()
            .resource::<crate::Content>()
            .0
            .find("reading_chair")
            .expect("the active pack declares the reading chair");
        let interaction = sim
            .world()
            .resource::<crate::Content>()
            .0
            .object(chair)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "settle_in")
            .expect("the active pack declares settle_in") as u32;
        let target = sim.spawn_object(chair_at, chair);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_at,
                Eating {
                    object: chair,
                    interaction,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: target,
                    interaction,
                },
            ))
            .id();
        (agent, target, chair, interaction)
    }

    fn spawn_shipped_standing_reader(
        sim: &mut Sim,
        shelf_at: Position,
        agent_at: Position,
    ) -> (Entity, Entity, terri_data::ObjectDefId, u32) {
        let bookshelf = sim
            .world()
            .resource::<crate::Content>()
            .0
            .find("bookshelf")
            .expect("the active pack declares the bookshelf");
        let interaction = sim
            .world()
            .resource::<crate::Content>()
            .0
            .object(bookshelf)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "read")
            .expect("the active pack declares bookshelf.read") as u32;
        let target = sim.spawn_object(shelf_at, bookshelf);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_at,
                Eating {
                    object: bookshelf,
                    interaction,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: target,
                    interaction,
                },
            ))
            .id();
        (agent, target, bookshelf, interaction)
    }

    fn spawn_shipped_exerciser(
        sim: &mut Sim,
        bike_at: Position,
        agent_at: Position,
    ) -> (Entity, Entity, terri_data::ObjectDefId, u32) {
        let bike = sim
            .world()
            .resource::<crate::Content>()
            .0
            .find("moving_box")
            .expect("the active pack declares the exercise bike");
        let interaction = sim
            .world()
            .resource::<crate::Content>()
            .0
            .object(bike)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "use_exercise_bike")
            .expect("the active pack declares use_exercise_bike") as u32;
        let target = sim.spawn_object(bike_at, bike);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_at,
                Eating {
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
        (agent, target, bike, interaction)
    }

    #[test]
    fn interaction_targets_follow_exact_active_socket_ownership_and_clear() {
        let mut sim = Sim::new_with_lot(24, 24);
        sim.world_mut().spawn(Position { x: 0.0, y: 0.0 });
        let hole = sim.world_mut().spawn(Position { x: 1.0, y: 0.0 }).id();
        let (agent, target, bike, _) = spawn_shipped_exerciser(
            &mut sim,
            Position { x: 18.0, y: 18.0 },
            Position { x: 2.0, y: 2.0 },
        );
        let decoy = sim.spawn_object(Position { x: 2.0, y: 2.0 }, bike);
        sim.world_mut().despawn(hole);
        let target_of = |sim: &Sim, entity: Entity| {
            let buffer = sim.render_buffer();
            let row = buffer
                .ids
                .iter()
                .position(|id| *id == entity.index_u32())
                .unwrap();
            buffer.interaction_targets[row]
        };
        sim.sync_render_buffer();
        let target_row = sim
            .render_buffer()
            .ids
            .iter()
            .position(|id| *id == target.index_u32())
            .unwrap();
        assert_ne!(target_row as u32, target.index_u32());
        assert_ne!(target.index_u32(), decoy.index_u32());
        assert_eq!(target_of(&sim, agent), target.index_u32());
        assert_eq!(target_of(&sim, target), super::NO_INTERACTION_TARGET);
        assert_eq!(target_of(&sim, decoy), super::NO_INTERACTION_TARGET);

        sim.world_mut()
            .entity_mut(agent)
            .insert(terri_core::AtWork {
                remaining_ticks: 10,
            });
        sim.sync_render_buffer_after_commands();
        assert_eq!(target_of(&sim, agent), super::NO_INTERACTION_TARGET);
        sim.world_mut()
            .entity_mut(agent)
            .remove::<terri_core::AtWork>();
        sim.sync_render_buffer_after_commands();
        assert_eq!(target_of(&sim, agent), target.index_u32());
        sim.world_mut()
            .get_mut::<terri_core::Target>(agent)
            .unwrap()
            .object = decoy;
        sim.sync_render_buffer_after_commands();
        assert_eq!(target_of(&sim, agent), decoy.index_u32());
        sim.world_mut().entity_mut(agent).remove::<Eating>();
        sim.sync_render_buffer_after_commands();
        assert_eq!(target_of(&sim, agent), super::NO_INTERACTION_TARGET);
    }

    fn spawn_shipped_sitter(
        sim: &mut Sim,
        chair_at: Position,
        agent_at: Position,
    ) -> (Entity, Entity, terri_data::ObjectDefId, u32) {
        let armchair = sim
            .world()
            .resource::<crate::Content>()
            .0
            .find("armchair")
            .expect("the active pack declares the armchair");
        let interaction = shipped_interaction_index(armchair, "take_the_chair");
        let target = sim.spawn_object(chair_at, armchair);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_at,
                Eating {
                    object: armchair,
                    interaction,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: target,
                    interaction,
                },
            ))
            .id();
        (agent, target, armchair, interaction)
    }

    fn spawn_shipped_sleeper(
        sim: &mut Sim,
        bed_at: Position,
        agent_at: Position,
    ) -> (Entity, Entity, terri_data::ObjectDefId, u32) {
        let bed = sim
            .world()
            .resource::<crate::Content>()
            .0
            .find("bed")
            .expect("the active pack declares the bunk bed");
        let interaction = shipped_interaction_index(bed, "sleep");
        let target = sim.spawn_object(bed_at, bed);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_at,
                Eating {
                    object: bed,
                    interaction,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: target,
                    interaction,
                },
            ))
            .id();
        (agent, target, bed, interaction)
    }

    fn spawn_shipped_fish_watcher(
        sim: &mut Sim,
        aquarium_at: Position,
        agent_at: Position,
    ) -> (Entity, Entity, terri_data::ObjectDefId, u32) {
        let aquarium = sim
            .world()
            .resource::<crate::Content>()
            .0
            .find("reference_shelf")
            .expect("the active pack declares the aquarium");
        let interaction = sim
            .world()
            .resource::<crate::Content>()
            .0
            .object(aquarium)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "watch_fish")
            .expect("the active pack declares watch_fish") as u32;
        let target = sim.spawn_object(aquarium_at, aquarium);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_at,
                Eating {
                    object: aquarium,
                    interaction,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: target,
                    interaction,
                },
            ))
            .id();
        (agent, target, aquarium, interaction)
    }

    #[test]
    fn paused_chain_state_preserves_interrupted_authored_action_projections() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{ChainState, StepWork};

        let mut sim = Sim::new_with_lot(48, 48);
        assert!(
            !sim.world().resource::<crate::Content>().0.chains.is_empty(),
            "the interrupted-chain fixture needs a valid resumable chain"
        );
        let (seated_reader, _, _, _) = spawn_shipped_reader(
            &mut sim,
            Position { x: 8.0, y: 8.0 },
            Position { x: 6.0, y: 8.0 },
        );
        let (standing_reader, _, _, _) = spawn_shipped_standing_reader(
            &mut sim,
            Position { x: 16.0, y: 8.0 },
            Position { x: 14.0, y: 8.0 },
        );
        let (exerciser, _, _, _) = spawn_shipped_exerciser(
            &mut sim,
            Position { x: 24.0, y: 8.0 },
            Position { x: 22.0, y: 8.0 },
        );
        let (fish_watcher, _, _, _) = spawn_shipped_fish_watcher(
            &mut sim,
            Position { x: 32.0, y: 8.0 },
            Position { x: 30.0, y: 8.0 },
        );
        let expected = [
            (
                seated_reader,
                visual_action::READ,
                facing::POSITIVE_X,
                activity::READING,
            ),
            (
                standing_reader,
                visual_action::STANDING_READ,
                facing::POSITIVE_X,
                activity::READING,
            ),
            (
                exerciser,
                visual_action::EXERCISE,
                facing::POSITIVE_X,
                activity::EXERCISING,
            ),
            (
                fish_watcher,
                visual_action::WATCH,
                facing::POSITIVE_X,
                activity::WATCHING_FISH,
            ),
        ];

        // Player interactions pause chain work without deleting its resumable
        // counter. This is the component state produced by that interruption:
        // ordinary Eating plus Target, persistent ChainState, and no StepWork.
        for &(entity, _, _, _) in &expected {
            sim.world_mut()
                .entity_mut(entity)
                .insert(ChainState::begin(0));
            assert!(sim.world().get::<StepWork>(entity).is_none());
        }
        let snapshot = sim.save_snapshot();
        let hash = sim.world_hash();

        sim.sync_render_buffer();
        for &(entity, action, direction, projected_activity) in &expected {
            assert!(
                sim.world().get::<ChainState>(entity).is_some(),
                "render projection must not consume resumable chain progress"
            );
            assert_eq!(
                projection_of(sim.render_buffer(), entity),
                (action, direction, projected_activity),
                "a paused chain must preserve its ordinary authored interruption pose"
            );
        }
        assert_eq!(sim.save_snapshot(), snapshot);
        assert_eq!(sim.world_hash(), hash);

        let mut restored = Sim::new_with_lot(1, 1);
        restored
            .load_snapshot(snapshot)
            .expect("an interrupted ordinary action with resumable chain progress must load");
        for &(entity, action, direction, projected_activity) in &expected {
            assert!(restored.world().get::<ChainState>(entity).is_some());
            assert_eq!(
                projection_of(restored.render_buffer(), entity),
                (action, direction, projected_activity),
                "Load must reconstruct the interrupted authored pose"
            );
        }

        // StepWork is different: it means the chain step itself is actively
        // running, so malformed overlap must still fail closed.
        for &(entity, _, _, _) in &expected {
            restored.world_mut().entity_mut(entity).insert(StepWork {
                remaining_ticks: 10,
            });
        }
        restored.sync_render_buffer();
        for &(entity, _, _, _) in &expected {
            assert_eq!(
                projection_of(restored.render_buffer(), entity),
                (visual_action::NONE, facing::NONE, activity::USING_OBJECT),
                "active StepWork must suppress the ordinary authored pose"
            );
        }
    }

    #[test]
    fn shipped_socket_actions_and_aquarium_project_exact_pose_and_load_state() {
        use crate::render_buffer::{activity, facing, visual_action};

        let mut sim = Sim::new_with_lot(48, 48);
        let bike_position = Position { x: 35.5, y: 36.25 };
        let bike_agent_position = Position { x: 31.0, y: 36.25 };
        let (exerciser, bike_target, _, _) =
            spawn_shipped_exerciser(&mut sim, bike_position, bike_agent_position);
        let saddle = sim
            .world()
            .get::<crate::ResolvedActionSockets>(bike_target)
            .expect("the exercise bike resolves its saddle")
            .0[0]
            .clone();

        let chair_position = Position { x: 41.0, y: 40.0 };
        let chair_agent_position = Position { x: 41.0, y: 41.0 };
        let (sitter, chair_target, _, _) =
            spawn_shipped_sitter(&mut sim, chair_position, chair_agent_position);
        sim.world_mut()
            .entity_mut(chair_target)
            .insert(terri_core::Reserved);
        crate::seating::install(sim.world_mut(), sitter, chair_target, 0, false);
        let seat = sim
            .world()
            .get::<crate::ResolvedActionSockets>(chair_target)
            .expect("the armchair resolves its seat")
            .0[0]
            .clone();

        let bed_position = Position { x: 25.0, y: 24.0 };
        let bed_agent_position = Position { x: 23.0, y: 24.0 };
        let (sleeper, bed_target, _, _) =
            spawn_shipped_sleeper(&mut sim, bed_position, bed_agent_position);
        sim.world_mut()
            .entity_mut(sleeper)
            .insert(terri_core::SleepPlace(0));
        let lower_bunk = sim
            .world()
            .get::<crate::ResolvedActionSockets>(bed_target)
            .expect("the bunk bed resolves its lower bunk")
            .0[0]
            .clone();

        let aquarium_position = Position { x: 12.0, y: 12.0 };
        let watcher_cases = [
            (Position { x: 9.0, y: 12.0 }, facing::POSITIVE_X),
            (Position { x: 15.0, y: 12.0 }, facing::NEGATIVE_X),
            (Position { x: 12.0, y: 9.0 }, facing::POSITIVE_Y),
            (Position { x: 12.0, y: 15.0 }, facing::NEGATIVE_Y),
            // Equal non-zero deltas take the x axis deterministically.
            (Position { x: 10.0, y: 10.0 }, facing::POSITIVE_X),
        ];
        let mut watchers = Vec::new();
        for (position, expected_facing) in watcher_cases {
            let (watcher, _, _, _) =
                spawn_shipped_fish_watcher(&mut sim, aquarium_position, position);
            watchers.push((watcher, position, expected_facing));
        }
        neutral_instincts(&mut sim);
        let before_hash = sim.world_hash();
        let before_save = sim.save_snapshot_v16();

        sim.sync_render_buffer();

        assert_eq!(
            projection_of(sim.render_buffer(), exerciser),
            (
                visual_action::EXERCISE,
                facing::POSITIVE_X,
                activity::EXERCISING,
            )
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), exerciser),
            ((saddle.x, saddle.y), (saddle.x, saddle.y)),
            "the body and both interpolation samples must plant on the exact saddle"
        );
        assert_eq!(
            projection_of(sim.render_buffer(), sitter),
            (visual_action::SIT, facing::POSITIVE_Y, activity::SITTING,)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), sitter),
            ((seat.x, seat.y), (seat.x, seat.y)),
            "the ordinary sitting body must plant on the exact chair seat"
        );
        assert_eq!(
            projection_of(sim.render_buffer(), sleeper),
            (visual_action::SLEEP, facing::POSITIVE_X, activity::SLEEPING,)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), sleeper),
            ((lower_bunk.x, lower_bunk.y), (lower_bunk.x, lower_bunk.y)),
            "the horizontal sleeping body must plant on the exact lower bunk"
        );
        let bed_row = sim
            .render_buffer()
            .ids
            .iter()
            .position(|&id| id == bed_target.index_u32())
            .expect("the bunk bed has a render row");
        assert_eq!(
            sim.render_buffer().foreground_sprites[bed_row],
            NO_FOREGROUND_SPRITE,
            "the registered bunk composite must not retain the old foreground"
        );
        for &(watcher, position, expected_facing) in &watchers {
            assert_eq!(
                projection_of(sim.render_buffer(), watcher),
                (
                    visual_action::WATCH,
                    expected_facing,
                    activity::WATCHING_FISH,
                )
            );
            assert_eq!(
                displayed_position_of(sim.render_buffer(), watcher),
                ((position.x, position.y), (position.x, position.y)),
                "watching fish must face the aquarium without entering it"
            );
        }
        assert_eq!(sim.save_snapshot_v16(), before_save);
        assert_eq!(sim.world_hash(), before_hash);

        let runtime_cases = [
            (
                "moving_box",
                "use_exercise_bike",
                (
                    visual_action::EXERCISE,
                    facing::POSITIVE_X,
                    activity::EXERCISING,
                ),
                (7., 7.),
                (3., 7.),
            ),
            (
                "armchair",
                "take_the_chair",
                (visual_action::SIT, facing::POSITIVE_Y, activity::SITTING),
                (7., 7.),
                (3., 7.),
            ),
            (
                "bed",
                "sleep",
                (visual_action::SLEEP, facing::POSITIVE_X, activity::SLEEPING),
                (7.5, 7.),
                (3., 7.),
            ),
            (
                "reference_shelf",
                "watch_fish",
                (
                    visual_action::WATCH,
                    facing::POSITIVE_X,
                    activity::WATCHING_FISH,
                ),
                (6., 7.),
                (3., 7.),
            ),
            (
                "reference_shelf",
                "watch_fish",
                (
                    visual_action::WATCH,
                    facing::NEGATIVE_X,
                    activity::WATCHING_FISH,
                ),
                (8., 7.),
                (11., 7.),
            ),
            (
                "reference_shelf",
                "watch_fish",
                (
                    visual_action::WATCH,
                    facing::POSITIVE_Y,
                    activity::WATCHING_FISH,
                ),
                (7., 6.),
                (7., 3.),
            ),
            (
                "reference_shelf",
                "watch_fish",
                (
                    visual_action::WATCH,
                    facing::NEGATIVE_Y,
                    activity::WATCHING_FISH,
                ),
                (7., 8.),
                (7., 11.),
            ),
        ];
        let pack = terri_data::pack();
        for (model, action, _, _, _) in &runtime_cases {
            let definition = pack
                .find(model)
                .unwrap_or_else(|| panic!("missing runtime model {model}"));
            let available: Vec<_> = pack
                .object(definition)
                .interactions
                .iter()
                .map(|row| row.id.as_str())
                .collect();
            assert!(
                available.contains(action),
                "{model} requested action {action}; available actions: {available:?}"
            );
        }
        for (model, action, expected, pose, start) in runtime_cases {
            runtime_projection_roundtrip(model, action, expected, pose, start);
        }
    }

    fn runtime_projection_roundtrip(
        model: &str,
        action: &str,
        expected: (u32, u32, u32),
        pose: (f32, f32),
        start: (f32, f32),
    ) {
        let mut sim = Sim::new_with_lot(16, 16);
        let pack = sim.world().resource::<crate::Content>().0;
        let definition = pack.find(model).unwrap();
        let row = pack
            .object(definition)
            .interactions
            .iter()
            .position(|a| a.id == action)
            .unwrap() as u32;
        let object = sim.spawn_object(Position { x: 7., y: 7. }, definition);
        let footprint = pack
            .object(definition)
            .footprint_at(pack.object(definition).base_facing);
        for y in 7..7 + footprint.depth {
            for x in 7..7 + footprint.width {
                sim.world_mut()
                    .resource_mut::<terri_core::TileGrid>()
                    .set_blocked(x as usize, y as usize, true);
            }
        }
        let person = crate::household::spawn_member(
            sim.world_mut(),
            &pack.personalities,
            &pack.traits,
            crate::household::Member {
                name: "Participant".into(),
                personality: 0,
                position: Position {
                    x: start.0,
                    y: start.1,
                },
                needs: [50.; 7],
                hobbies: vec![],
                traits: &[],
                career: None,
                instinct: Some(50),
            },
        );
        crate::test_content::assert_current_admission(&sim);
        sim.world_mut()
            .resource_mut::<terri_core::CommandQueue>()
            .push(terri_core::SimCommand::UseObject {
                agent: person.index_u32(),
                object: object.index_u32(),
                interaction: row,
            });
        let mut arrived = false;
        for _ in 0..100 {
            sim.tick();
            arrived = sim
                .world()
                .get::<Eating>(person)
                .is_some_and(|e| e.object == definition && e.interaction == row)
                && sim
                    .world()
                    .get::<terri_core::Target>(person)
                    .is_some_and(|t| t.object == object && t.interaction == row)
                && sim.world().get::<terri_core::Path>(person).is_none();
            if arrived {
                break;
            }
        }
        assert!(
            arrived,
            "{model}/{action} must enter actual use within its tick bound"
        );
        if model == "armchair" {
            let claim = sim
                .world()
                .get::<crate::seating::PhysicalClaim>(person)
                .unwrap();
            assert_eq!(claim.furniture, object);
            assert_eq!(
                claim.target,
                terri_core::Target {
                    object,
                    interaction: row
                }
            );
            assert_eq!(claim.seat, "seat");
        }
        if model == "bed" {
            assert_eq!(
                sim.world().get::<terri_core::SleepPlace>(person),
                Some(&terri_core::SleepPlace(0))
            );
            assert!(sim.world().get::<terri_core::Reserved>(object).is_some());
        }
        // The first active snapshot precedes projection; the source is never normalized by load.
        let snapshot = sim.current_v5_view();
        let hash = sim.world_hash();
        sim.sync_render_buffer();
        assert_eq!(
            projection_of(sim.render_buffer(), person),
            expected,
            "{model}"
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), person),
            (pose, pose),
            "{model}"
        );
        assert_eq!(sim.current_v5_view(), snapshot);
        assert_eq!(sim.world_hash(), hash);
        let mut restored = Sim::new_with_lot(1, 1);
        restored
            .load_current_v5_view(snapshot.clone())
            .expect("runtime-created active use admits its first current save");
        assert_eq!(restored.current_v5_view(), snapshot);
        assert_eq!(restored.world_hash(), hash);
        assert_eq!(
            projection_of(restored.render_buffer(), person),
            expected,
            "{model}"
        );
        assert_eq!(
            displayed_position_of(restored.render_buffer(), person),
            (pose, pose),
            "{model}"
        );
        if model == "bed" {
            let index = restored
                .render_buffer()
                .ids
                .iter()
                .position(|id| *id == object.index_u32())
                .unwrap();
            assert_eq!(
                restored.render_buffer().foreground_sprites[index],
                NO_FOREGROUND_SPRITE
            );
        }
        let mut invalid_positions = vec![(0., 0.)];
        if model == "armchair" {
            invalid_positions.push((6., 7.));
        }
        for (x, y) in invalid_positions {
            let mut bad = snapshot.clone();
            let position = bad
                .world
                .entities
                .iter_mut()
                .find(|e| e.index == person.index_u32())
                .unwrap()
                .position
                .as_mut()
                .unwrap();
            (position.x, position.y) = (x, y);
            assert!(
                restored.load_current_v5_view(bad).is_err(),
                "{model} contact ({x},{y}) must refuse"
            );
            assert_eq!(restored.current_v5_view(), snapshot);
            assert_eq!(restored.world_hash(), hash);
        }
    }

    #[test]
    fn exercise_socket_entry_continuation_and_cancel_reseed_both_samples() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Target;

        let mut sim = Sim::new_with_lot(24, 24);
        let bike = terri_data::pack()
            .find("moving_box")
            .expect("shipped exercise bike");
        let exercise = shipped_interaction_index(bike, "use_exercise_bike");
        let bike_position = Position { x: 17.5, y: 18.25 };
        let agent_position = Position { x: 4.0, y: 5.5 };
        let target = sim.spawn_object(bike_position, bike);
        let saddle = sim
            .world()
            .get::<crate::ResolvedActionSockets>(target)
            .expect("bike socket carrier")
            .0[0]
            .clone();
        let agent = sim.world_mut().spawn((Agent, agent_position)).id();

        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (agent_position.x, agent_position.y),
                (agent_position.x, agent_position.y),
            )
        );

        sim.world_mut().entity_mut(agent).insert((
            Eating {
                object: bike,
                interaction: exercise,
                remaining_ticks: 10,
            },
            Target {
                object: target,
                interaction: exercise,
            },
        ));
        sim.sync_render_buffer_after_commands();
        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (
                visual_action::EXERCISE,
                facing::POSITIVE_X,
                activity::EXERCISING,
            )
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            ((saddle.x, saddle.y), (saddle.x, saddle.y)),
            "paused entry must not glide from the path tile onto the saddle"
        );

        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            ((saddle.x, saddle.y), (saddle.x, saddle.y)),
            "continued exercise remains planted across an advancing sample"
        );

        sim.world_mut()
            .entity_mut(agent)
            .remove::<(Eating, Target)>();
        sim.sync_render_buffer_after_commands();
        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (visual_action::NONE, facing::NONE, activity::NONE)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (agent_position.x, agent_position.y),
                (agent_position.x, agent_position.y),
            ),
            "paused Cancel must not glide from the saddle back to the path tile"
        );
    }

    #[test]
    fn exercise_projects_both_position_samples_from_the_exact_resolved_socket() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Target;

        let mut sim = Sim::new_with_lot(24, 24);
        let bike = terri_data::pack()
            .find("moving_box")
            .expect("shipped exercise bike");
        let exercise = shipped_interaction_index(bike, "use_exercise_bike");
        let bike_position = Position { x: 17.5, y: 18.25 };
        let target = sim.spawn_object(bike_position, bike);
        let socket_position = (19.75, 16.125);
        {
            let mut sockets = sim
                .world_mut()
                .get_mut::<crate::ResolvedActionSockets>(target)
                .expect("bike socket carrier");
            let saddle = sockets.0.get_mut(0).expect("exercise saddle");
            saddle.x = socket_position.0;
            saddle.y = socket_position.1;
        }
        assert_ne!(socket_position.0, bike_position.x);
        assert_ne!(socket_position.1, bike_position.y);

        let agent_position = Position { x: 4.0, y: 5.5 };
        let agent = sim.world_mut().spawn((Agent, agent_position)).id();
        sim.sync_render_buffer();
        sim.world_mut().entity_mut(agent).insert((
            Eating {
                object: bike,
                interaction: exercise,
                remaining_ticks: 10,
            },
            Target {
                object: target,
                interaction: exercise,
            },
        ));

        sim.sync_render_buffer_after_commands();

        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (
                visual_action::EXERCISE,
                facing::POSITIVE_X,
                activity::EXERCISING,
            )
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (socket_position, socket_position),
            "paused exercise entry must reseed current and previous coordinates from the exact resolved socket, not the target origin"
        );
    }

    #[test]
    fn exercise_and_watch_require_their_exact_compiled_visual_contracts() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_data::{CompiledInteraction, CompiledVisualAction, CompiledVisualAnchor};

        type Mutation = fn(&mut CompiledInteraction);
        let generic = (visual_action::NONE, facing::NONE, activity::EXERCISING);
        let exercise_cases: [(&str, Mutation, (u32, u32, u32)); 7] = [
            (
                "missing visual",
                |interaction| interaction.visual = None,
                generic,
            ),
            (
                "reading sibling",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").action =
                        CompiledVisualAction::Read;
                },
                (visual_action::READ, facing::POSITIVE_X, activity::READING),
            ),
            (
                "wrong action",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").action =
                        CompiledVisualAction::Watch;
                },
                generic,
            ),
            (
                "wrong anchor",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").anchor =
                        CompiledVisualAnchor::Object;
                },
                generic,
            ),
            (
                "wrong facing",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").facing =
                        terri_data::CompiledVisualFacing::TowardAnchor;
                },
                generic,
            ),
            (
                "missing socket",
                |interaction| interaction.visual.as_mut().expect("visual").socket = None,
                generic,
            ),
            (
                "out-of-range socket",
                |interaction| interaction.visual.as_mut().expect("visual").socket = Some(1),
                generic,
            ),
        ];
        for (description, mutate, expected) in exercise_cases {
            let shipped = terri_data::pack();
            let bike = shipped.find("moving_box").expect("shipped bike");
            let mut definition = shipped.object(bike).clone();
            mutate(
                definition
                    .interactions
                    .iter_mut()
                    .find(|interaction| interaction.id == "use_exercise_bike")
                    .expect("exercise interaction"),
            );
            let pack = crate::test_content::pack(vec![definition]);
            let mut sim = crate::test_content::sim_with(20, 20, pack);
            let (agent, _, _, _) = spawn_shipped_exerciser(
                &mut sim,
                Position { x: 12.0, y: 12.0 },
                Position { x: 8.0, y: 12.0 },
            );
            sim.sync_render_buffer();
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                expected,
                "exercise {description} must retain only its exact sibling behavior"
            );
            assert_ne!(
                projection_of(sim.render_buffer(), agent).0,
                visual_action::EXERCISE,
                "exercise {description} must not acquire action 6"
            );
        }

        let generic = (visual_action::NONE, facing::NONE, activity::WATCHING_FISH);
        let watch_cases: [(&str, Mutation, (u32, u32, u32)); 6] = [
            (
                "missing visual",
                |interaction| interaction.visual = None,
                generic,
            ),
            (
                "standing-read sibling",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").action =
                        CompiledVisualAction::Read;
                },
                (
                    visual_action::STANDING_READ,
                    facing::POSITIVE_X,
                    activity::READING,
                ),
            ),
            (
                "wrong action",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").action =
                        CompiledVisualAction::Exercise;
                },
                generic,
            ),
            (
                "wrong anchor",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").anchor =
                        CompiledVisualAnchor::ObjectSocket;
                },
                generic,
            ),
            (
                "wrong facing",
                |interaction| {
                    interaction.visual.as_mut().expect("visual").facing =
                        terri_data::CompiledVisualFacing::Socket;
                },
                generic,
            ),
            (
                "surplus socket",
                |interaction| interaction.visual.as_mut().expect("visual").socket = Some(0),
                generic,
            ),
        ];
        for (description, mutate, expected) in watch_cases {
            let shipped = terri_data::pack();
            let aquarium = shipped.find("reference_shelf").expect("shipped aquarium");
            let mut definition = shipped.object(aquarium).clone();
            mutate(
                definition
                    .interactions
                    .iter_mut()
                    .find(|interaction| interaction.id == "watch_fish")
                    .expect("watch interaction"),
            );
            let pack = crate::test_content::pack(vec![definition]);
            let mut sim = crate::test_content::sim_with(20, 20, pack);
            let (agent, _, _, _) = spawn_shipped_fish_watcher(
                &mut sim,
                Position { x: 12.0, y: 12.0 },
                Position { x: 8.0, y: 12.0 },
            );
            sim.sync_render_buffer();
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                expected,
                "watch {description} must retain only its exact sibling behavior"
            );
            assert_ne!(
                projection_of(sim.render_buffer(), agent).0,
                visual_action::WATCH,
                "watch {description} must not acquire action 7"
            );
        }
    }

    #[test]
    fn authored_exercise_and_watch_activity_outrank_an_independent_sleep_tag() {
        use crate::render_buffer::{activity, facing, visual_action};

        let shipped = terri_data::pack();
        let sleep_tag = shipped.sleep_tag.clone();
        let bike = shipped.find("moving_box").expect("shipped exercise bike");
        let aquarium = shipped.find("reference_shelf").expect("shipped aquarium");
        let mut bike_definition = shipped.object(bike).clone();
        bike_definition
            .interactions
            .iter_mut()
            .find(|interaction| interaction.id == "use_exercise_bike")
            .expect("exercise interaction")
            .tags
            .push(sleep_tag.clone());
        let mut aquarium_definition = shipped.object(aquarium).clone();
        aquarium_definition
            .interactions
            .iter_mut()
            .find(|interaction| interaction.id == "watch_fish")
            .expect("watch interaction")
            .tags
            .push(sleep_tag);

        // Tags and visual metadata are independent legal content fields. The
        // sleep classifier therefore sees both interactions as sleep-tagged,
        // while their exact visual contracts still own pose and activity.
        let pack = crate::test_content::pack(vec![bike_definition, aquarium_definition]);
        let mut sim = crate::test_content::sim_with(40, 24, pack);
        let (exerciser, _, _, _) = spawn_shipped_exerciser(
            &mut sim,
            Position { x: 12.0, y: 12.0 },
            Position { x: 8.0, y: 12.0 },
        );
        let (watcher, _, _, _) = spawn_shipped_fish_watcher(
            &mut sim,
            Position { x: 28.0, y: 12.0 },
            Position { x: 24.0, y: 12.0 },
        );
        for entity in [exerciser, watcher] {
            sim.world_mut()
                .entity_mut(entity)
                .insert(terri_core::SleepPlace(0));
            assert!(crate::systems::circadian::is_asleep(
                sim.world().resource::<crate::Content>().0,
                sim.world().get::<Eating>(entity),
            ));
        }

        sim.sync_render_buffer();

        for entity in [exerciser, watcher] {
            let row = sim
                .render_buffer()
                .ids
                .iter()
                .position(|id| *id == entity.index_u32())
                .unwrap();
            assert_eq!(sim.render_buffer().sleeping_places[row], 0);
            assert_eq!(
                sim.render_buffer().sleeping_beds[row],
                sim.world()
                    .get::<Target>(entity)
                    .unwrap()
                    .object
                    .index_u32()
            );
        }

        assert_eq!(
            projection_of(sim.render_buffer(), exerciser),
            (
                visual_action::EXERCISE,
                facing::POSITIVE_X,
                activity::EXERCISING,
            ),
            "the exercise body and activity must remain one authored signal"
        );
        assert_eq!(
            projection_of(sim.render_buffer(), watcher),
            (
                visual_action::WATCH,
                facing::POSITIVE_X,
                activity::WATCHING_FISH,
            ),
            "the watch body and activity must remain one authored signal"
        );
    }

    #[test]
    fn at_work_suppresses_malformed_exercise_and_watch_overlaps() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::AtWork;

        let mut sim = Sim::new_with_lot(40, 24);
        let exerciser_position = Position { x: 8.0, y: 12.0 };
        let watcher_position = Position { x: 24.0, y: 12.0 };
        let (exerciser, _, _, _) =
            spawn_shipped_exerciser(&mut sim, Position { x: 12.0, y: 12.0 }, exerciser_position);
        let (watcher, _, _, _) =
            spawn_shipped_fish_watcher(&mut sim, Position { x: 28.0, y: 12.0 }, watcher_position);
        for entity in [exerciser, watcher] {
            sim.world_mut().entity_mut(entity).insert(AtWork {
                remaining_ticks: 10,
            });
        }

        sim.sync_render_buffer();

        for entity in [exerciser, watcher] {
            assert_eq!(
                projection_of(sim.render_buffer(), entity),
                (visual_action::NONE, facing::NONE, activity::AT_WORK),
                "an off-lot sim must not retain an ordinary object pose"
            );
        }
        assert_eq!(
            displayed_position_of(sim.render_buffer(), exerciser),
            (
                (exerciser_position.x, exerciser_position.y),
                (exerciser_position.x, exerciser_position.y),
            ),
            "suppressed exercise must not move an off-lot body onto the bike socket"
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), watcher),
            (
                (watcher_position.x, watcher_position.y),
                (watcher_position.x, watcher_position.y),
            )
        );
    }

    #[test]
    fn exact_shipped_bookshelf_reading_projects_standing_action_in_all_directions_without_moving() {
        use crate::render_buffer::{activity, facing, visual_action};

        let mut sim = Sim::new_with_lot(32, 32);
        let shelf_position = Position { x: 12.0, y: 12.0 };
        let cases = [
            (Position { x: 9.0, y: 12.0 }, facing::POSITIVE_X),
            (Position { x: 15.0, y: 12.0 }, facing::NEGATIVE_X),
            (Position { x: 12.0, y: 9.0 }, facing::POSITIVE_Y),
            (Position { x: 12.0, y: 15.0 }, facing::NEGATIVE_Y),
            // Equal non-zero deltas take the x axis deterministically.
            (Position { x: 10.0, y: 10.0 }, facing::POSITIVE_X),
        ];
        let mut agents = Vec::new();
        for (position, expected_facing) in cases {
            let (agent, _, _, _) =
                spawn_shipped_standing_reader(&mut sim, shelf_position, position);
            agents.push((agent, position, expected_facing));
        }
        let before_hash = sim.world_hash();
        let before_save = sim.save_snapshot();

        sim.sync_render_buffer();

        for (agent, position, expected_facing) in agents {
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                (
                    visual_action::STANDING_READ,
                    expected_facing,
                    activity::READING,
                )
            );
            assert_eq!(
                displayed_position_of(sim.render_buffer(), agent),
                ((position.x, position.y), (position.x, position.y)),
                "standing reading must keep both display samples on the ordinary path tile"
            );
            assert_eq!(
                sim.world().get::<Position>(agent).copied(),
                Some(position),
                "standing presentation must not move the ECS position"
            );
        }
        assert_eq!(sim.world_hash(), before_hash);
        assert_eq!(sim.save_snapshot(), before_save);
    }

    #[test]
    fn standing_read_facing_uses_the_exact_rectangular_footprint_centre_and_stable_ties() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Footprint;

        let shipped = terri_data::pack();
        let shipped_bookshelf = shipped.find("bookshelf").expect("shipped bookshelf");
        let mut definition = shipped.object(shipped_bookshelf).clone();
        definition.footprint = Footprint { width: 3, depth: 2 };
        let pack = crate::test_content::pack(vec![definition]);
        let bookshelf = pack.find("bookshelf").expect("fixture bookshelf");
        let interaction = pack
            .object(bookshelf)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "read")
            .expect("fixture bookshelf.read") as u32;
        let mut sim = crate::test_content::sim_with(24, 24, pack);
        let target = sim.spawn_object(Position { x: 8.0, y: 8.0 }, bookshelf);

        // The correct centre is (9.0, 8.5). The fifth case chooses a different
        // axis when faced toward the placement origin, so it pins use of the
        // full footprint rather than merely exercising four cardinal signs.
        let cases = [
            (Position { x: 6.0, y: 8.5 }, facing::POSITIVE_X),
            (Position { x: 12.0, y: 8.5 }, facing::NEGATIVE_X),
            (Position { x: 9.0, y: 6.0 }, facing::POSITIVE_Y),
            (Position { x: 9.0, y: 11.0 }, facing::NEGATIVE_Y),
            (Position { x: 8.8, y: 8.0 }, facing::POSITIVE_Y),
            // Coincident geometry falls back to stable entity order. The
            // target was spawned first, so the later agent faces negative x.
            (Position { x: 9.0, y: 8.5 }, facing::NEGATIVE_X),
        ];
        let mut agents = Vec::new();
        for (position, expected_facing) in cases {
            let agent = sim
                .world_mut()
                .spawn((
                    Agent,
                    position,
                    Eating {
                        object: bookshelf,
                        interaction,
                        remaining_ticks: 10,
                    },
                    terri_core::Target {
                        object: target,
                        interaction,
                    },
                ))
                .id();
            agents.push((agent, position, expected_facing));
        }

        sim.sync_render_buffer();
        for (agent, position, expected_facing) in agents {
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                (
                    visual_action::STANDING_READ,
                    expected_facing,
                    activity::READING,
                )
            );
            assert_eq!(
                displayed_position_of(sim.render_buffer(), agent).0,
                (position.x, position.y)
            );
        }
    }

    #[test]
    fn standing_read_requires_every_compiled_visual_field_and_no_socket() {
        use crate::render_buffer::{activity, facing, visual_action};

        for (description, mutate, expected) in [
            (
                "action",
                (|visual: &mut terri_data::CompiledVisual| {
                    visual.action = terri_data::CompiledVisualAction::Eat;
                }) as fn(&mut terri_data::CompiledVisual),
                (visual_action::EAT, facing::POSITIVE_X, activity::EATING),
            ),
            (
                "anchor",
                |visual: &mut terri_data::CompiledVisual| {
                    visual.anchor = terri_data::CompiledVisualAnchor::Station;
                },
                (visual_action::NONE, facing::NONE, activity::READING),
            ),
            (
                "facing",
                |visual: &mut terri_data::CompiledVisual| {
                    visual.facing = terri_data::CompiledVisualFacing::Socket;
                },
                (visual_action::NONE, facing::NONE, activity::READING),
            ),
            (
                "surplus socket",
                |visual: &mut terri_data::CompiledVisual| {
                    visual.socket = Some(0);
                },
                (visual_action::NONE, facing::NONE, activity::READING),
            ),
        ] {
            let shipped = terri_data::pack();
            let bookshelf = shipped.find("bookshelf").expect("shipped bookshelf");
            let mut definition = shipped.object(bookshelf).clone();
            mutate(
                definition
                    .interactions
                    .iter_mut()
                    .find(|interaction| interaction.id == "read")
                    .and_then(|interaction| interaction.visual.as_mut())
                    .expect("shipped bookshelf.read visual"),
            );
            let pack = crate::test_content::pack(vec![definition]);
            let mut sim = crate::test_content::sim_with(16, 16, pack);
            let (agent, _, _, _) = spawn_shipped_standing_reader(
                &mut sim,
                Position { x: 8.0, y: 8.0 },
                Position { x: 6.0, y: 8.0 },
            );

            sim.sync_render_buffer();
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                expected,
                "a compiled standing-read {description} near miss must retain its exact sibling behavior"
            );
            assert_ne!(
                projection_of(sim.render_buffer(), agent).0,
                visual_action::STANDING_READ,
                "a compiled standing-read {description} near miss must not acquire action 4"
            );
        }
    }

    #[test]
    fn standing_read_fails_closed_for_each_required_component_identity_and_owner_near_miss() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Socialising, StepWork, Target};

        let shipped = terri_data::pack();
        let shipped_bookshelf = shipped.find("bookshelf").expect("shipped bookshelf");
        let shipped_fridge = shipped.find("fridge").expect("shipped fridge");
        let mut bookshelf_definition = shipped.object(shipped_bookshelf).clone();
        let read = bookshelf_definition
            .interactions
            .iter()
            .position(|interaction| interaction.id == "read")
            .expect("shipped bookshelf.read") as u32;
        let mut alternate = bookshelf_definition.interactions[read as usize].clone();
        alternate.id = "alternate_read".to_string();
        let alternate_read = bookshelf_definition.interactions.len() as u32;
        bookshelf_definition.interactions.push(alternate);
        let mut tag_only = bookshelf_definition.interactions[read as usize].clone();
        tag_only.id = "tag_only".to_string();
        tag_only.visual = None;
        tag_only.activity = None;
        assert!(tag_only.tags.iter().any(|tag| tag == "reading"));
        let tag_only_read = bookshelf_definition.interactions.len() as u32;
        bookshelf_definition.interactions.push(tag_only);
        let pack = crate::test_content::pack(vec![
            bookshelf_definition,
            shipped.object(shipped_fridge).clone(),
        ]);
        let bookshelf = pack.find("bookshelf").expect("fixture bookshelf");
        let fridge = pack.find("fridge").expect("fixture fridge");
        let mut sim = crate::test_content::sim_with(32, 32, pack);
        let valid_target = sim.spawn_object(Position { x: 16.0, y: 16.0 }, bookshelf);
        let fridge_target = sim.spawn_object(Position { x: 18.0, y: 16.0 }, fridge);
        let missing_smart_object = sim.world_mut().spawn(Position { x: 16.0, y: 16.0 }).id();
        let missing_position = sim.world_mut().spawn(SmartObject(bookshelf)).id();
        let social_partner = sim
            .world_mut()
            .spawn((Agent, Position { x: 5.0, y: 6.0 }))
            .id();
        let spawn_agent = |sim: &mut Sim| {
            sim.world_mut()
                .spawn((Agent, Position { x: 5.0, y: 5.0 }))
                .id()
        };
        let eating = |object, interaction| Eating {
            object,
            interaction,
            remaining_ticks: 10,
        };
        let target = |object, interaction| Target {
            object,
            interaction,
        };

        let missing_eating = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(missing_eating)
            .insert(target(valid_target, read));
        let missing_target = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(missing_target)
            .insert(eating(bookshelf, read));
        let missing_agent = sim
            .world_mut()
            .spawn((
                Position { x: 5.0, y: 5.0 },
                eating(bookshelf, read),
                target(valid_target, read),
            ))
            .id();
        let target_without_smart_object = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(target_without_smart_object)
            .insert((eating(bookshelf, read), target(missing_smart_object, read)));
        let target_without_position = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(target_without_position)
            .insert((eating(bookshelf, read), target(missing_position, read)));
        let mismatched_definition = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(mismatched_definition)
            .insert((eating(fridge, read), target(valid_target, read)));
        let mismatched_interaction = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(mismatched_interaction).insert((
            eating(bookshelf, read),
            target(valid_target, alternate_read),
        ));
        let out_of_range_interaction = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(out_of_range_interaction)
            .insert((eating(bookshelf, 99), target(valid_target, 99)));
        let reading_tag_without_visual = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(reading_tag_without_visual)
            .insert((
                eating(bookshelf, tag_only_read),
                target(valid_target, tag_only_read),
            ));
        let wrong_target_definition = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(wrong_target_definition)
            .insert((eating(bookshelf, read), target(fridge_target, read)));
        let chain_sentinel = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(chain_sentinel).insert((
            eating(bookshelf, crate::systems::chain::CHAIN_STEP),
            target(valid_target, crate::systems::chain::CHAIN_STEP),
        ));
        let active_step_work = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(active_step_work).insert((
            eating(bookshelf, read),
            target(valid_target, read),
            StepWork {
                remaining_ticks: 10,
            },
        ));
        let active_social = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(active_social).insert((
            eating(bookshelf, read),
            target(valid_target, read),
            Socialising {
                interaction: 99,
                partner: social_partner,
                remaining_ticks: 10,
            },
        ));

        sim.sync_render_buffer();
        for (entity, description) in [
            (missing_eating, "missing Eating"),
            (missing_target, "missing Target"),
            (missing_agent, "missing Agent"),
            (target_without_smart_object, "target missing SmartObject"),
            (target_without_position, "target missing Position"),
            (mismatched_definition, "mismatched object definition"),
            (mismatched_interaction, "mismatched interaction"),
            (out_of_range_interaction, "out-of-range interaction"),
            (reading_tag_without_visual, "reading tag without visual"),
            (wrong_target_definition, "wrong exact target definition"),
            (chain_sentinel, "chain-step target sentinel"),
            (active_step_work, "active StepWork"),
            (active_social, "active Socialising"),
        ] {
            let (action, direction, projected_activity) =
                projection_of(sim.render_buffer(), entity);
            assert_eq!(
                (action, direction),
                (visual_action::NONE, facing::NONE),
                "{description} must not acquire standing-read art"
            );
            assert_ne!(
                projected_activity,
                activity::READING,
                "{description} must not acquire the exact Reading activity"
            );
        }
        assert_eq!(
            projection_of(sim.render_buffer(), missing_target).2,
            activity::USING_OBJECT,
            "ordinary malformed object use keeps its generic fallback"
        );
    }

    #[test]
    fn standing_read_uses_the_exact_target_entity_and_survives_save_load_without_projection_state()
    {
        use crate::render_buffer::{activity, facing, visual_action};

        let mut sim = Sim::new_with_lot(32, 32);
        let bookshelf = terri_data::pack()
            .find("bookshelf")
            .expect("shipped bookshelf");
        let read = shipped_interaction_index(bookshelf, "read");
        let _decoy = sim.spawn_object(Position { x: 4.0, y: 12.0 }, bookshelf);
        let exact = sim.spawn_object(Position { x: 20.0, y: 12.0 }, bookshelf);
        let agent_position = Position { x: 18.0, y: 12.0 };
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                agent_position,
                Eating {
                    object: bookshelf,
                    interaction: read,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: exact,
                    interaction: read,
                },
            ))
            .id();
        neutral_instincts(&mut sim);
        let snapshot = sim.save_snapshot_v17();
        let hash = sim.world_hash();

        sim.sync_render_buffer();
        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (
                visual_action::STANDING_READ,
                facing::POSITIVE_X,
                activity::READING,
            ),
            "the decoy shelf to the west must not replace the exact target to the east"
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent).0,
            (18.0, 12.0)
        );
        assert_eq!(sim.save_snapshot_v17(), snapshot);
        assert_eq!(sim.world_hash(), hash);

        // The preceding render-only sample has no owned book. Start real reading for persistence.
        sim.world_mut()
            .entity_mut(agent)
            .remove::<Eating>()
            .remove::<terri_core::Target>();
        let id = sim
            .world_mut()
            .resource_mut::<terri_core::SimIdAllocator>()
            .issue();
        sim.world_mut()
            .entity_mut(agent)
            .insert((id, Needs::all_at(80.)));
        sim.load_snapshot_v17(sim.save_snapshot_v17()).unwrap();
        sim.world_mut()
            .insert_resource(terri_core::Funds::from_dollars(10000));
        let pack = sim.world().resource::<crate::Content>().0;
        let title = pack.books[0].id.clone();
        sim.world_mut()
            .resource_mut::<terri_core::CommandQueue>()
            .push(terri_core::SimCommand::Book(
                terri_core::command::BookCommand::Purchase {
                    title: title.clone(),
                    shelf: Some(exact.index_u32()),
                },
            ));
        sim.flush_commands();
        assert_eq!(sim.take_build_error(), None);
        sim.world_mut()
            .resource_mut::<terri_core::CommandQueue>()
            .push(terri_core::SimCommand::Book(
                terri_core::command::BookCommand::Read {
                    agent: agent.index_u32(),
                    object: exact.index_u32(),
                    action: pack.object(bookshelf).interactions[read as usize]
                        .id
                        .clone(),
                    title,
                    front: false,
                },
            ));
        for _ in 0..500 {
            sim.tick();
            if sim.reading_journeys().iter().any(|j| {
                j.owner == agent.index_u32() && j.stage == terri_core::save_v6::ReadingStage::Read
            }) {
                break;
            }
        }
        assert!(sim
            .reading_journeys()
            .iter()
            .any(|j| j.owner == agent.index_u32()
                && j.stage == terri_core::save_v6::ReadingStage::Read));
        assert_eq!(
            sim.world().get::<terri_core::Target>(agent).unwrap().object,
            exact
        );
        let standing = *sim.world().get::<Position>(agent).unwrap();
        let target_position = *sim.world().get::<Position>(exact).unwrap();
        let dx = target_position.x - standing.x;
        let dy = target_position.y - standing.y;
        let expected_facing = if dx.abs() >= dy.abs() {
            if dx > 0. {
                facing::POSITIVE_X
            } else {
                facing::NEGATIVE_X
            }
        } else if dy > 0. {
            facing::POSITIVE_Y
        } else {
            facing::NEGATIVE_Y
        };
        assert_ne!(
            (standing.x, standing.y),
            (target_position.x, target_position.y)
        );
        let snapshot = sim.save_snapshot_v17();
        let hash = sim.world_hash();
        let mut restored = Sim::new_with_lot(1, 1);
        restored
            .load_snapshot_v17(snapshot.clone())
            .expect("the active bookshelf interaction is valid current save state");
        restored.sync_render_buffer();
        assert_eq!(
            projection_of(restored.render_buffer(), agent),
            (
                visual_action::STANDING_READ,
                expected_facing,
                activity::READING,
            )
        );
        assert_eq!(
            displayed_position_of(restored.render_buffer(), agent),
            ((standing.x, standing.y), (standing.x, standing.y)),
            "Load reconstructs standing reading from saved simulation state at the ordinary tile"
        );
        assert_eq!(restored.save_snapshot_v17(), snapshot);
        assert_eq!(restored.world_hash(), hash);
    }

    #[test]
    fn standing_read_keeps_seated_read_eating_and_generic_object_use_distinct() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Target;

        let pack = terri_data::pack();
        let mut sim = Sim::new_with_lot(32, 32);
        let standing_position = Position { x: 5.0, y: 6.0 };
        let (standing_reader, _, _, _) =
            spawn_shipped_standing_reader(&mut sim, Position { x: 7.0, y: 6.0 }, standing_position);
        let chair_position = Position { x: 12.0, y: 6.0 };
        let (seated_reader, _, _, _) =
            spawn_shipped_reader(&mut sim, chair_position, Position { x: 10.0, y: 6.0 });

        let fridge = pack.find("fridge").expect("shipped fridge");
        let snack = shipped_interaction_index(fridge, "grab_snack");
        let fridge_target = sim.spawn_object(Position { x: 17.0, y: 6.0 }, fridge);
        let eater = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 15.0, y: 6.0 },
                Eating {
                    object: fridge,
                    interaction: snack,
                    remaining_ticks: 10,
                },
                Target {
                    object: fridge_target,
                    interaction: snack,
                },
            ))
            .id();

        let sink = pack.find("sink").expect("shipped sink");
        let wash = shipped_interaction_index(sink, "wash_hands");
        let sink_target = sim.spawn_object(Position { x: 22.0, y: 6.0 }, sink);
        let hand_washer = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 20.0, y: 6.0 },
                Eating {
                    object: sink,
                    interaction: wash,
                    remaining_ticks: 10,
                },
                Target {
                    object: sink_target,
                    interaction: wash,
                },
            ))
            .id();

        let shower = pack.find("shower").expect("shipped shower");
        let take_shower = shipped_interaction_index(shower, "take_shower");
        let shower_target = sim.spawn_object(Position { x: 27.0, y: 6.0 }, shower);
        let generic_user = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 25.0, y: 6.0 },
                Eating {
                    object: shower,
                    interaction: take_shower,
                    remaining_ticks: 10,
                },
                Target {
                    object: shower_target,
                    interaction: take_shower,
                },
            ))
            .id();

        sim.sync_render_buffer();
        assert_eq!(
            projection_of(sim.render_buffer(), standing_reader),
            (
                visual_action::STANDING_READ,
                facing::POSITIVE_X,
                activity::READING,
            )
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), standing_reader).0,
            (standing_position.x, standing_position.y)
        );
        assert_eq!(
            projection_of(sim.render_buffer(), seated_reader),
            (visual_action::READ, facing::POSITIVE_X, activity::READING)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), seated_reader).0,
            (chair_position.x, chair_position.y)
        );
        assert_eq!(
            projection_of(sim.render_buffer(), eater),
            (visual_action::EAT, facing::POSITIVE_X, activity::EATING)
        );
        assert_eq!(
            projection_of(sim.render_buffer(), hand_washer),
            (
                visual_action::WASH_HANDS,
                facing::POSITIVE_X,
                activity::WASHING_HANDS,
            )
        );
        assert_eq!(
            projection_of(sim.render_buffer(), generic_user),
            (visual_action::NONE, facing::NONE, activity::SHOWERING)
        );
    }

    #[test]
    fn exact_shipped_reading_projects_action_activity_facing_and_both_socket_axes_only() {
        use crate::render_buffer::{activity, facing, visual_action};

        let mut sim = Sim::new_with_lot(20, 20);
        let agent_position = Position { x: 3.25, y: 4.5 };
        let chair_position = Position { x: 11.5, y: 13.25 };
        let (agent, _, _, _) = spawn_shipped_reader(&mut sim, chair_position, agent_position);
        let before_hash = sim.world_hash();
        let before_save = sim.save_snapshot();

        sim.sync_render_buffer();

        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (visual_action::READ, facing::POSITIVE_X, activity::READING)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (chair_position.x, chair_position.y),
                (chair_position.x, chair_position.y),
            ),
            "a first projected sample seeds both interpolation endpoints at the exact socket"
        );
        assert_eq!(
            sim.world().get::<Position>(agent).copied(),
            Some(agent_position),
            "seated presentation must not move the pathing component"
        );
        assert_eq!(sim.world_hash(), before_hash);
        assert_eq!(sim.save_snapshot(), before_save);
    }

    #[test]
    fn every_compiled_socket_facing_maps_to_its_append_only_render_code() {
        use crate::render_buffer::facing;

        for (compiled, expected) in [
            (
                terri_data::CompiledSocketFacing::PositiveX,
                facing::POSITIVE_X,
            ),
            (
                terri_data::CompiledSocketFacing::NegativeX,
                facing::NEGATIVE_X,
            ),
            (
                terri_data::CompiledSocketFacing::PositiveY,
                facing::POSITIVE_Y,
            ),
            (
                terri_data::CompiledSocketFacing::NegativeY,
                facing::NEGATIVE_Y,
            ),
        ] {
            let mut sim = Sim::new_with_lot(16, 16);
            let (agent, target, _, _) = spawn_shipped_reader(
                &mut sim,
                Position { x: 8.0, y: 8.0 },
                Position { x: 2.0, y: 2.0 },
            );
            sim.world_mut()
                .get_mut::<crate::ResolvedActionSockets>(target)
                .expect("dynamic reading chair owns its default socket")
                .0[0]
                .facing = compiled;

            sim.sync_render_buffer();
            assert_eq!(projection_of(sim.render_buffer(), agent).1, expected);
        }
    }

    #[test]
    fn reading_projection_fails_closed_for_each_required_component_and_identity_near_miss() {
        use crate::render_buffer::{facing, visual_action};
        use crate::ResolvedActionSockets;
        use terri_core::{StepWork, Target};

        let shipped = terri_data::pack();
        let shipped_chair = shipped.find("reading_chair").expect("shipped chair");
        let mut chair_definition = shipped.object(shipped_chair).clone();
        let settle = chair_definition
            .interactions
            .iter()
            .position(|interaction| interaction.id == "settle_in")
            .expect("shipped settle_in") as u32;
        let mut alternate_read_interaction = chair_definition.interactions[settle as usize].clone();
        alternate_read_interaction.id = "alternate_read".to_string();
        let alternate_read = chair_definition.interactions.len() as u32;
        chair_definition
            .interactions
            .push(alternate_read_interaction);
        let mut tag_only_interaction = chair_definition.interactions[settle as usize].clone();
        tag_only_interaction.id = "tag_only".to_string();
        tag_only_interaction.visual = None;
        assert!(tag_only_interaction.tags.iter().any(|tag| tag == "reading"));
        let tag_only = chair_definition.interactions.len() as u32;
        chair_definition.interactions.push(tag_only_interaction);
        let fridge_definition = shipped
            .object(shipped.find("fridge").expect("shipped fridge"))
            .clone();
        let pack = crate::test_content::pack(vec![chair_definition, fridge_definition]);
        let chair = pack.find("reading_chair").expect("fixture chair");
        let fridge = pack.find("fridge").expect("fixture fridge");
        let mut sim = crate::test_content::sim_with(24, 24, pack);
        let valid_target = sim.spawn_object(Position { x: 12.0, y: 12.0 }, chair);
        let valid_sockets = sim
            .world()
            .get::<ResolvedActionSockets>(valid_target)
            .expect("valid target has sockets")
            .clone();
        let missing_smart_object = sim
            .world_mut()
            .spawn((Position { x: 12.0, y: 12.0 }, valid_sockets.clone()))
            .id();
        let missing_position = sim
            .world_mut()
            .spawn((SmartObject(chair), valid_sockets.clone()))
            .id();
        let missing_sockets = sim
            .world_mut()
            .spawn((Position { x: 12.0, y: 12.0 }, SmartObject(chair)))
            .id();

        let spawn_agent = |sim: &mut Sim| {
            sim.world_mut()
                .spawn((Agent, Position { x: 4.0, y: 5.0 }))
                .id()
        };
        let missing_eating = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(missing_eating).insert(Target {
            object: valid_target,
            interaction: settle,
        });
        let missing_target = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(missing_target).insert(Eating {
            object: chair,
            interaction: settle,
            remaining_ticks: 10,
        });
        let missing_agent = sim
            .world_mut()
            .spawn((
                Position { x: 4.0, y: 5.0 },
                Eating {
                    object: chair,
                    interaction: settle,
                    remaining_ticks: 10,
                },
                Target {
                    object: valid_target,
                    interaction: settle,
                },
            ))
            .id();
        let target_without_smart_object = spawn_agent(&mut sim);
        let target_without_position = spawn_agent(&mut sim);
        let target_without_sockets = spawn_agent(&mut sim);
        for (agent, object) in [
            (target_without_smart_object, missing_smart_object),
            (target_without_position, missing_position),
            (target_without_sockets, missing_sockets),
        ] {
            sim.world_mut().entity_mut(agent).insert((
                Eating {
                    object: chair,
                    interaction: settle,
                    remaining_ticks: 10,
                },
                Target {
                    object,
                    interaction: settle,
                },
            ));
        }
        let mismatched_object = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(mismatched_object).insert((
            Eating {
                object: fridge,
                interaction: settle,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: settle,
            },
        ));
        let mismatched_interaction = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(mismatched_interaction).insert((
            Eating {
                object: chair,
                interaction: settle,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: alternate_read,
            },
        ));
        let out_of_range_interaction = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(out_of_range_interaction)
            .insert((
                Eating {
                    object: chair,
                    interaction: 99,
                    remaining_ticks: 10,
                },
                Target {
                    object: valid_target,
                    interaction: 99,
                },
            ));
        let tag_without_visual = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(tag_without_visual).insert((
            Eating {
                object: chair,
                interaction: tag_only,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: tag_only,
            },
        ));
        let ambiguous_step_work = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(ambiguous_step_work).insert((
            Eating {
                object: chair,
                interaction: settle,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: settle,
            },
            StepWork {
                remaining_ticks: 10,
            },
        ));
        sim.sync_render_buffer();
        for (entity, description) in [
            (missing_eating, "missing Eating"),
            (missing_target, "missing Target"),
            (missing_agent, "missing Agent"),
            (target_without_smart_object, "target missing SmartObject"),
            (target_without_position, "target missing Position"),
            (target_without_sockets, "target missing socket carrier"),
            (mismatched_object, "mismatched object definition"),
            (mismatched_interaction, "mismatched interaction"),
            (out_of_range_interaction, "out-of-range interaction"),
            (tag_without_visual, "reading tag without authored visual"),
            (ambiguous_step_work, "Eating combined with StepWork"),
        ] {
            let (action, direction, _) = projection_of(sim.render_buffer(), entity);
            assert_eq!(
                (action, direction),
                (visual_action::NONE, facing::NONE),
                "{description} must fail closed"
            );
        }
    }

    #[test]
    fn reading_entry_continuation_and_exit_reseed_both_interpolation_axes_and_samples() {
        use terri_core::Target;

        let mut sim = Sim::new_with_lot(20, 20);
        let chair = terri_data::pack()
            .find("reading_chair")
            .expect("shipped chair");
        let settle = shipped_interaction_index(chair, "settle_in");
        let chair_position = Position { x: 12.5, y: 14.25 };
        let agent_position = Position { x: 3.0, y: 5.5 };
        let target = sim.spawn_object(chair_position, chair);
        let agent = sim.world_mut().spawn((Agent, agent_position)).id();

        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (agent_position.x, agent_position.y),
                (agent_position.x, agent_position.y),
            )
        );

        sim.world_mut().entity_mut(agent).insert((
            Eating {
                object: chair,
                interaction: settle,
                remaining_ticks: 10,
            },
            Target {
                object: target,
                interaction: settle,
            },
        ));
        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (chair_position.x, chair_position.y),
                (chair_position.x, chair_position.y),
            ),
            "entry must not interpolate from the pathing tile through the chair"
        );

        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (chair_position.x, chair_position.y),
                (chair_position.x, chair_position.y),
            ),
            "continued reading remains planted at the same socket"
        );

        sim.world_mut()
            .entity_mut(agent)
            .remove::<(Eating, Target)>();
        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (agent_position.x, agent_position.y),
                (agent_position.x, agent_position.y),
            ),
            "exit must not interpolate backward through the chair"
        );
    }

    #[test]
    fn paused_reading_entry_and_cancel_still_reseed_both_position_samples() {
        use terri_core::{CommandQueue, Intent, IntentQueue, SimCommand, Target};

        let mut sim = Sim::new_with_lot(20, 20);
        let chair = terri_data::pack()
            .find("reading_chair")
            .expect("shipped chair");
        let settle = shipped_interaction_index(chair, "settle_in");
        let chair_position = Position { x: 13.25, y: 12.75 };
        let agent_position = Position { x: 2.5, y: 4.25 };
        let target = sim.spawn_object(chair_position, chair);
        let agent = sim.world_mut().spawn((Agent, agent_position)).id();
        sim.sync_render_buffer();

        sim.world_mut().entity_mut(agent).insert((
            Eating {
                object: chair,
                interaction: settle,
                remaining_ticks: 10,
            },
            Target {
                object: target,
                interaction: settle,
            },
            IntentQueue::from_intents(vec![Intent {
                cleanup: None,
                chore: None,
                object: target,
                interaction: settle,
            }]),
        ));
        sim.sync_render_buffer_after_commands();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (chair_position.x, chair_position.y),
                (chair_position.x, chair_position.y),
            ),
            "a paused command may enter projection without advancing an ordinary sample"
        );

        sim.world_mut()
            .resource_mut::<CommandQueue>()
            .push(SimCommand::CancelIntents {
                agent: agent.index_u32(),
            });
        assert_eq!(
            sim.world().resource::<CommandQueue>().len(),
            1,
            "the cancellation must be staged before the paused drain"
        );
        let tick_before_cancel = sim.world().resource::<terri_core::SimClock>().tick;
        sim.flush_commands();
        sim.sync_render_buffer_after_commands();
        assert!(sim.world().resource::<CommandQueue>().is_empty());
        assert_eq!(
            sim.world().resource::<terri_core::SimClock>().tick,
            tick_before_cancel,
            "the paused cancellation route must not advance simulation time"
        );
        assert!(sim.world().get::<Eating>(agent).is_none());
        assert!(sim.world().get::<Target>(agent).is_none());
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent),
            (
                (agent_position.x, agent_position.y),
                (agent_position.x, agent_position.y),
            ),
            "paused cancellation must snap both samples back to the ECS position"
        );
    }

    #[test]
    fn reading_requires_each_compiled_visual_field_and_an_in_range_socket_index() {
        use crate::render_buffer::{facing, visual_action};

        for (description, mutate) in [
            (
                "action",
                (|visual: &mut terri_data::CompiledVisual| {
                    visual.action = terri_data::CompiledVisualAction::Eat;
                }) as fn(&mut terri_data::CompiledVisual),
            ),
            ("anchor", |visual: &mut terri_data::CompiledVisual| {
                visual.anchor = terri_data::CompiledVisualAnchor::Object;
            }),
            ("facing", |visual: &mut terri_data::CompiledVisual| {
                visual.facing = terri_data::CompiledVisualFacing::TowardAnchor;
            }),
            (
                "missing socket",
                |visual: &mut terri_data::CompiledVisual| {
                    visual.socket = None;
                },
            ),
            (
                "out-of-range socket",
                |visual: &mut terri_data::CompiledVisual| {
                    visual.socket = Some(99);
                },
            ),
        ] {
            let shipped = terri_data::pack();
            let chair = shipped.find("reading_chair").expect("shipped chair");
            let mut definition = shipped.object(chair).clone();
            let settle = definition
                .interactions
                .iter_mut()
                .find(|interaction| interaction.id == "settle_in")
                .expect("shipped settle_in");
            mutate(settle.visual.as_mut().expect("shipped read visual"));
            let pack = crate::test_content::pack(vec![definition]);
            let mut sim = crate::test_content::sim_with(16, 16, pack);
            let (agent, _, _, _) = spawn_shipped_reader(
                &mut sim,
                Position { x: 9.0, y: 10.0 },
                Position { x: 2.0, y: 3.0 },
            );

            sim.sync_render_buffer();
            let (action, direction, _) = projection_of(sim.render_buffer(), agent);
            assert_eq!(
                (action, direction),
                (visual_action::NONE, facing::NONE),
                "a malformed compiled {description} must fail closed"
            );
        }
    }

    #[test]
    fn reading_uses_the_exact_target_entity_when_two_identical_chairs_exist() {
        let mut sim = Sim::new_with_lot(24, 24);
        let chair = terri_data::pack()
            .find("reading_chair")
            .expect("shipped chair");
        let settle = shipped_interaction_index(chair, "settle_in");
        let _decoy = sim.spawn_object(Position { x: 3.0, y: 4.0 }, chair);
        let exact = sim.spawn_object(Position { x: 17.25, y: 18.5 }, chair);
        let agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 8.0, y: 8.0 },
                Eating {
                    object: chair,
                    interaction: settle,
                    remaining_ticks: 10,
                },
                terri_core::Target {
                    object: exact,
                    interaction: settle,
                },
            ))
            .id();

        sim.sync_render_buffer();
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent).0,
            (17.25, 18.5),
            "definition equality must not substitute a different chair's socket"
        );
    }

    /// **Both talkers carry the pair, and nobody else carries anything.**
    ///
    /// The simulation keeps one conversation record and hangs it on whoever
    /// started the talk, but the shell picks which row speaks for a
    /// conversation by its own rule, and that rule has no reason to land on
    /// the initiator. Filling only the initiator's row would leave the audio
    /// silently unable to find the clips about half the time - silently,
    /// because a missing sentinel reads as "not talking" rather than as an
    /// error, so the conversation would simply play nothing.
    #[test]
    fn both_sides_of_a_conversation_carry_the_same_voice_pair() {
        use crate::render_buffer::NO_VOICE_CLIP;
        use terri_core::{ConversationVoice, Reserved, Socialising};

        let pack = crate::test_content::pack_with_social(
            Vec::new(),
            vec![authored_talk_interaction("chat")],
            crate::test_content::tuning(),
        );
        let mut sim = crate::test_content::sim_with(20, 20, pack);

        let initiator = sim
            .world_mut()
            .spawn((Agent, Position { x: 3.0, y: 4.0 }))
            .id();
        let partner = sim
            .world_mut()
            .spawn((Agent, Position { x: 4.0, y: 4.0 }, Reserved))
            .id();
        // A bystander, to prove the columns are about being in a conversation
        // rather than about being a sim.
        let bystander = sim
            .world_mut()
            .spawn((Agent, Position { x: 9.0, y: 9.0 }))
            .id();

        sim.world_mut().entity_mut(initiator).insert((
            Socialising {
                interaction: 0,
                partner,
                remaining_ticks: 10,
            },
            // Distinct from each other and from any row index, so a column
            // read off the wrong place cannot coincidentally match.
            ConversationVoice {
                first: 7,
                second: 3,
            },
        ));

        sim.sync_render_buffer();
        let buffer = sim.render_buffer();
        let row_of = |entity: Entity| {
            buffer
                .ids
                .iter()
                .position(|id| *id == entity.index_u32())
                .expect("every live entity has a row")
        };

        for (entity, who) in [(initiator, "the initiator"), (partner, "the partner")] {
            let row = row_of(entity);
            assert_eq!(
                (buffer.voice_firsts[row], buffer.voice_seconds[row]),
                (7, 3),
                "{who} must carry the conversation's clip pair, in order"
            );
        }

        let idle = row_of(bystander);
        assert_eq!(
            (buffer.voice_firsts[idle], buffer.voice_seconds[idle]),
            (NO_VOICE_CLIP, NO_VOICE_CLIP),
            "a sim who is not talking must carry no clips"
        );
    }

    fn conversation_identity(buffer: &super::RenderBuffer, entity: Entity) -> (u32, u32, u32) {
        let row = buffer
            .ids
            .iter()
            .position(|id| *id == entity.index_u32())
            .unwrap();
        (
            buffer.conversation_owners[row],
            buffer.conversation_end_lows[row],
            buffer.conversation_end_highs[row],
        )
    }

    #[test]
    fn conversation_identity_names_the_initiator_on_both_rows() {
        use terri_core::{ConversationVoice, Reserved, SimClock, Socialising};
        let pack = crate::test_content::pack_with_social(
            Vec::new(),
            vec![authored_talk_interaction("chat")],
            crate::test_content::tuning(),
        );
        let mut sim = crate::test_content::sim_with(20, 20, pack);
        let initiator = sim
            .world_mut()
            .spawn((Agent, SimId(101), Position { x: 3.0, y: 4.0 }))
            .id();
        let partner = sim
            .world_mut()
            .spawn((Agent, SimId(3), Position { x: 4.0, y: 4.0 }, Reserved))
            .id();
        let idle = sim
            .world_mut()
            .spawn((Agent, SimId(32), Position { x: 9.0, y: 9.0 }))
            .id();
        sim.world_mut().resource_mut::<SimClock>().tick = 0x0020_0001_ffff_fffc;
        sim.world_mut().entity_mut(initiator).insert((
            Socialising {
                interaction: 0,
                partner,
                remaining_ticks: 10,
            },
            ConversationVoice {
                first: 7,
                second: 3,
            },
        ));

        sim.sync_render_buffer();

        let buffer = sim.render_buffer();
        assert_eq!(
            conversation_identity(buffer, initiator),
            (101, 6, 0x0020_0002)
        );
        assert_eq!(
            conversation_identity(buffer, partner),
            (101, 6, 0x0020_0002)
        );
        assert_eq!(conversation_identity(buffer, idle), (u32::MAX, 0, 0));
        assert_eq!(buffer.conversation_owners.len(), buffer.count);
        assert_eq!(buffer.conversation_end_lows.len(), buffer.count);
        assert_eq!(buffer.conversation_end_highs.len(), buffer.count);
    }

    fn conversation_projection_fixture() -> Sim {
        let pack = crate::test_content::pack_with_voice(
            Vec::new(),
            vec![authored_talk_interaction("chat")],
            crate::test_content::tuning(),
            &[25, 30],
        );
        let mut sim = crate::test_content::sim_with(20, 20, pack);
        sim.world_mut()
            .insert_resource(terri_core::SimIdAllocator::resumed(102));
        sim.world_mut().resource_mut::<terri_core::SimClock>().tick = 100;
        sim
    }

    fn spawn_projection_conversation(sim: &mut Sim, ids: (u32, u32), y: f32) -> (Entity, Entity) {
        use terri_core::{ConversationVoice, Reserved, SelfPreservation, Socialising};
        let initiator = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(ids.0),
                Position { x: 3.0, y },
                Needs::all_at(100.0),
                SelfPreservation(50),
            ))
            .id();
        let partner = sim
            .world_mut()
            .spawn((
                Agent,
                SimId(ids.1),
                Position { x: 4.0, y },
                Reserved,
                Needs::all_at(100.0),
                SelfPreservation(50),
            ))
            .id();
        sim.world_mut().entity_mut(initiator).insert((
            Target {
                object: partner,
                interaction: 0,
            },
            Socialising {
                interaction: 0,
                partner,
                remaining_ticks: 8,
            },
            ConversationVoice {
                first: 0,
                second: 1,
            },
        ));
        (initiator, partner)
    }

    #[test]
    fn conversation_identity_is_stable_until_the_same_clips_restart() {
        let mut sim = conversation_projection_fixture();
        let (initiator, partner) = spawn_projection_conversation(&mut sim, (101, 3), 4.0);
        sim.sync_render_buffer();
        assert_eq!(
            conversation_identity(sim.render_buffer(), initiator),
            (101, 108, 0)
        );
        for _ in 0..2 {
            sim.tick();
            sim.sync_render_buffer();
            assert_eq!(
                conversation_identity(sim.render_buffer(), initiator),
                (101, 108, 0)
            );
            assert_eq!(
                conversation_identity(sim.render_buffer(), partner),
                (101, 108, 0)
            );
        }
        // The same two Sims start another instance with the same clips.
        sim.world_mut()
            .get_mut::<terri_core::Socialising>(initiator)
            .unwrap()
            .remaining_ticks = 8;
        sim.sync_render_buffer();
        assert_eq!(
            conversation_identity(sim.render_buffer(), initiator),
            (101, 110, 0)
        );
        assert_eq!(
            conversation_identity(sim.render_buffer(), partner),
            (101, 110, 0)
        );
    }

    #[test]
    fn conversation_identity_separates_simultaneous_pairs_and_clears_old_rows() {
        let mut sim = conversation_projection_fixture();
        let (a, b) = spawn_projection_conversation(&mut sim, (31, 4), 4.0);
        let (c, d) = spawn_projection_conversation(&mut sim, (32, 5), 8.0);
        sim.sync_render_buffer();
        for entity in [a, b] {
            assert_eq!(
                conversation_identity(sim.render_buffer(), entity),
                (31, 108, 0)
            );
        }
        for entity in [c, d] {
            assert_eq!(
                conversation_identity(sim.render_buffer(), entity),
                (32, 108, 0)
            );
        }
        sim.world_mut()
            .entity_mut(a)
            .remove::<terri_core::Socialising>();
        sim.sync_render_buffer();
        for entity in [a, b] {
            assert_eq!(
                conversation_identity(sim.render_buffer(), entity),
                (u32::MAX, 0, 0)
            );
        }
        for entity in [c, d] {
            assert_eq!(
                conversation_identity(sim.render_buffer(), entity),
                (32, 108, 0)
            );
        }
        sim.world_mut().despawn(a);
        sim.sync_render_buffer();
        let buffer = sim.render_buffer();
        assert_eq!(buffer.count, 3);
        assert_eq!(buffer.conversation_owners.len(), 3);
        assert_eq!(buffer.conversation_end_lows.len(), 3);
        assert_eq!(buffer.conversation_end_highs.len(), 3);
        assert_eq!(conversation_identity(buffer, c), (32, 108, 0));
        assert_eq!(conversation_identity(buffer, d), (32, 108, 0));
    }

    #[test]
    fn conversation_identity_wraps_the_completion_token_without_losing_the_owner() {
        let mut sim = conversation_projection_fixture();
        let (initiator, partner) = spawn_projection_conversation(&mut sim, (101, 3), 4.0);
        sim.world_mut().resource_mut::<terri_core::SimClock>().tick = u64::MAX - 7;
        sim.sync_render_buffer();
        assert_eq!(
            conversation_identity(sim.render_buffer(), initiator),
            (101, 0, 0)
        );
        assert_eq!(
            conversation_identity(sim.render_buffer(), partner),
            (101, 0, 0)
        );
    }

    #[test]
    fn conversation_identity_survives_save_without_mutating_world_or_rng() {
        let mut sim = conversation_projection_fixture();
        let (initiator, partner) = spawn_projection_conversation(&mut sim, (101, 3), 4.0);
        let saved = sim.save_snapshot_v28();
        let hash = sim.world_hash();
        let rng = sim.world().resource::<terri_core::SimRng>().clone();
        sim.sync_render_buffer();
        sim.sync_render_buffer_after_commands();
        assert_eq!(sim.save_snapshot_v28(), saved);
        assert_eq!(sim.world_hash(), hash);
        assert_eq!(*sim.world().resource::<terri_core::SimRng>(), rng);

        let mut loaded = conversation_projection_fixture();
        loaded
            .load_snapshot_v28(saved.clone())
            .expect("the voiced conversation is valid save state");
        assert_eq!(loaded.save_snapshot_v28(), saved);
        assert_eq!(loaded.world_hash(), hash);
        assert_eq!(*loaded.world().resource::<terri_core::SimRng>(), rng);
        assert_eq!(
            conversation_identity(loaded.render_buffer(), initiator),
            (101, 108, 0)
        );
        assert_eq!(
            conversation_identity(loaded.render_buffer(), partner),
            (101, 108, 0)
        );
    }

    #[test]
    fn conversation_visual_and_position_retain_precedence_over_valid_reading() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Reserved, Socialising};

        let shipped = terri_data::pack();
        let chair = shipped.find("reading_chair").expect("shipped chair");
        let pack = crate::test_content::pack_with_social(
            vec![shipped.object(chair).clone()],
            vec![authored_talk_interaction("chat")],
            crate::test_content::tuning(),
        );
        let mut sim = crate::test_content::sim_with(20, 20, pack);
        let agent_position = Position { x: 3.0, y: 4.0 };
        let (agent, _, _, _) =
            spawn_shipped_reader(&mut sim, Position { x: 14.0, y: 15.0 }, agent_position);
        let partner = sim
            .world_mut()
            .spawn((Agent, Position { x: 5.0, y: 4.0 }, Reserved))
            .id();
        sim.world_mut().entity_mut(agent).insert(Socialising {
            interaction: 0,
            partner,
            remaining_ticks: 10,
        });

        sim.sync_render_buffer();
        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (visual_action::TALK, facing::POSITIVE_X, activity::TALKING)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent).0,
            (agent_position.x, agent_position.y),
            "talk precedence must keep the body at its ordinary conversation position"
        );
    }

    #[test]
    fn conversation_visual_retains_precedence_over_valid_standing_reading() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Reserved, Socialising};

        let shipped = terri_data::pack();
        let bookshelf = shipped.find("bookshelf").expect("shipped bookshelf");
        let pack = crate::test_content::pack_with_social(
            vec![shipped.object(bookshelf).clone()],
            vec![authored_talk_interaction("chat")],
            crate::test_content::tuning(),
        );
        let mut sim = crate::test_content::sim_with(20, 20, pack);
        let agent_position = Position { x: 3.0, y: 4.0 };
        let (agent, _, _, _) =
            spawn_shipped_standing_reader(&mut sim, Position { x: 14.0, y: 15.0 }, agent_position);
        let partner = sim
            .world_mut()
            .spawn((Agent, Position { x: 5.0, y: 4.0 }, Reserved))
            .id();
        sim.world_mut().entity_mut(agent).insert(Socialising {
            interaction: 0,
            partner,
            remaining_ticks: 10,
        });

        sim.sync_render_buffer();
        assert_eq!(
            projection_of(sim.render_buffer(), agent),
            (visual_action::TALK, facing::POSITIVE_X, activity::TALKING)
        );
        assert_eq!(
            displayed_position_of(sim.render_buffer(), agent).0,
            (agent_position.x, agent_position.y),
            "talk precedence must keep a would-be standing reader on the ordinary tile"
        );
    }

    #[test]
    fn shipped_snack_projects_eat_toward_the_exact_object_in_all_four_directions() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::Target;

        let pack = terri_data::pack();
        let fridge = pack.find("fridge").expect("shipped fridge");
        let snack = shipped_interaction_index(fridge, "grab_snack");
        let mut sim = Sim::new_with_lot(16, 16);
        let target = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 8.0 }, SmartObject(fridge)))
            .id();

        let cases = [
            ((6.0, 8.0), facing::POSITIVE_X),
            ((10.0, 8.0), facing::NEGATIVE_X),
            ((8.0, 6.0), facing::POSITIVE_Y),
            ((8.0, 10.0), facing::NEGATIVE_Y),
        ];
        let mut agents = Vec::new();
        for ((x, y), expected_facing) in cases {
            let agent = sim
                .world_mut()
                .spawn((
                    Agent,
                    Position { x, y },
                    Eating {
                        object: fridge,
                        interaction: snack,
                        remaining_ticks: 10,
                    },
                    Target {
                        object: target,
                        interaction: snack,
                    },
                ))
                .id();
            agents.push((agent, expected_facing));
        }

        let before_hash = sim.world_hash();
        let before_save = sim.save_snapshot();
        sim.sync_render_buffer();
        let buffer = sim.render_buffer();
        for (agent, expected_facing) in agents {
            assert_eq!(
                projection_of(buffer, agent),
                (visual_action::EAT, expected_facing, activity::EATING)
            );
        }
        assert_eq!(
            sim.world_hash(),
            before_hash,
            "presentation sync must not enter the deterministic world digest"
        );
        assert_eq!(
            sim.save_snapshot(),
            before_save,
            "presentation sync must not add or rewrite Save V1 state"
        );
    }

    #[test]
    fn every_shipped_interaction_projects_its_exact_activity_and_supported_body_pose() {
        use crate::render_buffer::{activity, visual_action};
        use terri_core::Target;

        let pack = terri_data::pack();
        let cases = [
            ("fridge", "grab_snack", activity::EATING, visual_action::EAT),
            ("bed", "sleep", activity::SLEEPING, visual_action::SLEEP),
            (
                "shower",
                "take_shower",
                activity::SHOWERING,
                visual_action::NONE,
            ),
            (
                "toilet",
                "relieve_self",
                activity::USING_TOILET,
                visual_action::USE_TOILET,
            ),
            (
                "television",
                "watch_tv",
                activity::WATCHING_TV,
                visual_action::WATCH,
            ),
            ("sofa", "lounge", activity::SITTING, visual_action::SIT),
            (
                "sink",
                "wash_hands",
                activity::WASHING_HANDS,
                visual_action::WASH_HANDS,
            ),
            (
                "bookshelf",
                "read",
                activity::READING,
                visual_action::STANDING_READ,
            ),
            (
                "kitchen_sink",
                "wash_up",
                activity::WASHING_HANDS,
                visual_action::WASH_HANDS,
            ),
            (
                "long_sofa",
                "stretch_out",
                activity::LOUNGING,
                visual_action::NONE,
            ),
            (
                "armchair",
                "take_the_chair",
                activity::SITTING,
                visual_action::SIT,
            ),
            (
                "radio",
                "listen",
                activity::LISTENING_RADIO,
                visual_action::WATCH,
            ),
            (
                "double_bed",
                "sleep_properly",
                activity::SLEEPING,
                visual_action::SLEEP,
            ),
            (
                "moving_box",
                "use_exercise_bike",
                activity::EXERCISING,
                visual_action::EXERCISE,
            ),
            (
                "desk",
                "attend_correspondence",
                activity::CORRESPONDENCE,
                visual_action::NONE,
            ),
            (
                "reading_chair",
                "settle_in",
                activity::READING,
                visual_action::READ,
            ),
            (
                "reference_shelf",
                "watch_fish",
                activity::WATCHING_FISH,
                visual_action::WATCH,
            ),
            ("bathtub", "soak", activity::BATHING, visual_action::BATHE),
            (
                "reading_chair",
                "sit",
                activity::SITTING,
                visual_action::SIT,
            ),
            ("chair", "sit", activity::SITTING, visual_action::SIT),
            ("desk_chair", "sit", activity::SITTING, visual_action::SIT),
            ("long_sofa", "sit", activity::SITTING, visual_action::SIT),
            ("long_sofa", "read", activity::READING, visual_action::READ),
            ("armchair", "read", activity::READING, visual_action::READ),
            ("chair", "read", activity::READING, visual_action::READ),
            ("desk_chair", "read", activity::READING, visual_action::READ),
            ("sofa", "read", activity::READING, visual_action::READ),
            (
                "dining_table",
                "sit_properly",
                activity::SITTING,
                visual_action::NONE,
            ),
            ("pool_lounger", "sit", activity::SITTING, visual_action::SIT),
        ];
        assert_eq!(
            pack.objects
                .iter()
                .flat_map(|object| &object.interactions)
                .filter(|action| action.activity.is_some())
                .count(),
            cases.len(),
            "every authored ordinary presentation needs an activity and icon review; recipe-only rows use their stages"
        );
        let mut sim = Sim::new_with_lot(64, 64);
        let mut agents = Vec::new();
        for (offset, (object_id, interaction_id, expected_activity, expected_action)) in
            cases.into_iter().enumerate()
        {
            let definition = pack.find(object_id).expect("shipped object");
            let interaction = shipped_interaction_index(definition, interaction_id);
            assert!(
                pack.object(definition).interactions[interaction as usize]
                    .activity
                    .is_some(),
                "{object_id}/{interaction_id} needs authored activity metadata"
            );
            let position = Position {
                x: 3.0 + offset as f32 * 3.0,
                y: 8.0,
            };
            let target = sim.spawn_object(position, definition);
            let agent = sim
                .world_mut()
                .spawn((
                    Agent,
                    Position {
                        x: position.x - 1.0,
                        y: position.y,
                    },
                    Eating {
                        object: definition,
                        interaction,
                        remaining_ticks: 10,
                    },
                    Target {
                        object: target,
                        interaction,
                    },
                ))
                .id();
            if pack.object(definition).interactions[interaction as usize].seat_use
                != terri_data::SeatUse::Exclusive
            {
                sim.world_mut()
                    .entity_mut(target)
                    .insert(terri_core::Reserved);
                crate::seating::install(
                    sim.world_mut(),
                    agent,
                    target,
                    0,
                    pack.object(definition).interactions[interaction as usize].seat_use
                        == terri_data::SeatUse::All,
                );
            }
            agents.push((
                agent,
                object_id,
                interaction_id,
                expected_activity,
                expected_action,
            ));
        }
        let before = sim.save_snapshot_v5();
        let before_hash = sim.world_hash();
        sim.sync_render_buffer();
        for (agent, object_id, interaction_id, expected_activity, expected_action) in agents {
            let (action, _, activity) = projection_of(sim.render_buffer(), agent);
            assert_eq!(
                (activity, action),
                (expected_activity, expected_action),
                "{object_id}/{interaction_id}"
            );
        }
        assert_eq!(
            sim.save_snapshot_v5(),
            before,
            "activity projection must not change saves"
        );
        assert_eq!(
            sim.world_hash(),
            before_hash,
            "activity projection must not change simulation state"
        );
    }

    #[test]
    fn rectangular_object_eat_facing_pins_every_footprint_centre_operator() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Footprint, Target};

        let shipped = terri_data::pack();
        let shipped_fridge = shipped.find("fridge").expect("shipped fridge");
        let mut fridge_definition = shipped.object(shipped_fridge).clone();
        fridge_definition.footprint = Footprint { width: 3, depth: 2 };
        let pack = crate::test_content::pack(vec![fridge_definition]);
        let fridge = pack.find("fridge").expect("fixture fridge");
        let snack = pack
            .object(fridge)
            .interactions
            .iter()
            .position(|interaction| interaction.id == "grab_snack")
            .expect("fixture snack interaction") as u32;

        let mut sim = crate::test_content::sim_with(20, 20, pack);
        let target = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 8.0 }, SmartObject(fridge)))
            .id();

        // The correct centre is (9.0, 8.5). Each position sits between that
        // point and one family of arithmetic mutants, so checking only a
        // convenient cardinal approach cannot let a wrong formula survive.
        let cases = [
            ((9.2, 8.4), facing::NEGATIVE_X),
            ((8.9, 8.0), facing::POSITIVE_Y),
            ((8.9, 9.0), facing::NEGATIVE_Y),
        ];
        let mut agents = Vec::new();
        for ((x, y), expected_facing) in cases {
            let agent = sim
                .world_mut()
                .spawn((
                    Agent,
                    Position { x, y },
                    Eating {
                        object: fridge,
                        interaction: snack,
                        remaining_ticks: 10,
                    },
                    Target {
                        object: target,
                        interaction: snack,
                    },
                ))
                .id();
            agents.push((agent, expected_facing));
        }

        sim.sync_render_buffer();
        for (agent, expected_facing) in agents {
            assert_eq!(
                projection_of(sim.render_buffer(), agent),
                (visual_action::EAT, expected_facing, activity::EATING)
            );
        }
    }

    #[test]
    fn terminal_dinner_projects_eat_and_fork_activity_from_the_exact_station() {
        use crate::render_buffer::{activity, facing, visual_action};
        use crate::systems::chain::CHAIN_STEP;
        use terri_core::{ChainState, StepWork, Target};

        let pack = terri_data::pack();
        let chain_index = pack
            .chains
            .iter()
            .position(|chain| chain.id == "cook_dinner")
            .expect("shipped dinner chain") as u32;
        let terminal_step = pack.chains[chain_index as usize].steps.len() as u32 - 1;
        let role = pack.chains[chain_index as usize].steps[terminal_step as usize].role;
        let station = pack
            .objects
            .iter()
            .position(|object| object.id == "dining_table")
            .map(|index| terri_data::ObjectDefId(index as u32))
            .expect("shipped dining table");
        assert_eq!(pack.object(station).footprint.width, 2);
        assert!(pack.object(station).roles.contains(&role));

        let mut sim = Sim::new_with_lot(24, 24);
        let decoy_definition = station;
        assert!(pack.object(decoy_definition).roles.contains(&role));
        let _decoy = sim
            .world_mut()
            .spawn((Position { x: 1.0, y: 8.0 }, SmartObject(decoy_definition)))
            .id();
        let exact_station = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 8.0 }, SmartObject(station)))
            .id();

        let cases = [
            ((6.0, 8.0), facing::POSITIVE_X),
            ((11.0, 8.0), facing::NEGATIVE_X),
            ((8.5, 6.0), facing::POSITIVE_Y),
            ((8.5, 10.0), facing::NEGATIVE_Y),
            // From this point the placement origin is y-dominant, while the
            // 2 by 1 footprint centre is x-dominant. This row therefore pins
            // the centre calculation rather than merely a direction.
            ((7.8, 7.6), facing::POSITIVE_X),
        ];
        let mut agents = Vec::new();
        for ((x, y), expected_facing) in cases {
            let agent = sim
                .world_mut()
                .spawn((
                    Agent,
                    Position { x, y },
                    ChainState {
                        chain: chain_index,
                        step: terminal_step,
                        fumble_scale: 1.0,
                    },
                    StepWork {
                        remaining_ticks: 10,
                    },
                    Target {
                        object: exact_station,
                        interaction: CHAIN_STEP,
                    },
                ))
                .id();
            agents.push((agent, expected_facing));
        }

        let before_hash = sim.world_hash();
        let before_save = sim.save_snapshot();
        sim.sync_render_buffer();
        let buffer = sim.render_buffer();
        for (agent, expected_facing) in agents {
            assert_eq!(
                projection_of(buffer, agent),
                (visual_action::EAT, expected_facing, activity::EATING),
                "terminal dinner needs both the authored body pose and the fork bubble"
            );
        }
        assert_eq!(sim.world_hash(), before_hash);
        assert_eq!(sim.save_snapshot(), before_save);
    }

    #[test]
    fn object_eat_projection_fails_closed_for_each_component_and_identity_near_miss() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{ChainState, StepWork, Target};

        let shipped = terri_data::pack();
        let shipped_fridge = shipped.find("fridge").expect("shipped fridge");
        let shipped_snack = shipped_interaction_index(shipped_fridge, "grab_snack");
        let mut fridge_definition = shipped.object(shipped_fridge).clone();
        let mut second_authored_snack =
            fridge_definition.interactions[shipped_snack as usize].clone();
        second_authored_snack.id = "second_authored_snack".to_string();
        second_authored_snack.label = "Second authored snack".to_string();
        fridge_definition.interactions.push(second_authored_snack);
        let shipped_bed = shipped.find("bed").expect("shipped bed");
        let mut unauthored_bed = shipped.object(shipped_bed).clone();
        unauthored_bed.interactions[0].visual = None;
        let pack = crate::test_content::pack(vec![fridge_definition, unauthored_bed]);
        let fridge = pack.find("fridge").expect("fixture fridge");
        let snack = shipped_snack;
        let second_snack = snack + 1;
        let bed = pack.find("bed").expect("fixture bed");
        let bed_interaction = 0;
        assert!(pack.object(bed).interactions[bed_interaction]
            .visual
            .is_none());

        let mut sim = crate::test_content::sim_with(16, 16, pack);
        let valid_target = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 8.0 }, SmartObject(fridge)))
            .id();
        let missing_object = sim.world_mut().spawn(Position { x: 8.0, y: 8.0 }).id();
        let missing_position = sim.world_mut().spawn(SmartObject(fridge)).id();
        let unauthored_target = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 8.0 }, SmartObject(bed)))
            .id();

        let spawn_agent = |sim: &mut Sim| {
            sim.world_mut()
                .spawn((Agent, Position { x: 6.0, y: 8.0 }))
                .id()
        };
        let missing_eating = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(missing_eating).insert(Target {
            object: valid_target,
            interaction: snack,
        });

        let missing_agent = sim
            .world_mut()
            .spawn((
                Position { x: 6.0, y: 8.0 },
                Eating {
                    object: fridge,
                    interaction: snack,
                    remaining_ticks: 10,
                },
                Target {
                    object: valid_target,
                    interaction: snack,
                },
            ))
            .id();

        let missing_target = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(missing_target).insert(Eating {
            object: fridge,
            interaction: snack,
            remaining_ticks: 10,
        });

        let mismatched_interaction = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(mismatched_interaction).insert((
            Eating {
                object: fridge,
                interaction: snack,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: second_snack,
            },
        ));

        let out_of_range_interaction = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(out_of_range_interaction)
            .insert((
                Eating {
                    object: fridge,
                    interaction: 99,
                    remaining_ticks: 10,
                },
                Target {
                    object: valid_target,
                    interaction: 99,
                },
            ));

        let mismatched_definition = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(mismatched_definition).insert((
            Eating {
                object: bed,
                interaction: snack,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: snack,
            },
        ));

        let no_smart_object = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(no_smart_object).insert((
            Eating {
                object: fridge,
                interaction: snack,
                remaining_ticks: 10,
            },
            Target {
                object: missing_object,
                interaction: snack,
            },
        ));

        let no_position = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(no_position).insert((
            Eating {
                object: fridge,
                interaction: snack,
                remaining_ticks: 10,
            },
            Target {
                object: missing_position,
                interaction: snack,
            },
        ));

        let unauthored = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(unauthored).insert((
            Eating {
                object: bed,
                interaction: bed_interaction as u32,
                remaining_ticks: 10,
            },
            Target {
                object: unauthored_target,
                interaction: bed_interaction as u32,
            },
        ));

        let ambiguous_action_state = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(ambiguous_action_state).insert((
            Eating {
                object: fridge,
                interaction: snack,
                remaining_ticks: 10,
            },
            Target {
                object: valid_target,
                interaction: snack,
            },
            ChainState {
                chain: 0,
                step: 0,
                fumble_scale: 1.0,
            },
            StepWork {
                remaining_ticks: 10,
            },
        ));

        sim.sync_render_buffer();
        for (entity, description) in [
            (missing_eating, "missing Eating"),
            (missing_agent, "missing Agent"),
            (missing_target, "missing Target"),
            (mismatched_interaction, "mismatched interaction"),
            (out_of_range_interaction, "out-of-range interaction"),
            (mismatched_definition, "mismatched object definition"),
            (no_smart_object, "target missing SmartObject"),
            (no_position, "target missing Position"),
            (unauthored, "unauthored object interaction"),
            (ambiguous_action_state, "both Eating and StepWork"),
        ] {
            let (action, direction, _) = projection_of(sim.render_buffer(), entity);
            assert_eq!(
                (action, direction),
                (visual_action::NONE, facing::NONE),
                "{description} must fail closed"
            );
        }
        let (_, _, broad_activity) = projection_of(sim.render_buffer(), missing_target);
        assert_eq!(
            broad_activity,
            activity::USING_OBJECT,
            "malformed authored eating falls back to generic object use without selecting body art"
        );
    }

    #[test]
    fn chain_eat_projection_fails_closed_for_each_component_and_identity_near_miss() {
        use crate::render_buffer::{activity, facing, visual_action};
        use crate::systems::chain::CHAIN_STEP;
        use terri_core::{ChainState, StepWork, Target};

        let pack = terri_data::pack();
        let chain_index = pack
            .chains
            .iter()
            .position(|chain| chain.id == "cook_dinner")
            .expect("shipped dinner chain") as u32;
        let chain = &pack.chains[chain_index as usize];
        let terminal_step = chain.steps.len() as u32 - 1;
        let terminal_role = chain.steps[terminal_step as usize].role;
        // Every shipped dinner step now authors a visual. The fridge step's
        // reach is drawn only from the tile in front of the door, so a body
        // standing elsewhere at the fridge must still fail closed.
        let unauthored_step = chain
            .steps
            .iter()
            .position(|step| {
                step.visual
                    .is_some_and(|visual| visual.action == terri_data::CompiledVisualAction::Fetch)
            })
            .expect("shipped dinner fetches its ingredients from the fridge")
            as u32;
        let unauthored_role = chain.steps[unauthored_step as usize].role;
        let station_for = |role: u32| {
            pack.objects
                .iter()
                .position(|object| object.roles.contains(&role))
                .map(|index| terri_data::ObjectDefId(index as u32))
                .expect("shipped chain role has a station")
        };

        let mut sim = Sim::new_with_lot(16, 16);
        let valid_target = sim
            .world_mut()
            .spawn((
                Position { x: 8.0, y: 8.0 },
                SmartObject(station_for(terminal_role)),
            ))
            .id();
        let wrong_role_target = sim
            .world_mut()
            .spawn((
                Position { x: 8.0, y: 8.0 },
                SmartObject(chain.advertised_by),
            ))
            .id();
        assert!(!pack
            .object(chain.advertised_by)
            .roles
            .contains(&terminal_role));
        let missing_object = sim.world_mut().spawn(Position { x: 8.0, y: 8.0 }).id();
        let missing_position = sim
            .world_mut()
            .spawn(SmartObject(station_for(terminal_role)))
            .id();
        let unauthored_target = sim
            .world_mut()
            .spawn((
                Position { x: 8.0, y: 8.0 },
                SmartObject(station_for(unauthored_role)),
            ))
            .id();

        let spawn_agent = |sim: &mut Sim| {
            sim.world_mut()
                .spawn((Agent, Position { x: 6.0, y: 8.0 }))
                .id()
        };
        let state = || ChainState {
            chain: chain_index,
            step: terminal_step,
            fumble_scale: 1.0,
        };
        let work = || StepWork {
            remaining_ticks: 10,
        };
        let target = |object| Target {
            object,
            interaction: CHAIN_STEP,
        };

        let missing_chain_state = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(missing_chain_state)
            .insert((work(), target(valid_target)));

        let missing_agent = sim
            .world_mut()
            .spawn((
                Position { x: 6.0, y: 8.0 },
                state(),
                work(),
                target(valid_target),
            ))
            .id();

        let missing_step_work = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(missing_step_work)
            .insert((state(), target(valid_target)));

        let missing_target = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(missing_target)
            .insert((state(), work()));

        let wrong_sentinel = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(wrong_sentinel).insert((
            state(),
            work(),
            Target {
                object: valid_target,
                interaction: 0,
            },
        ));

        let invalid_chain = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(invalid_chain).insert((
            ChainState {
                chain: 99,
                step: terminal_step,
                fumble_scale: 1.0,
            },
            work(),
            target(valid_target),
        ));

        let invalid_step = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(invalid_step).insert((
            ChainState {
                chain: chain_index,
                step: 99,
                fumble_scale: 1.0,
            },
            work(),
            target(valid_target),
        ));

        let wrong_role = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(wrong_role)
            .insert((state(), work(), target(wrong_role_target)));

        let no_smart_object = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(no_smart_object).insert((
            state(),
            work(),
            target(missing_object),
        ));

        let no_position = spawn_agent(&mut sim);
        sim.world_mut()
            .entity_mut(no_position)
            .insert((state(), work(), target(missing_position)));

        let unauthored = spawn_agent(&mut sim);
        sim.world_mut().entity_mut(unauthored).insert((
            ChainState {
                chain: chain_index,
                step: unauthored_step,
                fumble_scale: 1.0,
            },
            work(),
            target(unauthored_target),
        ));

        sim.sync_render_buffer();
        for (entity, description) in [
            (missing_chain_state, "missing ChainState"),
            (missing_agent, "missing Agent"),
            (missing_step_work, "missing StepWork"),
            (missing_target, "missing Target"),
            (wrong_sentinel, "wrong Target sentinel"),
            (invalid_chain, "out-of-range chain"),
            (invalid_step, "out-of-range step"),
            (wrong_role, "target with wrong station role"),
            (no_smart_object, "target missing SmartObject"),
            (no_position, "target missing Position"),
            (unauthored, "fetch step away from the door front"),
        ] {
            let (action, direction, activity) = projection_of(sim.render_buffer(), entity);
            assert_eq!(
                (action, direction),
                (visual_action::NONE, facing::NONE),
                "{description} must fail closed"
            );
            assert_ne!(
                activity,
                activity::EATING,
                "{description} must not acquire the terminal dinner fork bubble"
            );
        }
    }

    #[test]
    fn conversation_visual_retains_precedence_over_a_valid_object_eat_projection() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Reserved, Socialising, Target};

        let fridge = terri_data::pack().find("fridge").expect("shipped fridge");
        let snack = shipped_interaction_index(fridge, "grab_snack");
        let object = terri_data::pack().object(fridge).clone();
        let pack = crate::test_content::pack_with_social(
            vec![object],
            vec![authored_talk_interaction("chat")],
            crate::test_content::tuning(),
        );
        let fixture_fridge = pack.find("fridge").expect("fixture fridge");
        let mut sim = crate::test_content::sim_with(12, 12, pack);
        let target = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 8.0 }, SmartObject(fixture_fridge)))
            .id();
        let partner = sim
            .world_mut()
            .spawn((Agent, Position { x: 6.0, y: 4.0 }, Reserved))
            .id();
        let initiator = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 4.0, y: 4.0 },
                Eating {
                    object: fixture_fridge,
                    interaction: snack,
                    remaining_ticks: 10,
                },
                Target {
                    object: target,
                    interaction: snack,
                },
                Socialising {
                    interaction: 0,
                    partner,
                    remaining_ticks: 10,
                },
            ))
            .id();

        sim.sync_render_buffer();
        assert_eq!(
            projection_of(sim.render_buffer(), initiator),
            (visual_action::TALK, facing::POSITIVE_X, activity::TALKING),
            "malformed overlap must retain the established conversation precedence"
        );
        assert_eq!(
            projection_of(sim.render_buffer(), partner),
            (visual_action::TALK, facing::NEGATIVE_X, activity::TALKING)
        );
    }

    #[test]
    fn passive_malformed_social_partners_fail_closed_for_every_object_action_pose() {
        use crate::render_buffer::{activity, facing, visual_action};
        use terri_core::{Socialising, Target};

        let mut sim = Sim::new_with_lot(48, 48);
        let (seated, _, _, _) = spawn_shipped_reader(
            &mut sim,
            Position { x: 6.0, y: 6.0 },
            Position { x: 5.0, y: 6.0 },
        );
        let (standing, _, _, _) = spawn_shipped_standing_reader(
            &mut sim,
            Position { x: 14.0, y: 6.0 },
            Position { x: 12.0, y: 6.0 },
        );
        let (exercise, _, _, _) = spawn_shipped_exerciser(
            &mut sim,
            Position { x: 22.0, y: 6.0 },
            Position { x: 20.0, y: 6.0 },
        );
        let (watch, _, _, _) = spawn_shipped_fish_watcher(
            &mut sim,
            Position { x: 30.0, y: 6.0 },
            Position { x: 28.0, y: 6.0 },
        );

        let fridge = terri_data::pack().find("fridge").expect("shipped fridge");
        let snack = shipped_interaction_index(fridge, "grab_snack");
        let fridge_target = sim.spawn_object(Position { x: 38.0, y: 6.0 }, fridge);
        let eating = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 36.0, y: 6.0 },
                Eating {
                    object: fridge,
                    interaction: snack,
                    remaining_ticks: 10,
                },
                Target {
                    object: fridge_target,
                    interaction: snack,
                },
            ))
            .id();

        for (index, partner) in [seated, standing, exercise, watch, eating]
            .into_iter()
            .enumerate()
        {
            sim.world_mut().spawn((
                Agent,
                Position {
                    x: 2.0,
                    y: 2.0 + index as f32,
                },
                Socialising {
                    interaction: u32::MAX,
                    partner,
                    remaining_ticks: 10,
                },
            ));
        }

        sim.sync_render_buffer();
        for (entity, description) in [
            (seated, "seated reading"),
            (standing, "standing reading"),
            (exercise, "exercise"),
            (watch, "watching fish"),
            (eating, "object eating"),
        ] {
            assert_eq!(
                projection_of(sim.render_buffer(), entity),
                (visual_action::NONE, facing::NONE, activity::TALKING),
                "a passive malformed social partner must suppress {description} art"
            );
        }
    }

    /// The authored action is projected from each real `Socialising` pair,
    /// not from proximity, activity code, or `Reserved` alone. The two pairs
    /// sit close enough that nearest-neighbour pairing would cross them, and
    /// their axes differ so the wrong anchor is visible in the facing codes.
    #[test]
    fn authored_talk_projects_both_real_pairs_without_animating_waiters_or_object_use() {
        use crate::render_buffer::{facing, visual_action};
        use crate::test_content;
        use terri_core::{Relationships, Reserved, Socialising, Target};

        let ordinary_social =
            test_content::interaction("quiet_chat", &[(NeedId::Social, 20.0)], 20);
        let object_interaction =
            test_content::interaction("use_object", &[(NeedId::Hunger, 20.0)], 20);
        let pack = test_content::pack_with_social(
            vec![test_content::object_offering(
                "fixture_object",
                vec![object_interaction],
            )],
            vec![authored_talk_interaction("chat"), ordinary_social],
            test_content::tuning(),
        );
        let object_def = pack.find("fixture_object").expect("fixture object");
        let mut sim = test_content::sim_with(10, 10, pack);

        let spawn_agent = |sim: &mut Sim, x: f32, y: f32| {
            sim.world_mut()
                .spawn((
                    Agent,
                    Position { x, y },
                    Needs::with(NeedId::Social, 50.0),
                    Relationships::default(),
                ))
                .id()
        };

        // Pair one faces along x. Pair two is interleaved spatially and
        // faces along y, so choosing the nearest free agent would cross the
        // conversations and produce different codes.
        let x_initiator = spawn_agent(&mut sim, 1.0, 1.0);
        let x_partner = spawn_agent(&mut sim, 3.0, 1.0);
        let y_initiator = spawn_agent(&mut sim, 2.0, 0.5);
        let y_partner = spawn_agent(&mut sim, 2.0, 2.5);
        let negative_y_initiator = spawn_agent(&mut sim, 3.0, 3.5);
        let negative_y_partner = spawn_agent(&mut sim, 3.0, 1.5);
        let waiter = spawn_agent(&mut sim, 4.0, 4.0);
        let plain_initiator = spawn_agent(&mut sim, 6.0, 1.0);
        let plain_partner = spawn_agent(&mut sim, 7.0, 1.0);
        let object_user = spawn_agent(&mut sim, 8.0, 8.0);
        let object = sim
            .world_mut()
            .spawn((Position { x: 8.0, y: 7.0 }, SmartObject(object_def)))
            .id();

        let start_talk = |sim: &mut Sim, initiator: Entity, partner: Entity, interaction| {
            sim.world_mut().entity_mut(initiator).insert((
                Socialising {
                    interaction,
                    partner,
                    remaining_ticks: 10,
                },
                Target {
                    object: partner,
                    interaction,
                },
            ));
            sim.world_mut().entity_mut(partner).insert(Reserved);
        };
        start_talk(&mut sim, x_initiator, x_partner, 0);
        start_talk(&mut sim, y_initiator, y_partner, 0);
        start_talk(&mut sim, negative_y_initiator, negative_y_partner, 0);
        start_talk(&mut sim, plain_initiator, plain_partner, 1);
        sim.world_mut().entity_mut(waiter).insert(Reserved);
        sim.world_mut().entity_mut(object_user).insert(Eating {
            object: object_def,
            interaction: 0,
            remaining_ticks: 10,
        });

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        let projection_of = |entity: Entity| {
            let row = buf
                .ids
                .iter()
                .position(|&id| id == entity.index_u32())
                .expect("every fixture entity has a render row");
            (buf.visual_actions[row], buf.facings[row])
        };

        assert_eq!(
            projection_of(x_initiator),
            (visual_action::TALK, facing::POSITIVE_X)
        );
        assert_eq!(
            projection_of(x_partner),
            (visual_action::TALK, facing::NEGATIVE_X)
        );
        assert_eq!(
            projection_of(y_initiator),
            (visual_action::TALK, facing::POSITIVE_Y)
        );
        assert_eq!(
            projection_of(y_partner),
            (visual_action::TALK, facing::NEGATIVE_Y)
        );
        assert_eq!(
            projection_of(negative_y_initiator),
            (visual_action::TALK, facing::NEGATIVE_Y)
        );
        assert_eq!(
            projection_of(negative_y_partner),
            (visual_action::TALK, facing::POSITIVE_Y),
            "negative y must have a real opposite, not the fallback facing"
        );

        for (entity, description) in [
            (waiter, "an unrelated Reserved waiter"),
            (plain_initiator, "an unauthored social initiator"),
            (plain_partner, "an unauthored social receiver"),
            (object_user, "an agent using an object"),
            (object, "the object itself"),
        ] {
            assert_eq!(
                projection_of(entity),
                (visual_action::NONE, facing::NONE),
                "{description} must not acquire talk art from broad activity state"
            );
        }
    }

    #[test]
    fn coincident_talkers_face_by_stable_entity_order_in_both_directions() {
        use crate::render_buffer::{facing, visual_action};
        use crate::test_content;
        use terri_core::{Reserved, Socialising};

        let pack = test_content::pack_with_social(
            Vec::new(),
            vec![authored_talk_interaction("chat")],
            test_content::tuning(),
        );
        let mut sim = test_content::sim_with(8, 8, pack);
        let lower_initiator = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 2.0 },
                Needs::with(NeedId::Social, 50.0),
            ))
            .id();
        let higher_receiver = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 2.0 },
                Needs::with(NeedId::Social, 50.0),
                Reserved,
            ))
            .id();
        sim.world_mut()
            .entity_mut(lower_initiator)
            .insert(Socialising {
                interaction: 0,
                partner: higher_receiver,
                remaining_ticks: 10,
            });

        let lower_receiver = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 4.0, y: 4.0 },
                Needs::with(NeedId::Social, 50.0),
                Reserved,
            ))
            .id();
        let higher_initiator = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 4.0, y: 4.0 },
                Needs::with(NeedId::Social, 50.0),
                Socialising {
                    interaction: 0,
                    partner: lower_receiver,
                    remaining_ticks: 10,
                },
            ))
            .id();
        assert!(
            lower_receiver.index_u32() < higher_initiator.index_u32(),
            "spawn order must establish the coincident tie fixture"
        );

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        let projection_of = |entity: Entity| {
            let row = buf
                .ids
                .iter()
                .position(|&id| id == entity.index_u32())
                .expect("both talkers have rows");
            (buf.visual_actions[row], buf.facings[row])
        };
        assert_eq!(
            projection_of(lower_initiator),
            (visual_action::TALK, facing::POSITIVE_X),
            "the lower initiator owns positive x when geometry ties"
        );
        assert_eq!(
            projection_of(higher_receiver),
            (visual_action::TALK, facing::NEGATIVE_X),
            "the higher receiver must be opposite the lower initiator"
        );
        assert_eq!(
            projection_of(lower_receiver),
            (visual_action::TALK, facing::POSITIVE_X),
            "the lower entity index owns positive x when geometry ties"
        );
        assert_eq!(
            projection_of(higher_initiator),
            (visual_action::TALK, facing::NEGATIVE_X),
            "the higher entity index owns negative x when geometry ties"
        );
    }

    #[test]
    fn authored_talk_visual_requires_both_participants_to_be_agents() {
        use crate::render_buffer::{facing, visual_action};
        use crate::test_content;
        use terri_core::Socialising;

        let pack = test_content::pack_with_social(
            Vec::new(),
            vec![authored_talk_interaction("chat")],
            test_content::tuning(),
        );
        let mut sim = test_content::sim_with(8, 8, pack);
        let non_agent = sim.world_mut().spawn(Position { x: 3.0, y: 2.0 }).id();
        let initiator = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 2.0 },
                Needs::with(NeedId::Social, 50.0),
                Socialising {
                    interaction: 0,
                    partner: non_agent,
                    remaining_ticks: 10,
                },
            ))
            .id();

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        let projection_of = |entity: Entity| {
            let row = buf
                .ids
                .iter()
                .position(|&id| id == entity.index_u32())
                .expect("both positioned entities have render rows");
            (buf.visual_actions[row], buf.facings[row])
        };
        assert_eq!(
            projection_of(initiator),
            (visual_action::NONE, facing::NONE),
            "a malformed conversation must not give an agent a pose toward a non-agent"
        );
        assert_eq!(
            projection_of(non_agent),
            (visual_action::NONE, facing::NONE),
            "a non-agent must never acquire an agent talk pose"
        );
    }

    #[test]
    fn the_authored_sleep_tag_alone_changes_object_use_to_sleeping() {
        use crate::render_buffer::activity;
        use crate::test_content;

        let ordinary = test_content::interaction("ordinary", &[(NeedId::Energy, 40.0)], 18);
        let mut sleeping = ordinary.clone();
        sleeping.id = "sleeping".to_string();
        sleeping.label = "Sleeping".to_string();
        sleeping.tags = vec![terri_data::pack().sleep_tag.clone()];
        let pack = test_content::pack(vec![test_content::object_offering(
            "energy_pair",
            vec![ordinary, sleeping],
        )]);
        let def = pack.find("energy_pair").expect("the fixture declares it");
        let mut sim = test_content::sim_with(8, 8, pack);
        let awake_agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 1.0, y: 1.0 },
                Needs::with(NeedId::Hunger, 50.0),
            ))
            .id();
        let sleeping_agent = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 2.0, y: 1.0 },
                Needs::with(NeedId::Hunger, 50.0),
            ))
            .id();
        sim.world_mut().entity_mut(awake_agent).insert(Eating {
            object: def,
            interaction: 0,
            remaining_ticks: 5,
        });
        sim.world_mut().entity_mut(sleeping_agent).insert(Eating {
            object: def,
            interaction: 1,
            remaining_ticks: 5,
        });

        sim.sync_render_buffer();
        let buf = sim.render_buffer();
        let activity_of = |entity: Entity| {
            let row = buf
                .ids
                .iter()
                .position(|&id| id == entity.index_u32())
                .expect("the agent has a row");
            buf.activities[row]
        };
        assert_eq!(
            activity_of(awake_agent),
            activity::USING_OBJECT,
            "an energy advert without the authored tag is ordinary object use"
        );
        assert_eq!(
            activity_of(sleeping_agent),
            activity::SLEEPING,
            "the otherwise identical tagged interaction is sleep"
        );
    }

    #[test]
    fn render_buffer_matches_world_state() {
        let mut sim = Sim::new_with_lot(16, 16);
        sim.world_mut()
            .spawn((Position { x: 4.0, y: 5.0 }, a_smart_object()));
        sim.world_mut().spawn((
            Agent,
            Position { x: 1.0, y: 2.0 },
            Needs::with(NeedId::Hunger, 50.0),
        ));

        sim.sync_render_buffer();
        let buf = sim.render_buffer();

        assert_eq!(buf.count, 2);
        assert_eq!(buf.positions.len(), 4);
        assert_eq!(buf.kinds.len(), 2);
        assert_eq!(buf.footprint_widths.len(), 2);
        assert_eq!(buf.footprint_depths.len(), 2);
        // Sorted by entity index, so the object spawned first comes first.
        assert_eq!(buf.positions[0], 4.0);
        assert_eq!(buf.positions[1], 5.0);
        assert_eq!(buf.kinds[0], 1);
        assert_eq!(buf.kinds[1], 0);
    }

    /// The sprite column, against SHIPPED content.
    ///
    /// Two objects with different `sprite` fields plus one agent, so the
    /// three mutations that matter are all visible: writing the sim's
    /// sprite everywhere, writing sprite 0 everywhere, and writing the
    /// object's own `ObjectDefId` instead of its sprite. The last is the
    /// realistic one, because both are `u32` and both are indices, so it
    /// compiles and type-checks and draws the wrong furniture.
    ///
    /// It reads the expectations out of the pack rather than restating
    /// them, so a re-skin of `objects.toml` does not break it - but it
    /// asserts up front that the three indices differ, because on
    /// content where they happened to agree this test could not see any
    /// of those mutations ([L34]).
    #[test]
    fn each_row_carries_its_own_content_sprite_not_its_object_id() {
        let pack = terri_data::pack();
        let fridge = pack.find("fridge").expect("shipped content has a fridge");
        let sofa = pack.find("sofa").expect("shipped content has a sofa");

        let fridge_sprite = pack.object(fridge).sprite;
        let sofa_sprite = pack.object(sofa).sprite;
        assert!(
            fridge_sprite != sofa_sprite
                && fridge_sprite != pack.sim_sprite
                && sofa_sprite != pack.sim_sprite,
            "the two objects and the sim must draw as three different \
             sprites, or this test cannot tell them apart"
        );
        assert!(
            fridge_sprite != fridge.0 || sofa_sprite != sofa.0,
            "at least one object's sprite index must differ from its own \
             ObjectDefId, or writing the id in place of the sprite is \
             invisible here"
        );

        let mut sim = Sim::new_with_lot(16, 16);
        sim.world_mut()
            .spawn((Position { x: 1.0, y: 1.0 }, SmartObject(fridge)));
        sim.world_mut()
            .spawn((Position { x: 2.0, y: 2.0 }, SmartObject(sofa)));
        sim.world_mut().spawn((
            Agent,
            Position { x: 3.0, y: 3.0 },
            Needs::with(NeedId::Hunger, 50.0),
        ));

        sim.sync_render_buffer();

        assert_eq!(
            sim.render_buffer().sprites,
            vec![fridge_sprite, sofa_sprite, pack.sim_sprite],
            "sorted by entity index, so the fridge spawned first comes first"
        );
        assert_eq!(
            sim.render_buffer().sprites.len(),
            sim.render_buffer().count,
            "every row must have a sprite; a short array leaves the last \
             entities reading whatever is past the end of the view"
        );
    }

    /// The `ids` column against the case that motivates it: a freed entity
    /// index.
    ///
    /// Nothing in the shipped game despawns yet, so on every world the
    /// player can currently produce, row `n` holds entity index `n` and a
    /// shell that used the row number as the index would be perfectly
    /// correct. **That is what this test exists to stop being load-bearing.**
    ///
    /// The despawn is the whole fixture. Without it the expected `ids` are
    /// `[0, 1, 2]`, which is also what a `push(row_number)` mutation
    /// produces and what `ids.iter().enumerate()` produces - so a test on a
    /// dense world cannot see any of the ways this column can be wrong
    /// ([L34]: a degenerate fixture whose input domain cannot express the
    /// bug). With a hole in the middle, the identity mapping and the true
    /// mapping disagree on two of the three rows.
    ///
    /// The assertion that the two disagree is stated first and separately,
    /// because if `bevy_ecs` ever reused the freed index eagerly enough to
    /// close the hole, this test would go on passing while testing nothing.
    #[test]
    fn a_row_is_not_its_entity_index_once_an_index_is_freed() {
        let mut sim = Sim::new_with_lot(16, 16);
        let spawned: Vec<Entity> = (0..4)
            .map(|i| {
                sim.world_mut()
                    .spawn((
                        Position {
                            x: i as f32,
                            y: 0.0,
                        },
                        a_smart_object(),
                    ))
                    .id()
            })
            .collect();

        // The second of four, so the hole is in the middle and every later
        // row's index is one above its row number. Despawning the last
        // would leave rows 0..2 still equal to indices 0..2.
        sim.world_mut().despawn(spawned[1]);
        sim.sync_render_buffer();

        let ids = sim.render_buffer().ids.clone();
        let identity: Vec<u32> = (0..ids.len() as u32).collect();
        assert_ne!(
            ids, identity,
            "the fixture must produce a world where the row number and the \
             entity index disagree, or nothing below is being tested"
        );

        let expected: Vec<u32> = spawned
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(_, entity)| entity.index_u32())
            .collect();
        assert_eq!(
            ids, expected,
            "each row must carry the entity actually standing in it, in the \
             same sorted order as positions and kinds"
        );
        assert_eq!(
            ids.len(),
            sim.render_buffer().count,
            "a short ids array leaves the last rows reading past the end of \
             the view, which resolves clicks to whatever integer is there"
        );
    }

    /// Every column is the same length as `count`, sync after sync.
    ///
    /// `sync_render_buffer` clears every vector and fills every row column, and
    /// the failure mode of forgetting one is not a crash: `ids` would keep
    /// growing while the other three restarted, so the view handed to
    /// JavaScript would be the right length but hold the FIRST sync's ids
    /// for ever. Every click would then resolve against a stale mapping.
    ///
    /// Three syncs with a spawn between them, because a single sync cannot
    /// tell a cleared vector from one that has never been written.
    #[test]
    fn every_column_is_recleared_on_each_sync() {
        let mut sim = Sim::new_with_lot(16, 16);
        sim.world_mut()
            .spawn((Position { x: 1.0, y: 1.0 }, a_smart_object()));

        for expected_count in 1..=3 {
            sim.sync_render_buffer();
            let buf = sim.render_buffer();
            assert_eq!(buf.count, expected_count);
            assert_eq!(buf.ids.len(), expected_count, "ids grew or was not cleared");
            assert_eq!(buf.kinds.len(), expected_count);
            assert_eq!(buf.footprint_widths.len(), expected_count);
            assert_eq!(buf.footprint_depths.len(), expected_count);
            assert_eq!(buf.sprites.len(), expected_count);
            assert_eq!(buf.foreground_sprites.len(), expected_count);
            assert_eq!(buf.colourways.len(), expected_count);
            assert_eq!(buf.activities.len(), expected_count);
            assert_eq!(buf.conversation_topics.len(), expected_count);
            assert_eq!(buf.conversation_preferences.len(), expected_count);
            assert_eq!(buf.visual_actions.len(), expected_count);
            assert_eq!(buf.interaction_targets.len(), expected_count);
            assert_eq!(buf.sleeping_beds.len(), expected_count);
            assert_eq!(buf.sleeping_places.len(), expected_count);
            assert_eq!(buf.facings.len(), expected_count);
            assert_eq!(buf.carrying.len(), expected_count);
            assert_eq!(buf.carried_dishes.len(), expected_count);
            assert_eq!(buf.dirty_dishes.len(), expected_count);
            assert_eq!(buf.meal_portions.len(), expected_count);
            assert_eq!(buf.positions.len(), expected_count * 2);

            sim.world_mut().spawn((
                Agent,
                Position { x: 2.0, y: 2.0 },
                Needs::with(NeedId::Hunger, 50.0),
            ));
        }
    }

    #[test]
    fn prev_positions_lag_by_one_sync() {
        // THREE syncs, not two, and the third one is the whole test.
        //
        // The mechanism under test is the `std::mem::swap` at the top of
        // `sync_render_buffer`. Delete it and `prev_positions` is written
        // only by the reseed branch, which fires solely when the row count
        // changes. Trace the first two syncs with the swap deleted: sync 1
        // reseeds (0 != 2) and leaves prev holding frame 1; sync 2 finds
        // the lengths equal, writes nothing, and prev still holds frame 1
        // - which is exactly what a two-sync test asserts. **Two samples
        // cannot distinguish "prev lags by one frame" from "prev is frozen
        // at the first frame."** Both hypotheses predict the same two
        // numbers, so the old form of this test was permanently green with
        // the swap removed, despite naming that invariant in its title.
        //
        // The third sync is the first observation the two hypotheses
        // disagree about: lagging predicts 3.0, frozen predicts 0.0.
        //
        // What it would have cost: with prev frozen at the last frame
        // where the entity count changed, Task 12 would tween every entity
        // from its spawn position towards its current position on every
        // frame, forever, with the suite green throughout.
        let mut sim = Sim::new_with_lot(16, 16);
        let id = sim
            .world_mut()
            .spawn((
                Agent,
                Position { x: 0.0, y: 0.0 },
                Needs::with(NeedId::Hunger, 50.0),
            ))
            .id();
        sim.sync_render_buffer();

        sim.world_mut().get_mut::<Position>(id).unwrap().x = 3.0;
        sim.sync_render_buffer();

        assert_eq!(sim.render_buffer().prev_positions[0], 0.0);
        assert_eq!(sim.render_buffer().positions[0], 3.0);

        sim.world_mut().get_mut::<Position>(id).unwrap().x = 5.0;
        sim.sync_render_buffer();

        assert_eq!(
            sim.render_buffer().prev_positions[0],
            3.0,
            "prev must lag by exactly one sync, not freeze at the first"
        );
        assert_eq!(sim.render_buffer().positions[0], 5.0);
    }

    #[test]
    fn a_first_sync_seeds_prev_positions_rather_than_leaving_them_empty() {
        let mut sim = Sim::new_with_lot(16, 16);
        sim.world_mut().spawn((
            Agent,
            Position { x: 7.0, y: 9.0 },
            Needs::with(NeedId::Hunger, 50.0),
        ));

        sim.sync_render_buffer();
        assert_eq!(sim.render_buffer().count, 1, "the spawn must be visible");
        assert_eq!(
            sim.render_buffer().prev_positions,
            sim.render_buffer().positions,
            "there is no previous frame on the first sync, so prev must be \
             seeded from the current frame; left empty, Task 12 either reads \
             out of bounds or interpolates from garbage"
        );

        // A spawn between syncs changes the row count, which invalidates
        // the whole slot mapping. The same reseeding has to happen, or
        // slot i in prev_positions belongs to a different entity than
        // slot i in positions.
        sim.world_mut()
            .spawn((Position { x: 2.0, y: 3.0 }, a_smart_object()));
        sim.sync_render_buffer();
        assert_eq!(sim.render_buffer().count, 2, "the second spawn is visible");
        assert_eq!(
            sim.render_buffer().prev_positions.len(),
            sim.render_buffer().positions.len(),
            "prev_positions and positions must always be the same length"
        );
    }

    #[test]
    fn entity_slots_survive_archetype_churn() {
        // The invariant this pins: a given entity keeps the same buffer
        // slot between frames. Task 12 interpolates slot i between
        // prev_positions and positions, so if slots move, entities
        // interpolate across each other's coordinates and the visible
        // result is smearing or teleporting - a rendering bug whose cause
        // lives four tasks upstream.
        //
        // The trap this test is shaped around, lessons-learned [L5]:
        // spawning N entities sequentially puts them all in one archetype,
        // where table order ALREADY equals index order. Such a test passes
        // with `rows.sort_by_key` deleted. Archetype churn is what makes
        // the two orders differ.
        let mut sim = Sim::new_with_lot(16, 16);
        let ids: Vec<Entity> = (0..4)
            .map(|i| {
                sim.world_mut()
                    .spawn((
                        Agent,
                        Position {
                            x: i as f32,
                            y: 0.0,
                        },
                        Needs::with(NeedId::Hunger, 50.0),
                    ))
                    .id()
            })
            .collect();

        sim.sync_render_buffer();
        assert_eq!(
            sim.render_buffer().count,
            4,
            "all four agents must be in the buffer, or the comparison below \
             is between two empty vectors and proves nothing"
        );
        let positions_before = sim.render_buffer().positions.clone();
        let kinds_before = sim.render_buffer().kinds.clone();

        // Adding then removing a component swap-removes the entity from
        // its table and re-appends it at the back. Two lines reproduce
        // what a few minutes of gameplay does on its own, since agents
        // change archetype every time Target, Path or Eating is added or
        // removed. Applied between syncs, where no system observes it, so
        // nothing about the simulation's own state changes.
        sim.world_mut().entity_mut(ids[0]).insert(Eating {
            object: a_smart_object().0,
            interaction: 0,
            remaining_ticks: 1,
        });
        sim.world_mut().entity_mut(ids[0]).remove::<Eating>();

        // Precondition. Without it this test silently decays into one that
        // cannot fail: if raw iteration order still equalled index order,
        // the sort would be a no-op and deleting it would change nothing.
        let raw = raw_render_order(&mut sim);
        let mut ascending = raw.clone();
        ascending.sort_unstable();
        assert_ne!(
            raw, ascending,
            "archetype churn left iteration order equal to index order, so \
             this test cannot detect a missing sort; got {raw:?}"
        );

        sim.sync_render_buffer();

        assert_eq!(
            sim.render_buffer().positions,
            positions_before,
            "an entity changed buffer slot across a sync; render \
             interpolation reads slot i of prev_positions and slot i of \
             positions as the same entity"
        );
        assert_eq!(
            sim.render_buffer().kinds,
            kinds_before,
            "an entity changed buffer slot across a sync; the renderer \
             would draw the wrong sprite for that slot"
        );
    }
}

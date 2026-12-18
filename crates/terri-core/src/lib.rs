//! Pure simulation core. No web dependencies, ever.

pub mod admin;
pub mod appearance;
pub mod books;
pub mod card_games;
pub mod career_minigames;
pub mod character;
pub mod character_catalog;
pub mod character_hash;
pub mod cleanliness;
pub mod clock;
pub mod command;
pub mod components;
pub mod facing;
pub mod grid;
pub mod hash;
pub mod ids;
pub mod layout;
pub mod needs;
pub mod neighborhood;
pub mod player_order_hash;
pub mod rng;
pub mod rooms;
pub mod save;
pub mod save_v6;
pub use save_v6::SaveSnapshotV6;
pub mod save_v7;
pub mod save_v8;
pub use save_v8::SaveSnapshotV8;
pub mod save_v9;
pub use save_v9::SaveSnapshotV9;
pub mod save_v10;
pub use save_v10::SaveSnapshotV10;
pub mod save_v11;
pub use save_v11::SaveSnapshotV11;
pub mod save_v12;
pub use save_v12::SaveSnapshotV12;
pub mod save_v13;
pub use save_v13::SaveSnapshotV13;
pub mod save_v14;
pub use save_v14::SaveSnapshotV14;
pub mod save_v15;
pub use save_v15::SaveSnapshotV15;
pub mod save_v16;
pub use save_v16::SaveSnapshotV16;
pub mod save_v17;
pub use save_v17::SaveSnapshotV17;
pub mod save_editable_v21;
pub mod save_editable_v22;
pub mod save_editable_v23;
pub mod save_editable_v24;
pub mod save_v18;
pub mod save_v19;
pub mod save_v20;
pub mod save_v21;
pub mod save_v22;
pub mod save_v23;
pub mod save_v24;
pub mod save_v25;
pub mod save_v26;
pub mod world_surfaces;
pub use save_editable_v21::LegacyEditableWorldSnapshotV21;
pub use save_editable_v22::LegacyEditableWorldSnapshotV22;
pub use save_editable_v23::LegacyEditableWorldSnapshotV23;
pub use save_editable_v24::LegacyEditableWorldSnapshotV24;
pub mod save_v27;
pub mod save_v28;
pub mod save_v31;
pub mod save_v33;
pub mod save_v35;
pub mod save_v36;
pub mod save_v37;
pub mod save_v38;
pub mod save_v39;
pub mod save_v40;
pub mod save_v41;
pub mod save_v42;
pub use save_v18::SaveSnapshotV18;
pub use save_v19::SaveSnapshotV19;
pub use save_v20::SaveSnapshotV20;
pub use save_v21::SaveSnapshotV21;
pub use save_v22::SaveSnapshotV22;
pub use save_v23::SaveSnapshotV23;
pub use save_v24::SaveSnapshotV24;
pub use save_v25::SaveSnapshotV25;
pub use save_v26::SaveSnapshotV26;
pub use save_v27::SaveSnapshotV27;
pub use save_v28::{SaveSnapshotV28, SaveSnapshotV29, SaveSnapshotV30};
pub use save_v31::SaveSnapshotV31;
pub use save_v33::SaveSnapshotV33;
pub use save_v35::{SaveSnapshotV35, SavedCompanyMood};
pub use save_v36::{SaveSnapshotV36, SavedWalkStep};
pub use save_v37::{SaveSnapshotV37, SavedIllness};
pub use save_v38::{SaveSnapshotV38, SavedKeptHome, SavedSickDay};
pub use save_v39::SaveSnapshotV39;
pub use save_v40::SaveSnapshotV40;
pub use save_v41::SaveSnapshotV41;
pub use save_v42::SaveSnapshotV42;
pub use world_surfaces::WorldSurfaces;
mod save_before_voice;
pub mod windows;

/// Re-exported because it appears in this crate's own public API -
/// `Target::object`, `Intent::object` - so a consumer that names those
/// fields' type should not need `bevy_ecs` in its manifest to do it.
/// `terri-wasm` is the consumer that matters: it is the boundary crate,
/// and its dependency list is kept as short as [D1] can make it.
pub use admin::{AdminChange, AdminEdit, AdminStructureError};
pub use bevy_ecs::prelude::Entity;
pub use clock::{SimClock, TICKS_PER_SIM_HOUR, TICK_HZ};
pub use command::{CommandQueue, SimCommand};
pub use components::ObjectFacing;
pub use components::{
    Affinities, Agent, AtWork, Blocked, Career, Carrying, ChainState, Commuting, ConversationVoice,
    Eating, Fumbled, Funds, Habituation, Hobbies, Intent, IntentQueue, Path, Personality, Position,
    Relationships, Reserved, Restless, Satisfaction, Selected, SimId, SimIdAllocator, SimName,
    Skills, SleepPlace, SleepPressure, SmartObject, Socialising, SpriteVariant, StepWork,
    StepWorkTotal, Target, Traits, Visitor, Wander,
};
pub use components::{Colourway, SelfPreservation};
pub use facing::Facing;
pub use grid::{Footprint, TileDistanceField, TileGrid};
pub use hash::FnvHasher;
pub use ids::ObjectDefId;
pub use needs::{NeedId, Needs, NEED_COUNT, NEED_MAX, NEED_MIN};
pub use rng::SimRng;
pub mod chores;
pub mod grime;
mod honesty;
pub mod legacy_chores_preview;
mod shyness;
pub use save::{
    SaveSnapshotV1, SaveSnapshotV2, SaveSnapshotV3, SaveSnapshotV4, SaveSnapshotV5,
    SavedChainState, SavedCommand, SavedConversationVoice, SavedEating, SavedEntity,
    SavedHabituation, SavedIntent, SavedPath, SavedPersonality, SavedPosition, SavedSocialising,
    SavedTarget, SavedTraitState, SAVE_MAGIC, SAVE_SCHEMA_VERSION,
};

pub use honesty::Honesty;
pub use save_before_voice::SaveSnapshotV1BeforeVoice;
pub use shyness::Shyness;
pub use windows::{WindowModel, WindowPlacement};

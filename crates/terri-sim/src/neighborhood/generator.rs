//! Deterministic generator for the persistent neighborhood cast, households,
//! workplaces, unusual habits, and sibling ties (issue #396).

use bevy_ecs::prelude::World;
use terri_core::appearance::{AppearanceColors, BodyShape, CharacterAppearanceV1, FaceShape};
use terri_core::layout::{FamilyTies, Relation};
use terri_core::neighborhood::{
    HouseholdId, LotId, LotKind, NeighborHabitKind, PersonLocation, SavedLot, SavedNeighbor,
    SavedNeighborCareer, SavedNeighborHabit, SavedNeighborHousehold, SavedNeighborhood,
    SavedWorkplace, WorkplaceId, NEIGHBORHOOD_SEED, NEIGHBOR_SIM_ID_BASE,
};
use terri_core::{
    Agent, SavedHabituation, SavedPersonality, SavedTraitState, SimId, SimRng, Visitor, NEED_COUNT,
    NEED_MAX,
};
use terri_data::{
    CompiledCareer, CompiledTraitKind, ContentPack, SHIFT_DAY, SHIFT_EARLY, SHIFT_LATE, SHIFT_NIGHT,
};

struct NeighborBlueprint {
    presentation: &'static str,
    household_slot: usize,
    career_preference: CareerSlotPreference,
    has_habit: bool,
}

#[derive(Clone, Copy)]
enum CareerSlotPreference {
    NightShift,
    DayShift,
    LateShiftConflict,
    General,
}

const BLUEPRINTS: [NeighborBlueprint; 6] = [
    NeighborBlueprint {
        presentation: "feminine",
        household_slot: 1,
        career_preference: CareerSlotPreference::NightShift,
        has_habit: true,
    },
    NeighborBlueprint {
        presentation: "feminine",
        household_slot: 0,
        career_preference: CareerSlotPreference::DayShift,
        has_habit: false,
    },
    NeighborBlueprint {
        presentation: "masculine",
        household_slot: 0,
        career_preference: CareerSlotPreference::General,
        has_habit: false,
    },
    NeighborBlueprint {
        presentation: "masculine",
        household_slot: 2,
        career_preference: CareerSlotPreference::LateShiftConflict,
        has_habit: false,
    },
    NeighborBlueprint {
        presentation: "feminine",
        household_slot: 2,
        career_preference: CareerSlotPreference::DayShift,
        has_habit: true,
    },
    NeighborBlueprint {
        presentation: "masculine",
        household_slot: 3,
        career_preference: CareerSlotPreference::General,
        has_habit: false,
    },
];

const FEMININE_FIRST_NAMES: [&str; 14] = [
    "Mara", "Elena", "Priya", "Nadia", "Tessa", "Simone", "Hana", "Rosa", "Carmen", "Iris",
    "Naomi", "Vera", "Yuna", "Claire",
];

const MASCULINE_FIRST_NAMES: [&str; 14] = [
    "Sam", "Devon", "Jonah", "Owen", "Rafael", "Tariq", "Milo", "Gideon", "Benji", "Lucas",
    "Victor", "Isaac", "Nolan", "Theo",
];

const SURNAMES: [&str; 14] = [
    "Ortiz", "Alvarez", "Lin", "Patel", "Vance", "Park", "Bell", "Price", "Mercer", "Kowalski",
    "Okafor", "Sato", "Delgado", "Bauer",
];

const STREET_NAMES: [&str; 10] = [
    "Willow Lane",
    "Maple Court",
    "Harbor Rise",
    "Cedar Way",
    "Sycamore Row",
    "Linden Terrace",
    "Birchwood Ave",
    "Quarry Walk",
    "Alder Place",
    "Station Road",
];

const HABIT_POOL: [NeighborHabitKind; 4] = [
    NeighborHabitKind::CoasterKeeper,
    NeighborHabitKind::DipBringer,
    NeighborHabitKind::CupAligner,
    NeighborHabitKind::ChairPairer,
];

fn pick_distinct_index(rng: &mut SimRng, used: &[usize], len: usize) -> usize {
    for _ in 0..32 {
        let candidate = rng.range(len);
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    (0..len).find(|idx| !used.contains(idx)).unwrap_or(0)
}

struct DrawnProfile {
    personality: SavedPersonality,
    traits: Vec<SavedTraitState>,
    hobbies: Vec<String>,
    shyness: u8,
    honesty: u8,
    satisfaction: f32,
    appearance: CharacterAppearanceV1,
}

/// Separate personality, habit, and visual draw so career assignment never
/// alters a neighbor's temperament or look.
fn draw_personal_profile(
    rng: &mut SimRng,
    pack: &ContentPack,
    hobby_pool: &[String],
    presentation: &str,
) -> DrawnProfile {
    let personality = if pack.personalities.is_empty() {
        SavedPersonality {
            drain: [1.0; NEED_COUNT],
            satisfaction: [1.0; NEED_COUNT],
            dispositions: Vec::new(),
        }
    } else {
        let p_idx = rng.range(pack.personalities.len());
        let compiled = &pack.personalities[p_idx];
        SavedPersonality {
            drain: compiled.drain,
            satisfaction: compiled.satisfaction,
            dispositions: compiled
                .dispositions
                .iter()
                .map(|&(obj_id, interaction, multiplier)| SavedHabituation {
                    object: pack.object(obj_id).id.clone(),
                    interaction,
                    value: multiplier,
                })
                .collect(),
        }
    };

    let candidate_traits: Vec<usize> = pack
        .traits
        .iter()
        .enumerate()
        .filter(|(_, t)| !matches!(t.kind, CompiledTraitKind::Condition { .. }))
        .map(|(i, _)| i)
        .collect();
    let max_traits = (pack.tuning.housemate_max_traits as usize).min(2);
    let desired_traits = if candidate_traits.is_empty() || max_traits == 0 {
        0
    } else {
        rng.range(2) + 1
    }
    .min(max_traits)
    .min(candidate_traits.len());
    let mut traits = Vec::with_capacity(desired_traits);
    for _ in 0..desired_traits {
        for _ in 0..8 {
            let pick = candidate_traits[rng.range(candidate_traits.len())];
            let def = &pack.traits[pick];
            if !traits
                .iter()
                .any(|existing: &SavedTraitState| existing.id == def.id)
            {
                traits.push(SavedTraitState {
                    id: def.id.clone(),
                    state: crate::household::authored_trait_state(def),
                });
                break;
            }
        }
    }

    let mut hobbies = Vec::new();
    if !hobby_pool.is_empty() {
        let count = rng.range(2) + 1;
        for _ in 0..count {
            let tag = &hobby_pool[rng.range(hobby_pool.len())];
            if !hobbies.contains(tag) {
                hobbies.push(tag.clone());
            }
        }
    }

    let shyness = (25 + rng.range(51)) as u8;
    let honesty = (35 + rng.range(61)) as u8;
    let satisfaction = 50.0 + (rng.range(11) as f32 - 4.0);
    let appearance = draw_appearance(rng, presentation);

    DrawnProfile {
        personality,
        traits,
        hobbies,
        shyness,
        honesty,
        satisfaction,
        appearance,
    }
}

fn draw_appearance(rng: &mut SimRng, presentation: &str) -> CharacterAppearanceV1 {
    const HAIRS_FEM: [&str; 4] = ["bob", "wave", "curl", "crop"];
    const HAIRS_MASC: [&str; 4] = ["crop", "quiff", "wave", "curl"];
    const TOPS: [&str; 3] = ["overshirt", "tshirt", "jacket"];
    const SLEEVES: [&str; 3] = ["rolled", "long", "short"];
    const BOTTOMS: [&str; 2] = ["trousers", "shorts"];
    const FOOTWEAR: [&str; 3] = ["loafers", "laceups", "trainers"];
    const SKIN_PALETTE: [[u8; 3]; 5] = [
        [235, 198, 174],
        [214, 169, 136],
        [182, 132, 99],
        [142, 95, 69],
        [98, 63, 46],
    ];
    const HAIR_PALETTE: [[u8; 3]; 5] = [
        [44, 34, 29],
        [98, 64, 42],
        [156, 114, 62],
        [168, 82, 48],
        [124, 128, 136],
    ];
    const SHIRT_PALETTE: [[u8; 3]; 6] = [
        [72, 122, 140],
        [146, 86, 74],
        [86, 134, 96],
        [166, 134, 68],
        [114, 98, 148],
        [92, 108, 124],
    ];

    let skin = SKIN_PALETTE[rng.range(SKIN_PALETTE.len())];
    let hair_color = HAIR_PALETTE[rng.range(HAIR_PALETTE.len())];
    let shirt_color = SHIRT_PALETTE[rng.range(SHIRT_PALETTE.len())];
    let hair = if presentation == "feminine" {
        HAIRS_FEM[rng.range(HAIRS_FEM.len())]
    } else {
        HAIRS_MASC[rng.range(HAIRS_MASC.len())]
    };
    let top = TOPS[rng.range(TOPS.len())];
    let sleeves = SLEEVES[rng.range(SLEEVES.len())];
    let bottoms = BOTTOMS[rng.range(BOTTOMS.len())];
    let footwear = FOOTWEAR[rng.range(FOOTWEAR.len())];
    let glasses = rng.range(5) == 0;
    let facial_hair = if presentation == "masculine" && rng.range(3) == 0 {
        "stubble"
    } else {
        "none"
    };

    CharacterAppearanceV1 {
        version: 1,
        presentation: presentation.into(),
        body: BodyShape {
            height: (42 + rng.range(20)) as u8,
            build: (40 + rng.range(22)) as u8,
            shoulders: (42 + rng.range(18)) as u8,
            hips: (42 + rng.range(18)) as u8,
            torso: (44 + rng.range(14)) as u8,
        },
        face: FaceShape::default(),
        undertone: "neutral".into(),
        freckles: false,
        freckle_density: rng.range(25) as u8,
        hairstyle: hair.into(),
        bald: false,
        facial_hair: facial_hair.into(),
        scar: "none".into(),
        top: top.into(),
        sleeves: sleeves.into(),
        bottoms: bottoms.into(),
        footwear: footwear.into(),
        glasses,
        glasses_style: "rectangular".into(),
        earrings: "none".into(),
        colors: AppearanceColors {
            skin,
            hair: hair_color,
            shirt: shirt_color,
            trousers: [54, 58, 68],
            shoes: [42, 38, 36],
            ..AppearanceColors::default()
        },
    }
}

fn ticks_to_minute(tick: u32, day_ticks: u32) -> u16 {
    let day = u64::from(day_ticks.max(1));
    ((u64::from(tick) * 1440) / day % 1440) as u16
}

fn build_career_from_shift(
    pack: &ContentPack,
    workplaces: &[SavedWorkplace],
    career: &CompiledCareer,
    shift_id: &str,
    shift_start: u32,
    shift_ticks: u32,
) -> SavedNeighborCareer {
    let path_id = pack
        .career_paths
        .get(career.path as usize)
        .map_or_else(|| career.id.clone(), |p| p.id.clone());
    let workplace_id = workplaces
        .iter()
        .find(|w| w.career_path == path_id)
        .or_else(|| workplaces.first())
        .map_or(WorkplaceId(0), |w| w.id);
    let day_ticks = pack.tuning.day_ticks.max(1);
    let start_minute = ticks_to_minute(shift_start, day_ticks);
    let duration_minutes = ((u64::from(shift_ticks) * 1440) / u64::from(day_ticks)).max(120);
    let end_minute = ((u64::from(start_minute) + duration_minutes) % 1440) as u16;
    SavedNeighborCareer {
        career_id: career.id.clone(),
        title: career.label.clone(),
        path_id,
        shift_id: shift_id.to_string(),
        shift_start_minute: start_minute,
        shift_end_minute: end_minute,
        workplace_id,
    }
}

fn assign_career(
    rng: &mut SimRng,
    pack: &ContentPack,
    workplaces: &[SavedWorkplace],
    preference: CareerSlotPreference,
) -> Option<SavedNeighborCareer> {
    if pack.careers.is_empty() {
        return None;
    }
    match preference {
        CareerSlotPreference::NightShift => {
            if let Some((career, shift_id, start, len)) = find_shift_of_kind(pack, SHIFT_NIGHT) {
                return Some(build_career_from_shift(
                    pack, workplaces, career, &shift_id, start, len,
                ));
            }
            let career = &pack.careers[rng.range(pack.careers.len())];
            let mut built = build_career_from_shift(
                pack,
                workplaces,
                career,
                "night",
                career.shift_start,
                career.shift_ticks,
            );
            built.shift_start_minute = 22 * 60;
            built.shift_end_minute = 6 * 60;
            Some(built)
        }
        CareerSlotPreference::LateShiftConflict => {
            if let Some((career, shift_id, start, len)) = find_shift_of_kind(pack, SHIFT_LATE) {
                return Some(build_career_from_shift(
                    pack, workplaces, career, &shift_id, start, len,
                ));
            }
            let career = &pack.careers[rng.range(pack.careers.len())];
            let mut built = build_career_from_shift(
                pack,
                workplaces,
                career,
                "late",
                career.shift_start,
                career.shift_ticks,
            );
            // Guarantees an evening overlap (16:00 to 23:30) for standard dinner scheduling.
            built.shift_start_minute = 16 * 60;
            built.shift_end_minute = 23 * 60 + 30;
            Some(built)
        }
        CareerSlotPreference::DayShift => {
            if let Some((career, shift_id, start, len)) = find_shift_of_kind(pack, SHIFT_DAY)
                .or_else(|| find_shift_of_kind(pack, SHIFT_EARLY))
            {
                return Some(build_career_from_shift(
                    pack, workplaces, career, &shift_id, start, len,
                ));
            }
            let career = &pack.careers[0];
            Some(build_career_from_shift(
                pack,
                workplaces,
                career,
                "standard",
                career.shift_start,
                career.shift_ticks,
            ))
        }
        CareerSlotPreference::General => {
            let daytime: Vec<&CompiledCareer> = pack
                .careers
                .iter()
                .filter(|c| matches!(c.standard_kind, SHIFT_DAY | SHIFT_EARLY))
                .collect();
            let career = if daytime.is_empty() {
                &pack.careers[rng.range(pack.careers.len())]
            } else {
                daytime[rng.range(daytime.len())]
            };
            Some(build_career_from_shift(
                pack,
                workplaces,
                career,
                "standard",
                career.shift_start,
                career.shift_ticks,
            ))
        }
    }
}

fn find_shift_of_kind(pack: &ContentPack, kind: u8) -> Option<(&CompiledCareer, String, u32, u32)> {
    for career in &pack.careers {
        if career.standard_kind == kind && career.standard_weight > 0 {
            return Some((
                career,
                "standard".to_string(),
                career.shift_start,
                career.shift_ticks,
            ));
        }
        for shift in &career.shifts {
            if shift.kind == kind && shift.weight > 0 {
                return Some((
                    career,
                    shift.id.clone(),
                    shift.shift_start,
                    shift.shift_ticks,
                ));
            }
        }
    }
    None
}

fn collect_hobby_pool(pack: &ContentPack) -> Vec<String> {
    let mut tags = std::collections::BTreeSet::new();
    for action in pack
        .objects
        .iter()
        .flat_map(|obj| &obj.interactions)
        .chain(pack.social.iter())
    {
        for tag in &action.tags {
            if tag != &pack.sleep_tag {
                tags.insert(tag.clone());
            }
        }
    }
    tags.into_iter().collect()
}

/// Generates the deterministic persistent neighborhood cast, households,
/// workplaces, sibling family tie, and initial relationships from `seed`.
pub(crate) fn generate_initial(
    world: &mut World,
    pack: &ContentPack,
    seed: u64,
    current_hour: u64,
) -> SavedNeighborhood {
    let mut rng = SimRng::from_seed(seed ^ NEIGHBORHOOD_SEED);
    let hobby_pool = collect_hobby_pool(pack);

    let mut street_idxs = Vec::with_capacity(4);
    for _ in 0..4 {
        let pick = pick_distinct_index(&mut rng, &street_idxs, STREET_NAMES.len());
        street_idxs.push(pick);
    }
    let home_district = STREET_NAMES[street_idxs[0]].to_string();

    let mut surname_idxs = Vec::with_capacity(5);
    for _ in 0..5 {
        let pick = pick_distinct_index(&mut rng, &surname_idxs, SURNAMES.len());
        surname_idxs.push(pick);
    }

    let mut lots = vec![SavedLot {
        id: LotId(0),
        name: "Active Household".into(),
        kind: LotKind::ActiveHousehold,
        district: home_district.clone(),
        household_id: Some(HouseholdId(0)),
        workplace_id: None,
    }];

    let house_specs = [
        (
            LotId(1),
            HouseholdId(1),
            format!("{} {}", 12 + rng.range(45), STREET_NAMES[street_idxs[0]]),
            format!("{} household", SURNAMES[surname_idxs[0]]),
            20_000 + rng.range(18_000) as i64,
        ),
        (
            LotId(2),
            HouseholdId(2),
            format!("{} {}", 10 + rng.range(45), STREET_NAMES[street_idxs[1]]),
            format!("{} household", SURNAMES[surname_idxs[1]]),
            18_000 + rng.range(16_000) as i64,
        ),
        (
            LotId(3),
            HouseholdId(3),
            format!("{} {}", 6 + rng.range(45), STREET_NAMES[street_idxs[2]]),
            format!(
                "{} and {} household",
                SURNAMES[surname_idxs[2]], SURNAMES[surname_idxs[3]]
            ),
            24_000 + rng.range(20_000) as i64,
        ),
        (
            LotId(4),
            HouseholdId(4),
            format!("{} {}", 14 + rng.range(45), STREET_NAMES[street_idxs[3]]),
            format!("{} household", SURNAMES[surname_idxs[4]]),
            16_000 + rng.range(18_000) as i64,
        ),
    ];

    let mut households = Vec::with_capacity(house_specs.len());
    for (lot_id, hh_id, lot_name, hh_name, funds) in house_specs {
        lots.push(SavedLot {
            id: lot_id,
            name: lot_name,
            kind: LotKind::NeighborResidence,
            district: home_district.clone(),
            household_id: Some(hh_id),
            workplace_id: None,
        });
        households.push(SavedNeighborHousehold {
            id: hh_id,
            name: hh_name,
            lot_id,
            funds_cents: funds,
            member_ids: Vec::new(),
        });
    }

    let mut workplaces = Vec::new();
    let mut next_wp_lot = 10_u32;
    if pack.career_paths.is_empty() {
        let lot_id = LotId(next_wp_lot);
        let wp_id = WorkplaceId(0);
        lots.push(SavedLot {
            id: lot_id,
            name: "Center Street Offices".into(),
            kind: LotKind::Workplace,
            district: "Center Street".into(),
            household_id: None,
            workplace_id: Some(wp_id),
        });
        workplaces.push(SavedWorkplace {
            id: wp_id,
            name: "Center Street Offices".into(),
            career_path: "general".into(),
            lot_id,
        });
    } else {
        for (idx, path) in pack.career_paths.iter().enumerate() {
            let lot_id = LotId(next_wp_lot);
            next_wp_lot += 1;
            let wp_id = WorkplaceId(idx as u32);
            lots.push(SavedLot {
                id: lot_id,
                name: path.label.clone(),
                kind: LotKind::Workplace,
                district: "Center Street".into(),
                household_id: None,
                workplace_id: Some(wp_id),
            });
            workplaces.push(SavedWorkplace {
                id: wp_id,
                name: format!("Center Street {}", path.label),
                career_path: path.id.clone(),
                lot_id,
            });
        }
    }

    lots.push(SavedLot {
        id: LotId(99),
        name: "Cedar Park".into(),
        kind: LotKind::Park,
        district: home_district,
        household_id: None,
        workplace_id: None,
    });

    // Collect existing residents (without touching SimIdAllocator).
    let mut resident_ids: Vec<u32> = world
        .try_query_filtered::<&SimId, (
            bevy_ecs::prelude::With<Agent>,
            bevy_ecs::prelude::Without<Visitor>,
        )>()
        .map_or_else(Vec::new, |mut q| q.iter(world).map(|id| id.0).collect());
    resident_ids.sort_unstable();
    resident_ids.dedup();

    // Draw distinct first names and minority unusual habits separately from careers.
    let mut fem_idxs = Vec::new();
    let mut masc_idxs = Vec::new();
    let mut drawn_names = Vec::with_capacity(BLUEPRINTS.len());
    let slot_surnames = [
        SURNAMES[surname_idxs[1]],
        SURNAMES[surname_idxs[0]],
        SURNAMES[surname_idxs[0]],
        SURNAMES[surname_idxs[2]],
        SURNAMES[surname_idxs[3]],
        SURNAMES[surname_idxs[4]],
    ];
    for (idx, bp) in BLUEPRINTS.iter().enumerate() {
        let first = if bp.presentation == "feminine" {
            let pick = pick_distinct_index(&mut rng, &fem_idxs, FEMININE_FIRST_NAMES.len());
            fem_idxs.push(pick);
            FEMININE_FIRST_NAMES[pick]
        } else {
            let pick = pick_distinct_index(&mut rng, &masc_idxs, MASCULINE_FIRST_NAMES.len());
            masc_idxs.push(pick);
            MASCULINE_FIRST_NAMES[pick]
        };
        drawn_names.push(format!("{first} {}", slot_surnames[idx]));
    }

    let habit_first = pick_distinct_index(&mut rng, &[], HABIT_POOL.len());
    let habit_second = pick_distinct_index(&mut rng, &[habit_first], HABIT_POOL.len());
    let mut habit_draws = [None; BLUEPRINTS.len()];
    habit_draws[0] = Some(HABIT_POOL[habit_first]);
    habit_draws[4] = Some(HABIT_POOL[habit_second]);

    // Draw all 6 personal profiles first, independently of career assignments.
    let profiles: Vec<DrawnProfile> = BLUEPRINTS
        .iter()
        .map(|bp| draw_personal_profile(&mut rng, pack, &hobby_pool, bp.presentation))
        .collect();

    let mut neighbors = Vec::with_capacity(BLUEPRINTS.len());
    for (idx, (bp, profile)) in BLUEPRINTS.iter().zip(profiles.into_iter()).enumerate() {
        let sim_id = SimId(NEIGHBOR_SIM_ID_BASE + idx as u32);
        let household = &mut households[bp.household_slot];
        household.member_ids.push(sim_id);
        let career = assign_career(&mut rng, pack, &workplaces, bp.career_preference);
        let habits = habit_draws[idx]
            .filter(|_| bp.has_habit)
            .map(|kind| SavedNeighborHabit {
                kind,
                intensity: (55 + rng.range(41)) as u8,
                triggered_count: 0,
            })
            .into_iter()
            .collect();
        let summary = match &career {
            Some(c) => format!("Settling in at {} ({}).", household.name, c.title),
            None => format!("At home in {}.", household.name),
        };
        neighbors.push(SavedNeighbor {
            sim: sim_id,
            name: drawn_names[idx].clone(),
            household_id: household.id,
            home_lot: household.lot_id,
            location: PersonLocation::AtHome {
                lot: household.lot_id,
            },
            appearance: profile.appearance,
            traits: profile.traits,
            hobbies: profile.hobbies,
            personality: profile.personality,
            shyness: profile.shyness,
            honesty: profile.honesty,
            satisfaction: profile.satisfaction,
            needs: [NEED_MAX - 8.0; NEED_COUNT],
            career,
            habits,
            relationships: Vec::new(),
            met_sims: Vec::new(),
            last_story_summary: summary,
        });
    }

    // Sibling pair: slots 1 and 2 share household 0 and surname, stored in
    // neighbor_family so pre-promotion IDs stay separate from household SimIdAllocator.
    let mut neighbor_family = FamilyTies::default();
    if neighbors.len() >= 3 {
        let sib_a = neighbors[1].sim.0;
        let sib_b = neighbors[2].sim.0;
        neighbor_family.set(sib_a, sib_b, Some(Relation::Sibling));
        set_feeling(&mut neighbors[1].relationships, sib_b, 0.55);
        set_feeling(&mut neighbors[2].relationships, sib_a, 0.55);
        add_met(&mut neighbors[1].met_sims, sib_b);
        add_met(&mut neighbors[2].met_sims, sib_a);
    }

    // Household-neighbor relationships and met tracking:
    // Resident 0 & 2 know several neighbors; Resident 1 has NOT met slots 1 & 4 yet.
    let mut resident_relationships = Vec::new();
    let warm_resident = *resident_ids.last().unwrap_or(&0);
    let shy_unmet_resident = resident_ids.get(1).copied();

    for (idx, neighbor) in neighbors.iter_mut().enumerate() {
        // Co-residents know each other.
        for (other_idx, other_bp) in BLUEPRINTS.iter().enumerate() {
            if idx != other_idx && BLUEPRINTS[idx].household_slot == other_bp.household_slot {
                let other_id = NEIGHBOR_SIM_ID_BASE + other_idx as u32;
                set_feeling(&mut neighbor.relationships, other_id, 0.42);
                add_met(&mut neighbor.met_sims, other_id);
            }
        }

        for &res_id in &resident_ids {
            // Keep resident[1] (Bill) strictly unmet with Elena (idx 1) and Priya (idx 4)
            // so Introduce is immediately playable during dinner.
            let is_unmet_pair = shy_unmet_resident == Some(res_id) && (idx == 1 || idx == 4)
                || idx == 5 && res_id != warm_resident;
            if is_unmet_pair {
                continue;
            }
            let base = if res_id == warm_resident {
                match idx {
                    0 => 0.34,
                    1 => 0.42,
                    2 => 0.18,
                    3 => 0.24,
                    4 => 0.12,
                    _ => -0.06,
                }
            } else {
                match idx {
                    0 => 0.22,
                    2 => 0.15,
                    3 => 0.10,
                    _ => 0.05,
                }
            };
            set_feeling(&mut neighbor.relationships, res_id, base);
            resident_relationships.push((res_id, neighbor.sim.0, base));
            add_met(&mut neighbor.met_sims, res_id);
        }
    }
    resident_relationships.sort_by_key(|(r, n, _)| (*r, *n));

    SavedNeighborhood {
        initialized: true,
        rng,
        last_story_hour: current_hour,
        active_household_id: HouseholdId(0),
        active_lot_id: LotId(0),
        lots,
        workplaces,
        households,
        neighbors,
        resident_relationships,
        neighbor_family,
    }
}

pub(crate) fn set_feeling(entries: &mut Vec<(u32, f32)>, other: u32, value: f32) {
    let clamped = value.clamp(-1.0, 1.0);
    if clamped == 0.0 {
        entries.retain(|(id, _)| *id != other);
        return;
    }
    match entries.binary_search_by_key(&other, |(id, _)| *id) {
        Ok(pos) => entries[pos].1 = clamped,
        Err(pos) => entries.insert(pos, (other, clamped)),
    }
}

pub(crate) fn add_met(met: &mut Vec<u32>, other: u32) {
    if let Err(pos) = met.binary_search(&other) {
        met.insert(pos, other);
    }
}

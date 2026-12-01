use bevy_ecs::prelude::*;
use terri_core::{
    chores::{ChoreAssignment, ChoreEpisode, ChoreKey, ChoreKind, ChoreProfile},
    Agent, AtWork, Career, Commuting, Eating, FnvHasher, Footprint, NeedId, Needs, Position,
    SimRng, TileGrid,
};

pub(super) const DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS: u16 = 250;
const UNEMPLOYED_WORK_UNITS: u64 = 100;
const UNEMPLOYED_CHORE_ODDS: f32 = 1.5;
const HOME_ALONE_CHORE_ODDS: f32 = 3.0;

pub fn willingness(
    profile: &ChoreProfile,
    kind: ChoreKind,
    cleanliness: f32,
    readiness: f32,
    mood: f32,
) -> f32 {
    let responsibility = f32::from(profile.responsibility) / 100.0;
    let history = f32::from(profile.commitment) / 100.0;
    let preference = f32::from(profile.preferences[kind.index()]) / 100.0;
    (0.04
        + 0.45 * responsibility
        + 0.18 * history
        + 0.18 * cleanliness.clamp(0.0, 1.0)
        + 0.14 * preference
        + 0.05 * mood.clamp(-1.0, 1.0))
    .clamp(0.01, 0.98)
        * readiness.clamp(0.0, 1.0)
}

pub fn enjoyment(profile: &ChoreProfile, kind: ChoreKind) -> f32 {
    f32::from(profile.preferences[kind.index()]) / 100.0
}

pub(super) fn daily_threshold(rng: &SimRng, episode: &ChoreEpisode) -> f32 {
    let mut seed = FnvHasher::default();
    seed.write_bytes(b"chore-daily-v1");
    for part in [
        rng.stream_selector(),
        u64::from(episode.id),
        u64::from(episode.owner),
        episode.day,
    ] {
        seed.write_u64(part);
    }
    SimRng::from_seed(seed.finish()).next_f32()
}

#[cfg(test)]
pub(super) fn seed_for_daily_threshold(
    episode: &ChoreEpisode,
    thresholds: std::ops::Range<f32>,
) -> u64 {
    (0..100_000)
        .find(|&seed| thresholds.contains(&daily_threshold(&SimRng::from_seed(seed), episode)))
        .expect("a seeded threshold falls in the requested range")
}

#[derive(Default)]
pub(super) struct DailyDecisionInputs {
    mood: Option<f32>,
    company_odds: Option<f32>,
}

pub(super) fn daily_chance_reaches(
    world: &World,
    person: Entity,
    willingness_at_mood: impl Fn(f32) -> f32,
    read_mood: impl FnOnce() -> f32,
    day_progress: f32,
    threshold: f32,
    inputs: &mut DailyDecisionInputs,
) -> bool {
    let boost_from = unemployment_boost_origin(world, person);
    let chance_at_mood = |mood| scale_odds(willingness_at_mood(mood), 1.0 + day_progress);
    let upper = |chance| {
        if boost_from.is_some() {
            scale_odds(chance, HOME_ALONE_CHORE_ODDS)
        } else {
            chance
        }
    };
    if threshold >= upper(chance_at_mood(1.0)) {
        return false;
    }
    let chance = chance_at_mood(*inputs.mood.get_or_insert_with(read_mood));
    let Some(from) = boost_from else {
        return threshold < chance;
    };
    // A qualifying unemployed Sim receives at least the odds for having company.
    threshold < scale_odds(chance, UNEMPLOYED_CHORE_ODDS)
        || (threshold < upper(chance)
            && threshold
                < scale_odds(
                    chance,
                    *inputs
                        .company_odds
                        .get_or_insert_with(|| company_odds(world, person, from)),
                ))
}

pub(super) fn scale_odds(chance: f32, multiplier: f32) -> f32 {
    let weighted = chance * multiplier;
    weighted / (1.0 - chance + weighted)
}

pub(crate) fn autonomous_chance(world: &World, person: Entity, baseline: f32) -> f32 {
    if baseline == 0.0 || baseline >= 1.0 {
        return baseline;
    }
    unemployment_boost_origin(world, person).map_or(baseline, |from| {
        scale_odds(baseline, company_odds(world, person, from))
    })
}

fn unemployment_boost_origin(world: &World, person: Entity) -> Option<(i32, i32)> {
    if world.get::<Career>(person).is_some() {
        return None;
    }
    let pack = world.resource::<crate::Content>().0;
    if world.get::<Needs>(person).is_none_or(|needs| {
        NeedId::ALL
            .into_iter()
            .any(|need| needs.get(need) <= pack.tuning.mood_critical_need_level)
    }) {
        return None;
    }
    world.get::<Position>(person).map(tile)
}

fn tile(position: &Position) -> (i32, i32) {
    (position.x.round() as i32, position.y.round() as i32)
}

fn company_odds(world: &World, person: Entity, from: (i32, i32)) -> f32 {
    let pack = world.resource::<crate::Content>().0;
    let mut distances = None;
    let has_company = world
        .try_query_filtered::<Entity, With<Agent>>()
        .is_some_and(|mut people| {
            people.iter(world).any(|other| {
                other != person
                    && world.get::<Needs>(other).is_some()
                    && world.get::<AtWork>(other).is_none()
                    && world.get::<Commuting>(other).is_none()
                    && !crate::systems::circadian::is_asleep(pack, world.get::<Eating>(other))
                    && world.get::<Position>(other).map(tile).is_some_and(|to| {
                        distances
                            .get_or_insert_with(|| {
                                world.resource::<TileGrid>().distance_field(from)
                            })
                            .as_ref()
                            .is_some_and(|field| {
                                field.distance_to_adjacent(to, Footprint::SINGLE).is_some()
                            })
                    })
            })
        });
    if has_company {
        UNEMPLOYED_CHORE_ODDS
    } else {
        HOME_ALONE_CHORE_ODDS
    }
}

pub(super) struct Assignee<'a> {
    pub profile: &'a ChoreProfile,
    pub unemployed: bool,
}

pub(super) fn assign(
    keys: &[(ChoreKey, u32)],
    candidates: &[Assignee<'_>],
    week: u64,
    unemployed_assignment_hundredths: u16,
    rng: &mut SimRng,
    existing: &[ChoreAssignment],
) -> Vec<ChoreAssignment> {
    if candidates.is_empty() {
        return vec![];
    }
    // Compare assigned work against each person's capacity in integer units.
    let employed_work_units = u64::from(unemployed_assignment_hundredths);
    let work_units: Vec<_> = candidates
        .iter()
        .map(|candidate| {
            if candidate.unemployed {
                UNEMPLOYED_WORK_UNITS
            } else {
                employed_work_units
            }
        })
        .collect();
    let mut work = vec![0u64; candidates.len()];
    let mut assignments: Vec<_> = existing
        .iter()
        .filter(|a| {
            keys.iter().any(|(k, _)| *k == a.key)
                && candidates.iter().any(|c| c.profile.sim_id == a.owner)
        })
        .cloned()
        .collect();
    for assignment in &assignments {
        let index = candidates
            .iter()
            .position(|c| c.profile.sim_id == assignment.owner)
            .unwrap();
        let cost = keys.iter().find(|(k, _)| *k == assignment.key).unwrap().1;
        work[index] += u64::from(cost) * work_units[index];
    }
    let mut ordered: Vec<_> = keys
        .iter()
        .copied()
        .filter(|(key, _)| !assignments.iter().any(|a| a.key == *key))
        .collect();
    ordered.sort_by_key(|(key, cost)| (std::cmp::Reverse(*cost), *key));
    for (key, cost) in ordered {
        let min = *work.iter().min().unwrap();
        let choices: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(i, _)| work[*i] <= min + u64::from(cost / 2) * work_units[*i])
            .map(|(i, candidate)| {
                let preference = f32::from(candidate.profile.preferences[key.kind.index()]);
                let capacity = employed_work_units as f32 / work_units[i] as f32;
                (i, (1.2 + preference / 100.0) * capacity)
            })
            .collect();
        let total: f32 = choices.iter().map(|c| c.1).sum();
        let mut draw = rng.next_f32() * total;
        let mut selected = choices.last().unwrap().0;
        for (i, weight) in choices {
            if draw < weight {
                selected = i;
                break;
            }
            draw -= weight;
        }
        work[selected] += u64::from(cost) * work_units[selected];
        assignments.push(ChoreAssignment {
            key,
            owner: candidates[selected].profile.sim_id,
            week,
        });
    }
    assignments.sort_by_key(|a| a.key);
    assignments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreachable_housemate_does_not_reduce_the_home_alone_boost() {
        let mut sim = crate::Sim::new_with_lot(5, 5);
        let world = sim.world_mut();
        let person = world
            .spawn((Agent, Needs::all_at(100.0), Position { x: 0.0, y: 2.0 }))
            .id();
        world.spawn((Agent, Needs::all_at(100.0), Position { x: 4.0, y: 2.0 }));
        assert_eq!(autonomous_chance(world, person, 0.4), 0.5);

        let mut grid = world.resource_mut::<TileGrid>();
        for y in 0..5 {
            grid.set_edge_blocked((1, y), (2, y), true);
        }
        assert!((autonomous_chance(world, person, 0.4) - 2.0 / 3.0).abs() < 0.000_001);
    }

    #[test]
    fn daily_probability_bounds_skip_unneeded_mood_and_company_reads() {
        let mut sim = crate::Sim::new_with_lot(5, 5);
        let world = sim.world_mut();
        let person = world
            .spawn((Agent, Needs::all_at(100.0), Position { x: 0.0, y: 2.0 }))
            .id();
        world.spawn((Agent, Needs::all_at(100.0), Position { x: 4.0, y: 2.0 }));
        let willingness = |mood| 0.4 + 0.05 * mood;
        let mut inputs = DailyDecisionInputs::default();

        assert!(!daily_chance_reaches(
            world,
            person,
            willingness,
            || panic!("mood cannot change this result"),
            0.0,
            scale_odds(willingness(1.0), HOME_ALONE_CHORE_ODDS),
            &mut inputs,
        ));
        assert!(daily_chance_reaches(
            world,
            person,
            willingness,
            || 0.0,
            0.0,
            0.45,
            &mut inputs,
        ));
        assert_eq!(inputs.company_odds, None);
        for threshold in [0.49, 0.5, 0.55] {
            let uncached = autonomous_chance(world, person, 0.4);
            assert_eq!(
                daily_chance_reaches(
                    world,
                    person,
                    willingness,
                    || panic!("mood was already read"),
                    0.0,
                    threshold,
                    &mut inputs,
                ),
                threshold < uncached,
            );
        }
        assert_eq!(inputs.company_odds, Some(UNEMPLOYED_CHORE_ODDS));
    }

    #[test]
    fn responsibility_history_and_preference_independently_change_daily_willingness() {
        let neutral = ChoreProfile::neutral(0);
        let base = willingness(&neutral, ChoreKind::Floors, 0.5, 1.0, 0.0);
        for changed in [
            ChoreProfile {
                responsibility: 90,
                ..neutral.clone()
            },
            ChoreProfile {
                commitment: 90,
                ..neutral.clone()
            },
            ChoreProfile {
                preferences: [0, 80, 0, 0],
                ..neutral.clone()
            },
        ] {
            assert!(willingness(&changed, ChoreKind::Floors, 0.5, 1.0, 0.0) > base);
        }
        assert_eq!(willingness(&neutral, ChoreKind::Floors, 0.5, 0.0, 0.0), 0.0);
        assert_eq!(
            enjoyment(
                &ChoreProfile {
                    preferences: [80, -80, 0, 0],
                    ..neutral.clone()
                },
                ChoreKind::Floors
            ),
            -0.8
        );
        assert_eq!(
            enjoyment(
                &ChoreProfile {
                    preferences: [80, -80, 0, 0],
                    ..neutral
                },
                ChoreKind::Dishes
            ),
            0.8
        );
    }

    #[test]
    fn weekly_assignment_uses_chore_preference_and_balances_work_without_responsibility_bias() {
        let key = ChoreKey {
            kind: ChoreKind::Floors,
            target: 0,
        };
        let profiles = [
            ChoreProfile {
                preferences: [0, -100, 0, 0],
                ..ChoreProfile::neutral(0)
            },
            ChoreProfile {
                preferences: [0, 100, 0, 0],
                ..ChoreProfile::neutral(1)
            },
        ];
        let employed = |profile| Assignee {
            profile,
            unemployed: false,
        };
        let candidates = profiles.each_ref().map(employed);
        let preferred = (0..512)
            .filter(|seed| {
                assign(
                    &[(key, 100)],
                    &candidates,
                    0,
                    DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS,
                    &mut SimRng::from_seed(*seed),
                    &[],
                )[0]
                .owner
                    == 1
            })
            .count();
        assert!(preferred > 400);
        let mut changed = profiles.clone();
        changed[0].responsibility = 0;
        changed[1].responsibility = 100;
        let keys = (0..8)
            .map(|target| (ChoreKey { target, ..key }, 100))
            .collect::<Vec<_>>();
        let a = assign(
            &keys,
            &candidates,
            3,
            DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS,
            &mut SimRng::from_seed(27),
            &[],
        );
        assert_eq!(
            a,
            assign(
                &keys,
                &changed.each_ref().map(employed),
                3,
                DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS,
                &mut SimRng::from_seed(27),
                &[]
            )
        );
        assert_eq!(a.iter().filter(|a| a.owner == 0).count(), 4);
    }

    #[test]
    fn the_new_default_raises_both_assignment_weight_and_workload_capacity() {
        let profiles = [ChoreProfile::neutral(0), ChoreProfile::neutral(1)];
        let candidates = [
            Assignee {
                profile: &profiles[0],
                unemployed: true,
            },
            Assignee {
                profile: &profiles[1],
                unemployed: false,
            },
        ];
        let key = |target| ChoreKey {
            kind: ChoreKind::Floors,
            target,
        };
        let seed = (0..100)
            .find(|seed| (0.61..0.70).contains(&SimRng::from_seed(*seed).next_f32()))
            .unwrap();
        let owners = |keys: &[_], multiplier, existing: &[_]| {
            assign(
                keys,
                &candidates,
                0,
                multiplier,
                &mut SimRng::from_seed(seed),
                existing,
            )
        };
        let default = DEFAULT_UNEMPLOYED_ASSIGNMENT_HUNDREDTHS;
        let first = [(key(0), 100)];
        assert_eq!(owners(&first, 150, &[])[0].owner, 1);
        assert_eq!(owners(&first, default, &[])[0].owner, 0);

        // This new duty admits only the least-loaded candidate. The first Sim
        // already owns twice the estimated work of the second.
        let workloads = [(key(0), 200), (key(1), 100), (key(2), 1)];
        let existing = [
            ChoreAssignment {
                key: key(0),
                owner: 0,
                week: 0,
            },
            ChoreAssignment {
                key: key(1),
                owner: 1,
                week: 0,
            },
        ];
        assert_eq!(owners(&workloads, 150, &existing)[2].owner, 1);
        assert_eq!(owners(&workloads, default, &existing)[2].owner, 0);
    }
}

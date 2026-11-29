//! Deterministic month-scale observation of the shipped household.
//!
//! With no arguments it prints satisfaction and mood at fixed days. With
//! `--mode mood-total` it measures, per housemate, how often the sum of
//! mood rows before the 100 limit is above 85 over four game weeks
//! (measurement 1 in `docs/specs/2026-11-28-illness.md`).
use bevy_ecs::prelude::Entity;
use terri_core::{Satisfaction, SimName};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match mode(&args).as_deref() {
        None => default_report(),
        Some("mood-total") => mood_total(),
        Some(other) => panic!("unknown mode {other}"),
    }
}

/// The value after `--mode`, if any.
fn mode(args: &[String]) -> Option<String> {
    let at = args.iter().position(|arg| arg == "--mode")?;
    Some(args.get(at + 1).expect("--mode needs a value").clone())
}

fn default_report() {
    let mut sim = terri_sim::Sim::new_from_shipped_lot();
    let days = [0, 1, 7, 30, 90, 180, 365];
    println!("day,name,satisfaction,mood");
    let mut elapsed = 0;
    for day in days {
        while elapsed < day * 1440 {
            sim.tick();
            elapsed += 1;
        }
        let mut query = sim
            .world()
            .try_query::<(Entity, &SimName, &Satisfaction)>()
            .unwrap();
        let mut rows: Vec<_> = query
            .iter(sim.world())
            .map(|(entity, name, score)| {
                let mood = sim.mood_of(entity.index_u32()).unwrap().overall_score;
                (name.0.clone(), score.value(), mood)
            })
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, score, mood) in rows {
            println!("{day},{name},{score:.3},{mood:.3}");
        }
    }
}

/// The smallest proposed peak illness penalty is 15, so a total above
/// `100 - 15` would hide part of it under the limit.
const HIDDEN_ABOVE: f32 = 85.0;
const FOUR_WEEKS: u32 = 4 * 7 * 1440;

#[derive(Default)]
struct TotalCount {
    observed: u32,
    above: u32,
    max: f32,
}

fn mood_total() {
    let mut sim = terri_sim::Sim::new_from_shipped_lot();
    let mut counts: std::collections::BTreeMap<String, TotalCount> = Default::default();
    for _ in 0..FOUR_WEEKS {
        sim.tick();
        let mut query = sim.world().try_query::<(Entity, &SimName)>().unwrap();
        let people: Vec<_> = query
            .iter(sim.world())
            .map(|(entity, name)| (entity.index_u32(), name.0.clone()))
            .collect();
        for (index, name) in people {
            let Some(mood) = sim.mood_of(index) else {
                continue;
            };
            let total: f32 = mood.moodlets.iter().map(|row| row.score).sum();
            let count = counts.entry(name).or_insert_with(|| TotalCount {
                max: f32::NEG_INFINITY,
                ..Default::default()
            });
            count.observed += 1;
            count.above += u32::from(total > HIDDEN_ABOVE);
            count.max = count.max.max(total);
        }
    }
    println!("name,minutes_observed,minutes_above_85,share,max_total");
    for (name, count) in counts {
        let share = f64::from(count.above) / f64::from(count.observed.max(1));
        println!(
            "{name},{},{},{share:.4},{:.3}",
            count.observed, count.above, count.max
        );
    }
}

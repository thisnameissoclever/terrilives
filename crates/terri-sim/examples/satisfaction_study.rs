//! Deterministic month-scale observation of the shipped household.
//!
//! With no arguments it prints satisfaction and mood at fixed days. The
//! modes are the measurements in `docs/specs/2026-11-28-illness.md`
//! ([IL-measure]); their results are in
//! `docs/specs/2026-11-28-illness-verification.md`.
//!
//! - `--mode mood-total`: measurement 1, how often each housemate's sum of
//!   mood rows before the 100 limit is above 85 over four game weeks.
//! - `--mode flu`: measurement 2, life satisfaction after an admin-started
//!   illness against a control without it.
//! - `--mode shift-days`: measurement 3, analytic part: shift days and off
//!   days in the three-worker household, and the daily chance they imply.
//! - `--mode first-cases --seeds N [--household shipped]`: measurement 3,
//!   seeded part, and measurement 5: first cases and days ill per game year.
//! - `--mode sick-days --seeds N`: illness slice 2's sick days
//!   (`docs/superpowers/plans/2026-11-30-illness-slice-2.md` Task 10), with
//!   the share at 0 as a missed-shift control; results in
//!   `docs/specs/2026-11-30-illness-slice-2-verification.md`.
//! - `--mode need-zero --seeds N`: the same cases at the shipped share, with
//!   the minutes the subject spends at hunger 0 and at energy 0.
//!   `--only 1:Flu:7,0:Cold:4` limits it to those cases, and
//!   `--neutral walk,sleep,decay` gives the ill those effects at a well
//!   housemate's values, so a result can be attributed to an effect.
//! - `--mode need-trace --seed S --kind cold|flu|well --days D [--need
//!   hunger|energy]`: one case minute by minute around the subject's first
//!   empty need.
//!
//! `--cold-chance`, `--flu-chance`, `--cold-loss` and `--flu-loss` replace
//! the shipped values for a trial run without editing `content/tuning.toml`.
use bevy_ecs::prelude::{Entity, With};
use terri_core::admin::{AdminChange, AdminEdit};
use terri_core::{Agent, Career, CommandQueue, Satisfaction, SimCommand, SimId, SimName};
use terri_data::ContentPack;
use terri_sim::{Content, Sim};

/// The shipped tuning's kind codes.
const COLD: u16 = 1;
const FLU: u16 = 2;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match value(&args, "--mode").as_deref() {
        None => default_report(),
        Some("mood-total") => mood_total(),
        Some("flu") => flu(&args),
        Some("shift-days") => shift_days(&args),
        Some("first-cases") => first_cases(&args),
        Some("sick-days") => sick_days(&args),
        Some("need-zero") => need_zero(&args),
        Some("need-trace") => need_trace(&args),
        Some(other) => panic!("unknown mode {other}"),
    }
}

/// The value after `flag`, if any.
fn value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == flag)?;
    Some(args.get(at + 1).expect("the flag needs a value").clone())
}

fn number(args: &[String], flag: &str) -> Option<f32> {
    value(args, flag).map(|text| text.parse().expect("a number"))
}

/// The shipped pack with any chance or loss overrides, and with both daily
/// chances at zero when `no_rolls` is set, so no illness begins by a roll.
fn study_pack(args: &[String], no_rolls: bool) -> &'static ContentPack {
    let mut pack = terri_data::pack().clone();
    for kind in &mut pack.illness.kinds {
        let (chance, loss) = match kind.code {
            COLD => ("--cold-chance", "--cold-loss"),
            FLU => ("--flu-chance", "--flu-loss"),
            _ => continue,
        };
        if let Some(chance) = number(args, chance) {
            kind.daily_chance = chance;
        }
        if let Some(loss) = number(args, loss) {
            kind.satisfaction_loss_per_day = loss;
        }
        if no_rolls {
            kind.daily_chance = 0.0;
        }
        // `--neutral walk,sleep,decay` sets those illness effects to a
        // well housemate's values, to attribute a measured result.
        for effect in value(args, "--neutral")
            .iter()
            .flat_map(|list| list.split(','))
        {
            match effect {
                "walk" => kind.extra_walk_ticks = 0,
                "sleep" => kind.sleep_length = 1.0,
                "decay" => kind.need_decay = [1.0; terri_core::NEED_COUNT],
                other => panic!("--neutral walk,sleep,decay, not {other}"),
            }
        }
    }
    Box::leak(Box::new(pack))
}

fn day_ticks(sim: &Sim) -> u64 {
    u64::from(sim.world().resource::<Content>().0.tuning.day_ticks)
}

fn now(sim: &Sim) -> u64 {
    sim.world().resource::<terri_core::SimClock>().tick
}

/// The living housemates in ascending `SimId` order.
fn housemates(sim: &Sim) -> Vec<(SimId, Entity, String)> {
    let mut query = sim
        .world()
        .try_query_filtered::<(Entity, &SimId, &SimName), With<Agent>>()
        .unwrap();
    let mut people: Vec<_> = query
        .iter(sim.world())
        .map(|(entity, id, name)| (*id, entity, name.0.clone()))
        .collect();
    people.sort_by_key(|(id, _, _)| *id);
    people
}

fn default_report() {
    let mut sim = Sim::new_from_shipped_lot();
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
    let mut sim = Sim::new_from_shipped_lot();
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

/// One arm of measurement 2: the chosen housemate set to life satisfaction
/// 100 through the admin panel, and in the ill arm also given the illness
/// at tick 0. Both arms make the same satisfaction edit, so they differ
/// only by the illness.
fn flu_arm(
    pack: &'static ContentPack,
    subject: usize,
    ill: Option<(u16, u32)>,
) -> (Sim, SimId, Entity) {
    let mut sim = Sim::new_household_with_content(Content(pack), pack.tuning.rng_seed);
    let (subject, entity, _) = housemates(&sim)[subject].clone();
    sim.begin_admin().expect("the panel opens at tick 0");
    let mut edits = vec![AdminEdit::SetSatisfaction {
        sim: subject.0,
        value: 100.0,
    }];
    if let Some((kind, days)) = ill {
        edits.push(AdminEdit::StartIllness {
            sim: subject.0,
            kind: u32::from(kind),
            length_days: days,
            elapsed_minutes: 0,
        });
    }
    sim.admin_apply(AdminChange { edits })
        .expect("the study's edits apply");
    sim.end_admin();
    (sim, subject, entity)
}

#[derive(Default)]
struct MoodRange {
    min: f32,
    sum: f64,
    minutes: u32,
}

impl MoodRange {
    fn add(&mut self, mood: f32) {
        self.min = if self.minutes == 0 {
            mood
        } else {
            self.min.min(mood)
        };
        self.sum += f64::from(mood);
        self.minutes += 1;
    }

    fn mean(&self) -> f64 {
        self.sum / f64::from(self.minutes.max(1))
    }
}

fn satisfaction(sim: &Sim, entity: Entity) -> f32 {
    sim.world().get::<Satisfaction>(entity).unwrap().value()
}

/// Measurement 2: life satisfaction at recovery and two days later, ill
/// arm against control, for each case. No illness begins by a roll in
/// either arm. The moods show whether the ill arm also lost the gain from
/// mood above 15 or took the ordinary loss below -15.
fn flu(args: &[String]) {
    let pack = study_pack(args, true);
    // `--subject N` picks the housemate by `SimId` order; the first by default.
    let who = number(args, "--subject").map_or(0, |n| n as usize);
    println!(
        "kind,days,loss_per_day,control_at_recovery,ill_at_recovery,difference_at_recovery,\
         difference_two_days_later,control_mood_min,control_mood_mean,ill_mood_min,ill_mood_mean"
    );
    for (kind, days) in [(FLU, 14), (FLU, 7), (COLD, 3), (COLD, 6)] {
        let loss = pack.illness.kind(kind).unwrap().satisfaction_loss_per_day;
        let (mut control, _, control_entity) = flu_arm(pack, who, None);
        let (mut ill, subject, ill_entity) = flu_arm(pack, who, Some((kind, days)));
        let (mut control_mood, mut ill_mood) = (MoodRange::default(), MoodRange::default());
        let recovery = u64::from(days) * day_ticks(&ill);
        while now(&ill) < recovery {
            control.tick();
            ill.tick();
            control_mood.add(
                control
                    .mood_of(control_entity.index_u32())
                    .unwrap()
                    .overall_score,
            );
            ill_mood.add(ill.mood_of(ill_entity.index_u32()).unwrap().overall_score);
        }
        assert!(
            ill.illness_of(ill_entity.index_u32()).is_none(),
            "{subject:?} recovered on the last minute"
        );
        let at_recovery = (
            satisfaction(&control, control_entity),
            satisfaction(&ill, ill_entity),
        );
        for _ in 0..2 * day_ticks(&ill) {
            control.tick();
            ill.tick();
        }
        let later = satisfaction(&control, control_entity) - satisfaction(&ill, ill_entity);
        let label = &pack.illness.kind(kind).unwrap().label;
        println!(
            "{label},{days},{loss},{:.3},{:.3},{:.3},{later:.3},{:.2},{:.2},{:.2},{:.2}",
            at_recovery.0,
            at_recovery.1,
            at_recovery.0 - at_recovery.1,
            control_mood.min,
            control_mood.mean(),
            ill_mood.min,
            ill_mood.mean(),
        );
    }
}

/// The [P7] household: Bill and Casey take the office job at tick 0 beside
/// Tim, so all three housemates work.
fn three_workers(pack: &'static ContentPack, seed: u64) -> Sim {
    let mut sim = Sim::new_household_with_content(Content(pack), seed);
    let office = pack
        .career_paths
        .iter()
        .position(|path| path.id == "office")
        .expect("the office path is shipped") as u32;
    for (_, entity, name) in housemates(&sim) {
        if sim.world().get::<Career>(entity).is_none() {
            assert!(matches!(name.as_str(), "Bill" | "Casey"), "{name}");
            sim.world_mut()
                .resource_mut::<CommandQueue>()
                .push(SimCommand::AssignCareer {
                    agent: entity.index_u32(),
                    path: office,
                });
        }
    }
    sim.flush_commands();
    for (_, entity, name) in housemates(&sim) {
        assert!(
            sim.world().get::<Career>(entity).is_some(),
            "{name} holds a job"
        );
    }
    sim
}

/// The roll's own test of a shift day ([P3] in the slice 1 plan): a
/// settled shift with time worked whose scheduled end lies in the day
/// before the roll minute `at`.
fn worked_shift(sim: &Sim, who: SimId, at: u64) -> bool {
    let from = at.saturating_sub(day_ticks(sim));
    sim.world()
        .resource::<terri_sim::attendance::Attendance>()
        .outcomes
        .iter()
        .any(|outcome| {
            outcome.sim == who.0
                && outcome.worked_minutes > 0.0
                && (from..at).contains(&outcome.end_tick)
        })
}

fn is_roll_minute(sim: &Sim) -> bool {
    let pack = sim.world().resource::<Content>().0;
    now(sim) % day_ticks(sim) == u64::from(pack.illness.roll_minute)
}

/// Measurement 3, analytic part: shift days and off days per housemate over
/// one game year (28 days) with no illness, sampled at each roll minute with
/// the roll's own test, and the combined daily chance that gives one first
/// case per year once the days spent ill are taken out. The chance is split
/// between the kinds in the ratio of their current chances.
fn shift_days(args: &[String]) {
    let pack = study_pack(args, true);
    let mut sim = three_workers(pack, pack.tuning.rng_seed);
    let people = housemates(&sim);
    let mut counts = vec![(0u32, 0u32); people.len()];
    for _ in 0..FOUR_WEEKS {
        sim.tick();
        if !is_roll_minute(&sim) {
            continue;
        }
        for (slot, (id, _, _)) in counts.iter_mut().zip(&people) {
            if worked_shift(&sim, *id, now(&sim)) {
                slot.0 += 1;
            } else {
                slot.1 += 1;
            }
        }
    }
    let shipped = terri_data::pack();
    let (cold, flu) = (
        shipped.illness.kind(COLD).unwrap(),
        shipped.illness.kind(FLU).unwrap(),
    );
    let multiplier = f64::from(flu.shift_multiplier);
    assert_eq!(
        cold.shift_multiplier, flu.shift_multiplier,
        "one multiplier"
    );
    println!("name,shift_days,off_days");
    let mut weight = 0.0;
    let mut days = 0.0;
    for ((_, _, name), (shift, off)) in people.iter().zip(&counts) {
        println!("{name},{shift},{off}");
        weight += f64::from(*off) + f64::from(*shift) * multiplier;
        days += f64::from(*off + *shift);
    }
    let cold_share = f64::from(cold.daily_chance) / f64::from(cold.daily_chance + flu.daily_chance);
    let mean_days =
        |kind: &terri_data::pack::IllnessKind| f64::from(kind.min_days + kind.max_days) / 2.0;
    let ill_days = cold_share * mean_days(cold) + (1.0 - cold_share) * mean_days(flu);
    // One first case takes `ill_days` housemate-days out of the rolls, each
    // worth the household's mean weight per day.
    let chance = 1.0 / (weight - ill_days * weight / days);
    println!("roll_weight,{weight:.1}");
    println!("expected_days_ill_per_case,{ill_days:.3}");
    println!("combined_daily_chance,{chance:.6}");
    println!("cold_daily_chance,{:.6}", chance * cold_share);
    println!("flu_daily_chance,{:.6}", chance * (1.0 - cold_share));
}

/// Measurement 3, seeded part, and measurement 5: for each seed, one game
/// year of the three-worker household (or the shipped household with
/// `--household shipped`), counting first cases and minutes ill per
/// housemate. Nothing here opens the admin panel, loads or buys, so the
/// onset counter never resets inside a run.
fn first_cases(args: &[String]) {
    let seeds: u64 = value(args, "--seeds")
        .expect("--seeds N")
        .parse()
        .expect("a seed count");
    let shipped_household = value(args, "--household").as_deref() == Some("shipped");
    let pack = study_pack(args, false);
    let started = std::time::Instant::now();
    let mut onsets = Vec::new();
    let mut ill_days = Vec::new();
    println!("seed,first_cases,days_ill_per_housemate,onset_ticks");
    for seed in 0..seeds {
        let mut sim = if shipped_household {
            Sim::new_household_with_content(Content(pack), seed)
        } else {
            three_workers(pack, seed)
        };
        let people = housemates(&sim);
        let mut ill_minutes = 0u64;
        let mut onset_ticks = Vec::new();
        let mut was_ill = vec![false; people.len()];
        for _ in 0..FOUR_WEEKS {
            sim.tick();
            for (slot, (_, entity, _)) in was_ill.iter_mut().zip(&people) {
                let ill = sim.illness_of(entity.index_u32()).is_some();
                ill_minutes += u64::from(ill);
                if ill && !*slot {
                    onset_ticks.push(now(&sim));
                }
                *slot = ill;
            }
        }
        let count = sim.illness_diagnostics().onsets;
        let days = ill_minutes as f64 / day_ticks(&sim) as f64 / people.len() as f64;
        println!("{seed},{count},{days:.3},{onset_ticks:?}");
        onsets.push(count as f64);
        ill_days.push(days);
    }
    let n = onsets.len() as f64;
    let mean = onsets.iter().sum::<f64>() / n;
    let variance = onsets.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    let error = (variance / n).sqrt();
    println!("seeds,{seeds}");
    println!("mean_first_cases,{mean:.4}");
    println!("standard_error,{error:.4}");
    println!(
        "within_two_errors_of_one,{}",
        (mean - 1.0).abs() <= 2.0 * error
    );
    println!(
        "mean_days_ill_per_housemate,{:.4}",
        ill_days.iter().sum::<f64>() / n
    );
    println!("seconds,{:.1}", started.elapsed().as_secs_f64());
}

/// The warm-up before a sick-days case: three weeks of work, ending on the
/// third Sunday at 20:00, so two weekly reviews have built a good-week
/// streak that a sick week can reset.
const SICK_DAYS_WARM_UP_DAYS: u64 = 20;
const SUNDAY: u8 = 6;
const EVENING_MINUTE: u64 = 20 * 60;

/// One run of a sick-days case: what the course did to the subject's job.
#[derive(Debug, Default, PartialEq)]
struct SickDaysRun {
    sick_shifts: u32,
    /// Each reviewed week that held a sick day: week, performance and event.
    affected: Vec<(u64, f32, u8)>,
    poor_weeks: u32,
    warnings: u32,
    demotions: u32,
    dismissals: u32,
    streak_resets: u32,
    /// The summed review chances of a demotion over the poor weeks, as if
    /// the worker were above the bottom level of the path.
    implied_demotion: f32,
    min_hunger: f32,
    min_energy: f32,
    /// Minutes the subject spent with hunger, then energy, at 0.
    hunger_zero_minutes: u32,
    energy_zero_minutes: u32,
    /// Minutes with the deprivation count inside the death warning window,
    /// and the longest count reached.
    warning_minutes: u32,
    max_deprivation: u32,
    deaths: usize,
}

/// The study pack with no rolls and the sick-day share set to `share`.
fn share_pack(args: &[String], share: f32) -> &'static ContentPack {
    let mut pack = study_pack(args, true).clone();
    pack.illness.sick_day_score_share = share;
    Box::leak(Box::new(pack))
}

/// The subject: the worker on the highest level, so a demotion is possible,
/// the first by `SimId` on a tie.
fn sick_days_subject(sim: &Sim) -> (SimId, u32) {
    let pack = sim.world().resource::<Content>().0;
    housemates(sim)
        .into_iter()
        .filter_map(|(id, entity, _)| {
            let row = sim.world().get::<Career>(entity)?.0;
            Some((id, pack.careers[row as usize].level))
        })
        .fold(None, |best: Option<(SimId, u32)>, next| match best {
            Some(best) if best.1 >= next.1 => Some(best),
            _ => Some(next),
        })
        .expect("the household has a worker")
}

fn record(sim: &Sim, who: SimId) -> Option<terri_sim::careers::Record> {
    sim.world()
        .resource::<terri_sim::careers::Careers>()
        .records
        .get(&who)
        .cloned()
}

/// One case from the warm-up snapshot: `kind` for `days` days started on the
/// subject now, then run to recovery plus a week on `pack`. With no `kind`,
/// the well baseline runs the same `days` plus a week.
fn sick_days_run(
    pack: &'static ContentPack,
    seed: u64,
    warm: &terri_core::SaveSnapshotV38,
    who: SimId,
    kind: Option<u16>,
    days: u32,
) -> SickDaysRun {
    let mut sim = Sim::new_household_with_content(Content(pack), seed);
    sim.load_snapshot_v38(warm.clone())
        .expect("the warm-up loads");
    let entity = housemates(&sim)
        .into_iter()
        .find(|(id, _, _)| *id == who)
        .expect("the subject loads")
        .1;
    let tuning = &pack.tuning;
    let day = day_ticks(&sim);
    let start = now(&sim);
    if let Some(kind) = kind {
        sim.begin_admin().expect("the panel opens");
        sim.admin_apply(AdminChange {
            edits: vec![AdminEdit::StartIllness {
                sim: who.0,
                kind: u32::from(kind),
                length_days: days,
                elapsed_minutes: 0,
            }],
        })
        .expect("the illness starts");
        sim.end_admin();
    }
    let living = housemates(&sim).len();
    let mut run = SickDaysRun {
        min_hunger: f32::INFINITY,
        min_energy: f32::INFINITY,
        ..SickDaysRun::default()
    };
    let before = record(&sim, who).expect("the subject works");
    let (mut reviews, mut good) = (before.history.len(), before.consecutive_good);
    let end = start + (u64::from(days) + 7) * day;
    while now(&sim) < end {
        sim.tick();
        if let Some(needs) = sim.world().get::<terri_core::Needs>(entity) {
            let (hunger, energy) = (
                needs.get(terri_core::NeedId::Hunger),
                needs.get(terri_core::NeedId::Energy),
            );
            run.min_hunger = run.min_hunger.min(hunger);
            run.min_energy = run.min_energy.min(energy);
            run.hunger_zero_minutes += u32::from(hunger == 0.0);
            run.energy_zero_minutes += u32::from(energy == 0.0);
            let deprived = sim.deprivation_ticks(entity.index_u32());
            run.max_deprivation = run.max_deprivation.max(deprived);
            run.warning_minutes +=
                u32::from(deprived >= tuning.death_after_ticks - tuning.death_warning_ticks);
        }
        let Some(record) = record(&sim, who) else {
            continue;
        };
        if record.history.len() == reviews {
            continue;
        }
        reviews = record.history.len();
        let week = record.history.last().expect("a review was added");
        if week.performance < tuning.career_poor_threshold {
            run.poor_weeks += 1;
            // The review's demotion chance above the bottom level; at the
            // bottom it is 0.
            run.implied_demotion += (tuning.career_demote_base
                * (tuning.career_poor_threshold - week.performance)
                / tuning.career_poor_threshold)
                .clamp(0.0, 1.0);
        }
        run.warnings += u32::from(record.warned());
        run.demotions += u32::from(week.event == terri_sim::careers::EVENT_DEMOTION);
        run.dismissals += u32::from(week.event == terri_sim::careers::EVENT_FIRED);
        if good > 0
            && record.consecutive_good == 0
            && week.event != terri_sim::careers::EVENT_PROMOTION
        {
            run.streak_resets += 1;
        }
        good = record.consecutive_good;
    }
    let sick = sim.save_snapshot_v38().sick_days;
    let sick: Vec<_> = sick.iter().filter(|row| row.sim == who).collect();
    run.sick_shifts = sick.len() as u32;
    let weeks: std::collections::BTreeSet<u64> =
        sick.iter().map(|row| row.start_tick / (7 * day)).collect();
    if let Some(record) = record(&sim, who) {
        run.affected = record
            .history
            .iter()
            .filter(|week| weeks.contains(&week.week))
            .map(|week| (week.week, week.performance, week.event))
            .collect();
    }
    run.deaths = living - housemates(&sim).len();
    run
}

/// Task 10 of the slice 2 plan: for each seed, the [P7] household warmed up
/// to its third Sunday evening, then every whole length of each kind for one
/// worker, run to recovery plus a week, at the shipped share and with the
/// share at 0 as a missed-shift control. No illness begins by a roll.
fn sick_days(args: &[String]) {
    let seeds: u64 = value(args, "--seeds")
        .expect("--seeds N")
        .parse()
        .expect("a seed count");
    let shipped = study_pack(args, true);
    let share = shipped.illness.sick_day_score_share;
    let arms = [
        (share, share_pack(args, share)),
        (0.0, share_pack(args, 0.0)),
    ];
    let started = std::time::Instant::now();
    println!(
        "seed,kind,days,share,level,sick_shifts,affected_weeks,poor_weeks,warnings,demotions,\
         dismissals,streak_resets,implied_demotion,min_hunger,min_energy,deaths"
    );
    for seed in 0..seeds {
        let seed_started = std::time::Instant::now();
        let mut warm = three_workers(shipped, seed);
        let day = day_ticks(&warm);
        let evening = SICK_DAYS_WARM_UP_DAYS * day + EVENING_MINUTE * day / 1440;
        while now(&warm) < evening {
            warm.tick();
        }
        let tuning = &shipped.tuning;
        assert_eq!(
            terri_core::clock::weekday(now(&warm), tuning.day_ticks, tuning.first_weekday),
            SUNDAY,
            "the warm-up ends on a Sunday"
        );
        let (who, level) = sick_days_subject(&warm);
        let before = record(&warm, who).expect("the subject works");
        eprintln!(
            "seed {seed}: subject {} level {level}, {} reviews, {} good weeks in a row, death {}",
            who.0,
            before.history.len(),
            before.consecutive_good,
            warm.death_enabled()
        );
        let snapshot = warm.save_snapshot_v38();
        let longest = shipped
            .illness
            .kinds
            .iter()
            .map(|kind| u32::from(kind.max_days))
            .max()
            .expect("shipped kinds");
        let well = sick_days_run(arms[0].1, seed, &snapshot, who, None, longest);
        println!(
            "{seed},Well,{longest},,{level},0,,{},{},{},{},{},{:.3},{:.1},{:.1},{}",
            well.poor_weeks,
            well.warnings,
            well.demotions,
            well.dismissals,
            well.streak_resets,
            well.implied_demotion,
            well.min_hunger,
            well.min_energy,
            well.deaths,
        );
        for kind in [COLD, FLU] {
            let illness = shipped.illness.kind(kind).expect("a shipped kind");
            for days in u32::from(illness.min_days)..=u32::from(illness.max_days) {
                let mut runs = Vec::new();
                for (arm_share, pack) in arms {
                    let run = sick_days_run(pack, seed, &snapshot, who, Some(kind), days);
                    let affected: Vec<String> = run
                        .affected
                        .iter()
                        .map(|(week, performance, event)| {
                            format!("{week}:{performance:.1}:{event}")
                        })
                        .collect();
                    println!(
                        "{seed},{},{days},{arm_share},{level},{},{},{},{},{},{},{},{:.3},{:.1},{:.1},{}",
                        illness.label,
                        run.sick_shifts,
                        affected.join(" "),
                        run.poor_weeks,
                        run.warnings,
                        run.demotions,
                        run.dismissals,
                        run.streak_resets,
                        run.implied_demotion,
                        run.min_hunger,
                        run.min_energy,
                        run.deaths,
                    );
                    runs.push(run);
                }
                // The share changes only a week's score, so both arms keep
                // the same worker home for the same shifts.
                assert_eq!(
                    runs[0].sick_shifts, runs[1].sick_shifts,
                    "seed {seed} {} {days}: the arms differ in sick shifts",
                    illness.label
                );
            }
        }
        eprintln!(
            "seed {seed}: {:.1} seconds",
            seed_started.elapsed().as_secs_f64()
        );
    }
    println!("seconds,{:.1}", started.elapsed().as_secs_f64());
}

/// The [P7] household warmed up to its third Sunday evening, as Task 10
/// starts every case, with the subject and the warm-up snapshot.
fn sick_days_warm_up(
    pack: &'static ContentPack,
    seed: u64,
) -> (SimId, terri_core::SaveSnapshotV38) {
    let mut warm = three_workers(pack, seed);
    let day = day_ticks(&warm);
    let evening = SICK_DAYS_WARM_UP_DAYS * day + EVENING_MINUTE * day / 1440;
    while now(&warm) < evening {
        warm.tick();
    }
    let (who, _) = sick_days_subject(&warm);
    (who, warm.save_snapshot_v38())
}

/// Minutes at an empty need while ill: the Task 10 cases at the shipped
/// share only, since the share changes a week's score and nothing else,
/// with the well baseline over the longest course plus a week.
fn need_zero(args: &[String]) {
    let seeds: u64 = value(args, "--seeds")
        .expect("--seeds N")
        .parse()
        .expect("a seed count");
    let pack = study_pack(args, true);
    let longest = pack
        .illness
        .kinds
        .iter()
        .map(|kind| u32::from(kind.max_days))
        .max()
        .expect("shipped kinds");
    println!(
        "seed,kind,days,hunger_zero_minutes,energy_zero_minutes,warning_minutes,\
         max_deprivation,min_hunger,min_energy,deaths"
    );
    let row = |seed: u64, label: &str, days: u32, run: &SickDaysRun| {
        println!(
            "{seed},{label},{days},{},{},{},{},{:.1},{:.1},{}",
            run.hunger_zero_minutes,
            run.energy_zero_minutes,
            run.warning_minutes,
            run.max_deprivation,
            run.min_hunger,
            run.min_energy,
            run.deaths
        );
    };
    for seed in 0..seeds {
        let started = std::time::Instant::now();
        let (who, snapshot) = sick_days_warm_up(pack, seed);
        let well = sick_days_run(pack, seed, &snapshot, who, None, longest);
        row(seed, "Well", longest, &well);
        for kind in [COLD, FLU] {
            let illness = pack.illness.kind(kind).expect("a shipped kind");
            for days in u32::from(illness.min_days)..=u32::from(illness.max_days) {
                // `--only 1:Flu:7,0:Cold:4` runs just those cases.
                let case = format!("{seed}:{}:{days}", illness.label);
                if value(args, "--only").is_some_and(|only| !only.split(',').any(|c| c == case)) {
                    continue;
                }
                let run = sick_days_run(pack, seed, &snapshot, who, Some(kind), days);
                row(seed, &illness.label, days, &run);
            }
        }
        eprintln!(
            "seed {seed}: {:.1} seconds",
            started.elapsed().as_secs_f64()
        );
    }
}

/// One case minute by minute around the subject's first empty need, or
/// its lowest point when it never empties: `--seed S --kind cold|flu|well
/// --days D [--need hunger|energy] [--before M] [--after M]`, hunger by
/// default. Prints the tick, the clock, hunger, energy, the deprivation
/// count, whether the subject is at work, the illness kind, the current
/// action with the next orders, then the position, the steps left on the
/// path, the target's entity index, the minutes left on a chain step and
/// whether the subject is blocked; -1 is none.
fn need_trace(args: &[String]) {
    let seed: u64 = value(args, "--seed")
        .expect("--seed S")
        .parse()
        .expect("a seed");
    let days: u32 = value(args, "--days")
        .expect("--days D")
        .parse()
        .expect("days");
    let before: u64 = value(args, "--before").map_or(720, |text| text.parse().expect("minutes"));
    let after: u64 = value(args, "--after").map_or(240, |text| text.parse().expect("minutes"));
    let need = match value(args, "--need").as_deref() {
        None | Some("hunger") => terri_core::NeedId::Hunger,
        Some("energy") => terri_core::NeedId::Energy,
        other => panic!("--need hunger|energy, not {other:?}"),
    };
    let kind = match value(args, "--kind").as_deref() {
        Some("cold") => Some(COLD),
        Some("flu") => Some(FLU),
        Some("well") => None,
        other => panic!("--kind cold|flu|well, not {other:?}"),
    };
    let pack = study_pack(args, true);
    let (who, snapshot) = sick_days_warm_up(pack, seed);
    let run_case = |report: Option<(u64, u64)>| -> Option<u64> {
        let mut sim = Sim::new_household_with_content(Content(pack), seed);
        sim.load_snapshot_v38(snapshot.clone())
            .expect("the warm-up loads");
        let entity = housemates(&sim)
            .into_iter()
            .find(|(id, _, _)| *id == who)
            .expect("the subject loads")
            .1;
        let index = entity.index_u32();
        let day = day_ticks(&sim);
        let start = now(&sim);
        if let Some(kind) = kind {
            sim.begin_admin().expect("the panel opens");
            sim.admin_apply(AdminChange {
                edits: vec![AdminEdit::StartIllness {
                    sim: who.0,
                    kind: u32::from(kind),
                    length_days: days,
                    elapsed_minutes: 0,
                }],
            })
            .expect("the illness starts");
            sim.end_admin();
        }
        let end = start + (u64::from(days) + 7) * day;
        let mut lowest = (f32::INFINITY, start);
        while now(&sim) < end {
            sim.tick();
            let tick = now(&sim);
            let needs = sim.world().get::<terri_core::Needs>(entity)?;
            let (hunger, energy) = (
                needs.get(terri_core::NeedId::Hunger),
                needs.get(terri_core::NeedId::Energy),
            );
            let level = needs.get(need);
            if level < lowest.0 {
                lowest = (level, tick);
            }
            match report {
                None if level == 0.0 => return Some(tick),
                Some((_, to)) if tick > to => return None,
                Some((from, _)) if tick >= from => {
                    let at_work = sim.world().get::<terri_core::AtWork>(entity).is_some();
                    let ill = sim.illness_of(index).map(|view| view.kind);
                    let minute = tick % day;
                    let world = sim.world();
                    let position = world
                        .get::<terri_core::Position>(entity)
                        .map_or(String::new(), |at| format!("{:.1} {:.1}", at.x, at.y));
                    let path = world
                        .get::<terri_core::Path>(entity)
                        .map_or(-1, |path| (path.steps.len() - path.cursor) as i64);
                    let target = world
                        .get::<terri_core::Target>(entity)
                        .map_or(-1, |target| i64::from(target.object.index_u32()));
                    let step = world
                        .get::<terri_core::StepWork>(entity)
                        .map_or(-1, |work| i64::from(work.remaining_ticks));
                    let blocked = world.get::<terri_core::Blocked>(entity).is_some();
                    println!(
                        "{tick},day {} {:02}:{:02},{hunger:.2},{energy:.2},{},{},{:?},{},\
                         at {position} path {path} target {target} step {step} blocked {blocked}",
                        tick / day,
                        minute / 60,
                        minute % 60,
                        sim.deprivation_ticks(index),
                        if at_work { "work" } else { "home" },
                        ill,
                        sim.action_queue_window_of(index, 3).join(" | ")
                    );
                }
                _ => {}
            }
        }
        // Hunger never reached 0: centre the trace on its lowest point.
        report.is_none().then(|| {
            println!("{need:?} never reached 0; lowest {:.2}", lowest.0);
            lowest.1
        })
    };
    let first = run_case(None).expect("the subject lives");
    println!("traced around tick {first}");
    println!("tick,clock,hunger,energy,deprivation,place,illness,actions,state");
    run_case(Some((first.saturating_sub(before), first + after)));
}

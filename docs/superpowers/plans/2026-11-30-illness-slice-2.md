# Illness slice 2 implementation plan: illness changes daily life

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An ill housemate's needs fall faster, they sleep longer, walk more slowly and choose exercise and swimming less often, all in proportion to severity, and a worker who is ill enough at a shift's start stays home for an unpaid sick day that the weekly review counts at half the shift's score; every well housemate behaves exactly as today.

**Architecture:** One pure module, `illness::effects`, turns a housemate's illness and the current minute into per-need decay scales, a sleep factor, a walking pace and an activity multiplier, and returns exact ones (and today's pace) for a well housemate. Each existing site multiplies its present arithmetic by those values as the last factor, so a well housemate's floats are bit-identical. Sick days live in a new `attendance::sick_days` resource with two lists: the shifts a worker was kept home for, decided once at the start, and the settled shifts that became sick days with the score that joined the week. Save version 38 wraps 37 and adds both lists; the frozen version 17 shift outcome keeps the shape of a missed shift.

**Tech Stack:** Rust (bevy_ecs, postcard, serde), the `terri-data` content compiler, `terri-wasm` with wasm-bindgen, TypeScript and Vitest for the bridge and the shell.

**Spec:** [docs/specs/2026-11-28-illness.md](../../specs/2026-11-28-illness.md), especially [IL-effects], [IL-work], [IL-save] items 1.2, 2, 7, 8 and 9, [IL-measure] and [IL-tests] items 1, 8, 9, 10, 13 and 15. Read the owner's rulings at its top first. The [slice 1 plan](2026-11-28-illness-slice-1.md) and the [slice 1 verification record](../../specs/2026-11-28-illness-verification.md) describe the code this slice builds on.

## Contents

1. [Global constraints](#global-constraints)
2. [Review focus](#review-focus)
3. [Decided rules](#decided-rules)
4. [Sick-day arithmetic](#sick-day-arithmetic)
5. [Tuning](#tuning)
6. [Save changes](#save-changes)
7. [Player-visible surfaces](#player-visible-surfaces)
8. [Pending decisions](#pending-decisions)
9. [Facts established while planning](#facts-established-while-planning)
10. [File map](#file-map)
11. [Tasks](#tasks)

## Global constraints

1. **Worktree.** Work only in `D:\VIBES\.worktrees\terrilives\game-systems-planning-16f756` on branch `twcl/illness-slice-2`, which starts at `origin/main` `c03cf9ea9`. Read other worktrees and `D:\VIBES\terrilives` only; never write there.
2. **Resources.** Run commands one at a time. Run one cargo command at a time with `-j 2`. Run web tests with `--maxWorkers=1`. Launch child processes with hidden windows. Start no dev server and open no browser before Task 14. Never stop another session's process.
3. **Fresh wasm before any web test.** In `web/`, run `npm ci`, then from the repository root `wasm-pack build crates/terri-wasm --target web --out-dir ../../web/src/wasm`. Repeat the wasm build after every Rust change a web test reads.
4. **Well-housemate identity.** For a housemate with no illness, every existing float expression, every random draw and every iteration order stays as it is today. A new factor is multiplied in as the last factor of the existing expression and is exactly `1.0` for a well housemate; a new branch that would convert or round a value runs only for an ill housemate. The golden world hashes of worlds with no illness must not move.
5. **Determinism.** Slice 2 adds no random roll. The sick-day decision is a threshold on severity, which is a pure function of the saved illness row and the minute. Visit housemates in ascending `SimId` order wherever a new loop runs.
6. **Tuning.** Every number lives in `content/tuning.toml`: per kind under `[[illness.kinds]]`, `sick_day_score_share` under `[illness]`, and the walking pace as the root key `walk_ticks_per_tile`. No tunable number is written in code.
7. **Save version 38.** Main writes 37. Recheck the version evidence in Task 1 and again before any push ([L-private-save-version-reservations]).
8. **Frozen layouts.** Never extend a shipped save record. The version 17 `SavedShiftOutcome` and its validators stay unchanged; a sick day's outcome is stored as a missed shift and its mark lives in the version 38 section ([L-freeze-nested-save-layouts]).
9. **World hash.** The new sick-day block writes nothing while both lists are empty.
10. **Mutation checks.** Every test about determinism, ordering, saving, identity or a guard gets the four-step delete-the-mechanism check from `docs/testing-protocol.md` section 1. Record the failure output and the byte-identical restore in the verification record ([L9], [L21]).
11. **Golden values wait for tuning.** No golden value that depends on an illness tuning number is recorded before Task 10 confirms the values. Tests before Task 10 use hand-made content or assert values that hold for any valid tuning.
12. **Pinned results.** A recorded value changes only with a written reason in the commit and in the verification record.
13. **Interfaces need approved mockups.** No shell file under `web/src/ui/` changes before Tim approves the Task 12 mockups. The simulation, the save and the bridge do not wait.
14. **Writing.** All prose, comments and strings follow `.agents/skills/natural-causes-writing-style/SKILL.md` and the shared writing standard: American English, the Oxford comma, and no em dash or en dash. New player-visible strings go into `docs/player-visible-strings.md` marked for the owner's review ([L58]).
15. **Local checks.** The full catalog is `py -3 -B scripts/check-local-ci.py run --report .local-build/local-ci/report.json`. Subsets repeat `--group` with `docs`, `scripts`, `art`, `rust`, `site`, `web` or `desktop`.
16. **Commits.** Commit after each task as `Tim Woodruff <myemailaddressisveryclever@gmail.com>`, set for that command only, with no attribution trailer. Do not push until [P1] is answered.

## Review focus

1. **An illness that ends during a kept-home shift.** Recovery, the setting switched off or an admin end in the middle of the shift must not send the worker to work, and the shift still settles as a sick day, including across a save and load taken after the illness ended. Task 7 and Task 8 pin this.
2. **Go to work that never arrives.** A kept-home worker sent by Go to work and recalled by an order before arriving works no minutes; the shift settles as a sick day, and after the recall the worker stays home instead of leaving on their own. Task 7 pins both.
3. **A bathroom use while severity changes.** A shower started during the rise of a flu must still end on the tick hygiene reaches exactly full. Task 4 pins it.
4. **Ordinary orders for a worker home sick.** An order for a kept-home worker at home must not raise the work-order confirmation, and the lateness ramp must not bias their choices toward food or sleep. Task 7 pins both.
5. **A job or shift change during a sick day.** Assigning a new career or quitting during a kept-home shift settles it as a sick day in the week; a shift change forfeits it as any shift change does and records no sick-day mark. Task 7 pins both.

## Decided rules

These are the plan's answers to what [IL-work] leaves to slice 2. They follow from the spec and the code; Tim can overrule any of them.

1. **The moment of decision.** In `attendance::start_tick`, which `systems::career::start_shift` runs after `illness::tick` and `careers::tick` in the same minute, in the minute equal to the open shift's `start_tick`. The worker must be at home: no `AtWork`, no `Commuting`, and no manual work trip. The rule: the worker has an illness whose kind is known and `illness::severity(kind, illness, now, day_ticks) >= kind.stay_home_severity`. Then the shift is marked kept home and one Log record is written.
2. **Where the check sits.** Directly after `active` is computed and before `fights::withdraw_waiting_for_shift`, so a kept-home worker keeps a waiting fight and a book being read ([IL-work] item 1). For every later minute of the shift, a marked shift with no manual trip skips the rest of the departure loop.
3. **A worker already on the way.** A worker who is outbound or at work at the start, including one sent by Go to work before the start, is not kept home. The player's order stands ([IL-work] item 2).
4. **Go to work during a kept-home shift.** It is accepted at any time during the shift, as for a late worker, and the mark stays while no minute has been worked. The mark is cleared in `account_and_settle` in the minute the shift first accrues a worked minute; from then on the shift is an ordinary late shift, settled from the minutes worked, and a recalled worker goes back to work on their own as any recalled worker does today. A worker sent and recalled before arriving has worked no minutes, keeps the mark, stays home, and the shift settles as a sick day ([IL-work] items 2 and 3, read literally).
5. **The mark outlives the illness.** Recovery, the common setting switched off, or an admin end during the shift leave the mark in place. The decision is made once ([IL-work] item 1).
6. **Readers of an open shift.** `attendance::work_conflicts` reports no conflict for a marked shift while the worker is at home, so an order raises no confirmation. `ShiftContext::lateness` returns `None` for a marked shift, so the lateness ramp never applies. `lateness::waits_for_needs` is never reached for a marked shift. `careers::go_to_work_status` returns the new `WorkStatus::SickDay(ShiftTimes)` for a marked shift while the worker is at home with no manual trip; `can_go` is true and `go_to_work_or_refuse` treats it as `Late`. `attendance::review_must_wait` is unchanged: the open shift owns the week's review until it settles, as it does for any started shift.
7. **Settlement paths.** `attendance::settle` decides a sick day when the shift is marked (so no minute was worked). With `Scoring::Week` (the scheduled end, `close_for_career_change` from a command or from the admin career edits), the sick score joins the week and a settled mark is recorded. With `Scoring::Forfeit` (`close_for_shift_change`, also used by the admin shift edit), the shift is forfeited as today and no settled mark is recorded.
8. **The mark's invariant.** A kept-home mark exists only while the person's register entry is open, has that `start_tick`, has started, and has no worked minute. Every site that settles, removes or replaces the entry clears the mark: `settle` (every settlement path), `remove_registration`, the missing-person branch of `account_and_settle`, the first worked minute in `account_and_settle`, and `attendance::forget` at death, which also removes every settled mark. `register` replaces only a settled entry and `migrate_legacy` runs only on loads from before schema 15, which hold no marks. Schema 38 validation and `v38::validate_live` (run by the admin edits' `post_condition`) refuse any mark that breaks the invariant.
9. **Log.** One record, `LogKind::SickDay = 16`, at the decision, under the Career trigger. Nothing is logged at settlement ([P3]).

## Sick-day arithmetic

Today `attendance::settlement(pay, scheduled, worked, base, _)` returns `pay = pay * worked / scheduled` in integer cents, `deduction = max(0, missed - 120) / 60 * 10`, and `score = 0` when `worked == 0`, otherwise `max(0, base - deduction)`. The base is `careers::shift_score(fit, mastery, mood) = clamp(50 + 20 * fit + 20 * (mastery - 0.5) + 10 * mood, 0, 100)`, with `mood = clamp(overall_mood / 50, -1, 1)` read live at settlement. The weekly review averages `Record::shifts` and adds noise up to `career_review_noise` (10); below `career_poor_threshold` (40) a week is poor, and two poor weeks in a row warn.

A sick day is settled in `attendance::settle` as follows:

1. `settlement` runs unchanged. With no minutes worked it returns pay 0, the full deduction (60 for a 480-minute shift) and score 0. The outcome record is written exactly as a missed shift.
2. `base` is read exactly as for any shift: the same `ShiftInputs`, read at settlement, with the illness mood row included. Full attendance means the deduction is 0, so "the score of the same shift fully worked" is `base`.
3. `sick_score = clamp(base * sick_day_score_share, 0, 100)` in `f32`, one multiplication. `sick_day_score_share` is 0.5 by the owner's ruling.
4. `complete_attended_shift` receives pay 0, ratio 0 and, with `Scoring::Week`, `Some((sick_score, read))` where `read.missed_minutes` is the scheduled length and `read.attended` is false. So no energy cost, no level reward, no job satisfaction step and no misery cost apply, as for a missed shift, and `bills::count_trip` is not called.
5. The settled mark `(sim, start_tick, sick_score)` is recorded. The diagnostic reason string gains `; sick day, counted score {sick_score:.2}`.

**Worked example.** A worker with fit 0.5 and mastery 0.6. Well, at mood 40, `base = 50 + 10 + 2 + 8 = 70`. At the flu's peak their mood is 10, so a shift's `base = 50 + 10 + 2 + 2 = 64`.

| That shift | Pay | Score in the week |
| --- | --- | --- |
| Worked in full while ill | full | 64 |
| Sick day | 0 | 32 |
| Missed | 0 | 0 |

A five-shift week with three well shifts at 70 and two ill shifts averages 67.6 if they work, 54.8 with two sick days, and 42.0 with two missed shifts. A week made only of sick days averages about 32, a poor week before noise; a long flu can therefore bring a warning ([P2]).

## Tuning

Values marked **judgement** are this plan's proposals; Task 10 measures them and the coordinator approves them before Task 11 pins any golden value. The others come from the spec, the owner's rulings or today's code.

| Key | Cold | Flu | Rationale |
| --- | --- | --- | --- |
| `need_decay` (inline table by need id; an absent need is 1) | `energy = 1.25`, `hygiene = 1.15`, `comfort = 1.2` | `energy = 1.6`, `hygiene = 1.25`, `comfort = 1.4`, `fun = 1.15` | **Judgement.** Energy carries "tires faster" ([IL-effects] item 2) and brings bedtime forward through existing scoring. Hygiene and comfort are the symptoms. Hunger, bladder and social stay at 1, so illness never makes anyone hungrier. Validated finite, at least 1, at most 3. |
| `sleep_length` | 1.15 | 1.35 | **Judgement.** About an hour more at the cold's peak and nearly three on the flu's peak for an eight-hour sleep. Validated from 1 to 2. |
| `extra_walk_ticks` | 1 | 2 | **Judgement.** At the peak, a tile takes 5 minutes for a cold and 6 for flu instead of 4. Validated from 0 to 8. |
| `activity_multipliers` (inline table by tag) | `exercise = 0.5`, `pool_swimming = 0.5` | `exercise = 0.15`, `pool_swimming = 0.15` | **Judgement.** The spec names both tags. Each value from 0 to 1, and each tag must be carried by at least one compiled interaction or chain step, so a typo fails compilation. |
| `stay_home_severity` | 1.0 | 0.5 | **Judgement.** A cold keeps a worker home only while it is at its worst (severity is exactly 1 there), about 1 shift for an average cold. Flu keeps them home from severity 0.5 rising to 0.5 easing, 67.5% of the course, about 5 shifts for an average weekday worker. Validated greater than 0 and at most 1. |
| `[illness] sick_day_score_share` | 0.5 | | The owner's ruling: half the penalty of a missed shift ([IL-work] item 4). Validated from 0 to 1. `IllnessTable::HISTORICAL` holds 0.5. |
| root `walk_ticks_per_tile` | 4 | | Today's speed, a quarter tile per minute, moved from `systems::advertise::TILES_PER_TICK` ([IL-effects] item 4). Validated from 1 to 16. `Tuning::SHIPPED_WALK_TICKS_PER_TILE = 4` is the historical value in both `published_pack_wire.rs` conversions. |

Effective values at severity `s`: decay scale `1 + s * (need_decay - 1)`; sleep factor `1 + s * (sleep_length - 1)`; activity multiplier `1 - s * (1 - m)`; walking minutes per tile `walk_ticks_per_tile + round(s * extra_walk_ticks)`, with `f32::round` (exact, so identical on every target).

## Save changes

1. **Schema 38.** `SaveSnapshotV38 { previous: SaveSnapshotV37, kept_home: Vec<SavedKeptHome>, sick_days: Vec<SavedSickDay> }` with `Deref` and `DerefMut` to V37, in `crates/terri-core/src/save_v38.rs`.
   1. `SavedKeptHome { sim: SimId, start_tick: u64 }`: the open shift a worker was kept home for, sorted by `sim`, at most one per person.
   2. `SavedSickDay { sim: SimId, start_tick: u64, score: f32 }`: a settled shift that was a sick day and the score that joined its week, sorted by `(sim, start_tick)`.
2. **Why two lists.** The spec plans only the outcome mark ([IL-save] item 1.2). The kept-home list is added because the decision is made once at the start and must hold after the illness ends and after a load; the illness row alone cannot reproduce it. Task 15 amends [IL-save] item 1.2 to say so.
3. **Validation, before the live world changes.** Refuse with `SaveError::InvalidValue` when a list is unsorted or repeats a key, holds more than 100,000 rows, or names a person who is not a living housemate. A kept-home row must match an open shift of that person on the restored register with the same `start_tick`, not settled, its career the person's current career, `start_tick <= now` and `worked_ticks == 0` ([Decided rules](#decided-rules) item 8). A sick-day row must match an outcome on the restored register with the same `sim` and `start_tick`, `worked_minutes == 0` and `pay_cents == 0`, and its score must be finite and from 0 to `outcome.base_score`. No tuning value is checked, so a changed share still loads.
4. **Older saves** load with both lists empty. A worker who was in a shift at home when a schema 37 save was taken is treated as late and leaves, as before this slice; nothing is migrated ([L-current-adoption-is-not-migration]).
5. **Older projections** (`save_snapshot_v37` and below) drop the lists. Because the outcome keeps the missed-shift shape, every projection still passes the frozen validators.
6. **World hash.** `attendance::sick_days::hash`, appended after `illness::hash`: nothing when both lists are empty; otherwise `b"sick-days-v1"`, the kept-home count and each `(sim, start_tick)`, then the sick-day count and each `(sim, start_tick, score.to_bits())`.
7. **Install paths.** Every capture and restore that names V37 moves to V38: `build_transaction.rs` (including `same_apart_from_walk_steps`, which must name both new fields), `build_transaction/ordinary.rs`, `admin.rs`, `admin/edits.rs` (`v38::validate_live` in `post_condition`), `lib.rs`, both `current_test_snapshot.rs` files, `terri-wasm` `load_bytes` (an explicit 37 branch, 38 current) and `web/src/storage/save-header.ts` (`CURRENT_SAVE_VERSION = 38`, 37 accepted for import). Keep the restored lists through native installation ([L-native-adoption-keeps-saved-state]).
8. **No new command**, so no waiting-command side list and no older-writer filter.

## Player-visible surfaces

Every surface below changes an interface, so each is mocked up in Task 12, reviewed visually and approved by Tim before Task 13 builds it. All wording is proposed, functional and plain, and goes into `docs/player-visible-strings.md` for the owner's review.

| ID | Surface | Proposed text | Read from |
| --- | --- | --- | --- |
| [S1] | Log line, Career filter, at the decision | `{name}: Stayed home from work with a cold`, `{name}: Stayed home from work with the flu`; an unknown kind reads `{name}: Stayed home sick from work` | `LogKind::SickDay` (16): actor, `label` the kind's label index, `v0` the kind code |
| [S2] | Career tab Go to work box, sick state | Text: `Staying home sick. The shift ends at {time}.` Note: `Go to work sends them anyway. If they work any of the shift, it is paid and scored as an ordinary shift.` | `goToWorkStatus` state `sick` (wire code 7) |
| [S3] | Career tab attendance line, current shift kept home | `Current shift: staying home sick. A sick day pays nothing, and the weekly review counts half the score of a full shift.` | `sickDayOf` state `home` |
| [S4] | Career tab attendance line, last shift was a sick day | `Last shift: sick day, no minutes worked. Base performance {base}, counted at half: {score}. Earned $0.00.` | `careerAttendanceOf` plus `sickDayOf` state `settled` |
| [S5] | Dock status line while kept home | `Ill: flu, home from work` in place of `Ill: flu` ([P4]) | `illnessLabelOf` plus `sickDayOf` state `home` |
| [S6] | Work-order confirmation for a sent worker whose shift is a sick day | One added sentence: `If {name} works none of the shift, it counts as a sick day instead.` ([P5]) | `workConflicts` plus `sickDayOf` |
| [S7] | Career score inputs history | No change proposed: a sick day's minutes count as missed and it is not attended, which is true. The mockup review confirms the week rows do not mislead ([P6]). | existing reads |

No mood row, Options control, roster mark or Overview line changes. Faster decay, longer sleep and slower walking show in the existing need bars, activity and movement.

## Pending decisions

Each item is a named parameter or an open question for Tim. Tasks use the recommendation only where marked. What each answer blocks:

| Decision | Blocks | When to ask |
| --- | --- | --- |
| [P2], [P3] | Task 7 (the arithmetic, the Log record) and therefore Tasks 8 to 11 | With this plan's review, before Task 7 starts |
| [P7] | Task 11 (golden values) | After Task 10 |
| [P4], [P5], [P6] | Task 13 | With the Task 12 mockups |
| [P1] | Any push | Before the first push |

Tasks 1 to 6 need no answer.

1. **[P1] Merge sequencing (blocking for push).** Without the Task 13 interface, a kept-home worker's Go to work box would read "Started at 9:00 AM, 2 hours ago. Time before they arrive counts as missed work.", which is false, and the Log would show an unknown kind. Recommendation: one pull request holds the simulation, the save, the bridge and the approved interface; nothing is pushed before Tim answers.
2. **[P2] A week of sick days is a poor week.** By the owner's ruling, a week made only of sick days averages about 32 against the poor threshold of 40, so a long flu can bring a warning, and a third poor week brings a chance of dismissal. Recommendation: keep the ruling as written, and report in Task 10 how often a 14-day flu warns a worker. The alternative is to leave sick days out of the poor-week count.
3. **[P3] Log lines.** Recommendation: one line when the worker stays home ([S1]) and none at settlement, since the Career tab shows the result. The alternative adds `{name}: Sick day, counted at half` at settlement.
4. **[P4] Dock status line.** Recommendation: show `Ill: flu, home from work` while kept home, so the player can see why a worker is at home during a shift. The alternative leaves the status line unchanged.
5. **[P5] Work-order confirmation.** Its last claim, "Missing the entire shift gives zero pay and a zero shift score.", is false for a worker sent to work during a sick day and recalled before arriving. Recommendation: add the [S6] sentence for such a worker. The alternative accepts the inaccuracy for this rare case.
6. **[P6] Score inputs history.** Recommendation: no sick-day count in slice 2. Counting sick days per week would need another saved list beside the frozen version 24 week rows.
7. **[P7] Tuning approval.** The values marked judgement in [Tuning](#tuning) need approval after Task 10. Recommendation: approve as measured, with the cold's `stay_home_severity` at 1.0 so a cold keeps someone home only at its worst.

## Facts established while planning

1. **Save version evidence, 2026-11-30.** After `git fetch --prune origin`, `origin/main` writes 37 and the other remote branches write 35 or less (`origin/twcx/chore-scheduling`, open pull request 382, writes 35). Across `git worktree list`, the highest writer is 37 (this worktree); no `save_v38.rs` exists. Schema 36 is main's walk steps (pull request 377) and 37 is illness slice 1.
2. **The frozen outcome validators refuse a score with no minutes worked.** `attendance::validate_saved` and `matching_settlement` require `score == 0` when `worked_minutes == 0` and the deduction formula from the missed minutes. Storing the sick score in the outcome would break every older projection, so the outcome stays a missed shift and the score lives in the version 38 mark.
3. **The weekly review reads only `Record::shifts`.** `careers::validate_saved` checks each score is from 0 to 100 and never cross-checks it with the outcomes, so a sick score in the week loads.
4. **`careerAttendanceLine` requires exactly eight values,** so the sick-day state is a separate read, `sick_day_of`, not a ninth value.
5. **Six travel estimates** divide by `TILES_PER_TICK`: `critical_choices::forecast::travel_ticks`, `autonomy.rs` at lines 59, 84 and 116, `advertise::score_advertisement` at line 190, and `action.rs` at line 2282, which multiplies a wait by it. Dividing by 0.25 and multiplying by 4 are both exact, so `distance * ticks_per_tile as f32` is bit-identical for a well housemate.
6. **Decay forecasts.** `systems::needs::drain_amount` is shared by `decay_needs` and `need_interactions::fill::fill_ticks`; `critical_choices::forecast::after_decay` and the `Active` phase of `predict_phases` repeat the product; `autonomy::survival_penalty` repeats it with the sleep scale. Callers: `systems/action.rs` (lines near 2045, 2127, 2211, 2334, 2367, 2431, 2448), `privacy.rs` near 760, `reading/planning.rs` near 292 and 352, `critical_choices.rs` near 61 and 72, `fill.rs` `planned_ticks` and `planned_ticks_after`, and `movement.rs` near 370.
7. **Sleep length** is drawn by `sample_duration` in `follow_path` (`movement.rs` near 338) for any object interaction; a sleep is one whose tags contain `pack.sleep_tag`.
8. **Activity scoring.** `trait_effects::disposition_multiplier` is multiplied into the score at `action.rs` near 1973 (objects, including the exercise bike's `exercise` tag and the pool's `pool_swimming` tag), 2187 (chains), 2302 and 2316 (social), and `reading/planning.rs` near 35. `books/commands.rs` uses it to rank titles, not actions.
9. **The walk animation is paced by distance** (`web/src/render/sim-animation.ts`), so a slower walker's legs slow with them; the played pass still checks it.
10. **Lateness.** `shifts::ShiftContext::lateness` biases a late worker's choices toward food and sleep whenever their open shift has started, so it must exclude a kept-home shift.
11. **Schema 24 week rows do not tie the score to attendance.** `save/v24.rs` `valid_week` bounds the means, the missed minutes and `attended <= shifts`; it never compares them with the scores, so a sick score beside `attended: false` loads.
12. **The work outcome reason string is internal.** `player_actions::record_work_outcome` writes it into `ActionDiagnostics`, which no shell surface reads, so its new suffix needs no mockup.
13. **Admin career edits** go through `careers::install_job`, `leave_job` and `change_held_shift`, which settle an open shift through `close_for_career_change` or `close_for_shift_change`.

## File map

| Path | Responsibility |
| --- | --- |
| `content/tuning.toml` | `walk_ticks_per_tile`; `[illness] sick_day_score_share`; five new keys per kind |
| `crates/terri-data/src/{schema.rs,pack.rs,compile.rs,error.rs,published_pack_wire.rs}`, `build_pre_books.rs` | Authored and compiled fields, validation, historical values |
| `crates/terri-sim/src/illness/effects.rs`, `effects_tests.rs` | `NeedScale`, `DrainScale`, sleep factor, walking pace, activity multiplier |
| `crates/terri-sim/src/systems/{needs.rs,movement.rs,advertise.rs,autonomy.rs,action.rs,critical_choices.rs}`, `critical_choices/forecast.rs`, `need_interactions/fill.rs`, `privacy.rs`, `reading/planning.rs` | Multiply in the illness values |
| `crates/terri-sim/src/attendance/sick_days.rs`, `sick_day_tests.rs` | `SickDays` resource, decision, settlement mark, hash, capture, validation, views |
| `crates/terri-sim/src/{attendance.rs,careers.rs,shifts.rs,activity_log.rs,mortality.rs}` | Decision hook, settlement, `WorkStatus::SickDay`, lateness, Log kind 16, cleanup |
| `crates/terri-core/src/save_v38.rs`, `crates/terri-sim/src/save/v38.rs`, `v38_tests.rs` | Schema 38 |
| `crates/terri-wasm/src/{lib.rs,sick_day_boundary_tests.rs}`, `web/src/bridge.ts`, `web/src/storage/save-header.ts` | Exports, bridge, version 38 |
| `web/src/ui/{career-panel.ts,activity-log-words.ts,activity-log-compose.ts,household-words.ts,dock-status.ts,work-order-confirmation.ts}` | Approved interface, Task 13 only |
| `crates/terri-sim/examples/satisfaction_study.rs` | Task 10 measurements |
| `docs/specs/2026-11-30-illness-slice-2-verification.md` | Dated verification record |

## Tasks

### Task 1: Version evidence and identity baselines from the unchanged tree

**Tier:** T2 (save and determinism evidence).

**Files:**
- Create: `crates/terri-sim/src/illness/identity_tests.rs`, `crates/terri-wasm/tests/fixtures/illness-v37/README.md`, `worker-ill-before-shift.sav`, `docs/specs/2026-11-30-illness-slice-2-verification.md`

**Interfaces:**
- Produces: golden values of today's well-housemate arithmetic, which every later task must keep; one genuine schema 37 save that Task 8 loads.

- [ ] **Step 1:** Recheck [Facts](#facts-established-while-planning) item 1 with `git fetch --prune origin`, the `SAVE_SCHEMA_VERSION` grep over every remote branch and every path in `git worktree list`, and `gh pr list --state open`. If anything writes above 37, stop and report.
- [ ] **Step 2: Write the identity tests on the unchanged tree.** Each reads the failure output for its constants ([L33]) and must pass before and after this slice:
  - `a_well_housemate_walks_a_long_path_on_the_same_positions`: a 30-tile L-shaped path on hand-made content; the `Position` bits of every tick.
  - `a_well_housemate_decays_by_the_same_bits`: one housemate with a non-uniform personality for 1,000 ticks, awake, asleep and at work; every need's bits at ticks 1, 10, 100 and 1,000.
  - `forecasts_of_a_well_housemate_return_the_same_bits`: fixed inputs to `after_decay`, `predict_phases` (decay, active asleep and payment phases), `survival_penalty`, `fill_ticks` and `travel_ticks`; every output's bits.
  - `well_sleep_lengths_and_draw_counts_are_unchanged`: a seeded world where a housemate lies down 20 times; each drawn length and the `SimRng` state after.
- [ ] **Step 3:** Write an uncommitted scratch example, as slice 1 Task 1 did, that runs `SimHandle::from_lot()`, admin-starts a 10-day flu for the shipped worker at an elapsed time that puts severity above 0.5 at the next shift start, stops 30 minutes before that start, asserts schema 37, and writes the save. Record producer commit, tick, byte size and SHA-256 in the README. Delete the scratch example and confirm `git status --short` lists only the new files.
- [ ] **Step 4:** Run `cargo test -j 2 -p terri-sim illness::identity`. Expected: pass. Later tasks may change these tests' call signatures (a new scale or pace argument passed as `WELL` or 4) but never their constants.
- [ ] **Step 5:** Start the verification record with the version evidence and the fixture.
- [ ] **Step 6:** Commit: `Pin well housemates' arithmetic before illness effects`.

### Task 2: Tuning schema, compilation and historical values

**Tier:** T2 (content pack shared by every crate).

**Files:**
- Modify: `content/tuning.toml`, `crates/terri-data/src/{schema.rs,pack.rs,compile.rs,error.rs,published_pack_wire.rs,lib.rs}`, `crates/terri-data/build_pre_books.rs`, `crates/terri-data/tests/inherited_runtime.rs`, `crates/terri-data/tests/fixtures/inherited-runtime.pack`, `crates/terri-sim/src/test_content.rs`

**Interfaces:**
- Produces (terri-data):
  - `Tuning::walk_ticks_per_tile: u32` and `Tuning::SHIPPED_WALK_TICKS_PER_TILE: u32 = 4`.
  - `IllnessTable::sick_day_score_share: f32` (`HISTORICAL` holds 0.5).
  - `IllnessKind` gains `need_decay: [f32; NEED_COUNT]`, `sleep_length: f32`, `extra_walk_ticks: u32`, `activity_multipliers: Vec<(String, f32)>` sorted by tag, `stay_home_severity: f32`.
  - `IllnessKindDef` gains `need_decay: BTreeMap<String, f32>`, `sleep_length`, `extra_walk_ticks`, `activity_multipliers: BTreeMap<String, f32>`, `stay_home_severity`, all required, `deny_unknown_fields` kept.

- [ ] **Step 1: Write failing data tests** in `compile.rs`: `illness_effects_compile_need_tables_and_activity_tags` (an absent need compiles to 1, tags sorted); `illness_effect_values_are_refused_outside_their_ranges` with one case per rule in [Tuning](#tuning), plus an unknown need id and an activity tag no interaction or chain step carries; `walk_ticks_per_tile_is_refused_outside_one_to_sixteen`; `historical_packs_walk_four_ticks_per_tile_and_share_half` over `latest_pre_books_pack()`, `contextual_pre_books_pack()` and both published conversions. Extend `schema.rs` `TUNING_LINES` with distinct values and assert each parsed field.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-data`; confirm the new tests fail.
- [ ] **Step 3:** Implement. Author the [Tuning](#tuning) values with a comment on each, marking judgement values as unmeasured until Task 10. Set the historical values in both `published_pack_wire.rs` conversions and in `build_pre_books.rs`; `test_content::pack_tuned` takes the shipped walk ticks and `IllnessTable::HISTORICAL`.
- [ ] **Step 4:** Regenerate `inherited-runtime.pack` with `TERRI_WRITE_RUNTIME_FIXTURE=1` and update `a_compiled_pack_serialises_to_a_stable_golden_vector` from its failure output. The reason, for the commit and the record: the compiled tuning and illness kinds gained fields; behavior is unchanged.
- [ ] **Step 5:** Run `cargo test -j 2 -p terri-data`, then `cargo test -j 2 -p terri-sim illness::identity`. Expected: pass.
- [ ] **Step 6:** Commit: `Add illness effect tuning and move the walking pace into tuning`.

### Task 3: The illness effects module

**Tier:** T2 (core values read by movement, decay and selection).

**Files:**
- Create: `crates/terri-sim/src/illness/effects.rs`, `crates/terri-sim/src/illness/effects_tests.rs`
- Modify: `crates/terri-sim/src/illness.rs`

**Interfaces:**
- Produces:
  - `pub(crate) type NeedScale = [f32; NEED_COUNT]` and `pub(crate) const WELL: NeedScale = [1.0; NEED_COUNT]`.
  - `pub(crate) enum DrainScale<'a> { Fixed(NeedScale), Course { kind: &'a IllnessKind, illness: Illness, day_ticks: u32 } }` with `fn at(&self, need: NeedId, tick: u64) -> f32`; `Fixed` ignores the tick.
  - `pub(crate) struct IllnessEffects<'a> { pub need: NeedScale, pub sleep: f32, pub walk_ticks_per_tile: u32, kind: Option<(&'a IllnessKind, f32)> }` with `fn activity(&self, tags: &[String]) -> f32` (the product over matching tags of `1 - s * (1 - m)`, exactly 1 when well) and `fn is_well(&self) -> bool`.
  - `pub(crate) fn effects<'a>(pack: &'a ContentPack, illnesses: &Illnesses, sim: SimId, now: u64) -> IllnessEffects<'a>`: for a well housemate or an unknown kind, `need = WELL`, `sleep = 1.0`, `walk_ticks_per_tile = pack.tuning.walk_ticks_per_tile`, `kind = None`.
  - `pub(crate) fn drain_course<'a>(pack: &'a ContentPack, illnesses: &Illnesses, sim: SimId) -> DrainScale<'a>`.
  - `pub(crate) fn sleep_ticks(drawn: u32, factor: f32) -> u32`: `drawn` unchanged when `factor == 1.0`, otherwise `(drawn as f32 * factor).round() as u32`.

- [ ] **Step 1: Write failing tests** on hand-made content from `test_content::pack_with_illness`:
  - `effects_follow_severity_at_seven_points`: at the slice 1 sample points of a 10-day flu, each need scale equals `1 + s * (m - 1)`, the sleep factor `1 + s * (sleep_length - 1)`, the activity multiplier `1 - s * (1 - m)` and the walk ticks `4 + round(s * extra)` within 1e-6; seven points exclude a frozen value and a single step ([testing protocol] section 7).
  - `a_well_housemate_gets_exact_ones_and_todays_pace`: `need == WELL` by bits, `sleep == 1.0`, `activity == 1.0` for every shipped tag, `walk_ticks_per_tile == 4`, also for a row naming a removed kind.
  - `a_drain_course_reads_the_severity_of_each_tick`: `at(Energy, t)` differs between two ticks of the rise and equals the decay scale of `effects` at each.
  - `sleep_ticks_keeps_a_well_length_and_rounds_an_ill_one`: `sleep_ticks(437, 1.0) == 437`, `sleep_ticks(400, 1.35) == 540`, `sleep_ticks(401, 1.15) == 461`.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim illness::effects`; confirm the failures.
- [ ] **Step 3:** Implement as pure functions over `Illnesses`, `ContentPack` and the minute, so `Query` systems can call them with `Res<Illnesses>`.
- [ ] **Step 4:** Run the Step 2 filter. Expected: pass.
- [ ] **Step 5:** Commit: `Work out illness effects from severity`.

### Task 4: Need decay and every decay forecast

**Tier:** T2 (critical core behavior with many callers).

**Files:**
- Modify: `crates/terri-sim/src/systems/{needs.rs,autonomy.rs,action.rs,critical_choices.rs,movement.rs}`, `crates/terri-sim/src/systems/critical_choices/forecast.rs`, `crates/terri-sim/src/need_interactions/fill.rs`, `crates/terri-sim/src/privacy.rs`, `crates/terri-sim/src/reading/planning.rs`
- Test: `crates/terri-sim/src/illness/decay_tests.rs`

**Interfaces:**
- Consumes: `illness::effects`, `illness::drain_course`, `DrainScale`, `NeedScale`, `WELL`.
- Produces: `after_decay(pack, needs, personality, scale: &NeedScale, ticks)`, `predict_phases(pack, needs, personality, scale: &NeedScale, phases)`, `object_outcome(.., scale: &NeedScale, ..)`, `planned_ticks_after(.., scale: &NeedScale, ..)`, `survival_penalty(.., scale: &NeedScale, ..)`, and `fill_ticks(pack, act, needs, personality, fumble, scale: &DrainScale, first_tick: u64)`.

**Rule.** Each existing per-need product is multiplied by the need's scale as its last factor. `decay_needs` reads `Res<Illnesses>`, `Res<SimClock>` and `Option<&SimId>` and drains `drain_amount(..) * effects.need[i]`. `fill_ticks` drains `drain_amount(.., 1., 1.) * scale.at(need, first_tick + k - 1)` on loop tick `k >= 2`, the minute `decay_needs` drains it. `follow_path` passes `drain_course` and the arrival tick; `planned_ticks` passes `DrainScale::Fixed` of the forecast minute. Every other forecast takes the scale of the minute it is made ([IL-effects] item 1).

- [ ] **Step 1: Write failing tests:**
  - `an_ill_housemate_decays_by_the_scaled_rate`: at peak, each need falls by `rate * drain * scale` per tick within 1e-6, and hunger falls as when well.
  - `a_shower_during_the_rise_ends_at_exactly_full` (Review focus 3): a 10-day flu at elapsed 1 day, a shower started with hygiene 20; the use ends on the tick hygiene is exactly 100 and the planned length equals the actual one.
  - `each_forecast_includes_the_scale_of_its_minute`: `after_decay`, `predict_phases` and `survival_penalty` with a flu at peak equal hand-computed values using `effects.need`.
  - `a_faster_energy_drain_brings_bedtime_forward`: on hand-made content with one bed and a kind whose energy entry is 2, two same-seed worlds, one housemate ill at peak; the ill housemate's first sleep starts strictly earlier, and the bed's score at equal energy is the same in both worlds.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim illness::decay`; confirm the failures.
- [ ] **Step 3:** Implement and update every caller in [Facts](#facts-established-while-planning) item 6. A caller that has no housemate passes `WELL`.
- [ ] **Step 4:** Run the Step 2 filter, `cargo test -j 2 -p terri-sim illness::identity`, then `cargo test -j 2 -p terri-sim`. Expected: pass, and the identity tests unchanged.
- [ ] **Step 5: Mutation checks.** Drop the scale from `fill_ticks` (the shower test fails); read the scale at `first_tick + k` (the shower test fails); multiply the scale into `personality.drain` before the rate instead of last (an identity test or the decay test fails, or record why bits agree).
- [ ] **Step 6:** Commit: `Make needs fall faster while ill, in play and in every forecast`.

### Task 5: Walking pace and the six travel estimates

**Tier:** T2 (movement and scoring, cross-target arithmetic).

**Files:**
- Modify: `crates/terri-sim/src/systems/{movement.rs,advertise.rs,autonomy.rs,action.rs}`, `crates/terri-sim/src/systems/critical_choices/forecast.rs`, `crates/terri-sim/src/lib.rs` (comments naming the constant)
- Test: `crates/terri-sim/src/illness/walk_tests.rs`, `crates/terri-wasm/src/sick_day_boundary_tests.rs`

**Interfaces:**
- Produces: `TILES_PER_TICK` removed. `follow_path` moves each agent `1.0 / ticks as f32` tiles a tick, with `ticks` from `illness::effects`. `travel_ticks(distance, ticks_per_tile: u32)`, `score_advertisement(.., ticks_per_tile: u32)` and the three `autonomy.rs` estimates use `distance * ticks_per_tile as f32`; the `action.rs` wait conversion uses `wait as f32 / ticks_per_tile as f32`.

- [ ] **Step 1: Write failing tests:**
  - `an_ill_housemate_takes_longer_per_tile_and_a_well_one_does_not`: on a straight 12-tile path, minutes per tile at severity 0, 0.5 and 1 for a cold and a flu; record each measured value (a tile can take one minute more than nominal under the snap rule) and assert well equals 4 exactly.
  - `travel_estimates_read_the_same_pace_as_movement`: the six estimates for an ill housemate scale by `(4 + n) / 4` against a well one.
  - `travel_cost_uses_the_tuned_walk_speed` replaces `travel_cost_uses_the_declared_walk_speed`, with `ticks_per_tile` 4.
  - `ill_walking_minutes_per_tile_match_in_the_browser_build` in `sick_day_boundary_tests.rs`, repeated in `web/tests/sick-day-wasm.test.ts` after Task 9, each naming the other ([L13], [IL-tests] item 9).
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim illness::walk`; confirm the failures.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the Step 2 filter and `cargo test -j 2 -p terri-sim illness::identity`. Expected: pass, the walk identity test unchanged.
- [ ] **Step 5: Mutation checks.** Compute the speed as `0.25` in code again for everyone (the ill test fails); use `distance / 0.25` in one estimate only (the estimates test fails).
- [ ] **Step 6:** Commit: `Slow an ill housemate's walk and read the pace from tuning`.

### Task 6: Sleep length and activity multipliers

**Tier:** T2 (the arrival draw and action selection).

**Files:**
- Modify: `crates/terri-sim/src/systems/{movement.rs,action.rs}`, `crates/terri-sim/src/reading/planning.rs`
- Test: `crates/terri-sim/src/illness/daily_life_tests.rs`

**Interfaces:**
- Consumes: `IllnessEffects::{sleep, activity}`, `illness::sleep_ticks`.

**Rule.** In `follow_path`, after `sample_duration` draws exactly as today, an interaction whose tags contain `pack.sleep_tag` takes `sleep_ticks(drawn, effects.sleep)`. `effects.activity(tags)` is multiplied beside every `disposition_multiplier` in [Facts](#facts-established-while-planning) item 8 except `books/commands.rs`. Player orders are served without scoring and are unaffected.

- [ ] **Step 1: Write failing tests:**
  - `an_ill_sleeper_sleeps_longer_and_draws_the_same`: same seed, one housemate ill at peak; the sleep length equals `sleep_ticks(drawn, factor)` and the `SimRng` state after the draw equals the well world's.
  - `the_activity_multiplier_scales_the_score_at_the_scoring_site`: at peak, the bike's and the pool's scores equal the well scores times the kind's multiplier within 1e-6, and an untagged action's score is unchanged.
  - `an_ill_housemate_exercises_and_swims_less`: over 2,000 seeded choices on hand-made content with a bike and a pool in reach, the share choosing each is strictly lower than a well control's by more than four standard errors. Selection is a softmax, so the share is not asserted to fall in proportion.
  - `an_order_to_exercise_still_runs_while_ill`: a player order to use the bike is served at peak flu.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim illness::daily_life`; confirm the failures.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the Step 2 filter and `cargo test -j 2 -p terri-sim illness::identity`. Expected: pass.
- [ ] **Step 5:** Commit: `Let illness lengthen sleep and put housemates off exercise and swimming`.

### Task 7: Sick days

**Tier:** T2 (attendance and careers, a history of settlement defects).

**Files:**
- Create: `crates/terri-sim/src/attendance/sick_days.rs`, `crates/terri-sim/src/attendance/sick_day_tests.rs`
- Modify: `crates/terri-sim/src/{attendance.rs,careers.rs,shifts.rs,activity_log.rs,lib.rs}`, `crates/terri-sim/src/go_to_work_tests.rs` if a match needs the new variant

**Interfaces:**
- Produces:
  - `#[derive(Resource, Clone, Debug, Default, PartialEq)] pub(crate) struct SickDays { kept_home: BTreeMap<SimId, u64>, settled: BTreeMap<(SimId, u64), f32> }` with `kept_home(sim, start) -> bool`, `mark_home`, `clear_home`, `record_settled`, `settled(sim, start) -> Option<f32>`, `forget(sim)`.
  - `pub(crate) fn decide_at_start(world: &mut World, actor: Entity, sim: SimId, shift: &SavedScheduledShift, now: u64) -> bool` (marks and logs; returns whether the shift is kept home).
  - `pub(crate) fn sick_score(base: f32, share: f32) -> f32`.
  - `WorkStatus::SickDay(ShiftTimes)`.
  - `LogKind::SickDay = 16` and `ActivityLog::sick_day(tick, actor, label, kind)` under `CAREER`; `LogKind::ALL` gains it.
  - `pub enum SickDayView { Home { start_tick: u64, end_tick: u64 }, Settled { score: f32, base: f32 } }` and `Sim::sick_day_of(index: u32) -> Option<SickDayView>`; `Settled` refers to the outcome `attendance::report` shows.
  - `#[derive(Resource, Default)] pub struct SickDayDiagnostics { pub decisions: u64 }`, never saved or hashed.

**Behavior.** [Decided rules](#decided-rules) items 1 to 9 and [Sick-day arithmetic](#sick-day-arithmetic).

- [ ] **Step 1: Write failing tests** ([IL-tests] item 10):
  - `a_worker_above_the_threshold_stays_home_and_keeps_a_fight_and_a_book`: a reader with a waiting fight and flu above 0.5 at the start; after the start minute: at home, still reading, the fight still waiting, one `SickDay` record, `decisions` 1.
  - `the_decision_is_made_once_at_the_start`: `decisions` stays 1 over the whole shift, and an illness reaching the threshold one minute after the start sends nobody home.
  - `a_worker_below_the_threshold_goes`: severity just below the threshold; the worker departs at the start.
  - `a_sick_day_pays_nothing_and_counts_half_the_full_score`: three same-seed worlds forced to the same live inputs at settlement: worked in full, kept home, missed. Assert pay 0 for both non-worked, the outcome of the sick day equal to the missed one field by field, week scores `base`, `base * 0.5` and 0, and the settled mark holding `base * 0.5`.
  - `go_to_work_during_a_sick_day_settles_by_minutes_worked`: sent at the shift's midpoint; pay and score follow the minutes worked and no settled mark exists.
  - `a_recall_before_arrival_is_a_sick_day_and_they_stay_home` (Review focus 2).
  - `a_worked_minute_ends_the_sick_day`: sent during a sick day, works 30 minutes and is recalled; the mark is gone from the minute of the first worked minute, `go_to_work_status` is `Late`, `sick_day_of` is `None`, the worker leaves for work again on their own, and the shift settles from the minutes worked.
  - `every_path_that_closes_an_open_shift_clears_its_mark`: for the scheduled end, Assign career, Quit, the shift change command, the admin career, leave and shift edits, a death and a removed person, no kept-home mark remains and `v38::validate_live` passes afterwards (the last after Task 8; until then assert the resource directly).
  - `an_illness_ending_mid_shift_keeps_the_worker_home` (Review focus 1), for recovery, the setting switched off and an admin end.
  - `a_worker_already_on_the_way_is_not_kept_home`: Go to work before the start, illness above the threshold at the start.
  - `orders_for_a_worker_home_sick_raise_no_work_conflict_and_no_lateness` (Review focus 4): `work_conflicts` is empty, `ShiftContext::lateness` is `None` with hunger critical.
  - `a_career_change_settles_a_sick_day_and_a_shift_change_forfeits_it` (Review focus 5).
  - `go_to_work_status_reports_a_sick_day_and_accepts_the_command`.
  - `a_worker_who_dies_on_a_sick_day_leaves_no_mark`.
  - `sick_day_records_and_marks_follow_sim_id_order_after_archetype_churn`: two workers kept home in one minute after an insert and remove of `Eating` on the lower index ([L5]).
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim attendance::sick_day`; confirm the failures.
- [ ] **Step 3:** Implement the resource, the decision hook and skip in `start_tick`, the settlement branch in `settle`, every clear named in [Decided rules](#decided-rules) item 8, the `work_conflicts`, `ShiftContext::lateness` and `go_to_work_status` changes, `forget` in `attendance::forget`, the Log record, `Sim::sick_day_of` and `Sim::new` inserting both resources.
- [ ] **Step 4:** Run the Step 2 filter, `cargo test -j 2 -p terri-sim attendance`, `cargo test -j 2 -p terri-sim careers` and `cargo test -j 2 -p terri-sim go_to_work`. Expected: pass.
- [ ] **Step 5: Mutation checks.** Move the decision after `withdraw_waiting_for_shift` (the fight test fails); drop `!manual` from the skip (the recall test passes for the wrong reason or the sent test fails; record which); decide on every minute instead of the start (the once test fails); delete the `work_conflicts` exclusion; delete the `lateness` exclusion; delete the clear at the first worked minute (the worked-minute test fails); delete the clear in the missing-person branch (the closing-paths test fails).
- [ ] **Step 6:** Commit: `Keep a worker home sick and count the day at half`.

### Task 8: Save version 38, the hash block, Build mode and Admin Undo

**Tier:** T2 (saves, hash and install paths with a history of defects).

**Files:**
- Create: `crates/terri-core/src/save_v38.rs`, `crates/terri-sim/src/save/v38.rs`, `crates/terri-sim/src/save/v38_tests.rs`
- Modify: `crates/terri-core/src/{lib.rs,save.rs}`, `crates/terri-sim/src/{save.rs,lib.rs,admin.rs,admin/edits.rs,current_test_snapshot.rs,build_transaction.rs}`, `crates/terri-sim/src/build_transaction/ordinary.rs`, `crates/terri-wasm/src/{lib.rs,current_test_snapshot.rs}`, `web/src/storage/save-header.ts`, `web/tests/{save-worker,persistence-controller,file-save-backend,save-export-import}.test.ts`, `docs/ARCHITECTURE.md`, and every file `rg -n "v37::|save_snapshot_v37|load_snapshot_v37|SaveSnapshotV37" crates web/src` lists outside the save layers

**Interfaces:**
- Produces: [Save changes](#save-changes) items 1 to 7; `save::v38::{capture, capture_without_commands, validate_live, restore}`; `Sim::{save_snapshot_v38, try_save_snapshot_v38, load_snapshot_v38}`; `SAVE_SCHEMA_VERSION = 38`.

- [ ] **Step 1: Write failing tests:**
  - `a_save_on_a_sick_day_continues_identically_through_settlement`: save mid-shift after the illness ended, load, compare `world_hash` every minute until a day after settlement, and the settled marks match.
  - `the_sick_day_hash_block_sees_each_field`: change each list field in turn; the hash moves, and restoring it restores the hash.
  - `a_world_without_sick_days_hashes_as_before`: the `determinism_tests` golden and the bridge golden are unchanged.
  - `malformed_sick_day_rows_are_refused_without_touching_the_live_world`: one case per rule in [Save changes](#save-changes) item 3; live bytes and hash unchanged after each.
  - `a_changed_share_still_loads_a_settled_mark`.
  - `older_projections_of_a_sick_day_pass_the_frozen_validators`: a v37 and a v17 projection of a world with a settled sick day load.
  - `schema_37_save_of_an_ill_worker_loads_and_decides_at_the_next_start`, over the Task 1 fixture, in `crates/terri-wasm/src/illness_save_tests.rs`.
  - `a_sick_day_survives_build_cancel_confirm_purchase_and_admin_undo`, with the four sub-cases of slice 1's illness case.
  - In `web/tests`: version 38 is current, 34 stays refused, 37 and 36 are accepted for import.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim save::v38`; confirm the failures.
- [ ] **Step 3:** Implement, including `same_apart_from_walk_steps` over every V38 field.
- [ ] **Step 4:** Scan native and wasm byte fixtures that cut a save at a field boundary and update each boundary table in one explicit edit ([L-save-tail-offset-fixtures]).
- [ ] **Step 5: Completeness check.** `rg -n "v37::|save_snapshot_v37|load_snapshot_v37" crates` matches only the save layers, the v37 projections and tests that pin 37 on purpose; name each in the record.
- [ ] **Step 6:** Run `cargo test -j 2 -p terri-core`, `cargo test -j 2 -p terri-sim`, `cargo test -j 2 -p terri-wasm`; build the wasm; run the four web save tests. Expected: pass.
- [ ] **Step 7: Mutation checks.** Delete the hash block; restore with `v37::restore` at one Build site and at the ordinary purchase site; drop `kept_home` from capture; drop the open-shift match from validation.
- [ ] **Step 8:** Update `docs/ARCHITECTURE.md` with schema 38.
- [ ] **Step 9:** Commit: `Save sick days as schema 38 and keep them through Build and Undo`.

### Task 9: Browser reads

**Tier:** T3 (wrappers over defined reads).

**Files:**
- Modify: `crates/terri-wasm/src/lib.rs`, `crates/terri-wasm/src/sick_day_boundary_tests.rs` (created in Task 5), `web/src/bridge.ts`
- Create: `web/tests/sick-day-wasm.test.ts`

**Interfaces:**
- Produces: `SimHandle.sick_day_of(entity_index: u32) -> Vec<f64>`: `[]`, `[1, start_tick, end_tick]` or `[2, score, base]`; bridged as `sickDayOf(entityIndex): { state: 'home'; startTick: number; endTick: number } | { state: 'settled'; score: number; base: number } | null`. `go_to_work_status` code 7 with start and end; `GoToWorkState` gains `'sick'` at index 7.

- [ ] **Step 1: Write failing tests** in `sick_day_boundary_tests.rs` and `sick-day-wasm.test.ts`: `sick_day_of_is_empty_when_working_and_for_furniture`; `sick_day_of_reports_home_then_settled`; `go_to_work_status_reports_a_sick_day`; the Task 5 browser walking test.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-wasm sick_day`; confirm the failures.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Build the wasm and run `npm test -- --maxWorkers=1 tests/sick-day-wasm.test.ts tests/bridge.test.ts` in `web/`. Expected: pass.
- [ ] **Step 5:** Commit: `Expose sick days to the browser`.

### Task 10: Measurements and confirmed tuning

**Tier:** T3 runs the studies; the coordinator approves the values ([P7]).

**Files:**
- Modify: `crates/terri-sim/examples/satisfaction_study.rs`, `content/tuning.toml`, `docs/specs/2026-11-30-illness-slice-2-verification.md`

- [ ] **Step 1:** Rerun `--mode flu` from slice 1 for a 14-day and a 7-day flu and a 3-day and 6-day cold. Rule: a 14-day flu still lowers life satisfaction by 2 to 5 points against its control; if not, lower the flu's `satisfaction_loss_per_day` and record why.
- [ ] **Step 2:** Add `--mode sick-days --seeds N`: the slice 1 [P7] three-worker household; each seed admin-starts each whole length of each kind for one worker on a Sunday evening and runs until recovery plus a week. Report per kind and length: sick shifts, weekly performance of the affected weeks, warnings, the lowest hunger and energy, and deprivation deaths. Time one seed and keep the run under 20 minutes.
- [ ] **Step 3:** Rules. Zero deprivation deaths in every seed, or lower the energy entry of `need_decay` and rerun, because the guide says colds and flu kill nobody. Sick shifts for an average flu from 3 to 7 and for an average cold from 0 to 2. Report how often a 14-day flu warns a worker, for [P2].
- [ ] **Step 4:** Record measurement 5 (days ill per housemate) unchanged from slice 1 or remeasured if a value changed.
- [ ] **Step 5:** Write the chosen values with comments naming the record; record each command, output, runtime and value. Rerun `cargo test -j 2 -p terri-data` and `cargo test -j 2 -p terri-sim illness`. Expected: pass.
- [ ] **Step 6:** Commit: `Tune illness effects and sick days from measured household runs`.

### Task 11: Pinned results and the cross-target golden

**Tier:** T2 (determinism golden values).

**Files:**
- Modify: `crates/terri-wasm/src/illness_boundary_tests.rs`, `web/tests/illness-wasm.test.ts`, and each test the run below names

- [ ] **Step 1:** Run `cargo test -j 2 --workspace --no-fail-fast` and save the output under `.local-build/illness/`. Every failure must either start an illness on purpose or be listed with its reason; a test of a world with no illness that fails is a defect in this slice, not a value to update.
- [ ] **Step 2:** Rerun slice 1's tripwire (`TERRI_ILLNESS_TRIPWIRE` at the top of `illness::start`, uncommitted). Expected: the same set as slice 1's merge record, since this slice adds no onset path. Remove it and confirm the file's SHA-256 matches.
- [ ] **Step 3:** Re-pin `shipped_household_illness_replay_matches_its_golden_vector` (now `3325737841328781816`) natively and in `web/tests/illness-wasm.test.ts` from the failure output, with the reason: the ill housemates now decay faster, walk more slowly, sleep longer and can take sick days.
- [ ] **Step 4:** Add `shipped_worker_sick_day_replay_matches_its_golden_vector`: `SimHandle::from_lot()`, a flu for the shipped worker that keeps them home for at least two shifts (assert the settled marks first), 14 game days, a golden hash read from the failure output, repeated in `web/tests/sick-day-wasm.test.ts`, each file naming the other ([L13]).
- [ ] **Step 5:** List every changed test and value with its reason in the record.
- [ ] **Step 6:** Commit: `Re-pin the illness replay and pin a sick-day replay on both targets`.

### Task 12: Mockups for Tim's approval

**Tier:** T1 or T2 generates; a T2 or T3 `first-use-review` agent reviews rendered screenshots.

This task can run beside Tasks 1 to 11. Rendering mockup files is the one exception to Global constraint 2's browser rule; it opens no game page and starts no game server.

- [ ] **Step 1:** Mock up [S1] to [S7] at desktop and phone sizes in the dark and light themes, with a worker kept home, a settled sick day, a worker sent during a sick day, and a well worker for comparison. Name the files under a `mockups` folder.
- [ ] **Step 2:** Run `layout-check.js` in every rendered state and fix every finding. Open every image and check it against the defect catalog.
- [ ] **Step 3:** Brief the reviewer with only the player and their goal, never what a control does. Fix the findings that hold up. Write the `~/.claude/mockup-reviews/` record the global instructions require.
- [ ] **Step 4:** Ask Tim through the question tool for approval, with [P4] to [P6] and, if still open, [P1]. Task 13 does not start before approval.

### Task 13: Build the approved interface

**Tier:** T3 (shell code behind approved mockups).

**Files:**
- Modify: `web/src/ui/{career-panel.ts,activity-log-words.ts,activity-log-compose.ts,household-words.ts,dock-status.ts,work-order-confirmation.ts}` as the approved mockups require, and their tests under `web/tests/`

- [ ] **Step 1: Write failing tests:** `careerWorkView` for state `sick`; the attendance line for `home` and `settled`; the Log words for kind 16 with each kind and an unknown kind; the dock status while kept home; the confirmation sentence when approved.
- [ ] **Step 2:** Run `npm test -- --maxWorkers=1` on those files; confirm the failures.
- [ ] **Step 3:** Implement the approved wording exactly.
- [ ] **Step 4:** Run the Step 2 tests and the web typecheck. Expected: pass.
- [ ] **Step 5:** Commit: `Show sick days in the Career tab, the Log and the status line`.

### Task 14: Played visual pass

**Tier:** T2 (played check and visual evidence).

- [ ] **Step 1:** Follow `docs/testing-protocol.md` section 9 and the project's browser rules: the existing 5174 server only, the game muted, the page closed in a `finally` block. Watch an admin-started flu from onset through a sick day, a Go to work during a sick day, a slow walk across the house at the peak, a longer sleep, and recovery. Watch a well housemate's walk for comparison.
- [ ] **Step 2:** Capture screenshots of every approved surface at desktop and phone sizes. Inspect each image yourself, then obtain a fresh independent visual review of the actual images, including the walk animation's legs at the slower pace.
- [ ] **Step 3:** Record what was watched, the images and the review's findings with their dispositions in the verification record. No video enters the repository.

### Task 15: Documents, the player guide and the changelog

**Tier:** T2 (player prose and documentation).

**Files:**
- Modify: `docs/specs/2026-11-28-illness.md` ([IL-save] item 1.2, the kept-home list), `docs/player-visible-strings.md`, `docs/glossary.md`, `docs/player/glossary.md`, `docs/GAME-SYSTEMS.md`, `docs/player/{mood-and-personality.md,the-world.md,needs.md,ui-elements.md,effects.json,reviewed-sources.json}`, `docs/player/generated/reference.json`, screenshots under `docs/player/images/`, `docs/player/changelog/{date}-*.md`, `docs/lessons-learned.md` if a lesson arose

- [ ] **Step 1:** List [S1] to [S6] in `docs/player-visible-strings.md` under Illness, marked for the owner's review. Add "sick day" to both glossaries.
- [ ] **Step 2:** Read `docs/player-guide-authoring.md`. In `mood-and-personality.md#illness`, replace "An illness does not yet change how fast needs fall, how quickly the person walks, or whether they go to work." with the new effects. Add sick days to `the-world.md#careers`, illness to `needs.md#timing-and-decay`, and the sick state to `ui-elements.md#go-to-work`. Keep "Colds and flu do not kill anyone" only if Task 10 found no deaths. Update `effects.json` and the desktop and phone screenshots from Task 14.
- [ ] **Step 3:** Run `node scripts/check-player-reference.mjs --verify-export`; review the changed sources, then `--refresh`, and review the diff. Obtain a fresh novice-player review of the changed articles.
- [ ] **Step 4:** Apply `.agents/skills/maintain-changelog/SKILL.md`. Extend the entry for the delivery date if one exists; otherwise create one. Proposed bullets: an ill housemate's needs fall faster, they sleep longer and walk more slowly, and they exercise and swim less; a worker who is ill enough when a shift starts stays home for a sick day, which pays nothing and counts half the shift's score in the weekly review; Go to work still sends them. Run `node --test scripts/build-changelog.test.mjs` and `node scripts/build-changelog.mjs`.
- [ ] **Step 5:** Run `py -3 -B scripts/check-local-ci.py run --group docs --group site --report .local-build/local-ci/docs.json`. Expected: pass.
- [ ] **Step 6:** Commit: `Document how illness changes daily life and work`.

### Task 16: Full local checks and handback

**Tier:** the implementing worker runs it; independent review belongs to the orchestrator.

- [ ] **Step 1:** Recheck the save version evidence.
- [ ] **Step 2:** Run `py -3 -B scripts/check-local-ci.py run --report .local-build/local-ci/report.json` on the final commit. Expected: `complete: true` with every check passing, or each failure shown to fail on the base too.
- [ ] **Step 3:** Confirm the verification record holds every measurement, every mutation check with its failure output and restore, and every changed pinned value with its reason.
- [ ] **Step 4:** Report the branch head, the checks run and the decisions still pending to the orchestrator for fresh-context review. Do not push before [P1] is answered.

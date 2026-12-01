# Illness slice 2 verification record

This record holds the measurements, mutation checks and changed pinned values for slice 2 of [the illness design](2026-11-28-illness.md), as [IL-measure] and [IL-tests] require. The implementation plan is [docs/superpowers/plans/2026-11-30-illness-slice-2.md](../superpowers/plans/2026-11-30-illness-slice-2.md).

Every mutation check below follows `docs/testing-protocol.md` section 1: the file is staged and hashed, the mechanism is deleted, the named test fails by assertion (a compile failure is not evidence, [L21]), and the file is restored by a reverse edit, never by `git checkout` ([L9]). The restore is proved by a matching SHA-256 and an empty `git diff -- <file>`.

## Contents

1. [Task 1: version evidence, the schema 37 fixture and identity pins](#task-1-version-evidence-the-schema-37-fixture-and-identity-pins)

## Task 1: version evidence, the schema 37 fixture and identity pins

**Save version evidence, 2026-11-30.** After `git fetch --prune origin`, `origin/main` is `c03cf9ea9` and writes 37; it is an ancestor of this branch. Across every remote branch, the highest other writer is `origin/twcx/chore-scheduling` at 35 (open pull request 382, the only open pull request). Across every path in `git worktree list`, the highest writer is 37 (this worktree), and no `crates/terri-core/src/save_v38.rs` exists anywhere. Version 38 is free.

**The schema 37 fixture.** `crates/terri-wasm/tests/fixtures/illness-v37/worker-ill-before-shift.sav`, 9,367 bytes, SHA-256 `6060a79ab09b349343e4005a36281a5a9001bfddcd3bdcc97b161bc0176dc959`, written at commit `0a892d9e9` by a scratch example that was deleted afterwards. The shipped worker is at home at tick 10,410, 30 minutes before a shift that starts at tick 10,440, with a 10-day flu whose severity is exactly 1 at that start. Its README in the same folder records how it was made. A first run was refused by the admin edit, because an illness cannot be older than the world; the producer then waited until day 5.

**Identity pins.** `crates/terri-sim/src/illness/identity_tests.rs` records the arithmetic of a well housemate from the unchanged tree. Each constant was read from the test's own failure output ([L33]).

| Test | What it pins |
| --- | --- |
| `a_well_housemate_walks_a_long_path_on_the_same_positions` | A 30-tile L walked with no target: 121 ticks, a hash of every tick's position bits, and the final position. |
| `a_well_housemate_decays_by_the_same_bits` | `decay_needs` alone for 1,000 ticks on three housemates with uneven drain, one awake, one asleep in a bed, one at work: every need's bits at ticks 1, 10, 100 and 1,000. |
| `forecasts_of_a_well_housemate_return_the_same_bits` | `after_decay`, `predict_phases` awake and asleep, `survival_penalty` twice, `fill_ticks` for the shipped shower, and `travel_ticks` at four distances. |
| `well_sleep_lengths_and_draw_counts_are_unchanged` | Twenty lie-downs on a 437-minute bed through `follow_path`: each drawn length and the generator state after them. |

`cargo test -j 2 -p terri-sim --lib illness::identity` passed 4 tests, exit 0, on the unchanged tree.

## Task 2: tuning schema, compilation and historical values

New keys: the root `walk_ticks_per_tile` (4), `[illness] sick_day_score_share` (0.5), and per kind `need_decay`, `sleep_length`, `extra_walk_ticks`, `activity_multipliers` and `stay_home_severity`, at the plan's proposed values, each marked unmeasured until Task 10. Every pack published before this slice converts with `Tuning::SHIPPED_WALK_TICKS_PER_TILE = 4` and `IllnessTable::HISTORICAL.sick_day_score_share = 0.5`.

**Changed pinned values, with reasons.**

1. `crates/terri-data/tests/fixtures/inherited-runtime.pack` was regenerated with `TERRI_WRITE_RUNTIME_FIXTURE=1`: 26,832 bytes, SHA-256 `b0d40734d8d828da2d826778d2dc319f37ede40c1323dd5164882a7e1ba80768`, became 26,837 bytes, SHA-256 `077648258a7acaddfaf6fb87ca340d1c6933870ad8a4c4bf05e3e483072c2eb6`. The compiled tuning gained the walking pace (a one-byte varint) and the illness table gained the share (four bytes); the fixture has no illness kinds, so nothing else moved. Behavior is unchanged.
2. `a_compiled_pack_serialises_to_a_stable_golden_vector` did not fail and needed no change: it compares the compiled pack with the two published conversions, and the test tuning carries the historical walking pace and share.
3. `the_appended_tuning_knobs_keep_their_slots` in `pack.rs` was extended, not re-pinned: the walking pace is now the last byte of `Tuning`, and the topic memory knobs it already pinned are the thirteen bytes before it.
4. `shipped_migration_scopes_retirement_balance_and_seating_changes` in `content_hierarchy.rs` compiles the pre-hierarchy objects with today's tuning. Those objects have no exercise bike and no pool, so the new tag check refused the `exercise` and `pool_swimming` multipliers. Its compile helper already strips the bills marks for objects that old; it now also clears the illness activity multipliers there. Its pinned fingerprints are unchanged.

`cargo test -j 2 -p terri-data --no-fail-fast` failed only `inherited_runtime_fixture_compiles_real_model_actions_and_rounding`, exit 101, before the fixture was regenerated; every other target passed. After regenerating, `cargo test -j 2 -p terri-data --test inherited_runtime` passed 3 tests, exit 0. `cargo test -j 2 -p terri-sim --lib illness` passed 45 tests, exit 0, the identity tests unchanged.

## Task 3: the illness effects module

`crates/terri-sim/src/illness/effects.rs` turns a housemate's illness and the minute into need decay scales, a sleep factor, a walking pace and an activity multiplier, and gives a well housemate, or one whose kind the content no longer has, exact ones and today's pace.

**Test first.** With the module stubbed to report every housemate well, keep every drawn sleep length and read a course scale of 1, `cargo test -j 2 -p terri-sim --lib illness::effects` failed 3 of 4 tests by assertion, exit 101: `effects_follow_severity_at_seven_points`, `a_drain_course_reads_the_severity_of_each_tick` and `sleep_ticks_keeps_a_well_length_and_rounds_an_ill_one`. `a_well_housemate_gets_exact_ones_and_todays_pace` passed against the stub, as it should. The real module was restored from a scratch copy, SHA-256 `0135e1a44ce278a800cdde585973c7fbb3838297c63da5c820bd95a6e80759f8` before and after. With it, the same command passed 4 tests, exit 0.

## Task 4: need decay and every decay forecast

`decay_needs` multiplies each need's drain by the illness scale of the minute as its last factor. `fill_ticks` plans a toilet, shower or bath use against the course, reading the scale of each minute it drains (`first_tick + k - 1` on loop tick `k`), and its guard compares delivery with the scaled drain of the first drained minute. `after_decay`, `predict_phases`, `object_outcome`, `recipe_outcome`, `planned_ticks_after` and `survival_penalty` take the scale of the minute the forecast is made. `select_action` reads it once per housemate; `privacy.rs` and `reading/planning.rs` read it through `illness::effects::of_entity`; callers with no housemate pass `WELL`.

**Test first.** The five tests in `crates/terri-sim/src/illness/decay_tests.rs` were written against the new signatures, so the tree did not compile before the change (`E0061`); no assertion run of the red state was recorded. The removal checks below stand in for it: each takes one piece of the behavior out of the finished change.

| Removal | Result |
| --- | --- |
| `decay_needs` reads `WELL` | `an_ill_housemate_decays_by_the_scaled_rate`, `a_shower_during_the_rise_ends_at_exactly_full` and `a_faster_energy_drain_brings_bedtime_forward` fail |
| `after_decay` drops the scale | `each_forecast_includes_the_scale_of_its_minute` fails |
| `select_action` reads a well housemate's values | no test fails (see below) |

**Mutation checks** (plan Step 5), each run with `cargo test -j 2 -p terri-sim illness::decay`, each file restored by the reverse edit and its SHA-256 compared with the value before the mutation:

| Mutation | Result | Restore |
| --- | --- | --- |
| `fill_ticks` drops the scale | the shower test and the drawn-length test fail, exit 101 | matches `cc9bebbcbfe4e921` |
| `fill_ticks` reads the scale at `first_tick + k` | the shower test fails, exit 101 | matches `cc9bebbcbfe4e921` |
| the guard compares with the unscaled drain | the drawn-length test fails, exit 101 | matches `cc9bebbcbfe4e921` |
| `decay_needs` multiplies the scale in before the rate | `an_ill_housemate_decays_by_the_scaled_rate` fails, exit 101 | matches `1ffa15928d84672c` |

The first runs of the second and fourth mutations passed, so the tests were strengthened before these results:

1. The shower test is now on a knife edge. Hygiene starts at 20.57, the housemate's hygiene drain is 1.3, and the kind's hygiene multiplier is 8 over a 36-minute rise. The shower then fills on its last tick by less than the extra drain of reading each minute a minute late. A scan of starting levels found the window from about 20.43 to 20.70 where both a dropped scale and a late scale change the planned length; 20.57 is inside it.
2. The plan expects the fourth mutation to fail the shower test's exact hygiene bits. It cannot: a hygiene level near 50 absorbs a difference in the last bit of a drain near 0.05 when it is subtracted. `an_ill_housemate_decays_by_the_scaled_rate` now starts each need at one and a half times its expected fall, so the subtraction is exact and the result's bits are the fall's bits, and it asserts those bits instead of a 1e-6 tolerance. That test fails under the mutation.

**Gap.** No test fails when `select_action` forecasts an ill housemate with a well housemate's scale; the bedtime test passes because play's faster drain alone brings bedtime forward. The forecast functions are tested directly, and `select_action` passes `ill.need` to all nine forecast calls by inspection. The plan asks for no wiring test here.

`cargo test -j 2 -p terri-sim --lib illness::decay` passed 5 tests, exit 0, and `cargo test -j 2 -p terri-sim --lib illness::identity` passed 4 tests, exit 0, the identity constants unchanged. `cargo test -j 2 -p terri-sim --no-fail-fast` passed 2,609 tests with 4 ignored, exit 0, before two of the decay tests were strengthened; that touched only `decay_tests.rs`, and the five tests pass after it.

## Task 5: walking pace and the six travel estimates

`systems::advertise::TILES_PER_TICK` is gone. `follow_path` moves each housemate `1 / pace` tiles a minute, where the pace is the tuned `walk_ticks_per_tile` (4) plus the illness's extra minutes at the current severity, rounded. The six travel estimates take the same pace: `travel_ticks`, `score_advertisement`, the three in `autonomy.rs` (the leisure term of `need_score`, and the time and the recovery delay of `survival_penalty`), and the wait conversion in `select_action`, now `advertise::wait_tiles`. `recipe_outcome` takes the pace for its `travel_ticks`. A well housemate's pace is 4, and multiplying by 4 is exact where dividing by 0.25 was, so their arithmetic is bit-identical; `a_well_housemate_walks_a_long_path_on_the_same_positions` and the forecast pins pass unchanged.

**Beyond the plan.** The wander risk in `select_action` estimated a wander as `wander_pause_ticks + wander_radius_tiles * 4`, a literal copy of the pace. It now reads `walk_ticks_per_tile` from tuning, which gives the same value for everyone. Whether an ill housemate's wander estimate should use their slower pace is not covered by the plan or the spec, which name six estimates; it is left at the tuned well pace for the coordinator to decide.

**Measured minutes per tile** on a straight 12-tile path (`an_ill_housemate_takes_longer_per_tile_and_a_well_one_does_not`), from the start to the minute the walker stands on the last tile:

| Course point | Cold (pace) | Cold minutes a tile | Flu (pace) | Flu minutes a tile |
| --- | --- | --- | --- | --- |
| Severity about 0 | 4 | 4.0 | 4 | 4.0 |
| Severity just above 0.5, easing | 5 | 5.75 | 5 | 5.75 |
| Severity 1 | 5 | 5.75 | 6 | 6.4166665 |

A pace of 4 is a quarter tile a minute, exact in binary. Steps of a fifth or a sixth of a tile can leave the walker a hair short of the tile, so the snap onto it takes one more minute, as [IL-effects] item 4 allows: 9 of 12 tiles take 6 minutes at a pace of 5, and 5 of 12 take 7 at a pace of 6. The estimates assume the nominal pace, so an ill housemate's walk takes up to about 15% longer than its forecast.

**Browser build.** `crates/terri-wasm/src/sick_day_boundary_tests.rs` `ill_walking_minutes_per_tile_match_in_the_browser_build` runs the shipped household two days, gives its first housemate a cold at its worst, a flu at its worst, or nothing, and counts over 1,200 minutes of ordinary life the minutes the housemate moved and the tiles they arrived on. On this commit it measured well 324 minutes over 69 tiles (4.70 a tile), cold 488 over 90 (5.42), and flu 551 over 95 (5.80). Ordinary life has diagonal steps and stops, so these are not the straight-line paces. The counts depend on the shipped illness tuning, so by the plan's global constraint 11 they are not pinned yet: the test asserts that each kind that slows walking makes a tile take longer, and Task 11 pins the counts here and in `web/tests/sick-day-wasm.test.ts`, which Task 9 creates.

**Test first.** As in Task 4, the tests were written against the new signatures, so the red state was a compile error, not an assertion. The first assertion run of `an_ill_housemate_takes_longer_per_tile_and_a_well_one_does_not` failed with placeholder values, exit 101, and the measured values above were read from its output ([L33]); a first version that counted to the end of the path measured a well walk at 4.0833335 minutes a tile, because the path ends a minute after the arrival, so the test now counts to the arrival. The mutation checks below remove the behavior one estimate at a time.

**Mutation checks** (plan Step 5, extended to every estimate), each run with `cargo test -j 2 -p terri-sim --lib illness::walk`, each file restored by the reverse edit with its SHA-256 compared:

| Mutation | Result | Restore |
| --- | --- | --- |
| `follow_path` walks a quarter tile a minute for everyone | the ill walking test fails, exit 101 | matches `45c7d0cf9cc147ff` |
| `travel_ticks` divides by 0.25 | the estimates test fails, exit 101 | matches `dca80760527b7b13` |
| `score_advertisement` divides by 0.25 | the estimates test fails, exit 101 | matches `128b5d75cb5eb868` |
| `wait_tiles` multiplies by 0.25 | the estimates test fails, exit 101 | matches `128b5d75cb5eb868` |
| the `need_score` leisure term divides by 0.25 | the estimates test fails, exit 101 | matches `6ae649f4262f16c8` |
| the `survival_penalty` time divides by 0.25 | the estimates test fails, exit 101 | matches `6ae649f4262f16c8` |
| the `survival_penalty` recovery delay divides by 0.25 | the estimates test fails, exit 101 | matches `6ae649f4262f16c8` |

`travel_cost_uses_the_tuned_walk_speed` replaces `travel_cost_uses_the_declared_walk_speed`, at the shipped pace of 4. `cargo test -j 2 -p terri-sim --lib illness::` passed 39 tests, exit 0, the identity constants unchanged. `cargo test -j 2 -p terri-sim --no-fail-fast` passed 2,611 tests with 4 ignored, exit 0, so every terri-sim pin of a world without illness held; the terri-wasm goldens run in Task 11. `cargo test -j 2 -p terri-wasm --lib sick_day` passed 1 test, exit 0. `cargo check -j 2 -p terri-sim --all-targets` exit 0, with the expected unused-code warnings for the sleep factor and the activity multiplier that Task 6 consumes.

## Task 6: sleep length and activity multipliers

`follow_path` reads a housemate's illness effects once a minute. After `sample_duration` draws a use's length exactly as before, a use whose tags carry the pack's sleep tag lasts `illness::effects::sleep_ticks(drawn, sleep factor)`, which keeps the drawn length when the factor is exactly 1. The activity multiplier is multiplied in beside `trait_effects::disposition_multiplier` at the object, chain and both social sites of `select_action` and in `reading::planning::disposition`; `books/commands.rs` ranks titles, not actions, and is unchanged. A player's order is served without scoring, so it still runs.

**Test first.** With only the test module declared, `cargo test -j 2 -p terri-sim --lib illness::daily_life` failed 3 of 4 tests, exit 101: the sleep test (364 minutes against the expected 491), the score test (the bike scored 0.36234692 ill against 0.05435204 expected), and the share test (the bike chosen 81% of the time ill and well). `an_order_to_exercise_still_runs_while_ill` passed, as it should: it guards that the multiplier never reaches an order.

**Two corrections while writing the tests.**

1. A one-tile object with the `pool_swimming` tag was never a candidate, because a pool is approached at its ladder, west of its second row, which a one-tile object puts on a diagonal. The test pool is two tiles square.
2. With the bike, the pool and the television in one room, the ill housemate swam more often than the well one (3.2% against 2.25%), because the share the bike lost went partly to the pool. Each activity is now offered beside the television alone, so its lost share can only go to the television. The plan's test wording allows this; it asks only that each share be lower by more than four standard errors.

**Mutation checks**, run with `cargo test -j 2 -p terri-sim --lib illness::daily_life_tests -- --skip exercises_and_swims_less`, each restored by the reverse edit with its SHA-256 compared:

| Mutation | Result | Restore |
| --- | --- | --- |
| the object site drops the activity multiplier | the score test fails, exit 101 | matches `8bf6a223b02008a5` |
| `follow_path` lengthens a sleep by a factor of 1 | the sleep test fails, exit 101 | matches `280598e7dacbbc21` |

A first run of both used two test filters, which `cargo test` refuses (exit 1, no test ran); its restores also matched, and it is not counted ([L21]).

`cargo test -j 2 -p terri-sim --lib illness::daily_life` passed 4 tests, exit 0. `cargo test -j 2 -p terri-sim --lib illness::` with the 2,000-choice test skipped passed 42 tests, exit 0, the identity constants unchanged, and `cargo test -j 2 -p terri-sim --lib reading` passed 109 tests with 1 ignored, exit 0.

**Follow-up: the pace at the scoring site.** `select_action_scores_travel_at_the_ill_pace` gives a housemate a kind that only slows walking and checks that the utility `select_action` records for a television four tiles away is lower ill than well. Passing the tuned well pace to the object site's `need_score` instead of the housemate's makes it fail, exit 101, restore matching `8bf6a223b02008a5`. It closes, for the object site, the Task 5 gap that no test read the pace where `select_action` scores. The chain, social and reading sites of the pace and of the activity multiplier, and `privacy.rs`, still have no wiring test. The leisure tests now build their pack once per test. `cargo test -j 2 -p terri-sim --lib illness::daily_life` passed 5 tests, exit 0. `cargo check -j 2 --workspace --all-targets` exit 0 with no warnings.

## Task 7a: the sick-day decision at a shift's start

`attendance::start_tick` calls `sick_days::decide_at_start` for every active shift, right after `active` is computed and before the fight withdrawal. The decision acts only in the minute equal to the open shift's `start_tick`, for a worker with no worked minute who is at home (no `AtWork`, not `Commuting::Outbound`, no manual work trip) and whose illness is at least the kind's `stay_home_severity`. It marks the shift in the new `SickDays` resource, counts one decision in `SickDayDiagnostics` and writes one `LogKind::SickDay` (16) record under Career. On that minute and every later one, a worker whose open shift is marked and who has no manual trip skips the withdrawal and the departure. `work_conflicts` lists no conflict for such a worker, `ShiftRhythm::lateness` returns `None`, `reading::floor::due_at_work` is false, and `go_to_work_status` returns `WorkStatus::SickDay`, which `can_go` accepts and `go_to_work_or_refuse` treats as `Late`; the browser reads it as state code 7. `Sim::sick_day_of` reports `Home` only. `decide_at_start` reads the open shift itself, so it takes no `shift` argument, unlike the plan's signature.

The tests use `test_content::sick_day_kind`: a kind with no other effect that is at exactly 0.5 at minute 180 of a one-day course. The plan's first test is split in two: the fight half is `a_worker_at_the_threshold_stays_home_and_keeps_a_waiting_fight` in `attendance/sick_day_tests.rs`, and the book half is `a_reader_kept_home_sick_keeps_reading` in `reading/tests/floor.rs`, beside the reading fixture. `a_worker_home_sick_tidies_a_floor_book` is there too.

**Test first.** With the types, the Log kind and the resources in place and nothing wired, `cargo test -j 2 -p terri-sim sick` failed 11 of 16 matching tests, exit 101, each at an assertion. The tests already passing were the two guards, `a_worker_below_the_threshold_goes` and `a_worker_already_on_the_way_is_not_kept_home`, and three older tests whose names contain "sick". The walking-home test first failed its own precondition, because the fixture's door is two tiles away and the worker was home before the start. The recall now comes in the minute before the start.

**Mutation checks**, each run on its own test with `cargo test -j 2 -p terri-sim --lib <test>` and restored by the reverse edit with its SHA-256 compared:

| Mutation | Result | Restore |
| --- | --- | --- |
| the decision moves after the fight withdrawal | the start-minute fight test fails, exit 101 | matches `c490e3c565c2e8de` |
| the skip runs only in the start minute | the mid-shift fight test fails, exit 101 | matches `c490e3c565c2e8de` |
| the decision runs on every minute from the start | the once test fails, exit 101 | matches `a4eebd0d2f1dbd04` |
| a worker counts as at home only with no `Commuting` | the walking-home test fails, exit 101 | matches `a4eebd0d2f1dbd04` |
| `work_conflicts` lists a worker home sick | the conflict and lateness test fails, exit 101 | matches `c490e3c565c2e8de` |
| `lateness` ignores the mark | the conflict and lateness test fails, exit 101 | matches `29de3c7c082a6ecb` |
| `due_at_work` ignores the mark | the floor book test fails, exit 101 | matches `de4992a7e09274e1` |
| `go_to_work_status` never reports `SickDay` | the status test fails, exit 101 | matches `82809641ab3681bb` |

**Step 4**, exit 0 each: `cargo test -j 2 -p terri-sim sick` (16 passed), `attendance` (87), `careers` (108), `go_to_work` (46), `reading` (111, 1 ignored), and `cargo check -j 2 -p terri-wasm --all-targets`. `cargo test -j 2 -p terri-sim determinism` passed 11 tests, exit 0, so no pinned world hash moved. The new resources are not hashed or saved until Task 8. The `SickDays` methods that Tasks 7b and 8 use draw a dead-code warning until then.

## Task 7b: settlement and every clear

`attendance::settle` decides a sick day when the shift is marked kept home and `worked_ticks == 0`, and clears the mark on every settlement path. The outcome record, pay, energy, satisfaction and job-satisfaction steps are exactly a missed shift's. With `Scoring::Week` the week receives `sick_days::sick_score(base, share)`, `base * share` clamped to 0 to 100, in place of 0. A settled mark `(sim, start_tick, score)` is recorded, and the diagnostic reason gains `; sick day, counted score {score:.2}`. A forfeited shift records no mark. The mark is also cleared in the first worked minute and in the missing-person branch of `account_and_settle`, and in `remove_registration`. `attendance::forget` removes every mark of a person who dies. `Sim::sick_day_of` now also reports `Settled { score, base }` for the outcome `attendance::report` shows.

The tests use three same-seed worlds for the arithmetic. One is a well worker who works the shift in full. The other two are twins kept home, and in one twin the mark is cleared in the minute before the end, so it settles as a missed shift from the same live inputs. The admin career, leave and shift edits are left out of `every_path_that_closes_an_open_shift_clears_its_mark` until Task 8. Until then, opening the admin session rebuilds the world from a schema 37 capture, which drops the mark, so those cases would pass without testing anything. Task 8 adds them.

**Test first.** With the Task 7b tests added and nothing implemented, `cargo test -j 2 -p terri-sim --lib attendance::sick_day` failed all 7 new tests at assertions, exit 101, and the 11 Task 7a tests passed. With the implementation, all 18 passed, exit 0.

**Mutation checks**, each restored by the reverse edit with its SHA-256 compared:

| Mutation | Result | Restore |
| --- | --- | --- |
| no clear at the first worked minute | the worked-minute test fails, exit 101 | matches `9e6cce3f0c497369` |
| no clear in the missing-person branch | the closing-paths test fails, exit 101 | matches `9e6cce3f0c497369` |
| neither the first-minute clear nor the `worked_ticks == 0` test | the worked-minute test fails, exit 101 | matches `9e6cce3f0c497369` |
| the level reward paid on a sick day | the arithmetic test fails, exit 101 | matches `9e6cce3f0c497369` |

The first run stopped after the second mutation, exit 1. Its new text, `continue;`, occurs 16 times in the file, so the reverse edit could not find it and the file was left mutated. The mutation had been killed. The line was put back by hand and the file's SHA-256 matched `9e6cce3f0c497369` again. The `sick` and `attendance` runs of that first pass each had one failure caused by the mutated file and are not counted. The `careers`, `go_to_work`, `reading`, `determinism` and wasm runs from that pass are not counted either. The runner now refuses, before changing anything, a mutation whose old or new text is not unique. The last three mutations ran again with a unique context.

**Step 4** on the restored file, exit 0 each: `cargo test -j 2 -p terri-sim sick` (23 passed), `attendance` (94), `careers` (108), `go_to_work` (47), `reading` (111, 1 ignored), `determinism` (11), and `cargo check -j 2 -p terri-wasm --all-targets`. The two row iterators Task 8 saves still draw a dead-code warning.

## Task 8: schema 38

`SaveSnapshotV38` appends the kept-home list and the sick-day list to V37 ([Save changes](../superpowers/plans/2026-11-30-illness-slice-2.md#save-changes)). `save::v38` captures both lists from the `SickDays` resource, checks their shape before the V37 restore, checks each row against the restored register after it, and installs them. Every check refuses with `SaveError::InvalidValue`. The world hash gains `attendance::sick_days::hash` after the illness block, which writes nothing while both lists are empty. Build mode, ordinary purchases, the admin panel, the native load and the browser load all capture and restore V38; the browser decodes 37 through an explicit branch. The missing-person branch of `account_and_settle` now forgets both of that person's lists, as death does, so a save taken after a person leaves passes the load checks.

**A fixture finding.** `a_save_on_a_sick_day_continues_identically_through_settlement` first failed one minute after the load. The cause is the Go to work fixture, not schema 38: a load of that fixture assigns a sleeping place the built fixture lacks, so the two worlds part on the next minute even with no illness and through a V37 round trip (first divergence at tick 2,101 in a scratch check). The test now passes the fixture through one save and load before the illness starts, and from then on every minute matches. The fixture's unsaved state is reported, not changed.

**Test first.** With the schema 38 tests and the Build case added over a skeleton that saved empty lists, `cargo test -j 2 -p terri-sim save::v38` failed 4 of 7, exit 101, and `cargo test -j 2 -p terri-sim a_sick_day_survives` failed, exit 101. Three passed on the skeleton: the no-sick-days hash and the older projections, which the skeleton could not break, and the admin clears, because `begin_admin` keeps the live world. With the implementation, all 7 and the Build case passed, exit 0.

**Browser tests.** `schema_37_save_of_an_ill_worker_loads_and_decides_at_the_next_start` loads the Task 1 fixture with no lists, saves the current schema with both empty, and keeps the worker home at tick 10,440. `every_cut_inside_the_sick_day_lists_is_refused` takes the fixture to the next working day's start, with one row in each list, and checks that every cut from the V37 boundary to the end, and a trailing byte, is refused without changing the live world, and that the whole save loads and saves the same bytes.

**Byte boundaries ([L-save-tail-offset-fixtures]).** The historical boundary tables cut frozen versions and need no change. Eight browser tests read the current bytes or cut an older payload from them by nesting depth, and compiled unchanged while decoding the wrong layer: `walk_corner_tests` and `save_v3_tests` decoded current bytes as V37, `job_search_tests` did so three times, and `hobby_mood_boundary_tests` (three cuts) and `pool_save_tests` (one) took the V31 payload one level too shallow. Each now decodes V38 or goes one level deeper. Two more failed in the targeted run and were fixed: `company_mood_boundary_tests` pins the current header at 37, now 38, and `need_mood_boundary_tests` lists the current payload's tail field by field, which now ends with the two sick-day lists.

**Completeness ([Step 5](../superpowers/plans/2026-11-30-illness-slice-2.md#task-8-schema-38)).** Current round trips in `walk_steps`, `reading/tests`, `dining/table_actions`, `attendance`, `build_transaction/cases`, `admin_illness_tests`, `illness_save_tests` and the `pool_review_saves` and `bath_review_saves` examples moved to V38; the two examples wrote V37 bytes under the current header, which the loader would refuse. `rg -n "v37::|save_snapshot_v37|load_snapshot_v37" crates` now matches only:

| Place | Why it names 37 |
| --- | --- |
| `terri-core/src/lib.rs` | the V37 module |
| `terri-sim/src/lib.rs` (7) | the V37 projection, its fallible form and its loader |
| `terri-sim/src/save/v38.rs` (3) | the layer under V38 |
| `terri-sim/src/admin/edits.rs` | the V37 live checks, kept beside V38's in `post_condition` |
| `terri-sim/src/save/v37_tests.rs` (17) | schema 37's own tests |
| `terri-sim/src/save/v38_tests.rs` | the V37 projection of a sick day, on purpose |
| `terri-wasm/src/lib.rs` | the explicit schema 37 load branch |

**Mutation checks**, each restored by the reverse edit with its SHA-256 compared, and the four files matched their hashes from before the run:

| Mutation | Result | Restore |
| --- | --- | --- |
| no sick-day hash block | the hash-field test fails, exit 101 | matches `19331ee699839965` |
| Build cancel restores with `v37::restore` | the Build case fails at Build Cancel, exit 101 | matches `a2dad5991e50462b` |
| the ordinary purchase restores with `v37::restore` | the Build case fails at the purchase, exit 101 | matches `ab66012fe967e560` |
| capture drops the kept-home list | the continuation and malformed-row tests fail, exit 101 | matches `482a95b6a94c3e1e` |
| validation skips the open-shift match | the malformed-row test fails, exit 101 | matches `482a95b6a94c3e1e` |

The first attempt stopped before changing anything, because the runner refuses an empty replacement that it could not find again; the hash mutation now leaves a marker comment.

**Step 6, targeted as the brief requires**, exit 0 each: `cargo test -j 2 -p terri-sim --lib -- save build_transaction admin determinism walk_steps attendance reading dining::table_actions sick` (837 passed, 2 ignored), `save::v38` again after the refusal kind changed (7 passed), `cargo test -j 2 -p terri-wasm --lib` filtered to the save, boundary, published, migration, job search, walk corner, golden and sick-day modules (159 passed and 3 failed, exit 101; the two boundary tests above then passed, exit 0), the release wasm build with `wasm-pack`, and `npx vitest run --maxWorkers=1` over the four web save tests (365 passed). The crate-wide `cargo test` runs were not run. The native determinism goldens held. The third failure is `shipped_household_illness_replay_matches_its_golden_vector`, which plan Task 11 Step 3 names for re-pinning because ill housemates now behave differently; it fails before its golden, at its check that the 28-day replay also rolls an illness, so Task 11 must settle that precondition as well as the hash. After the commit, `cargo test -j 2 -p terri-core` passed 172, exit 0, and the 287 `terri-wasm` lib tests the filter left out, run with one `--skip` per filtered module, passed, exit 0, so every `terri-wasm` lib test but the illness replay passes on schema 38. No other pinned value moved. The release wasm was built before the refusal kind changed from an entity reference to an invalid value; no web test reads that kind.

## Task 9: browser reads

`SimHandle.sick_day_of` returns `[]`, `[1, start_tick, end_tick]` or `[2, score, base]`, and `SimHandle.sick_day_score_share` reads the compiled share. The bridge adds `sickDayOf`, `sickDayScoreShare` and the `'sick'` Go to work state at index 7. The shell's `careerWorkView` already returns null for a state it does not name, so a kept-home worker's Go to work box is hidden until the Task 13 interface words it; no file under `web/src/ui/` changed.

**Test first.** With the four native tests added, `cargo test -j 2 -p terri-wasm --lib sick_day` failed to compile, exit 101, because the handle had neither read; the Go to work arm from Task 7a already existed. With the reads, 6 passed, exit 0. `web/tests/sick-day-wasm.test.ts` repeats the reads, the state and the shipped share through the release wasm, built with `wasm-pack` after the change, and the Task 5 walking measurement with the assertion that holds for any valid tuning until Task 11 pins the counts. `npx vitest run --maxWorkers=1 tests/sick-day-wasm.test.ts tests/bridge.test.ts` passed 61, exit 0, and `npx tsc --noEmit -p web` exited 0.

## Task 10: measurements and the kept tuning

Every value the plan proposed is kept: no Step 1 or Step 3 rule failed. The commands ran from the repository root on the release build of `satisfaction_study` (`cargo build -j 2 --release -p terri-sim --example satisfaction_study`), one at a time. The outputs are in `.local-build/illness/task10-*`.

### Step 1: life satisfaction over a flu

`--mode flu --subject N` for N of 0, 1 and 2, each about 85 seconds, exit 0. Difference against the control at recovery (two days later in brackets):

| Housemate | Flu, 14 days | Flu, 7 days | Cold, 3 days | Cold, 6 days | Control mood, mean (minimum) | Ill mood, mean (minimum) |
| --- | --- | --- | --- | --- | --- | --- |
| Tim | 4.889 (4.910) | 2.398 (2.366) | 0.566 (0.532) | 1.114 (1.089) | -15.1 (-42.8) | -35.6 (-61.8) |
| Bill | 3.443 (3.424) | 1.740 (1.723) | 0.351 (0.346) | 0.706 (0.679) | 4.2 (-16.3) | -16.0 (-39.0) |
| Casey | 3.380 (3.350) | 1.768 (1.758) | 0.366 (0.362) | 0.717 (0.710) | 5.5 (-15.2) | -14.1 (-39.9) |

The mood columns are for the 14-day flu. Every 14-day flu still lowers life satisfaction by 2 to 5 points, so the flu's `satisfaction_loss_per_day` stays at 0.334. Slice 1's figures were 4.810, 3.451 and 3.468; Tim's rose by 0.08, because slice 2's effects lower his mood further.

### Step 2: sick days in the three-worker household

`--mode sick-days --seeds 2`, exit 0, in 1,117 seconds; one seed took 503 seconds in a timing run, so two seeds fit the 20-minute limit. For each seed, the [P7] household (Bill and Casey given the office job beside Tim) runs with no illness to its third Sunday at 20:00, after two weekly reviews, and is saved. Each case loads that save, starts the illness on the subject through the admin panel and runs to recovery plus a week. Both daily chances are 0, as in `--mode flu`, so no rolled illness can join a course. Each case runs at the shipped share of 0.5 and at 0, the missed-shift control; a well baseline runs the same save for 21 days with no illness. The study checks that both arms keep the worker home for the same shifts.

The subject is the worker on the highest level, Tim (`SimId` 0), and in both seeds every worker is on level 0, the bottom of the office path. No worker had a good week in the warm-up, and none had one in the well baseline. Death is on.

Per kind and length, seed 0 then seed 1. Performance is each reviewed week that held a sick day, at share 0.5 and then at 0. Poor weeks and warnings count the reviews from the start of the course to the end of the run; a warning is a review that ends with two or more poor weeks in a row. The demotion chance is the sum, over those poor weeks, of the review's chance above the bottom level, `career_demote_base * (40 - performance) / 40`; at level 0 it is 0.

| Course | Sick shifts | Sick-week performance, 0.5 / 0 | Poor weeks, 0.5 / 0 | Warnings, 0.5 / 0 | Demotion chance above the bottom, 0.5 / 0 | Lowest hunger | Lowest energy |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Well, 21 days | 0, 0 | none | 1, 2 | 1, 1 | 0.027, 0.040 | 9.7, 6.9 | 3.9, 12.8 |
| Cold, 3 days | 1, 1 | 40.2, 38.5 / 36.5, 34.9 | 1, 2 / 2, 2 | 1, 2 / 2, 2 | 0.027, 0.035 / 0.040, 0.048 | 4.9, 10.5 | 0.9, 2.9 |
| Cold, 4 days | 1, 1 | 41.7, 38.2 / 38.0, 34.6 | 1, 2 / 2, 2 | 1, 2 / 2, 2 | 0.027, 0.036 / 0.035, 0.049 | 16.2, 11.2 | 0.0, 15.4 |
| Cold, 5 days | 1, 1 | 42.4, 36.9 / 38.6, 33.1 | 1, 2 / 2, 2 | 1, 2 / 2, 2 | 0.027, 0.041 / 0.032, 0.055 | 10.7, 9.2 | 0.0, 0.0 |
| Cold, 6 days | 2, 2 | 36.8, 33.4 / 29.1, 26.0 | 2, 2 / 2, 2 | 2, 2 / 2, 2 | 0.039, 0.054 / 0.068, 0.082 | 21.6, 4.9 | 17.6, 0.0 |
| Flu, 7 days | 4, 4 | 26.8, 25.6 / 12.7, 11.8 | 2, 2 / 2, 2 | 2, 2 / 2, 2 | 0.076, 0.083 / 0.129, 0.135 | 6.5, 0.0 | 9.1, 13.3 |
| Flu, 8 days | 4, 4 | 26.9, 25.3 / 12.8, 11.9 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.077, 0.103 / 0.130, 0.153 | 12.2, 0.0 | 0.2, 10.0 |
| Flu, 9 days | 4, 4 | 26.9, 25.5 / 12.8, 11.9 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.084, 0.103 / 0.137, 0.153 | 12.8, 0.2 | 7.8, 4.5 |
| Flu, 10 days | 5, 5 | 27.1 and 31.7, 25.8 and 33.0 / 12.9 and 27.8, 11.9 and 29.1 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.106, 0.109 / 0.174, 0.175 | 0.0, 6.5 | 1.2, 8.1 |
| Flu, 11 days | 6, 6 | 27.2 and 29.8, 25.6 and 26.5 / 12.9 and 22.1, 12.0 and 19.1 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.113, 0.134 / 0.196, 0.213 | 6.9, 6.1 | 2.3, 1.9 |
| Flu, 12 days | 6, 6 | 31.5 and 24.8, 29.5 and 18.8 / 20.8 and 13.2, 18.9 and 8.3 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.116, 0.148 / 0.199, 0.227 | 11.0, 0.0 | 14.0, 0.0 |
| Flu, 13 days | 6, 6 | 31.5 and 23.1, 27.6 and 21.5 / 20.9 and 11.9, 17.3 and 10.8 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.122, 0.145 / 0.204, 0.224 | 8.7, 0.9 | 0.1, 0.3 |
| Flu, 14 days | 7, 7 | 31.7 and 18.3, 28.8 and 17.1 / 21.0 and 3.5, 18.6 and 2.9 | 3, 3 / 3, 3 | 3, 3 / 3, 3 | 0.139, 0.157 / 0.235, 0.248 | 3.9, 2.1 | 7.9, 13.7 |

**Every count includes one review from before the illness.** The course starts on Sunday at 20:00, and the review of that week, week 2, follows four hours later. In both seeds it was poor and ended with a warning: about 32.8 in seed 0 and 32.2 in seed 1, a demotion chance above the bottom of about 0.027 and 0.029. So the subject was already warned when the illness began. For the course's own effect, take one poor week, one warning and that chance from every row. The well row shows the same review and, in seed 1, one later poor week without a warning.

No run had a demotion, a dismissal, a good-week streak reset or a death. Both arms kept the worker home for the same shifts in every case, and the lowest needs match between the arms, as they should until a review changes the job.

### Step 3: the rules

1. **Deaths.** None in 50 runs with death on, so the energy entry of `need_decay` stays.
2. **Sick shifts.** An average cold kept the worker home for 1.25 shifts (rule: 0 to 2) and an average flu for 5.25 (rule: 3 to 7), so both `stay_home_severity` values stay.
3. **[P2] figures.** A demotion cannot be measured here, because every worker in the [P7] household is on the bottom level. Above the bottom, a flu's sick-only weeks scored 25.3 to 27.2 at the shipped share, a demotion chance of about 5% each, against about 10% with the share at 0. The plan's 3% assumed the sick shifts' full scores averaged 64; this household's averaged about 53. A streak reset cannot be measured either: no worker reached a good week of 65 in three weeks, ill or well, so there was no streak to reset.
4. **Warnings.** Net of the review before the illness, a cold of 3 to 5 days gave no warning at the shipped share in seed 0 against one with missed shifts, and one in both arms in seed 1. A flu of 8 days or more gave two more reviews in a row ending with a warning in both arms. Because the worker was already warned, those reviews fall in the dismissal range, so the share does not keep a worker who was already near the poor line out of it; no dismissal was drawn.

**Hunger and energy at 0: measured, traced, and left as they are.** Task 10 found the ill worker's lowest hunger or energy at 0 in some runs. The follow-up below measured how long, found the causes, and found no defect.

`--mode need-zero --seeds 2`, exit 0, in 1,121 seconds, runs the Task 10 cases at the shipped share only, since the share changes a week's score and nothing else, and counts the subject's minutes at an empty need. Its lowest hunger and energy match the Task 10 table at 0.5 in every row, and the well rows are identical in every run below.

| Runs | Runs with an empty need | Minutes at hunger 0 | Minutes at energy 0 | Longest unbroken empty stretch | Minutes in the death warning |
| --- | --- | --- | --- | --- | --- |
| Well, 21 days, 2 seeds | 0 of 2 | 0 | 0 | 0 | 0 |
| Shipped, 24 courses | 8 of 24 | 182, in 4 runs (17 to 87 each) | 298, in 5 runs (14 to 113 each) | 113 (seed 1, flu of 12 days) | 0 |
| Ill sleep at the well length, 24 courses | 5 of 24 | 246, in 4 runs | 111, in 1 run | 86 | 0 |

**No death warning can show from this.** The warning in the household roster reads `Sim::death_warning`, which returns nothing until the unbroken count of minutes with hunger or energy at 0 reaches `death_after_ticks` minus `death_warning_ticks`, 3,000 minutes (`crates/terri-sim/src/mortality.rs`, `death_warning`; `web/src/ui/household-roster.ts` calls it). A minute with both needs above 0 resets the count. The longest stretch was 113 minutes. An empty need does show as an empty bar while it lasts.

**The well household already runs close.** Its lowest hunger was 9.7 and 6.9 and its lowest energy 3.9 and 12.8 in the two seeds, from only two runs, so small changes decide which runs touch 0.

**Hunger: food chosen late, then a slow walk.** `--mode need-trace --seed 1 --kind flu --days 7` follows the longest hunger case, 87 minutes. The flu patient went to bed at 21:27 with hunger 21.3 and woke at 04:05 with hunger 15.2. The sleep did not skip a meal. Awake, they chose a shower lasting 110 minutes, washing hands, correspondence, the toilet and a second shower. They left for a snack at 10:18 with hunger 3.6. The fridge was 18 tiles away and the walk took 116 minutes at the flu's pace. Hunger reached 0 on arrival at 12:16 and stayed at 0 for 87 minutes, through the 20-minute Get snack step and the snack's preparation, until the snack was eaten. At the well pace of about 4.6 minutes a tile, the walk would take about 33 minutes less, about 1 point of hunger, and getting and preparing the snack would still empty it. So the late departure is the cause, and the slow walk lengthens the empty stretch. That the ill pace in the travel estimates makes the distant fridge score lower than the nearby bathroom is a hypothesis this record has not tested.

**Energy: a shower that runs energy out, then a slow walk to bed.** `--need energy` traces of the flu of 12 days in seed 1, the longest case at 113 minutes, and the cold of 4 days in seed 0, 75 minutes, show the same sequence. The worker went to shower with energy at 11.4 and at 14.5. Energy reached 0 in the shower, 12 and 5 minutes before it ended. They then walked to bed, 17 tiles, with energy at 0 the whole way: 101 minutes at the flu's pace and 70 at the cold's. Energy rose the minute they lay down. So most of each empty stretch is the walk to bed, which the ill pace lengthens. A shower costs energy whether or not the person is ill: about 0.20 a minute well and 0.14 ill with the flu in seed 1. Since issue 315 a shower lasts until hygiene is full, a length fixed when it starts, with no stop when energy empties. Illness makes this likelier: hygiene drains faster, so the shower is longer, and energy drains faster, so it starts lower. But the rule is not slice 2's, and changing it would change how well housemates live, so it is not proposed here.

**No single illness effect accounts for it.** With the ill sleep at a well length over all 24 courses, 5 runs still emptied a need, against 8 shipped, and the minutes at hunger 0 rose. Runs with one effect set to its well value, walking or need decay, were made only for the 8 cases that emptied a need. They are not reported as attribution, because any change reshuffles which runs reach 0. No tuning or rule change is proposed: no single value would remove it, no warning appears, and nobody died.

### Step 4: measurement 5

Unchanged from slice 1: days ill per housemate depend on the daily chances and the course lengths, and slice 2 changed neither. Only well housemates roll, so a sick day cannot change who rolls.

### Step 5: the values

| Key | Cold | Flu | Result |
| --- | --- | --- | --- |
| `need_decay` | `energy = 1.25`, `hygiene = 1.15`, `comfort = 1.2` | `energy = 1.6`, `hygiene = 1.25`, `comfort = 1.4`, `fun = 1.15` | Kept: no deaths. |
| `sleep_length` | 1.15 | 1.35 | Kept: no deaths. |
| `extra_walk_ticks` | 1 | 2 | Kept. |
| `activity_multipliers` | `exercise = 0.5`, `pool_swimming = 0.5` | `exercise = 0.15`, `pool_swimming = 0.15` | Kept. |
| `stay_home_severity` | 1.0 | 0.5 | Kept: 1.25 and 5.25 sick shifts on average. |
| `sick_day_score_share` | 0.5 | | The owner's ruling, measured against 0 above. |
| `satisfaction_loss_per_day` | 0.2 | 0.334 | Kept: the 14-day flu lowers life satisfaction by 3.380 to 4.889. |

`content/tuning.toml` now names this record in the comments of the slice 2 keys instead of calling them unmeasured. With those comments, `cargo test -j 2 -p terri-data` passed 397 and its smaller suites, exit 0, and `cargo test -j 2 -p terri-sim --lib illness` passed 62, exit 0.

## Task 11: pinned results

**Not run, by the brief.** Step 1's `cargo test -j 2 --workspace --no-fail-fast` and Step 2's tripwire rerun, which needs the same workspace run, were not run: the worker brief allows only targeted runs. The targeted runs in Tasks 8 to 10 cover `terri-core`, `terri-data`, every `terri-wasm` lib test and the `terri-sim` save, Build, admin, determinism, walking, attendance, reading, dining, sick-day and illness tests. Because almost every `terri-sim` module reads a save, the rest of its lib tests then ran with one `--skip` per module already run: 1,762 passed, 2 ignored, exit 0. `cargo clippy -j 2 -p terri-core -p terri-data -p terri-sim -p terri-wasm --all-targets -- -D warnings`, the local CI step on the four crates the branch changes, first failed, exit 101, on code from Tasks 2, 5, 7b and 8: a boolean in the illness tuning checks, a doc line, three forecast functions that gained an eighth argument, a clone of a copied value and a long test type. The boolean now names the severity check, which still refuses NaN; the three functions take the crate's usual `#[allow(clippy::too_many_arguments)]`; the rest are direct fixes. Clippy then exited 0.

**Step 3: the illness replay rolls on the second housemate.** `shipped_household_illness_replay_matches_its_golden_vector` failed before its hash, at its check that the 28-day replay also rolls an illness. The daily roll compares a hash of the world's relationship stream digest with each kind's chance, so any change in how housemates live changes every later draw, and slice 2 changes how the ill housemate lives. A scratch search, deleted afterwards, replayed the same scenario in release through the public handle and counted an onset whenever a housemate's illness reading went from empty to present. Its hash at day 28, `9070448737907960526`, matched the browser twin's failure, so it replayed the test exactly. The first rolled onset of the current scenario was a cold for the flu patient 73 days and 23 hours in, at the roll minute. A 74-day replay was rejected: the 28-day test already takes about 750 seconds in a debug build, so it would take about half an hour.

The search then replayed variants from a fresh shipped household, each stopped at its first onset or at day 28, in order of distance from the test: the same seven-day flu on the other two housemates, then each flu length from 8 to 14 days on each housemate, then the first scenario after 1 to 6 days of ordinary life. The first variant, the same seven-day flu on the second housemate, rolled a cold for the third housemate 6 days and 23 hours in, early enough for the 28-day window to hold the whole cold. The test now starts its flu on `people[1]` and keeps its onset check and its 28 days; its comment says why and how to repeat the search. Of the other 28 variants, 10 rolled nothing in 28 days and the rest first rolled between 2 and 26 days in.

The native test, failing on its old constant, gave `10481151426694565816`, which is pinned. With it, `cargo test -j 2 --release -p terri-wasm --lib shipped_household_illness_replay` passed, exit 0, in 37.7 seconds, and the same filter in a debug build passed, exit 0, in 748.5 seconds. `web/tests/illness-wasm.test.ts` holds the same constant and starts the same flu on the second housemate in entity order. It also gains its own onset check: one of the other two housemates must be ill at some minute of the replay. With the wasm rebuilt by `wasm-pack`, `npx vitest run --maxWorkers=1 tests/illness-wasm.test.ts` passed 4 tests, exit 0. With the flu moved back to the first housemate, the replay test failed at that onset check, exit 1, and the file's SHA-256 matched after the restore.

**Pinned after Task 10 settled the tuning** (plan global constraint 11), each read from a failure with a placeholder and held in both files, each naming the other ([L13]):

| Test | Value | Reason |
| --- | --- | --- |
| `ill_walking_minutes_per_tile_match_in_the_browser_build`, and its twin in `web/tests/sick-day-wasm.test.ts` | well (322, 70), cold (633, 114), flu (518, 89) as minutes moving and tiles arrived on | The Task 5 test waited for the settled `extra_walk_ticks`; ordinary life includes diagonals and stops, so these are not the straight-line paces. |
| `shipped_worker_sick_day_replay_matches_its_golden_vector` (new, Step 4), and its twin in `web/tests/sick-day-wasm.test.ts` | `5408427261476430280` | The shipped household with a 10-day flu for the shipped worker from tick 0, then 14 game days; the test first checks that at least two sick days settled. |

With the values pinned, `cargo test -j 2 --release -p terri-wasm --lib` over the two tests passed, exit 0, in 18.9 seconds; the debug run with placeholders took 359 seconds. The release wasm, rebuilt with `wasm-pack`, passed `npx vitest run --maxWorkers=1 tests/sick-day-wasm.test.ts`, 6 tests, exit 0, with the same three walking counts and the same replay hash.

## Reads for the sick-day screens

**The illness kind in the sick-day marks.** Each schema 38 row, kept home and settled, now keeps the code of the illness kind that kept the worker home, so the screens can name it after the illness ends. Schema 38 had not been released, so the rows changed in place. The world hash writes the code after each row's other fields, inside the block a world without sick days never writes, so every no-illness hash is unchanged: `cargo test -j 2 -p terri-sim --lib` over the sick-day, schema 38, floor-book, Build transaction, attendance, determinism and movement filters passed 200 tests, exit 0, on the final tree. Two replay goldens hold sick days and moved, each read from its native failure and held in both files ([L13]):

| Test | Old | New |
| --- | --- | --- |
| `shipped_worker_sick_day_replay_matches_its_golden_vector`, and its twin in `web/tests/sick-day-wasm.test.ts` | `5408427261476430280` | `10612596600839389002` |
| `shipped_household_illness_replay_matches_its_golden_vector`, and its twin in `web/tests/illness-wasm.test.ts` | `10481151426694565816` | `18127531274138109244` |

A temporary count, removed afterwards with a matching SHA-256, found 8 settled sick days in the illness replay at day 28. The other pinned hashes did not move: `world_hash_matches_its_golden_vector` and the `save::v21` pins in release (13 tests, exit 0), the `published_v15_tests` controls in release (5 tests, exit 0), and `web/tests/bridge.test.ts` with the rebuilt wasm (56 tests, exit 0).

Mutation checks, each restored with a matching SHA-256: writing 0 for the kept-home kind in the hash, and for the settled kind, each failed `the_sick_day_hash_block_sees_each_field`; recording 0 as the settled kind failed that test and `a_sick_day_keeps_its_illness_kind_after_recovery`.

**The Go to work estimate.** `attendance::go_estimate` gives the arrival tick, the pay and the points for arriving late and for staying home, by the settlement's own rules. The walk replays the movement system's arithmetic minute by minute (`systems::movement::walk_minutes`), with the pace read for each future minute, over the remaining route while the worker is on the way and over the departure route otherwise; arrival is the minute after the last step. On the schema 37 ill-worker fixture the estimate matched the real walk to the minute in all four cases: sent at the start at the flu's peak, 47 minutes; with the flu ended through the admin panel, 31; and sent 150 minutes in, 81 and 34. Every later minute of each walk read an arrival within 5% of the real one. Pay and the points for arriving late (0, 0, 19 and 11) matched the settled late shift exactly. The points for staying home read in the shift's last minute matched the settled sick day; read at the start they were 17 against a settled 16 for the flu, because the settlement reads the shift's score, whose inputs include mood, again at the end. The screen can therefore show a figure a point or more from the settled one; the mood term alone can move it by up to 10 points.

Mutation checks, each restored with a matching SHA-256: tiles times pace, which on the first walk gave 49 minutes for 47 and is inside 5% there, failed the to-the-minute check; dropping the minute after the last step failed the same check; a fresh route while on the way failed the 5% check four minutes into the first walk, reading 46 minutes left for 43; counting pay from now rather than the arrival failed the pay checks; and dropping the sick-day branch for a worker who would arrive after the end failed `go_to_work_estimate_after_the_end_is_a_sick_day`.

**Cost.** In the release wasm under Node, `go_to_work_estimate_of` took 36.2 microseconds a call over 2,000 calls, against 1,353.5 microseconds a tick, so one read a game minute adds under 3% to a minute.

## Review findings R1 to R4

The tests for R2 and R3 each failed first, by assertion, before the fix. The R4 test failed against the first R4 fix, which refused these rows; a later decision reversed that refusal, and the code at 79104bfc0 had accepted them. The R1 test was never run against the old code. Its figure for the old code comes from a separate measurement.

| Finding | Fix | Test, and its failure before the fix |
| --- | --- | --- |
| R1 | The schema 38 load indexes the outcomes once by person and start, so each sick-day row is one lookup. | `the_largest_sick_day_list_validates_quickly`: 100,000 outcomes and 100,000 sick days. It was not run before the fix. A separate measurement in a debug build found that the search of the whole list for each row took 18.9 seconds. The index takes 0.15 seconds, and the test allows 2. |
| R2 | The lateness ramp and the floor-book check use `sick_days::unsent_home`, the rule `home_sick` applies, so a worker sent to work but not yet gone is due again. | `a_worker_sent_but_not_yet_left_is_late_again` and `a_worker_home_sick_but_sent_to_work_leaves_a_floor_book`: no lateness, and the worker set off for the book. |
| R3 | The wander's survival risk times the wander at the housemate's own pace (`action::wander_ticks`). | `the_wander_risk_times_the_wander_at_the_ill_pace`: two flus that differ only in pace gave the same risk, 0.0602, where the ratio of the wanders' lengths, 1.1875, was expected. |
| R4 | The schema 38 load keeps a row, kept home or settled, whose illness kind the content does not have, with its code. The kind only names the illness on screen, so the load never fails for it and the sick day still counts. | `a_sick_day_row_with_an_unknown_illness_kind_loads_with_its_code`: against the first R4 fix, which refused these rows, the load refused the save as `InvalidValue`. The later decision reversed that refusal. |

A well housemate's wander is the tuned one, bit for bit, and no pinned value moved: `cargo test -j 2 -p terri-sim --lib` over the sick-day, schema 38, reading, Build transaction, attendance, determinism, movement, illness, shift, action and golden filters passed 697 tests, exit 0; in release, the `terri-wasm` sick-day, illness, need-mood and published version 15 tests passed 32, exit 0, with every replay golden, walking count and estimate constant unchanged, and `world_hash_matches_its_golden_vector` with the `save::v21` pins passed 13, exit 0.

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

**Step 6, targeted as the brief requires**, exit 0 each: `cargo test -j 2 -p terri-sim --lib -- save build_transaction admin determinism walk_steps attendance reading dining::table_actions sick` (837 passed, 2 ignored), `save::v38` again after the refusal kind changed (7 passed), `cargo test -j 2 -p terri-wasm --lib` filtered to the save, boundary, published, migration, job search, walk corner, golden and sick-day modules (159 passed and 3 failed, exit 101; the two boundary tests above then passed, exit 0), the release wasm build with `wasm-pack`, and `npx vitest run --maxWorkers=1` over the four web save tests (365 passed). The crate-wide `cargo test` runs were not run. The native determinism goldens held. The third failure is `shipped_household_illness_replay_matches_its_golden_vector`, which plan Task 11 Step 3 names for re-pinning because ill housemates now behave differently; it fails before its golden, at its check that the 28-day replay also rolls an illness, so Task 11 must settle that precondition as well as the hash. No other pinned value moved. The release wasm was built before the refusal kind changed from an entity reference to an invalid value; no web test reads that kind.

## Task 9: browser reads

`SimHandle.sick_day_of` returns `[]`, `[1, start_tick, end_tick]` or `[2, score, base]`, and `SimHandle.sick_day_score_share` reads the compiled share. The bridge adds `sickDayOf`, `sickDayScoreShare` and the `'sick'` Go to work state at index 7. The shell's `careerWorkView` already returns null for a state it does not name, so a kept-home worker's Go to work box is hidden until the Task 13 interface words it; no file under `web/src/ui/` changed.

**Test first.** With the four native tests added, `cargo test -j 2 -p terri-wasm --lib sick_day` failed to compile, exit 101, because the handle had neither read; the Go to work arm from Task 7a already existed. With the reads, 6 passed, exit 0. `web/tests/sick-day-wasm.test.ts` repeats the reads, the state and the shipped share through the release wasm, built with `wasm-pack` after the change, and the Task 5 walking measurement with the assertion that holds for any valid tuning until Task 11 pins the counts. `npx vitest run --maxWorkers=1 tests/sick-day-wasm.test.ts tests/bridge.test.ts` passed 61, exit 0, and `npx tsc --noEmit -p web` exited 0.

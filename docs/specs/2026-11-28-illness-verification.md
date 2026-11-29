# Illness slice 1 verification record

This record holds the measurements, mutation checks and changed pinned values for slice 1 of [the illness design](2026-11-28-illness.md), as [IL-measure] and [IL-tests] require. The implementation plan is [docs/superpowers/plans/2026-11-28-illness-slice-1.md](../superpowers/plans/2026-11-28-illness-slice-1.md).

## Contents

1. [Measurement 1: the mood total before the limit](#measurement-1-the-mood-total-before-the-limit)
1. [Task 3: the course, recovery and origin rolls](#task-3-the-course-recovery-and-origin-rolls)
1. [Task 4: mood, worry and life satisfaction](#task-4-mood-worry-and-life-satisfaction)
1. [Task 5: the common illness setting](#task-5-the-common-illness-setting)
1. [Task 6: schema 36, the hash block, Build mode and Undo](#task-6-schema-36-the-hash-block-build-mode-and-undo)
1. [Task 7: the admin edits and read](#task-7-the-admin-edits-and-read)
1. [Task 8: the browser reads and the setting](#task-8-the-browser-reads-and-the-setting)
1. [Task 9: measurements 2, 3 and 5, and the proposed tuning](#task-9-measurements-2-3-and-5-and-the-proposed-tuning)
1. [Task 10: the tripwire and the cross-target golden](#task-10-the-tripwire-and-the-cross-target-golden)
1. [Task 11: maintainer documents and the player reference](#task-11-maintainer-documents-and-the-player-reference)
1. [Task 12: local CI before merging main](#task-12-local-ci-before-merging-main)
1. [Merging main: schema 37](#merging-main-schema-37)

## Measurement 1: the mood total before the limit

Measured 2026-11-28 at commit `5158a4725` (main at `f27417d9b` plus the illness plan and the schema 35 fixtures).

Command, from the repository root, in release with two build jobs; it ran in 57 seconds:

```
cargo run --release -j 2 -p terri-sim --example satisfaction_study -- --mode mood-total
```

The study runs `Sim::new_from_shipped_lot()` for four game weeks (40,320 game minutes). Each minute it reads every housemate's mood and adds up the scores of all mood rows before the limit of 100. It counts the minutes in which that total is above 85, which is 100 minus the smallest proposed peak penalty of 15. `overall_score` in `crates/terri-sim/src/mood.rs` is exactly that sum limited to the range -100 to 100, so the unlimited sum is the right quantity.

| Housemate | Minutes observed | Minutes above 85 | Share | Highest total |
| --- | --- | --- | --- | --- |
| Bill | 40,320 | 0 | 0.0000 | 25.640 |
| Casey | 40,320 | 0 | 0.0000 | 25.036 |
| Tim | 40,320 | 0 | 0.0000 | 1.671 |

**Decision under [P6].** The rule adopts the ordering in [IL-mood] item 4 only if some well housemate's total is above 85 in at least 10 percent of the measured minutes. No housemate's total came near 85, so the rule is not met. The existing single limit stays: illness and concern rows are added to the other rows and the sum is limited once.

## Task 3: the course, recovery and origin rolls

Checked 2026-11-28 on the uncommitted Task 3 tree over commit `c59a0edfc`.

### Test runs

| Command | Result |
| --- | --- |
| `cargo test -j 2 -p terri-data` | Passed, including the three new illness tests and `a_compiled_pack_serialises_to_a_stable_golden_vector`. |
| `cargo test -j 2 -p terri-sim --lib illness::` | 12 passed. |
| `cargo test -j 2 -p terri-sim` | 2,553 passed, 1 failed: `admin_relationship_tests::making_a_feeling_neutral_while_paused_clears_its_lingering_comfort`. |
| `cargo test -j 2 -p terri-wasm` | 435 passed in the library tests, 1 failed: `social_boundary_regressions::front_talk_waits_for_healthy_recipient_bed_order`. |

Both failures are present on unchanged main. Each was run on a detached checkout of `f27417d9b` and failed the same way: the first unwraps `None` at line 91 of its test file, and the second fails `assert_eq!(source.queued_orders_of(3), 1)` with 0 against 1. The second also fails on this branch with `illness::tick` taken out of the schedule. Neither is caused by illness, and neither was changed here.

Step 10 asks for the tests that run shipped content across a roll minute and change because of an illness. At the provisional chances, no shipped-content test in `terri-sim` or `terri-wasm` changed. The list for Task 10 is empty so far. Task 10's tripwire run remains the authority.

### Pinned value changed

`crates/terri-data/tests/fixtures/inherited-runtime.pack` grew from 26,824 to 26,826 bytes. It was regenerated with `TERRI_WRITE_RUNTIME_FIXTURE=1`. The pack's tail gained an empty illness table (a roll minute of 0 and no kinds). The inherited household's content is otherwise unchanged.

### Mutation checks

Each check applied one edit, ran one test filter, restored the original bytes and compared SHA-256 hashes. All four files were restored byte for byte.

| Mutation | Test that failed | Failure |
| --- | --- | --- |
| The origin roll takes `next_u32` from the shared stream instead of the digest | `the_origin_roll_draws_nothing_from_the_shared_stream` | `left: SimRng { state: 13194505013586335713, .. }`, `right: SimRng { state: 2018458737030628016, .. }` |
| `illness::tick` moved after `mood::accrue_satisfaction` | `the_origin_roll_reads_the_stream_where_the_minute_begins` | `left: 174`, `right: 128` (the length drawn) |
| The `SimId` sort deleted | `onsets_are_logged_in_sim_id_order_after_archetype_churn` | `left: [1, 0]`, `right: [0, 1]` |
| The `forget` call deleted from `remove_person` | `a_housemate_who_dies_in_the_onset_minute_leaves_no_row` | The row was still present after the death. |

The first run of the live-draw mutation passed, which exposed a weak test. The test compared the stream after a whole tick with a control world without kinds. Later systems in the minute draw a varying number of times, depending on the values they draw. With the extra draw, the ill world ended the minute with exactly the control's generator state. That is consistent with one fewer draw later in the minute; the draws were not counted. The test now first calls `illness::tick` on its own at the roll minute and requires the stream to be unchanged across it, then keeps the whole-tick comparison. The rerun failed as shown above.

Logs: `.local-build/illness/mutations-t3/` and `.local-build/illness/mutations-t3b/` (local, ignored).

## Task 4: mood, worry and life satisfaction

Checked 2026-11-28 on the uncommitted Task 4 tree over commit `94bf1d475`.

**Ordering branch.** Measurement 1 did not meet [P6], so the code keeps the existing single limit. Illness and worry rows are added after the grief rows, and the sum of all rows is limited once. The test `an_illness_shows_below_a_capped_total` belongs only to the other branch and was not added.

**Worry wording.** At the coordinator's request, the worry row reads "Worried about {name}'s {kind}", with the kind's label in lower case, for example "Worried about Bill's cold". The tuning table has no separate word for this, so the label is lowercased.

| Command | Result |
| --- | --- |
| `cargo test -j 2 -p terri-sim --lib illness::mood` | 7 passed. Before the wiring, the same filter failed to compile. |
| `cargo test -j 2 -p terri-sim mood` | 80 passed. |
| `cargo test -j 2 -p terri-sim admin` | 107 passed, 1 failed: the `admin_relationship_tests` failure from Task 3 that also fails on main. |

### Mutation checks

| Mutation | Test that failed | Failure |
| --- | --- | --- |
| `bleed_satisfaction` moved before `mood::accrue_satisfaction` | `illness_lowers_satisfaction_at_the_ceiling` | `assertion failed: run(true, 100.0) < 100.0` |
| The hatred cutoff check deleted | `concern_rows_build_and_follow_severity` | `at the cutoff`: a housemate at the cutoff got a row. |
| `severity` dropped from the worry score | `concern_rows_build_and_follow_severity` and `illness_and_concern_name_their_causes_in_the_log` | `1440 1: -2.2 against -0.88000005` |

Every mutated file was restored byte for byte, checked by SHA-256. Logs: `.local-build/illness/mutations-t4/` (local, ignored).

## Task 5: the common illness setting

Checked 2026-11-28 on the uncommitted Task 5 tree over commit `80d114a77`.

| Command | Result |
| --- | --- |
| `cargo test -j 2 -p terri-core --lib command` | Before the variant existed, it failed to compile (`no variant named SetCommonIllness`). Afterwards, 21 passed, including `common_illness_setting_keeps_wire_code_forty_two` with golden bytes `[42, 1]` and `[42, 0]`. |
| `cargo test -j 2 -p terri-sim --lib illness::setting` | 3 passed. |
| `cargo test -j 2 -p terri-sim --lib -- go_to_work common_illness` | 47 passed, including the hash test, the older-writer test and the Build mode refusal. |

The older-writer test reads Go to work's position from the schema 24 capture, because the schema 35 snapshot does not expose that field. Schema 35 and every other writer it checks save the same bytes with and without the waiting settings.

### Mutation checks

| Mutation | Test that failed | Failure |
| --- | --- | --- |
| The class check in the origin roll deleted | `switching_common_illness_off_ends_current_illnesses_and_stops_rolls` and `switching_it_on_resumes_at_the_next_roll_minute` | `left: 3`, `right: 0`, and `left: 12`, `right: 0` (rolls while off) |
| The illness filter in `save/v24.rs` deleted | `older_writers_leave_a_queued_common_illness_setting_out` | The schema 24 capture differed with the settings waiting. |

Both files were restored byte for byte, checked by SHA-256. Logs: `.local-build/illness/mutations-t5/` (local, ignored).

## Task 6: schema 36, the hash block, Build mode and Undo

Checked 2026-11-28 on the uncommitted Task 6 tree over commit `8e39f30cf`.

| Command | Result |
| --- | --- |
| `save::v36_tests` inside the full `terri-sim` run | All 9 passed. |
| `cargo test -j 2 -p terri-core` | 172 passed, exit 0. |
| `cargo test -j 2 -p terri-sim` | 2576 passed, 1 failed, exit 101. The failure is `admin_relationship_tests::making_a_feeling_neutral_while_paused_clears_its_lingering_comfort`, which also fails on main. |
| `cargo test -j 2 -p terri-wasm` | First run: 427 passed, 10 failed, exit 101. Nine failures were byte boundary tests that read the current save as schema 35 (Step 4, below). After the fix, the nine tests' modules passed: 40 passed, exit 0. The tenth, `social_boundary_regressions::front_talk_waits_for_healthy_recipient_bed_order`, also fails on main. |
| `npm test -- --maxWorkers=1 tests/save-worker.test.ts tests/persistence-controller.test.ts tests/file-save-backend.test.ts tests/save-export-import.test.ts tests/bridge.test.ts` in `web/`, after `npm ci` and the wasm build | 410 passed in 5 files, exit 0. |

**Continuation length.** `a_save_mid_illness_continues_identically_until_after_recovery` saves a 2-day cold 1 day and 60 minutes after onset, then compares the hash every minute until 2 days after recovery. The plan saved at onset plus 3 days; a 2-day course keeps the run within the two-day continuation the other save tests use while still crossing recovery.

**Step 4: byte boundary tests.** These tests cut or decode the current save at a field boundary, so each moved by one `previous` or gained the illness fields:

1. `company_mood_boundary_tests::company_fade_round_trips_and_replays_each_remaining_minute`: the current header is 36.
1. `hobby_mood_boundary_tests::{v31_payload_loads_with_empty_hobby_mood_and_rejects_a_hobby_tail, private_v32_keeps_accumulated_hobby_mood_and_continues_in_current_saves, v32_refuses_truncated_trailing_or_invalid_hobby_rows_without_loading_the_prefix}`: the schema 31 payload is one `previous` deeper. The third test still passed before the fix, because its prefix then carried an empty hobby tail; it now builds the payload it names.
1. `job_search_tests::{the_exports_read_and_set_each_persons_search_and_current_schema_keeps_it, older_saves_give_every_living_person_the_household_setting, main_schema_seventeen_saves_move_to_current_with_their_setting}`: the current payload is `SaveSnapshotV36`.
1. `need_mood_boundary_tests::v28_preserves_the_private_editable_payload_and_admits_published_v27`: the expected tail ends with the flag, the illness rows and the waiting settings.
1. `pool_save_tests::shared_pool_save_keeps_both_slots_and_refuses_impossible_claims` and `save_v3_tests::current_rotated_geometry_and_ordered_pending_commands_survive_the_public_envelope`: one `previous` deeper.

**Step 5: what still names schema 35.** `rg -n "v35::|save_snapshot_v35|load_snapshot_v35" crates` lists, outside `crates/terri-sim/src/save/`:

1. The schema 35 projections and loader in `crates/terri-sim/src/lib.rs`.
1. `crates/terri-sim/src/admin/edits.rs`, whose post-condition runs the schema 35 checks and then the schema 36 checks.
1. The explicit schema 35 branch of `SimHandle::load_bytes` in `crates/terri-wasm/src/lib.rs`.
1. Tests that pin schema 35 on purpose: `go_to_work_tests::older_writers_leave_a_queued_common_illness_setting_out`, the schema 35 load test in `save/v36_tests.rs`, and the company mood tests in `crates/terri-wasm/src/company_mood_boundary_tests.rs`, which build schema 35 envelopes and compare the schema 35 projection through Admin Undo.

Other installs were classified rather than moved: the reading placement check builds a schema 6 candidate only to validate, and the historical loaders keep `Illnesses::default()`, as [L-current-adoption-is-not-migration] requires.

**Diagnostics.** The onset counters reset on every restore, so a count that spans a load, a purchase, Build mode or Undo starts again there. Task 9's studies must count within one run.

### Mutation checks

| Mutation | Test that failed | Failure |
| --- | --- | --- |
| `illness::hash` removed from `world_hash` | `the_illness_hash_block_sees_each_field` | The hash did not move with the flag: both sides `9952495210361219100`. |
| The Build session baseline restored with `v35::restore` | `an_illness_survives_build_cancel_confirm_purchase_and_admin_undo` | The illness was gone after Build Cancel. |
| The ordinary purchase restored with `v35::restore` | `an_illness_survives_build_cancel_confirm_purchase_and_admin_undo` | The illness was gone after the purchase. |
| The complete-stream limit check in `v18::place_by_position` deleted | `the_complete_command_stream_is_bounded` | `Ok(())` against `Err(TooManyCommands)`. |
| The waiting settings left out of the capture | `a_queued_common_illness_setting_returns_to_its_place_after_a_load` | `[]` against `[(1, false), (3, true)]`. |

Every mutated file was restored byte for byte, checked by SHA-256. Logs: `.local-build/illness/mutations-t6/` (local, ignored).

## Task 7: the admin edits and read

Checked 2026-11-28 on the uncommitted Task 7 tree over commit `c37e368a8`.

| Command | Result |
| --- | --- |
| `cargo test -j 2 -p terri-core --test admin_wire` | Before the edits existed, it failed to compile (`cannot find struct, variant or union type StartIllness`). Afterwards, the golden bytes held and only the shared fixture differed; after `TERRI_WRITE_ADMIN_WIRE_FIXTURE=1` rewrote it, 5 passed. |
| `cargo test -j 2 -p terri-sim --lib admin_illness` | Before, it failed to compile (`no variant named StartIllness`, no `reads::illness`). Afterwards, 5 passed. |
| `cargo test -j 2 -p terri-wasm --lib admin` | Before, it failed to compile (no `admin_illness`). Afterwards, 22 passed, including `admin_illness_reads_a_started_illness_and_a_well_housemate`. |
| `npm test -- --maxWorkers=1 tests/admin-codec.test.ts tests/admin-wasm.test.ts` in `web/`, after the wasm build | 61 passed, exit 0. |
| `npm run typecheck` in `web/` | Exit 0. |

**Golden bytes.** `StartIllness { sim: 300, kind: 2, length_days: 200, elapsed_minutes: 1500 }` is `[41, 1, 26, 172, 2, 2, 200, 1, 220, 11]`, and `EndIllness { sim: 300 }` is `[41, 1, 27, 172, 2]`. Three of the fields take two varint bytes.

**Refusals.** A start of a kind whose class is switched off is refused as unknown content, because the panel has no sentence for a switched-off class yet. The coordinator accepted this on 2026-11-29.

**Moodlet sources.** The admin moodlet read reports code 50 for the housemate's illness (`arg` its kind code) and 51 for worry about an ill housemate (`arg` their `SimId`). At first the web decoder read both as `other`. On 2026-11-29, at the coordinator's request, it gained its own sources, `illness` and `concern`, checked in `web/tests/admin-codec.test.ts`. The housemate panel still shows no explanation for either; describing them belongs to the screens plan.

**Formatting.** `cargo fmt --all` reformatted 17 files that this branch changed in Tasks 3 to 7, including `crates/terri-data/src/compile.rs`. No file outside the branch's changes was touched.

## Task 8: the browser reads and the setting

Checked 2026-11-28 on the uncommitted Task 8 tree over commit `37d48088f`.

| Command | Result |
| --- | --- |
| `cargo test -j 2 -p terri-wasm --lib illness` | Before the exports existed, it failed to compile (no `illness_of`, `illness_label_of`, `common_illness_enabled` or `set_common_illness_enabled`). Afterwards, 6 passed. |
| `npm test -- --maxWorkers=1 tests/illness-wasm.test.ts` in `web/`, after the wasm build | 3 passed, exit 0. |
| `npm run typecheck` in `web/` | Exit 0. |

The web stage test runs one game a week forward, then starts the flu three times in one admin session, because each start replaces the last. Running a fresh week for each case took longer than the 20 second test limit, so this test has a 60 second limit.

## Task 9: measurements 2, 3 and 5, and the proposed tuning

Measured 2026-11-28 and 2026-11-29 with `crates/terri-sim/examples/satisfaction_study.rs`, built in release with `-j 2`. Every command below is `cargo run -j 2 --release -q -p terri-sim --example satisfaction_study --` followed by the arguments shown. Output: `.local-build/illness/t9-*.csv` (local, ignored).

**Status: approved.** The coordinator approved the three proposed values on 2026-11-29, and they are in `content/tuning.toml`. Only the two daily chances and the flu's life satisfaction loss were measured. The shift multiplier, the stage shares, the concern values and the cold's life satisfaction loss remain unmeasured starting values from [P4].

| Value | Before | Proposed | From |
| --- | --- | --- | --- |
| Cold `daily_chance` | 0.005 | 0.0054 | Measurement 3 |
| Flu `daily_chance` | 0.002 | 0.0021 | Measurement 3 |
| Flu `satisfaction_loss_per_day` | 0.35 | 0.334 | Measurement 2 |

### Measurement 2: life satisfaction over a flu

`--mode flu --subject N`: the shipped household. Both arms set housemate N (in `SimId` order: 0 Tim, 1 Bill, 2 Casey) to life satisfaction 100 through the admin panel at tick 0, and the ill arm also starts the illness there. Neither arm can roll an illness: the study zeroes both daily chances. Each run takes about 2 minutes.

**The plan's condition does not hold.** The plan asks for a housemate whose mood stays above 15. No housemate in the shipped household does. Over a two-week control run, Tim's mean mood is about -15, and Bill's and Casey's are 4 to 6. The difference therefore includes the ordinary loss for mood below -15, which the illness makes more frequent. I tuned on Casey, whose mood is highest, and report all three.

The loss is linear in the daily loss. For Casey's 14-day flu, a daily loss of 0.25 gives 2.710 and 0.35 gives 3.648: 9.38 points per unit of daily loss, plus 0.37 from the low-mood loss. A daily loss of 0.334 is predicted to give 3.50.

Flagless rerun on the proposed tuning, difference against the control at recovery (two days later in brackets):

| Housemate | Flu, 14 days | Flu, 7 days | Cold, 3 days | Cold, 6 days | Control mood, mean (minimum) | Ill mood, mean (minimum) |
| --- | --- | --- | --- | --- | --- | --- |
| Tim | 4.810 (4.815) | 2.388 (2.388) | 0.559 (0.540) | 1.093 (1.073) | -14.9 (-35.0) | -35.0 (-64.9) |
| Bill | 3.451 (3.428) | 1.739 (1.706) | 0.349 (0.331) | 0.717 (0.695) | 4.6 (-18.2) | -15.7 (-48.2) |
| Casey | 3.468 (3.453) | 1.715 (1.702) | 0.362 (0.350) | 0.735 (0.715) | 5.4 (-22.4) | -14.9 (-52.4) |

The mood columns are for the 14-day flu. All three two-week flus fall inside the spec's 2 to 5. The spec sets no target for the 7-day flu or the colds, so these results are for the owner, and the cold's loss is unchanged.

### Measurement 3: first cases per game year

**Analytic part.** `--mode shift-days` (38 seconds): the [P7] household, with Bill and Casey given the office job at tick 0 beside Tim, run for one game year (28 days) with no illness. At each roll minute it applies the roll's own shift-day test.

| Housemate | Shift days | Off days |
| --- | --- | --- |
| Tim | 20 | 8 |
| Bill | 20 | 8 |
| Casey | 20 | 8 |

With the shift multiplier of 2, the year's roll weight is 3 x (8 + 20 x 2) = 144. A first case takes an expected 6.21 housemate-days out of the rolls, so one first case a year needs a combined daily chance of 1 / (144 - 6.21 x 144 / 84) = 0.0075. In the current ratio of 5 to 2, that is 0.00536 for a cold and 0.00214 for a flu. Rounded: 0.0054 and 0.0021.

**Seeded check.** `--mode first-cases --seeds 30` on the proposed tuning, seeds 0 to 29. One seed took 36 seconds, so 30 seeds fit under 20 minutes; the run took 1035 seconds. Different seeds give different onset minutes, so the seeds vary for real.

| Household | Mean first cases per year | Standard error | Within two standard errors of 1 | Days ill per housemate per year |
| --- | --- | --- | --- | --- |
| [P7], three workers | 1.133 | 0.190 | Yes | 1.95 |
| Shipped, `--household shipped` (1227 seconds) | 1.333 | 0.188 | Yes | 2.20 |

The shipped household also reaches three workers, because the job search hires Bill and Casey by the middle of the first week.

### Measurement 5: days ill per housemate

From the same seeded runs: 1.95 days per housemate per game year in the three-worker household, and 2.20 in the shipped household.

### Step 6

| Command | Result |
| --- | --- |
| `cargo test -j 2 -p terri-data` | 450 passed across its test groups, exit 0. |
| `cargo test -j 2 -p terri-sim --lib illness` | 38 passed, exit 0. |

## Task 10: the tripwire and the cross-target golden

Checked 2026-11-29 over commit `9b5fd7a4e`, on the proposed tuning.

**Tripwire.** With an uncommitted panic at the top of `illness::start`, `TERRI_ILLNESS_TRIPWIRE=1 cargo test -j 2 --workspace --no-fail-fast` exited 101 (log: `.local-build/illness/tripwire.log`, local, ignored). 37 tests failed:

1. 29 start an illness on purpose: the `illness::` tests, `admin_illness_tests`, `save::v36_tests`, `build_transaction::cases::an_illness_survives_build_cancel_confirm_purchase_and_admin_undo`, `illness_boundary_tests` and `admin_boundary_tests::admin_illness_reads_a_started_illness_and_a_well_housemate`.
1. 2 fail on main without the tripwire: `admin_relationship_tests::making_a_feeling_neutral_while_paused_clears_its_lingering_comfort` and `social_boundary_regressions::front_talk_waits_for_healthy_recipient_bed_order`.
1. 6 guard unrelated mechanisms and passed a roll minute on shipped content. Each now runs without illness kinds.

The panic was removed afterwards. The file's SHA-256 then matched the value saved before the edit, and `git diff crates/terri-sim/src/illness.rs` was empty.

| Test | Change | Why |
| --- | --- | --- |
| `admin_career_tests::a_career_edited_world_saved_and_reloaded_continues_identically` | Its fixture's pack gets `IllnessTable::HISTORICAL`. | An illness rolled in its two-day continuation. |
| `bills::tests::a_trip_on_a_months_first_tick_is_billed_to_the_new_month` | Clones `terri_data::shipped_without_illness()` instead of the shipped pack. | An illness rolled in its week. |
| `save::v22::tests::loading_schemas_fourteen_to_twenty_one_starts_an_empty_prorated_month` | Loads into a household on `shipped_without_illness()`. | An illness rolled before the month's bill. |
| `career_inputs_v23_tests::the_first_full_week_after_a_mid_week_load_writes_a_row` | The handle's content loses its illness kinds before the load. | An illness rolled in the two weeks it runs. |
| `topic_memory_boundary_tests::main_schema_thirty_saves_load_with_nothing_remembered_and_save_current` | The same, for both handles. | An illness rolled in the day after the load. |
| `topic_memory_boundary_tests::memories_cross_the_boundary_through_a_save` | The same, for both handles. | An illness rolled in the two days before the save. |

`terri-wasm` cannot name `terri-data`, so its three tests use `without_illness` in `crates/terri-wasm/src/illness_boundary_tests.rs`, which clones the handle's pack and clears its illness kinds. With the kinds empty, no roll runs and the illness hash block writes nothing, as with `shipped_without_illness()`. All six passed without the tripwire, and passed again with it set (sim and wasm runs both exit 0). None of them pins a hash or a recorded value, so no pinned value changed. The planning scan's other candidates did not trip.

**Web check.** A command guard on this machine refuses an unscoped `npm test` run from this session, and its digest wrapper runs Jest only. The whole web suite therefore runs in Task 12 through `scripts/check-local-ci.py`. Here, `npm test -- --maxWorkers=1 tests/illness-wasm.test.ts` passed 4 tests, exit 0, after the wasm build.

**Cross-target golden.** `shipped_household_illness_replay_matches_its_golden_vector`: `SimHandle::from_lot()` (the shipped seed), a 7-day flu for the first housemate through `admin_apply` at tick 0, then 28 game days. The origin roll started 1 more illness on this seed. The golden is `15056259602446062863`, read from the failure output with a placeholder. `web/tests/illness-wasm.test.ts` runs the same scenario through the release wasm, and each file names the other. The release wasm produced the same hash, and with the constant pinned, `cargo test --release -j 2 -p terri-wasm --lib -- shipped_household_illness_replay_matches_its_golden_vector` passed, exit 0, in 34.5 seconds.

**Cost.** In a debug build the native golden test takes about 11.6 minutes (695 seconds), longer than any other `terri-wasm` test. The web test takes about 50 seconds.

## Task 11: maintainer documents and the player reference

Checked 2026-11-29 over commit `b2949074d`.

`docs/player-visible-strings.md` lists the five new strings for the owner's review, with the worry row in its current wording. `docs/glossary.md` gains an Illness section, and `docs/GAME-SYSTEMS.md` describes slice 1 under [P-health]. The player glossary, the mood article, the changelog note and the screenshots are left to the screens plan ([P17]).

| Command | Result |
| --- | --- |
| `node scripts/check-player-reference.mjs --verify-export` | Exit 1: 77 changed or unreviewed sources, all from this branch. |
| `node scripts/check-player-reference.mjs --refresh` | Exit 0. Only `docs/player/reviewed-sources.json` changed; the generated reference and `docs/player/effects.json` did not, so no article prose is required. Guide impact: illness rows reach the existing mood display and Log, and their guide text comes with the screens plan in the same pull request ([P17]). |
| `py -3 -B scripts/check-local-ci.py run --group docs --group site --report .local-build/local-ci/docs.json` | Exit 0; all five commands returned 0. |

## Task 12: local CI before merging main

Checked 2026-11-29 on base `f27417d9b`, before main was merged in. `scripts/check-local-ci.py` stops at the first failing command, so it ran in three parts, and no single report covers every group. Reports and logs are under `.local-build/local-ci/` (local, ignored).

| Run | Commit | Result |
| --- | --- | --- |
| `report.json`: docs, scripts, art, Rust | `739930a69` | Docs, scripts, 13 art checks, toolchain, fmt and Clippy exit 0. The native workspace test exits 101, from a failure that predates this branch. |
| `cargo test -j 2 --workspace --no-fail-fast` (`t12-workspace.log`) | `739930a69` | 3649 passed and 2 failed, both failing on the base. |
| The purity check | `739930a69` | Exit 0. |
| `report-rest.json`: site and web | `c42664fc9` | Site 4 of 4 pass. The web build, wasm, export check and typecheck exit 0. Web tests: 5920 passed and 1 failed, also failing on the base (`report-rest.logs/07.log`). |
| The web build (`t12-build-web.log`) | `c42664fc9` | Exit 0. |
| `report-desktop.json`: desktop | `c42664fc9` | Exit 0. |

The three failures also fail on base `f27417d9b` without this branch's changes:

1. `admin_relationship_tests::making_a_feeling_neutral_while_paused_clears_its_lingering_comfort`.
1. `social_boundary_regressions::front_talk_waits_for_healthy_recipient_bed_order`.
1. In `web/tests/preparation-error-diagnostics.test.ts`, the test that expects a worker AbortError to read "Compiler aborted its calculation".

Clippy's `type_complexity` warning on the tuning test in `crates/terri-data/src/compile.rs` was fixed with a type alias in `739930a69`, and the player reference fingerprints were refreshed in `c42664fc9`.

## Merging main: schema 37

Merged origin/main at `bf4e48dba` on 2026-11-29, in merge commit `a5ee125b6`. Main's PR 377 took schema 36 for walk steps, and no other remote branch or worktree held 37, so illness moved to schema 37 over main's 36.

**Save layers.** The illness layer became `SaveSnapshotV37` (`crates/terri-core/src/save_v37.rs`, `crates/terri-sim/src/save/v37.rs`), wrapping main's V36. The current save, Build's baseline, the admin baseline and every current-save test moved to 37, and each projection to an older schema gained one layer. Many lines both sides had changed identically merged as a single change, so every file both sides touched was checked for chains one layer short, including four that only serialize bytes and so would not fail to compile. A schema 36 save loads with common illnesses on and nobody ill, checked by `an_older_load_clears_illness_and_turns_the_setting_on` and by the web import test for versions 36 and 35.

**Build drafts.** Main's draft left walk steps out, because they are presentation only and differ between the live world and a replayed candidate; this branch's draft carried illness. Both build paths now compare through `same_apart_from_walk_steps` in `crates/terri-sim/src/build_transaction.rs`, which names every V37 field and leaves only the walk steps out.

**Pinned values changed.** `crates/terri-data/tests/fixtures/inherited-runtime.pack` was regenerated with `TERRI_WRITE_RUNTIME_FIXTURE=1`, and `docs/player/reviewed-sources.json` was refreshed; the generated player reference did not change. The illness golden moved from `15056259602446062863` to `3325737841328781816`, because main changed the shipped content and the study chair seating, which moves the household's schedule. Main itself lengthened a topic memory test by a day for the same reason. With the new constant, `cargo test --release -j 2 -p terri-wasm --lib -- shipped_household_illness_replay_matches_its_golden_vector` passed, exit 0, and `npx vitest run --maxWorkers=1 tests/illness-wasm.test.ts` passed 4 tests, exit 0.

**Tripwire.** With the panic at the top of `illness::start` again, `TERRI_ILLNESS_TRIPWIRE=1 cargo test -j 2 --workspace --no-fail-fast` exited 101 with 3627 passed and 39 failed (`.local-build/merge-tripwire.log`, local, ignored). 31 start an illness on purpose. 8 guard other mechanisms and now reach an illness on shipped content, because main's schedule moved the first roll that starts one. Without the tripwire, four of them failed on main's pinned hashes: `activity_log_tests::activity_log_never_changes_the_world`, `activity_log_tests::the_two_day_fold_without_the_work_knobs_is_unchanged`, `careers::job_search_tests::the_shipped_household_hash_and_draws_through_thursday` and `careers::job_search_tests::without_the_work_lateness_knobs_the_shipped_thursday_is_unchanged`. The other four passed: `admin_relationship_tests::an_edited_world_saved_and_reloaded_continues_identically_for_two_days`, `shifts::shift_tests::a_new_job_after_a_night_shift_starts_the_day_after_it_ends`, `systems::career::tests::the_shipped_worker_leaves_on_day_one_and_stays_home_on_day_six` and `topic_memory::tests::the_same_seed_remembers_the_same_things`. In `be58aa034` all eight run on `shipped_without_illness()` through `crate::test_content::without_illness`. With the tripwire set, all eight passed, exit 0, and main's pinned values held unchanged. The panic was removed and `crates/terri-sim/src/illness.rs` matched its saved SHA-256 each time.

**Version scan.** No code outside the save layers names schema 36 as current, and the only explicit 36 left in the web tests is the import case. The scan missed one literal: `schema_35_saves_load_with_common_illness_on_and_no_illness` in `crates/terri-wasm/src/illness_save_tests.rs` still expected a resave at 36. The tripwire run hid it, because that test starts an illness on purpose, and the first local CI run after the merge caught it. It now compares against `SAVE_SCHEMA_VERSION`.

**Measurement 3 on the merged tree.** `--mode first-cases --seeds 30`, seeds 0 to 29, with the approved tuning:

| Household | Mean first cases per year | Standard error | Within two standard errors of 1 | Days ill per housemate per year |
| --- | --- | --- | --- | --- |
| [P7], three workers (1006 seconds) | 1.000 | 0.152 | Yes | 1.67 |
| Shipped, `--household shipped` (992 seconds) | 1.000 | 0.214 | Yes | 1.64 |

Both stay inside the range of about 0.75 to 1.5 cases a year, so the approved tuning stands. Output: `.local-build/illness/merge-first-cases-*.txt` (local, ignored).

**Earlier failures.** In a scratch worktree of origin/main at `bf4e48dba`, since removed, all three tests that failed on base `f27417d9b` passed: `admin_relationship_tests::making_a_feeling_neutral_while_paused_clears_its_lingering_comfort` (exit 0), `social_boundary_regressions::front_talk_waits_for_healthy_recipient_bed_order` (exit 0), and `web/tests/preparation-error-diagnostics.test.ts`, 38 passed, exit 0. Both Rust tests also passed on the merged tree in the tripwire run.

# Illness slice 1 implementation plan: colds and flu run their course

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task by task in one session. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A housemate can come down with a cold or flu by a daily hashed roll, the illness builds, peaks, eases and ends on a course of whole game days, it lowers the ill housemate's mood and life satisfaction and worries the people who like them, and the state survives saving, loading, Build mode and Admin Undo.

**Architecture:** One new simulation module, `crates/terri-sim/src/illness.rs` with submodules, owns a world resource keyed by the permanent housemate id. Severity is a pure function of the stored start, length and the current minute, so nothing accumulates. Rolls are hashes of the saved random stream and draw nothing from it. A new save version 36 wraps version 35 and adds the setting, the illness rows and the waiting setting commands.

**Tech Stack:** Rust (bevy_ecs, postcard, serde), the `terri-data` content compiler, `terri-wasm` with wasm-bindgen, TypeScript and Vitest for the bridge and the admin codec.

**Spec:** [docs/specs/2026-11-28-illness.md](../../specs/2026-11-28-illness.md). Read all of it, including the owner's rulings at its top, before starting any task.

## Contents

1. [Global constraints](#global-constraints)
2. [Review focus](#review-focus)
3. [Pending decisions](#pending-decisions)
4. [Facts established while planning](#facts-established-while-planning)
5. [File map](#file-map)
6. [Tasks](#tasks)
7. [What the screens plan receives](#what-the-screens-plan-receives)

## Global constraints

1. **Worktree.** Work only in `D:\VIBES\.worktrees\terrilives\game-systems-planning-16f756` on branch `twcl/issue-380-investigation-c6b017`. Read other worktrees and `D:\VIBES\terrilives` only; never write there.
2. **Resources.** Run commands one at a time. Run one cargo command at a time with `CARGO_BUILD_JOBS=2` or `-j 2`. Run web tests with `--maxWorkers=1`. Launch child processes with hidden windows. Start no dev server and open no browser in this plan. Never stop another session's process.
3. **Fresh wasm before any web test.** In `web/`, run `npm ci`, then from the repository root `wasm-pack build crates/terri-wasm --target web --out-dir ../../web/src/wasm`. Repeat the wasm build after every Rust change a web test reads.
4. **Determinism.** No illness roll draws from the shared `SimRng` stream. Every roll hashes a purpose label, the kind code, the stream digest from `SimRng::hash_into`, the tick and the housemate's `SimId`, as `relationship_dynamics::hated_communal_gain` does. Visit housemates in ascending `SimId` order.
5. **Tuning.** Every number lives under `[illness]` in `content/tuning.toml`. The compiled table is a new `ContentPack` field appended after `hobby_mood`, with `IllnessTable::HISTORICAL` (no kinds) for every older published pack and for hand-made test content.
6. **Save version 36.** Recheck the version evidence in Task 1 and again before any push ([P11]).
7. **Frozen layouts.** Never extend a shipped save record or the v18 `SavedQueuedSetting` enum. New data goes only in the v36 section ([L-freeze-nested-save-layouts]).
8. **Waiting commands.** The setting command rides a v36 side list with whole-queue positions. Every older writer leaves it out of its records and its position counts ([L-check-combined-command-streams], [L-queued-commands-must-survive-save]).
9. **World hash.** The new block writes nothing while the setting is at its default (on) and no illness exists.
10. **Mutation checks.** Every test about determinism, ordering, saving or a guard gets the four-step delete-the-mechanism check from `docs/testing-protocol.md` section 1. Record the failure output and the byte-identical restore in the verification record.
11. **Golden values wait for tuning.** No golden value that depends on a tuning number is recorded before Task 9 sets the final values. Tests before Task 9 use hand-made content or assert values that hold for any valid tuning.
12. **Pinned results.** A test that guards an unrelated mechanism and gains an illness switches to `terri_data::shipped_without_illness()` and keeps its recorded value. No recorded value changes without a written reason in the commit and the verification record.
13. **Writing.** All prose, comments and strings follow `.agents/skills/natural-causes-writing-style/SKILL.md` and the shared writing standard: American English, the Oxford comma, and no em dash or en dash. New player-visible strings go into `docs/player-visible-strings.md` marked for the owner's review ([L58]).
14. **Local checks.** The full catalog is `py -3 -B scripts/check-local-ci.py run --report .local-build/local-ci/report.json`. Subsets repeat `--group` with `docs`, `scripts`, `art`, `rust`, `site`, `web` or `desktop`.
15. **Commits.** Commit after each task with the identity `Tim Woodruff <myemailaddressisveryclever@gmail.com>`, with no attribution trailer. Do not push until [P1] is answered.

## Review focus

1. **An illness that ends while the game is saved.** A save taken in the minute an illness reaches its last minute must load, and the loaded game must end the illness on the same tick as the uninterrupted one. Task 6 pins this with a save at elapsed `length - 1` minutes.
2. **The setting toggled twice before one drain.** "Off, then on" in one queue must end every common illness and then resume rolls, in queue order, natively (Task 5) and after a save that holds both commands (Task 6).
3. **A housemate who dies on the minute they fall ill.** The row must leave with the person through `mortality::remove_person`, and the next save must not refer to them. Task 3 pins this with a deprivation death in the onset minute.
4. **A content update that removes a kind or narrows a range.** A save naming a removed kind drops that row and loads; a row whose length is outside the kind's new range still loads and runs its stored length. Task 6 pins both.
5. **Admin Undo across a recovery.** Undoing an admin edit made after an illness ended must not resurrect the illness, and undoing the start edit must remove it with the baseline hash. Task 7 pins both.

## Pending decisions

Each item is a named parameter or an open question for the owner. Tasks use the recommended value only where marked.

1. **[P1] Merge sequencing (blocking for push).** With the setting on by default, merging this work before the Options checkbox and the Log words would give players illnesses they cannot switch off and Log lines that read "did something". Recommendation: keep this branch unmerged until the screens plan lands in the same pull request; a draft pull request may open earlier only if the owner approves the push.
2. **[P2] Daily roll minute.** Recommendation: minute 1380 (23:00). Day shifts have settled by then, the onset happens overnight so a housemate wakes ill, and no test shorter than 23 game hours from a new game can roll.
3. **[P3] "Worked a shift that day".** Recommendation: the housemate has a settled shift outcome (`Attendance.outcomes`) with `worked_minutes > 0` whose scheduled `end_tick` lies in `[roll_tick - day_ticks, roll_tick)`. Every shift then counts on exactly one day, including night shifts and shifts cut short, wherever the roll sits in the minute, because `attendance::account_and_settle` settles each shift at its scheduled end early in the minute.
4. **[P4] Starting tuning values.** The spec fixes only the course ranges and the peak mood penalties. Provisional values until Task 9 measures: cold daily chance 0.005 and flu 0.002, shift multiplier 2.0 for both, cold rise share 0.3 and fall share 0.4, flu rise 0.25 and fall 0.4, concern strength 3 for a cold and 6 for flu, concern build 1 day for a cold and 2 for flu, life satisfaction loss 0.2 per peak day for a cold and 0.35 for flu.
5. **[P5] "How close they are" for concern.** Grief uses `max(feeling, 0)`, which gives a neutral housemate zero. Recommendation: `(feeling - grief_hated_affinity) / (1 - grief_hated_affinity)`, so every housemate above the hatred cutoff gets a nonzero row that grows with closeness, which matches the spec's "gets one row".
6. **[P6] "Commonly" in measurement 1.** Recommendation: adopt the ordering in [IL-mood] item 4 if any well housemate's total before the limit exceeds 85 in at least 10 percent of the measured minutes over four game weeks.
7. **[P7] Three-worker household for measurement 3.** `content/household.toml` gives only Tim a career. Recommendation: the study assigns Bill and Casey the office job at tick 0 with `SimCommand::AssignCareer`, inside the study only.
8. **[P8] Admin start on an ill housemate or with the setting off.** Recommendation: a start replaces a current illness, and a start of a common kind is refused while the common setting is off, which keeps the rule that no illness of a switched-off class exists.
9. **[P9] Log filter and end reasons.** Recommendation: illness lines use the `SOCIAL` trigger as death lines do, and the end record carries a reason code (recovered, setting switched off, admin) so the Log words can be decided with the mockups.
10. **[P10] "Days so far".** Recommendation: the read returns whole days elapsed since onset (0 on the first day). The mockup decides whether the screen shows "Day 1" or "0 days".
11. **[P11] Version number coordination.** Pull request 377 writes its own 34 on an older base and will need a number above 35. Recommendation: this slice takes 36, the session that owns pull request 377 is told directly, and whichever merges second renumbers.
12. **[P12] Mood row wording.** Recommendation: each kind authors a `mood_label` ("Has a cold", "Has the flu") beside its `label` ("Cold", "Flu"), listed for the owner's review.
13. **[P13] Outbreak and caught-from storage.** [IL-model] item 3 lists caught-from and outbreak as stored facts. Recommendation: v36 stores only kind, start and length, because every slice 1 case is a first case whose outbreak is itself at its start; slice 3 adds a separate list for caught cases keyed by `SimId`. The alternative is to store both fields now, with the first case written as itself.
14. **[P14] "Build mode command lists".** No Build-specific list exists ([Facts](#facts-established-while-planning) item 3). Recommendation: satisfy the spec with the compiler's exhaustive matches plus a refusal test in Task 5, and correct the spec's wording.
15. **[P15] The ordinary purchase install path.** [IL-tests] item 15 names Build Cancel, Build Confirm and Admin Undo. Recommendation: also test a purchase outside Build mode, which installs through `build_transaction/ordinary.rs`, as Task 6 plans.
16. **[P16] Web pieces before the mockups.** The save header, the admin codec and the bridge wrappers have no visible interface, and the save header and the codec must change with the Rust code or web tests fail. Recommendation: they ship in this slice; the Options checkbox, roster, details and Log words wait for approved mockups.
17. **[P17] Player guide prose.** The guide must describe illness, but its words depend on strings still awaiting the owner. Recommendation: this slice refreshes only the reference fingerprints the tuning change requires, and the mood article and guide prose move to the screens plan with the approved strings.
18. **[P18] Admin panel illness controls.** Recommendation: they follow the mockup rule like any other screen, so this slice supplies only the admin edits, the read and the codec.

## Facts established while planning

1. **Save version evidence, 2026-11-28.** `SAVE_SCHEMA_VERSION` was read from all twelve terrilives checkouts under `D:\VIBES\.worktrees` and from `D:\VIBES\terrilives`: the highest is 35. No checkout has a `save_v36` file or a web header above 35. Of the ten remote branches after `git fetch --prune`, the highest writer is 35 (`origin/main` at `f27417d9b`, this branch and `origin/twcx/chore-scheduling`); `origin/twcu/walker-corner-facing-0f72` (pull request 377) writes 34. Open pull requests are 376, 377, 379 and 382; pull request 382 changes no save layout. Main already refuses 34 as a reserved number. Check again with `git fetch --prune origin` and the same grep before Task 6 and before any push.
2. **Pull request 382** adds `SimRng::stream_selector`, a selector that ignores the stream state. This plan instead hashes the stream state with `SimRng::hash_into`, as `relationship_dynamics` does, so a roll changes when the saved stream changes.
3. **Build mode command lists.** No Build-specific list names the setting commands. `build_transaction::commands::drain_reserving` refuses every command that is not construction with `BuildCommitError::CommandNotAllowed`, which already covers the new command.
4. **A fourth install path.** A purchase outside Build mode installs a prepared world through `build_transaction/ordinary.rs` (`prepare` and `ordinary_runtime::install`).
5. **No v35 byte fixture exists.** Task 1 captures one from the unchanged tree before any writer moves.
6. **The admin codec test** in `web/tests/admin-codec.test.ts` requires a TypeScript encoder case for every admin edit, so the new admin edits need web codec work in this slice.
7. **Identifiers carry `SimId`.** `MoodSource::Feeling { sim }`, admin moodlet kind 31's argument and a mood cause's `other` all carry the permanent `SimId`, so the new concern source, kind 51 and cause 24 do too.

## File map

| Path | Responsibility |
| --- | --- |
| `content/tuning.toml` | `[illness]`: roll minute and the cold and flu kinds |
| `crates/terri-data/src/schema.rs` | `IllnessTuningDef`, `IllnessKindDef` as authored |
| `crates/terri-data/src/pack.rs` | `IllnessTable`, `IllnessKind`, `IllnessClass`, `HISTORICAL`, `ContentPack::illness` |
| `crates/terri-data/src/compile.rs`, `error.rs` | Validation and `ContentError::InvalidIllnessTuning` |
| `crates/terri-data/src/published_pack_wire.rs`, `build_pre_books.rs` | Historical empty table for older packs |
| `crates/terri-data/src/lib.rs` | `shipped_without_illness()` |
| `crates/terri-sim/src/illness.rs` | Resource, severity, stage, recovery, onset, setting, cleanup, hash, views |
| `crates/terri-sim/src/illness/roll.rs` | Hashed origin and length draws |
| `crates/terri-sim/src/illness/mood.rs` | Illness row, concern rows, satisfaction loss |
| `crates/terri-sim/src/illness/tests.rs` and siblings | Unit and replay tests |
| `crates/terri-core/src/save_v36.rs` | `SaveSnapshotV36`, `SavedIllness` |
| `crates/terri-sim/src/save/v36.rs` | Capture, validation, restore, side list |
| `crates/terri-core/src/command.rs` | `SimCommand::SetCommonIllness` |
| `crates/terri-core/src/admin.rs` | `AdminEdit::StartIllness`, `AdminEdit::EndIllness` |
| `crates/terri-sim/src/admin/illness.rs` | Admin apply, checks and read |
| `crates/terri-wasm/src/lib.rs`, `admin_exports.rs`, `illness_boundary_tests.rs` | Exports and boundary tests |
| `web/src/bridge.ts`, `web/src/admin/codec.ts`, `web/src/storage/save-header.ts` | Bridge wrappers, admin codec, version 36 |
| `crates/terri-sim/examples/satisfaction_study.rs` | Measurements 1 to 3 |
| `docs/specs/2026-11-28-illness-verification.md` | Dated verification record |

## Tasks

### Task 1: Capture version 35 fixtures from the unchanged tree

**Tier:** second tier (save evidence).

**Files:**
- Create: `crates/terri-wasm/tests/fixtures/illness-v35/README.md`, `new-game-two-days-evening.sav`, `worker-mid-week.sav`

**Interfaces:**
- Produces: two genuine schema-35 saves that Task 6 loads.

- [ ] **Step 1:** Recheck the version evidence with `git fetch --prune origin` and the grep in [Facts established while planning](#facts-established-while-planning) item 1. If anything writes above 35, stop and report.
- [ ] **Step 2:** On the unchanged tree at `875aed4b6`, write an uncommitted scratch example `crates/terri-wasm/examples/illness_v35_fixture.rs`, as the topic-memory v30 fixtures were made. It runs `SimHandle::from_lot()` for 3,960 ticks (Wednesday 18:00) and for 5,820 ticks (Friday 01:00, after Tim's shift has settled), asserts the header schema is 35, and writes `save_bytes()`. Run it in release with `-j 2`.
- [ ] **Step 3:** Copy the two files into the fixture folder and write the README in the form of `crates/terri-wasm/tests/fixtures/topic-memory-v30/README.md`: producer commit, tick, weekday and time, byte size and SHA-256 of each file, and the statement that the producer was an uncommitted scratch example.
- [ ] **Step 4:** Delete the scratch example. Confirm `git status --short` lists only the new fixture folder.
- [ ] **Step 5:** Commit: `Add schema 35 saves from before illness`.

### Task 2: Measure the mood total before the limit

**Tier:** third tier (bounded study, no game code).

**Files:**
- Modify: `crates/terri-sim/examples/satisfaction_study.rs`
- Create: `docs/specs/2026-11-28-illness-verification.md`

**Interfaces:**
- Consumes: `Sim::mood_of(index) -> Option<MoodSnapshot>`; the total before the limit is the sum of `moodlets[i].score`.
- Produces: the share of minutes per housemate whose total exceeds `100 - 15`, which settles [P6] and the ordering branch in Task 4.

- [ ] **Step 1:** Add a `--mode mood-total` argument that runs `Sim::new_from_shipped_lot()` for four game weeks (40,320 ticks) and prints per housemate: minutes observed, minutes with the unlimited total above 85, the share, and the maximum. Keep the existing default output unchanged.
- [ ] **Step 2:** Run `cargo run --release -j 2 -p terri-sim --example satisfaction_study -- --mode mood-total` with a 30-minute limit. Save the output under `.local-build/illness/`.
- [ ] **Step 3:** Write the verification record's first section: date, commit, command, the per-housemate table, and the decision under [P6]. If [P6] is unanswered, record the numbers and leave the decision line pending.
- [ ] **Step 4:** Commit: `Measure mood before its limit for illness tuning`.

### Task 3: Tuning table, illness state, course and recovery

**Tier:** second tier (content pack shared across crates; world state).

**Files:**
- Modify: `content/tuning.toml`, `crates/terri-data/src/{schema.rs,pack.rs,compile.rs,error.rs,published_pack_wire.rs,lib.rs}`, `crates/terri-data/build_pre_books.rs`, `crates/terri-data/tests/inherited_runtime.rs`, `crates/terri-data/tests/fixtures/inherited-runtime.pack`, `crates/terri-sim/src/test_content.rs`, `crates/terri-sim/src/lib.rs`, `crates/terri-sim/src/mortality.rs`, `crates/terri-sim/src/activity_log.rs`, `crates/terri-sim/src/relationship_dynamics.rs`
- Create: `crates/terri-sim/src/illness.rs`, `crates/terri-sim/src/illness/roll.rs`, `crates/terri-sim/src/illness/tests.rs`

**Interfaces:**
- Produces (terri-data):
  - `pub struct IllnessTuningDef { pub roll_minute: u32, pub kinds: Vec<IllnessKindDef> }` and `pub struct IllnessKindDef { code: u16, label: String, mood_label: String, class: String, min_days: u16, max_days: u16, rise_share: f32, fall_share: f32, daily_chance: f32, shift_multiplier: f32, mood_penalty: f32, concern_strength: f32, concern_build_days: u16, satisfaction_loss_per_day: f32 }`, both `deny_unknown_fields`; `TuningFile::illness`.
  - `pub struct IllnessTable { pub roll_minute: u32, pub kinds: Vec<IllnessKind> }` with `pub const HISTORICAL: Self = Self { roll_minute: 0, kinds: Vec::new() }` and `fn kind(&self, code: u16) -> Option<&IllnessKind>`.
  - `pub struct IllnessKind` with the def's fields, `class: IllnessClass`, and `rise_permille: u16`, `fall_permille: u16` in place of the shares. `pub enum IllnessClass { Common }`. `pub const MAX_ILLNESS_DAYS: u16 = 255`.
  - `ContentPack::illness: IllnessTable`, appended after `hobby_mood`.
  - `pub fn shipped_without_illness() -> &'static ContentPack`, the shipped pack with `IllnessTable::HISTORICAL`, built once in a `OnceLock`.
- Produces (terri-sim):
  - `#[derive(Resource, Clone, Default, PartialEq)] pub(crate) struct Illnesses { pub(crate) common_off: bool, rows: BTreeMap<SimId, Illness> }` with `forget(&mut self, SimId)`, `get(SimId)`, `rows()`.
  - `#[derive(Clone, Copy, PartialEq, Eq)] pub struct Illness { pub kind: u16, pub start: u64, pub length_days: u16 }`.
  - `pub(crate) fn severity(kind: &IllnessKind, illness: &Illness, now: u64, day_ticks: u32) -> f32` and `pub(crate) fn stage(...) -> IllnessStage` with `pub enum IllnessStage { Worsening = 0, Peak = 1, Easing = 2 }`.
  - `pub(crate) fn tick(world: &mut World)`: recovery, then the origin roll.
  - `pub(crate) fn start(world: &mut World, sim: SimId, kind: u16, start: u64, length_days: u16)` and `pub(crate) fn end(world: &mut World, sim: SimId, reason: EndReason)` with `pub(crate) enum EndReason { Recovered = 0, SettingOff = 1, Admin = 2 }`.
  - `#[derive(Resource, Default)] pub struct IllnessDiagnostics { pub origin_rolls: u64, pub onsets: u64 }`, never saved or hashed; `Sim::illness_diagnostics() -> IllnessDiagnostics`.
  - `Sim::illness_of(index: u32) -> Option<IllnessView>` with `pub struct IllnessView { pub kind: u16, pub label: String, pub days_so_far: u64, pub stage: IllnessStage, pub severity: f32, pub start: u64, pub length_days: u16 }`. The label is copied from the current pack.
  - `roll::origin_draw(stream: u64, kind: u16, tick: u64, sim: SimId) -> f32` and `roll::length_days(stream: u64, kind: &IllnessKind, tick: u64, sim: SimId) -> u16`, with purpose labels `b"illness-origin-v1"` and `b"illness-length-v1"`. `relationship_dynamics::stream_digest` becomes `pub(crate)` and supplies `stream`.
  - `LogKind::IllnessBegan = 14` (actor, `label` = the kind's label index, `v0` = kind code) and `LogKind::IllnessEnded = 15` (the same, plus `v1` = `EndReason`), trigger per [P9]. Kind labels are appended at the end of `Labels::build` so existing label indices do not move.

**Severity rule.** With `T = length_days * day_ticks`, `R = T * rise_permille / 1000`, `F = T * fall_permille / 1000` (integer division) and `e = now - start`: severity is `e / R` for `e < R`, `(T - e) / F` for `e >= T - F`, and 1 otherwise. Compile guarantees `R >= 1`, `F >= 1` and `R <= T - F`.

**Schedule.** Add `illness::tick` to the existing `(advance_clock, bills::begin_day)` chain, after `bills::begin_day`. It runs after the command drain, so a setting change governs the same minute's roll; it reads this minute's clock; and it runs before every mood read in the minute, including the careers shift score and slice 2's need decay.

**Origin roll.** At `now % day_ticks == roll_minute`, for each living housemate without an illness in ascending `SimId` order, try each kind in ascending code order while its class is enabled. Count one origin roll in `IllnessDiagnostics` per housemate and kind tried. The chance is `daily_chance`, times `shift_multiplier` on a day the housemate worked a shift ([P3]). The first success draws the length from `[min_days, max_days]` and ends that housemate's rolls for the day.

**Recovery.** Before the roll, end every illness with `e >= T` as `EndReason::Recovered`, in `SimId` order. A housemate who recovers this minute is well for the roll.

- [ ] **Step 1: Write failing data tests** in `compile.rs`: `illness_tuning_compiles_shares_to_permille_and_copies_kinds`; `illness_tuning_refuses_bad_values` covering each rule (roll minute `>= day_ticks`, codes not strictly ascending, blank or duplicate label or mood label, class other than `common`, `min_days` of 0, `min_days > max_days`, `max_days > 255`, a share of 0 or above 1, shares summing above 1, a chance outside 0 to 1, a multiplier below 1, a chance times multiplier above 1, a non-finite or negative penalty, strength or loss); `historical_packs_have_no_illness_kinds` over `latest_pre_books_pack()`, `contextual_pre_books_pack()` and both published conversions. Add the `illness` line to `schema.rs` `TUNING_LINES` with distinct values and assert each parsed field.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-data` and confirm the new tests fail to compile or fail.
- [ ] **Step 3:** Implement the terri-data side. Set `illness: IllnessTable::HISTORICAL` in both `published_pack_wire.rs` conversions, in `compile.rs` `full_tuning`, in `pack.rs` tests and in `build_pre_books.rs`. Author `[illness]` in `content/tuning.toml` with comments, `roll_minute` from [P2] and the [P4] values, and label every provisional value as provisional in its comment.
- [ ] **Step 4:** In `inherited_runtime.rs` `compile_fixture`, set the illness table to the historical value. Regenerate `inherited-runtime.pack` with `TERRI_WRITE_RUNTIME_FIXTURE=1`. Record the reason in the commit: the pack tail gained an empty illness table, and the inherited household's behavior is unchanged.
- [ ] **Step 5:** Run `cargo test -j 2 -p terri-data`. Expected: all pass, including `a_compiled_pack_serialises_to_a_stable_golden_vector`.
- [ ] **Step 6: Write failing sim tests** in `illness/tests.rs`, each on hand-made content from a new `test_content::pack_with_illness(kinds)` helper. `test_content::pack_tuned` sets `IllnessTable::HISTORICAL`.
  - `severity_rises_holds_and_falls_at_seven_points`: a 10-day flu started by `illness::start`, sampled at elapsed 0, `R/2`, `R`, mid-course, `T - F`, `T - F/2` and `T - 1`; assert 0, 0.5, 1, 1, 1, 0.5 and `1/F` within 1e-6, and assert the stages. Seven samples exclude a frozen value and a single step.
  - `an_illness_ends_on_its_last_minute_and_logs_recovery`: present at `T - 1`, absent at `T`, one `IllnessEnded` record with reason 0.
  - `course_lengths_cover_every_whole_day_in_range`: over 2,000 seeded onsets of each kind through `roll::length_days`, every length lies in the range and every value occurs.
  - `the_origin_rate_follows_the_chance_and_the_shift_multiplier`: kinds with chance 0.2 and multiplier 2.0, 5,000 seeded draws through `roll::origin_draw` with and without the shift factor; assert observed rates within four standard errors of 0.2 and 0.4.
  - `a_later_kind_still_occurs_when_its_chance_is_lower`: two kinds with chances 0.3 and 0.1, 5,000 seeded housemate-days; the second kind's rate among days the first failed is within four standard errors of 0.1.
  - `the_origin_roll_draws_nothing_from_the_shared_stream`: across a roll minute with three housemates, `SimRng` after the tick equals a control world with the illness table emptied.
  - `the_origin_roll_reads_the_stream_where_the_minute_begins`: with a later system in the minute drawing from the stream, the onset matches the prediction made from the digest taken right after `advance_clock`.
  - `each_well_housemate_rolls_once_per_kind_per_day`: over three days with two kinds and three housemates, `origin_rolls` rises by six on each roll minute and never on another minute; an ill housemate adds none.
  - `a_shift_counts_on_the_day_it_ends`: a settled shift ending at minute 1379 doubles that day's chance, and a shift ending at 1380 counts on the next day ([P3]).
  - `onsets_are_logged_in_sim_id_order_after_archetype_churn`: two housemates fall ill in one minute after an insert and remove of `Eating` on the lower index ([L5]); assert the raw iteration order differs from `SimId` order first, then that the `IllnessBegan` records come in `SimId` order.
  - `a_housemate_who_dies_in_the_onset_minute_leaves_no_row`: deprivation death in the roll minute; assert no row after the tick.
  - `a_world_from_a_pre_illness_pack_never_rolls`: `latest_pre_books_pack()` for three days; `origin_rolls` stays 0.
- [ ] **Step 7:** Run `cargo test -j 2 -p terri-sim illness::` and confirm the failures.
- [ ] **Step 8:** Implement the module, the schedule line, the `remove_person` cleanup (`Illnesses::forget`), the Log records and labels, and `Sim::new` inserting `Illnesses::default()` and `IllnessDiagnostics::default()`.
- [ ] **Step 9:** Run the Step 7 filter. Expected: pass.
- [ ] **Step 10:** Run `cargo test -j 2 -p terri-data`, then `cargo test -j 2 -p terri-sim`, then `cargo test -j 2 -p terri-wasm`, because the pack tail and the label table moved. Save each output under `.local-build/illness/`. Expected: pass, except tests that run shipped content across a roll minute; list those in the verification record for Task 10 and do not change them here.
- [ ] **Step 11: Mutation checks.** Replace the digest with a live draw (`next_f32` on the shared stream); move `illness::tick` after `mood::accrue_satisfaction`; delete the `SimId` sort; delete the `forget` call. Paste each failure, restore, and confirm `git diff` is empty for the mutated file.
- [ ] **Step 12:** Commit: `Give housemates colds and flu that run a course`.

### Task 4: Mood rows, concern rows, life satisfaction and Log causes

**Tier:** second tier (mood projection read by careers, chores and the Log).

**Files:**
- Create: `crates/terri-sim/src/illness/mood.rs`, `crates/terri-sim/src/illness/mood_tests.rs`
- Modify: `crates/terri-sim/src/mood.rs`, `crates/terri-sim/src/activity_log/mood.rs`, `crates/terri-sim/src/admin/reads.rs`, `crates/terri-sim/src/lib.rs`

**Interfaces:**
- Consumes: `illness::severity`, `Illnesses`.
- Produces: `MoodSource::Illness { kind: u16 }` and `MoodSource::Concern { sim: u32 }` (the ill housemate's `SimId`); `CauseKind::Illness = 23` and `CauseKind::Concern = 24` (`other` = the ill housemate's `SimId`); admin moodlet kinds 50 (`arg` = kind code) and 51 (`arg` = the ill housemate's `SimId`); `pub(crate) fn bleed_satisfaction(world: &mut World)`.

**Rows.** The ill housemate gets one row labeled with the kind's `mood_label`, scored `-mood_penalty * severity`. Every other living housemate whose feeling toward the ill one is above `grief_hated_affinity` gets "Worried about {name}'s {kind}" with the kind label lowercased, such as "Worried about Bill's cold", scored `-concern_strength * closeness * severity * build`, with closeness from [P5] and `build = min(1, e / (concern_build_days * day_ticks))` (1 when the build days are 0). Rows are added after the grief rows and computed when mood is read, with nothing stored.

**Ordering branch.** If Task 2 met [P6], `overall = clamp(clamp(sum of other rows, -100, 100) + illness and concern rows, -100, 100)`. Otherwise the existing single clamp stays. Record which branch the code took in the verification record.

**Satisfaction.** Add `illness::bleed_satisfaction` directly after `mood::accrue_satisfaction` in the last chain. Each minute it subtracts `satisfaction_loss_per_day * severity / day_ticks` from the ill housemate's `Satisfaction`. Running after the mood contribution means the 100 limit cannot absorb the loss within the minute.

- [ ] **Step 1: Write failing tests:**
  - `the_illness_row_follows_severity`: at the seven Task 3 sample points, the row's score equals `-penalty * severity`.
  - `concern_rows_build_and_follow_severity`: a housemate at feeling 0.6 and one at the cutoff plus 0.01; scores match the formula at elapsed 0, half the build, the full build and late easing; a housemate at the cutoff gets no row.
  - `concern_and_illness_rows_end_with_the_illness`: no rows on the recovery tick.
  - `illness_lowers_satisfaction_at_the_ceiling`: a housemate at `Satisfaction` 100 with mood above 15 and severity 1 is below 100 after one full tick; a same-seed control without illness stays at 100.
  - `the_satisfaction_loss_over_a_course_matches_its_integral`: set the clock each minute and call `illness::bleed_satisfaction` directly, as `mood.rs` tests call `accrue_satisfaction` directly so no other system runs. Total loss over a full course equals `loss * (length_days - (rise_share + fall_share) * length_days / 2)` within 1e-3.
  - `illness_and_concern_name_their_causes_in_the_log`: with the Log enabled, a mood change caused by onset reports cause 23, and one caused by concern reports cause 24 with the ill housemate's `SimId` as `other`.
  - `admin_moodlets_report_illness_and_concern_sources`: kinds 50 and 51 with their arguments.
  - Only in the adopted branch: `an_illness_shows_below_a_capped_total`: a housemate whose other rows sum to 140 shows `100 - penalty * severity`.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim illness::mood` and confirm the failures.
- [ ] **Step 3:** Implement the rows in `derive_mood_with_chores` after grief, with `note!` causes and `tag` sources; add the admin kinds; add the schedule line.
- [ ] **Step 4:** Run the Step 2 filter, then `cargo test -j 2 -p terri-sim mood` and `cargo test -j 2 -p terri-sim admin`. Expected: pass.
- [ ] **Step 5: Mutation checks.** Move `bleed_satisfaction` before `mood::accrue_satisfaction`; drop the hatred cutoff check; drop `severity` from the concern product. Record the failures and restores.
- [ ] **Step 6:** Commit: `Let illness lower mood and life satisfaction and worry housemates`.

### Task 5: Common illness setting command

**Tier:** second tier (command wire format, hash and older save writers).

**Files:**
- Modify: `crates/terri-core/src/command.rs`, `crates/terri-sim/src/systems/command.rs`, `crates/terri-sim/src/systems/lot_edit.rs`, `crates/terri-sim/src/save.rs`, `crates/terri-sim/src/save/{v18.rs,v21.rs,v24.rs}`, `crates/terri-sim/src/lib.rs`, `crates/terri-sim/src/illness.rs`
- Test: `crates/terri-sim/src/illness/setting_tests.rs`, `crates/terri-sim/src/build_transaction/cases.rs`

**Interfaces:**
- Produces: `SimCommand::SetCommonIllness { enabled: bool }`, appended after `Admin` with wire code 42; queue hash code 42 (`vec![42, u64::from(enabled)]`); `pub(crate) fn set_common(world: &mut World, enabled: bool)`; `Sim::common_illness_enabled() -> bool`; `pub(crate) fn is_illness_command(&SimCommand) -> bool` in `save/v18.rs`, included in `left_out_of_records`.

**Behavior.** `lot_edit` applies the command after `flush_ordinary`, as `SetDeathEnabled` is applied. Switching off ends every common illness in that minute with `EndReason::SettingOff`. Switching on changes nothing until the next roll minute.

**Older writers.** `is_illness_command` joins `left_out_of_records` (used by the v1 capture, v6, v10 and v17) and the filters at the `save/v18.rs` capture, the `save/v21.rs` capture and `save/v24.rs` `queued_work_commands`, which today enumerates the whole queue. After this task a waiting setting command is left out of every save; Task 6 adds the v36 side list that keeps it.

- [ ] **Step 1: Write failing tests:**
  - `common_illness_setting_keeps_wire_code_forty_two`: golden bytes `[42, 1]` and `[42, 0]`, read from the failure output ([L33]).
  - `a_queued_common_illness_setting_moves_the_hash_by_code_and_value`, after `a_queued_go_to_work_moves_the_hash_by_code_and_person` in `go_to_work_tests.rs`.
  - `older_writers_leave_a_queued_common_illness_setting_out`: v35, v24, v21 and v18 captures hold the other commands at the positions they record without the illness command, after `older_writers_leave_a_queued_go_to_work_out`.
  - `switching_common_illness_off_ends_current_illnesses_and_stops_rolls`: two ill housemates; after the command, no rows, two end records with reason 1, and `origin_rolls` stays flat across the next roll minute.
  - `switching_it_on_resumes_at_the_next_roll_minute`: off for two days, on at noon; no roll until the next roll minute, then one per housemate and kind.
  - `off_then_on_in_one_drain_applies_in_queue_order` (Review focus 2).
  - `the_common_illness_setting_is_refused_in_build_mode` in `cases.rs`: `CommandNotAllowed`, and `save::v17::capture` unchanged.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-core command` and `cargo test -j 2 -p terri-sim illness::setting`; confirm the failures.
- [ ] **Step 3:** Implement the variant and every exhaustive match the compiler reports: `Placement::of` (`Back`), the ordinary drain's `unreachable!` list, the `lot_edit` arm, the `save.rs` projection's unreachable arm, and the hash arm. Add the older-writer filters.
- [ ] **Step 4:** Run the Step 2 filters and `cargo test -j 2 -p terri-sim go_to_work`. Expected: pass.
- [ ] **Step 5: Mutation checks.** Delete the class check in the origin roll (the "stops rolls" test fails); delete the illness filter in `v24.rs` (the older-writer test fails). Record and restore.
- [ ] **Step 6:** Commit: `Add a household setting for common illnesses`.

### Task 6: Save version 36, the world hash block, Build mode and Admin Undo

**Tier:** second tier (saves, hash, install paths with a history of defects).

**Files:**
- Create: `crates/terri-core/src/save_v36.rs`, `crates/terri-sim/src/save/v36.rs`, `crates/terri-sim/src/save/v36_tests.rs`, `crates/terri-wasm/src/illness_save_tests.rs`
- Modify: `crates/terri-core/src/{lib.rs,save.rs}`, `crates/terri-sim/src/{save.rs,lib.rs,illness.rs,admin.rs,admin/edits.rs,current_test_snapshot.rs}`, `crates/terri-sim/src/build_transaction.rs`, `crates/terri-sim/src/build_transaction/ordinary.rs`, `crates/terri-wasm/src/{lib.rs,current_test_snapshot.rs}`, `web/src/storage/save-header.ts`, `web/tests/{save-worker,persistence-controller,file-save-backend,save-export-import}.test.ts`, `docs/ARCHITECTURE.md`
- Modify every full-continuation test and example that `rg -n "save_snapshot_v35|try_save_snapshot_v35|load_snapshot_v35|v35::" crates` lists outside `crates/terri-sim/src/save/`. Known on 2026-11-28: `crates/terri-sim/src/attendance.rs` near line 2294, `dining/table_actions.rs` near 469, `fights.rs` near 2724, `build_transaction/cases.rs`, `reading/tests.rs`, both `current_test_snapshot.rs` files, and several `terri-wasm` tests and examples.

**Interfaces:**
- Produces:
  - `pub struct SaveSnapshotV36 { pub previous: SaveSnapshotV35, pub common_illness_off: bool, pub illnesses: Vec<SavedIllness>, pub queued_common_illness: Vec<(u32, bool)> }` with `Deref` to `SaveSnapshotV35`.
  - `pub struct SavedIllness { pub sim: SimId, pub kind: u16, pub start_tick: u64, pub length_days: u16 }`, sorted by `sim` ([P13]).
  - `save::v36::{capture, capture_without_commands, validate_live, restore}`; `Sim::{save_snapshot_v36, try_save_snapshot_v36, load_snapshot_v36}`; `save_snapshot_v35` and `try_save_snapshot_v35` become projections of `previous`; `SAVE_SCHEMA_VERSION = 36`.
  - `illness::hash(world, hasher)`, appended after `topic_memory::hash` in `Sim::world_hash`: nothing while `common_off` is false and there are no rows; otherwise `b"illness-v1"`, the flag, the row count, and each row's four fields.

**Validation.** Refuse (`SaveError::InvalidValue` or `InvalidEntityReference`) when rows are unsorted or repeated, name a person who is not a living housemate, have `length_days` of 0 or above 255, start after the saved tick, have `now - start >= length_days * day_ticks`, or name a common kind while `common_illness_off` is true. Drop a row whose kind code the current tuning lacks. Keep a row whose length is outside the kind's current range. The side list follows `v18::place_by_position` with whole-queue positions, and the complete stream must fit `max_queued_commands`.

**Install paths.** Move every capture and restore in `build_transaction.rs` (thirteen calls), `build_transaction/ordinary.rs` (four calls), `admin.rs` (the baseline), `admin/edits.rs` (add `v36::validate_live` to `post_condition`), and `lib.rs` to v36. Keep `adopt_native_transaction` from reseeding illness state ([L-native-adoption-keeps-saved-state]). Older-version loads keep `Illnesses::default()`; no migration step fills anything ([L-current-adoption-is-not-migration]).

- [ ] **Step 1: Write failing tests:**
  - `a_save_mid_illness_continues_identically_until_after_recovery`: save at onset plus 3 days, load into a second world, compare `world_hash` every minute until 2 days after recovery.
  - `a_save_on_the_last_illness_minute_recovers_on_the_same_tick` (Review focus 1).
  - `a_queued_common_illness_setting_returns_to_its_place_after_a_load`: queue `[UseObject, SetCommonIllness(false), GoToWork, SetCommonIllness(true)]`, save, load, and compare the queue and the next 10 hashes with uninterrupted execution, after `queued_settings_ride_schema_eighteen_and_apply_after_the_load` (Review focus 2).
  - `the_complete_command_stream_is_bounded`: accept exactly the limit; refuse limit plus one with only illness commands and in mixtures, with unchanged live bytes and hash.
  - `malformed_illness_rows_are_refused_without_touching_the_live_world`: one case per rule above; the live save and hash are unchanged after each refusal.
  - `a_row_for_a_removed_kind_is_dropped_and_a_narrowed_range_keeps_its_length` (Review focus 4).
  - `the_illness_hash_block_sees_each_field`: change each of the flag and the four row fields in turn; the hash moves, and restoring the field restores the hash (testing protocol rule 3).
  - `a_world_without_illness_hashes_as_before`: the existing golden in `determinism_tests` and the bridge golden stay unchanged.
  - `schema_35_saves_load_with_common_illness_on_and_no_illness` in `illness_save_tests.rs`, over both Task 1 fixtures, then save as 36 and continue 2 days with equal hashes against a fresh load of the same fixture.
  - `an_illness_survives_build_cancel_confirm_purchase_and_admin_undo`: four sub-cases (Build Cancel; Build Confirm; an ordinary purchase outside Build; an admin edit then Undo), each compared by severity and `world_hash` with a world that never entered the path ([IL-tests] item 15 and [P15]).
  - In `web/tests`: version 36 is current, 34 stays refused, and 35 is accepted for import, following the version 35 additions in commit `f27417d9b`.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-sim save::v36` and confirm the failures.
- [ ] **Step 3:** Implement. Add the explicit `35` branch and the `36` current branch to `SimHandle::load_bytes`, keeping 34 refused; set `CURRENT_SAVE_VERSION = 36` in `save-header.ts`.
- [ ] **Step 4:** Scan every native and wasm byte fixture that cuts a save at a field boundary ([L-save-tail-offset-fixtures]) and update the boundary tables in one explicit edit each.
- [ ] **Step 5: Completeness check.** Run `rg -n "v35::|save_snapshot_v35|load_snapshot_v35" crates`. Expected: matches only inside `crates/terri-sim/src/save/`, the v35 projections in `lib.rs`, and tests that pin version 35 on purpose; name each remaining test in the verification record.
- [ ] **Step 6:** Run `cargo test -j 2 -p terri-core`, `cargo test -j 2 -p terri-sim`, then `cargo test -j 2 -p terri-wasm`. Build the wasm (Global constraint 3), then run `npm test -- --maxWorkers=1 tests/save-worker.test.ts tests/persistence-controller.test.ts tests/file-save-backend.test.ts tests/save-export-import.test.ts` in `web/`. Expected: pass, apart from the Task 3 Step 10 list.
- [ ] **Step 7: Mutation checks.** Delete `illness::hash` (the hash test fails); restore with `v35::restore` at one Build site, then at the ordinary purchase site (the install test fails each time); delete the complete-stream limit check; drop the side list from capture (the queued-setting test fails). Record and restore.
- [ ] **Step 8:** Update `docs/ARCHITECTURE.md` with version 36 and what it adds.
- [ ] **Step 9:** Commit: `Save illness state as schema 36 and keep it through Build and Undo`.

### Task 7: Admin edits and the admin read

**Tier:** second tier (admin wire format, Undo by hash).

**Files:**
- Modify: `crates/terri-core/src/admin.rs`, `crates/terri-core/tests/admin_wire.rs`, `crates/terri-core/tests/fixtures/admin-wire.json`, `crates/terri-sim/src/admin.rs`, `crates/terri-sim/src/admin/{edits.rs,reads.rs}`, `crates/terri-wasm/src/admin_exports.rs`, `crates/terri-wasm/src/admin_boundary_tests.rs`, `web/src/admin/codec.ts`, `web/tests/admin-codec.test.ts`
- Create: `crates/terri-sim/src/admin/illness.rs`, `crates/terri-sim/src/admin_illness_tests.rs`

**Interfaces:**
- Produces:
  - `AdminEdit::StartIllness { sim: u32, kind: u32, length_days: u32, elapsed_minutes: u32 }`, code 26, and `AdminEdit::EndIllness { sim: u32 }`, code 27; `Unit::Illness(u32)`; `words()` in field order.
  - Static checks: `length_days` from 1 to 255. World checks: a living housemate, a known kind code, `elapsed_minutes < length_days * day_ticks`, `elapsed_minutes <= now`, and the class enabled ([P8]). `EndIllness` on a well housemate is refused.
  - `reads::illness(world, sim) -> Vec<f64>`: `[kind code or -1, start tick, length days, severity, outbreak first case SimId, outbreak start tick]` for a living housemate (zeros after -1 when well), empty for anyone else. Outbreak is `(sim, start)` in this slice ([P13]).
  - wasm `admin_illness(sim: u32) -> Vec<f64>`; TypeScript `ADMIN_EDIT_CODES` gains `StartIllness: 26` and `EndIllness: 27`, the encoder learns both, and `decodeAdminIllness` reads the layout.
- Behavior: a start replaces a current illness ([P8]) and logs `IllnessBegan`; an end logs `IllnessEnded` with reason 2. No admin edit draws a random number.

- [ ] **Step 1: Write failing tests:** the two new `admin_wire.rs` cases with two-byte varint fields (golden bytes read from the failure output), regenerated with `TERRI_WRITE_ADMIN_WIRE_FIXTURE=1`; `admin_start_illness_sets_kind_length_and_elapsed`; `admin_illness_edits_refuse_bad_values`; `undoing_a_start_removes_the_illness_with_the_baseline_hash` and `undoing_a_later_edit_does_not_bring_back_a_recovered_illness` (Review focus 5); `admin_illness_reads_kind_start_length_severity_and_outbreak`; the web codec case count rises to 28.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-core --test admin_wire`, `cargo test -j 2 -p terri-sim admin_illness`, then `cargo test -j 2 -p terri-wasm admin`; confirm the failures.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the Step 2 commands, build the wasm, and run `npm test -- --maxWorkers=1 tests/admin-codec.test.ts tests/admin-wasm.test.ts` in `web/`. Expected: pass.
- [ ] **Step 5:** Commit: `Let the admin panel start and end an illness`.

### Task 8: Browser bridge reads and commands

**Tier:** third tier (wrappers over defined reads, no golden value).

**Files:**
- Modify: `crates/terri-wasm/src/lib.rs`, `web/src/bridge.ts`
- Create: `crates/terri-wasm/src/illness_boundary_tests.rs`, `web/tests/illness-wasm.test.ts`

**Interfaces:** the exports listed in [What the screens plan receives](#what-the-screens-plan-receives).

- [ ] **Step 1: Write failing tests:** `illness_of_is_empty_for_a_well_housemate_and_for_furniture`; `illness_of_reports_kind_days_and_stage` for a 7-day flu started through `admin_apply` at elapsed 0 (stage 0, day 0), at elapsed `3 * day_ticks` (day 3), and at elapsed `7 * day_ticks - 1` (stage 2, day 6), which hold for any valid shares; `illness_label_of_is_empty_when_well`; `set_common_illness_enabled_is_queue_acceptance_only`. `web/tests/illness-wasm.test.ts` repeats the kind, day and stage cases through the release wasm.
- [ ] **Step 2:** Run `cargo test -j 2 -p terri-wasm illness` and confirm the failures.
- [ ] **Step 3:** Implement the exports and the `bridge.ts` wrappers.
- [ ] **Step 4:** Run the Step 2 filter, build the wasm, and run `npm test -- --maxWorkers=1 tests/illness-wasm.test.ts` in `web/`. Expected: pass.
- [ ] **Step 5:** Commit: `Expose illness state to the browser`.

### Task 9: Measurements 2 and 3 and the final tuning

**Tier:** third tier for running the studies; the main agent approves the chosen values.

**Files:**
- Modify: `crates/terri-sim/examples/satisfaction_study.rs`, `content/tuning.toml`, `docs/specs/2026-11-28-illness-verification.md`

- [ ] **Step 1: Measurement 2.** Add `--mode flu`: the shipped household with one housemate at `Satisfaction` 100 and mood above 15, an admin-started flu of 14 days at tick 0, and a same-seed control without it. Print the satisfaction difference at recovery and 2 days later. Repeat for a 7-day flu and a 3-day and 6-day cold.
- [ ] **Step 2:** Set `satisfaction_loss_per_day` so a 14-day flu lowers life satisfaction by 3.5 points against the control, inside the spec's 2 to 5 for a two-week flu. The spec sets no target for shorter courses, so record the 7-day flu and the cold results for the owner without tuning to them.
- [ ] **Step 3: Measurement 3, analytic.** Add `--mode shift-days` with the [P7] household: count each housemate's shift days and off days over four game weeks. Solve `sum over housemates of (off_days * chance + shift_days * chance * multiplier) = 1` per game year for the combined common chance, minus the expected ill days, and split it between cold and flu by the [P4] ratio.
- [ ] **Step 4: Measurement 3, seeded check.** Add `--mode first-cases --seeds N`: the [P7] household for one game year per seed, counting onsets. Time one seed, then choose `N` so the run stays under 20 minutes; require the mean within two standard errors of 1. Run in release with `-j 2`.
- [ ] **Step 5:** Write the chosen values into `content/tuning.toml` with comments naming the verification record. Record in it each command, its output, the runtime, and the values chosen, plus measurement 5's days ill per housemate from the same runs.
- [ ] **Step 6:** Rerun `cargo test -j 2 -p terri-data` and `cargo test -j 2 -p terri-sim illness`. Expected: pass; no test in Tasks 3 to 8 depends on the shipped values.
- [ ] **Step 7:** Commit: `Tune colds and flu from measured household runs`.

### Task 10: Pinned results sweep and the cross-target golden

**Tier:** second tier (determinism golden values).

**Files:**
- Modify: each affected test file; `crates/terri-sim/src/lib.rs` `determinism_tests`; `crates/terri-wasm/src/illness_boundary_tests.rs`; `web/tests/illness-wasm.test.ts`

- [ ] **Step 1: Rust tripwire.** Add an uncommitted line at the top of `illness::start`: panic with the message `illness onset in test` when the environment variable `TERRI_ILLNESS_TRIPWIRE` is set. Run `TERRI_ILLNESS_TRIPWIRE=1 cargo test -j 2 --workspace --no-fail-fast` and save the output to `.local-build/illness/tripwire.log`. Expected: only tests that start an illness on purpose and tests that run shipped content across a roll minute fail with that message.
- [ ] **Step 2:** Remove the tripwire line and confirm `git diff crates/terri-sim/src/illness.rs` is empty.
- [ ] **Step 3:** For each tripwire failure that guards an unrelated mechanism, switch its content to `terri_data::shipped_without_illness()` (`sim.world_mut().insert_resource(Content(...))`, as `the_standard_only_hash_without_topic_memory` swaps content). Run it and confirm it keeps its recorded value. Reconcile the result with the Task 3 Step 10 list.
- [ ] **Step 4: Web check.** Build the wasm and run `npm test -- --maxWorkers=1` in `web/`. For any failure, read the ill state at the failing tick through `illnessOf`. If an illness caused it and no test-only wasm constructor takes a content pack, stop and ask before adding one.
- [ ] **Step 5: Cross-target golden.** Add `shipped_household_illness_replay_matches_its_golden_vector` to `illness_boundary_tests.rs`: `SimHandle::from_lot()` with an admin-started 7-day flu at tick 0, then 28 game days on a seed that also produces at least one rolled onset (assert `onsets >= 1` first), then a golden `world_hash` read from the failure output. Add the same scenario and constant to `web/tests/illness-wasm.test.ts`, and name each file in the other ([L13]).
- [ ] **Step 6:** List every test changed in this task, with its reason, in the verification record.
- [ ] **Step 7:** Commit: `Keep unrelated replays free of illness and pin one with illness on`.

**Candidates from the planning scan.** A static scan on 2026-11-28 looked for tests whose loops pass minute 1380. The tripwire is the authority, because the scan missed tests that tick through helper functions or load late saves, and only the final chances decide which candidates contain an onset.

1. Shipped content, `terri-sim`: `activity_log_tests::a_nuisance_episode_closes_at_the_end_of_the_day`; `attendance::{settled_shift_waiting_outside_round_trips_without_another_payment, current_direction_restores_before_attendance_checks_a_finished_shift}`; `build_transaction::cases::accepted_architecture_edits_always_confirm`; `careers::the_shipped_household_keeps_living_around_its_jobs`; `chores::grime_tests::actual_cooking_completion_adds_one_roll_per_stove_neighbor`; `chores::groups::group_visits_every_counter_and_reloads_between_each_stage`; `domestic::tests::{targeted_surface_returns_for_new_dishes_and_preserves_other_surfaces_through_every_save, toilet_completion_survives_suspended_meal_and_cleanup_including_save_load, snack_and_meal_leave_real_dishes_and_every_work_stage_round_trips, targeted_mixed_orders_preserve_scope_and_generic_ownership, targeted_queued_surface_waits_through_repeat_collection_and_stale_first, targeted_first_preserves_generic_orders_waiting_behind_it, targeted_generic_order_waits_for_a_first_floor_chore}`; `fights::a_fight_over_a_missed_chore_shows_that_chore`; `household_tests::chronotype_current_save_preserves_exact_offset_and_continuation`; `reading::tests::floor::seed_11_casey_leaves_at_the_limit_and_her_book_is_shelved`; `save::v21_tests::a_shift_change_today_is_hashed_saved_and_checked`; `save::v22_tests::settled_shift_records_keep_their_settled_pay`; `social_episode::tests::{waiting_talker_follows_cooking_stations_and_waits_for_the_entire_recipe, explicit_talk_front_suspends_recipe_and_resumes_original_order_identity, explicit_talk_front_suspends_chore_and_resumes_original_order_identity}`; `systems::chain::a_burnt_restart_repins_the_selected_station_and_still_saves`; `systems::habituation::the_cap_holds_and_delivery_ignores_repetition`; `systems::street_tests::a_kept_errand_is_not_shown_while_the_worker_is_away`; `world_geometry::blocking_a_recipe_station_fails_its_origin_order_and_keeps_the_later_order`.
2. Content not classified by the scan (the constructor sits in a helper), `terri-sim`: `careers::a_review_promotes_and_the_promotion_always_raises_pay`; `chores::board_tests::balance_household_grace_cancel_below_tolerance_clears_prior_maturity`; `dining::completion_tests::{queued_meal_cancel_releases_each_physical_setting_without_a_finished_dish, queued_meal_completion_does_not_borrow_another_person_or_tables_setting}`; `domestic::tests::{malformed_domestic_claims_are_rejected_without_replacing_the_live_world, queued_snack_orders_run_one_after_another, a_cleanup_order_takes_over_an_autonomous_cleanup, solo_recipe_after_interrupted_company_logs_no_company}`; `land::the_walk_home_from_work_reaches_the_nearest_moved_floor`; `mood::repeated_snacks_make_a_person_sick_and_decay_heals_them`; `need_interactions::fill_tests::the_arrival_tick_delivers_without_a_drain_before_it`; `player_actions::diagnostics_ring_is_incremental_bounded_and_does_not_change_gameplay_hash`; `reading::tests::floor::{an_idle_housemate_shelves_a_floor_book, two_idle_housemates_never_race_for_one_floor_book, a_floor_book_with_no_home_is_given_a_slot_and_shelved, a_book_dropped_by_a_death_is_shelved_by_a_housemate, a_save_mid_walk_and_mid_return_continues_identically}`; `search_tests::{the_search_follows_the_fit_softmax, a_better_fit_is_more_likely_but_not_certain}`; `shift_tests::shift_draws_follow_the_weights`; `social_episode::tests::order_cycle_tests::{a_pending_chat_and_chained_fight_orders_cannot_wait_on_each_other, a_chat_suspended_by_an_order_gives_up_cleanly_in_a_crisis}`; `systems::action::a_much_better_option_wins_most_of_the_time_but_not_always`; `systems::autonomy::{comfortable_choices_are_more_varied_without_erasing_the_best_option, comfortable_repeated_samples_prefer_entertainment_without_excluding_chores, another_interaction_does_not_add_target_lottery_entries_and_both_can_win}`; `systems::chain::the_burn_roll_is_seeded_and_both_outcomes_occur`; `systems::movement::a_drawn_voice_pair_is_always_two_different_clips`. Several of the 10,000-step loops sample a function rather than tick the world.
3. Content not classified, `terri-wasm`: `calendar_boundary_tests::weekday_index_starts_on_monday_and_turns_over_with_the_day`; `lib.rs` `actual_pre_builder_saves_keep_work_and_return_crossing_state`, `real_saved_shifts_settle_once_and_future_departures_use_current_boundaries` and `meal_tables_ptr_keeps_support_distinct_from_chair_after_growth_and_cancel`; `save_v3_tests::published_domestic_prefix_preserves_nonempty_state_and_current_recipe_step`; `topic_memory_boundary_tests::memories_cross_the_boundary_through_a_save`; `inherited_runtime_tests::inherited_runtime_public_recipe_values_origin_and_final_v6` (its pack is historical, so it cannot roll).
4. Not at risk: the two 2,000-tick cases in `web/tests/bridge.test.ts` near lines 810 and 858 build `new SimHandle(64, 64)`, a blank lot without the shipped household; Step 4 still catches them if they fail. Tests below 1,380 ticks, including the golden in `determinism_tests` and the 600-tick pins in `save/v21_tests.rs`, cannot roll under [P2].

### Task 11: Internal documents and the player reference

**Tier:** third tier.

**Files:**
- Modify: `docs/player-visible-strings.md`, `docs/glossary.md`, `docs/GAME-SYSTEMS.md`, `docs/player/effects.json`, `docs/player/reviewed-sources.json`, `docs/player/generated/reference.json`, `docs/lessons-learned.md` if a lesson arose

- [ ] **Step 1:** List the new strings in `docs/player-visible-strings.md` marked for the owner's review: "Cold", "Flu", "Has a cold", "Has the flu", and "Worried about {name}'s {kind}" (for example "Worried about Bill's cold").
- [ ] **Step 2:** Add illness, common illness and outbreak to `docs/glossary.md`, and the illness system to `docs/GAME-SYSTEMS.md`. Leave the player glossary, the mood article, the changelog note and screenshots to the screens plan ([P17]).
- [ ] **Step 3:** Run `node scripts/check-player-reference.mjs --verify-export`. If it reports the new illness tuning as unreviewed, read the changed sources, then run `node scripts/check-player-reference.mjs --refresh` and review the diff. If it requires article prose, stop and return the question under [P17].
- [ ] **Step 4:** Run `py -3 -B scripts/check-local-ci.py run --group docs --group site --report .local-build/local-ci/docs.json`. Expected: pass.
- [ ] **Step 5:** Commit: `Document illness for maintainers`.

### Task 12: Full local checks and handback

**Tier:** the implementing worker runs it; independent review belongs to the orchestrator.

- [ ] **Step 1:** Recheck the save version evidence ([P11]).
- [ ] **Step 2:** Run `py -3 -B scripts/check-local-ci.py run --report .local-build/local-ci/report.json` on the final commit. Expected: `complete: true` with every check passing. Record the report path and commit.
- [ ] **Step 3:** Confirm the verification record holds every measurement, every mutation check with its failure output and restore, and every changed pinned value with its reason.
- [ ] **Step 4:** Report the branch head, the checks run, and the decisions still pending to the orchestrator for fresh-context review. Do not push before [P1] is answered.

## What the screens plan receives

These exports exist after Task 8. Every read is a pure read of the current world.

1. **Options.** `SimHandle.common_illness_enabled() -> bool`, bridged as `commonIllnessEnabled(): boolean`. `SimHandle.set_common_illness_enabled(enabled: bool) -> bool`, bridged as `setCommonIllnessEnabled(enabled: boolean): boolean`; true means the command was queued, and the drain applies it. In Build mode the command is refused, so the checkbox is disabled there as the Death checkbox is.
2. **Roster status and Sim details.** `SimHandle.illness_of(entity_index: u32) -> Vec<f64>`, bridged as `illnessOf(entityIndex: number): { kind: number; daysSoFar: number; stage: 'worsening' | 'peak' | 'easing' } | null`. The list is `[kind code, whole days since onset, stage code 0 to 2]`, and empty for a well housemate or anything that is not a living Sim. `SimHandle.illness_label_of(entity_index: u32) -> String`, bridged as `illnessLabelOf(entityIndex: number): string`, gives the kind's label, such as "Flu", or an empty string. The length is left out on purpose ([IL-calls] item 16).
3. **Mood rows.** No new read. `mood_summary_of` and `mood_snapshot_of` already carry the illness row and the "Worried about {name}'s {kind}" rows with their scores.
4. **Log.** The record stream gains kind 14 (fell ill: actor, label index of the kind's label, `v0` kind code) and kind 15 (illness ended: the same, plus `v1` reason 0 recovered, 1 setting switched off, 2 ended by admin). Mood change records gain cause 23 (illness) and cause 24 (concern, `other` = the ill housemate's `SimId`). The label table from `activity_log_labels` includes each kind's label.
5. **Admin panel.** `admin_illness(sim: u32) -> Vec<f64>` with the layout in Task 7, the moodlet kinds 50 and 51, and the encoder codes 26 and 27. The admin panel's illness controls wait for a mockup ([P18]).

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

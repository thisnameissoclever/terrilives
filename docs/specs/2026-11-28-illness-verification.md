# Illness slice 1 verification record

This record holds the measurements, mutation checks and changed pinned values for slice 1 of [the illness design](2026-11-28-illness.md), as [IL-measure] and [IL-tests] require. The implementation plan is [docs/superpowers/plans/2026-11-28-illness-slice-1.md](../superpowers/plans/2026-11-28-illness-slice-1.md).

## Contents

1. [Measurement 1: the mood total before the limit](#measurement-1-the-mood-total-before-the-limit)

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

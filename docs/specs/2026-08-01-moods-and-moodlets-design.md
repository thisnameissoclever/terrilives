# Moods and moodlets vertical slice

Status: implemented and accepted in visible Chromium on desktop and mobile;
release verification is pending. Section IDs are stable; do not renumber.

Owner revision, 2026-09-30: [MW-satisfaction] integrates this projection into
life satisfaction once per tick. All balance inputs now live in
`content/tuning.toml` with compile-time validation. [MW-waiting] adds a penalty
for an occupied item, scaled by the need the activity would satisfy. The rules below describe the current tuning, which lives in the content pack.

## [M1] One derived answer

The HUD reads one overall score, one label and an ordered list of contributing
reasons from `Sim::mood_of`. The simulation combines the saved needs
contribution with current conditions, positions, relationships and other
active effects. Loading a V27 household restores its accumulated contribution
before the next tick. Published saves through V24 begin with zero accumulated
need points. The HUD refreshes immediately after a successful load.

## [M2] Need rules

Each game minute after needs settle, each empty need subtracts 0.30 mood points per game hour. Each need from 80% through 90% adds 0.03 points per game hour, and each need above 90% adds 0.04 points per game hour in total. A need between empty and 80% contributes zero. The existing accumulated contribution independently loses about half its strength over 12 game hours, while current needs continue to add their effects. Sum the contributions before clamping the accumulated total to the mood range. Overview shows a nonzero balance as Mood from needs. Pausing holds the balance. Need warnings and urgent actions use their own thresholds. Saves preserve the accumulated balance, including balances already present in older saves.

### Hobby mood

Each active minute on an activity that matches one of a person's hobby tags adds 0.10 mood points under Enjoying a hobby, up to 4 points. A recipe's step-specific tags apply during those steps. A conversation checks each participant's hobbies separately. Traveling, waiting, returning a book and climbing into or out of a pool give no lift. The lift lasts while the Sim is doing the hobby. Pausing freezes the current amount. V33 saves the in-progress minutes for exact continuation.

## [M3] Trait rules

Every worn content trait whose compiled kind is `Condition` contributes its
content label once its severity is above 0.05. Its score is
`-30 * severity`. Conditions are handled by kind and pack index, never by a
hardcoded `low_spirits` id. Dispositions and capabilities do not imply a mood
without an authored mood mechanic, so this slice does not pretend that every
trait is emotional.

## [M4] Environment rules

A live named sim strictly nearer than four tiles may create a social
environment moodlet when the selected sim's directional feeling toward them
has an absolute value of at least 0.1. Positive comfort can persist while fading
after the other person leaves that range. Positive feelings read
`Comforted by {name}` and negative feelings read `Uneasy around {name}`. For positive feelings, the target score is `12 * feeling * (1 - distance / 4)`. The effective proximity falls by at most 1/40 of its full scale per game minute as the live proximity permits. A full-strength lift can therefore take up to 40 game minutes to fade after separation; weaker feelings scale the points. Comfort ends immediately if the observer no longer likes the person or that person dies. Negative feelings retain the immediate score `15 * feeling * (1 - distance / 4)`.

Candidates are ordered by stable `SimId`, not entity index or query order.
Missing relationship targets and recycled entity indices contribute nothing.
Only the selected sim's feeling is read; another sim's reciprocal feeling does
not leak into this answer.

## [M5] Score and labels

Moodlet scores sum and clamp to -100 through 100. The overall labels are:

| Score | Label |
| --- | --- |
| at most -50 | Miserable |
| over -50 through -15 | Low |
| over -15 and under 15 | Okay |
| 15 through under 50 | Good |
| at least 50 | Great |

The shell does not recompute these bands. Rust owns the game rule and exposes
the result; the browser only validates and renders it.

## [M6] Boundary and UI

The WASM boundary exposes aligned copies:

1. `mood_snapshot_of`: overall score followed by each moodlet score.
2. `mood_summary_of`: overall label followed by each moodlet label.

Both are empty for an absent, stale, or non-sim entity. The two calls are made
synchronously with no tick between them, except that an empty numeric result
ends the read before allocating the text projection. A length mismatch or
non-finite score is invalid boundary data and renders the selected person's
mood as unavailable instead of preserving stale rows. No selection is a
separate state and retains `Select a person to see their mood.` rather than
misreporting unavailable data.

Normal play shows Mood in the existing selected-person panel. The overall
score uses an accessible meter from -100 to 100, with the overall label as its
value text. Active moodlets appear below it in deterministic order, each with
its signed contribution. No active moodlets reads as a deliberate empty state,
not a blank box.

## [M7] Acceptance

1. Native tests pin both threshold boundaries, the generic condition rule,
   directional proximity, stable ordering, and stale entities.
2. WASM tests pin the numeric and text projections and their alignment.
3. Browser tests pin invalid-boundary clearing, keyed row reconciliation,
   throttling, selection changes, and forced refresh after load.
4. A V27 household shows the same mood before the next tick when loaded with the same content.
5. Desktop and 390 by 844 browser checks prove the panel is readable, the
   meter has an accessible value, and the existing primary play path still
   works.
6. The full workspace, web, build, release-WASM, mutation, exact-head review,
   CI, merge, Pages, and public smoke gates pass.

## Bed capacity addition (2026-09-30)

As of 2026-10-18, a living Sim without an assigned bed receives a -20 No assigned bed mood condition. Sims automatically claim reachable unassigned sleeping places on simulation ticks while preserving existing assignments. The condition clears once the person has an assigned place. It contributes to overall mood and the existing sustained-mood effect on life satisfaction; it has no independent saved state or direct Comfort effect. See `2026-10-01-bed-assignment.md` for ownership and physical-place rules.

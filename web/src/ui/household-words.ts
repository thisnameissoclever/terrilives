/**
 * Every string the household status surfaces show for illness and for the
 * death warning: the roster's marks and tooltips, the warning box, the
 * dock's status line and the Overview's illness row (issue 380,
 * [IL-visible] in docs/specs/2026-11-28-illness.md). These are proposals
 * for the owner's review, listed in docs/player-visible-strings.md under
 * lesson L58; nothing here is approved copy.
 *
 * The simulation names a kind only by its label ("Cold", "Flu"), and the
 * sentences need the article too ("a cold", "the flu"), which the bridge does
 * not carry. The two shipped kinds are therefore listed here by label; a kind
 * this table does not know falls back to its lower-cased label with no
 * article, so a new kind reads plainly until it is added.
 */

import type { IllnessStage } from '../bridge.js';

/** The needs that kill a housemate when they stay empty, in the order the warning names them. */
const DEADLY_NEEDS = ['hunger', 'energy'] as const;

/** What a kind's label becomes after "has", "Caught" and "Recovered from". */
const NOUNS: Readonly<Record<string, string>> = {
  Cold: 'a cold',
  Flu: 'the flu',
};

/** "a cold", "the flu": the kind as a noun phrase inside a sentence. */
export function illnessNoun(label: string): string {
  return NOUNS[label] ?? label.toLowerCase();
}

/** "cold", "flu": the kind alone, as the status line says it. */
export function illnessShort(label: string): string {
  return label.toLowerCase();
}

/** "has a cold": the roster tooltip's second half. */
export function hasIllness(label: string): string {
  return `has ${illnessNoun(label)}`;
}

/**
 * The simulation's own mood row for the ill housemate, "Has a cold". It is
 * the label the simulation authors (`mood_label` in content/tuning.toml), so
 * the Overview finds that row by it and words it as `illnessRow`.
 */
export function simulationMoodRow(label: string): string {
  const text = hasIllness(label);
  return text.charAt(0).toUpperCase() + text.slice(1);
}

const STAGE_WORDS: Readonly<Record<IllnessStage, string>> = {
  worsening: 'getting worse',
  peak: 'at its worst',
  easing: 'easing',
};

/** The Overview's one illness row: "Cold, day 3, at its worst". `daysSoFar` is 0 on the first day. */
export function illnessRow(label: string, daysSoFar: number, stage: IllnessStage): string {
  return `${label}, day ${daysSoFar + 1}, ${STAGE_WORDS[stage]}`;
}

/** The dock's illness status, after the activity: "Ill: cold". */
export function illnessStatus(label: string): string {
  return `Ill: ${illnessShort(label)}`;
}

/**
 * A roster button's tooltip and accessible name, or null when it needs
 * none: "Bill has a cold", "Bill is in danger" and "Bill is in danger and
 * has a cold".
 */
export function rosterLabel(name: string, inDanger: boolean, illness: string | null): string | null {
  if (inDanger && illness !== null) return `${name} is in danger and ${hasIllness(illness)}`;
  if (inDanger) return `${name} is in danger`;
  if (illness !== null) return `${name} ${hasIllness(illness)}`;
  return null;
}

/** The warning box's heading when more than one housemate is in danger. */
export const WARNING_HEADING = 'These Sims will die if a need stays empty:';

/** The warning box's close button, as its accessible name. */
export const CLOSE_WARNINGS = 'Close warnings';

/** The close button's visible mark: a multiplication sign. */
export const CLOSE_WARNINGS_MARK = '×';

/** "hunger" or "hunger and energy": the empty needs as a phrase. */
function needPhrase(needs: readonly string[], joiner: string): string {
  return needs.join(` ${joiner} `);
}

/** One row of a box that lists several housemates: "Bill: hunger". */
export function warningRow(name: string, needs: readonly string[]): string {
  return `${name}: ${needPhrase(needs, 'and')}`;
}

/**
 * What a pressable row adds to its accessible name, as its description. The
 * name is the visible words, so a voice command naming them works. With
 * several housemates listed the row's words are short, "Casey: hunger and
 * energy", so the description carries the full sentence as well:
 * "Casey's hunger and energy are empty. Selects Casey." A lone warning
 * already shows its whole sentence, so its description is only
 * "Selects Bill."
 */
export function selectWarningHint(name: string, sentence: string | null): string {
  // The simulation's own sentence already ends with a period.
  return sentence === null ? `Selects ${name}.` : `${sentence.replace(/\.+$/, '')}. Selects ${name}.`;
}

/**
 * What the screen reader hears when the set of warnings changes: the lone
 * sentence, or the heading and each row, such as "These Sims will die if a
 * need stays empty: Bill: hunger; Casey: hunger and energy".
 */
export function warningAnnouncement(sentences: readonly string[], rows: readonly string[]): string {
  return rows.length > 1 ? `${WARNING_HEADING} ${rows.join('; ')}` : sentences[0] ?? '';
}

/** The sentence a row says for a housemate whose empty needs are `needs`, as the simulation words it. */
export function emptyNeedsSentence(name: string, needs: readonly string[]): string {
  return needs.length > 1
    ? `${name}'s ${needPhrase(needs, 'and')} are empty`
    : `${name}'s ${needs[0]} is empty`;
}

/** The dock's danger status: "Will die if hunger stays empty". */
export function dangerStatus(needs: readonly string[]): string {
  return `Will die if ${needPhrase(needs, 'or')} stays empty`;
}

/**
 * The deadly needs that are empty, lower case, in `DEADLY_NEEDS` order. The
 * bridge names needs in lower case ("hunger"), the need bars in capitals. The
 * simulation's warning exists only while hunger or energy is exactly empty,
 * so this reads the same levels instead of taking the sentence apart. An
 * empty answer means the levels no longer agree with the warning, and the
 * caller falls back to the sentence.
 */
export function emptyDeadlyNeeds(levels: ArrayLike<number>, names: readonly string[]): string[] {
  const lower = names.map((name) => name.toLowerCase());
  const empty: string[] = [];
  for (const need of DEADLY_NEEDS) {
    const index = lower.indexOf(need);
    if (index >= 0 && levels[index] === 0) empty.push(need);
  }
  return empty;
}

/** Critical needs with the empty deadly ones left out; the warning or the danger status names those. */
export function criticalWithout(critical: readonly string[], emptyNeeds: readonly string[]): string[] {
  return critical.filter((name) => !emptyNeeds.includes(name.toLowerCase()));
}

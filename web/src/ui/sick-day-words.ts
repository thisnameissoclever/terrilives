import type { GoEstimate } from './sick-day-estimates.js';

// Every sick-day string the shell shows (illness slice 2), in one place for
// the owner's review beside a running build (docs/player-visible-strings.md,
// lesson L58). These are the wording of the owner-approved mockups
// (`.local-build/mockups/illness-slice-2/index.md`); nothing here is approved
// release copy. A sick day's cause is always named beside its cost: the Sim
// is ill, or was too ill when the shift started, so no line reads as though
// an action next to it caused the sick day.

/** One part of a line: plain text, or a figure drawn semibold. */
export type Run = string | { readonly strong: string };
export type Runs = readonly Run[];

/** A semibold figure or label. */
const strong = (text: string): Run => ({ strong: text });

/** The line's plain text, as a screen reader and a test read it. */
export function runsText(runs: Runs): string {
  return runs.map(run => (typeof run === 'string' ? run : run.strong)).join('');
}

/** Only "about" is joined to the figure after it, so "about 32" never splits across lines. */
const NBSP = ' ';
const about = (figure: string): Runs => [`about${NBSP}`, strong(figure)];

const OFF = "off the shift's score";
/** `about 32 off the shift's score`, the figure semibold. */
const offScore = (points: number): Runs => [...about(String(points)), ` ${OFF}`];
const FOR_ARRIVING_LATE = 'for arriving late';

/**
 * What the sick day's cause is, for the lines that name it. While the Sim is
 * ill the illness is always known. Once it has ended, the kind is known only
 * if the caller can read it; otherwise the clause naming it is left out, as
 * the Log does for an unknown kind.
 */
export type SickDayCause =
  | { readonly name: string; readonly recovered: false; readonly illness: string }
  | { readonly name: string; readonly recovered: true; readonly illness: string | null };

const withIllness = (illness: string | null): string => (illness === null ? '' : ` with ${illness}`);

/** The reason in a sentence: `Tim has the flu`, or once recovered `Tim was too ill with the flu when the shift started`. */
function causeClause(cause: SickDayCause): string {
  return cause.recovered
    ? `${cause.name} was too ill${withIllness(cause.illness)} when the shift started`
    : `${cause.name} has ${cause.illness}`;
}

/**
 * The Go to work box's headline while the worker is kept home: the shift's
 * end, the cause and the cost of staying home. While ill, `Sick day until
 * 14:00, with the flu: no pay and about 32 off the shift's score.` Once the
 * illness has ended, the cause is its own clause.
 */
export function sickDayHeadline(end: string, cause: SickDayCause, stayPoints: number): string {
  const cost = `no pay and about${NBSP}${stayPoints} ${OFF}.`;
  if (cause.recovered) {
    return `Sick day until ${end}: ${cause.name} was too ill${withIllness(cause.illness)} when the shift started. ${capital(cost)}`;
  }
  return `Sick day until ${end}, with ${cause.illness}: ${cost}`;
}

/** The box's headline when the figures cannot be read: the shift's end alone. */
export function sickDayEnd(end: string): string {
  return `Sick day until ${end}.`;
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** What sending a worker now gains and costs: `about $98 pay and about 16 off the shift's score for arriving late`. */
function gains(go: GoEstimate): Runs {
  return go.points > 0
    ? [...about(`$${go.dollars}`), ' pay and ', ...offScore(go.points), ` ${FOR_ARRIVING_LATE}`]
    : [...about(`$${go.dollars}`), ` pay and nothing ${OFF}`];
}

const arrives = (clock: string): Runs => ['arrives ', ...about(clock)];

/** The Go to work line, with its label for a wide box and without it for a phone, where the button sits right below. */
export interface ChoiceLine {
  readonly wide: Runs;
  readonly narrow: Runs;
}

export const GO_TO_WORK_LABEL_COLON = 'Go to work:';

/** `Go to work: arrives about 09:38 if sent now; about $98 pay and about 16 off the shift's score for arriving late.` */
export function goLine(go: GoEstimate, arrivalClock: string): ChoiceLine {
  const line: Runs = [...arrives(arrivalClock), ' if sent now; ', ...gains(go), '.'];
  const [first, ...rest] = line;
  return {
    wide: [strong(GO_TO_WORK_LABEL_COLON), ' ', ...line],
    narrow: [capital(typeof first === 'string' ? first : first.strong), ...rest],
  };
}

/** The reason Go to work is disabled: the walk would end after the shift. */
export function tooLateLine(name: string, arrivalClock: string): ChoiceLine {
  const line: Runs = [`If sent now, ${name} would arrive at work `, ...about(arrivalClock), ', after the shift ends.'];
  return { wide: line, narrow: line };
}

/** The box line while the worker walks to work on a sick day, with what Cancel's walk would cost. */
export function onTheWayLine(go: GoEstimate, arrivalClock: string, cause: SickDayCause): Runs {
  if (go.arrivesInTime) return ['On the way to work: ', ...arrives(arrivalClock), '; ', ...gains(go), '.'];
  return ['On the way to work: arrives ', ...about(arrivalClock), `, after the shift ends. ${causeClause(cause)}, so the shift stays a sick day.`];
}

/** `Last shift: sick day with the flu. Base performance 64.2; the weekly review takes 32.1 off the shift's score. Earned $0.00.` */
export function settledSickDayLine(illness: string | null, base: number, score: number): string {
  const tenth = (value: number): string => value.toFixed(1);
  return `Last shift: sick day${withIllness(illness)}. Base performance ${tenth(base)}; `
    + `the weekly review takes ${tenth(base - score)} ${OFF}. Earned $0.00.`;
}

/** The dock status after the illness status, for the whole sick day. */
export const SICK_DAY_STATUS = 'Sick day';

/**
 * One worker on a sick day, in the work-conflict dialog: Cancel keeps the
 * walk going, Proceed gives the order. Cancel is null while the walk cannot
 * be estimated, so no figure is invented.
 */
export interface SickDayOrderLines {
  readonly cancel: Runs | null;
  readonly proceed: Runs;
}

/** What Cancel would cost: the walk's estimate and the time of day it ends. */
export interface CancelEstimate {
  readonly go: GoEstimate;
  readonly arrival: string;
}

/**
 * `label` is the order's own label, as it ships, or null when the bridge
 * cannot name the order (a chore or the dishes), which reads as staying home.
 */
export function sickDayOrderLines(
  cause: SickDayCause, cancel: CancelEstimate | null, label: string | null, stayPoints: number,
): SickDayOrderLines {
  const { name } = cause;
  const stays = `, so the shift stays a sick day: no pay and `;
  let cancelLine: Runs | null = null;
  if (cancel !== null) {
    cancelLine = cancel.go.arrivesInTime
      ? [strong('Cancel:'), ` ${name} keeps going to work and `, ...arrives(cancel.arrival), '; ', ...gains(cancel.go), '.']
      : [strong('Cancel:'), ` ${name} keeps going to work but would arrive `, ...about(cancel.arrival),
        `, after the shift ends. ${causeClause(cause)}${stays}`, ...offScore(stayPoints), '.'];
  }
  const order = label === null ? `${name} stays home instead.` : `${name} does "${label}" instead.`;
  const proceed: Runs = [strong('Proceed:'), ` ${order} ${causeClause(cause)}${stays}`, ...offScore(stayPoints), '.'];
  return { cancel: cancelLine, proceed };
}

/** The admin panel's Give flu button and its note while illness is off. */
export const adminGiveFlu = (name: string): string => `Give ${name} the flu`;
export const ADMIN_ILLNESS_OFF = 'Illness is off in Options.';

import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { GoToWorkEstimate, SickDayStatus } from '../src/bridge.js';
import { sickDayLinesFor, type SickDayOrderSource } from '../src/ui/sick-day-orders.js';
import { runsText, sickDayOrderLines, type Runs } from '../src/ui/sick-day-words.js';
import { FakeDocument, type FakeNode } from './helpers/fake-dom.js';
import {
  WorkOrderConfirmation, formatWorkConflict, formatWorkConflictRuns, showWorkConflictDialog,
  type WorkConflict, type WorkConflictPerson, type WorkConflictSource, type WorkConflictView,
} from '../src/ui/work-order-confirmation.js';

// The work-conflict dialog for a worker on a sick day (illness slice 2):
// pages 06 and 17 of the approved mockups, the mixed dialog the decisions
// record as [Q16], and the shipped dialog, which must not change.

const DAY = 1440;
const at = (day: number, hh: number, mm: number) => (day - 1) * DAY + hh * 60 + mm;
const plain = (runs: Runs): string => runsText(runs).replace(/ /g, ' ');

const SHIPPED_RULES = 'After two missed hours, performance loses ten points per further hour. Missing the entire shift gives zero pay and a zero shift score. Work can resume before the original shift ends; the shift will not be extended.';

const person = (entity: number, name: string, remaining = 290, total = 480): WorkConflictPerson =>
  ({ entity, name, phase: 'outbound', remainingMinutes: remaining, totalMinutes: total });
const conflict = (...people: WorkConflictPerson[]): WorkConflict => ({ token: '17', people });
const TIM_CAUSE = { name: 'Tim', recovered: false, illness: 'the flu' } as const;
const timLines = (stay = 31) => sickDayOrderLines(
  TIM_CAUSE, { go: { arrivesInTime: true, points: 34, dollars: 59 }, arrival: '11:24' }, 'Grab a snack', stay);

describe('formatWorkConflict', () => {
  it('is the shipped message, unchanged, when nobody is on a sick day', () => {
    expect(formatWorkConflict(conflict(person(7, 'Terri', 90, 480)))).toBe(
      `Terri: 1.5 of 8 shift hours remaining.\n\nThis order delays or interrupts work. Pay and shift rewards depend on time worked. ${SHIPPED_RULES}`);
    expect(formatWorkConflict(conflict(person(7, 'Terri', 90, 480), person(8, 'Sam', 60, 480)))).toBe(
      `Terri: 1.5 of 8 shift hours remaining.\nSam: 1 of 8 shift hours remaining.\n\nThis order delays or interrupts work. Pay and shift rewards depend on time worked. ${SHIPPED_RULES}`);
  });

  it('page 06: a worker on a sick day gets only their own Cancel and Proceed lines', () => {
    const text = plain(formatWorkConflictRuns(conflict({ ...person(7, 'Tim'), sickDay: timLines() })));
    expect(text).toBe([
      'This order delays or interrupts work.',
      "Cancel: Tim keeps going to work and arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.",
      "Proceed: Tim does \"Grab a snack\" instead. Tim has the flu, so the shift stays a sick day: no pay and about 31 off the shift's score.",
    ].join('\n\n'));
    expect(text, 'no hours line, no pay rule, no zero-score rule').not.toMatch(/shift hours remaining|Pay and shift rewards|zero/);
  });

  it('draws Cancel, Proceed and their figures semibold', () => {
    const runs = formatWorkConflictRuns(conflict({ ...person(7, 'Tim'), sickDay: timLines() }));
    expect(runs.flatMap(run => (typeof run === 'string' ? [] : [run.strong]))).toEqual(
      ['Cancel:', '11:24', '$59', '34', 'Proceed:', '31']);
  });

  it('[Q16]: scopes the shipped rules to the well workers by name, ahead of the sick-day lines', () => {
    const text = plain(formatWorkConflictRuns(conflict(person(8, 'Casey', 360, 480), { ...person(7, 'Tim'), sickDay: timLines() })));
    expect(text).toBe([
      'Casey: 6 of 8 shift hours remaining.',
      'This order delays or interrupts work.',
      `For Casey: pay and shift rewards depend on time worked. ${SHIPPED_RULES}`,
      "Cancel: Tim keeps going to work and arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.",
      "Proceed: Tim does \"Grab a snack\" instead. Tim has the flu, so the shift stays a sick day: no pay and about 31 off the shift's score.",
    ].join('\n\n'));
  });

  it('lists the well workers with "and" for two and an Oxford comma for three or more', () => {
    const sick = { ...person(7, 'Tim'), sickDay: timLines() };
    const names = (...well: string[]) => plain(formatWorkConflictRuns(conflict(...well.map((name, i) => person(10 + i, name)), sick)))
      .match(/For ([^:]+):/)![1];
    expect(names('Casey')).toBe('Casey');
    expect(names('Casey', 'Sam')).toBe('Casey and Sam');
    expect(names('Casey', 'Sam', 'Ada')).toBe('Casey, Sam, and Ada');
  });

  it('gives each sick-day worker their own pair, a blank line apart', () => {
    const second = { ...person(9, 'Bill'), sickDay: sickDayOrderLines({ name: 'Bill', recovered: true, illness: 'a cold' }, null, 'Grab a snack', 28) };
    const text = plain(formatWorkConflictRuns(conflict({ ...person(7, 'Tim'), sickDay: timLines() }, second)));
    expect(text).toContain('\n\nProceed: Tim does');
    expect(text.endsWith(
      "\n\nProceed: Bill does \"Grab a snack\" instead. Bill was too ill with a cold when the shift started, so the shift stays a sick day: no pay and about 28 off the shift's score.")).toBe(true);
    expect(text, 'no Cancel for Bill while his walk is not estimated').not.toContain('Cancel: Bill');
  });
});

describe('WorkOrderConfirmation', () => {
  function harness(sickDayLines: WorkConflictSource['sickDayLines']) {
    const shown: WorkConflict[] = [];
    const asked: [number, string | null][] = [];
    const source: WorkConflictSource = {
      workConflictsOf: () => conflict(person(7, 'Tim')),
      ...(sickDayLines === undefined ? {} : { sickDayLines: (entity, label) => { asked.push([entity, label]); return sickDayLines(entity, label); } }),
    };
    const view: WorkConflictView = { show: c => { shown.push(c); }, close() {}, returnFocus() {} };
    const confirmation = new WorkOrderConfirmation(source, { suspend() {}, resume() {} }, view);
    return { confirmation, shown, asked };
  }

  it('passes the order label to the sick-day lines and shows them with the conflict', () => {
    const { confirmation, shown, asked } = harness((_entity, label) =>
      label === null ? null : sickDayOrderLines(TIM_CAUSE, null, label, 31));
    expect(confirmation.request([7], () => true, 'Grab a snack')).toBe(true);
    expect(asked).toEqual([[7, 'Grab a snack']]);
    expect(plain(shown[0].people[0].sickDay!.proceed)).toContain('Tim does "Grab a snack" instead.');
    expect(shown[0].token, 'the approval token is the simulation\'s, untouched').toBe('17');
  });

  it('shows the shipped message for a worker with no sick-day lines, and when nothing reads them', () => {
    for (const lines of [() => null, undefined]) {
      const { confirmation, shown } = harness(lines);
      confirmation.request([7], () => true, 'Grab a snack');
      expect(shown[0].people[0].sickDay).toBeUndefined();
    }
  });
});

describe('sickDayLinesFor', () => {
  const HOME: SickDayStatus = { state: 'home', startTick: at(39, 6, 0), endTick: at(39, 14, 0), kind: 1 };
  /** Page 06: expected at 11:24, $59 and 34 off, 31 off for staying home. */
  const PAGE_06: GoToWorkEstimate = { arrivalTick: at(39, 11, 24), payCents: 5925, latePoints: 34, stayHomePoints: 31 };

  const source = (overrides: Partial<SickDayOrderSource> = {}): SickDayOrderSource => ({
    sickDayOf: () => HOME, goToWorkEstimateOf: () => PAGE_06, illnessLabelOf: () => 'Flu',
    illnessKindLabel: () => 'Flu', simName: () => 'Tim', dayTicks: () => DAY, ...overrides,
  });

  it('page 06: the estimate gives Cancel 11:24, $59 and 34, and Proceed 31', () => {
    const lines = sickDayLinesFor(source(), 7, 'Grab a snack')!;
    expect(plain(lines.cancel!)).toBe(
      "Cancel: Tim keeps going to work and arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.");
    expect(plain(lines.proceed)).toBe(
      "Proceed: Tim does \"Grab a snack\" instead. Tim has the flu, so the shift stays a sick day: no pay and about 31 off the shift's score.");
  });

  it('page 17: once the illness has ended, Proceed says Tim was too ill with the flu when the shift started', () => {
    const lines = sickDayLinesFor(source({ illnessLabelOf: () => '',
      goToWorkEstimateOf: () => ({ arrivalTick: at(39, 10, 10), payCents: 8625, latePoints: 22, stayHomePoints: 33 }) }), 7, 'Grab a snack')!;
    expect(plain(lines.proceed)).toContain('Tim was too ill with the flu when the shift started, so the shift stays a sick day');
    expect(plain(lines.cancel!)).toContain('arrives about 10:10;');
  });

  it('W1: when the flu ends and a cold starts during the shift, Proceed says Tim was too ill with the flu', () => {
    const labels = (kind: number) => (kind === 1 ? 'Flu' : kind === 2 ? 'Cold' : null);
    const lines = sickDayLinesFor(source({ illnessOf: () => ({ kind: 2 }), illnessLabelOf: () => 'Cold', illnessKindLabel: labels }), 7, 'Grab a snack')!;
    expect(plain(lines.proceed)).toContain('Tim was too ill with the flu when the shift started, so the shift stays a sick day');
    const same = sickDayLinesFor(source({ illnessOf: () => ({ kind: 1 }), illnessLabelOf: () => 'Flu', illnessKindLabel: labels }), 7, 'Grab a snack')!;
    expect(plain(same.proceed)).toContain('Tim has the flu, so the shift stays a sick day');
  });

  it('words a Cancel whose walk would end after the shift, and a Proceed with no order label', () => {
    const lines = sickDayLinesFor(source({ goToWorkEstimateOf: () => ({ arrivalTick: at(39, 14, 24), payCents: 0, latePoints: 31, stayHomePoints: 31 }) }), 7, null)!;
    expect(plain(lines.cancel!)).toContain('keeps going to work but would arrive about 14:24, after the shift ends.');
    expect(plain(lines.proceed)).toMatch(/^Proceed: Tim stays home instead\. Tim has the flu,/);
  });

  it('still gives the lines for a sick worker the player has sent: the mark stands on the way, and the dialog fires for that trip', () => {
    // work_conflicts skips only a worker kept home; a manual trip is not kept home, so the
    // dialog opens, and the sick-day mark (read as "home") stands until the first worked minute.
    const conflictFor = (entity: number) => conflict({ ...person(entity, 'Tim', 120, 480), sickDay: sickDayLinesFor(source(), entity, 'Grab a snack')! });
    const text = plain(formatWorkConflictRuns(conflictFor(7)));
    expect(text).toContain('Proceed: Tim does "Grab a snack" instead.');
    expect(text).not.toMatch(/shift hours remaining/);
  });

  it('is null for a worker not on a sick day, so the shipped sentences stay', () => {
    expect(sickDayLinesFor(source({ sickDayOf: () => null }), 7, 'Grab a snack')).toBeNull();
    expect(sickDayLinesFor(source({ sickDayOf: () => ({ state: 'settled', score: 32, base: 64, kind: 1 }) }), 7, 'Grab a snack')).toBeNull();
  });

  it('is null when the simulation gives no estimate, so the shipped sentences stay', () => {
    expect(sickDayLinesFor(source({ goToWorkEstimateOf: () => null }), 7, 'Grab a snack')).toBeNull();
    expect(sickDayLinesFor(source({ goToWorkEstimateOf: undefined }), 7, 'Grab a snack')).toBeNull();
  });
});

describe('the shell wiring', () => {
  const main = readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8');

  it('hands the dialog the order label and the sick-day lines, and draws the message with its semibold parts', () => {
    expect(main).toContain('sim.setOrderGate((participants, submit, label) => workConfirmation.request(participants, submit, label));');
    expect(main).toContain('sickDayLines: (entity, label) => sickDayLinesFor(sim, entity, label)');
    expect(main).toContain('showWorkConflictDialog(document, { dialog: workDialog, message: workMessage }, conflict)');
  });

  it('gives the dock its Sick day status node', () => {
    expect(main).toContain("document.getElementById('dock-sick-day')");
    expect(main).toContain('sickDay: dockSickDay');
  });
});

describe('the work-conflict dialog on a page', () => {
  function page() {
    const fake = new FakeDocument();
    const dialog = fake.createElement('dialog');
    const heading = fake.createElement('h2');
    const message = fake.createElement('p');
    dialog.append(heading, message);
    fake.body.append(dialog);
    const show = (conflict: WorkConflict) => showWorkConflictDialog(
      fake as unknown as Document, { dialog: dialog as unknown as HTMLDialogElement, message: message as unknown as HTMLElement }, conflict);
    return { fake, dialog, heading, message, show };
  }
  const text = (node: FakeNode) => node.textContent.replace(/ /g, ' ');

  it('opens modally with the message drawn from its runs and focus on the heading', () => {
    const { fake, dialog, heading, message, show } = page();
    show(conflict({ ...person(7, 'Tim'), sickDay: timLines() }));
    expect(dialog.open).toBe(true);
    expect(fake.activeElement).toBe(heading);
    expect(text(message)).toContain('Proceed: Tim does "Grab a snack" instead.');
    expect(message.querySelectorAll('strong').map(node => node.textContent)).toEqual(['Cancel:', '11:24', '$59', '34', 'Proceed:', '31']);
  });

  it('sets bold only from marked runs: a name with markup or asterisks becomes plain text', () => {
    const { message, show } = page();
    show(conflict({ ...person(7, '<b>**Tim**</b>'), sickDay: timLines() }));
    expect(message.querySelectorAll('strong').map(node => node.textContent)).toEqual(['Cancel:', '11:24', '$59', '34', 'Proceed:', '31']);
    expect(message.querySelector('b')).toBeNull();
  });

  it('draws the shipped message as one plain text node when nobody is on a sick day', () => {
    const { message, show } = page();
    show(conflict(person(7, 'Terri', 90, 480)));
    expect(message.querySelectorAll('strong')).toEqual([]);
    expect(text(message)).toContain('Terri: 1.5 of 8 shift hours remaining.');
  });
});

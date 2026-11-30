import { describe, expect, it } from 'vitest';
import {
  SICK_DAY_STATUS, goLine, onTheWayLine, runsText, settledSickDayLine, sickDayEnd, sickDayHeadline,
  sickDayOrderLines, tooLateLine, type Runs, type SickDayCause,
} from '../src/ui/sick-day-words.js';

// Every sick-day string of the approved mockups (illness slice 2), word for
// word. A no-break space joins "about" to its figure, so the lines are read
// here with it as an ordinary space; its place is pinned in one test.

const plain = (runs: Runs | string): string => (typeof runs === 'string' ? runs : runsText(runs)).replace(/ /g, ' ');
const strongs = (runs: Runs): string[] => runs.flatMap(run => (typeof run === 'string' ? [] : [run.strong]));

const ILL: SickDayCause = { name: 'Tim', recovered: false, illness: 'the flu' };
const RECOVERED: SickDayCause = { name: 'Tim', recovered: true, illness: 'the flu' };
const RECOVERED_UNKNOWN: SickDayCause = { name: 'Tim', recovered: true, illness: null };
const go = (points: number, dollars: number) => ({ arrivalMinutes: 0, arrivesInTime: true, points, dollars });

describe('the box headline', () => {
  it('names the end, the illness and the cost of staying home while the Sim is ill (page 01)', () => {
    expect(plain(sickDayHeadline('14:00', ILL, 32))).toBe("Sick day until 14:00, with the flu: no pay and about 32 off the shift's score.");
    expect(plain(sickDayHeadline('14:00', { ...ILL, illness: 'a cold' }, 31))).toContain('with a cold: no pay');
  });

  it('gives the cause as its own clause once the illness has ended (page 03)', () => {
    expect(plain(sickDayHeadline('14:00', RECOVERED, 33))).toBe(
      "Sick day until 14:00: Tim was too ill with the flu when the shift started. No pay and about 33 off the shift's score.");
  });

  it('leaves the illness clause out when the kind of a recovered Sim is not known', () => {
    expect(plain(sickDayHeadline('14:00', RECOVERED_UNKNOWN, 33))).toBe(
      "Sick day until 14:00: Tim was too ill when the shift started. No pay and about 33 off the shift's score.");
  });

  it('joins only "about" to its figure with a no-break space', () => {
    expect(sickDayHeadline('14:00', ILL, 32)).toContain('about 32 off the shift');
    expect(sickDayHeadline('14:00', ILL, 32)).not.toContain('score. ');
    expect(sickDayHeadline('14:00', ILL, 32).split(' ')).toHaveLength(2);
  });

  it('is the shift end alone when the figures cannot be read', () => {
    expect(sickDayEnd('14:00')).toBe('Sick day until 14:00.');
  });
});

describe('the Go to work line', () => {
  it('is labelled for a wide box and unlabelled for a phone (page 01)', () => {
    const line = goLine(go(16, 98), '09:38');
    expect(plain(line.wide)).toBe(
      "Go to work: arrives about 09:38 if sent now; about $98 pay and about 16 off the shift's score for arriving late.");
    expect(plain(line.narrow)).toBe(
      "Arrives about 09:38 if sent now; about $98 pay and about 16 off the shift's score for arriving late.");
    expect(strongs(line.wide)).toEqual(['Go to work:', '09:38', '$98', '16']);
    expect(strongs(line.narrow)).toEqual(['09:38', '$98', '16']);
  });

  it('says nothing is lost, without "for arriving late", when the walk ends within the first two missed hours', () => {
    expect(plain(goLine(go(0, 165), '06:40').wide)).toBe(
      "Go to work: arrives about 06:40 if sent now; about $165 pay and nothing off the shift's score.");
  });

  it('names the Sim and the arrival when the walk would end after the shift (page 16)', () => {
    const line = tooLateLine('Tim', '14:24');
    expect(plain(line.wide)).toBe('If sent now, Tim would arrive at work about 14:24, after the shift ends.');
    expect(line.narrow).toBe(line.wide);
  });
});

describe('on the way to work', () => {
  it('gives the arrival and what it would cost (page 07)', () => {
    expect(plain(onTheWayLine(go(34, 59), '11:24', ILL))).toBe(
      "On the way to work: arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.");
  });

  it('names the cause when the walk would end after the shift, ill or recovered', () => {
    const late = { arrivalMinutes: 504, arrivesInTime: false, points: 0, dollars: 0 };
    expect(plain(onTheWayLine(late, '14:24', ILL))).toBe(
      'On the way to work: arrives about 14:24, after the shift ends. Tim has the flu, so the shift stays a sick day.');
    expect(plain(onTheWayLine(late, '14:24', RECOVERED))).toBe(
      'On the way to work: arrives about 14:24, after the shift ends. Tim was too ill with the flu when the shift started, so the shift stays a sick day.');
  });
});

describe('the settled sick day', () => {
  it('names the illness, the base and what the weekly review takes off (page 04)', () => {
    expect(settledSickDayLine('the flu', 64.2, 32.1)).toBe(
      "Last shift: sick day with the flu. Base performance 64.2; the weekly review takes 32.1 off the shift's score. Earned $0.00.");
  });

  it('shows the take at a share of 0.4 (page T2)', () => {
    expect(settledSickDayLine('the flu', 64.2, 25.68)).toContain('takes 38.5 off');
  });

  it('drops the illness when it is not known', () => {
    expect(settledSickDayLine(null, 64.2, 32.1)).toMatch(/^Last shift: sick day\. Base performance 64\.2;/);
  });
});

describe('the work-conflict dialog lines', () => {
  const cancelFor = (points: number, dollars: number) => ({ go: go(points, dollars), arrival: '11:24' });

  it('gives Cancel and Proceed, naming the order and the illness (page 06)', () => {
    const lines = sickDayOrderLines(ILL, cancelFor(34, 59), 'Grab a snack', 31);
    expect(plain(lines.cancel!)).toBe(
      "Cancel: Tim keeps going to work and arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.");
    expect(plain(lines.proceed)).toBe(
      "Proceed: Tim does \"Grab a snack\" instead. Tim has the flu, so the shift stays a sick day: no pay and about 31 off the shift's score.");
    expect(strongs(lines.cancel!)).toEqual(['Cancel:', '11:24', '$59', '34']);
    expect(strongs(lines.proceed)).toEqual(['Proceed:', '31']);
  });

  it('says the Sim was too ill when the shift started once the illness has ended (page 17)', () => {
    const lines = sickDayOrderLines(RECOVERED, { go: go(22, 86), arrival: '10:10' }, 'Grab a snack', 33);
    expect(plain(lines.proceed)).toBe(
      "Proceed: Tim does \"Grab a snack\" instead. Tim was too ill with the flu when the shift started, so the shift stays a sick day: no pay and about 33 off the shift's score.");
    expect(plain(lines.cancel!)).toContain('about 22 off the shift');
  });

  it('words a Cancel that would arrive after the shift ends, ill and recovered', () => {
    const late = { go: { arrivalMinutes: 504, arrivesInTime: false, points: 0, dollars: 0 }, arrival: '14:24' };
    expect(plain(sickDayOrderLines(ILL, late, 'Grab a snack', 31).cancel!)).toBe(
      "Cancel: Tim keeps going to work but would arrive about 14:24, after the shift ends. Tim has the flu, so the shift stays a sick day: no pay and about 31 off the shift's score.");
    expect(plain(sickDayOrderLines(RECOVERED, late, 'Grab a snack', 33).cancel!)).toBe(
      "Cancel: Tim keeps going to work but would arrive about 14:24, after the shift ends. Tim was too ill with the flu when the shift started, so the shift stays a sick day: no pay and about 33 off the shift's score.");
  });

  it('leaves Cancel out while the walk cannot be estimated, rather than invent a figure', () => {
    const lines = sickDayOrderLines(ILL, null, 'Grab a snack', 31);
    expect(lines.cancel).toBeNull();
    expect(plain(lines.proceed)).toContain('about 31 off the shift');
  });

  it('does not name an order whose label the bridge cannot give', () => {
    expect(plain(sickDayOrderLines(ILL, null, null, 31).proceed)).toMatch(/^Proceed: Tim does this order instead\. Tim has the flu,/);
  });
});

it('shows the dock status as Sick day', () => {
  expect(SICK_DAY_STATUS).toBe('Sick day');
});

import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type {
  CareerFactors, CareerReport, CareerWeek, GoToWorkStatus, SickDayStatus,
} from '../src/bridge.js';
import {
  CareerPanel, careerJobView, careerWorkView, createCareerPanelSurface,
  type CareerPanelSource, type CareerPanelState, type CareerWorkView, type SickDayFacts,
} from '../src/ui/career-panel.js';
import { FakeDocument, type FakeNode } from './helpers/fake-dom.js';

// The Career tab's sick-day box (illness slice 2), against the figures of the
// approved mockups (`.local-build/mockups/illness-slice-2/index.md`): pages 01,
// 03, 04, 07 and 16, and the tuning check T1. Day 1 is a Monday; Tim's day
// shift runs 06:00 to 14:00 for $180.

const DAY = 1440;
const at = (day: number, hh: number, mm: number) => (day - 1) * DAY + hh * 60 + mm;
const SCHEDULE = 'Day shift, Monday to Friday, 06:00 to 14:00';
const plain = (text: string) => text.replace(/ /g, ' ');

const context = (now: number, sick?: SickDayFacts) =>
  ({ now, dayTicks: DAY, weekday: 2, shiftKind: 0, schedule: SCHEDULE, ...(sick === undefined ? {} : { sick }) });
const facts = (overrides: Partial<SickDayFacts> = {}): SickDayFacts => ({
  name: 'Tim', illness: 'Flu', score: 63.4, share: 0.5, payCents: 18000, travelMinutes: 78,
  shift: { startTick: at(38, 6, 0), endTick: at(38, 14, 0) }, ...overrides,
});
const sickStatus = (day: number): GoToWorkStatus =>
  ({ state: 'sick', startTick: at(day, 6, 0), endTick: at(day, 14, 0), opensTick: at(day, 4, 0) });
const outbound: GoToWorkStatus = { state: 'outbound', startTick: null, endTick: null, opensTick: null };

describe('careerWorkView for a worker kept home sick', () => {
  it('page 01: the headline with the cost of staying home and the Go to work line', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 8, 20), facts()))!;
    expect(view).toMatchObject({ state: 'sick', enabled: true, late: true });
    expect(plain(view.text)).toBe("Sick day until 14:00, with the flu: no pay and about 32 off the shift's score.");
    expect(plain(view.note)).toBe(
      "Go to work: arrives about 09:38 if sent now; about $98 pay and about 16 off the shift's score for arriving late.");
    expect(view.sick?.choice?.narrow.length, 'a phone form with no label').toBeGreaterThan(0);
  });

  it('tuning check T1: a share of 0.4 changes the cost of staying home to 38 and nothing else', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 8, 20), facts({ share: 0.4 })))!;
    expect(plain(view.text)).toContain('about 38 off the shift');
    expect(plain(view.note)).toContain('about 16 off the shift');
  });

  it('page 03: the illness has ended, so the cause is its own clause, and the well pace gives 10:10', () => {
    const view = careerWorkView(sickStatus(40), context(at(40, 9, 30), facts({
      illness: '', score: 65.5, travelMinutes: 40, shift: { startTick: at(40, 6, 0), endTick: at(40, 14, 0) },
    })))!;
    expect(plain(view.text)).toBe(
      "Sick day until 14:00: Tim was too ill when the shift started. No pay and about 33 off the shift's score.");
    expect(plain(view.note)).toBe(
      "Go to work: arrives about 10:10 if sent now; about $86 pay and about 22 off the shift's score for arriving late.");
  });

  it('page 16: a walk that would end after the shift disables Go to work and gives the reason', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 12, 0), facts({ score: 61.88, travelMinutes: 144 })))!;
    expect(view.enabled).toBe(false);
    expect(plain(view.text)).toBe("Sick day until 14:00, with the flu: no pay and about 31 off the shift's score.");
    expect(plain(view.note)).toBe('If sent now, Tim would arrive at work about 14:24, after the shift ends.');
    expect(view.sick?.choice?.wide, 'one line at every width').toBe(view.sick?.choice?.narrow);
  });

  it('is the shift end alone, with the command on, when the figures cannot be read', () => {
    for (const unread of [{ score: null }, { share: null }]) {
      const view = careerWorkView(sickStatus(38), context(at(38, 8, 20), facts(unread)))!;
      expect(view).toMatchObject({ enabled: true, text: 'Sick day until 14:00.', note: '' });
      expect(view.sick?.choice).toBeNull();
    }
    expect(careerWorkView(sickStatus(38), context(at(38, 8, 20)))).toMatchObject({ enabled: true, text: 'Sick day until 14:00.' });
  });

  it('shows the headline alone, with the command on, while the simulation cannot say how long the walk is', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 8, 20), facts({ travelMinutes: null })))!;
    expect(view.enabled).toBe(true);
    expect(plain(view.text)).toContain('Sick day until 14:00, with the flu');
    expect(view.note).toBe('');
    expect(view.sick?.choice).toBeNull();
  });
});

describe('careerWorkView for a worker on the way to work on a sick day', () => {
  const walking = (overrides: Partial<SickDayFacts> = {}) => facts({
    score: 61.8, travelMinutes: 139, shift: { startTick: at(39, 6, 0), endTick: at(39, 14, 0) }, ...overrides,
  });

  it('page 07: one line with the arrival and its cost, and no note', () => {
    const view = careerWorkView(outbound, context(at(39, 9, 5), walking()))!;
    expect(view).toMatchObject({ state: 'outbound', enabled: false, late: false });
    expect(plain(view.text)).toBe(
      "On the way to work: arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.");
    expect(view.note).toBe('');
    expect(view.sick?.choice).toBeNull();
  });

  it('gives the same arrival five minutes later on the same walk', () => {
    const later = careerWorkView(outbound, context(at(39, 9, 10), walking({ travelMinutes: 134 })))!;
    expect(plain(later.text)).toContain('arrives about 11:24;');
  });

  it('is the shipped box when the worker is not on a sick day, or the walk cannot be estimated', () => {
    const shipped = { state: 'outbound', enabled: false, late: false, text: 'On the way to work.', note: SCHEDULE };
    expect(careerWorkView(outbound, context(at(39, 9, 5)))).toEqual(shipped);
    expect(careerWorkView(outbound, context(at(39, 9, 5), walking({ shift: null })))).toEqual(shipped);
    expect(careerWorkView(outbound, context(at(39, 9, 5), walking({ travelMinutes: null })))).toEqual(shipped);
  });

  it('says why the shift stays a sick day when the walk would end after it', () => {
    const view = careerWorkView(outbound, context(at(39, 12, 0), walking({ travelMinutes: 144 })))!;
    expect(plain(view.text)).toBe(
      'On the way to work: arrives about 14:24, after the shift ends. Tim has the flu, so the shift stays a sick day.');
  });
});

// The panel reads the worker's sick day and the walk, and hides the attendance line while the box shows.
describe('the Career panel with a worker on a sick day', () => {
  const REPORT: CareerReport = {
    path: 0, level: 0, levels: 4, pay: 180, payMin: 180, payMax: 225, shifts: 2, mean: 68.7, last: 64,
    poor: 0, good: 0, advanceWeeks: 2, jobSatisfaction: 0.55, warned: false, trend: 0, poorThreshold: 40, goodThreshold: 65,
  };
  const FACTORS: CareerFactors = { fit: 0.5, traitFit: 0.32, socialCapacity: 0.8, socialDemand: 0.3, mastery: 0.6, mood: 0.14 };

  function setup(overrides: Partial<{
    status: GoToWorkStatus; sickDay: SickDayStatus | null; now: number; illness: string;
    walk: ((entity: number) => number | null) | undefined; attendance: number[];
  }> = {}) {
    const state = {
      status: sickStatus(38), sickDay: { state: 'home', startTick: at(38, 6, 0), endTick: at(38, 14, 0) } as SickDayStatus | null,
      now: at(38, 8, 20), illness: 'Flu', attendance: [480, 300, 180, 72, 10, 62, 10625, 1],
      walk: ((): number | null => 78) as ((entity: number) => number | null) | undefined, walkCalls: 0, ...overrides,
    };
    const source = {
      selectedIndex: () => 7, dayTicks: () => DAY, careerOf: () => 'Office clerk',
      careerScheduleOf: () => ({ workingDays: 31, shiftStart: 360, shiftTicks: 480, kind: 0, index: 0 }),
      careerReport: () => REPORT, careerHistory: (): CareerWeek[] => [], careerFactors: () => FACTORS,
      careerInputHistory: () => [], careerLevelTitles: () => ['Office clerk'], careerLastShift: () => null,
      goToWorkStatus: () => state.status, goToWork: () => true, clockTick: () => state.now, weekdayIndex: () => 2,
      careerAttendanceOf: () => state.attendance, careerPathLabels: () => ['Office'], assignCareer: () => true,
      quitCareer: () => true, careerPathShifts: () => [], careerShiftsOf: () => [], assignCareerShift: () => true,
      changeShift: () => true, lastCareerResult: () => null, jobSearchOf: () => true, setJobSearch: () => true,
      sickDayOf: () => state.sickDay, sickDayScoreShare: () => 0.5, illnessLabelOf: () => state.illness, simName: () => 'Tim',
      ...(state.walk === undefined ? {} : {
        goToWorkWalkMinutesOf: (entity: number) => { state.walkCalls += 1; return state.walk!(entity); },
      }),
    } as unknown as CareerPanelSource;
    let shown: CareerPanelState | null = null;
    const panel = new CareerPanel(source, next => { shown = next; }, 1000, () => true);
    return { state, panel, shown: () => shown!, read: (ms: number, force = true) => { panel.update(ms, force); return shown!; } };
  }

  it('shows the sick-day box and hides the attendance line while it shows', () => {
    const { read } = setup();
    const job = read(0).job!;
    expect(plain(job.work!.text)).toContain('Sick day until 14:00, with the flu');
    expect(job.attendance, 'the box says what the line would').toBeNull();
  });

  it('reads the open shift pay, the score and the share the way the Career tab does', () => {
    const { read } = setup();
    // 62 + 10 x 0.14 = 63.4; half of it is 32 (31.7 rounded).
    expect(plain(read(0).job!.work!.text)).toContain('about 32 off the shift');
  });

  it('page 04: a settled sick day replaces the shipped missed-shift line, naming the illness while it lasts', () => {
    const { read } = setup({ status: { state: 'early', startTick: at(39, 6, 0), endTick: at(39, 14, 0), opensTick: at(39, 4, 0) },
      sickDay: { state: 'settled', score: 32.1, base: 64.2 } });
    expect(read(0).job!.attendance).toBe(
      "Last shift: sick day with the flu. Base performance 64.2; the weekly review takes 32.1 off the shift's score. Earned $0.00.");
  });

  it('leaves the clause out of a settled line once the person is well', () => {
    const { read } = setup({ status: { state: 'early', startTick: at(39, 6, 0), endTick: at(39, 14, 0), opensTick: at(39, 4, 0) },
      sickDay: { state: 'settled', score: 32.1, base: 64.2 }, illness: '' });
    expect(read(0).job!.attendance).toBe(
      "Last shift: sick day. Base performance 64.2; the weekly review takes 32.1 off the shift's score. Earned $0.00.");
  });

  it('keeps the shipped attendance line for a forfeited shift, which records no sick day', () => {
    const { read } = setup({ status: { state: 'early', startTick: at(40, 12, 0), endTick: at(40, 20, 0), opensTick: at(40, 10, 0) }, sickDay: null });
    expect(read(0).job!.attendance).toContain('Last shift: 300 of 480 scheduled minutes worked');
  });

  it('page 07: on the way with the shift still a sick day, shows the arrival in the box', () => {
    const { read } = setup({ status: outbound, now: at(38, 9, 5), walk: () => 139 });
    const work = read(0).job!.work!;
    expect(work.state).toBe('outbound');
    expect(plain(work.text)).toMatch(/^On the way to work: arrives about /);
    expect(read(0).job!.attendance).toBeNull();
  });

  it('shows the shipped on-the-way box and attendance line for a worker walking who is not on a sick day', () => {
    const { read } = setup({ status: outbound, sickDay: null });
    const job = read(0).job!;
    expect(job.work).toMatchObject({ text: 'On the way to work.', note: SCHEDULE });
    expect(job.attendance).toContain('Last shift:');
  });

  it('reads the walk at most once a game minute, however often the tab refreshes', () => {
    const { state, read } = setup();
    for (let i = 0; i < 5; i += 1) read(i * 100);
    expect(state.walkCalls, 'five refreshes inside one game minute').toBe(1);
    state.now += 1;
    read(600);
    read(700);
    expect(state.walkCalls, 'the clock moved a minute').toBe(2);
    state.status = outbound;
    read(800);
    expect(state.walkCalls, 'a new state is a new walk').toBe(3);
  });

  it('asks again after a load, even at the same minute', () => {
    const { state, panel, read } = setup();
    read(0);
    panel.resetAfterLoad();
    read(1);
    expect(state.walkCalls).toBe(2);
  });

  it('reads no walk for a worker who is not on a sick day', () => {
    const { state, read } = setup({ status: { state: 'late', startTick: at(38, 6, 0), endTick: at(38, 14, 0), opensTick: at(38, 4, 0) }, sickDay: null });
    read(0);
    expect(state.walkCalls).toBe(0);
  });

  it('shows the box without a walk while the simulation offers no walk read', () => {
    const { read } = setup({ walk: undefined });
    const work = read(0).job!.work!;
    expect(work.enabled).toBe(true);
    expect(work.note).toBe('');
    expect(plain(work.text)).toContain('about 32 off the shift');
  });
});

describe('the sick-day box on the page', () => {
  function surface() {
    const fake = new FakeDocument();
    const section = fake.createElement('section');
    const empty = fake.createElement('p');
    const content = fake.createElement('div');
    section.append(empty, content);
    fake.body.append(section);
    const render = createCareerPanelSurface(fake as unknown as Document, {
      section: section as unknown as HTMLElement, empty: empty as unknown as HTMLElement, content: content as unknown as HTMLElement,
    }, { choose() {}, assign() {}, quit() {}, setJobSearch() {}, goToWork() {} });
    const report: CareerReport = {
      path: 0, level: 0, levels: 4, pay: 180, payMin: 180, payMax: 225, shifts: 2, mean: 68.7, last: 64,
      poor: 0, good: 0, advanceWeeks: 2, jobSatisfaction: 0.55, warned: false, trend: 0, poorThreshold: 40, goodThreshold: 65,
    };
    const draw = (work: CareerWorkView | null, attendance: string | null = null) => render({
      agent: 7, unavailable: false, paths: ['Office'], choice: null, pending: false, status: '', jobSearch: true,
      job: { ...careerJobView('Office clerk', 'Office', SCHEDULE, report, null, []), work, attendance },
    });
    return { content, draw, box: () => content.querySelector('.career-work')! };
  }
  const sick = (): CareerWorkView => careerWorkView(sickStatus(38), context(at(38, 8, 20), facts()))!;
  const text = (node: FakeNode | null) => (node?.textContent ?? '').replace(/ /g, ' ');

  it('draws the headline in the warning style and the Go line as one choice with a wide and a phone form', () => {
    const { draw, box } = surface();
    draw(sick());
    expect(box().classes()).toEqual(['career-work', 'career-work-sick-day']);
    const headline = box().querySelector('.career-work-text')!;
    expect(headline.classes()).toContain('career-work-late');
    expect(text(headline)).toContain('with the flu: no pay and about 32 off');
    expect(headline.querySelectorAll('strong').map(node => node.textContent), 'the cost in the headline is plain text').toEqual([]);
    const note = box().querySelector('.career-work-note')!;
    expect(note.classes()).toContain('career-work-choices');
    expect(note.hidden).toBe(false);
    const wide = note.querySelector('.career-work-choice-wide')!;
    const narrow = note.querySelector('.career-work-choice-narrow')!;
    expect(wide.querySelectorAll('strong').map(node => text(node))).toEqual(['Go to work:', '09:38', '$98', '16']);
    expect(text(narrow)).toMatch(/^Arrives about 09:38 if sent now;/);
    expect(narrow.querySelectorAll('strong').map(node => text(node))).toEqual(['09:38', '$98', '16']);
  });

  it('draws the reason as one line with no phone form', () => {
    const { draw, box } = surface();
    draw(careerWorkView(sickStatus(38), context(at(38, 12, 0), facts({ travelMinutes: 144 })))!);
    expect(box().querySelector('.career-work-choice-wide')).toBeNull();
    expect(text(box().querySelector('.career-work-choice'))).toBe('If sent now, Tim would arrive at work about 14:24, after the shift ends.');
    expect((box().querySelector('button') as unknown as { disabled: boolean }).disabled).toBe(true);
  });

  it('draws the on-the-way line as the box text with the note hidden, and the button off', () => {
    const { draw, box } = surface();
    draw(careerWorkView(outbound, context(at(39, 9, 5), facts({
      score: 61.8, travelMinutes: 139, shift: { startTick: at(39, 6, 0), endTick: at(39, 14, 0) },
    })))!);
    expect(box().classes()).toContain('career-work-sick-day');
    expect(box().querySelector('.career-work-text')!.classes()).not.toContain('career-work-late');
    expect(box().querySelector('.career-work-text')!.querySelectorAll('strong').map(node => text(node))).toEqual(['11:24', '$59', '34']);
    expect(box().querySelector('.career-work-note')!.hidden).toBe(true);
    expect((box().querySelector('button') as unknown as { disabled: boolean }).disabled).toBe(true);
  });

  it('keeps the same nodes on a refresh with nothing changed, so a screen reader hears no repeat', () => {
    const { draw, box } = surface();
    draw(sick());
    const choice = box().querySelector('.career-work-choice');
    const headline = box().querySelector('.career-work-text')!.nodes[0];
    draw(sick());
    expect(box().querySelector('.career-work-choice')).toBe(choice);
    expect(box().querySelector('.career-work-text')!.nodes[0]).toBe(headline);
  });

  it('goes back to the shipped box, with no stray parts, when the worker is no longer on a sick day', () => {
    const { draw, box } = surface();
    draw(sick());
    draw({ state: 'atWork', enabled: false, late: false, text: 'At work until 14:00.', note: SCHEDULE });
    expect(box().classes()).toEqual(['career-work']);
    expect(box().querySelector('.career-work-text')!.textContent).toBe('At work until 14:00.');
    expect(box().querySelector('.career-work-text')!.nodes).toHaveLength(0);
    const note = box().querySelector('.career-work-note')!;
    expect(note.classes()).toEqual(['career-work-note']);
    expect(note.hidden).toBe(false);
    expect(note.textContent).toBe(SCHEDULE);
    expect(note.nodes).toHaveLength(0);
  });

  it('hides the attendance line while the box shows, and shows it again afterwards', () => {
    const { draw, content } = surface();
    draw(sick(), null);
    expect(content.querySelector('.career-attendance')!.hidden).toBe(true);
    draw(null, 'Last shift: sick day. Earned $0.00.');
    expect(content.querySelector('.career-attendance')!.hidden).toBe(false);
  });
});

// The page's styles for the box, the dock status and the admin note, which the mockups' proposal stylesheet held.
describe('the sick-day styles', () => {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  const dockCss = readFileSync(new URL('../src/ui/household-status.css', import.meta.url), 'utf8');
  const adminCss = readFileSync(new URL('../src/ui/admin-panel.css', import.meta.url), 'utf8');

  it('shows the labelled Go line on a wide box and the unlabelled one at the compact HUD breakpoint', () => {
    expect(html).toContain('#sim-career .career-work-choice-narrow { display: none; }');
    const phone = html.slice(html.indexOf('@media (max-width: 600px) {', html.indexOf('.career-work-choice-narrow')));
    expect(phone.slice(0, 700)).toContain('.career-work-choice-wide { display: none; }');
    expect(phone.slice(0, 700)).toContain('.career-work-choice-narrow { display: inline; }');
    expect(phone.slice(0, 900)).toContain('min-height: 44px');
  });

  it('draws the Sick day status like the illness status, with its own bar and no icon', () => {
    expect(dockCss).toContain('#sim-dock #dock-sick-day::before');
    expect(dockCss).toContain('#dock-sick-day { color: #f0c36b; }');
  });

  it('puts the admin note on its own line under the heading buttons, left-aligned on a phone', () => {
    expect(adminCss).toContain('.admin-section-head > .admin-section-note { flex: 1 1 100%; margin: 0; text-align: right; }');
    expect(adminCss).toContain('.admin-section-head > .admin-section-note { text-align: left; }');
  });
});

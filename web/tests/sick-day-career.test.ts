import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type {
  CareerFactors, CareerReport, CareerWeek, GoToWorkEstimate, GoToWorkStatus, SickDayStatus,
} from '../src/bridge.js';
import {
  CareerPanel, careerJobView, careerWorkView, createCareerPanelSurface,
  type CareerPanelSource, type CareerPanelState, type CareerWorkView, type SickDayFacts,
} from '../src/ui/career-panel.js';
import { FakeDocument, type FakeNode } from './helpers/fake-dom.js';

// The Career tab's sick-day box (illness slice 2), against the figures of the
// approved mockups (`.local-build/mockups/illness-slice-2/index.md`): pages 01,
// 03, 04, 07 and 16. Day 1 is a Monday; Tim's day shift runs 06:00 to 14:00 for
// $180. Every figure in a line is the simulation's own (`goToWorkEstimateOf`);
// these tests give it the story's numbers and check the wording and the states.

const DAY = 1440;
const at = (day: number, hh: number, mm: number) => (day - 1) * DAY + hh * 60 + mm;
const SCHEDULE = 'Day shift, Monday to Friday, 06:00 to 14:00';
const plain = (text: string) => text.replace(/ /g, ' ');

const estimate = (arrivalTick: number, payCents: number, latePoints: number, stayHomePoints: number): GoToWorkEstimate =>
  ({ arrivalTick, payCents, latePoints, stayHomePoints });
/** Page 01: lying on the long sofa at 08:20, arriving 09:38. */
const PAGE_01 = estimate(at(38, 9, 38), 9825, 16, 32);

const context = (now: number, sick?: SickDayFacts) =>
  ({ now, dayTicks: DAY, weekday: 2, shiftKind: 0, schedule: SCHEDULE, ...(sick === undefined ? {} : { sick }) });
const facts = (overrides: Partial<SickDayFacts> = {}): SickDayFacts => ({
  name: 'Tim', recovered: false, illness: 'Flu', estimate: PAGE_01,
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

  it('shows the stay-home cost the simulation gives, whatever the tuning share makes it', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 8, 20), facts({ estimate: { ...PAGE_01, stayHomePoints: 38 } })))!;
    expect(plain(view.text)).toContain('about 38 off the shift');
    expect(plain(view.note)).toContain('about 16 off the shift');
  });

  it('says nothing is lost when the walk ends within the first two missed hours', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 6, 5), facts({ estimate: estimate(at(38, 6, 40), 16500, 0, 32) })))!;
    expect(plain(view.note)).toBe("Go to work: arrives about 06:40 if sent now; about $165 pay and nothing off the shift's score.");
  });

  it('page 03: the illness has ended, so the cause is its own clause, naming the kind when it is known', () => {
    const recovered = (illness: string) => careerWorkView(sickStatus(40), context(at(40, 9, 30), facts({
      recovered: true, illness, estimate: estimate(at(40, 10, 10), 8625, 22, 33), shift: { startTick: at(40, 6, 0), endTick: at(40, 14, 0) },
    })))!;
    expect(plain(recovered('Flu').text)).toBe(
      "Sick day until 14:00: Tim was too ill with the flu when the shift started. No pay and about 33 off the shift's score.");
    expect(plain(recovered('').text)).toBe(
      "Sick day until 14:00: Tim was too ill when the shift started. No pay and about 33 off the shift's score.");
    expect(plain(recovered('Flu').note)).toBe(
      "Go to work: arrives about 10:10 if sent now; about $86 pay and about 22 off the shift's score for arriving late.");
  });

  it('page 16: a walk that would end after the shift disables Go to work and gives the reason', () => {
    const view = careerWorkView(sickStatus(38), context(at(38, 12, 0), facts({ estimate: estimate(at(38, 14, 24), 0, 31, 31) })))!;
    expect(view.enabled).toBe(false);
    expect(plain(view.text)).toBe("Sick day until 14:00, with the flu: no pay and about 31 off the shift's score.");
    expect(plain(view.note)).toBe('If sent now, Tim would arrive at work about 14:24, after the shift ends.');
    expect(view.sick?.choice?.wide, 'one line at every width').toBe(view.sick?.choice?.narrow);
  });

  it('is the shift end alone, with the command on, while the simulation gives no estimate', () => {
    for (const unread of [facts({ estimate: null }), undefined]) {
      const view = careerWorkView(sickStatus(38), context(at(38, 8, 20), unread))!;
      expect(view).toMatchObject({ enabled: true, text: 'Sick day until 14:00.', note: '' });
      expect(view.sick?.choice).toBeNull();
    }
  });
});

describe('careerWorkView for a worker on the way to work on a sick day', () => {
  /** Page 07: expected at 11:24, $59 and 34 off. */
  const walking = (overrides: Partial<SickDayFacts> = {}) => facts({
    estimate: estimate(at(39, 11, 24), 5900, 34, 31), shift: { startTick: at(39, 6, 0), endTick: at(39, 14, 0) }, ...overrides,
  });

  it('page 07: one line with the arrival and its cost, and no note', () => {
    const view = careerWorkView(outbound, context(at(39, 9, 5), walking()))!;
    expect(view).toMatchObject({ state: 'outbound', enabled: false, late: false });
    expect(plain(view.text)).toBe(
      "On the way to work: arrives about 11:24; about $59 pay and about 34 off the shift's score for arriving late.");
    expect(view.note).toBe('');
    expect(view.sick?.choice).toBeNull();
  });

  it('is the shipped box when the worker is not on a sick day, or the simulation gives no estimate', () => {
    const shipped = { state: 'outbound', enabled: false, late: false, text: 'On the way to work.', note: SCHEDULE };
    expect(careerWorkView(outbound, context(at(39, 9, 5)))).toEqual(shipped);
    expect(careerWorkView(outbound, context(at(39, 9, 5), walking({ shift: null })))).toEqual(shipped);
    expect(careerWorkView(outbound, context(at(39, 9, 5), walking({ estimate: null })))).toEqual(shipped);
  });

  it('says why the shift stays a sick day when the walk would end after it, ill or recovered', () => {
    const late = estimate(at(39, 14, 24), 0, 31, 31);
    expect(plain(careerWorkView(outbound, context(at(39, 12, 0), walking({ estimate: late })))!.text)).toBe(
      'On the way to work: arrives about 14:24, after the shift ends. Tim has the flu, so the shift stays a sick day.');
    expect(plain(careerWorkView(outbound, context(at(39, 12, 0), walking({ estimate: late, recovered: true })))!.text)).toBe(
      'On the way to work: arrives about 14:24, after the shift ends. Tim was too ill with the flu when the shift started, so the shift stays a sick day.');
  });
});

// The panel reads the worker's sick day and the estimate, and hides the attendance line while the box shows.
describe('the Career panel with a worker on a sick day', () => {
  const REPORT: CareerReport = {
    path: 0, level: 0, levels: 4, pay: 180, payMin: 180, payMax: 225, shifts: 2, mean: 68.7, last: 64,
    poor: 0, good: 0, advanceWeeks: 2, jobSatisfaction: 0.55, warned: false, trend: 0, poorThreshold: 40, goodThreshold: 65,
  };
  const FACTORS: CareerFactors = { fit: 0.5, traitFit: 0.32, socialCapacity: 0.8, socialDemand: 0.3, mastery: 0.6, mood: 0.14 };
  const HOME: SickDayStatus = { state: 'home', startTick: at(38, 6, 0), endTick: at(38, 14, 0), kind: 1 };

  function setup(overrides: Partial<{
    status: GoToWorkStatus; sickDay: SickDayStatus | null; now: number; illness: string; kindLabel: string; currentKind: number;
    estimate: ((entity: number) => GoToWorkEstimate | null) | undefined; attendance: number[];
  }> = {}) {
    const state = {
      status: sickStatus(38), sickDay: HOME as SickDayStatus | null,
      now: at(38, 8, 20), illness: 'Flu', kindLabel: 'Flu', currentKind: 1, attendance: [480, 300, 180, 72, 10, 62, 10625, 1],
      estimate: ((): GoToWorkEstimate | null => PAGE_01) as ((entity: number) => GoToWorkEstimate | null) | undefined,
      estimateCalls: 0, ...overrides,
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
      sickDayOf: () => state.sickDay, illnessLabelOf: () => state.illness, simName: () => 'Tim',
      illnessOf: () => (state.illness === '' ? null : { kind: state.currentKind }),
      illnessKindLabel: (kind: number) => (kind === 1 && state.kindLabel !== '' ? state.kindLabel : null),
      ...(state.estimate === undefined ? {} : {
        goToWorkEstimateOf: (entity: number) => { state.estimateCalls += 1; return state.estimate!(entity); },
      }),
    } as unknown as CareerPanelSource;
    let shown: CareerPanelState | null = null;
    const panel = new CareerPanel(source, next => { shown = next; }, 1000, () => true);
    return { state, panel, shown: () => shown!, read: (ms: number, force = true) => { panel.update(ms, force); return shown!; } };
  }

  const EARLY: GoToWorkStatus = { state: 'early', startTick: at(39, 6, 0), endTick: at(39, 14, 0), opensTick: at(39, 4, 0) };
  const SETTLED: SickDayStatus = { state: 'settled', score: 32.1, base: 64.2, kind: 1 };

  it('shows the sick-day box and hides the attendance line while it shows', () => {
    const { read } = setup();
    const job = read(0).job!;
    expect(plain(job.work!.text)).toContain('Sick day until 14:00, with the flu');
    expect(job.attendance, 'the box says what the line would').toBeNull();
  });

  it('W1: when the flu ends and a cold starts during the shift, the cause is still the flu, in the recovered form', () => {
    const { read } = setup({ illness: 'Cold', currentKind: 2 });
    expect(plain(read(0).job!.work!.text)).toBe(
      "Sick day until 14:00: Tim was too ill with the flu when the shift started. No pay and about 32 off the shift's score.");
    const walking = setup({ status: outbound, illness: 'Cold', currentKind: 2, now: at(38, 9, 5),
      estimate: () => estimate(at(38, 14, 24), 0, 31, 31) });
    expect(plain(walking.read(0).job!.work!.text)).toBe(
      'On the way to work: arrives about 14:24, after the shift ends. Tim was too ill with the flu when the shift started, so the shift stays a sick day.');
  });

  it('shows the simulation figures as given', () => {
    const { read } = setup();
    expect(plain(read(0).job!.work!.text)).toContain('about 32 off the shift');
  });

  it('page 04: a settled sick day replaces the shipped missed-shift line, and keeps the kind after the illness ends', () => {
    const line = "Last shift: sick day with the flu. Base performance 64.2; the weekly review takes 32.1 off the shift's score. Earned $0.00.";
    expect(setup({ status: EARLY, sickDay: SETTLED }).read(0).job!.attendance).toBe(line);
    expect(setup({ status: EARLY, sickDay: SETTLED, illness: '' }).read(0).job!.attendance).toBe(line);
  });

  it('leaves the clause out of a settled line when the kind cannot be named', () => {
    const { read } = setup({ status: EARLY, sickDay: SETTLED, illness: '', kindLabel: '' });
    expect(read(0).job!.attendance).toBe(
      "Last shift: sick day. Base performance 64.2; the weekly review takes 32.1 off the shift's score. Earned $0.00.");
  });

  it('keeps the shipped attendance line for a forfeited shift, which records no sick day', () => {
    const { read } = setup({ status: { state: 'early', startTick: at(40, 12, 0), endTick: at(40, 20, 0), opensTick: at(40, 10, 0) }, sickDay: null });
    expect(read(0).job!.attendance).toContain('Last shift: 300 of 480 scheduled minutes worked');
  });

  it('page 07: on the way with the shift still a sick day, shows the arrival in the box', () => {
    const { read } = setup({ status: outbound, now: at(38, 9, 5), estimate: () => estimate(at(38, 11, 24), 5900, 34, 31) });
    const work = read(0).job!.work!;
    expect(work.state).toBe('outbound');
    expect(plain(work.text)).toMatch(/^On the way to work: arrives about 11:24; about \$59 pay and about 34/);
    expect(read(0).job!.attendance).toBeNull();
  });

  it('shows the shipped on-the-way box and attendance line for a worker walking who is not on a sick day', () => {
    const { read } = setup({ status: outbound, sickDay: null });
    const job = read(0).job!;
    expect(job.work).toMatchObject({ text: 'On the way to work.', note: SCHEDULE });
    expect(job.attendance).toContain('Last shift:');
  });

  it('reads the estimate at most once a game minute, however often the tab refreshes', () => {
    const { state, read } = setup();
    for (let i = 0; i < 5; i += 1) read(i * 100);
    expect(state.estimateCalls, 'five refreshes inside one game minute').toBe(1);
    state.now += 1;
    read(600);
    read(700);
    expect(state.estimateCalls, 'the clock moved a minute').toBe(2);
    state.status = outbound;
    read(800);
    expect(state.estimateCalls, 'a new state is a new read').toBe(3);
  });

  it('asks again after a load, even at the same minute', () => {
    const { state, panel, read } = setup();
    read(0);
    panel.resetAfterLoad();
    read(1);
    expect(state.estimateCalls).toBe(2);
  });

  it('reads no estimate for a worker who is not on a sick day', () => {
    const { state, read } = setup({ status: { state: 'late', startTick: at(38, 6, 0), endTick: at(38, 14, 0), opensTick: at(38, 4, 0) }, sickDay: null });
    read(0);
    expect(state.estimateCalls).toBe(0);
  });

  it('shows the headline alone, with the command on, while the simulation offers no estimate read', () => {
    const { read } = setup({ estimate: undefined });
    const work = read(0).job!.work!;
    expect(work).toMatchObject({ enabled: true, text: 'Sick day until 14:00.', note: '' });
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
    draw(careerWorkView(sickStatus(38), context(at(38, 12, 0), facts({ estimate: estimate(at(38, 14, 24), 0, 31, 31) })))!);
    expect(box().querySelector('.career-work-choice-wide')).toBeNull();
    expect(text(box().querySelector('.career-work-choice'))).toBe('If sent now, Tim would arrive at work about 14:24, after the shift ends.');
    expect((box().querySelector('button') as unknown as { disabled: boolean }).disabled).toBe(true);
  });

  it('draws the on-the-way line as the box text with the note hidden, and the button off', () => {
    const { draw, box } = surface();
    draw(careerWorkView(outbound, context(at(39, 9, 5), facts({
      estimate: estimate(at(39, 11, 24), 5900, 34, 31), shift: { startTick: at(39, 6, 0), endTick: at(39, 14, 0) },
    })))!);
    expect(box().classes()).toContain('career-work-sick-day');
    expect(box().querySelector('.career-work-text')!.classes()).not.toContain('career-work-late');
    expect(box().querySelector('.career-work-text')!.querySelectorAll('strong').map(node => text(node))).toEqual(['11:24', '$59', '34']);
    expect(box().querySelector('.career-work-note')!.hidden).toBe(true);
    expect((box().querySelector('button') as unknown as { disabled: boolean }).disabled).toBe(true);
  });

  it('W4: puts the box text before its button in the document, and points a disabled Go to work at its reason', () => {
    const { draw, box } = surface();
    draw(sick());
    expect(box().nodes.map(node => node.classes()[0])).toEqual(['career-work-text', 'career-work-note', 'career-work-button']);
    const button = box().querySelector('button') as unknown as { disabled: boolean; getAttribute(name: string): string | null };
    expect(button.getAttribute('aria-describedby'), 'enabled: nothing to explain').toBeNull();
    draw(careerWorkView(sickStatus(38), context(at(38, 12, 0), facts({ estimate: estimate(at(38, 14, 24), 0, 31, 31) })))!);
    const note = box().querySelector('.career-work-note')!;
    expect(button.disabled).toBe(true);
    expect(note.id).toBe('career-work-note');
    expect(box().querySelector('.career-work-text')!.id).toBe('career-work-text');
    expect(button.getAttribute('aria-describedby'), 'the box text first, then the note').toBe(`career-work-text ${note.id}`);
    draw(sick());
    expect(button.getAttribute('aria-describedby'), 'enabled again').toBeNull();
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

  it('W4: keeps the button on the left of the box, and below the text on a phone, whatever the document order', () => {
    expect(html).toContain('.career-work-button { grid-column: 1; grid-row: 1 / span 2;');
    expect(html).toContain('.career-work-text { grid-column: 2; grid-row: 1; }');
    expect(html).toContain('.career-work-note { grid-column: 2; grid-row: 2;');
    expect(html).toContain('#sim-career .career-work-sick-day > * { grid-column: 1; grid-row: auto; }');
  });

  it('puts the admin note on its own line under the heading buttons, left-aligned on a phone', () => {
    expect(adminCss).toContain('.admin-section-head > .admin-section-note { flex: 1 1 100%; margin: 0; text-align: right; }');
    expect(adminCss).toContain('.admin-section-head > .admin-section-note { text-align: left; }');
  });
});

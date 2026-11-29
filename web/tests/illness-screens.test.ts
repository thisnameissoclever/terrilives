import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { DockStatus } from '../src/ui/dock-status.js';
import {
  clearanceAboveDock,
  sheetRoomBelowHud,
  warningBoxSpace,
} from '../src/ui/dock-clearance.js';
import { CommonIllnessControls } from '../src/ui/common-illness-controls.js';
import type { HouseholdMember } from '../src/ui/household-roster.js';
import {
  criticalWithout,
  dangerStatus,
  emptyDeadlyNeeds,
  emptyNeedsSentence,
  illnessRow,
  illnessStatus,
  rosterLabel,
  simulationMoodRow,
  warningRow,
} from '../src/ui/household-words.js';
import { moodPanelState, type MoodPanelSource } from '../src/ui/mood-panel.js';
import { type FakeNode, fakeDocument } from './helpers/fake-dom.js';

// Issue 380, the screens: the words, the dock's household status (the
// warning box, the illness, danger and critical statuses), the Overview's
// illness row, and the Options setting.

// As the bridge's needNames() gives them: lower case.
const NEEDS = ['hunger', 'energy', 'hygiene', 'bladder', 'social', 'fun', 'comfort'];

describe('household words', () => {
  it('words the roster tooltips from the kind label', () => {
    expect(rosterLabel('Bill', false, 'Cold')).toBe('Bill has a cold');
    expect(rosterLabel('Casey', false, 'Flu')).toBe('Casey has the flu');
    expect(rosterLabel('Bill', true, null)).toBe('Bill is in danger');
    expect(rosterLabel('Bill', true, 'Cold')).toBe('Bill is in danger and has a cold');
    expect(rosterLabel('Bill', false, null)).toBeNull();
  });

  it('words an unknown kind from its label without an article', () => {
    expect(rosterLabel('Bill', false, 'Pox')).toBe('Bill has pox');
    expect(illnessStatus('Pox')).toBe('Ill: pox');
  });

  it('words the status line and the Overview row, counting days from 1', () => {
    expect(illnessStatus('Cold')).toBe('Ill: cold');
    expect(illnessRow('Cold', 0, 'worsening')).toBe('Cold, day 1, getting worse');
    expect(illnessRow('Cold', 2, 'peak')).toBe('Cold, day 3, at its worst');
    expect(illnessRow('Flu', 5, 'easing')).toBe('Flu, day 6, easing');
    expect(simulationMoodRow('Cold')).toBe('Has a cold');
    expect(simulationMoodRow('Flu')).toBe('Has the flu');
  });

  it('words the box rows and the danger status for one empty need or two', () => {
    expect(warningRow('Bill', ['hunger'])).toBe('Bill: hunger');
    expect(warningRow('Bill', ['hunger', 'energy'])).toBe('Bill: hunger and energy');
    expect(emptyNeedsSentence('Bill', ['hunger'])).toBe("Bill's hunger is empty");
    expect(emptyNeedsSentence('Bill', ['hunger', 'energy'])).toBe("Bill's hunger and energy are empty");
    expect(dangerStatus(['hunger'])).toBe('Will die if hunger stays empty');
    expect(dangerStatus(['hunger', 'energy'])).toBe('Will die if hunger or energy stays empty');
  });

  it('names the empty deadly needs from the levels, and leaves the others alone', () => {
    expect(emptyDeadlyNeeds([0, 40, 0, 0, 0, 0, 0], NEEDS)).toEqual(['hunger']);
    expect(emptyDeadlyNeeds([0, 0, 50, 50, 50, 50, 50], NEEDS)).toEqual(['hunger', 'energy']);
    expect(emptyDeadlyNeeds([5, 5, 0, 0, 0, 0, 0], NEEDS)).toEqual([]);
    expect(emptyDeadlyNeeds([], NEEDS)).toEqual([]);
  });

  it('drops the empty needs from the critical list', () => {
    expect(criticalWithout(['Hunger', 'Energy', 'Hygiene'], ['hunger'])).toEqual(['Energy', 'Hygiene']);
    expect(criticalWithout(['Hunger'], ['hunger'])).toEqual([]);
    expect(criticalWithout(['Hygiene'], [])).toEqual(['Hygiene']);
  });
});

const SENTENCE = (name: string, need: string) => `${name}'s ${need} is empty. They will die if it stays empty.`;

function setup() {
  const { fake, doc } = fakeDocument();
  const elements = {
    alert: fake.createElement('p'),
    illness: fake.createElement('span'),
    danger: fake.createElement('span'),
    critical: fake.createElement('span'),
    roster: fake.createElement('div'),
  };
  elements.illness.hidden = true;
  elements.danger.hidden = true;
  const buttons = ['Tim', 'Bill', 'Casey'].map((name) => {
    const button = fake.createElement('button');
    button.className = 'household-member';
    button.textContent = name;
    elements.roster.append(button);
    return button;
  });
  const picked: number[] = [];
  const status = new DockStatus(doc, elements as never);
  const members: Record<string, HouseholdMember> = {
    Tim: { simId: 0, entity: 1, name: 'Tim' },
    Bill: { simId: 1, entity: 2, name: 'Bill' },
    Casey: { simId: 2, entity: 3, name: 'Casey' },
  };
  const show = (list: HouseholdMember[], selected: number | null) =>
    status.render(list, selected, (simId) => picked.push(simId));
  const rows = () => elements.alert.nodes.map((node) => node.className);
  const text = (node: FakeNode) => node.textContent;
  return { fake, status, elements, buttons, picked, members, show, rows, text };
}

const danger = (member: HouseholdMember, needs: string[] = ['hunger']): HouseholdMember => ({
  ...member, warning: SENTENCE(member.name, needs[0]), emptyNeeds: needs,
});

describe('the dock status', () => {
  it('shows nothing while nobody is in danger or ill', () => {
    const t = setup();
    t.show(Object.values(t.members), 0);
    expect(t.elements.alert.nodes).toHaveLength(0);
    expect(t.elements.illness.hidden).toBe(true);
    expect(t.elements.danger.hidden).toBe(true);
    expect(t.elements.critical.textContent).toBe('');
  });

  it('shows a lone warning as its whole sentence, with a press row and a close button', () => {
    const t = setup();
    t.show([t.members.Tim, danger(t.members.Bill)], 0);
    expect(t.rows()).toEqual(['dock-alert-line', 'dock-alert-close']);
    const row = t.elements.alert.nodes[0];
    expect(row.tagName).toBe('button');
    expect(row.getAttribute('aria-label')).toBe(`Select Bill: ${SENTENCE('Bill', 'hunger')}`);
    expect(t.text(row)).toBe(SENTENCE('Bill', 'hunger'));
    const close = t.elements.alert.nodes[1];
    expect(close.getAttribute('aria-label')).toBe('Close warnings');
    expect(t.text(close)).toBe('×');
  });

  it('selects the housemate a row names, and shows the selected housemate as plain text', () => {
    const t = setup();
    t.show([danger(t.members.Bill), t.members.Tim], 0);
    t.elements.alert.nodes[0].click();
    expect(t.picked).toEqual([1]);
    t.show([danger(t.members.Bill), t.members.Tim], 1);
    const row = t.elements.alert.nodes[0];
    expect(row.tagName).toBe('span');
    expect(row.getAttribute('aria-label')).toBeNull();
    expect(row.querySelectorAll('.dock-alert-chevron')).toHaveLength(0);
  });

  it('shows a heading and "Name: need" rows when several are in danger', () => {
    const t = setup();
    t.show([danger(t.members.Bill), danger(t.members.Casey, ['hunger', 'energy'])], 0);
    expect(t.rows()).toEqual(['dock-alert-heading', 'dock-alert-line', 'dock-alert-line', 'dock-alert-close']);
    expect(t.text(t.elements.alert.nodes[0])).toBe('These Sims will die if a need stays empty:');
    expect(t.text(t.elements.alert.nodes[1])).toBe('Bill: hunger');
    expect(t.text(t.elements.alert.nodes[2])).toBe('Casey: hunger and energy');
    expect(t.elements.alert.nodes[2].getAttribute('aria-label')).toBe("Select Casey: Casey's hunger and energy are empty");
  });

  it('falls back to the sentence when the empty needs are not known', () => {
    const t = setup();
    t.show([{ ...t.members.Bill, warning: SENTENCE('Bill', 'hunger') }, danger(t.members.Casey)], 0);
    expect(t.text(t.elements.alert.nodes[1])).toBe(SENTENCE('Bill', 'hunger'));
  });

  it('rebuilds the box only when what it shows changes, so focus and announcements are not disturbed', () => {
    const t = setup();
    const list = [danger(t.members.Bill), t.members.Tim];
    t.show(list, 0);
    const first = t.elements.alert.nodes[0];
    t.show(list, 0);
    t.show([danger(t.members.Bill), t.members.Tim], 0);
    expect(t.elements.alert.nodes[0]).toBe(first);
    t.show(list, 1);
    expect(t.elements.alert.nodes[0]).not.toBe(first);
  });

  it('stays closed until the set of warnings changes, then shows again', () => {
    const t = setup();
    const bill = danger(t.members.Bill);
    t.show([t.members.Tim, bill], 0);
    t.elements.alert.nodes[1].click();
    expect(t.elements.alert.nodes).toHaveLength(0);
    // The same warning on later refreshes keeps it closed.
    t.show([t.members.Tim, danger(t.members.Bill)], 0);
    expect(t.elements.alert.nodes).toHaveLength(0);
    // Selecting someone else does not reopen it.
    t.show([t.members.Tim, danger(t.members.Bill)], 1);
    expect(t.elements.alert.nodes).toHaveLength(0);
    // Casey runs out of energy: the set changes.
    t.show([t.members.Tim, bill, danger(t.members.Casey, ['energy'])], 0);
    expect(t.rows()).toEqual(['dock-alert-heading', 'dock-alert-line', 'dock-alert-line', 'dock-alert-close']);
    // Everyone recovers, then Bill is in danger again: that is a change too.
    t.elements.alert.nodes[3].click();
    expect(t.elements.alert.nodes).toHaveLength(0);
    t.show([t.members.Tim, t.members.Bill], 0);
    t.show([t.members.Tim, bill], 0);
    expect(t.rows()).toEqual(['dock-alert-line', 'dock-alert-close']);
  });

  it('moves focus to the selected housemate when the box closes', () => {
    const t = setup();
    t.buttons[1].setAttribute('aria-pressed', 'true');
    t.show([t.members.Tim, danger(t.members.Casey)], 1);
    t.elements.alert.nodes[1].focus();
    t.elements.alert.nodes[1].click();
    expect(t.fake.activeElement).toBe(t.buttons[1]);
  });

  it('shows the illness status for the selected housemate only', () => {
    const t = setup();
    const bill = { ...t.members.Bill, illness: 'Cold' };
    t.show([t.members.Tim, bill], 0);
    expect(t.elements.illness.hidden).toBe(true);
    t.show([t.members.Tim, bill], 1);
    expect(t.elements.illness.hidden).toBe(false);
    expect(t.elements.illness.textContent).toBe('Ill: cold');
    expect(t.elements.illness.querySelectorAll('svg')).toHaveLength(1);
    t.show([t.members.Tim, t.members.Bill], 1);
    expect(t.elements.illness.hidden).toBe(true);
  });

  it('shows the danger status only while the box is closed, and leaves the empty need out of Critical', () => {
    const t = setup();
    const bill = danger(t.members.Bill);
    t.status.setCritical(['Hunger', 'Hygiene']);
    t.show([t.members.Tim, bill], 1);
    // Open: the box names the need, so no danger status and no Hunger in Critical.
    expect(t.elements.danger.hidden).toBe(true);
    expect(t.elements.critical.textContent).toBe('Critical: Hygiene');
    t.elements.alert.nodes[1].click();
    expect(t.elements.danger.hidden).toBe(false);
    expect(t.elements.danger.textContent).toBe('Will die if hunger stays empty');
    expect(t.elements.critical.textContent).toBe('Critical: Hygiene');
    // Another housemate selected: their own critical needs are all shown.
    t.show([t.members.Tim, bill], 0);
    expect(t.elements.danger.hidden).toBe(true);
    expect(t.elements.critical.textContent).toBe('Critical: Hunger, Hygiene');
  });

  it('shows no Critical status when the empty need was the only critical one', () => {
    const t = setup();
    t.status.setCritical(['Hunger']);
    t.show([danger(t.members.Bill)], 1);
    expect(t.elements.critical.textContent).toBe('');
    expect((t.elements.critical as { title?: string }).title).toBe('');
  });
});

describe('the Overview illness row', () => {
  function source(labels: string[], scores: number[], illness: { daysSoFar: number; stage: 'worsening' | 'peak' | 'easing' } | null, label = 'Cold'): MoodPanelSource {
    return {
      selectedIndex: () => 0,
      moodSnapshotOf: () => new Float32Array(scores),
      moodSummaryOf: () => labels,
      illnessOf: () => (illness === null ? null : { kind: 1, ...illness }),
      illnessLabelOf: () => (illness === null ? '' : label),
    };
  }
  const moodlets = (state: ReturnType<typeof moodPanelState>) =>
    state.kind === 'ready' ? state.view.moodlets.map((moodlet) => moodlet.label) : [];

  it('says the illness, the day and the stage in place of the simulation row', () => {
    const state = moodPanelState(source(['Okay', 'Mood from needs', 'Has a cold'], [0, 16, -15], { daysSoFar: 2, stage: 'peak' }));
    expect(moodlets(state)).toEqual(['Mood from needs', 'Cold, day 3, at its worst']);
  });

  it('leaves the worry rows as the simulation words them', () => {
    const state = moodPanelState(source(['Okay', 'Has the flu', "Worried about Bill's cold"], [0, -5, -1], { daysSoFar: 0, stage: 'worsening' }, 'Flu'));
    expect(moodlets(state)).toEqual(['Flu, day 1, getting worse', "Worried about Bill's cold"]);
  });

  it('changes nothing for a well housemate, or a row that is not the illness row', () => {
    expect(moodlets(moodPanelState(source(['Okay', 'Has a cold'], [0, -5], null)))).toEqual(['Has a cold']);
    expect(moodlets(moodPanelState(source(['Okay', 'Mood from needs'], [0, 5], { daysSoFar: 1, stage: 'easing' }))))
      .toEqual(['Mood from needs']);
  });
});

describe('clearance above the dock', () => {
  const box = (children: number, height: number) => ({ childElementCount: children, offsetHeight: height }) as unknown as HTMLElement;
  const dock = (top: number, hidden = false) => ({ offsetTop: top, hidden }) as unknown as HTMLElement;

  it('takes no space while the box is empty, and its height and gap while it shows', () => {
    expect(warningBoxSpace(null)).toBe(0);
    expect(warningBoxSpace(box(0, 0))).toBe(0);
    expect(warningBoxSpace(box(3, 96))).toBe(109);
  });

  it('stops 6 pixels above the dock, or above the box when it shows', () => {
    expect(clearanceAboveDock({ innerHeight: 900 }, dock(760), box(0, 0))).toBe(146);
    expect(clearanceAboveDock({ innerHeight: 900 }, dock(760), box(3, 96))).toBe(255);
    expect(clearanceAboveDock({ innerHeight: 900 }, dock(760, true), box(3, 96))).toBe(0);
    expect(clearanceAboveDock({ innerHeight: 900 }, dock(899), null)).toBe(8);
  });

  it('leaves the phone Sim details sheet the room between the controls at the top left and what it stops above', () => {
    const hud = (bottom: number, hidden = false) => ({ hidden, getBoundingClientRect: () => ({ bottom }) }) as unknown as HTMLElement;
    const phoneDock = (top: number, hidden = false) => ({ hidden, clientTop: 1, getBoundingClientRect: () => ({ top }) }) as unknown as HTMLElement;
    // The dock's inner top is 681, 6 pixels of gap each side: 681 - 6 - 281.2 - 6 rounds down to 387.
    expect(sheetRoomBelowHud(phoneDock(680), box(0, 0), hud(281.2))).toBe(387);
    // The Bills row makes the controls taller, and the warning box takes 109 pixels more.
    expect(sheetRoomBelowHud(phoneDock(680), box(3, 96), hud(309))).toBe(251);
    expect(sheetRoomBelowHud(phoneDock(680, true), box(0, 0), hud(281))).toBe(0);
    expect(sheetRoomBelowHud(phoneDock(680), box(0, 0), hud(281, true))).toBe(0);
    expect(sheetRoomBelowHud(phoneDock(680), box(0, 0), null)).toBe(0);
    expect(sheetRoomBelowHud(phoneDock(100), box(0, 0), hud(281))).toBe(0);
  });
});

describe('the common illness setting', () => {
  it('reflects the simulation, enqueues a change, and is disabled in Build mode', () => {
    const state = { enabled: true, sent: [] as boolean[] };
    const input = { checked: false, disabled: false };
    const controls = new CommonIllnessControls({
      commonIllnessEnabled: () => state.enabled,
      setCommonIllnessEnabled: (enabled) => { state.sent.push(enabled); return true; },
    }, input);
    controls.update();
    expect(input.checked).toBe(true);
    input.checked = false;
    expect(controls.change()).toBe(true);
    expect(state.sent).toEqual([false]);
    controls.setDisabled(true);
    expect(input.disabled).toBe(true);
  });
});

describe('the page', () => {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  const main = readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8');
  const css = readFileSync(new URL('../src/ui/household-status.css', import.meta.url), 'utf8');

  it('places the illness checkbox between the death and career settings, and the sheet loads last', () => {
    const death = html.indexOf('id="death-enabled"');
    const illness = html.indexOf('id="common-illness-enabled"');
    const career = html.indexOf('id="career-autonomous-change"');
    expect(death).toBeLessThan(illness);
    expect(illness).toBeLessThan(career);
    expect(html).toContain('Sims can catch colds and flu</label>');
    const sheets = [...html.matchAll(/<link rel="stylesheet" href="\/src\/ui\/([a-z-]+\.css)" \/>/g)].map((match) => match[1]);
    expect(sheets.at(-1)).toBe('household-status.css');
  });

  it('disables the illness checkbox in Build mode, as the death checkbox is', () => {
    expect(main).toContain('commonIllness.setDisabled(buildSession.active);');
    expect(main).toContain("commonIllnessInput.addEventListener('change', () => { if (!buildSession.active) commonIllness.change(); });");
  });

  it('drops the Doing row from the Overview but keeps the activity text the dock reads', () => {
    expect(html).not.toContain('<span class="summary-label">Doing</span>');
    expect(html).toMatch(/<span id="activity-value" hidden><\/span>/);
  });

  it('keeps object menus clear of the warning box, which sits above the dock', () => {
    expect(main).toMatch(/'sim-dock', 'dock-alert', 'builder-controls'/);
  });

  it('words the personal details heading with the Oxford comma', () => {
    expect(html).toContain('<summary>Personality, habits, and bed</summary>');
  });

  it('keeps the death warning on a roster button apart from the name in the stylesheet', () => {
    expect(css).toMatch(/#household-roster-members \.household-member\[data-death-warning='true'\] \{[^}]*border-color: var\(--hud-danger\)/);
    expect(css).toContain('#sim-dock > #dock-alert {');
    expect(css).toContain('bottom: calc(100% + 13px);');
  });

  it('lays the statuses out so none shrinks into a narrow column and no bar starts a line', () => {
    // Desktop: a wrapping row whose items keep their words together, with each bar drawn in the gap and clipped at the row's edge.
    expect(css).toMatch(/#sim-dock \.dock-activity-line \{ display: flex; flex-wrap: wrap;[^}]*overflow-x: clip;/);
    expect(css).toMatch(/#sim-dock #dock-critical \{ position: relative; flex: 0 1 auto; min-width: min-content; \}/);
    expect(css).toMatch(/#dock-critical:not\(:empty\)::before \{\s*content: '\|';\s*position: absolute;\s*left: -7px;/);
    // Phone: one inline run; the activity is plain text in it and each bar ends the text before it.
    expect(css).toMatch(/#sim-dock \.dock-activity-line \{ display: block; flex: 1 1 auto; \}/);
    expect(css).toMatch(/#sim-dock #dock-activity \{ display: contents;/);
    expect(css).toContain("content: '"+'\\'+"a0| ';");
    expect(css).not.toContain('text-indent: -');
  });

  it('keeps the phone Sim details sheet below the measured controls at the top left', () => {
    expect(css).toMatch(/@media \(max-width: 600px\) \{\s*#sim-dock > #sim-sheet \{\s*max-height: [^;]*var\(--sheet-room, /);
    expect(main).toMatch(/trackDockClearance\(.*document\.getElementById\('hud'\)\)/);
  });
});

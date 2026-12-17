import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  CardGamePanel,
  inspectWitnessRelationships,
  type CardGamePanelSource,
} from '../src/ui/card-game-panel.js';
import type { CardGameSessionView, CardGameSetupView } from '../src/card-games/codec.js';

class FakeClassList {
  private readonly items = new Set<string>();
  add(name: string) { this.items.add(name); }
  contains(name: string) { return this.items.has(name); }
}

class FakeNode {
  hidden = false;
  disabled = false;
  checked = false;
  type = '';
  className = '';
  id = '';
  textContent: string | null = '';
  readonly style: Record<string, string> = {};
  readonly dataset: Record<string, string> = {};
  readonly attributes = new Map<string, string>();
  readonly children: FakeNode[] = [];
  readonly classList = new FakeClassList();
  private readonly listeners = new Map<string, ((event: { type: string }) => void)[]>();

  constructor(readonly tag: string) {}

  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }
  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }
  append(...nodes: FakeNode[]): void {
    this.children.push(...nodes);
  }
  replaceChildren(...nodes: FakeNode[]): void {
    this.children.splice(0, this.children.length, ...nodes);
  }
  addEventListener(type: string, handler: (event: { type: string }) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(handler);
    this.listeners.set(type, list);
  }
  dispatch(type: string): void {
    for (const handler of this.listeners.get(type) ?? []) handler({ type });
  }
  focus(): void {}
  getBoundingClientRect() {
    return { top: 8, bottom: 300, left: 8, right: 378, width: 370, height: 292 };
  }
  querySelector<T>(selector: string): T | null {
    if (selector === 'button') return (this.findAll((n) => n.tag === 'button')[0] ?? null) as T | null;
    if (selector === '[data-card-focus]') {
      return (this.findAll((n) => n.attributes.has('data-card-focus'))[0] ?? null) as T | null;
    }
    return null;
  }
  findAll(pred: (n: FakeNode) => boolean): FakeNode[] {
    const out: FakeNode[] = [];
    for (const child of this.children) {
      if (pred(child)) out.push(child);
      out.push(...child.findAll(pred));
    }
    return out;
  }
  allText(): string {
    return [this.textContent ?? '', ...this.children.map((c) => c.allText())].filter(Boolean).join(' | ');
  }
}

function fakeDocument() {
  const doc = {
    defaultView: null,
    createElement: (tag: string) => new FakeNode(tag),
    getElementById: () => null,
  };
  return doc as unknown as Document;
}

function sampleSetup(): CardGameSetupView {
  return {
    table: 12,
    host: 2,
    hostSimId: 0,
    freeChairs: 3,
    validDurations: [60, 120, 180],
    companions: [
      { simId: 1, entity: 5, name: 'Bill', honesty: 80, nextShiftTick: 1140, available: true, reason: null },
      { simId: 2, entity: 6, name: 'Casey', honesty: 42, nextShiftTick: null, available: true, reason: null },
    ],
    hostReason: null,
  };
}

function sampleSession(withCheat: boolean): CardGameSessionView {
  return {
    sessionId: 7n,
    table: 12,
    hostSimId: 0,
    phase: 'playing',
    startTick: 700,
    endTick: 820,
    remainingTicks: 80,
    plannedDuration: 120,
    handNumber: 2,
    handProgressTicks: 10,
    handTotalTicks: 30,
    dealerSimId: 1,
    nextTurnSimId: 2,
    lastWinnerSimId: 1,
    autonomous: true,
    participants: [
      { simId: 0, entity: 2, name: 'Tim', chair: 14, seated: true, honesty: 5, handsWon: 0, friendshipGainedMilli: 25 },
      { simId: 1, entity: 5, name: 'Bill', chair: 15, seated: true, honesty: 80, handsWon: 2, friendshipGainedMilli: 25 },
      { simId: 2, entity: 6, name: 'Casey', chair: 16, seated: true, honesty: 65, handsWon: 0, friendshipGainedMilli: 25 },
    ],
    lastReaction: { speakerSimId: 1, targetSimId: 0, kind: 'hand-won', tick: 730 },
    resolvedCheat: withCheat
      ? {
          handNumber: 2,
          tick: 740,
          cheaterSimId: 0,
          cheaterName: 'Tim',
          method: 'marked-card',
          witnesses: [
            { simId: 1, entity: 5, name: 'Bill', beforeFeeling: 0.42, afterFeeling: -0.35 },
          ],
          missed: [{ simId: 2, name: 'Casey' }],
        }
      : null,
  };
}

describe('card game panel', () => {
  it('opens setup, lets the player start a game, and closes without stopping the game', () => {
    let tick = 600;
    let sessions: CardGameSessionView[] = [];
    const started: { host: number; table: number; guests: readonly number[]; duration: number }[] = [];
    const ended: bigint[] = [];
    const root = new FakeNode('section');
    const source: CardGamePanelSource = {
      clockTick: () => tick,
      dayTicks: () => 1440,
      simName: (e) => (e === 2 ? 'Tim' : ''),
      cardGameSetup: () => sampleSetup(),
      activeCardGames: () => sessions,
      entityCardGame: (entity) => sessions.find((s) => s.participants.some((p) => p.entity === entity)) ?? null,
      startCardGame: (host, table, guests, duration) => {
        started.push({ host, table, guests, duration });
        sessions = [sampleSession(false)];
        return true;
      },
      endCardGame: (id) => {
        ended.push(id);
        sessions = [];
        return true;
      },
      takeCardGameFeedback: () => null,
    };

    const panel = new CardGamePanel(fakeDocument(), root as unknown as HTMLElement, source, {
      onInspectRelationships: () => {},
    });

    panel.openSetup(2, 12);
    expect(panel.currentMode()).toBe('setup');
    expect(root.hidden).toBe(false);
    expect(root.allText()).toContain('Play cards');
    expect(root.allText()).toContain('1 hour');
    expect(root.allText()).toContain('Host: Tim · 3 of 3 seats');
    expect(root.allText()).toContain('Invite to play');

    // Advancing a clock tick updates seat summary in place without replacing Invite button DOM identity
    const inviteBefore = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
    tick = 601;
    panel.update();
    const inviteAfter = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
    expect(inviteAfter).toBe(inviteBefore);
    expect(root.allText()).toContain('Ends by 11:01');

    inviteAfter.dispatch('click');
    expect(started).toEqual([{ host: 2, table: 12, guests: [5, 6], duration: 60 }]);
    expect(panel.currentMode()).toBe('live');
    expect(root.allText()).toContain('Playing on their own');
    expect(root.allText()).toContain('Hands won');
    expect(root.allText()).toContain('Bill won hand 2');
    expect(root.allText()).not.toContain('Dealer:');

    // Mixed seated/walking participants clearly label (seated) vs (walking over).
    sessions = [{
      ...sampleSession(false),
      phase: 'gathering',
      participants: sampleSession(false).participants.map((p, idx) => ({ ...p, seated: idx > 0 })),
    }];
    panel.update();
    expect(root.allText()).toContain('Waiting for everyone to sit down · Ends by');
    expect(root.allText()).not.toContain('Gathering at the table');
    expect(root.allText()).toContain('Tim (walking over)');
    expect(root.allText()).toContain('Bill (seated)');

    // Close button marks negative UI intent and hides the panel without sending EndCardGame
    const closeBtn = root.findAll((n) => n.tag === 'button' && n.textContent === 'Close')[0];
    expect(closeBtn.getAttribute('data-action-intent')).toBe('negative');
    closeBtn.dispatch('click');
    expect(panel.isOpen()).toBe(false);
    expect(root.hidden).toBe(true);
    expect(ended).toEqual([]);
  });

  it('keeps the panel open in starting mode until the next-tick session arrives, or closes if refused', () => {
    let tick = 600;
    let sessions: CardGameSessionView[] = [];
    let openedCount = 0;
    const root = new FakeNode('section');
    const source: CardGamePanelSource = {
      clockTick: () => tick,
      dayTicks: () => 1440,
      cardGameSetup: () => sampleSetup(),
      activeCardGames: () => sessions,
      entityCardGame: (entity) => sessions.find((s) => s.participants.some((p) => p.entity === entity)) ?? null,
      startCardGame: () => true,
      endCardGame: () => true,
      takeCardGameFeedback: () => null,
    };

    const panel = new CardGamePanel(fakeDocument(), root as unknown as HTMLElement, source, {
      onInspectRelationships: () => {},
      onOpen: () => { openedCount += 1; },
    });

    panel.openSetup(2, 12);
    expect(openedCount).toBe(1);
    const invite = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
    invite.dispatch('click');
    expect(panel.isOpen()).toBe(true);
    expect(panel.currentMode()).toBe('starting');
    expect(root.allText()).toContain('Starting card game...');

    tick = 601;
    panel.update();
    expect(panel.currentMode()).toBe('starting');

    sessions = [sampleSession(false)];
    panel.update();
    expect(panel.currentMode()).toBe('live');
    expect(root.allText()).toContain('Friendships are warming around the table.');
    expect(openedCount).toBe(1);

    // If a queued start never creates a session within +1 tick, close cleanly
    sessions = [];
    tick = 602;
    panel.openSetup(2, 12);
    root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0].dispatch('click');
    expect(panel.currentMode()).toBe('starting');
    tick = 604;
    panel.update();
    expect(panel.isOpen()).toBe(false);
    expect(root.hidden).toBe(true);
  });

  it('opens caught-cheating state from a participant or table and navigates to witness relationships', () => {
    const session = sampleSession(true);
    const inspected: number[] = [];
    const ended: bigint[] = [];
    const root = new FakeNode('section');
    const source: CardGamePanelSource = {
      clockTick: () => 745,
      dayTicks: () => 1440,
      cardGameSetup: () => null,
      activeCardGames: () => [session],
      entityCardGame: (entity) => (session.participants.some((p) => p.entity === entity) ? session : null),
      startCardGame: () => false,
      endCardGame: (id) => {
        ended.push(id);
        return true;
      },
      takeCardGameFeedback: () => null,
      relationshipsOf: (entity) => (entity === 6 ? new Float32Array([0, 0.45]) : new Float32Array(0)),
    };

    const panel = new CardGamePanel(fakeDocument(), root as unknown as HTMLElement, source, {
      onInspectRelationships: (entity) => inspected.push(entity),
    });

    // Opens from either the autonomous participant or the table without pausing
    expect(panel.openForEntity(6)).toBe(true);
    expect(panel.currentMode()).toBe('caught');
    const text = root.allText();
    expect(text).toContain('Caught cheating');
    expect(text).toContain('Game continues until');
    expect(text).toContain('Tim marked a card with a fingernail.');
    expect(text).toContain('Friendly → Dislikes');
    expect(text).toContain('Refuses another game with Tim for now.');
    expect(text).toContain('Missed it. Still Friendly.');
    expect(text).toContain("See Bill's relationships");

    const seeRel = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-secondary'))[0];
    expect(seeRel.getAttribute('data-action-intent')).toBeNull();
    seeRel.dispatch('click');
    expect(inspected).toEqual([5]);
    expect(panel.isOpen()).toBe(false);

    expect(panel.openForTable(12)).toBe(true);
    const endBtn = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-end'))[0];
    endBtn.dispatch('click');
    expect(ended).toEqual([7n]);
    expect(panel.isOpen()).toBe(false);
  });

  it('returns from starting to setup immediately on feedback while paused and shows non-refusal note at >= 0.10', () => {
    let sessions: CardGameSessionView[] = [];
    let pendingFeedback: string | null = null;
    const feedbackMessages: string[] = [];
    const root = new FakeNode('section');
    const source: CardGamePanelSource = {
      clockTick: () => 600,
      dayTicks: () => 1440,
      simName: (e) => (e === 2 ? 'Tim' : ''),
      cardGameSetup: () => sampleSetup(),
      activeCardGames: () => sessions,
      entityCardGame: (entity) => sessions.find((s) => s.participants.some((p) => p.entity === entity)) ?? null,
      startCardGame: () => {
        pendingFeedback = 'Bill refused a card game because Bill caught Casey cheating earlier.';
        return true;
      },
      endCardGame: () => true,
      takeCardGameFeedback: () => {
        const msg = pendingFeedback;
        pendingFeedback = null;
        return msg;
      },
    };

    const panel = new CardGamePanel(fakeDocument(), root as unknown as HTMLElement, source, {
      onInspectRelationships: () => {},
      onFeedback: (msg) => feedbackMessages.push(msg),
    });

    panel.openSetup(2, 12);
    root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0].dispatch('click');
    expect(panel.currentMode()).toBe('starting');

    // Same paused tick (`clockTick === queuedAtTick`), feedback recovers straight back to setup.
    panel.update();
    expect(feedbackMessages).toEqual(['Bill refused a card game because Bill caught Casey cheating earlier.']);
    expect(panel.currentMode()).toBe('setup');
    expect(root.allText()).toContain('Invite to play');

    const recoveredSession: CardGameSessionView = {
      ...sampleSession(true),
      resolvedCheat: {
        handNumber: 2,
        tick: 740,
        cheaterSimId: 0,
        cheaterName: 'Tim',
        method: 'marked-card',
        witnesses: [
          { simId: 1, entity: 5, name: 'Bill', beforeFeeling: 0.72, afterFeeling: 0.22 },
        ],
        missed: [],
      },
    };
    sessions = [recoveredSession];
    expect(panel.openForTable(12)).toBe(true);
    expect(panel.currentMode()).toBe('caught');
    expect(root.allText()).toContain('Lost trust, though still willing to play again.');
    expect(root.allText()).not.toContain('Refuses another game with Tim for now.');
  });

  it('routes visitor witnesses to the active gathering without sending select', () => {
    const selected: number[] = [];
    let openedGathering = 0;
    let showedPeople = 0;

    // Mimic SimBridge.select returning true for any numeric entity index.
    inspectWitnessRelationships(9, {
      isVisitor: (idx) => idx === 9,
      select: (idx) => {
        selected.push(idx);
        return true;
      },
      openActiveGathering: () => {
        openedGathering += 1;
        return true;
      },
      showPeople: () => {
        showedPeople += 1;
      },
    });
    expect(selected).toEqual([]);
    expect(openedGathering).toBe(1);
    expect(showedPeople).toBe(0);

    // If no active gathering is open, fall back to People without calling select.
    inspectWitnessRelationships(9, {
      isVisitor: (idx) => idx === 9,
      select: (idx) => {
        selected.push(idx);
        return true;
      },
      openActiveGathering: () => false,
      showPeople: () => {
        showedPeople += 1;
      },
    });
    expect(selected).toEqual([]);
    expect(showedPeople).toBe(1);

    // Residents select normally and open People.
    inspectWitnessRelationships(5, {
      isVisitor: (idx) => idx === 9,
      select: (idx) => {
        selected.push(idx);
        return true;
      },
      openActiveGathering: () => true,
      showPeople: () => {
        showedPeople += 1;
      },
    });
    expect(selected).toEqual([5]);
    expect(showedPeople).toBe(2);
  });

  it('blocks companion selection cleanly on host-busy and clarifies chair capacity on transitions', () => {
    let setup: CardGameSetupView = {
      ...sampleSetup(),
      freeChairs: 1,
      hostReason: { kind: 'busy' },
    };
    const root = new FakeNode('section');
    const source: CardGamePanelSource = {
      clockTick: () => 600,
      dayTicks: () => 1440,
      simName: (e) => (e === 2 ? 'Tim' : ''),
      cardGameSetup: () => setup,
      activeCardGames: () => [],
      entityCardGame: () => null,
      startCardGame: () => false,
      endCardGame: () => false,
      takeCardGameFeedback: () => null,
    };

    const panel = new CardGamePanel(fakeDocument(), root as unknown as HTMLElement, source, {
      onInspectRelationships: () => {},
    });

    panel.openSetup(2, 12);
    expect(root.allText()).toContain('Host Tim: Busy right now');
    const summaryBusy = root.findAll((n) => n.className === 'card-game-summary')[0];
    expect(summaryBusy.hidden).toBe(false);
    expect(summaryBusy.textContent).toBe('1 free chair right now (at least 2 needed).');
    setup = { ...setup, freeChairs: 2, hostReason: { kind: 'busy' } };
    panel.update();
    expect(summaryBusy.textContent).toBe('2 seats ready once Tim is free.');
    const checkboxesBusy = root.findAll((n) => n.tag === 'input' && n.type === 'checkbox');
    expect(checkboxesBusy.every((c) => !c.checked && c.disabled)).toBe(true);
    const notesBusy = root.findAll((n) => n.className === 'card-game-note').map((n) => n.textContent);
    expect(notesBusy).toContain('Free until shift at 19:00');
    expect(notesBusy).toContain('Available once host is free');
    expect(notesBusy.some((n) => n?.startsWith('Table full'))).toBe(false);
    const inviteBusy = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
    expect(inviteBusy.disabled).toBe(true);

    // Once Tim is free with 2 free chairs, Bill auto-selects and Casey shows Table full (2 seats).
    setup = {
      ...sampleSetup(),
      freeChairs: 2,
      hostReason: null,
    };
    panel.update();
    const checkboxesReady = root.findAll((n) => n.tag === 'input' && n.type === 'checkbox');
    expect(checkboxesReady.map((c) => [c.checked, c.disabled])).toEqual([
      [true, false],
      [false, true],
    ]);
    expect(root.allText()).toContain('Host: Tim · 2 of 2 seats · Ends by 11:00');
    expect(root.findAll((n) => n.className === 'card-game-note').map((n) => n.textContent)).toContain('Table full (2 seats)');
    const inviteReady = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
    expect(inviteReady.disabled).toBe(false);

    setup = {
      ...sampleSetup(),
      freeChairs: 1,
      hostReason: { kind: 'no-seat' },
    };
    panel.update();
    expect(root.allText()).toContain('Not enough free chairs at this table');
    expect(root.allText()).toContain('1 free dining chair here; at least 2 are needed.');
    const notesNoSeat = root.findAll((n) => n.className === 'card-game-note').map((n) => n.textContent);
    expect(notesNoSeat).toContain('Not enough free chairs');
    expect(notesNoSeat).not.toContain('Available once host is free');
    const summaryNoSeat = root.findAll((n) => n.className === 'card-game-summary')[0];
    expect(summaryNoSeat.hidden).toBe(false);
    const inviteNoSeat = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
    expect(inviteNoSeat.disabled).toBe(true);

    // Table-busy blocks also avoid blaming the host or missing chairs in companion rows (including freeChairs: 0).
    for (const busyChairs of [2, 0]) {
      setup = {
        ...sampleSetup(),
        freeChairs: busyChairs,
        hostReason: { kind: 'table-busy' },
      };
      panel.update();
      expect(root.allText()).toContain('A card game is already active at this table.');
      const notesTableBusy = root.findAll((n) => n.className === 'card-game-note').map((n) => n.textContent);
      expect(notesTableBusy).toContain('Free until shift at 19:00');
      expect(notesTableBusy).toContain('Available');
      expect(notesTableBusy).not.toContain('Available once host is free');
      expect(notesTableBusy).not.toContain('Not enough free chairs');
      const inviteTableBusy = root.findAll((n) => n.tag === 'button' && n.className.includes('card-game-primary'))[0];
      expect(inviteTableBusy.disabled).toBe(true);
    }

    // A 6-chair table caps card players at 4 and reports 4 of 4 seats + Table full (4 seats).
    setup = {
      ...sampleSetup(),
      freeChairs: 6,
      companions: [
        ...sampleSetup().companions,
        { simId: 3, entity: 7, name: 'Dana', honesty: 55, nextShiftTick: null, available: true, reason: null },
        { simId: 4, entity: 8, name: 'Eli', honesty: 60, nextShiftTick: null, available: true, reason: null },
      ],
      hostReason: null,
    };
    panel.openSetup(2, 12);
    expect(root.allText()).toContain('Host: Tim · 4 of 4 seats · Ends by 11:00');
    expect(root.findAll((n) => n.className === 'card-game-note').map((n) => n.textContent)).toContain('Table full (4 seats)');
  });

  it('labels disabled at-capacity companions as Table full (2 seats) and limits green warmth styling to active progress', () => {
    let sessions: CardGameSessionView[] = [];
    const root = new FakeNode('section');
    const source: CardGamePanelSource = {
      clockTick: () => 600,
      dayTicks: () => 1440,
      simName: (e) => (e === 2 ? 'Tim' : ''),
      cardGameSetup: () => ({
        ...sampleSetup(),
        freeChairs: 2,
      }),
      activeCardGames: () => sessions,
      entityCardGame: () => null,
      startCardGame: () => true,
      endCardGame: () => true,
      takeCardGameFeedback: () => null,
    };

    const panel = new CardGamePanel(fakeDocument(), root as unknown as HTMLElement, source, {
      onInspectRelationships: () => {},
    });

    panel.openSetup(2, 12);
    const notes = root.findAll((n) => n.className === 'card-game-note').map((n) => n.textContent);
    expect(notes).toContain('Free until shift at 19:00');
    expect(notes).toContain('Table full (2 seats)');
    expect(notes).not.toContain('Available');

    sessions = [{
      ...sampleSession(false),
      participants: sampleSession(false).participants.map((p) => ({ ...p, friendshipGainedMilli: 0 })),
    }];
    panel.openSession(7n);
    expect(root.findAll((n) => n.className === 'card-game-warmth')).toHaveLength(1);
    expect(root.findAll((n) => n.className.includes('is-active'))).toHaveLength(0);

    sessions = [sampleSession(false)];
    panel.update();
    expect(root.findAll((n) => n.className === 'card-game-warmth is-active')).toHaveLength(1);
  });

  it('pins card-game actions unclipped on mobile and moves career minigame offers off panel overlap', () => {
    const cardCss = readFileSync(new URL('../src/ui/card-game-panel.css', import.meta.url), 'utf8');
    const careerCss = readFileSync(new URL('../src/career-minigames/career-minigame.css', import.meta.url), 'utf8');
    expect(cardCss).toMatch(/\.card-game-body \{[^}]*min-height: 0;/);
    expect(cardCss).toMatch(/\.card-game-companions \{[^}]*overflow-y: auto;/);
    expect(careerCss).toContain('body:has(#card-game-panel:not([hidden])) #career-minigame-toast');
    expect(careerCss).toContain('body:has(#gathering-panel:not([hidden])) #career-minigame-toast');
  });
});

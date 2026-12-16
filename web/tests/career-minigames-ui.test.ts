import { describe, expect, it, vi } from 'vitest';
import type { ActiveCareerOfferView, CareerMinigameSummaryView } from '../src/career-minigames/codec.js';
import { getMinigameDefinition, registeredMinigameIds } from '../src/career-minigames/catalog.js';
import { CareerMinigameHost } from '../src/career-minigames/host.js';
import { resolveIsoSpriteIndex } from '../src/career-minigames/room-kit.js';
import type { MinigameProgress, MinigameResult } from '../src/career-minigames/types.js';
import { SeededRng } from '../src/career-minigames/rng.js';
import { CareerMinigameControls } from '../src/ui/career-minigame-controls.js';
import { CareerMinigameOfferToast, OFFER_WINDOW_MS, RESULT_DISPLAY_MS } from '../src/ui/career-minigame-offer.js';
import { CareerPanel, createCareerPanelSurface, type CareerPanelSource } from '../src/ui/career-panel.js';
import { OverlayPauseController } from '../src/ui/overlay-pause.js';

class FakeClassList {
  private readonly items = new Set<string>();
  add(...names: string[]): void {
    for (const n of names) this.items.add(n);
  }
  remove(...names: string[]): void {
    for (const n of names) this.items.delete(n);
  }
  contains(name: string): boolean {
    return this.items.has(name);
  }
}

class FakeChildList extends Array<FakeNode> {
  item(index: number): FakeNode | null {
    return this[index] ?? null;
  }
}

class FakeNode {
  hidden = false;
  disabled = false;
  checked = false;
  type = '';
  className = '';
  id = '';
  value = '';
  textContent: string | null = '';
  width = 0;
  height = 0;
  open = false;
  tabIndex = 0;
  parentNode: FakeNode | null = null;
  readonly style: Record<string, string> = {};
  readonly dataset: Record<string, string> = {};
  readonly attributes = new Map<string, string>();
  readonly children = new FakeChildList();
  readonly options = new FakeChildList();
  readonly classList = new FakeClassList();
  private readonly listeners = new Map<string, ((event: { type: string }) => void)[]>();

  constructor(
    readonly tag: string,
    private readonly ownerDoc: FakeDocument,
  ) {}

  get isConnected(): boolean {
    return true;
  }

  get lastElementChild(): FakeNode | null {
    return this.children.length > 0 ? this.children[this.children.length - 1] : null;
  }

  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
    if (name === 'id') this.id = value;
  }

  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }

  removeAttribute(name: string): void {
    this.attributes.delete(name);
  }

  hasAttribute(name: string): boolean {
    return this.attributes.has(name);
  }

  toggleAttribute(name: string, force?: boolean): boolean {
    const next = force ?? !this.attributes.has(name);
    if (next) this.attributes.set(name, '');
    else this.attributes.delete(name);
    return next;
  }

  append(...nodes: FakeNode[]): void {
    for (const n of nodes) {
      n.parentNode = this;
      this.children.push(n);
      if (this.tag === 'select' && n.tag === 'option') {
        this.options.push(n);
      }
    }
  }

  replaceChildren(...nodes: FakeNode[]): void {
    for (const c of this.children) c.parentNode = null;
    this.children.splice(0, this.children.length);
    if (this.tag === 'select') this.options.splice(0, this.options.length);
    this.append(...nodes);
  }

  remove(): void {
    if (!this.parentNode) return;
    const idx = this.parentNode.children.indexOf(this);
    if (idx >= 0) this.parentNode.children.splice(idx, 1);
    if (this.parentNode.tag === 'select' && this.tag === 'option') {
      const oIdx = this.parentNode.options.indexOf(this);
      if (oIdx >= 0) this.parentNode.options.splice(oIdx, 1);
    }
    this.parentNode = null;
  }

  contains(other: unknown): boolean {
    if (!(other instanceof FakeNode)) return false;
    let cur: FakeNode | null = other;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parentNode;
    }
    return false;
  }

  addEventListener(type: string, handler: (event: { type: string }) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(handler);
    this.listeners.set(type, list);
  }

  dispatch(type: string): void {
    for (const handler of this.listeners.get(type) ?? []) handler({ type });
  }

  click(): void {
    if (this.disabled) return;
    this.dispatch('click');
  }

  focus(): void {
    this.ownerDoc.activeElement = this;
  }

  getContext(): null {
    return null;
  }

  querySelector<T>(selector: string): T | null {
    return (this.querySelectorAll<FakeNode>(selector)[0] ?? null) as T | null;
  }

  querySelectorAll<T>(selector: string): T[] {
    const parts = selector.split(',').map((s) => s.trim()).filter(Boolean);
    return this.findAll((node) => parts.some((p) => matchesSelector(node, p))) as unknown as T[];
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

function matchesSelector(node: FakeNode, selector: string): boolean {
  if (selector === 'button:not([disabled])') return node.tag === 'button' && !node.disabled;
  if (selector === 'input:not([disabled])') return node.tag === 'input' && !node.disabled;
  if (selector === 'select:not([disabled])') return node.tag === 'select' && !node.disabled;
  if (selector === 'button') return node.tag === 'button';
  if (selector.startsWith('.')) {
    return node.className.split(/\s+/).includes(selector.slice(1)) || node.classList.contains(selector.slice(1));
  }
  const attrEq = /^\[([a-zA-Z0-9_-]+)=["']([^"']+)["']\]$/.exec(selector);
  if (attrEq) return node.getAttribute(attrEq[1]) === attrEq[2];
  const attrHas = /^\[([a-zA-Z0-9_-]+)\]$/.exec(selector);
  if (attrHas) return node.attributes.has(attrHas[1]);
  return node.tag === selector;
}

class FakeDocument {
  activeElement: FakeNode | null = null;
  defaultView = null;

  createElement(tag: string): FakeNode {
    return new FakeNode(tag, this);
  }

  createElementNS(_ns: string, tag: string): FakeNode {
    return new FakeNode(tag, this);
  }

  getElementById(): null {
    return null;
  }
}

function makeDoc(): { doc: Document; fakeDoc: FakeDocument; make: (tag?: string) => FakeNode } {
  const fakeDoc = new FakeDocument();
  return {
    doc: fakeDoc as unknown as Document,
    fakeDoc,
    make: (tag = 'div') => new FakeNode(tag, fakeDoc),
  };
}

function makeOffer(overrides: Partial<ActiveCareerOfferView> = {}): ActiveCareerOfferView {
  return {
    offerId: 101n,
    entity: 0,
    sim: 1,
    simName: 'Bill',
    career: 2,
    jobId: 'night_watch_guard',
    jobTitle: 'Night Guard',
    pathLabel: 'Night watch',
    minigameId: 'night_watch_cameras',
    title: 'Night watch',
    ctaLabel: 'Check cameras',
    headline: 'Something changed at work',
    subtext: 'Spot the change for up to $15 extra.',
    seed: 0x1234_5678_9abc_def0n,
    maxSteps: 3,
    maxBonusCents: 1500,
    offeredAtTick: 100n,
    shiftStartTick: 60n,
    shiftEndTick: 300n,
    ...overrides,
  };
}

describe('milestone 3B career minigame atlas assets and shared controls', () => {
  it('resolves every isometric furniture sprite used by Night watch and Hospital room views', () => {
    const bases = [
      'offlinePottedPlant',
      'offlineDesk',
      'offlineDeskChair',
      'offlineFloorLamp',
      'offlineBookcase',
      'offlineTelevision',
      'offlineLongSofa',
      'offlineTrashcan',
      'offlineCoatRack',
      'offlineDiningTable',
      'offlineRadio',
      'offlineArmchair',
      'offlineChair',
      'offlineAquarium',
    ];
    for (const base of bases) {
      for (const facing of ['SE', 'SW', 'NW', 'NE'] as const) {
        expect(resolveIsoSpriteIndex(base, facing), `${base}:${facing}`).not.toBeNull();
      }
    }
  });

  it('syncs the Options checkbox with careerMinigamesEnabled', () => {
    const { make } = makeDoc();
    const input = make('input');
    let enabled = true;
    const setMock = vi.fn((next: boolean) => {
      enabled = next;
      return true;
    });
    const controls = new CareerMinigameControls(
      {
        careerMinigamesEnabled: () => enabled,
        setCareerMinigamesEnabled: setMock,
      },
      input as unknown as HTMLInputElement,
    );

    controls.update();
    expect(input.checked).toBe(true);
    input.checked = false;
    controls.change();
    expect(setMock).toHaveBeenCalledWith(false);
    expect(enabled).toBe(false);
    controls.setDisabled(true);
    expect(input.disabled).toBe(true);
  });
});

describe('CareerMinigameOfferToast', () => {
  it('does not focus automatically, counts down in real time, and dismisses silently on expiry', () => {
    const { doc, fakeDoc, make } = makeDoc();
    const root = make('aside');
    let now = 1000;
    let activeOffer: ActiveCareerOfferView | null = makeOffer();
    const dismiss = vi.fn(() => {
      activeOffer = null;
      return true;
    });
    const onAccept = vi.fn();

    const toast = new CareerMinigameOfferToast(
      doc,
      root as unknown as HTMLElement,
      { activeCareerMinigameOffer: () => activeOffer, dismissCareerMinigame: dismiss },
      { onAccept, nowMs: () => now },
    );

    toast.update(now);
    expect(root.hidden).toBe(false);
    expect(toast.isShowingOffer()).toBe(true);
    expect(fakeDoc.activeElement).toBeNull();
    expect(root.allText()).toContain('Bill \u00b7 Night Guard');
    expect(root.allText()).toContain('30s left');
    expect(root.allText()).toContain('Check cameras');

    now += OFFER_WINDOW_MS + 1;
    toast.update(now);
    expect(dismiss).toHaveBeenCalledWith(101n, true);
    expect(root.hidden).toBe(true);
    expect(toast.isShowingOffer()).toBe(false);
    expect(onAccept).not.toHaveBeenCalled();
  });

  it('pauses the 30s expiration clock while that offer is open inside the modal', () => {
    const { doc, make } = makeDoc();
    const root = make('aside');
    let now = 0;
    const offer = makeOffer();
    let modalId: bigint | null = null;
    const dismiss = vi.fn(() => true);

    const toast = new CareerMinigameOfferToast(
      doc,
      root as unknown as HTMLElement,
      { activeCareerMinigameOffer: () => offer, dismissCareerMinigame: dismiss },
      {
        onAccept: () => { modalId = offer.offerId; },
        activeModalOfferId: () => modalId,
        isBlocked: () => modalId !== null,
        nowMs: () => now,
      },
    );

    toast.update(0);
    now = 10_000;
    toast.update(now);
    toast.openCurrentOffer();

    // Player spends 45 real seconds inside the minigame modal.
    now = 55_000;
    toast.update(now);
    expect(dismiss).not.toHaveBeenCalled();

    // Closing back early with 20s left still leaves 20s before expiration.
    modalId = null;
    toast.update(now);
    expect(dismiss).not.toHaveBeenCalled();
    expect(root.allText()).toContain('20s left');
  });

  it('shows compact result card and pauses 12s auto-close on hover', () => {
    const { doc, make } = makeDoc();
    const root = make('aside');
    let now = 5000;
    const toast = new CareerMinigameOfferToast(
      doc,
      root as unknown as HTMLElement,
      { activeCareerMinigameOffer: () => null, dismissCareerMinigame: () => true },
      { onAccept: () => {}, nowMs: () => now },
    );

    toast.showResult(
      { simName: 'Bill', title: 'Night watch', summary: 'Spotted 3 of 3 changes.', bonusCents: 1500 },
      now,
    );
    expect(root.hidden).toBe(false);
    expect(root.allText()).toContain('Bill \u00b7 Night watch');
    expect(root.allText()).toContain('Bill earned an extra $15 (added to Funds).');

    now += 6000;
    root.dispatch('mouseenter');
    now += 20_000;
    toast.update(now);
    expect(root.hidden).toBe(false);

    root.dispatch('mouseleave');
    now += RESULT_DISPLAY_MS + 100;
    toast.update(now);
    expect(root.hidden).toBe(true);
  });
});

describe('CareerMinigameHost', () => {
  it('suspends overlay pause on open, shows synchronous skip, and settles once preserving partial bonus on leave', () => {
    const { doc, make } = makeDoc();
    const modal = make('div');
    const opener = make('button');
    let now = 1000;
    const speedState = { current: 2 };
    const overlayPause = new OverlayPauseController(
      { setSpeed: (s) => { speedState.current = s; } },
      () => {},
      2,
    );
    const settle = vi.fn(() => true);
    const onFinished = vi.fn();

    const host = new CareerMinigameHost(
      doc,
      modal as unknown as HTMLElement,
      { settleCareerMinigame: settle, takeCareerMinigameFeedback: () => null },
      {
        overlayPause,
        resolveDefinition: (id) => getMinigameDefinition(id),
        nowMs: () => now,
        onFinished,
      },
    );

    const offer = makeOffer({ minigameId: 'night_watch_cameras', maxSteps: 3, maxBonusCents: 1500 });
    expect(host.open(offer, opener as unknown as HTMLElement)).toBe(true);
    expect(modal.hidden).toBe(false);
    expect(speedState.current).toBe(0);
    expect(overlayPause.suspended).toBe(true);

    // Night watch calls onProgress({ canSkip: true }) synchronously inside mount().
    const skipBtn = modal.findAll((n) => n.tag === 'button' && n.textContent === 'Skip camera')[0];
    expect(skipBtn).toBeTruthy();
    expect(skipBtn.hidden).toBe(false);

    // Escape / leave early preserves zero earned so far and settles once.
    expect(host.handleEscape()).toBe(true);
    expect(host.isOpen()).toBe(false);
    expect(modal.hidden).toBe(true);
    expect(speedState.current).toBe(2);
    expect(settle).toHaveBeenCalledTimes(1);
    expect(settle).toHaveBeenCalledWith(101n, 0, 0, 3);
    expect(onFinished).toHaveBeenCalledTimes(1);
  });

  it('resetAfterLoad tears down modal cleanly without settling on the new world', () => {
    const { doc, make } = makeDoc();
    const modal = make('div');
    let speed = 1;
    const overlayPause = new OverlayPauseController(
      { setSpeed: (s) => { speed = s; } },
      () => {},
      1,
    );
    const settle = vi.fn(() => true);
    const host = new CareerMinigameHost(
      doc,
      modal as unknown as HTMLElement,
      { settleCareerMinigame: settle },
      { overlayPause, resolveDefinition: getMinigameDefinition },
    );
    host.open(makeOffer({ minigameId: 'reply_all', maxSteps: 3, maxBonusCents: 1500 }));
    expect(speed).toBe(0);
    host.resetAfterLoad();
    expect(host.isOpen()).toBe(false);
    expect(modal.hidden).toBe(true);
    expect(speed).toBe(1);
    expect(settle).not.toHaveBeenCalled();
  });
});

describe('CareerPanel minigame summary box', () => {
  it('renders offer button and last shift bonus separately when summary exists', () => {
    const { doc, make } = makeDoc();
    const section = make('section');
    const empty = make('p');
    const content = make('div');
    const openMinigame = vi.fn();
    let summary: CareerMinigameSummaryView | null = {
      offersEnabled: true,
      hasActiveOfferForSim: true,
      activeOfferId: 5n,
      activeMinigameId: 'reply_all',
      activeMinigameTitle: 'Reply All',
      activeCtaLabel: 'Route invitation',
      activeMaxBonusCents: 1500,
      latestSettlement: {
        offerId: 4n,
        sim: 1,
        career: 0,
        jobTitle: 'Junior Clerk',
        minigameTitle: 'Stamp Deadline',
        bonusCents: 2100,
        score: 9,
        maxScore: 9,
        shiftStartTick: 10n,
        settledTick: 120n,
      },
    };

    const source: CareerPanelSource = {
      selectedIndex: () => 0,
      careerPathLabels: () => ['Office'],
      careerOf: () => 'Junior Clerk',
      careerReport: () => ({
        path: 0,
        level: 0,
        levels: 4,
        pay: 120,
        payMin: 100,
        payMax: 150,
        shifts: 2,
        mean: 70,
        last: 75,
        poor: 0,
        good: 2,
        advanceWeeks: 3,
        jobSatisfaction: 60,
        warned: false,
        trend: 0,
        poorThreshold: 40,
        goodThreshold: 65,
      }),
      careerHistory: () => [],
      careerInputHistory: () => [],
      careerLevelTitles: () => ['Junior Clerk', 'Senior Clerk', 'Manager', 'Director'],
      careerFactors: () => ({
        fit: 0.4,
        traitFit: 0.4,
        socialCapacity: 0.7,
        socialDemand: 0.3,
        mastery: 0.25,
        mood: 0.1,
      }),
      careerScheduleOf: () => null,
      careerShiftsOf: () => [],
      careerPathShifts: () => [],
      dayTicks: () => 1440,
      careerLastShift: () => null,
      goToWorkStatus: () => ({ state: 'atWork', startTick: 90, endTick: 570, opensTick: null }),
      clockTick: () => 100,
      weekdayIndex: () => 1,
      assignCareer: () => true,
      assignCareerShift: () => true,
      quitCareer: () => true,
      changeShift: () => true,
      goToWork: () => true,
      lastCareerResult: () => null,
      jobSearchOf: () => true,
      setJobSearch: () => true,
      careerMinigameSummary: () => summary,
    };

    const surface = createCareerPanelSurface(
      doc,
      { section: section as unknown as HTMLElement, empty: empty as unknown as HTMLElement, content: content as unknown as HTMLElement },
      { choose: () => {}, assign: () => {}, quit: () => {}, setJobSearch: () => {}, openCareerMinigame: openMinigame },
    );
    const panel = new CareerPanel(source, surface, 100, () => true);
    panel.update(100, true);

    const box = content.querySelector<FakeNode>('.career-minigame-box')!;
    expect(box.hidden).toBe(false);
    expect(box.allText()).toContain('Route invitation');
    expect(box.allText()).toContain('Optional shift minigame: up to $15 extra.');
    expect(box.allText()).toContain('Shift minigame bonus (paid to Funds): +$21 (Stamp Deadline)');

    content.querySelector<FakeNode>('.career-minigame-cta')!.click();
    expect(openMinigame).toHaveBeenCalledTimes(1);

    summary = null;
    panel.update(300, true);
    expect(box.hidden).toBe(true);
  });
});

function mountGame(minigameId: string, maxSteps: number, maxBonusCents: number) {
  const { doc, make } = makeDoc();
  const stage = make('div');
  const def = getMinigameDefinition(minigameId);
  expect(def, `Missing minigame definition for ${minigameId}`).toBeDefined();
  let lastProgress: MinigameProgress | null = null;
  let completed: MinigameResult | null = null;
  const offer = makeOffer({ minigameId, maxSteps, maxBonusCents });
  const instance = def!.mount({
    doc,
    offer,
    stage: stage as unknown as HTMLElement,
    rng: new SeededRng(offer.seed, offer.minigameId),
    onProgress: (p: MinigameProgress) => { lastProgress = p; },
    onComplete: (r: MinigameResult) => { completed = r; },
  });
  return {
    stage,
    instance,
    get progress() { return lastProgress; },
    get result() { return completed; },
  };
}

describe('Paths 1-4 catalog covers all 16 minigames with playable end-to-end completion', () => {
  it('includes all 16 Milestone 3B IDs in the catalog', () => {
    expect(registeredMinigameIds()).toEqual(expect.arrayContaining([
      'biscuit_report',
      'everyone_needs_sink',
      'foam_art',
      'holiday_lights',
      'lights_out',
      'magnetic_pickup',
      'night_watch_cameras',
      'one_page_form',
      'puzzle_cart',
      'reply_all',
      'stamp_deadline',
      'tasting_notes',
      'towel_drop',
      'two_cups_ahead',
      'waiting_room',
      'window_room',
    ]));
  });

  it('plays and completes all 4 Office minigames (including Send gating on Reply All)', () => {
    // 1. Reply All
    const reply = mountGame('reply_all', 3, 1500);
    for (let round = 0; round < 3; round++) {
      const sendBtn = reply.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Send invitation')[0];
      expect(sendBtn.disabled).toBe(true);
      // Try valid non-fixed cell rotations systematically (fixed nodes stay disabled).
      const mutables = reply.stage.findAll((n) => n.tag === 'button' && n.attributes.has('data-cell') && !n.disabled);
      const dfs = (idx: number): boolean => {
        if (!sendBtn.disabled) return true;
        if (idx >= mutables.length) return false;
        for (let rot = 0; rot < 4; rot++) {
          if (dfs(idx + 1)) return true;
          mutables[idx].click();
        }
        return !sendBtn.disabled;
      };
      expect(dfs(0), `Reply All round ${round} must be solvable`).toBe(true);
      sendBtn.click();
    }
    expect(reply.result?.bonusCents).toBe(1500);
    reply.instance.destroy();

    // 2. Stamp Deadline
    const stamp = mountGame('stamp_deadline', 3, 2100);
    while (!stamp.result) {
      const ruleText = stamp.stage.allText();
      const thresholdMatch = /over \$(\d+)/.exec(ruleText);
      const ageMatch = /older than (\d+) days/.exec(ruleText);
      const limit = Number(thresholdMatch![1]);
      const maxAge = Number(ageMatch![1]);
      const facts = stamp.stage.findAll((n) => n.className === 'cm-list-item');
      const sig = facts.find((f) => f.allText().includes('Signature'))!.allText();
      const exp = /\$(\d+)/.exec(facts.find((f) => f.allText().includes('Expense'))!.allText())!;
      const days = /(\d+) days/.exec(facts.find((f) => f.allText().includes('Filed'))!.allText())!;
      const desired = sig.includes('Missing') || Number(days[1]) > maxAge ? 'Return' : Number(exp[1]) > limit ? 'Hold' : 'Approve';
      stamp.stage.findAll((n) => n.getAttribute('data-stamp') === desired)[0].click();
    }
    expect(stamp.result!.bonusCents).toBe(2100);
    stamp.instance.destroy();

    // 3. The Only Room with a Window
    const winRoom = mountGame('window_room', 3, 3000);
    for (let b = 0; b < 3; b++) {
      const confirm = winRoom.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Confirm rooms')[0];
      const roomButtons = () => winRoom.stage.findAll((n) => n.attributes.has('data-room'));
      const meetingButtons = () => winRoom.stage.findAll((n) => n.attributes.has('data-meeting'));
      const assignSolve = (mIdx: number): boolean => {
        if (!confirm.disabled) return true;
        if (mIdx >= 3) return false;
        for (let r = 0; r < 3; r++) {
          meetingButtons()[mIdx].click();
          roomButtons()[r].click();
          if (assignSolve(mIdx + 1)) return true;
        }
        return false;
      };
      expect(assignSolve(0)).toBe(true);
      confirm.click();
    }
    expect(winRoom.result?.bonusCents).toBe(3000);
    winRoom.instance.destroy();

    // 4. One-Page Form
    const form = mountGame('one_page_form', 2, 4000);
    for (let f = 0; f < 2; f++) {
      for (const btn of form.stage.findAll((n) => n.attributes.has('data-clause'))) {
        if (!btn.textContent?.includes('[Required]')) btn.click();
      }
      const pub = form.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Publish 1-page form')[0];
      expect(pub.disabled).toBe(false);
      pub.click();
    }
    expect(form.result?.bonusCents).toBe(4000);
    form.instance.destroy();
  });

  it('plays and completes all 4 Cafe minigames', () => {
    // 5. Two Cups Ahead
    const cups = mountGame('two_cups_ahead', 3, 1200);
    for (let t = 0; t < 3; t++) {
      const items = cups.stage.findAll((n) => n.className === 'cm-list-item');
      const val = (label: string) => items.find((i) => i.children[0]?.textContent === label)!.children[1].textContent!;
      const clickField = (field: string, value: string) =>
        cups.stage.findAll((n) => n.getAttribute('data-field') === `${field}:${value}`)[0].click();
      clickField('cup', val('Size'));
      clickField('base', val('Base'));
      clickField('milk', val('Milk'));
      clickField('extra', val('Topper'));
      cups.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Serve drink')[0].click();
    }
    expect(cups.result?.bonusCents).toBe(1200);
    cups.instance.destroy();

    // 6. Foam Art
    const foam = mountGame('foam_art', 3, 1500);
    for (let r = 0; r < 3; r++) {
      const stencils = foam.stage.findAll((n) => n.attributes.has('data-stencil'));
      for (let i = 0; i < stencils.length; i++) {
        if (stencils[i].textContent === 'Foam') {
          foam.stage.findAll((n) => n.getAttribute('data-cup-cell') === String(i))[0].click();
        }
      }
      foam.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Finish pour')[0].click();
    }
    expect(foam.result?.bonusCents).toBe(1500);
    foam.instance.destroy();

    // 7. Everyone Needs the Sink
    const sink = mountGame('everyone_needs_sink', 3, 1800);
    for (let w = 0; w < 3; w++) {
      const pairs: Array<[string, string]> = [
        ['theo', 'espresso'],
        ['mina', 'sink'],
        ['rae', 'counter'],
      ];
      for (const [staff, st] of pairs) {
        sink.stage.findAll((n) => n.getAttribute('data-staff') === staff)[0].click();
        sink.stage.findAll((n) => n.getAttribute('data-station') === st)[0].click();
      }
      const runBtn = sink.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Run wave')[0];
      expect(runBtn.disabled).toBe(false);
      runBtn.click();
    }
    expect(sink.result?.bonusCents).toBe(1800);
    sink.instance.destroy();

    // 8. Tasting Notes
    const taste = mountGame('tasting_notes', 2, 2600);
    let safety = 0;
    while (!taste.result && safety < 25) {
      safety += 1;
      const text = taste.stage.allText();
      for (const axis of ['roast', 'acidity', 'sweetness'] as const) {
        const cap = axis[0].toUpperCase() + axis.slice(1);
        if (text.includes(`${cap} Too low`)) {
          taste.stage.findAll((n) => n.getAttribute('data-dial') === `${axis}:up`)[0].click();
        } else if (text.includes(`${cap} Too high`)) {
          taste.stage.findAll((n) => n.getAttribute('data-dial') === `${axis}:down`)[0].click();
        }
      }
      taste.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Taste sample')[0].click();
    }
    expect(taste.result?.bonusCents).toBe(2600);
    taste.instance.destroy();
  });

  it('plays and completes all 4 Night watch minigames (including isometric skip + replay timer)', () => {
    // 9. Night watch cameras - skip preserves partial bonus
    const watchSkip = mountGame('night_watch_cameras', 3, 1500);
    const liveBtns0 = watchSkip.stage.findAll((n) => n.attributes.has('data-prop-id'));
    expect(liveBtns0.length).toBeGreaterThanOrEqual(4);
    for (const b of liveBtns0) {
      if (watchSkip.progress?.step === 1) break;
      b.click();
    }
    expect(watchSkip.progress?.securedBonusCents).toBe(500);
    watchSkip.instance.skip!();
    watchSkip.instance.skip!();
    expect(watchSkip.result?.bonusCents).toBe(500);
    watchSkip.instance.destroy();

    // Night watch full 3/3
    const watchFull = mountGame('night_watch_cameras', 3, 1500);
    while (!watchFull.result) {
      const hits = watchFull.stage.findAll((n) => n.attributes.has('data-prop-id'));
      const curStep = watchFull.progress?.step ?? 0;
      for (const hit of hits) {
        hit.click();
        if (watchFull.result || (watchFull.progress?.step ?? 0) > curStep) break;
      }
    }
    expect(watchFull.result?.bonusCents).toBe(1500);
    watchFull.instance.destroy();

    // 10. Lights Out (fake timers verify sequence blinking & full 3-round play)
    vi.useFakeTimers();
    try {
      const lights = mountGame('lights_out', 3, 1500);
      for (let r = 0; r < 3; r++) {
        const expectedLen = r + 3;
        const seq: number[] = [];
        for (let i = 0; i < expectedLen; i++) {
          const lit = lights.stage.findAll((n) => n.getAttribute('data-lit') === 'true');
          expect(lit).toHaveLength(1);
          seq.push(Number(lit[0].getAttribute('data-lamp')));
          vi.advanceTimersByTime(600);
        }
        vi.advanceTimersByTime(600);
        for (const lamp of seq) {
          lights.stage.findAll((n) => n.getAttribute('data-lamp') === String(lamp))[0].click();
        }
      }
      expect(lights.result?.bonusCents).toBe(1500);
      lights.instance.destroy();
    } finally {
      vi.useRealTimers();
    }

    // 11. The Biscuit Report
    const biscuit = mountGame('biscuit_report', 2, 1800);
    for (let c = 0; c < 2; c++) {
      const slips = biscuit.stage.findAll((n) => n.attributes.has('data-slip'));
      const submit = biscuit.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Flag contradicting slip')[0];
      // Identify contradicting slip cleanly from case slips by reading log discrepancy:
      const log = biscuit.stage.allText();
      const targetSlip = slips.find((s) => {
        const txt = s.textContent ?? '';
        if (log.includes('East Gate: locked') && txt.includes('East Gate latch')) return true;
        if (log.includes('Otis badge #04') && txt.includes('Rooftop Door')) return true;
        if (log.includes('Annex Breakroom: unlocked by Meg') && txt.includes('Boiler Room at 23:55')) return true;
        return false;
      })!;
      targetSlip.click();
      submit.click();
    }
    expect(biscuit.result?.bonusCents).toBe(1800);
    biscuit.instance.destroy();

    // 12. Magnetic Pickup (BFS across 4x4 grid avoiding alarms)
    const mag = mountGame('magnetic_pickup', 3, 2100);
    let trayLoops = 0;
    while (!mag.result && trayLoops < 120) {
      trayLoops += 1;
      const cells = mag.stage.findAll((n) => n.attributes.has('data-tray-cell'));
      const start = cells.findIndex((c) => c.textContent === 'Magnet');
      const keySet = new Set(cells.map((c, idx) => (c.textContent === 'Key ring' ? idx : -1)).filter((x) => x >= 0));
      const alarmSet = new Set(cells.map((c, idx) => (c.textContent === 'Alarm' ? idx : -1)).filter((x) => x >= 0));
      const prev = new Map<number, number>();
      const q = [start];
      prev.set(start, -1);
      let foundTarget = -1;
      while (q.length > 0 && foundTarget < 0) {
        const cur = q.shift()!;
        const r = Math.floor(cur / 4);
        const col = cur % 4;
        for (const [nr, nc] of [[r - 1, col], [r + 1, col], [r, col - 1], [r, col + 1]]) {
          if (nr < 0 || nr >= 4 || nc < 0 || nc >= 4) continue;
          const next = nr * 4 + nc;
          if (alarmSet.has(next) || prev.has(next)) continue;
          prev.set(next, cur);
          if (keySet.has(next)) { foundTarget = next; break; }
          q.push(next);
        }
      }
      expect(foundTarget).toBeGreaterThanOrEqual(0);
      let firstStep = foundTarget;
      while (prev.get(firstStep) !== start) firstStep = prev.get(firstStep)!;
      cells[firstStep].click();
    }
    expect(mag.result?.bonusCents).toBe(2100);
    mag.instance.destroy();
  });

  it('plays and completes all 4 Hospital minigames (including isometric armchair rotation)', () => {
    // 13. Towel Drop
    const towel = mountGame('towel_drop', 3, 1500);
    while (!towel.result) {
      const bundles = towel.stage.findAll((n) => n.attributes.has('data-bundle'));
      const top = bundles[0];
      top.click();
      const ward = top.textContent!.includes('[Surgery]')
        ? 'surgery'
        : top.textContent!.includes('[Nursery]')
          ? 'nursery'
          : 'general';
      towel.stage.findAll((n) => n.getAttribute('data-ward') === ward)[0].click();
    }
    expect(towel.result?.bonusCents).toBe(1500);
    towel.instance.destroy();

    // 14. Puzzle Cart
    const puzzle = mountGame('puzzle_cart', 3, 1800);
    while (!puzzle.result) {
      const pieces = puzzle.stage.findAll((n) => n.attributes.has('data-piece'));
      const piece = pieces[0];
      piece.click();
      const slots = puzzle.stage.findAll((n) => n.attributes.has('data-slot'));
      const matchSlot = slots.find((s) => !s.disabled && s.textContent?.includes(`"${piece.textContent}"`))!;
      matchSlot.click();
    }
    expect(puzzle.result?.bonusCents).toBe(1800);
    puzzle.instance.destroy();

    // 15. Holiday Lights
    const lights = mountGame('holiday_lights', 3, 2400);
    for (let b = 0; b < 3; b++) {
      const connectStrand = (strandLabel: string, endpointLabel: string, strandButtonText: string) => {
        lights.stage.findAll((n) => n.tag === 'button' && n.textContent === strandButtonText)[0].click();
        const cells = lights.stage.findAll((n) => n.attributes.has('data-light-cell'));
        const ends = cells.map((c, idx) => (c.textContent === endpointLabel ? idx : -1)).filter((x) => x >= 0);
        const start = ends[0];
        const goal = ends[1];
        const blocked = new Set(
          cells
            .map((c, idx) =>
              idx !== start && idx !== goal && (c.textContent !== 'Empty' && c.textContent !== strandLabel) ? idx : -1,
            )
            .filter((x) => x >= 0),
        );
        const prev = new Map<number, number>([[start, -1]]);
        const q = [start];
        while (q.length > 0 && !prev.has(goal)) {
          const cur = q.shift()!;
          const r = Math.floor(cur / 4);
          const col = cur % 4;
          for (const [nr, nc] of [[r - 1, col], [r + 1, col], [r, col - 1], [r, col + 1]]) {
            if (nr < 0 || nr >= 4 || nc < 0 || nc >= 4) continue;
            const nxt = nr * 4 + nc;
            if (blocked.has(nxt) || prev.has(nxt)) continue;
            prev.set(nxt, cur);
            q.push(nxt);
          }
        }
        const path: number[] = [];
        for (let cur = goal; cur !== -1; cur = prev.get(cur)!) path.unshift(cur);
        for (let i = 1; i < path.length; i++) {
          lights.stage.findAll((n) => n.getAttribute('data-light-cell') === String(path[i]))[0].click();
        }
      };
      connectStrand('Gold', 'Star A', 'Gold Star [A] strand');
      connectStrand('Mint', 'Star B', 'Mint Star [B] strand');
      const hang = lights.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Hang lights')[0];
      expect(hang.disabled).toBe(false);
      hang.click();
    }
    expect(lights.result?.bonusCents).toBe(2400);
    lights.instance.destroy();

    // 16. The Waiting Room (rotates armchairs both via room hit buttons and rotate buttons)
    const waiting = mountGame('waiting_room', 3, 3000);
    for (let r = 0; r < 3; r++) {
      const confirm = waiting.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Confirm seating')[0];
      const seats = ['chair_a', 'chair_b', 'chair_c'];
      for (const seat of seats) {
        const useRoomHit = seat === 'chair_a';
        for (let turn = 0; turn < 4; turn++) {
          const rows = waiting.stage.findAll((n) => n.className.includes('cm-list-item'));
          const seatIdx = seats.indexOf(seat);
          if (rows[seatIdx]?.className.includes('is-ok')) break;
          const btn = useRoomHit
            ? waiting.stage.findAll((n) => n.getAttribute('data-prop-id') === seat)[0]
            : waiting.stage.findAll((n) => n.getAttribute('data-rotate') === seat)[0];
          btn.click();
        }
      }
      expect(confirm.disabled).toBe(false);
      confirm.click();
    }
    expect(waiting.result?.bonusCents).toBe(3000);
    waiting.instance.destroy();
  });
});

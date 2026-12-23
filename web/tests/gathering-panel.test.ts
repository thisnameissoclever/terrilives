import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  decodeActiveGathering,
  decodeGatheringPlanner,
  decodeNeighborhoodOverview,
  type ActiveGatheringView,
  type GatheringPlannerView,
  type NeighborhoodOverview,
} from '../src/gatherings/codec.js';
import { handleLeftClick, resolveRightClick, type MenuTarget } from '../src/input.js';
import {
  GatheringPanel,
  type GatheringPanelSource,
} from '../src/ui/gathering-panel.js';
import { householdMembers, type HouseholdRosterSource } from '../src/ui/household-roster.js';
import { surfaceMenuEntries } from '../src/ui/object-menu.js';
import {
  createPeoplePanelSurface,
  peoplePanelView,
  type PeoplePanelSource,
} from '../src/ui/people-panel.js';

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
  readonly childrenList: FakeNode[] = [];
  readonly classList = new FakeClassList();
  private readonly listeners = new Map<string, ((event: { type: string }) => void)[]>();
  private ownerDoc: { activeElement: FakeNode | null } | null = null;

  constructor(readonly tag: string, ownerDoc: { activeElement: FakeNode | null } | null = null) {
    this.ownerDoc = ownerDoc;
  }

  get children() {
    const list = this.childrenList;
    return {
      get length() { return list.length; },
      item(index: number) { return list[index] ?? null; },
    };
  }
  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }
  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }
  contains(node: unknown): boolean {
    if (node === this) return true;
    return this.childrenList.some((child) => child.contains(node));
  }
  append(...nodes: FakeNode[]): void {
    this.childrenList.push(...nodes);
  }
  insertBefore(node: FakeNode, ref: FakeNode | null): void {
    const existing = this.childrenList.indexOf(node);
    if (existing >= 0) this.childrenList.splice(existing, 1);
    const target = ref ? this.childrenList.indexOf(ref) : -1;
    if (target >= 0) this.childrenList.splice(target, 0, node);
    else this.childrenList.push(node);
  }
  remove(): void {}
  replaceChildren(...nodes: FakeNode[]): void {
    if (this.ownerDoc?.activeElement && this.contains(this.ownerDoc.activeElement)) {
      this.ownerDoc.activeElement = null;
    }
    this.childrenList.splice(0, this.childrenList.length, ...nodes);
  }
  addEventListener(type: string, handler: (event: { type: string }) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(handler);
    this.listeners.set(type, list);
  }
  dispatch(type: string): void {
    for (const handler of this.listeners.get(type) ?? []) handler({ type });
  }
  focus(): void {
    if (this.ownerDoc) this.ownerDoc.activeElement = this;
  }
  getBoundingClientRect() {
    return { top: 48, bottom: 320, left: 8, right: 380, width: 372, height: 272 };
  }
  querySelector<T>(selector: string): T | null {
    if (selector === 'button') return (this.findAll((n) => n.tag === 'button')[0] ?? null) as T | null;
    if (selector === '[data-gathering-focus]') {
      return (this.findAll((n) => n.attributes.has('data-gathering-focus'))[0] ?? null) as T | null;
    }
    const attr = /^\[([a-z0-9-]+)="([^"]*)"\]$/.exec(selector);
    if (attr) {
      return (this.findAll((n) => n.attributes.get(attr[1]) === attr[2])[0] ?? null) as T | null;
    }
    return null;
  }
  findAll(pred: (n: FakeNode) => boolean): FakeNode[] {
    const out: FakeNode[] = [];
    if (pred(this)) out.push(this);
    for (const child of this.childrenList) out.push(...child.findAll(pred));
    return out;
  }
  textJoined(): string {
    return [this.textContent ?? '', ...this.childrenList.map((c) => c.textJoined())].join(' ').trim();
  }
}

function fakeDocument() {
  const doc = {
    activeElement: null as FakeNode | null,
    createElement(tag: string) {
      return new FakeNode(tag, doc);
    },
    getElementById() {
      return null;
    },
    defaultView: null,
  };
  return doc as unknown as Document;
}

class BinaryWriter {
  private readonly out: number[] = [1];
  u8(v: number) { this.out.push(v & 0xff); return this; }
  bool(v: boolean) { this.out.push(v ? 1 : 0); return this; }
  u16(v: number) {
    const b = new ArrayBuffer(2);
    new DataView(b).setUint16(0, v, true);
    this.out.push(...new Uint8Array(b));
    return this;
  }
  u32(v: number) {
    const b = new ArrayBuffer(4);
    new DataView(b).setUint32(0, v, true);
    this.out.push(...new Uint8Array(b));
    return this;
  }
  u64(v: bigint) {
    const b = new ArrayBuffer(8);
    new DataView(b).setBigUint64(0, v, true);
    this.out.push(...new Uint8Array(b));
    return this;
  }
  i64(v: number | bigint) {
    const b = new ArrayBuffer(8);
    new DataView(b).setBigInt64(0, typeof v === 'bigint' ? v : BigInt(v), true);
    this.out.push(...new Uint8Array(b));
    return this;
  }
  f32(v: number) {
    const b = new ArrayBuffer(4);
    new DataView(b).setFloat32(0, v, true);
    this.out.push(...new Uint8Array(b));
    return this;
  }
  str(s: string) {
    const enc = new TextEncoder().encode(s);
    this.u32(enc.length);
    this.out.push(...enc);
    return this;
  }
  optStr(s: string | null) {
    this.bool(s !== null);
    if (s !== null) this.str(s);
    return this;
  }
  optU32(v: number | null) {
    this.bool(v !== null);
    if (v !== null) this.u32(v);
    return this;
  }
  bytes() { return new Uint8Array(this.out); }
}

function samplePlanner(overrides: Partial<GatheringPlannerView> = {}): GatheringPlannerView {
  return {
    hostEntity: 2,
    hostSimId: 2,
    hostName: 'Casey',
    startHour: 18,
    currentHour: 16,
    residentCount: 3,
    foodCostPerDinerCents: 900,
    householdFundsCents: 18_200,
    activeGathering: false,
    neighbors: [
      {
        simId: 10001,
        name: 'Nell Park',
        householdName: 'Park household',
        homeLotName: '14 Cedar Lane',
        careerTitle: 'Bus driver',
        shiftSummary: 'Day shift',
        workConflict: false,
        distrustRefusal: false,
        feelingWithHost: 0.45,
        metHousehold: true,
        habitLabel: 'Puts coasters under mugs',
        habitDetail: null,
        plusOneSimId: 10002,
        plusOneName: 'Owen Park',
      },
      {
        simId: 10003,
        name: 'Ruth Flores',
        householdName: 'Flores household',
        homeLotName: '8 Elm Street',
        careerTitle: 'Librarian',
        shiftSummary: 'Evening shift',
        workConflict: true,
        distrustRefusal: false,
        feelingWithHost: 0.25,
        metHousehold: true,
        habitLabel: null,
        habitDetail: null,
        plusOneSimId: null,
        plusOneName: null,
      },
    ],
    ...overrides,
  };
}

function sampleActive(overrides: Partial<ActiveGatheringView> = {}): ActiveGatheringView {
  return {
    id: 42n,
    title: "Dinner at Casey's",
    hostSimId: 2,
    hostName: 'Casey',
    phase: 'active',
    startTick: 450n,
    endTick: 550n,
    foodCostCents: 4500,
    dinnerCalled: false,
    dinnersServed: 0,
    extraDinnersServed: 0,
    canCallDinner: true,
    guests: [
      {
        simId: 10001,
        entity: 20,
        name: 'Nell Park',
        homeLotName: '14 Cedar Lane',
        careerTitle: 'Bus driver',
        plusOneOf: null,
        status: 'on_lot',
        declineReason: 'none',
        goalLabel: 'Looking for Bill',
        habitLabel: 'Put a coaster under an unattended mug.',
        habitActed: true,
        ateDinner: false,
        unmetResidents: [{ simId: 1, name: 'Bill' }],
      },
      {
        simId: 10002,
        entity: 21,
        name: 'Owen Park',
        homeLotName: '14 Cedar Lane',
        careerTitle: 'Chef',
        plusOneOf: 10001,
        status: 'en_route',
        declineReason: 'none',
        goalLabel: 'Try hosts cooking',
        habitLabel: null,
        habitActed: false,
        ateDinner: false,
        unmetResidents: [],
      },
    ],
    activityNotes: ['Nell Park arrived with Owen Park as a plus-one.'],
    ...overrides,
  };
}

describe('gatherings codec', () => {
  it('decodes empty bytes as null and rejects wrong wire version', () => {
    expect(decodeGatheringPlanner(new Uint8Array())).toBeNull();
    expect(decodeActiveGathering(new Uint8Array())).toBeNull();
    expect(() => decodeNeighborhoodOverview(new Uint8Array([2]))).toThrow();
  });

  it('decodes planner, active gathering, and neighborhood overview payloads', () => {
    const plannerBuf = new BinaryWriter()
      .u32(2).u32(2).str('Casey').u32(18).u32(16).u32(3).i64(900).i64(18200).bool(false)
      .u32(1).u32(10001).str('Nell Park').str('Park').str('14 Cedar').str('Bus driver')
      .str('Day').bool(false).bool(false).f32(0.5).bool(true).optStr('Coasters')
      .optStr(null).optU32(10002).optStr('Owen Park')
      .bytes();
    const planner = decodeGatheringPlanner(plannerBuf)!;
    expect(planner.hostName).toBe('Casey');
    expect(planner.neighbors[0]?.plusOneName).toBe('Owen Park');

    const activeBuf = new BinaryWriter()
      .u64(42n).str("Dinner at Casey's").u32(2).str('Casey').u8(2).u64(100n).u64(200n)
      .i64(4500).bool(false).u16(0).u16(0).bool(true)
      .u32(1).u32(10001).optU32(20).str('Nell Park').str('14 Cedar').str('Bus driver')
      .optU32(null).u8(3).u8(0).str('Looking for Bill').optStr('Coasters').bool(true).bool(false)
      .u32(1).u32(1).str('Bill')
      .u32(1).str('Nell arrived.')
      .bytes();
    const active = decodeActiveGathering(activeBuf)!;
    expect(active.id).toBe(42n);
    expect(active.guests[0]?.status).toBe('on_lot');
    expect(active.guests[0]?.unmetResidents).toEqual([{ simId: 1, name: 'Bill' }]);

    const hoodBuf = new BinaryWriter()
      .u32(4).u32(3).u32(3).u32(1)
      .u32(10001).str('Nell Park').str('Park').str('14 Cedar').str('visiting').str('Visiting your house')
      .str('neighborhood').str('Bus driver').str('Day').optStr('Coasters').u16(2).f32(0.4)
      .bool(true).str('Brought a coaster').optU32(20)
      .bytes();
    const hood = decodeNeighborhoodOverview(hoodBuf)!;
    expect(hood.neighbors[0]?.locationKind).toBe('visiting');
    expect(hood.neighbors[0]?.onLotEntity).toBe(20);
  });

  it('rejects malformed booleans, unsafe i64 values, non-finite floats, invalid UTF-8, and unknown wire tags', () => {
    const plannerBytes = (activeFlag: number, foodCost: bigint, feeling: number, nameBytes?: number[]) => {
      const w = new BinaryWriter()
        .u32(2).u32(2);
      if (nameBytes) {
        w.u32(nameBytes.length);
        for (const byte of nameBytes) w.u8(byte);
      } else {
        w.str('Casey');
      }
      const raw = w.u32(18).u32(16).u32(3).i64(foodCost).i64(18200n).u8(activeFlag)
        .u32(1).u32(10001).str('Nell Park').str('Park').str('14 Cedar').str('Bus driver')
        .str('Day').bool(false).bool(false).f32(feeling).bool(true).optStr(null)
        .optStr(null).optU32(null).optStr(null)
        .bytes();
      return raw;
    };

    expect(() => decodeGatheringPlanner(plannerBytes(2, 900n, 0.5))).toThrow(/boolean/i);
    expect(() => decodeGatheringPlanner(plannerBytes(0, BigInt(Number.MAX_SAFE_INTEGER) + 2n, 0.5))).toThrow(/safe range/i);
    expect(() => decodeGatheringPlanner(plannerBytes(0, 900n, Number.NaN))).toThrow(/float/i);
    expect(() => decodeGatheringPlanner(plannerBytes(0, 900n, Number.POSITIVE_INFINITY))).toThrow(/float/i);
    expect(() => decodeGatheringPlanner(plannerBytes(0, 900n, 0.5, [0xff]))).toThrow();

    const badPhase = new BinaryWriter()
      .u64(1n).str('Dinner').u32(2).str('Casey').u8(99).u64(1n).u64(2n)
      .i64(100).bool(false).u16(0).u16(0).bool(false).u32(0).u32(0).bytes();
    expect(() => decodeActiveGathering(badPhase)).toThrow(/phase/i);

    const badStatus = new BinaryWriter()
      .u64(1n).str('Dinner').u32(2).str('Casey').u8(2).u64(1n).u64(2n)
      .i64(100).bool(false).u16(0).u16(0).bool(false)
      .u32(1).u32(10001).optU32(null).str('Nell').str('14 Cedar').str('Bus driver')
      .optU32(null).u8(99).u8(0).str('Goal').optStr(null).bool(false).bool(false).u32(0)
      .u32(0).bytes();
    expect(() => decodeActiveGathering(badStatus)).toThrow(/status/i);

    const badDecline = new BinaryWriter()
      .u64(1n).str('Dinner').u32(2).str('Casey').u8(2).u64(1n).u64(2n)
      .i64(100).bool(false).u16(0).u16(0).bool(false)
      .u32(1).u32(10001).optU32(null).str('Nell').str('14 Cedar').str('Bus driver')
      .optU32(null).u8(1).u8(99).str('Goal').optStr(null).bool(false).bool(false).u32(0)
      .u32(0).bytes();
    expect(() => decodeActiveGathering(badDecline)).toThrow(/decline/i);

    const badLocation = new BinaryWriter()
      .u32(4).u32(3).u32(3).u32(1)
      .u32(10001).str('Nell').str('Park').str('14 Cedar').str('orbit').str('In orbit')
      .str('neighborhood').str('Bus driver').str('Day').optStr(null).u16(0).f32(0)
      .bool(true).str('Summary').optU32(null).bytes();
    expect(() => decodeNeighborhoodOverview(badLocation)).toThrow(/location/i);
  });
});

describe('visitor isolation and menus', () => {
  it('excludes visitors from householdMembers', () => {
    const source: HouseholdRosterSource = {
      count: 3,
      ids: () => new Uint32Array([1, 2, 20]),
      simIds: () => new Uint32Array([1, 2, 10001]),
      simName: (entity) => (entity === 1 ? 'Bill' : entity === 2 ? 'Casey' : 'Nell Park'),
      isVisitor: (entity) => entity === 20,
      selectedIndex: () => 1,
      select: () => true,
    };
    expect(householdMembers(source).map((m) => m.name)).toEqual(['Bill', 'Casey']);
  });

  it('routes left-click on a visitor to onVisitorPicked instead of selecting them', () => {
    const select = vi.fn(() => true);
    const onVisitorPicked = vi.fn();
    const target = {
      count: 1,
      positions: () => new Float32Array([4, 4]),
      kinds: () => new Uint32Array([0]),
      ids: () => new Uint32Array([20]),
      sprites: () => new Uint32Array([0]),
      activities: () => new Uint32Array([0]),
      selectedIndex: () => 1,
      select,
      isVisitor: (e: number) => e === 20,
      useObject: () => true,
      useObjectFirst: () => true,
      talkTo: () => true,
      talkToFirst: () => true,
      cancelIntents: () => true,
      entityName: () => 'Nell Park',
      interactionLabels: () => [],
      socialLabels: () => ['Chat'],
    } as unknown as MenuTarget;

    const outcome = handleLeftClick(
      target,
      { x: 10, y: 10 },
      0,
      0,
      false,
      1,
      false,
      () => {},
      () => {},
      { entity: 20, isAgent: true },
      onVisitorPicked,
    );
    expect(outcome).toEqual({ kind: 'none' });
    expect(select).not.toHaveBeenCalled();
    expect(onVisitorPicked).toHaveBeenCalledWith(20);

    const menu = resolveRightClick(target, { x: 10, y: 10 }, 0, 0, 1, false, { entity: 20, isAgent: true });
    expect(menu?.entries.some((e) => e.action.kind === 'view-gathering')).toBe(true);
    expect(menu?.entries.some((e) => e.action.kind === 'talk')).toBe(true);
  });

  it('does not add Plan get-together or View get-together to dining table menus', () => {
    let active: { id: bigint } | null = null;
    const base = {
      selectedIndex: () => 1,
      entityName: () => 'Dining table',
      interactionLabels: () => ['Sit', 'Eat'],
      tableActions: () => new Uint32Array([0, 1]),
      activeGathering: () => active,
    };
    const idleMenu = surfaceMenuEntries(base, 5);
    expect(idleMenu.entries.some((e) => e.action.kind === 'plan-gathering')).toBe(false);
    expect(idleMenu.entries.some((e) => e.action.kind === 'view-gathering')).toBe(false);

    active = { id: 1n };
    const activeMenu = surfaceMenuEntries(base, 5);
    expect(activeMenu.entries.some((e) => e.action.kind === 'view-gathering')).toBe(false);
    expect(activeMenu.entries.some((e) => e.action.kind === 'plan-gathering')).toBe(false);
  });
});

describe('GatheringPanel and PeoplePanel neighbors', () => {
  it('calculates upfront cost including sibling plus-one and forwards plusOneSimId when scheduling', () => {
    const doc = fakeDocument();
    const root = new FakeNode('section');
    const planner = samplePlanner();
    const scheduleGathering = vi.fn(() => true);
    const source: GatheringPanelSource = {
      clockTick: () => 240,
      dayTicks: () => 360,
      weekdayIndex: () => 4,
      gatheringPlanner: (_h, hour) => ({ ...planner, startHour: hour }),
      activeGathering: () => null,
      scheduleGathering,
      introduceGatheringGuest: () => true,
      callGatheringDinner: () => true,
      endGathering: () => true,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc, root as unknown as HTMLElement, source);
    panel.openPlanner(2);

    // 3 residents + 1 auto-selected neighbor = 4 diners ($36).
    expect(root.textJoined()).toContain('Food for 4 (3 home, 1 guest) · Pay now');
    expect(root.textJoined()).toContain('$36');

    const checkboxes = root.findAll((n) => n.tag === 'input' && n.type === 'checkbox');
    // Second checkbox is Owen Park (optional plus-one for Nell Park).
    expect(checkboxes[1]?.disabled).toBe(false);
    checkboxes[1].checked = true;
    checkboxes[1].dispatch('change');

    expect(root.textJoined()).toContain('Food for 5 (3 home, 2 guests) · Pay now');
    expect(root.textJoined()).toContain('$45');

    const sendBtn = root.findAll((n) => n.tag === 'button' && n.textContent === 'Pay and send invitations')[0];
    sendBtn.dispatch('click');
    expect(scheduleGathering).toHaveBeenCalledWith(2, 16, [10001], [10002]);
  });

  it('renders active gathering actions and dispatches introduce, dinner, and end commands', () => {
    const doc = fakeDocument();
    const root = new FakeNode('section');
    const introduceGatheringGuest = vi.fn(() => true);
    const callGatheringDinner = vi.fn(() => true);
    const endGathering = vi.fn(() => true);
    let current = sampleActive();
    const source: GatheringPanelSource = {
      clockTick: () => 460,
      dayTicks: () => 360,
      count: 1,
      ids: () => new Uint32Array([2]),
      simIds: () => new Uint32Array([2]),
      gatheringPlanner: () => null,
      activeGathering: () => current,
      scheduleGathering: () => true,
      introduceGatheringGuest,
      callGatheringDinner,
      endGathering,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc, root as unknown as HTMLElement, source);
    expect(panel.openActive()).toBe(true);
    const activeMoreHint = root.querySelector<FakeNode>('[data-more-hint="true"]');
    expect(activeMoreHint).not.toBeNull();
    expect(activeMoreHint?.textContent).toBe('More guests below');
    expect(activeMoreHint?.hidden).toBe(true);
    expect(root.textJoined()).toContain('1 guest here');
    expect(root.textJoined()).toContain('Looking for Bill');
    expect(root.textJoined()).toContain('Habit: Put a coaster under an unattended mug.');
    expect(root.textJoined()).not.toContain('Invitations sent');

    const intro = root.findAll((n) => n.tag === 'button' && n.textContent === 'Introduce Nell to Bill')[0];
    intro.dispatch('click');
    expect(introduceGatheringGuest).toHaveBeenCalledWith(2, 10001, 1);

    const dinner = root.findAll((n) => n.tag === 'button' && n.textContent === 'Call everyone to dinner')[0];
    dinner.dispatch('click');
    expect(callGatheringDinner).toHaveBeenCalledWith(2);

    current = sampleActive({ dinnerCalled: true, dinnersServed: 4, extraDinnersServed: 0 });
    panel.update();
    const dinnerStatusEl = root.findAll(
      (n) => n.tag === 'p' && n.className.includes('gathering-dinner-status'),
    )[0];
    expect(dinnerStatusEl).toBeDefined();
    expect(dinnerStatusEl?.textContent).toBe('Dinner served for 4 diners.');
    expect(root.textJoined()).toContain('Dinner served for 4 diners.');
    expect(root.findAll((n) => n.tag === 'button' && Boolean(n.textContent?.includes('Dinner served')))).toHaveLength(0);
    expect(root.textJoined()).not.toContain('extra');

    const end = root.findAll((n) => n.tag === 'button' && n.textContent === 'End get-together')[0];
    end.dispatch('click');
    expect(endGathering).toHaveBeenCalledWith(false);
  });

  it('renders Neighbors section inside PeoplePanel', () => {
    const doc = fakeDocument();
    const caption = new FakeNode('summary');
    const empty = new FakeNode('p');
    const list = new FakeNode('div');
    const neighbors = new FakeNode('div');
    const onPlan = vi.fn();
    const onView = vi.fn();

    const overview: NeighborhoodOverview = {
      lotCount: 4,
      workplaceCount: 3,
      householdCount: 3,
      neighbors: [
        {
          simId: 10001,
          name: 'Nell Park',
          householdName: 'Park',
          homeLotName: '14 Cedar Lane',
          locationKind: 'visiting',
          locationLabel: 'Visiting your house',
          tier: 'neighborhood',
          careerTitle: 'Bus driver',
          shiftSummary: 'Day shift',
          habitLabel: 'Puts coasters under mugs',
          habitCount: 1,
          feelingWithSelected: 0.4,
          metByHousehold: true,
          lastStorySummary: '',
          onLotEntity: 20,
        },
      ],
    };

    const source: PeoplePanelSource = {
      count: 1,
      ids: () => new Uint32Array([1]),
      simIds: () => new Uint32Array([1]),
      simName: () => 'Bill',
      selectedIndex: () => 1,
      select: () => true,
      relationshipsOf: () => new Float32Array(0),
      neighborhoodOverview: () => overview,
      activeGathering: () => null,
    };

    const surface = createPeoplePanelSurface(
      doc,
      caption as unknown as HTMLElement,
      empty as unknown as HTMLElement,
      list as unknown as HTMLElement,
      {
        neighbors: neighbors as unknown as HTMLElement,
        onPlanGathering: onPlan,
        onViewGathering: onView,
      },
    );
    surface.render(peoplePanelView(source));
    expect(neighbors.hidden).toBe(false);
    expect(neighbors.textJoined()).toContain('Nell Park');
    expect(neighbors.textJoined()).toContain('Visiting your house · 14 Cedar Lane');
    expect(neighbors.textJoined()).toContain('Habit: Puts coasters under mugs');

    const planBtn = neighbors.findAll((n) => n.tag === 'button' && n.textContent === 'Plan get-together')[0];
    planBtn.dispatch('click');
    expect(onPlan).toHaveBeenCalledTimes(1);

    const visitBtn = neighbors.findAll((n) => n.tag === 'button' && n.textContent === 'View get-together')[0];
    visitBtn.dispatch('click');
    expect(onView).toHaveBeenCalledTimes(1);
  });

  it('deduplicates nested sibling plus-ones, promotes when sponsor is busy, and blocks unavailable plus-ones', () => {
    const doc = fakeDocument();
    const root = new FakeNode('section');
    const owenOption = {
      simId: 10002,
      name: 'Owen Park',
      householdName: 'Park household',
      homeLotName: '14 Cedar Lane',
      careerTitle: 'Line cook',
      shiftSummary: '08:00 to 16:00',
      workConflict: false,
      distrustRefusal: false,
      feelingWithHost: 0.3,
      metHousehold: true,
      habitLabel: null,
      habitDetail: null,
      plusOneSimId: null,
      plusOneName: null,
    };
    const base = samplePlanner();
    let current = samplePlanner({
      neighbors: [base.neighbors[0], owenOption, base.neighbors[1]],
    });
    const source: GatheringPanelSource = {
      clockTick: () => 240,
      dayTicks: () => 360,
      weekdayIndex: () => 4,
      gatheringPlanner: (_h, hour) => ({ ...current, startHour: hour }),
      activeGathering: () => null,
      scheduleGathering: () => true,
      introduceGatheringGuest: () => true,
      callGatheringDinner: () => true,
      endGathering: () => true,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc, root as unknown as HTMLElement, source);
    panel.openPlanner(2);

    // Owen appears only once as Nell's indented plus-one (3 checkboxes total: Nell, Owen plus-one, Ruth).
    const checkboxes = root.findAll((n) => n.tag === 'input' && n.type === 'checkbox');
    expect(checkboxes).toHaveLength(3);
    checkboxes[1].checked = true;
    checkboxes[1].dispatch('change');
    expect(root.textJoined()).toContain('Food for 5');

    // If Owen has a shift conflict, his nested plus-one checkbox disables and shows the reason.
    current = samplePlanner({
      neighbors: [
        base.neighbors[0],
        { ...owenOption, workConflict: true, shiftSummary: '18:00 to 02:00' },
        base.neighbors[1],
      ],
    });
    panel.update();
    const blockedBoxes = root.findAll((n) => n.tag === 'input' && n.type === 'checkbox');
    expect(blockedBoxes[1]?.disabled).toBe(true);
    expect(blockedBoxes[1]?.checked).toBe(false);
    expect(root.textJoined()).toContain('Food for 4');
    expect(root.textJoined()).toContain('Working 18:00 to 02:00');

    // If sponsor Nell has a shift conflict while Owen is free, Owen promotes ahead of blocked neighbors.
    current = samplePlanner({
      neighbors: [
        { ...base.neighbors[0], workConflict: true, shiftSummary: '18:00 to 02:00' },
        owenOption,
        base.neighbors[1],
      ],
    });
    panel.update();
    const promotedBoxes = root.findAll((n) => n.tag === 'input' && n.type === 'checkbox');
    expect(promotedBoxes).toHaveLength(3);
    expect(promotedBoxes[0]?.disabled).toBe(false);
    expect(promotedBoxes[1]?.disabled).toBe(true);
    expect(root.textJoined().indexOf('Owen Park')).toBeLessThan(root.textJoined().indexOf('Nell Park'));
  });

  it('uses Greet for self-introductions and avoids duplicating home street labels', () => {
    const doc = fakeDocument();
    const root = new FakeNode('section');
    const hostIntro = sampleActive({
      hostSimId: 2,
      guests: [
        {
          ...sampleActive().guests[0],
          unmetResidents: [{ simId: 2, name: 'Casey' }],
        },
      ],
    });
    const source: GatheringPanelSource = {
      clockTick: () => 460,
      dayTicks: () => 360,
      count: 1,
      ids: () => new Uint32Array([2]),
      simIds: () => new Uint32Array([2]),
      gatheringPlanner: () => null,
      activeGathering: () => hostIntro,
      scheduleGathering: () => true,
      introduceGatheringGuest: () => true,
      callGatheringDinner: () => true,
      endGathering: () => true,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc, root as unknown as HTMLElement, source);
    expect(panel.openActive()).toBe(true);
    expect(root.findAll((n) => n.tag === 'button' && n.textContent === 'Greet Nell')).toHaveLength(1);

    const caption = new FakeNode('summary');
    const empty = new FakeNode('p');
    const list = new FakeNode('div');
    const neighbors = new FakeNode('div');
    const peopleSource: PeoplePanelSource = {
      count: 1,
      ids: () => new Uint32Array([1]),
      simIds: () => new Uint32Array([1]),
      simName: () => 'Bill',
      selectedIndex: () => 1,
      select: () => true,
      relationshipsOf: () => new Float32Array(0),
      neighborhoodOverview: () => ({
        lotCount: 4,
        workplaceCount: 3,
        householdCount: 3,
        neighbors: [
          {
            simId: 10001,
            name: 'Nell Park',
            householdName: 'Park',
            homeLotName: '14 Cedar Lane',
            locationKind: 'home',
            locationLabel: 'At 14 Cedar Lane',
            tier: 'neighborhood',
            careerTitle: 'Bus driver',
            shiftSummary: '08:00 to 16:00',
            habitLabel: null,
            habitCount: 0,
            feelingWithSelected: 0,
            metByHousehold: false,
            lastStorySummary: '',
            onLotEntity: null,
          },
        ],
      }),
      activeGathering: () => null,
    };
    createPeoplePanelSurface(doc, caption as unknown as HTMLElement, empty as unknown as HTMLElement, list as unknown as HTMLElement, {
      neighbors: neighbors as unknown as HTMLElement,
    }).render(peoplePanelView(peopleSource));
    expect(neighbors.textJoined()).toContain('At home · 14 Cedar Lane');
    expect(neighbors.textJoined()).not.toContain('14 Cedar Lane · At 14 Cedar Lane');
  });

  it('preserves keyboard focus across planner guest, plus-one, and start-hour toggles', () => {
    const doc = fakeDocument() as unknown as {
      activeElement: FakeNode | null;
      createElement(tag: string): FakeNode;
      getElementById(id: string): null;
      defaultView: null;
    };
    const root = doc.createElement('section');
    const source: GatheringPanelSource = {
      clockTick: () => 400,
      dayTicks: () => 360,
      count: 1,
      ids: () => new Uint32Array([2]),
      simIds: () => new Uint32Array([2]),
      gatheringPlanner: (_host, startHour) => samplePlanner({ startHour }),
      activeGathering: () => null,
      scheduleGathering: () => true,
      introduceGatheringGuest: () => true,
      callGatheringDinner: () => true,
      endGathering: () => true,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc as unknown as Document, root as unknown as HTMLElement, source);
    panel.openPlanner(2, 18);

    const initialGuest = root.querySelector<FakeNode>('[data-guest-sim="10001"]')!;
    expect(initialGuest.checked).toBe(true);
    initialGuest.focus();
    initialGuest.checked = false;
    initialGuest.dispatch('change');
    expect(doc.activeElement?.getAttribute('data-guest-sim')).toBe('10001');
    expect(doc.activeElement?.checked).toBe(false);

    const uncheckedGuest = doc.activeElement!;
    uncheckedGuest.checked = true;
    uncheckedGuest.dispatch('change');
    expect(doc.activeElement?.getAttribute('data-guest-sim')).toBe('10001');
    expect(doc.activeElement?.checked).toBe(true);

    const plusOne = root.querySelector<FakeNode>('[data-plus-one-sim="10002"]')!;
    expect(plusOne.disabled).toBe(false);
    plusOne.focus();
    plusOne.checked = true;
    plusOne.dispatch('change');
    expect(doc.activeElement?.getAttribute('data-plus-one-sim')).toBe('10002');
    expect(doc.activeElement?.checked).toBe(true);

    const hourPill = root.querySelector<FakeNode>('[data-hour="19"]')!;
    expect(hourPill.getAttribute('aria-pressed')).toBe('false');
    hourPill.focus();
    hourPill.dispatch('click');
    expect(doc.activeElement?.getAttribute('data-hour')).toBe('19');
    expect(doc.activeElement?.getAttribute('aria-pressed')).toBe('true');
  });

  it('keeps Now live across an hour rollover instead of scheduling tomorrow at the stale hour', () => {
    const doc = fakeDocument();
    const root = new FakeNode('section');
    let currentHour = 0;
    const scheduleGathering = vi.fn(() => true);
    const source: GatheringPanelSource = {
      clockTick: () => (currentHour === 0 ? 55 : 65),
      dayTicks: () => 1440,
      weekdayIndex: () => 0,
      gatheringPlanner: (_host, startHour) => samplePlanner({ startHour, currentHour }),
      activeGathering: () => null,
      scheduleGathering,
      introduceGatheringGuest: () => true,
      callGatheringDinner: () => true,
      endGathering: () => true,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc, root as unknown as HTMLElement, source);
    panel.openPlanner(2);

    // Clock advances from 00:55 into hour 1 before the user clicks Pay and send invitations.
    currentHour = 1;
    panel.update();
    const sendBtn = root.findAll((n) => n.tag === 'button' && n.textContent === 'Pay and send invitations')[0];
    sendBtn.dispatch('click');
    expect(scheduleGathering).toHaveBeenCalledWith(2, 1, [10001], []);
  });

  it('explains disabled Call everyone to dinner, labels Invited tomorrow guests, and notes refund on cancel', () => {
    const doc = fakeDocument();
    const root = new FakeNode('section');
    let current = sampleActive({
      phase: 'planned',
      startTick: 1440n,
      endTick: 1680n,
      foodCostCents: 3600,
      canCallDinner: false,
      guests: [
        {
          ...sampleActive().guests[1],
          name: 'Tessa Bell',
          plusOneOf: null,
          status: 'invited',
        },
      ],
    });
    let clockTick = 74;
    let residentCount = 1;
    const source: GatheringPanelSource = {
      clockTick: () => clockTick,
      dayTicks: () => 1440,
      get count() {
        return residentCount;
      },
      ids: () => (residentCount > 0 ? new Uint32Array([2]) : new Uint32Array([])),
      simIds: () => (residentCount > 0 ? new Uint32Array([2]) : new Uint32Array([])),
      gatheringPlanner: () => null,
      activeGathering: () => current,
      scheduleGathering: () => true,
      introduceGatheringGuest: () => true,
      callGatheringDinner: () => true,
      endGathering: () => true,
      takeGatheringFeedback: () => null,
    };
    const panel = new GatheringPanel(doc, root as unknown as HTMLElement, source);
    expect(panel.openActive()).toBe(true);
    expect(root.textJoined()).toContain('Starts tomorrow at 00:00');
    expect(root.textJoined()).toContain('Invited');
    expect(root.textJoined()).not.toContain('On the way');
    expect(root.textJoined()).toContain('Available once the get-together starts and a guest arrives.');
    expect(root.textJoined()).toContain('Canceling before start refunds $36 (100%).');

    clockTick = 1440;
    panel.update();
    expect(root.textJoined()).toContain('Starts at 00:00');
    expect(root.textJoined()).not.toContain('Starts tomorrow at 00:00');

    current = sampleActive({
      phase: 'arriving',
      canCallDinner: false,
      guests: [{ ...sampleActive().guests[1], status: 'en_route' }],
    });
    panel.update();
    expect(root.textJoined()).toContain('1 on the way');
    expect(root.textJoined()).toContain('Available once a guest arrives.');

    current = sampleActive({
      phase: 'wrapping_up',
      canCallDinner: false,
      guests: [{ ...sampleActive().guests[1], status: 'on_lot' }],
    });
    panel.update();
    expect(root.textJoined()).toContain('This get-together is already wrapping up.');
    expect(root.textJoined()).not.toContain('Available while the host is home during the get-together.');

    residentCount = 0;
    current = sampleActive({
      phase: 'active',
      canCallDinner: true,
      guests: [{ ...sampleActive().guests[1], status: 'on_lot' }],
    });
    panel.update();
    expect(root.textJoined()).toContain('Select a living household resident to call dinner.');
  });

  it('shows a non-masked More neighbors below cue when the People sheet overflows', () => {
    const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
    const css = readFileSync(new URL('../src/ui/gathering-panel.css', import.meta.url), 'utf8');
    expect(html).toContain('id="sim-sheet-more"');
    expect(html).toContain('More neighbors below');
    expect(css).toContain("#sim-sheet-content:has(> #sim-people:not([hidden]))[data-more-below='true'] + #sim-sheet-more");
  });
});

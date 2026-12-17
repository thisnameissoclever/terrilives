import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { CardGamePanel, type CardGamePanelSource } from '../src/ui/card-game-panel.js';
import type { ActiveCareerOfferView } from '../src/career-minigames/codec.js';
import { getMinigameDefinition, registeredMinigameIds } from '../src/career-minigames/catalog.js';
import { SeededRng } from '../src/career-minigames/rng.js';
import type { MinigameProgress, MinigameResult } from '../src/career-minigames/types.js';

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
  parentNode: FakeNode | null = null;
  readonly style: Record<string, string> = {};
  readonly dataset: Record<string, string> = {};
  readonly attributes = new Map<string, string>();
  readonly children = new FakeChildList();
  readonly classList = new FakeClassList();
  private readonly listeners = new Map<string, ((event: { type: string }) => void)[]>();

  constructor(
    readonly tag: string,
    private readonly ownerDoc: FakeDocument,
  ) {}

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

  append(...nodes: FakeNode[]): void {
    for (const n of nodes) {
      n.parentNode = this;
      this.children.push(n);
    }
  }

  replaceChildren(...nodes: FakeNode[]): void {
    for (const c of this.children) c.parentNode = null;
    this.children.splice(0, this.children.length);
    this.append(...nodes);
  }

  addEventListener(type: string, handler: (event: { type: string }) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(handler);
    this.listeners.set(type, list);
  }

  click(): void {
    if (this.disabled) return;
    for (const handler of this.listeners.get('click') ?? []) handler({ type: 'click' });
  }

  focus(): void {
    this.ownerDoc.activeElement = this;
  }

  getBoundingClientRect() {
    return { top: 8, bottom: 300, left: 8, right: 378, width: 370, height: 292 };
  }

  querySelector<T>(selector: string): T | null {
    return (this.querySelectorAll<FakeNode>(selector)[0] ?? null) as T | null;
  }

  querySelectorAll<T>(selector: string): T[] {
    return this.findAll((node) => {
      if (selector === 'button') return node.tag === 'button';
      if (selector.startsWith('.')) {
        return node.className.split(/\s+/).includes(selector.slice(1)) || node.classList.contains(selector.slice(1));
      }
      const attrEq = /^\[([a-zA-Z0-9_-]+)=["']([^"']+)["']\]$/.exec(selector);
      if (attrEq) return node.getAttribute(attrEq[1]) === attrEq[2];
      const attrHas = /^\[([a-zA-Z0-9_-]+)\]$/.exec(selector);
      if (attrHas) return node.attributes.has(attrHas[1]);
      return node.tag === selector;
    }) as unknown as T[];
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

class FakeDocument {
  activeElement: FakeNode | null = null;
  defaultView = null;

  createElement(tag: string): FakeNode {
    return new FakeNode(tag, this);
  }

  getElementById(): null {
    return null;
  }
}

function makeOffer(minigameId: string, maxSteps: number, maxBonusCents: number): ActiveCareerOfferView {
  return {
    offerId: 500n,
    entity: 0,
    sim: 1,
    simName: 'Casey',
    career: 5,
    jobId: 'test_job',
    jobTitle: 'Worker',
    pathLabel: 'Path',
    minigameId,
    title: minigameId,
    ctaLabel: 'Play',
    headline: 'Headline',
    subtext: 'Subtext',
    seed: 0x0ddc_0ffe_e123_4567n,
    maxSteps,
    maxBonusCents,
    offeredAtTick: 100n,
    shiftStartTick: 60n,
    shiftEndTick: 300n,
  };
}

function mountGame(minigameId: string, maxSteps: number, maxBonusCents: number) {
  const fakeDoc = new FakeDocument();
  const stage = new FakeNode('div', fakeDoc);
  const def = getMinigameDefinition(minigameId);
  expect(def, `Missing minigame definition for ${minigameId}`).toBeDefined();
  let lastProgress: MinigameProgress | null = null;
  let completed: MinigameResult | null = null;
  const offer = makeOffer(minigameId, maxSteps, maxBonusCents);
  const instance = def!.mount({
    doc: fakeDoc as unknown as Document,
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

describe('Career minigames 32/32 TOML, Rust registry, and TS catalog parity', () => {
  it('matches all 32 career levels across careers.toml, JOB_MINIGAMES, and TS catalog 1-to-1', () => {
    const careersToml = readFileSync(new URL('../../content/careers.toml', import.meta.url), 'utf8');
    const rustRegistry = readFileSync(new URL('../../crates/terri-sim/src/career_minigames.rs', import.meta.url), 'utf8');

    const tomlJobIds: string[] = [];
    for (const block of careersToml.replace(/\r\n/g, '\n').split(/\n(?=\[\[)/)) {
      if (!block.startsWith('[[career.level]]')) continue;
      const idMatch = /^\s*id\s*=\s*"([^"]+)"/m.exec(block);
      expect(idMatch, 'Missing id inside career.level block').toBeTruthy();
      tomlJobIds.push(idMatch![1]);
    }
    expect(tomlJobIds).toHaveLength(32);
    expect(new Set(tomlJobIds).size).toBe(32);

    const rustEntries: Array<{ jobId: string; minigameId: string }> = [];
    for (const spec of rustRegistry.matchAll(/JobMinigameSpec\s*\{([\s\S]*?)\}/g)) {
      const jobMatch = /job_id:\s*"([^"]+)"/.exec(spec[1]);
      const mgMatch = /minigame_id:\s*"([^"]+)"/.exec(spec[1]);
      if (jobMatch && mgMatch) {
        rustEntries.push({ jobId: jobMatch[1], minigameId: mgMatch[1] });
      }
    }
    expect(rustEntries).toHaveLength(32);
    expect(rustEntries.map((e) => e.jobId).sort()).toEqual([...tomlJobIds].sort());

    const tsIds = registeredMinigameIds();
    expect(tsIds).toHaveLength(32);
    expect([...tsIds].sort()).toEqual(rustEntries.map((e) => e.minigameId).sort());
  });

  it('sets negative action intent on the card-game panel Close button', () => {
    const fakeDoc = new FakeDocument();
    const root = new FakeNode('section', fakeDoc);
    const source: CardGamePanelSource = {
      clockTick: () => 100,
      dayTicks: () => 1440,
      cardGameSetup: () => ({
        table: 1,
        host: 0,
        hostSimId: 0,
        freeChairs: 3,
        validDurations: [60, 120, 180],
        companions: [{ simId: 1, entity: 1, name: 'Casey', honesty: 75, nextShiftTick: null, available: true, reason: null }],
        hostReason: null,
      }),
      activeCardGames: () => [],
      entityCardGame: () => null,
      startCardGame: () => true,
      endCardGame: () => true,
      takeCardGameFeedback: () => null,
    };
    const panel = new CardGamePanel(fakeDoc as unknown as Document, root as unknown as HTMLElement, source, {
      onInspectRelationships: () => {},
      onFeedback: () => {},
    });
    panel.openSetup(0, 1);
    const closeBtn = root.querySelector<FakeNode>('.card-game-close')!;
    expect(closeBtn.getAttribute('data-action-intent')).toBe('negative');
  });
});

describe('Paths 5-8 catalog plays all 16 minigames end to end', () => {
  it('plays and completes all 4 Warehouse minigames', () => {
    // 1. One Trip
    const oneTrip = mountGame('one_trip', 3, 1500);
    let routeSteps = 0;
    while (!oneTrip.result && routeSteps < 200) {
      routeSteps += 1;
      const cells = oneTrip.stage.findAll((n) => n.attributes.has('data-trip-cell'));
      const pos = cells.findIndex((c) => c.textContent === 'Picker' || c.textContent === 'You (Dock)');
      const shelfSet = new Set(cells.map((c, idx) => (c.textContent === 'Shelf' ? idx : -1)).filter((x) => x >= 0));
      const blocked = new Set(cells.map((c, idx) => (c.textContent === 'Blocked' ? idx : -1)).filter((x) => x >= 0));
      const prev = new Map<number, number>([[pos, -1]]);
      const q = [pos];
      let target = -1;
      while (q.length > 0 && target < 0) {
        const cur = q.shift()!;
        const r = Math.floor(cur / 4);
        const col = cur % 4;
        for (const [nr, nc] of [[r - 1, col], [r + 1, col], [r, col - 1], [r, col + 1]]) {
          if (nr < 0 || nr >= 4 || nc < 0 || nc >= 4) continue;
          const nxt = nr * 4 + nc;
          if (blocked.has(nxt) || prev.has(nxt)) continue;
          prev.set(nxt, cur);
          if (shelfSet.size > 0 ? shelfSet.has(nxt) : nxt === 0) {
            target = nxt;
            break;
          }
          q.push(nxt);
        }
      }
      expect(target).toBeGreaterThanOrEqual(0);
      let step = target;
      while (prev.get(step) !== pos) step = prev.get(step)!;
      cells[step].click();
    }
    expect(oneTrip.result?.bonusCents).toBe(1500);
    oneTrip.instance.destroy();

    // 2. Push Comes to Shove (BFS in crate+player state space)
    const push = mountGame('push_comes_to_shove', 2, 1800);
    const cols = 5;
    const rows = 4;
    for (let floor = 0; floor < 2; floor++) {
      const cells = push.stage.findAll((n) => n.attributes.has('data-sokoban-cell'));
      let startPlayer = 0;
      const startCrates: number[] = [];
      const targetSet = new Set<number>();
      const wallSet = new Set<number>();
      cells.forEach((cell, idx) => {
        const t = cell.textContent;
        if (t === 'Lift') startPlayer = idx;
        if (t === 'Crate' || t === 'Parked') startCrates.push(idx);
        if (t === 'Pad' || t === 'Parked') targetSet.add(idx);
        if (t === 'Pillar') wallSet.add(idx);
      });
      const keyOf = (p: number, cr: readonly number[]) => `${p}:${[...cr].sort((a, b) => a - b).join(',')}`;
      const startKey = keyOf(startPlayer, startCrates);
      const prev = new Map<string, { from: string | null; dir: string | null }>([[startKey, { from: null, dir: null }]]);
      const q: Array<{ p: number; cr: number[]; key: string }> = [{ p: startPlayer, cr: startCrates, key: startKey }];
      let winKey: string | null = null;
      const dirs = [
        { id: 'up', dc: 0, dr: -1 },
        { id: 'down', dc: 0, dr: 1 },
        { id: 'left', dc: -1, dr: 0 },
        { id: 'right', dc: 1, dr: 0 },
      ];
      while (q.length > 0 && !winKey) {
        const cur = q.shift()!;
        const pc = cur.p % cols;
        const pr = Math.floor(cur.p / cols);
        for (const d of dirs) {
          const nc = pc + d.dc;
          const nr = pr + d.dr;
          if (nc < 0 || nc >= cols || nr < 0 || nr >= rows) continue;
          const nIdx = nr * cols + nc;
          if (wallSet.has(nIdx)) continue;
          const nextCrates = [...cur.cr];
          const cPos = nextCrates.indexOf(nIdx);
          if (cPos >= 0) {
            const bc = nc + d.dc;
            const br = nr + d.dr;
            if (bc < 0 || bc >= cols || br < 0 || br >= rows) continue;
            const bIdx = br * cols + bc;
            if (wallSet.has(bIdx) || nextCrates.includes(bIdx)) continue;
            nextCrates[cPos] = bIdx;
          }
          const nxtKey = keyOf(nIdx, nextCrates);
          if (prev.has(nxtKey)) continue;
          prev.set(nxtKey, { from: cur.key, dir: d.id });
          if (nextCrates.every((c) => targetSet.has(c))) {
            winKey = nxtKey;
            break;
          }
          q.push({ p: nIdx, cr: nextCrates, key: nxtKey });
        }
      }
      expect(winKey, `Sokoban floor ${floor} solvable`).not.toBeNull();
      const moveSeq: string[] = [];
      for (let k = winKey!; k; ) {
        const node = prev.get(k)!;
        if (!node.from || !node.dir) break;
        moveSeq.unshift(node.dir);
        k = node.from;
      }
      for (const dir of moveSeq) {
        push.stage.findAll((n) => n.getAttribute('data-sokoban-move') === dir)[0].click();
      }
    }
    expect(push.result?.bonusCents).toBe(1800);
    push.instance.destroy();

    // 3. A Fair Share
    const fair = mountGame('fair_share', 2, 2200);
    for (let r = 0; r < 2; r++) {
      const sendBtn = fair.stage.findAll((n) => n.attributes.has('data-send-carts'))[0];
      expect(sendBtn.disabled).toBe(true);
      const parcels = fair.stage.findAll((n) => n.attributes.has('data-parcel'));
      const weights = parcels.map((p) => Number(/\((\d+) kg\)/.exec(p.textContent!)![1]));
      const total = weights.reduce((a, b) => a + b, 0);
      const half = total / 2;
      // Search subsets of parcels for exact half sum and toggle only differences.
      let goalMask = -1;
      for (let mask = 1; mask < (1 << weights.length) - 1; mask++) {
        let sum = 0;
        for (let i = 0; i < weights.length; i++) if (mask & (1 << i)) sum += weights[i];
        if (sum === half) { goalMask = mask; break; }
      }
      expect(goalMask).toBeGreaterThan(0);
      parcels.forEach((btn, idx) => {
        const inB = btn.getAttribute('aria-pressed') === 'true';
        const wantB = Boolean(goalMask & (1 << idx));
        if (inB !== wantB) btn.click();
      });
      expect(sendBtn.disabled).toBe(false);
      sendBtn.click();
    }
    expect(fair.result?.bonusCents).toBe(2200);
    fair.instance.destroy();

    // 4. First Out
    const firstOut = mountGame('first_out', 2, 3000);
    for (let v = 0; v < 2; v++) {
      const pairs: Array<[string, string]> = [
        ['3', 'back'],
        ['2', 'mid'],
        ['1', 'door'],
      ];
      for (const [order, bay] of pairs) {
        firstOut.stage.findAll((n) => n.getAttribute('data-stop') === order)[0].click();
        firstOut.stage.findAll((n) => n.getAttribute('data-bay') === bay)[0].click();
      }
      const dispatch = firstOut.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Dispatch van')[0];
      expect(dispatch.disabled).toBe(false);
      dispatch.click();
    }
    expect(firstOut.result?.bonusCents).toBe(3000);
    firstOut.instance.destroy();
  });

  it('plays and completes all 4 Library minigames', () => {
    // 5. Return Cart
    const cart = mountGame('return_cart', 2, 1400);
    for (let c = 0; c < 2; c++) {
      const shelveBtn = cart.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Shelve cart')[0];
      expect(shelveBtn.disabled).toBe(true);
      // Selection-sort via slot clicks!
      for (let i = 0; i < 4; i++) {
        const spines = cart.stage.findAll((n) => n.attributes.has('data-spine'));
        const codes = spines.map((s) => Number(s.getAttribute('data-code')));
        let minIdx = i;
        for (let j = i + 1; j < codes.length; j++) {
          if (codes[j] < codes[minIdx]) minIdx = j;
        }
        if (minIdx !== i) {
          spines[i].click();
          spines[minIdx].click();
        }
      }
      expect(shelveBtn.disabled).toBe(false);
      shelveBtn.click();
    }
    expect(cart.result?.bonusCents).toBe(1400);
    cart.instance.destroy();

    // 6. It Had a Blue Cover
    const blue = mountGame('blue_cover', 2, 1600);
    for (let r = 0; r < 2; r++) {
      const match = blue.stage.findAll((n) => n.getAttribute('data-match') === 'true')[0];
      match.click();
    }
    expect(blue.result?.bonusCents).toBe(1600);
    blue.instance.destroy();

    // 7. Reading Chain
    const chain = mountGame('reading_chain', 2, 2200);
    for (let t = 0; t < 2; t++) {
      const handBtn = chain.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Hand trail to reader')[0];
      const text = chain.stage.allText();
      const startTags = /Start: [^\[]+\[([^\]]+)\]/.exec(text)![1].split(',').map((s) => s.trim());
      const goalTags = /Goal: [^\[]+\[([^\]]+)\]/.exec(text)![1].split(',').map((s) => s.trim());
      const cands = chain.stage.findAll((n) => n.attributes.has('data-chain-pick'));
      const tagsOf = (n: FakeNode) => n.getAttribute('data-tags')!.split(',');
      let pair: [FakeNode, FakeNode] | null = null;
      for (const a of cands) {
        if (!tagsOf(a).some((x) => startTags.includes(x))) continue;
        for (const b of cands) {
          if (a === b) continue;
          if (tagsOf(a).some((x) => tagsOf(b).includes(x)) && tagsOf(b).some((x) => goalTags.includes(x))) {
            pair = [a, b];
            break;
          }
        }
        if (pair) break;
      }
      expect(pair).not.toBeNull();
      chain.stage.findAll((n) => n.getAttribute('data-bridge-slot') === '0')[0].click();
      pair![0].click();
      chain.stage.findAll((n) => n.getAttribute('data-bridge-slot') === '1')[0].click();
      pair![1].click();
      expect(handBtn.disabled).toBe(false);
      handBtn.click();
    }
    expect(chain.result?.bonusCents).toBe(2200);
    chain.instance.destroy();

    // 8. One Box at the Book Sale
    const sale = mountGame('book_sale_box', 3, 2700);
    for (let a = 0; a < 3; a++) {
      const bidBtn = sale.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Place bid')[0];
      const boxes = sale.stage.findAll((n) => n.attributes.has('data-sale-box'));
      const search = (i: number): boolean => {
        if (!bidBtn.disabled) return true;
        if (i >= boxes.length) return false;
        boxes[i].click();
        if (search(i + 1)) return true;
        boxes[i].click();
        return search(i + 1);
      };
      expect(search(0)).toBe(true);
      bidBtn.click();
    }
    expect(sale.result?.bonusCents).toBe(2700);
    sale.instance.destroy();
  });

  it('plays and completes all 4 Restaurant kitchen minigames', () => {
    // 9. The Good Plates
    const plates = mountGame('good_plates', 3, 1200);
    while (!plates.result) {
      const nextPlate = plates.stage.findAll((n) => n.attributes.has('data-plate-id'))[0];
      const tool = nextPlate.getAttribute('data-plate-tool')!;
      plates.stage.findAll((n) => n.getAttribute('data-wash-tool') === tool)[0].click();
      nextPlate.click();
    }
    expect(plates.result?.bonusCents).toBe(1200);
    plates.instance.destroy();

    // 10. Everything at Once
    const sync = mountGame('everything_at_once', 2, 1600);
    for (let t = 0; t < 2; t++) {
      const fireBtn = sync.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Fire ticket')[0];
      // Extract cook durations from labels and equalize done minutes by raising shorter pans.
      for (let guard = 0; guard < 15 && fireBtn.disabled; guard++) {
        const items = sync.stage.findAll((n) => n.className.startsWith('cm-list-item'));
        const doneMins = items.map((row) => Number(/Done: min (\d+)/.exec(row.allText())![1]));
        const maxDone = Math.max(...doneMins);
        const needBump = doneMins.findIndex((d) => d < maxDone);
        if (needBump >= 0) {
          sync.stage.findAll((n) => n.getAttribute('data-pan-adjust') === `${needBump}:up`)[0].click();
        }
      }
      expect(fireBtn.disabled).toBe(false);
      fireBtn.click();
    }
    expect(sync.result?.bonusCents).toBe(1600);
    sync.instance.destroy();

    // 11. Table Seven Is Looking Over
    const table7 = mountGame('table_seven', 3, 2100);
    for (let c = 0; c < 3; c++) {
      const dishes = table7.stage.findAll((n) => n.attributes.has('data-pass-dish'));
      for (const d of dishes) {
        if (d.textContent?.includes('Table 7 [Warm]')) d.click();
      }
      const sendBtn = table7.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Send tray')[0];
      expect(sendBtn.disabled).toBe(false);
      sendBtn.click();
    }
    expect(table7.result?.bonusCents).toBe(2100);
    table7.instance.destroy();

    // 12. Specials Board
    const specials = mountGame('specials_board', 2, 3200);
    for (let m = 0; m < 2; m++) {
      const postBtn = specials.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Post specials board')[0];
      const dishes = specials.stage.findAll((n) => n.attributes.has('data-special-dish'));
      let solved = false;
      for (let i = 0; i < dishes.length && !solved; i++) {
        dishes[i].click();
        for (let j = i + 1; j < dishes.length && !solved; j++) {
          dishes[j].click();
          for (let k = j + 1; k < dishes.length && !solved; k++) {
            dishes[k].click();
            if (!postBtn.disabled) {
              solved = true;
              break;
            }
            dishes[k].click();
          }
          if (!solved) dishes[j].click();
        }
        if (!solved) dishes[i].click();
      }
      expect(solved).toBe(true);
      postBtn.click();
    }
    expect(specials.result?.bonusCents).toBe(3200);
    specials.instance.destroy();
  });

  it('plays and completes all 4 Buses minigames', () => {
    // 13. At the Curb
    const curb = mountGame('at_the_curb', 3, 1800);
    for (let s = 0; s < 3; s++) {
      const openBtn = curb.stage.findAll((n) => n.attributes.has('data-open-doors'))[0];
      for (let step = 0; step < 15 && openBtn.disabled; step++) {
        const text = curb.stage.allText();
        const m = /Bus nose: (\d+) m \| Boarding zone: (\d+) m to (\d+) m/.exec(text)!;
        const pos = Number(m[1]);
        const start = Number(m[2]);
        const end = Number(m[3]);
        if (pos < start) {
          const gap = start - pos;
          const ctrl = gap >= 18 ? 'fast' : gap >= 8 ? 'coast' : 'creep';
          curb.stage.findAll((n) => n.getAttribute('data-curb-step') === ctrl)[0].click();
        } else if (pos > end) {
          curb.stage.findAll((n) => n.getAttribute('data-curb-step') === 'back')[0].click();
        }
      }
      expect(openBtn.disabled).toBe(false);
      openBtn.click();
    }
    expect(curb.result?.bonusCents).toBe(1800);
    curb.instance.destroy();

    // 14. Everybody Fits
    const fits = mountGame('everybody_fits', 2, 2000);
    for (let r = 0; r < 2; r++) {
      const riders = fits.stage.findAll((n) => n.attributes.has('data-rider'));
      for (const rider of riders) {
        rider.click();
        const seatId = rider.getAttribute('data-wants-seat')!;
        fits.stage.findAll((n) => n.getAttribute('data-bus-seat') === seatId)[0].click();
      }
      const departBtn = fits.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Close doors & depart')[0];
      expect(departBtn.disabled).toBe(false);
      departBtn.click();
    }
    expect(fits.result?.bonusCents).toBe(2000);
    fits.instance.destroy();

    // 15. Exact Change
    const change = mountGame('exact_change', 3, 2400);
    for (let f = 0; f < 3; f++) {
      const rows = change.stage.findAll((n) => n.className === 'cm-list-item');
      const dueStr = rows.find((row) => row.children[0]?.textContent === 'Change due')!.children[1].textContent!;
      let remaining = Math.round(Number(dueStr.replace('$', '')) * 100);
      for (const coin of [100, 25, 10, 5]) {
        const btn = change.stage.findAll((n) => n.getAttribute('data-coin') === String(coin))[0];
        while (remaining >= coin) {
          btn.click();
          remaining -= coin;
        }
      }
      expect(remaining).toBe(0);
      change.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Hand change')[0].click();
    }
    expect(change.result?.bonusCents).toBe(2400);
    change.instance.destroy();

    // 16. The Bus Behind the Bus
    const spacing = mountGame('bus_behind_bus', 2, 3000);
    for (let r = 0; r < 2; r++) {
      const lockBtn = spacing.stage.findAll((n) => n.tag === 'button' && n.textContent === 'Lock timetable')[0];
      expect(lockBtn.disabled).toBe(true);
      // Buses start at [base, base+1, base+2]; shifting Bus #402 by +3 and Bus #403 by +6 gives [base, base+4, base+8].
      const plus2 = spacing.stage.findAll((n) => n.getAttribute('data-bus-adjust') === '1:up')[0];
      const plus3 = spacing.stage.findAll((n) => n.getAttribute('data-bus-adjust') === '2:up')[0];
      for (let i = 0; i < 3; i++) plus2.click();
      for (let i = 0; i < 6; i++) plus3.click();
      expect(lockBtn.disabled).toBe(false);
      lockBtn.click();
    }
    expect(spacing.result?.bonusCents).toBe(3000);
    spacing.instance.destroy();
  });
});

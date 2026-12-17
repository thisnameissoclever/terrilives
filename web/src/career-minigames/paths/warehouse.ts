import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

interface OneTripFloor {
  readonly shelves: readonly number[];
  readonly blocked: readonly number[];
  readonly par: number;
}

const ONE_TRIP_FLOORS: readonly OneTripFloor[] = [
  { shelves: [2, 11, 12], blocked: [5, 10], par: 16 },
  { shelves: [3, 8, 14], blocked: [4, 6], par: 16 },
  { shelves: [1, 10, 15], blocked: [5, 9], par: 16 },
];

export const ONE_TRIP_MINIGAME: MinigameDefinition = {
  id: 'one_trip',
  title: 'One Trip',
  instruction: 'Walk all three glowing shelves and return to Dock (top-left) within par moves.',
  timeLimitSec: 95,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalTrips = Math.max(1, ctx.offer.maxSteps);
    const floors = ctx.rng.shuffle(ONE_TRIP_FLOORS);
    let tripIdx = 0;
    let pos = 0;
    let moves = 0;
    let shelves = new Set<number>();
    let picked = new Set<number>();
    let blocked = new Set<number>();
    let par = 16;
    let overParCount = 0;

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const boardCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const grid = createEl(ctx.doc, 'div', 'cm-grid-board');
    grid.style.gridTemplateColumns = 'repeat(4, minmax(0, 1fr))';
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    boardCard.append(heading, grid, feedback);

    const ctrlCard = createEl(ctx.doc, 'div', 'cm-card');
    ctrlCard.append(createEl(ctx.doc, 'h3', '', 'Route Controls'));
    const navRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    for (const d of [
      { id: 'up', label: 'Up', dr: -1, dc: 0 },
      { id: 'down', label: 'Down', dr: 1, dc: 0 },
      { id: 'left', label: 'Left', dr: 0, dc: -1 },
      { id: 'right', label: 'Right', dr: 0, dc: 1 },
    ]) {
      const btn = createEl(ctx.doc, 'button', 'cm-pill-btn', d.label);
      btn.type = 'button';
      btn.setAttribute('data-route-move', d.id);
      btn.addEventListener('click', () => stepDir(d.dr, d.dc));
      navRow.append(btn);
    }
    const resetBtn = createEl(ctx.doc, 'button', 'hud-button', 'Reset route');
    resetBtn.type = 'button';
    ctrlCard.append(navRow, resetBtn);

    layout.append(boardCard, ctrlCard);
    ctx.stage.replaceChildren(layout);

    function startFloor(): void {
      const f = floors[tripIdx % floors.length];
      pos = 0;
      moves = 0;
      shelves = new Set(f.shelves);
      picked = new Set<number>();
      blocked = new Set(f.blocked);
      par = f.par;
      ctx.onProgress({
        step: tripIdx,
        maxSteps: totalTrips,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, tripIdx, totalTrips),
        label: `Pick list ${tripIdx + 1} of ${totalTrips}`,
      });
      render();
    }

    function isAdjacent(a: number, b: number): boolean {
      const dr = Math.abs(Math.floor(a / 4) - Math.floor(b / 4));
      const dc = Math.abs((a % 4) - (b % 4));
      return dr + dc === 1;
    }

    function moveTo(target: number): void {
      if (blocked.has(target) || !isAdjacent(pos, target)) return;
      pos = target;
      moves += 1;
      if (shelves.has(target) && !picked.has(target)) {
        picked.add(target);
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent =
          picked.size === shelves.size
            ? 'All items picked! Head back to Dock (top-left).'
            : `Grabbed shelf item (${picked.size}/${shelves.size}).`;
      }
      if (picked.size === shelves.size && pos === 0) {
        if (moves > par) overParCount += 1;
        tripIdx += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, tripIdx, totalTrips);
        if (tripIdx >= totalTrips) {
          const factor = overParCount > 0 ? Math.max(0.7, 1 - overParCount * 0.1) : 1;
          ctx.onComplete({
            bonusCents: Math.round(earned * factor),
            score: Math.max(1, totalTrips - overParCount),
            maxScore: totalTrips,
            summary: `Cleared all ${totalTrips} picking lists back to the dock cleanly.`,
          });
          return;
        }
        startFloor();
        return;
      }
      render();
    }

    function stepDir(dr: number, dc: number): void {
      const r = Math.floor(pos / 4) + dr;
      const c = (pos % 4) + dc;
      if (r < 0 || r >= 4 || c < 0 || c >= 4) return;
      moveTo(r * 4 + c);
    }

    function render(): void {
      heading.textContent = `Aisle Map \u00b7 List ${tripIdx + 1}/${totalTrips} | Moves: ${moves}/${par}`;
      const cells: HTMLButtonElement[] = [];
      for (let i = 0; i < 16; i++) {
        const isHere = pos === i;
        const isDock = i === 0;
        const isBlocked = blocked.has(i);
        const isShelf = shelves.has(i) && !picked.has(i);
        const label = isHere
          ? isDock
            ? 'You (Dock)'
            : 'Picker'
          : isDock
            ? 'Dock'
            : isBlocked
              ? 'Blocked'
              : isShelf
                ? 'Shelf'
                : picked.has(i)
                  ? 'Picked'
                  : 'Open';
        const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', label);
        btn.type = 'button';
        btn.style.textAlign = 'center';
        btn.setAttribute('data-trip-cell', String(i));
        const adj = isAdjacent(pos, i) && !isBlocked;
        btn.disabled = !adj;
        if (isHere || isShelf) btn.classList.add('is-done');
        if (isBlocked) btn.classList.add('is-wrong');
        if (adj) btn.addEventListener('click', () => moveTo(i));
        cells.push(btn);
      }
      grid.replaceChildren(...cells);
    }

    resetBtn.addEventListener('click', () => {
      feedback.setAttribute('data-tone', '');
      feedback.textContent = 'Route reset to Dock.';
      startFloor();
    });

    feedback.textContent = 'Visit all 3 shelves, then return to Dock.';
    startFloor();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface PushFloor {
  readonly player: readonly [number, number];
  readonly crates: readonly (readonly [number, number])[];
  readonly targets: readonly (readonly [number, number])[];
  readonly walls: readonly (readonly [number, number])[];
}

const PUSH_FLOORS: readonly PushFloor[] = [
  {
    player: [0, 1],
    crates: [[1, 1], [2, 2]],
    targets: [[3, 1], [3, 2]],
    walls: [[2, 0], [1, 3]],
  },
  {
    player: [0, 0],
    crates: [[1, 1], [3, 1]],
    targets: [[1, 2], [3, 2]],
    walls: [[2, 1]],
  },
];

export const PUSH_COMES_TO_SHOVE_MINIGAME: MinigameDefinition = {
  id: 'push_comes_to_shove',
  title: 'Push Comes to Shove',
  instruction: 'Push both crates onto the golden target pads using steer buttons or adjacent floor clicks.',
  timeLimitSec: 95,
  mount(ctx: MinigameContext): MinigameInstance {
    const cols = 5;
    const rows = 4;
    const totalFloors = Math.max(1, ctx.offer.maxSteps);
    const floors = ctx.rng.shuffle(PUSH_FLOORS);
    let floorIdx = 0;
    let player: [number, number] = [0, 0];
    let crates: [number, number][] = [];
    let targets: readonly (readonly [number, number])[] = [];
    let walls: readonly (readonly [number, number])[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const boardCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const grid = createEl(ctx.doc, 'div', 'cm-grid-board');
    grid.style.gridTemplateColumns = `repeat(${cols}, minmax(0, 1fr))`;
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    boardCard.append(heading, grid, feedback);

    const sideCard = createEl(ctx.doc, 'div', 'cm-card');
    sideCard.append(createEl(ctx.doc, 'h3', '', 'Forklift Drive'));
    const navRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    for (const d of [
      { id: 'up', label: 'Up', dc: 0, dr: -1 },
      { id: 'down', label: 'Down', dc: 0, dr: 1 },
      { id: 'left', label: 'Left', dc: -1, dr: 0 },
      { id: 'right', label: 'Right', dc: 1, dr: 0 },
    ]) {
      const b = createEl(ctx.doc, 'button', 'cm-pill-btn', d.label);
      b.type = 'button';
      b.setAttribute('data-sokoban-move', d.id);
      b.addEventListener('click', () => move(d.dc, d.dr));
      navRow.append(b);
    }
    const resetBtn = createEl(ctx.doc, 'button', 'hud-button', 'Reset floor');
    resetBtn.type = 'button';
    resetBtn.setAttribute('data-sokoban-reset', 'true');
    resetBtn.addEventListener('click', () => {
      feedback.setAttribute('data-tone', '');
      feedback.textContent = 'Floor reset.';
      startFloor();
    });
    sideCard.append(navRow, resetBtn);

    layout.append(boardCard, sideCard);
    ctx.stage.replaceChildren(layout);

    const same = (a: readonly [number, number], b: readonly [number, number]) => a[0] === b[0] && a[1] === b[1];
    const hasAt = (list: readonly (readonly [number, number])[], c: number, r: number) =>
      list.some((p) => p[0] === c && p[1] === r);

    function startFloor(): void {
      const f = floors[floorIdx % floors.length];
      player = [f.player[0], f.player[1]];
      crates = f.crates.map((p) => [p[0], p[1]]);
      targets = f.targets;
      walls = f.walls;
      ctx.onProgress({
        step: floorIdx,
        maxSteps: totalFloors,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, floorIdx, totalFloors),
        label: `Bay ${floorIdx + 1} of ${totalFloors}`,
      });
      render();
    }

    function move(dc: number, dr: number): void {
      const nc = player[0] + dc;
      const nr = player[1] + dr;
      if (nc < 0 || nc >= cols || nr < 0 || nr >= rows || hasAt(walls, nc, nr)) return;
      const crateIdx = crates.findIndex((p) => p[0] === nc && p[1] === nr);
      if (crateIdx >= 0) {
        const bc = nc + dc;
        const br = nr + dr;
        if (bc < 0 || bc >= cols || br < 0 || br >= rows || hasAt(walls, bc, br) || hasAt(crates, bc, br)) {
          feedback.setAttribute('data-tone', 'bad');
          feedback.textContent = 'Crate blocked ahead.';
          return;
        }
        crates[crateIdx] = [bc, br];
      }
      player = [nc, nr];
      if (targets.every((t) => hasAt(crates, t[0], t[1]))) {
        floorIdx += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, floorIdx, totalFloors);
        if (floorIdx >= totalFloors) {
          ctx.onComplete({
            bonusCents: earned,
            score: totalFloors,
            maxScore: totalFloors,
            summary: `Parked every pallet cleanly onto its bay target across ${totalFloors} bays.`,
          });
          return;
        }
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = 'Bay cleared! Moving to next bay.';
        startFloor();
        return;
      }
      render();
    }

    function render(): void {
      const onPads = targets.filter((t) => hasAt(crates, t[0], t[1])).length;
      heading.textContent = `Loading Bay ${floorIdx + 1}/${totalFloors} (${onPads}/${targets.length} parked)`;
      const cells: HTMLButtonElement[] = [];
      for (let r = 0; r < rows; r++) {
        for (let c = 0; c < cols; c++) {
          const isPlayer = same(player, [c, r]);
          const isCrate = hasAt(crates, c, r);
          const isTarget = hasAt(targets, c, r);
          const isWall = hasAt(walls, c, r);
          const label = isPlayer
            ? 'Lift'
            : isCrate
              ? isTarget
                ? 'Parked'
                : 'Crate'
              : isTarget
                ? 'Pad'
                : isWall
                  ? 'Pillar'
                  : 'Floor';
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', label);
          btn.type = 'button';
          btn.style.textAlign = 'center';
          btn.setAttribute('data-sokoban-cell', `${c},${r}`);
          const dc = c - player[0];
          const dr = r - player[1];
          const adj = Math.abs(dc) + Math.abs(dr) === 1 && !isWall;
          btn.disabled = !adj;
          if (isPlayer || (isCrate && isTarget)) btn.classList.add('is-done');
          if (isWall) btn.classList.add('is-wrong');
          if (adj) btn.addEventListener('click', () => move(dc, dr));
          cells.push(btn);
        }
      }
      grid.replaceChildren(...cells);
    }

    feedback.textContent = 'Push both Crates onto the Pads.';
    startFloor();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const FAIR_SHARE_MINIGAME: MinigameDefinition = {
  id: 'fair_share',
  title: 'A Fair Share',
  instruction: 'Move weighted parcels between Cart A and Cart B so both carts carry the exact same weight.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const sets: readonly (readonly number[])[] = [
      [2, 3, 4, 5, 6, 8],
      [1, 3, 4, 6, 7, 9],
      [2, 4, 5, 5, 6, 8],
    ];
    const totalRounds = Math.max(1, ctx.offer.maxSteps);
    const chosenSets = ctx.rng.shuffle(sets);
    let round = 0;
    let weights: number[] = [];
    let onCartB = new Set<number>();

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const boardCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const totalsRow = createEl(ctx.doc, 'div', 'cm-row-list');
    const parcelGrid = createEl(ctx.doc, 'div', 'cm-grid-board');
    parcelGrid.style.gridTemplateColumns = 'repeat(2, minmax(0, 1fr))';
    boardCard.append(heading, totalsRow, parcelGrid);

    const sideCard = createEl(ctx.doc, 'div', 'cm-card');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    const sendBtn = createEl(ctx.doc, 'button', 'hud-button', 'Send carts');
    sendBtn.type = 'button';
    sendBtn.setAttribute('data-send-carts', 'true');
    setActionIntent(sendBtn, 'affirmative');
    sideCard.append(createEl(ctx.doc, 'h3', '', 'Balance Check'), feedback, sendBtn);

    layout.append(boardCard, sideCard);
    ctx.stage.replaceChildren(layout);

    function startRound(): void {
      weights = ctx.rng.shuffle(chosenSets[round % chosenSets.length]);
      // Index 0 only on Cart A and indices 1..5 on Cart B guarantees unbalanced start.
      onCartB = new Set([1, 2, 3, 4, 5]);
      ctx.onProgress({
        step: round,
        maxSteps: totalRounds,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, round, totalRounds),
        label: `Load ${round + 1} of ${totalRounds}`,
      });
      render();
    }

    function sums(): { a: number; b: number } {
      let a = 0;
      let b = 0;
      weights.forEach((w, idx) => {
        if (onCartB.has(idx)) b += w;
        else a += w;
      });
      return { a, b };
    }

    function render(): void {
      const { a, b } = sums();
      const balanced = a === b && onCartB.size > 0 && onCartB.size < weights.length;
      heading.textContent = `Parcel Manifest ${round + 1} of ${totalRounds}`;
      totalsRow.replaceChildren(
        makeRow(ctx.doc, 'Cart A total', `${a} kg`, balanced),
        makeRow(ctx.doc, 'Cart B total', `${b} kg`, balanced),
      );
      parcelGrid.replaceChildren(
        ...weights.map((w, idx) => {
          const inB = onCartB.has(idx);
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', `Box #${idx + 1} (${w} kg) -> ${inB ? 'Cart B' : 'Cart A'}`);
          btn.type = 'button';
          btn.setAttribute('data-parcel', String(idx));
          btn.setAttribute('aria-pressed', String(inB));
          btn.addEventListener('click', () => {
            if (onCartB.has(idx)) onCartB.delete(idx);
            else onCartB.add(idx);
            render();
          });
          return btn;
        }),
      );
      sendBtn.disabled = !balanced;
      feedback.setAttribute('data-tone', balanced ? 'good' : '');
      feedback.textContent = balanced
        ? `Even split (${a} kg each). Click Send carts.`
        : `Difference: ${Math.abs(a - b)} kg. Target is ${(a + b) / 2} kg per cart.`;
    }

    sendBtn.addEventListener('click', () => {
      const { a, b } = sums();
      if (a !== b) return;
      round += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, round, totalRounds);
      if (round >= totalRounds) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalRounds,
          maxScore: totalRounds,
          summary: `Balanced all ${totalRounds} cart manifests cleanly down to the kilogram.`,
        });
        return;
      }
      startRound();
    });

    startRound();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const FIRST_OUT_MINIGAME: MinigameDefinition = {
  id: 'first_out',
  title: 'First Out',
  instruction: 'Pack later stops in the Back bay and Stop 1 at the Door bay so the driver can unload in order.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const bays = [
      { id: 'back', name: 'Back bay (Unloaded last)', expectedOrder: 3 },
      { id: 'mid', name: 'Middle bay (Unloaded 2nd)', expectedOrder: 2 },
      { id: 'door', name: 'Door bay (Unloaded first)', expectedOrder: 1 },
    ];
    const stopSets = [
      [
        { id: 's1', name: 'Oak Street Cafe (Stop 1)', order: 1 },
        { id: 's2', name: 'North Depot (Stop 2)', order: 2 },
        { id: 's3', name: 'Pine Clinic (Stop 3)', order: 3 },
      ],
      [
        { id: 's1', name: 'River Hardware (Stop 1)', order: 1 },
        { id: 's2', name: 'Hill Bakery (Stop 2)', order: 2 },
        { id: 's3', name: 'West Station (Stop 3)', order: 3 },
      ],
    ];
    const totalVans = Math.max(1, ctx.offer.maxSteps);
    let vanIdx = 0;
    let stops = stopSets[0];
    let selectedStopId = stops[0].id;
    let bayLoad: Record<string, string | null> = {};

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const vanCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const bayList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    vanCard.append(heading, bayList, feedback);

    const manifestCard = createEl(ctx.doc, 'div', 'cm-card');
    manifestCard.append(createEl(ctx.doc, 'h3', '', 'Route Stops'));
    const stopList = createEl(ctx.doc, 'div', 'cm-row-list');
    const dispatchBtn = createEl(ctx.doc, 'button', 'hud-button', 'Dispatch van');
    dispatchBtn.type = 'button';
    setActionIntent(dispatchBtn, 'affirmative');
    manifestCard.append(stopList, dispatchBtn);

    layout.append(vanCard, manifestCard);
    ctx.stage.replaceChildren(layout);

    function startVan(): void {
      stops = ctx.rng.shuffle(stopSets[vanIdx % stopSets.length]);
      selectedStopId = stops[0].id;
      bayLoad = { back: null, mid: null, door: null };
      ctx.onProgress({
        step: vanIdx,
        maxSteps: totalVans,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, vanIdx, totalVans),
        label: `Van ${vanIdx + 1} of ${totalVans}`,
      });
      render();
    }

    function isValid(): boolean {
      return bays.every((b) => {
        const stopId = bayLoad[b.id];
        const stop = stops.find((s) => s.id === stopId);
        return stop?.order === b.expectedOrder;
      });
    }

    function render(): void {
      heading.textContent = `Delivery Van ${vanIdx + 1} of ${totalVans}`;
      const ok = isValid();

      stopList.replaceChildren(
        ...stops.map((s) => {
          const placed = bays.find((b) => bayLoad[b.id] === s.id)?.name.split(' (')[0];
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', `${s.name}${placed ? ` -> ${placed}` : ''}`);
          btn.type = 'button';
          btn.setAttribute('data-stop', String(s.order));
          btn.setAttribute('aria-pressed', String(selectedStopId === s.id));
          if (placed) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            selectedStopId = s.id;
            render();
          });
          return btn;
        }),
      );

      bayList.replaceChildren(
        ...bays.map((b) => {
          const stopId = bayLoad[b.id];
          const stop = stopId ? stops.find((s) => s.id === stopId) : null;
          const match = stop?.order === b.expectedOrder;
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${b.name} | Cargo: ${stop ? stop.name : 'Empty'}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-bay', b.id);
          if (stop) btn.classList.add(match ? 'is-done' : 'is-wrong');
          btn.addEventListener('click', () => {
            for (const key of Object.keys(bayLoad)) {
              if (bayLoad[key] === selectedStopId) bayLoad[key] = null;
            }
            bayLoad[b.id] = selectedStopId;
            const unplaced = stops.find((s) => !Object.values(bayLoad).includes(s.id));
            if (unplaced) selectedStopId = unplaced.id;
            render();
          });
          return btn;
        }),
      );

      dispatchBtn.disabled = !ok;
      feedback.setAttribute('data-tone', ok ? 'good' : '');
      feedback.textContent = ok
        ? 'LIFO load order looks right. Click Dispatch van.'
        : 'Load Stop 3 in Back, Stop 2 in Middle, Stop 1 at Door.';
    }

    dispatchBtn.addEventListener('click', () => {
      if (!isValid()) return;
      vanIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, vanIdx, totalVans);
      if (vanIdx >= totalVans) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalVans,
          maxScore: totalVans,
          summary: `Packed ${totalVans} vans in clean first-stop-by-the-door order.`,
        });
        return;
      }
      startVan();
    });

    startVan();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

function makeRow(doc: Document, label: string, value: string, ok: boolean): HTMLElement {
  const row = createEl(doc, 'div', `cm-list-item${ok ? ' is-ok' : ''}`);
  row.append(createEl(doc, 'span', '', label), createEl(doc, 'strong', '', value));
  return row;
}

export const WAREHOUSE_MINIGAMES: readonly MinigameDefinition[] = [
  ONE_TRIP_MINIGAME,
  PUSH_COMES_TO_SHOVE_MINIGAME,
  FAIR_SHARE_MINIGAME,
  FIRST_OUT_MINIGAME,
];

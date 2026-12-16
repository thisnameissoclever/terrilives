import { createIsoRoomView, type IsoFacing } from '../room-kit.js';
import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

interface LinenBundle {
  readonly id: string;
  readonly tag: string;
  readonly ward: 'surgery' | 'nursery' | 'general';
}

export const TOWEL_DROP_MINIGAME: MinigameDefinition = {
  id: 'towel_drop',
  title: 'Towel Drop',
  instruction: 'Click a folded linen bundle, then click the matching ward basket before the chute backs up.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const wards = [
      { id: 'surgery' as const, name: 'Surgical Blue', cap: 2 },
      { id: 'nursery' as const, name: 'Nursery Soft', cap: 1 },
      { id: 'general' as const, name: 'General Ward', cap: 1 },
    ];
    const totalBatches = Math.max(1, ctx.offer.maxSteps);
    let batch = 0;
    let queue: LinenBundle[] = [];
    let selectedBundleIdx = 0;
    let counts: Record<'surgery' | 'nursery' | 'general', number> = { surgery: 0, nursery: 0, general: 0 };

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const basketsCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const basketList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    basketsCard.append(heading, basketList, feedback);

    const chuteCard = createEl(ctx.doc, 'div', 'cm-card');
    chuteCard.append(createEl(ctx.doc, 'h3', '', 'Chute Queue'));
    const bundleList = createEl(ctx.doc, 'div', 'cm-row-list');
    chuteCard.append(bundleList);

    layout.append(basketsCard, chuteCard);
    ctx.stage.replaceChildren(layout);

    function startBatch(): void {
      queue = ctx.rng.shuffle([
        { id: 's1', tag: 'Sterile Drapes [Surgery]', ward: 'surgery' },
        { id: 's2', tag: 'OR Gown Pack [Surgery]', ward: 'surgery' },
        { id: 'n1', tag: 'Crib Blankets [Nursery]', ward: 'nursery' },
        { id: 'g1', tag: 'Bath Towels [General]', ward: 'general' },
      ]);
      counts = { surgery: 0, nursery: 0, general: 0 };
      selectedBundleIdx = 0;
      ctx.onProgress({
        step: batch,
        maxSteps: totalBatches,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, batch, totalBatches),
        label: `Cart ${batch + 1} of ${totalBatches}`,
      });
      render();
    }

    function render(): void {
      heading.textContent = `Laundry Cart ${batch + 1} of ${totalBatches}`;
      bundleList.replaceChildren(
        ...queue.map((b, idx) => {
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', b.tag);
          btn.type = 'button';
          btn.setAttribute('data-bundle', b.id);
          btn.setAttribute('aria-pressed', String(selectedBundleIdx === idx));
          btn.addEventListener('click', () => {
            selectedBundleIdx = idx;
            render();
          });
          return btn;
        }),
      );
      basketList.replaceChildren(
        ...wards.map((w) => {
          const filled = counts[w.id];
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', `${w.name} (${filled}/${w.cap})`);
          btn.type = 'button';
          btn.setAttribute('data-ward', w.id);
          if (filled >= w.cap) btn.classList.add('is-done');
          btn.addEventListener('click', () => handleDrop(w.id));
          return btn;
        }),
      );
    }

    function handleDrop(ward: 'surgery' | 'nursery' | 'general'): void {
      const bundle = queue[selectedBundleIdx];
      if (!bundle) return;
      if (bundle.ward !== ward) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `Wrong hamper: ${bundle.tag} belongs in ${bundle.ward}.`;
        return;
      }
      counts[ward] += 1;
      queue.splice(selectedBundleIdx, 1);
      selectedBundleIdx = 0;
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = `Stacked ${bundle.tag} cleanly.`;
      if (queue.length === 0) {
        batch += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, batch, totalBatches);
        if (batch >= totalBatches) {
          ctx.onComplete({
            bonusCents: earned,
            score: totalBatches,
            maxScore: totalBatches,
            summary: `Sorted all ${totalBatches} laundry chute loads cleanly without mixing wards.`,
          });
          return;
        }
        startBatch();
        return;
      }
      render();
    }

    feedback.textContent = 'Click a bundle from the cart, then click its matching basket.';
    startBatch();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface PuzzlePiece {
  readonly id: string;
  readonly label: string;
  readonly slotIndex: number;
}

export const PUZZLE_CART_MINIGAME: MinigameDefinition = {
  id: 'puzzle_cart',
  title: 'Puzzle Cart',
  instruction: 'Pick a loose seascape piece from the cart, then click its matching frame slot.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const frames = [
      {
        name: 'Harbor Sunrise',
        slots: ['Top-Left: Lighthouse beam', 'Top-Right: Two gulls in mist', 'Bottom-Left: Pier pilings', 'Bottom-Right: Moored skiff'],
      },
      {
        name: 'Rocky Cove',
        slots: ['Top-Left: Driftwood arch', 'Top-Right: Cloud bank', 'Bottom-Left: Tidepool crab', 'Bottom-Right: Foam surf'],
      },
      {
        name: 'Quiet Breakwater',
        slots: ['Top-Left: Red buoy corner', 'Top-Right: Distant ferry', 'Bottom-Left: Granite jetty', 'Bottom-Right: Wet pebbles'],
      },
    ];
    const totalFrames = Math.max(1, ctx.offer.maxSteps);
    let frameIdx = 0;
    let tray: PuzzlePiece[] = [];
    let placed: Array<PuzzlePiece | null> = [null, null, null, null];
    let selectedPieceId: string | null = null;

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const boardCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const slotGrid = createEl(ctx.doc, 'div', 'cm-grid-board');
    slotGrid.style.gridTemplateColumns = 'repeat(2, minmax(0, 1fr))';
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    boardCard.append(heading, slotGrid, feedback);

    const trayCard = createEl(ctx.doc, 'div', 'cm-card');
    trayCard.append(createEl(ctx.doc, 'h3', '', 'Loose Pieces'));
    const trayList = createEl(ctx.doc, 'div', 'cm-row-list');
    trayCard.append(trayList);

    layout.append(boardCard, trayCard);
    ctx.stage.replaceChildren(layout);

    function startFrame(): void {
      const f = frames[frameIdx % frames.length];
      placed = [null, null, null, null];
      tray = ctx.rng.shuffle(
        f.slots.map((desc, idx) => ({
          id: `p${idx}`,
          label: desc.split(': ')[1],
          slotIndex: idx,
        })),
      );
      selectedPieceId = tray[0]?.id ?? null;
      ctx.onProgress({
        step: frameIdx,
        maxSteps: totalFrames,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, frameIdx, totalFrames),
        label: `Puzzle ${frameIdx + 1} of ${totalFrames}`,
      });
      render();
    }

    function render(): void {
      const f = frames[frameIdx % frames.length];
      heading.textContent = `${f.name} (${frameIdx + 1}/${totalFrames})`;

      slotGrid.replaceChildren(
        ...f.slots.map((slotDesc, sIdx) => {
          const filled = placed[sIdx];
          const cornerTag = slotDesc.split(': ')[0];
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            filled ? `${cornerTag}: ${filled.label} [Fitted]` : `${cornerTag}: Needs "${slotDesc.split(': ')[1]}"`,
          );
          btn.type = 'button';
          btn.setAttribute('data-slot', String(sIdx));
          if (filled) btn.classList.add('is-done');
          btn.disabled = filled !== null;
          btn.addEventListener('click', () => handlePlace(sIdx));
          return btn;
        }),
      );

      trayList.replaceChildren(
        ...tray.map((piece) => {
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', piece.label);
          btn.type = 'button';
          btn.setAttribute('data-piece', piece.id);
          btn.setAttribute('aria-pressed', String(selectedPieceId === piece.id));
          btn.addEventListener('click', () => {
            selectedPieceId = piece.id;
            render();
          });
          return btn;
        }),
      );
    }

    function handlePlace(slotIdx: number): void {
      if (!selectedPieceId) return;
      const piece = tray.find((p) => p.id === selectedPieceId);
      if (!piece) return;
      if (piece.slotIndex !== slotIdx) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `"${piece.label}" does not snap into that corner.`;
        return;
      }
      placed[slotIdx] = piece;
      tray = tray.filter((p) => p.id !== piece.id);
      selectedPieceId = tray[0]?.id ?? null;
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = `Fitted ${piece.label}!`;
      if (tray.length === 0) {
        frameIdx += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, frameIdx, totalFrames);
        if (frameIdx >= totalFrames) {
          ctx.onComplete({
            bonusCents: earned,
            score: totalFrames,
            maxScore: totalFrames,
            summary: `Restored all ${totalFrames} donated seascape puzzles for the ward lounge.`,
          });
          return;
        }
        startFrame();
        return;
      }
      render();
    }

    feedback.textContent = 'Select a loose piece, then click its matching slot corner.';
    startFrame();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const HOLIDAY_LIGHTS_MINIGAME: MinigameDefinition = {
  id: 'holiday_lights',
  title: 'Holiday Lights',
  instruction: 'Connect both matching paper-star pairs across grid squares without crossing strings.',
  timeLimitSec: 95,
  mount(ctx: MinigameContext): MinigameInstance {
    interface LinkLayout {
      readonly a: readonly [number, number];
      readonly b: readonly [number, number];
    }
    const templates: readonly LinkLayout[] = [
      { a: [0, 8], b: [5, 11] },
      { a: [0, 12], b: [2, 15] },
      { a: [0, 3], b: [4, 15] },
    ];
    const totalBoards = Math.max(1, ctx.offer.maxSteps);
    let boardIdx = 0;
    let activeStrand: 'A' | 'B' = 'A';
    let pathA: number[] = [];
    let pathB: number[] = [];
    let layoutDef = templates[0];

    const wrap = createEl(ctx.doc, 'div', 'cm-split-layout');
    const gridCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const grid = createEl(ctx.doc, 'div', 'cm-grid-board');
    grid.style.gridTemplateColumns = 'repeat(4, minmax(0, 1fr))';
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    gridCard.append(heading, grid, feedback);

    const sideCard = createEl(ctx.doc, 'div', 'cm-card');
    sideCard.append(createEl(ctx.doc, 'h3', '', 'Light Strands'));
    const pickA = createEl(ctx.doc, 'button', 'cm-pill-btn', 'Gold Star [A] strand');
    pickA.type = 'button';
    const pickB = createEl(ctx.doc, 'button', 'cm-pill-btn', 'Mint Star [B] strand');
    pickB.type = 'button';
    const clearCur = createEl(ctx.doc, 'button', 'hud-button', 'Reset active strand');
    clearCur.type = 'button';
    const finishBtn = createEl(ctx.doc, 'button', 'hud-button', 'Hang lights');
    finishBtn.type = 'button';
    setActionIntent(finishBtn, 'affirmative');
    sideCard.append(pickA, pickB, clearCur, finishBtn);

    wrap.append(gridCard, sideCard);
    ctx.stage.replaceChildren(wrap);

    function startBoard(): void {
      layoutDef = templates[(boardIdx + ctx.rng.int(0, templates.length)) % templates.length];
      pathA = [layoutDef.a[0]];
      pathB = [layoutDef.b[0]];
      activeStrand = 'A';
      ctx.onProgress({
        step: boardIdx,
        maxSteps: totalBoards,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, boardIdx, totalBoards),
        label: `Garland ${boardIdx + 1} of ${totalBoards}`,
      });
      render();
    }

    function isOrthogonal(u: number, v: number): boolean {
      const ru = Math.floor(u / 4);
      const cu = u % 4;
      const rv = Math.floor(v / 4);
      const cv = v % 4;
      return Math.abs(ru - rv) + Math.abs(cu - cv) === 1;
    }

    function isDone(): boolean {
      const endA = layoutDef.a[1];
      const endB = layoutDef.b[1];
      return pathA[pathA.length - 1] === endA && pathB[pathB.length - 1] === endB;
    }

    function render(): void {
      heading.textContent = `Ward Ceiling \u00b7 Garland ${boardIdx + 1} of ${totalBoards}`;
      pickA.setAttribute('aria-pressed', String(activeStrand === 'A'));
      pickB.setAttribute('aria-pressed', String(activeStrand === 'B'));
      const done = isDone();
      finishBtn.disabled = !done;

      const curPath = activeStrand === 'A' ? pathA : pathB;
      const otherPath = activeStrand === 'A' ? pathB : pathA;
      const otherEndpoints = activeStrand === 'A' ? layoutDef.b : layoutDef.a;

      const cells: HTMLButtonElement[] = [];
      for (let i = 0; i < 16; i++) {
        const isAEnd = layoutDef.a.includes(i);
        const isBEnd = layoutDef.b.includes(i);
        const inA = pathA.includes(i);
        const inB = pathB.includes(i);
        const label = isAEnd ? 'Star A' : isBEnd ? 'Star B' : inA ? 'Gold' : inB ? 'Mint' : 'Empty';
        const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', label);
        btn.type = 'button';
        btn.style.textAlign = 'center';
        btn.setAttribute('data-light-cell', String(i));
        if (inA || inB) btn.classList.add('is-done');
        btn.addEventListener('click', () => {
          const head = curPath[curPath.length - 1];
          // Clicking previous cell backtracks cleanly.
          if (curPath.length > 1 && i === curPath[curPath.length - 2]) {
            curPath.pop();
            render();
            return;
          }
          if (otherPath.includes(i) || otherEndpoints.includes(i)) {
            feedback.setAttribute('data-tone', 'bad');
            feedback.textContent = 'Cannot cross over the other colored string.';
            return;
          }
          if (curPath.includes(i) || !isOrthogonal(head, i)) return;
          curPath.push(i);
          render();
        });
        cells.push(btn);
      }
      grid.replaceChildren(...cells);

      if (done) {
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = 'Both garlands connected cleanly! Click Hang lights.';
      } else {
        feedback.setAttribute('data-tone', '');
        feedback.textContent = `Extending ${activeStrand === 'A' ? 'Star A (Gold)' : 'Star B (Mint)'} string from square ${curPath[curPath.length - 1]}.`;
      }
    }

    pickA.addEventListener('click', () => {
      activeStrand = 'A';
      render();
    });
    pickB.addEventListener('click', () => {
      activeStrand = 'B';
      render();
    });
    clearCur.addEventListener('click', () => {
      if (activeStrand === 'A') pathA = [layoutDef.a[0]];
      else pathB = [layoutDef.b[0]];
      render();
    });
    finishBtn.addEventListener('click', () => {
      if (!isDone()) return;
      boardIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, boardIdx, totalBoards);
      if (boardIdx >= totalBoards) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalBoards,
          maxScore: totalBoards,
          summary: `Strung ${totalBoards} non-crossing holiday garlands down the hall.`,
        });
        return;
      }
      startBoard();
    });

    startBoard();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

const FACINGS: readonly IsoFacing[] = ['SE', 'SW', 'NW', 'NE'];

function nextFacing(f: IsoFacing): IsoFacing {
  return FACINGS[(FACINGS.indexOf(f) + 1) % FACINGS.length];
}

interface SeatGoal {
  readonly id: string;
  readonly label: string;
  readonly x: number;
  readonly y: number;
  readonly targetFacing: IsoFacing;
  readonly requestText: string;
}

const WAITING_ROUNDS: readonly { readonly name: string; readonly seats: readonly SeatGoal[] }[] = [
  {
    name: 'Morning Triage',
    seats: [
      { id: 'chair_a', label: 'Chair A', x: 1, y: 2, targetFacing: 'NE', requestText: 'Chair A: face the TV on the right wall (NE)' },
      { id: 'chair_b', label: 'Chair B', x: 2, y: 2, targetFacing: 'NW', requestText: 'Chair B: face the Aquarium on the left wall (NW)' },
      { id: 'chair_c', label: 'Chair C', x: 3, y: 3, targetFacing: 'NW', requestText: 'Chair C: face the Aquarium & TV aisle (NW)' },
    ],
  },
  {
    name: 'Afternoon Check-ins',
    seats: [
      { id: 'chair_a', label: 'Chair A', x: 1, y: 2, targetFacing: 'NW', requestText: 'Chair A: watch the quiet fish tank (NW)' },
      { id: 'chair_b', label: 'Chair B', x: 2, y: 2, targetFacing: 'NE', requestText: 'Chair B: face the overhead TV monitor (NE)' },
      { id: 'chair_c', label: 'Chair C', x: 3, y: 3, targetFacing: 'SE', requestText: 'Chair C: watch the main door arrival (SE)' },
    ],
  },
  {
    name: 'Evening Visiting Hour',
    seats: [
      { id: 'chair_a', label: 'Chair A', x: 1, y: 2, targetFacing: 'SW', requestText: 'Chair A: face away from hallway glare (SW)' },
      { id: 'chair_b', label: 'Chair B', x: 2, y: 2, targetFacing: 'NE', requestText: 'Chair B: face the TV monitor (NE)' },
      { id: 'chair_c', label: 'Chair C', x: 3, y: 3, targetFacing: 'NE', requestText: 'Chair C: face the Reception desk (NE)' },
    ],
  },
];

export const WAITING_ROOM_MINIGAME: MinigameDefinition = {
  id: 'waiting_room',
  title: 'The Waiting Room',
  instruction: 'Click chairs in the isometric waiting room (or their rotate buttons) until every sightline matches.',
  timeLimitSec: 95,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalLayouts = Math.max(1, ctx.offer.maxSteps);
    const rounds = ctx.rng.shuffle(WAITING_ROUNDS);
    let roundIdx = 0;
    let facings: Record<string, IsoFacing> = {};

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const roomCol = createEl(ctx.doc, 'div', 'cm-card');
    const roomHeading = createEl(ctx.doc, 'h3');
    const roomView = createIsoRoomView(ctx.doc, {
      width: 440,
      height: 290,
      ariaLabel: 'Hospital waiting room isometric view',
      onSelectProp: (propId) => {
        if (!facings[propId]) return;
        facings[propId] = nextFacing(facings[propId]);
        render();
      },
    });
    const rotateControls = createEl(ctx.doc, 'div', 'cm-choice-row');
    roomCol.append(roomHeading, roomView.root, rotateControls);

    const sideCol = createEl(ctx.doc, 'div', 'cm-card');
    sideCol.append(createEl(ctx.doc, 'h3', '', 'Visitor Requests'));
    const goalsList = createEl(ctx.doc, 'div', 'cm-row-list');
    const confirmBtn = createEl(ctx.doc, 'button', 'hud-button', 'Confirm seating');
    confirmBtn.type = 'button';
    setActionIntent(confirmBtn, 'affirmative');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    sideCol.append(goalsList, confirmBtn, feedback);

    layout.append(roomCol, sideCol);
    ctx.stage.replaceChildren(layout);

    function startRound(): void {
      const r = rounds[roundIdx % rounds.length];
      facings = {};
      for (const s of r.seats) {
        // Guarantee each armchair starts facing at least 1 quarter-turn away from target.
        const shift = ctx.rng.int(1, 4);
        facings[s.id] = FACINGS[(FACINGS.indexOf(s.targetFacing) + shift) % FACINGS.length];
      }
      ctx.onProgress({
        step: roundIdx,
        maxSteps: totalLayouts,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, roundIdx, totalLayouts),
        label: `Layout ${roundIdx + 1} of ${totalLayouts}`,
      });
      render();
    }

    function render(): void {
      const r = rounds[roundIdx % rounds.length];
      roomHeading.textContent = `${r.name} (${roundIdx + 1}/${totalLayouts})`;

      const allMatch = r.seats.every((s) => facings[s.id] === s.targetFacing);

      roomView.render({
        cols: 5,
        rows: 4,
        badgeText: r.name,
        floorColorA: '#2f3d4f',
        floorColorB: '#283445',
        wallColorLeft: '#3b4a62',
        wallColorRight: '#465874',
        props: [
          { id: 'plant', label: 'Lobby plant', sprite: 'offlinePottedPlant', facing: 'SE', x: 0, y: 0 },
          { id: 'aquarium', label: 'Aquarium (NW wall)', sprite: 'offlineAquarium', facing: 'SE', x: 0, y: 2, glow: true, glowColor: 'rgba(108, 206, 255, 0.35)' },
          { id: 'tv', label: 'TV monitor (NE wall)', sprite: 'offlineTelevision', facing: 'SW', x: 3, y: 0, glow: true, glowColor: 'rgba(130, 198, 255, 0.4)' },
          { id: 'desk', label: 'Reception desk', sprite: 'offlineDesk', facing: 'NW', x: 4, y: 1 },
          ...r.seats.map((s) => {
            const matched = facings[s.id] === s.targetFacing;
            return {
              id: s.id,
              label: `${s.label} (facing ${facings[s.id]})`,
              sprite: 'offlineArmchair',
              facing: facings[s.id],
              x: s.x,
              y: s.y,
              clickable: true,
              highlighted: matched,
              statusBadge: `${s.label.replace('Chair ', '')}:${facings[s.id]}`,
            };
          }),
        ],
      });

      rotateControls.replaceChildren(
        ...r.seats.map((s) => {
          const btn = createEl(ctx.doc, 'button', 'cm-pill-btn', `Rotate ${s.label}: ${facings[s.id]}`);
          btn.type = 'button';
          btn.setAttribute('data-rotate', s.id);
          btn.addEventListener('click', () => {
            facings[s.id] = nextFacing(facings[s.id]);
            render();
          });
          return btn;
        }),
      );

      goalsList.replaceChildren(
        ...r.seats.map((s) => {
          const ok = facings[s.id] === s.targetFacing;
          const row = createEl(ctx.doc, 'div', `cm-list-item${ok ? ' is-ok' : ''}`);
          row.append(
            createEl(ctx.doc, 'span', '', s.requestText),
            createEl(ctx.doc, 'strong', '', ok ? 'Aligned' : facings[s.id]),
          );
          return row;
        }),
      );

      confirmBtn.disabled = !allMatch;
      feedback.setAttribute('data-tone', allMatch ? 'good' : '');
      feedback.textContent = allMatch
        ? 'Every chair sightline looks clear. Click Confirm seating.'
        : 'Turn chairs directly in the room above or use the rotate buttons.';
    }

    confirmBtn.addEventListener('click', () => {
      const r = rounds[roundIdx % rounds.length];
      if (!r.seats.every((s) => facings[s.id] === s.targetFacing)) return;
      roundIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, roundIdx, totalLayouts);
      if (roundIdx >= totalLayouts) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalLayouts,
          maxScore: totalLayouts,
          summary: `Arranged all ${totalLayouts} waiting room layouts so visitors kept clear sightlines.`,
        });
        return;
      }
      startRound();
    });

    startRound();
    return {
      destroy() {
        roomView.destroy();
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const HOSPITAL_MINIGAMES: readonly MinigameDefinition[] = [
  TOWEL_DROP_MINIGAME,
  PUZZLE_CART_MINIGAME,
  HOLIDAY_LIGHTS_MINIGAME,
  WAITING_ROOM_MINIGAME,
];

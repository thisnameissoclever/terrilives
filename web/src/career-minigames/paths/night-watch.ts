import { createIsoRoomView, type IsoFacing, type IsoProp, type IsoRoomScene } from '../room-kit.js';
import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

interface CameraDifferenceRoom {
  readonly name: string;
  readonly cols: number;
  readonly rows: number;
  readonly floorColorA: string;
  readonly floorColorB: string;
  readonly earlierProps: readonly IsoProp[];
  readonly liveProps: readonly IsoProp[];
  readonly windowEarlierLit: boolean;
  readonly windowLiveLit: boolean;
  readonly changedPropId: string;
  readonly clueText: string;
}

const CAMERA_ROOMS: readonly CameraDifferenceRoom[] = [
  {
    name: 'West Lobby',
    cols: 4,
    rows: 4,
    floorColorA: '#2b3446',
    floorColorB: '#252d3e',
    windowEarlierLit: false,
    windowLiveLit: false,
    changedPropId: 'lobby_lamp',
    clueText: 'The floor lamp was switched off earlier; someone left it lit on Live.',
    earlierProps: [
      { id: 'lobby_plant', label: 'Potted plant', sprite: 'offlinePottedPlant', facing: 'SE', x: 0, y: 0 },
      { id: 'lobby_desk', label: 'Security desk', sprite: 'offlineDesk', facing: 'SE', x: 2, y: 1 },
      { id: 'lobby_chair', label: 'Desk chair', sprite: 'offlineDeskChair', facing: 'NW', x: 2, y: 2 },
      { id: 'lobby_lamp', label: 'Floor lamp', sprite: 'offlineFloorLamp', facing: 'SE', x: 3, y: 0, glow: false },
    ],
    liveProps: [
      { id: 'lobby_plant', label: 'Potted plant', sprite: 'offlinePottedPlant', facing: 'SE', x: 0, y: 0, clickable: true },
      { id: 'lobby_desk', label: 'Security desk', sprite: 'offlineDesk', facing: 'SE', x: 2, y: 1, clickable: true },
      { id: 'lobby_chair', label: 'Desk chair', sprite: 'offlineDeskChair', facing: 'NW', x: 2, y: 2, clickable: true },
      { id: 'lobby_lamp', label: 'Floor lamp', sprite: 'offlineFloorLamp', facing: 'SE', x: 3, y: 0, glow: true, glowColor: 'rgba(255, 214, 128, 0.58)', clickable: true },
    ],
  },
  {
    name: 'Break Lounge',
    cols: 4,
    rows: 4,
    floorColorA: '#2f3546',
    floorColorB: '#282e3d',
    windowEarlierLit: false,
    windowLiveLit: false,
    changedPropId: 'lounge_tv',
    clueText: 'Someone turned the lounge television on between rounds.',
    earlierProps: [
      { id: 'lounge_bookcase', label: 'Manual shelf', sprite: 'offlineBookcase', facing: 'SE', x: 0, y: 0 },
      { id: 'lounge_tv', label: 'Lounge TV', sprite: 'offlineTelevision', facing: 'SW', x: 3, y: 0, glow: false },
      { id: 'lounge_sofa', label: 'Break sofa', sprite: 'offlineLongSofa', facing: 'NE', x: 1, y: 2 },
      { id: 'lounge_bin', label: 'Trash bin', sprite: 'offlineTrashcan', facing: 'SE', x: 0, y: 3 },
    ],
    liveProps: [
      { id: 'lounge_bookcase', label: 'Manual shelf', sprite: 'offlineBookcase', facing: 'SE', x: 0, y: 0, clickable: true },
      { id: 'lounge_tv', label: 'Lounge TV', sprite: 'offlineTelevision', facing: 'SW', x: 3, y: 0, glow: true, glowColor: 'rgba(130, 198, 255, 0.52)', clickable: true },
      { id: 'lounge_sofa', label: 'Break sofa', sprite: 'offlineLongSofa', facing: 'NE', x: 1, y: 2, clickable: true },
      { id: 'lounge_bin', label: 'Trash bin', sprite: 'offlineTrashcan', facing: 'SE', x: 0, y: 3, clickable: true },
    ],
  },
  {
    name: 'East Study',
    cols: 4,
    rows: 4,
    floorColorA: '#2a3647',
    floorColorB: '#232e3e',
    windowEarlierLit: false,
    windowLiveLit: false,
    changedPropId: 'study_armchair',
    clueText: 'The visitor armchair was spun to face a different wall.',
    earlierProps: [
      { id: 'study_rack', label: 'Coat rack', sprite: 'offlineCoatRack', facing: 'SE', x: 0, y: 1 },
      { id: 'study_table', label: 'Side table', sprite: 'offlineDiningTable', facing: 'SE', x: 1, y: 1 },
      { id: 'study_radio', label: 'Dispatch radio', sprite: 'offlineRadio', facing: 'SE', x: 3, y: 0 },
      { id: 'study_armchair', label: 'Visitor armchair', sprite: 'offlineArmchair', facing: 'NE', x: 2, y: 2 },
    ],
    liveProps: [
      { id: 'study_rack', label: 'Coat rack', sprite: 'offlineCoatRack', facing: 'SE', x: 0, y: 1, clickable: true },
      { id: 'study_table', label: 'Side table', sprite: 'offlineDiningTable', facing: 'SE', x: 1, y: 1, clickable: true },
      { id: 'study_radio', label: 'Dispatch radio', sprite: 'offlineRadio', facing: 'SE', x: 3, y: 0, clickable: true },
      { id: 'study_armchair', label: 'Visitor armchair', sprite: 'offlineArmchair', facing: 'SW', x: 2, y: 2, clickable: true },
    ],
  },
  {
    name: 'North Archive',
    cols: 4,
    rows: 4,
    floorColorA: '#2c3543',
    floorColorB: '#252e3b',
    windowEarlierLit: false,
    windowLiveLit: false,
    changedPropId: 'archive_plant',
    clueText: 'The corner plant was slid across the aisle near the bookcase.',
    earlierProps: [
      { id: 'archive_shelf', label: 'Archive bookcase', sprite: 'offlineBookcase', facing: 'SE', x: 1, y: 0 },
      { id: 'archive_desk', label: 'Ledger desk', sprite: 'offlineDesk', facing: 'SW', x: 3, y: 1 },
      { id: 'archive_chair', label: 'Office chair', sprite: 'offlineChair', facing: 'NW', x: 2, y: 3 },
      { id: 'archive_plant', label: 'Corner plant', sprite: 'offlinePottedPlant', facing: 'SE', x: 0, y: 3 },
    ],
    liveProps: [
      { id: 'archive_shelf', label: 'Archive bookcase', sprite: 'offlineBookcase', facing: 'SE', x: 1, y: 0, clickable: true },
      { id: 'archive_desk', label: 'Ledger desk', sprite: 'offlineDesk', facing: 'SW', x: 3, y: 1, clickable: true },
      { id: 'archive_chair', label: 'Office chair', sprite: 'offlineChair', facing: 'NW', x: 2, y: 3, clickable: true },
      { id: 'archive_plant', label: 'Corner plant', sprite: 'offlinePottedPlant', facing: 'SE', x: 0, y: 1, clickable: true },
    ],
  },
];

export const NIGHT_WATCH_CAMERAS_MINIGAME: MinigameDefinition = {
  id: 'night_watch_cameras',
  title: 'Night watch',
  instruction: 'Compare Earlier and Live, then click the changed object in the Live room.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalRooms = Math.max(1, ctx.offer.maxSteps);
    const rooms = ctx.rng.shuffle(CAMERA_ROOMS);
    let roomIdx = 0;
    let foundCount = 0;
    let spottedCurrent = false;

    const topNote = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    topNote.hidden = true;
    const grid = createEl(ctx.doc, 'div', 'cm-compare-grid');
    const earlierView = createIsoRoomView(ctx.doc, {
      ariaLabel: 'Earlier camera still',
    });
    const liveView = createIsoRoomView(ctx.doc, {
      ariaLabel: 'Live security camera',
      onSelectProp: (propId) => handlePick(propId),
    });
    grid.append(earlierView.root, liveView.root);
    ctx.stage.replaceChildren(topNote, grid);

    function currentRoom(): CameraDifferenceRoom {
      return rooms[roomIdx % rooms.length];
    }

    function buildScene(room: CameraDifferenceRoom, live: boolean): IsoRoomScene {
      const props = (live ? room.liveProps : room.earlierProps).map((p) => {
        if (live && spottedCurrent && p.id === room.changedPropId) {
          return { ...p, selected: true, statusBadge: 'Spotted' };
        }
        return p;
      });
      return {
        cols: room.cols,
        rows: room.rows,
        badgeText: live ? `Live \u00b7 ${room.name}` : `Earlier \u00b7 ${room.name}`,
        badgeTone: live ? 'live' : 'neutral',
        floorColorA: room.floorColorA,
        floorColorB: room.floorColorB,
        ambientDim: 0.14,
        windowGlow: { wall: 'nw', at: 1, lit: live ? room.windowLiveLit : room.windowEarlierLit },
        props,
      };
    }

    function handlePick(propId: string): void {
      if (spottedCurrent) return;
      const room = currentRoom();
      if (propId !== room.changedPropId) {
        const picked = room.liveProps.find((p) => p.id === propId);
        topNote.hidden = false;
        topNote.setAttribute('data-tone', 'bad');
        topNote.textContent = `${picked?.label ?? 'That item'} matches the Earlier snapshot. Keep looking.`;
        return;
      }

      spottedCurrent = true;
      foundCount += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, foundCount, totalRooms);
      topNote.hidden = false;
      topNote.setAttribute('data-tone', 'good');
      topNote.textContent = `Good eye: ${room.clueText}`;
      liveView.render(buildScene(room, true));

      const nextStep = roomIdx + 1;
      ctx.onProgress({
        step: foundCount,
        maxSteps: totalRooms,
        securedBonusCents: earned,
        label: `Camera ${Math.min(nextStep, totalRooms)} of ${totalRooms}`,
        canSkip: nextStep < totalRooms,
        skipLabel: 'Skip camera ($0)',
      });

      if (nextStep >= totalRooms) {
        ctx.onComplete({
          bonusCents: earned,
          score: foundCount,
          maxScore: totalRooms,
          summary: `Spotted ${foundCount} of ${totalRooms} camera changes cleanly.`,
        });
        return;
      }

      roomIdx = nextStep;
      spottedCurrent = false;
      renderRoom();
    }

    function renderRoom(): void {
      const room = currentRoom();
      earlierView.render(buildScene(room, false));
      liveView.render(buildScene(room, true));
      ctx.onProgress({
        step: foundCount,
        maxSteps: totalRooms,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, foundCount, totalRooms),
        label: `Camera ${roomIdx + 1} of ${totalRooms}`,
        canSkip: true,
        skipLabel: 'Skip camera ($0)',
      });
    }

    function skipRoom(): void {
      roomIdx += 1;
      spottedCurrent = false;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, foundCount, totalRooms);
      if (roomIdx >= totalRooms) {
        ctx.onComplete({
          bonusCents: earned,
          score: foundCount,
          maxScore: totalRooms,
          summary:
            foundCount > 0
              ? `Logged ${foundCount} of ${totalRooms} rooms cleanly.`
              : 'Skipped all rooms; no extra bonus earned.',
        });
        return;
      }
      topNote.hidden = false;
      topNote.setAttribute('data-tone', '');
      topNote.textContent = 'Moved to the next monitor.';
      renderRoom();
    }

    topNote.hidden = true;
    topNote.textContent = '';
    renderRoom();

    return {
      skip: skipRoom,
      destroy() {
        earlierView.destroy();
        liveView.destroy();
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const LIGHTS_OUT_MINIGAME: MinigameDefinition = {
  id: 'lights_out',
  title: 'Lights Out',
  instruction: 'Watch the corridor lamps blink in order, then click the matching switches back.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const lampNames = [
      '1: North Door',
      '2: Stairwell',
      '3: Hall Clock',
      '4: Copy Alcove',
      '5: Loading Bay',
      '6: South Exit',
    ];
    const totalRounds = Math.max(1, ctx.offer.maxSteps);
    let round = 0;
    let sequence: number[] = [];
    let inputIndex = 0;
    let activeFlash: number | null = null;
    let playingPreview = false;
    let previewTimer: ReturnType<typeof setTimeout> | null = null;

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const grid = createEl(ctx.doc, 'div', 'cm-grid-board');
    grid.style.gridTemplateColumns = 'repeat(3, minmax(0, 1fr))';
    const row = createEl(ctx.doc, 'div', 'cm-choice-row');
    const replayBtn = createEl(ctx.doc, 'button', 'hud-button', 'Replay blink pattern');
    replayBtn.type = 'button';
    row.append(replayBtn);
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    card.append(heading, grid, row, feedback);
    ctx.stage.replaceChildren(card);

    function clearTimer(): void {
      if (previewTimer !== null) {
        clearTimeout(previewTimer);
        previewTimer = null;
      }
    }

    function playPreview(): void {
      clearTimer();
      playingPreview = true;
      activeFlash = null;
      let stepIdx = 0;
      const tick = () => {
        if (stepIdx >= sequence.length) {
          activeFlash = null;
          playingPreview = false;
          feedback.setAttribute('data-tone', '');
          feedback.textContent = `Your turn: click all ${sequence.length} lamps in order.`;
          render();
          return;
        }
        activeFlash = sequence[stepIdx];
        stepIdx += 1;
        render();
        previewTimer = setTimeout(() => {
          activeFlash = null;
          render();
          previewTimer = setTimeout(tick, 140);
        }, 420);
      };
      feedback.setAttribute('data-tone', '');
      feedback.textContent = 'Watch closely...';
      tick();
    }

    function startRound(): void {
      const length = Math.min(6, 2 + round + 1);
      sequence = Array.from({ length }, () => ctx.rng.int(0, lampNames.length));
      inputIndex = 0;
      ctx.onProgress({
        step: round,
        maxSteps: totalRounds,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, round, totalRounds),
        label: `Circuit ${round + 1} of ${totalRounds}`,
      });
      playPreview();
    }

    function render(): void {
      heading.textContent = `Breaker Bank \u00b7 Circuit ${round + 1} of ${totalRounds} (${inputIndex}/${sequence.length})`;
      replayBtn.disabled = playingPreview;
      grid.replaceChildren(
        ...lampNames.map((label, idx) => {
          const lit = activeFlash === idx;
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', lit ? `${label} [LIT]` : label);
          btn.type = 'button';
          btn.setAttribute('data-lamp', String(idx));
          btn.disabled = playingPreview;
          if (lit) {
            btn.classList.add('is-done');
            btn.setAttribute('data-lit', 'true');
          }
          btn.addEventListener('click', () => handleLamp(idx));
          return btn;
        }),
      );
    }

    function handleLamp(idx: number): void {
      if (playingPreview) return;
      if (idx !== sequence[inputIndex]) {
        inputIndex = 0;
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = 'Wrong switch! Replaying pattern cleanly.';
        playPreview();
        return;
      }
      inputIndex += 1;
      if (inputIndex >= sequence.length) {
        round += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, round, totalRounds);
        if (round >= totalRounds) {
          clearTimer();
          ctx.onComplete({
            bonusCents: earned,
            score: totalRounds,
            maxScore: totalRounds,
            summary: `Reset all ${totalRounds} corridor lamp circuits cleanly.`,
          });
          return;
        }
        startRound();
        return;
      }
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = `Good (${inputIndex}/${sequence.length}). Keep going.`;
      render();
    }

    replayBtn.addEventListener('click', () => playPreview());
    startRound();

    return {
      destroy() {
        clearTimer();
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface BiscuitCase {
  readonly badgeLog: readonly string[];
  readonly slips: readonly { readonly id: string; readonly person: string; readonly statement: string; readonly contradicts: boolean; readonly why: string }[];
}

const BISCUIT_CASES: readonly BiscuitCase[] = [
  {
    badgeLog: [
      '01:10 East Gate: locked through 03:00',
      '01:22 Staff Tea Room: unlocked by Kim badge #14',
      '01:35 Loading Dock: unlocked by Hal badge #09',
    ],
    slips: [
      { id: 'kim', person: 'Kim', statement: 'I brewed herbal tea in the Staff Tea Room around 01:22, then returned to floor two.', contradicts: false, why: 'Matches 01:22 Tea Room log.' },
      { id: 'hal', person: 'Hal', statement: 'I checked the East Gate latch around 01:25 before heading inside at 01:35.', contradicts: true, why: 'East Gate remained locked all night; nobody unlatched it.' },
      { id: 'bea', person: 'Bea', statement: 'I stayed at the front monitor from 01:00 to 02:00 and never swiped a door.', contradicts: false, why: 'Matches empty Bea badge log.' },
    ],
  },
  {
    badgeLog: [
      '02:05 Archives: unlocked by Nia badge #21',
      '02:18 Pantry Hall: unlocked by Otis badge #04',
      '02:40 Rooftop Door: alarmed (no swipe logged)',
    ],
    slips: [
      { id: 'nia', person: 'Nia', statement: 'I dropped off night logs in the Archives shortly after 02:05.', contradicts: false, why: 'Matches 02:05 Archives swipe.' },
      { id: 'otis', person: 'Otis', statement: 'I took the stairs straight to the Rooftop Door at 02:18 to test the sensor.', contradicts: true, why: 'Badge #04 unlocked Pantry Hall at 02:18, right where the biscuit tin sits.' },
      { id: 'dev', person: 'Dev', statement: 'My key fob stayed on the desk hook while I swept lobby tiles.', contradicts: false, why: 'Consistent with zero swipes.' },
    ],
  },
  {
    badgeLog: [
      '23:40 Boiler Room: unlocked by Sal badge #11',
      '23:55 Annex Breakroom: unlocked by Meg badge #18',
      '00:15 Garage Rollup: closed, zero badge reads',
    ],
    slips: [
      { id: 'sal', person: 'Sal', statement: 'I checked boiler gauge pressure at 23:40 before heading home.', contradicts: false, why: 'Matches 23:40 Boiler swipe.' },
      { id: 'meg', person: 'Meg', statement: 'I grabbed my umbrella from the Boiler Room at 23:55 and never touched the Annex.', contradicts: true, why: 'Meg swiped Annex Breakroom at 23:55, nowhere near the Boiler Room.' },
      { id: 'ron', person: 'Ron', statement: 'I locked the Garage Rollup before 23:30 and sat at desk B.', contradicts: false, why: 'Garage stayed idle after 23:30.' },
    ],
  },
];

export const BISCUIT_REPORT_MINIGAME: MinigameDefinition = {
  id: 'biscuit_report',
  title: 'The Biscuit Report',
  instruction: 'Compare witness slips against the badge log and flag the story that contradicts the facts.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalCases = Math.max(1, ctx.offer.maxSteps);
    const cases = ctx.rng.shuffle(BISCUIT_CASES);
    let idx = 0;
    let selectedSlip: string | null = null;
    let cleanGuesses = 0;
    let wrongGuesses = 0;

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const slipsCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const slipList = createEl(ctx.doc, 'div', 'cm-row-list');
    const submitBtn = createEl(ctx.doc, 'button', 'hud-button', 'Flag contradicting slip');
    submitBtn.type = 'button';
    setActionIntent(submitBtn, 'affirmative');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    slipsCard.append(heading, slipList, submitBtn, feedback);

    const logCard = createEl(ctx.doc, 'div', 'cm-card');
    logCard.append(createEl(ctx.doc, 'h3', '', 'Door Badge Log'));
    const logList = createEl(ctx.doc, 'div', 'cm-row-list');
    logCard.append(logList);

    layout.append(slipsCard, logCard);
    ctx.stage.replaceChildren(layout);

    function startCase(): void {
      selectedSlip = null;
      ctx.onProgress({
        step: idx,
        maxSteps: totalCases,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, idx, totalCases),
        label: `Report ${idx + 1} of ${totalCases}`,
      });
      render();
    }

    function render(): void {
      const c = cases[idx % cases.length];
      heading.textContent = `Incident ${idx + 1} of ${totalCases}`;
      logList.replaceChildren(...c.badgeLog.map((line) => createEl(ctx.doc, 'div', 'cm-list-item', line)));
      slipList.replaceChildren(
        ...c.slips.map((slip) => {
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', `${slip.person}: "${slip.statement}"`);
          btn.type = 'button';
          btn.setAttribute('data-slip', slip.id);
          btn.setAttribute('aria-pressed', String(selectedSlip === slip.id));
          btn.addEventListener('click', () => {
            selectedSlip = slip.id;
            render();
          });
          return btn;
        }),
      );
      submitBtn.disabled = selectedSlip === null;
    }

    submitBtn.addEventListener('click', () => {
      if (!selectedSlip) return;
      const c = cases[idx % cases.length];
      const chosen = c.slips.find((s) => s.id === selectedSlip);
      if (!chosen) return;
      if (!chosen.contradicts) {
        wrongGuesses += 1;
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `Not ${chosen.person}: ${chosen.why}`;
        return;
      }
      cleanGuesses += 1;
      idx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, idx, totalCases);
      if (idx >= totalCases) {
        const penalty = Math.min(0.4, wrongGuesses * 0.15);
        ctx.onComplete({
          bonusCents: Math.round(earned * (1 - penalty)),
          score: Math.max(1, cleanGuesses - wrongGuesses),
          maxScore: totalCases,
          summary: `Closed ${totalCases} biscuit tin reports cleanly against the door logs.`,
        });
        return;
      }
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = `Caught it: ${chosen.why}`;
      startCase();
    });

    feedback.textContent = 'Select the statement that disagrees with the door badge timestamps.';
    startCase();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const MAGNETIC_PICKUP_MINIGAME: MinigameDefinition = {
  id: 'magnetic_pickup',
  title: 'Magnetic Pickup',
  instruction: 'Move the magnet across open grate squares to collect every key ring without tripping an alarm.',
  timeLimitSec: 95,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalTrays = Math.max(1, ctx.offer.maxSteps);
    let tray = 0;
    let pos = 0; // index in 4x4 grid (0..15)
    let keys = new Set<number>();
    let alarms = new Set<number>();
    let totalKeysFound = 0;

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const boardCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const grid = createEl(ctx.doc, 'div', 'cm-grid-board');
    grid.style.gridTemplateColumns = 'repeat(4, minmax(0, 1fr))';
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    boardCard.append(heading, grid, feedback);

    const navCard = createEl(ctx.doc, 'div', 'cm-card');
    navCard.append(createEl(ctx.doc, 'h3', '', 'Magnet Controls'));
    const navRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    const dirs: Array<{ label: string; dr: number; dc: number }> = [
      { label: 'Up', dr: -1, dc: 0 },
      { label: 'Down', dr: 1, dc: 0 },
      { label: 'Left', dr: 0, dc: -1 },
      { label: 'Right', dr: 0, dc: 1 },
    ];
    for (const d of dirs) {
      const b = createEl(ctx.doc, 'button', 'cm-pill-btn', d.label);
      b.type = 'button';
      b.setAttribute('data-move', d.label.toLowerCase());
      b.addEventListener('click', () => stepDir(d.dr, d.dc));
      navRow.append(b);
    }
    const hintText = createEl(ctx.doc, 'p', '', 'Click any glowing adjacent tile OR use the buttons above.');
    navCard.append(navRow, hintText);

    layout.append(boardCard, navCard);
    ctx.stage.replaceChildren(layout);

    // Pre-verified 4x4 key & alarm coordinates where all keys stay reachable from 0 without crossing alarms.
    const setups: Array<{ keys: number[]; alarms: number[] }> = [
      { keys: [2, 9, 15], alarms: [5, 6, 11] },
      { keys: [3, 8, 14], alarms: [4, 6, 13] },
      { keys: [2, 12, 11], alarms: [5, 9, 10] },
    ];

    function startTray(): void {
      const setup = setups[(tray + ctx.rng.int(0, setups.length)) % setups.length];
      pos = 0;
      keys = new Set(setup.keys);
      alarms = new Set(setup.alarms);
      ctx.onProgress({
        step: tray,
        maxSteps: totalTrays,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, tray, totalTrays),
        label: `Grate ${tray + 1} of ${totalTrays}`,
      });
      render();
    }

    function isAdjacent(a: number, b: number): boolean {
      const ra = Math.floor(a / 4);
      const ca = a % 4;
      const rb = Math.floor(b / 4);
      const cb = b % 4;
      return Math.abs(ra - rb) + Math.abs(ca - cb) === 1;
    }

    function moveTo(target: number): void {
      pos = target;
      if (alarms.has(target)) {
        pos = 0;
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = 'Buzz! Touched an alarm wire; magnet returned to top-left.';
        render();
        return;
      }
      if (keys.delete(target)) {
        totalKeysFound += 1;
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = `Key lifted! ${keys.size} left in tray.`;
      }
      if (keys.size === 0) {
        tray += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, tray, totalTrays);
        if (tray >= totalTrays) {
          ctx.onComplete({
            bonusCents: earned,
            score: totalTrays,
            maxScore: totalTrays,
            summary: `Retrieved every dropped key ring across all ${totalTrays} grate trays.`,
          });
          return;
        }
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = 'Tray cleared! Moving to next grate.';
        startTray();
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
      heading.textContent = `Key Grate ${tray + 1} of ${totalTrays} (${keys.size} keys left)`;
      const cells: HTMLButtonElement[] = [];
      for (let i = 0; i < 16; i++) {
        const here = pos === i;
        const hasKey = keys.has(i);
        const hasAlarm = alarms.has(i);
        const adj = isAdjacent(pos, i);
        const label = here
          ? 'Magnet'
          : hasKey
            ? 'Key ring'
            : hasAlarm
              ? 'Alarm'
              : 'Grate';
        const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', label);
        btn.type = 'button';
        btn.style.textAlign = 'center';
        btn.setAttribute('data-tray-cell', String(i));
        btn.disabled = !adj;
        if (here) btn.classList.add('is-done');
        else if (hasAlarm) btn.classList.add('is-wrong');
        if (adj) {
          btn.addEventListener('click', () => moveTo(i));
        }
        cells.push(btn);
      }
      grid.replaceChildren(...cells);
    }

    feedback.textContent = `Sweep to Key rings and avoid Alarm tiles (${totalKeysFound} picked up so far).`;
    startTray();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const NIGHT_WATCH_MINIGAMES: readonly MinigameDefinition[] = [
  NIGHT_WATCH_CAMERAS_MINIGAME,
  LIGHTS_OUT_MINIGAME,
  BISCUIT_REPORT_MINIGAME,
  MAGNETIC_PICKUP_MINIGAME,
];

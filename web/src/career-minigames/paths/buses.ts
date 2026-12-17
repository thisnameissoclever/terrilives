import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

export const AT_THE_CURB_MINIGAME: MinigameDefinition = {
  id: 'at_the_curb',
  title: 'At the Curb',
  instruction: 'Bring the bus inside the yellow curb boarding zone, then click Open doors.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const zones = [
      { name: 'Civic Square', start: 60, end: 78 },
      { name: 'Market Stop', start: 50, end: 68 },
      { name: 'Oak Terminal', start: 68, end: 86 },
    ];
    const totalStops = Math.max(1, ctx.offer.maxSteps);
    const pickedZones = ctx.rng.shuffle(zones);
    let stopIdx = 0;
    let dist = 0;

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const readout = createEl(ctx.doc, 'p');
    const meter = createEl(ctx.doc, 'div', 'cm-meter-bar');
    const targetBand = createEl(ctx.doc, 'div', 'cm-meter-target');
    const busFill = createEl(ctx.doc, 'div', 'cm-meter-fill');
    meter.append(targetBand, busFill);

    const driveRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    for (const step of [
      { id: 'fast', label: 'Throttle +18m', delta: 18 },
      { id: 'coast', label: 'Coast +8m', delta: 8 },
      { id: 'creep', label: 'Creep +3m', delta: 3 },
      { id: 'back', label: 'Reverse -5m', delta: -5 },
    ]) {
      const btn = createEl(ctx.doc, 'button', 'cm-pill-btn', step.label);
      btn.type = 'button';
      btn.setAttribute('data-curb-step', step.id);
      btn.addEventListener('click', () => {
        dist = Math.max(0, Math.min(100, dist + step.delta));
        render();
      });
      driveRow.append(btn);
    }

    const openBtn = createEl(ctx.doc, 'button', 'hud-button', 'Open doors');
    openBtn.type = 'button';
    openBtn.setAttribute('data-open-doors', 'true');
    setActionIntent(openBtn, 'affirmative');
    driveRow.append(openBtn);

    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    card.append(heading, readout, meter, driveRow, feedback);
    ctx.stage.replaceChildren(card);

    function startStop(): void {
      dist = ctx.rng.int(4, 15);
      ctx.onProgress({
        step: stopIdx,
        maxSteps: totalStops,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, stopIdx, totalStops),
        label: `Stop ${stopIdx + 1} of ${totalStops}`,
      });
      render();
    }

    function render(): void {
      const z = pickedZones[stopIdx % pickedZones.length];
      const aligned = dist >= z.start && dist <= z.end;
      heading.textContent = `${z.name} \u00b7 Stop ${stopIdx + 1} of ${totalStops}`;
      readout.textContent = `Bus nose: ${dist} m | Boarding zone: ${z.start} m to ${z.end} m`;
      targetBand.style.left = `${z.start}%`;
      targetBand.style.width = `${z.end - z.start}%`;
      busFill.style.width = `${dist}%`;
      busFill.style.background = aligned ? '#62d28a' : '#72a8ff';
      openBtn.disabled = !aligned;
      feedback.setAttribute('data-tone', aligned ? 'good' : '');
      feedback.textContent = aligned
        ? 'Aligned cleanly along the curb! Click Open doors.'
        : dist < z.start
          ? `${z.start - dist} m short of the boarding box.`
          : `${dist - z.end} m past the boarding box; back up cleanly.`;
    }

    openBtn.addEventListener('click', () => {
      const z = pickedZones[stopIdx % pickedZones.length];
      if (dist < z.start || dist > z.end) return;
      stopIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, stopIdx, totalStops);
      if (stopIdx >= totalStops) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalStops,
          maxScore: totalStops,
          summary: `Pulled cleanly to the curb at all ${totalStops} stops.`,
        });
        return;
      }
      startStop();
    });

    startStop();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface BusRider {
  readonly id: string;
  readonly name: string;
  readonly wantsSeat: string;
  readonly hint: string;
}

export const EVERYBODY_FITS_MINIGAME: MinigameDefinition = {
  id: 'everybody_fits',
  title: 'Everybody Fits',
  instruction: 'Seat all four riders in the spots matching their needs before departing.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const seats = [
      { id: 'front', name: 'Front Priority (Near step)' },
      { id: 'window', name: 'Window Mid (View)' },
      { id: 'aisle', name: 'Aisle Exit (Fast off)' },
      { id: 'back', name: 'Back Quiet (Calm)' },
    ];
    const riderRounds: readonly (readonly BusRider[])[] = [
      [
        { id: 'r1', name: 'Bea', wantsSeat: 'front', hint: 'Needs Front Priority' },
        { id: 'r2', name: 'Leo', wantsSeat: 'window', hint: 'Wants Window Mid' },
        { id: 'r3', name: 'Sam', wantsSeat: 'aisle', hint: 'Needs Aisle Exit' },
        { id: 'r4', name: 'Maya', wantsSeat: 'back', hint: 'Wants Back Quiet' },
      ],
      [
        { id: 'r1', name: 'Art', wantsSeat: 'aisle', hint: 'Needs Aisle Exit' },
        { id: 'r2', name: 'Nora', wantsSeat: 'front', hint: 'Needs Front Priority' },
        { id: 'r3', name: 'Gus', wantsSeat: 'back', hint: 'Wants Back Quiet' },
        { id: 'r4', name: 'Liv', wantsSeat: 'window', hint: 'Wants Window Mid' },
      ],
    ];
    const totalRoutes = Math.max(1, ctx.offer.maxSteps);
    let roundIdx = 0;
    let riders: BusRider[] = [];
    let selectedRiderId = '';
    let seated: Record<string, string | null> = {};

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const cabinCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const seatList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    cabinCard.append(heading, seatList, feedback);

    const doorCard = createEl(ctx.doc, 'div', 'cm-card');
    doorCard.append(createEl(ctx.doc, 'h3', '', 'Boarding Riders'));
    const riderList = createEl(ctx.doc, 'div', 'cm-row-list');
    const departBtn = createEl(ctx.doc, 'button', 'hud-button', 'Close doors & depart');
    departBtn.type = 'button';
    setActionIntent(departBtn, 'affirmative');
    doorCard.append(riderList, departBtn);

    layout.append(cabinCard, doorCard);
    ctx.stage.replaceChildren(layout);

    function startRound(): void {
      riders = ctx.rng.shuffle(riderRounds[roundIdx % riderRounds.length]);
      selectedRiderId = riders[0].id;
      seated = { front: null, window: null, aisle: null, back: null };
      ctx.onProgress({
        step: roundIdx,
        maxSteps: totalRoutes,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, roundIdx, totalRoutes),
        label: `Coach ${roundIdx + 1} of ${totalRoutes}`,
      });
      render();
    }

    function allSeatedCorrectly(): boolean {
      return seats.every((s) => {
        const rid = seated[s.id];
        const rider = riders.find((r) => r.id === rid);
        return rider?.wantsSeat === s.id;
      });
    }

    function render(): void {
      heading.textContent = `Morning Bus \u00b7 Boarding ${roundIdx + 1} of ${totalRoutes}`;
      const ok = allSeatedCorrectly();

      riderList.replaceChildren(
        ...riders.map((r) => {
          const at = seats.find((s) => seated[s.id] === r.id)?.name.split(' (')[0];
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${r.name} (${r.hint})${at ? ` -> ${at}` : ''}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-rider', r.id);
          btn.setAttribute('data-wants-seat', r.wantsSeat);
          btn.setAttribute('aria-pressed', String(selectedRiderId === r.id));
          if (at) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            selectedRiderId = r.id;
            render();
          });
          return btn;
        }),
      );

      seatList.replaceChildren(
        ...seats.map((s) => {
          const rid = seated[s.id];
          const r = rid ? riders.find((item) => item.id === rid) : null;
          const match = r?.wantsSeat === s.id;
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${s.name} | Rider: ${r ? r.name : 'Empty'}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-bus-seat', s.id);
          if (r) btn.classList.add(match ? 'is-done' : 'is-wrong');
          btn.addEventListener('click', () => {
            for (const key of Object.keys(seated)) {
              if (seated[key] === selectedRiderId) seated[key] = null;
            }
            seated[s.id] = selectedRiderId;
            const nextOpen = riders.find((item) => !Object.values(seated).includes(item.id));
            if (nextOpen) selectedRiderId = nextOpen.id;
            render();
          });
          return btn;
        }),
      );

      departBtn.disabled = !ok;
      feedback.setAttribute('data-tone', ok ? 'good' : '');
      feedback.textContent = ok
        ? 'Everyone fits comfortably! Ready to roll.'
        : 'Pick a rider from the boarding list, then click their requested seat.';
    }

    departBtn.addEventListener('click', () => {
      if (!allSeatedCorrectly()) return;
      roundIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, roundIdx, totalRoutes);
      if (roundIdx >= totalRoutes) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalRoutes,
          maxScore: totalRoutes,
          summary: `Seated every passenger across ${totalRoutes} packed morning runs.`,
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

export const EXACT_CHANGE_MINIGAME: MinigameDefinition = {
  id: 'exact_change',
  title: 'Exact Change',
  instruction: 'Build the exact change due from the fare box coins, then click Hand change.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalFares = Math.max(1, ctx.offer.maxSteps);
    let fareIdx = 0;
    let paidCents = 500;
    let fareCents = 175;
    let dueCents = 325;
    let trayCents = 0;

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const summaryRow = createEl(ctx.doc, 'div', 'cm-row-list');
    const coinRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    for (const c of [
      { id: '100', label: '+$1.00', val: 100 },
      { id: '25', label: '+25c', val: 25 },
      { id: '10', label: '+10c', val: 10 },
      { id: '5', label: '+5c', val: 5 },
    ]) {
      const btn = createEl(ctx.doc, 'button', 'cm-pill-btn', c.label);
      btn.type = 'button';
      btn.setAttribute('data-coin', c.id);
      btn.addEventListener('click', () => {
        trayCents += c.val;
        render();
      });
      coinRow.append(btn);
    }
    const actionRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    const handBtn = createEl(ctx.doc, 'button', 'hud-button', 'Hand change');
    handBtn.type = 'button';
    setActionIntent(handBtn, 'affirmative');
    const clearBtn = createEl(ctx.doc, 'button', 'hud-button', 'Clear tray');
    clearBtn.type = 'button';
    actionRow.append(handBtn, clearBtn);

    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    card.append(heading, summaryRow, coinRow, actionRow, feedback);
    ctx.stage.replaceChildren(card);

    const fmt = (cents: number) => `$${(cents / 100).toFixed(2)}`;

    function startFare(): void {
      paidCents = ctx.rng.pick([500, 1000]);
      // Fare always a multiple of 5 cents safely below tendered bill.
      fareCents = (20 + ctx.rng.int(1, 35)) * 5;
      dueCents = paidCents - fareCents;
      trayCents = 0;
      ctx.onProgress({
        step: fareIdx,
        maxSteps: totalFares,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, fareIdx, totalFares),
        label: `Rider ${fareIdx + 1} of ${totalFares}`,
      });
      render();
    }

    function render(): void {
      heading.textContent = `Farebox Queue \u00b7 Rider ${fareIdx + 1} of ${totalFares}`;
      summaryRow.replaceChildren(
        rowPair(ctx.doc, 'Ticket fare', fmt(fareCents)),
        rowPair(ctx.doc, 'Cash handed over', fmt(paidCents)),
        rowPair(ctx.doc, 'Change due', fmt(dueCents)),
        rowPair(ctx.doc, 'Your change tray', fmt(trayCents)),
      );
    }

    clearBtn.addEventListener('click', () => {
      trayCents = 0;
      render();
    });

    handBtn.addEventListener('click', () => {
      if (trayCents !== dueCents) {
        const diff = Math.abs(dueCents - trayCents);
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent =
          trayCents < dueCents ? `Short by ${fmt(diff)}. Add more coins.` : `Over by ${fmt(diff)}. Clear tray and recount.`;
        return;
      }
      fareIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, fareIdx, totalFares);
      if (fareIdx >= totalFares) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalFares,
          maxScore: totalFares,
          summary: `Made exact change for all ${totalFares} riders without slowing down the line.`,
        });
        return;
      }
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = 'Exact change counted! Next passenger stepping up.';
      startFare();
    });

    feedback.textContent = 'Count out Change due on the tray, then click Hand change.';
    startFare();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const BUS_BEHIND_BUS_MINIGAME: MinigameDefinition = {
  id: 'bus_behind_bus',
  title: 'The Bus Behind the Bus',
  instruction: 'Space all three departure times around the 12-minute loop so every gap is at least 4 minutes.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const busNames = ['Bus #401', 'Bus #402', 'Bus #403'];
    const totalRoutes = Math.max(1, ctx.offer.maxSteps);
    let routeIdx = 0;
    let offsets = [0, 1, 2];

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const busList = createEl(ctx.doc, 'div', 'cm-row-list');
    const gapsLine = createEl(ctx.doc, 'p');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    const lockBtn = createEl(ctx.doc, 'button', 'hud-button', 'Lock timetable');
    lockBtn.type = 'button';
    setActionIntent(lockBtn, 'affirmative');
    card.append(heading, busList, gapsLine, feedback, lockBtn);
    ctx.stage.replaceChildren(card);

    function startRoute(): void {
      const base = ctx.rng.int(0, 12);
      offsets = [base % 12, (base + 1) % 12, (base + 2) % 12];
      ctx.onProgress({
        step: routeIdx,
        maxSteps: totalRoutes,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, routeIdx, totalRoutes),
        label: `Route ${routeIdx + 1} of ${totalRoutes}`,
      });
      render();
    }

    function circularGaps(): { sorted: number[]; gaps: number[]; minGap: number } {
      const sorted = offsets.slice().sort((a, b) => a - b);
      const gaps = [
        sorted[1] - sorted[0],
        sorted[2] - sorted[1],
        12 - sorted[2] + sorted[0],
      ];
      return { sorted, gaps, minGap: Math.min(...gaps) };
    }

    function render(): void {
      const { gaps, minGap } = circularGaps();
      const ok = minGap >= 4;
      heading.textContent = `Loop Dispatch \u00b7 Route ${routeIdx + 1} of ${totalRoutes}`;
      gapsLine.textContent = `Current headway gaps: ${gaps.join('m, ')}m (Target: every gap >= 4m)`;

      busList.replaceChildren(
        ...busNames.map((name, idx) => {
          const row = createEl(ctx.doc, 'div', `cm-list-item${ok ? ' is-ok' : ''}`);
          const label = createEl(ctx.doc, 'span', '', `${name} departs at :${String(offsets[idx]).padStart(2, '0')} min`);
          const ctrls = createEl(ctx.doc, 'div', 'cm-choice-row');
          const minus = createEl(ctx.doc, 'button', 'cm-pill-btn', '-1m');
          minus.type = 'button';
          minus.setAttribute('data-bus-adjust', `${idx}:down`);
          minus.addEventListener('click', () => {
            offsets[idx] = (offsets[idx] + 11) % 12;
            render();
          });
          const plus = createEl(ctx.doc, 'button', 'cm-pill-btn', '+1m');
          plus.type = 'button';
          plus.setAttribute('data-bus-adjust', `${idx}:up`);
          plus.addEventListener('click', () => {
            offsets[idx] = (offsets[idx] + 1) % 12;
            render();
          });
          ctrls.append(minus, plus);
          row.append(label, ctrls);
          return row;
        }),
      );

      lockBtn.disabled = !ok;
      feedback.setAttribute('data-tone', ok ? 'good' : '');
      feedback.textContent = ok
        ? 'Smooth 4-minute intervals across the whole loop! Click Lock timetable.'
        : 'Buses are bunched up. Spread all 3 offsets around the 12-minute loop.';
    }

    lockBtn.addEventListener('click', () => {
      if (circularGaps().minGap < 4) return;
      routeIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, routeIdx, totalRoutes);
      if (routeIdx >= totalRoutes) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalRoutes,
          maxScore: totalRoutes,
          summary: `Unbunched ${totalRoutes} circular bus routes with crisp even headways.`,
        });
        return;
      }
      startRoute();
    });

    startRoute();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

function rowPair(doc: Document, label: string, value: string): HTMLElement {
  const row = createEl(doc, 'div', 'cm-list-item');
  row.append(createEl(doc, 'span', '', label), createEl(doc, 'strong', '', value));
  return row;
}

export const BUSES_MINIGAMES: readonly MinigameDefinition[] = [
  AT_THE_CURB_MINIGAME,
  EVERYBODY_FITS_MINIGAME,
  EXACT_CHANGE_MINIGAME,
  BUS_BEHIND_BUS_MINIGAME,
];

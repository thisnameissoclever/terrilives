import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

interface DrinkOrder {
  readonly cup: string;
  readonly base: string;
  readonly milk: string;
  readonly extra: string;
}

export const TWO_CUPS_AHEAD_MINIGAME: MinigameDefinition = {
  id: 'two_cups_ahead',
  title: 'Two Cups Ahead',
  instruction: 'Select the matching size, base, milk, and topper for each customer order.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const cups = ['Small', 'Medium', 'Large'];
    const bases = ['Single Espresso', 'Double Espresso', 'Matcha'];
    const milks = ['Dairy', 'Oat', 'None'];
    const extras = ['Plain', 'Cinnamon', 'Vanilla'];

    const totalOrders = Math.max(1, ctx.offer.maxSteps);
    let step = 0;
    let target: DrinkOrder = makeOrder();
    let choice: DrinkOrder = { cup: cups[0], base: bases[0], milk: milks[0], extra: extras[0] };

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const buildCard = createEl(ctx.doc, 'div', 'cm-card');
    const buildHeading = createEl(ctx.doc, 'h3');
    const controlsWrap = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    buildCard.append(buildHeading, controlsWrap, feedback);

    const ticketCard = createEl(ctx.doc, 'div', 'cm-card');
    const ticketHeading = createEl(ctx.doc, 'h3', '', 'Customer Ticket');
    const ticketList = createEl(ctx.doc, 'div', 'cm-row-list');
    const serveBtn = createEl(ctx.doc, 'button', 'hud-button', 'Serve drink');
    serveBtn.type = 'button';
    setActionIntent(serveBtn, 'affirmative');
    ticketCard.append(ticketHeading, ticketList, serveBtn);

    layout.append(buildCard, ticketCard);
    ctx.stage.replaceChildren(layout);

    function makeOrder(): DrinkOrder {
      return {
        cup: ctx.rng.pick(cups),
        base: ctx.rng.pick(bases),
        milk: ctx.rng.pick(milks),
        extra: ctx.rng.pick(extras),
      };
    }

    function renderGroup(label: string, key: keyof DrinkOrder, values: readonly string[]): HTMLElement {
      const box = createEl(ctx.doc, 'div', 'cm-row-list');
      box.append(createEl(ctx.doc, 'span', 'cm-toast-eyebrow', label));
      const row = createEl(ctx.doc, 'div', 'cm-choice-row');
      for (const val of values) {
        const btn = createEl(ctx.doc, 'button', 'cm-pill-btn', val);
        btn.type = 'button';
        btn.setAttribute('data-field', `${key}:${val}`);
        btn.setAttribute('aria-pressed', String(choice[key] === val));
        btn.addEventListener('click', () => {
          choice = { ...choice, [key]: val };
          render();
        });
        row.append(btn);
      }
      box.append(row);
      return box;
    }

    function render(): void {
      buildHeading.textContent = `Drink Counter \u00b7 Ticket ${step + 1} of ${totalOrders}`;
      controlsWrap.replaceChildren(
        renderGroup('Cup size', 'cup', cups),
        renderGroup('Shot / base', 'base', bases),
        renderGroup('Milk', 'milk', milks),
        renderGroup('Topper', 'extra', extras),
      );
      ticketList.replaceChildren(
        rowPair(ctx.doc, 'Size', target.cup),
        rowPair(ctx.doc, 'Base', target.base),
        rowPair(ctx.doc, 'Milk', target.milk),
        rowPair(ctx.doc, 'Topper', target.extra),
      );
    }

    serveBtn.addEventListener('click', () => {
      const mismatches: string[] = [];
      if (choice.cup !== target.cup) mismatches.push('size');
      if (choice.base !== target.base) mismatches.push('base');
      if (choice.milk !== target.milk) mismatches.push('milk');
      if (choice.extra !== target.extra) mismatches.push('topper');
      if (mismatches.length > 0) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `Hold up: check ${mismatches.join(', ')}.`;
        return;
      }
      step += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, step, totalOrders);
      ctx.onProgress({
        step,
        maxSteps: totalOrders,
        securedBonusCents: earned,
        label: `Served ${step} of ${totalOrders}`,
      });
      if (step >= totalOrders) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalOrders,
          maxScore: totalOrders,
          summary: `Cleared ${totalOrders} drinks accurately during the counter rush.`,
        });
        return;
      }
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = 'Clean pour! Next customer ticket up.';
      target = makeOrder();
      render();
    });

    feedback.textContent = 'Build the ticket from the ingredients panel and click Serve drink.';
    ctx.onProgress({
      step: 0,
      maxSteps: totalOrders,
      securedBonusCents: 0,
      label: `Ticket 1 of ${totalOrders}`,
    });
    render();

    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

const FOAM_PATTERNS: readonly { readonly name: string; readonly cells: readonly number[] }[] = [
  {
    name: 'Classic Heart',
    cells: [
      0, 1, 1, 0,
      1, 1, 1, 1,
      0, 1, 1, 0,
      0, 0, 1, 0,
    ],
  },
  {
    name: 'Rosetta Leaf',
    cells: [
      0, 1, 0, 0,
      1, 1, 1, 0,
      0, 1, 1, 1,
      0, 0, 1, 0,
    ],
  },
  {
    name: 'Crescent Swirl',
    cells: [
      0, 1, 1, 1,
      1, 1, 0, 0,
      1, 1, 0, 0,
      0, 1, 1, 0,
    ],
  },
];

export const FOAM_ART_MINIGAME: MinigameDefinition = {
  id: 'foam_art',
  title: 'Foam Art',
  instruction: 'Click cells in Your Cup to copy the Target Pattern stencil, then click Finish pour.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalLattes = Math.max(1, ctx.offer.maxSteps);
    const patterns = ctx.rng.shuffle(FOAM_PATTERNS);
    let step = 0;
    let cup = new Array<number>(16).fill(0);
    let target = patterns[0];

    const wrap = createEl(ctx.doc, 'div', 'cm-compare-grid');
    const stencilCard = createEl(ctx.doc, 'div', 'cm-card');
    const stencilHeading = createEl(ctx.doc, 'h3');
    const stencilGrid = createEl(ctx.doc, 'div', 'cm-grid-board');
    stencilGrid.style.gridTemplateColumns = 'repeat(4, minmax(0, 1fr))';
    stencilCard.append(stencilHeading, stencilGrid);

    const cupCard = createEl(ctx.doc, 'div', 'cm-card');
    const cupHeading = createEl(ctx.doc, 'h3');
    const cupGrid = createEl(ctx.doc, 'div', 'cm-grid-board');
    cupGrid.style.gridTemplateColumns = 'repeat(4, minmax(0, 1fr))';
    const actions = createEl(ctx.doc, 'div', 'cm-choice-row');
    const pourBtn = createEl(ctx.doc, 'button', 'hud-button', 'Finish pour');
    pourBtn.type = 'button';
    setActionIntent(pourBtn, 'affirmative');
    const clearBtn = createEl(ctx.doc, 'button', 'hud-button', 'Clear cup');
    clearBtn.type = 'button';
    actions.append(pourBtn, clearBtn);
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    cupCard.append(cupHeading, cupGrid, actions, feedback);

    wrap.append(stencilCard, cupCard);
    ctx.stage.replaceChildren(wrap);

    function startPattern(): void {
      target = patterns[step % patterns.length];
      cup = new Array<number>(16).fill(0);
      ctx.onProgress({
        step,
        maxSteps: totalLattes,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, step, totalLattes),
        label: `Latte ${step + 1} of ${totalLattes}`,
      });
      render();
    }

    function countDiff(): number {
      let diff = 0;
      for (let i = 0; i < 16; i++) {
        if (cup[i] !== target.cells[i]) diff += 1;
      }
      return diff;
    }

    function render(): void {
      stencilHeading.textContent = `Target Stencil \u00b7 ${target.name}`;
      cupHeading.textContent = `Your Cup (${16 - countDiff()} / 16 match)`;

      stencilGrid.replaceChildren(
        ...target.cells.map((v, idx) => {
          const cell = createEl(ctx.doc, 'div', 'cm-tile-btn', v === 1 ? 'Foam' : 'Crema');
          cell.style.textAlign = 'center';
          cell.style.opacity = v === 1 ? '1' : '0.45';
          if (v === 1) cell.classList.add('is-done');
          cell.setAttribute('data-stencil', String(idx));
          return cell;
        }),
      );

      cupGrid.replaceChildren(
        ...cup.map((v, idx) => {
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', v === 1 ? 'Foam' : 'Empty');
          btn.type = 'button';
          btn.style.textAlign = 'center';
          btn.setAttribute('data-cup-cell', String(idx));
          btn.setAttribute('aria-pressed', String(v === 1));
          if (v === 1) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            cup[idx] = cup[idx] === 1 ? 0 : 1;
            render();
          });
          return btn;
        }),
      );
    }

    clearBtn.addEventListener('click', () => {
      cup.fill(0);
      render();
    });

    pourBtn.addEventListener('click', () => {
      const diff = countDiff();
      if (diff > 0) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `${diff} spot${diff === 1 ? '' : 's'} off the stencil.`;
        return;
      }
      step += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, step, totalLattes);
      if (step >= totalLattes) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalLattes,
          maxScore: totalLattes,
          summary: `Poured ${totalLattes} clean foam designs without smudging a cup.`,
        });
        return;
      }
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = 'Crisp pattern! Fresh mug ready.';
      startPattern();
    });

    feedback.textContent = 'Match every Foam cell on the cup grid.';
    startPattern();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface StationInfo {
  readonly id: string;
  readonly name: string;
  readonly bestFor: string;
}

export const EVERYONE_NEEDS_SINK_MINIGAME: MinigameDefinition = {
  id: 'everyone_needs_sink',
  title: 'Everyone Needs the Sink',
  instruction: 'Put each barista on the station matching their strength so no counter backs up.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const stations: readonly StationInfo[] = [
      { id: 'espresso', name: 'Espresso Bar', bestFor: 'espresso' },
      { id: 'sink', name: 'Dish Sink', bestFor: 'sink' },
      { id: 'counter', name: 'Pastry Counter', bestFor: 'counter' },
    ];
    const staffRoster = [
      { id: 'theo', name: 'Theo', trait: 'Dual-boiler pro', bestStation: 'espresso' },
      { id: 'mina', name: 'Mina', trait: 'Three-rack dish blur', bestStation: 'sink' },
      { id: 'rae', name: 'Rae', trait: 'Chatter-proof cashier', bestStation: 'counter' },
    ];
    const totalWaves = Math.max(1, ctx.offer.maxSteps);
    let wave = 0;
    let selectedStaffId = staffRoster[0].id;
    let assignments: Record<string, string | null> = {};
    let waveStaff = ctx.rng.shuffle(staffRoster);

    const wrap = createEl(ctx.doc, 'div', 'cm-split-layout');
    const floorCard = createEl(ctx.doc, 'div', 'cm-card');
    const waveHeading = createEl(ctx.doc, 'h3');
    const stationList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    floorCard.append(waveHeading, stationList, feedback);

    const crewCard = createEl(ctx.doc, 'div', 'cm-card');
    crewCard.append(createEl(ctx.doc, 'h3', '', 'Shift Crew'));
    const crewList = createEl(ctx.doc, 'div', 'cm-row-list');
    const runBtn = createEl(ctx.doc, 'button', 'hud-button', 'Run wave');
    runBtn.type = 'button';
    setActionIntent(runBtn, 'affirmative');
    crewCard.append(crewList, runBtn);

    wrap.append(floorCard, crewCard);
    ctx.stage.replaceChildren(wrap);

    function startWave(): void {
      waveStaff = ctx.rng.shuffle(staffRoster);
      assignments = { espresso: null, sink: null, counter: null };
      selectedStaffId = waveStaff[0].id;
      ctx.onProgress({
        step: wave,
        maxSteps: totalWaves,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, wave, totalWaves),
        label: `Rush wave ${wave + 1} of ${totalWaves}`,
      });
      render();
    }

    function allClear(): boolean {
      return stations.every((s) => {
        const who = assignments[s.id];
        if (!who) return false;
        const staff = waveStaff.find((st) => st.id === who);
        return staff?.bestStation === s.bestFor;
      });
    }

    function render(): void {
      waveHeading.textContent = `Floor Rush \u00b7 Wave ${wave + 1} of ${totalWaves}`;
      const ok = allClear();

      crewList.replaceChildren(
        ...waveStaff.map((member) => {
          const placedAt = stations.find((s) => assignments[s.id] === member.id)?.name;
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${member.name} (${member.trait})${placedAt ? ` -> ${placedAt}` : ''}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-staff', member.id);
          btn.setAttribute('aria-pressed', String(selectedStaffId === member.id));
          if (placedAt) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            selectedStaffId = member.id;
            render();
          });
          return btn;
        }),
      );

      stationList.replaceChildren(
        ...stations.map((s) => {
          const currentId = assignments[s.id];
          const member = currentId ? waveStaff.find((m) => m.id === currentId) : null;
          const matched = member?.bestStation === s.bestFor;
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${s.name} | Assigned: ${member ? `${member.name}${matched ? ' (Queue clear)' : ' (Backing up!)'}` : 'Unstaffed'}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-station', s.id);
          if (member) btn.classList.add(matched ? 'is-done' : 'is-wrong');
          btn.addEventListener('click', () => {
            for (const key of Object.keys(assignments)) {
              if (assignments[key] === selectedStaffId) assignments[key] = null;
            }
            assignments[s.id] = selectedStaffId;
            const unplaced = waveStaff.find(
              (m) => !Object.values(assignments).includes(m.id),
            );
            if (unplaced) selectedStaffId = unplaced.id;
            render();
          });
          return btn;
        }),
      );

      runBtn.disabled = !ok;
      feedback.setAttribute('data-tone', ok ? 'good' : '');
      feedback.textContent = ok
        ? 'Every station is matched cleanly. Click Run wave.'
        : 'Select a barista from the roster, then click their matching station.';
    }

    runBtn.addEventListener('click', () => {
      if (!allClear()) return;
      wave += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, wave, totalWaves);
      if (wave >= totalWaves) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalWaves,
          maxScore: totalWaves,
          summary: `Kept the sink and espresso queue moving across all ${totalWaves} waves.`,
        });
        return;
      }
      startWave();
    });

    startWave();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const TASTING_NOTES_MINIGAME: MinigameDefinition = {
  id: 'tasting_notes',
  title: 'Tasting Notes',
  instruction: 'Adjust Roast, Acidity, and Sweetness from 1 to 5 and Taste sample to dial in the roast.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalBlends = Math.max(1, ctx.offer.maxSteps);
    let blend = 0;
    let target = { roast: 3, acidity: 3, sweetness: 3 };
    let dial = { roast: 3, acidity: 3, sweetness: 3 };
    let clues = { roast: 'Unchecked', acidity: 'Unchecked', sweetness: 'Unchecked' };
    let tastings = 0;

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const hintLine = createEl(ctx.doc, 'p');
    const axesWrap = createEl(ctx.doc, 'div', 'cm-row-list');
    const btnRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    const tasteBtn = createEl(ctx.doc, 'button', 'hud-button', 'Taste sample');
    tasteBtn.type = 'button';
    setActionIntent(tasteBtn, 'affirmative');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    btnRow.append(tasteBtn);
    card.append(heading, hintLine, axesWrap, btnRow, feedback);
    ctx.stage.replaceChildren(card);

    function startBlend(): void {
      target = {
        roast: ctx.rng.int(1, 6),
        acidity: ctx.rng.int(1, 6),
        sweetness: ctx.rng.int(1, 6),
      };
      dial = { roast: 3, acidity: 3, sweetness: 3 };
      clues = { roast: 'Untasted', acidity: 'Untasted', sweetness: 'Untasted' };
      const roastNote = target.roast >= 4 ? 'Deep cocoa finish' : target.roast <= 2 ? 'Light cereal aroma' : 'Medium nutty balance';
      const acidNote = target.acidity >= 4 ? 'bright citrus sparkle' : 'soft rounded finish';
      hintLine.textContent = `Roaster card: "${roastNote} with ${acidNote}."`;
      ctx.onProgress({
        step: blend,
        maxSteps: totalBlends,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, blend, totalBlends),
        label: `Blend ${blend + 1} of ${totalBlends}`,
      });
      render();
    }

    function axisRow(key: 'roast' | 'acidity' | 'sweetness', label: string): HTMLElement {
      const row = createEl(ctx.doc, 'div', 'cm-list-item');
      const controls = createEl(ctx.doc, 'div', 'cm-choice-row');
      const minus = createEl(ctx.doc, 'button', 'cm-pill-btn', '-');
      minus.type = 'button';
      minus.setAttribute('data-dial', `${key}:down`);
      minus.setAttribute('aria-label', `Decrease ${label}`);
      minus.disabled = dial[key] <= 1;
      minus.addEventListener('click', () => {
        dial[key] = Math.max(1, dial[key] - 1);
        render();
      });
      const val = createEl(ctx.doc, 'strong', '', `${dial[key]} / 5`);
      const plus = createEl(ctx.doc, 'button', 'cm-pill-btn', '+');
      plus.type = 'button';
      plus.setAttribute('data-dial', `${key}:up`);
      plus.setAttribute('aria-label', `Increase ${label}`);
      plus.disabled = dial[key] >= 5;
      plus.addEventListener('click', () => {
        dial[key] = Math.min(5, dial[key] + 1);
        render();
      });
      controls.append(minus, val, plus);
      row.append(createEl(ctx.doc, 'span', '', `${label} (${clues[key]})`), controls);
      return row;
    }

    function render(): void {
      heading.textContent = `House Roast ${blend + 1} of ${totalBlends}`;
      axesWrap.replaceChildren(
        axisRow('roast', 'Roast'),
        axisRow('acidity', 'Acidity'),
        axisRow('sweetness', 'Sweetness'),
      );
    }

    tasteBtn.addEventListener('click', () => {
      tastings += 1;
      const compare = (actual: number, goal: number) =>
        actual === goal ? 'Spot on!' : actual < goal ? 'Too low (higher)' : 'Too high (lower)';
      clues = {
        roast: compare(dial.roast, target.roast),
        acidity: compare(dial.acidity, target.acidity),
        sweetness: compare(dial.sweetness, target.sweetness),
      };
      if (dial.roast === target.roast && dial.acidity === target.acidity && dial.sweetness === target.sweetness) {
        blend += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, blend, totalBlends);
        if (blend >= totalBlends) {
          ctx.onComplete({
            bonusCents: earned,
            score: Math.max(1, 10 - tastings),
            maxScore: 10,
            summary: `Matched all ${totalBlends} house roast cards in ${tastings} tasting${tastings === 1 ? '' : 's'}.`,
          });
          return;
        }
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = 'Spot on! Next house roast queued.';
        startBlend();
        return;
      }
      feedback.setAttribute('data-tone', '');
      feedback.textContent = `Tasted batch: Roast ${clues.roast} | Acidity ${clues.acidity} | Sweetness ${clues.sweetness}.`;
      render();
    });

    feedback.textContent = 'Set Roast, Acidity, and Sweetness then click Taste sample.';
    startBlend();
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

export const CAFE_MINIGAMES: readonly MinigameDefinition[] = [
  TWO_CUPS_AHEAD_MINIGAME,
  FOAM_ART_MINIGAME,
  EVERYONE_NEEDS_SINK_MINIGAME,
  TASTING_NOTES_MINIGAME,
];

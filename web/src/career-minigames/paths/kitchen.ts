import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

interface DirtyPlate {
  readonly id: string;
  readonly label: string;
  readonly tool: 'rinse' | 'scrub';
}

export const GOOD_PLATES_MINIGAME: MinigameDefinition = {
  id: 'good_plates',
  title: 'The Good Plates',
  instruction: 'Wash each stacked plate using Hot Rinse (sauce) or Steel Scrub (charred) before suds run low.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const maxSuds = 6;
    const totalRacks = Math.max(1, ctx.offer.maxSteps);
    let rackIdx = 0;
    let suds = maxSuds;
    let plates: DirtyPlate[] = [];
    let selectedTool: 'rinse' | 'scrub' = 'rinse';

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const sinkCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const plateList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    sinkCard.append(heading, plateList, feedback);

    const toolCard = createEl(ctx.doc, 'div', 'cm-card');
    const sudsHeading = createEl(ctx.doc, 'h3');
    const rinseBtn = createEl(ctx.doc, 'button', 'cm-pill-btn', 'Hot Rinse (1 suds)');
    rinseBtn.type = 'button';
    rinseBtn.setAttribute('data-wash-tool', 'rinse');
    const scrubBtn = createEl(ctx.doc, 'button', 'cm-pill-btn', 'Steel Scrub (1 suds)');
    scrubBtn.type = 'button';
    scrubBtn.setAttribute('data-wash-tool', 'scrub');
    const refillBtn = createEl(ctx.doc, 'button', 'hud-button', 'Refill soap suds');
    refillBtn.type = 'button';
    toolCard.append(sudsHeading, rinseBtn, scrubBtn, refillBtn);

    layout.append(sinkCard, toolCard);
    ctx.stage.replaceChildren(layout);

    function startRack(): void {
      suds = maxSuds;
      plates = ctx.rng.shuffle([
        { id: 'p1', label: 'Tomato Soup Bowl (Light sauce -> Rinse)', tool: 'rinse' },
        { id: 'p2', label: 'Roast Pan (Baked-on crust -> Scrub)', tool: 'scrub' },
        { id: 'p3', label: 'Salad Plate (Dressing -> Rinse)', tool: 'rinse' },
        { id: 'p4', label: 'Gratin Dish (Charred cheese -> Scrub)', tool: 'scrub' },
      ]);
      ctx.onProgress({
        step: rackIdx,
        maxSteps: totalRacks,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, rackIdx, totalRacks),
        label: `Rack ${rackIdx + 1} of ${totalRacks}`,
      });
      render();
    }

    function render(): void {
      heading.textContent = `Dish Pit \u00b7 Rack ${rackIdx + 1} of ${totalRacks} (${plates.length} left)`;
      sudsHeading.textContent = `Soap Suds: ${suds} / ${maxSuds}`;
      rinseBtn.setAttribute('aria-pressed', String(selectedTool === 'rinse'));
      scrubBtn.setAttribute('aria-pressed', String(selectedTool === 'scrub'));

      plateList.replaceChildren(
        ...plates.map((plate) => {
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', plate.label);
          btn.type = 'button';
          btn.setAttribute('data-plate-tool', plate.tool);
          btn.setAttribute('data-plate-id', plate.id);
          btn.addEventListener('click', () => washPlate(plate));
          return btn;
        }),
      );
    }

    function washPlate(plate: DirtyPlate): void {
      if (suds <= 0) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = 'Out of suds! Click Refill soap suds first.';
        return;
      }
      if (selectedTool !== plate.tool) {
        suds = Math.max(0, suds - 2);
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `Wrong tool wasted soap! Use ${plate.tool === 'rinse' ? 'Hot Rinse' : 'Steel Scrub'}.`;
        render();
        return;
      }
      suds = Math.max(0, suds - 1);
      plates = plates.filter((p) => p.id !== plate.id);
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = 'Sparkling clean plate stacked on the dry rack!';
      if (plates.length === 0) {
        rackIdx += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, rackIdx, totalRacks);
        if (rackIdx >= totalRacks) {
          ctx.onComplete({
            bonusCents: earned,
            score: totalRacks,
            maxScore: totalRacks,
            summary: `Cleared all ${totalRacks} dinner-rush racks before the dry stack ran empty.`,
          });
          return;
        }
        startRack();
        return;
      }
      render();
    }

    rinseBtn.addEventListener('click', () => { selectedTool = 'rinse'; render(); });
    scrubBtn.addEventListener('click', () => { selectedTool = 'scrub'; render(); });
    refillBtn.addEventListener('click', () => {
      suds = maxSuds;
      feedback.setAttribute('data-tone', '');
      feedback.textContent = 'Fresh soap dispenser pumped.';
      render();
    });

    feedback.textContent = 'Choose Hot Rinse or Steel Scrub, then click matching plates.';
    startRack();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface BurnerPan {
  readonly id: string;
  readonly name: string;
  readonly cookMin: number;
}

const BURNER_TICKETS: readonly (readonly BurnerPan[])[] = [
  [
    { id: 'b1', name: 'Sirloin Pan', cookMin: 5 },
    { id: 'b2', name: 'Shallot Glaze', cookMin: 3 },
    { id: 'b3', name: 'Green Beans', cookMin: 2 },
  ],
  [
    { id: 'b1', name: 'Roast Duck', cookMin: 6 },
    { id: 'b2', name: 'Herb Polenta', cookMin: 4 },
    { id: 'b3', name: 'Warm Jus', cookMin: 1 },
  ],
];

export const EVERYTHING_AT_ONCE_MINIGAME: MinigameDefinition = {
  id: 'everything_at_once',
  title: 'Everything at Once',
  instruction: 'Stagger each pan start minute so all three pans finish cooking at the exact same minute.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalTickets = Math.max(1, ctx.offer.maxSteps);
    const tickets = ctx.rng.shuffle(BURNER_TICKETS);
    let ticketIdx = 0;
    let starts: number[] = [0, 0, 0];

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const panList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    const fireBtn = createEl(ctx.doc, 'button', 'hud-button', 'Fire ticket');
    fireBtn.type = 'button';
    setActionIntent(fireBtn, 'affirmative');
    card.append(heading, panList, feedback, fireBtn);
    ctx.stage.replaceChildren(card);

    function startTicket(): void {
      starts = [0, 0, 0];
      ctx.onProgress({
        step: ticketIdx,
        maxSteps: totalTickets,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, ticketIdx, totalTickets),
        label: `Ticket ${ticketIdx + 1} of ${totalTickets}`,
      });
      render();
    }

    function finishMinutes(): number[] {
      const pans = tickets[ticketIdx % tickets.length];
      return pans.map((p, i) => starts[i] + p.cookMin);
    }

    function isSynced(): boolean {
      const fins = finishMinutes();
      return fins.every((f) => f === fins[0]);
    }

    function render(): void {
      const pans = tickets[ticketIdx % tickets.length];
      const synced = isSynced();
      const fins = finishMinutes();
      heading.textContent = `Line Station \u00b7 Ticket ${ticketIdx + 1} of ${totalTickets}`;

      panList.replaceChildren(
        ...pans.map((p, idx) => {
          const row = createEl(ctx.doc, 'div', `cm-list-item${fins[idx] === fins[0] ? ' is-ok' : ''}`);
          const info = createEl(
            ctx.doc,
            'span',
            '',
            `${p.name} (${p.cookMin}m cook) | Start: min ${starts[idx]} -> Done: min ${fins[idx]}`,
          );
          const ctrls = createEl(ctx.doc, 'div', 'cm-choice-row');
          const minus = createEl(ctx.doc, 'button', 'cm-pill-btn', '-1m');
          minus.type = 'button';
          minus.setAttribute('data-pan-adjust', `${idx}:down`);
          minus.disabled = starts[idx] <= 0;
          minus.addEventListener('click', () => {
            starts[idx] = Math.max(0, starts[idx] - 1);
            render();
          });
          const plus = createEl(ctx.doc, 'button', 'cm-pill-btn', '+1m');
          plus.type = 'button';
          plus.setAttribute('data-pan-adjust', `${idx}:up`);
          plus.disabled = starts[idx] >= 6;
          plus.addEventListener('click', () => {
            starts[idx] = Math.min(6, starts[idx] + 1);
            render();
          });
          ctrls.append(minus, plus);
          row.append(info, ctrls);
          return row;
        }),
      );

      fireBtn.disabled = !synced;
      feedback.setAttribute('data-tone', synced ? 'good' : '');
      feedback.textContent = synced
        ? `Synchronized! Every pan finishes hot together at min ${fins[0]}.`
        : 'Delay shorter pans with +1m until every "Done" minute matches.';
    }

    fireBtn.addEventListener('click', () => {
      if (!isSynced()) return;
      ticketIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, ticketIdx, totalTickets);
      if (ticketIdx >= totalTickets) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalTickets,
          maxScore: totalTickets,
          summary: `Landed all ${totalTickets} multi-burner tickets hot at the pass together.`,
        });
        return;
      }
      startTicket();
    });

    startTicket();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface PassDish {
  readonly id: string;
  readonly label: string;
  readonly valid: boolean;
}

interface TableTicket {
  readonly needs: readonly string[];
  readonly dishes: readonly PassDish[];
}

const TABLE_SEVEN_CASES: readonly TableTicket[] = [
  {
    needs: ['Roast Chicken [Warm]', 'Garlic Potatoes [Warm]', 'Herb Gravy [Warm]'],
    dishes: [
      { id: 'd1', label: 'Roast Chicken | Table 7 [Warm]', valid: true },
      { id: 'd2', label: 'Garlic Potatoes | Table 7 [Warm]', valid: true },
      { id: 'd3', label: 'Herb Gravy | Table 7 [Warm]', valid: true },
      { id: 'd4', label: 'Roast Chicken | Table 4 [Warm]', valid: false },
      { id: 'd5', label: 'Garlic Potatoes | Table 7 [Cold]', valid: false },
      { id: 'd6', label: 'Lemon Tart | Table 2 [Cold]', valid: false },
    ],
  },
  {
    needs: ['Grilled Trout [Warm]', 'Wild Rice [Warm]', 'Dill Butter [Warm]'],
    dishes: [
      { id: 'd1', label: 'Grilled Trout | Table 7 [Warm]', valid: true },
      { id: 'd2', label: 'Wild Rice | Table 7 [Warm]', valid: true },
      { id: 'd3', label: 'Dill Butter | Table 7 [Warm]', valid: true },
      { id: 'd4', label: 'Grilled Trout | Table 7 [Cold]', valid: false },
      { id: 'd5', label: 'Wild Rice | Table 5 [Warm]', valid: false },
      { id: 'd6', label: 'Tomato Soup | Table 3 [Cold]', valid: false },
    ],
  },
  {
    needs: ['Pork Cutlet [Warm]', 'Braised Cabbage [Warm]', 'Mustard Jus [Warm]'],
    dishes: [
      { id: 'd1', label: 'Pork Cutlet | Table 7 [Warm]', valid: true },
      { id: 'd2', label: 'Braised Cabbage | Table 7 [Warm]', valid: true },
      { id: 'd3', label: 'Mustard Jus | Table 7 [Warm]', valid: true },
      { id: 'd4', label: 'Mustard Jus | Table 7 [Cold]', valid: false },
      { id: 'd5', label: 'Pork Cutlet | Table 9 [Warm]', valid: false },
      { id: 'd6', label: 'Apple Pie | Table 1 [Warm]', valid: false },
    ],
  },
];

export const TABLE_SEVEN_MINIGAME: MinigameDefinition = {
  id: 'table_seven',
  title: 'Table Seven Is Looking Over',
  instruction: 'Pick the 3 warm dishes labeled Table 7 onto your tray and click Send tray.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalTrays = Math.max(1, ctx.offer.maxSteps);
    const cases = ctx.rng.shuffle(TABLE_SEVEN_CASES);
    let trayIdx = 0;
    let picked = new Set<string>();
    let passDishes: PassDish[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const passCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const dishGrid = createEl(ctx.doc, 'div', 'cm-grid-board');
    dishGrid.style.gridTemplateColumns = 'repeat(2, minmax(0, 1fr))';
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    passCard.append(heading, dishGrid, feedback);

    const ticketCard = createEl(ctx.doc, 'div', 'cm-card');
    ticketCard.append(createEl(ctx.doc, 'h3', '', 'Table 7 Ticket'));
    const needList = createEl(ctx.doc, 'div', 'cm-row-list');
    const sendBtn = createEl(ctx.doc, 'button', 'hud-button', 'Send tray');
    sendBtn.type = 'button';
    setActionIntent(sendBtn, 'affirmative');
    ticketCard.append(needList, sendBtn);

    layout.append(passCard, ticketCard);
    ctx.stage.replaceChildren(layout);

    function startTray(): void {
      const c = cases[trayIdx % cases.length];
      passDishes = ctx.rng.shuffle(c.dishes);
      picked = new Set<string>();
      ctx.onProgress({
        step: trayIdx,
        maxSteps: totalTrays,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, trayIdx, totalTrays),
        label: `Course ${trayIdx + 1} of ${totalTrays}`,
      });
      render();
    }

    function render(): void {
      const c = cases[trayIdx % cases.length];
      heading.textContent = `Pass Window \u00b7 Course ${trayIdx + 1} of ${totalTrays} (${picked.size}/3 selected)`;
      needList.replaceChildren(...c.needs.map((line) => createEl(ctx.doc, 'div', 'cm-list-item', line)));

      dishGrid.replaceChildren(
        ...passDishes.map((dish) => {
          const isPicked = picked.has(dish.id);
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', dish.label);
          btn.type = 'button';
          btn.setAttribute('data-pass-dish', dish.id);
          btn.setAttribute('data-valid-dish', String(dish.valid));
          btn.setAttribute('aria-pressed', String(isPicked));
          if (isPicked) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            if (picked.has(dish.id)) picked.delete(dish.id);
            else if (picked.size < 3) picked.add(dish.id);
            render();
          });
          return btn;
        }),
      );

      sendBtn.disabled = picked.size !== 3;
    }

    sendBtn.addEventListener('click', () => {
      if (picked.size !== 3) return;
      const chosen = passDishes.filter((d) => picked.has(d.id));
      if (!chosen.every((d) => d.valid)) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = 'Wait: only put Warm dishes clearly tagged for Table 7 on this tray.';
        return;
      }
      trayIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, trayIdx, totalTrays);
      if (trayIdx >= totalTrays) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalTrays,
          maxScore: totalTrays,
          summary: `Plated all ${totalTrays} hot Table 7 courses cleanly without sending cold decoys.`,
        });
        return;
      }
      feedback.setAttribute('data-tone', 'good');
      feedback.textContent = 'Hot tray sent! Next course coming up.';
      startTray();
    });

    feedback.textContent = 'Select 3 Warm Table 7 plates, then click Send tray.';
    startTray();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface SpecialDish {
  readonly id: string;
  readonly name: string;
  readonly cost: Readonly<Record<string, number>>;
}

interface SpecialsCase {
  readonly stock: Readonly<Record<string, number>>;
  readonly dishes: readonly SpecialDish[];
}

const SPECIALS_CASES: readonly SpecialsCase[] = [
  {
    stock: { Fish: 2, Herbs: 3, Butter: 3, Cream: 2 },
    dishes: [
      { id: 'd1', name: 'Pan Bass', cost: { Fish: 2, Herbs: 1, Butter: 1 } },
      { id: 'd2', name: 'Herb Broth', cost: { Herbs: 1, Butter: 1 } },
      { id: 'd3', name: 'Creamed Leeks', cost: { Cream: 2, Butter: 1, Herbs: 1 } },
      { id: 'd4', name: 'Butter Fish Bake', cost: { Fish: 2, Butter: 3, Cream: 2 } },
      { id: 'd5', name: 'Rich Tart', cost: { Cream: 2, Butter: 3 } },
    ],
  },
  {
    stock: { Beef: 2, Wine: 3, Greens: 3, Garlic: 2 },
    dishes: [
      { id: 's1', name: 'Short Rib', cost: { Beef: 2, Wine: 1, Garlic: 1 } },
      { id: 's2', name: 'Glazed Carrots', cost: { Wine: 1, Greens: 1 } },
      { id: 's3', name: 'Charred Kale', cost: { Greens: 2, Garlic: 1, Wine: 1 } },
      { id: 's4', name: 'Prime Roast', cost: { Beef: 2, Wine: 3, Garlic: 2 } },
      { id: 's5', name: 'Garlic Puree', cost: { Garlic: 2, Wine: 2 } },
    ],
  },
];

export const SPECIALS_BOARD_MINIGAME: MinigameDefinition = {
  id: 'specials_board',
  title: 'Specials Board',
  instruction: 'Choose 3 specials that stay inside the available pantry stock for every ingredient.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalMenus = Math.max(1, ctx.offer.maxSteps);
    const cases = ctx.rng.shuffle(SPECIALS_CASES);
    let menuIdx = 0;
    let picked = new Set<string>();
    let dishes: SpecialDish[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const menuCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const dishList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    menuCard.append(heading, dishList, feedback);

    const stockCard = createEl(ctx.doc, 'div', 'cm-card');
    stockCard.append(createEl(ctx.doc, 'h3', '', 'Pantry Remaining'));
    const stockList = createEl(ctx.doc, 'div', 'cm-row-list');
    const postBtn = createEl(ctx.doc, 'button', 'hud-button', 'Post specials board');
    postBtn.type = 'button';
    setActionIntent(postBtn, 'affirmative');
    stockCard.append(stockList, postBtn);

    layout.append(menuCard, stockCard);
    ctx.stage.replaceChildren(layout);

    function startMenu(): void {
      const c = cases[menuIdx % cases.length];
      dishes = ctx.rng.shuffle(c.dishes);
      picked = new Set<string>();
      ctx.onProgress({
        step: menuIdx,
        maxSteps: totalMenus,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, menuIdx, totalMenus),
        label: `Board ${menuIdx + 1} of ${totalMenus}`,
      });
      render();
    }

    function computeRemaining(): Record<string, number> {
      const c = cases[menuIdx % cases.length];
      const rem: Record<string, number> = { ...c.stock };
      for (const d of dishes) {
        if (!picked.has(d.id)) continue;
        for (const [k, qty] of Object.entries(d.cost)) {
          rem[k] = (rem[k] ?? 0) - qty;
        }
      }
      return rem;
    }

    function render(): void {
      const rem = computeRemaining();
      const deficit = Object.entries(rem).filter(([, v]) => v < 0).map(([k]) => k);
      const valid = picked.size === 3 && deficit.length === 0;
      heading.textContent = `Dinner Specials ${menuIdx + 1} of ${totalMenus} (${picked.size}/3 picked)`;

      stockList.replaceChildren(
        ...Object.entries(rem).map(([k, v]) => {
          const row = createEl(ctx.doc, 'div', `cm-list-item${v < 0 ? ' is-warn' : v === 0 ? ' is-ok' : ''}`);
          row.append(createEl(ctx.doc, 'span', '', k), createEl(ctx.doc, 'strong', '', `${v}`));
          return row;
        }),
      );

      dishList.replaceChildren(
        ...dishes.map((d) => {
          const costStr = Object.entries(d.cost).map(([k, v]) => `${k} ${v}`).join(', ');
          const isPicked = picked.has(d.id);
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', `${d.name} (${costStr})`);
          btn.type = 'button';
          btn.setAttribute('data-special-dish', d.id);
          btn.setAttribute('data-cost', JSON.stringify(d.cost));
          btn.setAttribute('aria-pressed', String(isPicked));
          if (isPicked) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            if (picked.has(d.id)) picked.delete(d.id);
            else if (picked.size < 3) picked.add(d.id);
            render();
          });
          return btn;
        }),
      );

      postBtn.disabled = !valid;
      if (deficit.length > 0) {
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `Out of stock on: ${deficit.join(', ')}. Swap a dish.`;
      } else if (valid) {
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = 'All 3 dishes fit cleanly inside tonight pantry stock!';
      } else {
        feedback.setAttribute('data-tone', '');
        feedback.textContent = 'Select 3 dishes that keep every ingredient at 0 or higher.';
      }
    }

    postBtn.addEventListener('click', () => {
      const rem = computeRemaining();
      if (picked.size !== 3 || Object.values(rem).some((v) => v < 0)) return;
      menuIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, menuIdx, totalMenus);
      if (menuIdx >= totalMenus) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalMenus,
          maxScore: totalMenus,
          summary: `Planned ${totalMenus} dinner specials boards cleanly within pantry inventory.`,
        });
        return;
      }
      startMenu();
    });

    startMenu();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const KITCHEN_MINIGAMES: readonly MinigameDefinition[] = [
  GOOD_PLATES_MINIGAME,
  EVERYTHING_AT_ONCE_MINIGAME,
  TABLE_SEVEN_MINIGAME,
  SPECIALS_BOARD_MINIGAME,
];

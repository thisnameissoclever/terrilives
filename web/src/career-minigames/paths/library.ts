import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

interface CartBook {
  readonly code: number;
  readonly callNumber: string;
  readonly title: string;
}

const BOOK_SETS: readonly (readonly CartBook[])[] = [
  [
    { code: 398.2, callNumber: '398.2 FOL', title: 'Northern Folktales' },
    { code: 523.1, callNumber: '523.1 AST', title: 'Night Sky Charts' },
    { code: 641.5, callNumber: '641.5 PAN', title: 'Campfire Baking' },
    { code: 796.3, callNumber: '796.3 BAL', title: 'Park Rules' },
    { code: 910.4, callNumber: '910.4 MAP', title: 'Old Coastal Roads' },
  ],
  [
    { code: 158.1, callNumber: '158.1 HAB', title: 'Quiet Focus' },
    { code: 333.7, callNumber: '333.7 RIV', title: 'Watershed Notes' },
    { code: 582.1, callNumber: '582.1 TRE', title: 'Street Trees Guide' },
    { code: 745.5, callNumber: '745.5 PAP', title: 'Folded Lampshades' },
    { code: 818.6, callNumber: '818.6 ESS', title: 'Rainy Bus Notes' },
  ],
];

export const RETURN_CART_MINIGAME: MinigameDefinition = {
  id: 'return_cart',
  title: 'Return Cart',
  instruction: 'Click two spines to swap them until call numbers run smallest to largest, then Shelve cart.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalCarts = Math.max(1, ctx.offer.maxSteps);
    let cartIdx = 0;
    let shelf: CartBook[] = [];
    let selectedSlot: number | null = null;

    const card = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const list = createEl(ctx.doc, 'div', 'cm-row-list');
    const row = createEl(ctx.doc, 'div', 'cm-choice-row');
    const shelveBtn = createEl(ctx.doc, 'button', 'hud-button', 'Shelve cart');
    shelveBtn.type = 'button';
    setActionIntent(shelveBtn, 'affirmative');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    row.append(shelveBtn);
    card.append(heading, list, row, feedback);
    ctx.stage.replaceChildren(card);

    function isSorted(items: readonly CartBook[]): boolean {
      for (let i = 1; i < items.length; i++) {
        if (items[i - 1].code > items[i].code) return false;
      }
      return true;
    }

    function startCart(): void {
      const base = BOOK_SETS[cartIdx % BOOK_SETS.length];
      shelf = ctx.rng.shuffle(base);
      if (isSorted(shelf)) {
        const tmp = shelf[0];
        shelf[0] = shelf[shelf.length - 1];
        shelf[shelf.length - 1] = tmp;
      }
      selectedSlot = null;
      ctx.onProgress({
        step: cartIdx,
        maxSteps: totalCarts,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, cartIdx, totalCarts),
        label: `Cart ${cartIdx + 1} of ${totalCarts}`,
      });
      render();
    }

    function render(): void {
      const sorted = isSorted(shelf);
      heading.textContent = `Return Spine Rack ${cartIdx + 1} of ${totalCarts}`;
      list.replaceChildren(
        ...shelf.map((book, idx) => {
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${book.callNumber} | ${book.title}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-spine', String(idx));
          btn.setAttribute('data-code', String(book.code));
          btn.setAttribute('aria-pressed', String(selectedSlot === idx));
          if (sorted) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            if (selectedSlot === null) {
              selectedSlot = idx;
            } else if (selectedSlot === idx) {
              selectedSlot = null;
            } else {
              const tmp = shelf[selectedSlot];
              shelf[selectedSlot] = shelf[idx];
              shelf[idx] = tmp;
              selectedSlot = null;
            }
            render();
          });
          return btn;
        }),
      );
      shelveBtn.disabled = !sorted;
      feedback.setAttribute('data-tone', sorted ? 'good' : '');
      feedback.textContent = sorted
        ? 'All call numbers sit in ascending order. Click Shelve cart.'
        : selectedSlot === null
          ? 'Pick a book spine to swap with another slot.'
          : `Selected slot ${selectedSlot + 1}. Click another slot to swap.`;
    }

    shelveBtn.addEventListener('click', () => {
      if (!isSorted(shelf)) return;
      cartIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, cartIdx, totalCarts);
      if (cartIdx >= totalCarts) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalCarts,
          maxScore: totalCarts,
          summary: `Shelved ${totalCarts} heavy return carts in crisp Dewey order.`,
        });
        return;
      }
      startCart();
    });

    startCart();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface CatalogBook {
  readonly id: string;
  readonly title: string;
  readonly cover: string;
  readonly author: string;
  readonly topic: string;
}

interface CatalogRequest {
  readonly clueLines: readonly string[];
  readonly matchId: string;
  readonly books: readonly CatalogBook[];
}

const BLUE_COVER_CASES: readonly CatalogRequest[] = [
  {
    clueLines: ['Cloth cover: Blue', 'Author surname starts with M', 'Topic: Ferries or Ships'],
    matchId: 'b3',
    books: [
      { id: 'b1', title: 'Red Dock Ledger', cover: 'Red', author: 'Morris', topic: 'Ferries' },
      { id: 'b2', title: 'Harbor Birds', cover: 'Blue', author: 'Kent', topic: 'Ferries' },
      { id: 'b3', title: 'Midnight Crossings', cover: 'Blue', author: 'Mercer', topic: 'Ferries' },
      { id: 'b4', title: 'Orchard Almanac', cover: 'Blue', author: 'Morton', topic: 'Botany' },
    ],
  },
  {
    clueLines: ['Cover: Green', 'Author surname starts with K', 'Topic: Bread Baking'],
    matchId: 'g2',
    books: [
      { id: 'g1', title: 'Rye & Salt', cover: 'Tan', author: 'Keller', topic: 'Bread Baking' },
      { id: 'g2', title: 'Sourdough Mornings', cover: 'Green', author: 'Kahn', topic: 'Bread Baking' },
      { id: 'g3', title: 'Moss Gardens', cover: 'Green', author: 'Kemp', topic: 'Gardening' },
      { id: 'g4', title: 'Crust Secrets', cover: 'Green', author: 'Bauer', topic: 'Bread Baking' },
    ],
  },
];

export const BLUE_COVER_MINIGAME: MinigameDefinition = {
  id: 'blue_cover',
  title: 'It Had a Blue Cover',
  instruction: 'Match all three patron clues to find the exact book in the card catalog.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalReq = Math.max(1, ctx.offer.maxSteps);
    const cases = ctx.rng.shuffle(BLUE_COVER_CASES);
    let idx = 0;
    let mistakes = 0;
    let books: CatalogBook[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const shelfCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const bookList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    shelfCard.append(heading, bookList, feedback);

    const clueCard = createEl(ctx.doc, 'div', 'cm-card');
    clueCard.append(createEl(ctx.doc, 'h3', '', 'Patron Memory'));
    const clueList = createEl(ctx.doc, 'div', 'cm-row-list');
    clueCard.append(clueList);

    layout.append(shelfCard, clueCard);
    ctx.stage.replaceChildren(layout);

    function startReq(): void {
      const c = cases[idx % cases.length];
      books = ctx.rng.shuffle(c.books);
      ctx.onProgress({
        step: idx,
        maxSteps: totalReq,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, idx, totalReq),
        label: `Lookup ${idx + 1} of ${totalReq}`,
      });
      render();
    }

    function render(): void {
      const c = cases[idx % cases.length];
      heading.textContent = `Catalog Desk \u00b7 Request ${idx + 1} of ${totalReq}`;
      clueList.replaceChildren(...c.clueLines.map((line) => createEl(ctx.doc, 'div', 'cm-list-item', line)));
      bookList.replaceChildren(
        ...books.map((book) => {
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `"${book.title}" | ${book.cover} cover | Author: ${book.author} | ${book.topic}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-book-id', book.id);
          btn.setAttribute('data-match', String(book.id === c.matchId));
          btn.addEventListener('click', () => {
            if (book.id !== c.matchId) {
              mistakes += 1;
              feedback.setAttribute('data-tone', 'bad');
              feedback.textContent = `"${book.title}" misses at least one clue (${book.cover}, ${book.author}, ${book.topic}).`;
              return;
            }
            idx += 1;
            const earned = stepBonusCents(ctx.offer.maxBonusCents, idx, totalReq);
            if (idx >= totalReq) {
              const factor = Math.max(0.65, 1 - mistakes * 0.15);
              ctx.onComplete({
                bonusCents: Math.round(earned * factor),
                score: Math.max(1, totalReq * 2 - mistakes),
                maxScore: totalReq * 2,
                summary: `Tracked down all ${totalReq} vaguely described catalog titles.`,
              });
              return;
            }
            feedback.setAttribute('data-tone', 'good');
            feedback.textContent = `Found "${book.title}"! Next patron waiting.`;
            startReq();
          });
          return btn;
        }),
      );
    }

    feedback.textContent = 'Check color, surname initial, and topic before pulling a title.';
    startReq();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface ChainBook {
  readonly id: string;
  readonly title: string;
  readonly tags: readonly [string, string];
}

interface ChainPuzzle {
  readonly start: ChainBook;
  readonly goal: ChainBook;
  readonly candidates: readonly ChainBook[];
}

const CHAIN_PUZZLES: readonly ChainPuzzle[] = [
  {
    start: { id: 'start', title: 'Tidepool Creatures', tags: ['Ocean', 'Field Guide'] },
    goal: { id: 'goal', title: 'Wooden Lighthouses', tags: ['Carpentry', 'Coastline'] },
    candidates: [
      { id: 'c1', title: 'Salt Marsh Sketchbook', tags: ['Field Guide', 'Art'] },
      { id: 'c2', title: 'Timber Boatbuilding', tags: ['Art', 'Carpentry'] },
      { id: 'c3', title: 'Desert Cactus Care', tags: ['Botany', 'Dry'] },
      { id: 'c4', title: 'Pocket Astronomy', tags: ['Space', 'Night'] },
    ],
  },
  {
    start: { id: 'start', title: 'Sourdough Yeast', tags: ['Baking', 'Microbes'] },
    goal: { id: 'goal', title: 'City Rooftop Hives', tags: ['Pollination', 'Gardens'] },
    candidates: [
      { id: 'c1', title: 'Orchard Cider Press', tags: ['Microbes', 'Apples'] },
      { id: 'c2', title: 'Spring Blossom Notes', tags: ['Apples', 'Pollination'] },
      { id: 'c3', title: 'Railway Bridges', tags: ['Steel', 'Transit'] },
      { id: 'c4', title: 'Wool Spinning', tags: ['Crafts', 'Loom'] },
    ],
  },
];

export const READING_CHAIN_MINIGAME: MinigameDefinition = {
  id: 'reading_chain',
  title: 'Reading Chain',
  instruction: 'Pick Bridge 1 and Bridge 2 so each book in the trail shares at least one topic tag with the next.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalTrails = Math.max(1, ctx.offer.maxSteps);
    const puzzles = ctx.rng.shuffle(CHAIN_PUZZLES);
    let idx = 0;
    let activeSlot: 0 | 1 = 0;
    let picks: [ChainBook | null, ChainBook | null] = [null, null];
    let pool: ChainBook[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const chainCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const trailList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    const handBtn = createEl(ctx.doc, 'button', 'hud-button', 'Hand trail to reader');
    handBtn.type = 'button';
    setActionIntent(handBtn, 'affirmative');
    chainCard.append(heading, trailList, feedback, handBtn);

    const shelfCard = createEl(ctx.doc, 'div', 'cm-card');
    shelfCard.append(createEl(ctx.doc, 'h3', '', 'Shelf Picks'));
    const candList = createEl(ctx.doc, 'div', 'cm-row-list');
    shelfCard.append(candList);

    layout.append(chainCard, shelfCard);
    ctx.stage.replaceChildren(layout);

    function shareTag(a: ChainBook | null, b: ChainBook | null): boolean {
      if (!a || !b) return false;
      return a.tags.some((t) => b.tags.includes(t));
    }

    function startPuzzle(): void {
      const p = puzzles[idx % puzzles.length];
      pool = ctx.rng.shuffle(p.candidates);
      picks = [null, null];
      activeSlot = 0;
      ctx.onProgress({
        step: idx,
        maxSteps: totalTrails,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, idx, totalTrails),
        label: `Trail ${idx + 1} of ${totalTrails}`,
      });
      render();
    }

    function checkValid(): boolean {
      const p = puzzles[idx % puzzles.length];
      if (!picks[0] || !picks[1] || picks[0].id === picks[1].id) return false;
      return shareTag(p.start, picks[0]) && shareTag(picks[0], picks[1]) && shareTag(picks[1], p.goal);
    }

    function render(): void {
      const p = puzzles[idx % puzzles.length];
      heading.textContent = `Reader Trail ${idx + 1} of ${totalTrails}`;
      const ok = checkValid();

      const startBox = createEl(
        ctx.doc,
        'div',
        'cm-list-item is-ok',
        `Start: ${p.start.title} [${p.start.tags.join(', ')}]`,
      );
      const b1Btn = createEl(
        ctx.doc,
        'button',
        'cm-tile-btn',
        picks[0] ? `Bridge 1: ${picks[0].title} [${picks[0].tags.join(', ')}]` : 'Bridge 1: (Click to choose)',
      );
      b1Btn.type = 'button';
      b1Btn.setAttribute('data-bridge-slot', '0');
      b1Btn.setAttribute('aria-pressed', String(activeSlot === 0));
      if (shareTag(p.start, picks[0])) b1Btn.classList.add('is-done');
      b1Btn.addEventListener('click', () => { activeSlot = 0; render(); });

      const b2Btn = createEl(
        ctx.doc,
        'button',
        'cm-tile-btn',
        picks[1] ? `Bridge 2: ${picks[1].title} [${picks[1].tags.join(', ')}]` : 'Bridge 2: (Click to choose)',
      );
      b2Btn.type = 'button';
      b2Btn.setAttribute('data-bridge-slot', '1');
      b2Btn.setAttribute('aria-pressed', String(activeSlot === 1));
      if (shareTag(picks[0], picks[1]) && shareTag(picks[1], p.goal)) b2Btn.classList.add('is-done');
      b2Btn.addEventListener('click', () => { activeSlot = 1; render(); });

      const goalBox = createEl(
        ctx.doc,
        'div',
        'cm-list-item is-ok',
        `Goal: ${p.goal.title} [${p.goal.tags.join(', ')}]`,
      );
      trailList.replaceChildren(startBox, b1Btn, b2Btn, goalBox);

      candList.replaceChildren(
        ...pool.map((c) => {
          const btn = createEl(ctx.doc, 'button', 'cm-tile-btn', `${c.title} [${c.tags.join(', ')}]`);
          btn.type = 'button';
          btn.setAttribute('data-chain-pick', c.id);
          btn.setAttribute('data-tags', c.tags.join(','));
          btn.addEventListener('click', () => {
            picks[activeSlot] = c;
            if (activeSlot === 0 && !picks[1]) activeSlot = 1;
            render();
          });
          return btn;
        }),
      );

      handBtn.disabled = !ok;
      feedback.setAttribute('data-tone', ok ? 'good' : '');
      feedback.textContent = ok
        ? 'Every link shares a topic! Hand the trail over.'
        : 'Link Start -> Bridge 1 -> Bridge 2 -> Goal with matching tags.';
    }

    handBtn.addEventListener('click', () => {
      if (!checkValid()) return;
      idx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, idx, totalTrails);
      if (idx >= totalTrails) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalTrails,
          maxScore: totalTrails,
          summary: `Built ${totalTrails} smooth reading chains connecting unexpected topics.`,
        });
        return;
      }
      startPuzzle();
    });

    startPuzzle();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface SaleBox {
  readonly id: string;
  readonly label: string;
  readonly price: number;
  readonly genres: readonly string[];
}

interface SaleCase {
  readonly budget: number;
  readonly needed: readonly string[];
  readonly boxes: readonly SaleBox[];
}

const BOOK_SALE_CASES: readonly SaleCase[] = [
  {
    budget: 18,
    needed: ['Mystery', 'Gardening'],
    boxes: [
      { id: 'x1', label: 'Crate 1', price: 8, genres: ['Mystery', 'Poetry'] },
      { id: 'x2', label: 'Crate 2', price: 9, genres: ['Gardening', 'Travel'] },
      { id: 'x3', label: 'Crate 3', price: 12, genres: ['Mystery', 'Cooking'] },
      { id: 'x4', label: 'Crate 4', price: 7, genres: ['Sci-Fi', 'Travel'] },
    ],
  },
  {
    budget: 15,
    needed: ['History', 'Maps'],
    boxes: [
      { id: 'y1', label: 'Box A', price: 7, genres: ['History', 'Drama'] },
      { id: 'y2', label: 'Box B', price: 7, genres: ['Maps', 'Birds'] },
      { id: 'y3', label: 'Box C', price: 11, genres: ['History', 'Art'] },
      { id: 'y4', label: 'Box D', price: 6, genres: ['Sports', 'Comics'] },
    ],
  },
  {
    budget: 20,
    needed: ['Folklore', 'Crafts', 'Cooking'],
    boxes: [
      { id: 'z1', label: 'Lot East', price: 10, genres: ['Folklore', 'Crafts'] },
      { id: 'z2', label: 'Lot West', price: 9, genres: ['Cooking', 'Travel'] },
      { id: 'z3', label: 'Lot North', price: 13, genres: ['Folklore', 'Cooking'] },
      { id: 'z4', label: 'Lot South', price: 12, genres: ['Crafts', 'Music'] },
    ],
  },
];

export const BOOK_SALE_BOX_MINIGAME: MinigameDefinition = {
  id: 'book_sale_box',
  title: 'One Box at the Book Sale',
  instruction: 'Bid on auction crates covering every requested genre without going over the library budget.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalAuctions = Math.max(1, ctx.offer.maxSteps);
    const cases = ctx.rng.shuffle(BOOK_SALE_CASES);
    let idx = 0;
    let picked = new Set<string>();
    let boxes: SaleBox[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const lotsCard = createEl(ctx.doc, 'div', 'cm-card');
    const heading = createEl(ctx.doc, 'h3');
    const boxList = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    lotsCard.append(heading, boxList, feedback);

    const budgetCard = createEl(ctx.doc, 'div', 'cm-card');
    const budgetHeading = createEl(ctx.doc, 'h3');
    const needList = createEl(ctx.doc, 'div', 'cm-row-list');
    const bidBtn = createEl(ctx.doc, 'button', 'hud-button', 'Place bid');
    bidBtn.type = 'button';
    setActionIntent(bidBtn, 'affirmative');
    budgetCard.append(budgetHeading, needList, bidBtn);

    layout.append(lotsCard, budgetCard);
    ctx.stage.replaceChildren(layout);

    function startAuction(): void {
      const c = cases[idx % cases.length];
      boxes = ctx.rng.shuffle(c.boxes);
      picked = new Set<string>();
      ctx.onProgress({
        step: idx,
        maxSteps: totalAuctions,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, idx, totalAuctions),
        label: `Auction ${idx + 1} of ${totalAuctions}`,
      });
      render();
    }

    function evaluate(): { total: number; covered: ReadonlySet<string>; ok: boolean; msg: string } {
      const c = cases[idx % cases.length];
      let total = 0;
      const covered = new Set<string>();
      for (const b of boxes) {
        if (!picked.has(b.id)) continue;
        total += b.price;
        for (const g of b.genres) covered.add(g);
      }
      const missing = c.needed.filter((g) => !covered.has(g));
      if (total > c.budget) {
        return { total, covered, ok: false, msg: `Over budget by $${total - c.budget}. Drop a crate.` };
      }
      if (missing.length > 0) {
        return { total, covered, ok: false, msg: `Still missing: ${missing.join(', ')}.` };
      }
      return { total, covered, ok: true, msg: `$${total} fits under $${c.budget} with all genres!` };
    }

    function render(): void {
      const c = cases[idx % cases.length];
      const state = evaluate();
      heading.textContent = `Used Book Sale \u00b7 Round ${idx + 1} of ${totalAuctions}`;
      budgetHeading.textContent = `Spent: $${state.total} / $${c.budget} budget`;

      needList.replaceChildren(
        ...c.needed.map((genre) => {
          const has = state.covered.has(genre);
          const row = createEl(ctx.doc, 'div', `cm-list-item${has ? ' is-ok' : ''}`);
          row.append(createEl(ctx.doc, 'span', '', genre), createEl(ctx.doc, 'strong', '', has ? 'Covered' : 'Needed'));
          return row;
        }),
      );

      boxList.replaceChildren(
        ...boxes.map((b) => {
          const isPicked = picked.has(b.id);
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${b.label} ($${b.price}) | ${b.genres.join(', ')}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-sale-box', b.id);
          btn.setAttribute('data-price', String(b.price));
          btn.setAttribute('data-genres', b.genres.join(','));
          btn.setAttribute('aria-pressed', String(isPicked));
          if (isPicked) btn.classList.add('is-done');
          btn.addEventListener('click', () => {
            if (picked.has(b.id)) picked.delete(b.id);
            else picked.add(b.id);
            render();
          });
          return btn;
        }),
      );

      bidBtn.disabled = !state.ok;
      feedback.setAttribute('data-tone', state.ok ? 'good' : state.total > c.budget ? 'bad' : '');
      feedback.textContent = state.msg;
    }

    bidBtn.addEventListener('click', () => {
      if (!evaluate().ok) return;
      idx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, idx, totalAuctions);
      if (idx >= totalAuctions) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalAuctions,
          maxScore: totalAuctions,
          summary: `Won all ${totalAuctions} requested crate lots cleanly inside the book-sale budget.`,
        });
        return;
      }
      startAuction();
    });

    startAuction();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

export const LIBRARY_MINIGAMES: readonly MinigameDefinition[] = [
  RETURN_CART_MINIGAME,
  BLUE_COVER_MINIGAME,
  READING_CHAIN_MINIGAME,
  BOOK_SALE_BOX_MINIGAME,
];

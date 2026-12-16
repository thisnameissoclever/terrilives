import { createEl, stepBonusCents, type MinigameContext, type MinigameDefinition, type MinigameInstance } from '../types.js';
import { setActionIntent } from '../../ui/action-intent.js';

const PORT_N = 1;
const PORT_E = 2;
const PORT_S = 4;
const PORT_W = 8;

function rotateMaskCW(mask: number): number {
  let out = 0;
  if (mask & PORT_N) out |= PORT_E;
  if (mask & PORT_E) out |= PORT_S;
  if (mask & PORT_S) out |= PORT_W;
  if (mask & PORT_W) out |= PORT_N;
  return out;
}

function rotateTimes(mask: number, turns: number): number {
  let cur = mask;
  const count = ((turns % 4) + 4) % 4;
  for (let i = 0; i < count; i++) cur = rotateMaskCW(cur);
  return cur;
}

function maskLabel(mask: number): string {
  const dirs: string[] = [];
  if (mask & PORT_N) dirs.push('North');
  if (mask & PORT_E) dirs.push('East');
  if (mask & PORT_S) dirs.push('South');
  if (mask & PORT_W) dirs.push('West');
  return dirs.length > 0 ? dirs.join(', ') : 'none';
}

interface ReplyTemplate {
  readonly masks: readonly number[];
  readonly tags: Readonly<Record<number, string>>;
  readonly required: readonly number[];
  readonly excluded: number;
  readonly fixed: readonly number[];
}

// Each 3x3 layout has at least one clean route from source tile 0 ("You") to both
// required colleagues without reaching the excluded guest ("Jo").
const REPLY_ALL_TEMPLATES: readonly ReplyTemplate[] = [
  {
    masks: [
      PORT_E, PORT_W | PORT_E | PORT_S, PORT_W,
      PORT_E | PORT_S, PORT_N | PORT_S | PORT_W, PORT_W,
      PORT_N | PORT_E, PORT_N, PORT_N | PORT_W,
    ],
    tags: { 0: 'You', 2: 'Nell', 5: 'Jo', 7: 'Owen' },
    required: [2, 7],
    excluded: 5,
    fixed: [0, 2, 5, 7],
  },
  {
    masks: [
      PORT_S, PORT_E | PORT_W, PORT_S,
      PORT_N | PORT_E, PORT_W | PORT_E | PORT_S, PORT_W | PORT_N,
      PORT_N, PORT_N | PORT_E, PORT_W,
    ],
    tags: { 0: 'You', 2: 'Nell', 6: 'Jo', 8: 'Owen' },
    required: [2, 8],
    excluded: 6,
    fixed: [0, 2, 6, 8],
  },
  {
    masks: [
      PORT_E, PORT_W | PORT_S, PORT_W,
      PORT_E | PORT_S, PORT_N | PORT_W | PORT_E, PORT_W | PORT_S,
      PORT_N, PORT_E | PORT_W, PORT_N,
    ],
    tags: { 0: 'You', 2: 'Jo', 6: 'Nell', 8: 'Owen' },
    required: [6, 8],
    excluded: 2,
    fixed: [0, 2, 6, 8],
  },
];

function evaluateReplyGrid(grid: readonly number[], template: ReplyTemplate): ReadonlySet<number> {
  const visited = new Set<number>([0]);
  const queue: number[] = [0];
  while (queue.length > 0) {
    const idx = queue.shift()!;
    const mask = grid[idx];
    const row = Math.floor(idx / 3);
    const col = idx % 3;
    if ((mask & PORT_N) && row > 0) {
      const n = idx - 3;
      if ((grid[n] & PORT_S) && !visited.has(n)) { visited.add(n); queue.push(n); }
    }
    if ((mask & PORT_E) && col < 2) {
      const e = idx + 1;
      if ((grid[e] & PORT_W) && !visited.has(e)) { visited.add(e); queue.push(e); }
    }
    if ((mask & PORT_S) && row < 2) {
      const s = idx + 3;
      if ((grid[s] & PORT_N) && !visited.has(s)) { visited.add(s); queue.push(s); }
    }
    if ((mask & PORT_W) && col > 0) {
      const w = idx - 1;
      if ((grid[w] & PORT_E) && !visited.has(w)) { visited.add(w); queue.push(w); }
    }
  }
  return visited;
}

function buildPipeArms(doc: Document, mask: number): HTMLElement {
  const glyph = createEl(doc, 'div', 'cm-pipe-glyph');
  glyph.style.position = 'relative';
  glyph.style.width = '52px';
  glyph.style.height = '52px';
  glyph.style.pointerEvents = 'none';
  const hub = createEl(doc, 'span');
  hub.style.position = 'absolute';
  hub.style.left = '20px';
  hub.style.top = '20px';
  hub.style.width = '12px';
  hub.style.height = '12px';
  hub.style.borderRadius = '3px';
  hub.style.background = 'currentColor';
  glyph.append(hub);
  const arms: Array<{ bit: number; style: Partial<CSSStyleDeclaration> }> = [
    { bit: PORT_N, style: { left: '22px', top: '0px', width: '8px', height: '24px' } },
    { bit: PORT_S, style: { left: '22px', top: '28px', width: '8px', height: '24px' } },
    { bit: PORT_W, style: { left: '0px', top: '22px', width: '24px', height: '8px' } },
    { bit: PORT_E, style: { left: '28px', top: '22px', width: '24px', height: '8px' } },
  ];
  for (const arm of arms) {
    if ((mask & arm.bit) === 0) continue;
    const node = createEl(doc, 'span');
    node.style.position = 'absolute';
    node.style.background = 'currentColor';
    node.style.borderRadius = '2px';
    Object.assign(node.style, arm.style);
    glyph.append(node);
  }
  return glyph;
}

export const REPLY_ALL_MINIGAME: MinigameDefinition = {
  id: 'reply_all',
  title: 'Reply All',
  instruction: 'Rotate tiles to route the invite from You to Nell and Owen while keeping Jo off the thread.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalRounds = Math.max(1, ctx.offer.maxSteps);
    const templates = ctx.rng.shuffle(REPLY_ALL_TEMPLATES);
    let round = 0;
    let grid: number[] = [];
    let initialGrid: number[] = [];
    let template = templates[0];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const boardCard = createEl(ctx.doc, 'div', 'cm-card');
    const gridEl = createEl(ctx.doc, 'div', 'cm-pipe-grid');
    gridEl.style.gridTemplateColumns = 'repeat(3, auto)';
    const roundHint = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    boardCard.append(gridEl, roundHint);

    const sideCard = createEl(ctx.doc, 'div', 'cm-card');
    const sideHeading = createEl(ctx.doc, 'h3', '', 'Recipients');
    const recipientList = createEl(ctx.doc, 'div', 'cm-row-list');
    const btnRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    const sendBtn = createEl(ctx.doc, 'button', 'hud-button', 'Send invitation');
    sendBtn.type = 'button';
    setActionIntent(sendBtn, 'affirmative');
    const resetBtn = createEl(ctx.doc, 'button', 'hud-button', 'Reset tiles');
    resetBtn.type = 'button';
    btnRow.append(sendBtn, resetBtn);
    sideCard.append(sideHeading, recipientList, btnRow);

    layout.append(boardCard, sideCard);
    ctx.stage.replaceChildren(layout);

    function startRound(): void {
      template = templates[round % templates.length];
      const fixedSet = new Set(template.fixed);
      initialGrid = template.masks.map((mask, idx) => {
        if (fixedSet.has(idx)) return mask;
        // Pick a non-zero offset when possible so boards need at least a click or two.
        const turns = ctx.rng.int(1, 4);
        return rotateTimes(mask, turns);
      });
      // If scrambling still happened to solve it immediately, rotate tile 4 once more.
      const testReached = evaluateReplyGrid(initialGrid, template);
      if (template.required.every((id) => testReached.has(id)) && !testReached.has(template.excluded)) {
        initialGrid[4] = rotateMaskCW(initialGrid[4]);
      }
      grid = initialGrid.slice();
      ctx.onProgress({
        step: round,
        maxSteps: totalRounds,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, round, totalRounds),
        label: `Thread ${round + 1} of ${totalRounds}`,
      });
      render();
    }

    function render(): void {
      const reached = evaluateReplyGrid(grid, template);
      const fixedSet = new Set(template.fixed);
      const reqOk = template.required.every((idx) => reached.has(idx));
      const joHit = reached.has(template.excluded);
      const valid = reqOk && !joHit;

      const tileButtons: HTMLButtonElement[] = [];
      for (let i = 0; i < 9; i++) {
        const mask = grid[i];
        const tag = template.tags[i];
        const fixed = fixedSet.has(i);
        const isPowered = reached.has(i);
        const isJo = i === template.excluded && isPowered;
        const btn = createEl(ctx.doc, 'button', 'cm-pipe-tile');
        btn.type = 'button';
        btn.setAttribute('data-cell', String(i));
        if (isJo) btn.classList.add('is-hazard');
        else if (isPowered) btn.classList.add('is-powered');
        btn.disabled = fixed;
        btn.setAttribute(
          'aria-label',
          `${tag ?? `Relay ${i + 1}`}, connected ${maskLabel(mask)}${fixed ? ', fixed node' : ', click to rotate'}`,
        );
        btn.append(buildPipeArms(ctx.doc, mask));
        if (tag) {
          btn.append(createEl(ctx.doc, 'span', 'cm-pipe-tag', tag));
        }
        if (!fixed) {
          btn.addEventListener('click', () => {
            grid[i] = rotateMaskCW(grid[i]);
            render();
          });
        }
        tileButtons.push(btn);
      }
      gridEl.replaceChildren(...tileButtons);

      const statusRows: HTMLElement[] = [];
      for (const reqIdx of template.required) {
        const name = template.tags[reqIdx] ?? 'Guest';
        const ok = reached.has(reqIdx);
        const row = createEl(ctx.doc, 'div', `cm-list-item${ok ? ' is-ok' : ''}`);
        row.append(createEl(ctx.doc, 'span', '', name), createEl(ctx.doc, 'strong', '', ok ? 'Connected' : 'Waiting'));
        statusRows.push(row);
      }
      const joRow = createEl(ctx.doc, 'div', `cm-list-item${joHit ? ' is-warn' : ' is-ok'}`);
      joRow.append(
        createEl(ctx.doc, 'span', '', `${template.tags[template.excluded]} (Secret guest of honor)`),
        createEl(ctx.doc, 'strong', '', joHit ? 'Included by mistake' : 'Excluded'),
      );
      statusRows.push(joRow);
      recipientList.replaceChildren(...statusRows);

      sendBtn.disabled = !valid;
      if (joHit) {
        roundHint.hidden = false;
        roundHint.setAttribute('data-tone', 'bad');
        roundHint.textContent = 'Oops: Jo would see the surprise invite. Break the branch to Jo.';
      } else if (valid) {
        roundHint.hidden = false;
        roundHint.setAttribute('data-tone', 'good');
        roundHint.textContent = 'Route looks clean. Click Send invitation to move on.';
      } else {
        roundHint.hidden = true;
        roundHint.setAttribute('data-tone', '');
        roundHint.textContent = '';
      }
    }

    resetBtn.addEventListener('click', () => {
      grid = initialGrid.slice();
      render();
    });

    sendBtn.addEventListener('click', () => {
      const reached = evaluateReplyGrid(grid, template);
      if (!template.required.every((idx) => reached.has(idx)) || reached.has(template.excluded)) return;
      round += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, round, totalRounds);
      if (round >= totalRounds) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalRounds,
          maxScore: totalRounds,
          summary: `Routed all ${totalRounds} invites cleanly without spoiling the surprise for Jo.`,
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

type StampAction = 'Approve' | 'Hold' | 'Return';

interface FormCase {
  readonly code: string;
  readonly signed: boolean;
  readonly amount: number;
  readonly ageDays: number;
  readonly expected: StampAction;
  readonly reason: string;
}

export const STAMP_DEADLINE_MINIGAME: MinigameDefinition = {
  id: 'stamp_deadline',
  title: 'Stamp Deadline',
  instruction: 'Check each form against the filing rule and stamp Approve, Hold, or Return.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const totalBatches = Math.max(1, ctx.offer.maxSteps);
    const thresholdDollars = ctx.rng.pick([150, 200, 250]);
    const maxAgeDays = ctx.rng.pick([10, 14, 21]);
    let batch = 0;
    let formIdx = 0;
    let mistakes = 0;
    let totalForms = 0;
    let currentForms: FormCase[] = [];

    const container = createEl(ctx.doc, 'div', 'cm-split-layout');
    const formCard = createEl(ctx.doc, 'div', 'cm-card');
    const formHeading = createEl(ctx.doc, 'h3');
    const detailsList = createEl(ctx.doc, 'div', 'cm-row-list');
    const stampRow = createEl(ctx.doc, 'div', 'cm-choice-row');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    formCard.append(formHeading, detailsList, stampRow, feedback);

    const ruleCard = createEl(ctx.doc, 'div', 'cm-card');
    ruleCard.append(
      createEl(ctx.doc, 'h3', '', 'Desk Rules'),
      createEl(ctx.doc, 'p', '', `1. Return if unsigned OR older than ${maxAgeDays} days.`),
      createEl(ctx.doc, 'p', '', `2. Hold if signed & fresh, but amount is over $${thresholdDollars}.`),
      createEl(ctx.doc, 'p', '', '3. Approve everything else.'),
    );

    container.append(formCard, ruleCard);
    ctx.stage.replaceChildren(container);

    function makeBatch(): FormCase[] {
      const cases: FormCase[] = [];
      for (let i = 0; i < 3; i++) {
        const signed = ctx.rng.chance(0.76);
        const ageDays = ctx.rng.chance(0.24) ? maxAgeDays + ctx.rng.int(2, 9) : ctx.rng.int(1, maxAgeDays);
        const amount = ctx.rng.chance(0.4)
          ? thresholdDollars + ctx.rng.int(15, 160)
          : ctx.rng.int(20, thresholdDollars);
        let expected: StampAction;
        let reason: string;
        if (!signed || ageDays > maxAgeDays) {
          expected = 'Return';
          reason = !signed ? 'Unsigned forms always go back.' : `Over ${maxAgeDays} days old.`;
        } else if (amount > thresholdDollars) {
          expected = 'Hold';
          reason = `Over $${thresholdDollars} needs supervisor sign-off.`;
        } else {
          expected = 'Approve';
          reason = 'Signed, recent, and within limit.';
        }
        cases.push({
          code: `FRM-${ctx.rng.int(104, 989)}`,
          signed,
          amount,
          ageDays,
          expected,
          reason,
        });
      }
      return cases;
    }

    function renderForm(): void {
      const f = currentForms[formIdx];
      formHeading.textContent = `Batch ${batch + 1} of ${totalBatches} \u00b7 Form ${f.code} (${formIdx + 1}/${currentForms.length})`;
      detailsList.replaceChildren(
        makeFact(ctx.doc, 'Signature', f.signed ? 'Present' : 'Missing'),
        makeFact(ctx.doc, 'Expense', `$${f.amount}`),
        makeFact(ctx.doc, 'Filed', `${f.ageDays} days ago`),
      );
      const actions: StampAction[] = ['Approve', 'Hold', 'Return'];
      stampRow.replaceChildren(
        ...actions.map((action) => {
          const btn = createEl(ctx.doc, 'button', 'cm-pill-btn', action);
          btn.type = 'button';
          btn.setAttribute('data-stamp', action);
          btn.addEventListener('click', () => handleStamp(action));
          return btn;
        }),
      );
    }

    function handleStamp(action: StampAction): void {
      const f = currentForms[formIdx];
      totalForms += 1;
      if (action === f.expected) {
        feedback.setAttribute('data-tone', 'good');
        feedback.textContent = `Stamped ${action}: ${f.reason}`;
      } else {
        mistakes += 1;
        feedback.setAttribute('data-tone', 'bad');
        feedback.textContent = `Wanted ${f.expected}: ${f.reason}`;
      }
      formIdx += 1;
      if (formIdx >= currentForms.length) {
        batch += 1;
        const earned = stepBonusCents(ctx.offer.maxBonusCents, batch, totalBatches);
        ctx.onProgress({
          step: batch,
          maxSteps: totalBatches,
          securedBonusCents: earned,
          label: `Batch ${batch} of ${totalBatches}`,
        });
        if (batch >= totalBatches) {
          const correct = Math.max(0, totalForms - mistakes);
          const ratio = totalForms > 0 ? correct / totalForms : 1;
          const finalBonus = Math.round(ctx.offer.maxBonusCents * ratio);
          ctx.onComplete({
            bonusCents: finalBonus,
            score: correct,
            maxScore: Math.max(1, totalForms),
            summary: `Sorted ${correct} of ${totalForms} forms accurately.`,
          });
          return;
        }
        currentForms = makeBatch();
        formIdx = 0;
      }
      renderForm();
    }

    currentForms = makeBatch();
    feedback.textContent = 'Check signature, amount, and filing age before stamping.';
    ctx.onProgress({
      step: 0,
      maxSteps: totalBatches,
      securedBonusCents: 0,
      label: `Batch 1 of ${totalBatches}`,
    });
    renderForm();

    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

interface MeetingSpec {
  readonly id: string;
  readonly name: string;
  readonly reqLabel: string;
  readonly allowedRooms: readonly number[];
}

export const WINDOW_ROOM_MINIGAME: MinigameDefinition = {
  id: 'window_room',
  title: 'The Only Room with a Window',
  instruction: 'Place all three meetings into non-conflicting rooms that satisfy their needs.',
  timeLimitSec: 95,
  mount(ctx: MinigameContext): MinigameInstance {
    const rooms = [
      { id: 0, name: 'Window Room', perks: 'Sunlight + Projector' },
      { id: 1, name: 'Corner Room', perks: 'Quiet + Whiteboard' },
      { id: 2, name: 'Huddle Pod', perks: 'Quick chat (No screen)' },
    ];
    const totalBoards = Math.max(1, ctx.offer.maxSteps);
    let board = 0;
    let selectedMeetingIdx = 0;
    let placed: Array<number | null> = [null, null, null];
    let meetings: MeetingSpec[] = [];

    const layout = createEl(ctx.doc, 'div', 'cm-split-layout');
    const roomsCard = createEl(ctx.doc, 'div', 'cm-card');
    const roomHeading = createEl(ctx.doc, 'h3');
    const slotsGrid = createEl(ctx.doc, 'div', 'cm-row-list');
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    roomsCard.append(roomHeading, slotsGrid, feedback);

    const queueCard = createEl(ctx.doc, 'div', 'cm-card');
    queueCard.append(createEl(ctx.doc, 'h3', '', 'Meetings to Place'));
    const meetingList = createEl(ctx.doc, 'div', 'cm-row-list');
    const confirmBtn = createEl(ctx.doc, 'button', 'hud-button', 'Confirm rooms');
    confirmBtn.type = 'button';
    setActionIntent(confirmBtn, 'affirmative');
    queueCard.append(meetingList, confirmBtn);

    layout.append(roomsCard, queueCard);
    ctx.stage.replaceChildren(layout);

    function startBoard(): void {
      const specs: MeetingSpec[] = ctx.rng.shuffle([
        { id: 'deck', name: 'Slide Pitch', reqLabel: 'Needs Projector', allowedRooms: [0] },
        { id: 'review', name: 'Quiet 1-on-1', reqLabel: 'Needs Quiet room', allowedRooms: [1] },
        { id: 'sync', name: 'Standup Sync', reqLabel: 'Fits any free room', allowedRooms: [0, 1, 2] },
      ]);
      // On board 2+, mix a shared two-room preference to force real ordering.
      if (board > 0) {
        specs[1] = { id: 'board', name: 'Sprint Sketch', reqLabel: 'Needs Screen or Board', allowedRooms: [0, 1] };
        specs[2] = { id: 'call', name: 'Vendor Call', reqLabel: 'Fits Huddle or Corner', allowedRooms: [1, 2] };
      }
      meetings = specs;
      placed = [null, null, null];
      selectedMeetingIdx = 0;
      ctx.onProgress({
        step: board,
        maxSteps: totalBoards,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, board, totalBoards),
        label: `Calendar ${board + 1} of ${totalBoards}`,
      });
      render();
    }

    function checkValid(): { ok: boolean; msg: string } {
      const counts = new Map<number, number>();
      for (let i = 0; i < meetings.length; i++) {
        const room = placed[i];
        if (room === null) {
          return { ok: false, msg: 'Assign a room for every meeting.' };
        }
        if (!meetings[i].allowedRooms.includes(room)) {
          return { ok: false, msg: `${meetings[i].name} does not fit ${rooms[room].name}.` };
        }
        counts.set(room, (counts.get(room) ?? 0) + 1);
      }
      for (const [room, c] of counts) {
        if (c > 1) return { ok: false, msg: `${rooms[room].name} is double-booked.` };
      }
      return { ok: true, msg: 'Every room matches without conflicts.' };
    }

    function render(): void {
      roomHeading.textContent = `Calendar ${board + 1} of ${totalBoards}`;
      const status = checkValid();

      meetingList.replaceChildren(
        ...meetings.map((m, idx) => {
          const assigned = placed[idx];
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${m.name} (${m.reqLabel})${assigned !== null ? ` -> ${rooms[assigned].name}` : ''}`,
          );
          btn.type = 'button';
          btn.setAttribute('aria-pressed', String(selectedMeetingIdx === idx));
          btn.setAttribute('data-meeting', m.id);
          if (assigned !== null) {
            btn.classList.add(m.allowedRooms.includes(assigned) ? 'is-done' : 'is-wrong');
          }
          btn.addEventListener('click', () => {
            selectedMeetingIdx = idx;
            render();
          });
          return btn;
        }),
      );

      slotsGrid.replaceChildren(
        ...rooms.map((r) => {
          const occupants = meetings.filter((_, idx) => placed[idx] === r.id).map((m) => m.name);
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${r.name} (${r.perks}) | Booked: ${occupants.length > 0 ? occupants.join(', ') : 'Empty'}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-room', String(r.id));
          if (occupants.length === 1) btn.classList.add('is-done');
          if (occupants.length > 1) btn.classList.add('is-wrong');
          btn.addEventListener('click', () => {
            placed[selectedMeetingIdx] = r.id;
            const nextUnplaced = placed.findIndex((p) => p === null);
            if (nextUnplaced >= 0) selectedMeetingIdx = nextUnplaced;
            render();
          });
          return btn;
        }),
      );

      feedback.setAttribute('data-tone', status.ok ? 'good' : '');
      feedback.textContent = status.msg;
      confirmBtn.disabled = !status.ok;
    }

    confirmBtn.addEventListener('click', () => {
      if (!checkValid().ok) return;
      board += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, board, totalBoards);
      if (board >= totalBoards) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalBoards,
          maxScore: totalBoards,
          summary: `Resolved all ${totalBoards} room calendars without double-booking anyone.`,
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

interface FormClause {
  readonly id: string;
  readonly text: string;
  readonly lines: number;
  readonly required: boolean;
}

export const ONE_PAGE_FORM_MINIGAME: MinigameDefinition = {
  id: 'one_page_form',
  title: 'One-Page Form',
  instruction: 'Cut unnecessary filler so the form fits on 1 page (10 lines max) while keeping required clauses.',
  timeLimitSec: 90,
  mount(ctx: MinigameContext): MinigameInstance {
    const maxLines = 10;
    const totalForms = Math.max(1, ctx.offer.maxSteps);
    let formIdx = 0;
    let clauses: FormClause[] = [];
    let kept = new Set<string>();

    const wrap = createEl(ctx.doc, 'div', 'cm-split-layout');
    const docCard = createEl(ctx.doc, 'div', 'cm-card');
    const docTitle = createEl(ctx.doc, 'h3');
    const clauseList = createEl(ctx.doc, 'div', 'cm-row-list');
    docCard.append(docTitle, clauseList);

    const metaCard = createEl(ctx.doc, 'div', 'cm-card');
    const lengthReadout = createEl(ctx.doc, 'h3');
    const meterWrap = createEl(ctx.doc, 'div', 'cm-meter-bar');
    const meterFill = createEl(ctx.doc, 'div', 'cm-meter-fill');
    meterWrap.append(meterFill);
    const feedback = createEl(ctx.doc, 'p', 'cm-feedback-banner');
    const publishBtn = createEl(ctx.doc, 'button', 'hud-button', 'Publish 1-page form');
    publishBtn.type = 'button';
    setActionIntent(publishBtn, 'affirmative');
    metaCard.append(lengthReadout, meterWrap, feedback, publishBtn);

    wrap.append(docCard, metaCard);
    ctx.stage.replaceChildren(wrap);

    function startForm(): void {
      const pool: FormClause[] = ctx.rng.shuffle([
        { id: 'applicant', text: '[Required] Applicant legal name & shift ID', lines: 3, required: true },
        { id: 'signature', text: '[Required] Dated supervisor approval line', lines: 3, required: true },
        { id: 'payout', text: '[Required] Reimbursement ceiling & code', lines: 2, required: true },
        { id: 'fax', text: 'Filler: Three extra blank fax-routing boxes', lines: 4, required: false },
        { id: 'font', text: 'Filler: 1998 typewriter margin disclaimer', lines: 3, required: false },
        { id: 'dup', text: 'Filler: Duplicate signature box at bottom', lines: 3, required: false },
      ]);
      clauses = pool;
      kept = new Set(clauses.map((c) => c.id));
      ctx.onProgress({
        step: formIdx,
        maxSteps: totalForms,
        securedBonusCents: stepBonusCents(ctx.offer.maxBonusCents, formIdx, totalForms),
        label: `Form ${formIdx + 1} of ${totalForms}`,
      });
      render();
    }

    function evaluate(): { ok: boolean; lines: number; msg: string } {
      let lines = 0;
      let missingReq = 0;
      for (const c of clauses) {
        if (kept.has(c.id)) lines += c.lines;
        else if (c.required) missingReq += 1;
      }
      if (missingReq > 0) {
        return { ok: false, lines, msg: `Restore ${missingReq} required clause(s) cut by mistake.` };
      }
      if (lines > maxLines) {
        return { ok: false, lines, msg: `Still ${lines - maxLines} lines over the 1-page limit.` };
      }
      return { ok: true, lines, msg: 'Fits on one page with every required clause intact.' };
    }

    function render(): void {
      docTitle.textContent = `Policy Draft ${formIdx + 1} of ${totalForms}`;
      const evalState = evaluate();
      lengthReadout.textContent = `Page length: ${evalState.lines} / ${maxLines} lines`;
      meterFill.style.width = `${Math.min(100, Math.round((evalState.lines / 18) * 100))}%`;
      meterFill.style.background = evalState.lines <= maxLines ? '#62d28a' : '#e07b67';

      clauseList.replaceChildren(
        ...clauses.map((c) => {
          const isKept = kept.has(c.id);
          const btn = createEl(
            ctx.doc,
            'button',
            'cm-tile-btn',
            `${isKept ? 'Keep' : 'Cut'} (${c.lines} lines): ${c.text}`,
          );
          btn.type = 'button';
          btn.setAttribute('data-clause', c.id);
          btn.setAttribute('aria-pressed', String(isKept));
          if (isKept && c.required) btn.classList.add('is-done');
          if (!isKept && c.required) btn.classList.add('is-wrong');
          btn.addEventListener('click', () => {
            if (kept.has(c.id)) kept.delete(c.id);
            else kept.add(c.id);
            render();
          });
          return btn;
        }),
      );

      feedback.setAttribute('data-tone', evalState.ok ? 'good' : 'bad');
      feedback.textContent = evalState.msg;
      publishBtn.disabled = !evalState.ok;
    }

    publishBtn.addEventListener('click', () => {
      if (!evaluate().ok) return;
      formIdx += 1;
      const earned = stepBonusCents(ctx.offer.maxBonusCents, formIdx, totalForms);
      if (formIdx >= totalForms) {
        ctx.onComplete({
          bonusCents: earned,
          score: totalForms,
          maxScore: totalForms,
          summary: `Trimmed ${totalForms} bloated office forms down to a clean single page.`,
        });
        return;
      }
      startForm();
    });

    startForm();
    return {
      destroy() {
        ctx.stage.replaceChildren();
      },
    };
  },
};

function makeFact(doc: Document, label: string, value: string): HTMLElement {
  const row = createEl(doc, 'div', 'cm-list-item');
  row.append(createEl(doc, 'span', '', label), createEl(doc, 'strong', '', value));
  return row;
}

export const OFFICE_MINIGAMES: readonly MinigameDefinition[] = [
  REPLY_ALL_MINIGAME,
  STAMP_DEADLINE_MINIGAME,
  WINDOW_ROOM_MINIGAME,
  ONE_PAGE_FORM_MINIGAME,
];

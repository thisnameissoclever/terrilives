import type { CardGameSessionView, CardGameSetupView } from '../card-games/codec.js';
import { setActionIntent } from './action-intent.js';
import {
  buildSessionModel,
  buildSetupModel,
  type CardGamePanelMode,
  type CardGamePanelViewModel,
} from './card-game-scene.js';
import { clearanceAboveDock, sheetRoomBelowHud } from './dock-clearance.js';

export interface CardGamePanelSource {
  clockTick(): number;
  dayTicks(): number;
  simName?(entityIndex: number): string;
  cardGameSetup(hostEntity: number, tableEntity: number): CardGameSetupView | null;
  activeCardGames(): CardGameSessionView[];
  entityCardGame(entityIndex: number): CardGameSessionView | null;
  startCardGame(hostEntity: number, tableEntity: number, guests: readonly number[], durationTicks: number): boolean;
  endCardGame(sessionId: bigint): boolean;
  takeCardGameFeedback(): string | null;
  relationshipsOf?(entityIndex: number): Float32Array;
}

export interface CardGamePanelCallbacks {
  readonly onInspectRelationships: (entityIndex: number) => void;
  readonly onFeedback?: (message: string) => void;
  readonly onOpen?: () => void;
  readonly onClose?: () => void;
}

/** Route a caught-cheating witness inspection without issuing an ignored `select` for visitors. */
export function inspectWitnessRelationships(
  entityIndex: number,
  actions: {
    readonly isVisitor: (entity: number) => boolean;
    readonly select: (entity: number) => boolean;
    readonly openActiveGathering: () => boolean;
    readonly showPeople: () => void;
  },
): void {
  if (actions.isVisitor(entityIndex)) {
    if (!actions.openActiveGathering()) {
      actions.showPeople();
    }
    return;
  }
  if (actions.select(entityIndex)) {
    actions.showPeople();
  }
}

type TargetState =
  | { readonly kind: 'closed' }
  | { readonly kind: 'setup'; readonly hostEntity: number; readonly tableEntity: number }
  | { readonly kind: 'starting'; readonly hostEntity: number; readonly tableEntity: number; readonly queuedAtTick: number }
  | { readonly kind: 'session'; readonly sessionId: bigint }
  | { readonly kind: 'table'; readonly tableEntity: number }
  | { readonly kind: 'entity'; readonly entityIndex: number };

function sessionSignature(model: CardGamePanelViewModel): string {
  return JSON.stringify(model, (_, value) => (typeof value === 'bigint' ? value.toString() : value));
}

function structureSignature(model: CardGamePanelViewModel): string {
  return model.kind === 'setup' ? sessionSignature({ ...model, seatSummary: '' }) : '';
}

function missedFeelingsMap(
  source: CardGamePanelSource,
  session: CardGameSessionView,
): Map<number, number> {
  const result = new Map<number, number>();
  const cheat = session.resolvedCheat;
  if (!cheat || !source.relationshipsOf) return result;
  for (const missed of cheat.missed) {
    const participant = session.participants.find((p) => p.simId === missed.simId);
    if (!participant) continue;
    const pairs = source.relationshipsOf(participant.entity);
    for (let i = 0; i + 1 < pairs.length; i += 2) {
      if (pairs[i] === cheat.cheaterSimId) {
        result.set(missed.simId, pairs[i + 1]);
        break;
      }
    }
  }
  return result;
}

export class CardGamePanel {
  private target: TargetState = { kind: 'closed' };
  private selectedGuests = new Set<number>();
  private guestsInitialized = false;
  private selectedDuration = 0;
  private lastSignature = '';
  private lastStructureSignature = '';
  private setupSummaryEl: HTMLElement | null = null;
  private mode: CardGamePanelMode = 'closed';

  constructor(
    private readonly doc: Document,
    private readonly root: HTMLElement,
    private readonly source: CardGamePanelSource,
    private readonly callbacks: CardGamePanelCallbacks,
  ) {
    this.root.hidden = true;
    const dock = doc.getElementById('sim-dock');
    const win = doc.defaultView;
    if (dock && win) {
      const refit = () => {
        if (!this.root.hidden) this.fitAboveDock();
      };
      win.addEventListener('resize', refit);
      if (typeof ResizeObserver === 'function') {
        new ResizeObserver(refit).observe(dock);
      }
    }
  }

  isOpen(): boolean {
    return this.target.kind !== 'closed';
  }

  currentMode(): CardGamePanelMode {
    return this.mode;
  }

  openSetup(hostEntity: number, tableEntity: number): void {
    const active = this.sessionForTable(tableEntity);
    if (active) {
      this.openSession(active.sessionId);
      return;
    }
    this.target = { kind: 'setup', hostEntity, tableEntity };
    this.selectedGuests.clear();
    this.guestsInitialized = false;
    this.selectedDuration = 0;
    this.lastSignature = '';
    this.lastStructureSignature = '';
    this.setupSummaryEl = null;
    this.renderNow(true);
  }

  openSession(sessionId: bigint): void {
    this.target = { kind: 'session', sessionId };
    this.lastSignature = '';
    this.lastStructureSignature = '';
    this.setupSummaryEl = null;
    this.renderNow(true);
  }

  openForTable(tableEntity: number): boolean {
    const active = this.sessionForTable(tableEntity);
    if (!active) return false;
    this.openSession(active.sessionId);
    return true;
  }

  openForEntity(entityIndex: number): boolean {
    const active = this.source.entityCardGame(entityIndex);
    if (!active) return false;
    this.openSession(active.sessionId);
    return true;
  }

  close(): void {
    if (this.target.kind === 'closed') return;
    this.target = { kind: 'closed' };
    this.mode = 'closed';
    this.lastSignature = '';
    this.lastStructureSignature = '';
    this.setupSummaryEl = null;
    this.root.hidden = true;
    this.root.replaceChildren();
    this.callbacks.onClose?.();
  }

  resetAfterLoad(): void {
    this.close();
  }

  update(): boolean {
    const feedback = this.source.takeCardGameFeedback();
    if (feedback) {
      this.callbacks.onFeedback?.(feedback);
      if (this.target.kind === 'starting' && this.sessionForTable(this.target.tableEntity) === null) {
        this.target = {
          kind: 'setup',
          hostEntity: this.target.hostEntity,
          tableEntity: this.target.tableEntity,
        };
        this.lastSignature = '';
        return this.renderNow(false);
      }
    }
    if (this.target.kind === 'closed') return false;
    return this.renderNow(false);
  }

  private sessionForTable(tableEntity: number): CardGameSessionView | null {
    return this.source.activeCardGames().find((s) => s.table === tableEntity) ?? null;
  }

  private fitAboveDock(): void {
    const dock = this.doc.getElementById('sim-dock');
    const win = this.doc.defaultView;
    if (!dock || !win) return;
    const alert = this.doc.getElementById('dock-alert');
    const bottom = clearanceAboveDock(win, dock, alert);
    if (bottom > 0) {
      this.root.style.setProperty('--card-game-bottom', `${bottom}px`);
      if (win.innerWidth <= 600) {
        const hud = this.doc.getElementById('hud');
        const roomBelowHud = sheetRoomBelowHud(dock, alert, hud);
        const maxFromTop = Math.floor(win.innerHeight - 16 - bottom);
        const cap = roomBelowHud > 0 ? Math.min(roomBelowHud, maxFromTop) : maxFromTop;
        this.root.style.maxHeight = `${Math.max(160, cap)}px`;
      } else {
        const rootTop = this.root.getBoundingClientRect().top || 48;
        this.root.style.maxHeight = `${Math.max(180, Math.floor(win.innerHeight - rootTop - bottom))}px`;
      }
    } else {
      this.root.style.removeProperty('--card-game-bottom');
      this.root.style.maxHeight = '';
    }
  }

  private renderNow(focusCloseOrPrimary: boolean): boolean {
    const dayTicks = Math.max(1, this.source.dayTicks());
    const nowTick = this.source.clockTick();
    let model: CardGamePanelViewModel | null = null;

    if (this.target.kind === 'setup') {
      const existing = this.sessionForTable(this.target.tableEntity);
      if (existing) {
        this.target = { kind: 'session', sessionId: existing.sessionId };
        model = buildSessionModel(existing, dayTicks, missedFeelingsMap(this.source, existing));
      } else {
        const setup = this.source.cardGameSetup(this.target.hostEntity, this.target.tableEntity);
        if (!setup) {
          this.close();
          return false;
        }
        if (this.selectedDuration === 0 || !setup.validDurations.includes(this.selectedDuration)) {
          this.selectedDuration = setup.validDurations[0] ?? Math.max(1, Math.floor(dayTicks / 24));
        }
        const cap = Math.max(0, Math.min(3, setup.freeChairs - 1));
        if (setup.hostReason !== null) {
          this.selectedGuests.clear();
          this.guestsInitialized = false;
        } else if (!this.guestsInitialized) {
          this.guestsInitialized = true;
          for (const option of setup.companions) {
            if (option.available && this.selectedGuests.size < cap) {
              this.selectedGuests.add(option.entity);
            }
          }
        } else {
          for (const guest of [...this.selectedGuests]) {
            const stillOk = setup.companions.some((c) => c.entity === guest && c.available);
            if (!stillOk) this.selectedGuests.delete(guest);
          }
          while (this.selectedGuests.size > cap) {
            const last = [...this.selectedGuests].pop();
            if (last === undefined) break;
            this.selectedGuests.delete(last);
          }
        }
        const hostName = this.source.simName?.(setup.host) || null;
        model = buildSetupModel(setup, this.selectedGuests, this.selectedDuration, nowTick, dayTicks, hostName);
      }
    } else if (this.target.kind === 'starting') {
      const active = this.sessionForTable(this.target.tableEntity);
      if (active) {
        this.target = { kind: 'session', sessionId: active.sessionId };
        model = buildSessionModel(active, dayTicks, missedFeelingsMap(this.source, active));
      } else if (nowTick > this.target.queuedAtTick + 1) {
        this.close();
        return false;
      } else {
        const sig = `starting:${this.target.tableEntity}:${this.target.queuedAtTick}`;
        if (sig === this.lastSignature) return false;
        this.lastSignature = sig;
        this.lastStructureSignature = '';
        this.setupSummaryEl = null;
        this.mode = 'starting';
        this.root.dataset.mode = 'starting';
        const wasHidden = this.root.hidden;
        this.root.hidden = false;
        if (wasHidden) this.callbacks.onOpen?.();
        this.drawStarting();
        this.fitAboveDock();
        if (focusCloseOrPrimary) {
          const target = this.root.querySelector<HTMLElement>('[data-card-focus]') ?? this.root.querySelector<HTMLElement>('button');
          target?.focus();
        }
        return true;
      }
    } else {
      let session: CardGameSessionView | null = null;
      if (this.target.kind === 'session') {
        const wanted = this.target.sessionId;
        session = this.source.activeCardGames().find((s) => s.sessionId === wanted) ?? null;
      } else if (this.target.kind === 'table') {
        session = this.sessionForTable(this.target.tableEntity);
      } else if (this.target.kind === 'entity') {
        session = this.source.entityCardGame(this.target.entityIndex);
      }
      if (!session) {
        this.close();
        return false;
      }
      this.target = { kind: 'session', sessionId: session.sessionId };
      model = buildSessionModel(session, dayTicks, missedFeelingsMap(this.source, session));
    }

    const sig = sessionSignature(model);
    if (sig === this.lastSignature) return false;
    const structSig = structureSignature(model);
    if (
      model.kind === 'setup' &&
      this.mode === 'setup' &&
      structSig !== '' &&
      structSig === this.lastStructureSignature &&
      this.setupSummaryEl !== null
    ) {
      this.setupSummaryEl.textContent = model.seatSummary;
      this.setupSummaryEl.hidden = model.seatSummary === '';
      this.lastSignature = sig;
      this.fitAboveDock();
      return true;
    }
    this.lastSignature = sig;
    this.lastStructureSignature = structSig;
    this.setupSummaryEl = null;
    this.mode = model.kind;
    this.root.dataset.mode = model.kind;
    const wasHidden = this.root.hidden;
    this.root.hidden = false;
    if (wasHidden) this.callbacks.onOpen?.();
    this.drawModel(model);
    this.fitAboveDock();
    if (focusCloseOrPrimary) {
      const target = this.root.querySelector<HTMLElement>('[data-card-focus]') ?? this.root.querySelector<HTMLElement>('button');
      target?.focus();
    }
    return true;
  }

  private buildHeader(titleText: string): HTMLElement {
    const doc = this.doc;
    const header = doc.createElement('div');
    header.className = 'card-game-header';
    const title = doc.createElement('h2');
    title.id = 'card-game-panel-title';
    title.textContent = titleText;

    const close = doc.createElement('button');
    close.type = 'button';
    close.className = 'hud-button card-game-close';
    close.textContent = 'Close';
    setActionIntent(close, 'negative');
    close.setAttribute('data-card-focus', 'true');
    close.addEventListener('click', () => this.close());
    header.append(title, close);
    return header;
  }

  private drawStarting(): void {
    const body = this.doc.createElement('div');
    body.className = 'card-game-body';
    const note = this.doc.createElement('p');
    note.className = 'card-game-note';
    note.textContent = 'Starting card game...';
    body.append(note);
    this.root.replaceChildren(this.buildHeader('Play cards'), body);
  }

  private drawModel(model: CardGamePanelViewModel): void {
    const doc = this.doc;
    const titleText =
      model.kind === 'setup' ? 'Play cards'
        : model.kind === 'caught' ? 'Caught cheating'
          : 'Card game';
    const header = this.buildHeader(titleText);

    const body = doc.createElement('div');
    body.className = 'card-game-body';

    if (model.kind === 'setup') {
      this.drawSetup(body, model);
    } else if (model.kind === 'live') {
      this.drawLive(body, model);
    } else {
      this.drawCaught(body, model);
    }

    this.root.replaceChildren(header, body);
  }

  private drawSetup(body: HTMLElement, model: Extract<CardGamePanelViewModel, { kind: 'setup' }>): void {
    const doc = this.doc;
    if (model.hostReason) {
      const warning = doc.createElement('p');
      warning.className = 'card-game-note card-game-warning';
      warning.textContent = model.hostReason;
      body.append(warning);
    }

    const durationLabel = doc.createElement('p');
    durationLabel.className = 'card-game-section-label';
    durationLabel.textContent = 'Play length';

    const durationGroup = doc.createElement('div');
    durationGroup.className = 'card-game-durations';
    durationGroup.setAttribute('role', 'group');
    durationGroup.setAttribute('aria-label', 'Play length');
    for (const dur of model.durations) {
      const pill = doc.createElement('button');
      pill.type = 'button';
      pill.className = 'hud-button card-game-pill';
      pill.textContent = dur.label;
      pill.setAttribute('aria-pressed', String(dur.selected));
      pill.addEventListener('click', () => {
        this.selectedDuration = dur.ticks;
        this.lastSignature = '';
        this.renderNow(false);
      });
      durationGroup.append(pill);
    }

    const guestLabel = doc.createElement('p');
    guestLabel.className = 'card-game-section-label';
    guestLabel.textContent = 'Who is playing';

    const list = doc.createElement('div');
    list.className = 'card-game-companions';
    if (model.companions.length === 0) {
      const empty = doc.createElement('p');
      empty.className = 'card-game-note';
      empty.textContent = 'No housemates live here yet.';
      list.append(empty);
    } else {
      for (const companion of model.companions) {
        const row = doc.createElement('label');
        row.className = 'card-game-companion';
        if (companion.disabled && !companion.checked) row.classList.add('is-unavailable');

        const checkbox = doc.createElement('input');
        checkbox.type = 'checkbox';
        checkbox.checked = companion.checked;
        checkbox.disabled = companion.disabled;
        checkbox.addEventListener('change', () => {
          if (checkbox.checked) this.selectedGuests.add(companion.entity);
          else this.selectedGuests.delete(companion.entity);
          this.lastSignature = '';
          this.renderNow(false);
        });

        const copy = doc.createElement('span');
        copy.className = 'card-game-companion-copy';
        const name = doc.createElement('strong');
        name.textContent = companion.name;
        const note = doc.createElement('span');
        note.className = 'card-game-note';
        note.textContent = companion.note;
        copy.append(name, note);

        row.append(checkbox, copy);
        list.append(row);
      }
    }

    const summary = doc.createElement('p');
    summary.className = 'card-game-summary';
    summary.textContent = model.seatSummary;
    summary.hidden = model.seatSummary === '';
    this.setupSummaryEl = summary;

    const actions = doc.createElement('div');
    actions.className = 'card-game-actions';
    const invite = doc.createElement('button');
    invite.type = 'button';
    invite.className = 'hud-button card-game-primary';
    invite.textContent = model.inviteLabel;
    invite.disabled = !model.canStart;
    setActionIntent(invite, 'affirmative');
    invite.addEventListener('click', () => {
      const guests = model.companions.filter((c) => c.checked).map((c) => c.entity);
      const started = this.source.startCardGame(model.host, model.table, guests, this.selectedDuration);
      if (started) {
        this.target = {
          kind: 'starting',
          hostEntity: model.host,
          tableEntity: model.table,
          queuedAtTick: this.source.clockTick(),
        };
        this.lastSignature = '';
        this.renderNow(false);
      }
    });
    actions.append(invite);

    body.append(durationLabel, durationGroup, guestLabel, list, summary, actions);
  }

  private drawLive(body: HTMLElement, model: Extract<CardGamePanelViewModel, { kind: 'live' }>): void {
    const doc = this.doc;
    const status = doc.createElement('p');
    status.className = 'card-game-subtitle';
    status.textContent = model.statusLine;
    body.append(status);

    if (model.autonomousLabel) {
      const auto = doc.createElement('p');
      auto.className = 'card-game-note';
      auto.textContent = model.autonomousLabel;
      body.append(auto);
    }

    const lastHand = doc.createElement('div');
    lastHand.className = 'card-game-box';
    if (model.lastHandLabel !== '') {
      const lastHandHeading = doc.createElement('p');
      lastHandHeading.className = 'card-game-box-title';
      lastHandHeading.textContent = model.lastHandLabel;
      lastHand.append(lastHandHeading);
    }

    const tallyHeader = doc.createElement('div');
    tallyHeader.className = 'card-game-tally-header';
    const playerCol = doc.createElement('span');
    playerCol.textContent = 'Player';
    const scoreCol = doc.createElement('span');
    scoreCol.textContent = 'Hands won';
    tallyHeader.append(playerCol, scoreCol);
    lastHand.append(tallyHeader);

    const stillGathering = model.tallies.some((t) => !t.seated);
    const tallies = doc.createElement('ul');
    tallies.className = 'card-game-tallies';
    for (const row of model.tallies) {
      const item = doc.createElement('li');
      item.className = 'card-game-tally-row';
      const who = doc.createElement('span');
      who.textContent = row.seated
        ? (stillGathering ? `${row.name} (seated)` : row.name)
        : `${row.name} (walking over)`;
      const count = doc.createElement('strong');
      count.textContent = `${row.handsWon}`;
      count.setAttribute('aria-label', `${row.name}: ${row.handsWon} hands won`);
      item.append(who, count);
      tallies.append(item);
    }
    lastHand.append(tallies);

    const warmth = doc.createElement('p');
    warmth.className = model.warmthSummary === 'Friendships are warming around the table.'
      ? 'card-game-warmth is-active'
      : 'card-game-warmth';
    warmth.textContent = model.warmthSummary;

    const actions = doc.createElement('div');
    actions.className = 'card-game-actions';
    this.appendEndGameButton(actions, model.sessionId);

    body.append(lastHand, warmth, actions);
  }

  private appendEndGameButton(actions: HTMLElement, sessionId: bigint): void {
    const endGame = this.doc.createElement('button');
    endGame.type = 'button';
    endGame.className = 'hud-button card-game-end';
    endGame.textContent = 'End game';
    setActionIntent(endGame, 'destructive');
    endGame.addEventListener('click', () => {
      if (this.source.endCardGame(sessionId)) {
        this.close();
      }
    });
    actions.append(endGame);
  }

  private drawCaught(body: HTMLElement, model: Extract<CardGamePanelViewModel, { kind: 'caught' }>): void {
    const doc = this.doc;
    const sub = doc.createElement('p');
    sub.className = 'card-game-subtitle';
    sub.textContent = model.subtitle;

    const method = doc.createElement('p');
    method.className = 'card-game-cheat-method';
    method.textContent = model.methodLine;

    const cards = doc.createElement('div');
    cards.className = 'card-game-cards';
    for (const witness of model.witnesses) {
      const card = doc.createElement('div');
      card.className = 'card-game-box card-game-witness';
      const name = doc.createElement('strong');
      name.textContent = witness.name;
      const shift = doc.createElement('p');
      shift.className = 'card-game-feeling-shift';
      shift.textContent = `${witness.beforeLabel} → ${witness.afterLabel}`;
      const note = doc.createElement('p');
      note.className = 'card-game-note';
      note.textContent = witness.refusalNote;
      card.append(name, shift, note);
      cards.append(card);
    }

    for (const missed of model.missed) {
      const card = doc.createElement('div');
      card.className = 'card-game-box card-game-missed';
      const name = doc.createElement('strong');
      name.textContent = missed.name;
      const note = doc.createElement('p');
      note.className = 'card-game-note';
      note.textContent = missed.summary;
      card.append(name, note);
      cards.append(card);
    }

    const actions = doc.createElement('div');
    actions.className = 'card-game-actions';
    if (model.inspectWitnessEntity !== null && model.inspectWitnessLabel !== null) {
      const entity = model.inspectWitnessEntity;
      const inspect = doc.createElement('button');
      inspect.type = 'button';
      inspect.className = 'hud-button card-game-secondary';
      inspect.textContent = model.inspectWitnessLabel;
      inspect.addEventListener('click', () => {
        this.close();
        this.callbacks.onInspectRelationships(entity);
      });
      actions.append(inspect);
    }

    this.appendEndGameButton(actions, model.sessionId);

    body.append(sub, method, cards, actions);
  }
}

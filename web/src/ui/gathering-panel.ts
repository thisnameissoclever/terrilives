import type {
  ActiveGatheringView,
  GatheringGuestView,
  GatheringNeighborOptionView,
  GatheringPlannerView,
} from '../gatherings/codec.js';
import { setActionIntent } from './action-intent.js';
import { clearanceAboveDock, sheetRoomBelowHud } from './dock-clearance.js';
import { formatTimeOfDay, WEEKDAY_NAMES } from './game-hud.js';
import { describeRelationship } from './people-panel.js';

export type GatheringPanelMode = 'closed' | 'planner' | 'starting' | 'active';

export interface GatheringPanelSource {
  clockTick(): number;
  dayTicks(): number;
  weekdayIndex?(): number;
  simName?(entityIndex: number): string;
  readonly count?: number;
  ids?(): Uint32Array;
  simIds?(): Uint32Array;
  gatheringPlanner(hostEntity: number, startHour: number): GatheringPlannerView | null;
  activeGathering(): ActiveGatheringView | null;
  scheduleGathering(
    hostEntity: number,
    startHour: number,
    guestSimIds: readonly number[],
    includePlusOnes: readonly number[],
  ): boolean;
  introduceGatheringGuest(actorEntity: number, guestSimId: number, targetSimId: number): boolean;
  callGatheringDinner(actorEntity: number): boolean;
  endGathering(cancel?: boolean): boolean;
  takeGatheringFeedback(): string | null;
}

export interface GatheringPanelCallbacks {
  readonly selectedHost?: () => number | null;
  readonly onFeedback?: (message: string) => void;
  readonly onOpen?: () => void;
  readonly onClose?: () => void;
}

type TargetState =
  | { readonly kind: 'closed' }
  | { readonly kind: 'planner'; readonly hostEntity: number; readonly startHour: number | null }
  | { readonly kind: 'starting'; readonly hostEntity: number; readonly queuedAtTick: number }
  | { readonly kind: 'active'; readonly gatheringId: bigint | null };

function formatDollars(cents: number): string {
  const safe = Math.max(0, Math.round(cents));
  if (safe % 100 === 0) return `$${safe / 100}`;
  return `$${(safe / 100).toFixed(2)}`;
}

function formatHour(hour: number): string {
  const normalized = ((Math.floor(hour) % 24) + 24) % 24;
  return `${normalized.toString().padStart(2, '0')}:00`;
}

function formatTickClock(tick: bigint, dayTicks: number): string {
  const safeDay = Math.max(1, Math.floor(dayTicks));
  const raw = Number(tick % BigInt(safeDay));
  return formatTimeOfDay((raw + safeDay) % safeDay, safeDay);
}

function startHourOptions(currentHour: number): number[] {
  const options = [currentHour];
  for (const candidate of [18, 19, 20, 21]) {
    if (!options.includes(candidate) && options.length < 4) {
      options.push(candidate);
    }
  }
  return options;
}

function plannerDayLabel(
  startHour: number,
  currentHour: number,
  weekdayIndex: number | undefined,
): string {
  const baseDay = startHour < currentHour ? (weekdayIndex === undefined ? 'Tomorrow' : WEEKDAY_NAMES[(weekdayIndex + 1) % 7])
    : (weekdayIndex === undefined ? 'Today' : WEEKDAY_NAMES[weekdayIndex % 7]);
  if (startHour === currentHour) {
    return `${baseDay} · Starting now (4 hours)`;
  }
  return `${baseDay} · ${formatHour(startHour)} to ${formatHour(startHour + 4)}`;
}

function neighborMetaText(option: GatheringNeighborOptionView): string {
  const rel = option.metHousehold
    ? `${describeRelationship(option.feelingWithHost).label} with host`
    : 'Not yet met';
  const career = option.careerTitle || 'Unemployed';
  return `${career} · ${rel}`;
}

function unavailableReason(option: GatheringNeighborOptionView): string | null {
  if (option.distrustRefusal) return 'Refuses after card-game cheating';
  if (option.workConflict) {
    return option.shiftSummary
      ? `Working ${option.shiftSummary}`
      : 'Working during this time';
  }
  return null;
}

function guestStatusText(guest: GatheringGuestView): string {
  switch (guest.status) {
    case 'declined':
      switch (guest.declineReason) {
        case 'work_shift_conflict':
          return 'Declined · Work shift';
        case 'card_cheat_distrust':
          return 'Declined · Distrusts host';
        case 'exhausted':
          return 'Declined · Too tired';
        default:
          return 'Declined';
      }
    case 'invited':
      return 'Invited';
    case 'en_route':
      return 'On the way';
    case 'departed':
      return 'Headed home';
    case 'on_lot':
      if (guest.ateDinner) return 'Eating dinner together';
      return guest.goalLabel || 'Visiting';
  }
}

export class GatheringPanel {
  private target: TargetState = { kind: 'closed' };
  private selectedGuests = new Set<number>();
  private selectedPlusOnes = new Set<number>();
  private guestsInitialized = false;
  private hostEntityFallback: number | null = null;
  private lastSignature = '';
  private mode: GatheringPanelMode = 'closed';

  constructor(
    private readonly doc: Document,
    private readonly root: HTMLElement,
    private readonly source: GatheringPanelSource,
    private readonly callbacks: GatheringPanelCallbacks = {},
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

  currentMode(): GatheringPanelMode {
    return this.mode;
  }

  openPlanner(hostEntity: number, startHour: number | null = null): void {
    const active = this.source.activeGathering();
    if (active) {
      this.hostEntityFallback = hostEntity;
      this.openActive(active.id);
      return;
    }
    this.hostEntityFallback = hostEntity;
    this.target = { kind: 'planner', hostEntity, startHour };
    this.selectedGuests.clear();
    this.selectedPlusOnes.clear();
    this.guestsInitialized = false;
    this.lastSignature = '';
    this.renderNow(true);
  }

  openActive(gatheringId: bigint | null = null): boolean {
    const active = this.source.activeGathering();
    if (!active) return false;
    this.target = { kind: 'active', gatheringId: gatheringId ?? active.id };
    this.lastSignature = '';
    this.renderNow(true);
    return true;
  }

  close(): void {
    if (this.target.kind === 'closed') return;
    this.target = { kind: 'closed' };
    this.mode = 'closed';
    this.lastSignature = '';
    this.root.hidden = true;
    this.root.replaceChildren();
    this.callbacks.onClose?.();
  }

  resetAfterLoad(): void {
    this.hostEntityFallback = null;
    this.close();
  }

  update(): boolean {
    const feedback = this.source.takeGatheringFeedback();
    if (feedback) {
      this.callbacks.onFeedback?.(feedback);
      if (this.target.kind === 'starting' && this.source.activeGathering() === null) {
        this.target = {
          kind: 'planner',
          hostEntity: this.target.hostEntity,
          startHour: null,
        };
        this.lastSignature = '';
        return this.renderNow(false);
      }
    }
    if (this.target.kind === 'closed') return false;
    return this.renderNow(false);
  }

  private resolveActorEntity(active: ActiveGatheringView): number | null {
    if (this.source.ids && this.source.simIds) {
      const ids = Array.from(this.source.ids());
      const simIds = Array.from(this.source.simIds());
      const limit = Math.min(this.source.count ?? ids.length, ids.length, simIds.length);
      for (let i = 0; i < limit; i++) {
        if (simIds[i] === active.hostSimId) return ids[i];
      }
    }
    return this.callbacks.selectedHost?.() ?? this.hostEntityFallback;
  }

  private syncListScrollFade(): void {
    const list = this.root.querySelector<HTMLElement>('.gathering-list');
    if (!list) return;
    const remaining = list.scrollHeight - list.scrollTop - list.clientHeight;
    const more = remaining > 2;
    list.dataset.moreBelow = more ? 'true' : 'false';
    const hint = this.root.querySelector<HTMLElement>('[data-more-hint="true"]');
    if (hint) hint.hidden = !more;
  }

  private fitAboveDock(): void {
    const dock = this.doc.getElementById('sim-dock');
    const win = this.doc.defaultView;
    if (!dock || !win) {
      this.syncListScrollFade();
      return;
    }
    const alert = this.doc.getElementById('dock-alert');
    const bottom = clearanceAboveDock(win, dock, alert);
    if (bottom > 0) {
      this.root.style.setProperty('--gathering-bottom', `${bottom}px`);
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
      this.root.style.removeProperty('--gathering-bottom');
      this.root.style.maxHeight = '';
    }
    this.syncListScrollFade();
  }

  private renderNow(focusClose: boolean): boolean {
    if (this.target.kind === 'closed') return false;

    const active = this.source.activeGathering();
    if (this.target.kind === 'planner') {
      if (active) {
        this.target = { kind: 'active', gatheringId: active.id };
      } else {
        const probeHour = this.target.startHour ?? 18;
        const planner = this.source.gatheringPlanner(this.target.hostEntity, probeHour);
        if (!planner) {
          this.close();
          return false;
        }
        const resolvedHour = this.target.startHour ?? planner.currentHour;
        const livePlanner =
          resolvedHour === planner.startHour
            ? planner
            : (this.source.gatheringPlanner(this.target.hostEntity, resolvedHour) ?? planner);
        this.syncPlannerSelection(livePlanner);
        const sig = JSON.stringify({
          mode: 'planner',
          planner: livePlanner,
          guests: [...this.selectedGuests].sort(),
          plusOnes: [...this.selectedPlusOnes].sort(),
          weekday: this.source.weekdayIndex?.() ?? null,
        });
        if (sig === this.lastSignature) return false;
        this.lastSignature = sig;
        this.showPanel('planner', () => this.drawPlanner(livePlanner), focusClose);
        return true;
      }
    }

    if (this.target.kind === 'starting') {
      if (active) {
        this.target = { kind: 'active', gatheringId: active.id };
      } else if (this.source.clockTick() > this.target.queuedAtTick + 1) {
        this.close();
        return false;
      } else {
        const sig = `starting:${this.target.queuedAtTick}`;
        if (sig === this.lastSignature) return false;
        this.lastSignature = sig;
        this.showPanel('starting', () => this.drawStarting(), focusClose);
        return true;
      }
    }

    if (!active) {
      this.close();
      return false;
    }
    this.target = { kind: 'active', gatheringId: active.id };
    const dayTicks = Math.max(1, this.source.dayTicks());
    const plannedNowDay =
      active.phase === 'planned' ? Math.floor(Math.max(0, this.source.clockTick()) / dayTicks) : null;
    const sig = JSON.stringify(
      { mode: 'active', active, actor: this.resolveActorEntity(active), plannedNowDay },
      (_, v) => (typeof v === 'bigint' ? v.toString() : v),
    );
    if (sig === this.lastSignature) return false;
    this.lastSignature = sig;
    this.showPanel('active', () => this.drawActive(active), focusClose);
    return true;
  }

  private nestedPlusOneSet(planner: GatheringPlannerView): Set<number> {
    const nested = new Set<number>();
    for (const option of planner.neighbors) {
      if (unavailableReason(option) === null && option.plusOneSimId !== null) {
        nested.add(option.plusOneSimId);
      }
    }
    return nested;
  }

  private syncPlannerSelection(planner: GatheringPlannerView): void {
    const validNeighbors = new Map(planner.neighbors.map((n) => [n.simId, n]));
    const nestedPlusOnes = this.nestedPlusOneSet(planner);
    if (!this.guestsInitialized) {
      this.guestsInitialized = true;
      const firstAvailable = planner.neighbors.find(
        (n) => !nestedPlusOnes.has(n.simId) && !n.workConflict && !n.distrustRefusal,
      );
      if (firstAvailable) {
        this.selectedGuests.add(firstAvailable.simId);
      }
      return;
    }
    for (const guestId of [...this.selectedGuests]) {
      const opt = validNeighbors.get(guestId);
      if (!opt || nestedPlusOnes.has(guestId) || opt.workConflict || opt.distrustRefusal) {
        this.selectedGuests.delete(guestId);
        if (opt?.plusOneSimId != null) this.selectedPlusOnes.delete(opt.plusOneSimId);
      }
    }
    for (const plusOneId of [...this.selectedPlusOnes]) {
      const sponsor = planner.neighbors.find((n) => n.plusOneSimId === plusOneId);
      const plusOpt = validNeighbors.get(plusOneId);
      if (
        !sponsor ||
        !this.selectedGuests.has(sponsor.simId) ||
        unavailableReason(sponsor) !== null ||
        (plusOpt !== undefined && unavailableReason(plusOpt) !== null)
      ) {
        this.selectedPlusOnes.delete(plusOneId);
      }
    }
  }

  private focusedPlannerSelector(): string | null {
    const active = (this.doc as { activeElement?: unknown }).activeElement as {
      getAttribute?: (name: string) => string | null;
    } | null | undefined;
    if (!active || typeof this.root.contains !== 'function' || !this.root.contains(active as Node)) {
      return null;
    }
    const hour = active.getAttribute?.('data-hour');
    if (hour && /^-?\d+$/.test(hour)) return `[data-hour="${hour}"]`;
    const guest = active.getAttribute?.('data-guest-sim');
    if (guest && /^-?\d+$/.test(guest)) return `[data-guest-sim="${guest}"]`;
    const plusOne = active.getAttribute?.('data-plus-one-sim');
    if (plusOne && /^-?\d+$/.test(plusOne)) return `[data-plus-one-sim="${plusOne}"]`;
    return null;
  }

  private showPanel(
    nextMode: Exclude<GatheringPanelMode, 'closed'>,
    draw: () => void,
    focusClose: boolean,
  ): void {
    const restoreSelector = !focusClose && nextMode === 'planner'
      ? this.focusedPlannerSelector()
      : null;
    this.mode = nextMode;
    this.root.dataset.mode = nextMode;
    const wasHidden = this.root.hidden;
    this.root.hidden = false;
    if (wasHidden) this.callbacks.onOpen?.();
    draw();
    this.fitAboveDock();
    if (focusClose) {
      const btn =
        this.root.querySelector<HTMLElement>('[data-gathering-focus]') ??
        this.root.querySelector<HTMLElement>('button');
      btn?.focus();
    } else if (restoreSelector !== null) {
      const control = this.root.querySelector<HTMLElement>(restoreSelector);
      if (control && !(control as { disabled?: boolean }).disabled) {
        control.focus();
      }
    }
  }

  private buildHeader(titleText: string): HTMLElement {
    const doc = this.doc;
    const header = doc.createElement('div');
    header.className = 'gathering-header';
    const title = doc.createElement('h2');
    title.id = 'gathering-panel-title';
    title.textContent = titleText;

    const close = doc.createElement('button');
    close.type = 'button';
    close.className = 'hud-button gathering-close';
    close.textContent = 'Close';
    close.setAttribute('data-gathering-focus', 'true');
    setActionIntent(close, 'negative');
    close.addEventListener('click', () => this.close());
    header.append(title, close);
    return header;
  }

  private drawStarting(): void {
    const body = this.doc.createElement('div');
    body.className = 'gathering-body';
    const note = this.doc.createElement('p');
    note.className = 'gathering-meta';
    note.textContent = 'Sending invitations...';
    body.append(note);
    this.root.replaceChildren(this.buildHeader('Invite neighbors'), body);
  }

  private drawPlanner(planner: GatheringPlannerView): void {
    const doc = this.doc;
    const header = this.buildHeader('Invite neighbors');
    const body = doc.createElement('div');
    body.className = 'gathering-body';

    const titleBlock = doc.createElement('div');
    titleBlock.className = 'gathering-title-row';
    const occasion = doc.createElement('p');
    occasion.className = 'gathering-occasion';
    const hostFirst = planner.hostName.split(/\s+/)[0] || planner.hostName;
    occasion.textContent = `Dinner at ${hostFirst}'s`;
    const scheduleLine = doc.createElement('p');
    scheduleLine.className = 'gathering-subtitle';
    scheduleLine.textContent = plannerDayLabel(
      planner.startHour,
      planner.currentHour,
      this.source.weekdayIndex?.(),
    );
    titleBlock.append(occasion, scheduleLine);

    const hours = doc.createElement('div');
    hours.className = 'gathering-hours';
    hours.setAttribute('role', 'group');
    hours.setAttribute('aria-label', 'Start time');
    for (const hour of startHourOptions(planner.currentHour)) {
      const pill = doc.createElement('button');
      pill.type = 'button';
      pill.className = 'hud-button gathering-pill';
      pill.textContent = hour === planner.currentHour ? 'Now' : formatHour(hour);
      pill.setAttribute('data-hour', String(hour));
      pill.setAttribute('aria-pressed', String(planner.startHour === hour));
      pill.addEventListener('click', () => {
        if (this.target.kind === 'planner') {
          this.target = {
            ...this.target,
            startHour: hour === planner.currentHour ? null : hour,
          };
          this.lastSignature = '';
          this.renderNow(false);
        }
      });
      hours.append(pill);
    }

    const neighborById = new Map(planner.neighbors.map((n) => [n.simId, n]));
    const nestedPlusOnes = this.nestedPlusOneSet(planner);
    const topLevelOptions = planner.neighbors.filter((o) => !nestedPlusOnes.has(o.simId));
    const orderedOptions = [
      ...topLevelOptions.filter((o) => unavailableReason(o) === null),
      ...topLevelOptions.filter((o) => unavailableReason(o) !== null),
    ];
    const list = doc.createElement('div');
    list.className = 'gathering-list';
    list.addEventListener('scroll', () => this.syncListScrollFade());
    for (const option of orderedOptions) {
      const blockedReason = unavailableReason(option);
      const checked = this.selectedGuests.has(option.simId);
      const label = doc.createElement('label');
      label.className = 'gathering-option';
      if (checked) label.classList.add('is-selected');
      if (blockedReason) label.classList.add('is-unavailable');

      const checkbox = doc.createElement('input');
      checkbox.type = 'checkbox';
      checkbox.checked = checked;
      checkbox.disabled = blockedReason !== null;
      checkbox.setAttribute('data-guest-sim', String(option.simId));
      checkbox.addEventListener('change', () => {
        if (checkbox.checked) {
          this.selectedGuests.add(option.simId);
        } else {
          this.selectedGuests.delete(option.simId);
          if (option.plusOneSimId !== null) {
            this.selectedPlusOnes.delete(option.plusOneSimId);
          }
        }
        this.lastSignature = '';
        this.renderNow(false);
      });

      const copy = doc.createElement('span');
      copy.className = 'gathering-option-copy';
      const nameEl = doc.createElement('strong');
      nameEl.textContent = option.name;
      const metaEl = doc.createElement('span');
      metaEl.className = 'gathering-meta';
      metaEl.textContent = neighborMetaText(option);
      copy.append(nameEl, metaEl);
      if (blockedReason) {
        const warnEl = doc.createElement('span');
        warnEl.className = 'gathering-meta gathering-warning';
        warnEl.textContent = blockedReason;
        copy.append(warnEl);
      } else if (option.habitLabel) {
        const habitEl = doc.createElement('span');
        habitEl.className = 'gathering-meta';
        habitEl.textContent = `Habit: ${option.habitLabel}`;
        copy.append(habitEl);
      }

      label.append(checkbox, copy);
      list.append(label);

      if (option.plusOneSimId !== null && option.plusOneName !== null && blockedReason === null) {
        const plusId = option.plusOneSimId;
        const plusOption = neighborById.get(plusId);
        const plusBlocked = plusOption ? unavailableReason(plusOption) : null;
        const plusChecked = plusBlocked === null && checked && this.selectedPlusOnes.has(plusId);
        const plusRow = doc.createElement('label');
        plusRow.className = 'gathering-option is-plus-one';
        if (plusChecked) plusRow.classList.add('is-selected');
        if (!checked || plusBlocked !== null) plusRow.classList.add('is-unavailable');

        const plusBox = doc.createElement('input');
        plusBox.type = 'checkbox';
        plusBox.checked = plusChecked;
        plusBox.disabled = !checked || plusBlocked !== null;
        plusBox.setAttribute('data-plus-one-sim', String(plusId));
        plusBox.addEventListener('change', () => {
          if (plusBox.checked) this.selectedPlusOnes.add(plusId);
          else this.selectedPlusOnes.delete(plusId);
          this.lastSignature = '';
          this.renderNow(false);
        });

        const plusCopy = doc.createElement('span');
        plusCopy.className = 'gathering-option-copy';
        const plusTitle = doc.createElement('strong');
        plusTitle.textContent = option.plusOneName;
        const plusMeta = doc.createElement('span');
        plusMeta.className = 'gathering-meta';
        const sponsorFirst = option.name.split(/\s+/)[0] || option.name;
        plusMeta.textContent = `${sponsorFirst}'s sibling · Optional plus-one`;
        plusCopy.append(plusTitle, plusMeta);
        if (plusBlocked) {
          const warnEl = doc.createElement('span');
          warnEl.className = 'gathering-meta gathering-warning';
          warnEl.textContent = plusBlocked;
          plusCopy.append(warnEl);
        }
        plusRow.append(plusBox, plusCopy);
        list.append(plusRow);
      }
    }

    const invitedGuests = [...this.selectedGuests];
    const invitedPlusOnes = [...this.selectedPlusOnes];
    const invitedTotal = new Set([...invitedGuests, ...invitedPlusOnes]).size;
    const totalDiners = planner.residentCount + invitedTotal;
    const totalCostCents = totalDiners * planner.foodCostPerDinerCents;
    const canAfford = totalCostCents <= planner.householdFundsCents;

    const costRow = doc.createElement('div');
    costRow.className = 'gathering-cost-row';
    const costLabel = doc.createElement('span');
    const guestWord = invitedTotal === 1 ? 'guest' : 'guests';
    costLabel.textContent = `Food for ${totalDiners} (${planner.residentCount} home, ${invitedTotal} ${guestWord}) · Pay now`;
    const costValue = doc.createElement('span');
    costValue.textContent = formatDollars(totalCostCents);
    costRow.append(costLabel, costValue);

    const actions = doc.createElement('div');
    actions.className = 'gathering-actions';
    const sendBtn = doc.createElement('button');
    sendBtn.type = 'button';
    sendBtn.className = 'hud-button';
    sendBtn.textContent = 'Pay and send invitations';
    sendBtn.disabled = invitedTotal === 0 || !canAfford || planner.activeGathering;
    setActionIntent(sendBtn, 'affirmative');
    sendBtn.addEventListener('click', () => {
      let submitHour = planner.startHour;
      if (this.target.kind === 'planner' && this.target.startHour === null) {
        const fresh = this.source.gatheringPlanner(planner.hostEntity, planner.currentHour);
        submitHour = fresh ? fresh.currentHour : planner.currentHour;
      }
      const ok = this.source.scheduleGathering(
        planner.hostEntity,
        submitHour,
        invitedGuests,
        invitedPlusOnes,
      );
      if (ok) {
        this.target = {
          kind: 'starting',
          hostEntity: planner.hostEntity,
          queuedAtTick: this.source.clockTick(),
        };
        this.lastSignature = '';
        this.renderNow(false);
      }
    });
    actions.append(sendBtn);

    const moreHint = doc.createElement('p');
    moreHint.className = 'gathering-meta gathering-more-hint';
    moreHint.setAttribute('data-more-hint', 'true');
    moreHint.hidden = true;
    moreHint.textContent = 'More neighbors below';

    body.append(titleBlock, hours, list, moreHint, costRow);
    if (!canAfford && invitedTotal > 0) {
      const fundsWarning = doc.createElement('p');
      fundsWarning.className = 'gathering-meta gathering-warning';
      fundsWarning.textContent = `Need ${formatDollars(totalCostCents)} (household has ${formatDollars(planner.householdFundsCents)}).`;
      body.append(fundsWarning);
    }
    body.append(actions);
    this.root.replaceChildren(header, body);
  }

  private drawActive(active: ActiveGatheringView): void {
    const doc = this.doc;
    const header = this.buildHeader(active.title);
    const body = doc.createElement('div');
    body.className = 'gathering-body';

    const dayTicks = Math.max(1, this.source.dayTicks());
    const onLotCount = active.guests.filter((g) => g.status === 'on_lot').length;
    const pendingCount = active.guests.filter(
      (g) => g.status === 'invited' || g.status === 'en_route',
    ).length;

    const statusRow = doc.createElement('div');
    statusRow.className = 'gathering-status-row';
    const leftStatus = doc.createElement('span');
    if (onLotCount > 0) {
      leftStatus.className = 'gathering-count-ok';
      leftStatus.textContent = `${onLotCount} ${onLotCount === 1 ? 'guest' : 'guests'} here`;
    } else if (pendingCount > 0) {
      if (active.phase === 'planned') {
        const nowDay = Math.floor(Math.max(0, this.source.clockTick()) / dayTicks);
        const startDay = Number(active.startTick / BigInt(dayTicks));
        const clockText = formatTickClock(active.startTick, dayTicks);
        leftStatus.textContent =
          startDay > nowDay ? `Starts tomorrow at ${clockText}` : `Starts at ${clockText}`;
      } else {
        leftStatus.textContent = `${pendingCount} on the way`;
      }
    } else {
      leftStatus.textContent = 'No guests attending';
    }
    const rightStatus = doc.createElement('span');
    rightStatus.className = 'gathering-subtitle';
    rightStatus.textContent = `Ends at ${formatTickClock(active.endTick, dayTicks)}`;
    statusRow.append(leftStatus, rightStatus);

    const guestList = doc.createElement('div');
    guestList.className = 'gathering-list';
    guestList.addEventListener('scroll', () => this.syncListScrollFade());
    for (const guest of active.guests) {
      const card = doc.createElement('div');
      card.className = 'gathering-guest-card';
      const top = doc.createElement('div');
      top.className = 'gathering-guest-top';
      const nameEl = doc.createElement('strong');
      nameEl.textContent = guest.name;
      top.append(nameEl);
      if (guest.plusOneOf !== null) {
        const tag = doc.createElement('span');
        tag.className = 'gathering-meta';
        tag.textContent = 'Plus-one';
        top.append(tag);
      }
      const statusEl = doc.createElement('span');
      statusEl.className =
        guest.status === 'declined' ? 'gathering-meta gathering-warning' : 'gathering-meta';
      statusEl.textContent = guestStatusText(guest);
      card.append(top, statusEl);
      if (guest.habitActed && guest.habitLabel) {
        const habitEl = doc.createElement('span');
        habitEl.className = 'gathering-meta';
        habitEl.textContent = `Habit: ${guest.habitLabel}`;
        card.append(habitEl);
      }
      guestList.append(card);
    }

    const actions = doc.createElement('div');
    actions.className = 'gathering-actions';

    const actorEntity = this.resolveActorEntity(active);
    const introGuest = active.guests.find(
      (g) => g.status === 'on_lot' && g.unmetResidents.length > 0,
    );
    if (introGuest && actorEntity !== null) {
      const targetResident = introGuest.unmetResidents[0];
      const guestFirst = introGuest.name.split(/\s+/)[0] || introGuest.name;
      const introBtn = doc.createElement('button');
      introBtn.type = 'button';
      introBtn.className = 'hud-button';
      introBtn.textContent =
        targetResident.simId === active.hostSimId
          ? `Greet ${guestFirst}`
          : `Introduce ${guestFirst} to ${targetResident.name}`;
      setActionIntent(introBtn, 'affirmative');
      introBtn.addEventListener('click', () => {
        this.source.introduceGatheringGuest(actorEntity, introGuest.simId, targetResident.simId);
      });
      actions.append(introBtn);
    }

    if (active.dinnerCalled) {
      const dinnerStatus = doc.createElement('p');
      dinnerStatus.className = 'gathering-meta gathering-dinner-status';
      const dinerWord = active.dinnersServed === 1 ? 'diner' : 'diners';
      dinnerStatus.textContent = `Dinner served for ${active.dinnersServed} ${dinerWord}.`;
      actions.append(dinnerStatus);
    } else {
      const dinnerBtn = doc.createElement('button');
      dinnerBtn.type = 'button';
      dinnerBtn.className = 'hud-button';
      dinnerBtn.textContent = 'Call everyone to dinner';
      const dinnerBlocked = !active.canCallDinner || actorEntity === null;
      dinnerBtn.disabled = dinnerBlocked;
      if (dinnerBlocked) {
        const reasonEl = doc.createElement('p');
        reasonEl.className = 'gathering-meta';
        reasonEl.textContent =
          active.phase === 'planned'
            ? 'Available once the get-together starts and a guest arrives.'
            : active.phase === 'wrapping_up'
              ? 'This get-together is already wrapping up.'
              : onLotCount === 0
                ? 'Available once a guest arrives.'
                : 'Select a living household resident to call dinner.';
        actions.append(reasonEl);
      }
      dinnerBtn.addEventListener('click', () => {
        if (actorEntity !== null) this.source.callGatheringDinner(actorEntity);
      });
      actions.append(dinnerBtn);
    }

    const endBtn = doc.createElement('button');
    endBtn.type = 'button';
    endBtn.className = 'hud-button';
    const isCancel = active.phase === 'planned';
    endBtn.textContent = isCancel ? 'Cancel get-together' : 'End get-together';
    setActionIntent(endBtn, isCancel ? 'destructive' : 'negative');
    endBtn.addEventListener('click', () => {
      if (this.source.endGathering(isCancel) && isCancel) {
        this.close();
      }
    });
    actions.append(endBtn);
    if (isCancel && active.foodCostCents > 0) {
      const refundNote = doc.createElement('p');
      refundNote.className = 'gathering-meta';
      refundNote.textContent = `Canceling before start refunds ${formatDollars(active.foodCostCents)} (100%).`;
      actions.append(refundNote);
    }

    const moreHint = doc.createElement('p');
    moreHint.className = 'gathering-meta gathering-more-hint';
    moreHint.setAttribute('data-more-hint', 'true');
    moreHint.hidden = true;
    moreHint.textContent = 'More guests below';

    body.append(statusRow, guestList, moreHint, actions);
    this.root.replaceChildren(header, body);
  }
}

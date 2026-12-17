import type { ActiveCareerOfferView } from './codec.js';
import { SeededRng } from './rng.js';
import {
  createEl,
  formatDollars,
  type MinigameDefinition,
  type MinigameInstance,
  type MinigameProgress,
  type MinigameResult,
} from './types.js';
import { setActionIntent } from '../ui/action-intent.js';
import type { OverlayPauseController } from '../ui/overlay-pause.js';

export interface CareerMinigameHostSource {
  settleCareerMinigame(offerId: bigint, bonusCents: number, score: number, maxScore: number): boolean;
  takeCareerMinigameFeedback?(): string | null;
}

export interface CareerMinigameOutcome {
  readonly offer: ActiveCareerOfferView;
  readonly definition: MinigameDefinition;
  readonly result: MinigameResult;
  readonly settled: boolean;
  readonly feedback: string | null;
  readonly leftEarly: boolean;
}

export interface CareerMinigameHostOptions {
  readonly overlayPause: Pick<OverlayPauseController, 'suspend' | 'resume'>;
  readonly resolveDefinition: (minigameId: string) => MinigameDefinition | undefined;
  readonly nowMs?: () => number;
  readonly onOpen?: () => void;
  readonly onClose?: () => void;
  readonly onFinished?: (outcome: CareerMinigameOutcome) => void;
}

interface ActiveSession {
  readonly offer: ActiveCareerOfferView;
  readonly definition: MinigameDefinition;
  readonly startedAtMs: number;
  readonly timeLimitMs: number;
  readonly opener: HTMLElement | null;
  instance: MinigameInstance | null;
  progress: MinigameProgress;
  settled: boolean;
}

const PAUSE_OWNER = 'career-minigame';

export class CareerMinigameHost {
  private readonly nowMs: () => number;
  private readonly dialog: HTMLElement;
  private readonly titleEl: HTMLElement;
  private readonly instructionEl: HTMLElement;
  private readonly timerEl: HTMLElement;
  private readonly leaveBtn: HTMLButtonElement;
  private readonly stageEl: HTMLElement;
  private readonly progressEl: HTMLElement;
  private readonly bonusEl: HTMLElement;
  private readonly capEl: HTMLElement;
  private readonly skipBtn: HTMLButtonElement;
  private session: ActiveSession | null = null;

  constructor(
    private readonly doc: Document,
    private readonly root: HTMLElement,
    private readonly source: CareerMinigameHostSource,
    private readonly options: CareerMinigameHostOptions,
  ) {
    this.nowMs = options.nowMs ?? (() => performance.now());
    this.root.hidden = true;
    this.root.setAttribute('role', 'dialog');
    this.root.setAttribute('aria-modal', 'true');

    this.dialog = createEl(doc, 'div', 'cm-dialog');

    const header = createEl(doc, 'div', 'cm-header');
    const headerText = createEl(doc, 'div', 'cm-header-text');
    this.titleEl = createEl(doc, 'h2', 'cm-title');
    this.titleEl.id = 'career-minigame-title';
    this.root.setAttribute('aria-labelledby', this.titleEl.id);
    this.instructionEl = createEl(doc, 'p', 'cm-instruction');
    headerText.append(this.titleEl, this.instructionEl);

    const headerControls = createEl(doc, 'div', 'cm-header-controls');
    const pausedEl = createEl(doc, 'span', 'cm-paused-pill', 'Game paused');
    this.timerEl = createEl(doc, 'span', 'cm-timer-pill');
    this.timerEl.setAttribute('aria-live', 'off');
    this.leaveBtn = createEl(doc, 'button', 'hud-button', 'Leave shift minigame');
    this.leaveBtn.type = 'button';
    setActionIntent(this.leaveBtn, 'negative');
    this.leaveBtn.addEventListener('click', () => this.leaveEarly());
    headerControls.append(pausedEl, this.timerEl, this.leaveBtn);
    header.append(headerText, headerControls);

    this.stageEl = createEl(doc, 'div', 'cm-stage');

    const footer = createEl(doc, 'div', 'cm-footer');
    const footerStatus = createEl(doc, 'div', 'cm-footer-status');
    this.progressEl = createEl(doc, 'span', 'cm-footer-progress');
    this.bonusEl = createEl(doc, 'span', 'cm-footer-bonus');
    this.capEl = createEl(doc, 'span', 'cm-footer-cap');
    footerStatus.append(this.progressEl, this.bonusEl, this.capEl);

    this.skipBtn = createEl(doc, 'button', 'hud-button', 'Skip step');
    this.skipBtn.type = 'button';
    this.skipBtn.hidden = true;
    this.skipBtn.addEventListener('click', () => {
      this.session?.instance?.skip?.();
    });

    footer.append(footerStatus, this.skipBtn);
    this.dialog.append(header, this.stageEl, footer);
    this.root.replaceChildren(this.dialog);
  }

  isOpen(): boolean {
    return this.session !== null;
  }

  activeOfferId(): bigint | null {
    return this.session?.offer.offerId ?? null;
  }

  open(offer: ActiveCareerOfferView, opener: HTMLElement | null = null): boolean {
    if (this.session?.offer.offerId === offer.offerId) {
      this.focusFirstControl();
      return true;
    }
    const definition = this.options.resolveDefinition(offer.minigameId);
    if (!definition) return false;

    if (this.session) {
      this.leaveEarly();
    }

    const initialProgress: MinigameProgress = {
      step: 0,
      maxSteps: Math.max(1, offer.maxSteps),
      securedBonusCents: 0,
      label: `Step 0 of ${Math.max(1, offer.maxSteps)}`,
      canSkip: false,
    };

    const session: ActiveSession = {
      offer,
      definition,
      startedAtMs: this.nowMs(),
      timeLimitMs: Math.max(5, definition.timeLimitSec) * 1000,
      opener,
      instance: null,
      progress: initialProgress,
      settled: false,
    };
    this.session = session;

    this.titleEl.textContent = definition.title || offer.title;
    this.instructionEl.textContent = definition.instruction;
    this.renderProgress(session);
    this.renderTimer(session.timeLimitMs);

    this.stageEl.replaceChildren();
    this.root.hidden = false;
    this.options.overlayPause.suspend(PAUSE_OWNER);
    this.options.onOpen?.();

    const rng = new SeededRng(offer.seed, offer.minigameId);
    session.instance = definition.mount({
      doc: this.doc,
      offer,
      stage: this.stageEl,
      rng,
      onProgress: (next) => {
        if (this.session !== session || session.settled) return;
        session.progress = next;
        this.renderProgress(session);
      },
      onComplete: (result) => {
        if (this.session !== session || session.settled) return;
        this.finish(session, result, false);
      },
    });
    if (this.session === session && !session.settled) {
      this.renderProgress(session);
    }

    this.focusFirstControl();
    return true;
  }

  update(nowMs = this.nowMs()): void {
    const session = this.session;
    if (!session || session.settled) return;
    const elapsed = Math.max(0, nowMs - session.startedAtMs);
    const remaining = Math.max(0, session.timeLimitMs - elapsed);
    this.renderTimer(remaining);
    if (remaining <= 0) {
      const earned = this.clampBonus(session.offer, session.progress.securedBonusCents);
      const maxSteps = Math.max(1, session.offer.maxSteps);
      const step = Math.max(0, Math.min(maxSteps, session.progress.step));
      this.finish(
        session,
        {
          bonusCents: earned,
          score: step,
          maxScore: maxSteps,
          summary:
            earned > 0
              ? `Time ran out after ${step} of ${maxSteps}; kept ${formatDollars(earned)} already earned.`
              : 'Time ran out with no bonus earned.',
        },
        false,
      );
    }
  }

  leaveEarly(): boolean {
    const session = this.session;
    if (!session || session.settled) return false;
    const earned = this.clampBonus(session.offer, session.progress.securedBonusCents);
    const maxSteps = Math.max(1, session.offer.maxSteps);
    const step = Math.max(0, Math.min(maxSteps, session.progress.step));
    this.finish(
      session,
      {
        bonusCents: earned,
        score: step,
        maxScore: maxSteps,
        summary:
          earned > 0
            ? `Left early after ${step} of ${maxSteps}; kept ${formatDollars(earned)}.`
            : 'Left early with no bonus.',
      },
      true,
    );
    return true;
  }

  handleEscape(): boolean {
    return this.leaveEarly();
  }

  resetAfterLoad(): void {
    const session = this.session;
    if (!session) return;
    session.settled = true;
    this.session = null;
    try {
      session.instance?.destroy();
    } finally {
      this.stageEl.replaceChildren();
      this.root.hidden = true;
      this.options.overlayPause.resume(PAUSE_OWNER);
      this.options.onClose?.();
    }
  }

  private finish(session: ActiveSession, rawResult: MinigameResult, leftEarly: boolean): void {
    if (session.settled) return;
    session.settled = true;
    this.session = null;

    const result: MinigameResult = {
      bonusCents: this.clampBonus(session.offer, rawResult.bonusCents),
      score: Math.max(0, Math.round(rawResult.score)),
      maxScore: Math.max(1, Math.round(rawResult.maxScore)),
      summary: rawResult.summary,
    };

    try {
      session.instance?.destroy();
    } finally {
      this.stageEl.replaceChildren();
      this.root.hidden = true;
      this.options.overlayPause.resume(PAUSE_OWNER);
    }

    const settled = this.source.settleCareerMinigame(
      session.offer.offerId,
      result.bonusCents,
      result.score,
      result.maxScore,
    );
    const feedback = this.source.takeCareerMinigameFeedback?.() ?? null;

    if (session.opener && (session.opener.isConnected ?? true)) {
      session.opener.focus?.();
    }
    this.options.onClose?.();
    this.options.onFinished?.({
      offer: session.offer,
      definition: session.definition,
      result,
      settled,
      feedback,
      leftEarly,
    });
  }

  private renderProgress(session: ActiveSession): void {
    const p = session.progress;
    const sameTitle = session.offer.jobTitle.trim().toLowerCase() === session.definition.title.trim().toLowerCase();
    this.progressEl.textContent = sameTitle ? p.label : `${session.offer.jobTitle} \u00b7 ${p.label}`;
    const secured = this.clampBonus(session.offer, p.securedBonusCents);
    this.bonusEl.textContent = `Kept if you leave: ${formatDollars(secured)}`;
    if (secured > 0) this.bonusEl.classList.remove('is-zero');
    else this.bonusEl.classList.add('is-zero');
    this.capEl.textContent = `Up to ${formatDollars(session.offer.maxBonusCents)} extra`;
    const canSkip = Boolean(p.canSkip && session.instance?.skip);
    this.skipBtn.hidden = !canSkip;
    if (canSkip) {
      this.skipBtn.textContent = p.skipLabel ?? 'Skip step';
    }
  }

  private renderTimer(remainingMs: number): void {
    const secs = Math.max(0, Math.ceil(remainingMs / 1000));
    this.timerEl.textContent = `${secs}s left`;
    if (secs <= 10) this.timerEl.classList.add('is-urgent');
    else this.timerEl.classList.remove('is-urgent');
  }

  private clampBonus(offer: ActiveCareerOfferView, cents: number): number {
    return Math.max(0, Math.min(offer.maxBonusCents, Math.round(cents)));
  }

  private focusFirstControl(): void {
    const target = this.stageEl.querySelector<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), select:not([disabled])',
    );
    (target ?? this.leaveBtn).focus?.();
  }
}

import type { ActiveCareerOfferView } from '../career-minigames/codec.js';
import { createEl, formatDollars } from '../career-minigames/types.js';
import { setActionIntent } from './action-intent.js';
import { clearanceAboveDock } from './dock-clearance.js';

export const OFFER_WINDOW_MS = 30_000;
export const RESULT_DISPLAY_MS = 12_000;

export interface CareerMinigameOfferSource {
  activeCareerMinigameOffer(): ActiveCareerOfferView | null;
  dismissCareerMinigame(offerId: bigint, expired?: boolean): boolean;
}

export interface CareerMinigameResultCardData {
  readonly simName: string;
  readonly title: string;
  readonly summary: string;
  readonly bonusCents: number;
  readonly note?: string | null;
}

export interface CareerMinigameOfferToastOptions {
  readonly onAccept: (offer: ActiveCareerOfferView, opener: HTMLElement) => void;
  readonly activeModalOfferId?: () => bigint | null;
  readonly nowMs?: () => number;
  readonly isBlocked?: () => boolean;
}

interface TrackedOffer {
  readonly offer: ActiveCareerOfferView;
  readonly firstSeenMs: number;
  pausedMs: number;
  pauseStartedMs: number | null;
}

interface TrackedResult {
  readonly data: CareerMinigameResultCardData;
  readonly shownAtMs: number;
}

/**
 * Quiet non-pausing top-right toast for optional shift minigame offers and
 * the compact post-game result card. Uses wall-clock time so 1x/2x/4x speed
 * changes never turn an offer into an unclickable flash, and pauses the
 * offer window while the player has that offer open inside the modal.
 */
export class CareerMinigameOfferToast {
  private readonly nowMs: () => number;
  private readonly eyebrowEl: HTMLElement;
  private readonly rightMetaEl: HTMLElement;
  private readonly closeResultBtn: HTMLButtonElement;
  private readonly titleEl: HTMLElement;
  private readonly bodyEl: HTMLElement;
  private readonly bonusEl: HTMLElement;
  private readonly actionsEl: HTMLElement;
  private readonly acceptBtn: HTMLButtonElement;
  private readonly dismissBtn: HTMLButtonElement;

  private trackedOffer: TrackedOffer | null = null;
  private suppressedOfferId: bigint | null = null;
  private trackedResult: TrackedResult | null = null;
  private pausedResultMs = 0;
  private pauseStartedMs: number | null = null;
  private hovering = false;
  private focusWithin = false;
  private renderedKey = '';

  constructor(
    private readonly doc: Document,
    private readonly root: HTMLElement,
    private readonly source: CareerMinigameOfferSource,
    private readonly options: CareerMinigameOfferToastOptions,
  ) {
    this.nowMs = options.nowMs ?? (() => performance.now());
    this.root.hidden = true;
    this.root.setAttribute('role', 'status');
    this.root.setAttribute('aria-live', 'polite');

    const top = createEl(doc, 'div', 'cm-toast-top');
    this.eyebrowEl = createEl(doc, 'span', 'cm-toast-eyebrow');
    this.rightMetaEl = createEl(doc, 'span', 'cm-toast-countdown');
    this.closeResultBtn = createEl(doc, 'button', 'hud-button', 'Close');
    this.closeResultBtn.type = 'button';
    setActionIntent(this.closeResultBtn, 'negative');
    this.closeResultBtn.hidden = true;
    this.closeResultBtn.addEventListener('click', () => {
      this.clearResult();
      this.render();
    });
    top.append(this.eyebrowEl, this.rightMetaEl, this.closeResultBtn);

    this.titleEl = createEl(doc, 'h3', 'cm-toast-title');
    this.bodyEl = createEl(doc, 'p', 'cm-toast-copy');
    this.bonusEl = createEl(doc, 'p', 'cm-toast-bonus');
    this.bonusEl.hidden = true;

    this.actionsEl = createEl(doc, 'div', 'cm-toast-actions');
    this.acceptBtn = createEl(doc, 'button', 'hud-button', 'Open shift minigame');
    this.acceptBtn.type = 'button';
    setActionIntent(this.acceptBtn, 'affirmative');
    this.acceptBtn.addEventListener('click', () => {
      const offer = this.trackedOffer?.offer;
      if (!offer) return;
      if (this.trackedOffer && this.trackedOffer.pauseStartedMs === null) {
        this.trackedOffer.pauseStartedMs = this.nowMs();
      }
      this.options.onAccept(offer, this.acceptBtn);
    });

    this.dismissBtn = createEl(doc, 'button', 'hud-button', 'Dismiss');
    this.dismissBtn.type = 'button';
    this.dismissBtn.addEventListener('click', () => {
      const offer = this.trackedOffer?.offer;
      if (!offer) return;
      this.suppressedOfferId = offer.offerId;
      this.trackedOffer = null;
      this.source.dismissCareerMinigame(offer.offerId, false);
      this.render();
    });

    this.actionsEl.append(this.acceptBtn, this.dismissBtn);
    this.root.replaceChildren(top, this.titleEl, this.bodyEl, this.bonusEl, this.actionsEl);

    this.root.addEventListener('mouseenter', () => {
      this.hovering = true;
      this.syncResultPauseClock();
    });
    this.root.addEventListener('mouseleave', () => {
      this.hovering = false;
      this.syncResultPauseClock();
    });
    this.root.addEventListener('focusin', () => {
      this.focusWithin = true;
      this.syncResultPauseClock();
    });
    this.root.addEventListener('focusout', () => {
      this.focusWithin = false;
      this.syncResultPauseClock();
    });
  }

  /** Pull current offer state, enforce real-time 30s expiry without penalty, and update card. */
  update(nowMs = this.nowMs()): void {
    const blocked = this.options.isBlocked?.() ?? false;
    const modalOfferId = this.options.activeModalOfferId?.() ?? null;
    const live = this.source.activeCareerMinigameOffer();

    if (live === null) {
      this.trackedOffer = null;
      this.suppressedOfferId = null;
    } else if (this.suppressedOfferId !== live.offerId) {
      this.suppressedOfferId = null;
      if (!this.trackedOffer || this.trackedOffer.offer.offerId !== live.offerId) {
        this.trackedOffer = {
          offer: live,
          firstSeenMs: nowMs,
          pausedMs: 0,
          pauseStartedMs: blocked || modalOfferId === live.offerId ? nowMs : null,
        };
        // Incoming shift offer supersedes any lingering result card.
        this.clearResult();
      } else {
        this.trackedOffer = {
          ...this.trackedOffer,
          offer: live,
        };
      }
    }

    if (this.trackedOffer) {
      const paused = blocked || modalOfferId === this.trackedOffer.offer.offerId;
      if (paused) {
        if (this.trackedOffer.pauseStartedMs === null) {
          this.trackedOffer.pauseStartedMs = nowMs;
        }
      } else {
        if (this.trackedOffer.pauseStartedMs !== null) {
          this.trackedOffer.pausedMs += Math.max(0, nowMs - this.trackedOffer.pauseStartedMs);
          this.trackedOffer.pauseStartedMs = null;
        }
        const elapsed = Math.max(0, nowMs - this.trackedOffer.firstSeenMs - this.trackedOffer.pausedMs);
        if (elapsed >= OFFER_WINDOW_MS) {
          const expiredId = this.trackedOffer.offer.offerId;
          this.suppressedOfferId = expiredId;
          this.trackedOffer = null;
          this.source.dismissCareerMinigame(expiredId, true);
        }
      }
    }

    if (this.trackedResult && !this.hovering && !this.focusWithin && !blocked) {
      const totalElapsed = Math.max(0, nowMs - this.trackedResult.shownAtMs - this.pausedResultMs);
      if (totalElapsed >= RESULT_DISPLAY_MS) {
        this.clearResult();
      }
    }

    if (blocked) {
      this.hide();
      return;
    }

    this.render(nowMs);
  }

  /** Suppresses single-frame offer reappearance between settlement enqueue and sim tick drain. */
  markSettled(offerId: bigint): void {
    this.suppressedOfferId = offerId;
    if (this.trackedOffer?.offer.offerId === offerId) {
      this.trackedOffer = null;
    }
    this.render();
  }

  showResult(data: CareerMinigameResultCardData, nowMs = this.nowMs()): void {
    this.trackedResult = { data, shownAtMs: nowMs };
    this.pausedResultMs = 0;
    this.pauseStartedMs = null;
    this.hovering = false;
    this.focusWithin = false;
    this.render(nowMs);
  }

  isShowingOffer(): boolean {
    return this.trackedOffer !== null && !this.root.hidden;
  }

  openCurrentOffer(opener?: HTMLElement | null): boolean {
    const live = this.source.activeCareerMinigameOffer();
    if (!live) return false;
    if (this.trackedOffer && this.trackedOffer.offer.offerId === live.offerId && this.trackedOffer.pauseStartedMs === null) {
      this.trackedOffer.pauseStartedMs = this.nowMs();
    }
    this.options.onAccept(live, opener ?? this.acceptBtn);
    return true;
  }

  resetAfterLoad(): void {
    this.trackedOffer = null;
    this.suppressedOfferId = null;
    this.clearResult();
    this.hovering = false;
    this.focusWithin = false;
    this.hide();
  }

  private clearResult(): void {
    this.trackedResult = null;
    this.pausedResultMs = 0;
    this.pauseStartedMs = null;
  }

  private syncResultPauseClock(): void {
    if (!this.trackedResult) return;
    const now = this.nowMs();
    if (this.hovering || this.focusWithin) {
      if (this.pauseStartedMs === null) this.pauseStartedMs = now;
    } else if (this.pauseStartedMs !== null) {
      this.pausedResultMs += Math.max(0, now - this.pauseStartedMs);
      this.pauseStartedMs = null;
    }
  }

  private syncDockClearance(): void {
    const dock = this.doc.getElementById('sim-dock');
    const win = this.doc.defaultView;
    if (!dock || !win) return;
    const alert = this.doc.getElementById('dock-alert');
    const bottom = clearanceAboveDock(win, dock, alert);
    if (bottom > 0) this.root.style.setProperty('--cm-toast-bottom', `${bottom}px`);
    else this.root.style.removeProperty('--cm-toast-bottom');
  }

  private hide(): void {
    if (!this.root.hidden) {
      this.root.hidden = true;
      this.renderedKey = '';
    }
  }

  private render(nowMs = this.nowMs()): void {
    if (this.trackedOffer) {
      const o = this.trackedOffer.offer;
      const activePause =
        this.trackedOffer.pauseStartedMs === null ? 0 : Math.max(0, nowMs - this.trackedOffer.pauseStartedMs);
      const elapsed = Math.max(0, nowMs - this.trackedOffer.firstSeenMs - this.trackedOffer.pausedMs - activePause);
      const secs = Math.max(1, Math.ceil((OFFER_WINDOW_MS - elapsed) / 1000));
      const key = `offer:${o.offerId}:${secs}:${o.ctaLabel}:${o.headline}`;
      this.root.hidden = false;
      this.syncDockClearance();
      if (this.renderedKey === key) return;
      this.renderedKey = key;

      this.eyebrowEl.textContent = `${o.simName} \u00b7 ${o.jobTitle}`;
      this.rightMetaEl.hidden = false;
      this.rightMetaEl.textContent = `${secs}s left`;
      this.closeResultBtn.hidden = true;
      this.titleEl.textContent = o.headline;
      this.bodyEl.textContent = o.subtext;
      this.bonusEl.hidden = true;
      this.actionsEl.hidden = false;
      this.acceptBtn.textContent = o.ctaLabel;
      return;
    }

    if (this.trackedResult) {
      const r = this.trackedResult.data;
      const key = `result:${r.simName}:${r.title}:${r.bonusCents}:${r.summary}:${r.note ?? ''}`;
      this.root.hidden = false;
      this.syncDockClearance();
      if (this.renderedKey === key) return;
      this.renderedKey = key;

      this.eyebrowEl.textContent = `${r.simName} \u00b7 ${r.title}`;
      this.rightMetaEl.hidden = true;
      this.closeResultBtn.hidden = false;
      this.titleEl.textContent = r.bonusCents > 0 ? 'Shift minigame bonus earned' : 'Shift minigame finished';
      this.bodyEl.textContent = r.note ? `${r.summary} ${r.note}` : r.summary;
      this.bonusEl.hidden = false;
      if (r.bonusCents > 0) {
        this.bonusEl.className = 'cm-toast-bonus';
        this.bonusEl.textContent = `${r.simName} earned an extra ${formatDollars(r.bonusCents)} (added to Funds).`;
      } else {
        this.bonusEl.className = 'cm-toast-bonus is-zero';
        this.bonusEl.textContent = 'No extra pay earned for this shift.';
      }
      this.actionsEl.hidden = true;
      return;
    }

    this.hide();
  }
}

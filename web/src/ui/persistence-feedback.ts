import { operationFeedback, type OperationFeedback, type SceneFeedback } from './operation-feedback.js';
import { exportSuccessKeepsFailure, type PersistenceFeedbackEvent } from './persistence-controller.js';

type ProtectionHint = Pick<HTMLElement, 'hidden' | 'textContent'>;

/** Persistence uses the shared scene surface; protection remains beside its recovery controls. */
export class PersistenceSceneFeedback {
  private lastPublished: PersistenceFeedbackEvent | null = null;
  private lastShown: OperationFeedback | null = null;

  constructor(private readonly scene: SceneFeedback, private readonly protection: ProtectionHint) {}

  present(event: PersistenceFeedbackEvent): void {
    // A late "Game exported" must not cover a save failure from while the
    // dialog was open. Automatic "Saving" does not replace that failure, and
    // an order or build note can cover it, so the check asks the shared
    // surface whether the failure is still the note on screen.
    if (exportSuccessKeepsFailure(event, this.visibleFailureNote())) return;

    this.protection.hidden = !event.savingPaused;
    if (!event.savingPaused) this.protection.textContent = '';
    else if (event.state === 'failure') this.protection.textContent = event.message;

    if (event.automatic && event.state !== 'failure') {
      if (event.state === 'success' && this.lastPublished?.operation === 'save' && this.lastPublished.state === 'failure') {
        this.scene.clear('persistence');
        this.lastPublished = null;
      }
      return;
    }
    if (event.operation === 'restore' && event.state !== 'failure') return;

    this.lastPublished = event;
    this.lastShown = null;
    if (!event.message) {
      this.scene.clear('persistence');
      return;
    }
    const feedback = operationFeedback(event.operation, event.state, 'Saved game', event.message,
      event.state === 'failure' ? 'retry' : undefined);
    this.lastShown = { ...feedback, expectedSlow: event.operation === 'load' };
    this.scene.present('persistence', this.lastShown, null);
  }

  /** The failure note still on the shared surface, by the order it was published. */
  private visibleFailureNote(): number | undefined {
    const shown = this.lastPublished;
    if (!shown || shown.state !== 'failure' || !this.lastShown) return undefined;
    return this.scene.shows('persistence', this.lastShown) ? shown.failureNote : undefined;
  }
}

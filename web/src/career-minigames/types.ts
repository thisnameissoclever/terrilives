import type { ActiveCareerOfferView } from './codec.js';
import type { SeededRng } from './rng.js';

export interface MinigameProgress {
  readonly step: number;
  readonly maxSteps: number;
  readonly securedBonusCents: number;
  readonly label: string;
  readonly canSkip?: boolean;
  readonly skipLabel?: string;
}

export interface MinigameResult {
  readonly bonusCents: number;
  readonly score: number;
  readonly maxScore: number;
  readonly summary: string;
}

export interface MinigameContext {
  readonly doc: Document;
  readonly offer: ActiveCareerOfferView;
  readonly stage: HTMLElement;
  readonly rng: SeededRng;
  onProgress(progress: MinigameProgress): void;
  onComplete(result: MinigameResult): void;
}

export interface MinigameInstance {
  skip?(): void;
  destroy(): void;
}

export interface MinigameDefinition {
  readonly id: string;
  readonly title: string;
  readonly instruction: string;
  readonly timeLimitSec: number;
  readonly mount: (ctx: MinigameContext) => MinigameInstance;
}

export function formatDollars(cents: number): string {
  const clamped = Math.max(0, Math.round(cents));
  const whole = clamped % 100 === 0;
  return `$${(clamped / 100).toFixed(whole ? 0 : 2)}`;
}

/** Integer bonus for completing `stepsDone` of `maxSteps`, capped at `maxBonusCents`. */
export function stepBonusCents(maxBonusCents: number, stepsDone: number, maxSteps: number): number {
  const safeMax = Math.max(1, maxSteps);
  const clamped = Math.max(0, Math.min(safeMax, stepsDone));
  if (clamped === 0 || maxBonusCents <= 0) return 0;
  if (clamped >= safeMax) return maxBonusCents;
  return Math.round((maxBonusCents * clamped) / safeMax);
}

/** Build a DOM node with optional class name and plain text without HTML string interpolation. */
export function createEl<K extends keyof HTMLElementTagNameMap>(
  doc: Document,
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = doc.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

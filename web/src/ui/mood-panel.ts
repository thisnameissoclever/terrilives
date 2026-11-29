import { createMoodHelp } from './mood-help.js';
import { illnessRow, simulationMoodRow } from './household-words.js';
import { setTextIfChanged } from './set-text-if-changed.js';
import type { IllnessStatus } from '../bridge.js';

export interface MoodPanelSource {
  selectedIndex(): number | null;
  moodSnapshotOf(entity: number): Float32Array;
  moodSummaryOf(entity: number): string[];
  /** The selected housemate's illness, or null when they are well (issue 380). */
  illnessOf?(entity: number): IllnessStatus | null;
  /** The kind label of the housemate's illness, such as "Cold", or '' when they are well. */
  illnessLabelOf?(entity: number): string;
}

export type MoodTone = 'negative' | 'neutral' | 'positive';

export interface MoodValueView {
  readonly label: string;
  readonly score: number;
  readonly percent: number;
  readonly tone: MoodTone;
}

export interface MoodletView extends MoodValueView {
  readonly key: string;
}

export interface MoodPanelView {
  readonly overall: MoodValueView;
  readonly moodlets: readonly MoodletView[];
}

export type MoodPanelState =
  | { readonly kind: 'unselected' }
  | { readonly kind: 'unavailable' }
  | { readonly kind: 'ready'; readonly view: MoodPanelView };

export interface MoodPanelSurface {
  render(state: MoodPanelState): void;
  dismissHelp?(): void;
}

interface MoodDescription {
  readonly score: number;
  readonly percent: number;
  readonly tone: MoodTone;
}

interface MoodletRow {
  readonly root: HTMLElement;
  readonly label: HTMLElement;
  readonly score: HTMLElement;
}

const MIN_SCORE = -100;
const MAX_SCORE = 100;
const NEUTRAL_PERCENT = 50;

function clampScore(score: number): number {
  return Math.min(MAX_SCORE, Math.max(MIN_SCORE, score));
}

function roundToTenth(value: number): number {
  return Math.round(value * 10) / 10;
}

function describeFiniteMood(score: number): MoodDescription {
  const boundedScore = clampScore(score);
  return {
    score: boundedScore,
    percent: roundToTenth((boundedScore - MIN_SCORE) / 2),
    tone: boundedScore < 0 ? 'negative' : boundedScore > 0 ? 'positive' : 'neutral',
  };
}

function moodletKey(label: string, occurrence: number): string {
  return `${label}\u0000${occurrence}`;
}

function formatScore(score: number): string {
  const rounded = roundToTenth(score);
  return rounded > 0 ? `+${rounded}` : String(rounded);
}

export function moodImpactText(score: number): string {
  const value = roundToTenth(score);
  const points = Math.abs(value);
  const unit = points === 1 ? 'point' : 'points';
  const effect = value < 0 ? `Subtracts ${points} ${unit} from overall mood.`
    : value > 0 ? `Adds ${points} ${unit} to overall mood.`
    : 'The mood contribution rounds to 0 points.';
  return `${effect} Overall mood ranges from -100 to +100 and affects life satisfaction over time.`;
}

export function moodPanelState(source: MoodPanelSource, selected = source.selectedIndex()): MoodPanelState {
  if (selected === null) {
    return { kind: 'unselected' };
  }

  // The bridge may return a view into WebAssembly memory. Copy it before the
  // next bridge call, which is allowed to grow memory and detach the view.
  const scores = Array.from(source.moodSnapshotOf(selected));
  // Empty is the boundary's authoritative absent result. Do not allocate the
  // aligned text half after the numeric half has already ruled the view out.
  if (scores.length === 0) {
    return { kind: 'unavailable' };
  }
  const summaries = Array.from(source.moodSummaryOf(selected));
  const illness = source.illnessOf?.(selected) ?? null;
  const illnessLabel = illness === null ? '' : source.illnessLabelOf?.(selected) ?? '';

  if (scores.length !== summaries.length) {
    return { kind: 'unavailable' };
  }

  const labels: string[] = [];
  for (const summary of summaries) {
    if (typeof summary !== 'string' || summary.trim().length === 0) {
      return { kind: 'unavailable' };
    }
    labels.push(summary.trim());
  }
  // The simulation's row for the ill housemate says only "Has a cold". The
  // Overview says how far along it is: "Cold, day 3, at its worst".
  if (illness !== null && illnessLabel !== '') {
    const row = labels.indexOf(simulationMoodRow(illnessLabel), 1);
    if (row > 0) labels[row] = illnessRow(illnessLabel, illness.daysSoFar, illness.stage);
  }

  if (scores.some((score) => !Number.isFinite(score))) {
    return { kind: 'unavailable' };
  }

  const overallDescription = describeFiniteMood(scores[0]);
  const occurrences = new Map<string, number>();
  const moodlets: MoodletView[] = [];

  for (let index = 1; index < scores.length; index += 1) {
    const label = labels[index];
    const occurrence = occurrences.get(label) ?? 0;
    occurrences.set(label, occurrence + 1);
    const description = describeFiniteMood(scores[index]);

    moodlets.push({
      key: moodletKey(label, occurrence),
      label,
      ...description,
    });
  }

  return {
    kind: 'ready',
    view: {
      overall: {
        label: labels[0],
        ...overallDescription,
      },
      moodlets,
    },
  };
}

export class MoodPanel {
  private lastRenderMs: number | null = null;
  private selected: number | null = null;

  constructor(
    private readonly source: MoodPanelSource,
    private readonly surface: MoodPanelSurface,
    private readonly refreshMs: number,
  ) {
    if (!Number.isFinite(refreshMs) || refreshMs <= 0) {
      throw new Error('Mood panel refresh interval must be a positive finite number');
    }
  }

  update(nowMs: number, force = false): boolean {
    const selected = this.source.selectedIndex();
    if (
      !force &&
      selected === this.selected &&
      this.lastRenderMs !== null &&
      nowMs - this.lastRenderMs < this.refreshMs
    ) {
      return false;
    }

    if (selected !== this.selected) this.surface.dismissHelp?.();
    this.selected = selected;
    this.surface.render(moodPanelState(this.source, selected));
    this.lastRenderMs = nowMs;
    return true;
  }
}

function createMoodletRow(doc: Document): MoodletRow {
  const root = doc.createElement('li');
  root.className = 'moodlet-row';

  const label = doc.createElement('span');
  label.className = 'moodlet-label';

  const score = doc.createElement('span');
  score.className = 'moodlet-score';
  score.setAttribute('tabindex', '0');

  root.append(label, score);
  return { root, label, score };
}

function updateMoodletRow(row: MoodletRow, moodlet: MoodletView): void {
  row.root.dataset.tone = moodlet.tone;
  row.root.setAttribute('aria-label', `${moodlet.label}: ${formatScore(moodlet.score)}`);
  setTextIfChanged(row.label, moodlet.label);
  setTextIfChanged(row.score, formatScore(moodlet.score));
  const help = moodImpactText(moodlet.score);
  row.score.setAttribute('data-help', help);
  row.score.setAttribute('aria-label', `${moodlet.label}: ${help}`);
}

function resetOverallMeter(
  overallLabel: HTMLElement,
  overallMeter: HTMLElement,
  marker: HTMLElement,
): void {
  setTextIfChanged(overallLabel, '');
  overallMeter.dataset.tone = 'neutral';
  overallMeter.removeAttribute('aria-valuenow');
  overallMeter.dataset.empty = 'true';
  marker.hidden = true;
  marker.style.width = '0%';
  overallMeter.setAttribute('aria-valuetext', 'Mood unavailable');
  marker.style.left = `${NEUTRAL_PERCENT}%`;
}

export function createMoodPanelSurface(
  doc: Document,
  empty: HTMLElement,
  content: HTMLElement,
  overallLabel: HTMLElement,
  overallMeter: HTMLElement,
  marker: HTMLElement,
  list: HTMLElement,
): MoodPanelSurface {
  const rowByKey = new Map<string, MoodletRow>();
  const help = createMoodHelp(doc, list);
  const noMoodlets = doc.createElement('li');
  noMoodlets.className = 'moodlet-empty';
  setTextIfChanged(noMoodlets, 'No active moodlets.');

  overallMeter.setAttribute('role', 'meter');
  overallMeter.setAttribute('aria-label', 'Overall mood');
  overallMeter.setAttribute('aria-valuemin', String(MIN_SCORE));
  overallMeter.setAttribute('aria-valuemax', String(MAX_SCORE));
  resetOverallMeter(overallLabel, overallMeter, marker);

  function clearRows(): void {
    help.clear();
    for (const row of rowByKey.values()) {
      row.root.remove();
    }
    rowByKey.clear();
    noMoodlets.remove();
  }

  return {
    dismissHelp: help.clear,
    render(state: MoodPanelState): void {
      if (state.kind !== 'ready') {
        clearRows();
        empty.hidden = state.kind === 'unselected';
        setTextIfChanged(empty,
          state.kind === 'unselected'
            ? ''
            : 'Mood unavailable');
        content.hidden = state.kind === 'unavailable';
        list.hidden = true;
        resetOverallMeter(overallLabel, overallMeter, marker);
        overallMeter.setAttribute('aria-valuetext', state.kind === 'unselected' ? 'No person selected' : 'Mood unavailable');
        return;
      }

      const { view } = state;
      empty.hidden = true;
      content.hidden = false;
      setTextIfChanged(overallLabel, view.overall.label);
      overallMeter.dataset.tone = view.overall.tone;
      overallMeter.dataset.empty = 'false';
      marker.hidden = false;
      overallMeter.setAttribute('aria-valuenow', String(roundToTenth(view.overall.score)));
      overallMeter.setAttribute('aria-valuetext', view.overall.label);
      marker.style.left = `${view.overall.percent}%`;
      marker.style.width = `${view.overall.percent}%`;

      noMoodlets.remove();
      const liveKeys = new Set(view.moodlets.map((moodlet) => moodlet.key));
      for (const [key, row] of rowByKey) {
        if (!liveKeys.has(key)) {
          row.root.remove();
          rowByKey.delete(key);
        }
      }

      for (let index = 0; index < view.moodlets.length; index += 1) {
        const moodlet = view.moodlets[index];
        let row = rowByKey.get(moodlet.key);
        if (row === undefined) {
          row = createMoodletRow(doc);
          rowByKey.set(moodlet.key, row);
        }
        updateMoodletRow(row, moodlet);

        const current = list.children.item(index);
        if (current !== row.root) {
          list.insertBefore(row.root, current);
        }
      }

      list.hidden = false;
      help.refresh();
      if (view.moodlets.length === 0) {
        list.append(noMoodlets);
      }
    },
  };
}

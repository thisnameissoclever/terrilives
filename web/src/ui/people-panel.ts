import { relationWord, type NeighborhoodOverview } from '../bridge.js';
import { setTextIfChanged } from './set-text-if-changed.js';
import {
  householdMembers,
  type HouseholdMember,
  type HouseholdRosterSource,
} from './household-roster.js';

export interface PeoplePanelSource extends HouseholdRosterSource {
  /** Interleaved [other SimId, feeling] pairs for one live entity. */
  relationshipsOf(entityIndex: number): Float32Array;
  /**
   * Three words per family tie: the lower SimId, the higher, and the
   * relation ([FM-save] in `docs/specs/2026-09-22-family.md`). Optional, so
   * a source written before ties existed still satisfies this.
   */
  familyTies?(): Uint32Array;
  neighborhoodOverview?(selectedSimId: number | null): NeighborhoodOverview | null;
  activeGathering?(): { readonly id: bigint } | null;
}

export type RelationshipTone = 'negative' | 'neutral' | 'positive';

/** What a tie between two SimIds says, from `who`'s side. */
export function tieBetween(
  ties: ArrayLike<number>,
  who: number,
  other: number,
): string | null {
  const [low, high] = who < other ? [who, other] : [other, who];
  for (let at = 0; at + 2 < ties.length; at += 3) {
    if (ties[at] !== low || ties[at + 1] !== high) continue;
    const stored = ties[at + 2];
    // Stored from the lower SimId's side, so the higher reads the mirror:
    // a parent one way is a child the other ([FM-tie]).
    const seen = who === low ? stored : MIRRORED[stored] ?? stored;
    return relationWord(seen);
  }
  return null;
}

const MIRRORED: Readonly<Record<number, number>> = { 1: 2, 2: 1 };

export interface RelationshipDescription {
  /** Bounded simulation value, kept for the meter's accessible value. */
  readonly feeling: number;
  /** Position on the visual track, from enemy at 0 to close friend at 100. */
  readonly percent: number;
  readonly label: string;
  readonly tone: RelationshipTone;
}

export interface PersonRelationship extends RelationshipDescription {
  readonly simId: number;
  readonly entity: number;
  readonly name: string;
  /**
   * What this person is to the selected one, in a plain word, or null when
   * they are not related ([FM-show] in `docs/specs/2026-09-22-family.md`).
   */
  readonly tie: string | null;
}

export interface PeoplePanelView {
  readonly selectedName: string;
  readonly people: readonly PersonRelationship[];
  readonly selectedSimId?: number | null;
  readonly neighborhood?: NeighborhoodOverview | null;
  readonly activeGathering?: boolean;
}

export interface PeoplePanelSurfaceOptions {
  readonly neighbors?: HTMLElement | null;
  readonly onPlanGathering?: () => void;
  readonly onViewGathering?: () => void;
}

export interface PeoplePanelSurface {
  render(view: PeoplePanelView | null): void;
}

/**
 * Turns the simulation's directional -1..=1 value into player vocabulary.
 *
 * The bands expose a first eligible Chat at neutral compatibility: its base
 * gain is 0.17, scaled by compatibility and gated by need and hygiene rules.
 * An eligible neutral chat moves a stranger to Warm. The UI does not
 * call this friendship or romance state because the simulation currently owns
 * one ordered feeling, not two relationship axes.
 */
export function describeRelationship(feeling: number): RelationshipDescription {
  const bounded = Number.isFinite(feeling)
    ? Math.max(-1, Math.min(1, feeling))
    : 0;
  const percent = Math.round((bounded + 1) * 500) / 10;

  if (bounded <= -0.6) {
    return { feeling: bounded, percent, label: 'Hostile', tone: 'negative' };
  }
  if (bounded <= -0.2) {
    return { feeling: bounded, percent, label: 'Dislikes', tone: 'negative' };
  }
  if (bounded < -0.05) {
    return { feeling: bounded, percent, label: 'Wary', tone: 'negative' };
  }
  if (bounded <= 0.05) {
    return { feeling: bounded, percent, label: 'Stranger', tone: 'neutral' };
  }
  if (bounded < 0.2) {
    return {
      feeling: bounded,
      percent,
      label: 'Warm',
      tone: 'positive',
    };
  }
  if (bounded < 0.6) {
    return { feeling: bounded, percent, label: 'Friendly', tone: 'positive' };
  }
  return {
    feeling: bounded,
    percent,
    label: 'Close',
    tone: 'positive',
  };
}

/**
 * Builds the selected person's complete live-household relationship view.
 *
 * Relationship storage is sparse. A missing pair therefore becomes Stranger,
 * while entries pointing at absent sims are ignored. Household members and
 * relationships both key on stable SimId, never the reusable ECS entity index.
 */
export function peoplePanelView(source: PeoplePanelSource): PeoplePanelView | null {
  const members = householdMembers(source);
  const selectedEntity = source.selectedIndex();
  const selected = members.find((member) => member.entity === selectedEntity);
  if (selected === undefined) return null;

  // Copy before any future bridge call. The current relationship bridge owns
  // its returned array, but preserving this boundary rule prevents a later
  // zero-copy optimisation from reviving detached-WASM-view bugs here.
  const ties = source.familyTies ? Array.from(source.familyTies()) : [];
  const pairs = Array.from(source.relationshipsOf(selected.entity));
  const feelings = new Map<number, number>();
  for (let index = 0; index + 1 < pairs.length; index += 2) {
    const simId = pairs[index];
    if (!Number.isSafeInteger(simId) || simId < 0) continue;
    feelings.set(simId, pairs[index + 1]);
  }

  const neighborhood = source.neighborhoodOverview?.(selected.simId) ?? undefined;
  return {
    selectedName: selected.name,
    people: members
      .filter((member) => member.simId !== selected.simId)
      .map((member) => relationshipFor(
        member,
        feelings.get(member.simId) ?? 0,
        // What the ROW's person is to the selected one, which is how the
        // row reads: "Bill, their parent" means Bill is the parent. Review
        // finding [F2] on PR 131 had these the other way round, and partner
        // and sibling being their own mirror hid it.
        tieBetween(ties, member.simId, selected.simId),
      )),
    ...(neighborhood !== undefined
      ? {
          selectedSimId: selected.simId,
          neighborhood,
          activeGathering: source.activeGathering?.() != null,
        }
      : {}),
  };
}

function relationshipFor(
  member: HouseholdMember,
  feeling: number,
  tie: string | null,
): PersonRelationship {
  return { ...member, ...describeRelationship(feeling), tie };
}

/** Reads and redraws relationship state at the ordinary HUD cadence. */
export class PeoplePanel {
  private lastReadMs: number | null = null;

  constructor(
    private readonly source: PeoplePanelSource,
    private readonly surface: PeoplePanelSurface,
    private readonly refreshMs: number,
  ) {
    if (!Number.isFinite(refreshMs) || refreshMs <= 0) {
      throw new Error('people panel refresh interval must be positive');
    }
  }

  update(nowMs: number, force = false): boolean {
    if (
      !force &&
      this.lastReadMs !== null &&
      nowMs - this.lastReadMs < this.refreshMs
    ) {
      return false;
    }
    this.lastReadMs = nowMs;
    this.surface.render(peoplePanelView(this.source));
    return true;
  }
}

interface RelationshipRow {
  readonly root: HTMLDivElement;
  readonly name: HTMLSpanElement;
  readonly state: HTMLSpanElement;
  readonly meter: HTMLDivElement;
  readonly marker: HTMLSpanElement;
}

interface NeighborRow {
  readonly root: HTMLDivElement;
  readonly name: HTMLSpanElement;
  readonly relationship: HTMLSpanElement;
  readonly career: HTMLSpanElement;
  readonly location: HTMLSpanElement;
  readonly habit: HTMLSpanElement;
  readonly visitButton: HTMLButtonElement;
}

/** DOM-only keyed renderer. Periodic updates reuse rows instead of churning. */
export function createPeoplePanelSurface(
  doc: Document,
  caption: HTMLElement,
  empty: HTMLElement,
  list: HTMLElement,
  options?: PeoplePanelSurfaceOptions,
): PeoplePanelSurface {
  const rows = new Map<number, RelationshipRow>();
  const neighborRows = new Map<number, NeighborRow>();
  let neighborsState: {
    readonly head: HTMLDivElement;
    readonly title: HTMLHeadingElement;
    readonly planButton: HTMLButtonElement;
    readonly list: HTMLDivElement;
    active: boolean;
  } | null = null;

  const ensureNeighborsChrome = (container: HTMLElement) => {
    if (neighborsState) return neighborsState;
    const head = doc.createElement('div');
    head.className = 'people-neighbors-head';
    const title = doc.createElement('h3');
    title.className = 'people-neighbors-title';
    title.textContent = 'Neighbors';
    const planButton = doc.createElement('button');
    planButton.type = 'button';
    planButton.className = 'hud-button people-neighbors-plan';
    planButton.addEventListener('click', () => {
      if (neighborsState?.active) options?.onViewGathering?.();
      else options?.onPlanGathering?.();
    });
    head.append(title, planButton);
    const neighborList = doc.createElement('div');
    neighborList.className = 'people-neighbors-list';
    container.replaceChildren(head, neighborList);
    neighborsState = { head, title, planButton, list: neighborList, active: false };
    return neighborsState;
  };

  return {
    render(view) {
      setTextIfChanged(caption, view === null ? 'People' : `How ${view.selectedName} feels`);
      empty.hidden = view !== null && view.people.length > 0;
      setTextIfChanged(empty,
        view === null
          ? 'Select a person to see how they feel about the household.'
          : 'There is nobody else in the household.');
      list.hidden = view === null || view.people.length === 0;

      const people = view?.people ?? [];
      const present = new Set(people.map((person) => person.simId));
      for (const [simId, row] of rows) {
        if (present.has(simId)) continue;
        row.root.remove();
        rows.delete(simId);
      }

      for (const [index, person] of people.entries()) {
        let row = rows.get(person.simId);
        if (row === undefined) {
          row = buildRelationshipRow(doc);
          rows.set(person.simId, row);
        }

        row.root.dataset.tone = person.tone;
        // [FM-show]: the tie beside the name, so the row reads as who they
        // are as well as how they are getting on.
        setTextIfChanged(row.name, person.tie === null
          ? person.name
          : `${person.name}, their ${person.tie}`);
        setTextIfChanged(row.state, person.label);
        row.meter.setAttribute(
          'aria-label',
          `${view?.selectedName ?? ''}'s feeling about ${person.name}`,
        );
        row.meter.setAttribute('aria-valuemin', '-1');
        row.meter.setAttribute('aria-valuemax', '1');
        row.meter.setAttribute(
          'aria-valuenow',
          String(Math.round(person.feeling * 1000) / 1000),
        );
        row.meter.setAttribute('aria-valuetext', person.label);
        row.marker.style.left = `${person.percent}%`;

        const current = list.children.item(index);
        if (current !== row.root) list.insertBefore(row.root, current);
      }

      const neighborsContainer = options?.neighbors;
      if (!neighborsContainer) return;
      const hood = view?.neighborhood ?? null;
      const showNeighbors = hood !== null && hood.neighbors.length > 0;
      neighborsContainer.hidden = !showNeighbors;
      if (!showNeighbors || !hood) return;

      const chrome = ensureNeighborsChrome(neighborsContainer);
      chrome.active = view?.activeGathering === true;
      setTextIfChanged(chrome.title, 'Neighbors');
      setTextIfChanged(
        chrome.planButton,
        chrome.active ? 'View get-together' : 'Plan get-together',
      );
      const presentNeighbors = new Set(hood.neighbors.map((n) => n.simId));
      for (const [simId, nRow] of neighborRows) {
        if (presentNeighbors.has(simId)) continue;
        nRow.root.remove();
        neighborRows.delete(simId);
      }
      for (const [index, neighbor] of hood.neighbors.entries()) {
        let nRow = neighborRows.get(neighbor.simId);
        if (nRow === undefined) {
          nRow = buildNeighborRow(doc, () => options?.onViewGathering?.());
          neighborRows.set(neighbor.simId, nRow);
        }
        setTextIfChanged(nRow.name, neighbor.name);
        const relLabel = neighbor.metByHousehold
          ? describeRelationship(neighbor.feelingWithSelected).label
          : 'Not yet met';
        setTextIfChanged(nRow.relationship, relLabel);
        const shiftSuffix = neighbor.shiftSummary ? ` · ${neighbor.shiftSummary}` : '';
        setTextIfChanged(
          nRow.career,
          `${neighbor.careerTitle || 'Unemployed'}${shiftSuffix}`,
        );
        setTextIfChanged(
          nRow.location,
          neighbor.locationKind === 'home'
            ? `At home · ${neighbor.homeLotName}`
            : `${neighbor.locationLabel} · ${neighbor.homeLotName}`,
        );
        nRow.habit.hidden = !neighbor.habitLabel;
        setTextIfChanged(nRow.habit, neighbor.habitLabel ? `Habit: ${neighbor.habitLabel}` : '');
        nRow.visitButton.hidden = neighbor.locationKind !== 'visiting';
        const current = chrome.list.children.item(index);
        if (current !== nRow.root) chrome.list.insertBefore(nRow.root, current);
      }
    },
  };
}

function buildNeighborRow(doc: Document, onViewGathering: () => void): NeighborRow {
  const root = doc.createElement('div');
  root.className = 'neighbor-row';

  const top = doc.createElement('div');
  top.className = 'neighbor-row-top';
  const name = doc.createElement('span');
  name.className = 'neighbor-name';
  const relationship = doc.createElement('span');
  relationship.className = 'relationship-state';
  top.append(name, relationship);

  const career = doc.createElement('span');
  career.className = 'neighbor-meta';
  const location = doc.createElement('span');
  location.className = 'neighbor-location';
  const habit = doc.createElement('span');
  habit.className = 'neighbor-meta';
  habit.hidden = true;

  const visitButton = doc.createElement('button');
  visitButton.type = 'button';
  visitButton.className = 'hud-button neighbor-visit-btn';
  visitButton.textContent = 'View get-together';
  visitButton.hidden = true;
  visitButton.addEventListener('click', () => onViewGathering());

  root.append(top, career, location, habit, visitButton);
  return { root, name, relationship, career, location, habit, visitButton };
}

function buildRelationshipRow(doc: Document): RelationshipRow {
  const root = doc.createElement('div');
  root.className = 'relationship-row';

  const heading = doc.createElement('div');
  heading.className = 'relationship-heading';
  const name = doc.createElement('span');
  name.className = 'relationship-name';
  const state = doc.createElement('span');
  state.className = 'relationship-state';
  heading.appendChild(name);
  heading.appendChild(state);

  const meter = doc.createElement('div');
  meter.className = 'relationship-track';
  meter.setAttribute('role', 'meter');
  const marker = doc.createElement('span');
  marker.className = 'relationship-marker';
  marker.setAttribute('aria-hidden', 'true');
  meter.appendChild(marker);

  root.appendChild(heading);
  root.appendChild(meter);
  return { root, name, state, meter, marker };
}

import type { SickDayStatus } from '../bridge.js';
import { emptyDeadlyNeeds, rosterLabel } from './household-words.js';
import { dangerIcon, thermometerIcon } from './status-icons.js';

export interface HouseholdRosterSource {
  readonly count: number;
  ids(): Uint32Array;
  simIds(): Uint32Array;
  simName(entityIndex: number): string;
  isVisitor?(entityIndex: number): boolean;
  deathWarning?(entityIndex: number): string;
  /** The kind label of a housemate's illness, such as "Cold", or '' when they are well (issue 380). */
  illnessLabelOf?(entityIndex: number): string;
  /** The housemate's sick day, or null with none (illness slice 2). */
  sickDayOf?(entityIndex: number): SickDayStatus | null;
  /** The need levels in `needNames` order; read only to name the empty needs behind a death warning. */
  needsOf?(entityIndex: number): ArrayLike<number>;
  needNames?(): readonly string[];
  selectedIndex(): number | null;
  select(entityIndex: number): boolean;
}

export interface HouseholdMember {
  /** Stable authored identity used to keep a button attached across loads. */
  readonly simId: number;
  /** Current ECS entity index used only when a selection command is sent. */
  readonly entity: number;
  readonly name: string;
  /** The simulation's death warning sentence, present only while it is true. */
  readonly warning?: string;
  /**
   * The empty hunger or energy behind `warning`, lower case. Absent when the
   * levels no longer agree with the warning, and then only the sentence is known.
   */
  readonly emptyNeeds?: readonly string[];
  /** The kind label of the housemate's illness, present only while they are ill. */
  readonly illness?: string;
  /** True while their open shift is a sick day: kept home, or on the way to work before a minute worked. */
  readonly sickDay?: true;
}

export interface HouseholdRosterSurface {
  render(
    members: readonly HouseholdMember[],
    selectedSimId: number | null,
    onSelect: (simId: number) => void,
  ): void;
}

/**
 * Reads the authored household from the live render rows.
 *
 * The typed arrays are copied before any string crosses the WebAssembly
 * boundary. A string return may grow linear memory and detach earlier views;
 * walking a detached `ids` view is a delightful way to lose every person
 * after the first one.
 */
export function householdMembers(source: HouseholdRosterSource): HouseholdMember[] {
  const count = source.count;
  const ids = Array.from(source.ids().subarray(0, count));
  const simIds = Array.from(source.simIds().subarray(0, count));
  const members: HouseholdMember[] = [];

  for (let row = 0; row < Math.min(count, ids.length, simIds.length); row++) {
    const entity = ids[row];
    const simId = simIds[row];
    if (simId === 0xffff_ffff) continue;
    if (source.isVisitor?.(entity) === true) continue;
    const name = source.simName(entity);
    if (name === '') continue;
    const warning = source.deathWarning?.(entity);
    const illness = source.illnessLabelOf?.(entity);
    const sickDay = source.sickDayOf?.(entity)?.state === 'home';
    const emptyNeeds = warning ? emptyNeedsOf(source, entity) : [];
    members.push({
      simId,
      entity,
      name,
      ...(warning ? { warning } : {}),
      ...(emptyNeeds.length > 0 ? { emptyNeeds } : {}),
      ...(illness ? { illness } : {}),
      ...(sickDay ? { sickDay: true as const } : {}),
    });
  }

  members.sort((left, right) => left.simId - right.simId);
  return members;
}

/** The empty deadly needs behind a warning; the levels are copied before the next bridge call can detach them. */
function emptyNeedsOf(source: HouseholdRosterSource, entity: number): string[] {
  if (source.needsOf === undefined || source.needNames === undefined) return [];
  const levels = Array.from(source.needsOf(entity));
  return emptyDeadlyNeeds(levels, source.needNames());
}

/** Renders the household at HUD cadence and sends selection through commands. */
export class HouseholdRoster {
  private lastReadMs: number | null = null;

  constructor(
    private readonly source: HouseholdRosterSource,
    private readonly surface: HouseholdRosterSurface,
    private readonly refreshMs: number,
    private readonly onSelectionFailed: () => void = () => {},
    private readonly onSelectionStaged: () => void = () => {},
  ) {
    if (!Number.isFinite(refreshMs) || refreshMs <= 0) {
      throw new Error('household roster refresh interval must be positive');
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

    const members = householdMembers(this.source);
    const selectedEntity = this.source.selectedIndex();
    const selectedSimId =
      members.find((member) => member.entity === selectedEntity)?.simId ?? null;
    this.surface.render(members, selectedSimId, (simId) => this.select(simId));
    return true;
  }

  private select(simId: number): void {
    // Resolve the stable identity against the live world at click time.
    // Loading swaps the world and may replace every entity index between a
    // button being drawn and being pressed.
    const member = householdMembers(this.source).find(
      (candidate) => candidate.simId === simId,
    );
    if (member === undefined || !this.source.select(member.entity)) {
      this.onSelectionFailed();
      return;
    }
    this.onSelectionStaged();
  }
}

/**
 * A button shows the housemate's name and nothing else but its marks: a
 * warning triangle when they are in danger, then a thermometer when they are
 * ill, both when both hold. The sentence for either lives in the tooltip and
 * the accessible name, never in place of the name.
 */
function drawMember(
  doc: Document,
  button: HTMLButtonElement,
  member: HouseholdMember,
  drawn: Map<number, string>,
): void {
  const inDanger = Boolean(member.warning);
  const marks = `${inDanger ? 'danger' : ''}+${member.illness ?? ''}`;
  const label = rosterLabel(member.name, inDanger, member.illness ?? null);
  // An outside change to the text is put right, as it always was.
  if (drawn.get(member.simId) !== marks || button.textContent !== member.name) {
    button.textContent = member.name;
    if (inDanger) button.append(dangerIcon(doc, 'household-member-mark household-member-danger'));
    if (member.illness) button.append(thermometerIcon(doc, 'household-member-mark household-member-thermometer'));
    drawn.set(member.simId, marks);
  }
  if (label === null) {
    button.removeAttribute('aria-label');
    button.removeAttribute('title');
  } else {
    button.setAttribute('aria-label', label);
    button.setAttribute('title', label);
  }
  button.setAttribute('data-death-warning', String(inDanger));
  button.setAttribute('data-illness', String(Boolean(member.illness)));
}

/**
 * The DOM-only half. Buttons are keyed by stable SimId, so periodic redraws
 * update their state without stealing keyboard focus.
 */
export function createHouseholdRosterSurface(
  doc: Document,
  root: HTMLElement,
): HouseholdRosterSurface {
  const buttons = new Map<number, HTMLButtonElement>();
  /** What each button shows beyond its name, so a redraw touches the DOM only when it changes. */
  const drawn = new Map<number, string>();
  let select: ((simId: number) => void) | null = null;

  return {
    render(members, selectedSimId, onSelect) {
      select = onSelect;
      const present = new Set(members.map((member) => member.simId));

      for (const [simId, button] of buttons) {
        if (present.has(simId)) continue;
        button.remove();
        buttons.delete(simId);
        drawn.delete(simId);
      }

      for (const [index, member] of members.entries()) {
        let button = buttons.get(member.simId);
        if (button === undefined) {
          button = doc.createElement('button');
          button.type = 'button';
          button.className = 'household-member';
          button.setAttribute('data-sim-id', String(member.simId));
          button.addEventListener('click', () => select?.(member.simId));
          buttons.set(member.simId, button);
        }
        drawMember(doc, button, member, drawn);
        button.setAttribute(
          'aria-pressed',
          String(member.simId === selectedSimId),
        );
        // Leave a correctly positioned node alone. Moving the focused button
        // on every HUD refresh risks blurring it in browsers even though the
        // node object survives. A changed roster still moves only the rows
        // whose actual DOM position disagrees with stable SimId order.
        const current = root.children.item(index);
        if (current !== button) root.insertBefore(button, current);
      }
    },
  };
}

/** One roster render, shown by several surfaces: the buttons, the warning box and the dock's status. */
export function composeRosterSurfaces(...surfaces: readonly HouseholdRosterSurface[]): HouseholdRosterSurface {
  return {
    render(members, selectedSimId, onSelect) {
      for (const surface of surfaces) surface.render(members, selectedSimId, onSelect);
    },
  };
}

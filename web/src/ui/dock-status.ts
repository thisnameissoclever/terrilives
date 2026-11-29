import type { HouseholdMember, HouseholdRosterSurface } from './household-roster.js';
import {
  CLOSE_WARNINGS,
  CLOSE_WARNINGS_MARK,
  WARNING_HEADING,
  criticalWithout,
  dangerStatus,
  emptyNeedsSentence,
  illnessStatus,
  selectWarningLabel,
  warningRow,
} from './household-words.js';
import { chevronIcon, dangerIcon, thermometerIcon } from './status-icons.js';

/** The nodes the dock's household status owns. */
export interface DockStatusElements {
  /** The warning box above the dock. */
  readonly alert: HTMLElement;
  /** Illness status after the activity: a thermometer and "Ill: cold". */
  readonly illness: HTMLElement;
  /** Danger status after the illness: a triangle and "Will die if hunger stays empty". */
  readonly danger: HTMLElement;
  /** The critical needs, which now leave out an empty need the warning names. */
  readonly critical: HTMLElement;
  /** The roster's buttons, where focus goes when the warning box closes. */
  readonly roster: HTMLElement;
}

/** The warning rows a housemate contributes, or null when they are not in danger. */
interface WarningRow {
  readonly simId: number;
  readonly name: string;
  /** The simulation's sentence, which a lone warning shows whole. */
  readonly sentence: string;
  /** The row's words when several are listed: "Name: need", or the whole sentence when the needs are unknown. */
  readonly detail: string;
  /** The sentence a pressable row's accessible name carries. */
  readonly spoken: string;
}

function warningRows(members: readonly HouseholdMember[]): WarningRow[] {
  const rows: WarningRow[] = [];
  for (const member of members) {
    if (!member.warning) continue;
    const needs = member.emptyNeeds ?? [];
    rows.push({
      simId: member.simId,
      name: member.name,
      sentence: member.warning,
      detail: needs.length > 0 ? warningRow(member.name, needs) : member.warning,
      spoken: needs.length > 0 ? emptyNeedsSentence(member.name, needs) : member.warning,
    });
  }
  return rows;
}

/**
 * The dock's household status: the warning box above the dock, and the
 * illness, danger and critical statuses on the selected housemate's
 * activity line. One owner for all of them, because they say one thing in
 * different places: while the box is open it names an empty need, so the
 * line leaves that need out of "Critical" and shows no danger status; once
 * the player closes the box, the danger status names the need instead.
 *
 * The box stays closed until the set of warnings changes: a housemate
 * entering or leaving danger, or a different need running empty. The closed
 * state is not saved, so a load shows the box again.
 *
 * It renders at the roster's cadence and rebuilds DOM only when what it
 * shows changes, because the box is a live region with focusable rows: a
 * rebuild every refresh would take focus away and announce it again.
 */
export class DockStatus implements HouseholdRosterSurface {
  private members: readonly HouseholdMember[] = [];
  private selectedSimId: number | null = null;
  private select: (simId: number) => void = () => {};
  /** The set of warnings the player closed the box on, or null while it is not closed. */
  private closedOn: string | null = null;
  private boxKey = '';
  private illnessKey = '';
  private dangerKey = '';
  private critical: readonly string[] = [];
  private criticalText = '';
  /** The empty needs behind the selected housemate's own warning, which "Critical" leaves out. */
  private ownNeeds: readonly string[] = [];

  constructor(
    private readonly doc: Document,
    private readonly elements: DockStatusElements,
  ) {}

  render(
    members: readonly HouseholdMember[],
    selectedSimId: number | null,
    onSelect: (simId: number) => void,
  ): void {
    this.members = members;
    this.selectedSimId = selectedSimId;
    this.select = onSelect;
    this.apply();
  }

  /** The need names the dock's own meters call critical, such as "Hunger", at the need bars' cadence. */
  setCritical(names: readonly string[]): void {
    this.critical = names;
    this.showCritical();
  }

  /** Closes the box until the set of warnings changes. */
  closeBox(): void {
    const key = this.warnedKey();
    if (key === '') return;
    this.closedOn = key;
    this.apply();
    // A focused close button is removed with the box; focus goes to the selected housemate.
    const buttons = Array.from(this.elements.roster.querySelectorAll<HTMLElement>('.household-member'));
    (buttons.find((button) => button.getAttribute('aria-pressed') === 'true') ?? buttons[0])?.focus();
  }

  private warnedKey(): string {
    return warningRows(this.members).map((row) => `${row.simId}:${row.sentence}`).join('|');
  }

  private apply(): void {
    const key = this.warnedKey();
    if (key === '' || (this.closedOn !== null && this.closedOn !== key)) this.closedOn = null;
    const open = key !== '' && this.closedOn === null;
    const own = this.members.find((member) => member.simId === this.selectedSimId);
    this.showBox(open);
    this.showIllness(own?.illness ?? null);
    const ownNeeds = own?.warning ? own.emptyNeeds ?? [] : [];
    this.showDanger(!open && ownNeeds.length > 0 ? ownNeeds : []);
    this.ownNeeds = ownNeeds;
    this.showCritical();
  }

  private showBox(open: boolean): void {
    const rows = open ? warningRows(this.members) : [];
    const key = open ? `${rows.map((row) => `${row.simId}:${row.detail}`).join('|')}#${this.selectedSimId}` : '';
    if (key === this.boxKey) return;
    this.boxKey = key;
    const { alert } = this.elements;
    if (!open) {
      alert.replaceChildren();
    } else {
      const several = rows.length > 1;
      const parts: Node[] = [];
      if (several) parts.push(this.element('span', 'dock-alert-heading', WARNING_HEADING));
      for (const row of rows) parts.push(this.rowNode(row, several));
      parts.push(this.closeButton());
      alert.replaceChildren(...parts);
    }
  }

  /**
   * One warning: a triangle and the whole sentence. Several: a triangle and
   * "Name: need". The selected housemate's row is plain text, because
   * pressing it would do nothing; the others are buttons that select who
   * they name, with a chevron after the last word so a wrapped sentence
   * keeps it beside the text.
   */
  private rowNode(row: WarningRow, several: boolean): Node {
    const current = row.simId === this.selectedSimId;
    const line = this.element(current ? 'span' : 'button', 'dock-alert-line');
    if (!current) {
      line.setAttribute('type', 'button');
      line.setAttribute('aria-label', selectWarningLabel(row.name, several ? row.spoken : row.sentence));
      line.addEventListener('click', () => this.select(row.simId));
    }
    const text = this.element('span', 'dock-alert-text');
    const words = several ? row.detail : row.sentence;
    if (current) {
      text.textContent = words;
    } else {
      const cut = words.lastIndexOf(' ') + 1;
      const last = this.element('span', 'dock-alert-last', words.slice(cut));
      last.append(chevronIcon(this.doc, 'dock-alert-chevron'));
      text.append(this.doc.createTextNode(words.slice(0, cut)), last);
    }
    line.append(dangerIcon(this.doc, 'dock-alert-mark'), text);
    return line;
  }

  private closeButton(): Node {
    const button = this.element('button', 'dock-alert-close', CLOSE_WARNINGS_MARK);
    button.setAttribute('type', 'button');
    button.setAttribute('aria-label', CLOSE_WARNINGS);
    button.addEventListener('click', () => this.closeBox());
    return button;
  }

  private showIllness(label: string | null): void {
    const key = label ?? '';
    if (key === this.illnessKey) return;
    this.illnessKey = key;
    const { illness } = this.elements;
    illness.hidden = label === null;
    if (label === null) {
      illness.replaceChildren();
      return;
    }
    illness.replaceChildren(thermometerIcon(this.doc, 'dock-illness-mark'), this.doc.createTextNode(illnessStatus(label)));
  }

  private showDanger(needs: readonly string[]): void {
    const key = needs.join(',');
    if (key === this.dangerKey) return;
    this.dangerKey = key;
    const { danger } = this.elements;
    danger.hidden = needs.length === 0;
    if (needs.length === 0) {
      danger.replaceChildren();
      return;
    }
    danger.replaceChildren(dangerIcon(this.doc, 'dock-danger-mark'), this.doc.createTextNode(dangerStatus(needs)));
  }

  private showCritical(): void {
    const names = criticalWithout(this.critical, this.ownNeeds);
    const text = names.length > 0 ? `Critical: ${names.join(', ')}` : '';
    if (text === this.criticalText) return;
    this.criticalText = text;
    const { critical } = this.elements;
    critical.textContent = text;
    critical.title = text;
  }

  private element(tag: string, className: string, text?: string): HTMLElement {
    const node = this.doc.createElement(tag);
    node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }
}

import type { HouseholdMember, HouseholdRosterSurface } from './household-roster.js';
import {
  CLOSE_WARNINGS,
  CLOSE_WARNINGS_MARK,
  WARNING_HEADING,
  criticalWithout,
  dangerStatus,
  emptyNeedsSentence,
  illnessStatus,
  selectWarningHint,
  warningAnnouncement,
  warningRow,
} from './household-words.js';
import { SICK_DAY_STATUS } from './sick-day-words.js';
import { chevronIcon, dangerIcon, thermometerIcon } from './status-icons.js';

/** The nodes the dock's household status owns. */
export interface DockStatusElements {
  /** The warning box above the dock. */
  readonly alert: HTMLElement;
  /**
   * A polite live region out of sight. It carries the announcement, so the
   * box itself, which is rebuilt whenever the selection changes, is not a
   * live region and a screen reader hears the warnings only when they change.
   */
  readonly announcement: HTMLElement;
  /** Illness status after the activity: a thermometer and "Ill: cold". */
  readonly illness: HTMLElement;
  /** "Sick day" after the illness, while the housemate's open shift is a sick day (illness slice 2). */
  readonly sickDay: HTMLElement;
  /** Danger status after the illness: a triangle and "Will die if hunger stays empty". */
  readonly danger: HTMLElement;
  /** The critical needs, which now leave out an empty need the warning names. */
  readonly critical: HTMLElement;
  /** The roster's buttons, where focus goes when the warning box closes or a row is pressed. */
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
  /** The sentence a pressable row's description carries. */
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

/** Where focus was inside the box before a rebuild: its close button, or the row of a housemate. */
type BoxFocus = 'close' | number;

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
 * state is not saved, and a load or a new game clears it, so the box shows
 * again in a world that starts fresh.
 *
 * It renders at the roster's cadence and rebuilds DOM only when what it
 * shows changes, because the box has focusable rows: a rebuild every refresh
 * would take focus away. A rebuild while focus is inside the box puts focus
 * back on the same row or close button, or on the roster when that one is
 * gone. The announcement is separate and changes only with the set of
 * warnings.
 */
export class DockStatus implements HouseholdRosterSurface {
  private members: readonly HouseholdMember[] = [];
  private selectedSimId: number | null = null;
  private select: (simId: number) => void = () => {};
  /** The set of warnings the player closed the box on, or null while it is not closed. */
  private closedOn: string | null = null;
  /** The set of warnings last announced, or '' while there are none. */
  private announcedKey = '';
  /** What the box last drew; null after a load, so the next render rebuilds it whatever it shows. */
  private boxKey: string | null = '';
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
    this.focusRoster(null);
  }

  /** A load or a new game starts fresh: the box shows again whatever it was closed on. */
  resetAfterLoad(): void {
    this.closedOn = null;
    this.announcedKey = '';
    this.boxKey = null;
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
    this.announce(open, key);
    this.showIllness(own?.illness ?? null);
    this.showSickDay(own?.sickDay === true);
    const ownNeeds = own?.warning ? own.emptyNeeds ?? [] : [];
    this.showDanger(!open && ownNeeds.length > 0 ? ownNeeds : []);
    this.ownNeeds = ownNeeds;
    this.showCritical();
  }

  /**
   * Says the warnings once when the set changes while the box is open, and
   * goes quiet when there are none. A new selection rebuilds the box but
   * says nothing.
   */
  private announce(open: boolean, key: string): void {
    const { announcement } = this.elements;
    if (key === '') {
      this.announcedKey = '';
      if (announcement.textContent !== '') announcement.textContent = '';
      return;
    }
    if (!open || key === this.announcedKey) return;
    this.announcedKey = key;
    const rows = warningRows(this.members);
    announcement.textContent = warningAnnouncement(rows.map((row) => row.sentence), rows.map((row) => row.detail));
  }

  private showBox(open: boolean): void {
    const rows = open ? warningRows(this.members) : [];
    const key = open ? `${rows.map((row) => `${row.simId}:${row.detail}`).join('|')}#${this.selectedSimId}` : '';
    if (key === this.boxKey) return;
    this.boxKey = key;
    const { alert } = this.elements;
    const focus = this.focusInBox();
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
    if (focus !== null) this.restoreFocus(focus);
  }

  /** Where focus is inside the box, so a rebuild can put it back. */
  private focusInBox(): BoxFocus | null {
    const active = this.doc.activeElement as HTMLElement | null;
    if (active === null || !this.elements.alert.contains(active)) return null;
    if (active.className === 'dock-alert-close') return 'close';
    const simId = active.getAttribute('data-sim-id');
    return simId === null ? null : Number(simId);
  }

  /** The same row or close button if it still exists, else the roster. */
  private restoreFocus(focus: BoxFocus): void {
    const { alert } = this.elements;
    const target = focus === 'close'
      ? alert.querySelector<HTMLElement>('.dock-alert-close')
      : alert.querySelector<HTMLElement>(`button[data-sim-id="${focus}"]`);
    if (target !== null) target.focus();
    else this.focusRoster(null);
  }

  /** Focus on a housemate's roster button, or on the selected one when none is named or found. */
  private focusRoster(simId: number | null): void {
    const buttons = Array.from(this.elements.roster.querySelectorAll<HTMLElement>('.household-member'));
    const named = simId === null ? undefined : buttons.find((button) => button.getAttribute('data-sim-id') === String(simId));
    (named ?? buttons.find((button) => button.getAttribute('aria-pressed') === 'true') ?? buttons[0])?.focus();
  }

  /**
   * One warning: a triangle and the whole sentence. Several: a triangle and
   * "Name: need". The selected housemate's row is plain text, because
   * pressing it would do nothing; the others are buttons that select who
   * they name, with a chevron after the last word so a wrapped sentence
   * keeps it beside the text. A button's name is its visible words; what it
   * does, and the full sentence when the words are short, is its description.
   */
  private rowNode(row: WarningRow, several: boolean): Node {
    const current = row.simId === this.selectedSimId;
    const line = this.element(current ? 'span' : 'button', 'dock-alert-line');
    const text = this.element('span', 'dock-alert-text');
    const words = several ? row.detail : row.sentence;
    if (current) {
      text.textContent = words;
    } else {
      line.setAttribute('type', 'button');
      line.setAttribute('data-sim-id', String(row.simId));
      line.addEventListener('click', () => {
        this.select(row.simId);
        // The row is replaced by a plain one once they are selected, so focus goes to their roster button.
        this.focusRoster(row.simId);
      });
      const cut = words.lastIndexOf(' ') + 1;
      const last = this.element('span', 'dock-alert-last', words.slice(cut));
      last.append(chevronIcon(this.doc, 'dock-alert-chevron'));
      text.append(this.doc.createTextNode(words.slice(0, cut)), last);
    }
    line.append(dangerIcon(this.doc, 'dock-alert-mark'), text);
    if (!current) {
      const hint = this.element('span', 'dock-alert-hint', selectWarningHint(row.name, several ? row.spoken : null));
      hint.id = `dock-alert-hint-${row.simId}`;
      hint.hidden = true;
      line.setAttribute('aria-describedby', hint.id);
      line.append(hint);
    }
    return line;
  }

  /** The close button's name is "Close warnings"; its visible "×" is hidden from a screen reader. */
  private closeButton(): Node {
    const button = this.element('button', 'dock-alert-close');
    const mark = this.element('span', 'dock-alert-close-mark', CLOSE_WARNINGS_MARK);
    mark.setAttribute('aria-hidden', 'true');
    button.append(mark);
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

  private showSickDay(on: boolean): void {
    const { sickDay } = this.elements;
    sickDay.hidden = !on;
    if (on && sickDay.textContent !== SICK_DAY_STATUS) sickDay.textContent = SICK_DAY_STATUS;
    if (!on && sickDay.textContent !== '') sickDay.textContent = '';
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

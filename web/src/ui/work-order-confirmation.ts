import { runNodes } from './sick-day-nodes.js';
import { runsText, type Runs, type SickDayOrderLines } from './sick-day-words.js';
export interface WorkConflictPerson {
  entity: number; name: string; phase: string; remainingMinutes: number; totalMinutes: number;
  /** Illness slice 2: this worker is on a sick day, so the dialog gives their Cancel and Proceed lines. */
  sickDay?: SickDayOrderLines;
}
export interface WorkConflict {token: string; people: WorkConflictPerson[]}
export interface WorkConflictSource {
  workConflictsOf(participants: readonly number[]): WorkConflict;
  /** The sick-day lines for a worker on a sick day, or null; `label` is the pending order's own label. */
  sickDayLines?(entity: number, label: string | null): SickDayOrderLines | null;
}
export interface WorkConflictView {show(conflict: WorkConflict): void; close(): void; returnFocus(): void; rejected?(): void}
const DELAYS = 'This order delays or interrupts work.';
const PAY_RULE = 'Pay and shift rewards depend on time worked.';
const RULES = 'After two missed hours, performance loses ten points per further hour. Missing the entire shift gives zero pay and a zero shift score. Work can resume before the original shift ends; the shift will not be extended.';
const hoursLine = (person: WorkConflictPerson): string => {
  const hours = (minutes: number): string => Number((minutes / 60).toFixed(2)).toString();
  return `${person.name}: ${hours(person.remainingMinutes)} of ${hours(person.totalMinutes)} shift hours remaining.`;
};
/** `Casey`, `Casey and Sam`, `Casey, Sam, and Ada`. */
const nameList = (names: readonly string[]): string => names.length <= 2
  ? names.join(' and ') : `${names.slice(0, -1).join(', ')}, and ${names[names.length - 1]}`;
/**
 * The dialog's message as parts, so a sick day's figures can be semibold. A
 * worker on a sick day gets their own Cancel and Proceed lines and none of the
 * shipped hours or rule sentences, which are not true of them; the rules are
 * scoped by name to the workers who are not on a sick day. With nobody on a
 * sick day the message is the shipped one, unchanged.
 */
export function formatWorkConflictRuns(conflict: WorkConflict): Runs {
  const sick = conflict.people.filter(person => person.sickDay !== undefined);
  const well = conflict.people.filter(person => person.sickDay === undefined);
  if (sick.length === 0) {
    return [`${well.map(hoursLine).join('\n')}\n\n${DELAYS} ${PAY_RULE} ${RULES}`];
  }
  const paragraphs: Runs[] = [];
  if (well.length > 0) paragraphs.push([well.map(hoursLine).join('\n')]);
  paragraphs.push([DELAYS]);
  if (well.length > 0) {
    paragraphs.push([`For ${nameList(well.map(person => person.name))}: ${PAY_RULE.charAt(0).toLowerCase()}${PAY_RULE.slice(1)} ${RULES}`]);
  }
  for (const person of sick) {
    if (person.sickDay!.cancel !== null) paragraphs.push(person.sickDay!.cancel);
    paragraphs.push(person.sickDay!.proceed);
  }
  return paragraphs.flatMap((paragraph, index) => (index === 0 ? paragraph : ['\n\n', ...paragraph]));
}
/** The dialog's parts the game draws a conflict into. */
export interface WorkConflictDialogElements { readonly dialog: HTMLDialogElement; readonly message: HTMLElement }

/**
 * Draws the conflict into the dialog: the message's parts as text and semibold figures (a figure is
 * set by its run, never by markup in a name), then opens it modally with focus on its heading.
 */
export function showWorkConflictDialog(doc: Document, elements: WorkConflictDialogElements, conflict: WorkConflict): void {
  elements.message.replaceChildren(...runNodes(doc, formatWorkConflictRuns(conflict)));
  elements.dialog.showModal();
  elements.dialog.querySelector<HTMLElement>('h2')?.focus();
}

export function formatWorkConflict(conflict: WorkConflict): string {
  return runsText(formatWorkConflictRuns(conflict));
}
/** Hold a single submission outside the simulation until the player decides. */
export class WorkOrderConfirmation {
  private pending: {token: string; submit: (approval?: string) => boolean} | null = null;
  constructor(private readonly source: WorkConflictSource,
    private readonly pause: {suspend(owner: string): void; resume(owner: string): void},
    private readonly view: WorkConflictView) {}
  /** `label` is the pending order's own label, which a worker on a sick day sees named in the dialog. */
  request(participants: readonly number[], submit: (approval?: string) => boolean, label: string | null = null): boolean {
    if (this.pending) return false;
    const conflict = this.source.workConflictsOf(participants);
    if (conflict.people.length === 0) return submit();
    this.pending = {token: conflict.token, submit};
    this.pause.suspend('work-order');
    this.view.show({...conflict, people: conflict.people.map(person => {
      const sickDay = this.source.sickDayLines?.(person.entity, label) ?? null;
      return sickDay === null ? person : {...person, sickDay};
    })});
    return true;
  }
  proceed(): void {
    const pending = this.pending;
    if (!pending) return;
    this.pending = null;
    try { if (!pending.submit(pending.token)) this.view.rejected?.(); } finally { this.finish(); }
  }
  cancel(): void {
    if (!this.pending) return;
    this.pending = null;
    this.finish();
  }
  private finish(): void {
    this.view.close();
    this.pause.resume('work-order');
    this.view.returnFocus();
  }
}

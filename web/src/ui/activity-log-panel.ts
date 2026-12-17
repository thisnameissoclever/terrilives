/**
 * The activity log panel ([AL-panel] in docs/specs/2026-10-18-activity-log.md):
 * a `Log` toggle at the top right opens a non-modal right-side panel with
 * seven filter toggles, an Only checkbox naming the selected housemate, and
 * the newest 200 visible lines, 200 more per Show earlier entries. The log
 * shows the whole household unless Only is ticked.
 *
 * The store fills every frame whether or not the panel is open. While the
 * panel is closed, `update` returns at once: no text, no DOM, no
 * allocation. While it is open, only new records are composed and only new
 * or merged lines touch the DOM, and the frame's work never reads layout:
 * the view learns its scroll position and the dock's height after layout,
 * from scroll events and a ResizeObserver ([AL-perf]). Filter choices last
 * for the page session, across Loads.
 */

import {
  type ComposeContext, DEFAULT_FILTERS, FILTER_ORDER, LogLines, type LogLine, type TopicNames, type LogContent, lineContent,
} from './activity-log-compose.js';
import { ACTIVITY_LOG_CAPACITY, type ActivityLogStore } from './activity-log-store.js';
import { PANEL_WORDS, SOMEONE_IN_SENTENCE, onlyNamed } from './activity-log-words.js';
import { clearanceAboveDock } from './dock-clearance.js';
import type { HouseholdRosterSurface } from './household-roster.js';
import { setTextIfChanged } from './set-text-if-changed.js';
import { bandsInHundredths } from '../reaction-band.js';

/** Lines rendered at first, and added by each Show earlier entries. */
export const ACTIVITY_LOG_WINDOW = 200;

/** One rendered line, owned by the view. */
export interface ActivityLogRow { readonly __row: true }

/** The DOM half, kept narrow so the controller is testable without a page. */
export interface ActivityLogView {
  reflectOpen(open: boolean): void;
  reflectToggleHidden(hidden: boolean): void;
  reflectFilter(index: number, on: boolean): void;
  /**
   * The Only checkbox: its label naming the selected housemate, or null to
   * hide it when nobody is selected, and whether it is ticked.
   */
  reflectOnly(label: string | null, checked: boolean): void;
  /** The empty state, or null to hide it. */
  reflectEmpty(text: string | null): void;
  reflectShowEarlier(visible: boolean): void;
  /**
   * Replaces every row and brings the newest line into view after the next
   * layout, even when the new list has the old one's height. Reads no layout.
   */
  replaceRows(texts: readonly LogContent[], preserveScroll?: boolean): ActivityLogRow[];
  /**
   * Show earlier entries: puts rows above the first one, keeps every rendered
   * row as it is, and holds the old first row in its place on screen.
   */
  prependRows(texts: readonly LogContent[]): ActivityLogRow[];
  appendRow(text: LogContent): ActivityLogRow;
  /** Replaces a row's text where it stands. */
  setRowText(row: ActivityLogRow, text: LogContent): void;
  removeRow(row: ActivityLogRow): void;
  /** Whether the newest line is in view. Must not read layout while a frame runs. */
  atBottom(): boolean;
  /** Brings the newest line into view, after the frame's layout rather than during it. */
  scrollToBottom(): void;
  /** Brings the newest line into view at once. Only for a click, where reading layout is allowed. */
  jumpToBottom(): void;
  focusToggle(): void;
  /**
   * Whether keyboard focus is on the Log button while the button has no
   * layout box, as on a phone with the panel open. A button that is still
   * shown keeps its focus.
   */
  hiddenToggleHoldsFocus(): boolean;
  /** Puts keyboard focus on the panel's Close button. */
  focusClose(): void;
  /** Whether keyboard focus is inside the panel. */
  holdsFocus(): boolean;
  /**
   * Places the panel above the Sim dock now. Called when the panel opens;
   * while it stays open the view follows the dock's height by itself.
   */
  fitAboveDock(): void;
}

type Member = { readonly simId: number; readonly name: string };

/**
 * The last name the shell saw for each `SimId`, so a line about someone who
 * has left still names them, and the selected housemate's `SimId` from the
 * same roster read, so the panel's selection poll makes no `simIdOf` call.
 *
 * A roster read only keeps a reference to its members. Their names are
 * copied when records arrive, when the panel opens, and when the open
 * panel sees a new selection or a rename of the selected housemate. While
 * the panel is open with someone selected, each frame compares that
 * person's latest roster name with the one Only shows, which allocates
 * nothing ([AL-perf]).
 */
export class ActivityLogNames {
  private readonly names = new Map<number, string>();
  private selectedSimId: number | null = null;
  private latest: readonly Member[] = [];

  /** Keeps the roster's latest members; copies nothing. */
  offer(members: readonly Member[]): void { this.latest = members; }

  /**
   * Copies the latest members' names, keeping those of people who have
   * left. Indexes the array rather than taking an iterator.
   */
  learn(): void {
    const members = this.latest;
    for (let index = 0; index < members.length; index++) {
      const member = members[index];
      if (this.names.get(member.simId) !== member.name) this.names.set(member.simId, member.name);
    }
  }

  /** Offers and learns at once. */
  remember(members: readonly Member[]): void {
    this.offer(members);
    this.learn();
  }

  /** Copies external (non-household) names without replacing the live roster snapshot. */
  rememberExtra(members: readonly Member[]): void {
    for (let index = 0; index < members.length; index++) {
      const member = members[index];
      if (this.names.get(member.simId) !== member.name) this.names.set(member.simId, member.name);
    }
  }

  name(simId: number): string | null { return this.names.get(simId) ?? null; }

  /**
   * The name the roster last reported for `simId`, before it is learned, or
   * null when that person is not in the roster. Indexes the array, so a
   * frame's check allocates nothing.
   */
  latestName(simId: number): string | null {
    const members = this.latest;
    for (let index = 0; index < members.length; index++) {
      if (members[index].simId === simId) return members[index].name;
    }
    return null;
  }

  rememberSelected(simId: number | null): void { this.selectedSimId = simId; }

  /** The selected housemate as the roster last drew them, or null. */
  selected(): number | null { return this.selectedSimId; }
}

/**
 * Wraps the household roster's surface so the log sees each housemate and
 * the selection at the roster's own cadence, with no extra reads.
 */
export function rememberingNames(surface: HouseholdRosterSurface, names: ActivityLogNames): HouseholdRosterSurface {
  return {
    render(members, selectedSimId, onSelect) {
      names.offer(members);
      names.rememberSelected(selectedSimId);
      surface.render(members, selectedSimId, onSelect);
    },
  };
}

export interface ActivityLogPanelOptions {
  readonly store: ActivityLogStore;
  readonly view: ActivityLogView;
  readonly names: ActivityLogNames;
  /** The label table, read once on the first open. */
  labels(): readonly string[];
  /** The topic table and the topic each label names, read once on the first open. */
  topics(): TopicNames;
  /** The Likes and dislikes band edges, from -1 to 1. */
  bands(): { loves: number; likes: number };
  readonly dayTicks: number;
  /**
   * The selected housemate's `SimId`, or null: a stored value the roster
   * refreshes at the HUD cadence, so the panel reads it every frame.
   */
  selected(): number | null;
  room(kind: number, target: number): string;
  /** Closes the Options flyout and the Sim details sheet: one right-side surface at a time. */
  onOpen(): void;
  /**
   * Runs `task` in a task of its own after the current frame, as a click's
   * handler runs. A selection the frame notices is rebuilt there, so the
   * frame's log work stays an append.
   */
  defer(task: () => void): void;
}

class PanelContext implements ComposeContext {
  labels: readonly string[] = [];
  topics: TopicNames = { table: [], rows: [] };
  filters = DEFAULT_FILTERS;
  selected: number | null = null;
  bands = { loves: 0, likes: 0 };

  constructor(
    readonly dayTicks: number,
    private readonly names: ActivityLogNames,
    readonly room: (kind: number, target: number) => string,
  ) {}

  name(simId: number): string | null { return this.names.name(simId); }
}

export class ActivityLogPanel {
  private open_ = false;
  private building = false;
  private prepared = false;
  private limit = ACTIVITY_LOG_WINDOW;
  private seen = 0;
  /** Whether Only is ticked. Off by default; lasts for the page session, as the filters do. */
  private onlySelected = false;
  /** The selected housemate as the roster last reported them. */
  private lastSelected: number | null = null;
  /** The name the Only label shows, so a rename is noticed without rebuilding the label each frame. */
  private onlyName: string | null = null;
  /** A selection change waits for its rebuild outside the frame. */
  private selectionPending = false;
  /** Made once, so deferring a rebuild allocates no function per change. */
  private readonly rebuildForSelection = (): void => {
    if (!this.selectionPending || !this.open_) return;
    this.lastSelected = this.options.selected();
    this.context.selected = this.narrowedTo(this.lastSelected);
    this.rebuild(true);
  };
  private readonly lines = new LogLines();
  private readonly rows = new Map<LogLine, ActivityLogRow>();
  private readonly context: PanelContext;

  constructor(private readonly options: ActivityLogPanelOptions) {
    this.context = new PanelContext(options.dayTicks, options.names, options.room);
    FILTER_ORDER.forEach((filter, index) => options.view.reflectFilter(index, (this.context.filters & filter) !== 0));
    options.view.reflectOpen(false);
  }

  isOpen(): boolean { return this.open_; }
  filters(): number { return this.context.filters; }

  open(): void {
    if (this.open_ || this.building) return;
    this.options.onOpen();
    this.open_ = true;
    if (!this.prepared) {
      this.context.labels = this.options.labels();
      this.context.topics = this.options.topics();
      this.context.bands = bandsInHundredths(this.options.bands());
      this.prepared = true;
    }
    this.options.view.reflectOpen(true);
    this.options.view.fitAboveDock();
    // On a phone the Log button hides while the panel is open, so focus
    // that was on it moves into the panel; closing returns it to the button.
    // Where the button stays shown, focus stays on it.
    if (this.options.view.hiddenToggleHoldsFocus()) this.options.view.focusClose();
    this.options.names.learn();
    this.lastSelected = this.options.selected();
    this.context.selected = this.narrowedTo(this.lastSelected);
    this.rebuild(true);
  }

  /**
   * The Only checkbox, a click: narrows the log to the selected housemate or
   * widens it to everyone. With nobody selected there is nobody to name.
   */
  toggleOnly(): void {
    if (!this.open_) return;
    if (this.lastSelected === null) {
      this.reflectOnly();
      return;
    }
    this.onlySelected = !this.onlySelected;
    this.context.selected = this.narrowedTo(this.lastSelected);
    this.rebuild(true);
  }

  /** The housemate the lines are narrowed to: the selected one while Only is ticked, otherwise nobody. */
  private narrowedTo(selected: number | null): number | null {
    return this.onlySelected ? selected : null;
  }

  /**
   * Closes the panel; true when it was open. Focus inside the panel returns
   * to the Log button, so closing it from Options or Sim details does not
   * drop keyboard focus onto the page.
   */
  close(): boolean {
    return this.closePanel(true);
  }

  /**
   * Closes the panel, returning focus to the Log button when it was inside
   * and `returnFocus` allows it. Build hides that button, so it passes false.
   */
  private closePanel(returnFocus: boolean): boolean {
    if (!this.open_) return false;
    this.open_ = false;
    this.selectionPending = false;
    const hadFocus = this.options.view.holdsFocus();
    this.options.view.reflectOpen(false);
    if (hadFocus && returnFocus) this.options.view.focusToggle();
    // Nothing is composed while closed; the next open recomposes from the store.
    this.lines.reset();
    this.rows.clear();
    this.options.view.replaceRows([]);
    return true;
  }

  toggle(): boolean {
    if (this.open_) this.close();
    else this.open();
    return this.open_;
  }

  /** Escape closes an open panel, returns focus to the toggle and reports that it was handled. */
  handleKey(key: string): boolean {
    if (key !== 'Escape' || !this.close()) return false;
    this.options.view.focusToggle();
    return true;
  }

  /** Build owns the top-right corner and pauses the household: the toggle hides and the panel closes. */
  setBuilding(active: boolean): void {
    if (this.building === active) return;
    this.building = active;
    if (active) this.closePanel(false);
    this.options.view.reflectToggleHidden(active);
  }

  toggleFilter(index: number): void {
    const filter = FILTER_ORDER[index];
    if (filter === undefined) return;
    this.context.filters ^= filter;
    this.options.view.reflectFilter(index, (this.context.filters & filter) !== 0);
    if (this.open_) this.rebuild(true);
  }

  /**
   * Composes only the lines this click reveals and puts them above the
   * rendered ones, so its cost depends on the 200-line batch rather than on
   * how many lines are already shown. Records drained since the last frame
   * may have pushed lines out of the store, so those go first; new lines wait
   * for the frame.
   */
  showEarlier(): void {
    if (!this.open_) return;
    this.forgetEvicted();
    const { store, view } = this.options;
    const lines = this.lines.lines;
    const shownBefore = Math.min(lines.length, this.limit);
    this.limit = Math.min(ACTIVITY_LOG_CAPACITY, this.limit + ACTIVITY_LOG_WINDOW);
    const from = lines.length - Math.min(lines.length, this.limit);
    const to = lines.length - shownBefore;
    const texts: LogContent[] = [];
    for (let index = from; index < to; index++) texts.push(lineContent(store, lines[index], this.context));
    const rows = view.prependRows(texts);
    for (let index = from; index < to; index++) this.rows.set(lines[index], rows[index - from]);
    this.reflectState();
  }

  /** After a successful Load has emptied the store. Filters stay as they were. */
  resetAfterLoad(): void {
    this.seen = 0;
    if (this.open_) this.rebuild(false);
  }

  /**
   * Once a frame, after the store's drain. Returns at once while closed.
   * Takes no clock: the selection is a stored value and the rest is integer
   * counts, so a frame without new lines does no arithmetic that could
   * allocate a boxed number before the engine optimizes this method.
   */
  update(): void {
    if (!this.open_ || this.selectionPending) return;
    const selected = this.options.selected();
    if (selected !== this.lastSelected) {
      // The Only label follows the selection; the lines change only while
      // Only is ticked.
      this.lastSelected = selected;
      this.options.names.learn();
      this.reflectOnly();
      const narrowed = this.narrowedTo(selected);
      if (narrowed !== this.context.selected) {
        // Recomposing every line is a click's kind of work, not a frame's:
        // the rebuild runs in its own task, and frames until then wait for it.
        this.context.selected = narrowed;
        this.selectionPending = true;
        this.options.defer(this.rebuildForSelection);
        return;
      }
    } else if (selected !== null) {
      // A rename while the Log is open: the label takes the roster's new
      // name. Someone who left keeps the last name, so null changes nothing.
      const latest = this.options.names.latestName(selected);
      if (latest !== null && latest !== this.onlyName) {
        this.options.names.learn();
        this.reflectOnly();
      }
    }
    const fresh = this.options.store.total - this.seen;
    if (fresh <= 0) return;
    this.append(fresh);
  }

  private reflectOnly(): void {
    const selected = this.lastSelected;
    this.onlyName = selected === null ? null : this.context.name(selected);
    this.options.view.reflectOnly(
      selected === null ? null : onlyNamed(this.onlyName ?? SOMEONE_IN_SENTENCE),
      this.onlySelected && selected !== null,
    );
  }

  /**
   * Recomposes every line from the store, renders the newest 200 and shows
   * the newest line. Earlier lines a Show earlier entries revealed would sit
   * above the newest line the rebuild scrolls to, so they are not rendered
   * again: the rebuild's cost stays that of one window. `click` is true when a click asked for it: the
   * view then scrolls at once, since a list that keeps its height reports no
   * resize. From a frame the view scrolls after layout instead.
   */
  private rebuild(click: boolean): void {
    const { store, view } = this.options;
    this.selectionPending = false;
    this.limit = ACTIVITY_LOG_WINDOW;
    this.lines.reset();
    this.rows.clear();
    this.lines.add(store, 0, this.context);
    this.seen = store.total;
    const shown = this.lines.lines.slice(-this.limit);
    const rows = view.replaceRows(shown.map(line => lineContent(store, line, this.context)));
    shown.forEach((line, index) => this.rows.set(line, rows[index]));
    this.reflectOnly();
    this.reflectState();
    // Last, so Show earlier entries has already taken its space.
    if (click) view.jumpToBottom();
  }

  /** Composes the `fresh` newest records and appends their lines. */
  private append(fresh: number): void {
    const { store, view } = this.options;
    const from = Math.max(0, store.length - fresh);
    this.seen = store.total;
    const changed = this.lines.add(store, from, this.context);
    let removedMounted = false;
    for (const removed of this.lines.removed) {
      if (this.rows.has(removed)) removedMounted = true;
      this.dropRow(removed);
    }
    // Hidden records still push old ones out of the store, so their lines go
    // even on a frame that adds none.
    const evictedMounted = this.forgetEvicted();
    const lines = this.lines.lines;
    const firstShown = Math.max(0, lines.length - this.limit);
    const reordered = this.lines.reordered;
    const movedInWindow = reordered.length > 0
      && reordered.some(line => this.rows.has(line) || lines.indexOf(line) >= firstShown);
    const missingMountedRows = evictedMounted && this.rows.size < lines.length - firstShown;
    if (removedMounted || movedInWindow || missingMountedRows) {
      this.redrawWindow();
      this.reflectState();
      return;
    }
    if (changed.length === 0) {
      // The first records can arrive hidden: Nothing matches these filters.
      this.reflectState();
      return;
    }
    const follow = view.atBottom();
    let appended = false;
    for (let index = 0; index < changed.length; index++) {
      const line = changed[index];
      if (reordered.length > 0 && lines.indexOf(line) < firstShown) continue;
      const old = this.rows.get(line);
      if (old) view.removeRow(old);
      this.rows.set(line, view.appendRow(lineContent(store, line, this.context)));
      appended = true;
    }
    this.trimRows();
    this.reflectState();
    if (follow && appended) view.scrollToBottom();
  }

  /** Redraw only when the visible window changes away from its append path. */
  private redrawWindow(): void {
    const { store, view } = this.options;
    const shown = this.lines.lines.slice(-this.limit);
    this.rows.clear();
    const rows = view.replaceRows(shown.map(line => lineContent(store, line, this.context)), !view.atBottom());
    shown.forEach((line, index) => this.rows.set(line, rows[index]));
  }

  /**
   * Drop every line whose newest record has left the store, then recount
   * groups that lost older members.
   */
  private forgetEvicted(): boolean {
    const { store, view } = this.options;
    if (store.length === 0) return false;
    const oldest = store.seq(0);
    let evictedMounted = false;
    const evicted = this.lines.evictBefore(oldest);
    for (let index = 0; index < evicted.length; index++) {
      const line = evicted[index];
      if (this.rows.has(line)) evictedMounted = true;
      this.dropRow(line);
    }
    const recounted = this.lines.recount(store);
    for (let index = 0; index < recounted.length; index++) {
      const line = recounted[index];
      const row = this.rows.get(line);
      if (row) view.setRowText(row, lineContent(store, line, this.context));
    }
    return evictedMounted;
  }

  private trimRows(): void {
    const keepFrom = this.lines.lines.length - this.limit;
    for (let index = 0; index < keepFrom; index++) this.dropRow(this.lines.lines[index]);
  }

  private dropRow(line: LogLine): void {
    const row = this.rows.get(line);
    if (!row) return;
    this.options.view.removeRow(row);
    this.rows.delete(line);
  }

  private reflectState(): void {
    const { store, view } = this.options;
    const empty = this.lines.lines.length === 0;
    view.reflectEmpty(!empty ? null : store.length === 0 ? PANEL_WORDS.nothingYet : PANEL_WORDS.nothingMatches);
    view.reflectShowEarlier(this.lines.lines.length > this.limit && this.limit < ACTIVITY_LOG_CAPACITY);
  }
}

/** The page elements the panel needs. */
export interface ActivityLogElements {
  readonly toggle: HTMLButtonElement;
  readonly panel: HTMLElement;
  readonly close: HTMLButtonElement;
  readonly filters: readonly HTMLButtonElement[];
  /** The Only control: the label, its checkbox and the text naming the housemate. */
  readonly only: HTMLLabelElement;
  readonly onlyBox: HTMLInputElement;
  readonly onlyText: HTMLSpanElement;
  readonly scroller: HTMLElement;
  readonly earlier: HTMLButtonElement;
  readonly list: HTMLOListElement;
  readonly empty: HTMLElement;
  readonly dock: HTMLElement;
  /** The household warning box above the dock, which the panel also stops above while it shows. */
  readonly warningBox?: HTMLElement | null;
}

/**
 * Finds the panel's elements in `index.html` and gives them their words
 * from `activity-log-words.ts`, the one place those strings live. The
 * filter toggles are made here, one per filter, in panel order.
 */
export function activityLogElements(doc: Document): ActivityLogElements {
  const element = <T extends HTMLElement>(id: string): T => {
    const found = doc.getElementById(id);
    if (!found) throw new Error(`missing #${id}`);
    return found as T;
  };
  const toggle = element<HTMLButtonElement>('activity-log-toggle');
  const close = element<HTMLButtonElement>('activity-log-close');
  const earlier = element<HTMLButtonElement>('activity-log-earlier');
  const group = element('activity-log-filters');
  toggle.textContent = PANEL_WORDS.toggle;
  element('activity-log-title').textContent = PANEL_WORDS.title;
  close.textContent = PANEL_WORDS.close;
  earlier.textContent = PANEL_WORDS.showEarlier;
  group.setAttribute('aria-label', PANEL_WORDS.filtersGroup);
  const scroller = element('activity-log-scroller');
  scroller.setAttribute('aria-label', PANEL_WORDS.entries);
  const filters = PANEL_WORDS.filters.map(word => {
    const button = doc.createElement('button');
    button.type = 'button';
    button.className = 'hud-button';
    button.textContent = word;
    button.setAttribute('aria-pressed', 'false');
    return button;
  });
  const only = doc.createElement('label');
  only.className = 'activity-log-only';
  only.hidden = true;
  const onlyBox = doc.createElement('input');
  onlyBox.type = 'checkbox';
  const onlyText = doc.createElement('span');
  only.append(onlyBox, onlyText);
  group.replaceChildren(...filters, only);
  return {
    toggle,
    panel: element('activity-log'),
    close,
    filters,
    only,
    onlyBox,
    onlyText,
    scroller,
    earlier,
    list: element<HTMLOListElement>('activity-log-list'),
    empty: element('activity-log-empty'),
    dock: element('sim-dock'),
    warningBox: doc.getElementById('dock-alert'),
  };
}

/**
 * The DOM view over `index.html`'s panel.
 *
 * A row is its `li` element. Layout is read only where it is already
 * current or where a click may pay for it: in a scroll event, in a
 * ResizeObserver callback, which runs after the frame's layout, and in the
 * click handlers that open the panel, change a filter or show earlier
 * entries. The once-a-frame append therefore never forces a synchronous
 * layout behind the HUD's own writes. Without ResizeObserver, as in a test
 * DOM, the view reads and scrolls at once instead.
 */
export function createActivityLogView(doc: Document, elements: ActivityLogElements): ActivityLogView {
  const { toggle, panel, filters, only, onlyBox, onlyText, scroller, earlier, list, empty, dock } = elements;
  const page = doc.defaultView;
  const Observer = page?.ResizeObserver;
  const warningBox = elements.warningBox ?? null;
  let lastBottom = -1;
  /** Whether the observer watches the list, which it does only while the panel is open. */
  let observing = false;
  /** Whether the newest line was in view when layout was last current. */
  let pinned = true;
  /** A scroll to the newest line waiting for the next layout. */
  let follow = false;
  const row = (text: LogContent): HTMLLIElement => {
    const item = doc.createElement('li');
    setRowContent(item, text);
    return item;
  };
  const setRowContent = (item: HTMLLIElement, text: LogContent) => {
    if (typeof text === 'string') { item.className = ''; item.textContent = text; return; }
    item.className = 'activity-log-mood';
    const result = doc.createElement('strong');
    result.textContent = text.result;
    const cause = doc.createElement('span');
    cause.className = 'activity-log-mood-cause';
    cause.textContent = text.cause;
    item.replaceChildren(result, cause);
  };
  const measurePinned = () => {
    pinned = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= 4;
  };
  const toBottom = () => {
    scroller.scrollTop = scroller.scrollHeight;
    pinned = true;
  };
  const fit = () => {
    // Numbers only. The panel stops above the household warning box when it
    // shows, as it does above the dock.
    if (!page) return;
    const bottom = clearanceAboveDock(page, dock, warningBox);
    if (bottom === lastBottom) return;
    lastBottom = bottom;
    if (bottom === 0) panel.style.removeProperty('--activity-log-bottom');
    else panel.style.setProperty('--activity-log-bottom', `${bottom}px`);
  };
  // After layout: follow the dock, then either finish a waiting scroll to
  // the newest line or note whether the player is at the bottom.
  const observer = Observer === undefined ? null : new Observer(() => {
    fit();
    if (follow) {
      follow = false;
      toBottom();
    } else {
      measurePinned();
    }
  });
  scroller.addEventListener('scroll', () => {
    measurePinned();
    if (!pinned) follow = false;
  }, { passive: true });
  page?.addEventListener('resize', () => { if (!panel.hidden) fit(); });
  const scrollToBottom = () => {
    if (observer) follow = true;
    else toBottom();
  };
  return {
    reflectOpen(open) {
      panel.hidden = !open;
      toggle.setAttribute('aria-expanded', String(open));
      if (!observer) return;
      observing = open;
      if (open) {
        observer.observe(list);
        observer.observe(scroller);
        observer.observe(dock);
        if (warningBox !== null) observer.observe(warningBox);
      } else {
        observer.disconnect();
        follow = false;
      }
    },
    reflectToggleHidden(hidden) { toggle.hidden = hidden; },
    reflectFilter(index, on) { filters[index]?.setAttribute('aria-pressed', String(on)); },
    reflectOnly(label, checked) {
      // A hidden checkbox cannot keep focus; the entries take it rather
      // than the page.
      if (label === null && !only.hidden && doc.activeElement === onlyBox) scroller.focus();
      only.hidden = label === null;
      setTextIfChanged(onlyText, label ?? '');
      onlyBox.checked = checked;
    },
    reflectEmpty(text) {
      empty.hidden = text === null;
      setTextIfChanged(empty, text ?? '');
    },
    reflectShowEarlier(visible) { earlier.hidden = !visible; },
    replaceRows(texts, preserveScroll = false) {
      const items = texts.map(row);
      list.replaceChildren(...items);
      if (preserveScroll) follow = false;
      else scrollToBottom();
      // A list replaced at its old height reports no resize, and the waiting
      // scroll would never land. Observing the list afresh makes the
      // observer report it after the next layout, without reading layout now.
      if (observer && observing && !preserveScroll) {
        observer.unobserve(list);
        observer.observe(list);
      }
      return items as unknown as ActivityLogRow[];
    },
    prependRows(texts) {
      // Show earlier entries is a click, where layout is current, so reading
      // the old first row's place forces nothing; reading it again after the
      // insert lays out the list once, in the click.
      const first = list.firstElementChild;
      const top = first ? first.getBoundingClientRect().top : 0;
      const items = texts.map(row);
      list.prepend(...items);
      if (first) scroller.scrollTop += first.getBoundingClientRect().top - top;
      return items as unknown as ActivityLogRow[];
    },
    appendRow(text) {
      const item = row(text);
      list.append(item);
      return item as unknown as ActivityLogRow;
    },
    setRowText(handle, text) { setRowContent(handle as unknown as HTMLLIElement, text); },
    removeRow(handle) { (handle as unknown as HTMLLIElement).remove(); },
    atBottom() {
      if (!observer) measurePinned();
      return pinned;
    },
    scrollToBottom,
    jumpToBottom() {
      follow = false;
      toBottom();
    },
    focusToggle() { toggle.focus(); },
    hiddenToggleHoldsFocus() { return doc.activeElement === toggle && toggle.getClientRects().length === 0; },
    focusClose() { elements.close.focus(); },
    holdsFocus() { return panel.contains(doc.activeElement); },
    fitAboveDock: fit,
  };
}

/** The page parts the panel's listeners need. */
export interface ActivityLogDocument {
  addEventListener(
    type: 'keydown',
    listener: (event: { readonly key: string; readonly target: unknown; readonly defaultPrevented: boolean;
      preventDefault(): void; stopPropagation(): void }) => void,
    capture: boolean,
  ): void;
}

/**
 * Wires the toggle, the Close button, the filters and Show earlier entries.
 * Escape is caught on the way down, like the Options flyout's, unless a
 * dialog or the object menu should have it.
 */
export function attachActivityLogPanel(
  doc: ActivityLogDocument,
  elements: Pick<ActivityLogElements, 'toggle' | 'close' | 'filters' | 'earlier' | 'onlyBox'>,
  panel: ActivityLogPanel,
  blocked: (target: unknown) => boolean,
): void {
  elements.toggle.addEventListener('click', () => panel.toggle());
  elements.close.addEventListener('click', () => { if (panel.close()) elements.toggle.focus(); });
  elements.filters.forEach((button, index) => button.addEventListener('click', () => panel.toggleFilter(index)));
  elements.earlier.addEventListener('click', () => panel.showEarlier());
  elements.onlyBox.addEventListener('change', () => panel.toggleOnly());
  doc.addEventListener('keydown', event => {
    if (event.defaultPrevented || blocked(event.target)) return;
    if (!panel.handleKey(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
  }, true);
}

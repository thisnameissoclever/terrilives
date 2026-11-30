/**
 * How much room the surfaces above the Sim dock leave themselves. The Log,
 * the Options flyout and the Sim details sheet all stop above the dock, and
 * the household warning box sits above the dock when it has something to say,
 * so they stop above the box too. On a phone the Sim details sheet also stops
 * below the controls at the top left (the Time card, speed row, Build, Options
 * and Player guide), whose height changes with the Bills row.
 */

/** The box sits this many pixels above the dock's inner top edge: a 12-pixel clear gap and the dock's border. */
export const WARNING_BOX_GAP = 13;
/** The clear gap between a surface and what it stops above. */
export const SURFACE_GAP = 6;

/**
 * True while the dock takes no room on screen: the `hidden` attribute, or no
 * layout box at all, which is what Build mode gives it. A dock with no box
 * reports a top of 0, so a measurement taken from it would claim the whole
 * window.
 */
export function dockIsGone(dock: HTMLElement): boolean {
  return dock.hidden || dock.getClientRects().length === 0;
}

/** The pixels the warning box takes above the dock, with its gap, or 0 while it is empty. */
export function warningBoxSpace(alert: HTMLElement | null): number {
  if (alert === null || alert.childElementCount === 0) return 0;
  return alert.offsetHeight + WARNING_BOX_GAP;
}

/**
 * The distance from the window's bottom edge up to where a surface above the
 * dock must stop: the top of the warning box when it shows, else the dock's
 * top, plus a gap. The dock is fixed, so its `offsetTop` is its distance
 * from the top of the window. 0 means the dock is hidden (or, in Build mode,
 * has no box) and the surface
 * keeps its own default.
 */
export function clearanceAboveDock(
  page: { readonly innerHeight: number },
  dock: HTMLElement,
  alert: HTMLElement | null,
): number {
  if (dockIsGone(dock)) return 0;
  return Math.max(8, Math.round(page.innerHeight - dock.offsetTop + warningBoxSpace(alert) + SURFACE_GAP));
}

/**
 * The tallest a phone's Sim details sheet may be: the room between the bottom
 * of the controls at the top left (plus a gap) and the top of what the sheet
 * stops above, which is the warning box when it shows, else the dock. The
 * sheet is anchored there and grows upward, so this keeps its top edge below
 * the controls. 0 means there is nothing to measure.
 */
export function sheetRoomBelowHud(dock: HTMLElement, alert: HTMLElement | null, hud: HTMLElement | null): number {
  if (hud === null || hud.hidden || dockIsGone(dock)) return 0;
  const sheetBottom = dock.getBoundingClientRect().top + dock.clientTop - SURFACE_GAP - warningBoxSpace(alert);
  const room = Math.floor(sheetBottom - hud.getBoundingClientRect().bottom - SURFACE_GAP);
  return Math.max(0, room);
}

/**
 * Keeps `--dock-alert-space` and `--sheet-room` (on the dock, for the Sim
 * details sheet) and `--options-bottom` (on the Options flyout) current as
 * the box appears, wraps onto more lines, goes away, the controls at the top
 * left change height, or the window changes size.
 */
export function trackDockClearance(doc: Document, dock: HTMLElement, alert: HTMLElement, options: HTMLElement, hud: HTMLElement | null = null): () => void {
  const page = doc.defaultView;
  if (page === null) return () => {};
  const update = () => {
    dock.style.setProperty('--dock-alert-space', `${warningBoxSpace(alert)}px`);
    const room = sheetRoomBelowHud(dock, alert, hud);
    if (room === 0) dock.style.removeProperty('--sheet-room');
    else dock.style.setProperty('--sheet-room', `${room}px`);
    const bottom = clearanceAboveDock(page, dock, alert);
    if (bottom === 0) options.style.removeProperty('--options-bottom');
    else options.style.setProperty('--options-bottom', `${bottom}px`);
  };
  if (page.ResizeObserver !== undefined) {
    const observer = new page.ResizeObserver(update);
    observer.observe(dock);
    observer.observe(alert);
    if (hud !== null) observer.observe(hud);
  }
  page.addEventListener('resize', update);
  update();
  return update;
}

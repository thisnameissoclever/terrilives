/**
 * Marks a scrolling surface that has more below its last visible row with
 * `data-more-below="true"`, so the stylesheet can fade its bottom edge
 * instead of cutting a heading or a rule in half against the border. The
 * mark is removed once the end is in view. It follows the scroll position,
 * the surface's size and anything that changes inside it.
 */
export function trackMoreBelow(doc: Document, surface: HTMLElement): void {
  const page = doc.defaultView;
  if (page === null) return;
  const update = () => {
    const more = surface.scrollHeight - surface.scrollTop - surface.clientHeight > 1;
    if (more) surface.setAttribute('data-more-below', 'true');
    else surface.removeAttribute('data-more-below');
  };
  let waiting = false;
  const soon = () => {
    if (waiting) return;
    waiting = true;
    page.requestAnimationFrame(() => {
      waiting = false;
      update();
    });
  };
  surface.addEventListener('scroll', soon, { passive: true });
  page.addEventListener('resize', soon);
  if (page.ResizeObserver !== undefined) new page.ResizeObserver(soon).observe(surface);
  if (page.MutationObserver !== undefined) {
    new page.MutationObserver(soon).observe(surface, {
      childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['hidden', 'open'],
    });
  }
  soon();
}

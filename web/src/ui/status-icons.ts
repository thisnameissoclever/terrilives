/**
 * The small drawings beside household status text: the thermometer for an
 * illness, the triangle for danger, and the chevron that says a warning row
 * can be pressed. Each is decoration, so it is hidden from assistive
 * technology; the words around it, or the button's own accessible name,
 * carry the meaning.
 *
 * Colours come from the page's CSS, not from here: `currentColor` takes the
 * text colour, and `--mark-cut` colours the thermometer's notch and the
 * triangle's "!" so they match whatever lies behind the mark.
 */

const SVG = 'http://www.w3.org/2000/svg';
const CUT = 'var(--mark-cut, #16161c)';

function icon(doc: Document, className: string, viewBox: string): SVGElement {
  const svg = doc.createElementNS(SVG, 'svg');
  svg.setAttribute('class', className);
  svg.setAttribute('viewBox', viewBox);
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  return svg;
}

function shape(doc: Document, tag: string, attributes: Readonly<Record<string, string>>): SVGElement {
  const node = doc.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  return node;
}

/**
 * A solid thermometer: a rounded stem over a round bulb with a small notch,
 * drawn from y 1.6 to 14.4 of a 16-unit box, the same extent as the danger
 * triangle, so at one box height the two marks match.
 */
export function thermometerIcon(doc: Document, className: string): SVGElement {
  const svg = icon(doc, className, '0 0 10 16');
  svg.append(
    shape(doc, 'path', { d: 'M3.2 3.4a1.8 1.8 0 0 1 3.6 0v5.15a3.2 3.2 0 1 1-3.6 0z', fill: 'currentColor' }),
    shape(doc, 'path', { d: 'M5 4v4.6', style: `stroke: ${CUT}`, 'stroke-width': '1', 'stroke-linecap': 'round' }),
  );
  return svg;
}

/** A warning triangle with an exclamation mark. */
export function dangerIcon(doc: Document, className: string): SVGElement {
  const svg = icon(doc, className, '0 0 16 16');
  svg.append(
    shape(doc, 'path', { d: 'M8 1.6 15.2 14.4H.8z', fill: 'currentColor' }),
    shape(doc, 'path', { d: 'M8 6v4', style: `stroke: ${CUT}`, 'stroke-width': '1.7', 'stroke-linecap': 'round' }),
    shape(doc, 'circle', { cx: '8', cy: '12.1', r: '0.95', style: `fill: ${CUT}` }),
  );
  return svg;
}

/** A right-pointing chevron. */
export function chevronIcon(doc: Document, className: string): SVGElement {
  const svg = icon(doc, className, '0 0 16 16');
  svg.append(
    shape(doc, 'path', {
      d: 'M6 3.5 10.5 8 6 12.5', fill: 'none', stroke: 'currentColor', 'stroke-width': '2',
      'stroke-linecap': 'round', 'stroke-linejoin': 'round',
    }),
  );
  return svg;
}

import type { Runs } from './sick-day-words.js';

/** The parts of a sick-day line as DOM nodes: text, and a `<strong>` for each semibold figure or label. */
export function runNodes(doc: Document, runs: Runs): Node[] {
  return runs.map(run => {
    if (typeof run === 'string') return doc.createTextNode(run);
    const figure = doc.createElement('strong');
    figure.textContent = run.strong;
    return figure;
  });
}

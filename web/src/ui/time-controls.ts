/**
 * Pause, 1x, 2x, and 6x.
 *
 * Like the need bars, this owns nothing ([D-5]). Picking a speed does two
 * things and neither of them is remembering anything here:
 *
 *  1. it sends `SetSpeed` across the boundary as a serialised command
 *     ([D-2]), because a replay has to reproduce a session's pauses and
 *     fast-forwards as faithfully as its clicks - and a second channel for
 *     "the one player action that is not a command" is exactly the crack
 *     [D-2] exists to close;
 *  2. it sets the driver's tick multiplier, which is what actually changes
 *     how fast the world runs.
 *
 * **The multiplier lives in the driver rather than in the simulation.**
 * Speed is the rate at which the shell asks for full steps, not a property
 * of the world. While paused, the shell runs only the command-drain phase so
 * selection and order controls remain responsive; no clock or gameplay system
 * advances. Unpausing changes the driver immediately, and its serialised speed
 * command drains at the next full tick.
 *
 * The `<input type="radio">` group holds which button looks pressed. That
 * is a widget's own state rather than a cache of simulation state: the DOM
 * is the only thing that reads it, and losing it would cost a highlight
 * rather than a replay.
 */

/** One button. */
export interface SpeedOption {
  /** The tick multiplier this option asks for. 0 pauses. */
  readonly ticksPerFrame: number;
  readonly label: string;
}

/**
 * The four speeds the simulation bar offers: Pause, 1x, 2x, and 6x.
 *
 * At 3 ticks/sec baseline (`1x`), `6x` fast-forwards quiet stretches at
 * 18 ticks/sec while `MAX_TICKS_PER_FRAME` in `main.ts` keeps frame pacing bounded.
 */
export const SPEED_OPTIONS: readonly SpeedOption[] = [
  { ticksPerFrame: 0, label: 'Pause' },
  { ticksPerFrame: 1, label: '1x' },
  { ticksPerFrame: 2, label: '2x' },
  { ticksPerFrame: 6, label: '6x' },
];

/** What a button does when picked. */
export type SpeedSink = (ticksPerFrame: number) => void;

/**
 * Builds the speed buttons and wires each to `onSelect`.
 *
 * `initial` decides which button starts pressed; it is not applied by
 * calling `onSelect`, because the caller already knows what it started
 * the driver at and a synthetic call would send a `SetSpeed` command
 * before the player has touched anything.
 *
 * Browser-only wiring, in the sense `main.ts` is. Every decision worth a
 * test is in `FixedStepDriver`.
 */
export function buildTimeControls(
  doc: Document,
  root: HTMLElement,
  initial: number,
  onSelect: SpeedSink,
): void {
  // One name for the group, so the browser enforces that exactly one is
  // chosen. Two panels on one page would need two names; there is one.
  const groupName = 'terri-speed';
  for (const option of SPEED_OPTIONS) {
    const id = `speed-${option.ticksPerFrame}`;

    const input = doc.createElement('input');
    input.type = 'radio';
    input.name = groupName;
    input.id = id;
    input.value = String(option.ticksPerFrame);
    input.checked = option.ticksPerFrame === initial;
    input.addEventListener('change', () => {
      if (input.checked) onSelect(option.ticksPerFrame);
    });

    const label = doc.createElement('label');
    label.htmlFor = id;
    label.textContent = option.label;

    root.appendChild(input);
    root.appendChild(label);
  }
}

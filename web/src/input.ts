import {cleaningBinSprite} from './frame.js';
import { sampleBedCoverage } from './render/bed-sprites.js';
import { SHELF_COVERAGE, SHARED_SEAT_CATALOG, READING_BODY_CATALOG, DROPPED_BOOK_SPRITES, SOFA_RECLINE_CATALOG } from './render/atlas.js';
import { BOOK_REACH_CATALOG } from './render/atlas.js';
/**
 * Pointer input: a click on the canvas becomes a serialised player command.
 *
 * Three steps, and each is a separate function because each can be wrong on
 * its own: client pixels to a lot tile, a tile to whatever entity is
 * standing on it, and an entity to the command that names it. Only the last
 * function in the file touches the DOM, so the arithmetic and the decision
 * are both testable in Node - the same split `frame.ts` and `iso.ts` use.
 *
 * **Nothing here mutates the simulation.** Per [D-2] the only thing this
 * module can do is enqueue a command, which `drain_commands` applies first in
 * a full tick or alone while paused. Both paths consume the same ordered data,
 * which keeps a recorded session replayable and is what a Layer 2 client would
 * send over a wire.
 *
 * # The gestures, as [I3], [I4] and [I-plain-order-goes-first] settled them
 *
 * | input | effect |
 * | --- | --- |
 * | click a sim | select it |
 * | click an object | order the selected sim there **ahead of** its waiting orders |
 * | ctrl or cmd click an object | order it there **after** its waiting orders |
 * | click bare floor | clear the selection |
 * | right click or long press | open the flyout in `ui/object-menu.ts` |
 *
 * The two placements are two commands the simulation understands
 * (`UseObjectFirst` and `UseObject`); see `dispatch`. Only an explicit
 * cancel, the Clear orders button or the flyout's cancel row, empties a
 * queue. The flyout's own rules live beside it, and this file holds only
 * the part that needs a pick: which rows a right click asks for.
 */

import { SPRITES, INTERACTION_SPRITES, BED_CATALOG, BED_COVERAGE, SPRITE_CONTENT_BOUNDS,
  SPRITE_PAIR_COVERAGE, SPRITE_PAIR_MASKS, SPRITE_DINING_SUPPORT,
  SEATING_SPRITES, SEATING_COVERAGE, SEATING_MASKS,
  BATHROOM_SPRITES, BATHROOM_COVERAGE, BATHROOM_MASKS } from './render/atlas.js';
import { visibleSceneOwner } from './render/visible-scene-coverage.js';
import { sampleDiningSupport } from './render/dining-support.js';
import { sampleDishCoverage } from './render/dish-coverage.js';
import { sampleBodyCoverage } from './render/body-coverage.js';
import { surfaceLayout, surfaceItemCount, surfaceItemSprite, surfacePointIndex, surfaceItemDishIds } from './render/surface-items.js';
import { InteractionSelection } from './render/interaction-sprites.js';
import { spriteDrawOffsetX, spriteDrawOffsetY } from './render/sprite-anchors.js';
import { spriteWidth, spriteHeight } from './render/sprite-size.js';
import {
  simBodySprite,
  simShirtVariant,
  VISUAL_ACTION_WALK,
  walkingFacing,
} from './frame.js';
import {
  DRAG_THRESHOLD_PX,
  pinchZoom,
  pointerDistance,
  wheelZoom,
  type Camera,
} from './render/camera.js';
import { ACTIVITY_AT_WORK, KIND_AGENT } from './render/instances.js';
import {
  LAYER_PROP,
  LAYER_SIM,
  LAYER_FOREGROUND,
  TILE_HALF_HEIGHT,
  screenToWorld,
  screenX,
  screenY,
} from './render/iso.js';
import {
  NOTHING,
  NOTHING_MENU,
  menuEntries,
  surfaceMenuEntries,
  dishMenuEntries,
  floorMenuEntries,
  socialMenuEntries,
  type MenuAction,
  type MenuEntry,
  type Menu,
} from './ui/object-menu.js';

/**
 * What picking needs from the simulation. `SimBridge` satisfies it
 * structurally, so tests need no WASM module - the same trick
 * `RenderSource` plays in `frame.ts`.
 *
 * All three accessors are re-read on every call, per [D11]: WASM memory
 * growth detaches every view over the old buffer, and the pointers move
 * when the underlying vectors reallocate.
 */
export interface PickSource {
  readonly count: number;
  /** The interaction a left click on this object starts; the first when absent. */
  defaultInteraction?(entity: number): number;
  positions(): Float32Array;
  /** Previous displayed positions, when presentation-aware picking needs them. */
  prevPositions?(): Float32Array;
  /** 0 for a sim, 1 for a smart object. */
  kinds(): Uint32Array;
  /** The raw entity index in each row. NOT the row number; see `pickAt`. */
  ids(): Uint32Array;
  /** Persistent household identity used by shirt selection. */
  simIds?(): Uint32Array;
  carrying?(): Uint32Array;
  carriedDishes?(): Uint32Array;
  carriedBooks?(): Uint32Array;
  readonly droppedBookCount?: number;
  droppedBookIds?(): Uint32Array;
  droppedBookPositions?(): Float32Array;
  readingCopies?(): Uint32Array;
  readingStages?(): Uint32Array;
  readingHomeShelves?(): Uint32Array;
  readingHomeSlots?(): Uint32Array;
  readingReachRemaining?(): Uint32Array;
  readingReachTotals?(): Uint32Array;
  choreProgress?(): Uint32Array;
  dirtyDishes?(): Uint32Array;
  dirtySettings?(): Uint32Array;
  mealPortions?(): Uint32Array;
  /** Surface, visible place and stable dish identity triples. */
  dishPiles?(): Uint32Array;
  itemKinds?(): readonly string[];
  /** Exact validated object entity ID, never a proximity match. */
  interactionTargets?(): Uint32Array;
  sleepingBeds?(): Uint32Array;
  sleepingPlaces?(): Uint32Array;
  seatedFurniture?(): Uint32Array;
  seatedPlaces?(): Uint32Array;
  seatedWhole?(): Uint32Array;
  modelSeatIds?(model: string): readonly string[];
  mealTables?(): Uint32Array;
  footprintWidths?(): Uint32Array;
  footprintDepths?(): Uint32Array;
  /**
   * Atlas sprite index per row, which is what gives each entity its drawn
   * SIZE. Picking needs it because the thing a player aims at is the sprite,
   * not the tile - see `pickSprite`.
   */
  sprites(): Uint32Array;
  /** Presentation action codes for resolving the body the player can see. */
  visualActions?(): Uint32Array;
  /** Lot-axis presentation facing codes. */
  facings?(): Uint32Array;
  /** Current deterministic simulation tick for timed body frames. */
  clockTick?(): number;
  /**
   * Activity codes per row. Picking reads the at-work code because a row that
   * is not drawn must not be clickable. Walking uses fixed-envelope character
   * frames, so it needs no invisible headroom or render-phase input.
   */
  activities(): Uint32Array;
}

/** The rectangle a canvas occupies on the page, as `getBoundingClientRect` reports it. */
export interface ViewRect {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

/** Something the player clicked on. `entity` is a raw entity index. */
export interface Pick {
  readonly entity: number;
  readonly isAgent: boolean;
  readonly cleanup?: { readonly surface: number; readonly dishes: readonly number[] };
  readonly bookCopy?: number;
}

/**
 * What a click resolves to. `none` is a real outcome rather than a failure:
 * clicking an object with nothing selected has nothing to direct.
 */
export type ClickAction =
  | { readonly kind: 'clean'; readonly agent: number; readonly surface: number; readonly dishes: readonly number[]; readonly placement: OrderPlacement }
  | { readonly kind: 'select'; readonly entity: number | null }
  | {
      readonly kind: 'use';
      readonly agent: number;
      readonly object: number;
      /**
       * Which of the object's interactions to run - `Intent::interaction`,
       * and the last field of `SimCommand::UseObject`.
       *
       * **A left click names the object's default interaction**, which the
       * simulation reports per object: the first unless content names
       * another. It is carried as a field rather than left for `dispatch` to
       * supply, so a left click and a menu row reach `useObject` through the
       * same parameter instead of one of them going through a default.
       */
      readonly interaction: number;
      /**
       * Where the order lands in the sim's queue: `'front'` for a plain
       * click and `'back'` for a ctrl-click, per [I-plain-order-goes-first].
       * It is carried here rather than decided in `dispatch` because it
       * is a property of the gesture the player made, and `dispatch`
       * only ever sees an action.
       */
      readonly placement: OrderPlacement;
    }
  | { readonly kind: 'none' };

/**
 * Where a new order lands in a sim's queue - [I-plain-order-goes-first].
 *
 * `'front'`: the sim drops what it is doing for this order as soon as the
 * simulation can serve it (an order whose object or partner is taken
 * waits at the front while the current action carries on) and, once it is
 * done, carries on with everything that was already waiting. `'back'`: the
 * order waits its turn behind them. Neither empties the queue; only the
 * Clear orders button and the action menu's cancel row do that.
 */
export type OrderPlacement = 'front' | 'back';

/**
 * What happened after a left click reached the command boundary.
 *
 * Selection is kept distinct from an order so the shell can report the
 * command the player actually attempted when the staging queue rejects it.
 * `none` is not a rejection: it is an unplaceable click or an object click
 * made before anybody was selected.
 */
export type LeftClickOutcome =
  | { readonly kind: 'selection'; readonly accepted: boolean }
  | { readonly kind: 'order'; readonly accepted: boolean }
  | { readonly kind: 'none' };

export type RejectedCommandKind = Exclude<LeftClickOutcome['kind'], 'none'>;

/**
 * Publishes the result of one resolved click without making DOM wiring own
 * command semantics. Empty canvas activity has no outcome callback; accepted
 * and rejected commands have exactly one result callback.
 */
export function reportCommandOutcome(
  outcome: LeftClickOutcome,
  onAccepted: (kind: RejectedCommandKind) => void,
  onRejected: (kind: RejectedCommandKind) => void,
): void {
  if (outcome.kind === 'none') return;
  if (outcome.accepted) onAccepted(outcome.kind);
  else onRejected(outcome.kind);
}

/**
 * The tile a click landed on, or `null` if the canvas has no area.
 *
 * Two conversions, in this order:
 *
 *  1. **Client pixels to drawing-buffer pixels.** The drawing buffer follows
 *     the current viewport, device-pixel ratio and GPU size limit. The browser
 *     may lay it out at a different CSS size, so use the live ratio. This also
 *     makes it correct at any device pixel ratio for free, because
 *     `originX`/`originY` are in drawing-buffer pixels and the rect is in
 *     CSS pixels - the ratio between them is exactly the correction needed.
 *  2. **Drawing-buffer pixels to a tile**, by inverting the projection and
 *     rounding.
 *
 * **`Math.round`, not `Math.floor`, and the difference is half a tile in
 * both axes.** `screenToWorld` inverts `worldToScreen`, which places tile
 * `(x, y)` at the CENTRE of its floor diamond - `sprites.wgsl` adds half a
 * tile of anchor precisely so a bottom-anchored sprite stands on the south
 * corner rather than floating at the centre, which is only meaningful if
 * the un-anchored point is the centre. So the region of screen that belongs
 * to a tile is the diamond within half a tile of it, which is `round`.
 * Flooring instead would give the diamond spanning `(x, y)` to
 * `(x + 1, y + 1)`, offset half a tile down-screen from the one drawn - so
 * clicks would land dead on near the middle of the lot and one tile out
 * towards the edges. That reads as a flaky game rather than as a bug here,
 * which is the failure `iso.ts` warns about in the same terms.
 *
 * Returning `null` on a zero-sized rect rather than dividing by it: the
 * quotient would be `Infinity`, `round(Infinity)` is `Infinity`, and every
 * comparison against it is false, so the click would silently resolve to
 * empty floor and clear the selection.
 */
export function clientToTile(
  clientX: number,
  clientY: number,
  rect: ViewRect,
  canvasWidth: number,
  canvasHeight: number,
  originX: number,
  originY: number,
  scale = 1,
): [number, number] | null {
  const world = clientToWorld(clientX, clientY, rect, canvasWidth, canvasHeight, originX, originY, scale);
  return world === null ? null : [Math.round(world[0]), Math.round(world[1])];
}

/** `clientToTile` before rounding: the world point under the pointer, or null. */
export function clientToWorld(
  clientX: number,
  clientY: number,
  rect: ViewRect,
  canvasWidth: number,
  canvasHeight: number,
  originX: number,
  originY: number,
  scale = 1,
): [number, number] | null {
  if (rect.width <= 0 || rect.height <= 0) return null;
  const bufferX = ((clientX - rect.left) * canvasWidth) / rect.width;
  const bufferY = ((clientY - rect.top) * canvasHeight) / rect.height;
  return screenToWorld(bufferX, bufferY, originX, originY, scale);
}

/**
 * The entity whose **drawn sprite** covers the canvas point `(px, py)`, or
 * `null` if the click landed on bare floor.
 *
 * # Why this replaced tile picking, with the numbers
 *
 * Picking used to invert the projection to a tile and ask what stood on it.
 * That is the right model for "walk to here" and the wrong one for "click that
 * sim", because **sprites are bottom-anchored and much taller than a tile**.
 * A sim is 38 x 88 px standing on a 64 x 32 diamond, so most of its visible
 * body is drawn 50-plus pixels above the tile it occupies.
 *
 * Measured against the shipped projection, sampling nine points down the sim's
 * own sprite: **three of the nine selected it.** Its head resolved to a tile
 * two away diagonally, its midriff to a tile one away, and its feet to a tile
 * one PAST it. Only a band between roughly 60% and 90% of the way down worked.
 * The first person to open the page cold reported that clicking the sim did
 * nothing, and they were right; the tile arithmetic was never wrong, it was
 * answering a different question from the one a mouse asks.
 *
 * # The coupling this accepts, deliberately
 *
 * `iso.ts` argued against exactly this - that quad-space picking couples input
 * to the renderer's sprite sizes, so changing the art silently changes where
 * clicks land. That coupling is real and it is now considered a FEATURE rather
 * than a cost: if the art changes, clicks should follow the art, because the
 * player is aiming at the art. The alternative, as measured above, is sims that
 * cannot be clicked.
 *
 * Tile picking has not been deleted - `clientToTile` is still here and still
 * tested, because click-to-walk needs precisely that question answered.
 *
 * # Front-to-back, matching what won the pixel
 *
 * A click must resolve to whatever is drawn ON TOP at that point, which is what
 * the depth buffer decided:
 *
 *  1. **Nearer first.** Depth comes from `x + y`, and a larger sum is nearer
 *     the camera, so the entity with the greatest `x + y` wins.
 *  2. **Sims over props on the same tile**, because `frame.ts` puts sims on
 *     `LAYER_SIM` and props on `LAYER_PROP`.
 *  3. **Earlier row otherwise.** Equal depth means the first drawn keeps the
 *     pixel, since `depthCompare` is `less` and equal is not less.
 *
 * # What this does not do
 *
 * Ordinary furniture uses a content rectangle, so its edges remain forgiving.
 * Sims use their rendered alpha; transparent corners pass clicks through to
 * visible furniture and dishes. Coupled furniture/body and covered-bed masks
 * preserve their existing ownership rules. Dish piles also use rendered alpha.
 *
 * What the rectangle is comes from `SPRITE_CONTENT_BOUNDS`, which the atlas
 * generator fills from the art's alpha, because tall empty space above a
 * sprite is not imprecision in the player's favour: it puts a click on bare
 * floor well above a chair onto the chair. A sprite the generator filled
 * keeps the canvas sides and base and is cut only above the art. A sprite an
 * importer recorded, the fridge among them, carries the art's own box and is
 * inset on every side. A sprite absent from the table, including every Sim
 * body frame, is picked on its whole canvas.
 *
 * **Walls and floor tiles are invisible to this.** They are static geometry
 * uploaded once, not render-buffer rows, so nothing here can return one. A
 * click on a wall therefore reads as bare floor and clears the selection - and
 * a click on a wall drawn IN FRONT of a sim selects the sim behind it, because
 * only the sim is a candidate. Harmless today; it stops being harmless when
 * walls become clickable in build mode.
 *
 * **Positions are the current tick's, not the interpolated ones the renderer
 * draws**, matching `pickAt`. For tile picking that is a rounding difference; on
 * a sprite box it is up to a quarter tile of real offset at the edges, so a
 * click at the very edge of a fast-moving sim can miss. Fixing it means
 * threading the frame's `alpha` in here, which couples input to the render
 * loop's timing; the miss is small and only at the boundary, so it has not been
 * done.
 */
const pickInteractions = new InteractionSelection(INTERACTION_SPRITES, simShirtVariant, BED_CATALOG,
  { ...SEATING_SPRITES, ...BATHROOM_SPRITES }, SHARED_SEAT_CATALOG, READING_BODY_CATALOG, SOFA_RECLINE_CATALOG, BOOK_REACH_CATALOG);

export function pickSprite(
  source: PickSource,
  px: number,
  py: number,
  originX: number,
  originY: number,
  scale = 1,
  reducedMotion = false,
  interactions: InteractionSelection = pickInteractions,
  contentBounds: Readonly<Record<number, readonly [number, number, number, number]>> = SPRITE_CONTENT_BOUNDS,
  excluded:(entity:number)=>boolean=()=>false,
): Pick | null {
  // This owned projection can allocate in WASM; read it before zero-copy views.
  const piles = source.dishPiles?.();
  const count = source.count;
  const positions = source.positions();
  const kinds = source.kinds();
  const ids = source.ids();
  const spriteIndices = source.sprites();
  const activities = source.activities();
  const visualActions = source.visualActions?.() ?? null;
  const facings = source.facings?.() ?? null;
  const previous = source.prevPositions?.() ?? positions;
  const simulationTick = source.clockTick?.() ?? 0;
  const simIds = source.simIds?.();
  const carrying = source.carrying?.();
  const carriedDishes = source.carriedDishes?.();
  const choreProgress = source.choreProgress?.();
  const dinnerKind = source.itemKinds?.().indexOf('dinner') ?? -1;
  const widths = source.footprintWidths?.(), depths = source.footprintDepths?.();
  const nearnessAt = (row: number): number => {
    const x = positions[row * 2], y = positions[row * 2 + 1];
    const width = widths?.[row] ?? 0, depth = depths?.[row] ?? 0;
    if (width <= 0 || depth <= 0 || width === depth) return x + y;
    const span = (width - depth) / 2;
    const column = (px - screenX(x, y, originX, scale)) / scale / 32;
    return x + y + Math.sign(span) * Math.max(-Math.abs(span), Math.min(Math.abs(span), column));
  };
  interactions.updateSource(source, simulationTick, reducedMotion);

  let best: Pick | null = null;
  let bestNearness = -Infinity;
  let bestLayer = -Infinity;
  let bestBed = -1;
  let bestCoverage = -1;
  let bestPlace = 2;
  let bestDrawRow = Infinity;

  for (let row = 0; row < count; row++) {
    // Not drawn, not clickable: frame.ts parks this row off-screen.
    if (activities[row] === ACTIVITY_AT_WORK || excluded(ids[row])) continue;
    const positionRow = interactions.targetRows[row] >= 0 ? interactions.targetRows[row] : row;
    const wx = positions[positionRow * 2];
    const wy = positions[positionRow * 2 + 1];
    const bodyFacing =
      kinds[row] === KIND_AGENT &&
      visualActions?.[row] === VISUAL_ACTION_WALK &&
      facings !== null
        ? walkingFacing(
            previous[row * 2],
            previous[row * 2 + 1],
            wx,
            wy,
            facings[row],
          )
        : facings?.[row] ?? 0;
    const pairedOwner = interactions.ownerForTarget(row);
    const occupiedSprite = pairedOwner >= 0 ? interactions.bodies[pairedOwner] : -1;
    const displayedSprite = occupiedSprite >= 0 && (SPRITE_PAIR_COVERAGE[occupiedSprite]
      || SEATING_COVERAGE[occupiedSprite] || BATHROOM_COVERAGE[occupiedSprite])
      ? occupiedSprite : interactions.bodies[row] >= 0 ? interactions.bodies[row] :
      kinds[row] === KIND_AGENT && visualActions !== null && facings !== null
        ? simBodySprite(
            ids[row],
            visualActions[row],
            bodyFacing,
            simulationTick,
            reducedMotion,
            wx,
            wy,
            simIds?.[row],
            carriedDishes?.[row],
            carrying?.[row] === dinnerKind && activities[row] <= 2,
            choreProgress?.[row],
          )
        : cleaningBinSprite(spriteIndices[row], choreProgress?.[row] ?? 0, reducedMotion);
    const sprite = SPRITES[displayedSprite];
    // A row whose sprite index is out of range would otherwise throw on
    // `.w`. It cannot happen from compiled content, and a click is not the
    // place to discover that it did.
    if (sprite === undefined) continue;

    // The same arithmetic `sprites.wgsl` does: bottom-centre anchored, with
    // the anchor half a tile below the entity's screen position so the sprite
    // stands on the diamond's south corner.
    //
    // The anchor is not duplicated - it reaches the shader as a UNIFORM, which
    // `sprites.ts` fills from this same `TILE_HALF_HEIGHT`, so both sides read
    // one constant and cannot drift. What IS restated here is the quad layout
    // (half the width left, the full height up), and nothing pins that against
    // the shader; a change to `CORNERS` or to the `topLeft` expression in
    // `sprites.wgsl` would move the drawn sprite without moving the hit box.
    // Every drawn distance scales with the camera - the anchor's
    // half-tile drop and the sprite's box alike - so the hit box is the
    // zoomed quad, not the 1x quad floating over it. The position's own
    // scaling rides through `screenX`/`screenY` exactly as the renderer's
    // does.
    const anchorX = screenX(wx, wy, originX, scale) + spriteDrawOffsetX(displayedSprite) * scale;
    const anchorY = screenY(wx, wy, originY, scale) +
      (TILE_HALF_HEIGHT + spriteDrawOffsetY(displayedSprite)) * scale;
    const left = anchorX - (spriteWidth(displayedSprite) / 2) * scale;
    const top = anchorY - spriteHeight(displayedSprite) * scale;
    const bounds = contentBounds[displayedSprite];
    if (px < left + (bounds?.[0] ?? 0) * scale ||
        px > left + (bounds?.[2] ?? spriteWidth(displayedSprite)) * scale) continue;
    if (py < top + (bounds?.[1] ?? 0) * scale ||
        py > top + (bounds?.[3] ?? spriteHeight(displayedSprite)) * scale) continue;

    const bed = interactions.bedScenes[row];
    const shelfAlpha = SHELF_COVERAGE[displayedSprite];
    if (shelfAlpha && sampleBedCoverage(shelfAlpha,
      (px - left) / scale * (sprite.pixel_density ?? 1) - .5,
      (py - top) / scale * (sprite.pixel_density ?? 1) - .5) < .5) continue;
    const place = interactions.bedPlaces[row];
    let coverage = -1;
    const sceneCoverage = SEATING_COVERAGE[displayedSprite] ?? BATHROOM_COVERAGE[displayedSprite];
    const pairCoverage = sceneCoverage ?? SPRITE_PAIR_COVERAGE[displayedSprite];
    if (pairCoverage) {
      const masks = SEATING_COVERAGE[displayedSprite] ? SEATING_MASKS
        : BATHROOM_COVERAGE[displayedSprite] ? BATHROOM_MASKS : SPRITE_PAIR_MASKS;
      const x = (px - left) / scale * (sprite.pixel_density ?? 1) - 0.5;
      const y = (py - top) / scale * (sprite.pixel_density ?? 1) - 0.5;
      const body = sampleBedCoverage(masks[pairCoverage[0]], x, y);
      const wood = sampleBedCoverage(masks[pairCoverage[1]], x, y);
      const ink = sampleBedCoverage(masks[pairCoverage[2]], x, y);
      const bodyInk = sampleBedCoverage(masks[pairCoverage[3]], x, y);
      const isBody = kinds[row] === KIND_AGENT;
      if (sceneCoverage) {
        const owner = visibleSceneOwner(body, wood, ink, bodyInk);
        if (owner === null || isBody !== (owner === 'body')) continue;
      } else {
      const visibleAlpha = ink + (body + wood) * (1 - ink);
      const bodyOwns = body + bodyInk >= wood + ink - bodyInk;
      if (visibleAlpha < 0.5 || isBody !== bodyOwns) continue;
      }
    }
    if (bed) {
      const x = (px - left) / scale * (sprite.pixel_density ?? 1) - 0.5;
      const y = (py - top) / scale * (sprite.pixel_density ?? 1) - 0.5;
      if (sampleBedCoverage(BED_COVERAGE[bed.alpha], x, y) < 0.5) continue;
      if (kinds[row] === KIND_AGENT) {
        const owner = bed.owners[place];
        if (!owner) continue;
        coverage = sampleBedCoverage(BED_COVERAGE[owner.coverage], x, y);
        if (coverage <= 0) continue;
      }
    }
    if (kinds[row] === KIND_AGENT && !pairCoverage && !bed) {
      const alpha = sampleBodyCoverage(displayedSprite, (px - left) / scale, (py - top) / scale);
      if (alpha !== null && alpha < .5) continue;
    }
    const bedTarget = bed ? interactions.targetRows[row] : -1;
    const supportOwner = pairedOwner >= 0 ? pairedOwner : row;
    const support = SPRITE_DINING_SUPPORT[displayedSprite];
    const table = interactions.mealRows[supportOwner];
    const supported = support && table >= 0 && sampleDiningSupport(support, SPRITE_PAIR_MASKS,
      (px - left) / scale, (py - top) / scale, sprite.pixel_density ?? 1) >= .5;
    const nearness = nearnessAt(supported ? table : positionRow);
    // The renderer's own layer constants rather than 1 and 0, so that swapping
    // them in `iso.ts` moves the drawn order and the hit order together. Two
    // hand-written numbers here would leave picking silently disagreeing with
    // what is on top.
    const drawRow = supported ? count + supportOwner : bed ? interactions.bedDrawRows[row]
      : pairCoverage && pairedOwner >= 0 ? pairedOwner : row;
    const layer = supported ? LAYER_FOREGROUND : kinds[drawRow] === KIND_AGENT ? LAYER_SIM : LAYER_PROP;
    // Strictly greater on both, so an equal-depth equal-layer tie keeps the
    // EARLIER row - the one that won the pixel.
    if (
      nearness > bestNearness ||
      (nearness === bestNearness && layer > bestLayer) ||
      (nearness === bestNearness && layer === bestLayer
        && (bedTarget >= 0 && bestBed === bedTarget
          ? coverage > bestCoverage || (coverage === bestCoverage && place < bestPlace)
          : drawRow < bestDrawRow))
    ) {
      bestNearness = nearness;
      bestLayer = layer;
      bestBed = bedTarget;
      bestCoverage = coverage;
      bestPlace = place;
      bestDrawRow = drawRow;
      best = { entity: ids[row], isAgent: kinds[row] === KIND_AGENT };
    }
  }
  const dirty = source.dirtyDishes?.(), settings = source.dirtySettings?.(), food = source.mealPortions?.();
  if (piles && dirty) for (let row = 0; row < count; row++) {
    if (kinds[row] === KIND_AGENT || interactions.suppressed[row]) continue;
    const layout = surfaceLayout(spriteIndices[row]);
    if (!layout || layout.kind === 'stove') continue;
    const items = surfaceItemCount(layout, dirty[row], food?.[row] ?? 0, settings?.[row]);
    for (let item = 0; item < items; item++) {
      const slot = surfacePointIndex(layout, dirty[row], item, settings?.[row]);
      const dishes=surfaceItemDishIds(layout,ids[row],dirty[row],item,piles,settings?.[row]);
      if (dishes.length === 0) continue;
      const prop = surfaceItemSprite(layout, dirty[row], item, settings?.[row]);
      const point = layout.points[slot];
      const left = screenX(positions[row * 2], positions[row * 2 + 1], originX, scale)
        + (spriteDrawOffsetX(prop) + point[0] - spriteWidth(prop) / 2) * scale;
      const top = screenY(positions[row * 2], positions[row * 2 + 1], originY, scale)
        + (TILE_HALF_HEIGHT + spriteDrawOffsetY(prop) + point[1] - spriteHeight(prop)) * scale;
      const bounds = contentBounds[prop];
      if (px < left + (bounds?.[0] ?? 0) * scale || px > left + (bounds?.[2] ?? spriteWidth(prop)) * scale
        || py < top + (bounds?.[1] ?? 0) * scale || py > top + (bounds?.[3] ?? spriteHeight(prop)) * scale) continue;
      if (sampleDishCoverage(prop, (px - left) / scale, (py - top) / scale) < .5) continue;
      const near = nearnessAt(row), drawRow = count * 2 + row * 5 + item;
      if (near > bestNearness || (near === bestNearness && LAYER_FOREGROUND > bestLayer)
        || (near === bestNearness && LAYER_FOREGROUND === bestLayer && drawRow < bestDrawRow)) {
        bestNearness = near; bestLayer = LAYER_FOREGROUND; bestDrawRow = drawRow;
        best = { entity: ids[row], isAgent: false, cleanup: { surface: ids[row], dishes } };
      }
    }
  }
  const droppedIds = source.droppedBookIds?.(), droppedPositions = source.droppedBookPositions?.();
  for (let drop = 0; drop < (source.droppedBookCount ?? 0); drop++) {
    const record = DROPPED_BOOK_SPRITES[droppedIds![drop] % DROPPED_BOOK_SPRITES.length];
    const sprite = record.sprite, x = droppedPositions![drop * 2], y = droppedPositions![drop * 2 + 1];
    const left = screenX(x, y, originX, scale) + (spriteDrawOffsetX(sprite) - spriteWidth(sprite) / 2) * scale;
    const top = screenY(x, y, originY, scale) + (TILE_HALF_HEIGHT + spriteDrawOffsetY(sprite) - spriteHeight(sprite)) * scale;
    if (px < left || px > left + spriteWidth(sprite) * scale || py < top || py > top + spriteHeight(sprite) * scale) continue;
    if (sampleBedCoverage(BED_COVERAGE[record.alpha], (px - left) / scale * 2 - .5, (py - top) / scale * 2 - .5) < .5) continue;
    if (x + y > bestNearness || (x + y === bestNearness && LAYER_PROP > bestLayer)) {
      bestNearness = x + y; bestLayer = LAYER_PROP;
      best = { entity: 0xffffffff, isAgent: false, bookCopy: droppedIds![drop] };
    }
  }
  return best;
}

/**
 * The entity standing on `(tileX, tileY)`, or `null` for bare floor.
 *
 * **Superseded for mouse picking by `pickSprite`**, which is what the click
 * handler uses: a player aims at a sprite and this answers about a tile, and
 * for a 78-pixel-tall sim standing on a 32-pixel-tall diamond those are
 * different places. Kept because it is the right question for click-to-walk
 * and for anything that reasons in tiles.
 *
 * **It returns the entity index out of `ids`, never the row number.** Rows
 * are sorted by entity index, so a row is a rank; the two agree only while
 * indices run 0..count with no gaps. See `RenderBuffer::ids` in Rust for
 * why that is a coincidence with an expiry date.
 *
 * **A sim beats an object on a contested tile**, because that is what the
 * player can see: `frame.ts` puts sims on `LAYER_SIM` and props on
 * `LAYER_PROP`, so a sim standing on the fridge is drawn in front of it.
 * Picking the fridge there would mean clicking a sim and selecting the
 * furniture it is standing on.
 *
 * **Among two sims on one tile the earlier row wins**, for the same
 * reason: they share a layer and therefore a depth, `depthCompare` is
 * `less`, and an equal depth is not less - so the first one drawn keeps the
 * pixel and the later one is rejected. Draw order is row order. This only
 * arises under `?stress=N`, which stacks filler entities, but "whichever
 * the loop happened to see last" is not an answer worth shipping.
 *
 * Positions are the current tick's, not the interpolated ones the renderer
 * draws. A sim moves at most a quarter of a tile per tick, so the two round
 * to the same tile except within a quarter tile of a boundary, and reading
 * the authoritative position keeps picking independent of where in the
 * frame the click arrived.
 */
export function pickAt(
  source: PickSource,
  tileX: number,
  tileY: number,
): Pick | null {
  const count = source.count;
  const positions = source.positions();
  const kinds = source.kinds();
  const ids = source.ids();
  const activities = source.activities();

  let object: Pick | null = null;
  for (let row = 0; row < count; row++) {
    // The same skip as pickSprite: a worker frozen at the door tile
    // must not swallow a click aimed at the doorway's floor.
    if (activities[row] === ACTIVITY_AT_WORK) continue;
    if (Math.round(positions[row * 2]) !== tileX) continue;
    if (Math.round(positions[row * 2 + 1]) !== tileY) continue;

    if (kinds[row] === KIND_AGENT) {
      // First agent found wins and ends the scan: it is the one drawn in
      // front, and nothing later in the buffer can outrank it.
      return { entity: ids[row], isAgent: true };
    }
    // Remembered but not returned, in case a sim is standing on it.
    object ??= { entity: ids[row], isAgent: false };
  }
  return object;
}

/**
 * The command a left click means.
 *
 * - A sim: select it. Selection lives in the simulation ([D-5]), so this is
 *   a command like everything else rather than a variable in the shell.
 * - An object with a sim selected: direct that sim to use it **ahead of
 *   whatever it was doing and whatever is waiting**. With `additive` -
 *   ctrl or cmd held - the instruction waits its turn at the back
 *   instead, without a limit on the number of waiting orders.
 * - An object with nothing selected: nothing. There is no sim to direct,
 *   and selecting furniture is not a thing the game has a meaning for.
 * - Bare floor or a wall: clear the selection.
 *
 * # Why a plain click goes first, and no longer replaces
 *
 * A plain click appended until [I3] in
 * `docs/specs/2026-07-30-selection-and-input-design.md`, which reversed
 * it on one observation: **the common case is correcting yourself and the
 * rare case is planning a sequence**, so the plain gesture should be the
 * correction and the modifier should be the plan. [I3] made the correction
 * a REPLACE - cancel everything, then the new order - and that threw away
 * every order the player had queued the moment they gave one without the
 * modifier. [I-plain-order-goes-first] keeps the correction immediate and
 * keeps the plan: the plain order goes to the FRONT of the queue and the
 * waiting orders resume behind it. Only an explicit cancel - Clear orders,
 * or the action menu's cancel row - empties a queue.
 *
 * The simulation understands both placements as commands of their own,
 * `UseObjectFirst` and `UseObject`, so `dispatch` sends exactly one
 * command per click and no cancel.
 * `a_front_order_preempts_the_running_interaction_and_the_interrupted_order_resumes_afterwards`
 * in `crates/terri-sim/src/systems/command.rs` is what pins the front
 * placement's meaning.
 *
 * **`additive` is the gesture, not the modifier key.** Which physical keys
 * produce it is `attachPointerInput`'s business, and it accepts two of
 * them for a reason worth reading there.
 *
 * **Empty floor clearing the selection is a choice, not a fallback.** It is
 * the only way the player can reach `Select(None)`, and the alternative -
 * ignoring the click - leaves no way to put the need panel away. The cost
 * is that a near-miss on a sim deselects it; the play notes are where that
 * gets judged.
 *
 * Directing does NOT change the selection, so a player can ctrl-click three
 * objects in a row and queue all three for the sim they are watching.
 *
 * **A left click names the object's default interaction**: a click names
 * an OBJECT, and its default is what content says that object is for when
 * the player has not chosen - the first interaction unless content names
 * another. Choosing is what the right-click flyout is for, and
 * `dispatchMenuAction` is where a row's own index enters.
 */
export function resolveLeftClick(
  pick: Pick | null,
  selected: number | null,
  additive: boolean,
  interaction = LEFT_CLICK_INTERACTION,
): ClickAction {
  if (pick === null) return { kind: 'select', entity: null };
  if (pick.bookCopy !== undefined) return { kind: 'none' };
  if (pick.isAgent) return { kind: 'select', entity: pick.entity };
  if (selected === null) return { kind: 'none' };
  if (pick.cleanup) return { kind: 'clean', agent: selected, ...pick.cleanup, placement: additive ? 'back' : 'front' };
  return {
    kind: 'use',
    agent: selected,
    object: pick.entity,
    interaction,
    placement: additive ? 'back' : 'front',
  };
}

/**
 * The interaction a left click names when the object has no named default:
 * its first. Not a tuning knob - it is the arithmetic identity of "the first
 * entry in a list" - so it does not belong in `content/tuning.toml`.
 */
const LEFT_CLICK_INTERACTION = 0;

/** The subset of `SimBridge` the click handler dispatches through. */
export interface CommandSink {
  cleanChore?(person:number,kind:number,target:number,first:boolean):boolean;
  cleanDishes?(agent: number, surface: number, dishes: readonly number[] | null): boolean;
  cleanDishesFirst?(agent: number, surface: number, dishes: readonly number[] | null): boolean;
  readBook?(agent: number, object: number, action: string, title: string, front: boolean): boolean;
  select(entityIndex: number | null): boolean;
  /**
   * `interaction` is required, matching `SimBridge.useObject`. A default of
   * 0 here would let a caller omit it and silently direct the sim at the
   * object's first verb rather than the one the gesture named.
   */
  useObject(agent: number, object: number, interaction: number): boolean;
  /** The same order placed at the FRONT of the queue; `SimBridge.useObjectFirst`. */
  useObjectFirst(agent: number, object: number, interaction: number): boolean;
  /** Matching `SimBridge.talkTo`; `interaction` indexes the social vocabulary. */
  talkTo(agent: number, target: number, interaction: number): boolean;
  /** The same talk placed at the FRONT of the queue; `SimBridge.talkToFirst`. */
  talkToFirst(agent: number, target: number, interaction: number): boolean;
  cancelIntents(agent: number): boolean;
  selectedIndex(): number | null;
  isVisitor?(entity: number): boolean;
}

/**
 * Applies a resolved action. Separated so the resolution can be tested
 * without a bridge.
 *
 * One command per action. A `'front'` placement is `useObjectFirst` and a
 * `'back'` placement is `useObject`; the simulation puts the order where
 * the command says, so there is no cancel to send and no ordering between
 * two commands to get right. The cancel-then-use pair this replaced was
 * how a plain click emptied the queue, which
 * [I-plain-order-goes-first] stopped.
 */
export function dispatch(sink: CommandSink, action: ClickAction): boolean | null {
  switch (action.kind) {
    case 'clean':
      return sendClean(sink, action.agent, action.surface, action.dishes, action.placement);
    case 'select':
      return sink.select(action.entity);
    case 'use':
      return sendUse(sink, action.agent, action.object, action.interaction, action.placement);
    case 'none':
      return null;
  }
}

/** `useObjectFirst` or `useObject`, by placement. */
function sendUse(
  sink: CommandSink,
  agent: number,
  object: number,
  interaction: number,
  placement: OrderPlacement,
): boolean {
  return placement === 'front'
    ? sink.useObjectFirst(agent, object, interaction)
    : sink.useObject(agent, object, interaction);
}

function sendClean(sink: CommandSink, agent: number, surface: number, dishes: readonly number[] | null, placement: OrderPlacement): boolean {
  return (placement === 'front' ? sink.cleanDishesFirst?.(agent, surface, dishes) : sink.cleanDishes?.(agent, surface, dishes)) ?? false;
}

/** `talkToFirst` or `talkTo`, by placement. */
function sendTalk(
  sink: CommandSink,
  agent: number,
  target: number,
  interaction: number,
  placement: OrderPlacement,
): boolean {
  return placement === 'front'
    ? sink.talkToFirst(agent, target, interaction)
    : sink.talkTo(agent, target, interaction);
}

/** Everything a click handler needs of its sim: pick from it, command it. */
export type InputTarget = CommandSink & PickSource;

/**
 * What the flyout reads: the labels of one object's own interactions, in
 * interaction-index order. `SimBridge` satisfies it structurally, and an
 * EMPTY array is the normal answer for a sim, a stale index, or an object
 * with nothing to offer.
 */
export interface InteractionSource {
  canRecoverBook?(copy: number): boolean;
  pendingBookCommands?(): number;
  choreOptions?(entity:number):Uint32Array;
  floorChoreAt?(x:number,y:number):Uint32Array;
  activeCardGames?(): readonly { readonly table: number }[];
  cardGameSetup?(host: number, table: number): unknown;
  entityCardGame?(entity: number): { readonly table: number } | null;
  activeGathering?(): unknown;
  interactionLabels(entity: number): readonly string[];
  /**
   * What to call the thing under the pointer, for the flyout's heading.
   *
   * Read on every open like the labels beside it, per [D-5]: the shell
   * holds no copy of a name the simulation owns. Empty for anything
   * without an authored name, which the surface renders as no heading
   * rather than as a blank line.
   */
  entityName(entity: number): string;
  objectDetails?(entity: number): import('./ui/object-identity.js').ObjectDetails | undefined;
  /**
   * The social vocabulary's labels, index-ordered - the rows for a
   * flyout over a fellow SIM, per [A-11]'s "interact with other Sims".
   * Read on every open like `interactionLabels`, per [D-5].
   */
  socialLabels(): readonly string[];
}

/** Everything a right click needs: pick, read the labels, command. */
export type MenuTarget = InputTarget & InteractionSource;

/** What a right click drives on the flyout. `ObjectMenu` satisfies it. */
export interface MenuController {
  open(menu: Menu, clientX: number, clientY: number): void;
  close(): void;
}

/** A point in canvas drawing-buffer pixels, which is the space the camera works in. */
export interface CanvasPoint {
  readonly x: number;
  readonly y: number;
}

/**
 * The whole of a left click, given the canvas point it landed on.
 *
 * This exists as its own function so that the composition is testable and
 * not only its three parts: pick, resolve, dispatch is an order that can be
 * got wrong - reading the selection AFTER dispatching a `select`, say, would
 * make the first click on an object direct the sim the player had just
 * stopped looking at. There is no DOM in it, matching how `time-controls.ts`
 * keeps its testable half separate from its wiring.
 *
 * It takes a **point, not a tile**, because `pickSprite` needs the pixel: the
 * player aims at a drawn sprite and a tile is a different place, by up to two
 * tiles for something as tall as a sim. `null` is a click that could not be
 * placed at all, and it does nothing rather than clearing the selection.
 *
 * `onOrderAttempt` runs after resolution and before dispatch. The UI uses
 * that boundary to clear its command announcement before this attempt can
 * produce another simulation-authored result; selection and empty-floor
 * clicks do not clear an order message.
 */
export function handleLeftClick(
  target: InputTarget,
  point: CanvasPoint | null,
  originX: number,
  originY: number,
  additive: boolean,
  scale = 1,
  reducedMotion = false,
  onOrderAttempt: () => void = () => {},
  onBookPicked: (copy: number) => void = () => {},
  displayedPick:Pick|null|undefined=undefined,
  onVisitorPicked: (entity: number) => void = () => {},
): LeftClickOutcome {
  if (point === null) return { kind: 'none' };
  const pick = displayedPick===undefined?pickSprite(
    target,
    point.x,
    point.y,
    originX,
    originY,
    scale,
    reducedMotion,
  ):displayedPick;
  if (pick?.bookCopy !== undefined) { onBookPicked(pick.bookCopy); return { kind: 'none' }; }
  if (pick !== null && pick.isAgent && target.isVisitor?.(pick.entity) === true) {
    onVisitorPicked(pick.entity);
    return { kind: 'none' };
  }
  const interaction = pick !== null && !pick.isAgent
    ? target.defaultInteraction?.(pick.entity) ?? LEFT_CLICK_INTERACTION
    : LEFT_CLICK_INTERACTION;
  const action = resolveLeftClick(pick, target.selectedIndex(), additive, interaction);
  if (action.kind === 'none') return { kind: 'none' };
  if (action.kind === 'use' || action.kind === 'clean') onOrderAttempt();
  const accepted = dispatch(target, action) === true;
  return action.kind === 'select'
    ? { kind: 'selection', accepted }
    : { kind: 'order', accepted };
}

/**
 * A pointer event's position in canvas drawing-buffer pixels, or `null` if the
 * canvas has no area.
 *
 * The ratio between the rect and the drawing buffer is applied rather than
 * assumed to be 1, which makes this correct at any browser zoom and any device
 * pixel ratio: the camera offsets are in buffer pixels and the rect is in CSS
 * pixels, so their ratio is exactly the correction needed.
 *
 * `null` rather than dividing by a zero-sized rect: the quotient would be
 * `Infinity`, no sprite box would contain it, and the click would read as bare
 * floor and clear the selection.
 */
export function clientToCanvas(
  clientX: number,
  clientY: number,
  rect: ViewRect,
  canvasWidth: number,
  canvasHeight: number,
): CanvasPoint | null {
  if (rect.width <= 0 || rect.height <= 0) return null;
  return {
    x: ((clientX - rect.left) * canvasWidth) / rect.width,
    y: ((clientY - rect.top) * canvasHeight) / rect.height,
  };
}

/**
 * The inverse of `clientToCanvas`: a drawing-buffer point as client pixels,
 * for HTML placed over the game view ([PA-place] in
 * `docs/specs/2026-09-22-placement-buttons.md`). The buffer is the canvas's
 * CSS size times the device pixel ratio, so a buffer point is divided back
 * down; on a phone at a ratio of 3 a raw buffer point would land three
 * times too far from the corner. Null for a canvas with no size, as there.
 */
export function canvasToClient(
  bufferX: number,
  bufferY: number,
  rect: ViewRect,
  canvasWidth: number,
  canvasHeight: number,
): CanvasPoint | null {
  if (rect.width <= 0 || rect.height <= 0 || canvasWidth <= 0 || canvasHeight <= 0) return null;
  return {
    x: rect.left + (bufferX * rect.width) / canvasWidth,
    y: rect.top + (bufferY * rect.height) / canvasHeight,
  };
}

/**
 * A right click, as much of `MouseEvent` as the handler needs: where it
 * landed on the page, and the ability to suppress the browser's own menu.
 */
export interface RightClickEvent {
  readonly clientX: number;
  readonly clientY: number;
  preventDefault(): void;
}

/**
 * The rows a right click should open, or `null` for no menu at all.
 *
 * Three cases, and the middle one is the decision [I4] left open:
 *
 *  - **nothing selected: no menu.** Every row acts on the selected sim -
 *    the interactions direct it and the cancel releases it - so with no
 *    selection a menu could only be a list of things that do nothing. The
 *    alternative the spec offered was to draw the rows disabled, and that
 *    was rejected here: a menu whose every row is greyed out explains
 *    nothing about why, and the player's actual next move is to click a
 *    sim, which an open menu is in the way of. The browser's own menu is
 *    still suppressed, so the gesture is inert rather than jarring.
 *  - **an object: its interactions, then the cancel.**
 *  - **a DIFFERENT sim: the social vocabulary, then the cancel** - the
 *    [A-11] talk command's front door.
 *  - **the selected sim itself, bare floor or a wall: the cancel
 *    alone.** Right click used to cancel from anywhere, and [I4] moved
 *    that binding into the menu rather than deleting it; a menu that
 *    only appeared over furniture would take the cancel away everywhere
 *    else. One row is a thin menu and it is strictly more than the
 *    gesture used to offer, because it now says what it is about to do
 *    before it does it.
 *
 * The labels are read from the simulation on every open rather than cached,
 * so a menu cannot show an object's old interaction list ([D-5]).
 */
export function resolveRightClick(
  target: MenuTarget,
  point: CanvasPoint | null,
  originX: number,
  originY: number,
  scale = 1,
  reducedMotion = false,
  displayedPick:Pick|null|undefined=undefined,
): Menu | null {
  const pick = displayedPick!==undefined?displayedPick:
    point === null
      ? null
      : pickSprite(
          target,
          point.x,
          point.y,
          originX,
          originY,
          scale,
          reducedMotion,
        );
  if (pick === null) {
    if (target.selectedIndex() === null) return null;
    if(point&&target.floorChoreAt){const [x,y]=screenToWorld(point.x,point.y,originX,originY,scale);const floor=target.floorChoreAt(Math.round(x),Math.round(y));if(floor.length===2)return floorMenuEntries(floor[0],floor[1]);}
    return NOTHING_MENU;
  }
  if (pick.bookCopy !== undefined) return { title: 'Book', book: pick.bookCopy, entries: [{ label: 'Recover book', enabled: (target.canRecoverBook?.(pick.bookCopy) ?? false) && (target.pendingBookCommands?.() ?? 0) === 0, action: { kind: 'recover-book', copy: pick.bookCopy } }] };
  if (pick.isAgent) {
    const inCardGame = target.entityCardGame?.(pick.entity) != null;
    const visitor = target.isVisitor?.(pick.entity) === true;
    if (target.selectedIndex() === null) {
      if (!inCardGame && !visitor) return null;
      const entries: MenuEntry[] = [];
      if (inCardGame) {
        entries.push({ label: 'View card game', enabled: true, action: { kind: 'view-card-game', entity: pick.entity } });
      }
      if (visitor) {
        entries.push({ label: 'View get-together', enabled: true, action: { kind: 'view-gathering' } });
      }
      return {
        title: target.entityName(pick.entity),
        person: pick.entity,
        entries,
      };
    }
    // The selected sim itself: nothing to do but close, unless in a card game. A DIFFERENT
    // sim: the social vocabulary - "walk over and chat" - which is the
    // [A-11] talk command's front door. The comparison is by entity
    // index because that is what selection stores and what the TalkTo
    // command will carry.
    if (pick.entity === target.selectedIndex()) {
      return inCardGame
        ? {
            title: target.entityName(pick.entity),
            person: pick.entity,
            entries: [
              { label: 'View card game', enabled: true, action: { kind: 'view-card-game', entity: pick.entity } },
              NOTHING,
            ],
          }
        : NOTHING_MENU;
    }
    return socialMenuEntries(
      target.entityName(pick.entity),
      target.socialLabels(),
      pick.entity,
      inCardGame,
      visitor,
    );
  }
  if (pick.cleanup) return dishMenuEntries(pick.cleanup.surface, pick.cleanup.dishes, target.selectedIndex() !== null);
  return surfaceMenuEntries(target, pick.entity);
}

/**
 * The whole of a right click: **open the flyout for whatever is under the
 * pointer**, and never let the browser menu open over the lot.
 *
 * `preventDefault` runs first and unconditionally, before the selection is
 * even read. A right click that does nothing is fine; one that opens the
 * context menu over the game is not, and the version of this that checks
 * the selection first pops the browser menu whenever nothing is selected -
 * which is now the common case for a right click that opens no flyout.
 *
 * A right click that resolves to no menu **closes** any menu already open,
 * rather than leaving it. Otherwise a right click on empty floor with
 * nothing selected would leave a menu from a previous click sitting over
 * the lot, still live, still naming an object the player has moved on from.
 */
export function handleRightClick(
  target: MenuTarget,
  menu: MenuController,
  event: RightClickEvent,
  point: CanvasPoint | null,
  originX: number,
  originY: number,
  scale = 1,
  reducedMotion = false,
  displayedPick:Pick|null|undefined=undefined,
): void {
  event.preventDefault();
  const entries = resolveRightClick(
    target,
    point,
    originX,
    originY,
    scale,
    reducedMotion,
    displayedPick,
  );
  if (entries === null) {
    menu.close();
    return;
  }
  menu.open(entries, event.clientX, event.clientY);
}

/**
 * Applies a picked menu row.
 *
 * The selected sim is read HERE rather than captured when the menu opened,
 * for the same [D-5] reason the labels are re-read: between opening a menu
 * and picking from it the player may have selected someone else, or the
 * sim may have gone away. Reading now means the row acts on whoever the
 * simulation currently says is selected, or on nobody.
 *
 * This helper defaults to the FRONT when no placement is supplied.
 * The player control starts in Queue mode, so normal UI orders append.
 * `main.ts` passes `'back'` when the visible Queue mode is on OR when Ctrl
 * or Cmd was held on the row itself (the surface reports that with the
 * pick), so touch, keyboard and desktop players all have the same append
 * operation.
 * **The placement applies to talk rows exactly as to object rows.** An
 * earlier build sent a cancel before every talk regardless of Queue mode,
 * so five Chat picks were one chat five times over; that is the report
 * [I-plain-order-goes-first] answers, and `sendTalk` is where both
 * placements now reach the simulation.
 *
 * **The row's own interaction index is what is sent**, which is the only
 * thing that makes a second row mean anything: the rows come back from the
 * simulation in interaction order, `menuEntries` numbers them by position,
 * and that number goes into the command unchanged. Substituting 0 here
 * would leave a flyout whose every row did the same thing, and it would
 * look correct on every object the game currently ships because each has
 * exactly one row above the cancel.
 *
 * `onOrderAttempt` runs before either order variant sends its command. The
 * cancel row is control input, not a new order, so it does not fire the
 * callback. Both pointer and keyboard menu activation enter here.
 */
export function dispatchMenuAction(
  sink: CommandSink,
  action: MenuAction,
  placement: OrderPlacement = 'front',
  onOrderAttempt: () => void = () => {},
): boolean {
  if (action.kind === 'build' || action.kind === 'buy-book' || action.kind === 'sell-book' || action.kind === 'recover-book' || action.kind === 'play-cards' || action.kind === 'view-card-game' || action.kind === 'plan-gathering' || action.kind === 'view-gathering') return false;
  const agent = sink.selectedIndex();
  if (agent === null) return false;
  if (action.kind !== 'cancel') onOrderAttempt();
  switch (action.kind) {
    case 'chore':return sink.cleanChore?.(agent,action.choreKind,action.target,placement==='front')??false;
    case 'clean':
      return sendClean(sink, agent, action.surface, action.dishes, placement);
    case 'read':
      return sink.readBook?.(agent, action.object, action.action, action.title, placement === 'front') ?? false;
    case 'use':
      return sendUse(sink, agent, action.object, action.interaction, placement);
    case 'talk':
      return sendTalk(sink, agent, action.target, action.interaction, placement);
    case 'cancel':
      return sink.cancelIntents(agent);
  }
}

/**
 * What the wiring drives on the flyout beyond opening and closing it: the
 * two dismissals that arrive from the document rather than from the canvas.
 * `ObjectMenu` satisfies it.
 */
export interface MenuHandle extends MenuController {
  handleKey(key: string): boolean;
  pointerDown(insideMenu: boolean): void;
}

/**
 * Wires the canvas and document to the handlers above. Event-port tests cover
 * editing interception alongside the existing gesture and action handlers.
 *
 * `contextmenu` is the right-click event rather than `mousedown` with
 * `button === 2`, because it is the one the browser menu hangs off: handling
 * the other and not this one pops the menu over the lot on every right
 * click.
 *
 * # The two dismissals live on the document, not the canvas
 *
 * Escape and click-away have to fire wherever the pointer or the focus is,
 * and the flyout deliberately sits outside the canvas in the DOM. A
 * `keydown` on the canvas would need the canvas focused, which it never is;
 * a `pointerdown` on the canvas would miss a click on the HUD.
 *
 * `pointerdown` rather than `click` for the dismissal, because it has to
 * beat the row's own `click` in the ordering - and `menuRoot.contains` is
 * what keeps a pointer-down on a row from closing the menu before that
 * click arrives. A dismissing click on the canvas is NOT swallowed: it
 * closes the menu and also acts, on the grounds that a player who clicks a
 * sim while a menu is open meant to click the sim.
 *
 * # Ctrl and cmd both append
 *
 * [I3] names ctrl-click, and this accepts `metaKey` as well. On macOS
 * `ctrl`-click IS the context-menu gesture - the browser fires
 * `contextmenu` for it - so a mac player can never produce a plain
 * ctrl-click at all, and cmd is that platform's modifier for the same
 * meaning everywhere else. Accepting only `ctrlKey` would leave macOS with
 * no way to queue a second instruction and no indication why.
 *
 * # The camera is a live reference, and gestures go back through callbacks
 *
 * The handlers used to read `originX`/`originY` from the closure, which was
 * right while both were fixed for the session. The camera made them live:
 * every gesture reads `camera` AT EVENT TIME, so a click after a zoom or a
 * drag picks against the projection the player is looking at. The gestures
 * never write the camera themselves - they hand new values to `gestures`,
 * because the camera's owner (`main.ts`) also owns the clamp and the dirty
 * flag that rebuilds the origin-baked static geometry, and a value written
 * here would move the sprites one frame before the floor.
 *
 * # Three camera routes, one state
 *
 * - **Wheel**: smooth multiplicative steps via `wheelZoom`, wheel-up in,
 *   ANCHORED AT THE CURSOR - the point under the wheel stays put.
 *   `preventDefault`, so the page never scrolls under the lot.
 * - **Pinch**: two pointers tracked by id via Pointer Events - not the
 *   iOS-only `gesturechange` - so Android Chrome and iOS Safari take the
 *   same path. The scale is anchored to the gesture's START (see
 *   `pinchZoom`) and to the fingers' MIDPOINT, whose movement also pans -
 *   one gesture, both hands of the map idiom. `touch-action: none` in the
 *   page CSS keeps the browser from claiming it for page-pinch first.
 * - **Drag**: one finger or the mouse's primary button pans, in buffer
 *   pixels so a drag moves the world exactly as far as the pointer moved.
 *   Below `DRAG_THRESHOLD_PX` of total travel it is still a click, which
 *   is what keeps a slightly shaky tap a selection rather than a
 *   one-pixel pan that eats it.
 *
 * A pan or a pinch must not ALSO select: the pointer lifting fires a
 * `click` on some browsers, and a camera gesture that ends by selecting
 * whatever was under a finger reads as a haunted camera. Either gesture
 * poisons the NEXT click, which is consumed and cleared.
 */
export interface CameraGestures {
  /** Zoom to `scale` holding buffer point (anchorX, anchorY) still. */
  zoomAt(anchorX: number, anchorY: number, scale: number): void;
  /** Move the origin by a buffer-pixel delta. */
  panBy(dx: number, dy: number): void;
}

/** A long press opens the same choices as a desktop right click. */
export const LONG_PRESS_MS = 500;

export interface LongPressScheduler {
  after(delayMs: number, callback: () => void): unknown;
  cancel(handle: unknown): void;
}

const BROWSER_LONG_PRESS_SCHEDULER: LongPressScheduler = {
  after(delayMs, callback) {
    return globalThis.setTimeout(callback, delayMs);
  },
  cancel(handle) {
    globalThis.clearTimeout(handle as ReturnType<typeof setTimeout>);
  },
};

/**
 * Timer and movement state for one touch long press.
 *
 * The class is free of DOM types so the timing contract can be tested without
 * buying a browser-shaped test dependency. A second finger, a drag, a lift,
 * or a cancellation all disarm the pending menu.
 */
export class LongPressGesture {
  private pointerId: number | null = null;
  private startX = 0;
  private startY = 0;
  private timer: unknown = null;

  constructor(
    private readonly fire: (clientX: number, clientY: number, pointerId: number) => void,
    private readonly scheduler: LongPressScheduler = BROWSER_LONG_PRESS_SCHEDULER,
    private readonly delayMs = LONG_PRESS_MS,
    private readonly movementLimitPx = DRAG_THRESHOLD_PX,
  ) {}

  begin(pointerId: number, clientX: number, clientY: number): void {
    this.cancel();
    this.pointerId = pointerId;
    this.startX = clientX;
    this.startY = clientY;
    this.timer = this.scheduler.after(this.delayMs, () => {
      if (this.pointerId === null) return;
      const x = this.startX;
      const y = this.startY;
      const pointerId = this.pointerId;
      this.pointerId = null;
      this.timer = null;
      this.fire(x, y, pointerId);
    });
  }

  move(pointerId: number, clientX: number, clientY: number): void {
    if (pointerId !== this.pointerId) return;
    if (
      pointerDistance(this.startX, this.startY, clientX, clientY) >
      this.movementLimitPx
    ) {
      this.cancel();
    }
  }

  end(pointerId: number): void {
    if (pointerId === this.pointerId) this.cancel();
  }

  cancel(): void {
    if (this.timer !== null) this.scheduler.cancel(this.timer);
    this.pointerId = null;
    this.timer = null;
  }
}

/**
 * The lot's bottommost tile on screen: the corner whose drawn centre is lowest.
 * With the shipped projection that is the south corner on the street edge,
 * `(width - 1, height - 1)`, the largest `x + y`. `depth` is a tile's screen
 * height in the current view and is the only thing that says which corner is
 * lowest, so a view that turned the lot would name the new one without a
 * second rule to keep in step.
 */
export function bottomTile(
  width: number,
  height: number,
  depth: (x: number, y: number) => number = (x, y) => screenY(x, y, 0),
): [number, number] {
  const corners: [number, number][] = [[0, 0], [width - 1, 0], [0, height - 1], [width - 1, height - 1]];
  return corners.reduce((lowest, corner) => depth(corner[0], corner[1]) > depth(lowest[0], lowest[1]) ? corner : lowest);
}

/**
 * The touch route into the admin panel ([AP-web-touch]): a long press on the
 * lot's bottom tile, outside Build mode, opens it instead of the object menu.
 */
export interface AdminCornerPress {
  /** Opens the panel. */
  open(): void;
  /** The lot's current width and height in tiles; read at each press, since a land purchase changes it. */
  lotSize(): readonly [number, number];
}

export interface CanvasEditInput {

  active(): boolean;
  /** Invalidates a deferred pick when tools change inside active Build. */
  mode?(): string | number;
  /**
   * `world` is the unrounded floor point, for tools that pick a line between
   * tiles; `point` is the canvas pixel, for tools that hit what is drawn there.
   */
  click(pick: Pick | null, tile: readonly [number, number] | null,
    world: readonly [number, number] | null, point?: CanvasPoint | null): void;
  /** A mouse moving over the canvas with no button down, or null once it leaves. */
  hover?(point: CanvasPoint | null): void;
}

export function attachPointerInput(
  canvas: HTMLCanvasElement,
  target: MenuTarget,
  menu: MenuHandle,
  menuRoot: Node,
  camera: Readonly<Camera>,
  gestures: CameraGestures,
  additiveMode: () => boolean = () => false,
  onCommandRejected: (kind: RejectedCommandKind) => void = () => {},
  reducedMotion: () => boolean = () => false,
  onOrderAttempt: () => void = () => {},
  onCommandAccepted: (kind: RejectedCommandKind) => void = () => {},
  editing?: CanvasEditInput,
  onBookPicked: (copy: number) => void = () => {},
  displayedPick?:(point:CanvasPoint)=>Promise<Pick|null|undefined>,
  adminCorner?: AdminCornerPress,
  onVisitorPicked: (entity: number) => void = () => {},
): void {
  let pickGeneration=0;
  const withPick=(point:CanvasPoint|null,apply:(pick:Pick|null|undefined)=>void)=>{
    const generation=++pickGeneration;
    if(!displayedPick||!point){apply(undefined);return;}
    const originX=camera.originX,originY=camera.originY,scale=camera.scale,width=canvas.width,height=canvas.height,mode=editing?.active(),tool=editing?.mode?.(),selected=target.selectedIndex();
    void displayedPick(point).then(pick=>{
      if(pick!==undefined&&generation===pickGeneration&&camera.originX===originX&&camera.originY===originY&&camera.scale===scale&&canvas.width===width&&canvas.height===height&&editing?.active()===mode&&editing?.mode?.()===tool&&target.selectedIndex()===selected)apply(pick);
    }).catch(error=>{
      console.error('Displayed scene selection failed',error);if(generation===pickGeneration)onCommandRejected('selection');
    });
  };
  const canvasPoint = (event: {
    clientX: number;
    clientY: number;
  }): CanvasPoint | null =>
    clientToCanvas(
      event.clientX,
      event.clientY,
      canvas.getBoundingClientRect(),
      canvas.width,
      canvas.height,
    );
  /** Client-to-buffer pixel ratio, live because the window resizes. */
  const bufferRatio = (): number => {
    const rect = canvas.getBoundingClientRect();
    return rect.width > 0 ? canvas.width / rect.width : 1;
  };

  // The gesture state: every touching pointer plus at most one mouse
  // drag, by pointer id. `moved` accumulates total travel so the click
  // threshold judges the WHOLE gesture, not the last event.
  const pointers = new Map<
    number,
    { x: number; y: number; startX: number; startY: number }
  >();
  let touchCount = 0;
  let moved = 0;
  let pinchStartDistance = 0;
  let pinchStartScale = 1;
  let suppressNextClick = false;
  let menuOpeningPointer: number | null = null;
  let lastReleasedPointer: number | null = null;
  /** Whether a press at these client pixels lands on the lot's bottom tile. */
  const pressedBottomTile = (clientX: number, clientY: number, [width, height]: readonly [number, number]): boolean => {
    const tile = clientToTile(clientX, clientY, canvas.getBoundingClientRect(), canvas.width, canvas.height,
      camera.originX, camera.originY, camera.scale);
    if (tile === null) return false;
    const [bottomX, bottomY] = bottomTile(width, height);
    return tile[0] === bottomX && tile[1] === bottomY;
  };
  const longPress = new LongPressGesture((clientX, clientY, pointerId) => {
    if (editing?.active()) return;
    suppressNextClick = true;
    menuOpeningPointer = pointerId;
    canvas.focus();
    if (adminCorner && pressedBottomTile(clientX, clientY, adminCorner.lotSize())) {
      adminCorner.open();
      return;
    }
    const point=canvasPoint({clientX,clientY});
    withPick(point,pick=>handleRightClick(
      target,
      menu,
      { clientX, clientY, preventDefault() {} },
      point,
      camera.originX,
      camera.originY,
      camera.scale,
      reducedMotion(),
      pick,
    ));
  });

  const touchPoints = () => [...pointers.values()].slice(0, 2);
  const spread = (): number => {
    const [a, b] = touchPoints();
    return pointerDistance(a.x, a.y, b.x, b.y);
  };
  const midpoint = (): { x: number; y: number } => {
    const [a, b] = touchPoints();
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  };

  canvas.addEventListener('pointerdown', (event) => {
    const isTouch = event.pointerType === 'touch';
    // The mouse pans with its primary button OR the middle one - the
    // owner asked for both, and middle-drag is the desktop-native pan
    // gesture anyway. A right-button drag still belongs to the flyout.
    if (!isTouch && event.button !== 0 && event.button !== 1) return;
    // A completed touch drag need not emit a compatibility click. Its
    // suppression belongs to that gesture, not the next deliberate tap.
    if (pointers.size === 0) suppressNextClick = false;
    if (event.button === 1) {
      // Otherwise the browser starts autoscroll and the two gestures
      // fight over the same motion.
      event.preventDefault();
    }
    pointers.set(event.pointerId, {
      x: event.clientX,
      y: event.clientY,
      startX: event.clientX,
      startY: event.clientY,
    });
    if (isTouch) {
      touchCount++;
      if (touchCount === 1 && !editing?.active()) {
        longPress.begin(event.pointerId, event.clientX, event.clientY);
      } else {
        longPress.cancel();
      }
    }
    moved = 0;
    // Capture, so a drag that leaves the canvas keeps panning instead
    // of stranding mid-gesture.
    canvas.setPointerCapture(event.pointerId);
    if (isTouch && touchCount === 2) {
      pinchStartDistance = spread();
      pinchStartScale = camera.scale;
      suppressNextClick = true;
    }
  });

  canvas.addEventListener('pointermove', (event) => {
    const entry = pointers.get(event.pointerId);
    if (!entry) {
      if (event.pointerType === 'mouse' && pointers.size === 0 && editing?.active()) {
        editing.hover?.(canvasPoint(event));
      }
      return;
    }
    if (event.pointerType === 'touch') {
      longPress.move(event.pointerId, event.clientX, event.clientY);
    }
    const dx = event.clientX - entry.x;
    const dy = event.clientY - entry.y;
    const beforeMid =
      event.pointerType === 'touch' && touchCount === 2 ? midpoint() : null;
    entry.x = event.clientX;
    entry.y = event.clientY;
    moved += Math.hypot(dx, dy);

    if (event.pointerType === 'touch' && touchCount === 2) {
      // Pinch: the midpoint's travel pans and the spread's ratio zooms,
      // both in one move event - the standard two-finger map gesture.
      const mid = midpoint();
      const ratio = bufferRatio();
      if (beforeMid) {
        gestures.panBy(
          (mid.x - beforeMid.x) * ratio,
          (mid.y - beforeMid.y) * ratio,
        );
      }
      const anchor = canvasPoint({ clientX: mid.x, clientY: mid.y });
      const next = pinchZoom(pinchStartScale, pinchStartDistance, spread());
      if (anchor) gestures.zoomAt(anchor.x, anchor.y, next);
      return;
    }

    // One pointer: a pan once the travel says so. The threshold is on
    // TOTAL travel, so a slow deliberate drag cannot sneak under it one
    // pixel at a time.
    if (pointers.size === 1 && moved > DRAG_THRESHOLD_PX) {
      suppressNextClick = true;
      const ratio = bufferRatio();
      gestures.panBy(dx * ratio, dy * ratio);
    }
  });

  const endPointer = (event: PointerEvent): void => {
    longPress.end(event.pointerId);
    if (pointers.delete(event.pointerId) && event.pointerType === 'touch') {
      touchCount = Math.max(0, touchCount - 1);
    }
  };
  canvas.addEventListener('pointerup', endPointer);
  canvas.addEventListener('pointercancel', endPointer);
  canvas.addEventListener('pointerleave', (event) => {
    if (event.pointerType === 'mouse') editing?.hover?.(null);
  });

  canvas.addEventListener(
    'wheel',
    (event) => {
      event.preventDefault();
      const anchor = canvasPoint(event);
      if (!anchor) return;
      gestures.zoomAt(
        anchor.x,
        anchor.y,
        wheelZoom(camera.scale, event.deltaY),
      );
    },
    // Required for `preventDefault` to be legal on a wheel listener:
    // they are passive by default on the document tree.
    { passive: false },
  );

  canvas.addEventListener('click', (event) => {
    if (suppressNextClick) {
      suppressNextClick = false;
      return;
    }
    const point=canvasPoint(event);
    withPick(point,pick=>{
    if (editing?.active()) {
      canvas.focus();
      const rect = canvas.getBoundingClientRect();
      editing.click(pick!==undefined?pick:point ? pickSprite(target, point.x, point.y, camera.originX,
        camera.originY, camera.scale, reducedMotion()) : null,
      clientToTile(event.clientX, event.clientY, rect,
        canvas.width, canvas.height, camera.originX, camera.originY, camera.scale),
      clientToWorld(event.clientX, event.clientY, rect,
        canvas.width, canvas.height, camera.originX, camera.originY, camera.scale), point);
      return;
    }
    const outcome = handleLeftClick(
      target,
      point,
      camera.originX,
      camera.originY,
      event.ctrlKey || event.metaKey || additiveMode(),
      camera.scale,
      reducedMotion(),
      onOrderAttempt,
      onBookPicked,
      pick,
      onVisitorPicked,
    );
    reportCommandOutcome(outcome, onCommandAccepted, onCommandRejected);
    });
  });

  canvas.addEventListener('contextmenu', (event) => {
    canvas.focus();
    event.preventDefault();const point=canvasPoint(event);
    withPick(point,pick=>handleRightClick(
      target,
      menu,
      event,
      point,
      camera.originX,
      camera.originY,
      camera.scale,
      reducedMotion(),
      pick,
    ));
  });

  const doc = canvas.ownerDocument;
  // A mobile browser can deliver the held finger's compatibility click to a
  // menu button that appeared under it, despite capturing pointerup on canvas.
  // Consume that gesture before any menu or canvas action receives the click.
  doc.addEventListener('pointerdown', () => {
    if (pointers.size === 0) menuOpeningPointer = null;
  }, true);
  doc.addEventListener('pointerup', event => {
    lastReleasedPointer = event.pointerId;
  }, true);
  doc.addEventListener('click', event => {
    if (menuOpeningPointer === null || event.detail === 0) return;
    const pointerId = 'pointerId' in event ? (event as PointerEvent).pointerId : lastReleasedPointer;
    if (pointerId !== menuOpeningPointer) return;
    menuOpeningPointer = null;
    suppressNextClick = false;
    event.preventDefault();
    event.stopPropagation();
  }, true);
  doc.addEventListener('pointerdown', (event) => {
    pickGeneration++;
    // `instanceof Node` rather than a cast: `event.target` is an
    // `EventTarget`, and a pointer-down on something that is not a node -
    // the window itself - must count as outside rather than throw.
    const inside =
      event.target instanceof Node && menuRoot.contains(event.target);
    menu.pointerDown(inside);
  });
  doc.addEventListener('keydown', (event) => {
    pickGeneration++;
    if (event.defaultPrevented) return;
    if (menu.handleKey(event.key)) {
      event.preventDefault();
      event.stopPropagation();
    }
  });
}

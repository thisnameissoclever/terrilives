import { ATLAS_PAGE_FILES, SPRITES } from '../render/atlas.js';
import { screenX, screenY, TILE_HALF_HEIGHT, TILE_HALF_WIDTH } from '../render/iso.js';
import { spriteDrawOffsetX, spriteDrawOffsetY } from '../render/sprite-anchors.js';
import { spriteHeight, spriteWidth } from '../render/sprite-size.js';
import { atlasTextureUrl } from '../render/sprites.js';
import { createEl } from './types.js';

export type IsoFacing = 'SE' | 'SW' | 'NW' | 'NE';

export interface IsoProp {
  readonly id: string;
  readonly label: string;
  readonly sprite: string;
  readonly facing?: IsoFacing;
  readonly x: number;
  readonly y: number;
  readonly glow?: boolean;
  readonly glowColor?: string;
  readonly statusBadge?: string;
  readonly clickable?: boolean;
  readonly selected?: boolean;
  readonly highlighted?: boolean;
  readonly highlightColor?: string;
  readonly dimFactor?: number;
}

export interface IsoRoomWindow {
  readonly wall: 'nw' | 'ne';
  readonly at: number;
  readonly lit: boolean;
}

export interface IsoRoomScene {
  readonly cols: number;
  readonly rows: number;
  readonly badgeText?: string;
  readonly badgeTone?: 'neutral' | 'live' | 'alert';
  readonly floorColorA?: string;
  readonly floorColorB?: string;
  readonly wallColorLeft?: string;
  readonly wallColorRight?: string;
  readonly wallTrimColor?: string;
  readonly ambientDim?: number;
  readonly windowGlow?: IsoRoomWindow;
  readonly props: readonly IsoProp[];
}

export interface IsoRoomView {
  readonly root: HTMLElement;
  render(scene: IsoRoomScene): void;
  setAriaLabel(label: string): void;
  destroy(): void;
}

export interface IsoRoomViewOptions {
  readonly width?: number;
  readonly height?: number;
  readonly scale?: number;
  readonly ariaLabel: string;
  readonly onSelectProp?: (propId: string) => void;
}

interface PlacedPropRect {
  readonly prop: IsoProp;
  readonly drawX: number;
  readonly drawY: number;
  readonly drawW: number;
  readonly drawH: number;
  readonly centerX: number;
  readonly groundY: number;
  readonly spriteIdx: number | null;
}

const FACING_SUFFIX: Record<IsoFacing, string> = {
  SE: '',
  SW: 'SW',
  NW: 'NW',
  NE: 'NE',
};

let spriteIndexByName: Map<string, number> | null = null;
const loadedPages = new Map<number, HTMLImageElement | 'loading' | 'error'>();
const pageListeners = new Map<number, Set<() => void>>();

function getSpriteMap(): Map<string, number> {
  if (!spriteIndexByName) {
    spriteIndexByName = new Map();
    for (let i = 0; i < SPRITES.length; i++) {
      spriteIndexByName.set(SPRITES[i].name, i);
    }
  }
  return spriteIndexByName;
}

/** Resolve an atlas sprite index with graceful base-facing fallback. */
export function resolveIsoSpriteIndex(baseName: string, facing: IsoFacing = 'SE'): number | null {
  const map = getSpriteMap();
  const suffix = FACING_SUFFIX[facing];
  if (suffix) {
    const oriented = map.get(`${baseName}${suffix}`);
    if (oriented !== undefined) return oriented;
  }
  return map.get(baseName) ?? null;
}

function getBaseUrl(): string {
  try {
    const env = (import.meta as { env?: { BASE_URL?: string } }).env;
    return env?.BASE_URL || '/';
  } catch {
    return '/';
  }
}

function ensureAtlasPage(page: number, onReady: () => void): HTMLImageElement | null {
  const existing = loadedPages.get(page);
  if (existing === 'error') {
    return null;
  }
  if (existing && existing !== 'loading') {
    return existing;
  }
  let listeners = pageListeners.get(page);
  if (!listeners) {
    listeners = new Set();
    pageListeners.set(page, listeners);
  }
  listeners.add(onReady);

  if (existing === 'loading') {
    return null;
  }
  if (typeof Image === 'undefined' || page < 0 || page >= ATLAS_PAGE_FILES.length) {
    loadedPages.set(page, 'error');
    return null;
  }

  loadedPages.set(page, 'loading');
  const img = new Image();
  img.decoding = 'async';
  img.onload = () => {
    loadedPages.set(page, img);
    const waiting = pageListeners.get(page);
    if (waiting) {
      for (const cb of waiting) cb();
    }
  };
  img.onerror = () => {
    loadedPages.set(page, 'error');
  };
  img.src = atlasTextureUrl(getBaseUrl(), page);
  return null;
}

/**
 * Isometric cutaway room renderer using real Natural Causes furniture sprites
 * (plus aligned clickable overlays so keyboard, pointer, and DOM tests share one hit map).
 */
export function createIsoRoomView(doc: Document, options: IsoRoomViewOptions): IsoRoomView {
  const width = options.width ?? 380;
  const height = options.height ?? 264;
  const dpr =
    typeof window !== 'undefined' && Number.isFinite(window.devicePixelRatio)
      ? Math.max(1, Math.min(2, window.devicePixelRatio))
      : 1;
  const root = createEl(doc, 'div', 'cm-room-viewport');
  root.setAttribute('role', 'group');
  root.setAttribute('aria-label', options.ariaLabel);

  const canvas = createEl(doc, 'canvas', 'cm-room-canvas');
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(height * dpr);

  const badge = createEl(doc, 'span', 'cm-room-badge');
  badge.hidden = true;

  const hitsLayer = createEl(doc, 'div', 'cm-room-hits');
  root.append(canvas, badge, hitsLayer);

  let currentScene: IsoRoomScene | null = null;
  let destroyed = false;

  const redraw = () => {
    if (destroyed || !currentScene) return;
    paintScene(currentScene);
  };

  function computeScale(scene: IsoRoomScene): { scale: number; originX: number; originY: number } {
    const cols = Math.max(2, scene.cols);
    const rows = Math.max(2, scene.rows);
    const spanTiles = cols + rows;
    const autoScale = Math.min(
      (width - 36) / (spanTiles * TILE_HALF_WIDTH),
      (height - 40) / (spanTiles * TILE_HALF_HEIGHT + 92),
    );
    const scale = options.scale ?? Math.max(0.55, Math.min(1.35, autoScale));
    const originX = width * 0.5 + ((rows - cols) * TILE_HALF_WIDTH * scale) * 0.5;
    const floorDepth = spanTiles * TILE_HALF_HEIGHT * scale;
    const wallHeight = 90 * scale;
    const originY = Math.round((height - (floorDepth + wallHeight)) * 0.5 + wallHeight);
    return { scale, originX, originY };
  }

  function layoutProps(scene: IsoRoomScene, scale: number, originX: number, originY: number): PlacedPropRect[] {
    const sorted = scene.props.map((prop, originalIndex) => ({ prop, originalIndex })).sort((a, b) => {
      const depthA = a.prop.x + a.prop.y;
      const depthB = b.prop.x + b.prop.y;
      if (depthA !== depthB) return depthA - depthB;
      if (a.prop.y !== b.prop.y) return a.prop.y - b.prop.y;
      return a.originalIndex - b.originalIndex;
    });

    return sorted.map(({ prop }) => {
      const tileCenterX = screenX(prop.x + 0.5, prop.y + 0.5, originX, scale);
      const tileCenterY = screenY(prop.x + 0.5, prop.y + 0.5, originY, scale);
      const idx = resolveIsoSpriteIndex(prop.sprite, prop.facing ?? 'SE');
      if (idx !== null) {
        const w = spriteWidth(idx) * scale;
        const h = spriteHeight(idx) * scale;
        const dx = spriteDrawOffsetX(idx) * scale;
        const dy = spriteDrawOffsetY(idx) * scale;
        return {
          prop,
          drawX: tileCenterX + dx - w * 0.5,
          drawY: tileCenterY + dy - h + TILE_HALF_HEIGHT * scale,
          drawW: w,
          drawH: h,
          centerX: tileCenterX,
          groundY: tileCenterY + TILE_HALF_HEIGHT * scale * 0.45,
          spriteIdx: idx,
        };
      }
      const w = 52 * scale;
      const h = 58 * scale;
      return {
        prop,
        drawX: tileCenterX - w * 0.5,
        drawY: tileCenterY + TILE_HALF_HEIGHT * scale - h,
        drawW: w,
        drawH: h,
        centerX: tileCenterX,
        groundY: tileCenterY + TILE_HALF_HEIGHT * scale * 0.45,
        spriteIdx: null,
      };
    });
  }

  function paintScene(scene: IsoRoomScene): PlacedPropRect[] {
    const { scale, originX, originY } = computeScale(scene);
    const placed = layoutProps(scene, scale, originX, originY);
    const ctx = typeof canvas.getContext === 'function' ? canvas.getContext('2d') : null;
    if (!ctx) return placed;

    if (typeof ctx.setTransform === 'function') {
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }
    ctx.clearRect(0, 0, width, height);

    // Subtle studio vignette behind the cutaway walls.
    const bgGrad = ctx.createLinearGradient(0, 0, 0, height);
    bgGrad.addColorStop(0, '#101624');
    bgGrad.addColorStop(1, '#172033');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, width, height);

    const wallH = 74 * scale;
    const cols = scene.cols;
    const rows = scene.rows;

    // Floor checkerboard tiles aligned to world integer corners.
    const floorA = scene.floorColorA ?? '#2c364b';
    const floorB = scene.floorColorB ?? '#263043';
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        const nx = screenX(c, r, originX, scale);
        const ny = screenY(c, r, originY, scale);
        const ex = screenX(c + 1, r, originX, scale);
        const ey = screenY(c + 1, r, originY, scale);
        const sx = screenX(c + 1, r + 1, originX, scale);
        const sy = screenY(c + 1, r + 1, originY, scale);
        const wx = screenX(c, r + 1, originX, scale);
        const wy = screenY(c, r + 1, originY, scale);
        ctx.beginPath();
        ctx.moveTo(nx, ny);
        ctx.lineTo(ex, ey);
        ctx.lineTo(sx, sy);
        ctx.lineTo(wx, wy);
        ctx.closePath();
        ctx.fillStyle = (c + r) % 2 === 0 ? floorA : floorB;
        ctx.fill();
        ctx.strokeStyle = 'rgba(255, 255, 255, 0.05)';
        ctx.lineWidth = 1;
        ctx.stroke();
      }
    }

    // NW wall (x = 0, y: 0..rows)
    const nw0x = screenX(0, 0, originX, scale);
    const nw0y = screenY(0, 0, originY, scale);
    const nw1x = screenX(0, rows, originX, scale);
    const nw1y = screenY(0, rows, originY, scale);
    ctx.beginPath();
    ctx.moveTo(nw0x, nw0y - wallH);
    ctx.lineTo(nw1x, nw1y - wallH);
    ctx.lineTo(nw1x, nw1y);
    ctx.lineTo(nw0x, nw0y);
    ctx.closePath();
    ctx.fillStyle = scene.wallColorLeft ?? '#323f58';
    ctx.fill();

    // NE wall (y = 0, x: 0..cols)
    const ne1x = screenX(cols, 0, originX, scale);
    const ne1y = screenY(cols, 0, originY, scale);
    ctx.beginPath();
    ctx.moveTo(nw0x, nw0y - wallH);
    ctx.lineTo(ne1x, ne1y - wallH);
    ctx.lineTo(ne1x, ne1y);
    ctx.lineTo(nw0x, nw0y);
    ctx.closePath();
    ctx.fillStyle = scene.wallColorRight ?? '#3d4c69';
    ctx.fill();

    // Top trim & floor corner seam
    ctx.strokeStyle = scene.wallTrimColor ?? '#607398';
    ctx.lineWidth = Math.max(1.5, 2 * scale);
    ctx.beginPath();
    ctx.moveTo(nw1x, nw1y - wallH);
    ctx.lineTo(nw0x, nw0y - wallH);
    ctx.lineTo(ne1x, ne1y - wallH);
    ctx.stroke();

    // Optional architectural window pane (e.g. night watch light/window difference)
    if (scene.windowGlow) {
      drawWallWindow(ctx, scene.windowGlow, originX, originY, scale, wallH);
    }

    // Room ambient dim before props (or light pass)
    if (scene.ambientDim && scene.ambientDim > 0) {
      ctx.fillStyle = `rgba(6, 10, 18, ${Math.min(0.55, scene.ambientDim)})`;
      ctx.fillRect(0, 0, width, height);
    }

    // Furniture props in painter depth order
    for (const item of placed) {
      const prop = item.prop;

      if (prop.glow) {
        const glowGrad = ctx.createRadialGradient(
          item.centerX,
          item.groundY - item.drawH * 0.35,
          4 * scale,
          item.centerX,
          item.groundY - item.drawH * 0.2,
          56 * scale,
        );
        glowGrad.addColorStop(0, prop.glowColor ?? 'rgba(255, 214, 128, 0.5)');
        glowGrad.addColorStop(1, 'rgba(255, 214, 128, 0)');
        ctx.fillStyle = glowGrad;
        ctx.beginPath();
        ctx.arc(item.centerX, item.groundY - item.drawH * 0.25, 56 * scale, 0, Math.PI * 2);
        ctx.fill();
      }

      // Ground contact shadow
      ctx.save();
      ctx.fillStyle = 'rgba(0, 0, 0, 0.28)';
      ctx.beginPath();
      ctx.ellipse(item.centerX, item.groundY, 18 * scale, 9 * scale, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();

      if (item.spriteIdx !== null) {
        const sprite = SPRITES[item.spriteIdx];
        const page = sprite.page ?? 0;
        const img = ensureAtlasPage(page, redraw);
        if (img && img.complete && img.naturalWidth > 0) {
          ctx.save();
          if (prop.dimFactor && prop.dimFactor > 0) {
            ctx.globalAlpha = Math.max(0.25, 1 - prop.dimFactor);
          }
          ctx.drawImage(
            img,
            sprite.x,
            sprite.y,
            sprite.w,
            sprite.h,
            item.drawX,
            item.drawY,
            item.drawW,
            item.drawH,
          );
          ctx.restore();
        } else {
          drawFallbackSilhouette(ctx, item, scale);
        }
      } else {
        drawFallbackSilhouette(ctx, item, scale);
      }

      if (prop.highlighted || prop.selected) {
        const stroke = prop.highlightColor ?? (prop.selected ? '#62d28a' : '#ffd26a');
        ctx.save();
        ctx.strokeStyle = stroke;
        ctx.lineWidth = 2.5;
        ctx.beginPath();
        ctx.ellipse(item.centerX, item.groundY, 24 * scale, 13 * scale, 0, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }

      if (prop.statusBadge) {
        ctx.save();
        ctx.font = `700 ${Math.max(10, Math.round(11 * scale))}px system-ui, sans-serif`;
        const padX = 6;
        const metricsW = ctx.measureText ? ctx.measureText(prop.statusBadge).width : prop.statusBadge.length * 6;
        const pillW = metricsW + padX * 2;
        const pillH = 18;
        const px = item.centerX - pillW * 0.5;
        const py = Math.max(4, item.drawY - 8);
        ctx.fillStyle = 'rgba(13, 21, 34, 0.9)';
        ctx.fillRect(px, py, pillW, pillH);
        ctx.strokeStyle = '#62d28a';
        ctx.lineWidth = 1;
        ctx.strokeRect(px, py, pillW, pillH);
        ctx.fillStyle = '#e8f1ff';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(prop.statusBadge, item.centerX, py + pillH * 0.5);
        ctx.restore();
      }
    }

    return placed;
  }

  function syncHits(placed: PlacedPropRect[]): void {
    const buttons: HTMLButtonElement[] = [];
    for (const item of placed) {
      if (!item.prop.clickable) continue;
      const btn = createEl(doc, 'button', 'cm-room-hit');
      btn.type = 'button';
      btn.setAttribute('data-prop-id', item.prop.id);
      btn.setAttribute('aria-label', item.prop.label);
      if (item.prop.selected || item.prop.highlighted) {
        btn.setAttribute('aria-pressed', 'true');
        btn.classList.add('is-marked');
      } else {
        btn.setAttribute('aria-pressed', 'false');
      }
      // Trim transparent margins slightly so button outline hugs visible furniture cleanly.
      const padX = Math.max(36, Math.min(item.drawW * 0.72, 92));
      const padY = Math.max(36, Math.min(item.drawH * 0.72, 92));
      const left = Math.max(2, Math.min(width - padX - 2, item.centerX - padX * 0.5));
      const top = Math.max(2, Math.min(height - padY - 2, item.groundY - padY * 0.65));
      btn.style.left = `${((left / width) * 100).toFixed(2)}%`;
      btn.style.top = `${((top / height) * 100).toFixed(2)}%`;
      btn.style.width = `${((padX / width) * 100).toFixed(2)}%`;
      btn.style.height = `${((padY / height) * 100).toFixed(2)}%`;
      btn.addEventListener('click', () => {
        options.onSelectProp?.(item.prop.id);
      });
      buttons.push(btn);
    }
    hitsLayer.replaceChildren(...buttons);
  }

  function render(scene: IsoRoomScene): void {
    currentScene = scene;
    if (scene.badgeText) {
      badge.textContent = scene.badgeText;
      badge.hidden = false;
      badge.setAttribute('data-tone', scene.badgeTone ?? 'neutral');
    } else {
      badge.hidden = true;
    }
    const placed = paintScene(scene);
    syncHits(placed);
  }

  return {
    root,
    render,
    setAriaLabel(label: string) {
      root.setAttribute('aria-label', label);
    },
    destroy() {
      destroyed = true;
      for (const listeners of pageListeners.values()) {
        listeners.delete(redraw);
      }
      hitsLayer.replaceChildren();
    },
  };
}

function drawWallWindow(
  ctx: CanvasRenderingContext2D,
  win: IsoRoomWindow,
  originX: number,
  originY: number,
  scale: number,
  wallH: number,
): void {
  const t0 = win.at + 0.18;
  const t1 = win.at + 0.82;
  const ax = win.wall === 'nw' ? screenX(0, t0, originX, scale) : screenX(t0, 0, originX, scale);
  const ay = win.wall === 'nw' ? screenY(0, t0, originY, scale) : screenY(t0, 0, originY, scale);
  const bx = win.wall === 'nw' ? screenX(0, t1, originX, scale) : screenX(t1, 0, originX, scale);
  const by = win.wall === 'nw' ? screenY(0, t1, originY, scale) : screenY(t1, 0, originY, scale);
  const topOff = wallH * 0.78;
  const botOff = wallH * 0.25;
  ctx.save();
  ctx.beginPath();
  ctx.moveTo(ax, ay - topOff);
  ctx.lineTo(bx, by - topOff);
  ctx.lineTo(bx, by - botOff);
  ctx.lineTo(ax, ay - botOff);
  ctx.closePath();
  ctx.fillStyle = win.lit ? '#ffd98a' : '#121a2b';
  ctx.fill();
  ctx.strokeStyle = '#6f84ab';
  ctx.lineWidth = Math.max(1.2, 1.5 * scale);
  ctx.stroke();
  ctx.restore();
}

function drawFallbackSilhouette(ctx: CanvasRenderingContext2D, item: PlacedPropRect, scale: number): void {
  const cx = item.centerX;
  const gy = item.groundY;
  const rw = 20 * scale;
  const rh = 11 * scale;
  const boxH = 26 * scale;
  ctx.save();
  // Isometric crate/furniture stand-in used only until atlas PNG decodes.
  ctx.fillStyle = '#5a6b8c';
  ctx.beginPath();
  ctx.moveTo(cx, gy - boxH - rh);
  ctx.lineTo(cx + rw, gy - boxH);
  ctx.lineTo(cx, gy - boxH + rh);
  ctx.lineTo(cx - rw, gy - boxH);
  ctx.closePath();
  ctx.fill();

  ctx.fillStyle = '#3f4f6e';
  ctx.beginPath();
  ctx.moveTo(cx - rw, gy - boxH);
  ctx.lineTo(cx, gy - boxH + rh);
  ctx.lineTo(cx, gy + rh);
  ctx.lineTo(cx - rw, gy);
  ctx.closePath();
  ctx.fill();

  ctx.fillStyle = '#4c5d80';
  ctx.beginPath();
  ctx.moveTo(cx + rw, gy - boxH);
  ctx.lineTo(cx, gy - boxH + rh);
  ctx.lineTo(cx, gy + rh);
  ctx.lineTo(cx + rw, gy);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

import type { MinigameDefinition } from './types.js';
import { OFFICE_MINIGAMES } from './paths/office.js';
import { CAFE_MINIGAMES } from './paths/cafe.js';
import { NIGHT_WATCH_MINIGAMES } from './paths/night-watch.js';
import { HOSPITAL_MINIGAMES } from './paths/hospital.js';
import { WAREHOUSE_MINIGAMES } from './paths/warehouse.js';
import { LIBRARY_MINIGAMES } from './paths/library.js';
import { KITCHEN_MINIGAMES } from './paths/kitchen.js';
import { BUSES_MINIGAMES } from './paths/buses.js';

export const REGISTERED_MINIGAMES: readonly MinigameDefinition[] = [
  ...OFFICE_MINIGAMES,
  ...CAFE_MINIGAMES,
  ...NIGHT_WATCH_MINIGAMES,
  ...HOSPITAL_MINIGAMES,
  ...WAREHOUSE_MINIGAMES,
  ...LIBRARY_MINIGAMES,
  ...KITCHEN_MINIGAMES,
  ...BUSES_MINIGAMES,
];

const MINIGAME_BY_ID: ReadonlyMap<string, MinigameDefinition> = new Map(
  REGISTERED_MINIGAMES.map((def) => [def.id, def]),
);

export function getMinigameDefinition(id: string): MinigameDefinition | undefined {
  return MINIGAME_BY_ID.get(id);
}

export function registeredMinigameIds(): string[] {
  return Array.from(MINIGAME_BY_ID.keys());
}

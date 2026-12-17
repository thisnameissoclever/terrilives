/**
 * Deterministic 64-bit SplitMix RNG seeded from the simulation's offer seed.
 * Kept isolated from `terri-sim` so playing or skipping a minigame never shifts world state.
 */
export class SeededRng {
  private state: bigint;

  constructor(seed: bigint | number, salt = '') {
    let mixed = typeof seed === 'bigint' ? BigInt.asUintN(64, seed) : BigInt.asUintN(64, BigInt(Math.trunc(seed)));
    if (salt.length > 0) {
      mixed ^= fnv1a64(salt);
    }
    this.state = mixed === 0n ? 0x9e3779b97f4a7c15n : mixed;
  }

  fork(salt: string): SeededRng {
    return new SeededRng(this.nextU64(), salt);
  }

  private nextU64(): bigint {
    this.state = BigInt.asUintN(64, this.state + 0x9e3779b97f4a7c15n);
    let z = this.state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * 0x94d049bb133111ebn);
    return z ^ (z >> 31n);
  }

  next(): number {
    const top32 = Number(this.nextU64() >> 32n);
    return top32 / 0x1_0000_0000;
  }

  int(minInclusive: number, maxExclusive: number): number {
    if (maxExclusive <= minInclusive) return minInclusive;
    const span = maxExclusive - minInclusive;
    return minInclusive + Math.floor(this.next() * span);
  }

  chance(probability: number): boolean {
    if (probability <= 0) return false;
    if (probability >= 1) return true;
    return this.next() < probability;
  }

  pick<T>(items: readonly T[]): T {
    if (items.length === 0) {
      throw new Error('SeededRng.pick called with an empty array');
    }
    return items[this.int(0, items.length)];
  }

  shuffle<T>(items: readonly T[]): T[] {
    const out = items.slice();
    for (let i = out.length - 1; i > 0; i--) {
      const j = this.int(0, i + 1);
      const tmp = out[i];
      out[i] = out[j];
      out[j] = tmp;
    }
    return out;
  }
}

function fnv1a64(text: string): bigint {
  let hash = 0xcbf29ce484222325n;
  for (let i = 0; i < text.length; i++) {
    hash ^= BigInt(text.charCodeAt(i));
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return hash;
}

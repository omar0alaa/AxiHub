/** Deterministic fake identifiers for the mock, so device IDs stay stable across reloads. */

function hashSeed(seed: string): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

/** A small seeded PRNG (mulberry32). */
export function seededRandom(seed: string): () => number {
  let a = hashSeed(seed);
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** 64 lowercase hex characters derived from a seed, shaped like a real device ID. */
export function fakeDeviceId(seed: string): string {
  const rnd = seededRandom(`device:${seed}`);
  let out = "";
  for (let i = 0; i < 64; i++) out += Math.floor(rnd() * 16).toString(16);
  return out;
}

const BASE32 = "abcdefghijklmnopqrstuvwxyz234567";

export function randomBase32(length: number, random: () => number): string {
  let out = "";
  for (let i = 0; i < length; i++) out += BASE32[Math.floor(random() * 32)];
  return out;
}

export function randomCode(random: () => number): string {
  return String(Math.floor(random() * 1_000_000)).padStart(6, "0");
}

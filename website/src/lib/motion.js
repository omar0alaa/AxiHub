// AxiHub website: motion helpers.
// Scroll-driven scenes are pure functions of progress, so they scrub cleanly both ways. Springs that must
// play under a scrub (an arrival's overshoot) are evaluated analytically from progress, not simulated.

export const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
export const lerp = (a, b, t) => a + (b - a) * t;
export const range = (p, a, b) => clamp((p - a) / (b - a));           // 0..1 inside [a, b]
export const smooth = (t) => t * t * (3 - 2 * t);
export const easeOut = (t) => 1 - Math.pow(1 - t, 3);
export const easeInOut = (t) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
export const quintOut = (t) => 1 - Math.pow(1 - t, 5);

// The app's springs (DESIGN.md 9.1), as step responses: x(t) from 0 to 1, t in seconds.
export const SPRINGS = {
  snappy: { k: 520, c: 40, m: 1 },
  smooth: { k: 260, c: 30, m: 1 },
  bouncy: { k: 380, c: 22, m: 1 },
  gentle: { k: 140, c: 22, m: 1 },
};
export function springAt(name, t) {
  const { k, c, m } = SPRINGS[name] || SPRINGS.smooth;
  if (t <= 0) return 0;
  const w0 = Math.sqrt(k / m), z = c / (2 * Math.sqrt(k * m));
  if (z < 1) {
    const wd = w0 * Math.sqrt(1 - z * z);
    return 1 - Math.exp(-z * w0 * t) * (Math.cos(wd * t) + (z * w0 / wd) * Math.sin(wd * t));
  }
  return 1 - Math.exp(-w0 * t) * (1 + w0 * t);
}
// A spring stretched over a scroll range: plays its first `secs` seconds across [0, 1] of u.
export const springScrub = (name, u, secs = 0.9) => springAt(name, clamp(u) * secs);

// A quadratic Bézier between two points with a lifted control point (for things flying between devices).
export function arc(a, b, lift, t, out) {
  const cx = (a.x + b.x) / 2, cy = Math.max(a.y, b.y) + lift, cz = (a.z + b.z) / 2 + lift * 0.25;
  const u = 1 - t;
  out.set(u * u * a.x + 2 * u * t * cx + t * t * b.x, u * u * a.y + 2 * u * t * cy + t * t * b.y, u * u * a.z + 2 * u * t * cz + t * t * b.z);
  return out;
}

export const reduced = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

// Progress of a tall section through the viewport: 0 when its top meets the top of the viewport,
// 1 when its bottom meets the bottom. The shown value follows the target with a critically damped
// spring, so a wheel's steps become one continuous move, and it settles exactly.
export function scrollProgress(section) {
  const r = section.getBoundingClientRect();
  const total = r.height - window.innerHeight;
  return total > 0 ? clamp(-r.top / total) : 0;
}
export class Follower {
  constructor(v = 0, stiffness = 90) { this.v = v; this.vel = 0; this.k = stiffness; }
  step(target, dt) {
    if (reduced()) { this.v = target; this.vel = 0; return true; }
    const k = this.k, c = 2 * Math.sqrt(k);
    const n = Math.ceil(dt / 0.008), h = dt / n;
    for (let i = 0; i < n; i++) { this.vel += (-k * (this.v - target) - c * this.vel) * h; this.v += this.vel * h; }
    if (Math.abs(this.v - target) < 1e-5 && Math.abs(this.vel) < 1e-4) { this.v = target; this.vel = 0; return true; }
    return false;
  }
}

export function theme() {
  const t = document.documentElement.dataset.theme;
  if (t === 'dark' || t === 'light') return t;
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}
// ?theme=dark|light for review; ?p=0.4 jumps a scene to a progress for stills.
export function applyQueryTheme() {
  const q = new URLSearchParams(location.search);
  const t = q.get('theme');
  if (t === 'dark' || t === 'light') document.documentElement.dataset.theme = t;
}

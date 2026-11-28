// The story on the desk. For a scroll position (which chapter, and how far through it) this returns what
// every object does: where it stands, what its screen shows, what is travelling between devices, and
// what the camera frames. Pure: the same position always gives the same picture, so it scrubs both ways.
import { range, smooth, easeInOut, easeOut, springAt, springScrub, lerp, clamp } from '../lib/motion.js';

export const SCENES = ['walls', 'pair', 'clipboard', 'notifications', 'files', 'glance', 'screen', 'sms', 'calls', 'media', 'browse', 'privacy', 'devices'];

// Two arrangements: a row for wide screens; a still life (the PC behind, phone and tablet in front) for the
// phone's square band. setGeometry() switches the shared objects below in place.
const GEO = {
  wide: {
    plots: [[-70, -6], [9, 0], [80, -2]], inPlot: { pc: [-70, -4], phone: [9, 4], tablet: [80, 2] },
    merged: { pc: [-46, -10], phone: [14, 12], tablet: [52, 0] }, laptop: [104, -8],
  },
  tall: {
    plots: [[0, -46], [-40, 30], [44, 32]], inPlot: { pc: [0, -44], phone: [-40, 34], tablet: [44, 34] },
    merged: { pc: [0, -30], phone: [-40, 8], tablet: [45, 6] }, laptop: [62, -36],
  },
};
export const LAYOUT = {
  // each device in a walled plot of its own size: the PC's, the phone's, the tablet's
  plotW: [88, 50, 66], plotD: [84, 50, 58], wallH: 21, frontH: 8,
  plots: GEO.wide.plots.map((p) => p.slice()), inPlot: { ...GEO.wide.inPlot }, merged: { ...GEO.wide.merged }, laptop: GEO.wide.laptop.slice(),
  geo: 'wide',
};
const M = LAYOUT.merged;
export function setGeometry(g) {
  if (LAYOUT.geo === g) return;
  const G = GEO[g];
  LAYOUT.geo = g;
  G.plots.forEach((p, i) => { LAYOUT.plots[i][0] = p[0]; LAYOUT.plots[i][1] = p[1]; });
  Object.assign(LAYOUT.inPlot, G.inPlot); Object.assign(M, G.merged);
  LAYOUT.laptop[0] = G.laptop[0]; LAYOUT.laptop[1] = G.laptop[1];
}

// ------------------------------------------------------------------ boxes the camera frames (world cm)
const U = (...bs) => [Math.min(...bs.map((b) => b[0])), Math.min(...bs.map((b) => b[1])), Math.min(...bs.map((b) => b[2])), Math.max(...bs.map((b) => b[3])), Math.max(...bs.map((b) => b[4])), Math.max(...bs.map((b) => b[5]))];
const pcB = (p = M.pc) => [p[0] - 31, 8, p[1] - 2, p[0] + 31, 43, p[1] + 2];
const phoneB = (p = M.phone) => [p[0] - 8, 0, p[1] - 6, p[0] + 8, 32, p[1] + 3];
const tabletB = (p = M.tablet) => [p[0] - 19.5, 0, p[1] - 6, p[0] + 19.5, 28, p[1] + 3];
const laptopB = () => [LAYOUT.laptop[0] - 25, 0, LAYOUT.laptop[1] - 16, LAYOUT.laptop[0] + 25, 32, LAYOUT.laptop[1] + 18];
// A region of the PC's screen, in the app's logical pixels (1024 x 576), as a box on the glass.
const GLASS = { w: 59.8, h: 33.6, cy: 24.52, z: 0.81 };
const pcScr = (x0, y0, x1, y1) => {
  const X = (lx) => M.pc[0] - GLASS.w / 2 + (lx / 1024) * GLASS.w;
  const Y = (ly) => GLASS.cy + GLASS.h / 2 - (ly / 576) * GLASS.h;
  return [X(x0), Y(y1), M.pc[1] + GLASS.z - 0.5, X(x1), Y(y0), M.pc[1] + GLASS.z + 0.5];
};
const scrPoint = (lx, ly, dz = 0) => ({ x: M.pc[0] - GLASS.w / 2 + (lx / 1024) * GLASS.w, y: GLASS.cy + GLASS.h / 2 - (ly / 576) * GLASS.h, z: M.pc[1] + GLASS.z + dz });
const plotsB = () => (LAYOUT.geo === 'tall' ? [-66, 0, -90, 78, 30, 62] : [-116, 0, -50, 115, 30, 34]);

// Where the copy leaves room for the scene: [x0, y0, x1, y1] as fractions of the stage.
const REGION = { wide: [0.4, 0.05, 0.99, 0.97], tall: [0.03, 0.04, 0.97, 0.96] };
// The UI beats: the whole monitor, as large as the free side allows.
const UIREG = [0.4, 0.05, 1.0, 0.99];
// The big moments: the words step back and the scene takes the whole stage.
const FULL = [0.03, 0.07, 0.97, 0.97];
const view = (box, az, el, o = {}) => ({ box, az, el, fov: o.fov || 24, pad: o.pad ?? 0.05, region: o.region });

// ------------------------------------------------------------------ content (synthetic)
const MAYA = { initials: 'MO', title: 'Maya Okafor', text: 'Running ten minutes late, save me a seat by the window' };
const CAL = { mono: '31', bg: '#E8A33C', fg: '#1d1300', title: 'Calendar', text: 'Design review at 14:00, room 2' };
const NOTE_APP = { app: 'Message', initials: 'MO', time: '09:42', title: 'Maya Okafor', text: 'Running ten minutes late, save me a seat by the window' };
const CAL_APP = { app: 'Calendar', tile: { bg: '#E8A33C', fg: '#1d1300', glyph: 'calendar' }, time: '09:30', title: 'Design review', text: 'At 14:00 in room 2' };
const CLIP = '14 Harbour Lane, flat 3';

const phoneIdle = (o = {}) => ({ face: { kind: 'phone', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: o.notes ?? [CAL], count: o.count, clip: o.clip || null, wake: o.wake || 0 } });
const tabletIdle = (o = {}) => ({ face: { kind: 'tablet', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 88, charging: true, notes: o.notes || [], count: o.count, wake: o.wake || 0 } });
const pcSelf = (o = {}) => ({ face: { kind: 'pc', mode: 'self', selfName: 'This PC', clip: o.clip || null, em: 50, wake: o.wake || 0 } });

// ------------------------------------------------------------------ helpers
const ringRock = (time, amp = 0.075) => {
  // the app's ring: a kick every 900 ms into a stiff, lightly damped spring (900 / 9), as an angle
  const ph = time % 0.9;
  const w = Math.sqrt(900), z = 9 / (2 * 30);
  return amp * Math.exp(-z * w * ph) * Math.sin(w * Math.sqrt(1 - z * z) * ph);
};
const arcPoint = (a, b, lift, t) => {
  const u = 1 - t;
  const c = { x: (a.x + b.x) / 2, y: Math.max(a.y, b.y) + lift, z: (a.z + b.z) / 2 + lift * 0.35 };
  return { x: u * u * a.x + 2 * u * t * c.x + t * t * b.x, y: u * u * a.y + 2 * u * t * c.y + t * t * b.y, z: u * u * a.z + 2 * u * t * c.z + t * t * b.z };
};
const add = (p, x, y, z) => ({ x: p.x + x, y: p.y + y, z: p.z + z });
// The words step back between a and b (wide screens only); returns how far they have gone (0..1).
function stepBack(S, ctx, p, a, b) {
  if (ctx.layout === 'tall') return 0;
  const k = smooth(range(p, a, a + 0.06)) * (1 - smooth(range(p, b - 0.06, b)));
  S.copyAlpha = Math.min(S.copyAlpha, 1 - k);
  return k;
}
// Something travels from a to b over u (0..1): it rises out of a, arcs across and sinks into b.
function travel(S, k, a, b, u, o = {}) {
  if (u <= 0 || u >= 1) return;
  const rise = range(u, 0, 0.25), fly = range(u, 0.2, 0.85), sink = range(u, 0.82, 1);
  const up = add(a, 0, 4, 10);
  let q;
  if (fly <= 0) { const r = springScrub('smooth', rise, 0.7); q = { x: lerp(a.x, up.x, r), y: lerp(a.y, up.y, r), z: lerp(a.z, up.z, r) }; }
  else q = arcPoint(up, add(b, 0, 2, 8), o.lift || 10, easeInOut(fly));
  const sk = smooth(sink);
  if (sink > 0) q = { x: lerp(q.x, b.x, sk), y: lerp(q.y, b.y, sk), z: lerp(q.z, b.z, sk) };
  const f = easeInOut(fly);
  S.slips[k] = { ...q, s: (o.scale || 1) * lerp(0.5, 1, smooth(rise)) * lerp(1, 0.3, sk), ry: Math.sin(f * Math.PI) * 0.2, rz: Math.sin(f * Math.PI) * -0.06, o: Math.min(1, rise * 5) * (1 - sk) };
}
// A camera path through a scene: [view, [t0, t1, view], [t0, t1, view] ...]; between t0 and t1 it moves on.
function path(p, first, ...steps) {
  let cur = first;
  for (const [t0, t1, v] of steps) {
    if (p < t0) return cur;
    if (p < t1) return { mix: [cur, v, easeInOut((p - t0) / (t1 - t0))] };
    cur = v;
  }
  return cur;
}

// ------------------------------------------------------------------ one scene at a time
function baseState(ctx) {
  const W = (k) => ({ x: M[k][0], z: M[k][1] });
  return {
    pc: { ...W('pc'), glass: pcSelf() },
    phone: { ...W('phone'), glass: phoneIdle() },
    tablet: { ...W('tablet'), glass: tabletIdle() },
    laptop: { x: LAYOUT.laptop[0], z: LAYOUT.laptop[1], o: 0 },
    walls: new Array(12).fill(0), plotTint: 0, merge: 1,
    arches: [1, 1, 1], archAlpha: 0, nodes: {}, pulse: 0, pulseOn: 0, copyAlpha: 1,
    slips: [null, null, null, null, null, null, null, null, null],
    tags: {}, liveState: null, continuous: false,
  };
}

const glassAt = (ctx, S, k) => {
  const o = ctx.glassOff[k], d = S[k];
  return { x: d.x + o.x, y: (d.lift || 0) + o.y, z: d.z + o.z };
};

const scenes = {
  walls(S, p, ctx) {
    const t = ctx.t; // seconds since the page started, for the load-in
    const L = LAYOUT;
    const merge = easeInOut(range(p, 0.5, 0.92));
    S.merge = merge;
    // walls: rise out of the desk on load, sink one by one as you scroll
    for (let i = 0; i < 12; i++) {
      const up = ctx.intro ? springAt('smooth', Math.max(0, t - 0.15 - i * 0.04)) : 1;
      const down = easeInOut(range(p, 0.18 + i * 0.018, 0.36 + i * 0.018));
      S.walls[i] = up * (1 - down);
    }
    S.plotTint = 1 - smooth(range(p, 0.4, 0.62));
    for (const [i, k] of ['pc', 'phone', 'tablet'].entries()) {
      const a = L.inPlot[k], b = M[k];
      S[k].x = lerp(a[0], b[0], merge); S[k].z = lerp(a[1], b[1], merge);
      const drop = ctx.intro ? (1 - springAt('bouncy', Math.max(0, t - 0.45 - i * 0.09))) * 14 : 0;
      S[k].lift = drop;
    }
    const wake = ctx.intro ? clamp(1 - (t - 0.9) / 0.5) : 0;
    S.pc.glass = pcSelf({ wake }); S.phone.glass = phoneIdle({ wake }); S.tablet.glass = tabletIdle({ wake });
    S.arches = [0, 0, 0]; S.nodes = {};
    const lo = 1 - range(p, 0.12, 0.24);
    const tagIn = (i) => (ctx.intro ? clamp((t - 1.0 - i * 0.1) / 0.5) : 1);
    const tall = ctx.layout === 'tall';
    if (!tall) L.plots.forEach((pl, i) => { S.tags[`plot${i}`] = { x: pl[0], y: 0, z: pl[1] + L.plotD[i] / 2 + 5, o: lo * tagIn(i) }; });
    const hero = tall
      ? view(plotsB(), -14, 34, { pad: 0.0 })
      : view(plotsB(), -24, 21, { region: [0.44, 0.34, 0.99, 0.97], pad: 0.0 });
    const desk = tall ? view(U(pcB(), phoneB(), tabletB()), -8, 14) : view(U(pcB(), phoneB(), tabletB()), -6, 6, { pad: 0.0 });
    return { from: hero, to: desk, t: easeInOut(range(p, 0.42, 1)) };
  },

  pair(S, p, ctx) {
    const rise = range(p, 0.12, 0.3), matched = p > 0.56;
    S.pc.glass = { screen: 'pc-pair', state: { rise, matched, left: 1 - p * 0.3, spin: p * 6 } };
    S.phone.glass = { face: { kind: 'phone', mode: 'code', code: '416902', rise, matched, codeLabel: 'Pairing with Study PC', em: 30 } };
    const draw = (i) => easeInOut(range(p, 0.62 + i * 0.07, 0.8 + i * 0.07));
    S.arches = [draw(0), draw(1), draw(2)];
    S.archAlpha = 1;
    const pop = (i) => springScrub('bouncy', range(p, 0.58 + i * 0.03, 0.7 + i * 0.03), 0.8);
    S.nodes = { pc: pop(0), phone: pop(1), tablet: pop(2) };
    S.phone.lift = matched ? springScrub('bouncy', range(p, 0.56, 0.68), 0.6) * 0 : 0;
    if (ctx.layout === 'tall') return path(p, view(pcScr(380, 150, 960, 440), -6, 4), [0.3, 0.42, view(phoneB(), 8, 6)], [0.56, 0.7, view(U(pcB(), phoneB(), tabletB(), [M.pc[0] - 20, 60, -40, M.pc[0] + 20, 70, -20]), -8, 16)]);
    return path(p, view(U(pcB(), phoneB()), -13, 4, { pad: 0.0 }), [0.56, 0.72, view(U(pcB(), phoneB(), tabletB(), [-50, 66, -10, 50, 80, 0]), -10, 10, { pad: 0.0 })]);
  },

  clipboard(S, p, ctx) {
    S.archAlpha = lerp(1, 0, range(p, 0, 0.2)); S.nodes = {};
    const copied = p > 0.2;
    S.pc.glass = pcSelf({ clip: copied ? { text: CLIP, icon: 'copy', fresh: p < 0.75 } : null });
    const landed = p > 0.7;
    S.phone.glass = phoneIdle({ clip: landed ? { text: CLIP, icon: 'copy', fresh: p < 0.95 } : null });
    // the slip rises out of the PC's glass, crosses the desk and sinks into the phone's
    const a = add(glassAt(ctx, S, 'pc'), 6, -4, 1.2);
    const up = add(a, 6, 7, 20);
    const b = glassAt(ctx, S, 'phone');
    const rise = range(p, 0.24, 0.38), fly = range(p, 0.36, 0.62), sink = range(p, 0.6, 0.71);
    if (p > 0.24 && p < 0.71) {
      if (fly <= 0) {
        const r = springScrub('smooth', rise, 0.7);
        const q = { x: lerp(a.x, up.x, r), y: lerp(a.y, up.y, r), z: lerp(a.z, up.z, r) };
        S.slips[0] = { ...q, s: lerp(0.5, 1.8, smooth(rise)), ry: lerp(0, 0.18, rise), rz: lerp(0, 0.04, rise), o: Math.min(1, rise * 4) };
      } else {
        const f = easeInOut(fly);
        let q = arcPoint(up, add(b, 0, 2, 8), 10, f);
        const sk = smooth(sink);
        if (sink > 0) q = { x: lerp(q.x, b.x, sk), y: lerp(q.y, b.y, sk), z: lerp(q.z, b.z, sk) };
        S.slips[0] = { ...q, s: lerp(1.8, 1.2, f) * lerp(1, 0.25, sk), rx: Math.sin(f * Math.PI) * -0.12, ry: lerp(0.18, -0.12, f), rz: lerp(0.04, -0.05, f) + Math.sin(f * Math.PI) * 0.05, o: 1 - sk };
      }
    }
    const hop = range(p, 0.7, 0.84);
    S.phone.lift = hop > 0 && hop < 1 ? Math.sin(Math.min(1, hop * 2.2) * Math.PI) * 1.6 : 0;
    // the camera follows the slip from the PC to the phone
    const follow = easeInOut(range(p, 0.34, 0.66));
    const tall = ctx.layout === 'tall';
    if (tall) return path(p, view(U(pcScr(0, 52, 1024, 576), phoneB()), -8, 8), [0.36, 0.66, view(U(pcScr(0, 200, 700, 576), phoneB()), -14, 9)]);
    stepBack(S, ctx, p, 0.24, 0.9);
    return path(p, view(U(pcB(), phoneB()), -14, 4, { pad: 0.0 }),
      [0.22, 0.34, view(U(pcB(), phoneB()), -12, 5, { pad: 0.0, region: FULL })],
      [0.4, 0.62, view(U(pcScr(300, 0, 1024, 576), phoneB(), tabletB()), -4, 5, { pad: 0.02, region: FULL })],
      [0.7, 0.82, view(U(pcB(), phoneB()), -8, 4, { pad: 0.0 })]);
  },

  notifications(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    const arrive = p > 0.12;
    S.phone.glass = phoneIdle({ notes: arrive ? [MAYA, CAL] : [CAL], count: arrive ? 2 : 1 });
    const bz = range(p, 0.12, 0.24);
    S.phone.shake = bz > 0 && bz < 1 ? Math.sin(bz * Math.PI * 12) * 0.035 * (1 - bz) : 0;
    const src = add(glassAt(ctx, S, 'phone'), 0, 3, 2);
    const toTab = glassAt(ctx, S, 'tablet'), toPc = add(glassAt(ctx, S, 'pc'), 18, -8, 0);
    const legs = [[toTab, 0.24, 0.5, 9], [toPc, 0.3, 0.58, 16]];
    legs.forEach(([to, a, b, lift], i) => {
      const u = range(p, a, b);
      if (u <= 0 || u >= 1) return;
      const f = easeInOut(u), sink = range(u, 0.82, 1);
      const q = arcPoint(add(src, 0, 4, 8), add(to, 0, 0, 6), lift, f);
      const sk = smooth(sink);
      S.slips[1 + i] = { x: lerp(q.x, to.x, sk), y: lerp(q.y, to.y, sk), z: lerp(q.z, to.z, sk), s: lerp(0.7, 1, smooth(Math.min(1, u * 4))) * lerp(1, 0.3, sk), ry: (i ? 0.25 : -0.2) * Math.sin(f * Math.PI), rz: (i ? 0.05 : -0.05) * Math.sin(f * Math.PI), o: Math.min(1, u * 6) * (1 - sk) };
    });
    const onTab = p > 0.49;
    S.tablet.glass = tabletIdle({ notes: onTab ? [MAYA] : [], count: onTab ? 1 : 0 });
    const toast = range(p, 0.56, 0.66);
    S.pc.glass = { screen: 'pc-device', state: { notes: toast > 0 ? [NOTE_APP, CAL_APP] : [CAL_APP], newNote: toast > 0 && p < 0.95, toast: toast > 0 ? { who: 'Maya Okafor', text: MAYA.text, time: '09:42', alpha: easeOut(toast), dy: (1 - springScrub('bouncy', toast, 0.7)) * 24 } : null } };
    const tall = ctx.layout === 'tall';
    if (tall) return path(p, view(phoneB(), 4, 6), [0.22, 0.4, view(U(phoneB(), tabletB()), 2, 9)], [0.52, 0.7, view(pcScr(600, 300, 1024, 576), -4, 5)]);
    stepBack(S, ctx, p, 0.18, 0.92);
    return path(p, view(U(pcB(), phoneB(), tabletB()), 4, 4, { pad: 0.0 }),
      [0.16, 0.28, view(U(pcB(), phoneB(), tabletB()), 2, 5, { pad: 0.0, region: FULL })],
      [0.56, 0.7, view(U(pcScr(400, 200, 1024, 576), phoneB()), -8, 4, { pad: 0.0, region: FULL })],
      [0.72, 0.84, view(U(pcB(), phoneB()), -10, 4, { pad: 0.0 })]);
  },

  files(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    // a photo is dragged out of the PC's window and carried onto the phone (DESIGN 7.5)
    const carry = p > 0.14 && p < 0.62;
    const near = range(p, 0.4, 0.5) > 0.5;
    const rec = range(p, 0.6, 0.8);
    const done = p >= 0.8;
    S.phone.glass = done ? { face: { kind: 'phone', mode: 'sent', file: 'Harbour at dusk.jpg', em: 34 } }
      : rec > 0 ? { face: { kind: 'phone', mode: 'receiving', progress: rec, file: 'Harbour at dusk.jpg', em: 34 } }
      : carry ? { face: { kind: 'phone', mode: 'drop', over: near, em: 36 } } : phoneIdle();
    S.tablet.glass = carry ? { face: { kind: 'tablet', mode: 'drop', em: 46 } } : tabletIdle();
    const react = carry ? springScrub('smooth', range(p, 0.14, 0.24), 0.6) : 0;
    S.phone.lift = react * 0.9 + (near && carry ? 0.9 : 0);
    S.tablet.lift = react * 0.9;
    const hop = range(p, 0.8, 0.92);
    if (hop > 0 && hop < 1) S.phone.lift += Math.sin(Math.min(1, hop * 2.2) * Math.PI) * 1.4;
    S.pc.glass = { screen: 'pc-device', state: { transfer: rec > 0 ? { name: 'Harbour at dusk.jpg', progress: rec, done, alpha: done ? easeOut(range(p, 0.8, 0.88)) : 1 } : null } };
    const a = add(glassAt(ctx, S, 'pc'), 14, -3, 1.5), lifted = add(a, 4, 8, 22);
    const b = glassAt(ctx, S, 'phone');
    const out = range(p, 0.14, 0.26), fly = range(p, 0.26, 0.54), sink = range(p, 0.54, 0.62);
    if (p > 0.14 && p < 0.62) {
      let q, s = 1, o = 1;
      if (fly <= 0) { const r = springScrub('smooth', out, 0.7); q = { x: lerp(a.x, lifted.x, r), y: lerp(a.y, lifted.y, r), z: lerp(a.z, lifted.z, r) }; s = lerp(0.45, 1, smooth(out)); o = Math.min(1, out * 5); }
      else { const f = easeInOut(fly); q = arcPoint(lifted, add(b, 0, 3, 10), 6, f); }
      const sk = smooth(sink);
      if (sink > 0) { q = { x: lerp(q.x, b.x, sk), y: lerp(q.y, b.y, sk), z: lerp(q.z, b.z, sk) }; s *= lerp(1, 0.25, sk); o *= 1 - sk; }
      // the carried card tilts with its horizontal speed, as in the app (up to 14 degrees)
      const tilt = fly > 0 && fly < 1 ? Math.sin(fly * Math.PI) * -0.24 : 0;
      S.slips[3] = { ...q, s: s * 1.9, rz: tilt, ry: -0.1, o };
    }
    const tall = ctx.layout === 'tall';
    if (tall) return path(p, view(U(pcScr(500, 100, 1024, 400), phoneB()), -2, 9), [0.3, 0.55, view(phoneB(), 6, 6)]);
    stepBack(S, ctx, p, 0.12, 1.01);
    return path(p, view(U(pcB(), phoneB(), tabletB()), -6, 5, { pad: 0.0 }),
      [0.1, 0.22, view(U(pcB(), phoneB(), tabletB()), -6, 6, { pad: 0.0, region: FULL })],
      [0.44, 0.62, view(U(pcScr(600, 0, 1024, 576), phoneB(), tabletB()), 2, 4, { pad: 0.02, region: FULL })],
      [0.8, 0.9, view(U(pcB(), phoneB()), 2, 4, { pad: 0.0 })]);
  },

  glance(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    const ringing = p > 0.25 && p < 0.92;
    S.phone.glass = ringing ? { face: { kind: 'phone', mode: 'ringing', em: 38 } } : phoneIdle();
    S.pc.glass = { screen: 'pc-device', state: { ringing } };
    if (ringing) { S.phone.rock = ringRock(ctx.time) * Math.min(1, range(p, 0.25, 0.3) * 1 + 0.2); S.continuous = true; }
    S.tablet.glass = tabletIdle();
    const tall = ctx.layout === 'tall';
    return tall ? view(U(phoneB(), tabletB()), 8, 7) : path(p, view(U(pcB(), phoneB(), tabletB()), 10, 4, { pad: 0.0 }), [0.3, 0.6, view(U(pcB(), phoneB(), tabletB()), 8, 3, { pad: 0.0 })]);
  },

  screen(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    // the phone's own screen, streamed: home, a tap on Notes, then a scroll through it
    const wake = range(p, 0.24, 0.32);
    const on = p > 0.24;
    const tapX = 0.36, tapY = 0.7; // the Notes tile, as a fraction of the phone's glass
    const move = easeInOut(range(p, 0.34, 0.46));
    const press = range(p, 0.46, 0.53);
    const app = p > 0.5 ? 'notes' : 'home';
    const drag = easeInOut(range(p, 0.58, 0.84));
    const ptr = on ? {
      x: app === 'home' ? lerp(0.72, tapX, move) : lerp(0.5, 0.5, drag), y: app === 'home' ? lerp(0.32, tapY, move) : lerp(0.72, 0.34, drag),
      press: press > 0 && press < 1 ? press : 0, down: (press > 0 && press < 0.5) || (drag > 0 && drag < 1),
    } : null;
    if (on) {
      S.liveState = { app, scroll: app === 'notes' ? drag * 0.7 : 0, press: press > 0 && press < 1 && app === 'home' ? { x: tapX * 360, y: tapY * 785, r: 20 + press * 40 } : null };
      S.pc.glass = { screen: 'pc-mirror', state: { live: true, mode: 'touch', ring: true, hint: p < 0.4 }, pointer: ptr };
      S.phone.glass = { face: { kind: 'phone', mode: 'live', live: true, wake: 1 - smooth(wake) } };
    } else {
      S.pc.glass = { screen: 'pc-device', state: {} };
      S.phone.glass = phoneIdle();
    }
    const tall = ctx.layout === 'tall';
    // in: the whole monitor; then close on the phone's screen in the window; then back to see both in sync
    const A = view(pcB(), -3, 4, { pad: 0.02 });
    const B = view(pcScr(90, 60, 640, 576), -2, 3, { pad: 0.0, region: [0.06, 0.1, 0.94, 0.97] });
    // the big moment: the words step back while the camera is in close
    S.copyAlpha = tall ? 1 : 1 - smooth(range(p, 0.3, 0.42)) + smooth(range(p, 0.93, 1));
    const C = view(U(pcB(), phoneB(), tabletB()), -10, 7, { pad: 0.02 });
    // and, built for the next release: the tablet showing the phone too
    if (p > 0.86 && on) S.tablet.glass = { screen: 'tablet-viewer', state: { live: true } };
    if (tall) {
      const Bt = view(pcScr(110, 80, 380, 576), -2, 3, { pad: 0.02 });
      return p < 0.86 ? { mix: [view(pcScr(0, 52, 640, 576), -3, 4), Bt, easeInOut(range(p, 0.26, 0.42))] } : { mix: [Bt, view(U(phoneB(), tabletB()), 6, 7), easeInOut(range(p, 0.86, 1))] };
    }
    return p < 0.84 ? { mix: [A, B, easeInOut(range(p, 0.3, 0.5))] } : { mix: [B, C, easeInOut(range(p, 0.84, 1))] };
  },

  sms(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    const buzz = range(p, 0.06, 0.16);
    S.phone.shake = buzz > 0 && buzz < 1 ? Math.sin(buzz * Math.PI * 12) * 0.035 * (1 - buzz) : 0;
    S.phone.glass = phoneIdle({ notes: p > 0.06 ? [{ initials: 'MO', title: 'Maya Okafor', text: 'Got it, thank you! See you at seven.' }] : [], count: p > 0.06 ? 1 : 0 });
    travel(S, 4, glassAt(ctx, S, 'phone'), scrPoint(780, 420, 0.5), range(p, 0.14, 0.4), { lift: 12, scale: 1.7 });
    const arrived = easeOut(range(p, 0.38, 0.46));
    const sent = p > 0.6 ? 'Perfect, see you there' : null;
    S.pc.glass = { screen: 'pc-messages', state: { arrived, sent, sentDone: p > 0.78, spin: p * 8 } };
    const tall = ctx.layout === 'tall';
    if (tall) return path(p, view(U(phoneB(), pcScr(500, 200, 1024, 576)), 4, 7), [0.38, 0.52, view(pcScr(600, 110, 1024, 576), -3, 4, { pad: 0.02 })]);
    return path(p, view(U(pcB(), phoneB()), -8, 4, { pad: 0.0 }), [0.36, 0.52, view(pcB(), -4, 3, { pad: 0.0, region: UIREG })]);
  },

  calls(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    const active = p > 0.68;
    const rock = active ? 0 : ringRock(ctx.time, 0.06);
    S.continuous = !active;
    const secs = Math.floor(range(p, 0.68, 1) * 40);
    S.pc.glass = { screen: 'pc-call', state: { phase: active ? 'active' : 'incoming', duration: `0:${String(secs).padStart(2, '0')}` } };
    S.phone.glass = active ? { face: { kind: 'phone', mode: 'incall', dur: `0:${String(secs).padStart(2, '0')}`, who: 'Maya Okafor', em: 34 } } : { face: { kind: 'phone', mode: 'call', who: 'Maya Okafor', em: 34 } };
    S.phone.rock = rock;
    S.tablet.glass = active ? tabletIdle() : { face: { kind: 'tablet', mode: 'call', who: 'Maya Okafor', em: 46 } };
    // the call window lifts off the monitor towards you while the phone rings, then settles back into it
    const win = scrPoint(800, 470, 0);
    const lift = range(p, 0.1, 0.3), back = range(p, 0.46, 0.6);
    if (p > 0.1 && p < 0.6) {
      const out = springScrub('bouncy', lift, 0.8) * (1 - smooth(back));
      S.slips[5] = { x: win.x - out * 8, y: win.y + out * 5, z: win.z + 0.3 + out * 20, s: lerp(0.55, 1.7, out), ry: out * 0.22, rz: out * -0.04, o: Math.min(1, lift * 6) * (1 - smooth(range(back, 0.7, 1))) };
    }
    const tall = ctx.layout === 'tall';
    stepBack(S, ctx, p, 0.08, 0.72);
    const A = tall ? view(U(phoneB(), pcScr(560, 300, 1024, 576)), 6, 7) : view(U(pcB(), phoneB()), -6, 4, { pad: 0.0, region: FULL });
    const B = tall ? view(pcScr(600, 340, 1024, 576), -2, 3, { pad: 0.02 }) : view(pcB(), -5, 3, { pad: 0.0, region: UIREG });
    return path(p, A, [0.48, 0.62, B]);
  },

  media(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    S.pc.glass = { screen: 'pc-media', state: { position: 0.32 + p * 0.22, volume: 0.6, paused: p > 0.7 && p < 0.84 } };
    S.phone.glass = { face: { kind: 'phone', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: [{ mono: '\u266A', bg: '#3E5C7A', fg: '#fff', title: 'Low Tide', text: 'The Harbour Lights' }], count: 0 } };
    travel(S, 6, glassAt(ctx, S, 'phone'), scrPoint(800, 190, 0.5), range(p, 0.1, 0.4), { lift: 14, scale: 1.6 });
    const tall = ctx.layout === 'tall';
    if (tall) return path(p, view(U(phoneB(), pcScr(560, 52, 1024, 400)), 4, 7), [0.38, 0.52, view(pcScr(640, 52, 1024, 400), -2, 3, { pad: 0.02 })]);
    return path(p, view(U(pcB(), phoneB()), -8, 4, { pad: 0.0 }), [0.38, 0.54, view(pcB(), -5, 3, { pad: 0.0, region: UIREG })]);
  },

  browse(S, p, ctx) {
    S.archAlpha = 0; S.nodes = {};
    const sel = p > 0.44 ? [0, 2, 3] : p > 0.34 ? [0, 2] : p > 0.24 ? [0] : [];
    const copying = p > 0.56;
    const tp = range(p, 0.58, 0.84);
    S.pc.glass = { screen: 'pc-files', state: { selected: copying ? [0, 2, 3] : sel, copying, toast: copying ? { progress: tp, done: tp >= 1, alpha: easeOut(range(p, 0.56, 0.62)) } : null, barAlpha: copying ? 0 : 1 } };
    if (copying) {
      [3, 7, 8].forEach((k, n) => travel(S, k, glassAt(ctx, S, 'phone'), scrPoint(880, 520, 0.5), range(p, 0.6 + n * 0.06, 0.8 + n * 0.06), { lift: 10 + n * 3, scale: 1.5, from: 'rise' }));
    }
    const tall = ctx.layout === 'tall';
    if (tall) return { mix: [view(pcScr(200, 100, 700, 576), 2, 3, { pad: 0.02 }), view(U(phoneB(), pcScr(560, 300, 1024, 576)), 4, 6), easeInOut(range(p, 0.52, 0.66))] };
    return path(p, view(pcB(), 3, 3, { pad: 0.0, region: UIREG }), [0.5, 0.62, view(U(pcB(), phoneB()), 4, 4, { pad: 0.0 })]);
  },

  privacy(S, p, ctx) {
    S.pc.glass = pcSelf();
    S.archAlpha = lerp(0.22, 1, range(p, 0.05, 0.25));
    S.nodes = { pc: 1, phone: 1, tablet: 1 };
    S.pulseOn = smooth(range(p, 0.15, 0.3));
    S.pulse = ctx.time * 0.22;
    S.continuous = S.pulseOn > 0;
    const tall = ctx.layout === 'tall';
    const B = U(pcB(), phoneB(), tabletB(), [-60, 0, -40, 60, 88, 0]);
    return tall ? view(B, -16, 22) : view(B, -16, 12, { pad: 0.0 });
  },

  devices(S, p, ctx) {
    S.pc.glass = pcSelf();
    S.archAlpha = lerp(1, 0.4, range(p, 0, 0.2));
    S.nodes = { pc: 1, phone: 1, tablet: 1 };
    const g = easeOut(range(p, 0.16, 0.36));
    S.laptop.o = g;
    S.laptop.lift = (1 - springScrub('bouncy', range(p, 0.16, 0.4), 0.8)) * 8;
    if (ctx.layout !== 'tall') S.tags.laptop = { x: LAYOUT.laptop[0], y: 0, z: LAYOUT.laptop[1] + 24, o: g };
    const tall = ctx.layout === 'tall';
    return tall ? view(U(pcB(), phoneB(), tabletB(), laptopB()), -10, 18) : view(U(pcB(), phoneB(), tabletB(), laptopB()), -10, 6, { pad: 0.0 });
  },
};

// The end view of each scene (where the next one starts its camera move from).
const endView = (i, ctx) => resolve(scenes[SCENES[i]](baseState(ctx), 1, ctx));
function resolve(v) {
  if (!v) return null;
  if (v.mix) { const [a, b, t] = v.mix; return t >= 1 ? b : t <= 0 ? a : { ...b, _mix: [a, b, t] }; }
  if (v.from) return v.t >= 1 ? v.to : { ...v.to, _mix: [v.from, v.to, v.t] };
  return v;
}

export function story(progress, t, ctx) {
  const { i, p } = progress;
  setGeometry(ctx.geo || ctx.layout);
  const c = { ...ctx, t, intro: ctx.intro, time: performance.now() / 1000 };
  const S = baseState(c);
  const name = SCENES[i];
  const raw = scenes[name](S, p, c);
  const region = REGION[ctx.layout];
  const fill = (v) => ({ ...v, region: v.region || region });
  // the camera: within a scene, its own move; entering a scene, from where the last one ended
  let cur = resolve(raw);
  let from, to, tt;
  if (cur._mix) { [from, to, tt] = cur._mix; } else { from = cur; to = cur; tt = 0; }
  if (i > 0) {
    const enter = easeInOut(range(p, 0, 0.26));
    if (enter < 1) {
      const prev = endView(i - 1, c);
      const target = tt > 0 ? from : cur;
      return finish(S, { from: fill(prev._mix ? prev._mix[1] : prev), to: fill(target), t: enter }, region);
    }
  }
  return finish(S, { from: fill(from), to: fill(to), t: tt }, region);
}
function finish(S, v, region) {
  S.view = v;
  return S;
}

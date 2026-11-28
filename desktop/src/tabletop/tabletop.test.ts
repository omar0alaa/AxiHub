import { describe, expect, it } from "vitest";
import type { PairedDevice } from "../api/contract";
import type { DeviceScreen } from "../api/screen";
import { appTile } from "./apps";
import { clipView, deskDeviceOf, sinceWords } from "./deskDevice";
import { deskLayout, slipPlace, type DeskItem } from "./layout";
import { bbox, density, fitK, measure, modelIdFor, modelOf, MODELS, shadowSize } from "./models";

const phone = { id: "p", name: "Pixel phone", kind: "phone" as const, model: "oneplus-ace-3" };
const tablet = { id: "t", name: "MatePad tablet", kind: "tablet" as const, model: "matepad-11-5-s" };
const pc = { id: "self", name: "Study PC", kind: "desktop" as const, model: "desktop-tower" };
const laptop = { id: "l", name: "Linux laptop", kind: "laptop" as const, model: null };

describe("models", () => {
  it("maps the model names devices report to drawings", () => {
    expect(modelIdFor("OnePlus PJE110")).toBe("oneplus-ace-3");
    expect(modelIdFor("CPH2609")).toBe("oneplus-ace-3");
    expect(modelIdFor("HUAWEI SLG-W09")).toBe("matepad-11-5-s");
    expect(modelIdFor("SLG_W09")).toBe("matepad-11-5-s");
    expect(modelIdFor("Pixel 8")).toBeNull();
    expect(modelIdFor(null)).toBeNull();
  });

  it("falls back to the kind's generic drawing, never another kind's", () => {
    expect(modelOf({ kind: "phone", model: null }).id).toBe("generic-phone");
    expect(modelOf({ kind: "laptop", model: "unknown" }).id).toBe("generic-laptop");
    expect(modelOf({ kind: "tablet", model: "oneplus-ace-3" }).id).toBe("generic-tablet");
    expect(modelOf({ kind: "desktop", model: "desktop-tower" }).id).toBe("desktop-tower");
  });

  it("scales with the square root of real size", () => {
    const g = measure(phone, 14);
    const m = MODELS["oneplus-ace-3"]!;
    const b = bbox(m);
    expect(g.s).toBeCloseTo(14 / Math.sqrt(Math.hypot(b.w, b.h)), 6);
    // DESIGN.md 3.1: a 6.7" phone at k = 14 is about 170 px tall.
    expect(g.h).toBeGreaterThan(160);
    expect(g.h).toBeLessThan(180);
    // A monitor is bigger than a phone, but not by its real factor.
    const desk = measure(pc, 14);
    expect(desk.h / g.h).toBeLessThan(2);
    expect(desk.w).toBeGreaterThan(g.w * 3);
  });

  it("puts the glass inside the frame", () => {
    for (const d of [phone, tablet, pc, laptop]) {
      const g = measure(d, 20);
      expect(g.screen.x).toBeGreaterThan(0);
      expect(g.screen.y).toBeGreaterThanOrEqual(0);
      expect(g.screen.x + g.screen.w).toBeLessThanOrEqual(g.w);
      expect(g.screen.y + g.screen.h).toBeLessThanOrEqual(g.h);
    }
  });

  it("fits a device into a box", () => {
    const k = fitK(tablet, 100, 100);
    const g = measure(tablet, k);
    expect(g.w).toBeLessThanOrEqual(100.001);
    expect(g.h).toBeLessThanOrEqual(100.001);
    expect(Math.max(g.w, g.h)).toBeCloseTo(100, 3);
  });

  it("sizes the two shadows from the object", () => {
    const s = shadowSize(measure(phone, 14));
    expect(s.h).toBeGreaterThanOrEqual(6);
    expect(s.h).toBeLessThanOrEqual(26);
    expect(shadowSize(measure(pc, 14)).w).toBeCloseTo(measure(pc, 14).w * 0.98, 4);
  });
});

describe("face density", () => {
  it("uses the width for portrait glass and the height for landscape", () => {
    expect(density(50, 120)).toEqual({ d: "xs", portrait: true });
    expect(density(100, 220)).toEqual({ d: "s", portrait: true });
    expect(density(200, 440)).toEqual({ d: "m", portrait: true });
    expect(density(320, 700)).toEqual({ d: "l", portrait: true });
    expect(density(200, 60)).toEqual({ d: "xs", portrait: false });
    expect(density(300, 100)).toEqual({ d: "s", portrait: false });
    expect(density(400, 200)).toEqual({ d: "m", portrait: false });
    expect(density(600, 400)).toEqual({ d: "l", portrait: false });
  });
});

describe("desk layout", () => {
  const items = (devices: (typeof phone | typeof tablet | typeof pc | typeof laptop)[], asleep: string[] = []): DeskItem<typeof phone>[] => [
    ...devices.map((d) => ({ device: d as typeof phone, shelf: asleep.includes(d.id) })),
    { add: true },
  ];

  it("becomes shelves below 640 px", () => {
    expect(deskLayout(639, 800, items([pc, phone])).mode).toBe("shelves");
    expect(deskLayout(640, 800, items([pc, phone])).mode).toBe("desk");
  });

  it("puts asleep devices on the wall shelf, smaller, and keeps every slot inside the window", () => {
    const L = deskLayout(1280, 680, items([pc, phone, tablet, laptop], ["l"]));
    const shelf = L.slots.filter((s) => s.row === "shelf");
    expect(shelf.map((s) => s.item.device?.id)).toEqual(["l"]);
    expect(L.ks).toBeLessThanOrEqual(L.k * 0.72 + 1e-9);
    expect(L.shelfY).not.toBeNull();
    for (const s of L.slots) {
      expect(s.x).toBeGreaterThanOrEqual(0);
      expect(s.x + s.w).toBeLessThanOrEqual(1280);
    }
    // The footprint comes last on the desk.
    const desk = L.slots.filter((s) => s.row === "desk");
    expect(desk[desk.length - 1]!.item.add).toBe(true);
  });

  it("never draws a phone taller than 300 px or 42% of the height", () => {
    const L = deskLayout(1920, 1080, items([pc, phone]));
    const p = L.slots.find((s) => s.item.device?.id === "p")!;
    expect(p.h).toBeLessThanOrEqual(Math.min(300, 1080 * 0.42) + 1);
  });

  it("with every other device asleep, they still rest on the shelf", () => {
    const L = deskLayout(1280, 680, items([pc, phone, tablet], ["p", "t"]));
    expect(L.slots.filter((s) => s.row === "shelf")).toHaveLength(2);
  });

  it("staggers placards that would touch", () => {
    const crowd = Array.from({ length: 7 }, (_, i) => ({ ...phone, id: `p${i}`, name: `A rather long phone name ${i}` }));
    const L = deskLayout(800, 700, [{ device: pc as unknown as typeof phone }, ...crowd.map((d) => ({ device: d })), { add: true }]);
    expect(L.slots.some((s) => s.plateRow === 1)).toBe(true);
  });

  it("gives a device's slip its own column, never wider than 300 px", () => {
    const L = deskLayout(1280, 680, items([pc, phone, tablet]));
    const p = L.slots.find((s) => s.item.device?.id === "p")!;
    const t = L.slots.find((s) => s.item.device?.id === "t")!;
    const a = slipPlace(p, L, 680)!;
    const b = slipPlace(t, L, 680)!;
    expect(a).not.toBeNull();
    if (a.form !== "chip" && b && b.form !== "chip") expect(a.x + a.width).toBeLessThanOrEqual(b.x + 1);
    expect(a.width).toBeLessThanOrEqual(300);
  });

  it("lets a slip use the room this PC and the footprint leave, its notch still on the device", () => {
    const L = deskLayout(1280, 680, items([pc, phone]));
    const p = L.slots.find((s) => s.item.device?.id === "p")!;
    const shared = slipPlace(p, L, 680)!;
    const roomy = slipPlace(p, L, 680, (s) => (s.item.add ? 84 : s.item.device?.id === "self" ? 48 : null), 1280)!;
    expect(roomy.width).toBeGreaterThanOrEqual(shared.form === "chip" ? 150 : shared.width);
    expect(roomy.width).toBeLessThanOrEqual(300);
    expect(roomy.x + roomy.notch).toBeCloseTo(p.x + p.w / 2, 0);
    expect(roomy.x).toBeGreaterThanOrEqual(0);
    expect(roomy.x + roomy.width).toBeLessThanOrEqual(1280);
  });
});

describe("desk devices", () => {
  const paired: PairedDevice = {
    id: "d1",
    name: "Pixel phone",
    device_type: "phone",
    platform: "android",
    paired_at: 0,
    state: "online",
    path: "direct",
    rtt_ms: 21,
    last_seen: 0,
    status: { battery_percent: 63.6, charging: null, network: "wifi", updated_at: 0, wifi_name: null },
    capabilities: [],
    disabled_capabilities: [],
    addresses: [],
    model: null,
  };

  it("takes the model from the adb facts and the battery from the status", () => {
    const screen = { facts: { manufacturer: "OnePlus", model: "PJE110", android_version: "16", api_level: 36, harmony: false, wireless_seen: true, usb_seen: false } } as DeviceScreen;
    const d = deskDeviceOf(paired, screen);
    expect(d.model).toBe("oneplus-ace-3");
    expect(d.modelName).toBe("OnePlus Ace 3");
    expect(d.system).toBe("Android 16");
    expect(d.battery).toEqual({ level: 64, charging: false });
    expect(d.network).toBe("Wi-Fi");
  });

  it("says HarmonyOS, and keeps an unknown model's own name", () => {
    const screen = { facts: { manufacturer: "Acme", model: "X1000", android_version: "12", api_level: 31, harmony: true, wireless_seen: false, usb_seen: true } } as DeviceScreen;
    const d = deskDeviceOf({ ...paired, device_type: "tablet" }, screen);
    expect(d.model).toBeNull();
    expect(d.modelName).toBe("Acme X1000");
    expect(d.system).toBe("HarmonyOS");
  });

  it("words when a device was last seen", () => {
    const now = new Date(2026, 10, 14, 21, 41).getTime();
    expect(sinceWords(new Date(2026, 10, 14, 19, 12).getTime(), now)).toBe("19:12");
    expect(sinceWords(new Date(2026, 10, 11, 9, 0).getTime(), now)).toMatch(/^[A-Z][a-z]{2}$/);
    expect(sinceWords(new Date(2026, 9, 2, 9, 0).getTime(), now)).toBe("2 Oct");
    expect(sinceWords(null)).toBeNull();
  });

  it("shows the last copy short, links without their scheme", () => {
    const base = { mime: "text/plain", data_path: null, size: 10, origin: "d1", time: 1 };
    expect(clipView({ ...base, kind: "text", text: "https://example.org/a/long/path/that/goes/on" })).toMatchObject({ kind: "link", short: "example.org/a/long/path/that/goe…" });
    expect(clipView({ ...base, kind: "text", text: "  hello\nworld " })).toMatchObject({ kind: "text", short: "hello world" });
    expect(clipView({ ...base, kind: "image", text: null, data_path: "C:\\x\\shot.png" })).toMatchObject({ kind: "image", short: "shot.png" });
    expect(clipView(null)).toBeNull();
  });
});

describe("app tiles", () => {
  it("knows common apps and gives others a steady colour", () => {
    expect(appTile("com.whatsapp", "WhatsApp").bg).toBe("#25D366");
    const a = appTile("org.example.notes", "Notes");
    expect(a).toEqual(appTile("org.example.notes", "Notes"));
    expect(a.mono).toBe("N");
  });
});

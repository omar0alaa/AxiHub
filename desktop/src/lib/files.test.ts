import { describe, expect, it } from "vitest";
import type { StorageEntry } from "../api/contract";
import {
  changedText,
  childPath,
  crumbsOf,
  fileSize,
  folderId,
  folderName,
  freeOf,
  groupEntries,
  lengthText,
  onlyMedia,
  orderOfHeader,
  orderQuery,
  previewKind,
  rangeBetween,
  selectedBytes,
  shortPath,
  ThumbQueue,
  tileMeta,
  usedFraction,
} from "./files";

const NOW = new Date(2026, 10, 14, 22, 0, 0).getTime();
const at = (h: number, m: number, daysAgo = 0) => new Date(2026, 10, 14 - daysAgo, h, m).getTime();

function entry(name: string, over: Partial<StorageEntry> = {}): StorageEntry {
  return { name, path: `DCIM/Camera/${name}`, dir: false, size: 3_400_000, modified: at(21, 18), mime: "image/jpeg", thumbnail: true, duration_ms: null, ...over };
}

describe("sizes", () => {
  it("says sizes in decimal units as phones count them", () => {
    expect(fileSize(3_400_000)).toBe("3.4 MB");
    expect(fileSize(200_000)).toBe("200 KB");
    expect(fileSize(48_600_000)).toBe("49 MB");
    expect(fileSize(41_200_000_000)).toBe("41.2 GB");
    expect(fileSize(22_500_000_000)).toBe("22.5 GB");
    expect(fileSize(64_000_000_000)).toBe("64.0 GB");
    expect(fileSize(128_000_000_000)).toBe("128 GB");
    expect(fileSize(400)).toBe("1 KB");
    expect(fileSize(0)).toBe("0 KB");
  });
  it("says what is free of a root, and how much is used", () => {
    expect(freeOf({ total: 128_000_000_000, free: 41_200_000_000 })).toBe("41.2 GB free of 128 GB");
    expect(freeOf({ total: null, free: null })).toBeNull();
    expect(usedFraction({ total: 100, free: 25 })).toBe(0.75);
    expect(usedFraction({ total: 0, free: 0 })).toBeNull();
  });
});

describe("tiles and rows", () => {
  it("writes the second line of a tile and the list's Changed", () => {
    expect(tileMeta(entry("a.jpg"), NOW)).toBe("3.4 MB · 21:18");
    expect(tileMeta(entry("b.jpg", { modified: at(19, 4, 1), size: 3_000_000 }), NOW)).toBe("3.0 MB · Yesterday");
    expect(tileMeta(entry("Camera", { dir: true, size: 0, modified: at(9, 0, 4) }), NOW)).toBe("Folder · Tuesday");
    expect(changedText(at(19, 5), NOW)).toBe("Today 19:05");
    expect(changedText(at(9, 40, 1), NOW)).toBe("Yesterday");
  });
  it("writes a video's length", () => {
    expect(lengthText(42_000)).toBe("0:42");
    expect(lengthText(118_000)).toBe("1:58");
  });
  it("knows how to preview a file", () => {
    expect(previewKind({ name: "a.JPG", mime: null })).toBe("image");
    expect(previewKind({ name: "clip.mp4", mime: "video/mp4" })).toBe("video");
    expect(previewKind({ name: "Boarding pass.pdf", mime: "application/pdf" })).toBe("pdf");
    expect(previewKind({ name: "notes.docx", mime: null })).toBe("none");
  });
});

describe("order and grouping", () => {
  it("maps the paper's orders to the listing's", () => {
    expect(orderQuery("newest")).toEqual({ sort: "modified", descending: true });
    expect(orderQuery("name")).toEqual({ sort: "name", descending: false });
    expect(orderQuery("largest")).toEqual({ sort: "size", descending: true });
    expect(orderOfHeader("modified")).toBe("newest");
    expect(orderOfHeader("size")).toBe("largest");
  });
  it("groups newest first by day, folders first, and keeps other orders as one grid", () => {
    const list = [
      entry("Screenshots", { dir: true, size: 0, modified: at(22, 5, 1) }),
      entry("a.jpg"),
      entry("b.jpg", { modified: at(13, 30) }),
      entry("c.jpg", { modified: at(19, 4, 1) }),
      entry("d.jpg", { modified: at(17, 48, 2) }),
    ];
    const g = groupEntries(list, "newest", NOW);
    expect(g.map((x) => [x.heading, x.entries.length])).toEqual([
      [null, 1],
      ["Today", 2],
      ["Yesterday", 1],
      ["Thursday", 1],
    ]);
    expect(groupEntries(list, "name", NOW)).toEqual([{ heading: null, entries: list }]);
    expect(groupEntries([], "newest", NOW)).toEqual([]);
  });
});

describe("paths and selection", () => {
  it("makes crumbs and child paths", () => {
    expect(crumbsOf("DCIM/Camera")).toEqual([
      { name: "DCIM", path: "DCIM" },
      { name: "Camera", path: "DCIM/Camera" },
    ]);
    expect(crumbsOf("")).toEqual([]);
    expect(childPath("", "DCIM")).toBe("DCIM");
    expect(childPath("DCIM", "Camera")).toBe("DCIM/Camera");
  });
  it("selects a range either way and sums what is selected", () => {
    const order = ["a", "b", "c", "d"];
    expect(rangeBetween(order, "b", "d")).toEqual(["b", "c", "d"]);
    expect(rangeBetween(order, "d", "a")).toEqual(["a", "b", "c", "d"]);
    expect(rangeBetween(order, null, "c")).toEqual(["c"]);
    expect(rangeBetween(order, "x", "c")).toEqual(["c"]);
    const list = [entry("a.jpg"), entry("b.jpg", { size: 2_300_000 })];
    expect(selectedBytes(list, new Set([list[0]!.path, list[1]!.path]))).toBe(5_700_000);
  });
  it("tells media collections from real storage", () => {
    const media = [
      { id: "photos", name: "Photos and videos", kind: "folder" as const, total: null, free: null, writable: false },
      { id: "music", name: "Music and audio", kind: "folder" as const, total: null, free: null, writable: false },
    ];
    expect(onlyMedia(media, true)).toBe(true);
    expect(onlyMedia(media, false)).toBe(false);
    expect(onlyMedia([{ ...media[0]!, kind: "internal" }], true)).toBe(false);
  });
  it("shortens a user folder and names shared folders uniquely", () => {
    expect(shortPath("C:\\Users\\someone\\Downloads\\AxiHub")).toBe("Downloads\\AxiHub");
    expect(shortPath("/home/someone/Pictures")).toBe("~/Pictures");
    expect(folderName("D:\\Photos\\2026")).toBe("2026");
    const taken = [{ id: "pictures", name: "Pictures", path: "x", writable: false }];
    expect(folderId("Pictures", taken)).toBe("pictures-2");
    expect(folderId("Café Menus!", [])).toBe("cafe-menus");
    expect(folderId("日本", [])).toBe("folder");
    expect(folderId("x".repeat(100), []).length).toBeLessThanOrEqual(64);
    expect(folderId("x".repeat(100), [])).toMatch(/^[A-Za-z0-9_-]{1,64}$/);
  });
});

describe("thumbnail queue", () => {
  it("fetches at most six at once, newest first, drops what left the screen, and caches", async () => {
    const q = new ThumbQueue(6);
    const resolvers: Record<string, (v: string | null) => void> = {};
    let calls = 0;
    const fetch = (k: string) => () =>
      new Promise<string | null>((r) => {
        calls++;
        resolvers[k] = r;
      });
    const got: Record<string, string | null> = {};
    const cancels: Record<string, () => void> = {};
    for (let i = 0; i < 10; i++) cancels[`t${i}`] = q.want(`t${i}`, fetch(`t${i}`), (u) => (got[`t${i}`] = u));
    expect(q.inFlight).toBe(6);
    expect(calls).toBe(6);
    // The first six asked are out; t6..t9 wait. t7 scrolls away before its turn.
    cancels.t7!();
    resolvers.t0!("url0");
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(got.t0).toBe("url0");
    // The newest waiting wish goes next: t9.
    expect(Object.keys(resolvers)).toContain("t9");
    expect(Object.keys(resolvers)).not.toContain("t7");
    expect(q.peek("t0")).toBe("url0");
    let again: string | null | undefined;
    q.want("t0", fetch("t0"), (u) => (again = u));
    expect(again).toBe("url0");
  });
});

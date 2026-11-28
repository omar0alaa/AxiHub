/**
 * The Files paper's logic (spec/phase3.md 5), kept apart from the view so it can be tested: sizes as the paper
 * says them, the order and grouping of a folder, the crumbs of a path, selecting a range, the queue that fetches
 * thumbnails for visible tiles only (a few at a time), and the id of a newly shared folder.
 */
import type { SharedFolder, StorageEntry, StorageRoot, StorageSort } from "../api/contract";
import { dayHeading, formatClock } from "./format";

/** The paper's orders: the sort sent to `storage_list` and whether it runs backwards. */
export type FileOrder = "newest" | "name" | "largest";

export const ORDER_LABELS: Record<FileOrder, string> = { newest: "Newest first", name: "By name", largest: "Largest first" };

export function orderQuery(order: FileOrder): { sort: StorageSort; descending: boolean } {
  switch (order) {
    case "newest":
      return { sort: "modified", descending: true };
    case "largest":
      return { sort: "size", descending: true };
    case "name":
      return { sort: "name", descending: false };
  }
}

/** The order a list header asks for: Name, Changed (newest first), Size (largest first). */
export function orderOfHeader(h: StorageSort): FileOrder {
  return h === "name" ? "name" : h === "modified" ? "newest" : "largest";
}

/** "3.4 MB", "200 KB", "49 MB", "1.2 GB": decimal units, as phones and the design count storage. */
export function fileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 KB";
  if (bytes < 1e6) return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
  const [n, u] = bytes < 1e9 ? [1e6, "MB"] : bytes < 1e12 ? [1e9, "GB"] : [1e12, "TB"];
  const v = bytes / n;
  // Megabytes keep a decimal below ten; gigabytes keep one below a hundred ("41.2 GB free of 128 GB").
  const decimal = u === "MB" ? v < 10 : v < 100;
  return `${decimal ? v.toFixed(1) : Math.round(v)} ${u}`;
}

/** "41.2 GB free of 128 GB", or null when the device did not say. */
export function freeOf(root: Pick<StorageRoot, "total" | "free">): string | null {
  if (root.total === null || root.free === null || root.total <= 0) return null;
  return `${fileSize(root.free)} free of ${fileSize(root.total)}`;
}

/** The used part of a root, 0..1, or null. */
export function usedFraction(root: Pick<StorageRoot, "total" | "free">): number | null {
  if (root.total === null || root.free === null || root.total <= 0) return null;
  return Math.max(0, Math.min(1, (root.total - root.free) / root.total));
}

/** A tile's second line: "3.4 MB · 21:18" today, "3.0 MB · Yesterday", "Folder · Monday". */
export function tileMeta(e: StorageEntry, now: number = Date.now()): string {
  const day = dayHeading(e.modified, now);
  const when = day === "Today" ? formatClock(e.modified) : day;
  return `${e.dir ? "Folder" : fileSize(e.size)} · ${when}`;
}

/** The list view's "Changed": "Today 19:05", "Yesterday", "Wednesday", "12 Nov". */
export function changedText(modified: number, now: number = Date.now()): string {
  const day = dayHeading(modified, now);
  return day === "Today" ? `Today ${formatClock(modified)}` : day;
}

/** A video's length for its pill: "0:42", "1:58". */
export function lengthText(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export type FileGroup = { heading: string | null; entries: StorageEntry[] };

/**
 * How the grid lays a folder out: newest first reads like a camera roll, files grouped by day under headings,
 * folders first in their own group; other orders are one grid. Folders always come first (the listing's order).
 */
export function groupEntries(entries: readonly StorageEntry[], order: FileOrder, now: number = Date.now()): FileGroup[] {
  if (order !== "newest") return entries.length ? [{ heading: null, entries: [...entries] }] : [];
  const groups: FileGroup[] = [];
  const dirs = entries.filter((e) => e.dir);
  if (dirs.length) groups.push({ heading: null, entries: dirs });
  for (const e of entries) {
    if (e.dir) continue;
    const h = dayHeading(e.modified, now);
    const last = groups[groups.length - 1];
    if (last && last.heading === h) last.entries.push(e);
    else groups.push({ heading: h, entries: [e] });
  }
  return groups;
}

/** The crumbs of a path below a root: each folder with the path that opens it. */
export function crumbsOf(path: string): { name: string; path: string }[] {
  const parts = path.split("/").filter(Boolean);
  return parts.map((name, i) => ({ name, path: parts.slice(0, i + 1).join("/") }));
}

/** The path of a child entry. */
export function childPath(path: string, name: string): string {
  return path ? `${path}/${name}` : name;
}

/** What a shift-click selects: every file between the anchor and the clicked one, both included. */
export function rangeBetween(order: readonly string[], anchor: string | null, to: string): string[] {
  const b = order.indexOf(to);
  if (b < 0) return [];
  const a = anchor === null ? -1 : order.indexOf(anchor);
  if (a < 0) return [to];
  return order.slice(Math.min(a, b), Math.max(a, b) + 1);
}

/** The size of what is selected (folders count 0: the copy brings what they hold). */
export function selectedBytes(entries: readonly StorageEntry[], selected: ReadonlySet<string>): number {
  return entries.reduce((n, e) => (selected.has(e.path) ? n + e.size : n), 0);
}

/** Quick look is refused for files over 256 MiB (contract 10, `storage_open`). */
export const QUICK_LOOK_LIMIT = 256 * 1024 * 1024;

export type PreviewKind = "image" | "video" | "pdf" | "none";

export function previewKind(e: Pick<StorageEntry, "name" | "mime">): PreviewKind {
  const mime = e.mime ?? "";
  const n = e.name.toLowerCase();
  if (mime.startsWith("image/") || /\.(jpe?g|png|gif|webp|bmp|avif)$/.test(n)) return "image";
  if (mime.startsWith("video/") || /\.(mp4|webm|mov|m4v)$/.test(n)) return "video";
  if (mime === "application/pdf" || n.endsWith(".pdf")) return "pdf";
  return "none";
}

/**
 * Android without all-files access serves only its media collections: every root a read-only collection
 * ("Photos and videos", "Music and audio"), none of them its internal storage.
 */
export function onlyMedia(roots: readonly StorageRoot[], android: boolean): boolean {
  return android && roots.length > 0 && roots.every((r) => r.kind === "folder" && !r.writable);
}

/** A path as a person reads it: the user folder's part left out ("Downloads\AxiHub"). */
export function shortPath(path: string): string {
  const s = path.replace(/^[A-Za-z]:\\Users\\[^\\]+\\/, "").replace(/^\/home\/[^/]+\//, "~/");
  // A deep folder keeps its last two parts, as much as a toast's line has room for ("…\Downloads\AxiHub").
  const sep = s.includes("\\") ? "\\" : "/";
  const parts = s.split(/[\\/]/).filter(Boolean);
  return parts.length > 3 ? `…${sep}${parts.slice(-2).join(sep)}` : s;
}

/** A new shared folder's id, from its name: 1 to 64 of A-Z a-z 0-9 - _, unique among the others. */
export function folderId(name: string, taken: readonly SharedFolder[]): string {
  const base =
    name
      .normalize("NFKD")
      .replace(/[^A-Za-z0-9_-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .toLowerCase()
      .slice(0, 56) || "folder";
  const used = new Set(taken.map((f) => f.id));
  if (!used.has(base)) return base;
  for (let i = 2; ; i++) {
    const id = `${base}-${i}`;
    if (!used.has(id)) return id;
  }
}

/** The folder's own name from its absolute path. */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/**
 * Fetches thumbnails for the tiles on screen only: at most `limit` at a time, newest requests first, and a
 * request for a tile scrolled away before its turn is dropped. Results are kept for the session by key.
 */
export class ThumbQueue {
  private readonly cache = new Map<string, string | null>();
  private readonly wanted = new Map<string, () => Promise<string | null>>();
  private running = 0;
  private readonly waiters = new Map<string, ((url: string | null) => void)[]>();

  constructor(private readonly limit = 6) {}

  /** A known result (a URL, or null for "no picture"), or undefined while unknown. */
  peek(key: string): string | null | undefined {
    return this.cache.get(key);
  }

  /** Asks for a thumbnail; `done` gets it when it arrives. Returns a cancel for when the tile leaves the screen. */
  want(key: string, fetch: () => Promise<string | null>, done: (url: string | null) => void): () => void {
    if (this.cache.has(key)) {
      done(this.cache.get(key) ?? null);
      return () => {};
    }
    const list = this.waiters.get(key) ?? [];
    list.push(done);
    this.waiters.set(key, list);
    this.wanted.set(key, fetch);
    this.pump();
    return () => {
      const w = this.waiters.get(key)?.filter((f) => f !== done) ?? [];
      if (w.length) this.waiters.set(key, w);
      else {
        this.waiters.delete(key);
        this.wanted.delete(key);
      }
    };
  }

  /** How many requests are out now (tests). */
  get inFlight(): number {
    return this.running;
  }

  private pump() {
    while (this.running < this.limit && this.wanted.size) {
      // The newest wish first: what was just scrolled into view.
      const key = [...this.wanted.keys()].pop()!;
      const fetch = this.wanted.get(key)!;
      this.wanted.delete(key);
      this.running++;
      void fetch()
        .then(
          (url) => url,
          () => null,
        )
        .then((url) => {
          this.running--;
          this.cache.set(key, url);
          for (const f of this.waiters.get(key) ?? []) f(url);
          this.waiters.delete(key);
          this.pump();
        });
    }
  }
}

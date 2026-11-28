/**
 * The Files paper (spec/phase3.md 5): another device's folders, read and copied, never changed.
 *
 * - **Where you are**: crumbs (the device, the root, each folder); the order (Newest first, By name, Largest
 *   first), Grid | List, Add files (into this folder, when its root takes files). A device with two or more
 *   roots shows them as cards first; one root opens straight into it.
 * - **The folder**: `storage_list` 200 at a time, the next page when you scroll near the end. Pictures come
 *   from `storage_thumbnail` for the tiles on screen only, six at a time, kept for the session. Newest first
 *   reads like a camera roll (days under headings, folders first).
 * - **Choosing**: click, Ctrl+click, Shift+click, the round check; arrows, Enter, Space, Ctrl+A, Ctrl+C, Esc.
 *   The selection bar copies to this PC (`storage_fetch`: an ordinary incoming transfer, with the pictures
 *   flying into Transfers and a toast that follows it) or quick-looks one file (`storage_open`).
 * - **Drop in**: files dragged from Explorer over the folder go into it (`send_files_to`); dropped on the device
 *   in the rail they go to its received files, as everywhere else.
 * - **States**: opening (after 300 ms), empty, asleep, only media collections, not shared, a failed request.
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { errorMessage, type StorageEntry, type StorageRoot } from "../../../api/contract";
import {
  changedText,
  childPath,
  crumbsOf,
  fileSize,
  freeOf,
  groupEntries,
  lengthText,
  onlyMedia,
  orderOfHeader,
  orderQuery,
  ORDER_LABELS,
  previewKind,
  QUICK_LOOK_LIMIT,
  rangeBetween,
  selectedBytes,
  ThumbQueue,
  tileMeta,
  usedFraction,
  type FileOrder,
} from "../../../lib/files";
import { dayHeading, formatClock } from "../../../lib/format";
import { reducedMotion, springEl } from "../../../motion/spring";
import { useHubContext } from "../../../state/hub";
import type { DeskDevice } from "../../../tabletop/deskDevice";
import { Btn } from "../../../ui/controls";
import { Glyph, Icon } from "../../../ui/icons";
import { useMenu } from "../../../ui/Menu";
import { useToast } from "../../../ui/Toasts";
import { fileKind, kindNoun } from "../../common";
import { copyToast } from "./CopyToasts";
import "../../../styles/p3-files.css";

/** A page of a folder. */
const PAGE = 200;
/** "Opening Camera on Pixel phone…" only when it takes longer than this. */
const SLOW_MS = 300;

type View = "grid" | "list";

/** Review hooks (mock only, src/app/review3/files.ts): where the paper opens and what it shows first. */
export interface FilesSeed {
  root?: string | null;
  path?: string;
  view?: View;
  order?: FileOrder;
  select?: string[];
  drop?: boolean;
  look?: string;
  /** Show the opening line at once and keep it. */
  loading?: boolean;
  copy?: boolean;
}
export const filesReview: { seed: FilesSeed | null } = { seed: null };

/** Where each device's paper was (this run), so coming back finds the same folder. */
const memory = new Map<string, { root: string | null; path: string; view: View; order: FileOrder }>();
/** Thumbnails for the session, six requests at a time. */
const thumbs = new ThumbQueue(6);

interface Listing {
  root: string;
  path: string;
  entries: StorageEntry[];
  next: string | null;
  /** Bumped per folder opened (the tiles rise in once). */
  key: number;
}

export function FilesPaper({ d }: { d: DeskDevice }) {
  const { api, store, shell } = useHubContext();
  const toast = useToast();
  const menu = useMenu();
  const online = d.state === "online";
  const seed = useRef(filesReview.seed);
  const [seed0] = useState(() => filesReview.seed);
  const mem = memory.get(d.id);
  const [roots, setRoots] = useState<StorageRoot[] | null>(null);
  const [rootsErr, setRootsErr] = useState<null | "notshared" | "failed">(null);
  const [view, setView] = useState<View>(seed0?.view ?? mem?.view ?? "grid");
  const [order, setOrder] = useState<FileOrder>(seed0?.order ?? mem?.order ?? "newest");
  const [listing, setListing] = useState<Listing | null>(null);
  const [wait, setWait] = useState<string | null>(null);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [anchor, setAnchor] = useState<string | null>(null);
  const [dropping, setDropping] = useState(!!seed0?.drop);
  const [look, setLook] = useState<string | null>(null);
  const run = useRef(0);
  const keyRef = useRef(0);
  const paperRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const selBar = useRef<HTMLDivElement>(null);
  const loadingMore = useRef(false);

  const root = listing ? (roots?.find((r) => r.id === listing.root) ?? null) : null;
  const android = d.paired?.platform === "android";
  const noun = kindNoun(d.kind);

  /** Try again after a failure calls the newest `open`. */
  const openRef = useRef<((rootId: string, path: string, ord?: FileOrder, label?: string) => Promise<void>) | null>(null);
  /** Opens a folder (a root's top with path ""). The folder on screen stays until the new one is there. */
  const open = useCallback(
    async (rootId: string, path: string, ord: FileOrder = order, label?: string) => {
      const my = ++run.current;
      const name = label ?? (path.split("/").pop() || roots?.find((r) => r.id === rootId)?.name || "it");
      const slow = window.setTimeout(() => my === run.current && setWait(`Opening ${name} on ${d.name}…`), SLOW_MS);
      try {
        const q = orderQuery(ord);
        const l = await api.storage_list(d.id, rootId, path, null, PAGE, q.sort, q.descending);
        if (my !== run.current) return;
        setListing({ root: rootId, path, entries: l.entries, next: l.next, key: ++keyRef.current });
        setSel(new Set());
        setAnchor(null);
        bodyRef.current?.scrollTo({ top: 0 });
      } catch (err) {
        if (my !== run.current) return;
        toast({ bad: true, icon: "warn", title: `Couldn’t open ${name} on ${d.name}`, text: errorMessage(err), wrap: true, acts: [{ label: "Try again", run: () => void openRef.current?.(rootId, path, ord, label) }] });
      } finally {
        window.clearTimeout(slow);
        if (my === run.current && !seed.current?.loading) setWait(null);
      }
    },
    [api, d.id, d.name, order, roots, toast],
  );
  useEffect(() => {
    openRef.current = open;
  }, [open]);

  // The roots, when the device is awake. One root opens straight into it.
  useEffect(() => {
    if (!online) return;
    let off = false;
    api
      .storage_roots(d.id)
      .then((list) => {
        if (off) return;
        setRoots(list);
        setRootsErr(null);
        const s = seed.current;
        const remembered = memory.get(d.id);
        const start = s?.root !== undefined ? s.root : (remembered?.root ?? null);
        const at = list.find((r) => r.id === start) ?? (list.length === 1 ? list[0] : undefined);
        if (s?.loading) setWait(`Opening ${s.path?.split("/").pop() || at?.name || ""} on ${d.name}…`);
        else if (at) void open(at.id, at.id === start ? (s?.path ?? remembered?.path ?? "") : "");
      })
      .catch((err: unknown) => {
        if (off) return;
        setRoots([]);
        setRootsErr(err && typeof err === "object" && "kind" in err && err.kind === "failed" ? "notshared" : "failed");
      });
    return () => {
      off = true;
    };
    // Once per device and wake; `open` changes with the order and must not reload the roots.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, d.id, online]);

  // Remember where the paper is.
  useEffect(() => {
    memory.set(d.id, { root: listing?.root ?? null, path: listing?.path ?? "", view, order });
  }, [d.id, listing?.root, listing?.path, view, order]);

  // Review: the selection, the quick look and a copy asked for by the URL, once the folder is there.
  useEffect(() => {
    const s = seed.current;
    if (!s || !listing) return;
    if (s.select) setSel(new Set(listing.entries.filter((e) => s.select!.includes(e.name)).map((e) => e.path)));
    if (s.look) setLook(listing.entries.find((e) => e.name === s.look)?.path ?? null);
    if (s.copy) window.setTimeout(() => document.querySelector<HTMLButtonElement>("[data-fscopy]")?.click(), 300);
    seed.current = null;
    filesReview.seed = null;
  }, [listing]);

  // A folder opening: its tiles rise 8 px and fade in, 18 ms apart, at most 18 (smooth).
  useLayoutEffect(() => {
    const body = bodyRef.current;
    if (!body || reducedMotion()) return;
    const items = [...body.querySelectorAll<HTMLElement>(".tl, .fl, .rootcard")].slice(0, 18);
    items.forEach((t, i) => {
      t.style.opacity = "0";
      window.setTimeout(() => {
        const s = springEl(t, { y: 8, opacity: 0 }, { preset: "smooth" });
        void s.to({ y: 0, opacity: 1 }).then(() => {
          if (s.settled()) t.style.transform = "";
        });
      }, i * 18);
    });
  }, [listing?.key, roots, view]);

  // The selection bar rises 16 px when something is first chosen.
  const any = sel.size > 0;
  useLayoutEffect(() => {
    const b = selBar.current;
    if (!b || !any || reducedMotion()) return;
    void springEl(b, { y: 16, opacity: 0 }, { preset: "smooth" }).to({ y: 0, opacity: 1 });
  }, [any]);

  const reorder = (o: FileOrder) => {
    setOrder(o);
    if (listing) void open(listing.root, listing.path, o);
  };

  // The next page when the end of the folder comes near.
  const onScroll = () => {
    const b = bodyRef.current;
    if (!b || !listing?.next || loadingMore.current) return;
    if (b.scrollTop + b.clientHeight < b.scrollHeight - 600) return;
    loadingMore.current = true;
    const at = listing;
    const q = orderQuery(order);
    void api
      .storage_list(d.id, at.root, at.path, at.next, PAGE, q.sort, q.descending)
      .then((l) => setListing((cur) => (cur && cur.key === at.key ? { ...cur, entries: [...cur.entries, ...l.entries], next: l.next } : cur)))
      .catch(() => {})
      .finally(() => (loadingMore.current = false));
  };

  const files = useMemo(() => listing?.entries.filter((e) => !e.dir) ?? [], [listing]);
  const groups = useMemo(() => (listing ? groupEntries(listing.entries, order) : []), [listing, order]);
  const visualOrder = useMemo(() => groups.flatMap((g) => g.entries.map((e) => e.path)), [groups]);
  const chosen = files.filter((e) => sel.has(e.path));
  const bytes = selectedBytes(files, sel);

  // ---------------------------------------------------------------- copying

  const copy = async (paths: string[]) => {
    if (!listing || !paths.length) return;
    const names = files.filter((e) => paths.includes(e.path)).map((e) => e.name);
    flyToTransfers(paths, bodyRef.current);
    setSel(new Set());
    try {
      const t = await api.storage_fetch(d.id, listing.root, paths, null);
      store.trackTransfer(t);
      copyToast({ id: t.id, device: d.name, count: paths.length, first: names[0] ?? t.items[0]?.name ?? "the file" });
      bounceCount();
    } catch (err) {
      toast({ bad: true, icon: "warn", title: `Couldn’t copy from ${d.name}`, text: errorMessage(err), wrap: true });
    }
  };

  // ---------------------------------------------------------------- dropping files in

  const latest = useRef({ listing, root, d });
  useEffect(() => {
    latest.current = { listing, root, d };
  });
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void shell
      .onFileDrop((e) => {
        const { listing: l, root: r, d: dev } = latest.current;
        const box = paperRef.current?.getBoundingClientRect();
        const inside = !!box && !!l && e.x >= box.left && e.x <= box.right && e.y >= box.top + 56 && e.y <= box.bottom;
        if (e.type === "leave") return setDropping(false);
        if (e.type !== "drop") return setDropping(inside);
        setDropping(false);
        if (!inside || !l || !r || !r.writable || !e.paths.length) return;
        void (async () => {
          try {
            const t = await api.send_files_to(dev.id, e.paths, l.root, l.path);
            store.trackTransfer(t);
            const first = e.paths[0]!.split(/[\\/]/).pop() ?? "your file";
            const where = l.path.split("/").pop() || r.name;
            toast({ icon: "upload", title: `Putting ${e.paths.length === 1 ? first : `${e.paths.length} files`} in ${where}`, text: `On ${dev.name}. It’s in Transfers too.`, timeout: 3500 });
          } catch (err) {
            toast({ bad: true, icon: "warn", title: `Not sent to ${dev.name}`, text: errorMessage(err), wrap: true });
          }
        })();
      })
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [shell, api, store, toast]);

  const addFiles = async () => {
    if (!listing || !root?.writable) return;
    const paths = await shell.pickFiles(`Choose files to put on ${d.name}`).catch(() => [] as string[]);
    if (!paths.length) return;
    try {
      const t = await api.send_files_to(d.id, paths, listing.root, listing.path);
      store.trackTransfer(t);
      const first = paths[0]!.split(/[\\/]/).pop() ?? "your file";
      toast({ icon: "upload", title: `Putting ${paths.length === 1 ? first : `${paths.length} files`} in ${listing.path.split("/").pop() || root.name}`, text: `On ${d.name}. It’s in Transfers too.`, timeout: 3500 });
    } catch (err) {
      toast({ bad: true, icon: "warn", title: `Not sent to ${d.name}`, text: errorMessage(err), wrap: true });
    }
  };

  // ---------------------------------------------------------------- choosing

  const choose = (e: StorageEntry, ev: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }, toggle = false) => {
    if (ev.ctrlKey || ev.metaKey || toggle) {
      const next = new Set(sel);
      if (next.has(e.path)) next.delete(e.path);
      else next.add(e.path);
      setSel(next);
      setAnchor(e.path);
    } else if (ev.shiftKey && anchor) {
      const filesOnly = visualOrder.filter((p) => files.some((f) => f.path === p));
      setSel(new Set([...sel, ...rangeBetween(filesOnly, anchor, e.path)]));
    } else {
      const only = sel.size === 1 && sel.has(e.path);
      setSel(only ? new Set() : new Set([e.path]));
      setAnchor(e.path);
    }
  };

  const activate = (e: StorageEntry) => {
    if (!listing) return;
    if (e.dir) void open(listing.root, childPath(listing.path, e.name), order, e.name);
    else if (e.size <= QUICK_LOOK_LIMIT) setLook(e.path);
  };

  const onKey = (ev: KeyboardEvent<HTMLDivElement>) => {
    const t = (ev.target as HTMLElement).closest<HTMLElement>("[data-entry]");
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "a" && files.length) {
      ev.preventDefault();
      setSel(new Set(files.map((f) => f.path)));
      return;
    }
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "c" && sel.size) {
      ev.preventDefault();
      void copy([...sel]);
      return;
    }
    if (ev.key === "Escape" && sel.size) {
      ev.preventDefault();
      ev.stopPropagation();
      setSel(new Set());
      return;
    }
    if (!t || !listing) return;
    const e = listing.entries.find((x) => x.path === t.dataset.entry);
    if (!e) return;
    if (ev.key === "Enter") {
      ev.preventDefault();
      activate(e);
    } else if (ev.key === " ") {
      ev.preventDefault();
      if (!e.dir && e.size <= QUICK_LOOK_LIMIT) setLook(e.path);
    } else if (ev.key.startsWith("Arrow")) {
      ev.preventDefault();
      const all = [...(bodyRef.current?.querySelectorAll<HTMLElement>("[data-entry]") ?? [])];
      const i = all.indexOf(t);
      // A row of the grid: the tiles that share the first tile's top.
      const cols = view === "list" ? 1 : Math.max(1, all.filter((x) => x.parentElement === t.parentElement && x.offsetTop === t.offsetTop).length);
      const step = ev.key === "ArrowRight" ? 1 : ev.key === "ArrowLeft" ? -1 : ev.key === "ArrowDown" ? cols : -cols;
      all[Math.max(0, Math.min(all.length - 1, i + step))]?.focus();
    }
  };

  // ---------------------------------------------------------------- what the paper shows

  if (!d.paired) return null;
  if (!online)
    return (
      <div className="fsx">
        <div className="fs-state">
          <DeviceGlyph d={d} asleep />
          <h2>{d.name} is asleep</h2>
          <p>Its files stay on it, so browsing needs it awake. It reconnects by itself when it wakes.</p>
        </div>
      </div>
    );
  if (rootsErr === "notshared")
    return (
      <div className="fsx">
        <div className="fs-state">
          <DeviceGlyph d={d} />
          <h2>{d.name} isn’t sharing its files</h2>
          <p>
            On {d.name}, open AxiHub › Settings and turn on <b>Let your devices browse this {noun}</b>.
          </p>
        </div>
      </div>
    );

  const writable = !!root?.writable;
  const where = listing ? listing.path.split("/").pop() || root?.name || d.name : d.name;
  const lookList = files.filter((e) => e.size <= QUICK_LOOK_LIMIT);
  const lookIndex = look ? lookList.findIndex((e) => e.path === look) : -1;
  const one = chosen.length === 1 ? chosen[0]! : null;
  const tooBig = !!one && one.size > QUICK_LOOK_LIMIT;

  let body: ReactNode;
  if (wait) {
    body = (
      <div className="fs-wait" role="status">
        <span className="spin" aria-hidden="true" />
        {wait}
      </div>
    );
  } else if (rootsErr === "failed") {
    body = (
      <div className="fs-state">
        <DeviceGlyph d={d} />
        <h2>{d.name} didn’t answer</h2>
        <p>Its folders couldn’t be listed just now.</p>
      </div>
    );
  } else if (!listing) {
    body = roots ? <Roots d={d} roots={roots} limited={onlyMedia(roots, android)} onOpen={(r) => void open(r.id, "", order, r.name)} /> : null;
  } else if (!listing.entries.length) {
    body = (
      <div className="fs-state fs-state--empty">
        <Icon name="folder" size={28} />
        <h2>This folder is empty</h2>
        <p>{writable ? `Drop files here to put them in ${where} on ${d.name}.` : "Nothing to show here."}</p>
      </div>
    );
  } else if (view === "grid") {
    body = groups.map((g, gi) => (
      <div key={g.heading ?? `g${gi}`} role="group" aria-label={g.heading ?? "Folders"}>
        {g.heading ? <h3 className="fday">{g.heading}</h3> : null}
        <div className="tiles" role="listbox" aria-multiselectable="true" aria-label={g.heading ?? "Folders"}>
          {g.entries.map((e) => (
            <Tile
              key={e.path}
              e={e}
              d={d}
              root={listing.root}
              selected={sel.has(e.path)}
              focusable={sel.has(e.path) || (sel.size === 0 && e.path === visualOrder[0])}
              bodyRef={bodyRef}
              onClick={(ev, check) => (e.dir ? activate(e) : choose(e, ev, check))}
              onOpen={() => activate(e)}
            />
          ))}
        </div>
      </div>
    ));
  } else {
    body = (
      <div className="flist" role="listbox" aria-multiselectable="true" aria-label="Files">
        <div className="fl-h">
          {(["name", "modified", "size"] as const).map((h) => {
            const on = orderOfHeader(h) === order;
            return (
              <button key={h} className={`lh${on ? " on" : ""}`} type="button" aria-sort={on ? (h === "name" ? "ascending" : "descending") : undefined} onClick={() => reorder(orderOfHeader(h))}>
                {h === "name" ? "Name" : h === "modified" ? "Changed" : "Size"}
                {on ? <Icon name="chevd" size={14} /> : null}
              </button>
            );
          })}
        </div>
        {listing.entries.map((e) => (
          <Row key={e.path} e={e} d={d} root={listing.root} selected={sel.has(e.path)} focusable={sel.has(e.path) || (sel.size === 0 && e.path === listing.entries[0]?.path)} bodyRef={bodyRef} onClick={(ev) => (e.dir ? activate(e) : choose(e, ev))} onOpen={() => activate(e)} />
        ))}
      </div>
    );
  }

  return (
    <div className="fsx" ref={paperRef} data-drop={`files:${d.id}`}>
      <div className="fs-bar">
        <Crumbs d={d} root={root} path={listing?.path ?? ""} onDevice={roots && roots.length > 1 ? () => (++run.current, setListing(null), setSel(new Set())) : undefined} onOpen={(p) => root && void open(root.id, p)} />
        {listing && root ? (
          <span className="fs-tools">
            <Btn
              size="sm"
              kind="quiet"
              icon="sort"
              aria-haspopup="menu"
              aria-label={`Order: ${ORDER_LABELS[order]}`}
              onClick={(ev) =>
                menu.open(
                  ev.currentTarget,
                  (["newest", "name", "largest"] as const).map((o) => ({ label: ORDER_LABELS[o], hint: o === order ? "Now" : undefined, run: () => reorder(o) })),
                )
              }
            >
              {ORDER_LABELS[order]}
            </Btn>
            <span className="seg3 viewseg" role="radiogroup" aria-label="Show as">
              {(["grid", "list"] as const).map((v) => (
                <button key={v} type="button" role="radio" aria-checked={view === v} aria-label={v === "grid" ? "Grid" : "List"} title={v === "grid" ? "Grid" : "List"} tabIndex={view === v ? 0 : -1} onClick={() => setView(v)}>
                  <Icon name={v === "grid" ? "grid" : "rows"} size={16} />
                </button>
              ))}
            </span>
            <Btn size="sm" icon="upload" disabled={!writable} why="This folder can’t take files from here" onClick={() => void addFiles()}>
              Add files
            </Btn>
          </span>
        ) : null}
      </div>
      <div className="fs-body" ref={bodyRef} tabIndex={-1} onScroll={onScroll} onKeyDown={onKey}>
        {body}
      </div>
      {dropping && listing ? (
        <div className={`fs-drop${writable ? "" : " no"}`} aria-hidden="true">
          <span className="fd-ic">
            <Icon name={writable ? "down" : "lock"} size={26} />
          </span>
          <b>{writable ? `Drop to put it in ${where}` : "This folder can’t take files"}</b>
          <span>{writable ? `On ${d.name}. Copies go into this folder.` : `Drop on ${d.name} itself to send it to its Downloads instead.`}</span>
        </div>
      ) : null}
      <div className="fs-sel" role="region" aria-label="Selection" hidden={!sel.size} ref={selBar}>
        <span className="tnum">
          <b>{sel.size} selected</b> · {fileSize(bytes)}
        </span>
        <Btn size="sm" kind="quiet" icon="eye" disabled={!one || tooBig} why={tooBig ? "Too big to look at here. Copy it instead." : "Quick look shows one file"} onClick={() => one && setLook(one.path)}>
          Quick look
        </Btn>
        <Btn size="sm" kind="primary" icon="down" data-fscopy onClick={() => void copy([...sel])}>
          Copy to this PC
        </Btn>
        <button className="ibtn" type="button" aria-label="Clear the selection" title="Clear the selection" onClick={() => setSel(new Set())}>
          <Icon name="x" size={18} />
        </button>
      </div>
      {lookIndex >= 0 && listing ? (
        <QuickLook
          d={d}
          root={listing.root}
          entries={lookList}
          index={lookIndex}
          onStep={(i) => setLook(lookList[i]?.path ?? null)}
          onClose={() => setLook(null)}
          onCopy={(e) => {
            setLook(null);
            void copy([e.path]);
          }}
        />
      ) : null}
      {menu.node}
    </div>
  );
}

/** The device's glyph, with a moon when it is asleep. */
function DeviceGlyph({ d, asleep }: { d: DeskDevice; asleep?: boolean }) {
  return (
    <span className="fs-glyph" aria-hidden="true">
      <Glyph kind={d.kind} size={28} />
      {asleep ? (
        <i>
          <Icon name="moon" size={14} />
        </i>
      ) : null}
    </span>
  );
}

function Crumbs({ d, root, path, onDevice, onOpen }: { d: DeskDevice; root: StorageRoot | null; path: string; onDevice?: () => void; onOpen: (path: string) => void }) {
  const parts = crumbsOf(path);
  const sep = (
    <span className="sep" aria-hidden="true">
      <Icon name="chevron" size={14} />
    </span>
  );
  return (
    <nav className="crumbs" aria-label={`Where you are on ${d.name}`}>
      <button className="crumb crumb--dev" type="button" aria-label={`${d.name}: all its storage`} onClick={onDevice} aria-current={!root ? "page" : undefined}>
        <Glyph kind={d.kind} size={16} />
        <span className="cdn">{d.name}</span>
      </button>
      {root ? (
        <>
          {sep}
          <button className="crumb" type="button" aria-current={parts.length ? undefined : "page"} title={root.name} onClick={() => onOpen("")}>
            {root.name}
          </button>
        </>
      ) : null}
      {parts.map((c, i) => (
        <span key={c.path} style={{ display: "contents" }}>
          {sep}
          <button className="crumb" type="button" aria-current={i === parts.length - 1 ? "page" : undefined} title={c.name} onClick={() => onOpen(c.path)}>
            {c.name}
          </button>
        </span>
      ))}
    </nav>
  );
}

function Roots({ d, roots, limited, onOpen }: { d: DeskDevice; roots: StorageRoot[]; limited: boolean; onOpen: (r: StorageRoot) => void }) {
  return (
    <>
      {limited ? (
        <div className="fs-limit" role="note">
          <Icon name="lock" size={18} />
          <span>
            <b>{d.name} shows only photos, videos and music.</b> To browse every folder, allow it on the {kindNoun(d.kind)}: Settings › Apps › Special app access › All files access › AxiHub.
          </span>
        </div>
      ) : null}
      <div className="roots">
        {roots.map((r) => {
          const used = usedFraction(r);
          const free = freeOf(r);
          return (
            <button key={r.id} className="rootcard" type="button" onClick={() => onOpen(r)}>
              <span className="rc-ic">
                <Icon name={r.kind === "internal" ? "phone" : r.kind === "removable" ? "sim" : "folder"} size={22} />
              </span>
              <span className="rc-t">
                <b>{r.name}</b>
                <span>{r.writable ? "You can add files" : "Read only"}</span>
                {used !== null && free ? (
                  <>
                    <span className="rc-bar" aria-hidden="true">
                      <i style={{ transform: `scaleX(${used.toFixed(3)})` }} />
                    </span>
                    <span className="tnum rc-free">{free}</span>
                  </>
                ) : null}
              </span>
            </button>
          );
        })}
      </div>
    </>
  );
}

// ---------------------------------------------------------------- tiles, rows and their pictures

/** The picture of an entry, asked for only while it is on screen (six at a time across the paper). */
function useThumb(el: React.RefObject<HTMLElement | null>, bodyRef: React.RefObject<HTMLDivElement | null>, d: DeskDevice, root: string, e: StorageEntry, px: number): string | null {
  const { api } = useHubContext();
  const key = `${d.id}|${root}|${e.path}|${e.size}|${e.modified}|${px}`;
  const [url, setUrl] = useState<string | null>(() => thumbs.peek(key) ?? null);
  useEffect(() => {
    const node = el.current;
    if (!node || !e.thumbnail || thumbs.peek(key) !== undefined) return;
    let cancel: (() => void) | null = null;
    const io = new IntersectionObserver(
      ([entry]) => {
        if (entry?.isIntersecting) {
          if (!cancel) cancel = thumbs.want(key, () => api.storage_thumbnail_url(d.id, root, e.path, px), (u) => setUrl(u));
        } else if (cancel) {
          cancel();
          cancel = null;
        }
      },
      { root: bodyRef.current, rootMargin: "120px 0px" },
    );
    io.observe(node);
    return () => {
      io.disconnect();
      cancel?.();
    };
  }, [api, bodyRef, d.id, e.path, e.thumbnail, el, key, px, root]);
  return url;
}

/** A file's type when it has no picture. */
function TypeIcon({ e, size }: { e: StorageEntry; size: number }) {
  if (e.dir) return <Icon name="folder" size={size} />;
  const k = fileKind(e.name);
  if ((e.mime ?? "").startsWith("audio/")) return <Icon name="note" size={size} />;
  if (k === "image" || k === "video") return <Icon name="image" size={size} />;
  return <span className={`ficon ${k === "pdf" || k === "doc" || k === "sheet" || k === "zip" ? k : "file"}`} />;
}

interface ItemProps {
  e: StorageEntry;
  d: DeskDevice;
  root: string;
  selected: boolean;
  focusable: boolean;
  bodyRef: React.RefObject<HTMLDivElement | null>;
  onClick: (ev: MouseEvent, check: boolean) => void;
  onOpen: () => void;
}

function label(e: StorageEntry): string {
  return `${e.name}, ${e.dir ? "folder" : fileSize(e.size)}, ${dayHeading(e.modified)}`;
}

function Tile({ e, d, root, selected, focusable, bodyRef, onClick, onOpen }: ItemProps) {
  const ref = useRef<HTMLDivElement>(null);
  const url = useThumb(ref, bodyRef, d, root, e, 320);
  return (
    <div
      ref={ref}
      className={`tl${selected ? " is-sel" : ""}${e.dir ? " tl--dir" : ""}`}
      role="option"
      aria-selected={selected}
      data-entry={e.path}
      tabIndex={focusable ? 0 : -1}
      aria-label={label(e)}
      onClick={(ev) => onClick(ev, !!(ev.target as HTMLElement).closest(".tl-chk"))}
      onDoubleClick={onOpen}
    >
      {url ? (
        <span className="tl-pic has-img" style={{ backgroundImage: `url("${url}")` }} aria-hidden="true">
          {e.duration_ms ? (
            <span className="tl-len tnum">
              <Icon name="play" size={11} />
              {lengthText(e.duration_ms)}
            </span>
          ) : null}
        </span>
      ) : (
        <span className={`tl-pic ${e.dir ? "tl-pic--dir" : e.thumbnail ? "" : "tl-pic--doc"}`} aria-hidden="true">
          {e.thumbnail && !e.dir ? null : <TypeIcon e={e} size={34} />}
          {e.duration_ms && !e.dir ? (
            <span className="tl-len tnum">
              <Icon name="play" size={11} />
              {lengthText(e.duration_ms)}
            </span>
          ) : null}
        </span>
      )}
      {e.dir ? null : (
        <span className="tl-chk" aria-hidden="true">
          <Icon name="check" size={14} stroke={2.4} />
        </span>
      )}
      <span className="tl-nm" title={e.name}>
        {e.name}
      </span>
      <span className="tl-mt tnum">{tileMeta(e)}</span>
    </div>
  );
}

function Row({ e, d, root, selected, focusable, bodyRef, onClick, onOpen }: ItemProps) {
  const ref = useRef<HTMLDivElement>(null);
  const url = useThumb(ref, bodyRef, d, root, e, 96);
  return (
    <div ref={ref} className={`fl${selected ? " is-sel" : ""}`} role="option" aria-selected={selected} data-entry={e.path} tabIndex={focusable ? 0 : -1} aria-label={label(e)} onClick={(ev) => onClick(ev, false)} onDoubleClick={onOpen}>
      <span className="fl-ic">{url ? <span className="fl-th" style={{ backgroundImage: `url("${url}")` }} /> : <TypeIcon e={e} size={20} />}</span>
      <span className="fl-nm" title={e.name}>
        {e.name}
      </span>
      <span className="fl-mt tnum">{changedText(e.modified)}</span>
      <span className="fl-mt tnum">{e.dir ? "" : fileSize(e.size)}</span>
    </div>
  );
}

// ---------------------------------------------------------------- the copy's flight

/** The chosen pictures lift 14 px, then fly into Transfers, shrinking to 20 px and fading (gentle, 45 ms apart). */
function flyToTransfers(paths: string[], body: HTMLElement | null) {
  const target = document.querySelector<HTMLElement>('.topbar [data-act="transfers"]');
  if (!target || !body || reducedMotion()) return;
  const tr = target.getBoundingClientRect();
  const pics = paths
    .map((p) => body.querySelector<HTMLElement>(`[data-entry="${CSS.escape(p)}"] .tl-pic, [data-entry="${CSS.escape(p)}"] .fl-ic`))
    .filter((x): x is HTMLElement => !!x)
    .slice(0, 6);
  pics.forEach((p, i) => {
    const r = p.getBoundingClientRect();
    const c = p.cloneNode(true) as HTMLElement;
    c.classList.add("flyer");
    c.style.width = `${r.width}px`;
    c.style.height = `${r.height}px`;
    c.style.transformOrigin = "0 0";
    document.body.appendChild(c);
    const s = springEl(c, { x: r.left, y: r.top, scale: 1, opacity: 1, rotate: 0 }, { preset: "smooth" });
    s.jump({ x: r.left, y: r.top, scale: 1, opacity: 1, rotate: 0 });
    void s.to({ y: r.top - 14 });
    window.setTimeout(() => {
      void s
        .to({ x: tr.left + tr.width / 2 - 10, y: tr.top + tr.height / 2 - 10, scale: 20 / r.width, opacity: 0.2, rotate: i % 2 ? 6 : -6 }, { preset: "gentle" })
        .then(() => c.remove());
    }, 120 + i * 45);
  });
}

/** The Transfers count pill arrives with the bouncy spring. */
function bounceCount() {
  if (reducedMotion()) return;
  window.setTimeout(() => {
    const badge = document.querySelector<HTMLElement>('.topbar [data-act="transfers"] .count');
    if (!badge) return;
    const s = springEl(badge, { scale: 0.4 }, { preset: "bouncy" });
    s.jump({ scale: 0.4 });
    void s.to({ scale: 1 });
  }, 420);
}

// ---------------------------------------------------------------- quick look

function QuickLook({ d, root, entries, index, onStep, onClose, onCopy }: { d: DeskDevice; root: string; entries: StorageEntry[]; index: number; onStep: (i: number) => void; onClose: () => void; onCopy: (e: StorageEntry) => void }) {
  const { api } = useHubContext();
  const e = entries[index]!;
  const [got, setGot] = useState<{ path: string; url: string } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const card = useRef<HTMLDivElement>(null);
  const scrim = useRef<HTMLDivElement>(null);
  const back = useRef<Element | null>(null);
  const closing = useRef(false);
  const kind = previewKind(e);
  // The tile's picture, while the file itself comes (and as a video's poster).
  const poster = thumbs.peek(`${d.id}|${root}|${e.path}|${e.size}|${e.modified}|320`) ?? undefined;

  useEffect(() => {
    let off = false;
    queueMicrotask(() => {
      if (off) return;
      setGot(null);
      setErr(null);
    });
    if (kind === "none") return;
    api
      .storage_open(d.id, root, e.path)
      .then((r) => !off && setGot({ path: e.path, url: r.url }))
      .catch((x: unknown) => !off && setErr(errorMessage(x)));
    return () => {
      off = true;
    };
  }, [api, d.id, root, e.path, kind]);

  const close = useCallback(() => {
    if (closing.current) return;
    closing.current = true;
    scrim.current?.classList.remove("on");
    const c = card.current;
    const done = () => {
      onClose();
      const b = back.current as HTMLElement | null;
      if (b && document.contains(b)) b.focus({ preventScroll: true });
    };
    if (!c || reducedMotion()) return done();
    void springEl(c, {}, { preset: "snappy" }).to({ opacity: 0, scale: 0.98 }, { preset: "snappy" }).then(done);
  }, [onClose]);

  useLayoutEffect(() => {
    back.current = document.activeElement;
    requestAnimationFrame(() => scrim.current?.classList.add("on"));
    const c = card.current;
    if (c && !reducedMotion()) {
      const s = springEl(c, { scale: 0.96, opacity: 0, y: 8 }, { preset: "smooth" });
      s.jump({ scale: 0.96, opacity: 0, y: 8 });
      void s.to({ scale: 1, opacity: 1, y: 0 });
    }
    c?.querySelector<HTMLElement>("[data-qclose]")?.focus();
  }, []);

  useEffect(() => {
    const key = (ev: globalThis.KeyboardEvent) => {
      if (ev.key === "Escape" || (ev.key === " " && !(ev.target as HTMLElement).closest("button, video"))) {
        ev.preventDefault();
        ev.stopPropagation();
        close();
      } else if (ev.key === "ArrowRight" || ev.key === "ArrowLeft") {
        ev.preventDefault();
        const n = index + (ev.key === "ArrowRight" ? 1 : -1);
        if (n >= 0 && n < entries.length) onStep(n);
      } else if (ev.key === "Tab") {
        // Focus stays inside the dialog.
        const f = [...(card.current?.querySelectorAll<HTMLElement>("button, video[controls]") ?? [])];
        if (!f.length) return;
        const i = f.indexOf(document.activeElement as HTMLElement);
        if (ev.shiftKey && i <= 0) {
          ev.preventDefault();
          f[f.length - 1]!.focus();
        } else if (!ev.shiftKey && i === f.length - 1) {
          ev.preventDefault();
          f[0]!.focus();
        }
      }
    };
    document.addEventListener("keydown", key, true);
    return () => document.removeEventListener("keydown", key, true);
  }, [close, index, entries.length, onStep]);

  const when = (() => {
    const day = dayHeading(e.modified);
    return day === "Today" || day === "Yesterday" ? `${day} ${formatClock(e.modified)}` : day;
  })();
  const ready = got && got.path === e.path;
  let inner: ReactNode;
  if (kind === "none") {
    inner = (
      <div className="ql-none">
        <Icon name="doc" size={32} />
        <b>No preview for this kind of file</b>
        <span>Copy it to this PC to open it.</span>
      </div>
    );
  } else if (err) {
    inner = (
      <div className="ql-none">
        <Icon name="warn" size={32} />
        <b>Couldn’t get it from {d.name}</b>
        <span>{err}</span>
      </div>
    );
  } else if (!ready) {
    inner = (
      <div className="ql-wait" role="status">
        <span className="spin" aria-hidden="true" />
        <b>Getting it from {d.name}</b>
        <span className="tnum">{fileSize(e.size)}</span>
        <span className="tbar tbar--indet" aria-hidden="true">
          <i />
        </span>
      </div>
    );
  } else if (kind === "image" && got.url) {
    inner = <div className="ql-img" style={{ backgroundImage: `url("${got.url}")` }} role="img" aria-label={e.name} />;
  } else if (kind === "video" && got.url) {
    inner = <video className="ql-video" src={got.url} poster={poster} controls aria-label={e.name} />;
  } else if (kind === "pdf" && got.url) {
    inner = <iframe className="ql-frame" src={got.url} title={e.name} />;
  } else {
    inner = (
      <div className="ql-img ql-poster" role="img" aria-label={e.name} style={poster ? { backgroundImage: `url("${poster}")` } : undefined}>
        <span className="ql-play">
          <Icon name="play" size={28} />
        </span>
      </div>
    );
  }

  return createPortal(
    <div className="scrim qlook-scrim" role="presentation" ref={scrim} onClick={(ev) => ev.target === scrim.current && close()}>
      <div className="qlook" role="dialog" aria-modal="true" aria-labelledby="ql-t" ref={card}>
        <header className="ql-h">
          <div className="ql-n">
            <h2 id="ql-t">{e.name}</h2>
            <span className="tnum">
              {fileSize(e.size)} · {when} · on {d.name}
            </span>
          </div>
          <Btn size="sm" kind="primary" icon="down" onClick={() => onCopy(e)}>
            Copy to this PC
          </Btn>
          <button className="ibtn" type="button" data-qclose aria-label="Close (Esc)" title="Close (Esc)" onClick={close}>
            <Icon name="x" size={20} />
          </button>
        </header>
        <div className="ql-body">{inner}</div>
      </div>
    </div>,
    document.body,
  );
}

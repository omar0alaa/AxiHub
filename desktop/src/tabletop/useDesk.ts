/**
 * The desk's data: every device as a DeskDevice, its face data, whether its screen can be shown, and what
 * is moving to or from it. Built from the hub store, the screen store and the live store.
 */
import { useMemo } from "react";
import type { CallInfo, DeviceId, NotificationItem, PairedDevice, Transfer } from "../api/contract";
import type { AdbDevice, ScreenSnapshot } from "../api/screen";
import { orderPaired } from "../lib/devices";
import { screenPanel, isAndroidDevice } from "../lib/screen";
import { availability, deviceFeatures, dropVerdict, isReady, type DropVerdict } from "../lib/features";
import { withoutPaperApps } from "../lib/notifications";
import { transferFraction, transferName } from "../lib/transfers";
import { useHub, useScreen } from "../state/hub";
import { formatDuration } from "../lib/format";
import { clipView, deskDeviceOf, deskSelfOf, initialsOf, SELF_ID, type DeskDevice, type FaceData, type FaceMedia, type FaceText } from "./deskDevice";
import type { FaceCtx } from "./Face";
import { modelIdFor, MODELS } from "./models";

/** Whether a device's screen can be shown, and if not, the one step that is missing. */
export type ScreenAvail =
  | { kind: "computer" }
  | { kind: "loading" }
  | { kind: "ready"; connection: "usb" | "wireless" | null }
  | { kind: "tools" }
  | { kind: "adb" }
  | { kind: "starting" }
  | { kind: "connect"; route: "wireless" | "cable" | "either" }
  | { kind: "allow"; connection: "usb" | "wireless" }
  | { kind: "problem"; summary: string; action: string }
  | { kind: "unsupported"; message: string };

export function screenAvailOf(d: DeskDevice, snapshot: ScreenSnapshot | null): ScreenAvail {
  if (d.id.startsWith("adb:")) return { kind: "ready", connection: null };
  if (d.self || !d.paired || !isAndroidDevice(d.paired)) return { kind: "computer" };
  const p = screenPanel(snapshot, d.id);
  switch (p.kind) {
    case "loading":
      return { kind: "loading" };
    case "unsupported":
      return { kind: "unsupported", message: p.message };
    case "tools":
      return { kind: "tools" };
    case "starting":
      return { kind: "starting" };
    case "adb_problem":
      return { kind: "adb" };
    case "connect":
      return { kind: "connect", route: p.route };
    case "unauthorized":
      return { kind: "allow", connection: p.connection };
    case "problem":
      return { kind: "problem", summary: p.summary, action: p.action };
    case "ready":
      return { kind: "ready", connection: p.connection };
    case "session":
      return { kind: "ready", connection: p.connection };
  }
}

export interface Moving {
  transfer: Transfer;
  name: string;
  progress: number;
}

export interface DeskData {
  self: DeskDevice | null;
  /** Paired devices in pairing order. */
  devices: DeskDevice[];
  byId: Record<string, DeskDevice>;
  face: (id: string) => FaceData;
  avail: (id: string) => ScreenAvail;
  /** A transfer running with the device. */
  moving: (id: string) => Moving | null;
  /** Whether files can be sent to it now, and why not. */
  drop: (id: string) => DropVerdict;
  unread: (id: string) => readonly NotificationItem[];
  /** Unread texts of a phone, newest first (spec/phase3.md 8.2). */
  texts: (id: string) => readonly FaceText[];
  /** A device rung from here, or a phone with a call ringing (the object rocks). */
  ringing: Record<DeviceId, number>;
  /** A call on a phone, as its face shows it (incoming, or in progress with its duration), or null. */
  callFace: (id: string, now: number) => FaceCtx | null;
}

const EMPTY: readonly NotificationItem[] = [];
const NO_TEXTS: readonly FaceText[] = [];

function whoCalls(c: CallInfo): string {
  return c.contact_name?.trim() || c.number || "No caller ID";
}

/** A device that is only an adb serial (debug builds' screen-test addressing): drawn from its label. */
export function adbDeskDevice(id: string, adb: AdbDevice | undefined, kind: "phone" | "tablet"): DeskDevice {
  const label = adb?.label ?? id.slice(4);
  const model = modelIdFor(label);
  return {
    id,
    self: false,
    name: label,
    kind: model ? MODELS[model]!.kind : kind,
    model,
    modelName: model ? MODELS[model]!.name : label,
    system: adb?.android_version ? `Android ${adb.android_version}` : "Android",
    state: "online",
    battery: null,
    network: null,
    path: null,
    rtt: null,
    lastSeen: null,
    paired: null,
  };
}

export function useDesk(): DeskData {
  const selfInfo = useHub((s) => s.self);
  const paired = useHub((s) => s.paired);
  const active = useHub((s) => s.activeNotifications);
  const phoneApps = useHub((s) => s.phoneApps);
  const lastClip = useHub((s) => s.lastClipboard);
  const transfers = useHub((s) => s.transfers);
  const rung = useHub((s) => s.ringing);
  const threads = useHub((s) => s.smsThreads);
  const calls = useHub((s) => s.calls);
  const mediaStates = useHub((s) => s.media);
  const snapshot = useScreen((s) => s.snapshot);

  return useMemo(() => {
    const ordered = orderPaired(paired);
    const devices = ordered.map((p) => deskDeviceOf(p, snapshot?.devices[p.id]));
    const self = selfInfo ? deskSelfOf(selfInfo) : null;
    const byId: Record<string, DeskDevice> = {};
    for (const d of devices) byId[d.id] = d;
    if (self) byId[SELF_ID] = self;
    const clip = clipView(lastClip);
    const clipOrigin = lastClip?.origin ?? null;
    // What Messages and Calls show is not counted again as the messaging app's or dialler's notifications.
    const pairedById = new Map(paired.map((p) => [p.id, p]));
    const unread = (id: string) => {
      if (id === SELF_ID) return EMPTY;
      const list = (active[id] ?? EMPTY).filter((n) => n.state === "active");
      const p = pairedById.get(id);
      if (!p) return list;
      const covers = { messages: isReady(availability(selfInfo, p, "sms")), calls: isReady(availability(selfInfo, p, "calls")) };
      return withoutPaperApps(list, phoneApps[id], covers);
    };
    const texts = (id: string): readonly FaceText[] => {
      const list = threads[id];
      if (!list) return NO_TEXTS;
      return list
        .filter((t) => t.unread > 0)
        .map((t) => {
          const who = t.contact_name?.trim() || t.last.address;
          const lastIn = t.last.direction === "incoming" ? t.last.body : "";
          return { thread: t.thread, who, initials: initialsOf(t.contact_name), text: lastIn || t.last.body, time: t.last.time };
        });
    };
    const mediaOf = (id: string): FaceMedia | null => {
      const s = mediaStates[id === SELF_ID ? (selfInfo?.id ?? "") : id]?.sessions[0];
      return s && (s.title || s.artist) ? { title: s.title || s.app_name, artist: s.artist, playing: s.state === "playing" } : null;
    };
    const face = (id: string): FaceData => {
      const mine = id === SELF_ID ? clipOrigin === selfInfo?.id : clipOrigin === id;
      return { unread: unread(id), texts: texts(id), media: mediaOf(id), clip: mine ? clip : null };
    };
    const ringing: Record<DeviceId, number> = { ...rung };
    for (const [id, list] of Object.entries(calls)) {
      const r = list.find((c) => c.state === "ringing");
      if (r && !ringing[id]) ringing[id] = r.started_at;
    }
    const callFace = (id: string, now: number): FaceCtx | null => {
      const list = calls[id];
      if (!list?.length) return null;
      const ring = list.find((c) => c.state === "ringing");
      if (ring) return { mode: "call", who: whoCalls(ring) };
      const c = list.find((x) => x.state === "active" || x.state === "dialing" || x.state === "held") ?? list[0]!;
      return { mode: "incall", who: whoCalls(c), dur: c.connected_at ? formatDuration(Math.max(0, now - c.connected_at)) : "" };
    };
    const running = Object.values(transfers).filter((t) => t.state === "transferring" || t.state === "offered");
    const moving = (id: string): Moving | null => {
      const t = running.filter((x) => x.peer === id && x.state === "transferring").sort((a, b) => b.started_at - a.started_at)[0];
      return t ? { transfer: t, name: transferName(t), progress: transferFraction(t) } : null;
    };
    const avail = (id: string) => {
      // A device addressed by its Android connection only (the developer panel's screen test).
      if (id.startsWith("adb:")) return { kind: "ready", connection: null } as ScreenAvail;
      const d = byId[id];
      return d ? screenAvailOf(d, snapshot) : ({ kind: "computer" } as ScreenAvail);
    };
    const drop = (id: string): DropVerdict => {
      const p: PairedDevice | undefined = byId[id]?.paired ?? undefined;
      if (!p) return { ok: false, message: "This is this PC." };
      const v = dropVerdict(p, deviceFeatures(selfInfo, p));
      if (!v.ok && p.state !== "online" && availability(selfInfo, p, "files").state === "ready") return { ok: false, message: `${p.name} is asleep. Sending needs it awake.` };
      return v;
    };
    return { self, devices, byId, face, avail, moving, drop, unread, texts, ringing, callFace };
  }, [selfInfo, paired, active, phoneApps, lastClip, transfers, rung, threads, calls, mediaStates, snapshot]);
}

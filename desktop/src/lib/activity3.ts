/**
 * The activity record from the core (contract 10 "Activity", spec/phase3.md 7.4) in plain words: each entry's
 * kind and small facts (`detail`) become one sentence and a quieter second line. Never message text: the core
 * never sends it. Plain functions, tested without a UI.
 */
import type { ActivityEntry, DeviceType, SimInfo } from "../api/contract";
import { formatBytes } from "./transfers";

/** The filter chips, in the order they show. */
export type ActGroup = "conn" | "msg" | "call" | "files" | "clip" | "screen" | "pair" | "problem";

export const ACT_GROUPS: [ActGroup | "all", string][] = [
  ["all", "All"],
  ["conn", "Connections"],
  ["msg", "Messages"],
  ["call", "Calls"],
  ["files", "Files"],
  ["clip", "Clipboard"],
  ["screen", "Screen"],
  ["pair", "Pairing"],
  ["problem", "Problems"],
];

export interface ActPart {
  t: string;
  /** Bold: a person, a file, a device in a pairing line. */
  b?: boolean;
}

export interface ActSentence {
  group: ActGroup;
  parts: ActPart[];
  sub: string | null;
}

/** What the sentences need to know about devices: names and kinds by id, and each phone's SIMs. */
export interface ActNames {
  name: (id: string | null) => string;
  sims?: (id: string | null) => SimInfo[];
}

const P = (t: string, b?: boolean): ActPart => (b ? { t, b } : { t });

/** "2 min 31 s", "45 s", "1 h 12 min". */
export function spokenDuration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s} s`;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h) return m ? `${h} h ${m} min` : `${h} h`;
  return r ? `${m} min ${r} s` : `${m} min`;
}

/** "6 minutes", "1 minute" (a screen shown), never below one minute. */
function minutes(seconds: string | undefined): string {
  const m = Math.max(1, Math.round(Number(seconds ?? 0) / 60));
  return `${m} minute${m === 1 ? "" : "s"}`;
}

function simLine(detail: Record<string, string>, sims: SimInfo[]): string | null {
  if (!detail.sim || sims.length < 2) return null;
  const s = sims.find((x) => String(x.slot) === detail.sim);
  return s ? `From the ${s.label} SIM` : null;
}

function bytes(detail: Record<string, string>): string | null {
  const b = Number(detail.bytes ?? detail.size);
  return Number.isFinite(b) && b > 0 ? formatBytes(b) : null;
}

function filesWhat(detail: Record<string, string>): ActPart {
  const count = Number(detail.count ?? 1);
  if (count > 1) return P(`${count} files`, true);
  return P(detail.first_name || "a file", true);
}

/** The sentence for one entry. Unknown kinds (a newer core's, or a shell's own) still read as something. */
export function sentenceOf(e: ActivityEntry, names: ActNames): ActSentence {
  const d = e.detail;
  const dev = names.name(e.device);
  const who = d.name || d.contact_name || d.number || d.address || "No caller ID";
  const sims = names.sims?.(e.device) ?? [];
  switch (e.kind) {
    case "paired":
      return { group: "pair", parts: [P("Paired with "), P(dev, true)], sub: d.method === "token" ? "With a pairing QR code" : d.method === "code" ? "Codes compared" : null };
    case "unpaired":
      return { group: "pair", parts: [P("Unpaired from "), P(dev, true)], sub: null };
    case "connected":
      return { group: "conn", parts: [P(`${dev} connected`)], sub: null };
    case "disconnected":
      return { group: "conn", parts: [P(`${dev} went to sleep`)], sub: d.seconds ? `Connected for ${spokenDuration(Number(d.seconds))}` : null };
    case "clipboard_sent":
      return { group: "clip", parts: [P(`You copied ${d.kind === "image" ? "an image" : "text"} here; it went to ${dev}`)], sub: bytes(d) };
    case "clipboard_received":
      return { group: "clip", parts: [P(`${dev} copied ${d.kind === "image" ? "an image" : "text"}; it’s on this PC’s clipboard too`)], sub: bytes(d) };
    case "files_sent":
      return { group: "files", parts: [P("Sent "), filesWhat(d), P(` to ${dev}`)], sub: bytes(d) };
    case "files_received":
      return { group: "files", parts: [P("Received "), filesWhat(d), P(` from ${dev}`)], sub: bytes(d) };
    case "files_failed":
      return { group: "problem", parts: [filesWhat(d), P(` didn’t make it between this PC and ${dev}`)], sub: bytes(d) };
    case "link_sent":
      return { group: "files", parts: [P(`Sent a link to ${dev}`)], sub: null };
    case "link_received":
      return { group: "files", parts: [P(`${dev} sent a link`)], sub: null };
    case "ring_sent":
      return { group: "conn", parts: [P(`Rang ${dev}`)], sub: null };
    case "ring_received":
      return { group: "conn", parts: [P(`${dev} rang this PC`)], sub: null };
    case "sms_sent":
      return { group: "msg", parts: [P("Texted "), P(who, true), P(` through ${dev}`)], sub: simLine(d, sims) };
    case "sms_failed":
      return { group: "problem", parts: [P("A text to "), P(who, true), P(" wasn’t sent")], sub: `${dev} couldn’t send it` };
    case "call_incoming":
      return { group: "call", parts: [P(who, true), P(` called ${dev}`)], sub: simLine(d, sims) };
    case "call_missed":
      return { group: "call", parts: [P("Missed a call from "), P(who, true)], sub: `It rang on ${dev} and here` };
    case "call_answered":
      return { group: "call", parts: [P("Answered "), P(who, true)], sub: d.seconds ? spokenDuration(Number(d.seconds)) : null };
    case "call_outgoing":
      return { group: "call", parts: [P("Called "), P(who, true), P(` from ${dev}`)], sub: d.seconds ? spokenDuration(Number(d.seconds)) : null };
    case "screen_viewed":
      return { group: "screen", parts: [P(`Showed ${dev}’s screen for ${minutes(d.seconds)}`)], sub: d.route === "full" ? "Full control" : "Basic view, touch only. Allowed on the device" };
    case "screen_shared":
      return { group: "screen", parts: [P(`${dev} saw this PC’s screen for ${minutes(d.seconds)}`)], sub: null };
    default: {
      const words = e.kind.replace(/_/g, " ");
      return { group: "conn", parts: [P(`${words.charAt(0).toUpperCase()}${words.slice(1)}${e.device ? ` · ${dev}` : ""}`)], sub: null };
    }
  }
}

/** The 40 px tile beside a row: a message or a handset for texts and calls, a warning for problems, else the device. */
export function tileOf(group: ActGroup): "msg" | "call" | "warn" | "device" {
  if (group === "msg") return "msg";
  if (group === "call") return "call";
  if (group === "problem") return "warn";
  return "device";
}

/** How many entries each chip would show. */
export function groupCounts(list: readonly ActSentence[]): Record<string, number> {
  const c: Record<string, number> = { all: list.length };
  for (const s of list) c[s.group] = (c[s.group] ?? 0) + 1;
  return c;
}

export type { DeviceType };

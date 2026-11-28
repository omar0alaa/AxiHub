/**
 * Calls (spec/phase3.md 3): the words of a call history row, who a number belongs to, the dial pad's
 * suggestions, and where a phone's call sound stands on this PC (the Talk through this PC card, the call
 * window's Answer and its Hear it on control). Plain functions, tested without a UI.
 */
import type { CallInfo, CallRecord, SmsThread } from "../api/contract";
import type { CallAudioView, LineCall } from "../api/shell";
import type { IconName } from "../ui/icons";
import { formatDuration } from "./format";

/** Only the digits of a number (and a leading +), for comparing numbers written differently. */
export function digitsOf(n: string | null | undefined): string {
  return (n ?? "").replace(/[^\d]/g, "");
}

/** Whether a number can be called back or texted: not hidden, not a short code (72000) or a sender name. */
export function isDialable(n: string | null | undefined): boolean {
  if (!n || /[a-z]/i.test(n)) return false;
  return digitsOf(n).length >= 7;
}

/** "Maya Okafor", the number when there is no name, "No caller ID" for a hidden one. */
export function callerName(name: string | null | undefined, number: string | null | undefined): string {
  return name?.trim() || number?.trim() || "No caller ID";
}

/** A history row's kind line: its glyph, its words ("Incoming · 2:31"), and whether it is a miss. */
export function kindLine(r: Pick<CallRecord, "kind" | "duration_s">): { icon: IconName; text: string; missed: boolean } {
  const dur = r.duration_s > 0 ? ` · ${formatDuration(r.duration_s * 1000)}` : "";
  switch (r.kind) {
    case "missed":
      return { icon: "missed", text: "Missed", missed: true };
    case "declined":
      return { icon: "hangup", text: "Declined", missed: false };
    case "incoming":
      return { icon: "arrin", text: `Incoming${dur}`, missed: false };
    case "outgoing":
      return { icon: "arrout", text: `Outgoing${dur}`, missed: false };
  }
}

export interface Person {
  name: string;
  number: string;
}

/** The people AxiHub knows from a phone's calls and texts (there is no contact list): newest first, once each. */
export function knownPeople(history: readonly CallRecord[] | undefined, threads: readonly SmsThread[] | undefined): Person[] {
  const out: Person[] = [];
  const seen = new Set<string>();
  const add = (name: string | null | undefined, number: string | null | undefined) => {
    if (!name?.trim() || !isDialable(number)) return;
    const k = digitsOf(number);
    if (seen.has(k)) return;
    seen.add(k);
    out.push({ name: name.trim(), number: number!.trim() });
  };
  for (const r of history ?? []) add(r.contact_name, r.number);
  for (const t of threads ?? []) add(t.contact_name, t.last.address);
  return out;
}

/** Up to two people whose number holds the typed digits (2 or more), or whose name holds the typed letters. */
export function dialSuggestions(typed: string, people: readonly Person[]): Person[] {
  const t = typed.trim();
  const d = digitsOf(t);
  const letters = /[a-z]/i.test(t) ? t.toLowerCase() : "";
  if (letters.length >= 2) return people.filter((p) => p.name.toLowerCase().includes(letters)).slice(0, 2);
  if (d.length < 2) return [];
  return people.filter((p) => digitsOf(p.number).includes(d) && digitsOf(p.number) !== d).slice(0, 2);
}

/** Whether the dial field holds something to call: at least three digits, or the keypad's own symbols. */
export function canDial(typed: string): boolean {
  return digitsOf(typed).length >= 3 && !/[a-z]/i.test(typed);
}

/** Keeps what the dial field may hold: digits, + * #, spaces and the separators people type. */
export function cleanDial(typed: string): string {
  return typed.replace(/[^\d+*#\s()-]/g, "").slice(0, 40);
}

/** The call a page shows in its banner or the call window: a ringing one first, else the one in progress. */
export function mainCall(calls: readonly CallInfo[] | undefined): CallInfo | null {
  const list = calls ?? [];
  return list.find((c) => c.state === "ringing") ?? list.find((c) => c.state === "active") ?? list.find((c) => c.state === "dialing") ?? list[0] ?? null;
}

/** A call's duration since it connected ("3:07"), or empty before. */
export function callDuration(c: Pick<CallInfo, "connected_at">, now: number): string {
  return c.connected_at ? formatDuration(Math.max(0, now - c.connected_at)) : "";
}

// ---------------------------------------------------------------- call sound on this PC

export type CallSound =
  /** The phone line carries this phone's calls: answering here brings the sound here. */
  | { state: "ready"; phoneId: string; connected: boolean }
  /** Step 1: the phone is not connected over Bluetooth yet (Windows lists no phone line). */
  | { state: "setup-1" }
  /** Step 2: the phone line is there; AxiHub may use it after Windows asks once. */
  | { state: "setup-2"; phoneId: string | null; reason: string | null }
  /** "Not now": calls ring here; the sound stays on the phone. */
  | { state: "declined" }
  /** This PC cannot carry call sound (no Bluetooth, no helper, not on this system). */
  | { state: "none"; reason: string }
  /** Not known yet. */
  | { state: "loading" };

/** Which phone line is this paired phone: the remembered one, the only one, or the one with its name. */
export function lineFor(view: CallAudioView, deviceId: string, deviceName: string): string | null {
  const remembered = view.lines[deviceId];
  if (remembered && view.phones.some((p) => p.id === remembered)) return remembered;
  if (view.phones.length === 1) return view.phones[0]!.id;
  const want = deviceName.trim().toLowerCase();
  return view.phones.find((p) => p.name.trim().toLowerCase() === want)?.id ?? null;
}

/** Where a phone's call sound stands on this PC (spec 3.5). */
export function callSoundState(view: CallAudioView | null, deviceId: string, deviceName: string): CallSound {
  if (!view) return { state: "loading" };
  const remembered = view.lines[deviceId];
  const phone = remembered ? view.phones.find((p) => p.id === remembered) : undefined;
  if (remembered && (phone || view.running)) return { state: "ready", phoneId: remembered, connected: phone?.state === "connected" };
  if (view.declined.includes(deviceId)) return { state: "declined" };
  if (!view.running && !view.problem) return { state: "loading" };
  if (!view.running || view.environment?.problem) return { state: "none", reason: view.problem ?? view.environment?.problem ?? "This PC can’t carry a call’s sound." };
  if (!view.phones.length) return { state: "setup-1" };
  const id = lineFor(view, deviceId, deviceName);
  const p = id ? view.phones.find((x) => x.id === id) : undefined;
  const reason = p && (p.state === "access_denied" || p.state === "error" || p.state === "no_identity") ? p.last_error || p.detail || null : null;
  return { state: "setup-2", phoneId: id, reason };
}

/** The phone-line call that is a hub call (numbers compared by their digits; the ids differ), or the only live one. */
export function lineCallFor(view: CallAudioView | null, phoneId: string | null, number: string | null): LineCall | null {
  if (!view || !phoneId) return null;
  const live = (view.calls[phoneId] ?? []).filter((c) => c.status !== "ended" && c.status !== "lost");
  const n = digitsOf(number);
  if (n.length >= 4) {
    const hit = live.find((c) => {
      const m = digitsOf(c.number);
      return m.length >= 4 && (m.endsWith(n) || n.endsWith(m));
    });
    if (hit) return hit;
  }
  return live.length === 1 ? live[0]! : null;
}

/** Whether "Hear it on" can be offered: the phone line carries the call and the phone lets this PC take its sound. */
export function canRouteSound(view: CallAudioView | null, sound: CallSound): boolean {
  if (sound.state !== "ready" || !sound.connected || !view) return false;
  if (view.environment && !view.environment.capabilities.route_audio) return false;
  const phone = view.phones.find((p) => p.id === sound.phoneId);
  return phone?.audio_routing !== "denied";
}

/** The SIM a call or text was on, as words: "Personal SIM"; nothing with one SIM. */
export function simWords(sims: readonly { slot: number; label: string }[] | undefined, slot: number | null | undefined): string | null {
  if (!sims || sims.length < 2 || slot === null || slot === undefined) return null;
  const s = sims.find((x) => x.slot === slot);
  return s ? `${s.label} SIM` : null;
}

/** Where a call's sound is: the phone line says so when it carries the call; else this PC once answered here with
 * the line ready, otherwise the phone. */
export function heardOn(sound: CallSound, line: LineCall | null, call: Pick<CallInfo, "state"> | null): "pc" | "phone" {
  if (line && line.audio !== "unknown") return line.audio;
  return sound.state === "ready" && sound.connected && call?.state === "active" ? "pc" : "phone";
}

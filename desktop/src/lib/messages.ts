/**
 * The Messages paper's logic (spec/phase3.md 2), as plain functions tested without a UI: who a conversation
 * is with, the list row's preview, a conversation grouped into days and runs, what a send request's state says
 * under its bubble, one-time codes, and the people New message can suggest (there is no contact list: only the
 * names the phone's messages and calls carry).
 */
import type { CallRecord, SimInfo, SmsMessage, SmsSendRequest, SmsThread } from "../api/contract";
import { dayHeading, formatClock, listTime } from "./format";

/** "MO" for Maya Okafor, "M" for Mum; empty for a number or a short code (a person glyph is drawn). */
export function initials(name: string | null | undefined): string {
  const n = (name ?? "").trim();
  if (!n || /^[+\d\s()-]+$/.test(n)) return "";
  return n
    .split(/\s+/)
    .map((w) => w[0] ?? "")
    .slice(0, 2)
    .join("")
    .toUpperCase();
}

/** Who a conversation is with: the phone's contact name, else the address as the phone stores it. */
export function threadName(t: Pick<SmsThread, "contact_name" | "addresses" | "last">): string {
  return t.contact_name?.trim() || t.addresses[0] || t.last.address;
}

/** A real phone number (callable): a plus or at least seven digits. Short codes and sender names are not. */
export function isPhoneNumber(address: string): boolean {
  const digits = address.replace(/[^\d]/g, "");
  return /^\+/.test(address.trim()) ? digits.length >= 6 : digits.length >= 7 && /^[\d\s()+-]+$/.test(address.trim());
}

export interface RowView {
  name: string;
  initials: string;
  time: string;
  /** "You: " before your own, the text on one line. */
  preview: string;
  unread: number;
}

/** A list row: the newest message, or with a search the newest one that matched. */
export function rowView(t: SmsThread, now: number = Date.now()): RowView {
  const m = t.match ?? t.last;
  const text = oneLine(m.body) || (m.kind === "mms" ? "Picture message" : "");
  return {
    name: threadName(t),
    initials: initials(t.contact_name),
    time: listTime(m.time, now),
    preview: (m.direction === "outgoing" ? "You: " : "") + text,
    unread: t.unread,
  };
}

export function oneLine(s: string): string {
  return s.replace(/\s+/g, " ").trim();
}

/** A message on screen, with what it needs from its neighbours. */
export interface BubbleView {
  m: SmsMessage;
  /** A day heading goes before it ("Today", "Yesterday", a weekday). */
  day: string | null;
  /** The last of a run of the same side and day: its own corner, and its time under it. */
  end: boolean;
  /** Your newest message: "Sent 21:45" under it. */
  lastOut: boolean;
}

/** A conversation, oldest first, in days and runs. `msgs` may come in any order. */
export function conversation(msgs: readonly SmsMessage[], now: number = Date.now()): BubbleView[] {
  const list = [...msgs].sort((a, b) => a.time - b.time || (a.id < b.id ? -1 : 1));
  let lastOutId: string | null = null;
  for (const m of list) if (m.direction === "outgoing") lastOutId = m.id;
  let day: string | null = null;
  return list.map((m, i) => {
    const d = dayHeading(m.time, now);
    const next = list[i + 1];
    const out: BubbleView = {
      m,
      day: d !== day ? d : null,
      end: !next || next.direction !== m.direction || dayHeading(next.time, now) !== d,
      lastOut: m.id === lastOutId,
    };
    day = d;
    return out;
  });
}

/** A request's error in plain words (spec 2.2). */
export function failureWords(error: string | null, phone: string): string {
  const e = (error ?? "").toLowerCase();
  if (/no service|no signal|radio off|airplane/.test(e)) return `No signal on ${phone}`;
  if (/did ?n.?t answer|timed? ?out|time ?out|not take|60 ?s|no answer/.test(e)) return `${phone} didn’t answer`;
  if (/not connected|unreachable|offline/.test(e)) return `${phone} wasn’t connected`;
  return `${phone} couldn’t send it`;
}

export type SendLine =
  | { kind: "queued"; text: string }
  | { kind: "sending"; text: string }
  | { kind: "failed"; text: string }
  | { kind: "sent"; text: string };

/** What goes under a bubble being sent. */
export function sendLine(state: SmsSendRequest["state"] | "failed", error: string | null, phone: string, time: number): SendLine {
  switch (state) {
    case "queued":
      return { kind: "queued", text: `Waiting for ${phone}` };
    case "sending":
      return { kind: "sending", text: `Sending from ${phone}` };
    case "failed":
      return { kind: "failed", text: `Not sent. ${failureWords(error, phone)}.` };
    case "sent":
      return { kind: "sent", text: `Sent ${formatClock(time)}` };
  }
}

/** A one-time code in a text: 4 to 8 digits next to the word "code" (the notification card does the same). */
export function oneTimeCode(body: string): string | null {
  if (!/\b(code|passcode|otp|pin)\b/i.test(body)) return null;
  const m = body.match(/(?<![\d.,])(\d{4,8})(?![\d.,]?\d)/);
  return m ? m[1]! : null;
}

export interface Person {
  name: string | null;
  number: string;
  initials: string;
  /** The conversation with them, when there is one. */
  thread: string | null;
}

const digits = (s: string) => s.replace(/[^\d+]/g, "").replace(/^\+/, "");

/** The people the phone's messages and calls name, newest first, one per number. */
export function peopleFrom(threads: readonly SmsThread[], calls: readonly CallRecord[]): Person[] {
  const seen = new Map<string, Person>();
  for (const t of threads) {
    const number = t.addresses[0] ?? t.last.address;
    const key = digits(number) || number.toLowerCase();
    if (!seen.has(key)) seen.set(key, { name: t.contact_name?.trim() || null, number, initials: initials(t.contact_name), thread: t.thread });
  }
  for (const c of calls) {
    if (!c.number) continue;
    const key = digits(c.number) || c.number;
    const p = seen.get(key);
    if (!p) seen.set(key, { name: c.contact_name?.trim() || null, number: c.number, initials: initials(c.contact_name), thread: null });
    else if (!p.name && c.contact_name) seen.set(key, { ...p, name: c.contact_name, initials: initials(c.contact_name) });
  }
  return [...seen.values()];
}

/** New message's suggestions for what was typed: named people whose name or number contains it. */
export function suggest(people: readonly Person[], typed: string, limit = 5): Person[] {
  const q = typed.trim().toLowerCase();
  const named = people.filter((p) => p.name);
  if (!q) return named.slice(0, limit);
  const qd = digits(q);
  return named.filter((p) => p.name!.toLowerCase().includes(q) || (qd.length >= 2 && digits(p.number).includes(qd))).slice(0, limit);
}

/** Whether what was typed into To is a number to text (a new number row). */
export function looksLikeNumber(typed: string): boolean {
  return /^[+\d][\d\s()-]{5,}$/.test(typed.trim());
}

/** A SIM's label ("Personal"), or null when the phone has one SIM or did not say. */
export function simLabel(sims: readonly SimInfo[], slot: number | null | undefined): string | null {
  if (sims.length < 2 || slot === null || slot === undefined) return null;
  return sims.find((s) => s.slot === slot)?.label ?? null;
}

/** "1 conversation with “dinner”", or the nothing-found sentence. */
export function searchSentence(count: number, q: string): string {
  const t = q.trim();
  return count ? `${count} conversation${count === 1 ? "" : "s"} with “${t}”` : `Nothing with “${t}”. Search looks at names, numbers and the words in messages.`;
}

/**
 * The first import (spec 2.6): the contract carries no progress, so "copying older messages" is inferred: bulk
 * changes (`sms_history_changed`) keep arriving. The note shows while one came in the last `windowMs`, and at
 * least two arrived within the phone's first minute of being connected to this run. It goes when they stop.
 */
export function importing(bulk: readonly number[], now: number, windowMs = 6000): boolean {
  // An import arrives as many batches; one or two bulk changes are a backfill or marking read.
  if (bulk.length < 3) return false;
  const last = bulk[bulk.length - 1]!;
  return now - last < windowMs && last - bulk[0]! < 60_000;
}

/** View logic for synced notifications: grouping by day, merging pages and live changes, filters. */
import type { NotificationAction, NotificationItem, PhoneApps } from "../api/contract";
import { formatDate } from "./format";

const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/** Local calendar day, "2026-11-13". */
export function dayKey(time: number): string {
  const d = new Date(time);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function startOfDay(time: number): number {
  const d = new Date(time);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** "Today", "Yesterday", a weekday within the last week, then a date. */
export function dayLabel(time: number, now: number = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(time)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return WEEKDAYS[new Date(time).getDay()]!;
  return formatDate(time, now);
}

export interface DayGroup {
  key: string;
  label: string;
  items: NotificationItem[];
}

/** Groups items by the day they were posted, days in the order they first appear, each day newest first. */
export function groupByDay(items: readonly NotificationItem[], now: number = Date.now()): DayGroup[] {
  const groups = new Map<string, DayGroup>();
  for (const item of items) {
    const key = dayKey(item.time);
    let group = groups.get(key);
    if (!group) {
      group = { key, label: dayLabel(item.time, now), items: [] };
      groups.set(key, group);
    }
    group.items.push(item);
  }
  // Pages come newest first by seq (the last change); within a day, people read by the time posted.
  for (const g of groups.values()) g.items.sort((a, b) => b.time - a.time);
  return [...groups.values()];
}

/** Newest first, as the core lists them: by `seq`, then by time. */
export function newestFirst(a: NotificationItem, b: NotificationItem): number {
  return b.seq - a.seq || b.time - a.time;
}

/** Adds a page of older items to a list, keeping one item per key (the newer `seq` wins). */
export function mergeItems(list: readonly NotificationItem[], more: readonly NotificationItem[]): NotificationItem[] {
  const byKey = new Map<string, NotificationItem>();
  for (const item of [...list, ...more]) {
    const have = byKey.get(item.key);
    if (!have || item.seq > have.seq) byKey.set(item.key, item);
  }
  return [...byKey.values()].sort(newestFirst);
}

export interface HistoryFilter {
  query: string;
  appId: string | null;
}

export function matchesFilter(item: NotificationItem, filter: HistoryFilter): boolean {
  if (filter.appId && item.app_id !== filter.appId) return false;
  const q = filter.query.trim().toLowerCase();
  if (!q) return true;
  return [item.title, item.text, item.app_name].some((s) => s.toLowerCase().includes(q));
}

/**
 * A live change (`notification_changed`) applied to a loaded list: replaces the item with the
 * same key, or adds it when it matches the filter. `keepDismissed` false (the active list) drops it
 * once dismissed.
 */
export function applyChange(
  list: readonly NotificationItem[],
  item: NotificationItem,
  options: { filter?: HistoryFilter; keepDismissed: boolean },
): NotificationItem[] {
  const rest = list.filter((i) => i.key !== item.key);
  if (item.state === "dismissed" && !options.keepDismissed) return rest;
  if (options.filter && !matchesFilter(item, options.filter)) return rest;
  return [...rest, item].sort(newestFirst);
}

/** The lowest `seq` in a list, for asking for the page before it. */
export function oldestSeq(list: readonly NotificationItem[]): number | null {
  return list.length === 0 ? null : Math.min(...list.map((i) => i.seq));
}

/** An app in the history's filter: what `list_notification_history_apps` returns, without the count. */
export interface AppEntry {
  app_id: string;
  app_name: string;
}

/** The action that takes a typed reply, if the notification offers one. */
export function replyAction(item: NotificationItem): NotificationAction | undefined {
  return item.actions.find((a) => a.input);
}

/** Actions shown as buttons beside Reply and Dismiss: those without input, at most three. */
export function plainActions(item: NotificationItem): NotificationAction[] {
  return item.actions.filter((a) => !a.input).slice(0, 3);
}

/** Two letters for an app without an icon: "WhatsApp" -> "Wh", "Google Calendar" -> "GC". */
export function appMonogram(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0]!.slice(0, 2);
  return (words[0]![0]! + words[1]![0]!).toUpperCase();
}

/**
 * A phone's current notifications without the ones Messages and Calls already show: its messaging app's while
 * Messages covers the phone, its dialler's while Calls does. An app the phone has not named (null) hides nothing.
 * Only the current lists and counts use this; the notification history keeps everything.
 */
export function withoutPaperApps(
  items: readonly NotificationItem[],
  apps: PhoneApps | undefined,
  covers: { messages: boolean; calls: boolean },
): readonly NotificationItem[] {
  const hidden = new Set<string>();
  if (covers.messages && apps?.messaging_app_id) hidden.add(apps.messaging_app_id);
  if (covers.calls && apps?.dialer_app_id) hidden.add(apps.dialer_app_id);
  return hidden.size ? items.filter((n) => !hidden.has(n.app_id)) : items;
}

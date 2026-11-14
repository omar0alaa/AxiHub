import type { LogEntry, LogLevel } from "../api/contract";

export type LogFilter = "all" | "info" | "warn" | "error";

const RANK: Record<LogLevel, number> = { debug: 0, info: 1, warn: 2, error: 3 };

/** "all" shows debug too; the others show that level and anything more serious. */
export function filterLogs(lines: readonly LogEntry[], filter: LogFilter): LogEntry[] {
  if (filter === "all") return [...lines];
  const min = RANK[filter];
  return lines.filter((l) => RANK[l.level] >= min);
}

const keyOf = (l: LogEntry) => `${l.time}|${l.level}|${l.message}`;

/**
 * The core's buffered history plus the lines this UI has received as events. Lines that are in both
 * (the buffer and the event stream overlap) appear once; the rest of the live lines follow in time order.
 * At most `limit` lines are kept, the newest.
 */
export function mergeLogs(history: readonly LogEntry[], live: readonly LogEntry[], limit: number): LogEntry[] {
  const seen = new Map<string, number>();
  for (const l of history) seen.set(keyOf(l), (seen.get(keyOf(l)) ?? 0) + 1);
  const extra: LogEntry[] = [];
  for (const l of live) {
    const k = keyOf(l);
    const n = seen.get(k) ?? 0;
    if (n > 0) seen.set(k, n - 1);
    else extra.push(l);
  }
  const merged = extra.length === 0 ? [...history] : [...history, ...extra].sort((a, b) => a.time - b.time);
  return merged.length > limit ? merged.slice(-limit) : merged;
}

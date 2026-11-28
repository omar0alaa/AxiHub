/**
 * Texts on the desk (spec/phase3.md 8.2): a phone's unread conversations count with its notifications and lie
 * on the desk with them, the newest item on top, a text as a person (a round avatar) where a notification has
 * its app's tile. Plain functions, tested without a UI.
 */
import type { NotificationItem } from "../api/contract";
import type { FaceText } from "../tabletop/deskDevice";

export type DeskItem = { kind: "text"; key: string; time: number; text: FaceText } | { kind: "note"; key: string; time: number; note: NotificationItem };

/** Texts and notifications together, newest first. */
export function deskItems(texts: readonly FaceText[], notes: readonly NotificationItem[]): DeskItem[] {
  const items: DeskItem[] = [...texts.map((t) => ({ kind: "text" as const, key: `t:${t.thread}`, time: t.time, text: t })), ...notes.map((n) => ({ kind: "note" as const, key: n.key, time: n.time, note: n }))];
  return items.sort((a, b) => b.time - a.time);
}

/** The title, the line and the app of an item, as a slip shows them ("Message" for a text). */
export function deskItemWords(i: DeskItem): { title: string; text: string; app: string } {
  if (i.kind === "text") return { title: i.text.who, text: i.text.text, app: "Message" };
  return { title: i.note.title || i.note.app_name, text: i.note.text, app: i.note.app_name };
}

/** "1 new message and 3 new notifications", "2 new messages", "3 new notifications"; empty for none. */
export function newWords(messages: number, notifications: number): string {
  const m = messages ? `${messages} new message${messages > 1 ? "s" : ""}` : "";
  const n = notifications ? `${notifications} new notification${notifications > 1 ? "s" : ""}` : "";
  return m && n ? `${m} and ${n}` : m || n;
}

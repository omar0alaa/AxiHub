/**
 * A device page's papers (spec/phase3.md 1): the Overview, and beside the device the phone's Messages and
 * Calls and any device's Files, each shown only when the device has them. A device with nothing but the
 * Overview has no switcher at all. Plain functions, tested without a UI.
 */
import type { CallRecord, PairedDevice, SelfInfo, SmsThread } from "../api/contract";
import { availability, peerOffers } from "./features";

export type PaperId = "overview" | "messages" | "calls" | "files";

export const PAPER_LABELS: Record<PaperId, string> = { overview: "Overview", messages: "Messages", calls: "Calls", files: "Files" };

/**
 * The papers of a device, Overview first; empty when it has only the Overview. Messages and Calls come with
 * the phone line (an `sms` or `calls` source, also when switched off for it, so the switch can be found);
 * Files with any device whose AxiHub knows storage: one that does not share its folders says so on the paper.
 */
export function papersFor(self: SelfInfo | null, device: PairedDevice | null): PaperId[] {
  if (!device) return [];
  const usable = (id: "sms" | "calls" | "storage") => {
    const a = availability(self, device, id);
    return a.state === "ready" || a.state === "off";
  };
  const list: PaperId[] = [];
  if (usable("sms")) list.push("messages");
  if (usable("calls")) list.push("calls");
  const storage = availability(self, device, "storage");
  if (storage.state === "ready" || storage.state === "off" || (storage.state === "no_peer" && peerOffers(device, "storage", "sink"))) list.push("files");
  return list.length ? ["overview", ...list] : [];
}

/** The paper to show: the one asked for when the device has it, else the Overview. */
export function currentPaper(papers: readonly PaperId[], asked: PaperId | undefined): PaperId {
  return asked && papers.includes(asked) ? asked : "overview";
}

/** Unread texts across a phone's held conversations. */
export function unreadTexts(threads: readonly SmsThread[] | undefined): number {
  return (threads ?? []).reduce((n, t) => n + t.unread, 0);
}

/** Missed calls since the Calls paper was last open. */
export function missedSince(history: readonly CallRecord[] | undefined, seenAt: number | undefined): CallRecord[] {
  return (history ?? []).filter((r) => r.kind === "missed" && r.time > (seenAt ?? 0));
}

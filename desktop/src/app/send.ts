/**
 * Sending files and links, shared by the desk (drop, Send on a placard), the device page and the transfers
 * list. The paths of each file sent in this run are remembered so a failed transfer can be retried.
 */
import { useCallback } from "react";
import { errorMessage } from "../api/contract";
import { useHubContext } from "../state/hub";
import { useToast } from "../ui/Toasts";

const sentPaths = new Map<string, string[]>();

/** The paths a transfer was started with in this run, for Retry. */
export function pathsOf(transferId: string): string[] | null {
  return sentPaths.get(transferId) ?? null;
}

export function useSend() {
  const { api, store, shell } = useHubContext();
  const toast = useToast();

  const send = useCallback(
    async (deviceId: string, name: string, paths: string[]) => {
      if (!paths.length) return null;
      try {
        const t = await api.send_files(deviceId, paths);
        sentPaths.set(t.id, paths);
        store.trackTransfer(t);
        return t;
      } catch (err) {
        toast({ bad: true, icon: "warn", title: `Couldn’t send to ${name}`, text: errorMessage(err), wrap: true });
        return null;
      }
    },
    [api, store, toast],
  );

  /** Opens the system's file picker, then sends what was chosen. */
  const pickAndSend = useCallback(
    async (deviceId: string, name: string) => {
      let paths: string[];
      try {
        paths = await shell.pickFiles(`Send files to ${name}`);
      } catch (err) {
        toast({ bad: true, icon: "warn", title: "The file picker didn’t open", text: errorMessage(err) });
        return;
      }
      if (paths.length) await send(deviceId, name, paths);
    },
    [shell, send, toast],
  );

  /** Sends this computer's clipboard to one device (Ctrl+V on a device). */
  const sendClipboard = useCallback(
    async (deviceId: string, name: string) => {
      try {
        await api.send_clipboard(deviceId);
        await store.refreshLastClipboard().catch(() => {});
        toast({ icon: "copy", title: `Sent your clipboard to ${name}`, timeout: 3500 });
      } catch (err) {
        toast({ bad: true, icon: "warn", title: `Couldn’t send your clipboard to ${name}`, text: errorMessage(err), wrap: true });
      }
    },
    [api, store, toast],
  );

  return { send, pickAndSend, sendClipboard };
}

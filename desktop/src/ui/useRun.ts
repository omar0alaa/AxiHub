import { useCallback, useState } from "react";
import { errorMessage } from "../api/contract";
import { useToast } from "./Toasts";

/** Runs an action with a busy key, and says so in a toast when it fails. Resolves to whether it worked. */
export function useRun() {
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const run = useCallback(
    async (key: string, failTitle: string, fn: () => Promise<unknown>): Promise<boolean> => {
      setBusy(key);
      try {
        await fn();
        return true;
      } catch (err) {
        toast({ bad: true, icon: "warn", title: failTitle, text: errorMessage(err), wrap: true });
        return false;
      } finally {
        setBusy((b) => (b === key ? null : b));
      }
    },
    [toast],
  );
  return { busy, run };
}

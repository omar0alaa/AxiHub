import { useCallback } from "react";
import { errorMessage, type PairedDevice } from "../../api/contract";
import { useHubContext } from "../../state/hub";
import { useToast } from "../../ui/Toasts";

/**
 * Sends files to a device and reports it: used by the head's "Send files", the Files tab, and
 * drops on the page or on a device's tab. `onShow` opens that device's Files tab.
 */
export function useSendFiles(onShow?: (device: PairedDevice) => void) {
  const { api, store, shell } = useHubContext();
  const toast = useToast();

  const send = useCallback(
    async (device: PairedDevice, paths: string[]) => {
      if (paths.length === 0) return;
      try {
        const transfer = await api.send_files(device.id, paths);
        store.trackTransfer(transfer);
        const what = paths.length === 1 ? (paths[0]!.split(/[\\/]/).pop() ?? "1 item") : `${paths.length} items`;
        toast({ title: `Sending ${what} to ${device.name}`, action: onShow ? { label: "Show", run: () => onShow(device) } : undefined });
      } catch (err) {
        toast({ title: `Could not send to ${device.name}`, text: errorMessage(err), tone: "error" });
      }
    },
    [api, store, toast, onShow],
  );

  const choose = useCallback(
    async (device: PairedDevice) => {
      try {
        const paths = await shell.pickFiles(`Send files to ${device.name}`);
        await send(device, paths);
      } catch (err) {
        toast({ title: "Could not open the file picker", text: errorMessage(err), tone: "error" });
      }
    },
    [shell, send, toast],
  );

  return { send, choose };
}

import { Copy, ExternalLink, FilePlus2, FolderOpen } from "lucide-react";
import { useMemo, useState } from "react";
import { errorMessage, isFinishedTransfer, type PairedDevice } from "../../api/contract";
import { unavailableReason, type DeviceFeatures } from "../../lib/features";
import { formatRelative } from "../../lib/format";
import { transfersWith, webUrl } from "../../lib/transfers";
import { useHub, useHubContext } from "../../state/hub";
import { Button, ICON_STROKE } from "../../ui/primitives";
import { Section } from "../../ui/Section";
import { useToast } from "../../ui/Toasts";
import { TransferRow } from "./TransferRow";

/**
 * Sending to a device and what came from it: a drop target (dropping anywhere on the page works
 * too), the transfers with this device, the links of this session, and where received files go.
 */
export function FilesTab({
  device,
  features,
  now,
  dropping,
  onChooseFiles,
  onOpenSettings,
}: {
  device: PairedDevice;
  features: DeviceFeatures;
  now: number;
  /** Files are being dragged over the window. */
  dropping: boolean;
  onChooseFiles: () => void;
  onOpenSettings: () => void;
}) {
  const { shell, store } = useHubContext();
  const toast = useToast();
  const [clearing, setClearing] = useState(false);
  const all = useHub((s) => s.transfers);
  const links = useHub((s) => s.links);
  const fileSettings = useHub((s) => s.fileSettings);
  const transfers = useMemo(() => transfersWith(Object.values(all), device.id), [all, device.id]);
  const deviceLinks = useMemo(() => links.filter((l) => l.device === device.id), [links, device.id]);
  const files = features.files;
  const online = device.state === "online";
  const canSend = files.state === "ready" && online;
  const finished = Object.values(all).some((t) => isFinishedTransfer(t.state));

  // The core forgets finished transfers of every device at once: it keeps one list.
  const clearFinished = async () => {
    setClearing(true);
    try {
      await store.clearFinishedTransfers();
    } catch (err) {
      toast({ title: "Could not clear the list", text: errorMessage(err), tone: "error" });
    } finally {
      setClearing(false);
    }
  };

  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast({ title: "Copied" });
    } catch {
      toast({ title: "Could not copy", text: "The clipboard is not available.", tone: "error" });
    }
  };

  const open = async (text: string) => {
    try {
      await shell.openLink(text);
    } catch (err) {
      toast({ title: "Could not open the link", text: errorMessage(err), tone: "error" });
    }
  };

  const openFolder = async () => {
    if (!fileSettings) return;
    try {
      await shell.openFolder(fileSettings.receive_dir);
    } catch (err) {
      toast({ title: "Could not open the folder", text: errorMessage(err), tone: "error" });
    }
  };

  return (
    <>
      {files.state !== "no_core" ? (
        <Section title={`Send to ${device.name}`}>
          {files.state === "ready" ? (
            <div className="dropzone" data-active={(dropping && canSend) || undefined} data-disabled={!online || undefined}>
              <FilePlus2 className="dropzone__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              <div className="dropzone__text">
                <p className="dropzone__title">{online ? (dropping ? "Drop to send" : "Drop files anywhere on this page") : `${device.name} is offline`}</p>
                <p className="dropzone__hint">
                  {online ? `Or drop them on ${device.name}'s tab from anywhere in AxiHub. Folders keep their structure.` : "Files can be sent once it is back online."}
                </p>
              </div>
              <Button onClick={onChooseFiles} disabled={!online}>
                Choose files…
              </Button>
            </div>
          ) : (
            <p className="note">{unavailableReason(files, device.name, "Sending files")}</p>
          )}
        </Section>
      ) : null}

      {files.state !== "no_core" ? (
        <Section
          title="Transfers"
          aside={
            finished ? (
              <Button size="sm" variant="ghost" busy={clearing} title="Forgets finished transfers with every device. Files already received stay where they are." onClick={clearFinished}>
                Clear finished
              </Button>
            ) : undefined
          }
        >
          {transfers.length === 0 ? (
            <p className="note">Nothing sent to or received from {device.name} yet.</p>
          ) : (
            <ul className="tlist">
              {transfers.map((t) => (
                <TransferRow key={t.id} transfer={t} peerName={device.name} />
              ))}
            </ul>
          )}
        </Section>
      ) : null}

      {features.link.state !== "no_core" ? (
        <Section title="Links">
          {deviceLinks.length === 0 ? (
            <p className="note">Links you send to {device.name}, or it sends here, are listed until AxiHub restarts.</p>
          ) : (
            <ul className="llist">
              {deviceLinks.map((l) => {
                const url = webUrl(l.text);
                return (
                  <li key={l.id} className="lrow">
                    <div className="lrow__body">
                      <p className="lrow__meta num">
                        {l.direction === "in" ? "Received" : "Sent"} · {formatRelative(l.time, now)}
                      </p>
                      <p className="lrow__text selectable">{l.text}</p>
                    </div>
                    <div className="lrow__actions">
                      {url ? (
                        <Button size="sm" variant="ghost" icon={<ExternalLink strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => open(l.text)}>
                          Open
                        </Button>
                      ) : null}
                      <Button size="sm" variant="ghost" iconOnly icon={<Copy strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => copy(l.text)}>
                        Copy
                      </Button>
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </Section>
      ) : null}

      {fileSettings ? (
        <Section title="Received files">
          <div className="export-result">
            <span className="export-result__label">Saved to</span>
            <span className="id-row">
              <code className="mono selectable export-result__path">{fileSettings.receive_dir}</code>
              <Button size="sm" variant="ghost" iconOnly icon={<FolderOpen strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={openFolder}>
                Open folder
              </Button>
            </span>
          </div>
          <p className="footnote">
            {fileSettings.auto_accept ? "Files from your paired devices are accepted without asking." : "You are asked before each transfer is accepted."} Change this in{" "}
            <button type="button" className="link-button" onClick={onOpenSettings}>
              Settings
            </button>
            .
          </p>
        </Section>
      ) : null}
    </>
  );
}

import { X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { errorMessage, isTerminalStage } from "../../api/contract";
import { pendingIncoming } from "../../lib/devices";
import { deviceTypeLabel, sentence } from "../../lib/format";
import { useNow } from "../../lib/useNow";
import { useApi, useHub } from "../../state/hub";
import { sessionList } from "../../state/store";
import { Dialog } from "../../ui/Dialog";
import { Button, DeviceIcon, ICON_STROKE } from "../../ui/primitives";
import { useToast } from "../../ui/Toasts";
import { PairingCode, SessionCountdown } from "./PairingCode";

/**
 * An incoming pairing request, shown over whatever the user is doing. It stays
 * until the request ends, then reports the outcome as a toast.
 *
 * Two kinds reach it. A confirmation-code request shows the code to compare. A request
 * that used this device's pairing code (QR or text) arrives with no code at all: the
 * other device already proved itself with the token, so the question is simply whether
 * to pair with it, naming the device.
 */
export function IncomingPairingPrompt({ onOpenDevice }: { onOpenDevice: (id: string) => void }) {
  const api = useApi();
  const toast = useToast();
  const sessions = useHub((s) => s.sessions);
  const now = useNow(1000);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [answering, setAnswering] = useState<"accept" | "decline" | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reported = useRef(new Set<string>());

  const pending = pendingIncoming(sessionList(sessions).map((e) => e.session));
  const shownId = activeId ?? pending?.session_id ?? null;
  const entry = shownId ? sessions[shownId] : undefined;
  const session = entry?.session;

  // Hold on to the request being shown, so it stays up after it leaves "awaiting_confirmation".
  if (!activeId && pending) setActiveId(pending.session_id);

  // When the request ends, close the prompt and say how it ended.
  useEffect(() => {
    if (!session || !isTerminalStage(session.stage) || reported.current.has(session.session_id)) return;
    reported.current.add(session.session_id);
    const name = session.peer.name;
    if (session.stage === "paired") {
      const id = session.peer.id;
      toast({ title: `Paired with ${name}`, text: "It has its own tab now.", action: { label: `Open ${name}`, run: () => onOpenDevice(id) } });
    } else if (session.stage === "expired") {
      toast({ title: `Request from ${name} expired`, text: "Nobody answered within 90 seconds.", tone: "error" });
    } else if (session.stage === "failed") {
      toast({ title: `Pairing with ${name} failed`, text: session.error ? sentence(session.error) : undefined, tone: "error" });
    } else if (session.stage === "declined" && session.error) {
      // This user's own "no" has no reason attached; the other device's does.
      toast({ title: `Pairing with ${name} did not happen`, text: sentence(session.error), tone: "error" });
    }
    setActiveId(null);
    setError(null);
  }, [session, toast, onOpenDevice]);

  const answer = async (accept: boolean) => {
    if (!session) return;
    setAnswering(accept ? "accept" : "decline");
    setError(null);
    try {
      await api.confirm_pairing(session.session_id, accept);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setAnswering(null);
    }
  };

  const cancel = async () => {
    if (!session) return;
    setCancelling(true);
    setError(null);
    try {
      await api.cancel_pairing(session.session_id);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setCancelling(false);
    }
  };

  const open = !!session && !isTerminalStage(session.stage);
  const waiting = session?.stage === "waiting_for_peer";

  return (
    <Dialog
      open={open}
      onCancel={() => {
        if (session?.stage === "awaiting_confirmation" && !answering) void answer(false);
      }}
      labelledBy="incoming-title"
      describedBy="incoming-text"
      initialFocus="[data-autofocus]"
    >
      {session ? (
        <>
          <div className="dialog__body incoming">
            <div className="incoming__peer">
              <DeviceIcon type={session.peer.device_type} className="incoming__icon" />
              <div>
                <h2 className="dialog__title" id="incoming-title">
                  Pair with {session.peer.name}?
                </h2>
                <p className="incoming__type">{deviceTypeLabel(session.peer.device_type)}</p>
              </div>
            </div>
            <p className="dialog__text" id="incoming-text">
              {waiting
                ? `Accepted. Finishing on ${session.peer.name}…`
                : session.code
                  ? `${session.peer.name} wants to join your hub. Pair only if it shows the same code.`
                  : `${session.peer.name} used this device's pairing code (the QR code or text on Add device). Pair with it only if that was you.`}
            </p>
            {session.code ? <PairingCode code={session.code} size={waiting ? "md" : "lg"} /> : null}
            {error ? (
              <p className="field__error" role="alert">
                {error}
              </p>
            ) : null}
            {entry ? <SessionCountdown expiresAt={session.expires_at} now={now} /> : null}
          </div>
          <div className="dialog__actions">
            {waiting ? (
              <Button data-autofocus onClick={cancel} busy={cancelling} icon={<X strokeWidth={ICON_STROKE} aria-hidden="true" />}>
                Cancel pairing
              </Button>
            ) : (
              <>
                <Button data-autofocus onClick={() => answer(false)} busy={answering === "decline"} disabled={answering !== null}>
                  Decline
                </Button>
                <Button variant="primary" onClick={() => answer(true)} busy={answering === "accept"} disabled={answering !== null}>
                  {session.code ? "Codes match, pair" : `Pair with ${session.peer.name}`}
                </Button>
              </>
            )}
          </div>
        </>
      ) : null}
    </Dialog>
  );
}

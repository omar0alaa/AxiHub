import { CircleAlert, CircleCheck, Clock, LoaderCircle, X } from "lucide-react";
import { useEffect, useState } from "react";
import { errorMessage, type PairingStage } from "../../api/contract";
import { sentence } from "../../lib/format";
import { useNow } from "../../lib/useNow";
import { useApi } from "../../state/hub";
import type { SessionEntry } from "../../state/store";
import { Button, DeviceIcon, ICON_STROKE } from "../../ui/primitives";
import { PairingCode, SessionCountdown } from "./PairingCode";

const STEPS: { stage: PairingStage[]; label: string }[] = [
  { stage: ["connecting"], label: "Reach the device" },
  { stage: ["awaiting_confirmation"], label: "Compare codes" },
  { stage: ["waiting_for_peer"], label: "Other device confirms" },
  { stage: ["paired"], label: "Paired" },
];

function stepIndex(stage: PairingStage): number {
  return STEPS.findIndex((s) => s.stage.includes(stage));
}

/** An outgoing pairing session, from "connecting" to its outcome. */
export function PairingProgress({ entry, onDone, onOpenDevice }: { entry: SessionEntry; onDone: () => void; onOpenDevice: (id: string) => void }) {
  const api = useApi();
  const now = useNow(1000);
  const { session } = entry;
  const [answering, setAnswering] = useState<"accept" | "decline" | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const peer = session.peer.name;

  // Cancelled here: nothing to report, so go straight back to the ways of pairing.
  useEffect(() => {
    if (session.stage === "cancelled") onDone();
  }, [session.stage, onDone]);

  const cancel = async () => {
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

  const answer = async (accept: boolean) => {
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

  // Code pairing has a compare step; token pairing skips it (the token already proves who is who).
  const steps = session.method === "code" ? STEPS : STEPS.filter((s) => !s.stage.includes("awaiting_confirmation"));
  const reached = stepIndex(session.stage);
  const current = steps.findIndex((s) => s.stage.includes(session.stage));
  const ended = session.stage === "declined" || session.stage === "failed" || session.stage === "expired";
  const cancelledAway = session.stage === "declined" && !!session.error?.startsWith("cancelled");

  return (
    <section className="progress" aria-labelledby="progress-title" data-stage={session.stage}>
      <div className="progress__peer">
        <DeviceIcon type={session.peer.device_type} className="progress__peer-icon" />
        <div>
          <h2 className="progress__title" id="progress-title">
            {session.stage === "paired" ? `Paired with ${peer}` : ended ? `Not paired with ${peer}` : `Pairing with ${peer}`}
          </h2>
          <p className="progress__method">{session.method === "code" ? "By confirmation code" : "With a pairing code"}</p>
        </div>
      </div>

      {!ended ? (
        <ol className="steps" aria-label="Progress">
          {steps.map((step, i) => {
            const state = session.stage === "paired" || i < current ? "done" : i === current ? "current" : "todo";
            return (
              <li key={step.label} className="steps__item" data-state={state} aria-current={state === "current" ? "step" : undefined}>
                <span className="steps__dot" aria-hidden="true" />
                {step.label}
              </li>
            );
          })}
        </ol>
      ) : null}

      <div className="progress__body" aria-live="polite">
        {session.stage === "connecting" ? (
          <p className="progress__text">
            <LoaderCircle className="spin inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
            Connecting to {peer}…
          </p>
        ) : null}

        {session.stage === "awaiting_confirmation" && session.code ? (
          <>
            <p className="progress__lead">Does {peer} show the same code?</p>
            <PairingCode code={session.code} />
            <p className="progress__text">Only pair if the six digits match exactly. If they don&rsquo;t, someone else may be trying to pair.</p>
            <div className="progress__actions">
              <Button variant="primary" size="lg" busy={answering === "accept"} disabled={answering !== null} onClick={() => answer(true)}>
                Codes match, pair
              </Button>
              <Button size="lg" busy={answering === "decline"} disabled={answering !== null} onClick={() => answer(false)}>
                They don&rsquo;t match
              </Button>
            </div>
          </>
        ) : null}

        {session.stage === "waiting_for_peer" ? (
          <>
            {session.code ? <PairingCode code={session.code} size="md" /> : null}
            <p className="progress__lead">
              <Clock className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              Now confirm on {peer}
            </p>
            <p className="progress__text">{session.method === "code" ? `Accept on ${peer} when it shows the same code.` : `${peer} will ask whether to pair with this device. Accept there to finish.`}</p>
          </>
        ) : null}

        {session.stage === "paired" ? (
          <>
            <p className="progress__lead progress__lead--ok">
              <CircleCheck className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              {peer} is now part of your hub.
            </p>
            <p className="progress__text">It has its own tab. It connects whenever both devices are on, on this network or away from it.</p>
            <div className="progress__actions">
              <Button
                variant="primary"
                onClick={() => {
                  onOpenDevice(session.peer.id);
                  onDone();
                }}
              >
                Open {peer}
              </Button>
              <Button onClick={onDone}>Pair another device</Button>
            </div>
          </>
        ) : null}

        {ended ? (
          <>
            <p className="progress__lead progress__lead--bad">
              {session.stage === "expired" ? (
                <Clock className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              ) : session.stage === "declined" ? (
                <X className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              ) : (
                <CircleAlert className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              )}
              {session.stage === "expired"
                ? "The request expired"
                : cancelledAway
                  ? `${peer} cancelled`
                  : session.stage === "declined"
                    ? "Pairing was declined"
                    : "Pairing failed"}
            </p>
            <p className="progress__text">
              {session.error
                ? sentence(session.error)
                : session.stage === "declined"
                  ? "You said the codes did not match, so nothing was paired."
                  : "Nothing was paired."}
            </p>
            <div className="progress__actions">
              <Button variant="primary" onClick={onDone}>
                Try again
              </Button>
            </div>
          </>
        ) : null}

        {error ? (
          <p className="field__error" role="alert">
            {error}
          </p>
        ) : null}
      </div>

      {!ended && session.stage !== "paired" && reached >= 0 ? (
        <div className="progress__foot">
          <SessionCountdown expiresAt={session.expires_at} now={now} />
          <Button variant="ghost" size="sm" busy={cancelling} onClick={cancel} icon={<X strokeWidth={ICON_STROKE} aria-hidden="true" />}>
            Cancel pairing
          </Button>
        </div>
      ) : null}
    </section>
  );
}

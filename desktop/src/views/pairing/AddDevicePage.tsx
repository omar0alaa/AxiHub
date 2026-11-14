import { ClipboardPaste, Radar } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { errorMessage, isTerminalStage, type PairingSession } from "../../api/contract";
import { pairableNearby } from "../../lib/devices";
import { deviceKindLine, normaliseToken } from "../../lib/format";
import { useApi, useHub, useHubContext } from "../../state/hub";
import { sessionList } from "../../state/store";
import { Button, DeviceIcon, ICON_STROKE } from "../../ui/primitives";
import { OfferPanel } from "./OfferPanel";
import { PairingProgress } from "./PairingProgress";

/** How long the nearby list counts as "still looking" before it shows its empty state. */
const SEARCH_GRACE_MS = 8000;

/**
 * The pairing screen. While it is open, this device considers incoming confirmation-code
 * requests (set_pairing_open(true)); leaving it closes pairing again. The line under the
 * title shows the core's actual flag, so it is right after a reload too.
 */
export function AddDevicePage({ onOpenDevice }: { onOpenDevice: (id: string) => void }) {
  const { store } = useHubContext();
  const [sessionId, setSessionId] = useState<string | null>(null);
  // Coming back to this page while a pairing is still running shows that pairing again.
  const running = useHub((s) => sessionList(s.sessions).filter((e) => e.session.direction === "outgoing" && !isTerminalStage(e.session.stage)).at(-1)?.session.session_id ?? null);
  if (!sessionId && running) setSessionId(running);
  const entry = useHub((s) => (sessionId ? s.sessions[sessionId] : undefined));
  const pairingOpen = useHub((s) => s.pairingOpen);
  const [openError, setOpenError] = useState<string | null>(null);

  useEffect(() => {
    store.setPairingOpen(true).then(
      () => setOpenError(null),
      (err) => setOpenError(errorMessage(err)),
    );
    return () => {
      void store.setPairingOpen(false).catch(() => {});
    };
  }, [store]);

  const started = (session: PairingSession) => {
    store.trackSession(session);
    setSessionId(session.session_id);
  };

  const finish = () => {
    if (sessionId) store.dismissSession(sessionId);
    setSessionId(null);
  };

  return (
    <article className="page pair-page" aria-labelledby="pair-title">
      <header className="page-head">
        <h1 className="page-head__title" id="pair-title">
          Add a device
        </h1>
        <p className="page-head__text">
          <span className="open-signal">
            <span className="lamp" data-state={pairingOpen ? "online" : "offline"} aria-hidden="true" />
            {pairingOpen ? "Pairing is open" : "Pairing is closed"}
          </span>{" "}
          {pairingOpen
            ? "while this page is showing. Other devices can ask to pair, and you confirm each one."
            : "so other devices cannot ask to pair right now."}
        </p>
        {openError ? (
          <p className="field__error" role="alert">
            {openError}
          </p>
        ) : null}
      </header>

      {entry ? (
        <PairingProgress entry={entry} onDone={finish} onOpenDevice={(id) => onOpenDevice(id)} />
      ) : (
        <div className="methods">
          <div className="methods__col">
            <NearbyPanel onStarted={started} />
            <PastePanel onStarted={started} />
          </div>
          <OfferPanel />
        </div>
      )}
    </article>
  );
}

function NearbyPanel({ onStarted }: { onStarted: (s: PairingSession) => void }) {
  const api = useApi();
  const nearby = useHub((s) => s.nearby);
  const sessions = useHub((s) => s.sessions);
  const [mountedAt] = useState(() => Date.now());
  const [searching, setSearching] = useState(true);
  const [pending, setPending] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const t = setTimeout(() => setSearching(false), Math.max(0, mountedAt + SEARCH_GRACE_MS - Date.now()));
    return () => clearTimeout(t);
  }, [mountedAt]);

  const list = pairableNearby(
    nearby,
    sessionList(sessions).map((e) => e.session),
  );

  const pair = async (id: string) => {
    setPending(id);
    setError(null);
    try {
      onStarted(await api.pair_with_nearby(id));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setPending(null);
    }
  };

  return (
    <section className="method" aria-labelledby="nearby-title">
      <div className="method__head">
        <h2 className="method__title" id="nearby-title">
          On this network
        </h2>
        {list.length > 0 || searching ? (
          <span className="scanning" aria-hidden="true">
            <Radar strokeWidth={ICON_STROKE} />
            Looking
          </span>
        ) : null}
      </div>
      <p className="method__text">Devices running AxiHub nearby. You will both see a six-digit code to compare.</p>

      {list.length > 0 ? (
        <ul className="nearby" aria-label="Devices you can pair with">
          {list.map((d) => (
            <li key={d.id} className="nearby__row">
              <DeviceIcon type={d.device_type} className="nearby__icon" />
              <span className="nearby__text">
                <span className="nearby__name">{d.name}</span>
                <span className="nearby__type">{deviceKindLine(d.device_type, d.platform)}</span>
              </span>
              <Button size="sm" variant="primary" onClick={() => pair(d.id)} busy={pending === d.id} disabled={pending !== null && pending !== d.id}>
                Pair
              </Button>
            </li>
          ))}
        </ul>
      ) : searching ? (
        <p className="nearby-empty" role="status">
          Looking for devices on this network…
        </p>
      ) : (
        <div className="nearby-empty" role="status">
          <p className="nearby-empty__title">Nothing nearby</p>
          <p className="nearby-empty__text">
            Open AxiHub on the other device and keep both on the same Wi-Fi or wired network. Some networks keep devices apart; if so, use a pairing code instead.
          </p>
        </div>
      )}
      {error ? (
        <p className="field__error" role="alert">
          {error}
        </p>
      ) : null}
    </section>
  );
}

function PastePanel({ onStarted }: { onStarted: (s: PairingSession) => void }) {
  const api = useApi();
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    const token = normaliseToken(value);
    if (!token) {
      setError("Paste the pairing code from the other device first.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      onStarted(await api.accept_pairing_token(token));
      setValue("");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="method" aria-labelledby="paste-title">
      <h2 className="method__title" id="paste-title">
        Use a code from another device
      </h2>
      <form className="paste" onSubmit={submit}>
        <label className="method__text" htmlFor="paste-token">
          On the other device, open Add device and copy its pairing code. Paste it here.
        </label>
        <textarea
          id="paste-token"
          className="input mono"
          rows={3}
          spellCheck={false}
          autoComplete="off"
          placeholder="axihub0:…"
          value={value}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? "paste-error" : undefined}
          onChange={(e) => {
            setValue(e.target.value);
            if (error) setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void submit();
          }}
        />
        {error ? (
          <p className="field__error" id="paste-error" role="alert">
            {error}
          </p>
        ) : null}
        <div>
          <Button type="submit" busy={busy} disabled={!value.trim()} icon={<ClipboardPaste strokeWidth={ICON_STROKE} aria-hidden="true" />}>
            Pair with this code
          </Button>
        </div>
      </form>
    </section>
  );
}

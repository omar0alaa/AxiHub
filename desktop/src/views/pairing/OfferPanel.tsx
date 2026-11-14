import { RefreshCw } from "lucide-react";
import QRCode from "qrcode";
import { useCallback, useEffect, useState } from "react";
import { errorMessage, type HubApi, type PairingOffer } from "../../api/contract";
import { formatCountdown, groupToken } from "../../lib/format";
import { useNow } from "../../lib/useNow";
import { useApi, useHubContext } from "../../state/hub";
import { Button, ICON_STROKE } from "../../ui/primitives";
import { CopyButton } from "../../ui/Section";

interface MadeOffer {
  offer: PairingOffer;
  svg: string;
}

async function makeOffer(api: HubApi): Promise<MadeOffer> {
  const offer = await api.create_pairing_offer();
  const svg = await QRCode.toString(offer.token, {
    type: "svg",
    margin: 0,
    errorCorrectionLevel: "M",
    // Always dark on light, whatever the theme: scanners expect it.
    color: { dark: "#141c1e", light: "#00000000" },
  });
  return { offer, svg };
}

/**
 * Shows this device's pairing offer as a QR code and as text, with its expiry.
 * The offer is made when the panel opens and withdrawn when it closes. A token works
 * once: after another device has used it, the code is shown as used until a new one is made.
 */
export function OfferPanel() {
  const api = useApi();
  const { store } = useHubContext();
  const now = useNow(500);
  const [offer, setOffer] = useState<PairingOffer | null>(null);
  /** The bar drains over the time left when the offer arrived; fixed per offer so re-renders do not restart it. */
  const [drainMs, setDrainMs] = useState(0);
  const [svg, setSvg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The offer's token has been used by another device (single use). */
  const [used, setUsed] = useState(false);

  const apply = useCallback((made: MadeOffer) => {
    setUsed(false);
    setOffer(made.offer);
    setDrainMs(Math.max(0, made.offer.expires_at - Date.now()));
    setSvg(made.svg);
    setError(null);
  }, []);
  const fail = useCallback((err: unknown) => setError(errorMessage(err)), []);

  const create = async () => {
    setBusy(true);
    await makeOffer(api).then(apply, fail);
    setBusy(false);
  };

  useEffect(() => {
    // Effects run twice in development (StrictMode); only the offer of the live run is shown.
    let live = true;
    void makeOffer(api).then((made) => live && apply(made), (err) => live && fail(err));
    return () => {
      live = false;
      void api.cancel_pairing_offer().catch(() => {});
    };
  }, [api, apply, fail]);

  // Another device used the token: it is spent, whether or not the user then accepts.
  useEffect(
    () =>
      store.onSession((session) => {
        if (session.direction === "incoming" && session.method === "token" && session.stage !== "connecting") setUsed(true);
      }),
    [store],
  );

  const left = offer ? offer.expires_at - now : 0;
  const timedOut = !!offer && left <= 0;
  const expired = timedOut || used;

  return (
    <section className="method method--offer" aria-labelledby="offer-title">
      <h2 className="method__title" id="offer-title">
        Show a pairing code
      </h2>
      <p className="method__text">Scan it with AxiHub on your phone or tablet, or copy the text to another computer. Works across networks.</p>

      <div className="qr" data-expired={expired || undefined} data-loading={!svg || undefined}>
        {svg ? <div className="qr__code" role="img" aria-label="QR code with this device's pairing code" dangerouslySetInnerHTML={{ __html: svg }} /> : <div className="qr__placeholder" aria-hidden="true" />}
        {expired ? (
          <div className="qr__expired">
            <p>{used && !timedOut ? "This code was used" : "This code expired"}</p>
            <Button variant="primary" size="sm" onClick={create} busy={busy} icon={<RefreshCw strokeWidth={ICON_STROKE} aria-hidden="true" />}>
              New code
            </Button>
          </div>
        ) : null}
      </div>

      {error ? (
        <p className="field__error" role="alert">
          {error}
        </p>
      ) : null}

      {offer && !expired ? (
        <>
          <div className="expiry">
            <span className="countdown num" data-urgent={left < 20_000 || undefined}>
              Expires in {formatCountdown(left)}
            </span>
            <span className="expiry__track" aria-hidden="true">
              <span key={offer.token} className="expiry__bar" style={{ animationDuration: `${drainMs}ms` }} />
            </span>
          </div>
          <div className="token">
            <code className="token__text mono selectable">{groupToken(offer.token)}</code>
            <div className="token__actions">
              <CopyButton text={offer.token} label="Pairing code" />
              <Button variant="ghost" size="sm" iconOnly icon={<RefreshCw strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={create} busy={busy}>
                Make a new code
              </Button>
            </div>
          </div>
        </>
      ) : null}
    </section>
  );
}

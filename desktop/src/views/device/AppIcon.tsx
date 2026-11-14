import { useEffect, useState } from "react";
import type { HubApi } from "../../api/contract";
import { appMonogram } from "../../lib/notifications";
import { useApi } from "../../state/hub";

/** Icons already fetched, by hash: an icon is content-addressed, so it never changes. */
const fetched = new Map<string, string>();
/** Fetches in flight, so a list of rows with the same icon asks once. */
const pending = new Map<string, Promise<string | null>>();

function iconUrl(api: HubApi, hash: string): Promise<string | null> {
  const known = fetched.get(hash);
  if (known) return Promise.resolve(known);
  let request = pending.get(hash);
  if (!request) {
    request = api
      .notification_icon_url(hash)
      .catch(() => null)
      .then((url) => {
        // Not there yet (still being fetched from the device) is not remembered, so the next row asks again.
        if (url) fetched.set(hash, url);
        pending.delete(hash);
        return url;
      });
    pending.set(hash, request);
  }
  return request;
}

/** Forgets what was fetched. For tests. */
export function resetIconCache(): void {
  fetched.clear();
  pending.clear();
}

/**
 * An app's icon in a notification row: the PNG its device sent when there is one, otherwise the app's
 * monogram. Decorative: the app's name is written beside it.
 */
export function AppIcon({ hash, name }: { hash: string | null; name: string }) {
  const api = useApi();
  const [shown, setShown] = useState<{ hash: string; url: string } | null>(null);
  useEffect(() => {
    if (!hash) return;
    let cancelled = false;
    void iconUrl(api, hash).then((url) => {
      if (!cancelled && url) setShown({ hash, url });
    });
    return () => {
      cancelled = true;
    };
  }, [api, hash]);

  const url = hash ? (fetched.get(hash) ?? (shown?.hash === hash ? shown.url : null)) : null;
  return (
    <span className="nrow__app" data-icon={url ? "" : undefined} aria-hidden="true">
      {url ? <img src={url} alt="" draggable={false} onError={() => setShown(null)} /> : appMonogram(name)}
    </span>
  );
}

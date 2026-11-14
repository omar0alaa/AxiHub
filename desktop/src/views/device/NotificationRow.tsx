import { Reply, SendHorizontal, X } from "lucide-react";
import { useId, useState, type FormEvent } from "react";
import { errorMessage, type NotificationAction, type NotificationItem } from "../../api/contract";
import { formatClock, formatRelative } from "../../lib/format";
import { plainActions, replyAction } from "../../lib/notifications";
import { useApi } from "../../state/hub";
import { Button, ICON_STROKE } from "../../ui/primitives";
import { useToast } from "../../ui/Toasts";
import { AppIcon } from "./AppIcon";

/**
 * One synced notification, as a ruled row: app icon (the app's monogram when it has none), app and time, title, text. Active rows
 * carry their actions: Reply opens a reply line under the text, other actions are small buttons,
 * Dismiss is last. Offline, replies and actions are disabled (they need the device), while Dismiss
 * still works: the core remembers it and delivers it on reconnect.
 */
export function NotificationRow({
  item,
  deviceName,
  online,
  mode,
  now,
}: {
  item: NotificationItem;
  deviceName: string;
  online: boolean;
  /** "active": with actions. "history": read-only, with its state. */
  mode: "active" | "history";
  now: number;
}) {
  const api = useApi();
  const toast = useToast();
  const [replying, setReplying] = useState(false);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inputId = useId();
  const reply = replyAction(item);
  const others = plainActions(item);
  const active = item.state === "active";
  const showActions = mode === "active" && active;
  const offlineTitle = `Needs ${deviceName} to be online`;

  const run = async (action: NotificationAction, text: string | null) => {
    setBusy(action.id);
    setError(null);
    try {
      await api.notification_action(item.source, item.key, action.id, text);
      if (action.input) {
        setReplying(false);
        setDraft("");
        toast({ title: `Reply sent to ${item.title}`, text: `Through ${deviceName}` });
      }
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  const dismiss = async () => {
    setBusy("__dismiss");
    setError(null);
    try {
      await api.notification_dismiss(item.source, item.key);
      if (!online) toast({ title: "Dismissed here", text: `${deviceName} is told when it is back online.` });
    } catch (err) {
      setError(errorMessage(err));
      setBusy(null);
    }
  };

  const submitReply = (e: FormEvent) => {
    e.preventDefault();
    if (reply && draft.trim()) void run(reply, draft.trim());
  };

  const time = mode === "history" ? formatClock(item.time) : formatRelative(item.time, now);

  return (
    <li className="nrow" data-state={item.state} data-mode={mode}>
      <AppIcon hash={item.icon} name={item.app_name} />
      <div className="nrow__body">
        <p className="nrow__meta">
          <span className="nrow__appname">{item.app_name}</span>
          <span aria-hidden="true"> · </span>
          <time className="num" dateTime={new Date(item.time).toISOString()} title={new Date(item.time).toLocaleString()}>
            {time}
          </time>
          {mode === "history" && active ? <span className="nrow__tag">Active</span> : null}
        </p>
        {item.title ? <p className="nrow__title">{item.title}</p> : null}
        {item.text ? <p className="nrow__text selectable">{item.text}</p> : null}

        {showActions && (reply || others.length > 0) ? (
          <div className="nrow__actions">
            {reply ? (
              <Button
                size="sm"
                icon={<Reply strokeWidth={ICON_STROKE} aria-hidden="true" />}
                disabled={!online || busy !== null}
                title={online ? undefined : offlineTitle}
                aria-expanded={replying}
                aria-controls={replying ? inputId : undefined}
                onClick={() => setReplying((r) => !r)}
              >
                {reply.label}
              </Button>
            ) : null}
            {others.map((a) => (
              <Button key={a.id} size="sm" variant="ghost" busy={busy === a.id} disabled={!online || (busy !== null && busy !== a.id)} title={online ? undefined : offlineTitle} onClick={() => run(a, null)}>
                {a.label}
              </Button>
            ))}
          </div>
        ) : null}

        {showActions && replying && reply ? (
          <form className="nrow__reply" onSubmit={submitReply}>
            <label className="visually-hidden" htmlFor={inputId}>
              {`Reply to ${item.title}`}
            </label>
            <input
              id={inputId}
              className="input"
              value={draft}
              maxLength={2000}
              autoComplete="off"
              placeholder={`Reply to ${item.title || item.app_name}`}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  setReplying(false);
                }
              }}
              autoFocus
            />
            <Button type="submit" variant="primary" size="sm" busy={busy === reply.id} disabled={!draft.trim() || !online} icon={<SendHorizontal strokeWidth={ICON_STROKE} aria-hidden="true" />}>
              Send
            </Button>
          </form>
        ) : null}
        {error ? (
          <p className="field__error" role="alert">
            {error}
          </p>
        ) : null}
      </div>
      {showActions ? (
        <Button
          size="sm"
          variant="ghost"
          iconOnly
          className="nrow__dismiss"
          busy={busy === "__dismiss"}
          disabled={busy !== null && busy !== "__dismiss"}
          icon={<X strokeWidth={ICON_STROKE} aria-hidden="true" />}
          title={online ? `Dismiss, here and on ${deviceName}` : `Dismiss here; ${deviceName} is told when it is back`}
          onClick={dismiss}
        >
          {`Dismiss ${item.title || item.app_name}`}
        </Button>
      ) : null}
    </li>
  );
}

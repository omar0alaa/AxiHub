import { useState, type FormEvent } from "react";
import { errorMessage, type PairedDevice } from "../../api/contract";
import { webUrl } from "../../lib/transfers";
import { useHubContext } from "../../state/hub";
import { Dialog } from "../../ui/Dialog";
import { Button } from "../../ui/primitives";
import { useToast } from "../../ui/Toasts";

const MAX = 4096;

/** Sends a link or a short text. A web link opens on the other device; other text is shown there. */
export function SendLinkDialog({ device, open, onClose }: { device: PairedDevice; open: boolean; onClose: () => void }) {
  const { api, store } = useHubContext();
  const toast = useToast();
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const trimmed = text.trim();
  const isLink = !!webUrl(trimmed);

  const close = () => {
    if (sending) return;
    setText("");
    setError(null);
    onClose();
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!trimmed || trimmed.length > MAX) return;
    setSending(true);
    setError(null);
    try {
      await api.send_link(device.id, trimmed);
      store.addSentLink(device.id, trimmed);
      toast({ title: `Sent to ${device.name}`, text: isLink ? "It opens there." : "It shows up there." });
      setText("");
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSending(false);
    }
  };

  return (
    <Dialog open={open} onCancel={close} labelledBy="send-link-title" describedBy="send-link-text" initialFocus="#send-link-input">
      <form onSubmit={submit}>
        <div className="dialog__body">
          <h2 className="dialog__title" id="send-link-title">
            Send a link to {device.name}
          </h2>
          <p className="dialog__text" id="send-link-text">
            A web link opens in its browser. Any other short text arrives as a notification.
          </p>
          <div className="field">
            <label className="visually-hidden" htmlFor="send-link-input">
              Link or text
            </label>
            <textarea
              id="send-link-input"
              className="input send-link__input"
              value={text}
              rows={3}
              maxLength={MAX + 100}
              placeholder="https://"
              spellCheck={false}
              aria-invalid={trimmed.length > MAX || undefined}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  e.currentTarget.form?.requestSubmit();
                }
              }}
            />
            {trimmed.length > MAX ? <p className="field__error">Keep it under {MAX} characters.</p> : null}
            {error ? (
              <p className="field__error" role="alert">
                {error}
              </p>
            ) : null}
          </div>
        </div>
        <div className="dialog__actions">
          <Button onClick={close} disabled={sending}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" busy={sending} disabled={!trimmed || trimmed.length > MAX}>
            Send
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

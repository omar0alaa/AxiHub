import { Download, FileDown, FolderOpen, ScrollText } from "lucide-react";
import { useState, type FormEvent, type ReactNode } from "react";
import { errorMessage, type ClipboardSettings, type FileSettings, type NotificationSettings, type Settings } from "../api/contract";
import { selfSupports } from "../lib/features";
import { formatBytes } from "../lib/transfers";
import { toolsProgress } from "../lib/screen";
import { useHub, useHubContext, useScreen } from "../state/hub";
import { Button, ICON_STROKE, Segmented, Switch } from "../ui/primitives";
import { CopyButton, Section } from "../ui/Section";
import { useToast } from "../ui/Toasts";

function Row({ title, description, control, id }: { title: string; description: ReactNode; control: ReactNode; id: string }) {
  return (
    <div className="setting">
      <div className="setting__text">
        <span className="setting__title" id={`${id}-title`}>
          {title}
        </span>
        <span className="setting__desc" id={`${id}-desc`}>
          {description}
        </span>
      </div>
      <div className="setting__control">{control}</div>
    </div>
  );
}

export function SettingsPage({ onOpenLogs }: { onOpenLogs: () => void }) {
  const { api, store } = useHubContext();
  const settings = useHub((s) => s.settings);
  const self = useHub((s) => s.self);
  const toast = useToast();
  const [busyKey, setBusyKey] = useState<keyof Settings | "export" | null>(null);
  const [exportPath, setExportPath] = useState<string | null>(null);

  if (!settings) return null;

  const update = async (patch: Partial<Settings>, key: keyof Settings): Promise<boolean> => {
    setBusyKey(key);
    try {
      store.setSettings(await api.update_settings(patch));
      return true;
    } catch (err) {
      toast({ title: "Could not save that", text: errorMessage(err), tone: "error" });
      return false;
    } finally {
      setBusyKey(null);
    }
  };

  const exportLogs = async () => {
    setBusyKey("export");
    try {
      setExportPath(await api.export_logs());
    } catch (err) {
      toast({ title: "Could not export the logs", text: errorMessage(err), tone: "error" });
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <article className="page settings-page" aria-labelledby="settings-title">
      <header className="page-head">
        <h1 className="page-head__title" id="settings-title">
          Settings
        </h1>
        <p className="page-head__text">For this device. Each device keeps its own.</p>
      </header>

      <Section title="This device">
        <NameForm current={settings.device_name} saving={busyKey === "device_name"} onSave={(name) => update({ device_name: name }, "device_name")} />
      </Section>

      <Section title="Startup">
        <Row
          id="autostart"
          title="Start at login"
          description={
            <>
              Start AxiHub in the tray when you sign in, so your devices can reach this one without opening the window.
              {api.kind === "mock" ? <span className="setting__mock"> Mock: this only changes the simulated setting, not your system.</span> : null}
            </>
          }
          control={
            <Switch
              checked={settings.start_at_login}
              disabled={busyKey === "start_at_login"}
              label="Start at login"
              describedBy="autostart-desc"
              onChange={(v) => update({ start_at_login: v }, "start_at_login")}
            />
          }
        />
      </Section>

      <Section title="Network">
        <Row
          id="localonly"
          title="Local network only"
          description="Connect only to devices on the same network. Relays and internet lookups are switched off, so devices away from home cannot reach this one."
          control={
            <Switch
              checked={settings.local_network_only}
              disabled={busyKey === "local_network_only"}
              label="Local network only"
              describedBy="localonly-desc"
              onChange={(v) => update({ local_network_only: v }, "local_network_only")}
            />
          }
        />
      </Section>

      <Phase2Settings />

      <AndroidSettings />

      <Section title="Diagnostics">
        <Row
          id="export"
          title="Export logs"
          description="Writes the hub's log to a file you can attach when something does not connect. It holds device names and network addresses, but no keys."
          control={
            <Button busy={busyKey === "export"} onClick={exportLogs} icon={<FileDown strokeWidth={ICON_STROKE} aria-hidden="true" />}>
              Export
            </Button>
          }
        />
        {exportPath ? (
          <div className="export-result" role="status">
            <span className="export-result__label">Saved to</span>
            <span className="id-row">
              <code className="mono selectable export-result__path">{exportPath}</code>
              <CopyButton text={exportPath} label="File path" />
            </span>
          </div>
        ) : null}
        <Row
          id="logview"
          title="Activity log"
          description="What the hub is doing right now, as it happens."
          control={
            <Button onClick={onOpenLogs} icon={<ScrollText strokeWidth={ICON_STROKE} aria-hidden="true" />}>
              Open
            </Button>
          }
        />
      </Section>

      <Section title="About">
        <dl className="facts">
          <div className="fact">
            <dt className="fact__label">Version</dt>
            <dd className="fact__value num">{self?.app_version ?? "Unknown"}</dd>
          </div>
          <div className="fact">
            <dt className="fact__label">Backend</dt>
            <dd className="fact__value">{api.kind === "mock" ? "Mock (simulated devices)" : "AxiHub core"}</dd>
          </div>
        </dl>
      </Section>
    </article>
  );
}

function NameForm({ current, saving, onSave }: { current: string; saving: boolean; onSave: (name: string) => Promise<boolean> }) {
  const [draft, setDraft] = useState(current);
  const [base, setBase] = useState(current);
  // When the name changes elsewhere (or is saved), start from the new value.
  if (base !== current) {
    setBase(current);
    setDraft(current);
  }
  const trimmed = draft.trim();
  const tooLong = trimmed.length > 48;
  const error = !trimmed ? "Give this device a name." : tooLong ? "Keep it to 48 characters or fewer." : null;
  const dirty = trimmed !== current;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (error || !dirty) return;
    await onSave(trimmed);
  };

  return (
    <form className="name-form" onSubmit={submit}>
      <label className="field__label" htmlFor="device-name">
        Device name
      </label>
      <p className="field__hint" id="device-name-hint">
        Your other devices show this name on its tab.
      </p>
      <div className="name-form__row">
        <input
          id="device-name"
          className="input"
          value={draft}
          maxLength={64}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={dirty && error ? true : undefined}
          aria-describedby={dirty && error ? "device-name-hint device-name-error" : "device-name-hint"}
          onChange={(e) => setDraft(e.target.value)}
        />
        <Button type="submit" variant="primary" busy={saving} disabled={!dirty || !!error}>
          Save
        </Button>
        {dirty ? (
          <Button variant="ghost" onClick={() => setDraft(current)} disabled={saving}>
            Cancel
          </Button>
        ) : null}
      </div>
      {dirty && error ? (
        <p className="field__error" id="device-name-error">
          {error}
        </p>
      ) : null}
    </form>
  );
}

const MB = 1024 * 1024;
const IMAGE_LIMITS = [1 * MB, 5 * MB, 10 * MB, 25 * MB];
const HISTORY_DAYS = [7, 30, 90, 365];

/**
 * The app-wide phase 2 settings: clipboard, notifications, files and links. Each group appears
 * when this device's hub implements it; with none, one line says they are not available yet.
 */
function Phase2Settings() {
  const { api, store, shell } = useHubContext();
  const self = useHub((s) => s.self);
  const clipboard = useHub((s) => s.clipboardSettings);
  const notifications = useHub((s) => s.notificationSettings);
  const files = useHub((s) => s.fileSettings);
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);

  const save = async <T,>(key: string, fn: () => Promise<T>, apply: (v: T) => void) => {
    setBusy(key);
    try {
      apply(await fn());
    } catch (err) {
      toast({ title: "Could not save that", text: errorMessage(err), tone: "error" });
    } finally {
      setBusy(null);
    }
  };
  const clip = (patch: Partial<ClipboardSettings>, key: string) => save(key, () => api.update_clipboard_settings(patch), (v) => store.setClipboardSettings(v));
  const notif = (patch: Partial<NotificationSettings>, key: string) => save(key, () => api.update_notification_settings(patch), (v) => store.setNotificationSettings(v));
  const file = (patch: Partial<FileSettings>, key: string) => save(key, () => api.update_file_settings(patch), (v) => store.setFileSettings(v));

  const chooseFolder = async () => {
    if (!files) return;
    try {
      const dir = await shell.pickFolder(files.receive_dir);
      if (dir) await file({ receive_dir: dir }, "receive_dir");
    } catch (err) {
      toast({ title: "Could not choose a folder", text: errorMessage(err), tone: "error" });
    }
  };

  const anything = selfSupports(self, "clipboard") || selfSupports(self, "notifications") || selfSupports(self, "files");
  if (!anything) {
    return (
      <Section title="Clipboard, notifications and files">
        <p className="note">This computer&rsquo;s hub does not support these yet. Their settings appear here when it does.</p>
      </Section>
    );
  }

  const limitOptions = (current: number) =>
    [...new Set([...IMAGE_LIMITS, current])].sort((a, b) => a - b).map((v) => ({ value: String(v), label: formatBytes(v) }));
  const dayOptions = (current: number) =>
    [...new Set([...HISTORY_DAYS, current])].sort((a, b) => a - b).map((v) => ({ value: String(v), label: v === 365 ? "1 year" : `${v} days` }));

  return (
    <>
      {clipboard ? (
        <Section title="Clipboard">
          <Row
            id="clip-send"
            title="Send what I copy"
            description="Content you copy on this computer goes to your connected devices. Passwords that your password manager marks as private are never sent."
            control={<Switch checked={clipboard.auto_send} disabled={busy === "auto_send"} label="Send what I copy" describedBy="clip-send-desc" onChange={(v) => clip({ auto_send: v }, "auto_send")} />}
          />
          <Row
            id="clip-apply"
            title="Paste what other devices copy"
            description="Content copied on another device is put on this computer&rsquo;s clipboard. Off: it is only shown on that device&rsquo;s page."
            control={<Switch checked={clipboard.auto_apply} disabled={busy === "auto_apply"} label="Paste what other devices copy" describedBy="clip-apply-desc" onChange={(v) => clip({ auto_apply: v }, "auto_apply")} />}
          />
          <Row
            id="clip-limit"
            title="Largest image"
            description="Copied images bigger than this are not synced."
            control={
              <Segmented
                label="Largest image"
                value={String(clipboard.max_image_bytes)}
                options={limitOptions(clipboard.max_image_bytes)}
                onChange={(v) => void clip({ max_image_bytes: Number(v) }, "max_image_bytes")}
              />
            }
          />
        </Section>
      ) : null}

      {notifications ? (
        <Section title="Notifications">
          <Row
            id="notif-show"
            title="Show other devices&rsquo; notifications here"
            description="As system notifications on this computer, with reply where the app allows it. Off: they are still kept on each device&rsquo;s page."
            control={
              <Switch
                checked={notifications.show_from_others}
                disabled={busy === "show_from_others"}
                label="Show other devices' notifications here"
                describedBy="notif-show-desc"
                onChange={(v) => notif({ show_from_others: v }, "show_from_others")}
              />
            }
          />
          <Row
            id="notif-days"
            title="Keep history for"
            description="Older notifications are deleted from this computer. Each device keeps its own history."
            control={
              <Segmented
                label="Keep history for"
                value={String(notifications.history_days)}
                options={dayOptions(notifications.history_days)}
                onChange={(v) => void notif({ history_days: Number(v) }, "history_days")}
              />
            }
          />
        </Section>
      ) : null}

      {files ? (
        <Section title="Files and links">
          <div className="setting setting--stack">
            <div className="setting__text">
              <span className="setting__title">Received files go to</span>
              <span className="id-row receive-dir">
                <code className="mono selectable export-result__path">{files.receive_dir}</code>
              </span>
            </div>
            <div className="setting__control setting__control--row">
              <Button busy={busy === "receive_dir"} onClick={chooseFolder}>
                Change…
              </Button>
              <Button
                variant="ghost"
                iconOnly
                icon={<FolderOpen strokeWidth={ICON_STROKE} aria-hidden="true" />}
                onClick={() => void shell.openFolder(files.receive_dir).catch((err) => toast({ title: "Could not open the folder", text: errorMessage(err), tone: "error" }))}
              >
                Open the folder
              </Button>
            </div>
          </div>
          <Row
            id="files-accept"
            title="Accept files without asking"
            description="Files from your paired devices start arriving at once. Off: each transfer waits for you to accept it."
            control={<Switch checked={files.auto_accept} disabled={busy === "auto_accept"} label="Accept files without asking" describedBy="files-accept-desc" onChange={(v) => file({ auto_accept: v }, "auto_accept")} />}
          />
          <Row
            id="links-open"
            title="Open received links at once"
            description="Web links from your devices open in your browser as they arrive, even when this window is hidden. Off: they wait in a notification with an Open button."
            control={
              <Switch checked={files.open_links} disabled={busy === "open_links"} label="Open received links at once" describedBy="links-open-desc" onChange={(v) => file({ open_links: v }, "open_links")} />
            }
          />
        </Section>
      ) : null}
    </>
  );
}

/**
 * Android devices (phase 3): the screen tools, which adb server AxiHub uses, and whether the clipboard
 * worker starts by itself. These belong to the shell, not the core.
 */
function AndroidSettings() {
  const { screen, screenStore } = useHubContext();
  const snapshot = useScreen((s) => s.snapshot);
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  if (!snapshot) return null;
  const { tools, adb, settings } = snapshot;

  const save = async (key: string, patch: Parameters<typeof screen.updateSettings>[0]) => {
    setBusy(key);
    try {
      screenStore.apply(await screen.updateSettings(patch));
    } catch (err) {
      toast({ title: "Could not save that", text: errorMessage(err), tone: "error" });
    } finally {
      setBusy(null);
    }
  };

  const toolsText =
    tools.state === "ready"
      ? `scrcpy ${tools.version} with its adb, checked against the fingerprint built into AxiHub.`
      : tools.state === "unsupported"
        ? tools.message
        : tools.state === "failed"
          ? `The last download did not finish: ${tools.message}`
          : tools.state === "missing"
            ? "Not downloaded yet. They are needed to show an Android device's screen and to start its automatic clipboard."
            : toolsProgress(tools).text;

  const adbText =
    adb.state === "running"
      ? `In use on port ${adb.port}, ${adb.started_by_app ? "started by AxiHub (it stops it when it quits)" : "started by another program (AxiHub leaves it running)"}.`
      : adb.state === "conflict"
        ? `Port ${adb.port} is held by a different version of adb. Open an Android device's Screen tab for what you can do.`
        : adb.state === "failed"
          ? `Not running: ${adb.message}`
          : adb.state === "starting"
            ? "Starting…"
            : "Starts once the screen tools are downloaded.";

  return (
    <Section title="Android devices">
      <Row
        id="android-tools"
        title="Screen tools"
        description={toolsText}
        control={
          tools.state === "missing" || tools.state === "failed" ? (
            <Button busy={busy === "fetch"} icon={<Download strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => void screen.fetchTools()}>
              Download
            </Button>
          ) : null
        }
      />
      <Row
        id="android-adb"
        title="Connection to Android devices"
        description={
          <>
            <b>Shared</b> uses the same connection as your other Android tools (port 5037), so a device on a cable works in all of them. <b>Separate</b> gives AxiHub its own
            (port 5038); a device on a cable can then be used by only one of them at a time. {adbText}
          </>
        }
        control={
          <Segmented
            label="Connection to Android devices"
            value={settings.adb_server}
            options={[
              { value: "shared", label: "Shared" },
              { value: "own", label: "Separate" },
            ]}
            onChange={(v) => void save("adb", { adb_server: v === "own" ? "own" : "shared" })}
          />
        }
      />
      <Row
        id="android-worker"
        title="Start automatic clipboard by itself"
        description="When an Android device with AxiHub connects by cable or wireless debugging, start the helper that sends what you copy there to this computer, without asking. It stops when the device restarts."
        control={
          <Switch
            checked={settings.worker_autostart}
            disabled={busy === "worker"}
            label="Start automatic clipboard by itself"
            describedBy="android-worker-desc"
            onChange={(v) => void save("worker", { worker_autostart: v })}
          />
        }
      />
    </Section>
  );
}

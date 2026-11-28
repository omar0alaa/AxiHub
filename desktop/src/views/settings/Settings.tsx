/**
 * Settings (desktop-more.md "Settings", spec/phase3.md 7): this PC's own settings. A sticky section index on
 * the left (a sideways row of pills below 1100 px) and a column of cards: This PC (with what closing the window
 * does), Appearance, Clipboard, Notifications, Messages and calls (each phone's texts, calls and call sound),
 * Files and links (with the folders other devices can open), Screen view (with the Android connection),
 * Network (with its health), About, Forget.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import "../../styles/p3-more.css";
import { errorMessage } from "../../api/contract";
import type { CallAudioView, CloseAction } from "../../api/shell";
import { callSoundState } from "../../lib/calls";
import { formatClock } from "../../lib/format";
import { awayRow, healthDetails, homeRow, type HealthRow } from "../../lib/network";
import { SharedFolders } from "./SharedFolders";
import { diagnostics } from "../../app/diagnostics";
import { useNav } from "../../app/nav";
import { setMotion, setTheme, usePrefs, type MotionPref, type ThemePref } from "../../app/prefs";
import { availability, selfSupports } from "../../lib/features";
import { toolsProgress } from "../../lib/screen";
import { screenDefaults, setScreenDefaults } from "../../live/liveStore";
import { useHub, useHubContext, useScreen } from "../../state/hub";
import { Device } from "../../tabletop/Device";
import { Face } from "../../tabletop/Face";
import { fitK, measure } from "../../tabletop/models";
import { useDesk } from "../../tabletop/useDesk";
import { SELF_ID } from "../../tabletop/deskDevice";
import { Btn, Seg3, SRow, Switch } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Glyph, Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";
import { NameField } from "../thispc/ThisPc";

const SECTIONS: [string, string][] = [
  ["pc", "This PC"],
  ["look", "Appearance"],
  ["clip", "Clipboard"],
  ["notif", "Notifications"],
  ["phone", "Messages and calls"],
  ["files", "Files and links"],
  ["screen", "Screen view"],
  ["net", "Network"],
  ["about", "About"],
  ["forget", "Forget devices"],
];

const MB = 1024 * 1024;

export function SettingsPage({ sec }: { sec?: string }) {
  const { api, store, shell, screen, screenStore } = useHubContext();
  const { go, back } = useNav();
  const desk = useDesk();
  const settings = useHub((s) => s.settings);
  const self = useHub((s) => s.self);
  const clip = useHub((s) => s.clipboardSettings);
  const notif = useHub((s) => s.notificationSettings);
  const files = useHub((s) => s.fileSettings);
  const paired = useHub((s) => s.paired);
  const logs = useHub((s) => s.logs);
  const snap = useScreen((s) => s.snapshot);
  const prefs = usePrefs();
  const toast = useToast();
  const { busy, run } = useRun();
  const [cur, setCur] = useState(sec ?? "pc");
  const [dlg, setDlg] = useState<null | "clear" | "forget" | "licences" | "fw" | `sms:${string}`>(null);
  const sms = useHub((s) => s.smsSettings);
  const health = useHub((s) => s.networkHealth);
  const [closeAction, setCloseAction] = useState<CloseAction | null>(null);
  const [callAudio, setCallAudio] = useState<CallAudioView | null>(null);
  const [rule, setRule] = useState<string | null>(null);

  // What closing the window does, and call sound: both kept by the shell, not the core.
  useEffect(() => {
    let off = false;
    let unlisten: (() => void) | undefined;
    void shell.getCloseAction().then((a) => !off && setCloseAction(a), () => {});
    void shell.callAudioState().then((v) => !off && setCallAudio(v), () => {});
    void shell.onCallAudio((v) => setCallAudio(v)).then((u) => (off ? u() : (unlisten = u)));
    return () => {
      off = true;
      unlisten?.();
    };
  }, [shell]);
  const [defaults, setDefaults] = useState(screenDefaults);
  const page = useRef<HTMLElement>(null);

  // The current section follows the scroll (an IntersectionObserver on the cards).
  useEffect(() => {
    const root = page.current;
    if (!root) return;
    const seen = new Map<string, number>();
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) seen.set(e.target.id.replace("set-", ""), e.isIntersecting ? e.intersectionRatio : 0);
        if (root.scrollTop + root.clientHeight >= root.scrollHeight - 4) return setCur("forget");
        const first = SECTIONS.find(([id]) => (seen.get(id) ?? 0) > 0.15);
        if (first) setCur(first[0]);
      },
      { root, threshold: [0, 0.15, 0.5, 1] },
    );
    root.querySelectorAll(".set-main .card").forEach((c) => io.observe(c));
    return () => io.disconnect();
  }, []);
  useLayoutEffect(() => {
    if (!sec) return;
    const c = page.current?.querySelector<HTMLElement>(`#set-${sec}`);
    if (c && page.current) {
      page.current.style.scrollBehavior = "auto";
      c.scrollIntoView({ block: "start" });
      page.current.style.scrollBehavior = "";
    }
  }, [sec]);
  const jump = (id: string) => {
    const c = page.current?.querySelector<HTMLElement>(`#set-${id}`);
    if (!c) return;
    c.scrollIntoView({ block: "start" });
    setCur(id);
    const h = c.querySelector("h2");
    h?.setAttribute("tabindex", "-1");
    h?.focus({ preventScroll: true });
  };

  if (!settings || !self) return null;
  const others = paired.length;
  const p2 = (id: Parameters<typeof selfSupports>[1]) => selfSupports(self, id);
  const pc = desk.self;
  const sources = desk.devices.filter((d) => d.paired?.capabilities.some((c) => c.id === "notifications" && c.roles.includes("source")));
  // Phones with the phone line: a Messages and calls section each.
  const phones = desk.devices.filter((d) => d.paired && (["sms", "calls"] as const).some((c) => d.paired!.capabilities.some((x) => x.id === c && x.roles.includes("source"))));
  const tools = snap?.tools ?? null;
  const toolsLine = !tools
    ? "Checking…"
    : tools.state === "ready"
      ? `Installed, version ${tools.version.replace(/^v/, "")}`
      : tools.state === "missing"
        ? "Not downloaded yet"
        : tools.state === "failed"
          ? "The download didn’t finish"
          : tools.state === "unsupported"
            ? "Not available on this system"
            : toolsProgress(tools).text;

  const copyDiagnostics = async () => {
    try {
      await navigator.clipboard.writeText(diagnostics(self, paired, snap, logs, api.kind));
      toast({ icon: "copy", title: "Diagnostics copied", text: "Versions, connection states and errors. No notification text, file names or clipboard contents.", wrap: true, timeout: 5000 });
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Couldn’t copy them", text: errorMessage(err) });
    }
  };

  return (
    <section className="page mp" aria-labelledby="set-h" ref={page}>
      <div className="mp-wrap">
        <header className="mp-head">
          <div className="tt">
            <button className="backlink" type="button" onClick={back}>
              <Icon name="back" size={18} />
              All devices
            </button>
            <h1 className="h-display" id="set-h">
              Settings
            </h1>
            <p className="mp-sub">For this PC. Each of your devices keeps its own.</p>
          </div>
        </header>
        <div className="set-grid">
          <nav className="set-index" aria-label="Settings sections">
            {SECTIONS.map(([id, t]) => (
              <a
                key={id}
                href={`#set-${id}`}
                aria-current={cur === id ? "true" : undefined}
                className={id === "forget" ? "danger" : undefined}
                onClick={(e) => {
                  e.preventDefault();
                  jump(id);
                }}
              >
                {t}
              </a>
            ))}
          </nav>
          <div className="set-main">
            <section className="card" id="set-pc" aria-labelledby="sh-pc">
              <div className="card-h">
                <h2 id="sh-pc">This PC</h2>
              </div>
              <div className="set-pc">
                <div className="obj" aria-hidden="true">
                  {pc ? (() => {
                    const k = fitK(pc, 176, 112);
                    const g = measure(pc, k);
                    return <Device device={pc} k={k} face={<Face d={pc} data={desk.face(SELF_ID)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />;
                  })() : null}
                </div>
                <div>
                  <b>Its name</b>
                  <div style={{ marginTop: 8 }}>
                    <NameField />
                  </div>
                </div>
              </div>
              <SRow title="Start when I sign in" desc="AxiHub starts in the tray, so your devices can reach this PC without opening the window." sw>
                <Switch on={settings.start_at_login} label="Start when I sign in" disabled={busy === "login"} onChange={(v) => void run("login", "Couldn’t change it", async () => store.setSettings(await api.update_settings({ start_at_login: v })))} />
              </SRow>
              <SRow
                title="When you close the window"
                desc={
                  closeAction === "quit"
                    ? "AxiHub quits. Your devices can’t reach this PC until you open it again."
                    : closeAction === "tray"
                      ? "AxiHub keeps running in the tray, so calls, messages and files still reach this PC."
                      : "AxiHub asks the first time you close the window."
                }
              >
                <Seg3<CloseAction>
                  label="When you close the window"
                  value={closeAction}
                  onChange={(v) =>
                    void run("close", "Couldn’t change it", async () => {
                      await shell.setCloseAction(v, false);
                      setCloseAction(v);
                    })
                  }
                  options={[
                    { value: "tray", label: "Keep running in the tray" },
                    { value: "quit", label: "Quit AxiHub" },
                  ]}
                />
              </SRow>
            </section>

            <section className="card" id="set-look" aria-labelledby="sh-look">
              <div className="card-h">
                <h2 id="sh-look">Appearance</h2>
              </div>
              <SRow title="Theme" desc={`System follows ${self.platform === "linux" ? "your desktop" : "Windows"}.`}>
                <Seg3<ThemePref>
                  label="Theme"
                  value={prefs.theme}
                  onChange={setTheme}
                  options={[
                    { value: "system", label: "System" },
                    { value: "light", label: "Light" },
                    { value: "dark", label: "Dark" },
                  ]}
                />
              </SRow>
              <SRow title="Motion" desc="Less motion: devices fade instead of flying, and nothing rocks or bounces.">
                <Seg3<MotionPref>
                  label="Motion"
                  value={prefs.motion}
                  onChange={setMotion}
                  options={[
                    { value: "system", label: "Follow the system" },
                    { value: "reduced", label: "Less motion" },
                  ]}
                />
              </SRow>
            </section>

            {p2("clipboard") && clip ? (
              <section className="card" id="set-clip" aria-labelledby="sh-clip">
                <div className="card-h">
                  <h2 id="sh-clip">Clipboard</h2>
                </div>
                <SRow title="Send what I copy" desc="What you copy here goes to your awake devices. Passwords your password manager marks as private are never sent." sw>
                  <Switch on={clip.auto_send} label="Send what I copy" disabled={busy === "send"} onChange={(v) => void run("send", "Couldn’t change it", async () => store.setClipboardSettings(await api.update_clipboard_settings({ auto_send: v })))} />
                </SRow>
                <SRow title="Paste what other devices copy" desc="Off: it waits on that device’s page until you choose Copy here." sw>
                  <Switch on={clip.auto_apply} label="Paste what other devices copy" disabled={busy === "apply"} onChange={(v) => void run("apply", "Couldn’t change it", async () => store.setClipboardSettings(await api.update_clipboard_settings({ auto_apply: v })))} />
                </SRow>
                <SRow title="Largest image" desc="Copied images bigger than this stay on their device.">
                  <Seg3
                    label="Largest image"
                    value={String(Math.round(clip.max_image_bytes / MB))}
                    onChange={(v) => void run("max", "Couldn’t change it", async () => store.setClipboardSettings(await api.update_clipboard_settings({ max_image_bytes: Number(v) * MB })))}
                    options={[
                      { value: "1", label: "1 MB" },
                      { value: "5", label: "5 MB" },
                      { value: "10", label: "10 MB" },
                      { value: "25", label: "25 MB" },
                    ]}
                  />
                </SRow>
              </section>
            ) : (
              <section className="card" id="set-clip" aria-labelledby="sh-clip">
                <div className="card-h">
                  <h2 id="sh-clip">Clipboard</h2>
                </div>
                <p className="sub">Clipboard sync is not available on this PC yet.</p>
              </section>
            )}

            <section className="card" id="set-notif" aria-labelledby="sh-notif">
              <div className="card-h">
                <h2 id="sh-notif">Notifications</h2>
              </div>
              {p2("notifications") && notif ? (
                <>
                  <SRow title="Show other devices’ notifications here" desc={`As ${self.platform === "linux" ? "desktop" : "Windows"} notifications, with reply where the app allows it.`} sw>
                    <Switch on={notif.show_from_others} label="Show other devices’ notifications here" disabled={busy === "show"} onChange={(v) => void run("show", "Couldn’t change it", async () => store.setNotificationSettings(await api.update_notification_settings({ show_from_others: v })))} />
                  </SRow>
                  <SRow title="Keep history for" desc="Older notifications are deleted from this PC. Each device keeps its own history.">
                    <Seg3
                      label="Keep history for"
                      value={String(notif.history_days)}
                      onChange={(v) => void run("days", "Couldn’t change it", async () => store.setNotificationSettings(await api.update_notification_settings({ history_days: Number(v) })))}
                      options={[
                        { value: "7", label: "7 days" },
                        { value: "30", label: "30 days" },
                        { value: "90", label: "90 days" },
                        { value: "365", label: "1 year" },
                      ]}
                    />
                  </SRow>
                  {sources.length ? (
                    <SRow title="Which apps sync" desc="Chosen on each phone or tablet: sync, silent or off.">
                      {sources.map((d) => (
                        <Btn key={d.id} onClick={() => go({ view: "appmodes", id: d.id, from: "settings" })}>
                          <Glyph kind={d.kind} size={18} />
                          {d.name}’s apps
                        </Btn>
                      ))}
                    </SRow>
                  ) : null}
                  <SRow title="Clear history" desc="Deletes this PC’s copy of past notifications. Notifications still on your devices stay.">
                    <Btn kind="dq" onClick={() => setDlg("clear")}>
                      Clear history…
                    </Btn>
                  </SRow>
                </>
              ) : (
                <p className="sub">Notification sync is not available on this PC yet.</p>
              )}
            </section>

            <section className="card" id="set-phone" aria-labelledby="sh-phone">
              <div className="card-h">
                <h2 id="sh-phone">Messages and calls</h2>
              </div>
              {phones.length && sms ? (
                phones.map((d) => {
                  const p = d.paired!;
                  const texts = availability(self, p, "sms");
                  const calls = availability(self, p, "calls");
                  const sound = callSoundState(callAudio, d.id, d.name);
                  const several = phones.length > 1;
                  return (
                    <div className="set-phone" key={d.id}>
                      {several ? (
                        <h3>
                          <Glyph kind={d.kind} size={18} />
                          {d.name}
                        </h3>
                      ) : null}
                      {texts.state === "ready" || texts.state === "off" ? (
                        <>
                          <SRow title={`Show ${d.name}’s texts here`} desc={`New texts appear as ${self.platform === "linux" ? "desktop" : "Windows"} notifications with a reply box. Your conversations are always in the phone’s Messages page.`} sw>
                            <Switch
                              on={sms.show_from_others && texts.state === "ready"}
                              label={`Show ${d.name}’s texts here`}
                              disabled={busy === `sms-${d.id}`}
                              onChange={(v) =>
                                void run(`sms-${d.id}`, "Couldn’t change it", async () => {
                                  if (texts.state === "off" && v) await api.set_capability_enabled(d.id, "sms", true);
                                  store.setSmsSettings(await api.update_sms_settings({ show_from_others: v }));
                                })
                              }
                            />
                          </SRow>
                          <SRow title="Keep messages on this PC" desc="This PC keeps its own copy, so you can read them while the phone is away.">
                            <Seg3
                              label="Keep messages on this PC"
                              value={String(sms.keep_days)}
                              onChange={(v) => void run("keep", "Couldn’t change it", async () => store.setSmsSettings(await api.update_sms_settings({ keep_days: Number(v) })))}
                              options={[
                                { value: "0", label: "All of them" },
                                { value: "365", label: "1 year" },
                                { value: "90", label: "90 days" },
                              ]}
                            />
                          </SRow>
                        </>
                      ) : null}
                      {calls.state === "ready" || calls.state === "off" ? (
                        <>
                          <SRow title={`Calls from ${d.name} ring here`} desc="A small window shows who is calling, wherever you are working, with Answer, Decline and Silence." sw>
                            <Switch on={calls.state === "ready"} label={`Calls from ${d.name} ring here`} disabled={busy === `calls-${d.id}`} onChange={(v) => void run(`calls-${d.id}`, "Couldn’t change it", () => api.set_capability_enabled(d.id, "calls", v))} />
                          </SRow>
                          <SRow title="Call sound" desc={soundLine(sound.state, d.name, sound.state === "none" ? sound.reason : null)}>
                            {sound.state === "ready" ? (
                              <Btn size="sm" busy={busy === `sound-${d.id}`} onClick={() => void run(`sound-${d.id}`, "Couldn’t do that", () => shell.callAudioForget(d.id))}>
                                Set up again
                              </Btn>
                            ) : sound.state === "setup-1" || sound.state === "setup-2" || sound.state === "declined" ? (
                              <Btn size="sm" onClick={() => go({ view: "device", id: d.id, paper: "calls" })}>
                                Set up
                              </Btn>
                            ) : null}
                          </SRow>
                        </>
                      ) : null}
                      {texts.state === "ready" || texts.state === "off" ? (
                        <SRow title="Clear messages" desc="Deletes this PC’s copy of the texts. They stay on the phone and come back the next time it connects, unless you turn texts off.">
                          <Btn kind="dq" onClick={() => setDlg(`sms:${d.id}`)}>
                            Clear messages…
                          </Btn>
                        </SRow>
                      ) : null}
                    </div>
                  );
                })
              ) : (
                <p className="sub">{p2("sms") ? "When a phone with AxiHub is paired, its texts and calls can be read and answered here." : "Messages and calls are not available on this PC yet."}</p>
              )}
            </section>

            <section className="card" id="set-files" aria-labelledby="sh-files">
              <div className="card-h">
                <h2 id="sh-files">Files and links</h2>
              </div>
              {p2("files") && files ? (
                <>
                  <SRow title="Received files go to" stack>
                    <span className="well" style={{ maxWidth: 420 }}>
                      <Icon name="folder" size={18} />
                      <span title={files.receive_dir}>{files.receive_dir}</span>
                    </span>
                    <Btn
                      busy={busy === "dir"}
                      onClick={() =>
                        void run("dir", "Couldn’t change the folder", async () => {
                          const dir = await shell.pickFolder(files.receive_dir);
                          if (dir) store.setFileSettings(await api.update_file_settings({ receive_dir: dir }));
                        })
                      }
                    >
                      Change…
                    </Btn>
                    <Btn kind="quiet" onClick={() => void shell.openFolder(files.receive_dir).catch((err) => toast({ bad: true, icon: "warn", title: "Couldn’t open the folder", text: errorMessage(err) }))}>
                      Open
                    </Btn>
                  </SRow>
                  {p2("storage") ? <SharedFolders /> : null}
                  <SRow title="Ask before saving received files" desc="Off (the default): files from your own devices save straight away to the folder above. On: AxiHub asks each time." sw>
                    <Switch on={!files.auto_accept} label="Ask before saving received files" disabled={busy === "ask"} onChange={(v) => void run("ask", "Couldn’t change it", async () => store.setFileSettings(await api.update_file_settings({ auto_accept: !v })))} />
                  </SRow>
                  <SRow title="Open links as they arrive" desc="Off: a link waits in a notification until you click it." sw>
                    <Switch on={files.open_links} label="Open links as they arrive" disabled={busy === "links"} onChange={(v) => void run("links", "Couldn’t change it", async () => store.setFileSettings(await api.update_file_settings({ open_links: v })))} />
                  </SRow>
                </>
              ) : (
                <p className="sub">Files and links are not available on this PC yet.</p>
              )}
            </section>

            <section className="card" id="set-screen" aria-labelledby="sh-screen">
              <div className="card-h">
                <h2 id="sh-screen">Screen view</h2>
              </div>
              <SRow title="Screen tools" desc="The open-source tools that show and control Android screens. Downloaded once, about 11 MB.">
                <span className={`status${tools?.state === "failed" ? " bad" : ""}`}>
                  {tools?.state === "ready" ? <Icon name="check" size={16} /> : tools?.state === "failed" ? <Icon name="warn" size={16} /> : null}
                  {toolsLine}
                </span>
                {tools && tools.state !== "ready" && tools.state !== "fetching" && tools.state !== "checking" && tools.state !== "unsupported" ? (
                  <>
                    <Btn size="sm" busy={busy === "fetch"} onClick={() => void run("fetch", "The download didn’t start", () => screen.fetchTools())}>
                      {tools.state === "failed" ? "Try again" : "Get them"}
                    </Btn>
                    {/* For a computer that cannot download: the same release, as a file (its checksum is checked). */}
                    <Btn size="sm" kind="quiet" busy={busy === "toolsfile"} title="Install the screen tools from the release archive you downloaded elsewhere" onClick={() => void run("toolsfile", "They weren’t installed", async () => void (await shell.installScreenToolsFromFile()))}>
                      From a file…
                    </Btn>
                  </>
                ) : null}
              </SRow>
              <SRow title="Pointer to start with" desc="Touch: dragging scrolls, like a finger. Mouse: dragging selects text.">
                <Seg3
                  label="Pointer to start with"
                  value={defaults.mode}
                  onChange={(v) => {
                    setScreenDefaults({ mode: v as "touch" | "mouse" });
                    setDefaults(screenDefaults());
                  }}
                  options={[
                    { value: "touch", label: "Touch" },
                    { value: "mouse", label: "Mouse" },
                  ]}
                />
              </SRow>
              <SRow title="Play the device’s sound on this PC" desc="Needs Android 11 or newer." sw>
                <Switch
                  on={defaults.sound}
                  label="Play the device’s sound on this PC"
                  onChange={(v) => {
                    setScreenDefaults({ sound: v });
                    setDefaults(screenDefaults());
                  }}
                />
              </SRow>
              <SRow title="Keep the device’s own screen dark" desc="It stays dark while you use it from here and comes back when you stop." sw>
                <Switch
                  on={defaults.dark}
                  label="Keep the device’s own screen dark"
                  onChange={(v) => {
                    setScreenDefaults({ dark: v });
                    setDefaults(screenDefaults());
                  }}
                />
              </SRow>
              {snap ? (
                <>
                  <SRow title="Android connection" desc="Shared: AxiHub and your other Android tools see the same devices. Separate: AxiHub keeps its own, and a device on a cable works with one of them at a time.">
                    <Seg3
                      label="Android connection"
                      value={snap.settings.adb_server}
                      onChange={(v) => void run("adb", "Couldn’t change it", async () => screenStore.apply(await screen.updateSettings({ adb_server: v as "shared" | "own" })))}
                      options={[
                        { value: "shared", label: "Shared" },
                        { value: "own", label: "Separate" },
                      ]}
                    />
                  </SRow>
                  <SRow title="Start automatic clipboard by itself" desc="When a phone or tablet connects, start the helper that sends its copies here, without asking." sw>
                    <Switch on={snap.settings.worker_autostart} label="Start automatic clipboard by itself" disabled={busy === "worker"} onChange={(v) => void run("worker", "Couldn’t change it", async () => screenStore.apply(await screen.updateSettings({ worker_autostart: v })))} />
                  </SRow>
                </>
              ) : null}
            </section>

            <section className="card" id="set-net" aria-labelledby="sh-net">
              <div className="card-h">
                <h2 id="sh-net">Network</h2>
              </div>
              {health ? <NetHealth home={homeRow(health)} away={awayRow(health, settings.local_network_only)} onRule={() => {
                setDlg("fw");
                if (!rule) void shell.firewallRule().then(setRule, (err) => setRule(errorMessage(err)));
              }} /> : null}
              <SRow title="Only on my local network" desc="Your devices connect only on the same Wi-Fi. Away from home they can’t reach this PC, and nothing is passed through the internet." sw>
                <Switch
                  on={settings.local_network_only}
                  label="Only on my local network"
                  disabled={busy === "local"}
                  onChange={(v) =>
                    void run("local", "Couldn’t change it", async () => {
                      store.setSettings(await api.update_settings({ local_network_only: v }));
                      if (v) {
                        const away = desk.devices.filter((d) => d.path === "relay").map((d) => d.name);
                        toast({ icon: "wifi", title: "Local network only", text: away.length ? `${away.join(", ")} can’t reach this PC now.` : "Devices away from home can’t reach this PC now.", wrap: true, timeout: 4500 });
                      }
                    })
                  }
                />
              </SRow>
              {health ? (
                <details className="nhdet">
                  <summary>Details for a bug report</summary>
                  <dl>
                    {healthDetails(health, (t) => formatClock(t)).map(([k, v]) => (
                      <div key={k} style={{ display: "contents" }}>
                        <dt>{k}</dt>
                        <dd>{v}</dd>
                      </div>
                    ))}
                  </dl>
                </details>
              ) : null}
            </section>

            <section className="card" id="set-about" aria-labelledby="sh-about">
              <div className="card-h">
                <h2 id="sh-about">About</h2>
              </div>
              <SRow title={`AxiHub ${self.app_version}`} desc="Open source, no account, no server. Your devices talk to each other directly.">
                <Btn size="sm" onClick={() => setDlg("licences")}>
                  Licences
                </Btn>
                <Btn size="sm" icon="copy" onClick={() => void copyDiagnostics()}>
                  Copy diagnostics
                </Btn>
              </SRow>
              <SRow title="Activity" desc="What happened between your devices, and the full log for a bug report.">
                <Btn size="sm" icon="log" onClick={() => go({ view: "log" })}>
                  Open Activity
                </Btn>
              </SRow>
            </section>

            <section className="card card--danger" id="set-forget" aria-labelledby="sh-forget">
              <div className="card-h">
                <h2 id="sh-forget">Forget all devices</h2>
              </div>
              <p className="lead" style={{ margin: "0 0 12px", color: "var(--ink-2)" }}>
                This PC unpairs from your {others} other device{others === 1 ? "" : "s"}. You can pair them again later.
              </p>
              <Btn kind="dq" disabled={!others} onClick={() => setDlg("forget")}>
                Forget all devices…
              </Btn>
            </section>
          </div>
        </div>
      </div>
      <Dialog
        open={dlg === "clear"}
        title="Clear notification history on this PC?"
        onEscape={() => setDlg(null)}
        actions={
          <>
            <Btn data-autofocus onClick={() => setDlg(null)}>
              Cancel
            </Btn>
            <Btn
              kind="danger"
              busy={busy === "clear"}
              onClick={() =>
                void run("clear", "Couldn’t clear it", async () => {
                  await api.clear_notification_history(null);
                  setDlg(null);
                  toast({ icon: "check", title: "History cleared on this PC", timeout: 3500 });
                })
              }
            >
              Clear history
            </Btn>
          </>
        }
      >
        <p>Past notifications from all your devices are deleted from this PC. Notifications still showing on your devices stay, and each device keeps its own history.</p>
      </Dialog>
      <Dialog
        open={dlg === "forget"}
        title={`Forget all ${others} device${others === 1 ? "" : "s"}?`}
        onEscape={() => setDlg(null)}
        actions={
          <>
            <Btn data-autofocus onClick={() => setDlg(null)}>
              Cancel
            </Btn>
            <Btn
              kind="danger"
              busy={busy === "forgetall"}
              onClick={() =>
                void run("forgetall", "Couldn’t forget them all", async () => {
                  for (const d of paired) await api.unpair(d.id);
                  setDlg(null);
                  toast({ icon: "check", title: "Your desk holds only this PC now", timeout: 4000 });
                  go({ view: "home" });
                })
              }
            >
              Forget all
            </Btn>
          </>
        }
      >
        <p>This PC unpairs from {paired.map((d) => d.name).join(", ")}. They stop syncing with it straight away. To use them again, pair each one again.</p>
      </Dialog>
      <Dialog
        open={dlg === "fw"}
        title="Let your devices find this PC"
        onEscape={() => setDlg(null)}
        actions={
          <>
            <Btn onClick={() => setDlg(null)}>Close</Btn>
            <Btn
              kind="primary"
              icon="copy"
              disabled={!rule}
              onClick={() =>
                void navigator.clipboard.writeText(rule ?? "").then(
                  () => toast({ icon: "copy", title: "Rule copied", timeout: 2500 }),
                  (err) => toast({ bad: true, icon: "warn", title: "Couldn’t copy it", text: errorMessage(err) }),
                )
              }
            >
              Copy the rule
            </Btn>
          </>
        }
      >
        <p>Windows Firewall may be blocking AxiHub from being found on this network. An administrator can allow it with this rule. AxiHub never changes your firewall by itself.</p>
        <p className="fwrule">{rule ?? "…"}</p>
      </Dialog>
      {phones.map((d) => (
        <Dialog
          key={d.id}
          open={dlg === `sms:${d.id}`}
          title="Clear messages on this PC?"
          onEscape={() => setDlg(null)}
          actions={
            <>
              <Btn data-autofocus onClick={() => setDlg(null)}>
                Cancel
              </Btn>
              <Btn
                kind="danger"
                busy={busy === "clearsms"}
                onClick={() =>
                  void run("clearsms", "Couldn’t clear them", async () => {
                    await api.clear_sms_history(d.id);
                    setDlg(null);
                    toast({ icon: "check", title: "Messages cleared on this PC", timeout: 3000 });
                  })
                }
              >
                Clear messages
              </Btn>
            </>
          }
        >
          <p>This PC’s copy of {d.name}’s texts is deleted. They stay on the phone, and they come back the next time it connects.</p>
        </Dialog>
      ))}
      <Dialog open={dlg === "licences"} title="Open-source licences" onEscape={() => setDlg(null)} actions={<Btn kind="primary" onClick={() => setDlg(null)}>Close</Btn>}>
        <p>AxiHub is licensed under Apache 2.0. It includes scrcpy (Apache 2.0) for Android screens, iroh (MIT or Apache 2.0) for connections, and the Bricolage Grotesque typeface (SIL Open Font License 1.1).</p>
      </Dialog>
    </section>
  );
}

/** The call sound row's sentence (spec/phase3.md 7.6, 3.5). */
function soundLine(state: string, name: string, reason: string | null): string {
  switch (state) {
    case "ready":
      return "Ready: you talk through this PC over Bluetooth. During a call you can move the sound to the phone.";
    case "declined":
      return `Calls ring here, and you talk on ${name}. Set it up to talk through this PC.`;
    case "none":
      return `Call sound stays on the phone. ${reason ?? "This PC can’t carry a call’s sound."}`;
    case "loading":
      return "Checking…";
    default:
      return `Not set up yet: calls ring here, and you talk on ${name}. Windows needs two things, once.`;
  }
}

/** Settings › Network: finding devices on this network, and reaching them away from home (spec 7.2). */
function NetHealth({ home, away, onRule }: { home: HealthRow; away: HealthRow; onRule: () => void }) {
  const st = (r: HealthRow) => (
    <span className={`st${r.tone === "ok" ? " ok" : r.tone === "bad" ? " bad" : ""}`}>
      {r.tone === "ok" ? <Icon name="check" size={16} /> : r.tone === "bad" ? <Icon name="warn" size={16} /> : r.tone === "wait" ? <span className="spin" aria-hidden="true" /> : null}
      {r.text}
    </span>
  );
  return (
    <div className="nh" role="group" aria-label="Network health">
      <div className="nhrow">
        <span className="ic" aria-hidden="true">
          <Icon name="house" size={20} />
        </span>
        <div>
          <b>Finding your devices on this network</b>
          {st(home)}
        </div>
        {home.tone === "bad" ? (
          <Btn size="sm" onClick={onRule}>
            Show the firewall rule
          </Btn>
        ) : null}
      </div>
      {home.note ? <p className="fine">{home.note}</p> : null}
      <div className="nhrow">
        <span className="ic" aria-hidden="true">
          <Icon name="globe" size={20} />
        </span>
        <div>
          <b>Reaching your devices away from home</b>
          {st(away)}
        </div>
      </div>
      {away.note ? <p className="fine">{away.note}</p> : null}
    </div>
  );
}

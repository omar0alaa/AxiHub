/**
 * The call window's page (callwin.html, opened hidden by src-tauri/src/phase3/calls.rs and shown without taking
 * the keyboard when a call rings or is in progress). It follows every phone's calls (`calls_changed`), the call
 * sound on this PC (`call_audio_changed`), and acts through the shell: `call_control` and `call_route` take the
 * phone line when it carries the phone, the core otherwise. It reports its height so the window keeps its bottom
 * edge, and hides itself once a call's end has been said.
 */
import "../styles/fonts.css";
import "../styles/tokens.css";
import "../styles/desk.css";
import "../styles/app.css";
import "../styles/phase3.css";

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StrictMode, useCallback, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import type { CallInfo, DeviceId, PairedDevice, SimInfo } from "../api/contract";
import { TauriShell } from "../api/shell";
import { TauriHub } from "../api/tauri/TauriHub";
import { applyPrefs } from "../app/prefs";
import { callSoundState, canRouteSound, lineCallFor, mainCall } from "../lib/calls";
import { deskDeviceOf } from "../tabletop/deskDevice";
import { CallWindow } from "../views/calls/CallWindow";
import { useCallAudio } from "../views/calls/useCallAudio";

const api = new TauriHub();
const shell = new TauriShell();

function CallWindowApp() {
  const [paired, setPaired] = useState<PairedDevice[]>([]);
  const [calls, setCalls] = useState<Record<DeviceId, CallInfo[]>>({});
  const [sims, setSims] = useState<Record<DeviceId, SimInfo[]>>({});
  const [silenced, setSilenced] = useState<string[]>([]);
  const audio = useCallAudio(shell);

  // What every phone has in progress now (again each time the window is shown), then every change.
  const reload = useCallback(() => {
    void api
      .list_calls(null)
      .then((list) => {
        const by: Record<DeviceId, CallInfo[]> = {};
        for (const c of list) (by[c.source] ??= []).push(c);
        setCalls(by);
      })
      .catch(() => {});
    void api
      .list_paired()
      .then(setPaired)
      .catch(() => {});
    void invoke<string[]>("calls_silenced")
      .then(setSilenced)
      .catch(() => {});
  }, []);
  useEffect(() => {
    reload();
    const offs = [
      api.on("calls_changed", (e) => {
        setCalls((cur) => ({ ...cur, [e.source]: e.calls }));
        void invoke<string[]>("calls_silenced")
          .then(setSilenced)
          .catch(() => {});
      }),
      api.on("paired_changed", setPaired),
      listen("callwin_shown", reload),
    ];
    return () => offs.forEach((p) => void p.then((u) => u()));
  }, [reload]);

  const call = mainCall(Object.values(calls).flat());
  const source = call?.source ?? null;
  const device = paired.find((p) => p.id === source) ?? null;
  const phone = useMemo(() => (device ? deskDeviceOf(device, null) : null), [device]);
  useEffect(() => {
    if (!source || sims[source]) return;
    void api
      .list_sms_sims(source)
      .then((list) => setSims((s) => ({ ...s, [source]: list })))
      .catch(() => {});
  }, [source, sims]);

  const sound = callSoundState(audio, source ?? "", device?.name ?? "");
  const onHeight = useCallback((height: number) => void invoke("callwin_resize", { height }).catch(() => {}), []);
  return (
    <CallWindow
      window
      call={call}
      phone={phone}
      sims={source ? (sims[source] ?? []) : []}
      sound={sound}
      lineCall={lineCallFor(audio, sound.state === "ready" ? sound.phoneId : null, call?.number ?? null)}
      canRoute={canRouteSound(audio, sound)}
      silenced={!!call && silenced.includes(`${call.source}|${call.id}`)}
      onAction={async (c, action) => {
        await api.call_control(c.source, c.id, action);
        if (action === "silence") setSilenced((s) => [...s, `${c.source}|${c.id}`]);
      }}
      onRoute={(c, to) => api.call_route(c.source, c.id, to)}
      onOpen={(c) => void invoke("callwin_open_main", { device_id: c.source })}
      onSetup={(c) => {
        // "Not now" was chosen before: asking for the setup again lets the card show on the Calls paper.
        const undo = sound.state === "declined" ? shell.callAudioForget(c.source) : Promise.resolve();
        void undo.finally(() => void invoke("callwin_open_main", { device_id: c.source }));
      }}
      onHidden={() => void invoke("callwin_hide").catch(() => {})}
      onHeight={onHeight}
    />
  );
}

applyPrefs();
const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <CallWindowApp />
    </StrictMode>,
  );

/**
 * The call window over the page, with the mock backend only: a browser has no second window, so the card the app
 * shows in a small window of its own (callwin.html) lies at the bottom right of the page, as in the prototype.
 * While the page shows that phone's Calls paper the card steps aside (the banner there carries the call), except
 * while it rings.
 */
import { useMemo, useState } from "react";
import { BrowserShell } from "../../api/shell";
import type { CallInfo } from "../../api/contract";
import { useNav } from "../../app/nav";
import { canRouteSound, callSoundState, lineCallFor, mainCall } from "../../lib/calls";
import { useHub, useHubContext } from "../../state/hub";
import { useDesk } from "../../tabletop/useDesk";
import { openPaper, rememberedPaper } from "../device/DevicePage";
import { CallWindow } from "./CallWindow";
import { useCallAudio } from "./useCallAudio";

export function CallWindowLayer() {
  const { api, shell } = useHubContext();
  const { go, route } = useNav();
  const desk = useDesk();
  const calls = useHub((s) => s.calls);
  const sims = useHub((s) => s.sims);
  const audio = useCallAudio(shell);
  const [silenced, setSilenced] = useState<string[]>([]);
  const all = useMemo(() => Object.values(calls).flat(), [calls]);
  const call = mainCall(all);
  if (api.kind !== "mock") return null;
  const source = call?.source ?? null;
  const phone = source ? (desk.byId[source] ?? null) : null;
  const sound = callSoundState(audio, source ?? "", phone?.name ?? "");
  const lineCall = lineCallFor(audio, sound.state === "ready" ? sound.phoneId : null, call?.number ?? null);
  const onCalls = route.view === "device" && !!source && route.id === source && (route.paper ?? rememberedPaper(source)) === "calls";
  if (onCalls && call && call.state !== "ringing") return null;
  const open = (c: CallInfo) => openPaper(go, c.source, "calls");
  return (
    <CallWindow
      call={call}
      phone={phone}
      sims={source ? (sims[source] ?? []) : []}
      sound={sound}
      lineCall={lineCall}
      canRoute={canRouteSound(audio, sound)}
      silenced={!!call && silenced.includes(call.id)}
      onAction={async (c, a) => {
        if (a === "silence") setSilenced((s) => [...s, c.id]);
        await api.call_control(c.source, c.id, a);
      }}
      onRoute={async (c, to) => {
        // The preview's phone line: the call's sound moves where it is asked to.
        if (!(shell instanceof BrowserShell) || !audio || sound.state !== "ready") return;
        const line = { id: `line-${c.id}`, phone_id: sound.phoneId, status: "talking" as const, direction: c.direction, number: c.number, name: c.contact_name, audio: to, muted: !!c.muted };
        shell.setCallAudio({ ...audio, calls: { ...audio.calls, [sound.phoneId]: [line] } });
      }}
      onOpen={open}
      onSetup={(c) => {
        if (sound.state === "declined") void shell.callAudioForget(c.source);
        open(c);
      }}
      onHidden={() => {}}
    />
  );
}

/**
 * What plays on a device (spec/phase3.md 4): the Overview's card, and the strip under the device in a paper's
 * rail. Only while the device reports something: a device that reports media but plays nothing gets a slim card
 * with its volume, so it can still be turned down; one that never reported gets nothing.
 *
 * The position runs here between updates (`position_ms + (now - position_at) * rate` while playing); a seek is
 * sent when the knob is let go. Presses swap the icon at once and the next `media_changed` confirms.
 */
import { useEffect, useRef, useState } from "react";
import type { MediaAction, MediaSession, MediaState } from "../../../api/contract";
import { errorMessage } from "../../../api/contract";
import { formatDuration } from "../../../lib/format";
import { byLine, controlsOf, currentSession, levelFor, mediaCardKind, playedFraction, playPauseAction, positionAt, seekText, volumeFraction } from "../../../lib/media";
import { reducedMotion, springEl } from "../../../motion/spring";
import { useHub, useHubContext } from "../../../state/hub";
import type { DeskDevice } from "../../../tabletop/deskDevice";
import { Icon } from "../../../ui/icons";
import { Slider } from "../../../ui/Slider";
import { useToast } from "../../../ui/Toasts";
import "../../../styles/p3-media.css";

/** The picture of a session, once this computer has it (the core fetches it and says so with media_changed). */
function useArt(hash: string | null, updatedAt: number): string | null {
  const { api } = useHubContext();
  const [url, setUrl] = useState<{ hash: string; url: string } | null>(null);
  useEffect(() => {
    if (!hash) return;
    let off = false;
    void api
      .media_art_url(hash)
      .then((u) => {
        if (!off && u) setUrl({ hash, url: u });
      })
      .catch(() => {});
    return () => {
      off = true;
    };
  }, [api, hash, updatedAt]);
  return url && url.hash === hash ? url.url : null;
}

function Art({ hash, updatedAt, size }: { hash: string | null; updatedAt: number; size: number }) {
  const url = useArt(hash, updatedAt);
  return <span className="art" aria-hidden="true" style={{ width: size, height: size, backgroundImage: url ? `url("${url}")` : undefined, backgroundSize: "cover", backgroundPosition: "center" }} />;
}

/** The current time, ticking every second only while `on`. */
function useTick(on: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [on]);
  return now;
}

/** A press scales the button to .94 and springs back (bouncy). */
function press(el: HTMLElement | null) {
  if (!el || reducedMotion()) return;
  const s = springEl(el, { scale: 0.94 }, { preset: "bouncy" });
  s.jump({ scale: 0.94 });
  void s.to({ scale: 1 });
}

/** Commands to a device's media, with the failure said in a toast. */
function useMediaCommands(d: DeskDevice) {
  const { api } = useHubContext();
  const toast = useToast();
  const fail = (err: unknown) => toast({ bad: true, icon: "warn", title: `Couldn’t reach ${d.name}`, text: errorMessage(err) });
  return {
    command: (s: MediaSession, action: MediaAction, position: number | null = null) => void api.media_command(d.id, s.id, action, position === null ? null : Math.round(position)).catch(fail),
    volume: (level: number) => void api.set_media_volume(d.id, level).catch(fail),
  };
}

/** Play/Pause shown as the state it is going to, at once; the device's next state settles it. */
function useShownPlaying(s: MediaSession | null, updatedAt: number): [boolean, () => void] {
  const [flip, setFlip] = useState<{ at: number; playing: boolean } | null>(null);
  const playing = flip && flip.at === updatedAt ? flip.playing : s?.state === "playing";
  return [!!playing, () => setFlip({ at: updatedAt, playing: !playing })];
}

export function PlayingCard({ d }: { d: DeskDevice }) {
  const m = useHub((s) => s.media[d.id]);
  const kind = mediaCardKind(m, d.state === "online");
  if (kind === "none" || !m) return null;
  if (kind === "idle")
    return (
      <section className="card card--slim" aria-labelledby="c-me">
        <div className="card-h">
          <h2 id="c-me">Nothing playing</h2>
          <span className="meta">on {d.name}</span>
        </div>
        <div className="slimvol">
          <span>Media volume</span>
          <Volume d={d} m={m} />
        </div>
      </section>
    );
  return <Playing d={d} m={m} />;
}

function Playing({ d, m }: { d: DeskDevice; m: MediaState }) {
  const [chosen, setChosen] = useState<string | null>(null);
  const s = currentSession(m, chosen)!;
  const others = m.sessions.filter((x) => x.id !== s.id);
  const c = controlsOf(s);
  const cmd = useMediaCommands(d);
  const [playing, flipPlaying] = useShownPlaying(s, m.updated_at);
  const now = useTick(s.state === "playing");
  // A seek let go of shows where it went until the device reports it.
  const [seekTo, setSeekTo] = useState<{ at: number; pos: number } | null>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const reported = positionAt(s, now);
  const pos = drag ?? (seekTo && seekTo.at === m.updated_at ? seekTo.pos : reported);
  const dur = s.duration_ms;
  const playRef = useRef<HTMLButtonElement>(null);
  return (
    <section className="card media" aria-labelledby="c-me">
      <div className="card-h">
        <h2 id="c-me">Playing on {d.name}</h2>
      </div>
      <div className="mnow">
        <Art hash={s.art} updatedAt={m.updated_at} size={64} />
        <div className="mt">
          <b>{s.title || s.app_name}</b>
          {byLine(s) ? <span>{byLine(s)}</span> : null}
          <small>{s.app_name}</small>
        </div>
      </div>
      {dur ? (
        <div className="seek">
          <span className="tnum">{formatDuration(pos ?? 0)}</span>
          <Slider
            kind="seek"
            value={playedFraction(pos, dur)}
            label={`Position in ${s.title || s.app_name}`}
            valueText={seekText(pos, dur)}
            onChange={c.seek ? (f) => setDrag(f * dur) : undefined}
            onCommit={
              c.seek
                ? (f) => {
                    setDrag(null);
                    setSeekTo({ at: m.updated_at, pos: f * dur });
                    cmd.command(s, "seek", f * dur);
                  }
                : undefined
            }
          />
          <span className="tnum">{formatDuration(dur)}</span>
        </div>
      ) : null}
      <div className="mctl">
        {c.previous ? (
          <button className="ibtn" type="button" aria-label="Previous" title="Previous" onClick={(e) => (press(e.currentTarget), cmd.command(s, "previous"))}>
            <Icon name="prev" size={20} />
          </button>
        ) : null}
        {c.playPause ? (
          <button
            ref={playRef}
            className="playbtn"
            type="button"
            aria-label={playing ? "Pause" : "Play"}
            title={playing ? "Pause" : "Play"}
            onClick={() => {
              press(playRef.current);
              flipPlaying();
              cmd.command(s, playPauseAction({ actions: s.actions, state: playing ? "playing" : "paused" }));
            }}
          >
            <Icon name={playing ? "pause" : "play"} size={22} />
          </button>
        ) : null}
        {c.next ? (
          <button className="ibtn" type="button" aria-label="Next" title="Next" onClick={(e) => (press(e.currentTarget), cmd.command(s, "next"))}>
            <Icon name="next" size={20} />
          </button>
        ) : null}
        <Volume d={d} m={m} />
      </div>
      {others.length ? (
        <div className="msess">
          {others.map((o) => (
            <button key={o.id} className="msrow" type="button" onClick={() => setChosen(o.id)} aria-label={`Show ${o.title || o.app_name}, ${o.state === "playing" ? "playing" : "paused"}`}>
              <Art hash={o.art} updatedAt={m.updated_at} size={32} />
              <span className="ovt">
                <b>{o.title || o.app_name}</b>
                <span>{[o.artist, o.app_name].filter((x) => x.trim()).join(" · ")}</span>
              </span>
              <span className="mstate">{o.state === "playing" ? "Playing" : "Paused"}</span>
            </button>
          ))}
        </div>
      ) : null}
    </section>
  );
}

/** The device's media volume: a speaker (crossed when muted) and a slider in the device's own steps. */
function Volume({ d, m }: { d: DeskDevice; m: MediaState }) {
  const cmd = useMediaCommands(d);
  const [drag, setDrag] = useState<{ at: number; f: number } | null>(null);
  const last = useRef(0);
  const v = m.volume;
  if (!v) return null;
  const f = drag && drag.at === m.updated_at ? drag.f : volumeFraction(v);
  const send = (x: number, force: boolean) => {
    const t = Date.now();
    // While dragging, at most every 200 ms; the device answers with its new state.
    if (!force && t - last.current < 200) return;
    last.current = t;
    cmd.volume(levelFor(x, v));
  };
  return (
    <span className="vol">
      <Icon name={v.muted || v.level === 0 ? "voloff" : "vol"} size={18} />
      <Slider
        kind="vol"
        value={f}
        label={`${d.name}’s media volume`}
        valueText={`${Math.round(f * 100)}%`}
        onChange={(x) => {
          setDrag({ at: m.updated_at, f: x });
          send(x, false);
        }}
        onCommit={(x) => {
          setDrag({ at: m.updated_at, f: x });
          send(x, true);
        }}
      />
    </span>
  );
}

/** What plays, under the device in a paper's rail (4.3): one line and a Play/Pause button. */
export function RailMini({ d }: { d: DeskDevice }) {
  const m = useHub((s) => s.media[d.id]);
  const s = m && d.state === "online" ? currentSession(m, null) : null;
  const cmd = useMediaCommands(d);
  const [playing, flipPlaying] = useShownPlaying(s, m?.updated_at ?? 0);
  if (!s || !m) return null;
  return (
    <div className="rmini">
      <Art hash={s.art} updatedAt={m.updated_at} size={40} />
      <span className="ovt">
        <b>{s.title || s.app_name}</b>
        <span>{s.artist || s.app_name}</span>
      </span>
      {controlsOf(s).playPause ? (
        <button
          className="ibtn"
          type="button"
          aria-label={`${playing ? "Pause" : "Play"} on ${d.name}`}
          title={playing ? "Pause" : "Play"}
          onClick={(e) => {
            press(e.currentTarget);
            flipPlaying();
            cmd.command(s, playPauseAction({ actions: s.actions, state: playing ? "playing" : "paused" }));
          }}
        >
          <Icon name={playing ? "pause" : "play"} size={18} />
        </button>
      ) : null}
    </div>
  );
}

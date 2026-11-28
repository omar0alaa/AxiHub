/**
 * What plays on a device (spec/phase3.md 4), as the cards show it. Plain functions, tested without a UI: the
 * position a viewer advances by itself between updates, the words of the seek bar, the volume as a fraction
 * and back, and which controls a session allows.
 */
import type { MediaAction, MediaSession, MediaState, MediaVolume } from "../api/contract";
import { formatDuration } from "./format";

/**
 * Where a session is now: `position_ms` at `position_at`, advanced by `rate` while it plays (contract 10), and
 * kept inside its length. Null when the source does not say.
 */
export function positionAt(s: Pick<MediaSession, "position_ms" | "position_at" | "rate" | "state" | "duration_ms">, now: number): number | null {
  if (s.position_ms === null) return null;
  const moved = s.state === "playing" && s.position_at > 0 ? Math.max(0, now - s.position_at) * (s.rate || 1) : 0;
  const p = s.position_ms + moved;
  return Math.max(0, s.duration_ms ? Math.min(s.duration_ms, p) : p);
}

/** The played part of the seek bar, 0 to 1 (0 without a length). */
export function playedFraction(position: number | null, duration: number | null): number {
  if (position === null || !duration) return 0;
  return Math.max(0, Math.min(1, position / duration));
}

/** "1:13 of 3:45", the seek bar's words for screen readers. */
export function seekText(position: number | null, duration: number | null): string {
  if (position === null) return duration ? `Length ${formatDuration(duration)}` : "No position";
  return duration ? `${formatDuration(position)} of ${formatDuration(duration)}` : formatDuration(position);
}

/** The device's media volume as a fraction (0 when muted is still the level: the icon says muted). */
export function volumeFraction(v: MediaVolume | null): number {
  if (!v || v.max <= 0) return 0;
  return Math.max(0, Math.min(1, v.level / v.max));
}

/** A fraction of the slider as the device's own level (its steps: 15 on a phone, 100 on a PC). */
export function levelFor(f: number, v: MediaVolume): number {
  return Math.max(0, Math.min(v.max, Math.round(f * v.max)));
}

export interface Controls {
  previous: boolean;
  playPause: boolean;
  next: boolean;
  seek: boolean;
}

/** Which controls a session shows: each only when it accepts the command (`actions`). */
export function controlsOf(s: Pick<MediaSession, "actions">): Controls {
  const has = (a: MediaAction) => s.actions.includes(a);
  return { previous: has("previous"), playPause: has("toggle") || has("play") || has("pause"), next: has("next"), seek: has("seek") };
}

/** The command for the Play/Pause button: toggle when the session takes it, else what the state calls for. */
export function playPauseAction(s: Pick<MediaSession, "actions" | "state">): MediaAction {
  if (s.actions.includes("toggle")) return "toggle";
  return s.state === "playing" ? "pause" : "play";
}

/** The session shown large: the one the user chose while it still exists, else the device's current one. */
export function currentSession(m: MediaState | undefined, chosen: string | null): MediaSession | null {
  if (!m?.sessions.length) return null;
  return m.sessions.find((s) => s.id === chosen) ?? m.sessions[0]!;
}

/** "The Paper Lanterns · Harbour Lights", or whichever of the two is there. */
export function byLine(s: Pick<MediaSession, "artist" | "album">): string {
  return [s.artist, s.album].filter((x) => x.trim()).join(" · ");
}

/** What the card says about a device's media: nothing (never reported, or asleep), nothing playing, or playing. */
export function mediaCardKind(m: MediaState | undefined, online: boolean): "none" | "idle" | "playing" {
  if (!m || !online) return "none";
  if (m.sessions.length) return "playing";
  return m.volume ? "idle" : "none";
}

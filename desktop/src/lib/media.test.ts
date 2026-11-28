import { describe, expect, it } from "vitest";
import type { MediaSession, MediaState, NotificationItem } from "../api/contract";
import { deskItems, deskItemWords, newWords } from "./desk3";
import { byLine, controlsOf, currentSession, levelFor, mediaCardKind, playedFraction, playPauseAction, positionAt, seekText, volumeFraction } from "./media";

function session(over: Partial<MediaSession> = {}): MediaSession {
  return {
    id: "s1",
    app_id: "com.spotify.music",
    app_name: "Spotify",
    title: "Slow Tide",
    artist: "The Paper Lanterns",
    album: "Harbour Lights",
    duration_ms: 225_000,
    position_ms: 72_000,
    position_at: 1_000,
    rate: 1,
    state: "playing",
    art: null,
    actions: ["play", "pause", "toggle", "next", "previous", "seek"],
    ...over,
  };
}

describe("what plays", () => {
  it("advances the position by the rate while playing, and only then", () => {
    expect(positionAt(session(), 3_000)).toBe(74_000);
    expect(positionAt(session({ rate: 2 }), 3_000)).toBe(76_000);
    expect(positionAt(session({ state: "paused" }), 60_000)).toBe(72_000);
    // Never past the end, never before the start, and unknown stays unknown.
    expect(positionAt(session({ position_ms: 224_000 }), 60_000)).toBe(225_000);
    expect(positionAt(session({ position_ms: null }), 3_000)).toBeNull();
    expect(positionAt(session({ position_at: 5_000 }), 3_000)).toBe(72_000);
  });

  it("says where the seek bar is", () => {
    expect(seekText(73_000, 225_000)).toBe("1:13 of 3:45");
    expect(seekText(null, 225_000)).toBe("Length 3:45");
    expect(seekText(1_450_000, null)).toBe("24:10");
    expect(playedFraction(72_000, 225_000)).toBeCloseTo(0.32);
    expect(playedFraction(5, null)).toBe(0);
  });

  it("turns the volume into a fraction and back in the device's own steps", () => {
    const v = { level: 9, max: 15, muted: false };
    expect(volumeFraction(v)).toBeCloseTo(0.6);
    expect(levelFor(0.6, v)).toBe(9);
    expect(levelFor(1.4, v)).toBe(15);
    expect(levelFor(-1, v)).toBe(0);
    expect(volumeFraction(null)).toBe(0);
    expect(volumeFraction({ level: 3, max: 0, muted: false })).toBe(0);
  });

  it("shows only the controls a session accepts", () => {
    expect(controlsOf(session())).toEqual({ previous: true, playPause: true, next: true, seek: true });
    expect(controlsOf(session({ actions: ["pause"] }))).toEqual({ previous: false, playPause: true, next: false, seek: false });
    expect(playPauseAction(session())).toBe("toggle");
    expect(playPauseAction(session({ actions: ["play", "pause"], state: "playing" }))).toBe("pause");
    expect(playPauseAction(session({ actions: ["play"], state: "paused" }))).toBe("play");
  });

  it("picks the large session and words its card", () => {
    const m: MediaState = { source: "p", sessions: [session(), session({ id: "s2", title: "Episode 112" })], volume: { level: 9, max: 15, muted: false }, updated_at: 0 };
    expect(currentSession(m, null)?.id).toBe("s1");
    expect(currentSession(m, "s2")?.id).toBe("s2");
    expect(currentSession(m, "gone")?.id).toBe("s1");
    expect(currentSession(undefined, null)).toBeNull();
    expect(byLine(session())).toBe("The Paper Lanterns · Harbour Lights");
    expect(byLine(session({ album: "" }))).toBe("The Paper Lanterns");
    expect(mediaCardKind(m, true)).toBe("playing");
    expect(mediaCardKind(m, false)).toBe("none");
    expect(mediaCardKind({ ...m, sessions: [] }, true)).toBe("idle");
    expect(mediaCardKind({ ...m, sessions: [], volume: null }, true)).toBe("none");
    expect(mediaCardKind(undefined, true)).toBe("none");
  });
});

describe("texts on the desk", () => {
  const note = (key: string, time: number): NotificationItem => ({ source: "p", key, seq: 1, app_id: "com.whatsapp", app_name: "WhatsApp", title: "Sam", text: "Fish at 8?", time, icon: null, actions: [], state: "active", dismissed_at: null });
  const text = { thread: "t1", who: "Maya Okafor", initials: "MO", text: "Are you still bringing the salad?", time: 2_000 };

  it("lies newest first with the notifications, a text worded as a message", () => {
    const items = deskItems([text], [note("a", 1_000), note("b", 3_000)]);
    expect(items.map((i) => i.key)).toEqual(["b", "t:t1", "a"]);
    expect(deskItemWords(items[1]!)).toEqual({ title: "Maya Okafor", text: "Are you still bringing the salad?", app: "Message" });
    expect(deskItemWords(items[0]!).app).toBe("WhatsApp");
  });

  it("counts messages before notifications in the desk's sentence", () => {
    expect(newWords(1, 3)).toBe("1 new message and 3 new notifications");
    expect(newWords(2, 0)).toBe("2 new messages");
    expect(newWords(0, 1)).toBe("1 new notification");
    expect(newWords(0, 0)).toBe("");
  });
});

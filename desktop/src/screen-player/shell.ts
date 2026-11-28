// The shell commands behind live screens (src-tauri/src/screen/live.rs), as plain functions.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { InputMode, StreamView } from "./wire";

export type LiveProfile = "full" | "preview";

export type LiveOptions = {
  input_mode?: InputMode;
  turn_screen_off?: boolean;
  /** Override the profile: longest side in pixels (0 = the device's own size). */
  max_size?: number;
  /** Frame-rate cap (0 = none). */
  max_fps?: number;
  video_bit_rate?: number;
  /** Wake the device's screen at start. Default: yes for "full", no for "preview". */
  power_on?: boolean;
  /** Turn the device's screen off when the stream stops (for a device that was asleep). */
  power_off_on_close?: boolean;
  /** Forward the device's sound (Android 11+). Off by default; play it with the player's
   * `audio` option and `enableAudio()`. One capture of a device's sound at a time: a pop-out
   * viewer window with sound competes for it. */
  audio?: boolean;
  /** Debug builds, `adb:<serial>` ids only: the adb server port of the fake device. */
  debug_adb_port?: number;
};

export type LiveStart = { url: string; stream: StreamView };

/** Starts the device's live screen in a profile (or joins the one already running) and returns
 * the URL for a `ScreenPlayer`. `deviceId` is a paired device's id; in debug builds also
 * `adb:<serial>`. Rejects with `{ kind, message }` like the other screen commands. */
export function startLiveScreen(deviceId: string, profile: LiveProfile, options?: LiveOptions): Promise<LiveStart> {
  return invoke<LiveStart>("screen_live_start", { device_id: deviceId, profile, options: options ?? null });
}

export function stopLiveScreen(streamId: string): Promise<void> {
  return invoke("screen_live_stop", { stream_id: streamId });
}

export function listLiveScreens(): Promise<StreamView[]> {
  return invoke<StreamView[]>("screen_live_list");
}

/** The whole list after every change (started, ready, size, input mode, viewers, ended). */
export function onLiveScreensChanged(fn: (streams: StreamView[]) => void): Promise<UnlistenFn> {
  return listen<StreamView[]>("screen_live_changed", (e) => fn(e.payload));
}

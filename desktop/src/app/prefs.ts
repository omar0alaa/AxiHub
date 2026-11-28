/**
 * This window's own preferences (not the core's): the theme and reduced motion. Kept in the web view's
 * storage and applied to <html> as data-theme and data-motion, which the stylesheets and the motion kit read.
 */
import { useSyncExternalStore } from "react";

export type ThemePref = "system" | "light" | "dark";
export type MotionPref = "system" | "reduced";

const listeners = new Set<() => void>();

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function write(key: string, v: string) {
  try {
    localStorage.setItem(key, v);
  } catch {
    // Not kept beyond this run.
  }
}

export function themePref(): ThemePref {
  const v = read("axihub.theme");
  return v === "light" || v === "dark" ? v : "system";
}
export function motionPref(): MotionPref {
  return read("axihub.motion") === "reduced" ? "reduced" : "system";
}

export function applyPrefs() {
  const t = themePref();
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
  if (motionPref() === "reduced") document.documentElement.dataset.motion = "reduced";
  else delete document.documentElement.dataset.motion;
}

export function setTheme(t: ThemePref) {
  write("axihub.theme", t);
  applyPrefs();
  for (const l of [...listeners]) l();
}
export function setMotion(m: MotionPref) {
  write("axihub.motion", m);
  applyPrefs();
  for (const l of [...listeners]) l();
}

function snapshot() {
  return `${themePref()}|${motionPref()}`;
}

export function usePrefs(): { theme: ThemePref; motion: MotionPref } {
  const s = useSyncExternalStore(
    (fn) => {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    snapshot,
  );
  const [theme, motion] = s.split("|") as [ThemePref, MotionPref];
  return { theme, motion };
}

/**
 * App tiles: the colour and letter a notification's app is shown with on a face, a slip or a chip. Known
 * apps get their own colours; any other app gets a steady colour from its id, so the same app always looks
 * the same. When the notification carries an icon, the tile shows it instead of the letter.
 */

export interface AppTile {
  bg: string;
  fg: string;
  mono: string;
}

const KNOWN: Record<string, AppTile> = {
  "com.whatsapp": { bg: "#25D366", fg: "#04331A", mono: "W" },
  "com.whatsapp.w4b": { bg: "#25D366", fg: "#04331A", mono: "W" },
  "com.google.android.apps.messaging": { bg: "#3D7BF7", fg: "#FFFFFF", mono: "M" },
  "com.samsung.android.messaging": { bg: "#3D7BF7", fg: "#FFFFFF", mono: "M" },
  "com.google.android.gm": { bg: "#EA4335", fg: "#FFFFFF", mono: "G" },
  "com.google.android.calendar": { bg: "#FFFFFF", fg: "#1A73E8", mono: "C" },
  "com.google.android.dialer": { bg: "#0F9D58", fg: "#FFFFFF", mono: "P" },
  "com.android.dialer": { bg: "#0F9D58", fg: "#FFFFFF", mono: "P" },
  "com.slack": { bg: "#4A154B", fg: "#FFFFFF", mono: "S" },
  "com.spotify.music": { bg: "#1ED760", fg: "#0B0B0B", mono: "S" },
  "org.telegram.messenger": { bg: "#2AABEE", fg: "#FFFFFF", mono: "T" },
  "com.google.android.youtube": { bg: "#FF0033", fg: "#FFFFFF", mono: "Y" },
  "com.instagram.android": { bg: "#D62976", fg: "#FFFFFF", mono: "I" },
  "com.github.android": { bg: "#1F2328", fg: "#FFFFFF", mono: "GH" },
  "com.dhl.exp.dhlmobile": { bg: "#FFCC00", fg: "#D40511", mono: "D" },
  "com.huawei.appmarket": { bg: "#CF0A2C", fg: "#FFFFFF", mono: "A" },
  "com.amazon.kindle": { bg: "#1A1A1A", fg: "#FFFFFF", mono: "K" },
};

/** Muted, distinct colours for apps AxiHub does not know. Text is white on every one (at least 4.5:1). */
const PALETTE: [string, string][] = [
  ["#4C5BD4", "#FFFFFF"],
  ["#2F7D6D", "#FFFFFF"],
  ["#A2462F", "#FFFFFF"],
  ["#6B4FA0", "#FFFFFF"],
  ["#3B6E9A", "#FFFFFF"],
  ["#8A5A12", "#FFFFFF"],
  ["#4F6B2C", "#FFFFFF"],
  ["#9A3B66", "#FFFFFF"],
];

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

export function appTile(appId: string, appName: string): AppTile {
  const known = KNOWN[appId];
  if (known) return known;
  const [bg, fg] = PALETTE[hash(appId || appName) % PALETTE.length]!;
  const letter = (appName.trim()[0] ?? "?").toUpperCase();
  return { bg, fg, mono: letter };
}

/**
 * Copy diagnostics (desktop-more.md "Copy diagnostics"): versions, connection states and errors, for a bug
 * report. Never message text, file names or clipboard contents: quoted strings and paths in log lines are
 * replaced, and only warnings and errors are included.
 */
import type { LogEntry, PairedDevice, SelfInfo } from "../api/contract";
import type { ScreenSnapshot } from "../api/screen";

function scrub(message: string): string {
  return message
    .replace(/"[^"]*"/g, '"…"')
    .replace(/'[^']*'/g, "'…'")
    .replace(/[A-Za-z]:\\[^\s,;)]+/g, "<path>")
    .replace(/(?:\/[\w.-]+){2,}/g, "<path>");
}

export function diagnostics(self: SelfInfo | null, paired: readonly PairedDevice[], screen: ScreenSnapshot | null, logs: readonly LogEntry[], hubKind: string): string {
  const lines: string[] = [];
  lines.push(`AxiHub ${self?.app_version ?? "?"} (${hubKind === "mock" ? "mock backend" : "core"}) on ${self?.platform ?? navigator.platform}`);
  lines.push(`This device: ${self?.device_type ?? "?"}, capabilities ${self?.capabilities.map((c) => `${c.id}[${c.roles.join("+")}]`).join(" ") ?? "?"}`);
  lines.push(`Web view: ${navigator.userAgent}`);
  lines.push("");
  lines.push(`Paired devices: ${paired.length}`);
  paired.forEach((d, i) => {
    lines.push(
      `  #${i + 1} ${d.device_type}/${d.platform ?? "?"}: ${d.state}${d.path ? ` via ${d.path}` : ""}${d.rtt_ms !== null ? ` ${Math.round(d.rtt_ms)} ms` : ""}, caps ${d.capabilities.map((c) => c.id).join(" ") || "none"}${d.disabled_capabilities.length ? `, off: ${d.disabled_capabilities.join(" ")}` : ""}`,
    );
  });
  if (screen) {
    lines.push("");
    lines.push(`Screen tools: ${screen.tools.state}${screen.tools.state === "ready" ? ` ${screen.tools.version}` : ""}`);
    lines.push(`adb: ${screen.adb.state}${"port" in screen.adb ? ` on ${screen.adb.port}` : ""}${screen.adb.state === "running" ? (screen.adb.shared ? " (shared)" : " (own)") : ""}`);
    paired.forEach((d, i) => {
      const s = screen.devices[d.id];
      if (s) lines.push(`  #${i + 1} readiness ${s.readiness.state}${s.connection ? ` by ${s.connection}` : ""}${s.facts?.android_version ? `, Android ${s.facts.android_version}` : ""}${s.facts?.harmony ? ", HarmonyOS" : ""}`);
    });
  }
  const problems = logs.filter((l) => l.level === "warn" || l.level === "error").slice(-40);
  lines.push("");
  lines.push(`Recent warnings and errors: ${problems.length}`);
  for (const l of problems) lines.push(`  ${new Date(l.time).toISOString()} ${l.level} ${scrub(l.message)}`);
  return lines.join("\n");
}

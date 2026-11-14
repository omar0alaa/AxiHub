import { formatCountdown, formatPairingCode } from "../../lib/format";

/** The six-digit confirmation code, large, read as two groups of three. */
export function PairingCode({ code, size = "lg" }: { code: string; size?: "lg" | "md" }) {
  const formatted = formatPairingCode(code);
  return (
    <p className={`pair-code pair-code--${size} num selectable`} aria-label={`Code ${code.split("").join(" ")}`}>
      {formatted.split(" ").map((group, i) => (
        <span key={i} className="pair-code__group">
          {group}
        </span>
      ))}
    </p>
  );
}

/** "Expires in 1:12", counted down to the session's own `expires_at`. */
export function SessionCountdown({ expiresAt, now }: { expiresAt: number; now: number }) {
  const left = expiresAt - now;
  return (
    <span className="countdown num" data-urgent={left < 20_000 || undefined}>
      Expires in {formatCountdown(left)}
    </span>
  );
}

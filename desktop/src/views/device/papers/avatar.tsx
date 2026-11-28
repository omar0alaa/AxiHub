/** A person (spec/phase3.md 9): initials on paper-3, or a person glyph for a number without a name. */
import { Icon } from "../../../ui/icons";

export function Avatar({ initials, className = "" }: { initials: string; className?: string }) {
  return initials ? (
    <span className={`av${className ? ` ${className}` : ""}`} aria-hidden="true">
      {initials}
    </span>
  ) : (
    <span className={`av av--anon${className ? ` ${className}` : ""}`} aria-hidden="true">
      <Icon name="person" size={18} />
    </span>
  );
}

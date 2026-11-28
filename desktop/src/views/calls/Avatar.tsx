/** A person's round avatar (spec/phase3.md 9): initials on paper, a person glyph for a number without a name. */
import { initialsOf } from "../../tabletop/deskDevice";
import { Icon } from "../../ui/icons";

export function Avatar({ name, className }: { name: string | null | undefined; className?: string }) {
  const i = initialsOf(name);
  return i ? (
    <span className={`av${className ? ` ${className}` : ""}`} aria-hidden="true">
      {i}
    </span>
  ) : (
    <span className={`av av--anon${className ? ` ${className}` : ""}`} aria-hidden="true">
      <Icon name="person" size={18} />
    </span>
  );
}

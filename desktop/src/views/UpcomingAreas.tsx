import { Bell, ClipboardCopy, FolderUp, MessageSquareText, Music2, ScreenShare, type LucideIcon } from "lucide-react";
import type { AreaTarget, FeatureArea, FeatureAreaId } from "../lib/featureAreas";
import { ICON_STROKE } from "../ui/primitives";
import { Section } from "../ui/Section";

const AREA_ICONS: Partial<Record<FeatureAreaId, LucideIcon>> = {
  clipboard: ClipboardCopy,
  notifications: Bell,
  files: FolderUp,
  screen: ScreenShare,
  media: Music2,
  messages: MessageSquareText,
};

/**
 * The feature areas planned for this device that cannot be used yet, listed as plain text. No
 * controls: nothing here works yet, and nothing pretends to. Each line becomes a real part of the
 * device page once its UI is built and this device's hub implements it.
 */
export function UpcomingAreas({ areas, target }: { areas: FeatureArea[]; target: AreaTarget }) {
  if (areas.length === 0) return null;
  return (
    <Section title="Not available yet">
      <p className="note">Planned for this device. Each one gets its own place on this page once this computer&rsquo;s hub supports it.</p>
      <ul className="upcoming">
        {areas.map((area) => {
          const Icon = AREA_ICONS[area.id];
          return (
            <li key={area.id} className="upcoming__item">
              {Icon ? <Icon className="upcoming__icon" strokeWidth={ICON_STROKE} aria-hidden="true" /> : null}
              <span className="upcoming__title">{area.title}</span>
              <span className="upcoming__summary">{area.summary(target)}</span>
              <span className="upcoming__phase num">Phase {area.phase}</span>
            </li>
          );
        })}
      </ul>
    </Section>
  );
}

import { useSyncExternalStore } from "react";

/** Breakpoints shared with app.css. Keep the two in step. */
export const NARROW_QUERY = "(max-width: 599px)";
export const COMPACT_QUERY = "(min-width: 600px) and (max-width: 879px)";

export function useMediaQuery(query: string): boolean {
  return useSyncExternalStore(
    (onChange) => {
      const mql = window.matchMedia(query);
      mql.addEventListener("change", onChange);
      return () => mql.removeEventListener("change", onChange);
    },
    () => window.matchMedia(query).matches,
    () => false,
  );
}

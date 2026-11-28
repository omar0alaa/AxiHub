/** Phase 3 review states for what plays, the desk and the Overview (?p3=...), with the mock backend. */
import type { ReviewContext } from "./context";

/** Scrolls the device page's column so a card is in view, as the prototype's review states do. */
function scrollSheetTo(ctx: ReviewContext, selector: string, above = 16) {
  ctx.after(500, () => {
    const sheet = document.querySelector<HTMLElement>(".pagehost .sheet");
    const card = sheet?.querySelector<HTMLElement>(selector)?.closest<HTMLElement>(".card");
    if (sheet && card) sheet.scrollTop = Math.max(0, card.offsetTop - above);
  });
}

export function review(state: string, ctx: ReviewContext): boolean {
  const p3 = ctx.api.phase3;
  switch (state) {
    case "overview":
      ctx.go({ view: "device", id: ctx.phone, paper: "overview" });
      return true;
    case "overview-clip":
      ctx.go({ view: "device", id: ctx.phone, paper: "overview" });
      scrollSheetTo(ctx, "#c-c");
      return true;
    case "media-one":
      p3?.onlyCurrentSession(ctx.phone);
      ctx.go({ view: "device", id: ctx.phone, paper: "overview" });
      scrollSheetTo(ctx, ".media", 120);
      return true;
    case "media-none":
      p3?.stopMedia(ctx.phone);
      ctx.go({ view: "device", id: ctx.phone, paper: "overview" });
      scrollSheetTo(ctx, ".card--slim h2", 200);
      return true;
    case "media-desk":
      ctx.go({ view: "home" });
      return true;
    case "msg-desk":
      // A text has just arrived: it lies on top of the phone's slip.
      ctx.go({ view: "home" });
      ctx.after(400, () => p3?.simulateIncomingText("Are you still bringing the salad? We’re 8 now, not 7."));
      return true;
    case "paper-live":
      ctx.go({ view: "device", id: ctx.phone, paper: "messages" });
      return true;
    default:
      return false;
  }
}

/** Phase 3 review states for Messages (?p3=..., the prototype's names), with the mock backend. */
import type { ReviewContext } from "./context";

/** Types into a React-controlled field as a person would (the value setter, then an input event). */
export function typeInto(el: HTMLInputElement | HTMLTextAreaElement | null, text: string): void {
  if (!el) return;
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(el, text);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

export function review(state: string, ctx: ReviewContext): boolean {
  const p3 = ctx.api.phase3;
  if (!p3) return false;
  const messages = (thread?: string, extra: { compose?: boolean } = {}) => ctx.go({ view: "device", id: ctx.phone, paper: "messages", thread, ...extra });
  switch (state) {
    case "messages":
      messages("t-maya");
      return true;
    case "messages-list":
      // One pane at a time: the list (the paper is narrow, or the conversation's back arrow was used).
      messages();
      ctx.after(600, () => document.querySelector<HTMLButtonElement>(".msgs .mback")?.click());
      return true;
    case "messages-search":
      messages("t-maya");
      ctx.after(500, () => typeInto(document.querySelector<HTMLInputElement>(".msgs .search .field"), "dinner"));
      return true;
    case "messages-new":
      messages(undefined, { compose: true });
      ctx.after(500, () => {
        typeInto(document.querySelector<HTMLInputElement>(".msgs [data-newto]"), "da");
        [...document.querySelectorAll<HTMLButtonElement>(".msgs .newsim button")].find((b) => b.textContent?.includes("Work"))?.click();
      });
      return true;
    case "messages-offline":
      ctx.after(0, () => ctx.api.toggleOnline(ctx.phone));
      messages("t-maya");
      return true;
    case "messages-import":
      p3.simulateImport(true);
      messages("t-maya");
      return true;
    case "messages-mms":
      messages("t-mum");
      return true;
    case "messages-code":
      messages("t-bank");
      return true;
    case "msg-toast":
    case "msg-toast-reply":
      ctx.go({ view: "home" });
      ctx.after(400, () => p3.simulateIncomingText("Are you still bringing the salad? We’re 8 now, not 7."));
      if (state === "msg-toast-reply")
        ctx.after(900, () => {
          document.querySelector<HTMLButtonElement>(".toast--msg .tacts .btn--sunk")?.click();
          ctx.after(80, () => typeInto(document.querySelector<HTMLInputElement>(".toast--msg .treply .field"), "On my way, ten minutes"));
        });
      return true;
    case "overview-cards":
      ctx.go({ view: "device", id: ctx.phone, paper: "overview" });
      ctx.after(700, () => {
        const sheet = document.querySelector<HTMLElement>(".pagehost .sheet");
        const card = sheet?.querySelector("#c-sms")?.closest<HTMLElement>(".card");
        if (sheet && card) sheet.scrollTop = card.offsetTop - 16;
      });
      return true;
    default:
      return false;
  }
}

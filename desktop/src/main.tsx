import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/desk.css";
import "./styles/app.css";
import "./styles/more.css";
import "./styles/phase3.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { MockScreen } from "./api/mock/MockScreen";
import { TauriScreen, type ScreenApi } from "./api/screen";
import { chooseBackend, inTauriShell } from "./api/select";
import { BrowserShell, chooseShell } from "./api/shell";
import { App } from "./app/App";
import { applyPrefs } from "./app/prefs";
import { applyReviewTheme, reviewMockOptions, reviewScreenScenario, runReview } from "./app/review";
import { LiveProvider } from "./live/context";
import { LiveStore } from "./live/liveStore";
import { basicSource, mockSource, realSource } from "./live/players";
import { InPagePopouts, nativePopouts } from "./live/popouts";
import { HubProvider } from "./state/hub";
import { ScreenStore } from "./state/screenStore";
import { HubStore } from "./state/store";

async function boot() {
  applyPrefs();
  const mockOptions = reviewMockOptions();
  const { api, fallbackReason } = await chooseBackend(undefined, mockOptions);
  const store = new HubStore(api);
  const shell = chooseShell();
  // Android screens follow the hub: simulated with the mock, the shell's own otherwise.
  const mockScreen = api.kind === "mock" ? new MockScreen(api, reviewScreenScenario()) : null;
  const screen: ScreenApi = mockScreen ?? new TauriScreen();
  const screenStore = new ScreenStore(screen);
  // Live screens: the shell's streams with the real hub, a simulated screen with the mock. Pop-outs are
  // separate windows in the app, and drawn over the page in a browser preview.
  const native = inTauriShell();
  const inPage = native ? null : new InPagePopouts();
  // Basic view (the screen without debugging) goes through the core; its sessions land in the store.
  const basic = basicSource(api, (s) => store.trackScreen(s));
  const live = new LiveStore(api.kind === "mock" ? mockSource : realSource, native ? nativePopouts : inPage, basic);
  applyReviewTheme();
  void store.start().then(() => {
    if (api.kind === "mock") window.setTimeout(() => runReview(api, mockScreen, live, inPage, shell instanceof BrowserShell ? shell : null), 50);
  });
  void screenStore.start();
  window.addEventListener("beforeunload", () => live.closeAll());

  const root = document.getElementById("root");
  if (!root) throw new Error("No #root element");
  createRoot(root).render(
    <StrictMode>
      <HubProvider value={{ store, api, fallbackReason, shell, screen, screenStore }}>
        <LiveProvider live={live} inPage={inPage}>
          <App />
        </LiveProvider>
      </HubProvider>
    </StrictMode>,
  );
}

void boot();

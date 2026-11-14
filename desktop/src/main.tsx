import "@fontsource-variable/hanken-grotesk";
import "@fontsource-variable/jetbrains-mono";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/app.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { MockScreen } from "./api/mock/MockScreen";
import { TauriScreen, type ScreenApi } from "./api/screen";
import { chooseBackend } from "./api/select";
import { chooseShell } from "./api/shell";
import { App } from "./app/App";
import { applyReviewTheme, reviewMockOptions, reviewScreenScenario, runReviewScenario } from "./app/review";
import { HubProvider } from "./state/hub";
import { ScreenStore } from "./state/screenStore";
import { HubStore } from "./state/store";

async function boot() {
  const { api, fallbackReason } = await chooseBackend(undefined, reviewMockOptions());
  const store = new HubStore(api);
  const shell = chooseShell();
  // Android screens follow the hub: simulated with the mock, the shell's own otherwise.
  const screen: ScreenApi = api.kind === "mock" ? new MockScreen(api, reviewScreenScenario()) : new TauriScreen();
  const screenStore = new ScreenStore(screen);
  applyReviewTheme();
  void store.start().then(() => runReviewScenario(api));
  void screenStore.start();

  const root = document.getElementById("root");
  if (!root) throw new Error("No #root element");
  createRoot(root).render(
    <StrictMode>
      <HubProvider value={{ store, api, fallbackReason, shell, screen, screenStore }}>
        <App />
      </HubProvider>
    </StrictMode>,
  );
}

void boot();

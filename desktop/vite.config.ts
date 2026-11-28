import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// Tauri expects a fixed dev port and must see Rust-side errors in the terminal.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    // WebView2 (Windows) and WebKitGTK 2.40+ (current KDE distributions).
    target: ["es2022", "chrome110", "safari16"],
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    rollupOptions: {
      // popout.html is a device's live screen in its own window; callwin.html the incoming-call window. The
      // screen lab (screen-lab.html) ships only in debug builds; the dev server serves it anyway.
      input:
        process.env.TAURI_ENV_DEBUG === "true"
          ? { main: "index.html", popout: "popout.html", callwin: "callwin.html", lab: "screen-lab.html" }
          : { main: "index.html", popout: "popout.html", callwin: "callwin.html" },
    },
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});

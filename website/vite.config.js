import { defineConfig } from 'vite';
import { resolve } from 'node:path';
import { readFileSync } from 'node:fs';

const root = import.meta.dirname;
const STATUS = resolve(root, 'src/content/status.json');

// Fills the page from src/content/status.json at build time, so every status chip is plain HTML
// (readable before any script runs) and the statuses live in one file.
function statusChips() {
  const read = () => JSON.parse(readFileSync(STATUS, 'utf8'));
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  return {
    name: 'axihub-status-chips',
    configureServer(server) { server.watcher.add(STATUS); server.watcher.on('change', (f) => { if (f === STATUS) server.ws.send({ type: 'full-reload' }); }); },
    transformIndexHtml: {
      order: 'pre',
      handler(html) {
        const S = read();
        const level = (f) => S.levels[f.level].replace('{release}', S.release);
        html = html.replace(/<!--status:([\w-]+)-->/g, (_, k) => {
          const f = S.features[k];
          if (!f) throw new Error(`status.json has no feature "${k}"`);
          const text = (f.label ? `${f.label}: ` : '') + level(f).replace(/^./, (c) => (f.label ? c.toLowerCase() : c)) + (f.note ? `, ${f.note}` : '');
          return `<p class="chip chip--${f.level}" data-feature="${k}"><i aria-hidden="true"></i>${esc(text)}</p>`;
        });
        html = html.replace(/<!--chip:([\w-]+)-->/g, (_, k) => {
          const f = S.features[k];
          if (!f) throw new Error(`status.json has no feature "${k}"`);
          return `<span class="chip chip--${f.level} chip--inline"><i aria-hidden="true"></i><b>${esc(f.label)}</b></span>`;
        });
        return html.replace(/\{\{(\w+)\}\}/g, (m, k) => (k in S ? esc(S[k]) : m));
      },
    },
  };
}

export default defineConfig({
  plugins: [statusChips()],
  server: { port: 5181, strictPort: true },
  preview: { port: 5182, strictPort: true },
  build: {
    target: 'es2022',
    chunkSizeWarningLimit: 700,
    rollupOptions: {
      input: {
        main: resolve(root, 'index.html'),
        // The art-direction studies are served by `pnpm dev` only; set STUDIES=1 to build them too.
        ...(process.env.STUDIES ? {
          studyA: resolve(root, 'studies/a/index.html'),
          studyB: resolve(root, 'studies/b/index.html'),
          studyC: resolve(root, 'studies/c/index.html'),
        } : {}),
      },
    },
  },
});

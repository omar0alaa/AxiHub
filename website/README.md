# The AxiHub website

The public site for AxiHub, meant for `axihub.openbit.space`. It is a single static page with no backend: build it once and any static host can serve the `dist/` folder.

The page tells the story on one desk. In 3D, a PC, a phone and a tablet start in walled plots of their own, the way each maker keeps its features inside its own products. The walls come down and the devices pair. Then each feature plays out on the desk: the clipboard, notifications, files, ringing, the phone's screen on the PC, texts, calls, media and browsing files. The page closes with privacy, the platforms (a laptop outline for "Linux, next"), the download notes and how to contribute.

The same story has a flat version drawn the way the app draws its devices. It is used:

- without WebGL;
- until the visitor first moves the pointer, scrolls or touches the page (or after 8 quiet seconds), so the first screen never waits for the 3D;
- with reduced motion or Data Saver;
- when a device cannot keep a smooth frame rate.

On phones the scene has its own square band at the top of the screen and the words scroll beneath it; on wider screens the scene fills the stage behind the words.

The text of every scene is plain HTML, so the page reads fully before any script runs, and screen readers get a written description of each scene.

## Stack, and why

| Part | Choice | Why |
| --- | --- | --- |
| Build | **Vite** (plain HTML, CSS and JavaScript modules) | One HTML page, so no framework is needed. Vite gives a dev server and a hashed, minified build with no configuration to maintain. |
| 3D | **three.js**, loaded only when wanted | The standard WebGL library: stable, MIT, and large but lazy-loaded (about 260 kB gzipped), never on the first paint. |
| Motion | Own code (`src/lib/motion.js`, `src/three/story.js`) | Scroll scenes are pure functions of scroll position, so they scrub cleanly both ways. The app's spring presets are evaluated from the position. GSAP was left out because its licence is not open source. |
| Type | Bricolage Grotesque, self-hosted | The app's typeface, under the OFL. |

The live site needs no runtime dependencies besides three.js.

## Commands

Node 24 and pnpm 12, from this folder:

```sh
pnpm install        # once
pnpm dev            # development server at http://localhost:5181/ (also serves the art-direction studies at /studies/a/, /studies/b/, /studies/c/)
pnpm build          # production build into dist/
pnpm preview        # serve dist/ at http://localhost:5182/
```

`STUDIES=1 pnpm build` also builds the three stage-1 studies into `dist/studies/`. They are left out of the normal build.

Review switches, in the page's address:

- `?theme=dark` or `?theme=light`
- `?mode=flat` (the version without WebGL) or `?mode=3d`
- `?tier=low|mid|high` (3D quality)
- `?p=6.4` (jump the story to chapter 6, 40% through)

## Editing

| To change | Edit |
| --- | --- |
| **Feature statuses and the release number** | `src/content/status.json`. Each feature has a `level` (`released`, `testing` or `planned`) and an optional `note` or `label`. The build turns every `<!--status:key-->` and `<!--chip:key-->` in `index.html` into a status line. Change the release number once in `"release"`. |
| Any words on the page | `index.html`. Each chapter is a `<section class="ch">` with its heading, text, status line and a hidden description of the scene for screen readers. If you change what a scene shows, update that description too. |
| What happens in a scene, and where the camera goes | `src/three/story.js`. One function per chapter, in the same order as the chapters in `index.html`. The flat version reads the same file. |
| The app screens painted on the devices | `src/lib/screens.js` (PC, phone and tablet screens) and `src/lib/faces.js` (the dark-glass faces). All their content is invented; keep it that way. |
| The devices' shapes and materials | `src/three/devices.js` (3D) and `src/lib/devices2d.js` (flat) |
| Colours, type sizes, layout | `src/styles/site.css`. The colour tokens match the app's Tabletop tokens. |
| The social preview image | Run `python tools/og.py` with the dev server running. It writes `public/og.png`. |
| Icons | Replace `public/favicon.svg`, then run `python tools/icons.py` for the PNG sizes. |

Add a feature chapter in four steps:

1. Add a `<section class="ch" data-scene="name">` in `index.html`.
2. Add its id to `SCENES` and a scene function to `src/three/story.js`, in the same order.
3. Add its status to `status.json`.
4. Add its hidden description.

## Checking

The tools are Python with Playwright and its bundled Chromium. They run headless, on the real GPU through ANGLE and Direct3D 11.

- `python tools/jobs.py <jobs.json> <out-dir> [width height theme mode progress-list]` writes capture jobs for every scene. `python tools/shoot.py <jobs.json>` takes the screenshots and prints console errors.
- `python tools/sheet.py <out.png> <columns> <width> <files...>` makes contact sheets.
- Lighthouse is a dev dependency: `npx lighthouse http://localhost:5182/ --preset=desktop`. Set `CHROME_PATH` to a Chrome or Chromium.

## Hosting on a subdomain (generic steps)

The site is the contents of `dist/` after `pnpm build`. Any static host works: a plain web server, an object store with a CDN, or a static-site service.

1. **Build:** `pnpm install && pnpm build`.
2. **Upload** everything in `dist/` to the web root for the subdomain. `index.html` must be served for `/`.
3. **DNS:** point `axihub` under `openbit.space` at the host. That is a `CNAME` record to the host's name, or `A`/`AAAA` records to its addresses. Let the record propagate.
4. **HTTPS:** issue a certificate for `axihub.openbit.space`. Many hosts do this automatically, or use Let's Encrypt. Redirect `http://` to `https://`.
5. **Caching:**
   - Files under `/assets/` have content hashes in their names and can be cached for a year (`Cache-Control: public, max-age=31536000, immutable`).
   - `index.html`, `og.png`, `robots.txt`, `sitemap.xml` and the icons should be revalidated (`Cache-Control: no-cache`).
6. **Types and compression:**
   - Make sure `.woff2` is served as `font/woff2`, `.webmanifest` as `application/manifest+json` and `.js` as `text/javascript`.
   - Turn on gzip or Brotli for HTML, CSS, JS, SVG and JSON.
7. **Check:** open the site, then open it again with `?mode=flat`. Run Lighthouse against the live address.

The canonical address, the Open Graph URL and the sitemap all use `https://axihub.openbit.space/`. It is set once, in `src/content/status.json` (`siteUrl`), and in `public/robots.txt` and `public/sitemap.xml`. Change all three if the address changes.

## openbit.space: hosting and DNS (for the owner to fill in)

> Where openbit.space is hosted and how its DNS is managed are not known to whoever wrote this README. Fill in this section once they are decided.
>
> - Host for `axihub.openbit.space`: _to fill_
> - DNS provider for `openbit.space` and the exact record to add: _to fill_
> - How a new build is published (command, CI job or manual upload): _to fill_
> - Who can publish: _to fill_

## Folder map

```
index.html              the page (all words, chapters, metadata)
src/main.js             theme, chapter entrances, scroll progress, chooses 3D or flat
src/content/status.json feature statuses and release facts
src/styles/site.css     the design
src/lib/                faces, app screens, flat devices, motion helpers (shared by 3D and flat)
src/three/              the 3D desk: engine, devices, desk, studio light, contact shadows, story
src/fallback/flat.js    the flat story
public/                 fonts (with their licence), icons, og.png, robots.txt, sitemap.xml, manifest
studies/                the three stage-1 art-direction studies (kept for reference)
tools/                  capture, contact sheets, icons, preview image
```

See `THIRD-PARTY.md` for every dependency and asset, with its licence.

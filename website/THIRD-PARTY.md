# Third-party software and assets in the AxiHub website

The website ships only what is listed under "Shipped to visitors". Nothing is loaded from another server at run time: no fonts, scripts, images, analytics or trackers come from anywhere but the site itself.

## Shipped to visitors

| What | Where | Licence | Source |
| --- | --- | --- | --- |
| three.js 0.187 (the core library, plus the add-ons `RectAreaLightUniformsLib`, `RectAreaLightTexturesLib`, `HorizontalBlurShader` and `VerticalBlurShader`, bundled into the 3D chunk) | `dist/assets/boot-*.js` | MIT, Copyright 2010-2026 three.js authors | https://github.com/mrdoob/three.js |
| Bricolage Grotesque (variable, latin and latin-ext subsets) | `public/fonts/*.woff2` | SIL Open Font License 1.1, Copyright 2022 The Bricolage Grotesque Project Authors. The licence text ships beside the fonts: `public/fonts/OFL-BricolageGrotesque.txt` | https://github.com/ateliertriay/bricolage |

Everything else on the page is AxiHub's own work under the project's Apache License 2.0:

- The devices (desktop PC, phone, tablet, laptop) are modelled in code from generic dimensions (`src/three/devices.js`, `src/lib/devices2d.js`). No 3D models, photographs or product images of any company are used.
- The studio lighting is generated in code (`src/three/env.js`); there are no image files for it.
- The app screens shown on the devices are recreations of AxiHub's own interface, painted in code (`src/lib/screens.js`, `src/lib/faces.js`). Every name, message, number, photo thumbnail and song in them is invented.
- The icons are AxiHub's own icon set from its design files. The favicon and app icons are made from AxiHub's app icon (`desktop/app-icon.svg` in the repository).
- The social preview image (`public/og.png`) is a rendering of the site's own 3D scene, made with `tools/og.py`.

Company names (Apple, Samsung, Huawei, Google) appear in the text only, to describe ecosystems. No logos or marks are used.

## Used to build and check the site (not shipped)

| What | Licence | Used for |
| --- | --- | --- |
| Vite 8 | MIT | Development server and production build |
| Lighthouse 13 | Apache-2.0 | Performance, accessibility and SEO audits |
| Playwright for Python, with its Chromium build (installed on the build machine, not part of this folder) | Apache-2.0 (Playwright), BSD-style (Chromium) | Screenshots, frame sequences, icon and preview-image rendering (`tools/*.py`) |
| Pillow (Python, on the build machine) | MIT-CMU (HPND) | Contact sheets of screenshots (`tools/sheet.py`) |

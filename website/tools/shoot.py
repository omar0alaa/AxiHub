"""Capture website pages with Playwright's Chromium (headless; WebGL through SwiftShader).
usage: python tools/shoot.py <jobs.json> [only-substring]
jobs: [{"name": "a-hero-1440", "url": "http://localhost:5181/studies/a/?p=0", "w": 1440, "h": 900,
        "wait": 1500, "out": "studies/shots", "theme": "light|dark", "rm": "reduce", "scroll": 0.4,
        "full": false, "nogl": false}]
"scroll" scrolls the page to a fraction of its scrollable height before the shot. Prints console errors."""
import json, sys, pathlib
from playwright.sync_api import sync_playwright

jobs = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
only = sys.argv[2] if len(sys.argv) > 2 else None
with sync_playwright() as p:
    exe = next(iter(sorted(pathlib.Path.home().glob("AppData/Local/ms-playwright/chromium-*/chrome-win64/chrome.exe"))), None)
    # Headless, but on the real GPU (ANGLE over Direct3D 11), so WebGL renders and can be timed as it would in a browser.
    args = ["--headless=new", "--force-color-profile=srgb", "--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist"]
    b = p.chromium.launch(executable_path=str(exe) if exe else None, args=args)
    for j in jobs:
        if only and only not in j["name"]:
            continue
        ctx = b.new_context(viewport={"width": j["w"], "height": j["h"]}, device_scale_factor=j.get("dpr", 1),
                            color_scheme=j.get("theme", "light"), reduced_motion=j.get("rm", "no-preference"),
                            has_touch=j.get("touch", False), is_mobile=j.get("mobile", False))
        if j.get("nogl"):
            ctx.add_init_script("HTMLCanvasElement.prototype.getContext = (function(orig){ return function(t, ...a){ if (String(t).startsWith('webgl')) return null; return orig.call(this, t, ...a); }; })(HTMLCanvasElement.prototype.getContext);")
        pg = ctx.new_page()
        errs = []
        pg.on("console", lambda m: errs.append(m.text) if m.type == "error" else None)
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.goto(j["url"], wait_until="load")
        if j.get("eval"): pg.evaluate(j["eval"])
        if j.get("cpu"):
            cdp = ctx.new_cdp_session(pg); cdp.send("Emulation.setCPUThrottlingRate", {"rate": j["cpu"]})
        if "scroll" in j:
            pg.evaluate("f => { const h = document.documentElement.scrollHeight - innerHeight; window.scrollTo(0, Math.round(h * f)); }", j["scroll"])
        if "scrollTo" in j:
            pg.evaluate("y => window.scrollTo(0, y)", j["scrollTo"])
        if "scrollSel" in j:
            pg.evaluate("([s, f]) => { const el = document.querySelector(s); const r = el.getBoundingClientRect(); const top = r.top + scrollY; window.scrollTo(0, Math.round(top + (r.height - innerHeight) * f)); }", j["scrollSel"])
        pg.wait_for_timeout(j.get("wait", 1500))
        out = pathlib.Path(j["out"]); out.mkdir(parents=True, exist_ok=True)
        pg.screenshot(path=str(out / (j["name"] + ".png")), full_page=j.get("full", False))
        if j.get("stats"):
            print(j["name"], pg.evaluate("window.__axi && window.__axi.stage ? JSON.stringify(window.__axi.stage.stats()) : 'n/a'"))
        print(j["name"], "OK" if not errs else "ERRORS: " + " | ".join(errs[:4]))
        ctx.close()
    b.close()

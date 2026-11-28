"""Measure frame times while scrolling through the whole story.
python tools/frametimes.py [base-url]
Runs three profiles in headless Chromium on this machine's GPU: a desktop window, and a phone-sized window with
the CPU slowed 4x and 6x (Chrome's CPU throttling; the GPU is NOT slowed, so this estimates a phone's main
thread, not its graphics chip). Prints the median and 95th-percentile frame interval and the share of frames over
16.7 ms and 33 ms, plus the engine's own CPU time per frame."""
import json, pathlib, sys
from playwright.sync_api import sync_playwright

base = sys.argv[1] if len(sys.argv) > 1 else "http://localhost:5182/"
profiles = [
    ("desktop 1440x900, no throttle", dict(viewport={"width": 1440, "height": 900}), 1),
    ("phone 412x915 @2.6x, CPU 4x slower", dict(viewport={"width": 412, "height": 915}, is_mobile=True, has_touch=True, device_scale_factor=2.625), 4),
    ("phone 412x915 @2.6x, CPU 6x slower", dict(viewport={"width": 412, "height": 915}, is_mobile=True, has_touch=True, device_scale_factor=2.625), 6),
]
SCROLL = """async () => {
  const H = document.getElementById('story').offsetHeight - innerHeight;
  const ts = []; let last = performance.now();
  await new Promise((res) => {
    const t0 = performance.now(), dur = 24000;
    const step = (now) => { ts.push(now - last); last = now; const u = Math.min(1, (now - t0) / dur); window.scrollTo(0, u * H); if (u < 1) requestAnimationFrame(step); else res(); };
    requestAnimationFrame(step);
  });
  ts.shift(); ts.sort((a, b) => a - b);
  const q = (p) => ts[Math.floor(ts.length * p)];
  const over = (ms) => ts.filter((x) => x > ms).length / ts.length;
  const eng = window.__axi && window.__axi.gl ? window.__axi.gl.engine : null;
  const tm = eng ? eng.timing : [];
  const cpu = tm.length ? tm.reduce((a, b) => a + b[0] + b[1] + b[2] + b[3], 0) / tm.length : null;
  return { engineMax: eng ? eng.timing.max.map((v) => Math.round(v)) : null, engineSlowFrames: eng ? eng.timing.slow : null, frames: ts.length, median: q(0.5), p95: q(0.95), over16: over(17.5), over33: over(34), engineCpuMs: cpu,
    mode: document.documentElement.dataset.mode, reason: document.documentElement.dataset.flatReason,
    dpr: eng ? eng.dpr : null, renderer: window.__axi && window.__axi.gl ? window.__axi.gl.stats().renderer : null };
}"""
with sync_playwright() as p:
    exe = next(iter(sorted(pathlib.Path.home().glob("AppData/Local/ms-playwright/chromium-*/chrome-win64/chrome.exe"))), None)
    b = p.chromium.launch(executable_path=str(exe) if exe else None, args=["--headless=new", "--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist"])
    for name, opts, rate in profiles:
        ctx = b.new_context(**opts)
        pg = ctx.new_page()
        if rate > 1:
            cdp = ctx.new_cdp_session(pg); cdp.send("Emulation.setCPUThrottlingRate", {"rate": rate})
        pg.goto(base)
        pg.wait_for_timeout(1500)
        pg.evaluate("window.scrollTo(0, 2)")   # phones build the desk once the visitor moves
        pg.wait_for_timeout(9000)
        r = pg.evaluate(SCROLL)
        print(name, json.dumps({k: (round(v, 2) if isinstance(v, float) else v) for k, v in r.items()}))
        ctx.close()
    b.close()

"""Render the social preview image (public/og.png, 1200x630) from the live 3D scene.
Needs the dev or preview server on port 5181/5182: python tools/og.py [base-url]"""
import pathlib, sys
from playwright.sync_api import sync_playwright
base = sys.argv[1] if len(sys.argv) > 1 else "http://localhost:5181/"
out = pathlib.Path(__file__).resolve().parent.parent / "public" / "og.png"
with sync_playwright() as p:
    exe = next(iter(sorted(pathlib.Path.home().glob("AppData/Local/ms-playwright/chromium-*/chrome-win64/chrome.exe"))), None)
    b = p.chromium.launch(executable_path=str(exe) if exe else None, args=["--headless=new", "--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist", "--force-color-profile=srgb"])
    pg = b.new_page(viewport={"width": 1200, "height": 630}, device_scale_factor=1)
    pg.goto(base)
    pg.evaluate("window.__scrollToScene(11, 0.62)")
    pg.wait_for_timeout(5000)
    # for the picture only: the page's bar and words make way for one title
    pg.add_style_tag(content="""
      .bar, .ch .copy, .tags { display: none !important; }
      .og-title { position: fixed; left: 56px; top: 64px; z-index: 50; font: 740 92px/0.9 'Bricolage Grotesque', sans-serif; letter-spacing: -0.05em; color: #161615; }
      .og-sub { position: fixed; left: 58px; bottom: 56px; z-index: 50; font: 560 26px/1.3 'Bricolage Grotesque', sans-serif; color: #57564F; }
      .stage::after { opacity: 0 !important; }
    """)
    pg.evaluate("""() => { const t = document.createElement('div'); t.className = 'og-title'; t.innerHTML = 'Different makers.<br>One system.'; document.body.append(t);
      const s = document.createElement('div'); s.className = 'og-sub'; s.textContent = 'AxiHub · Windows and Android, open source'; document.body.append(s); }""")
    pg.wait_for_timeout(600)
    pg.screenshot(path=str(out))
    b.close()
print(out)

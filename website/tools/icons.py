"""Render the PNG icons from public/favicon.svg (the app icon): python tools/icons.py"""
import pathlib
from playwright.sync_api import sync_playwright
root = pathlib.Path(__file__).resolve().parent.parent / "public"
svg = (root / "favicon.svg").read_text(encoding="utf-8")
with sync_playwright() as p:
    exe = next(iter(sorted(pathlib.Path.home().glob("AppData/Local/ms-playwright/chromium-*/chrome-win64/chrome.exe"))), None)
    b = p.chromium.launch(executable_path=str(exe) if exe else None)
    for name, size, bg in [("favicon-32.png", 32, "transparent"), ("apple-touch-icon.png", 180, "#16433f"), ("icon-512.png", 512, "transparent")]:
        pg = b.new_page(viewport={"width": size, "height": size}, device_scale_factor=1)
        pg.set_content(f"<html><body style='margin:0;background:{bg}'><div style='width:{size}px;height:{size}px'>{svg.replace('width=\"1024\" height=\"1024\"', f'width=\"{size}\" height=\"{size}\"')}</div></body></html>")
        pg.screenshot(path=str(root / name), omit_background=(bg == "transparent"), clip={"x": 0, "y": 0, "width": size, "height": size})
        pg.close()
        print(name)
    b.close()

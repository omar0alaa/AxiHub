"""Write the full review set of capture jobs into shots/jobs-all.json: python tools/alljobs.py"""
import json, subprocess, sys, pathlib
root = pathlib.Path(__file__).resolve().parent.parent
names = ['walls','pair','clipboard','notifications','files','glance','screen','sms','calls','media','browse','privacy','devices']
B = "http://localhost:5181/"
sizes = {360: 780, 390: 844, 768: 1024, 1440: 900, 2560: 1440}
jobs = []
def scene(dirr, w, theme, mode, i, p, rm="no-preference", tag=""):
    q = "&".join(x for x in [f"theme={theme}" if theme == "dark" else "", f"mode={mode}" if mode else ""] if x)
    jobs.append({"name": f"{w}-{theme}{('-'+mode) if mode else ''}{tag}-{i:02d}-{names[i]}-{int(p*100):02d}", "url": B + ("?" + q if q else ""),
                 "w": w, "h": sizes[w], "theme": theme, "rm": rm, "wait": 4400, "out": f"shots/{dirr}", "eval": f"dispatchEvent(new Event('scroll'));setTimeout(()=>window.__scrollToScene({i},{p}),1200)"})
for w in sizes:
    for theme in (("light", "dark") if w != 360 else ("light",)):
        for i in range(len(names)):
            scene("scenes", w, theme, "", i, 0.0 if i == 0 else 0.6)
for i in range(len(names)):
    for p in (0.0, 0.2, 0.4, 0.6, 0.8, 1.0):
        scene("seq", 1440, "light", "", i, p)
        scene("seq-390", 390, "light", "", i, p)
    scene("flat", 1440, "light", "flat", i, 0.6); scene("flat", 390, "light", "flat", i, 0.6); scene("flat", 1440, "dark", "flat", i, 0.6)
    scene("reduced", 1440, "light", "", i, 0.6, rm="reduce", tag="-reduced"); scene("reduced", 390, "light", "", i, 0.6, rm="reduce", tag="-reduced")
for w in sizes:
    for theme in ("light", "dark"):
        for sel in ['#how', '#download', '#download .first', '#source', '.foot']:
            n = sel.replace('#', '').replace(' .', '-').replace('.', '')
            jobs.append({"name": f"{w}-{theme}-{n}", "url": B + ("?theme=dark" if theme == "dark" else ""), "w": w, "h": sizes[w], "theme": theme, "wait": 1500,
                         "out": "shots/sections", "eval": f"setTimeout(()=>document.querySelector('{sel}').scrollIntoView(),300)"})
for t in (2000, 2400, 2800, 3300, 4200, 6000):
    jobs.append({"name": f"1440-light-intro-{t}ms", "url": B, "w": 1440, "h": 900, "wait": t, "out": "shots/intro", "eval": "dispatchEvent(new Event('scroll'))"})
    jobs.append({"name": f"1440-dark-intro-{t}ms", "url": B + "?theme=dark", "w": 1440, "h": 900, "theme": "dark", "wait": t, "out": "shots/intro", "eval": "dispatchEvent(new Event('scroll'))"})
json.dump(jobs, open(root / "shots" / "jobs-all.json", "w"), indent=0)
print(len(jobs), "jobs")

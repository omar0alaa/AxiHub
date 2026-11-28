"""Write capture jobs for the site: python tools/jobs.py <out.json> <shots-dir> [w h theme mode ps scenes]"""
import json, sys
out, dirr = sys.argv[1], sys.argv[2]
w = int(sys.argv[3]) if len(sys.argv) > 3 else 1440
h = int(sys.argv[4]) if len(sys.argv) > 4 else 900
theme = sys.argv[5] if len(sys.argv) > 5 else "light"
mode = sys.argv[6] if len(sys.argv) > 6 else ""
ps = [float(x) for x in sys.argv[7].split(",")] if len(sys.argv) > 7 else [0.1, 0.35, 0.6, 0.85]
only = sys.argv[8].split(",") if len(sys.argv) > 8 else None
names = ['walls','pair','clipboard','notifications','files','glance','screen','sms','calls','media','browse','privacy','devices']
q = "?" + "&".join(x for x in [f"theme={theme}" if theme == "dark" else "", f"mode={mode}" if mode else ""] if x)
jobs = []
for i, n in enumerate(names):
    if only and n not in only: continue
    for p in ps:
        jobs.append({"name": f"{w}-{theme}{('-'+mode) if mode else ''}-{i:02d}-{n}-{int(p*100):02d}", "url": "http://localhost:5181/" + (q if q != "?" else ""),
                     "w": w, "h": h, "theme": theme, "wait": 3800, "out": dirr, "eval": f"setTimeout(()=>window.__scrollToScene({i},{p}),200)"})
json.dump(jobs, open(out, "w"), indent=0)
print(len(jobs), "jobs")

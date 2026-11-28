"""Make a contact sheet of frames: python tools/sheet.py out.png cols width frame1.png frame2.png ..."""
import sys
from PIL import Image, ImageDraw
out, cols, w = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
files = sys.argv[4:]
ims = [Image.open(f).convert("RGB") for f in files]
h = int(ims[0].height * w / ims[0].width)
rows = (len(ims) + cols - 1) // cols
sheet = Image.new("RGB", (cols * w + (cols + 1) * 8, rows * (h + 24) + 8), (40, 40, 40))
d = ImageDraw.Draw(sheet)
for i, (im, f) in enumerate(zip(ims, files)):
    x = 8 + (i % cols) * (w + 8); y = 8 + (i // cols) * (h + 24)
    sheet.paste(im.resize((w, h), Image.LANCZOS), (x, y))
    d.text((x, y + h + 4), f.replace("\\", "/").split("/")[-1], fill=(230, 230, 230))
sheet.save(out)

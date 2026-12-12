# Redraws the icon per size on the pixel grid so the 14/512 gaps stay >= 1px at tray sizes.
import sys
from PIL import Image, ImageDraw
src, out = sys.argv[1], sys.argv[2]
color = Image.open(src).convert("RGBA").getpixel((100, 256))
SS = 8
def draw(n):
    m = round(n * 6 / 512); g = max(1, round(n * 14 / 512)); s = round(n * 249 / 512)
    e = n - m; r = n * 64 / 512
    im = Image.new("RGBA", (n * SS, n * SS), (0, 0, 0, 0)); d = ImageDraw.Draw(im)
    box = lambda x0, y0, x1, y1: [x0 * SS, y0 * SS, x1 * SS - 1, y1 * SS - 1]
    def blk(x0, y0, x1, y1, c):  # round only the outer corners (tl, tr, br, bl)
        if r >= 1.5: d.rounded_rectangle(box(x0, y0, x1, y1), radius=r * SS, fill=color, corners=c)
        else: d.rectangle(box(x0, y0, x1, y1), fill=color)
    blk(m, m, s, e, (True, False, False, True))
    blk(s + g, m, e, s, (False, True, False, False))
    blk(s + g, s + g, e, e, (False, False, True, False))
    return im.resize((n, n), Image.LANCZOS)
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
imgs = [draw(n) for n in sizes]
imgs[-1].save(out, sizes=[(n, n) for n in sizes], append_images=imgs[:-1])
for n, im in zip(sizes, imgs):
    im.save(out.replace(".ico", f"-{n}.png")) if len(sys.argv) > 3 else None
